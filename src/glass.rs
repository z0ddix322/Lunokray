//! Translucent material for the existing premultiplied Direct2D surface.
//! All light and colour are local brush operations. Nothing reads underlying
//! application windows or the user's desktop.
use super::*;

pub(super) struct Glass {
    pub key: (u8, u32),
    bevel: ID2D1LinearGradientBrush,
    rim: ID2D1LinearGradientBrush,
}

fn stop(position: f32, color: D2D1_COLOR_F) -> D2D1_GRADIENT_STOP {
    D2D1_GRADIENT_STOP { position, color }
}
fn gradient(
    rt: &ID2D1RenderTarget,
    stops: &[D2D1_GRADIENT_STOP],
) -> Result<ID2D1LinearGradientBrush> {
    unsafe {
        let stops =
            rt.CreateGradientStopCollection(stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
        rt.CreateLinearGradientBrush(
            &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: point(0., 0.),
                endPoint: point(0., 1.),
            },
            None,
            &stops,
        )
    }
}

/// Work in normalized coordinates. A long capsule and a square flyout show
/// the same highlight at their upper left and a dimmer reflection below.
fn place(brush: &ID2D1LinearGradientBrush, r: Rect, horizontal: f32, opacity: f32) {
    let x = horizontal / r.w;
    let y = (1. - horizontal) / r.h;
    let inv = 1. / (x * x + y * y);
    unsafe {
        brush.SetStartPoint(point(r.x, r.y));
        brush.SetEndPoint(point(r.x + x * inv, r.y + y * inv));
        brush.SetOpacity(opacity.clamp(0., 1.));
    }
}
fn inset(r: Rect, rad: f32, d: f32) -> D2D1_ROUNDED_RECT {
    rounded(
        Rect::new(r.x + d, r.y + d, r.w - 2. * d, r.h - 2. * d),
        rad - d,
    )
}

impl Glass {
    pub fn new(rt: &ID2D1RenderTarget, amount: u8, accent: u32) -> Result<Self> {
        // Keep reflections neutral. Each section supplies the colour of the
        // material itself, including its exact user-selected transparency.
        let bevel = gradient(
            rt,
            &[
                stop(0., color(0x36ffffff)),
                stop(0.20, color(0x15ffffff)),
                stop(0.43, color(0x05ffffff)),
                stop(0.67, color(0x21090909)),
                stop(0.83, color(0x14ffffff)),
                stop(1., color(0x36ffffff)),
            ],
        )?;
        let rim = gradient(
            rt,
            &[
                stop(0., color(0x89ffffff)),
                stop(0.07, color(0xdcffffff)),
                stop(0.23, color(0x68ffffff)),
                stop(0.44, color(0x39ffffff)),
                stop(0.55, color(0x31ffffff)),
                stop(0.73, color(0x55ffffff)),
                stop(0.91, color(0xacffffff)),
                stop(1., color(0x65ffffff)),
            ],
        )?;
        Ok(Self {
            key: (amount, accent),
            bevel,
            rim,
        })
    }

    pub fn depth(&self, h: f32, c: u32) -> f32 {
        let delta = match self.key.0 {
            1 => 0.61,
            2 => 0.71,
            _ => 0.84,
        };
        // Give expanded text and menus extra contrast, continuously through
        // the morph. Keep auxiliary popups legible even on white backgrounds.
        let deep = if matches!(c, 0xff121217 | 0xff24242b | 0xff141419) {
            1.
        } else {
            ((h - 44.) / 95.).clamp(0., 1.)
        };
        delta + (0.95 - delta) * deep * 0.44
    }
    pub fn edges(&self, rt: &ID2D1RenderTarget, p: Place, dpi: f32, edge: f32, hover: bool) {
        let r = p.rect();
        let strength = match self.key.0 {
            1 => 0.72,
            2 => 0.91,
            _ => 1.,
        };
        let edge = edge * strength * if hover { 1. } else { 0.85 };
        let rim = ((0.8 * dpi).round().max(1.) / dpi).min(r.w.min(r.h) * 0.22);
        let bevel = 3.5_f32.min(r.w.min(r.h) * 0.35);
        if edge <= 0. {
            return;
        }
        place(&self.bevel, r, 0.38, edge);
        place(&self.rim, r, 0.60, edge);
        unsafe {
            rt.DrawRoundedRectangle(&inset(r, p.r, bevel * 0.5), &self.bevel, bevel, None);
            rt.DrawRoundedRectangle(&inset(r, p.r, rim * 0.5), &self.rim, rim, None);
        }
    }
}

/// Replace the shared neutral card background, preserving colours for icons,
/// selected actions, album artwork, hover indicators and video thumbnails.
pub fn panel(
    rt: &ID2D1RenderTarget,
    ink: &ID2D1SolidColorBrush,
    r: Rect,
    rad: f32,
    c: u32,
    grid: PixelGrid,
) -> bool {
    if c != CARD || rad < 4. || r.w < 24. || r.h < 24. {
        return false;
    }
    unsafe {
        ink.SetColor(&color(0x16ffffff));
        rt.FillRoundedRectangle(&rounded(r, rad), ink);
        let width = (1. / grid.y).clamp(0.55, 1.);
        ink.SetColor(&color(0x1affffff));
        rt.DrawRoundedRectangle(&inset(r, rad, width * 0.5), ink, width, None);
    }
    true
}

pub fn background(ui: &Ui, r: Rect, pad: f32, c: u32) -> u32 {
    // Full-bleed media colour layers would otherwise occlude the whole
    // material. Opaque imagery and media controls keep their own alpha.
    if c >> 24 == 255 && pad > 0. && r.x <= -pad && r.y <= -pad && r.w >= ui.width + 2. * pad {
        (c & 0xffffff) | ((c >> 24).min(74) << 24)
    } else if c == 0xff39393f || matches!(c, 0xff393941 | 0xff474857) && r.h <= 22. {
        0x36ffffff
    } else if c == 0xff0c0c10 && r.w >= 24. && r.h >= 24. {
        0x320a0b12
    } else {
        c
    }
}
pub fn label(c: u32) -> u32 {
    if c == GREY { 0xffdbe1ec } else { c }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::panel_color::Paint as PanelPaint;
    const TINT: u32 = 0xffb397f9;
    fn renderer(dpi: f32) -> Renderer {
        Renderer::new((224. * dpi) as i32, (160. * dpi) as i32, 0, 0, dpi).unwrap()
    }
    fn capsule(h: f32) -> Place {
        Place {
            x: 12.,
            bottom: 144.,
            w: 200.,
            h,
            r: 22.,
            alpha: 1.,
        }
    }
    fn px(r: &Renderer, x: f32, y: f32) -> [u8; 4] {
        let d = r.surface.dpi;
        let width = r.surface.size.cx as usize;
        let address = ((x * d) as usize + (y * d) as usize * width) * 4;
        r.surface.pixels()[address..address + 4].try_into().unwrap()
    }
    fn background(r: &Renderer, p: Place, c: u32) {
        r.begin();
        r.backdrop(p, c);
        r.finish().unwrap();
    }
    fn custom(r: &Renderer, p: Place, transparency: u8, islands: bool, hover: bool) {
        r.begin();
        r.bar_backdrop(
            p,
            hover,
            islands,
            Some(PanelPaint {
                rgb: 0x84b0de,
                transparency,
            }),
        );
        r.finish().unwrap();
    }

    #[test]
    fn tint_preserves_colour_and_the_last_clickable_alpha_step() {
        for dpi in [1., 1.25, 3.] {
            let mut r = renderer(dpi);
            for level in 0..=3 {
                r.set_glass(level, TINT);
                for (h, islands, hover) in
                    [(44., false, true), (66., true, false), (68., true, true)]
                {
                    for transparency in [0, 37, 50, 99, 100] {
                        custom(&r, capsule(h), transparency, islands, hover);
                        let [b, g, red, a] = px(&r, 112., 122.);
                        let expected = 255. * f32::from(100 - transparency) / 100.;
                        assert!((f32::from(a) - expected.max(1.)).abs() <= 1.);
                        assert_ne!(a, 0);
                        for (channel, rgb) in [(b, 222.), (g, 176.), (red, 132.)] {
                            assert!((f32::from(channel) - rgb * f32::from(a) / 255.).abs() <= 1.5);
                        }
                        assert_eq!(px(&r, 4., 122.), [0; 4]);
                        if transparency == 100 {
                            assert_eq!(a, 1);
                            assert!(
                                r.surface
                                    .pixels()
                                    .as_chunks::<4>()
                                    .0
                                    .iter()
                                    .all(|c| c[3] <= 1)
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_clear_strip_keeps_its_icons_clickable_on_the_first_reversal() {
        let mut r = renderer(1.5);
        let p = capsule(44.);
        let tint = Some(PanelPaint {
            rgb: 0x84b0de,
            transparency: 100,
        });
        for level in [0, 3] {
            r.set_glass(level, TINT);
            let mut ui = Ui::new(p.w, p.h, TINT);
            ui.rect(28., 8., 28., 28., 6., TINT);
            ui.hit("button", 20., 4., 44., 36., "");
            let icon = r.texture(ui, 0., &mut Editor::default()).unwrap();
            r.begin();
            r.bar_backdrop(p, false, true, tint);
            r.composite(&icon.bmp, p, 1.).unwrap();
            r.finish().unwrap();
            // A second action can arrive before the first animated frame,
            // while the row is still shifted down by auto-hide.
            let snapshot = r
                .freeze(Place {
                    bottom: p.bottom - 12.,
                    ..p
                })
                .unwrap();
            r.begin();
            r.bar_backdrop(p, false, true, tint);
            r.reveal(&snapshot, p, p, 1., 1.).unwrap();
            r.finish().unwrap();
            assert_eq!(px(&r, 54., 122.), [249, 151, 179, 255]);
            assert_eq!(px(&r, 36., 122.)[3], 1);
            assert_eq!(icon.hit(p, 36., 122.).unwrap().0, "button");
        }
    }

    #[test]
    fn expanding_a_painted_strip_never_replaces_the_colour_or_opacity() {
        let mut r = renderer(1.25);
        for level in [0, 1, 3] {
            r.set_glass(level, TINT);
            for transparency in [0, 60, 100] {
                let strip = (f32::from(100 - transparency) / 100.).max(1. / 255.);
                for alpha in [0.63, 1.] {
                    for step in 0..=12 {
                        let p = Place {
                            alpha,
                            ..capsule(68. + step as f32 * 6.)
                        };
                        custom(&r, p, transparency, true, false);
                        let expected = (alpha * 255. * strip).max(1.);
                        let actual = f32::from(px(&r, 112., 122.)[3]);
                        assert!(
                            (actual - expected).abs() <= 2.,
                            "level {level}, h {}, alpha {actual} vs {expected}",
                            p.h
                        );
                    }
                }
            }
            let p = capsule(140.);
            custom(&r, p, 100, true, false);
            assert_eq!(px(&r, 112., 122.)[3], 1);
        }
    }
    #[test]
    fn switchable_levels_retained_pixels_and_clear_edges() {
        let p = capsule(44.);
        for dpi in [1., 1.25, 1.5, 1.75, 2., 3.] {
            let mut r = renderer(dpi);
            background(&r, p, INK);
            let flat = r.surface.pixels().to_vec();
            assert_eq!(px(&r, 112., 122.), [16, 11, 11, 255]);
            let mut alpha = 0;
            for amount in 1..=3 {
                assert!(r.set_glass(amount, TINT));
                assert!(!r.set_glass(amount, TINT));
                background(&r, p, INK);
                let centre = px(&r, 112., 122.);
                assert!(centre[3] > alpha && (145..226).contains(&centre[3]));
                alpha = centre[3];
                assert_eq!(px(&r, 12., 100.), [0; 4]);
                assert_eq!(px(&r, 112., 144.), [0; 4]);
                assert!(
                    r.surface
                        .pixels()
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .all(|v| v[0] <= v[3] && v[1] <= v[3] && v[2] <= v[3])
                );
                let region = r.region(std::iter::once(p)).unwrap();
                r.set_clip(Some(region));
                background(&r, p, 0xff0f0f15);
                let partial = r.surface.pixels().to_vec();
                r.set_clip(None);
                background(&r, p, 0xff0f0f15);
                assert!(partial == r.surface.pixels());
                background(&r, Place { alpha: 0., ..p }, INK);
                assert!(r.surface.pixels().iter().all(|&b| b == 0));
            }
            assert!(r.set_glass(3, 0xff77c8ff));
            assert!(r.set_glass(0, TINT));
            background(&r, p, INK);
            assert!(flat == r.surface.pixels());
        }
    }
    #[test]
    fn material_keeps_controls_opaque_and_hit_rects_unchanged() {
        let p = capsule(120.);
        let mut r = renderer(1.25);
        let mut reference = None;
        for amount in [0, 1, 2, 3] {
            r.set_glass(amount, TINT);
            let mut ui = Ui::new(p.w, p.h, TINT);
            ui.rect(12., 12., 176., 96., 14., CARD);
            ui.rect(28., 28., 28., 28., 6., TINT);
            ui.hit("button", 28., 28., 28., 28., "");
            let l = r.texture(ui, 0., &mut Editor::default()).unwrap();
            let hit = l.hit(p, 54., 66.).unwrap();
            assert_eq!(&hit, reference.get_or_insert(hit.clone()));
            assert!(l.hit(p, 12., 24.).is_none());
            r.begin();
            r.backdrop(p, INK);
            r.composite(&l.bmp, p, 1.).unwrap();
            r.finish().unwrap();
            assert_eq!(px(&r, 54., 66.), [249, 151, 179, 255]);
            assert_eq!(px(&r, 112., 72.)[3] == 255, amount == 0);
        }
    }
    #[test]
    fn interruptions_do_not_accumulate_another_layer_of_glass() {
        for dpi in [1., 1.25, 1.5, 2., 3.] {
            interruption(dpi, 2, None);
        }
    }
    #[test]
    fn interruptions_preserve_translucent_content_with_and_without_glass() {
        for dpi in [1., 1.25, 3.] {
            for level in [0, 2] {
                interruption(
                    dpi,
                    level,
                    Some(PanelPaint {
                        rgb: 0x84b0de,
                        transparency: 72,
                    }),
                );
            }
        }
    }
    fn interruption(dpi: f32, level: u8, tint: Option<PanelPaint>) {
        let mut r = renderer(dpi);
        r.set_glass(level, TINT);
        let p = capsule(80.);
        let mut texture = |h: f32, x: f32| {
            let mut ui = Ui::new(p.w, h, TINT);
            ui.rect(x, h - 32., 16., 16., 4., WHITE);
            r.texture(ui, 0., &mut Editor::default()).unwrap()
        };
        let old = texture(44., 20.);
        let new = texture(120., 140.);
        r.begin();
        r.bar_backdrop(p, false, false, tint);
        r.reveal(&old.bmp, p, capsule(44.), 0.55, 0.985).unwrap();
        r.reveal(&new.bmp, p, capsule(120.), 0.39, 0.98).unwrap();
        r.finish().unwrap();
        let before = r.surface.pixels().to_vec();
        let empty = px(&r, 112., 108.);
        let visible = px(&r, 40., 115.);
        assert_ne!(visible, empty);
        for _ in 0..4 {
            let snapshot = r.freeze(p).unwrap();
            r.begin();
            r.bar_backdrop(p, false, false, tint);
            r.reveal(&snapshot, p, p, 1., 1.).unwrap();
            r.finish().unwrap();
            assert_eq!(px(&r, 112., 108.), empty);
            let worst = before
                .iter()
                .zip(r.surface.pixels())
                .map(|(&a, &b)| a.abs_diff(b))
                .max()
                .unwrap();
            assert!(worst <= 3, "DPI {dpi}, drift {worst}");
        }
    }
}
