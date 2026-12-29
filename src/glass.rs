//! Translucent material for the existing premultiplied Direct2D surface.
//! All light and colour are local brush operations. Nothing reads underlying
//! application windows or the user's desktop.
use super::*;
use std::cell::RefCell;

struct Fragment {
    bitmap: ID2D1Bitmap,
    place: Place,
    reference: Place,
    opacity: f32,
    zoom: f32,
}

pub(super) struct Glass {
    pub key: (u8, u32),
    body: ID2D1LinearGradientBrush,
    bevel: ID2D1LinearGradientBrush,
    rim: ID2D1LinearGradientBrush,
    fragments: RefCell<Vec<Fragment>>,
}

fn blend(a: u32, b: u32, t: f32) -> D2D1_COLOR_F {
    let (a, b) = (color(a), color(b));
    D2D1_COLOR_F {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a,
    }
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
/// the same highlight at their upper left and the same blue glint below.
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
        // Reuse the same three brushes for every capsule and every frame.
        // The tint mostly lives on the bevel, away from text and icons.
        let body = gradient(
            rt,
            &[
                stop(0., blend(0xff30384b, accent, 0.12)),
                stop(0.13, blend(0xff181f31, accent, 0.055)),
                stop(0.52, blend(0xff0d1221, accent, 0.025)),
                stop(0.85, blend(0xff111523, accent, 0.035)),
                stop(1., blend(0xff222e41, accent, 0.08)),
            ],
        )?;
        let bevel = gradient(
            rt,
            &[
                stop(0., color(0x36ffffff)),
                stop(0.20, blend(0x15c4eaff, accent, 0.36)),
                stop(0.43, color(0x05ffffff)),
                stop(0.67, color(0x21040a1f)),
                stop(0.83, blend(0x14afe2ff, accent, 0.42)),
                stop(1., color(0x36e7faff)),
            ],
        )?;
        let rim = gradient(
            rt,
            &[
                stop(0., color(0x89b0e9ff)),
                stop(0.07, color(0xdcffffff)),
                stop(0.23, blend(0x68cdf6ff, accent, 0.22)),
                stop(0.44, blend(0x39e5ebff, accent, 0.32)),
                stop(0.55, color(0x31c3d6ff)),
                stop(0.73, blend(0x55c6e5ff, accent, 0.46)),
                stop(0.91, color(0xacd4f6ff)),
                stop(1., color(0x65ffffff)),
            ],
        )?;
        Ok(Self {
            key: (amount, accent),
            body,
            bevel,
            rim,
            fragments: RefCell::new(Vec::with_capacity(8)),
        })
    }

    pub fn draw(&self, rt: &ID2D1RenderTarget, p: Place, c: u32, dpi: f32) {
        let r = p.rect();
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
            ((r.h - 44.) / 95.).clamp(0., 1.)
        };
        let dark = delta + (0.95 - delta) * deep * 0.44;
        let over = c == 0xff0f0f15;
        let edge = if over { 1. } else { 0.83 };
        let alpha = p.alpha.clamp(0., 1.);
        let rim = ((0.8 * dpi).round().max(1.) / dpi).min(r.w.min(r.h) * 0.22);
        let bevel = 3.5_f32.min(r.w.min(r.h) * 0.35);
        place(&self.body, r, 0.08, alpha * dark);
        place(&self.bevel, r, 0.38, alpha * edge);
        place(&self.rim, r, 0.60, alpha * edge);
        unsafe {
            rt.FillRoundedRectangle(&rounded(r, p.r), &self.body);
            rt.DrawRoundedRectangle(&inset(r, p.r, bevel * 0.5), &self.bevel, bevel, None);
            rt.DrawRoundedRectangle(&inset(r, p.r, rim * 0.5), &self.rim, rim, None);
        }
    }

    pub fn begin(&self) {
        self.fragments.borrow_mut().clear();
    }
    pub fn remember(&self, bmp: &ID2D1Bitmap, p: Place, reference: Place, opacity: f32, zoom: f32) {
        self.fragments.borrow_mut().push(Fragment {
            bitmap: bmp.clone(),
            place: p,
            reference,
            opacity,
            zoom,
        });
    }
    /// During an interrupted morph, freeze just the two moving content
    /// layers. Reusing the final DIB here would bake in the tinted background
    /// and make a fast second click paint the glass twice.
    pub fn freeze(&self, rt: &ID2D1RenderTarget, p: Place, dpi: f32) -> Option<ID2D1Bitmap> {
        let items = self.fragments.borrow();
        let matches = || items.iter().filter(|f| f.place == p);
        let mut current = matches();
        let first = current.next()?;
        if current.next().is_none()
            && first.reference == p
            && first.opacity == 1.
            && first.zoom == 1.
        {
            return Some(first.bitmap.clone());
        }
        let dimensions = D2D_SIZE_F {
            width: p.w,
            height: p.h,
        };
        let pixels = D2D_SIZE_U {
            width: (p.w * dpi).round() as u32,
            height: (p.h * dpi).round() as u32,
        };
        if pixels.width == 0 || pixels.height == 0 {
            return None;
        }
        let local = Place {
            x: 0.,
            bottom: p.h,
            r: 0.,
            alpha: 1.,
            ..p
        };
        unsafe {
            let frame = rt
                .CreateCompatibleRenderTarget(
                    Some(&dimensions),
                    Some(&pixels),
                    Some(&format()),
                    D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE,
                )
                .ok()?;
            frame.BeginDraw();
            frame.Clear(None);
            let result = matches().try_for_each(|f| {
                paint_reveal(&frame, &f.bitmap, local, f.reference, f.opacity, f.zoom)
            });
            frame.EndDraw(None, None).ok()?;
            result.ok()?;
            frame.GetBitmap().ok()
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
        ink.SetColor(&color(0x16e9f1ff));
        rt.FillRoundedRectangle(&rounded(r, rad), ink);
        let width = (1. / grid.y).clamp(0.55, 1.);
        ink.SetColor(&color(0x1af1f5ff));
        rt.DrawRoundedRectangle(&inset(r, rad, width * 0.5), ink, width, None);
    }
    true
}

pub fn background(ui: &Ui, r: Rect, pad: f32, c: u32) -> u32 {
    // Full-bleed media colour layers would otherwise occlude the whole
    // material. Opaque imagery and media controls keep their own alpha.
    if pad > 0. && r.x <= -pad && r.y <= -pad && r.w >= ui.width + 2. * pad {
        (c & 0xffffff) | ((c >> 24).min(74) << 24)
    } else if c == 0xff39393f || matches!(c, 0xff393941 | 0xff474857) && r.h <= 22. {
        0x36edf3ff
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
            let mut r = renderer(dpi);
            r.set_glass(2, TINT);
            let p = capsule(80.);
            let mut texture = |h: f32, x: f32| {
                let mut ui = Ui::new(p.w, h, TINT);
                ui.rect(x, h - 32., 16., 16., 4., WHITE);
                r.texture(ui, 0., &mut Editor::default()).unwrap()
            };
            let old = texture(44., 20.);
            let new = texture(120., 140.);
            r.begin();
            r.backdrop(p, INK);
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
                r.backdrop(p, INK);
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
}
