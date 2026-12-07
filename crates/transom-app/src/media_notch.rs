//! Vybezok s prehravanou hudbou: po prejdeni mysou nad mediami v liste sa pod nimi vysunie obal albumu, nazov,
//! interpret, priebeh skladby, ovladanie (spat, prehrat / pozastavit, dalej), hlasitost (v Spotify cez Web API, inak
//! zvukova relacia aplikacie v mixeri Windows) a srdce "Like" pre Spotify. Klik na obal aktivuje aplikaciu.
//! Cisty stav, kreslenie a vyhodnotenie mysi; okno je ten isty vybezok ako pri odlozenych suboroch.
use transom_core::item::{Action, ArtImage, Glyph};
use transom_core::media::{PlayState, Repeat, SessionInfo};
use transom_platform::appbar::PointerKind;
use transom_render::icons::MediaIcon;
use transom_render::{Color, Font, HAlign, Painter, Rect, TextStyle, Theme};

/// Vyska vybezku (lp).
pub const H_LP: i32 = 200;
const ART_LP: i32 = 64;
const PAD_LP: i32 = 18;
/// Vyska velkych tlacidiel, ich sirka a vzdialenost stredov.
const BTN_LP: i32 = 44;
const BTN_W_LP: i32 = 60;
const BTN_STEP_LP: i32 = 88;
/// Medzery: obal -> casova os, casova os -> tlacidla, tlacidla -> hlasitost.
const GAP_ART_LP: i32 = 14;
const GAP_ROW_LP: i32 = 8;
const GAP_VOL_LP: i32 = 6;
/// Tlacidlo srdca (lp).
const HEART_LP: i32 = 32;
/// Kruh nahodneho poradia a opakovania (lp).
const SIDE_LP: i32 = 36;
/// Zaoblenie rohov obalu (lp).
const COVER_RADIUS_LP: i32 = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Art,
    Prev,
    Toggle,
    Next,
    /// Casova os (klik / tahanie = presun).
    Seek,
    /// Ikona reproduktora (stlmit / zrusit stlmenie aplikacie).
    Mute,
    /// Posuvnik hlasitosti aplikacie (klik / tahanie).
    Volume,
    /// Srdce: pridat / odobrat skladbu z Liked Songs v Spotify.
    Like,
    /// Nahodne poradie (vlavo v rade ovladania).
    Shuffle,
    /// Opakovanie (vpravo v rade ovladania).
    Repeat,
}

/// Hlasitost aplikacie, ktora hra (z mixera Windows).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppVolume {
    /// 0..=100.
    pub percent: u8,
    pub muted: bool,
}

#[derive(Default)]
pub struct MediaNotch {
    pub hover: Option<Hit>,
    press: Option<Hit>,
    hits: Vec<(Rect, Hit)>,
    /// Casova os (len ked relacia dovoli presun): (x, sirka) v px.
    track: Option<(i32, i32)>,
    /// Tahanie po casovej osi: zobrazena cast 0..=1 (kym sa nepusti).
    drag: Option<f32>,
    /// Pusteny presun: cast 0..=1 (vezme volajuci).
    pub seek: Option<f32>,
    /// Posuvnik hlasitosti: (x, sirka) v px.
    vol_track: Option<(i32, i32)>,
    /// Tahanie hlasitosti: zobrazena hodnota 0..=100 (kym sa nepusti).
    vol_drag: Option<u8>,
    /// Nova hlasitost aplikacie 0..=100 (pocas tahania priebezne; vezme volajuci).
    pub volume: Option<u8>,
    /// Prepnut stlmenie aplikacie (vezme volajuci).
    pub mute: bool,
    /// Klik na srdce (vezme volajuci).
    pub like: bool,
    /// Klik na nahodne poradie / opakovanie (vezme volajuci).
    pub shuffle: bool,
    pub repeat: bool,
}

/// Zelena plneho srdca (lajknuta skladba), na svetlej teme tmavsia kvoli kontrastu.
fn liked_color(th: &Theme) -> Color {
    if th.dark {
        Color::hex(0x1ED760)
    } else {
        Color::hex(0x128A3E)
    }
}

fn st(size: f32, bold: bool, color: Color, align: HAlign) -> TextStyle {
    TextStyle {
        font: Font::Ui,
        size_lp: size,
        bold,
        color,
        align,
    }
}

/// Cas "m:ss" (pri hodine a viac "h:mm:ss").
pub fn clock(s: f64) -> String {
    let s = s.max(0.0).round() as u64;
    let (h, m, sec) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{sec:02}")
    } else {
        format!("{m}:{sec:02}")
    }
}

impl MediaNotch {
    pub fn paint(
        &mut self,
        p: &mut dyn Painter,
        th: &Theme,
        info: &SessionInfo,
        art: Option<&ArtImage>,
        vol: Option<AppVolume>,
        like: Option<bool>,
    ) {
        let s = p.scale();
        let px = |v: i32| (v as f32 * s).round() as i32;
        let sz = p.size();
        self.hits.clear();
        p.fill_rect(Rect::new(0, 0, sz.w, sz.h), th.edge);
        let b = px(1).max(1);
        p.fill_rect(Rect::new(b, 0, sz.w - 2 * b, sz.h - b), th.background);
        let pad = px(PAD_LP);
        // rozlozenie (ako prehravac v ostrove na telefone): hore obal, vedla neho nazov a interpret a vpravo srdce (like
        // v Spotify); pod tym casova os cez celu sirku ("0:02 ━━━○──── -2:54"), pod nou velke ovladanie v strede a
        // naspodku hlasitost s tymi istymi okrajmi ako casova os. Cely blok je zvislo v strede vybezku.
        let n = px(ART_LP);
        let bh = px(BTN_LP);
        let row_h = px(16);
        let vh = px(20);
        let block = n
            + px(GAP_ART_LP)
            + row_h
            + px(GAP_ROW_LP)
            + bh
            + if vol.is_some() {
                px(GAP_VOL_LP) + vh
            } else {
                0
            };
        let top = (sz.h - block) / 2;
        let (fx, fw) = (pad, sz.w - 2 * pad);
        let ar = Rect::new(fx, top, n, n);
        match art {
            Some(a) => p.blend_rgba(
                ar,
                &transom_render::scene::cover_rounded(a, n as u32, 0, px(COVER_RADIUS_LP)),
            ),
            None => {
                p.fill_round_rect(ar, px(COVER_RADIUS_LP), th.placeholder);
                p.draw_text(
                    "\u{E8D6}",
                    ar,
                    &TextStyle {
                        font: Font::Icons,
                        size_lp: 24.0,
                        bold: false,
                        color: th.muted,
                        align: HAlign::Center,
                    },
                );
            }
        }
        self.hits.push((ar, Hit::Art));
        // srdce vpravo v riadku nazvu (len ked je Spotify pripojeny a hra ta ista skladba)
        let heart = px(HEART_LP);
        let like_r = like.map(|liked| {
            let r = Rect::new(fx + fw - heart, top + (n - heart) / 2, heart, heart);
            if self.hover == Some(Hit::Like) {
                p.fill_round_rect(r, heart / 2, th.control_hover);
            }
            p.draw_text(
                if liked { "\u{E00B}" } else { "\u{E006}" },
                r,
                &TextStyle {
                    font: Font::Icons,
                    size_lp: 16.0,
                    bold: false,
                    color: if liked {
                        liked_color(th)
                    } else {
                        th.foreground
                    },
                    align: HAlign::Center,
                },
            );
            self.hits.push((r, Hit::Like));
            r
        });
        // nazov a interpret zvislo v strede obalu
        let x = ar.x + n + px(14);
        let right = like_r.map_or(fx + fw, |r| r.x - px(8));
        let w = (right - x).max(px(40));
        let title_st = st(15.0, true, th.foreground, HAlign::Left);
        let artist_st = st(13.0, false, th.muted, HAlign::Left);
        let ty = top + (n - px(42)) / 2;
        let title = crate::audio_pop::fit(p, &info.title, &title_st, w);
        p.draw_text(&title, Rect::new(x, ty, w, px(22)), &title_st);
        let artist = crate::audio_pop::fit(p, &info.artist, &artist_st, w);
        p.draw_text(&artist, Rect::new(x, ty + px(22), w, px(20)), &artist_st);
        // casova os cez celu sirku: uplynuly cas vlavo, zostavajuci vpravo (so znamienkom minus)
        let times = st(11.0, false, th.muted, HAlign::Left);
        let tl = info.timeline.valid_at(
            transom_core::media::now_filetime(),
            info.state == PlayState::Playing,
        );
        let f = tl.map(|tl| {
            self.drag.unwrap_or(if tl.duration_s > 0.0 {
                (tl.position_s / tl.duration_s).clamp(0.0, 1.0) as f32
            } else {
                0.0
            })
        });
        let labels = tl.zip(f).map(|(tl, f)| {
            let shown = if self.drag.is_some() {
                f as f64 * tl.duration_s
            } else {
                tl.position_s
            };
            (
                clock(shown),
                format!("-{}", clock((tl.duration_s - shown).max(0.0))),
            )
        });
        let tbox = match &labels {
            Some((a, b)) => p.measure_text(a, &times).w.max(p.measure_text(b, &times).w),
            None => p.measure_text("-0:00", &times).w,
        }
        .max(px(28))
            + px(2);
        let bar_x = fx + tbox + px(8);
        let bar_w = (fw - 2 * (tbox + px(8))).max(px(24));
        let row_y = top + n + px(GAP_ART_LP);
        let cy = row_y + row_h / 2;
        self.track = None;
        if let (Some(tl), Some(f), Some((pos_t, rest_t))) = (tl, f, labels) {
            p.draw_text(&pos_t, Rect::new(fx, row_y, tbox, row_h), &times);
            p.draw_text(
                &rest_t,
                Rect::new(fx + fw - tbox, row_y, tbox, row_h),
                &TextStyle {
                    align: HAlign::Right,
                    ..times
                },
            );
            let seekable = info.controls.seek && tl.duration_s > 0.0;
            let active = seekable && (self.drag.is_some() || self.hover == Some(Hit::Seek));
            let th_h = if active { px(8) } else { px(6) };
            let track = Rect::new(bar_x, cy - th_h / 2, bar_w, th_h);
            p.fill_round_rect(track, th_h / 2, th.control_edge);
            p.fill_round_rect(
                Rect::new(bar_x, track.y, ((bar_w as f32) * f) as i32, track.h),
                th_h / 2,
                th.foreground,
            );
            if active {
                // jazdec na pozicii
                let k = px(14);
                let kx = bar_x + ((bar_w as f32) * f) as i32;
                p.fill_round_rect(
                    Rect::new(kx - k / 2, cy - k / 2, k, k),
                    k / 2,
                    th.foreground,
                );
            }
            if seekable {
                self.track = Some((bar_x, bar_w));
                // vyssia plocha na klik a tahanie nez samotna ciara
                self.hits.push((
                    Rect::new(bar_x - px(6), row_y - px(2), bar_w + px(12), row_h + px(4)),
                    Hit::Seek,
                ));
            }
        }
        // velke ovladanie v strede: vektorove ikony (ostre pri kazdej mierke)
        let by = row_y + row_h + px(GAP_ROW_LP);
        let bw = px(BTN_W_LP);
        let step = px(BTN_STEP_LP);
        let cx = fx + fw / 2;
        let playing = info.state == PlayState::Playing;
        let buttons = [
            (Hit::Prev, MediaIcon::Prev, info.controls.prev, 26),
            (
                Hit::Toggle,
                if playing {
                    MediaIcon::Pause
                } else {
                    MediaIcon::Play
                },
                info.controls.toggle || info.controls.play || info.controls.pause,
                34,
            ),
            (Hit::Next, MediaIcon::Next, info.controls.next, 26),
        ];
        for (i, (hit, icon, enabled, size)) in buttons.into_iter().enumerate() {
            let bx = cx + (i as i32 - 1) * step;
            let r = Rect::new(bx - bw / 2, by, bw, bh);
            if enabled && self.hover == Some(hit) {
                p.fill_round_rect(r, bh / 2, th.control_hover);
            }
            let k = px(size);
            p.blend_mask(
                Rect::new(bx - k / 2, by + (bh - k) / 2, k, k),
                &transom_render::icons::coverage(icon, k),
                if enabled { th.foreground } else { th.disabled },
            );
            if enabled {
                self.hits.push((r, hit));
            }
        }
        // nahodne poradie vlavo a opakovanie vpravo (ako na telefone), len ked ich prehravac ponuka; zapnute = kruh
        let d = px(SIDE_LP);
        let side = [
            (
                Hit::Shuffle,
                "\u{E8B1}",
                info.controls.shuffle,
                info.shuffle,
                fx,
            ),
            (
                Hit::Repeat,
                if info.repeat == Repeat::Track {
                    "\u{E8ED}"
                } else {
                    "\u{E8EE}"
                },
                info.controls.repeat,
                info.repeat != Repeat::Off,
                fx + fw - d,
            ),
        ];
        for (hit, glyph, offered, on, x0) in side {
            if !offered {
                continue;
            }
            let r = Rect::new(x0, by + (bh - d) / 2, d, d);
            if on {
                p.fill_round_rect(r, d / 2, th.control_edge);
            } else if self.hover == Some(hit) {
                p.fill_round_rect(r, d / 2, th.control_hover);
            }
            p.draw_text(
                glyph,
                r,
                &TextStyle {
                    font: Font::Icons,
                    size_lp: 15.0,
                    bold: false,
                    color: if on { th.foreground } else { th.muted },
                    align: HAlign::Center,
                },
            );
            self.hits.push((r, hit));
        }
        // hlasitost naspodku: reproduktor (klik = stlmit) na mieste casu vlavo, posuvnik pod casovou osou, percenta vpravo
        self.vol_track = None;
        if let Some(v) = vol {
            let vy = by + bh + px(GAP_VOL_LP);
            let vcy = vy + vh / 2;
            let shown = self.vol_drag.unwrap_or(v.percent);
            let glyph = match (v.muted, shown) {
                (true, _) | (_, 0) => Glyph::VolumeMuted,
                (_, 1..=33) => Glyph::Volume1,
                (_, 34..=66) => Glyph::Volume2,
                _ => Glyph::Volume3,
            };
            let ir = Rect::new(fx, vy, tbox, vh);
            if self.hover == Some(Hit::Mute) {
                p.fill_round_rect(ir, px(6), th.control_hover);
            }
            p.draw_text(
                &transom_render::scene::glyph_char(glyph).to_string(),
                ir,
                &TextStyle {
                    font: Font::Icons,
                    size_lp: 13.0,
                    bold: false,
                    color: if v.muted { th.muted } else { th.foreground },
                    align: HAlign::Center,
                },
            );
            self.hits.push((ir, Hit::Mute));
            let active = self.vol_drag.is_some() || self.hover == Some(Hit::Volume);
            let th_h = if active { px(8) } else { px(6) };
            let track = Rect::new(bar_x, vcy - th_h / 2, bar_w, th_h);
            p.fill_round_rect(track, th_h / 2, th.control_edge);
            let fv = f32::from(shown) / 100.0;
            p.fill_round_rect(
                Rect::new(
                    bar_x,
                    track.y,
                    ((bar_w as f32) * fv).round() as i32,
                    track.h,
                ),
                th_h / 2,
                if v.muted { th.muted } else { th.foreground },
            );
            if active {
                let k = px(14);
                let kx = bar_x + ((bar_w as f32) * fv).round() as i32;
                p.fill_round_rect(
                    Rect::new(kx - k / 2, vcy - k / 2, k, k),
                    k / 2,
                    th.foreground,
                );
            }
            p.draw_text(
                &format!("{shown} %"),
                Rect::new(fx + fw - tbox, vy, tbox, vh),
                &TextStyle {
                    align: HAlign::Right,
                    ..times
                },
            );
            self.vol_track = Some((bar_x, bar_w));
            // plocha posuvnika siaha az k reproduktoru (lahsie trafit nulu), nie cez neho
            let gap = bar_x - (ir.x + ir.w);
            self.hits.push((
                Rect::new(bar_x - gap, vy, bar_w + gap + px(6), vh),
                Hit::Volume,
            ));
        }
    }

    fn hit(&self, x: i32, y: i32) -> Option<Hit> {
        self.hits
            .iter()
            .find(|(r, _)| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h)
            .map(|(_, h)| *h)
    }

    /// Mys vo vybezku: (akcia, treba prekreslit). Akcia az pri uvolneni nad tym istym ovladacom.
    pub fn pointer(&mut self, kind: PointerKind, x: i32, y: i32) -> (Option<Action>, bool) {
        let here = if kind == PointerKind::Leave {
            None
        } else {
            self.hit(x, y)
        };
        let redraw = here != self.hover;
        self.hover = here;
        let act = match kind {
            PointerKind::Down => {
                self.press = here;
                if here == Some(Hit::Seek) {
                    self.drag = self.fraction(x);
                    return (None, true);
                }
                if here == Some(Hit::Volume) {
                    self.vol_drag = self.vol_at(x);
                    self.volume = self.vol_drag;
                    return (None, true);
                }
                None
            }
            PointerKind::Move if self.vol_drag.is_some() => {
                // tahanie hlasitosti: zmena hned (aplikacia stisne / zosilni pocas tahania)
                let v = self.vol_at(x);
                if v != self.vol_drag {
                    self.vol_drag = v;
                    self.volume = v;
                }
                return (None, true);
            }
            PointerKind::Click if self.vol_drag.is_some() => {
                self.volume = self.vol_at(x).or(self.vol_drag);
                self.vol_drag = None;
                self.press = None;
                return (None, true);
            }
            PointerKind::Move if self.drag.is_some() => {
                // tahanie: poloha sleduje mys aj mimo ciary
                self.drag = self.fraction(x);
                return (None, true);
            }
            PointerKind::Click if self.drag.is_some() => {
                self.seek = self.fraction(x).or(self.drag);
                self.drag = None;
                self.press = None;
                return (None, true);
            }
            PointerKind::Click => {
                let fire = self.press.take().filter(|p| Some(*p) == here);
                if fire == Some(Hit::Mute) {
                    self.mute = true;
                    return (None, true);
                }
                match fire {
                    Some(Hit::Like) => self.like = true,
                    Some(Hit::Shuffle) => self.shuffle = true,
                    Some(Hit::Repeat) => self.repeat = true,
                    _ => {}
                }
                if matches!(fire, Some(Hit::Like | Hit::Shuffle | Hit::Repeat)) {
                    return (None, true);
                }
                fire.and_then(|h| match h {
                    Hit::Art => Some(Action::MediaOpenSource),
                    Hit::Prev => Some(Action::MediaPrev),
                    Hit::Toggle => Some(Action::MediaToggle),
                    Hit::Next => Some(Action::MediaNext),
                    Hit::Seek
                    | Hit::Mute
                    | Hit::Volume
                    | Hit::Like
                    | Hit::Shuffle
                    | Hit::Repeat => None,
                })
            }
            _ => {
                if kind == PointerKind::Leave {
                    self.press = None;
                    self.drag = None;
                    self.vol_drag = None;
                }
                None
            }
        };
        (act, redraw)
    }

    /// Hlasitost pod `x` na posuvniku (0..=100).
    fn vol_at(&self, x: i32) -> Option<u8> {
        let (x0, w) = self.vol_track?;
        Some((((x - x0) as f32 / w.max(1) as f32).clamp(0.0, 1.0) * 100.0).round() as u8)
    }

    /// Cast casovej osi pod `x` (0..=1).
    fn fraction(&self, x: i32) -> Option<f32> {
        let (x0, w) = self.track?;
        Some(((x - x0) as f32 / w.max(1) as f32).clamp(0.0, 1.0))
    }
}

/// Aplikacia v mixeri, ktora patri relacii medii `app_id` (GSMTC `SourceAppUserModelId`): nazov .exe (`Spotify.exe`),
/// AUMID balika (`SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify`: cesta .exe v priecinku balika s rovnakym menom a
/// vydavatelom) alebo kratke meno (`Brave` = `brave.exe`). Prednost ma aplikacia, ktora prave hra.
pub fn app_for_session<'a>(
    apps: &'a [transom_mixer::App],
    app_id: &str,
) -> Option<&'a transom_mixer::App> {
    let id = app_id.trim().to_lowercase();
    if id.is_empty() {
        return None;
    }
    let matches = |a: &transom_mixer::App| -> bool {
        let Some(exe) = a.exe.as_deref() else {
            return false;
        };
        let path = exe.to_lowercase();
        let file = path.rsplit(['\\', '/']).next().unwrap_or(&path);
        let stem = file.strip_suffix(".exe").unwrap_or(file);
        if id.ends_with(".exe") {
            return file == id;
        }
        if let Some((pfn, _)) = id.split_once('!') {
            // priecinok balika: Meno_Verzia_Architektura__Vydavatel
            return match pfn.rsplit_once('_') {
                Some((name, publisher)) => {
                    path.contains(&format!("\\{name}_"))
                        && path.contains(&format!("__{publisher}\\"))
                }
                None => false,
            };
        }
        stem == id || id.starts_with(&format!("{stem}."))
    };
    let mut found: Vec<&transom_mixer::App> =
        apps.iter().filter(|a| !a.system && matches(a)).collect();
    found.sort_by_key(|a| !a.active);
    found.into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::*;
    use transom_core::media::{Controls, Timeline};
    use transom_render::offscreen::Surface;
    use transom_render::GdiPainter;

    fn info() -> SessionInfo {
        SessionInfo {
            key: "Spotify.exe".into(),
            title: "An extremely long song title that never seems to end (Extended Remix)".into(),
            artist: "Some Artist".into(),
            state: PlayState::Playing,
            controls: Controls {
                pause: true,
                prev: true,
                next: true,
                toggle: true,
                shuffle: true,
                repeat: true,
                ..Default::default()
            },
            shuffle: true,
            timeline: Timeline {
                start: 0,
                end: 2_000_000_000,
                position: 650_000_000,
                last_updated: 0,
            },
            ..Default::default()
        }
    }

    #[test]
    fn the_playing_app_is_found_in_the_mixer() {
        let app = |key: u64, exe: &str, active: bool| transom_mixer::App {
            key,
            name: String::new(),
            exe: Some(exe.into()),
            system: false,
            pids: vec![1],
            volume: 50,
            muted: false,
            active,
            route: transom_mixer::Route::Default,
        };
        let apps = vec![
            app(1, r"C:\Users\a\AppData\Roaming\Spotify\Spotify.exe", false),
            app(
                2,
                r"C:\Program Files\WindowsApps\SpotifyAB.SpotifyMusic_1.2.3.0_x64__zpdnekdrzrea0\Spotify.exe",
                true,
            ),
            app(
                3,
                r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe",
                true,
            ),
        ];
        let key = |id: &str| app_for_session(&apps, id).map(|a| a.key);
        assert_eq!(
            key("Spotify.exe"),
            Some(2),
            "obe su Spotify.exe: prednost ma hrajuca"
        );
        assert_eq!(key("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), Some(2));
        assert_eq!(key("Brave"), Some(3));
        assert_eq!(key("Brave.ABCDEF"), Some(3));
        assert_eq!(key("Chrome"), None);
        assert_eq!(key(""), None);
        assert_eq!(key("Other_zz!App"), None);
    }

    #[test]
    fn the_times_read_naturally() {
        assert_eq!(clock(5.0), "0:05");
        assert_eq!(clock(65.4), "1:05");
        assert_eq!(clock(3725.0), "1:02:05");
    }

    #[test]
    fn paints_without_clipped_text_and_the_buttons_fire_on_release() {
        let _g = crate::test_lang::guard();
        let (w, h) = (transom_platform::dragdrop::NOTCH_W_LP, H_LP);
        let surf = Surface::new(w, h);
        let mut g = GdiPainter::new(surf.dc, transom_render::Size { w, h }, 96);
        let mut a = transom_render::audit::Audit::new(&mut g, Theme::dark().background);
        a.allow_elide = vec!["…".into()];
        let mut n = MediaNotch::default();
        n.paint(&mut a, &Theme::dark(), &info(), None, None, None);
        a.finish();
        assert!(a.issues.is_empty(), "{:?}", a.issues);
        let r = n.hits.iter().find(|(_, h)| *h == Hit::Toggle).unwrap().0;
        let (cx, cy) = (r.x + r.w / 2, r.y + r.h / 2);
        assert_eq!(n.pointer(PointerKind::Down, cx, cy).0, None);
        assert_eq!(
            n.pointer(PointerKind::Click, cx, cy).0,
            Some(Action::MediaToggle)
        );
        // stlacenie na jednom a uvolnenie mimo = nic
        n.pointer(PointerKind::Down, cx, cy);
        assert_eq!(n.pointer(PointerKind::Click, 1, 1).0, None);
        // zakazane tlacidlo (napr. bez "dalej") nie je klikatelne
        let mut i = info();
        i.controls.next = false;
        let mut n = MediaNotch::default();
        let surf = Surface::new(w, h);
        let mut g = GdiPainter::new(surf.dc, transom_render::Size { w, h }, 96);
        n.paint(&mut g, &Theme::dark(), &i, None, None, None);
        assert!(!n.hits.iter().any(|(_, h)| *h == Hit::Next));
        // bez pripojeneho Spotify nie je srdce
        assert!(!n.hits.iter().any(|(_, h)| *h == Hit::Like));
    }

    #[test]
    fn the_time_row_spans_under_the_cover_above_the_buttons_at_every_scale() {
        let _g = crate::test_lang::guard();
        let (w, h) = (transom_platform::dragdrop::NOTCH_W_LP, H_LP);
        let mut i = info();
        // skladba dlhsia nez hodina ("1:02:05"), platna casova os, presun povoleny
        i.timeline = Timeline {
            start: 0,
            end: 37_250_000_000,
            position: 650_000_000,
            last_updated: transom_core::media::now_filetime(),
        };
        i.controls.seek = true;
        for dpi in [96, 144, 192] {
            for vol in [
                None,
                Some(AppVolume {
                    percent: 40,
                    muted: true,
                }),
            ] {
                let (pw, ph) = (w * dpi as i32 / 96, h * dpi as i32 / 96);
                let surf = Surface::new(pw, ph);
                let mut g = GdiPainter::new(surf.dc, transom_render::Size { w: pw, h: ph }, dpi);
                let mut a = transom_render::audit::Audit::new(&mut g, Theme::dark().background);
                a.allow_elide = vec!["…".into()];
                let mut n = MediaNotch::default();
                n.paint(&mut a, &Theme::dark(), &i, None, vol, Some(false));
                a.finish();
                assert!(a.issues.is_empty(), "{dpi}: {:?}", a.issues);
                let rect = |hit: Hit| n.hits.iter().find(|(_, h)| *h == hit).unwrap().0;
                let (seek, prev, art) = (rect(Hit::Seek), rect(Hit::Prev), rect(Hit::Art));
                assert!(
                    seek.y + seek.h <= prev.y,
                    "{dpi} {vol:?}: {seek:?} {prev:?}"
                );
                // casova os pod obalom cez celu sirku (zacina pri lavom okraji obalu) a vo vybezku
                assert!(seek.y >= art.y + art.h, "{dpi}");
                assert!(seek.x < art.x + art.w && seek.x + seek.w <= pw, "{dpi}");
                assert!(seek.w > pw / 2, "{dpi}: {seek:?}");
                // srdce vpravo v riadku obalu
                let like = rect(Hit::Like);
                assert!(like.x > art.x + art.w && like.x + like.w <= pw, "{dpi}");
                assert!(like.y >= art.y && like.y + like.h <= art.y + art.h, "{dpi}");
            }
        }
    }

    #[test]
    fn app_volume_slider_drags_and_the_speaker_toggles_mute() {
        let _g = crate::test_lang::guard();
        let (w, h) = (transom_platform::dragdrop::NOTCH_W_LP, H_LP);
        for dpi in [96, 144, 192] {
            let (pw, ph) = (w * dpi as i32 / 96, h * dpi as i32 / 96);
            let surf = Surface::new(pw, ph);
            let mut g = GdiPainter::new(surf.dc, transom_render::Size { w: pw, h: ph }, dpi);
            let mut a = transom_render::audit::Audit::new(&mut g, Theme::dark().background);
            a.allow_elide = vec!["…".into()];
            let mut n = MediaNotch::default();
            let vol = Some(AppVolume {
                percent: 40,
                muted: false,
            });
            n.paint(&mut a, &Theme::dark(), &info(), None, vol, Some(true));
            a.finish();
            assert!(a.issues.is_empty(), "{dpi}: {:?}", a.issues);
            // ziadne dve plochy sa neprekryvaju, hlasitost je pod tlacidlami a vsetko je vo vybezku
            let rect = |hit: Hit| n.hits.iter().find(|(_, h)| *h == hit).unwrap().0;
            for (i, (a, ha)) in n.hits.iter().enumerate() {
                for (b, hb) in n.hits.iter().skip(i + 1) {
                    let apart = a.x + a.w <= b.x
                        || b.x + b.w <= a.x
                        || a.y + a.h <= b.y
                        || b.y + b.h <= a.y;
                    assert!(apart, "{dpi}: {ha:?} {a:?} x {hb:?} {b:?}");
                }
                assert!(
                    a.x >= 0 && a.y >= 0 && a.x + a.w <= pw && a.y + a.h <= ph,
                    "{dpi} {ha:?}"
                );
            }
            let (toggle, mute, slider) = (rect(Hit::Toggle), rect(Hit::Mute), rect(Hit::Volume));
            let like = rect(Hit::Like);
            let (prev, next) = (rect(Hit::Prev), rect(Hit::Next));
            let (sh, rp) = (rect(Hit::Shuffle), rect(Hit::Repeat));
            assert!(
                toggle.y + toggle.h <= mute.y && toggle.y + toggle.h <= slider.y,
                "{dpi}"
            );
            assert!(mute.x + mute.w <= slider.x, "{dpi}");
            // tahanie: hlasitost sa posiela priebezne, koniec posuvnika = 100
            let cy = slider.y + slider.h / 2;
            let (x0, tw) = n.vol_track.unwrap();
            n.pointer(PointerKind::Down, x0, cy);
            assert_eq!(n.volume.take(), Some(0));
            n.pointer(PointerKind::Move, x0 + tw / 2, cy);
            assert_eq!(n.volume.take(), Some(50));
            n.pointer(PointerKind::Move, x0 + tw + 40, cy);
            n.pointer(PointerKind::Click, x0 + tw + 40, cy);
            assert_eq!(n.volume.take(), Some(100));
            // klik na reproduktor = prepnut stlmenie
            let (mx, my) = (mute.x + mute.w / 2, mute.y + mute.h / 2);
            n.pointer(PointerKind::Down, mx, my);
            n.pointer(PointerKind::Click, mx, my);
            assert!(std::mem::take(&mut n.mute));
            // shuffle vlavo od "spat", opakovanie vpravo od "dalej", v rade tlacidiel
            assert!(sh.x + sh.w <= prev.x && next.x + next.w <= rp.x, "{dpi}");
            assert!(sh.y >= prev.y && sh.y + sh.h <= prev.y + prev.h, "{dpi}");
            for (r, which) in [(sh, 0), (rp, 1)] {
                let (x, y) = (r.x + r.w / 2, r.y + r.h / 2);
                n.pointer(PointerKind::Down, x, y);
                assert_eq!(n.pointer(PointerKind::Click, x, y).0, None);
                let fired = if which == 0 {
                    std::mem::take(&mut n.shuffle)
                } else {
                    std::mem::take(&mut n.repeat)
                };
                assert!(fired, "{dpi} {which}");
            }
            // klik na srdce = prepnut like (bez akcie pre prehravac)
            let (lx, ly) = (like.x + like.w / 2, like.y + like.h / 2);
            n.pointer(PointerKind::Down, lx, ly);
            assert_eq!(n.pointer(PointerKind::Click, lx, ly).0, None);
            assert!(std::mem::take(&mut n.like));
        }
    }
}
