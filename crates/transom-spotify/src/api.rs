//! Volania Spotify: vymena a obnova tokenov (accounts.spotify.com) a kniznica / co hra (api.spotify.com).
//!
//! Vsetko ide cez [`Send`], aby sa dalo testovat bez siete. Skutocny prenos [`https`] posle hlavicku `Authorization`
//! **len** na `api.spotify.com`, nesleduje presmerovania a nic z poziadavky ani odpovede nezapisuje.
use crate::auth::{enc, REDIRECT_URI};
use serde_json::Value;
pub use transom_platform::http::Response;

/// Poziadavka pre [`Send`].
pub struct Req {
    pub method: &'static str,
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
    pub body: Option<Vec<u8>>,
}

/// Prenos poziadavky (v aplikacii [`https`], v testoch nahrada).
pub type Send<'a> = &'a dyn Fn(&Req) -> Result<Response, String>;

const API: &str = "https://api.spotify.com/v1";
const TOKEN_URL: &str = "https://accounts.spotify.com/api/token";
const MAX_BODY: usize = 256 * 1024;
const TIMEOUT_MS: i32 = 10_000;

/// Skutocny prenos cez WinHTTP: len dve adresy Spotify, token len na API.
pub fn https(r: &Req) -> Result<Response, String> {
    let host = transom_platform::http::host_of(&r.url);
    let bearer = r
        .headers
        .iter()
        .any(|(n, _)| n.eq_ignore_ascii_case("authorization"));
    let allowed = match host.as_str() {
        "api.spotify.com" => true,
        "accounts.spotify.com" => !bearer,
        _ => false,
    };
    if !allowed || !r.url.starts_with("https://") {
        return Err("adresa mimo Spotify".into());
    }
    let headers: Vec<(&str, &str)> = r.headers.iter().map(|(n, v)| (*n, v.as_str())).collect();
    transom_platform::http::request(
        r.method,
        &r.url,
        &headers,
        r.body.as_deref(),
        MAX_BODY,
        TIMEOUT_MS,
    )
}

/// Chyba volania.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// Nie je pripojene (ziadne ulozene prihlasenie).
    NotConnected,
    /// Prihlasenie uz neplati (odvolane, vyprsane, iny Client ID): treba sa pripojit znova.
    Reconnect,
    /// Spotify Client ID neprijal (zmazana aplikacia, preklep).
    BadClient,
    /// 403: ucet nie je medzi pouzivatelmi aplikacie (Development mode) alebo jej vlastnik nema Premium.
    Forbidden,
    /// 429: privela poziadaviek, skusit o tolko sekund.
    RateLimited(u64),
    /// 401 z API (pristupovy token neplati) - interne sa token obnovi a volanie zopakuje.
    Unauthorized,
    /// Iny stav HTTP.
    Status(u16),
    /// Siet (bez internetu, cas vyprsal).
    Net(String),
    /// Odpoved v necakanom tvare.
    Format,
}

/// Tokeny jedneho pripojenia. `Debug` ich nikdy nevypise.
#[derive(Clone, PartialEq, Eq)]
pub struct Tokens {
    /// Client ID, s ktorym boli vydane (obnova musi pouzit ten isty).
    pub client_id: String,
    pub access: String,
    pub refresh: String,
    /// Kedy pristupovy token skonci (Unix sekundy).
    pub expires_at: i64,
}

impl std::fmt::Debug for Tokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tokens")
            .field("client_id", &self.client_id)
            .field("access", &"<hidden>")
            .field("refresh", &"<hidden>")
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

fn status_error(r: &Response) -> Error {
    match r.status {
        401 => Error::Unauthorized,
        403 => Error::Forbidden,
        429 => Error::RateLimited(r.retry_after.unwrap_or(30).clamp(1, 3600)),
        s => Error::Status(s),
    }
}

/// Odpoved tokenoveho endpointu na tokeny. `old_refresh` = pri obnove, ked Spotify novy obnovovaci token neposle.
fn parse_tokens(
    r: &Response,
    client_id: &str,
    old_refresh: Option<&str>,
    now: i64,
) -> Result<Tokens, Error> {
    let v: Value = serde_json::from_slice(&r.body).map_err(|_| {
        if r.status == 200 {
            Error::Format
        } else {
            status_error(r)
        }
    })?;
    if r.status != 200 {
        return Err(match v.get("error").and_then(Value::as_str) {
            Some("invalid_grant") => Error::Reconnect,
            Some("invalid_client" | "unauthorized_client") => Error::BadClient,
            _ => status_error(r),
        });
    }
    let s = |k: &str| v.get(k).and_then(Value::as_str).filter(|s| !s.is_empty());
    let access = s("access_token").ok_or(Error::Format)?;
    let refresh = s("refresh_token").or(old_refresh).ok_or(Error::Format)?;
    let ttl = v
        .get("expires_in")
        .and_then(Value::as_i64)
        .unwrap_or(3600)
        .clamp(60, 86_400);
    Ok(Tokens {
        client_id: client_id.to_string(),
        access: access.to_string(),
        refresh: refresh.to_string(),
        expires_at: now + ttl,
    })
}

fn form(pairs: &[(&str, &str)]) -> Vec<u8> {
    pairs
        .iter()
        .map(|(k, v)| format!("{k}={}", enc(v)))
        .collect::<Vec<_>>()
        .join("&")
        .into_bytes()
}

fn token_req(body: Vec<u8>) -> Req {
    Req {
        method: "POST",
        url: TOKEN_URL.into(),
        headers: vec![("Content-Type", "application/x-www-form-urlencoded".into())],
        body: Some(body),
    }
}

/// Vymeni jednorazovy kod z prihlasenia za tokeny.
pub fn exchange(
    send: Send,
    client_id: &str,
    code: &str,
    verifier: &str,
    now: i64,
) -> Result<Tokens, Error> {
    let body = form(&[
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", REDIRECT_URI),
        ("client_id", client_id),
        ("code_verifier", verifier),
    ]);
    let r = send(&token_req(body)).map_err(Error::Net)?;
    parse_tokens(&r, client_id, None, now)
}

/// Obnovi pristupovy token (Spotify moze poslat aj novy obnovovaci token - ten nahradi stary).
pub fn refresh(send: Send, t: &Tokens, now: i64) -> Result<Tokens, Error> {
    let body = form(&[
        ("grant_type", "refresh_token"),
        ("refresh_token", &t.refresh),
        ("client_id", &t.client_id),
    ]);
    let r = send(&token_req(body)).map_err(Error::Net)?;
    parse_tokens(&r, &t.client_id, Some(&t.refresh), now)
}

fn api(method: &'static str, path: &str, access: &str, body: Option<Vec<u8>>) -> Req {
    let mut headers = vec![("Authorization", format!("Bearer {access}"))];
    if body.is_some() {
        headers.push(("Content-Type", "application/json".into()));
    }
    Req {
        method,
        url: format!("{API}{path}"),
        headers,
        body,
    }
}

/// Skladba, ktora prave hra v ucte Spotify.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Playing {
    /// `spotify:track:<id>`
    pub uri: String,
    pub name: String,
    pub artists: Vec<String>,
    pub is_playing: bool,
}

/// `spotify:track:` + 22 znakov base62.
pub fn track_uri_ok(uri: &str) -> bool {
    uri.strip_prefix("spotify:track:")
        .is_some_and(|id| id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric()))
}

/// Stav prehravaca uctu: co hra a hlasitost zariadenia, na ktorom hra.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Playback {
    /// `None` pre podcast / reklamu / lokalny subor (tie sa lajknut nedaju).
    pub track: Option<Playing>,
    /// Hlasitost v Spotify 0..=100 (`None` = zariadenie hlasitost neovlada, napr. niektore reproduktory).
    pub volume: Option<u8>,
    /// Nahodne poradie (shuffle) zapnute.
    pub shuffle: bool,
}

/// Skladba z polozky odpovede prehravaca.
fn track_of(v: &Value) -> Option<Playing> {
    if v.get("currently_playing_type").and_then(Value::as_str) != Some("track") {
        return None;
    }
    let item = v.get("item").filter(|i| i.is_object())?;
    if item.get("is_local").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let uri = item
        .get("uri")
        .and_then(Value::as_str)
        .filter(|u| track_uri_ok(u))?;
    let artists = item
        .get("artists")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|x| x.get("name").and_then(Value::as_str).map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    Some(Playing {
        uri: uri.to_string(),
        name: item
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        artists,
        is_playing: v
            .get("is_playing")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

/// Odpoved `GET /me/player`: `None` = ziadne aktivne zariadenie (204).
pub fn parse_player(r: &Response) -> Result<Option<Playback>, Error> {
    match r.status {
        204 => return Ok(None),
        200 => {}
        _ => return Err(status_error(r)),
    }
    if r.body.iter().all(u8::is_ascii_whitespace) {
        return Ok(None);
    }
    let v: Value = serde_json::from_slice(&r.body).map_err(|_| Error::Format)?;
    let device = v.get("device");
    let volume = device
        .filter(|d| d.get("supports_volume").and_then(Value::as_bool) != Some(false))
        .and_then(|d| d.get("volume_percent"))
        .and_then(Value::as_u64)
        .map(|p| p.min(100) as u8);
    Ok(Some(Playback {
        track: track_of(&v),
        volume,
        shuffle: v
            .get("shuffle_state")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    }))
}

/// Stav prehravaca (bez obnovy tokenu - pozri [`crate::Session`]).
pub fn player(send: Send, access: &str) -> Result<Option<Playback>, Error> {
    let r = send(&api("GET", "/me/player", access, None)).map_err(Error::Net)?;
    parse_player(&r)
}

/// Nastavi hlasitost v Spotify na zariadeni, ktore hra (0..=100). 404 = ziadne aktivne zariadenie.
pub fn set_volume(send: Send, access: &str, percent: u8) -> Result<(), Error> {
    put_player(
        send,
        access,
        &format!("/me/player/volume?volume_percent={}", percent.min(100)),
    )
}

/// Zapne / vypne nahodne poradie (shuffle) na zariadeni, ktore hra.
pub fn set_shuffle(send: Send, access: &str, on: bool) -> Result<(), Error> {
    put_player(send, access, &format!("/me/player/shuffle?state={on}"))
}

/// Prikaz prehravaca bez tela (`PUT` s parametrom v adrese).
fn put_player(send: Send, access: &str, path: &str) -> Result<(), Error> {
    let r = send(&api("PUT", path, access, None)).map_err(Error::Net)?;
    let r = if r.status == 411 {
        // server, ktory chce dlzku tela aj pri prazdnom PUT
        send(&api("PUT", path, access, Some(b"{}".to_vec()))).map_err(Error::Net)?
    } else {
        r
    };
    if (200..300).contains(&r.status) {
        Ok(())
    } else {
        Err(status_error(&r))
    }
}

/// Je skladba v kniznici (Liked Songs)?
pub fn contains(send: Send, access: &str, uri: &str) -> Result<bool, Error> {
    if !track_uri_ok(uri) {
        return Err(Error::Format);
    }
    let r = send(&api(
        "GET",
        &format!("/me/library/contains?uris={}", enc(uri)),
        access,
        None,
    ))
    .map_err(Error::Net)?;
    if r.status != 200 {
        return Err(status_error(&r));
    }
    let v: Value = serde_json::from_slice(&r.body).map_err(|_| Error::Format)?;
    v.as_array()
        .and_then(|a| a.first())
        .and_then(Value::as_bool)
        .ok_or(Error::Format)
}

/// Kde Spotify prijal zoznam skladieb pri ulozeni / odobrati (pre skusobny nastroj).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    Query,
    Body,
}

/// Ulozi (`save = true`) alebo odoberie skladbu z kniznice. Najprv `?uris=` v adrese; ak to Spotify odmietne ako zlu
/// poziadavku (400 / 411 / 415), zopakuje sa s telom `{"uris":[...]}`.
pub fn set_saved(send: Send, access: &str, uri: &str, save: bool) -> Result<Placement, Error> {
    if !track_uri_ok(uri) {
        return Err(Error::Format);
    }
    let method = if save { "PUT" } else { "DELETE" };
    let ok = |s: u16| (200..300).contains(&s);
    let r = send(&api(
        method,
        &format!("/me/library?uris={}", enc(uri)),
        access,
        None,
    ))
    .map_err(Error::Net)?;
    if ok(r.status) {
        return Ok(Placement::Query);
    }
    if !matches!(r.status, 400 | 411 | 415) {
        return Err(status_error(&r));
    }
    let body = serde_json::json!({ "uris": [uri] })
        .to_string()
        .into_bytes();
    let r = send(&api(method, "/me/library", access, Some(body))).map_err(Error::Net)?;
    if ok(r.status) {
        Ok(Placement::Body)
    } else {
        Err(status_error(&r))
    }
}

/// Spotify hra tu istu skladbu ako prehravac vo Windows (nazov a aspon jeden interpret)? Inak by sa lajkla ina skladba
/// (napr. hra iny ucet alebo ine zariadenie).
pub fn same_track(p: &Playing, title: &str, artist: &str) -> bool {
    let norm = |s: &str| {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    let t = norm(title);
    if t.is_empty() || norm(&p.name) != t {
        return false;
    }
    let a = norm(artist);
    a.is_empty()
        || p.artists
            .iter()
            .any(|x| !norm(x).is_empty() && a.contains(&norm(x)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn resp(status: u16, body: &str) -> Response {
        Response {
            status,
            body: body.as_bytes().to_vec(),
            retry_after: None,
        }
    }

    /// (metoda, adresa, hlavicky, telo) poslanej poziadavky.
    type Seen = (String, String, Vec<(String, String)>, String);

    pub(crate) struct Fake {
        pub seen: RefCell<Vec<Seen>>,
        pub replies: RefCell<Vec<Response>>,
    }

    impl Fake {
        pub fn new(replies: Vec<Response>) -> Fake {
            Fake {
                seen: RefCell::new(Vec::new()),
                replies: RefCell::new(replies.into_iter().rev().collect()),
            }
        }
        pub fn send(&self, r: &Req) -> Result<Response, String> {
            self.seen.borrow_mut().push((
                r.method.to_string(),
                r.url.clone(),
                r.headers
                    .iter()
                    .map(|(n, v)| (n.to_string(), v.clone()))
                    .collect(),
                String::from_utf8_lossy(r.body.as_deref().unwrap_or(&[])).into_owned(),
            ));
            self.replies
                .borrow_mut()
                .pop()
                .ok_or_else(|| "bez odpovede".to_string())
        }
    }

    const ID: &str = "0123456789abcdef0123456789abcdef";
    const URI: &str = "spotify:track:4uLU6hMCjMI75M1A2tKUQC";

    #[test]
    fn tokens_are_exchanged_refreshed_and_rotated() {
        let f = Fake::new(vec![resp(
            200,
            r#"{"access_token":"A1","token_type":"Bearer","expires_in":3600,"refresh_token":"R1","scope":"x"}"#,
        )]);
        let t = exchange(&|r| f.send(r), ID, "c o", "ver", 1000).unwrap();
        assert_eq!(
            (t.access.as_str(), t.refresh.as_str(), t.expires_at),
            ("A1", "R1", 4600)
        );
        let (m, url, h, body) = f.seen.borrow()[0].clone();
        assert_eq!(
            (m.as_str(), url.as_str()),
            ("POST", "https://accounts.spotify.com/api/token")
        );
        assert!(h.iter().all(|(n, _)| n != "Authorization"));
        assert_eq!(
            body,
            format!("grant_type=authorization_code&code=c%20o&redirect_uri=http%3A%2F%2F127.0.0.1%3A43117%2Fcallback&client_id={ID}&code_verifier=ver")
        );
        // obnova bez noveho obnovovacieho tokenu necha stary, s novym ho nahradi
        let f = Fake::new(vec![
            resp(200, r#"{"access_token":"A2","expires_in":3600}"#),
            resp(
                200,
                r#"{"access_token":"A3","expires_in":3600,"refresh_token":"R2"}"#,
            ),
        ]);
        let t2 = refresh(&|r| f.send(r), &t, 2000).unwrap();
        assert_eq!((t2.access.as_str(), t2.refresh.as_str()), ("A2", "R1"));
        let t3 = refresh(&|r| f.send(r), &t2, 2000).unwrap();
        assert_eq!((t3.access.as_str(), t3.refresh.as_str()), ("A3", "R2"));
        assert_eq!(
            f.seen.borrow()[0].3,
            format!("grant_type=refresh_token&refresh_token=R1&client_id={ID}")
        );
        // odvolane prihlasenie, zly Client ID, vypadok
        for (r, e) in [
            (
                resp(
                    400,
                    r#"{"error":"invalid_grant","error_description":"Refresh token revoked"}"#,
                ),
                Error::Reconnect,
            ),
            (resp(400, r#"{"error":"invalid_client"}"#), Error::BadClient),
            (resp(503, "Service Unavailable"), Error::Status(503)),
            (resp(200, r#"{"token_type":"Bearer"}"#), Error::Format),
        ] {
            let f = Fake::new(vec![r]);
            assert_eq!(refresh(&|r| f.send(r), &t, 0), Err(e));
        }
        // Debug tokeny nevypise
        let d = format!("{t:?}");
        assert!(!d.contains("A1") && !d.contains("R1"), "{d}");
    }

    #[test]
    fn only_a_spotify_track_counts_as_playing_and_the_volume_comes_from_the_device() {
        let track = r#"{"device":{"id":"d","is_active":true,"supports_volume":true,"volume_percent":37},"shuffle_state":true,"is_playing":true,"currently_playing_type":"track","item":{"uri":"spotify:track:4uLU6hMCjMI75M1A2tKUQC","id":"4uLU6hMCjMI75M1A2tKUQC","name":"Song","is_local":false,"artists":[{"name":"A"},{"name":"B"}]}}"#;
        let pb = parse_player(&resp(200, track)).unwrap().unwrap();
        assert_eq!((pb.volume, pb.shuffle), (Some(37), true));
        let p = pb.track.unwrap();
        assert_eq!(p.uri, URI);
        assert_eq!(p.artists, ["A", "B"]);
        assert!(p.is_playing);
        assert_eq!(parse_player(&resp(204, "")), Ok(None));
        assert_eq!(parse_player(&resp(200, "")), Ok(None));
        for other in [
            r#"{"currently_playing_type":"episode","item":null}"#,
            r#"{"currently_playing_type":"ad","item":null}"#,
            r#"{"currently_playing_type":"track","item":null}"#,
            r#"{"currently_playing_type":"track","item":{"uri":"spotify:local:a:b:c:1","is_local":true,"name":"x"}}"#,
            r#"{"currently_playing_type":"track","item":{"uri":"spotify:track:short","name":"x"}}"#,
        ] {
            let pb = parse_player(&resp(200, other)).unwrap().unwrap();
            assert_eq!(
                pb,
                Playback {
                    track: None,
                    volume: None,
                    shuffle: false
                },
                "{other}"
            );
        }
        // zariadenie bez ovladania hlasitosti / bez udaja
        for dev in [
            r#"{"device":{"supports_volume":false,"volume_percent":50},"currently_playing_type":"ad"}"#,
            r#"{"device":{"volume_percent":null},"currently_playing_type":"ad"}"#,
        ] {
            assert_eq!(
                parse_player(&resp(200, dev)).unwrap().unwrap().volume,
                None,
                "{dev}"
            );
        }
        assert_eq!(parse_player(&resp(401, "")), Err(Error::Unauthorized));
        let mut limited = resp(429, "");
        limited.retry_after = Some(7);
        assert_eq!(parse_player(&limited), Err(Error::RateLimited(7)));
        assert_eq!(parse_player(&resp(403, "")), Err(Error::Forbidden));
        // hlasitost: PUT s cislom v adrese, 411 -> s prazdnym JSON telom, 404 = nic nehra
        let f = Fake::new(vec![
            resp(204, ""),
            resp(411, ""),
            resp(204, ""),
            resp(404, ""),
            resp(204, ""),
        ]);
        let send = |r: &Req| f.send(r);
        assert_eq!(set_volume(&send, "TOK", 150), Ok(()));
        assert_eq!(set_volume(&send, "TOK", 5), Ok(()));
        assert_eq!(set_volume(&send, "TOK", 5), Err(Error::Status(404)));
        assert_eq!(set_shuffle(&send, "TOK", true), Ok(()));
        let seen = f.seen.borrow();
        assert_eq!(
            seen[4].1,
            "https://api.spotify.com/v1/me/player/shuffle?state=true"
        );
        assert_eq!(seen[0].0, "PUT");
        assert_eq!(
            seen[0].1,
            "https://api.spotify.com/v1/me/player/volume?volume_percent=100"
        );
        assert_eq!(
            (seen[2].1.as_str(), seen[2].3.as_str()),
            (
                "https://api.spotify.com/v1/me/player/volume?volume_percent=5",
                "{}"
            )
        );
    }

    #[test]
    fn library_calls_send_the_track_and_the_token_only_to_the_api() {
        let f = Fake::new(vec![
            resp(200, "[true]"),
            resp(200, "[false]"),
            resp(200, ""),
            resp(204, ""),
        ]);
        let send = |r: &Req| f.send(r);
        assert_eq!(contains(&send, "TOK", URI), Ok(true));
        assert_eq!(contains(&send, "TOK", URI), Ok(false));
        assert_eq!(set_saved(&send, "TOK", URI, true), Ok(Placement::Query));
        assert_eq!(set_saved(&send, "TOK", URI, false), Ok(Placement::Query));
        let seen = f.seen.borrow();
        let enc_uri = "spotify%3Atrack%3A4uLU6hMCjMI75M1A2tKUQC";
        assert_eq!(
            seen[0].1,
            format!("https://api.spotify.com/v1/me/library/contains?uris={enc_uri}")
        );
        assert_eq!(seen[2].0, "PUT");
        assert_eq!(
            seen[2].1,
            format!("https://api.spotify.com/v1/me/library?uris={enc_uri}")
        );
        assert_eq!(seen[3].0, "DELETE");
        assert!(seen
            .iter()
            .all(|s| s.2.contains(&("Authorization".into(), "Bearer TOK".into()))));
        drop(seen);
        // zoznam v tele, ak adresu Spotify odmietne
        let f = Fake::new(vec![
            resp(400, r#"{"error":{"status":400}}"#),
            resp(200, ""),
        ]);
        assert_eq!(
            set_saved(&|r| f.send(r), "TOK", URI, true),
            Ok(Placement::Body)
        );
        let seen = f.seen.borrow();
        assert_eq!(seen[1].1, "https://api.spotify.com/v1/me/library");
        assert_eq!(seen[1].3, format!(r#"{{"uris":["{URI}"]}}"#));
        assert!(seen[1]
            .2
            .contains(&("Content-Type".into(), "application/json".into())));
        drop(seen);
        // zly tvar skladby sa vobec neposle
        let f = Fake::new(vec![]);
        assert_eq!(
            set_saved(&|r| f.send(r), "TOK", "spotify:episode:x", true),
            Err(Error::Format)
        );
        assert_eq!(contains(&|r| f.send(r), "TOK", "x"), Err(Error::Format));
        assert!(f.seen.borrow().is_empty());
        let f = Fake::new(vec![resp(403, "")]);
        assert_eq!(
            set_saved(&|r| f.send(r), "TOK", URI, true),
            Err(Error::Forbidden)
        );
    }

    #[test]
    fn the_real_transport_refuses_other_hosts_and_a_token_for_accounts() {
        let r = |url: &str, auth: bool| Req {
            method: "GET",
            url: url.into(),
            headers: if auth {
                vec![("Authorization", "Bearer x".into())]
            } else {
                vec![]
            },
            body: None,
        };
        for (url, auth) in [
            ("https://evil.example/v1", true),
            ("https://evil.example/v1", false),
            ("https://accounts.spotify.com/api/token", true),
            ("https://api.spotify.com.evil.example/v1", true),
            ("http://api.spotify.com/v1", true),
        ] {
            assert_eq!(
                https(&r(url, auth)).unwrap_err(),
                "adresa mimo Spotify",
                "{url}"
            );
        }
    }

    #[test]
    fn the_like_is_shown_only_for_the_same_song() {
        let p = Playing {
            uri: URI.into(),
            name: "Don't Stop Me Now - Remastered 2011".into(),
            artists: vec!["Queen".into()],
            is_playing: true,
        };
        assert!(same_track(
            &p,
            "Don’t Stop Me Now – Remastered 2011",
            "Queen"
        ));
        assert!(same_track(&p, "don't stop me now - remastered 2011", ""));
        assert!(same_track(
            &p,
            "Don't Stop Me Now - Remastered 2011",
            "Queen, David Bowie"
        ));
        assert!(!same_track(&p, "Bohemian Rhapsody", "Queen"));
        assert!(!same_track(
            &p,
            "Don't Stop Me Now - Remastered 2011",
            "ABBA"
        ));
        assert!(!same_track(&p, "", "Queen"));
    }
}
