//! Prihlasenie do Spotify bez tajneho kluca aplikacie: Authorization Code s PKCE (RFC 7636), prehliadac sa vrati na
//! `http://127.0.0.1:43117/callback`, kde caka jednorazovy lokalny posluchac (len loopback, len jedna odpoved s
//! overenym `state`).
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Port lokalneho posluchaca; adresa presmerovania musi byt v aplikacii na developer.spotify.com zapisana presne takto.
pub const PORT: u16 = 43117;
/// Adresa presmerovania (Spotify neprijme `localhost`, len `127.0.0.1`).
pub const REDIRECT_URI: &str = "http://127.0.0.1:43117/callback";
/// Opravnenia: citat a menit kniznicu (like), stav prehravaca (co hra, hlasitost) a jeho ovladanie (hlasitost).
pub const SCOPES: &str =
    "user-library-read user-library-modify user-read-playback-state user-modify-playback-state";

/// Base64url bez `=` (RFC 4648 §5).
pub fn b64url(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        let take = c.len() + 1;
        for i in 0..take {
            out.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

/// SHA-256 cez systemove CNG.
fn sha256(data: &[u8]) -> Option<[u8; 32]> {
    let hex = transom_platform::selfupdate::sha256_hex(data)?;
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(hex.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(out)
}

/// Vyzva PKCE k overovaciemu retazcu: `base64url(SHA-256(verifier))`.
pub fn challenge(verifier: &str) -> Option<String> {
    sha256(verifier.as_bytes()).map(|h| b64url(&h))
}

/// Novy overovaci retazec (43 znakov z 32 nahodnych bajtov) a nahodny `state` (22 znakov).
pub fn new_secrets() -> Result<(String, String), String> {
    let v = transom_platform::secret::random(32)?;
    let s = transom_platform::secret::random(16)?;
    Ok((b64url(&v), b64url(&s)))
}

/// Percentove kodovanie hodnoty v adrese (necha len nerezervovane znaky RFC 3986).
pub fn enc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Opak [`enc`] (aj `+` ako medzera, ako vo formulari). Neplatne `%` necha tak.
pub fn dec(s: &str) -> String {
    let b = s.as_bytes();
    let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => {
                if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                    out.push(h << 4 | l);
                    i += 3;
                    continue;
                }
                out.push(b'%');
            }
            b'+' => out.push(b' '),
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Client ID z developer.spotify.com: 32 hexadecimalnych znakov (medzery okolo sa odstrania). `None` = zly tvar.
pub fn client_id(raw: &str) -> Option<String> {
    let t = raw.trim();
    (t.len() == 32 && t.bytes().all(|b| b.is_ascii_hexdigit())).then(|| t.to_ascii_lowercase())
}

/// Adresa prihlasenia, ktora sa otvori v prehliadaci.
pub fn authorize_url(client_id: &str, challenge: &str, state: &str) -> String {
    format!(
        "https://accounts.spotify.com/authorize?response_type=code&client_id={}&scope={}&code_challenge_method=S256&code_challenge={}&redirect_uri={}&state={}",
        enc(client_id),
        enc(SCOPES),
        enc(challenge),
        enc(REDIRECT_URI),
        enc(state)
    )
}

/// Co prislo na lokalnu adresu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Callback {
    /// Ina cesta (napr. `/favicon.ico`) alebo nie GET.
    NotOurs,
    /// `state` nesedi (stara karta, cudzia poziadavka): ignoruje sa a caka sa dalej.
    BadState,
    /// Prihlasenie prebehlo: jednorazovy kod.
    Code(String),
    /// Pouzivatel prihlasenie odmietol.
    Denied,
    /// Ina chyba od Spotify (kod chyby).
    Failed(String),
}

/// Rozlozi prvy riadok poziadavky (`GET /callback?code=..&state=.. HTTP/1.1`).
pub fn parse_callback(request_line: &str, state: &str) -> Callback {
    let mut parts = request_line.split(' ');
    let (Some("GET"), Some(target)) = (parts.next(), parts.next()) else {
        return Callback::NotOurs;
    };
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if path != "/callback" {
        return Callback::NotOurs;
    }
    let mut code = None;
    let mut got_state = None;
    let mut error = None;
    for kv in query.split('&') {
        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
        match k {
            "code" => code = Some(dec(v)),
            "state" => got_state = Some(dec(v)),
            "error" => error = Some(dec(v)),
            _ => {}
        }
    }
    // state sa porovna vzdy, aj pri chybe (inak by cudzia stranka vedela prihlasenie zrusit)
    if got_state.as_deref() != Some(state) || state.is_empty() {
        return Callback::BadState;
    }
    match (code, error) {
        (_, Some(e)) if e == "access_denied" => Callback::Denied,
        (_, Some(e)) => Callback::Failed(
            e.chars()
                .filter(|c| c.is_ascii_graphic())
                .take(64)
                .collect(),
        ),
        (Some(c), None) if !c.is_empty() => Callback::Code(c),
        _ => Callback::Failed("no_code".into()),
    }
}

/// Preco sa kod nepodarilo ziskat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WaitError {
    /// Port 43117 pouziva iny program.
    Busy,
    /// Pouzivatel prihlasenie odmietol.
    Denied,
    /// Spotify vratil chybu.
    Failed(String),
    /// Prehliadac sa v case nevratil (zly Client ID alebo adresa presmerovania, zavreta karta).
    Timeout,
    /// Zrusene (zatvorene okno nastaveni).
    Cancelled,
    Io(String),
}

/// Lokalny posluchac na `127.0.0.1:43117` (vytvori sa **pred** otvorenim prehliadaca, aby sa obsadeny port zistil hned).
pub struct Listener(TcpListener);

impl Listener {
    pub fn bind() -> Result<Listener, WaitError> {
        let l = TcpListener::bind(("127.0.0.1", PORT)).map_err(|e| match e.kind() {
            std::io::ErrorKind::AddrInUse | std::io::ErrorKind::PermissionDenied => WaitError::Busy,
            _ => WaitError::Io(e.kind().to_string()),
        })?;
        l.set_nonblocking(true)
            .map_err(|e| WaitError::Io(e.kind().to_string()))?;
        Ok(Listener(l))
    }

    /// Caka na navrat z prihlasenia. Na inu cestu alebo zly `state` odpovie a caka dalej; na `/callback` so spravnym
    /// `state` posle stranku `page` (HTML, napr. "Mozete zavriet toto okno") a skonci.
    pub fn wait(
        &self,
        state: &str,
        timeout: Duration,
        cancel: &AtomicBool,
        page: &str,
    ) -> Result<String, WaitError> {
        let deadline = Instant::now() + timeout;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(WaitError::Cancelled);
            }
            if Instant::now() > deadline {
                return Err(WaitError::Timeout);
            }
            match self.0.accept() {
                Ok((stream, peer)) => {
                    if !peer.ip().is_loopback() {
                        continue;
                    }
                    if let Some(done) = serve(stream, state, page) {
                        return done;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(50))
                }
                Err(e) => return Err(WaitError::Io(e.kind().to_string())),
            }
        }
    }
}

/// Precita hlavicku poziadavky (najviac 8 KB, 3 s) a odpovie. `Some` = prihlasenie skoncilo (uspesne alebo nie).
fn serve(mut s: TcpStream, state: &str, page: &str) -> Option<Result<String, WaitError>> {
    let _ = s.set_nonblocking(false);
    let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(3)));
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    while buf.len() < 8192 && !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        match s.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    }
    let head = String::from_utf8_lossy(&buf);
    let line = head.lines().next().unwrap_or("");
    let reply = |s: &mut TcpStream, status: &str, body: &str| {
        let _ = write!(
            s,
            "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = s.flush();
    };
    match parse_callback(line, state) {
        Callback::NotOurs => {
            reply(&mut s, "404 Not Found", "");
            None
        }
        Callback::BadState => {
            reply(&mut s, "400 Bad Request", "");
            None
        }
        Callback::Code(c) => {
            reply(&mut s, "200 OK", page);
            Some(Ok(c))
        }
        Callback::Denied => {
            reply(&mut s, "200 OK", page);
            Some(Err(WaitError::Denied))
        }
        Callback::Failed(e) => {
            reply(&mut s, "200 OK", page);
            Some(Err(WaitError::Failed(e)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_matches_the_rfc_7636_example_and_base64url_has_no_padding() {
        // RFC 7636, priloha B
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk").unwrap(),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert_eq!(b64url(b""), "");
        assert_eq!(b64url(b"f"), "Zg");
        assert_eq!(b64url(b"fo"), "Zm8");
        assert_eq!(b64url(b"foo"), "Zm9v");
        assert_eq!(b64url(&[0xfb, 0xff]), "-_8");
        let (v, s) = new_secrets().unwrap();
        assert_eq!((v.len(), s.len()), (43, 22));
        assert!(v
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
        assert_ne!(new_secrets().unwrap().0, v);
    }

    #[test]
    fn the_sign_in_address_carries_every_parameter_encoded() {
        let u = authorize_url("0123456789abcdef0123456789abcdef", "ch-_", "st");
        assert!(u.starts_with("https://accounts.spotify.com/authorize?response_type=code&"));
        assert!(u.contains("&client_id=0123456789abcdef0123456789abcdef&"));
        assert!(u.contains(
            "&scope=user-library-read%20user-library-modify%20user-read-playback-state%20user-modify-playback-state&"
        ));
        assert!(u.contains("&code_challenge_method=S256&code_challenge=ch-_&"));
        assert!(u.contains("&redirect_uri=http%3A%2F%2F127.0.0.1%3A43117%2Fcallback&state=st"));
        assert_eq!(dec("a%3Ab+c%2"), "a:b c%2");
        assert_eq!(dec(&enc("spotify:track:x y/ž")), "spotify:track:x y/ž");
        assert_eq!(
            client_id("  0123456789ABCDEF0123456789abcdef \n").as_deref(),
            Some("0123456789abcdef0123456789abcdef")
        );
        for bad in [
            "",
            "0123456789abcdef0123456789abcde",
            "0123456789abcdef0123456789abcdeg",
        ] {
            assert_eq!(client_id(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_the_callback_with_our_state_finishes_the_sign_in() {
        let st = "s1";
        assert_eq!(
            parse_callback("GET /callback?code=abc&state=s1 HTTP/1.1", st),
            Callback::Code("abc".into())
        );
        assert_eq!(
            parse_callback("GET /callback?state=s1&code=a%2Db HTTP/1.1", st),
            Callback::Code("a-b".into())
        );
        assert_eq!(
            parse_callback("GET /callback?code=abc&state=s2 HTTP/1.1", st),
            Callback::BadState
        );
        assert_eq!(
            parse_callback("GET /callback?code=abc HTTP/1.1", st),
            Callback::BadState
        );
        assert_eq!(
            parse_callback("GET /callback?code=abc&state= HTTP/1.1", ""),
            Callback::BadState
        );
        assert_eq!(
            parse_callback("GET /favicon.ico HTTP/1.1", st),
            Callback::NotOurs
        );
        assert_eq!(
            parse_callback("POST /callback?code=abc&state=s1 HTTP/1.1", st),
            Callback::NotOurs
        );
        assert_eq!(parse_callback("", st), Callback::NotOurs);
        assert_eq!(
            parse_callback("GET /callback?error=access_denied&state=s1 HTTP/1.1", st),
            Callback::Denied
        );
        assert_eq!(
            parse_callback("GET /callback?error=access_denied&state=x HTTP/1.1", st),
            Callback::BadState
        );
        assert_eq!(
            parse_callback("GET /callback?error=server%0Aerror&state=s1 HTTP/1.1", st),
            Callback::Failed("servererror".into())
        );
        assert_eq!(
            parse_callback("GET /callback?state=s1 HTTP/1.1", st),
            Callback::Failed("no_code".into())
        );
    }

    #[test]
    fn the_listener_answers_strays_and_returns_the_code() {
        let Ok(l) = Listener::bind() else {
            eprintln!("port {PORT} je obsadeny, test preskoceny");
            return;
        };
        assert_eq!(Listener::bind().err(), Some(WaitError::Busy));
        let client = std::thread::spawn(|| {
            let ask = |line: &str| {
                let mut s = TcpStream::connect(("127.0.0.1", PORT)).unwrap();
                write!(s, "{line}\r\nHost: 127.0.0.1\r\n\r\n").unwrap();
                let mut out = String::new();
                let _ = s.read_to_string(&mut out);
                out
            };
            let a = ask("GET /favicon.ico HTTP/1.1");
            let b = ask("GET /callback?code=zz&state=wrong HTTP/1.1");
            let c = ask("GET /callback?code=zz&state=good HTTP/1.1");
            (a, b, c)
        });
        let cancel = AtomicBool::new(false);
        let code = l.wait("good", Duration::from_secs(10), &cancel, "<p>ok</p>");
        let (a, b, c) = client.join().unwrap();
        assert_eq!(code, Ok("zz".into()));
        assert!(a.starts_with("HTTP/1.1 404"), "{a}");
        assert!(b.starts_with("HTTP/1.1 400"), "{b}");
        assert!(
            c.starts_with("HTTP/1.1 200") && c.ends_with("<p>ok</p>"),
            "{c}"
        );
        cancel.store(true, Ordering::Relaxed);
        assert_eq!(
            l.wait("good", Duration::from_secs(10), &cancel, ""),
            Err(WaitError::Cancelled)
        );
        assert_eq!(
            l.wait(
                "good",
                Duration::from_millis(0),
                &AtomicBool::new(false),
                ""
            ),
            Err(WaitError::Timeout)
        );
    }
}
