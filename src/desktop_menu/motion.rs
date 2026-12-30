//! A menu opens around the physical click. Keep the last actually presented
//! transform for hit testing and for reversals between timer ticks.
use super::scene::Bounds;
use crate::layout::Place;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use windows::Win32::Foundation::POINT;

pub(super) const INTRO: Duration = Duration::from_millis(300);
static SPRING: AtomicBool = AtomicBool::new(false);

pub(crate) fn set_spring(enabled: bool) {
    SPRING.store(enabled, Ordering::Relaxed);
}

#[derive(Clone, Copy)]
pub(super) struct Spring {
    anchor: (f32, f32),
    pub root: Place,
    pub child: Option<Place>,
}

impl Spring {
    pub fn selected(enabled: bool, point: POINT, bounds: Bounds, root: Place) -> Option<Self> {
        (enabled && SPRING.load(Ordering::Relaxed)).then(|| Self::new(point, bounds, root))
    }

    pub fn new(point: POINT, bounds: Bounds, root: Place) -> Self {
        let x = (point.x - bounds.origin.x) as f32 / bounds.dpi;
        let y = (point.y - bounds.origin.y) as f32 / bounds.dpi;
        Self {
            anchor: (
                x.clamp(root.x, root.x + root.w),
                y.clamp(root.bottom - root.h, root.bottom),
            ),
            root,
            child: None,
        }
    }

    fn scale(self, p: Place, scale: f32, alpha: f32) -> Place {
        let (x, y) = self.anchor;
        Place {
            x: x + (p.x - x) * scale,
            bottom: y + (p.bottom - y) * scale,
            w: p.w * scale,
            h: p.h * scale,
            alpha: p.alpha * alpha,
            r: 0.,
        }
    }

    pub fn opening(self, end: Place, progress: f32) -> Place {
        if progress >= 1. {
            return end;
        }
        let u = (1. - progress).clamp(0., 1.);
        // A cubic back-out curve with a single, roughly 2% overshoot. Keep
        // the coloured edge inside the existing shadow margin at every DPI.
        let k = 1. + u * u * (0.76 - 1.76 * u);
        let scale = (0.06 + 0.94 * k).min(1. + 9. / end.w.max(end.h));
        self.scale(end, scale, 0.12 + 0.88 * k.clamp(0., 1.))
    }

    pub fn inverse(self, end: Place, point: (f32, f32)) -> (f32, f32) {
        (
            end.x + (point.0 - self.root.x) * end.w / self.root.w,
            end.bottom + (point.1 - self.root.bottom) * end.h / self.root.h,
        )
    }

    pub fn closing(self, p: Place, progress: f32) -> Place {
        if progress <= 0. {
            return p;
        }
        let t = progress.min(1.);
        let scale = 1. - t * t * (2.5 - 1.5 * t);
        self.scale(p, scale, 1. - t * t)
    }

    pub fn outro(self, full: Place) -> Duration {
        Duration::from_secs_f32(0.26 * (self.root.w / full.w).clamp(0.3, 1.))
    }
}

#[cfg(test)]
mod tests {
    use super::super::{model::Target, scene::Panel};
    use super::*;
    use crate::graphics::Renderer;

    fn fixtures() -> impl Iterator<Item = (Bounds, POINT, Panel)> {
        [0.75, 1., 1.25, 1.5, 2., 3.]
            .into_iter()
            .flat_map(|dpi: f32| {
                [(false, false), (true, false), (false, true), (true, true)]
                    .into_iter()
                    .map(move |(left, up)| {
                        let mut panel = Panel::new(Target::Background(Default::default()), None);
                        panel.bounds.x = if left { 259. } else { 12. };
                        panel.bounds.y = 12.;
                        let b = Bounds {
                            origin: POINT { x: -1900, y: -800 },
                            width: (591. * dpi).ceil() as i32,
                            height: ((panel.bounds.h + 24.) * dpi).ceil() as i32,
                            left,
                            up,
                            dpi,
                        };
                        let point = POINT {
                            x: b.origin.x + if left { b.width - 3 } else { 3 },
                            y: b.origin.y + if up { b.height - 3 } else { 3 },
                        };
                        (b, point, panel)
                    })
            })
    }

    #[test]
    fn spring_stays_anchored_and_inside_the_shadow_margin() {
        for (b, point, panel) in fixtures() {
            let end = panel.pose(1., b.left, b.up);
            let s = Spring::new(point, b, end);
            let mut max = 0f32;
            for i in 0..=100 {
                let p = s.opening(end, i as f32 / 100.);
                max = max.max(p.w / end.w);
                let inverse = Spring { root: p, ..s }.inverse(end, s.anchor);
                assert!(
                    (inverse.0 - s.anchor.0).abs() < 0.002
                        && (inverse.1 - s.anchor.1).abs() < 0.002
                );
                let inset = 12. * p.w / end.w;
                assert!(p.x + inset >= 0. && p.bottom - p.h + inset >= 0.);
                assert!(
                    p.x + p.w - inset <= b.width as f32 / b.dpi
                        && p.bottom - inset <= b.height as f32 / b.dpi
                );
                assert!((0.0..=1.0).contains(&p.alpha));
            }
            assert!(max > 1.01 && max < 1.023);
            assert_eq!(s.opening(end, 1.), end);
        }
    }

    #[test]
    fn during_expansion_only_the_visible_button_receives_the_click() {
        for (b, point, panel) in fixtures() {
            let end = panel.pose(1., b.left, b.up);
            let mut s = Spring::new(point, b, end);
            for t in [0., 0.07, 0.12, 0.35, 0.65, 0.8, 1.] {
                s.root = s.opening(end, t).aligned(b.dpi);
                for button in panel.buttons.iter().filter(|b| b.row.enabled) {
                    let r = button.rect;
                    let x = panel.bounds.x + r.x + r.w / 2.;
                    let y = panel.bounds.y + r.y + r.h / 2.;
                    let shown = (
                        s.root.x + (x - end.x) * s.root.w / end.w,
                        s.root.bottom + (y - end.bottom) * s.root.h / end.h,
                    );
                    assert_eq!(panel.hit(s.inverse(end, shown)), Some(button.row.action));
                }
                assert!(
                    panel
                        .hit(s.inverse(end, (s.root.x - 1., s.root.bottom)))
                        .is_none()
                );
            }
        }
    }

    #[test]
    fn interrupted_close_preserves_first_frame_and_shrinks_both_layers() {
        for (b, point, panel) in fixtures() {
            let end = panel.pose(1., b.left, b.up);
            let mut s = Spring::new(point, b, end);
            let child = Place {
                x: 330.,
                bottom: 230.,
                w: 242.,
                h: 100.,
                alpha: 0.6,
                r: 0.,
            };
            for t in [0., 0.04, 0.24, 0.55, 0.72, 1.] {
                s.root = s.opening(end, t).aligned(b.dpi);
                assert!(s.outro(end) <= Duration::from_millis(261));
                for start in [s.root, child] {
                    let mut before = start;
                    assert_eq!(s.closing(start, 0.), start);
                    for i in 1..=100 {
                        let p = s.closing(start, i as f32 / 100.);
                        assert!(p.w < before.w && p.h < before.h && p.alpha < before.alpha);
                        before = p;
                    }
                    assert_eq!((before.w, before.h, before.alpha), (0., 0., 0.));
                    assert_eq!((before.x, before.bottom), s.anchor);
                }
            }
        }
    }

    #[test]
    fn interrupted_spring_replays_identical_pixels_before_shrinking() {
        let (b, point, mut panel) = fixtures()
            .find(|(b, _, _)| b.up && b.left && b.dpi == 1.25)
            .unwrap();
        let end = panel.pose(1., b.left, b.up);
        let spring = Spring::new(point, b, end);
        let mut renderer = Renderer::new(b.width, b.height, 0, 0, b.dpi).unwrap();
        panel
            .update(&mut renderer, None, None, None, b.left)
            .unwrap();
        let draw = |p| {
            renderer.begin();
            panel.paint_at(&renderer, p).unwrap();
            renderer.finish().unwrap();
            renderer.surface.pixels().to_vec()
        };
        let full = draw(end);
        assert!(full.iter().any(|&v| v > 0));
        assert!(draw(spring.opening(end, 1.)) == full);
        for t in [0., 0.19, 0.42, 0.71, 1.] {
            let pose = spring.opening(end, t);
            let current = draw(pose);
            let reverse = draw(spring.closing(pose.aligned(b.dpi), 0.));
            assert!(current == reverse, "first exit frame changed at {t}");
        }
        assert!(draw(spring.closing(end, 1.)).iter().all(|&v| v == 0));
    }
}
