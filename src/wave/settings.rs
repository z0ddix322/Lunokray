//! Wave settings share the dock's strength control and the panel colour
//! picker's HSV surface. The two sets of saved colours stay independent.
use super::{
    Colors,
    colors::{CUSTOM, NAMES, blend},
};
use crate::{
    bar::Bar,
    layout::{CONTROL, MUSIC},
    panel_color::{
        FIELD_HEIGHT, Hsv, PICKER_MARGIN, RAIL, color_plane, hue_strip, knob, parse_hex,
    },
    ui::{CARD, Event, GREY, INK, Image, Kind, Ui, WHITE},
    views,
};
use std::cell::RefCell;

const HEX: &str = "wave:hex";
const PLANE: &str = "wave:track:plane";
const HUE: &str = "wave:track:hue";
const LEFT: f32 = 12.;
const TOP: f32 = 445.;
const HUE_Y: f32 = 577.;

#[derive(Default)]
pub(crate) struct Picker {
    back: &'static str,
    hsv: Hsv,
    hex: String,
    field: RefCell<Option<(u32, Image)>>,
    // The preview uses the draft while dragging. Only the matching Up
    // writes to preferences, so capture loss is equivalent to Escape.
    draft: Option<(Colors, Hsv)>,
    focus: Option<&'static str>,
}

impl Picker {
    fn sync(&mut self, rgb: u32) {
        self.hsv = Hsv::from_rgb(rgb, self.hsv.hue);
        self.hex = format!("#{rgb:06X}");
    }
    fn track(&mut self, id: &str, x: f32, y: f32) {
        let start = ((x - PICKER_MARGIN) / RAIL).clamp(0., 1.);
        if id == HUE {
            self.hsv.hue = start * 360.;
        } else {
            self.hsv.saturation = start;
            self.hsv.value = 1. - ((y - PICKER_MARGIN) / FIELD_HEIGHT).clamp(0., 1.);
        }
    }
}

pub(crate) fn indicator(ui: &mut Ui, colors: Colors, x: f32, y: f32) {
    // At small scales five overlapping chips still show a change of mode.
    let stops = colors.resolve(ui.accent, false);
    for (i, rgb) in stops.into_iter().enumerate() {
        let cx = x + 6. + i as f32 * 11.5;
        ui.rect(cx - 7.5, y - 7.5, 15., 15., 7.5, 0xff262636);
        ui.rect(cx - 6.25, y - 6.25, 12.5, 12.5, 6.25, rgb);
    }
}

fn swatch(stops: [u32; 5]) -> Image {
    let (w, h) = (88, 48);
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let at = 4. * (0.82 * x as f32 / (w - 1) as f32 + 0.18 * y as f32 / (h - 1) as f32);
            let k = (at as usize).min(3);
            let rgb = blend(stops[k], stops[k + 1], (at - k as f32).clamp(0., 1.));
            px.extend((0xff000000 | rgb).to_le_bytes());
        }
    }
    Image::new(w, h, px)
}

impl Bar {
    pub(crate) fn light_player(&self) -> bool {
        self.cfg.panel_colors.sections[MUSIC].is_some_and(|paint| paint.ink_style().0)
    }
    fn wave_accent(&self) -> u32 {
        self.theme_choice(MUSIC, "").color(self.cfg.accent)
    }
    pub(crate) fn wave_colors(&self) -> Colors {
        self.wave_picker.draft.map_or(self.cfg.dock.colors, |d| d.0)
    }
    fn wave_selected(&self) -> u32 {
        let c = self.wave_colors();
        c.stops(self.wave_accent(), self.light_player())[c.slot as usize]
    }
    pub(crate) fn open_wave_picker(&mut self, from: &'static str) {
        self.wave_picker = Picker {
            back: if from == "dock" { "s:dock" } else { "s:look" },
            ..Default::default()
        };
        let rgb = self.wave_selected();
        self.wave_picker.sync(rgb);
    }
    pub(crate) fn wave_settings(&self, ui: &mut Ui) {
        let ed = &self.wave_picker;
        let c = self.wave_colors();
        let accent = self.wave_accent();
        let light = self.light_player();
        views::header(ui, "Волна плеера", ed.back);
        self.wave_top(ui);
        ui.rect(0., 265., 384., 345., 18., CARD);
        ui.text(14., 270., 104., 36., "Палитра", 14., WHITE, 600);
        ui.text(
            115.,
            270.,
            136.,
            36.,
            NAMES[c.preset as usize],
            13.,
            ui.accent,
            600,
        );
        ui.button(
            "wave:reset",
            260.,
            270.,
            116.,
            36.,
            11.,
            "Сбросить палитру и силу волны",
        );
        ui.icon(265., 270., 24., 36., "\u{e72c}", 13., GREY);
        ui.center(291., 270., 84., 36., "Сбросить", 12.6, GREY, 500);
        for (i, name) in NAMES.iter().enumerate() {
            let x = 14. + 52. * i as f32;
            let on = i == c.preset as usize;
            let id = format!("wave:preset:{i}");
            let over = ui.hit(&id, x - 3., 305., 50., 40., name);
            if on || over {
                ui.rect(
                    x - 2.8,
                    310.2,
                    49.6,
                    29.6,
                    11.,
                    if on { WHITE } else { 0x79ffffff },
                );
            }
            ui.rect(x - 1.4, 311.6, 46.8, 26.8, 10., 0xff181826);
            let mut item = c;
            item.preset = i as u8;
            let img = swatch(item.stops(accent, light));
            ui.image(x, 313., 44., 24., 8.5, &img);
            if i as u8 == CUSTOM {
                ui.rect(x + 10.5, 314., 23., 22., 8., 0xb0171325);
                ui.icon(x + 9., 313., 26., 24., "\u{e70f}", 12., 0xfffcfaff);
            }
        }
        ui.rect(12., 353., 360., 36., 12., 0x56050913);
        for (i, label) in ["Градиент", "Один цвет"].iter().enumerate() {
            let x = 15. + 178. * i as f32;
            let id = if i == 0 {
                "wave:gradient"
            } else {
                "wave:solid"
            };
            let on = c.solid == (i == 1);
            if on {
                ui.rect(x, 356., 176., 30., 10., ui.accent);
            }
            ui.button(id, x, 356., 176., 30., 10., label);
            ui.center(
                x,
                356.,
                176.,
                30.,
                label,
                13.,
                if on { INK } else { WHITE },
                600,
            );
        }
        let stops = c.stops(accent, light);
        for (i, rgb) in stops.into_iter().enumerate() {
            let cx = 32. + 45. * i as f32;
            let over = ui.raw_hit(
                &format!("wave:stop:{i}"),
                cx - 21.,
                393.,
                42.,
                42.,
                &format!("#{rgb:06X}"),
            );
            let on = i == c.slot as usize;
            if on || over {
                ui.rect(
                    cx - 18.,
                    396.,
                    36.,
                    36.,
                    18.,
                    if on { WHITE } else { 0x80ffffff },
                );
            }
            ui.rect(cx - 16., 398., 32., 32., 16., 0xff15151d);
            ui.rect(cx - 14., 400., 28., 28., 14., 0xff000000 | rgb);
        }
        let editing = ui.focus == HEX;
        let invalid = editing && parse_hex(&ed.hex).is_none();
        let stroke = if invalid {
            0xffff7e90
        } else if editing {
            ui.accent
        } else {
            0x36ffffff
        };
        ui.rect(252., 397., 120., 34., 11., stroke);
        ui.rect(253.3, 398.3, 117.4, 31.4, 10., 0xff14151e);
        ui.field(HEX, 263., 397., 100., 34., &ed.hex, "#RRGGBB", false);
        let hsv = ed.hsv;
        let active = |id| ed.focus == Some(id) && !editing;
        let key = hsv.hue.to_bits();
        let mut cache = ed.field.borrow_mut();
        if cache.as_ref().is_none_or(|(k, _)| *k != key) {
            *cache = Some((key, color_plane(hsv.hue)));
        }
        if let Some((_, plane)) = &*cache {
            ui.image(LEFT, TOP, RAIL, FIELD_HEIGHT, 11., plane);
        }
        let hot = ui.hit(
            PLANE,
            LEFT - PICKER_MARGIN,
            TOP - PICKER_MARGIN,
            RAIL + 2. * PICKER_MARGIN,
            FIELD_HEIGHT + 2. * PICKER_MARGIN,
            "Яркость и насыщенность",
        );
        knob(
            ui,
            LEFT + hsv.saturation * RAIL,
            TOP + (1. - hsv.value) * FIELD_HEIGHT,
            stops[c.slot as usize],
            hot || active(PLANE),
        );
        let hot = ui.hit(
            HUE,
            LEFT - PICKER_MARGIN,
            HUE_Y - PICKER_MARGIN,
            RAIL + 2. * PICKER_MARGIN,
            34.,
            "Оттенок волны",
        );
        ui.image(LEFT, HUE_Y, RAIL, 14., 7., hue_strip());
        knob(
            ui,
            LEFT + hsv.hue / 360. * RAIL,
            HUE_Y + 7.,
            Hsv {
                hue: hsv.hue,
                saturation: 1.,
                value: 1.,
            }
            .rgb(),
            hot || active(HUE),
        );
    }

    fn wave_commit(&mut self, changed: bool) {
        if changed && !self.safe && self.cfg.save(&self.data).is_err() {
            self.toast("Не удалось сохранить настройки");
        }
        self.dirty(CONTROL);
        self.redraw = true;
    }
    fn sync_wave_hex(&mut self) {
        let rgb = self.wave_selected();
        self.wave_picker.sync(rgb);
    }
    fn finish_wave_hex(&mut self) {
        if self.editor.focus == HEX {
            self.editor.reset();
            self.sync_wave_hex();
            self.dirty(CONTROL);
        }
    }
    pub(crate) fn cancel_wave_drag(&mut self) {
        self.wave.drag = None;
        if let Some((_, hsv)) = self.wave_picker.draft.take() {
            self.sync_wave_hex();
            self.wave_picker.hsv = hsv;
        }
        self.dirty(CONTROL);
    }
    fn update_wave_stop(&mut self, save: bool) {
        let rgb = self.wave_picker.hsv.rgb();
        let mut next = self.cfg.dock.colors;
        next.set_rgb(rgb, self.wave_accent(), self.light_player());
        self.wave_picker.hex = format!("#{rgb:06X}");
        if save {
            let changed = self.cfg.dock.colors != next;
            self.wave_picker.draft = None;
            self.cfg.dock.colors = next;
            self.wave_commit(changed);
        } else if let Some((draft, _)) = &mut self.wave_picker.draft {
            *draft = next;
            self.dirty(CONTROL);
        }
    }
    fn nudge_wave(&mut self, id: &'static str, steps: i32, vertical: bool) {
        let delta = steps.clamp(-360, 360) as f32;
        let v = &mut self.wave_picker.hsv;
        if id == HUE {
            v.hue = (v.hue + delta).clamp(0., 360.);
        } else if vertical {
            v.value = (v.value + delta / 100.).clamp(0., 1.);
        } else {
            v.saturation = (v.saturation + delta / 100.).clamp(0., 1.);
        }
        self.wave_picker.focus = Some(id);
        self.update_wave_stop(true);
    }
    pub(crate) fn wave_event(&mut self, event: &Event) -> bool {
        let id = event.id.as_str();
        let before = self.cfg.dock;
        if id == HEX {
            if let Kind::Change(text) = &event.kind {
                if let Some(rgb) = parse_hex(text) {
                    let (accent, light) = (self.wave_accent(), self.light_player());
                    self.cfg.dock.colors.set_rgb(rgb, accent, light);
                    self.sync_wave_hex();
                }
                self.wave_picker.hex = text.chars().take(16).collect();
                self.wave_commit(before != self.cfg.dock);
            }
            return true;
        }
        if matches!(event.kind, Kind::Click | Kind::Down | Kind::Wheel(_)) {
            self.finish_wave_hex();
            if id == "dock:strength" {
                self.wave_picker.focus = None;
            }
        }
        let Some(key) = id.strip_prefix("wave:") else {
            return false;
        };
        if matches!(id, PLANE | HUE) {
            let track = if id == HUE { HUE } else { PLANE };
            let ed = &mut self.wave_picker;
            match event.kind {
                Kind::Down | Kind::Drag | Kind::Up => {
                    if event.kind == Kind::Down {
                        ed.draft = Some((self.cfg.dock.colors, ed.hsv));
                        ed.focus = Some(track);
                    }
                    if ed.draft.is_some() && ed.focus == Some(track) {
                        ed.track(id, event.x, event.y);
                        self.update_wave_stop(event.kind == Kind::Up);
                    }
                }
                Kind::Wheel(steps) if ed.draft.is_none() => self.nudge_wave(track, steps, true),
                _ => {}
            }
            return true;
        }
        if event.kind != Kind::Click || self.wave_picker.draft.is_some() {
            return true;
        }
        let (op, idx) = key.split_once(':').unwrap_or((key, ""));
        let i = idx.parse::<u8>().unwrap_or(u8::MAX);
        match op {
            "reset" => {
                let defaults = crate::dock::Options::default();
                self.cfg.dock.strength = defaults.strength;
                // Keep the personal mix available even after going back to Tide.
                self.cfg.dock.colors.preset = 0;
                self.cfg.dock.colors.slot = 0;
                self.cfg.dock.colors.solid = false;
            }
            "preset" if i <= CUSTOM => self.cfg.dock.colors.preset = i,
            "stop" if i < 5 => self.cfg.dock.colors.slot = i,
            "solid" | "gradient" => self.cfg.dock.colors.solid = op == "solid",
            _ => return true,
        }
        self.wave_picker.focus = None;
        self.sync_wave_hex();
        self.wave_commit(before != self.cfg.dock);
        true
    }
    pub(crate) fn wave_key(&mut self, key: u32, shift: bool) -> bool {
        if self.press.is_some() {
            return false;
        }
        if self.editor.focus == HEX {
            if !matches!(key, 9 | 13 | 27) {
                return false;
            }
            if key == 13 && parse_hex(&self.wave_picker.hex).is_none() {
                return true;
            }
            self.finish_wave_hex();
            if key == 9 {
                self.wave_picker.focus = Some(if shift { HUE } else { PLANE });
            }
            return true;
        }
        if key == 9 {
            self.wave_picker.focus = match (self.wave_picker.focus, shift) {
                (Some(PLANE), false) => Some(HUE),
                (Some(HUE), true) => Some(PLANE),
                _ => {
                    self.set_focus(HEX.into());
                    self.editor.base = 0;
                    None
                }
            };
            self.dirty(CONTROL);
            return true;
        }
        let step = match key {
            37 | 40 => -1,
            38 | 39 => 1,
            36 => -360,
            35 => 360,
            _ => return false,
        };
        let delta = if shift { step * 5 } else { step };
        if let Some(id) = self.wave_picker.focus {
            self.nudge_wave(id, delta, matches!(key, 38 | 40));
        } else {
            let old = self.cfg.dock.strength;
            self.cfg.dock.strength = (i32::from(old) + delta).clamp(1, 100) as u8;
            let changed = !self.cfg.dock.wave || old != self.cfg.dock.strength;
            self.cfg.dock.wave = true;
            self.wave_commit(changed);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wave_picker_covers_all_hues_and_both_plane_corners() {
        let mut p = Picker::default();
        p.track(HUE, PICKER_MARGIN + RAIL / 3., 0.);
        p.track(PLANE, RAIL + PICKER_MARGIN, PICKER_MARGIN);
        assert_eq!(p.hsv.rgb(), 0x00ff00);
        p.track(PLANE, -10., -50.);
        assert_eq!(p.hsv.rgb(), 0xffffff);
        p.track(PLANE, RAIL * 1.5, FIELD_HEIGHT * 1.5);
        assert_eq!(p.hsv.rgb(), 0);
    }
    #[test]
    fn preset_images_span_the_full_palette() {
        let colors = [0xff0044, 0x5522aa, 0x005500, 0x00aabb, 0xffddaa];
        let image = swatch(colors);
        let sample =
            |i: usize| u32::from_le_bytes(image.bgra[i..i + 4].try_into().unwrap()) & 0xffffff;
        assert_eq!(sample(0), colors[0]);
        assert_eq!(sample(image.bgra.len() - 4), colors[4]);
    }
}
