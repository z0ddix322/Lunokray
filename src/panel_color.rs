//! Each slot keeps the same material from its idle state to an expanded menu.
//! Accents and theme details remain independent of section order.
mod editor;
mod menu;
mod page;
mod view;
pub(crate) use editor::Editor;
pub(crate) use editor::parse_hex;
pub(crate) use menu::MenuStyle;
pub(crate) use view::{
    FIELD_HEIGHT, MARGIN as PICKER_MARGIN, RAIL, entry, field as color_plane, hue_strip, knob,
};

use crate::{
    config::Config,
    layout::{APPS, CONTROL, FAMILIES as N, MUSIC},
    ui::{Draw, GREY, INK, Ui, WHITE},
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Paint {
    pub rgb: u32,
    pub transparency: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Palette {
    pub sections: [Option<Paint>; N],
}

// A damaged colour or a different number of blocks must not discard the
// rest of preferences.json, including the user's wallpaper and shortcuts.
impl<'de> Deserialize<'de> for Palette {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(d)?;
        let mut result = Self::default();
        if let Some(items) = value.get("Sections").and_then(|v| v.as_array()) {
            for (dst, src) in result.sections.iter_mut().zip(items) {
                if src.get("Rgb").is_some() {
                    *dst = serde_json::from_value(src.clone()).ok();
                }
            }
        }
        result.validate();
        Ok(result)
    }
}

impl Palette {
    pub fn validate(&mut self) {
        for p in self.sections.iter_mut().flatten() {
            p.rgb &= 0xff_ffff;
            p.transparency = p.transparency.min(100);
        }
    }
    fn resolved(self, cfg: &Config, slot: usize) -> Paint {
        self.sections[slot].unwrap_or_else(|| {
            let theme = cfg.themes.pick(slot, "");
            // Suggested start for a flat custom colour, matching the central
            // shade and opacity of the current glass as closely as possible.
            let mut transparency = match (cfg.material(), cfg.islands) {
                (1, true) => 17,
                (2, true) => 8,
                (3, true) => 2,
                (1, false) => 39,
                (2, false) => 29,
                (3, false) => 16,
                _ => 0,
            };
            if theme.design != 0 {
                transparency = transparency * 2 / 5;
            }
            Paint {
                rgb: theme.strip_rgb(),
                transparency,
            }
        })
    }
    fn edit(&mut self, slot: Option<usize>, base: [Paint; N], mut change: impl FnMut(&mut Paint)) {
        for (i, p) in self.sections.iter_mut().enumerate() {
            if slot.is_none_or(|s| i == s) {
                change(p.get_or_insert(base[i]));
            }
        }
    }
    fn reset(&mut self, slot: Option<usize>) {
        if let Some(i) = slot {
            self.sections[i] = None;
        } else {
            *self = Self::default();
        }
    }
}

fn luminance(rgb: u32) -> f32 {
    let l = |shift: u32| {
        let v = ((rgb >> shift) & 255) as f32 / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * l(16) + 0.7152 * l(8) + 0.0722 * l(0)
}
fn light(rgb: u32) -> bool {
    luminance(rgb) > 0.188
}

impl Paint {
    pub(crate) fn ink_style(self) -> (bool, bool) {
        (
            self.transparency < 58 && light(self.rgb),
            self.transparency >= 35,
        )
    }
    /// Preserve all application pixels and semantic colours. Only monochrome
    /// strip chrome is inverted, including the battery outline and its inset.
    pub(crate) fn foreground(self, ui: &mut Ui, slot: usize) {
        let (dark_ink, shadow) = self.ink_style();
        if !dark_ink && !shadow {
            return;
        }
        let mut ops = Vec::with_capacity(ui.ops.len() + 8);
        for mut op in std::mem::take(&mut ui.ops) {
            match &mut op {
                Draw::Text(r, text, size, c, weight, center, icon) => {
                    let primary = matches!(*c, WHITE | 0xfffaf9ff | 0xffffffff);
                    let secondary = matches!(*c, GREY | 0xffc6c3cc | 0xffcdcdd5);
                    let tile = slot == MUSIC && r.x < 40.;
                    // Small badges have their own contrasting surface.
                    let badge = slot == APPS && *size <= 11.;
                    if !tile && !badge && (primary || secondary) {
                        if dark_ink {
                            *c = if primary { INK } else { 0xff272832 };
                        } else if shadow {
                            *c = WHITE;
                        }
                        if shadow {
                            let mut offset = *r;
                            offset.y += 0.95;
                            ops.push(Draw::Text(
                                offset,
                                text.clone(),
                                *size,
                                if dark_ink { 0x8cffffff } else { 0xc9000000 },
                                *weight,
                                *center,
                                *icon,
                            ));
                        }
                    } else if dark_ink
                        && slot == CONTROL
                        && *c == INK
                        && *icon
                        && text == "\u{e945}"
                    {
                        *c = WHITE;
                    }
                }
                Draw::Highlight(_, _, c)
                    if dark_ink && slot == APPS && (*c & 0x00ff_ffff) == 0x00ff_ffff =>
                {
                    *c = (*c & 0xff00_0000) | (INK & 0x00ff_ffff);
                }
                Draw::Box(_, _, c) | Draw::Highlight(_, _, c) if dark_ink => {
                    *c = match *c {
                        0x18ffffff | 0x2dffffff | 0x35ffffff | 0x33ffffff => {
                            (*c & 0xff000000) | (INK & 0xffffff)
                        }
                        0x68ffffff | 0xaaffffff | 0xfffaf9ff if slot == CONTROL => {
                            (*c & 0xff000000) | (INK & 0xffffff)
                        }
                        0xff14131b if slot == CONTROL => 0xfff0eff5,
                        _ => *c,
                    };
                }
                _ => {}
            }
            ops.push(op);
        }
        ui.ops = ops;
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Hsv {
    pub hue: f32,
    pub saturation: f32,
    pub value: f32,
}
impl Hsv {
    // At grey and black the original hue is undefined. Preserve the user's
    // last position so moving out of either corner returns to that hue.
    pub(crate) fn from_rgb(rgb: u32, previous: f32) -> Self {
        let [r, g, b] = [16, 8, 0].map(|n| ((rgb >> n) & 255u32) as f32 / 255.);
        let max = r.max(g).max(b);
        let span = max - r.min(g).min(b);
        let hue = if span == 0. {
            previous
        } else if max == r {
            ((g - b) / span).rem_euclid(6.) * 60.
        } else if max == g {
            ((b - r) / span + 2.) * 60.
        } else {
            ((r - g) / span + 4.) * 60.
        };
        Self {
            hue,
            saturation: if max == 0. { 0. } else { span / max },
            value: max,
        }
    }
    pub(crate) fn rgb(self) -> u32 {
        let h = self.hue / 60.;
        let c = self.saturation * self.value;
        let x = c * (1. - (h.rem_euclid(2.) - 1.).abs());
        let [r, g, b] = match (h as u32) % 6 {
            0 => [c, x, 0.],
            1 => [x, c, 0.],
            2 => [0., c, x],
            3 => [0., x, c],
            4 => [x, 0., c],
            _ => [c, 0., x],
        };
        let byte = |v: f32| ((v + (self.value - c)) * 255.).round().clamp(0., 255.) as u32;
        byte(r) << 16 | byte(g) << 8 | byte(b)
    }
}
#[cfg(test)]
mod tests;
