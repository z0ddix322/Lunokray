//! The saved preference is independent of the monitor DPI. The colour of
//! the Accent variant is resolved only when it is displayed or published.
use crate::config::Config;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub(crate) enum Palette {
    Dark,
    Accent,
    Aqua,
    #[default]
    #[serde(other)]
    Classic,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub(crate) struct Design {
    pub palette: Palette,
    pub scale: u16,
    pub animated: bool,
    #[serde(skip)]
    pub accent: u32,
}

impl Default for Design {
    fn default() -> Self {
        Self {
            palette: Palette::Classic,
            scale: 100,
            animated: true,
            accent: crate::config::COLORS[0],
        }
    }
}

pub(super) const PALETTES: [Palette; 4] = [
    Palette::Classic,
    Palette::Dark,
    Palette::Accent,
    Palette::Aqua,
];
pub(super) const SCALES: [u16; 6] = [75, 100, 125, 150, 175, 200];

impl Design {
    pub(crate) fn validate(&mut self) {
        self.scale = *SCALES
            .iter()
            .min_by_key(|s| s.abs_diff(self.scale))
            .unwrap_or(&100);
    }
    pub(crate) fn from_config(cfg: &Config) -> Self {
        let mut design = cfg.pointer_style;
        design.validate();
        design.animated &= cfg.motion;
        if design.palette == Palette::Accent {
            design.accent = cfg.color();
        }
        design
    }
    pub(super) fn pixels(self, nominal: u32) -> u32 {
        ((nominal.clamp(1, 256) * u32::from(self.scale) + 50) / 100).clamp(16, 256)
    }
    // A window property contains only an RGB value and three bounded indices.
    // Zero means "use the original cursors" for every collaborating window.
    pub(super) fn code(self) -> usize {
        let palette = PALETTES
            .iter()
            .position(|&p| p == self.palette)
            .unwrap_or_default();
        let size = SCALES.iter().position(|&s| s == self.scale).unwrap_or(1);
        (((self.accent & 0x00ff_ffff) as usize) << 8)
            | (palette << 5)
            | (usize::from(self.animated) << 4)
            | (size + 1)
    }
    pub(super) fn decode(code: usize) -> Option<Self> {
        if code & 0x80 != 0 || code > u32::MAX as usize {
            return None;
        }
        let index = (code & 15).checked_sub(1)?;
        Some(Self {
            palette: PALETTES[(code >> 5) & 3],
            scale: *SCALES.get(index)?,
            animated: code & 16 != 0,
            accent: 0xff00_0000 | ((code as u32) >> 8),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_choices_are_shared_by_the_menu_and_the_player_without_a_file_read() {
        for palette in PALETTES {
            for animated in [false, true] {
                for scale in SCALES {
                    for accent in crate::config::COLORS {
                        let design = Design {
                            palette,
                            animated,
                            scale,
                            accent,
                        };
                        assert_eq!(Design::decode(design.code()), Some(design));
                        assert!((16..=256).contains(&design.pixels(256)));
                        assert_eq!(design.pixels(32) * 3, design.pixels(96));
                    }
                }
            }
        }
        for invalid in [0, 7, 0x82, usize::MAX] {
            assert_eq!(Design::decode(invalid), None);
        }
    }

    #[test]
    fn old_profiles_keep_the_original_art_and_only_the_accent_variant_tracks_the_bar() {
        let mut c: Config = serde_json::from_str(r#"{"CustomPointers":true}"#).unwrap();
        assert_eq!(Design::from_config(&c), Design::default());
        c.accent = 4;
        assert_eq!(Design::from_config(&c), Design::default());
        c.pointer_style.palette = Palette::Accent;
        c.pointer_style.scale = 124;
        let resolved = Design::from_config(&c);
        assert_eq!(resolved.accent, c.color());
        assert_eq!(resolved.scale, 125);
        assert_eq!((resolved.pixels(32), resolved.pixels(96)), (40, 120));
        let saved = serde_json::to_value(&c).unwrap();
        assert!(saved["PointerStyle"].get("Accent").is_none());
        c.motion = false;
        assert!(!Design::from_config(&c).animated);
    }
}
