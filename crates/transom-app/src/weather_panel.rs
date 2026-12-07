//! Panel pocasia (klik na pocasie v liste): prepinanie ulozenych miest, aktualny stav, 5 dni a priebeh po hodinach
//! (dnes najblizsich 24 hodin, inak cely den). Kazda hodina ma svoj stlpec: cas, ikonu, teplotu na farebnej krivke a
//! pravdepodobnost zrazok; naraz je vidno [`VISIBLE_HOURS`] hodin, pas sa posuva koliesko mysi alebo sipkami. Teploty su
//! farebne od fialovej (mraz) cez modru, zelenu a zltu po cervenu (horuco). Cisty stav a kreslenie; prikazy vykonava
//! `App`.
use crate::weather::{self, Weather};
use transom_i18n::{t, tf};
use transom_render::brand::Rgba;
use transom_render::{Color, Font, HAlign, Painter, Rect, TextStyle, Theme};

pub const PANEL_W_LP: i32 = 460;
pub const PANEL_H_LP: i32 = 392;
/// Pocet hodin viditelnych naraz (zvysok sa posuva).
pub const VISIBLE_HOURS: usize = 10;
/// Najviac hodin v pase.
const HOURS_MAX: usize = 24;
/// Prva zobrazena hodina pri inom dni nez dnes (rano; noc je o krok dozadu).
const DAY_START_HOUR: usize = 6;
/// Posun pasa: jednotky kolieska na jednu hodinu (jeden zarez = 2 hodiny).
const WHEEL_PER_HOUR: i32 = 60;

/// Ovladac panela.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WxHit {
    Back,
    /// Ulozene miesto (index v `weather_places`).
    Place(usize),
    /// Poloha zariadenia.
    Device,
    /// Den predpovede.
    Day(usize),
    /// Posun hodinoveho pasa dozadu / dopredu.
    Earlier,
    Later,
}

/// Tlacidlo miesta v hlavicke.
pub struct PlaceChip {
    pub label: String,
    pub hit: WxHit,
    pub active: bool,
}

#[derive(Default)]
pub struct WeatherPanel {
    /// Vybrany den (0 = dnes).
    pub day: usize,
    pub hover: Option<WxHit>,
    hits: Vec<(Rect, WxHit)>,
    /// Prva viditelna hodina pasa (index v hodinach vybraneho dna).
    pub scroll: usize,
    /// Pocet hodin pasa pri poslednom kresleni (hranica posunu).
    hours_shown: usize,
    /// Zvysok kolieska (jemne kolieska / touchpad posielaju male kroky).
    wheel_acc: i32,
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

fn icon_style(size: f32, color: Color) -> TextStyle {
    TextStyle {
        font: Font::Icons,
        size_lp: size,
        bold: false,
        color,
        align: HAlign::Center,
    }
}

fn mix(a: Color, b: Color, f: f32) -> Color {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * f).round() as u8;
    Color::rgb(l(a.r, b.r), l(a.g, b.g), l(a.b, b.b))
}

/// Farba teploty (°C): fialova pod -15, modra, tyrkysova okolo nuly, zelena, zlta, oranzova, cervena nad 30.
pub fn temp_color(t: f64) -> Color {
    const STOPS: [(f64, u32); 8] = [
        (-15.0, 0x8E7CFF),
        (-5.0, 0x5B9DFF),
        (0.0, 0x49C6F0),
        (6.0, 0x45D3B0),
        (12.0, 0x8EDB5A),
        (18.0, 0xF6C945),
        (24.0, 0xFF9F43),
        (32.0, 0xFF5E5E),
    ];
    if !t.is_finite() || t <= STOPS[0].0 {
        return Color::hex(STOPS[0].1);
    }
    for w in STOPS.windows(2) {
        let ((t0, c0), (t1, c1)) = (w[0], w[1]);
        if t <= t1 {
            return mix(
                Color::hex(c0),
                Color::hex(c1),
                ((t - t0) / (t1 - t0)) as f32,
            );
        }
    }
    Color::hex(STOPS[STOPS.len() - 1].1)
}

/// Relativny jas (WCAG).
fn lum(c: Color) -> f32 {
    let ch = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.039_28 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * ch(c.r) + 0.7152 * ch(c.g) + 0.0722 * ch(c.b)
}

/// Kontrast dvoch farieb (WCAG, 1..21).
fn contrast(a: Color, b: Color) -> f32 {
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// Farba `c` posunuta k ciernej (na svetlom pozadi) alebo k bielej (na tmavom), kym nema voci `bg` kontrast aspon
/// `min`: odtien ostava, len sa da precitat (zlta na bielom zhnedne, tmavomodra na ciernom zosvetli).
fn readable(c: Color, bg: Color, min: f32) -> Color {
    let to = if lum(bg) > 0.4 {
        Color::rgb(0, 0, 0)
    } else {
        Color::rgb(255, 255, 255)
    };
    let mut k: f32 = 0.0;
    let mut out = c;
    while contrast(out, bg) < min && k < 1.0 {
        k += 0.04;
        out = mix(c, to, k.min(1.0));
    }
    out
}

/// Kontrast cisel teploty (text) a ikon voci pozadiu.
const TEXT_CONTRAST: f32 = 4.6;
const ICON_CONTRAST: f32 = 3.1;

/// Farba krivky a cisla teploty na pozadi `bg` (vzdy citatelna).
fn temp_ink(t: f64, bg: Color) -> Color {
    readable(temp_color(t), bg, TEXT_CONTRAST)
}

/// Farebna ikona stavu: slnko, mesiac, oblak, blesk, oblak s kvapkami alebo vlockami (len v paneli; lista ma svoje).
fn draw_icon(p: &mut dyn Painter, bg: Color, code: u32, day: bool, r: Rect, size: f32) {
    let s = p.scale();
    let sp = |v: f32| (v * size * s).round() as i32;
    let ink = |hex: u32| readable(Color::hex(hex), bg, ICON_CONTRAST);
    let sun = ink(0xFFC23D);
    let cloud = ink(0xB4BECC);
    match (code, weather::precip(code)) {
        (_, Some(snow)) => {
            // oblak vyssie a pod nim tri kvapky / vlocky (spodok znaku Cloud je ~0,3 velkosti pod stredom)
            let up = sp(0.2);
            p.draw_text(
                "\u{E753}",
                Rect::new(r.x, r.y - up, r.w, r.h),
                &icon_style(size, cloud),
            );
            let cx = r.x + r.w / 2;
            let top = r.y + r.h / 2 - up + sp(0.34);
            for k in -1i32..=1 {
                let x = cx + k * sp(0.3);
                // prostredna o kusok nizsie: ziva, nie pravidelna rada
                let y = top + if k == 0 { sp(0.1) } else { 0 };
                if snow {
                    let d = sp(0.17).max(2);
                    p.fill_round_rect(Rect::new(x - d / 2, y, d, d), d / 2, ink(0xE4EEFF));
                } else {
                    let (dw, dh) = (sp(0.12).max(2), sp(0.28).max(3));
                    p.fill_round_rect(Rect::new(x - dw / 2, y, dw, dh), dw / 2, ink(0x4AA8FF));
                }
            }
        }
        (0, _) if !day => {
            p.draw_text("\u{E708}", r, &icon_style(size, ink(0xCFC8FF)));
        }
        (0, _) => p.draw_text("\u{E706}", r, &icon_style(size, sun)),
        (95..=99, _) => p.draw_text("\u{E945}", r, &icon_style(size, sun)),
        _ => p.draw_text("\u{E753}", r, &icon_style(size, cloud)),
    }
}

/// Krivka teploty ako obrazok `w`×`h` px: hladka ciara (Catmull-Rom cez body hodin) farbena podla teploty a pod nou
/// plocha tej istej farby, ktora smerom dole miznie. `pts` = (x, y v px, teplota) zoradene podla x; mimo prveho
/// a posledneho bodu je ciara vodorovna.
fn curve_rgba(w: i32, h: i32, pts: &[(f32, f32, f64)], thick: f32, th: &Theme) -> Vec<Rgba> {
    let (w, h) = (w.max(0) as usize, h.max(0) as usize);
    let mut out = vec![
        Rgba {
            r: 0,
            g: 0,
            b: 0,
            a: 0
        };
        w * h
    ];
    if pts.is_empty() || w == 0 || h == 0 {
        return out;
    }
    // monotonna kubicka krivka (PCHIP): hladka, ale nikdy neprestreli nad / pod susedne hodiny (inak by ukazala
    // teplotu, ktora v predpovedi nie je)
    let n = pts.len();
    let sec: Vec<f32> = pts
        .windows(2)
        .map(|s| (s[1].1 - s[0].1) / (s[1].0 - s[0].0).max(1e-3))
        .collect();
    let tan: Vec<f32> = (0..n)
        .map(
            |i| match (i.checked_sub(1).and_then(|j| sec.get(j)), sec.get(i)) {
                (Some(&a), Some(&b)) if a * b > 0.0 => 2.0 / (1.0 / a + 1.0 / b),
                (Some(_), Some(_)) => 0.0,
                (Some(&a), None) => a,
                (None, Some(&b)) => b,
                (None, None) => 0.0,
            },
        )
        .collect();
    let at = |x: f32| -> (f32, f64) {
        if n == 1 || x <= pts[0].0 {
            return (pts[0].1, pts[0].2);
        }
        if x >= pts[n - 1].0 {
            return (pts[n - 1].1, pts[n - 1].2);
        }
        let i = pts.windows(2).position(|s| x < s[1].0).unwrap_or(n - 2);
        let (p1, p2) = (pts[i], pts[i + 1]);
        let hseg = (p2.0 - p1.0).max(1e-3);
        let u = (x - p1.0) / hseg;
        let (u2, u3) = (u * u, u * u * u);
        let y = (2.0 * u3 - 3.0 * u2 + 1.0) * p1.1
            + (u3 - 2.0 * u2 + u) * hseg * tan[i]
            + (-2.0 * u3 + 3.0 * u2) * p2.1
            + (u3 - u2) * hseg * tan[i + 1];
        (y, p1.2 + (p2.2 - p1.2) * u as f64)
    };
    let half = thick / 2.0;
    for xi in 0..w {
        let xf = xi as f32 + 0.5;
        let (y, temp) = at(xf);
        let slope = (at(xf + 0.5).0 - at(xf - 0.5).0).abs();
        let norm = (1.0 + slope * slope).sqrt();
        let c = temp_ink(temp, th.background);
        let below = (h as f32 - y).max(1.0);
        for yi in 0..h {
            let yf = yi as f32 + 0.5;
            let stroke = (half + 0.5 - (yf - y).abs() / norm).clamp(0.0, 1.0);
            // plocha: od ciary dole z 30 % do nuly (hrana plynulo cez jeden pixel)
            let fill = if yf > y - 0.5 {
                let edge = (yf - y + 0.5).clamp(0.0, 1.0);
                0.30 * (1.0 - (yf - y) / below).clamp(0.0, 1.0) * edge
            } else {
                0.0
            };
            let a = stroke + fill * (1.0 - stroke);
            if a > 0.0 {
                out[yi * w + xi] = Rgba {
                    r: c.r,
                    g: c.g,
                    b: c.b,
                    a: (a * 255.0).round() as u8,
                };
            }
        }
    }
    out
}

/// Nazov dna: Dnes, Zajtra, potom skratka dna v tyzdni.
pub fn day_name(i: usize, d: &weather::Day) -> String {
    match (i, d.date) {
        (0, _) => t("wx.today"),
        (1, _) => t("wx.tomorrow"),
        (_, Some(date)) => t(&format!("wd.s{}", transom_core::clock::weekday(date))),
        _ => t("wx.after"),
    }
}

/// Hodiny pasa pre den `day`: dnes od aktualnej hodiny 24 hodin dopredu (aj cez polnoc), inak cely den.
pub fn hours_for(w: &Weather, day: usize, now: i64) -> Vec<&weather::Hour> {
    if day == 0 {
        return w
            .hours
            .iter()
            .filter(|h| h.ts + 3600 > now)
            .take(HOURS_MAX)
            .collect();
    }
    let date = w.days.get(day).and_then(|d| d.date);
    w.hours
        .iter()
        .filter(|h| Some(h.date) == date)
        .take(HOURS_MAX)
        .collect()
}

impl WeatherPanel {
    pub fn reset(&mut self) {
        *self = WeatherPanel::default();
    }

    /// Vyber dna: pas zacne pri dnesku aktualnou hodinou, inak rano.
    pub fn select_day(&mut self, i: usize) {
        self.day = i;
        self.scroll = if i == 0 { 0 } else { DAY_START_HOUR };
        self.wheel_acc = 0;
    }

    /// Posun pasa o `d` hodin (v hraniciach); vrati, ci sa nieco zmenilo.
    pub fn scroll_by(&mut self, d: i32) -> bool {
        let max = self.hours_shown.saturating_sub(VISIBLE_HOURS) as i32;
        let new = (self.scroll as i32 + d).clamp(0, max.max(0)) as usize;
        let changed = new != self.scroll;
        self.scroll = new;
        changed
    }

    /// Koliesko mysi: dole = neskorsie hodiny.
    pub fn wheel(&mut self, delta: i32) -> bool {
        self.wheel_acc += delta;
        let steps = self.wheel_acc / WHEEL_PER_HOUR;
        self.wheel_acc -= steps * WHEEL_PER_HOUR;
        steps != 0 && self.scroll_by(-steps)
    }

    pub fn hit(&self, x: i32, y: i32) -> Option<WxHit> {
        self.hits
            .iter()
            .rev()
            .find(|(r, _)| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h)
            .map(|(_, h)| *h)
    }

    pub fn paint(
        &mut self,
        p: &mut dyn Painter,
        th: &Theme,
        w: Option<&Weather>,
        places: &[PlaceChip],
        back: bool,
        now: i64,
    ) {
        let s = p.scale();
        let px = |v: i32| (v as f32 * s).round() as i32;
        let sz = p.size();
        self.hits.clear();
        p.fill_rect(Rect::new(0, 0, sz.w, sz.h), th.edge);
        let b = px(1).max(1);
        p.fill_rect(Rect::new(b, 0, sz.w - 2 * b, sz.h - b), th.background);
        let pad = px(16);
        let full = sz.w - 2 * pad;
        let mut y = px(10);
        let rad = px(transom_render::design::radius::CONTROL);

        // sipka spat (otvorene z Nastrojov) a tlacidla miest
        let mut x = pad;
        if back {
            let r = Rect::new(px(8), y, px(30), px(28));
            if self.hover == Some(WxHit::Back) {
                p.fill_round_rect(r, rad, th.hover);
            }
            p.draw_text("\u{E76B}", r, &icon_style(12.0, th.foreground));
            self.hits.push((r, WxHit::Back));
            x = px(42);
        }
        if places.len() > 1 {
            let cst = st(12.0, false, th.foreground, HAlign::Center);
            for c in places {
                let tw = p.measure_text(&c.label, &cst).w + px(20);
                let tw = tw.min(px(160));
                if x + tw > pad + full {
                    break;
                }
                let r = Rect::new(x, y, tw, px(28));
                let fill = if c.active {
                    th.selected
                } else if self.hover == Some(c.hit) {
                    th.control_hover
                } else {
                    th.control
                };
                p.fill_round_rect(r, rad, fill);
                let label = crate::audio_pop::fit(p, &c.label, &cst, tw - px(12));
                let lst = TextStyle {
                    bold: c.active,
                    ..cst
                };
                p.draw_text(&label, r, &lst);
                self.hits.push((r, c.hit));
                x += tw + px(6);
            }
            y += px(36);
        } else if back {
            y += px(2);
        }

        let Some(w) = w else {
            p.draw_text(
                &t("wx.loading"),
                Rect::new(pad, y + px(10), full, px(24)),
                &st(13.0, false, th.muted, HAlign::Left),
            );
            return;
        };
        // aktualny stav
        let shift = if back && places.len() <= 1 { px(26) } else { 0 };
        let place = crate::audio_pop::fit(
            p,
            &weather::place_name(w),
            &st(15.0, true, th.foreground, HAlign::Left),
            full - px(90) - shift,
        );
        p.draw_text(
            &place,
            Rect::new(pad + shift, y, full - px(90) - shift, px(26)),
            &st(15.0, true, th.foreground, HAlign::Left),
        );
        p.draw_text(
            &weather::temp(w.temp),
            Rect::new(pad, y - px(2), full, px(30)),
            &st(22.0, true, temp_ink(w.temp, th.background), HAlign::Right),
        );
        y += px(26);
        let now_precip = w
            .hours
            .iter()
            .filter(|h| h.ts <= now)
            .max_by_key(|h| h.ts)
            .and_then(|h| h.precip);
        let mut line = t(weather::desc_key(w.code));
        if let Some(pp) = now_precip {
            line = format!("{line} · {}", tf("wx.precip", &[&pp.to_string()]));
        }
        p.draw_text(
            &line,
            Rect::new(pad, y, full, px(20)),
            &st(12.0, false, th.muted, HAlign::Left),
        );
        y += px(28);

        // 5 dni (klik vyberie den)
        let n = w.days.len().clamp(1, weather::DAYS) as i32;
        let gap = px(6);
        let cw = (full - (n - 1) * gap) / n;
        if self.day >= w.days.len() {
            self.select_day(0);
        }
        for (i, d) in w.days.iter().take(weather::DAYS).enumerate() {
            let r = Rect::new(pad + i as i32 * (cw + gap), y, cw, px(98));
            let hit = WxHit::Day(i);
            let sel = self.day == i;
            let fill = if sel {
                th.selected
            } else if self.hover == Some(hit) {
                th.control_hover
            } else {
                th.control
            };
            p.fill_round_rect(r, px(10), fill);
            p.draw_text(
                &day_name(i, d),
                Rect::new(r.x, r.y + px(4), r.w, px(18)),
                &st(
                    11.0,
                    sel,
                    if sel { th.foreground } else { th.muted },
                    HAlign::Center,
                ),
            );
            draw_icon(
                p,
                fill,
                d.code,
                true,
                Rect::new(r.x, r.y + px(22), r.w, px(24)),
                16.0,
            );
            p.draw_text(
                &weather::temp(d.max),
                Rect::new(r.x, r.y + px(44), r.w, px(18)),
                &st(12.5, true, temp_ink(d.max, fill), HAlign::Center),
            );
            p.draw_text(
                &weather::temp(d.min),
                Rect::new(r.x, r.y + px(62), r.w, px(15)),
                &st(11.0, false, th.muted, HAlign::Center),
            );
            if let Some(pp) = d.precip {
                p.draw_text(
                    &format!("{pp} %"),
                    Rect::new(r.x, r.y + px(78), r.w, px(16)),
                    &st(10.0, false, th.accent_text, HAlign::Center),
                );
            }
            self.hits.push((r, hit));
        }
        y += px(98) + px(14);

        // priebeh po hodinach
        let Some(d) = w.days.get(self.day) else {
            return;
        };
        let title = if self.day == 0 {
            t("wx.next24")
        } else {
            tf("wx.hourly", &[&day_name(self.day, d)])
        };
        let hours = hours_for(w, self.day, now);
        self.hours_shown = hours.len();
        let max_scroll = hours.len().saturating_sub(VISIBLE_HOURS);
        self.scroll = self.scroll.min(max_scroll);
        // sipky posunu vpravo v riadku nadpisu
        let aw = px(28);
        let arrows = [
            (WxHit::Earlier, "\u{E76B}", self.scroll > 0),
            (WxHit::Later, "\u{E76C}", self.scroll < max_scroll),
        ];
        let title_w = if max_scroll > 0 {
            full - 2 * aw - px(8)
        } else {
            full
        };
        let title = crate::audio_pop::fit(
            p,
            &title,
            &st(12.0, true, th.foreground, HAlign::Left),
            title_w,
        );
        p.draw_text(
            &title,
            Rect::new(pad, y, title_w, px(20)),
            &st(12.0, true, th.foreground, HAlign::Left),
        );
        if max_scroll > 0 {
            for (i, (hit, glyph, enabled)) in arrows.into_iter().enumerate() {
                // na zaciatku / konci pasa sa sipka neukaze (miesto ostava, druha neposkoci)
                if !enabled {
                    continue;
                }
                let r = Rect::new(pad + full - (2 - i as i32) * aw, y - px(2), aw, px(24));
                if self.hover == Some(hit) {
                    p.fill_round_rect(r, rad, th.control_hover);
                }
                p.draw_text(glyph, r, &icon_style(10.0, th.foreground));
                self.hits.push((r, hit));
            }
        }
        y += px(26);
        if hours.is_empty() {
            p.draw_text(
                &t("wx.no_hours"),
                Rect::new(pad, y, full, px(20)),
                &st(12.0, false, th.muted, HAlign::Left),
            );
            return;
        }
        let colw = full / VISIBLE_HOURS as i32;
        let first = self.scroll;
        let vis = (hours.len() - first).min(VISIBLE_HOURS);
        // rozsah teplot z celeho pasa (posun nemeni mierku); aspon 6 °C, aby rovny den nevyzeral ako horska draha
        let tmax = hours.iter().map(|h| h.temp).fold(f64::MIN, f64::max);
        let tmin = hours.iter().map(|h| h.temp).fold(f64::MAX, f64::min);
        let span = (tmax - tmin).max(6.0);
        let lo = (tmax + tmin) / 2.0 - span / 2.0;
        let (hy, iy, cy) = (y, y + px(16), y + px(40));
        let ch = px(66);
        // krivka: miesto na cislo nad bodom (20 lp) a pod najnizsim bodom (8 lp)
        let (ctop, cbot) = (px(22) as f32, (ch - px(8)) as f32);
        let ypos = |t: f64| ctop + (1.0 - ((t - lo) / span) as f32) * (cbot - ctop);
        let xpos = |k: usize| (k as f32 - first as f32 + 0.5) * colw as f32;
        let lo_k = first.saturating_sub(1);
        let hi_k = (first + vis + 1).min(hours.len());
        let pts: Vec<(f32, f32, f64)> = (lo_k..hi_k)
            .map(|k| (xpos(k), ypos(hours[k].temp), hours[k].temp))
            .collect();
        let cwid = colw * vis as i32;
        let img = curve_rgba(cwid, ch, &pts, 2.2 * s, th);
        p.blend_rgba(Rect::new(pad, cy, cwid, ch), &img);
        let now_col = self.day == 0 && hours[0].ts <= now && hours[0].ts + 3600 > now;
        for (j, h) in hours.iter().enumerate().skip(first).take(vis) {
            let col = Rect::new(pad + (j - first) as i32 * colw, y, colw, px(132));
            let is_now = now_col && j == 0;
            // cas (pri polnoci dnes skratka noveho dna)
            let (label, color, bold) = if is_now {
                (t("wx.now"), th.foreground, true)
            } else if self.day == 0 && h.hour == 0 {
                (
                    t(&format!("wd.s{}", transom_core::clock::weekday(h.date))),
                    th.accent_text,
                    true,
                )
            } else {
                (format!("{:02}:00", h.hour), th.muted, false)
            };
            p.draw_text(
                &label,
                Rect::new(col.x, hy, col.w, px(16)),
                &st(10.5, bold, color, HAlign::Center),
            );
            draw_icon(
                p,
                th.background,
                h.code,
                weather::is_day(w, h.ts + 1800),
                Rect::new(col.x, iy, col.w, px(24)),
                14.0,
            );
            // bod na krivke a cislo nad nim
            let ink = temp_ink(h.temp, th.background);
            let (bx, by) = (
                pad + xpos(j).round() as i32,
                cy + ypos(h.temp).round() as i32,
            );
            let (ro, ri) = (px(9).max(5) | 1, px(5).max(3) | 1);
            p.fill_round_rect(
                Rect::new(bx - ro / 2, by - ro / 2, ro, ro),
                ro / 2,
                th.background,
            );
            p.fill_round_rect(Rect::new(bx - ri / 2, by - ri / 2, ri, ri), ri / 2, ink);
            p.draw_text(
                &weather::temp(h.temp),
                Rect::new(col.x, by - px(22), col.w, px(16)),
                &st(11.5, true, ink, HAlign::Center),
            );
            // zrazky: stlpik (vyska aj sytost podla pravdepodobnosti) a cislo
            let base = cy + ch + px(14);
            let bw = (colw / 4).max(px(5));
            let track = px(2).max(1);
            p.fill_round_rect(
                Rect::new(col.x + (colw - bw) / 2, base - track, bw, track),
                track / 2,
                th.control,
            );
            let pp = h.precip;
            if let Some(v) = pp.filter(|v| *v > 0) {
                let bh = track + (px(12) as f32 * v.min(100) as f32 / 100.0).round() as i32;
                let blue = if th.dark {
                    Color::hex(0x4AA8FF)
                } else {
                    Color::hex(0x1F7FE0)
                };
                let c = mix(th.control, blue, 0.35 + 0.65 * v.min(100) as f32 / 100.0);
                p.fill_round_rect(
                    Rect::new(col.x + (colw - bw) / 2, base - bh, bw, bh),
                    px(2),
                    c,
                );
            }
            let txt = pp.map_or("–".to_string(), |v| format!("{v} %"));
            let strong = pp.unwrap_or(0) >= 30;
            p.draw_text(
                &txt,
                Rect::new(col.x, base + px(2), col.w, px(14)),
                &st(
                    10.0,
                    pp.unwrap_or(0) >= 60,
                    if strong { th.accent_text } else { th.muted },
                    HAlign::Center,
                ),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use transom_core::clock::Ymd;
    use transom_render::offscreen::Surface;
    use transom_render::{GdiPainter, Size};

    fn sample() -> Weather {
        let base = transom_usage::parse_iso_utc("2026-11-28T00:00:00").unwrap();
        let days = (0..5)
            .map(|i| weather::Day {
                code: [0, 3, 61, 71, 95][i],
                max: 4.0 + i as f64,
                min: -2.0 + i as f64,
                date: Some(Ymd::new(2026, 11, 28 + i as u32)),
                precip: Some([0, 20, 80, 60, 40][i]),
            })
            .collect();
        let hours = (0..5 * 24)
            .map(|k| weather::Hour {
                date: Ymd::new(2026, 11, 28 + (k / 24) as u32),
                hour: (k % 24) as u32,
                ts: base + k as i64 * 3600,
                temp: -3.0 + (k % 24) as f64 / 3.0,
                code: [0, 3, 61, 71, 95, 45][(k / 4) % 6],
                precip: Some(((k * 7) % 100) as u32),
            })
            .collect();
        Weather {
            place: "Bratislava".into(),
            temp: 2.4,
            code: 3,
            days,
            hours,
            sun: vec![(base + 7 * 3600, base + 16 * 3600)],
        }
    }

    fn places() -> Vec<PlaceChip> {
        vec![
            PlaceChip {
                label: "Bratislava".into(),
                hit: WxHit::Place(0),
                active: true,
            },
            PlaceChip {
                label: "Košice".into(),
                hit: WxHit::Place(1),
                active: false,
            },
        ]
    }

    #[test]
    fn the_panel_paints_all_languages_without_clipped_text_and_days_are_clickable() {
        let _g = crate::test_lang::guard();
        let w = sample();
        let now = w.hours[14].ts + 600;
        let places = places();
        for lang in transom_i18n::Lang::ALL {
            transom_i18n::set_lang(lang);
            for dpi in [96u32, 192] {
                for (day, dark) in [(0usize, true), (2, false)] {
                    let sc = dpi as f32 / 96.0;
                    let (sw, sh) = (
                        (PANEL_W_LP as f32 * sc) as i32,
                        (PANEL_H_LP as f32 * sc) as i32,
                    );
                    let surf = Surface::new(sw, sh);
                    let mut gp = GdiPainter::new(surf.dc, Size { w: sw, h: sh }, dpi);
                    let th = if dark { Theme::dark() } else { Theme::light() };
                    let mut a = transom_render::audit::Audit::new(&mut gp, th.background);
                    let mut panel = WeatherPanel::default();
                    panel.select_day(day);
                    panel.paint(&mut a, &th, Some(&w), &places, false, now);
                    a.finish();
                    assert!(a.issues.is_empty(), "{lang:?} {dpi} {day}: {:?}", a.issues);
                    // klik na den a miesto
                    let day3 = panel
                        .hits
                        .iter()
                        .find(|(_, h)| *h == WxHit::Day(3))
                        .unwrap()
                        .0;
                    assert_eq!(panel.hit(day3.x + 2, day3.y + 2), Some(WxHit::Day(3)));
                    assert!(panel.hits.iter().any(|(_, h)| *h == WxHit::Place(1)));
                }
            }
        }
        transom_i18n::set_lang(transom_i18n::Lang::En);
    }

    #[test]
    fn every_hour_has_its_own_column_and_the_strip_scrolls_within_its_bounds() {
        let w = sample();
        // dnes o 22:30: 24 hodin dopredu (cez polnoc), nie len zvysok dna
        let now = w.hours[22].ts + 1800;
        let h = hours_for(&w, 0, now);
        assert_eq!(h.len(), 24);
        assert_eq!((h[0].hour, h[1].hour, h[2].hour), (22, 23, 0));
        // iny den: cely den po hodinach (nie po troch)
        let h = hours_for(&w, 2, now);
        assert_eq!(h.len(), 24);
        assert!(h.windows(2).all(|p| p[1].hour == p[0].hour + 1));
        let surf = Surface::new(PANEL_W_LP, PANEL_H_LP);
        let mut gp = GdiPainter::new(
            surf.dc,
            Size {
                w: PANEL_W_LP,
                h: PANEL_H_LP,
            },
            96,
        );
        let mut panel = WeatherPanel::default();
        panel.paint(&mut gp, &Theme::dark(), Some(&w), &[], false, now);
        assert_eq!(panel.scroll, 0);
        assert!(!panel.hits.iter().any(|(_, h)| *h == WxHit::Earlier));
        assert!(panel.hits.iter().any(|(_, h)| *h == WxHit::Later));
        // koliesko: jeden zarez dole = o 2 hodiny neskor; male kroky sa scitaju; nikdy za koniec
        assert!(panel.wheel(-120));
        assert_eq!(panel.scroll, 2);
        assert!(!panel.wheel(-30));
        assert!(panel.wheel(-30));
        assert_eq!(panel.scroll, 3);
        assert!(panel.scroll_by(100));
        assert_eq!(panel.scroll, 24 - VISIBLE_HOURS);
        assert!(!panel.scroll_by(1));
        assert!(panel.wheel(120 * 50));
        assert_eq!(panel.scroll, 0);
        // iny den zacina rano
        panel.select_day(3);
        assert_eq!(panel.scroll, DAY_START_HOUR);
    }

    #[test]
    fn temperatures_run_from_violet_through_green_to_red_and_stay_readable_on_light() {
        let (cold, zero, mild, hot) = (
            temp_color(-20.0),
            temp_color(0.0),
            temp_color(12.0),
            temp_color(35.0),
        );
        assert!(cold.b > cold.r && cold.b > cold.g, "{cold:?}");
        assert!(zero.b > zero.r, "{zero:?}");
        assert!(mild.g > mild.r && mild.g > mild.b, "{mild:?}");
        assert!(hot.r > hot.g && hot.r > hot.b, "{hot:?}");
        assert_eq!(temp_color(f64::NAN), temp_color(-99.0));
        // cisla su citatelne na svetlej aj tmavej teme a farba ostava (zlta nezosedne)
        for th in [Theme::light(), Theme::dark()] {
            for t in [-20.0, -10.0, 0.0, 8.0, 18.0, 30.0] {
                let c = temp_ink(t, th.background);
                assert!(
                    contrast(c, th.background) >= 4.5,
                    "{t} {:?}: {c:?}",
                    th.dark
                );
            }
        }
        let warm = temp_ink(20.0, Theme::light().background);
        assert!(warm.r > warm.b, "{warm:?}");
        // krivka: plocha pod ciarou je priehladnejsia nez ciara, nad ciarou nic
        let img = curve_rgba(
            40,
            30,
            &[(5.0, 10.0, 5.0), (35.0, 10.0, 5.0)],
            2.0,
            &Theme::dark(),
        );
        let a = |x: usize, y: usize| img[y * 40 + x].a;
        assert!(a(20, 10) > 200 && a(20, 2) == 0 && a(20, 16) > 0 && a(20, 16) < a(20, 10));
        // skok (5° -> -3° -> -3°): ciara medzi bodmi nejde pod najnizsi bod
        let img = curve_rgba(
            60,
            40,
            &[(5.0, 5.0, 5.0), (25.0, 30.0, -3.0), (45.0, 30.0, -3.0)],
            2.0,
            &Theme::dark(),
        );
        let lowest = (0..60)
            .filter_map(|x| (0..40).rev().find(|y| img[y * 60 + x].a > 200))
            .max()
            .unwrap();
        assert!(lowest <= 31, "{lowest}");
    }

    /// Nahlady: `TRANSOM_PANEL_PNG=<dir> cargo test -p transom-app weather_panel::tests::panel_png -- --ignored`.
    #[test]
    #[ignore]
    fn panel_png() {
        let Some(dir) = std::env::var_os("TRANSOM_PANEL_PNG") else {
            return;
        };
        let _g = crate::test_lang::guard();
        let w = sample();
        let mut hot = sample();
        for h in &mut hot.hours {
            h.temp = 18.0 + (h.hour as f64 - 4.0).abs().min(10.0) * 1.6;
            h.precip = None;
        }
        hot.temp = 27.0;
        let mut flat = sample();
        for h in &mut flat.hours {
            h.temp = 1.0 + (h.hour % 2) as f64 * 0.4;
        }
        let one = vec![];
        // (nazov, pocasie, den, teraz, tmava tema, dpi, sipka spat, miesta)
        type Case<'a> = (
            &'a str,
            &'a Weather,
            usize,
            i64,
            bool,
            u32,
            bool,
            &'a [PlaceChip],
        );
        let cases: [Case; 6] = [
            (
                "today",
                &w,
                0,
                w.hours[14].ts + 600,
                true,
                192,
                false,
                &places(),
            ),
            (
                "late",
                &w,
                0,
                w.hours[22].ts + 1800,
                true,
                192,
                false,
                &places(),
            ),
            ("day3", &w, 2, 0, true, 192, false, &places()),
            ("hot-light", &hot, 0, w.hours[9].ts, false, 192, true, &one),
            ("flat", &flat, 1, 0, true, 96, false, &one),
            (
                "light-96",
                &w,
                0,
                w.hours[14].ts,
                false,
                96,
                true,
                &places(),
            ),
        ];
        for (name, wx, day, now, dark, dpi, back, chips) in cases {
            let sc = dpi as f32 / 96.0;
            let (sw, sh) = (
                (PANEL_W_LP as f32 * sc) as i32,
                (PANEL_H_LP as f32 * sc) as i32,
            );
            let surf = Surface::new(sw, sh);
            {
                let mut gp = GdiPainter::new(surf.dc, Size { w: sw, h: sh }, dpi);
                let mut panel = WeatherPanel::default();
                panel.select_day(day);
                let th = if dark { Theme::dark() } else { Theme::light() };
                let now = if now == 0 { w.hours[14].ts } else { now };
                panel.paint(&mut gp, &th, Some(wx), chips, back, now);
            }
            crate::gallery::save(
                std::path::Path::new(&dir),
                &format!("weather-{name}"),
                &surf,
            );
        }
    }
}
