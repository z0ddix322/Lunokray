//! A context menu uses a snapshot of the strip for the entire popup,
//! including flyouts. No dialog, Shell object or brush crosses threads.
use super::{Paint, luminance};
use crate::{
    config::Config,
    layout::APPS,
    themes::Choice,
    ui::{Draw, GREY, INK, Ui, WHITE},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct MenuStyle {
    pub paint: Option<Paint>,
    pub theme: Choice,
    pub accent: u32,
    pub glass_tint: u32,
    pub glass: u8,
    pub islands: bool,
    pub height: f32,
    pub radius: f32,
    pub scale: f32,
}
impl Default for MenuStyle {
    // The sample renderer and isolated tests have no live configuration.
    fn default() -> Self {
        let mut sample = Self::from_config(&Config::default(), 0.);
        sample.glass = 0;
        sample
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Ink {
    pub text: u32,
    pub secondary: u32,
    pub symbol: u32,
    pub disabled: u32,
    pub accent: u32,
    pub danger: u32,
    pub rule: u32,
    pub hover: u32,
    pub pressed: u32,
    pub radius: f32,
    shadow: Option<u32>,
}

fn contrast(fg: u32, bg: u32) -> f32 {
    let a = luminance(fg) + 0.05;
    let b = luminance(bg) + 0.05;
    a.max(b) / a.min(b)
}
pub(super) fn readable(fg: u32, bg: u32, text: u32, ratio: f32) -> u32 {
    let mut c = fg;
    for _ in 0..5 {
        if contrast(c, bg) >= ratio {
            return c;
        }
        let mix = |n: u32| (((c >> n) & 255) + ((text >> n) & 255)) / 2;
        c = 0xff000000 | mix(16) << 16 | mix(8) << 8 | mix(0);
    }
    text
}

impl MenuStyle {
    pub fn from_config(cfg: &Config, reserved: f32) -> Self {
        let theme = cfg.themes.pick(APPS, "");
        Self {
            paint: cfg.panel_colors.sections[APPS],
            theme,
            accent: theme.color(cfg.accent),
            glass_tint: cfg.color(),
            glass: cfg.material(),
            islands: cfg.islands,
            height: cfg.strip_height(reserved),
            radius: if cfg.flat { 18. } else { 26. },
            scale: cfg.sizes.menu_scale(),
        }
    }

    pub fn ink(self) -> Ink {
        let (dark, shadow) = self.paint.map_or((false, false), Paint::ink_style);
        let text = if dark { INK } else { WHITE };
        let bg = self.paint.map_or_else(|| self.theme.strip_rgb(), |p| p.rgb);
        // Where the wallpaper dominates the tint, outline the glyphs only.
        // A second opaque surface would undo the user's transparency.
        let airy = self.paint.is_some_and(|p| p.transparency >= 58);
        let visible = |color, ratio| {
            if airy {
                color
            } else {
                readable(color, bg, text, ratio)
            }
        };
        let accent = visible(self.accent, 3.);
        let danger = visible(if dark { 0xffae1333 } else { 0xffff969d }, 4.5);
        let secondary = visible(
            if dark {
                0xff41414a
            } else if airy {
                0xffeeedf6
            } else {
                GREY
            },
            4.,
        );
        Ink {
            text,
            secondary,
            symbol: visible(if dark { 0xff23242e } else { 0xffe6e5f0 }, 4.),
            disabled: if dark { 0xff62636b } else { 0xff848592 },
            accent,
            danger,
            rule: if dark { 0x23000000 } else { 0x20ffffff },
            hover: if dark { 0x16000000 } else { 0x1affffff },
            pressed: if dark { 0x29000000 } else { 0x2dffffff },
            radius: self.radius - 9.,
            shadow: shadow.then_some(if dark { 0x9cffffff } else { 0xd0000000 }),
        }
    }
    pub fn desktop_content(self, ui: &mut Ui, ink: Ink) {
        if self.paint.is_none() {
            self.theme.decorate(ui, 0., self.glass != 0, None);
            if let Some(Draw::Gradient(_, radius, ..)) = ui.ops.first_mut() {
                *radius = self.radius;
            }
        }
        ink.shade_text(ui);
    }

    // The Dock's menu can have its own theme. A custom strip tint takes
    // precedence over its fill, while image data and the hit map stay intact.
    pub fn dock_content(self, ui: &mut Ui) {
        let ink = self.ink();
        for op in &mut ui.ops {
            match op {
                Draw::Text(_, _, _, c, ..) if *c == WHITE => *c = ink.text,
                Draw::Text(_, _, _, c, ..) if *c == GREY => *c = ink.symbol,
                Draw::Text(_, _, _, c, ..) if *c == ui.accent => *c = ink.accent,
                Draw::Line(_, _, _, _, _, c) => *c = ink.rule,
                Draw::Box(_, r, c) if *c == 0xff25252d => {
                    *c = ink.hover;
                    *r = ink.radius;
                }
                Draw::Highlight(_, r, c) => {
                    *r = ink.radius;
                    *c = if *c == 0x2dffffff {
                        ink.pressed
                    } else {
                        ink.hover
                    };
                }
                _ => {}
            }
        }
        ink.shade_text(ui);
    }
}
impl Ink {
    pub fn highlight(self, danger: bool, held: bool, active: bool) -> u32 {
        if danger {
            return if held { 0x52f55764 } else { 0x30f55764 };
        }
        if held {
            return self.pressed;
        }
        if active {
            return 0x22000000 | (self.accent & 0x00ffffff);
        }
        self.hover
    }
    fn shade_text(self, ui: &mut Ui) {
        let Some(shadow) = self.shadow else { return };
        let mut shaded = Vec::with_capacity(ui.ops.len() * 3);
        for op in std::mem::take(&mut ui.ops) {
            if let Draw::Text(r, s, size, _, weight, center, icon) = &op {
                for (dx, dy) in [(-0.7, 0.), (0.7, 0.), (0., -0.65), (0., 1.)] {
                    let mut edge = *r;
                    edge.x += dx;
                    edge.y += dy;
                    shaded.push(Draw::Text(
                        edge,
                        s.clone(),
                        *size,
                        shadow,
                        *weight,
                        *center,
                        *icon,
                    ));
                }
            }
            shaded.push(op);
        }
        ui.ops = shaded;
    }
}
