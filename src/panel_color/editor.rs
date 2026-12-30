use super::view::{FIELD_HEIGHT, MARGIN, RAIL, SWATCHES};
use super::{Config, Hsv, N, Paint, Palette};
use crate::{
    bar::Bar,
    ui::{Event, Kind},
};

pub(super) const HEX: &str = "color:hex";
pub(super) const PLANE: usize = 0;
pub(super) const HUE: usize = 1;
pub(super) const ALPHA: usize = 2;

#[derive(Default)]
pub(crate) struct Editor {
    pub(super) initial: Palette,
    pub(super) slot: Option<usize>,
    pub(super) hsv: Hsv,
    pub(super) focus: Option<usize>,
    pub(super) hex: String,
    pub(super) field: std::cell::RefCell<Option<(u32, crate::ui::Image)>>,
    drag: Option<(Palette, Hsv)>,
}

pub(crate) fn parse_hex(text: &str) -> Option<u32> {
    let v = text.trim();
    let v = v.strip_prefix('#').unwrap_or(v);
    if v.len() != 6 || !v.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(v, 16).ok()
}

impl Editor {
    pub(crate) fn open(&mut self, cfg: &Config) {
        *self = Self {
            initial: cfg.panel_colors,
            ..Default::default()
        };
        self.sync(cfg);
    }
    pub(super) fn paint(&self, cfg: &Config) -> Paint {
        cfg.panel_colors.resolved(cfg, self.slot.unwrap_or(0))
    }
    fn sync(&mut self, cfg: &Config) {
        let p = self.paint(cfg);
        self.hsv = Hsv::from_rgb(p.rgb, self.hsv.hue);
        self.hex = format!("#{:06X}", p.rgb);
        self.focus = None;
    }
    fn change(&self, cfg: &mut Config, op: impl FnMut(&mut Paint)) {
        let base = std::array::from_fn(|i| cfg.panel_colors.resolved(cfg, i));
        cfg.panel_colors.edit(self.slot, base, op);
    }
    fn tint(&mut self, cfg: &mut Config) {
        let rgb = self.hsv.rgb();
        self.change(cfg, |p| p.rgb = rgb);
        self.hex = format!("#{rgb:06X}");
    }
    fn select_rgb(&mut self, cfg: &mut Config, rgb: u32) {
        self.change(cfg, |p| p.rgb = rgb);
        self.sync(cfg);
    }
    fn set_track(&mut self, cfg: &mut Config, index: usize, x: f32, y: f32) {
        let t = ((x - MARGIN) / RAIL).clamp(0., 1.);
        match index {
            PLANE => {
                self.hsv.saturation = t;
                self.hsv.value = 1. - ((y - MARGIN) / FIELD_HEIGHT).clamp(0., 1.);
                self.tint(cfg);
            }
            HUE => {
                self.hsv.hue = t * 360.;
                self.tint(cfg);
            }
            ALPHA => self.change(cfg, |p| p.transparency = (t * 100.).round() as u8),
            _ => return,
        }
        self.focus = Some(index);
    }
    fn nudge(&mut self, cfg: &mut Config, i: usize, steps: i32, vertical: bool) {
        let step = steps.clamp(-360, 360);
        match i {
            PLANE => {
                let v = if vertical {
                    &mut self.hsv.value
                } else {
                    &mut self.hsv.saturation
                };
                *v = (*v + step as f32 / 100.).clamp(0., 1.);
                self.tint(cfg);
            }
            HUE => {
                self.hsv.hue = (self.hsv.hue + step as f32).clamp(0., 360.);
                self.tint(cfg);
            }
            ALPHA => self.change(cfg, |p| {
                p.transparency = (p.transparency as i32 + step).clamp(0, 100) as u8
            }),
            _ => return,
        }
        self.focus = Some(i);
    }
}

impl Bar {
    fn color_redraw(&mut self, before: Palette, save: bool) {
        let after = self.cfg.panel_colors;
        if before != after {
            self.sync_context_style();
        }
        // The material is composited below the cached glyphs. Rebuild the
        // strip artwork only when its contrast, shadow or theme changes.
        for (i, (a, b)) in before.sections.into_iter().zip(after.sections).enumerate() {
            if a.map(Paint::ink_style) != b.map(Paint::ink_style) {
                self.dirty(i);
            }
        }
        self.dirty(N);
        if save && !self.safe && self.cfg.save(&self.data).is_err() {
            self.toast("Не удалось сохранить настройки");
        }
    }
    pub(crate) fn cancel_color_drag(&mut self) {
        if let Some((restore, hsv)) = self.colors.drag.take() {
            let before = std::mem::replace(&mut self.cfg.panel_colors, restore);
            self.colors.sync(&self.cfg);
            self.colors.hsv = hsv;
            self.color_redraw(before, false);
        }
    }
    fn stop_hex(&mut self) {
        if self.editor.focus == HEX {
            self.editor.reset();
            self.colors.sync(&self.cfg);
            self.dirty(N);
        }
    }
    pub(crate) fn color_event(&mut self, e: &Event) -> bool {
        let Some(id) = e.id.strip_prefix("color:") else {
            return false;
        };
        let before = self.cfg.panel_colors;
        if let Kind::Change(text) = &e.kind
            && e.id == HEX
        {
            if let Some(rgb) = parse_hex(text) {
                self.colors.select_rgb(&mut self.cfg, rgb);
            }
            self.colors.hex = text.chars().take(16).collect();
            self.color_redraw(before, before != self.cfg.panel_colors);
            return true;
        }
        if e.id == HEX {
            return true;
        }
        if matches!(e.kind, Kind::Click | Kind::Down | Kind::Wheel(_)) {
            self.stop_hex();
        }
        let (op, idx) = id.split_once(':').unwrap_or((id, ""));
        let i = idx.parse::<usize>().unwrap_or(usize::MAX);
        match (&e.kind, op) {
            (Kind::Down, "track") if i <= ALPHA => {
                self.colors.drag = Some((before, self.colors.hsv));
                self.colors.set_track(&mut self.cfg, i, e.x, e.y);
                self.color_redraw(before, false);
                return true;
            }
            (Kind::Drag | Kind::Up, "track") if i <= ALPHA && self.colors.drag.is_some() => {
                self.colors.set_track(&mut self.cfg, i, e.x, e.y);
                let save = e.kind == Kind::Up
                    && self
                        .colors
                        .drag
                        .take()
                        .is_some_and(|(start, _)| start != self.cfg.panel_colors);
                self.color_redraw(before, save);
                return true;
            }
            _ if self.colors.drag.is_some() => return true,
            (Kind::Wheel(n), "track" | "row") if i <= ALPHA => {
                self.colors.nudge(&mut self.cfg, i, *n, i == PLANE)
            }
            (Kind::Click, "scope") if i <= N => {
                self.colors.slot = i.checked_sub(1);
                self.colors.sync(&self.cfg);
            }
            (Kind::Click, "swatch") if i < SWATCHES.len() => {
                self.colors.select_rgb(&mut self.cfg, SWATCHES[i])
            }
            (Kind::Click, "theme" | "undo") => {
                if op == "theme" {
                    self.cfg.panel_colors.reset(self.colors.slot);
                } else {
                    self.cfg.panel_colors = self.colors.initial;
                }
                self.colors.sync(&self.cfg);
            }
            (Kind::Click, "done") => {
                self.close(true);
                return true;
            }
            _ => return true,
        }
        self.color_redraw(before, before != self.cfg.panel_colors);
        true
    }
    pub(crate) fn color_key(&mut self, key: u32, shift: bool) -> bool {
        if self.press.is_some() {
            return false;
        }
        if self.editor.focus == HEX {
            if !matches!(key, 9 | 13 | 27) {
                return false;
            }
            if key == 13 && parse_hex(&self.colors.hex).is_none() {
                return true;
            }
            self.stop_hex();
            if key == 9 {
                self.colors.focus = Some(if shift { ALPHA } else { PLANE });
            }
            return true;
        }
        if key == 13 {
            self.close(true);
            return true;
        }
        if key == 9 {
            self.colors.focus = match (self.colors.focus, shift) {
                (Some(PLANE), true) | (Some(ALPHA), false) => {
                    self.set_focus(HEX.into());
                    self.editor.base = 0;
                    None
                }
                (Some(i), true) => Some(i - 1),
                (Some(i), false) => Some(i + 1),
                (None, _) => Some(ALPHA),
            };
            self.dirty(N);
            return true;
        }
        let steps = match key {
            35 => 360,
            36 => -360,
            37 | 40 => {
                if shift {
                    -10
                } else {
                    -1
                }
            }
            38 | 39 => {
                if shift {
                    10
                } else {
                    1
                }
            }
            _ => return false,
        };
        let i = self.colors.focus.unwrap_or(ALPHA);
        let before = self.cfg.panel_colors;
        self.colors
            .nudge(&mut self.cfg, i, steps, matches!(key, 38 | 40));
        self.color_redraw(before, before != self.cfg.panel_colors);
        true
    }
}
