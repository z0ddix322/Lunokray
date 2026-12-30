//! Joined capsules share their silhouette and optical centre. Only the paint
//! changes at the boundary between two sections.
use super::*;
use crate::panel_color::Paint as PanelPaint;

fn slice_clip(piece: Place, entire: Place, dpi: f32, size: SIZE) -> Option<D2D_RECT_F> {
    // Snap *shared edges*, not widths. Remove subpixel arithmetic noise
    // before resolving a half-pixel tie (x + width versus the next x).
    let edge = |x: f32| ((x * dpi * 64.).round() / 64.).round() / dpi;
    let last = piece.x + piece.w;
    // Leave the two end caps and both horizontal edges entirely unclipped.
    // The existing dirty region stays in force underneath this clip.
    let left = if piece.x <= entire.x + 0.01 {
        0.
    } else {
        edge(piece.x)
    };
    let right = if last >= entire.x + entire.w - 0.01 {
        size.cx as f32 / dpi
    } else {
        edge(last)
    };
    (piece.w > 0. && right > left).then_some(D2D_RECT_F {
        left,
        right,
        top: 0.,
        bottom: size.cy as f32 / dpi,
    })
}

impl Renderer {
    pub(crate) fn joined_backdrop(
        &self,
        piece: Place,
        entire: Place,
        hover: bool,
        islands: bool,
        paint: Option<PanelPaint>,
    ) {
        if piece == entire {
            self.bar_backdrop(piece, hover, islands, paint);
            return;
        }
        let Some(clip) = slice_clip(piece, entire, self.surface.dpi, self.surface.size) else {
            return;
        };
        self.frame.backdrop(piece);
        let shape = Place {
            alpha: piece.alpha,
            ..entire
        };
        unsafe {
            self.rt
                .PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_ALIASED);
            self.strip_material(shape, hover, islands, paint, shape.h);
            self.rt.PopAxisAlignedClip();
        }
    }

    fn hint_trace(&self, ring: Place, t: f32) -> Result<(ID2D1PathGeometry, Vector2)> {
        let outline = liquid::Perimeter::new(ring);
        // Keep completed samples fixed as the tip moves. A new point every
        // two physical pixels is enough to follow the rounded ends smoothly.
        let steps = ((ring.w + ring.h) * self.surface.dpi)
            .ceil()
            .clamp(64., 1024.);
        let count = (steps * t).ceil() as usize;
        let mut points = Vec::with_capacity(count);
        for i in 1..count {
            points.push(outline.clockwise(i as f32 / steps));
        }
        let tip = outline.clockwise(t);
        points.push(tip);
        unsafe {
            let path = self.paint.factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.BeginFigure(outline.clockwise(0.), D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddLines(&points);
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close()?;
            Ok((path, tip))
        }
    }

    /// The hover cue stays inside the target and never becomes part of a
    /// frozen foreground layer. Its last frame is also the steady held state.
    pub(crate) fn join_hint(&self, p: Place, accent: u32, progress: f32) {
        if !progress.is_finite() || progress <= 0. || p.alpha <= 0.001 || p.w < 8. || p.h < 8. {
            return;
        }
        let smooth = |v: f32| {
            let v = v.clamp(0., 1.);
            v * v * (3. - 2. * v)
        };
        let t = progress.min(1.);
        let amount = p.alpha.min(1.) * smooth(t / 0.19);
        let ready = smooth((t - 0.68) / 0.32);
        let dpi = self.surface.dpi;
        let unit = (p.h / 44.).clamp(0.7, 1.4);
        let line = (1.45 * unit).max(1. / dpi);
        let pad = (line * 1.85).min(p.w.min(p.h) * 0.22);
        let ring = Place {
            x: p.x + pad,
            bottom: p.bottom - pad,
            w: p.w - 2. * pad,
            h: p.h - 2. * pad,
            r: (p.r - pad).max(0.),
            alpha: 1.,
        };
        let tint = |opacity: f32| D2D1_COLOR_F {
            a: opacity * amount,
            ..color(accent)
        };
        self.fill(ring, tint(0.046 + 0.065 * ready));
        unsafe {
            self.brush.SetColor(&tint(0.26 + 0.12 * ready));
            self.rt.DrawRoundedRectangle(
                &rounded(ring.rect(), ring.r),
                &self.brush,
                line * 0.75,
                None,
            );
        }
        let Ok((path, tip)) = self.hint_trace(ring, t) else {
            return;
        };
        unsafe {
            self.brush.SetColor(&tint(0.12 + 0.10 * ready));
            self.rt
                .DrawGeometry(&path, &self.brush, (line * 3.2).min(pad * 2.), None);
            self.brush.SetColor(&tint(0.84 + 0.09 * ready));
            self.rt.DrawGeometry(&path, &self.brush, line, None);
            let glint = (1.42 * line).min(pad);
            if ready < 1. {
                self.brush.SetColor(&tint(0.92 * (1. - ready)));
                self.rt.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: tip,
                        radiusX: glint,
                        radiusY: glint,
                    },
                    &self.brush,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACCENT: u32 = 0xff9ee3ff;
    fn surface(dpi: f32) -> Renderer {
        Renderer::new((280. * dpi) as i32, (70. * dpi) as i32, 0, 0, dpi).unwrap()
    }
    fn strip() -> Place {
        Place {
            x: 7.25,
            bottom: 58.2,
            w: 262.55,
            h: 44.25,
            r: 22.125,
            alpha: 0.81,
        }
    }
    fn parts(dpi: f32) -> [Place; 3] {
        let p = strip();
        // Exercise two adjacent half-pixel cuts, including the x+w case.
        let a = ((92. * dpi).floor() + 0.5) / dpi;
        let b = ((185. * dpi).floor() + 0.5) / dpi;
        [
            Place { w: a - p.x, ..p },
            Place {
                x: a,
                w: b - a,
                alpha: 0.56,
                ..p
            },
            Place {
                x: b,
                w: p.x + p.w - b,
                ..p
            },
        ]
    }
    fn reference(r: &Renderer, piece: Place, paint: Option<PanelPaint>, hover: bool) -> Vec<u8> {
        r.begin();
        r.bar_backdrop(
            Place {
                alpha: piece.alpha,
                ..strip()
            },
            hover,
            true,
            paint,
        );
        r.finish().unwrap();
        r.surface.pixels().to_vec()
    }

    #[test]
    fn separate_paints_cover_every_pixel_once_including_the_glass_rim() {
        for dpi in [1.25, 1.5, 1.75, 2.25] {
            let mut r = surface(dpi);
            let pieces = parts(dpi);
            let paints = [
                Some(PanelPaint {
                    rgb: 0xea5577,
                    transparency: 36,
                }),
                Some(PanelPaint {
                    rgb: 0x31aadc,
                    transparency: 69,
                }),
                None,
            ];
            let cuts = [
                (92. * dpi).floor() as usize + 1,
                (185. * dpi).floor() as usize + 1,
            ];
            for level in [0, 2] {
                r.set_glass(level, ACCENT);
                assert_eq!(r.glass_active(), level > 0);
                let refs = [0, 1, 2].map(|i| reference(&r, pieces[i], paints[i], i == 1));
                r.begin();
                for i in [2, 0, 1] {
                    r.joined_backdrop(pieces[i], strip(), i == 1, true, paints[i]);
                }
                r.finish().unwrap();
                let width = r.surface.size.cx as usize;
                for (offset, pixel) in r.surface.pixels().as_chunks::<4>().0.iter().enumerate() {
                    let x = offset % width;
                    let i = usize::from(x >= cuts[0]) + usize::from(x >= cuts[1]);
                    let expected = &refs[i][offset * 4..offset * 4 + 4];
                    assert!(
                        pixel
                            .iter()
                            .zip(expected)
                            .all(|(&a, &b)| a.abs_diff(b) <= 1),
                        "dpi {dpi}, glass {level}, ({x}, {}), {pixel:?} != {expected:?}",
                        offset / width
                    );
                }
            }
        }
    }

    #[test]
    fn piece_clips_intersect_the_dirty_region_and_pop_before_the_next_paint() {
        let mut r = surface(1.25);
        r.set_glass(3, ACCENT);
        let old = reference(&r, strip(), None, false);
        let paint = Some(PanelPaint {
            rgb: 0xff4000,
            transparency: 40,
        });
        let new = reference(&r, strip(), paint, true);
        let _ = reference(&r, strip(), None, false);
        let clip = RECT {
            left: 102,
            top: 29,
            right: 245,
            bottom: 59,
        };
        r.set_clip(Some(clip));
        r.begin();
        for piece in parts(r.surface.dpi) {
            r.joined_backdrop(
                Place {
                    alpha: strip().alpha,
                    ..piece
                },
                strip(),
                true,
                true,
                paint,
            );
        }
        r.finish().unwrap();
        let stride = r.surface.size.cx as usize;
        for (i, &v) in r.surface.pixels().iter().enumerate() {
            let (x, y) = ((i / 4 % stride) as i32, (i / 4 / stride) as i32);
            let dirty =
                (clip.left..clip.right).contains(&x) && (clip.top..clip.bottom).contains(&y);
            assert!(v.abs_diff(if dirty { new[i] } else { old[i] }) <= 1);
        }
        r.set_clip(None);
        assert!(reference(&r, strip(), None, false) == old);
    }

    #[test]
    fn a_joined_row_freezes_each_foreground_even_with_a_shared_material() {
        let mut r = surface(1.5);
        let pieces = parts(r.surface.dpi);
        let layers = pieces.map(|p| {
            let mut ui = Ui::new(p.w, p.h, ACCENT);
            ui.rect(10., 8., 21., 21., 4., ACCENT);
            r.texture(ui, 0., &mut Editor::default()).unwrap()
        });
        for shared in [true, false] {
            r.begin();
            if shared {
                r.bar_backdrop(strip(), false, true, None);
            } else {
                for piece in pieces {
                    r.joined_backdrop(piece, strip(), false, true, None);
                }
            }
            for (p, layer) in pieces.into_iter().zip(&layers) {
                r.composite(&layer.bmp, p, 1.).unwrap();
            }
            r.join_hint(pieces[1], ACCENT, 0.8);
            r.finish().unwrap();
            for p in pieces {
                assert!(
                    r.freeze(Place {
                        bottom: p.bottom - 8.,
                        ..p
                    })
                    .is_some()
                );
            }
            assert!(r.freeze(strip()).is_none());
        }
    }

    #[test]
    fn overlapping_horizontal_extents_still_freeze_the_correct_rail() {
        let mut r = surface(1.5);
        let b = parts(1.5)[1];
        let a = Place {
            bottom: b.bottom - 53.,
            ..b
        };
        let [first, last] = [a, b].map(|p| {
            let mut ui = Ui::new(p.w, p.h, ACCENT);
            ui.rect(
                10.,
                10.,
                20.,
                20.,
                6.,
                if p == a { 0xff1122ef } else { 0xffef2211 },
            );
            r.texture(ui, 0., &mut Editor::default()).unwrap()
        });
        r.begin();
        r.bar_backdrop(a, false, false, None);
        r.bar_backdrop(b, false, false, None);
        r.composite(&first.bmp, a, 1.).unwrap();
        r.composite(&last.bmp, b, 1.).unwrap();
        r.finish().unwrap();
        for (p, expected) in [(a, &first.bmp), (b, &last.bmp)] {
            for dy in [-8., 0., 8.] {
                let capture = r
                    .freeze(Place {
                        bottom: p.bottom + dy,
                        ..p
                    })
                    .unwrap();
                assert_eq!(&capture, expected);
            }
        }
    }

    #[test]
    fn hold_hint_fades_in_and_stays_steady_and_inside_the_slot() {
        let r = surface(1.5);
        let p = parts(r.surface.dpi)[1];
        let draw = |t| {
            r.begin();
            r.join_hint(p, ACCENT, t);
            r.finish().unwrap();
            r.surface.pixels().to_vec()
        };
        assert!(draw(0.).iter().all(|&b| b == 0));
        let waiting = draw(0.5);
        let ready = draw(1.);
        assert!(ready == draw(1.5));
        let energy = |pixels: &[u8]| {
            pixels
                .iter()
                .skip(3)
                .step_by(4)
                .map(|&v| u64::from(v))
                .sum::<u64>()
        };
        assert!(energy(&ready) > energy(&waiting) && energy(&waiting) > 0);
        let width = r.surface.size.cx as usize;
        for (i, pixel) in ready
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter(|(_, c)| c[3] > 0)
        {
            let x = (i % width) as f32 / r.surface.dpi;
            let y = (i / width) as f32 / r.surface.dpi;
            assert!(x > p.x - 1. && x < p.x + p.w && y > p.rect().y - 1. && y < p.bottom);
            assert!(pixel[..3].iter().all(|&v| v <= pixel[3]));
        }
    }
}
