//! Signed distances in a 32 × 32 design grid. Each requested size is rasterized
//! from geometry so the handles and the gallery never scale an existing bitmap.
use crate::ui::Image;
use std::f32::consts::{FRAC_1_SQRT_2, TAU};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) enum Kind {
    #[default]
    Arrow,
    Link,
    Text,
    Wait,
    Working,
    Help,
    Move,
    NwSe,
    Horizontal,
    Precision,
    Pen,
    No,
    Vertical,
    NeSw,
    Up,
    Pin,
    Person,
}

use Kind::*;
pub(super) const ALL: [Kind; 17] = [
    Arrow, Link, Text, Wait, Working, Help, Move, NwSe, Horizontal, Precision, Pen, No, Vertical,
    NeSw, Up, Pin, Person,
];

pub(super) const FRAMES: u8 = 16;

impl Kind {
    pub(super) fn hotspot(self, side: u32) -> (u32, u32) {
        let (x, y) = match self {
            Arrow => (6., 4.),
            Help | Working | Pin | Person => (4., 4.),
            Link => (12., 3.),
            Pen => (4., 27.),
            Up => (16., 4.),
            _ => (16., 16.),
        };
        let px = |point: f32| ((point * side as f32 / 32.).floor() as u32).min(side - 1);
        (px(x), px(y))
    }

    pub(super) fn animated(self) -> bool {
        matches!(self, Wait | Working)
    }
}

#[derive(Clone, Copy)]
struct P(f32, f32);

impl P {
    fn offset(self, x: f32, y: f32) -> Self {
        Self(self.0 - x, self.1 - y)
    }

    fn len(self) -> f32 {
        (self.0 * self.0 + self.1 * self.1).sqrt()
    }

    fn line(self, a: P, b: P) -> f32 {
        let P(x, y) = self.offset(a.0, a.1);
        let P(dx, dy) = b.offset(a.0, a.1);
        let t = ((x * dx + y * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
        P(x - dx * t, y - dy * t).len()
    }

    fn polygon(self, points: &[P]) -> f32 {
        let mut d = f32::INFINITY;
        let mut inside = false;
        let mut a = points[points.len() - 1];
        for &b in points {
            d = d.min(self.line(a, b));
            if (a.1 > self.1) != (b.1 > self.1)
                && self.0 < a.0 + (b.0 - a.0) * (self.1 - a.1) / (b.1 - a.1)
            {
                inside = !inside;
            }
            a = b;
        }
        if inside { -d } else { d }
    }
}

type Rgb = [u8; 3];
const INK: Rgb = [32, 27, 44];
const LIGHT: Rgb = [255, 255, 255];

// Pick the colors once per cursor. The signed distances, antialiasing and
// hit point are shared by all palettes and by the settings gallery.
#[derive(Clone, Copy)]
struct Colors {
    edge: Rgb,
    face: Rgb,
    moon_top: Rgb,
    moon_bottom: Rgb,
}

const CLASSIC: Colors = Colors {
    edge: INK,
    face: LIGHT,
    moon_top: [185, 153, 253],
    moon_bottom: [105, 69, 253],
};

// The accumulator always holds premultiplied BGRA, also for the semi-transparent
// border pixels. Win32 uses the same byte layout for a top-down alpha DIB.
struct Pixel {
    color: [f32; 4],
    colors: Colors,
    scale: f32,
}

impl Pixel {
    fn paint(&mut self, distance: f32, [r, g, b]: [u8; 3]) {
        let a = (0.5 - distance * self.scale).clamp(0., 1.);
        for (c, v) in self.color.iter_mut().zip([b, g, r, 255]) {
            *c = v as f32 * a + *c * (1. - a);
        }
    }

    fn linework(&mut self, distance: f32) {
        self.paint(distance, self.colors.edge);
    }

    fn shape(&mut self, distance: f32) {
        self.linework(distance - 1.15);
        self.paint(distance, self.colors.face);
    }

    // A black-and-white rim keeps the red prohibition sign and the crescent
    // distinct even if their color happens to match the arrow.
    fn accented(&mut self, distance: f32, rgb: Rgb) {
        self.paint(distance - 1.6, INK);
        self.paint(distance - 1., LIGHT);
        self.paint(distance, rgb);
    }

    fn crescent(&mut self, p: P, radius: f32, rotation: P) {
        let P(s, c) = rotation;
        let P(x, y) = P(c * p.0 + s * p.1, c * p.1 - s * p.0);
        // Slight asymmetric taper towards the lower end of the moon.
        let t = (0.5 + y / (2. * radius)).clamp(0., 1.);
        let arc = if x < 0. {
            P(x, y.abs() - radius).len()
        } else {
            (p.len() - radius).abs()
        };
        let moon = [0, 1, 2].map(|i| {
            let from = self.colors.moon_top[i] as f32;
            let to = self.colors.moon_bottom[i] as f32;
            (from - (from - to) * t) as u8
        });
        self.accented(arc - radius * (0.39 - 0.14 * t), moon);
    }
}

fn arrow(p: P) -> f32 {
    // A tilted kite with a short, curved heel and a broad triangular wing.
    p.polygon(&[P(6.7, 5.), P(24.2, 17.1), P(15.7, 18.9), P(9., 26.)]) - 1.9
}

fn hand(pixel: &mut Pixel, p: P) {
    let palm = p.polygon(&[
        P(12., 15.),
        P(24.9, 17.4),
        P(24.5, 23.),
        P(21., 27.),
        P(14., 27.),
        P(10., 23.),
    ]);
    let thumb = p.line(P(5.8, 16.5), P(12.5, 23.7)) - 2.45;
    let finger = p.line(P(12., 5.2), P(12., 22.)) - 2.45;
    let others = p
        .line(P(16.7, 12.1), P(16.7, 19.))
        .min(p.line(P(21., 13.3), P(21., 20.)))
        .min(p.line(P(25.1, 15.1), P(25.1, 21.)))
        - 2.3;
    pixel.shape((palm - 1.95).min(thumb).min(finger).min(others));
    let seam = p
        .line(P(14.35, 10.1), P(14.35, 15.9))
        .min(p.line(P(18.9, 11.6), P(18.9, 16.9)))
        .min(p.line(P(23.05, 13.4), P(23.05, 17.8)));
    pixel.linework(seam - 0.45);
}

fn double_arrow(x: f32, y: f32) -> f32 {
    let p = P(x.abs(), y.abs());
    let tip = P(11.7, 0.);
    p.line(P(4.5, 0.), tip).min(p.line(P(7.5, 4.2), tip)) - 1.37
}

fn draw(pixel: &mut Pixel, role: Kind, p: P, rotation: P) {
    let centered = p.offset(16., 16.);
    let P(x, y) = centered;
    match role {
        Arrow => pixel.shape(arrow(p)),
        Link => hand(pixel, p),
        Text => {
            let end = P(x.abs(), y.abs());
            let stem = end.line(P(0., 0.), P(0., 9.7));
            let serif = end.line(P(0., 9.7), P(4.6, 11.4));
            let glyph = stem.min(serif);
            pixel.shape(glyph - 1.9);
            pixel.linework(glyph - 0.76);
        }
        Wait => pixel.crescent(centered, 8.6, rotation),
        Working | Help | Pin | Person => {
            let q = P((p.0 + 1.) / 0.79, (p.1 - 0.8) / 0.79);
            pixel.shape(arrow(q) * 0.79);
            let mark = p.offset(23.8, 21.1);
            match role {
                Working => pixel.crescent(mark, 4.65, rotation),
                Help => {
                    let top = mark.offset(0., -3.4);
                    let hook = if top.0 < 0. && top.1 > 0. {
                        top.offset(-3.9, 0.).len().min(top.offset(0., 3.9).len())
                    } else {
                        (top.len() - 3.9).abs()
                    };
                    let end = mark.line(P(0., 0.35), P(0., 2.5));
                    let dot = mark.offset(0., 7.).len() - 1.58;
                    pixel.shape((hook.min(end) - 1.33).min(dot));
                }
                Pin => {
                    let tip = mark.polygon(&[P(-4.3, 0.), P(0., 6.7), P(4.3, 0.)]);
                    let circle = mark.offset(0., -2.);
                    pixel.shape((tip - 1.).min(circle.len() - 5.65));
                    pixel.linework(circle.len() - 2.12);
                }
                Person => {
                    let bust = mark.offset(0., 6.7);
                    let shoulders = (bust.len() - 5.8).max(bust.1) - 0.65;
                    pixel.shape(shoulders.min(mark.offset(0., -4.5).len() - 3.55));
                }
                _ => {}
            }
        }
        Move => pixel.shape(double_arrow(x, y).min(double_arrow(y, x))),
        NwSe | NeSw => {
            let dy = if role == NeSw { -y } else { y };
            pixel.shape(double_arrow(
                (x + dy) * FRAC_1_SQRT_2,
                (x - dy) * FRAC_1_SQRT_2,
            ));
        }
        Horizontal => pixel.shape(double_arrow(x, y)),
        Vertical => pixel.shape(double_arrow(y, x)),
        Precision => {
            let circle = (centered.len() - 8.2).abs();
            let tick = P(x.abs().max(y.abs()), x.abs().min(y.abs())).line(P(6.5, 0.), P(12.6, 0.));
            let ring = circle.min(tick);
            pixel.shape((ring - 1.55).min(centered.len() - 1.65));
            pixel.linework(ring - 0.55);
        }
        Pen => {
            let q = P((x - y) * FRAC_1_SQRT_2, (x + y) * FRAC_1_SQRT_2);
            let body = q.line(P(-8., 0.), P(12., 0.)) - 3.3;
            let nib = q.polygon(&[P(-15.9, 0.), P(-8.1, -2.7), P(-8.1, 2.7)]) - 0.62;
            pixel.shape(body.min(nib));
            pixel.linework(q.line(P(-8.4, -3.), P(-8.4, 3.)) - 0.62);
            pixel.linework(q.line(P(8.7, -3.), P(8.7, 3.)) - 0.58);
        }
        No => {
            pixel.accented(centered.len() - 10.8, [248, 56, 83]);
            let slash = (x - y).abs() * FRAC_1_SQRT_2;
            pixel.paint((centered.len() - 7.3).max(1.95 - slash), LIGHT);
        }
        Up => {
            let q = P(x.abs(), y);
            let shaft = q.line(P(0., -10.8), P(0., 10.9));
            let wing = q.line(P(0., -10.8), P(7., -3.8));
            pixel.shape(shaft.min(wing) - 1.8);
        }
    }
}

pub(super) fn render(role: Kind, side: u32, frame: u8) -> Image {
    rasterize(role, side, frame, CLASSIC)
}

pub(super) fn render_styled(role: Kind, side: u32, frame: u8, design: super::Design) -> Image {
    use super::Palette;

    let colors = match design.palette {
        Palette::Classic => return render(role, side, frame),
        Palette::Dark => Colors {
            edge: LIGHT,
            face: INK,
            moon_top: [213, 192, 255],
            moon_bottom: [143, 102, 255],
        },
        Palette::Accent => {
            let [_, r, g, b] = design.accent.to_be_bytes();
            let face = [r, g, b];
            Colors {
                edge: INK,
                face,
                moon_top: face.map(|c| c + (255 - c) / 4),
                moon_bottom: face.map(|c| c - c / 3),
            }
        }
        Palette::Aqua => Colors {
            edge: [10, 36, 49],
            face: [111, 248, 229],
            moon_top: [118, 250, 228],
            moon_bottom: [8, 151, 221],
        },
    };
    rasterize(role, side, frame, colors)
}

fn rasterize(role: Kind, side: u32, frame: u8, colors: Colors) -> Image {
    let angle = (frame % FRAMES) as f32 * TAU / FRAMES as f32;
    let rotation = P(angle.sin(), angle.cos());
    let scale = side as f32 / 32.;
    let mut image = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            let p = P((x as f32 + 0.5) / scale, (y as f32 + 0.5) / scale);
            let mut px = Pixel {
                color: [0.; 4],
                colors,
                scale,
            };
            draw(&mut px, role, p, rotation);
            image.extend(px.color.map(|c| c.round() as u8));
        }
    }
    Image::new(side, side, image)
}

#[cfg(test)]
mod palette_tests {
    use super::super::{Design, Palette};
    use super::*;

    fn style(palette: Palette) -> Design {
        Design {
            palette,
            accent: 0xff77c8ff,
            ..Design::default()
        }
    }

    #[test]
    fn palettes_keep_all_silhouettes_and_the_classic_prohibition_sign() {
        for side in [24, 48] {
            for role in ALL {
                let reference = render(role, side, 3);
                for palette in [
                    Palette::Classic,
                    Palette::Dark,
                    Palette::Accent,
                    Palette::Aqua,
                ] {
                    let image = render_styled(role, side, 3, style(palette));
                    assert_eq!((image.w, image.h), (side, side));
                    if role == No || palette == Palette::Classic {
                        assert!(image == reference, "{role:?} {side}");
                    } else {
                        assert!(image != reference, "{role:?} {side}");
                    }
                    for (a, b) in image
                        .bgra
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .zip(reference.bgra.as_chunks::<4>().0)
                    {
                        assert_eq!(a[3], b[3]);
                        assert!(a[..3].iter().all(|&c| c <= a[3]));
                    }
                }
            }
        }
    }

    #[test]
    fn arrow_interior_uses_the_selected_color_in_premultiplied_bgra() {
        let at = (15 * 32 + 10) * 4;
        for (palette, bgra) in [
            (Palette::Classic, [255_u8, 255, 255, 255]),
            (Palette::Dark, [44, 27, 32, 255]),
            (Palette::Accent, [255, 200, 119, 255]),
            (Palette::Aqua, [229, 248, 111, 255]),
        ] {
            let arrow = render_styled(Arrow, 32, 0, style(palette));
            assert_eq!(arrow.bgra[at..at + 4], bgra);
        }
    }

    #[test]
    fn accent_follows_the_panel_and_keeps_the_crescent_cycle() {
        let blue = style(Palette::Accent);
        let rose = Design {
            accent: 0xffff99bf,
            ..blue
        };
        for role in [Arrow, Wait, Working] {
            let first = render_styled(role, 48, 0, blue);
            assert!(first != render_styled(role, 48, 0, rose));
            assert!(first == render_styled(role, 48, FRAMES, blue));
            assert_eq!(first != render_styled(role, 48, 4, blue), role.animated());
        }
    }
}
