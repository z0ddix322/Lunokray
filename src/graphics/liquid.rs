//! Variable-width, antialiased water ribbons in the same Direct2D render pass
//! as the player. The path never expands the host, clip or mouse hit region.
use super::*;
use crate::wave::Tide;
use std::f32::consts::{FRAC_PI_2, TAU};

pub(super) struct Perimeter {
    center: Vector2,
    r: f32,
    horizontal: f32,
    vertical: f32,
    half: f32,
}
impl Perimeter {
    pub(super) fn new(p: Place) -> Self {
        let r = p.r.min(p.h * 0.5).min(p.w * 0.5).max(0.01);
        let horizontal = (p.w - 2. * r).max(0.);
        let vertical = (p.h - 2. * r).max(0.);
        Self {
            center: point(p.x + p.w / 2., p.bottom - p.h / 2.),
            r,
            horizontal,
            vertical,
            half: horizontal + vertical + 2. * FRAC_PI_2 * r,
        }
    }
    /// One clockwise lap with the origin at the middle of the top edge.
    pub(super) fn clockwise(&self, t: f32) -> Vector2 {
        self.sample((self.horizontal / (4. * self.half) + t).fract())
            .0
    }

    // Distance along the outline rather than polar angle. Equal wavelength
    // and speed at both round ends and straight runs, even on an open card.
    fn sample(&self, u: f32) -> (Vector2, Vector2) {
        let s = if u < 0.5 { 1. } else { -1. };
        let d = if s > 0. {
            u * 2. * self.half
        } else {
            (u * 2. - 1.) * self.half
        };
        let x = self.horizontal * 0.5;
        let y = self.vertical * 0.5;
        let arc = self.r * FRAC_PI_2;
        let (cx, cy, nx, ny) = if d < self.horizontal {
            (d - x, -y, 0., -1.)
        } else if d < self.horizontal + arc {
            let (sin, cos) = ((d - self.horizontal) / self.r).sin_cos();
            (x, -y, sin, -cos)
        } else if d < self.horizontal + arc + self.vertical {
            (x, d - self.horizontal - arc - y, 1., 0.)
        } else {
            let (sin, cos) = ((d - self.horizontal - arc - self.vertical) / self.r).sin_cos();
            (x, y, cos, sin)
        };
        (
            point(
                self.center.X + s * (cx + self.r * nx),
                self.center.Y + s * (cy + self.r * ny),
            ),
            point(nx * s, ny * s),
        )
    }
}

fn mix(first: u32, second: u32, f: f32) -> D2D1_COLOR_F {
    let a = color(first);
    let b = color(second);
    D2D1_COLOR_F {
        r: a.r + (b.r - a.r) * f,
        g: a.g + (b.g - a.g) * f,
        b: a.b + (b.b - a.b) * f,
        a: 1.,
    }
}

impl Renderer {
    pub(crate) fn liquid(
        &self,
        p: Place,
        water: &Tide,
        palette: [u32; 5],
        light: bool,
    ) -> Result<()> {
        let opacity = water.opacity * p.alpha;
        if opacity < 0.004 || p.h < 12. || p.w < 20. || p.r < 2. {
            return Ok(());
        }
        let outline = Perimeter::new(p);
        let scale = (p.h / 44.).clamp(0.65, 1.35);
        let count = (outline.half * 0.85 / scale).ceil().clamp(192., 550.) as usize;
        let mut paths: [Vec<Vector2>; 4] = std::array::from_fn(|_| Vec::with_capacity(count));
        for n in 0..count {
            let u = n as f32 / count as f32;
            let (base, normal) = outline.sample(u);
            let [front, back] = water.depth(u * TAU);
            // Leave breathing room for album art and playback controls.
            let k = scale * (1. - 0.28 * normal.X * normal.X);
            let pos = |depth: f32| {
                let v = (k * depth).min(outline.r * 0.88);
                point(base.X - normal.X * v, base.Y - normal.Y * v)
            };
            paths[0].push(pos(0.13));
            paths[1].push(pos(front));
            paths[2].push(pos(back));
            paths[3].push(pos(1.45 + front.max(back) * 1.13));
        }
        let [rim, front, back, halo] = &paths;
        let [a, b, c] = water.reflections();
        let stops = std::array::from_fn::<_, 5, _>(|i| D2D1_GRADIENT_STOP {
            position: [0., 0.22 + a, 0.46 + b, 0.76 + c, 1.][i],
            color: color(palette[i]),
        });
        unsafe {
            let gradient = self.rt.CreateGradientStopCollection(
                &stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?;
            let tint = self.rt.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: point(p.x, p.rect().y),
                    endPoint: point(p.x + p.w, p.bottom),
                },
                None,
                &gradient,
            )?;
            let shape = |lines: &[&[Vector2]]| -> Result<ID2D1PathGeometry> {
                let path = self.paint.factory.CreatePathGeometry()?;
                let sink = path.Open()?;
                sink.SetFillMode(D2D1_FILL_MODE_ALTERNATE);
                for line in lines {
                    sink.BeginFigure(line[0], D2D1_FIGURE_BEGIN_FILLED);
                    sink.AddLines(&line[1..]);
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                }
                sink.Close()?;
                Ok(path)
            };
            for (inner, alpha) in [(halo, 0.15), (back, 0.39), (front, 0.77)] {
                tint.SetOpacity(alpha * opacity);
                self.rt.FillGeometry(&shape(&[rim, inner])?, &tint, None);
            }
            // The crest catches light on a separate path. These strokes and
            // the two surfaces travel in different directions.
            let glints = std::array::from_fn::<_, 7, _>(|i| {
                let base = palette[(i * 4 + 3) / 6];
                let mut shade = mix(
                    base,
                    if light { 0xff111422 } else { 0xffffffff },
                    if light { 0.35 } else { 0.68 },
                );
                shade.a = [0.57, 0.98, 0.40, 0.92, 0.49, 1., 0.57][i];
                D2D1_GRADIENT_STOP {
                    position: [
                        0.,
                        0.15 + b,
                        0.30 + 0.38 * c,
                        0.50 + a,
                        0.68 + 0.5 * b,
                        0.86 + c,
                        1.,
                    ][i],
                    color: shade,
                }
            });
            let glints = self.rt.CreateGradientStopCollection(
                &glints,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?;
            let gleam = self.rt.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: point(p.x, p.rect().y),
                    endPoint: point(p.x + p.w, p.bottom),
                },
                None,
                &glints,
            )?;
            gleam.SetOpacity(opacity);
            self.rt
                .DrawGeometry(&shape(&[front])?, &gleam, 0.88 * scale, None);
            tint.SetOpacity(0.94 * opacity);
            self.rt
                .DrawGeometry(&shape(&[back])?, &tint, 0.64 * scale, None);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rounded_rect_is_continuous_at_both_joins_and_all_radii() {
        for (w, h, r) in [
            (254., 44., 22.),
            (254., 44., 13.),
            (367., 574., 26.),
            (204., 36., 18.5),
            (381., 66., 33.),
        ] {
            let path = Perimeter::new(Place {
                x: 7.,
                w,
                h,
                r,
                bottom: h + 10.,
                alpha: 1.,
            });
            let a = path.sample(0.);
            let b = path.sample(1.);
            assert!((a.0.X - b.0.X).abs() < 0.001 && (a.0.Y - b.0.Y).abs() < 0.001);
            let mut prev = a.0;
            for n in 1..=1000 {
                let (p, v) = path.sample(n as f32 / 1000.);
                assert!(
                    ((p.X - prev.X).hypot(p.Y - prev.Y) - 2. * path.half / 1000.).abs() < 0.006
                );
                assert!((v.X.hypot(v.Y) - 1.).abs() < 0.001);
                assert!(p.X >= 6.999 && p.X <= 7.001 + w && p.Y >= 9.999 && p.Y <= 10.001 + h);
                prev = p;
            }
        }
    }
}
