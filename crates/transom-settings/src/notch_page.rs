//! Stranka "Island": ostrov v strede listy (zobrazeny = stred patri jemu) a co smie ukazovat. Kazde spravanie je
//! samostatna volba (`NotchCfg`).
use super::*;

/// Volby vybezku: (id, kluc nazvu, kluc vysvetlenia).
pub(crate) const NOTCH_OPTS: [(&str, &str, &str); 7] = [
    ("island", "notch.island_on", "notch.island_on_note"),
    (
        "island_music",
        "notch.island_music",
        "notch.island_music_note",
    ),
    ("island_ai", "notch.island_ai", "notch.island_ai_note"),
    ("screenshot", "notch.screenshot", "notch.screenshot_note"),
    ("clip_saved", "notch.clip_saved", "notch.clip_saved_note"),
    ("timer", "notch.timer", "notch.timer_note"),
    ("event", "notch.event", "notch.event_note"),
];

pub(crate) fn get(c: &transom_config::Config, id: &str) -> bool {
    let n = &c.notch;
    match id {
        "island" => c.center_locked(),
        "stash" => n.stash,
        "media" => n.media,
        "timer" => n.timer,
        "event" => n.event,
        "clipboard" => n.clipboard,
        "weather" => n.weather,
        "island_music" => n.island_music,
        "island_ai" => n.island_ai,
        "screenshot" => n.screenshot,
        "clip_saved" => n.clip_saved,
        _ => false,
    }
}

pub(crate) fn toggle(c: &mut transom_config::Config, id: &str) {
    let v = !get(c, id);
    if id == "island" {
        // ostrov = polozka v strede listy; zobrazeny zamkne stred (ine polozky sa presunu doprava)
        if let Some(s) = c.layout.items.iter_mut().find(|s| s.id == "shelf") {
            s.visible = v;
        }
        c.enforce_center();
        return;
    }
    let n = &mut c.notch;
    match id {
        "stash" => n.stash = v,
        "media" => n.media = v,
        "timer" => n.timer = v,
        "event" => n.event = v,
        "clipboard" => n.clipboard = v,
        "weather" => n.weather = v,
        "island_music" => n.island_music = v,
        "island_ai" => n.island_ai = v,
        "screenshot" => n.screenshot = v,
        "clip_saved" => n.clip_saved = v,
        _ => {}
    }
}

impl Ui {
    pub(crate) fn paint_notch_page(&mut self, p: &mut dyn Painter, x0: i32, y: i32, w: i32) {
        let th = self.theme;
        let s = p.scale();
        let px = |v: i32| (v as f32 * s).round() as i32;
        let mut y = self.title(p, x0, y, w, "notch.title");
        y = self.notes(p, x0, y, w, &["notch.help"]) + px(12);
        y = self.card_begin(s, y);
        for (id, key, note) in NOTCH_OPTS {
            let on = get(&self.cfg, id);
            let row = Rect::new(x0, y, w, px(28));
            let hit = Hit::NotchOpt(id);
            if self.hover.as_ref() == Some(&hit) {
                p.fill_round_rect(row, px(design::radius::CONTROL), th.hover);
            }
            self.checkbox(
                p,
                Rect::new(row.x + px(4), row.y + px(4), px(20), px(20)),
                on,
            );
            p.draw_text(
                &t(key),
                Rect::new(row.x + px(34), row.y, row.w - px(34), row.h),
                &Ty::Body.style(th.foreground, HAlign::Left),
            );
            self.tag(&hit, t(key), Some(on));
            self.hits.push((row, hit));
            y = self.notes(p, x0 + px(34), y + px(28), w - px(34), &[note]) + px(8);
        }
        self.card_end(s, x0, w, y - px(4));
        y = self.paint_island_look(p, x0, y + px(12), w);
        let _ = y;
    }

    /// Vzhlad kapsuly ostrova: znacka (logo / bez loga / vlastny obrazok), vlastny text a pismo.
    fn paint_island_look(&mut self, p: &mut dyn Painter, x0: i32, y: i32, w: i32) -> i32 {
        let th = self.theme;
        let s = p.scale();
        let px = |v: i32| (v as f32 * s).round() as i32;
        let n = self.cfg.notch.clone();
        let mut y = self.card_begin(s, y);
        y = self.section(p, x0, y, w, &t("notch.look_h"));
        y += self.choice_row(
            p,
            Rect::new(x0, y, w, 0),
            px(crate::CHOICE_LABEL_LP),
            &t("notch.look_mark"),
            vec![
                (
                    t("notch.mark_logo"),
                    Hit::IslandMark("logo"),
                    n.island_mark == "logo",
                ),
                (
                    t("notch.mark_none"),
                    Hit::IslandMark("none"),
                    n.island_mark == "none",
                ),
                (
                    t("notch.mark_image"),
                    Hit::IslandMark("image"),
                    n.island_mark == "image",
                ),
            ],
        );
        // vlastny obrazok: nazov suboru a tlacidlo vyberu
        if n.island_mark == "image" {
            let name = std::path::Path::new(&n.island_image)
                .file_name()
                .map(|f| f.to_string_lossy().into_owned())
                .unwrap_or_else(|| t("notch.image_none"));
            let bt = t("notch.image_pick");
            let bw = design::button_width(p, &design::Button::new(&bt, Kind::Secondary)).min(w / 2);
            let st = Ty::Secondary.style(th.muted, HAlign::Left);
            let shown = fit_text(p, &name, &st, w - bw - px(12));
            p.draw_text(
                &shown,
                Rect::new(x0, y, w - bw - px(12), px(design::CONTROL_H_LP)),
                &st,
            );
            self.button(
                p,
                Rect::new(x0 + w - bw, y, bw, px(design::CONTROL_H_LP)),
                &bt,
                Hit::IslandImage,
                false,
            );
            y += px(design::CONTROL_H_LP) + px(10);
        }
        // text na kapsule (natívne pole; prazdne = bez textu)
        p.draw_text(
            &t("notch.look_text"),
            Rect::new(x0, y, px(crate::CHOICE_LABEL_LP), px(28)),
            &Ty::Body.style(th.foreground, HAlign::Left),
        );
        let lw = px(crate::CHOICE_LABEL_LP);
        let field = Rect::new(x0 + lw, y, (w - lw).min(px(260)), px(28));
        p.fill_round_rect(field, px(design::radius::CONTROL), th.control_edge);
        let b = px(1).max(1);
        p.fill_round_rect(
            Rect::new(field.x + b, field.y + b, field.w - 2 * b, field.h - 2 * b),
            px(design::radius::CONTROL),
            th.placeholder,
        );
        if self.edits[6] == 0 {
            let st = Ty::Body.style(th.foreground, HAlign::Left);
            p.draw_text(
                &n.island_label,
                Rect::new(field.x + px(8), field.y, field.w - px(16), field.h),
                &st,
            );
        }
        self.island_rect = Rect::new(field.x + b, field.y + b, field.w - 2 * b, field.h - 2 * b);
        self.island_scroll = self.scroll;
        y += field.h + px(4);
        y = self.notes(p, x0 + lw, y, w - lw, &["notch.look_text_note"]) + px(10);
        // pismo textu
        let font_name = if n.island_font.is_empty() {
            t("notch.font_default")
        } else {
            n.island_font.clone()
        };
        p.draw_text(
            &t("notch.look_font"),
            Rect::new(x0, y, lw, px(design::CONTROL_H_LP)),
            &Ty::Body.style(th.foreground, HAlign::Left),
        );
        let ft = t("notch.font_pick");
        let fw = design::button_width(p, &design::Button::new(&ft, Kind::Secondary));
        let rt = t("notch.font_reset");
        let rw = design::button_width(p, &design::Button::new(&rt, Kind::Secondary));
        let avail = w - lw;
        let st = Ty::Body.style(th.foreground, HAlign::Left);
        // nazov pisma: tolko miesta, kolko potrebuje (tlacidla hned za nim)
        let name_w =
            (p.measure_text(&font_name, &st).w + px(4)).min((avail - fw - rw - px(20)).max(px(60)));
        let shown = fit_text(p, &font_name, &st, name_w);
        p.draw_text(
            &shown,
            Rect::new(x0 + lw, y, name_w, px(design::CONTROL_H_LP)),
            &st,
        );
        let mut bx = x0 + lw + name_w + px(10);
        if bx + fw > x0 + w {
            // uzke okno: tlacidla pod nazvom
            y += px(design::CONTROL_H_LP) + px(6);
            bx = x0 + lw;
        }
        self.button(
            p,
            Rect::new(bx, y, fw, px(design::CONTROL_H_LP)),
            &ft,
            Hit::IslandFont,
            false,
        );
        if !n.island_font.is_empty() {
            self.button(
                p,
                Rect::new(bx + fw + px(10), y, rw, px(design::CONTROL_H_LP)),
                &rt,
                Hit::IslandFontReset,
                false,
            );
        }
        y += px(design::CONTROL_H_LP);
        self.card_end(s, x0, w, y)
    }
}

/// Vyber pisma (`ChooseFontW`, len pisma obrazovky); vrati nazov rodiny. Zrusenie = `None`.
fn pick_font(owner: HWND, current: &str) -> Option<String> {
    use windows::Win32::Graphics::Gdi::LOGFONTW;
    use windows::Win32::UI::Controls::Dialogs::{
        ChooseFontW, CF_INITTOLOGFONTSTRUCT, CF_NOVERTFONTS, CF_SCREENFONTS, CHOOSEFONTW,
    };
    let mut lf = LOGFONTW::default();
    for (i, c) in current.encode_utf16().take(31).enumerate() {
        lf.lfFaceName[i] = c;
    }
    lf.lfHeight = -16;
    let mut cf = CHOOSEFONTW {
        lStructSize: std::mem::size_of::<CHOOSEFONTW>() as u32,
        hwndOwner: owner,
        lpLogFont: &mut lf,
        Flags: CF_SCREENFONTS | CF_NOVERTFONTS | CF_INITTOLOGFONTSTRUCT,
        ..Default::default()
    };
    // SAFETY: platne struktury zijuce pocas modalneho dialogu.
    let ok = unsafe { ChooseFontW(&mut cf) }.as_bool();
    if !ok {
        return None;
    }
    let len = lf.lfFaceName.iter().position(|&c| c == 0).unwrap_or(32);
    let name = String::from_utf16_lossy(&lf.lfFaceName[..len])
        .trim()
        .to_string();
    (!name.is_empty()).then_some(name)
}

/// Vyber obrazka (`GetOpenFileNameW`, obrazky). Zrusenie = `None`.
fn pick_image(owner: HWND) -> Option<String> {
    use crate::transfer_dialog::{filter_wide, run_dialog, wide0, Kind as DlgKind, Pick, Spec};
    let spec = Spec {
        title: t("notch.image_pick"),
        filter: filter_wide(&[
            (
                &format!(
                    "{} (*.png, *.jpg, *.ico, *.bmp, *.gif)",
                    t("notch.image_filter")
                ),
                "*.png;*.jpg;*.jpeg;*.ico;*.bmp;*.gif",
            ),
            (&format!("{} (*.*)", t("xfer.dlg_all")), "*.*"),
        ]),
        initial: String::new(),
        def_ext: wide0("png"),
    };
    match run_dialog(DlgKind::Open, owner, &spec) {
        Pick::Chosen(p) => Some(p.to_string_lossy().into_owned()),
        _ => None,
    }
}

/// Spusti cakajuci dialog vzhladu ostrova (mimo vypozicky stavu) a ulozi vysledok.
pub(crate) fn run_pending_island(hwnd: HWND) {
    let Some((what, font)) = with_ui(|ui| {
        (
            std::mem::take(&mut ui.pending_island),
            ui.cfg.notch.island_font.clone(),
        )
    }) else {
        return;
    };
    match what {
        1 => {
            if let Some(name) = pick_font(hwnd, &font) {
                with_ui(|ui| {
                    ui.cfg.notch.island_font = name;
                    ui.save();
                });
            }
        }
        2 => {
            let picked = pick_image(hwnd);
            with_ui(|ui| {
                match picked {
                    Some(path) => {
                        ui.cfg.notch.island_image = path;
                        ui.cfg.notch.island_mark = "image".into();
                    }
                    // bez obrazka sa "obrazok" nedrzi: spat na logo
                    None if ui.cfg.notch.island_image.is_empty() => {
                        ui.cfg.notch.island_mark = "logo".into();
                    }
                    None => {}
                }
                ui.save();
            });
        }
        _ => return,
    }
    // SAFETY: prekreslenie vlastneho okna.
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive_tests::Env;

    #[test]
    fn every_notch_option_toggles_and_is_saved() {
        let e = Env::new("notch-opts");
        let mut ui = e.ui();
        ui.click(Hit::Nav(Page::Notch));
        for (id, _, _) in NOTCH_OPTS {
            let before = get(&e.saved(), id);
            ui.click(Hit::NotchOpt(id));
            assert_eq!(get(&e.saved(), id), !before, "{id}");
        }
        let d = transom_config::NotchCfg::default();
        assert!(d.timer && d.event);
        assert!(d.island_music && d.island_ai && d.screenshot && d.clip_saved);
    }
}
