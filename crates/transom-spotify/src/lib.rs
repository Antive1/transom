//! Tlacidlo "Like" pre Spotify cez Web API.
//!
//! * [`auth`]: prihlasenie PKCE bez tajneho kluca (prehliadac -> `http://127.0.0.1:43117/callback`).
//! * [`api`]: tokeny, stav prehravaca a hlasitost (`/me/player`), Liked Songs (`/me/library`).
//! * [`store`]: tokeny zasifrovane DPAPI mimo `config.json`.
//! * [`Session`]: volania s automatickou obnovou pristupoveho tokenu (a ulozenim noveho).
//!
//! Tokeny sa nikdy nelogue ani nevypisuju (`Tokens` ma vlastny `Debug`).
pub mod api;
pub mod auth;
pub mod store;

pub use api::{Error, Placement, Playback, Playing, Tokens};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// Aktualny cas v Unix sekundach.
pub fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// Token sa obnovi uz tolko sekund pred koncom platnosti.
const REFRESH_MARGIN_S: i64 = 120;

/// Stav pripojenia pre nastavenia.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    NotConnected,
    /// Pripojene s tymto Client ID.
    Connected(String),
    /// Ulozene prihlasenie sa neda precitat (iny pouzivatel, poskodeny subor): pripojit znova.
    Broken,
}

/// Stav podla suboru (bez siete).
pub fn status(path: &Path) -> Status {
    match store::load(path) {
        Ok(Some(t)) => Status::Connected(t.client_id),
        Ok(None) => Status::NotConnected,
        Err(_) => Status::Broken,
    }
}

/// Volania Spotify nad ulozenym prihlasenim. Kazde volanie si tokeny precita zo suboru (male, rychle), takze nove
/// pripojenie z nastaveni sa prejavi hned a obnoveny token sa hned ulozi.
pub struct Session<'a> {
    pub send: api::Send<'a>,
    pub path: PathBuf,
}

impl Session<'_> {
    fn renew(&self, t: &Tokens, now: i64) -> Result<Tokens, Error> {
        let fresh = api::refresh(self.send, t, now)?;
        // medzitym odpojene (nastavenia subor zmazali) alebo pripojene znova: neprepisat
        match store::load(&self.path) {
            Ok(Some(cur)) if cur.refresh == t.refresh => {}
            Ok(None) => return Err(Error::NotConnected),
            _ => return Ok(fresh),
        }
        // obnovovaci token sa mohol zmenit: bez ulozenia by sa nabuduce uz neprihlasilo
        store::save(&self.path, &fresh).map_err(|_| Error::Format)?;
        Ok(fresh)
    }

    fn with_access<T>(&self, now: i64, f: impl Fn(&str) -> Result<T, Error>) -> Result<T, Error> {
        let mut t = store::load(&self.path)
            .map_err(|_| Error::Reconnect)?
            .ok_or(Error::NotConnected)?;
        let mut renewed = false;
        if t.expires_at - REFRESH_MARGIN_S <= now {
            t = self.renew(&t, now)?;
            renewed = true;
        }
        match f(&t.access) {
            // "pripojit znova" len pri invalid_grant z obnovy; dalsie 401 je prechodna chyba
            Err(Error::Unauthorized) if !renewed => {
                t = self.renew(&t, now)?;
                f(&t.access)
            }
            r => r,
        }
    }

    /// Stav prehravaca: co hra a hlasitost (`None` = ziadne aktivne zariadenie).
    pub fn playback(&self, now: i64) -> Result<Option<Playback>, Error> {
        self.with_access(now, |a| api::player(self.send, a))
    }

    /// Hlasitost v Spotify (0..=100) na zariadeni, ktore hra.
    pub fn set_volume(&self, percent: u8, now: i64) -> Result<(), Error> {
        self.with_access(now, |a| api::set_volume(self.send, a, percent))
    }

    /// Zapne / vypne nahodne poradie (shuffle).
    pub fn set_shuffle(&self, on: bool, now: i64) -> Result<(), Error> {
        self.with_access(now, |a| api::set_shuffle(self.send, a, on))
    }

    /// Je skladba v Liked Songs?
    pub fn is_saved(&self, uri: &str, now: i64) -> Result<bool, Error> {
        self.with_access(now, |a| api::contains(self.send, a, uri))
    }

    /// Prida / odoberie skladbu z Liked Songs.
    pub fn set_saved(&self, uri: &str, save: bool, now: i64) -> Result<Placement, Error> {
        self.with_access(now, |a| api::set_saved(self.send, a, uri, save))
    }
}

/// Preco sa pripojenie nepodarilo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectError {
    /// Client ID nema spravny tvar.
    BadClientId,
    /// Prehliadac sa nepodarilo otvorit.
    Browser,
    Wait(auth::WaitError),
    Api(Error),
    /// Prihlasenie sa nepodarilo ulozit.
    Storage,
}

/// Cele pripojenie: lokalny posluchac, prehliadac s prihlasenim, vymena kodu za tokeny a ich ulozenie. Blokuje (najviac
/// `timeout`), takze patri do vlakna; `cancel` ho zrusi. `page` je HTML, ktore uvidi pouzivatel v prehliadaci po navrate.
pub fn connect(
    client_id: &str,
    send: api::Send,
    path: &Path,
    open_browser: &dyn Fn(&str) -> bool,
    cancel: &AtomicBool,
    timeout: Duration,
    page: &str,
) -> Result<(), ConnectError> {
    let id = auth::client_id(client_id).ok_or(ConnectError::BadClientId)?;
    let (verifier, state) = auth::new_secrets().map_err(|_| ConnectError::Storage)?;
    let challenge = auth::challenge(&verifier).ok_or(ConnectError::Storage)?;
    let listener = auth::Listener::bind().map_err(ConnectError::Wait)?;
    if !open_browser(&auth::authorize_url(&id, &challenge, &state)) {
        return Err(ConnectError::Browser);
    }
    let code = listener
        .wait(&state, timeout, cancel, page)
        .map_err(ConnectError::Wait)?;
    drop(listener);
    let t = api::exchange(send, &id, &code, &verifier, unix_now()).map_err(ConnectError::Api)?;
    store::save(path, &t).map_err(|_| ConnectError::Storage)
}

/// Odpoji (zmaze ulozene prihlasenie).
pub fn disconnect(path: &Path) -> Result<(), String> {
    store::forget(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use api::{Req, Response};
    use std::cell::RefCell;

    fn resp(status: u16, body: &str) -> Response {
        Response {
            status,
            body: body.as_bytes().to_vec(),
            retry_after: None,
        }
    }

    struct Fake {
        urls: RefCell<Vec<String>>,
        replies: RefCell<Vec<Response>>,
    }

    impl Fake {
        fn new(r: Vec<Response>) -> Fake {
            Fake {
                urls: RefCell::new(Vec::new()),
                replies: RefCell::new(r.into_iter().rev().collect()),
            }
        }
        fn send(&self, r: &Req) -> Result<Response, String> {
            let auth = r
                .headers
                .iter()
                .find(|(n, _)| *n == "Authorization")
                .map(|(_, v)| v.clone())
                .unwrap_or_default();
            self.urls
                .borrow_mut()
                .push(format!("{} {} {auth}", r.method, r.url));
            self.replies
                .borrow_mut()
                .pop()
                .ok_or_else(|| "bez odpovede".into())
        }
    }

    fn tmp(name: &str) -> PathBuf {
        std::env::temp_dir()
            .join(format!("transom-spotify-{name}-{}", std::process::id()))
            .join("spotify-auth.bin")
    }

    fn tokens(expires_at: i64) -> Tokens {
        Tokens {
            client_id: "0123456789abcdef0123456789abcdef".into(),
            access: "OLD".into(),
            refresh: "R0".into(),
            expires_at,
        }
    }

    const URI: &str = "spotify:track:4uLU6hMCjMI75M1A2tKUQC";

    #[test]
    fn the_session_refreshes_an_expiring_token_and_keeps_the_rotated_one() {
        let p = tmp("refresh");
        let f = Fake::new(vec![]);
        let s = Session {
            send: &|r| f.send(r),
            path: p.clone(),
        };
        assert_eq!(s.is_saved(URI, 1000), Err(Error::NotConnected));
        assert_eq!(status(&p), Status::NotConnected);
        // platny token: ziadna obnova
        store::save(&p, &tokens(10_000)).unwrap();
        assert_eq!(
            status(&p),
            Status::Connected("0123456789abcdef0123456789abcdef".into())
        );
        let f = Fake::new(vec![resp(200, "[true]")]);
        let s = Session {
            send: &|r| f.send(r),
            path: p.clone(),
        };
        assert_eq!(s.is_saved(URI, 1000), Ok(true));
        assert_eq!(f.urls.borrow().len(), 1);
        assert!(f.urls.borrow()[0].ends_with("Bearer OLD"));
        // konciaci token: obnova, novy obnovovaci token sa ulozi
        let f = Fake::new(vec![
            resp(
                200,
                r#"{"access_token":"NEW","expires_in":3600,"refresh_token":"R1"}"#,
            ),
            resp(200, "[false]"),
        ]);
        let s = Session {
            send: &|r| f.send(r),
            path: p.clone(),
        };
        assert_eq!(s.is_saved(URI, 9_950), Ok(false));
        assert!(f.urls.borrow()[0].starts_with("POST https://accounts.spotify.com/api/token "));
        assert!(f.urls.borrow()[1].ends_with("Bearer NEW"));
        let saved = store::load(&p).unwrap().unwrap();
        assert_eq!(
            (
                saved.access.as_str(),
                saved.refresh.as_str(),
                saved.expires_at
            ),
            ("NEW", "R1", 13_550)
        );
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }

    #[test]
    fn a_rejected_token_is_renewed_once_then_the_user_must_reconnect() {
        let p = tmp("reject");
        store::save(&p, &tokens(10_000)).unwrap();
        // 401 -> obnova -> zopakovanie
        let f = Fake::new(vec![
            resp(401, ""),
            resp(200, r#"{"access_token":"NEW","expires_in":3600}"#),
            resp(204, ""),
        ]);
        let s = Session {
            send: &|r| f.send(r),
            path: p.clone(),
        };
        assert_eq!(s.set_saved(URI, true, 1000), Ok(Placement::Query));
        assert_eq!(f.urls.borrow().len(), 3);
        assert_eq!(store::load(&p).unwrap().unwrap().refresh, "R0");
        // aj novy token odmietnuty -> prechodna chyba (nie "pripojit znova")
        let f = Fake::new(vec![
            resp(401, ""),
            resp(200, r#"{"access_token":"NEWER","expires_in":3600}"#),
            resp(401, ""),
        ]);
        let s = Session {
            send: &|r| f.send(r),
            path: p.clone(),
        };
        assert_eq!(s.playback(1000), Err(Error::Unauthorized));
        // odvolane prihlasenie
        let f = Fake::new(vec![resp(400, r#"{"error":"invalid_grant"}"#)]);
        let s = Session {
            send: &|r| f.send(r),
            path: p.clone(),
        };
        assert_eq!(s.playback(1_000_000), Err(Error::Reconnect));
        // odpojene pocas obnovy: subor sa znova nevytvori
        let f = Fake::new(vec![resp(200, r#"{"access_token":"N","expires_in":3600}"#)]);
        let gone = p.clone();
        let s2 = Session {
            send: &|r| {
                let _ = disconnect(&gone);
                f.send(r)
            },
            path: p.clone(),
        };
        assert_eq!(s2.playback(1_000_000), Err(Error::NotConnected));
        assert_eq!(status(&p), Status::NotConnected);
        // poskodeny subor
        std::fs::write(&p, b"x").unwrap();
        assert_eq!(status(&p), Status::Broken);
        assert_eq!(s.playback(1000), Err(Error::Reconnect));
        disconnect(&p).unwrap();
        assert_eq!(status(&p), Status::NotConnected);
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }

    #[test]
    fn connect_refuses_a_bad_client_id_and_a_browser_that_does_not_open() {
        let p = tmp("connect");
        let f = Fake::new(vec![]);
        let no = AtomicBool::new(false);
        assert_eq!(
            connect(
                "nope",
                &|r| f.send(r),
                &p,
                &|_| true,
                &no,
                Duration::from_secs(1),
                ""
            ),
            Err(ConnectError::BadClientId)
        );
        let opened = RefCell::new(String::new());
        let r = connect(
            "0123456789abcdef0123456789abcdef",
            &|r| f.send(r),
            &p,
            &|u| {
                *opened.borrow_mut() = u.to_string();
                false
            },
            &no,
            Duration::from_secs(1),
            "",
        );
        // port moze byt obsadeny inym testom; inak sa prehliadac "neotvori"
        if r != Err(ConnectError::Wait(auth::WaitError::Busy)) {
            assert_eq!(r, Err(ConnectError::Browser));
            assert!(opened
                .borrow()
                .starts_with("https://accounts.spotify.com/authorize?"));
        }
        assert!(f.urls.borrow().is_empty());
        assert_eq!(status(&p), Status::NotConnected);
    }
}
