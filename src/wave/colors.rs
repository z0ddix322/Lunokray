//! Five editable colour stops. Choosing a built-in palette does not overwrite
//! the user's last mix, and a single tint keeps all five stops for later.
use serde::{Deserialize, Serialize};

pub(super) const NAMES: [&str; 7] = ["Прилив", "Закат", "Аврора", "Неон", "Огонь", "Мята", "Своя"];
pub(super) const CUSTOM: u8 = (NAMES.len() - 1) as u8;
const BASE: [u32; 5] = [0x9183ff, 0x31edee, 0x70bcff, 0xaa78ff, 0x45e1ff];
const LIGHT: [u32; 5] = [0x145be9, 0x007392, 0x6435d5, 0x144ce2, 0x008ca1];
const PRESETS: [[u32; 5]; CUSTOM as usize] = [
    BASE,
    [0xff8c78, 0xffc674, 0xff7289, 0xe075ff, 0x9c83ff],
    [0x718aff, 0x34e1ed, 0x5effb7, 0x46c9ff, 0xa184ff],
    [0xf376ff, 0xb45eff, 0x6f75ff, 0x29dbff, 0xec66ff],
    [0xff485c, 0xff8738, 0xffed86, 0xffab49, 0xff4a39],
    [0x1acfae, 0x5bffd2, 0xb9ffd9, 0x77f39e, 0x2ae0ca],
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub(crate) struct Colors {
    pub(super) preset: u8,
    pub(super) slot: u8,
    pub(super) solid: bool,
    custom: [u32; 5],
}
impl Default for Colors {
    fn default() -> Self {
        Self {
            preset: 0,
            slot: 0,
            solid: false,
            custom: BASE,
        }
    }
}

pub(super) fn blend(a: u32, b: u32, t: f32) -> u32 {
    let channel = |s: u32| {
        let v = ((a >> s) & 255) as f32;
        let w = ((b >> s) & 255) as f32;
        ((v + (w - v) * t).round() as u32) << s
    };
    channel(0) | channel(8) | channel(16)
}
impl Colors {
    pub fn validate(&mut self) {
        if self.preset > CUSTOM {
            self.preset = 0;
        }
        self.slot = self.slot.min(4);
        self.custom = self.custom.map(|c| c & 0x00ff_ffff);
    }
    pub(super) fn stops(self, accent: u32, light: bool) -> [u32; 5] {
        // Only the original palette follows the theme. A picked colour should
        // match its HEX field, even when the panel accent or glass changes.
        if self.preset == 0 {
            let paint = if light { LIGHT } else { BASE };
            std::array::from_fn(|i| blend(paint[i], accent, if i == 3 { 0.52 } else { 0.09 }))
        } else {
            PRESETS
                .get(self.preset as usize)
                .copied()
                .unwrap_or(self.custom)
        }
    }
    pub fn resolve(self, accent: u32, light: bool) -> [u32; 5] {
        let all = self.stops(accent, light).map(|c| c | 0xff00_0000);
        if self.solid {
            [all[self.slot.min(4) as usize]; 5]
        } else {
            all
        }
    }
    pub(super) fn set_rgb(&mut self, rgb: u32, accent: u32, light: bool) {
        self.custom = self.stops(accent, light);
        self.custom[self.slot.min(4) as usize] = rgb & 0x00ff_ffff;
        self.preset = CUSTOM;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_defaults_and_custom_stops_survive_relaunch_and_preset_changes() {
        let mut o: crate::dock::Options =
            serde_json::from_str(r#"{"Strength":43,"Lens":false}"#).unwrap();
        assert_eq!(o.strength, 43);
        assert!(!o.lens);
        assert_eq!(o.colors, Colors::default());
        let a = 0xff8844ff;
        o.colors.preset = 2;
        let mut expect = o.colors.stops(a, false);
        for i in [3, 0, 4, 1, 2] {
            o.colors.slot = i;
            let rgb = 0x203040 + u32::from(i) * 0x03010a;
            o.colors.set_rgb(rgb, a, false);
            expect[i as usize] = rgb;
            assert_eq!(o.colors.stops(a, true), expect);
        }
        o.colors.preset = 4;
        assert_ne!(o.colors.stops(a, false), expect);
        let mut read: crate::dock::Options =
            serde_json::from_str(&serde_json::to_string(&o).unwrap()).unwrap();
        read.colors.preset = CUSTOM;
        assert_eq!(read.colors.stops(0xffff0000, true), expect);
        assert_eq!(read.strength, 43);
    }
    #[test]
    fn one_colour_is_independent_of_theme_and_preserves_every_other_stop() {
        let mut p = Colors {
            slot: 3,
            ..Default::default()
        };
        p.set_rgb(0x43210f, 0xff556677, false);
        let original = p;
        p.solid = true;
        assert_eq!(p.resolve(0xffffffff, true), [0xff43210f; 5]);
        p.solid = false;
        assert_eq!(p, original);
        assert_eq!(p.resolve(0xffffffff, true)[3], 0xff43210f);
    }
    #[test]
    fn invalid_indices_never_reach_the_renderer() {
        let mut p = Colors {
            preset: 220,
            slot: 200,
            solid: true,
            custom: [0xffffffff; 5],
        };
        assert_eq!(p.resolve(0, true), [0xffffffff; 5]);
        p.validate();
        assert_eq!((p.preset, p.slot, p.custom), (0, 4, [0xffffff; 5]));
        for i in 0..=CUSTOM {
            p.preset = i;
            assert!(p.resolve(0, true).iter().all(|c| c >> 24 == 255));
        }
    }
}
