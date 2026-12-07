//! Stranka "Media": posuvny nazov skladby (zap/vyp, smer, rychlost, pri pozastaveni) so zivym nahladom a pripojenie
//! Spotify (srdce a hlasitost v prehravaci).
use super::*;
use transom_core::marquee;

/// Ukazkovy dlhy nazov (v jazyku aplikacie), ktory sa v nahlade nezmesti.
const PREVIEW_W_LP: i32 = 330;

/// Animacie vo Windows (`SPI_GETCLIENTAREAANIMATION`). V testoch pevna hodnota z `TEST_ANIMATIONS` (predvolene zapnute),
/// aby vykreslenie nezaviselo od nastavenia stroja (runner GitHubu ma animacie vypnute).
pub(crate) fn animations_enabled() -> bool {
    #[cfg(test)]
    {
        TEST_ANIMATIONS.with(std::cell::Cell::get)
    }
    #[cfg(not(test))]
    {
        transom_platform::system::animations_enabled()
    }
}

#[cfg(test)]
thread_local! {
    /// Nastavenie animacii pre testy na tomto vlakne.
    pub(crate) static TEST_ANIMATIONS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

impl Ui {
    pub(crate) fn paint_media(&mut self, p: &mut dyn Painter, x0: i32, y: i32, w: i32) {
        let th = self.theme;
        let s = p.scale();
        let px = |v: i32| (v as f32 * s).round() as i32;
        let mut y = self.title(p, x0, y, w, "med.title");
        y = self.paragraph(p, x0, y, w, &t("med.help"), 12.0, th.muted) + px(12);
        y = self.card_begin(s, y);

        // zivy nahlad: tlacidlo, obal a nazov v rovnakom oramovani ako v lište; text sa posuva podla nastaveni
        let box_r = Rect::new(x0, y, px(PREVIEW_W_LP), px(36));
        p.fill_round_rect(box_r, px(design::radius::CONTROL), th.background);
        p.draw_text(
            &t("med.preview"),
            Rect::new(box_r.x + box_r.w + px(12), y, w - box_r.w - px(12), box_r.h),
            &Ty::Caption.style(th.muted, HAlign::Left),
        );
        let text = t("med.preview_text");
        let st = style(12.0, false, th.foreground, HAlign::Left);
        let clip = Rect::new(box_r.x + px(36), y, box_r.w - px(48), box_r.h);
        let text_w = p.measure_text(&text, &st).w;
        let ov = marquee::overflow_px(text_w, clip.w);
        let m = &self.cfg.media;
        let policy = marquee::Policy {
            enabled: m.marquee,
            reduced_motion: !animations_enabled(),
            playing: true,
            scroll_when_paused: false,
        };
        // vykreslenie play ikony (vektorova) vlavo
        p.draw_text(
            "\u{E768}",
            Rect::new(box_r.x, y, px(32), box_r.h),
            &icon_style(th.foreground),
        );
        if policy.animates(ov) {
            let f = marquee::frame(
                self.anim_start.elapsed().as_millis() as u64,
                ov,
                &marquee::Params::new(
                    m.speed().lp_per_s() * s,
                    m.direction() == transom_config::MarqueeDirection::Rtl,
                ),
            );
            p.draw_text_scrolled(&text, clip, &st, f.offset_px);
        } else {
            // bez posuvania (vypnute posuvanie alebo animacie vo Windows) sa dlhy nazov skrati s "…" ako v liste
            let short = transom_render::scene::elide(p, &text, &st, clip.w);
            p.draw_text(&short, clip, &st);
        }
        y += px(36);
        y = self.card_end(s, x0, w, y);
        y = self.card_begin(s, y);

        let m = self.cfg.media.clone();
        let lw = px(crate::CHOICE_LABEL_LP);
        use transom_config::{MarqueeDirection as D, MarqueeSpeed as S};
        y += self.choice_row(
            p,
            Rect::new(x0, y, w, 0),
            lw,
            &t("med.enable"),
            vec![
                (t("opt.yes"), Hit::MarqueeOn(true), m.marquee),
                (t("opt.no"), Hit::MarqueeOn(false), !m.marquee),
            ],
        );
        y += self.choice_row(
            p,
            Rect::new(x0, y, w, 0),
            lw,
            &t("med.direction"),
            vec![
                (
                    t("med.dir_ltr"),
                    Hit::MarqueeDir("ltr"),
                    m.direction() == D::Ltr,
                ),
                (
                    t("med.dir_rtl"),
                    Hit::MarqueeDir("rtl"),
                    m.direction() == D::Rtl,
                ),
            ],
        );
        y += self.choice_row(
            p,
            Rect::new(x0, y, w, 0),
            lw,
            &t("med.speed"),
            vec![
                (
                    t("med.slow"),
                    Hit::MarqueeSpeed("slow"),
                    m.speed() == S::Slow,
                ),
                (
                    t("med.normal"),
                    Hit::MarqueeSpeed("normal"),
                    m.speed() == S::Normal,
                ),
                (
                    t("med.fast"),
                    Hit::MarqueeSpeed("fast"),
                    m.speed() == S::Fast,
                ),
            ],
        );
        y += self.choice_row(
            p,
            Rect::new(x0, y, w, 0),
            lw,
            &t("med.paused"),
            vec![
                (
                    t("med.paused_still"),
                    Hit::MarqueePaused(false),
                    !m.marquee_paused,
                ),
                (
                    t("med.paused_scroll"),
                    Hit::MarqueePaused(true),
                    m.marquee_paused,
                ),
            ],
        );
        y += px(4);
        let anim = animations_enabled();
        y = self.paragraph_b(
            p,
            x0,
            y,
            w,
            &t(if anim { "med.anim_on" } else { "med.anim_off" }),
            12.0,
            !anim,
            if anim { th.muted } else { th.foreground },
        ) + px(design::PARAGRAPH_GAP_LP);
        y = self.notes(p, x0, y, w, &["med.note1", "med.note2", "med.note3"]);
        let y = self.card_end(s, x0, w, y);
        self.paint_spotify_card(p, x0, y, w);
    }

    /// Ma bezat casovac animacie nahladu? (len na stranke Media, ak je posuv zapnuty)
    pub(crate) fn preview_animates(&self) -> bool {
        self.page == Page::Media && self.cfg.media.marquee
    }
}

/// Spotify (srdce a hlasitost v prehravaci): stav pripojenia na stranke Media.
#[derive(Default)]
pub(crate) struct SpotUi {
    /// Stav podla suboru s prihlasenim (`None` = este nezisteny; precita sa pri kresleni a po akcii).
    pub(crate) status: Option<transom_spotify::Status>,
    /// Prebieha pripojenie (caka sa na prehliadac).
    pub(crate) busy: bool,
    pub(crate) msg: Option<String>,
    /// Zrusenie cakania na prehliadac (tlacidlo Zrusit).
    pub(crate) cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// Client ID, s ktorym sa ma po kliknuti spustit pripojenie (vlakno spusti okno, ktore pozna svoj HWND).
    pub(crate) start: Option<String>,
}

/// Stranka, ktoru uvidi pouzivatel v prehliadaci po povoleni pristupu (text v jazyku aplikacie).
pub(crate) fn browser_page() -> String {
    let text = t("spot.browser_done")
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        "<!doctype html><meta charset=utf-8><title>transom</title><body style=\"font:16px 'Segoe UI',sans-serif;margin:40px\"><p>{text}</p>"
    )
}

/// Text vysledku pripojenia (`None` = bez spravy: uspech je vidno zo stavu, zrusenie nic nehlasi).
pub(crate) fn connect_message(r: &Result<(), transom_spotify::ConnectError>) -> Option<String> {
    use transom_spotify::auth::WaitError as W;
    use transom_spotify::{ConnectError as C, Error as E};
    Some(match r {
        Ok(()) | Err(C::Wait(W::Cancelled)) => return None,
        Err(C::BadClientId) => t("spot.bad_id"),
        Err(C::Browser) => t("spot.browser_fail"),
        Err(C::Wait(W::Busy)) => t("spot.busy_port"),
        Err(C::Wait(W::Denied)) => t("spot.denied"),
        Err(C::Wait(W::Timeout)) => tf("spot.timeout", &[transom_spotify::auth::REDIRECT_URI]),
        Err(C::Wait(W::Failed(code))) => tf("spot.failed", &[code]),
        Err(C::Wait(W::Io(e))) => tf("spot.failed", &[e]),
        Err(C::Api(E::BadClient)) => t("spot.bad_client"),
        Err(C::Api(E::Net(_))) => t("spot.net"),
        Err(C::Api(e)) => tf("spot.failed", &[&format!("{e:?}")]),
        Err(C::Storage) => tf("spot.failed", &["storage"]),
    })
}

impl Ui {
    /// Karta Spotify: kroky nastavenia vlastnej aplikacie, pripojenie / odpojenie, stav a sukromie.
    pub(crate) fn paint_spotify_card(
        &mut self,
        p: &mut dyn Painter,
        x0: i32,
        y: i32,
        w: i32,
    ) -> i32 {
        let th = self.theme;
        let s = p.scale();
        let px = |v: i32| (v as f32 * s).round() as i32;
        let status = self
            .spot
            .status
            .get_or_insert_with(|| transom_spotify::status(&transom_spotify::store::default_path()))
            .clone();
        let mut y = self.card_begin(s, y);
        y = self.section(p, x0, y, w, "Spotify");
        y = self.notes(p, x0, y, w, &["spot.help"]) + px(4);
        if let transom_spotify::Status::Connected(_) = status {
            y = self.paragraph(p, x0, y, w, &t("spot.connected"), 12.0, th.foreground) + px(8);
            y = self.flow_buttons(
                p,
                x0,
                y,
                w,
                vec![(t("spot.disconnect"), Hit::SpotDisconnect, false)],
            );
        } else {
            if status == transom_spotify::Status::Broken {
                y = self.paragraph(p, x0, y, w, &t("spot.broken"), 12.0, th.foreground) + px(8);
            }
            y = self.notes(p, x0, y, w, &["spot.step1", "spot.step2", "spot.step3"]) + px(6);
            y = self.paragraph(
                p,
                x0,
                y,
                w,
                transom_spotify::auth::REDIRECT_URI,
                12.0,
                th.foreground,
            ) + px(8);
            y = self.flow_buttons(
                p,
                x0,
                y,
                w,
                vec![
                    (t("spot.dashboard"), Hit::SpotDashboard, false),
                    (t("spot.copy_redirect"), Hit::SpotCopyRedirect, false),
                ],
            );
            let main = if self.spot.busy {
                (t("spot.cancel"), Hit::SpotCancel, false)
            } else {
                (t("spot.connect"), Hit::SpotConnect, false)
            };
            y = self.flow_buttons(p, x0, y, w, vec![main]);
        }
        if let Some(m) = self.spot.msg.clone() {
            y = self.paragraph(p, x0, y, w, &m, 12.0, th.foreground) + px(design::PARAGRAPH_GAP_LP);
        }
        y = self.notes(p, x0, y, w, &["spot.premium", "spot.privacy"]);
        self.card_end(s, x0, w, y)
    }

    /// Klik na "Vlozit Client ID a pripojit": Client ID zo schranky; pripojenie spusti okno (vlakno).
    pub(crate) fn spot_connect_click(&mut self) {
        if self.spot.busy {
            return;
        }
        let text = transom_platform::clipboard::read_text().unwrap_or_default();
        match transom_spotify::auth::client_id(&text) {
            Some(id) => {
                self.spot.start = Some(id);
                self.spot.busy = true;
                self.spot.msg = Some(t("spot.waiting"));
            }
            None => self.spot.msg = Some(t("spot.bad_id")),
        }
    }

    /// Vysledok pripojenia z vlakna.
    pub(crate) fn spot_connect_done(&mut self, r: Result<(), transom_spotify::ConnectError>) {
        self.spot.busy = false;
        self.spot.cancel = None;
        self.spot.status = None;
        self.spot.msg = connect_message(&r);
    }

    /// Odpojit: zmazat ulozene prihlasenie (lista srdce a hlasitost Spotify pri dalsom otvoreni prehravaca skryje).
    pub(crate) fn spot_disconnect(&mut self) {
        let ok = transom_spotify::disconnect(&transom_spotify::store::default_path()).is_ok();
        self.spot.status = None;
        self.spot.msg = Some(t(if ok {
            "spot.disconnected"
        } else {
            "spot.disconnect_fail"
        }));
    }
}

#[cfg(test)]
mod spot_tests {
    use super::*;
    use crate::a11y_tests::paint;
    use crate::archive_tests::Env;
    use transom_spotify::auth::WaitError as W;
    use transom_spotify::{ConnectError as C, Error as E};

    fn has(ui: &Ui, h: &Hit) -> bool {
        ui.all_hits.iter().any(|(_, x)| x == h)
    }

    #[test]
    fn the_spotify_card_offers_connect_or_disconnect_and_explains_results() {
        let e = Env::new("spotify-card");
        let mut ui = e.ui();
        ui.click(Hit::Nav(Page::Media));
        paint(&mut ui, 96);
        for h in [Hit::SpotDashboard, Hit::SpotCopyRedirect, Hit::SpotConnect] {
            assert!(has(&ui, &h), "{h:?}");
        }
        assert!(!has(&ui, &Hit::SpotDisconnect));
        // zly obsah schranky sa nespusti (ziadne vlakno), len vysvetlenie
        ui.spot.msg = None;
        ui.spot.start = None;
        let path = transom_spotify::store::default_path();
        assert!(
            path.starts_with(e.root.join("data")),
            "testy nesiahnu na skutocne data"
        );
        // pripojene: len Odpojit
        transom_spotify::store::save(
            &path,
            &transom_spotify::Tokens {
                client_id: "0123456789abcdef0123456789abcdef".into(),
                access: "a".into(),
                refresh: "r".into(),
                expires_at: 0,
            },
        )
        .unwrap();
        ui.spot.status = None;
        paint(&mut ui, 96);
        assert!(has(&ui, &Hit::SpotDisconnect) && !has(&ui, &Hit::SpotConnect));
        ui.click(Hit::SpotDisconnect);
        assert_eq!(
            transom_spotify::status(&path),
            transom_spotify::Status::NotConnected
        );
        assert_eq!(ui.spot.msg, Some(t("spot.disconnected")));
        paint(&mut ui, 96);
        assert!(has(&ui, &Hit::SpotConnect));
        // pocas cakania na prehliadac je namiesto Pripojit tlacidlo Zrusit
        ui.spot.busy = true;
        paint(&mut ui, 96);
        assert!(has(&ui, &Hit::SpotCancel) && !has(&ui, &Hit::SpotConnect));
        ui.spot_connect_done(Err(C::Wait(W::Timeout)));
        assert!(!ui.spot.busy);
        assert!(ui
            .spot
            .msg
            .as_deref()
            .unwrap()
            .contains("http://127.0.0.1:43117/callback"));
        // spravy vysledkov
        assert_eq!(connect_message(&Ok(())), None);
        assert_eq!(connect_message(&Err(C::Wait(W::Cancelled))), None);
        assert_eq!(
            connect_message(&Err(C::Wait(W::Busy))),
            Some(t("spot.busy_port"))
        );
        assert_eq!(
            connect_message(&Err(C::Api(E::BadClient))),
            Some(t("spot.bad_client"))
        );
        assert_eq!(
            connect_message(&Err(C::Api(E::Net("x".into())))),
            Some(t("spot.net"))
        );
        assert!(browser_page().contains("<p>Spotify is connected to transom."));
    }
}
