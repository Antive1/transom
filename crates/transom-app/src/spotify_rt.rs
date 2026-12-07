//! Spotify v prehravaci: srdce (Liked Songs) a hlasitost v Spotify cez Web API.
//!
//! Jedno vlakno vlastni **vsetky** volania (ziadne dve obnovy tokenu naraz). Hlavne vlakno len posiela prikazy a cita
//! snimku; po kazdej zmene vlakno zavola `notify` (prekreslit prehravac). Volania len ked je prehravac otvoreny:
//! pri otvoreni a pri zmene skladby (`sync`), pri kliknuti na srdce a pri posune hlasitosti. Ziadne pravidelne
//! dopytovanie. Tokeny ani odpovede sa nelogue.
use std::collections::VecDeque;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use transom_spotify::{api, Error, Session};

/// Stav pre jednu skladbu prehravaca vo Windows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snap {
    /// (nazov, interpret) skladby z Windows, ku ktorej patria ostatne udaje.
    pub track: (String, String),
    /// Ta ista skladba v Spotify (`spotify:track:...`); `None` = nezistene, ina skladba alebo sa neda lajknut.
    pub uri: Option<String>,
    pub liked: Option<bool>,
    /// Hlasitost v Spotify 0..=100.
    pub volume: Option<u8>,
}

enum Cmd {
    Sync(String, String),
    Like { uri: String, save: bool },
    Volume(u8),
}

pub struct SpotifyRt {
    tx: Sender<Cmd>,
    snap: Arc<Mutex<Snap>>,
}

/// Po nastaveni hlasitosti sa tolko casu neprebera hlasitost zo servera (inak by jazdec odskocil spat).
const VOLUME_HOLD: Duration = Duration::from_secs(2);
/// Zlucenie posunov hlasitosti pocas tahania.
const VOLUME_STEP: Duration = Duration::from_millis(250);
/// Spotify sa o novej skladbe dozvie neskor nez Windows: tolko pokusov po 1 s.
const SYNC_TRIES: u32 = 4;

impl SpotifyRt {
    pub fn start(notify: Arc<dyn Fn() + Send + Sync>) -> SpotifyRt {
        let (tx, rx) = mpsc::channel();
        let snap = Arc::new(Mutex::new(Snap::default()));
        let shared = snap.clone();
        let _ = std::thread::Builder::new()
            .name("transom-spotify".into())
            .spawn(move || run(rx, shared, notify));
        SpotifyRt { tx, snap }
    }

    pub fn snapshot(&self) -> Snap {
        self.snap.lock().map(|g| g.clone()).unwrap_or_default()
    }

    /// Zistit stav pre skladbu (pri otvoreni prehravaca a pri zmene skladby). Pri tej istej skladbe ostava zobrazeny
    /// doterajsi stav, kym nepride novy (srdce neblikne); hlasitost zariadenia ostava vzdy (skladba ju nemeni).
    pub fn sync(&self, title: &str, artist: &str) {
        if let Ok(mut g) = self.snap.lock() {
            let track = (title.to_string(), artist.to_string());
            if g.track != track {
                g.track = track;
                g.uri = None;
                g.liked = None;
            }
        }
        let _ = self
            .tx
            .send(Cmd::Sync(title.to_string(), artist.to_string()));
    }

    /// Prepnut srdce aktualnej skladby (hned sa ukaze, pri chybe sa vrati).
    pub fn toggle_like(&self) -> Option<bool> {
        let mut g = self.snap.lock().ok()?;
        let (uri, liked) = (g.uri.clone()?, g.liked?);
        g.liked = Some(!liked);
        let _ = self.tx.send(Cmd::Like { uri, save: !liked });
        Some(!liked)
    }

    /// Nova hlasitost v Spotify (hned sa ukaze; vlakno posle poslednu hodnotu najviac raz za 250 ms).
    pub fn set_volume(&self, percent: u8) {
        if let Ok(mut g) = self.snap.lock() {
            g.volume = Some(percent.min(100));
        }
        let _ = self.tx.send(Cmd::Volume(percent.min(100)));
    }
}

/// Davka prikazov zlucena na to podstatne: posledna skladba, posledna hlasitost, posledny stav srdca pre kazdu skladbu.
#[derive(Default)]
struct Batch {
    sync: Option<(String, String)>,
    volume: Option<u8>,
    likes: Vec<(String, bool)>,
}

impl Batch {
    fn add(&mut self, c: Cmd) {
        match c {
            Cmd::Sync(t, a) => self.sync = Some((t, a)),
            Cmd::Volume(v) => self.volume = Some(v),
            Cmd::Like { uri, save } => {
                self.likes.retain(|(u, _)| *u != uri);
                self.likes.push((uri, save));
            }
        }
    }
}

struct Worker<'a> {
    session: Session<'a>,
    snap: Arc<Mutex<Snap>>,
    /// Do kedy Spotify odmieta poziadavky (429 `Retry-After`).
    blocked_until: Option<Instant>,
    volume_set_at: Option<Instant>,
    /// Spotify hlasitost odmietol (403, napr. zariadenie ju nedovoli): prehravac ostane pri mixeri Windows.
    volume_forbidden: bool,
    /// Prikazy, ktore prisli pocas cakania medzi pokusmi.
    pending: VecDeque<Cmd>,
}

fn run(rx: Receiver<Cmd>, snap: Arc<Mutex<Snap>>, notify: Arc<dyn Fn() + Send + Sync>) {
    let send = |r: &api::Req| api::https(r);
    let mut w = Worker {
        session: Session {
            send: &send,
            path: transom_spotify::store::default_path(),
        },
        snap,
        blocked_until: None,
        volume_set_at: None,
        volume_forbidden: false,
        pending: VecDeque::new(),
    };
    loop {
        let first = match w.pending.pop_front() {
            Some(c) => c,
            None => match rx.recv() {
                Ok(c) => c,
                Err(_) => return,
            },
        };
        let mut b = Batch::default();
        b.add(first);
        while let Some(c) = w.pending.pop_front() {
            b.add(c);
        }
        while let Ok(c) = rx.try_recv() {
            b.add(c);
        }
        w.batch(b, &rx);
        notify();
    }
}

impl Worker<'_> {
    fn blocked(&self) -> bool {
        self.blocked_until.is_some_and(|t| Instant::now() < t)
    }

    fn update(&self, f: impl FnOnce(&mut Snap)) {
        if let Ok(mut g) = self.snap.lock() {
            f(&mut g);
        }
    }

    /// Chyba volania: 429 = pauza; odpojene / pripojit znova = skryt srdce aj hlasitost.
    fn failed(&mut self, what: &str, e: &Error) {
        crate::log(&format!("spotify: {what} zlyhalo ({e:?})"));
        match e {
            Error::RateLimited(s) => {
                self.blocked_until = Some(Instant::now() + Duration::from_secs(*s));
            }
            Error::NotConnected | Error::Reconnect | Error::BadClient | Error::Forbidden => {
                self.update(|g| {
                    g.uri = None;
                    g.liked = None;
                    g.volume = None;
                });
            }
            _ => {}
        }
    }

    fn batch(&mut self, b: Batch, rx: &Receiver<Cmd>) {
        let now = transom_spotify::unix_now;
        for (uri, save) in b.likes {
            if self.blocked() {
                // neodoslane: vratit zobrazeny stav
                self.update(|g| {
                    if g.uri.as_deref() == Some(&uri) {
                        g.liked = Some(!save);
                    }
                });
                continue;
            }
            match self.session.set_saved(&uri, save, now()) {
                Ok(_) => crate::log(&format!("spotify: like = {save}")),
                Err(e) => {
                    self.update(|g| {
                        if g.uri.as_deref() == Some(&uri) {
                            g.liked = Some(!save);
                        }
                    });
                    self.failed("like", &e);
                }
            }
        }
        if let Some(v) = b.volume {
            if !self.blocked() {
                match self.session.set_volume(v, now()) {
                    Ok(()) => self.volume_set_at = Some(Instant::now()),
                    Err(e) => {
                        // posuvnik sa vrati k mixeru Windows (neukazovat hlasitost, ktoru Spotify neprijal); srdce ostava
                        crate::log(&format!("spotify: hlasitost zlyhala ({e:?})"));
                        match e {
                            Error::RateLimited(_) | Error::NotConnected | Error::Reconnect => {
                                self.failed("hlasitost", &e)
                            }
                            Error::Forbidden => self.volume_forbidden = true,
                            _ => {}
                        }
                        self.update(|g| g.volume = None);
                    }
                }
                // dalsie posuny pocas tahania sa zluca do jedneho
                std::thread::sleep(VOLUME_STEP);
            }
        }
        if let Some((title, artist)) = b.sync {
            self.sync(&title, &artist, rx);
        }
    }

    /// Najde v Spotify tu istu skladbu ako vo Windows; Spotify sa o zmene dozvie neskor, preto par pokusov.
    fn sync(&mut self, title: &str, artist: &str, rx: &Receiver<Cmd>) {
        let now = transom_spotify::unix_now;
        let same = |g: &Snap| g.track.0 == title && g.track.1 == artist;
        for attempt in 0..SYNC_TRIES {
            if self.blocked() {
                return;
            }
            if attempt > 0 {
                std::thread::sleep(Duration::from_secs(1));
                while let Ok(c) = rx.try_recv() {
                    self.pending.push_back(c);
                }
                // medzitym ina skladba: tento pokus nema zmysel
                if self.pending.iter().any(|c| matches!(c, Cmd::Sync(..))) {
                    return;
                }
            }
            let pb = match self.session.playback(now()) {
                Ok(pb) => pb,
                Err(e) => return self.failed("stav prehravaca", &e),
            };
            let Some(pb) = pb else {
                // ziadne aktivne zariadenie
                self.update(|g| {
                    if same(g) {
                        g.volume = None;
                    }
                });
                return;
            };
            let matched = pb
                .track
                .as_ref()
                .filter(|p| api::same_track(p, title, artist));
            let Some(p) = matched else {
                continue;
            };
            let liked = match self.session.is_saved(&p.uri, now()) {
                Ok(l) => Some(l),
                Err(e) => {
                    self.failed("kniznica", &e);
                    None
                }
            };
            let hold = self
                .volume_set_at
                .is_some_and(|t| t.elapsed() < VOLUME_HOLD);
            let forbidden = self.volume_forbidden;
            let uri = p.uri.clone();
            self.update(|g| {
                if same(g) {
                    g.uri = Some(uri);
                    g.liked = liked;
                    if forbidden {
                        g.volume = None;
                    } else if !hold {
                        g.volume = pb.volume;
                    }
                }
            });
            return;
        }
        // Spotify hra nieco ine (iny ucet, ine zariadenie): srdce ani hlasitost Spotify sa neukazu
        self.update(|g| {
            if same(g) {
                g.uri = None;
                g.liked = None;
                g.volume = None;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_batch_keeps_the_last_track_volume_and_like_per_song() {
        let mut b = Batch::default();
        b.add(Cmd::Volume(10));
        b.add(Cmd::Sync("A".into(), "x".into()));
        b.add(Cmd::Like {
            uri: "u1".into(),
            save: true,
        });
        b.add(Cmd::Volume(40));
        b.add(Cmd::Like {
            uri: "u2".into(),
            save: true,
        });
        b.add(Cmd::Like {
            uri: "u1".into(),
            save: false,
        });
        b.add(Cmd::Sync("B".into(), "y".into()));
        assert_eq!(b.volume, Some(40));
        assert_eq!(b.sync, Some(("B".into(), "y".into())));
        assert_eq!(b.likes, vec![("u2".into(), true), ("u1".into(), false)]);
    }

    #[test]
    fn the_heart_flips_at_once_only_for_a_known_song() {
        let (tx, _rx) = mpsc::channel();
        let rt = SpotifyRt {
            tx,
            snap: Arc::new(Mutex::new(Snap::default())),
        };
        rt.sync("Song", "Artist");
        assert_eq!(rt.toggle_like(), None, "skladba este nie je zistena");
        if let Ok(mut g) = rt.snap.lock() {
            g.uri = Some("spotify:track:4uLU6hMCjMI75M1A2tKUQC".into());
            g.liked = Some(false);
        }
        assert_eq!(rt.toggle_like(), Some(true));
        assert_eq!(rt.snapshot().liked, Some(true));
        rt.set_volume(150);
        assert_eq!(rt.snapshot().volume, Some(100));
        // ta ista skladba znova (napr. znova otvoreny prehravac): srdce ostava, kym nepride novy stav
        rt.sync("Song", "Artist");
        assert_eq!(rt.snapshot().liked, Some(true));
        // nova skladba: srdce sa skryje, hlasitost zariadenia ostava
        rt.sync("Other", "Artist");
        let s = rt.snapshot();
        assert_eq!((s.uri, s.liked, s.volume), (None, None, Some(100)));
    }
}
