//! Skusobny nastroj pripojenia Spotify (bez okna nastaveni): `spotify_probe <Client ID>`.
//!
//! Otvori prihlasenie v prehliadaci, zisti co hra a ci je to v Liked Songs; nelajknutu skladbu raz prida a hned odoberie
//! (lajknutu nechá tak); hlasitost a shuffle nastavi na tu istu hodnotu (overi prikazy, nic nezmeni). Vypise len nazov skladby a vysledky - **nikdy tokeny**. Prihlasenie sa ulozi do docasneho priecinka a na
//! konci sa zmaze (`--keep` ho necha).
use std::sync::atomic::AtomicBool;
use std::time::Duration;
use transom_spotify::{api, connect, unix_now, Session};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(id) = args.iter().find(|a| !a.starts_with("--")) else {
        eprintln!("pouzitie: spotify_probe <Client ID> [--keep]");
        std::process::exit(2);
    };
    let keep = args.iter().any(|a| a == "--keep");
    let path = std::env::temp_dir()
        .join("transom-spotify-probe")
        .join("spotify-auth.bin");
    let send = |r: &api::Req| api::https(r);
    let cancel = AtomicBool::new(false);
    println!("Otvaram prihlasenie v prehliadaci (cakam 3 minuty)...");
    let page = "<!doctype html><meta charset=utf-8><title>transom</title><p style=\"font:16px Segoe UI\">Hotovo, toto okno mozete zavriet.</p>";
    if let Err(e) = connect(
        id,
        &send,
        &path,
        &|u| transom_platform::shellops::open_target(u),
        &cancel,
        Duration::from_secs(180),
        page,
    ) {
        println!("Pripojenie zlyhalo: {e:?}");
        std::process::exit(1);
    }
    println!("Pripojene.");
    let s = Session {
        send: &send,
        path: path.clone(),
    };
    let mut pb = None;
    for i in 0..10 {
        match s.playback(unix_now()) {
            Ok(Some(p)) if p.track.is_some() => {
                pb = Some(p);
                break;
            }
            Ok(_) if i == 0 => println!("Nic nehra - pusti skladbu v Spotify (skusam 30 s)..."),
            Ok(_) => {}
            Err(e) => {
                println!("Stav prehravaca: chyba {e:?}");
                break;
            }
        }
        std::thread::sleep(Duration::from_secs(3));
    }
    if let Some(pb) = pb {
        let p = pb.track.clone().unwrap_or_else(|| unreachable!());
        println!(
            "Hra: {} - {} (prehrava sa: {}, hlasitost: {:?}, shuffle: {})",
            p.name,
            p.artists.join(", "),
            p.is_playing,
            pb.volume,
            pb.shuffle
        );
        match s.is_saved(&p.uri, unix_now()) {
            // uz lajknutu skladbu nechat tak (odobratie a pridanie by zmenilo jej datum a poradie v Liked Songs)
            Ok(true) => println!(
                "V Liked Songs: true - skladba sa nemeni (pre skusku pridania pusti nelajknutu)"
            ),
            Ok(false) => {
                println!("V Liked Songs: false");
                println!("Pridat: {:?}", s.set_saved(&p.uri, true, unix_now()));
                println!("Teraz v Liked Songs: {:?}", s.is_saved(&p.uri, unix_now()));
                println!("Odobrat: {:?}", s.set_saved(&p.uri, false, unix_now()));
                println!(
                    "Na konci v Liked Songs: {:?} (ma byt false)",
                    s.is_saved(&p.uri, unix_now())
                );
            }
            Err(e) => println!("V Liked Songs: chyba {e:?}"),
        }
        // hlasitost a shuffle: nastavi sa ta ista hodnota (nic sa nezmeni), overi sa len prikaz
        if let Some(v) = pb.volume {
            println!("Hlasitost {v} %: {:?}", s.set_volume(v, unix_now()));
        }
        println!(
            "Shuffle {}: {:?}",
            pb.shuffle,
            s.set_shuffle(pb.shuffle, unix_now())
        );
    }
    if keep {
        println!("Prihlasenie ostava v {}", path.display());
    } else {
        let _ = transom_spotify::disconnect(&path);
        println!("Prihlasenie zmazane.");
    }
}
