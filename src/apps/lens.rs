//! Magnification moves the artwork inside the existing hit cells. Neither the
//! launcher grid nor an inactive monitor owns the active pointer's state.
use super::{Apps, MAX_VISIBLE, Ui};
use crate::ui::{Draw, Rect};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Default)]
struct Response {
    lead: f32,
    value: f32,
}
impl Response {
    fn at(value: f32) -> Self {
        Self { lead: value, value }
    }

    // Exact step of two consecutive first-order filters. Both states remain
    // continuous on reversals and bounded even if frames arrive irregularly.
    fn follow(&mut self, to: f32, elapsed: f32, decay: f32, tolerance: f32) {
        let d = self.lead - to;
        // The three coefficients are non-negative and sum to one. Guard
        // against rounding at the ends for both unit weights and coordinates.
        self.value = (to + (self.value - to + d * elapsed) * decay).clamp(
            self.value.min(self.lead).min(to),
            self.value.max(self.lead).max(to),
        );
        self.lead = to + d * decay;
        if (self.value - to).abs().max((self.lead - to).abs()) < tolerance {
            self.lead = to;
            self.value = to;
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Band {
    x: f32,
    width: f32,
}
impl Band {
    fn paint(self, ui: &mut Ui, light: f32) {
        let alpha = (light * 32.).round() as u32;
        if alpha == 0 || ui.width <= 0. {
            return;
        }
        // Reflow can shorten the strip while the old position fades out.
        let w = self.width.min(ui.width);
        let x = self.x.clamp(0., ui.width - w);
        let h = (w + 4.).clamp(32., 38.);
        let rect = Rect::new(x, 21.5 - h * 0.5, w, h);
        ui.ops.push(Draw::Highlight(
            rect,
            w.min(h) * 0.47,
            (alpha << 24) | 0xffffff,
        ));
    }
}

/// One background for the entire strip, including its overflow button.
/// Only the active monitor advances this state. Artwork uses the original
/// hit cells, never the moving backdrop, for both zoom and press feedback.
#[derive(Default)]
pub(super) struct Highlight {
    target: Option<Band>,
    held: Option<usize>,
    last: Option<f64>,
    x: Response,
    width: Response,
    light: Response,
    presses: [Response; MAX_VISIBLE],
}
impl Highlight {
    fn draw(&mut self, ui: &mut Ui, target: Option<Band>, held: Option<usize>) -> bool {
        let brightness = |band: Option<Band>, held: Option<usize>| {
            if held.is_some() {
                1.
            } else if band.is_some() {
                0.75
            } else {
                0.
            }
        };
        if !ui.motion {
            if let Some(band) = target {
                band.paint(ui, brightness(target, held));
            }
            return false;
        }
        let last = self.last.replace(ui.time).unwrap_or(ui.time);
        let dt = (ui.time - last).clamp(0., 1.) as f32;
        if dt > 0. {
            // Integrate the previous target first. A reversal changes the
            // destination, not the current position or its velocity.
            let elapsed = dt * if ui.calm { 72. } else { 88. };
            let decay = (-elapsed).exp();
            if let Some(band) = self.target {
                // Land on the exact button before the final scheduled frame,
                // including a jump from end to end of the widest calm Dock.
                self.x.follow(band.x, elapsed, decay, 1. / 64.);
                self.width.follow(band.width, elapsed, decay, 1. / 64.);
            }
            self.light
                .follow(brightness(self.target, self.held), elapsed, decay, 0.0004);
            for (i, p) in self.presses.iter_mut().enumerate() {
                p.follow(
                    if self.held == Some(i) { 1. } else { 0. },
                    elapsed,
                    decay,
                    0.0004,
                );
            }
        }
        if self.target.is_none()
            && self.light.value < 0.01
            && let Some(band) = target
        {
            self.x = Response::at(band.x);
            self.width = Response::at(band.width);
        }
        let changed = self.target != target || self.held != held;
        self.target = target;
        self.held = held;
        Band {
            x: self.x.value,
            width: self.width.value,
        }
        .paint(ui, self.light.value);
        changed
    }
}

#[derive(Default)]
pub(super) struct Lens {
    cursor: Option<f32>,
    focus: Option<f32>,
    last: Option<f64>,
    cells: [Response; MAX_VISIBLE],
}

// Position in button units. The label of a wide window button extends the
// centre plateau. Either side of a shared edge evaluates to the same point.
fn position(index: usize, width: f32, step: f32, local: Option<f32>) -> f32 {
    let x = local.unwrap_or(step * 0.5).clamp(0., width);
    let half = step * 0.5;
    let offset = (x - half).min(0.) + (x - (width - half)).max(0.);
    index as f32 + offset / step
}

fn strength(index: usize, focus: f32) -> f32 {
    let u = (1. - (index as f32 - focus).abs() * 0.5).max(0.);
    u * u * (3. - 2. * u)
}

impl Lens {
    fn advance(&mut self, time: f64, calm: bool, next: Option<f32>) -> bool {
        let before = self.last.replace(time).unwrap_or(time);
        let dt = (time - before).clamp(0., 1.) as f32;
        // First finish the elapsed interval under the *old* target. A pointer
        // move cannot change the image already presented at that timestamp.
        if dt > 0. {
            let elapsed = dt * if calm { 70. } else { 88. };
            let decay = (-elapsed).exp();
            for (i, cell) in self.cells.iter_mut().enumerate() {
                let to = self.focus.map_or(0., |p| strength(i, p));
                cell.follow(to, elapsed, decay, 0.0004);
            }
        }
        let changed = self.focus != next;
        self.focus = next;
        changed
    }
}

impl Apps {
    pub fn set_dock_lens(&mut self, on: bool) {
        if on != self.dock_lens.is_some() {
            self.dock_lens = on.then(Lens::default);
            self.clear_dock_motion();
        }
    }

    /// The caller already transformed physical pixels to the hovered button's
    /// logical coordinates. A move inside one button can still affect its peers.
    pub fn dock_pointer(&mut self, local_x: Option<f32>) -> bool {
        let Some(lens) = &mut self.dock_lens else {
            return false;
        };
        let next = local_x.filter(|x| x.is_finite());
        let changed = lens.cursor != next;
        lens.cursor = next;
        changed
    }

    pub(super) fn clear_dock_motion(&mut self) {
        self.strip_motion = Default::default();
        self.dock_highlight = Default::default();
        if let Some(lens) = &mut self.dock_lens {
            *lens = Lens::default();
        }
    }

    pub(super) fn update_dock_motion(
        &mut self,
        ui: &mut Ui,
        primary: bool,
        hovered: Option<(usize, f32, f32)>,
        overflow: bool,
    ) {
        if !primary {
            return;
        }
        let blocked = self.drag_active() || self.pin_cursor.is_some();
        let step = self.dock_size.step;
        let hovered = hovered.filter(|_| !blocked);
        let cell = if overflow && ui.hover == "a:more" && !blocked {
            Some((MAX_VISIBLE, ui.width - step, step))
        } else {
            hovered
        };
        let band = cell.map(|(_, x, w)| {
            let width = if w <= step { (w - 2.).min(40.) } else { w - 3. };
            Band {
                x: x + (w - width) * 0.5,
                width,
            }
        });
        let held = cell.filter(|_| ui.pressed == ui.hover).map(|c| c.0);
        if !ui.motion {
            self.clear_dock_motion();
            self.dock_highlight.draw(ui, band, held);
            return;
        }
        if let Some(lens) = &mut self.dock_lens {
            let next = hovered.map(|(i, _, width)| position(i, width, step, lens.cursor));
            if lens.advance(ui.time, ui.calm, next) {
                self.strip_motion.wake = self
                    .strip_motion
                    .wake
                    .max(Some(Instant::now() + Duration::from_millis(155)));
            }
        } else if !blocked {
            self.strip_motion.update(ui, "a:t:");
        } else {
            self.strip_motion = Default::default();
        }
        if blocked {
            // Only the drop target should be painted during a drag.
            self.dock_highlight = Default::default();
        } else if self.dock_highlight.draw(ui, band, held) {
            // Bound the schedule even when the Dock disappears mid-flight.
            // Identical frames and a stationary pointer never extend it.
            self.strip_motion.wake = Some(Instant::now() + Duration::from_millis(190));
        }
    }

    pub(super) fn dock_progress(&self, ui: &Ui, primary: bool, i: usize, id: &str) -> f32 {
        if !primary || !ui.motion {
            return 0.;
        }
        let t = match &self.dock_lens {
            Some(lens) => lens.cells[i].value,
            None => self.strip_motion.progress(ui, id),
        };
        let pressure = self.dock_highlight.presses[i].value;
        if pressure == 0. {
            return t;
        }
        // Retract by up to 4.5% using the same two pixel-snapped texture
        // endpoints as the lens. No transient bitmap or hitbox is required.
        let zoom = self.dock_size.zoom(self.dock_lens.is_some());
        t * (1. - pressure * (0.045 * zoom.peak / (zoom.peak - zoom.rest)).min(1.))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        apps::{DockSize, Window},
        taskbar::Buttons,
    };

    fn frame(a: &mut Apps, hover: &str, time: f64, primary: bool) -> Ui {
        sample(a, hover, "", time, primary, primary)
    }

    fn sample(
        a: &mut Apps,
        hover: &str,
        press: &str,
        time: f64,
        primary: bool,
        motion: bool,
    ) -> Ui {
        let mut ui = Ui::new(a.width(), 44., 0xffc7ba98);
        ui.time = time;
        ui.hover = hover.to_owned();
        ui.pressed = press.to_owned();
        ui.motion = motion;
        a.strip(&mut ui, primary.then(Instant::now));
        ui
    }

    fn highlight(ui: &Ui) -> Option<(Rect, u32)> {
        let mut bands = ui.ops.iter().filter_map(|op| match op {
            Draw::Highlight(r, radius, color) => {
                assert!(r.x >= 0. && r.x + r.w <= ui.width + 0.001);
                assert!(r.y > 0. && r.y + r.h < ui.height);
                assert!(*radius >= 0.45 * r.w.min(r.h));
                Some((*r, color >> 24))
            }
            _ => None,
        });
        let one = bands.next();
        assert!(bands.next().is_none(), "multiple hover fills");
        one
    }

    fn icons(ui: &Ui) -> Vec<Rect> {
        ui.ops
            .iter()
            .filter_map(|op| match op {
                Draw::Gradient(r, ..) => Some(*r),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn slowest_longest_glide_settles_before_sleep_and_refits_when_a_window_closes() {
        let mut ui = Ui::new(52. * MAX_VISIBLE as f32, 44., 0xffc7ba98);
        ui.calm = true;
        let mut glow = Highlight::default();
        let left = Band { x: 6., width: 40. };
        let right = Band {
            x: ui.width - 46.,
            width: 40.,
        };
        assert!(glow.draw(&mut ui, Some(left), None));
        ui.time = 0.25;
        assert!(glow.draw(&mut ui, Some(right), None));
        for ms in [4, 17, 26, 42, 75, 96, 123, 146, 178, 190] {
            ui.time = 0.25 + ms as f64 / 1000.;
            ui.ops.clear();
            assert!(!glow.draw(&mut ui, Some(right), None));
            assert!(highlight(&ui).is_some());
        }
        assert_eq!(highlight(&ui).unwrap().0.x, right.x);
        ui.width = 28.;
        ui.ops.clear();
        assert!(glow.draw(&mut ui, None, None));
        assert!(highlight(&ui).is_some());
        ui.width = 0.;
        ui.ops.clear();
        assert!(!glow.draw(&mut ui, None, None));
        assert!(highlight(&ui).is_none());
    }

    #[test]
    fn single_highlight_glides_reverses_and_sleeps_even_on_overflow() {
        for lens in [true, false] {
            let mut a = Apps::offline();
            a.preview_pins(MAX_VISIBLE + 1);
            a.set_dock_lens(lens);
            let base = frame(&mut a, "", 0., true);
            let first = &base.hits[0].id;
            let last = &base.hits.last().unwrap().id;
            assert_eq!(last, "a:more");
            frame(&mut a, first, 0.1, true);
            let origin = highlight(&frame(&mut a, first, 0.4, true)).unwrap();
            assert_eq!(origin.1, 24);
            assert_eq!(highlight(&frame(&mut a, last, 0.4, true)), Some(origin));
            let moving = highlight(&frame(&mut a, last, 0.412, true)).unwrap();
            assert!(moving.0.x > origin.0.x && moving.0.x < base.hits.last().unwrap().rect.x);
            assert_eq!(highlight(&frame(&mut a, first, 0.412, true)), Some(moving));
            // Even the first frame after a reversal retains the old momentum.
            let reversed = highlight(&frame(&mut a, first, 0.413, true)).unwrap();
            assert!(reversed.0.x > moving.0.x);
            assert_eq!(highlight(&frame(&mut a, first, 0.7, true)), Some(origin));
            frame(&mut a, "", 0.7, true);
            let fading = highlight(&frame(&mut a, "", 0.725, true)).unwrap();
            assert!(fading.1 > 0 && fading.1 < origin.1);
            assert!(highlight(&frame(&mut a, "", 1., true)).is_none());
            // Simulate expiration without a sleep or timer dependency.
            a.strip_motion.wake = None;
            frame(&mut a, last, 1.1, true);
            assert!(a.strip_motion.wake.is_some());
            let end = highlight(&frame(&mut a, last, 1.4, true)).unwrap();
            assert!(end.0.x > base.hits.last().unwrap().rect.x);
            a.strip_motion.wake = None;
            assert_eq!(highlight(&frame(&mut a, last, 1.5, true)), Some(end));
            assert!(!a.strip_motion.running());
        }
    }

    #[test]
    fn press_retracts_only_the_artwork_and_mouse_leaves_no_copy_on_other_displays() {
        for lens in [true, false] {
            for (size, gap) in [(18, 5), (26, 11), (32, 5), (32, 20)] {
                let mut a = Apps::offline();
                a.preview_pins(4);
                a.set_dock_lens(lens);
                a.set_dock_sizes(size, gap);
                let base = frame(&mut a, "", 0., true);
                let id = &base.hits[1].id;
                frame(&mut a, id, 0.1, true);
                let over = frame(&mut a, id, 0.4, true);
                let big = icons(&over);
                let start = sample(&mut a, id, id, 0.4, true, true);
                assert_eq!(icons(&start), big);
                let held = sample(&mut a, id, id, 0.6, true, true);
                let small = icons(&held);
                assert_eq!(highlight(&held).unwrap().1, 32);
                for (i, r) in small.iter().enumerate() {
                    assert_eq!(held.hits[i].rect, base.hits[i].rect);
                    if i == 1 {
                        assert!(r.w < big[i].w && r.w >= big[i].w * 0.954);
                        assert!((r.x + r.w * 0.5 - (big[i].x + big[i].w * 0.5)).abs() < 0.001);
                    } else {
                        assert_eq!(*r, big[i]);
                    }
                }
                let other = sample(&mut a, id, id, 0.7, false, true);
                assert!(highlight(&other).is_none());
                assert_eq!(icons(&other), icons(&base));
                assert_eq!(icons(&frame(&mut a, id, 0.7, true)), small);
                assert_eq!(icons(&frame(&mut a, id, 1., true)), big);
                a.reset_projection_motion();
                assert!(highlight(&frame(&mut a, "", 1.1, true)).is_none());
                let still = sample(&mut a, id, "", 1.2, true, false);
                assert_eq!(highlight(&still).unwrap().1, 24);
                assert_eq!(icons(&still), icons(&base));
                assert!(!a.strip_motion.running());
            }
        }
    }

    #[test]
    fn lens_keeps_the_hit_map_and_secondary_monitor_still() {
        let mut a = Apps::offline();
        a.preview_pins(5);
        a.set_dock_sizes(29, 12);
        let baseline = frame(&mut a, "", 0., true);
        let id = &baseline.hits[2].id;
        assert!(a.dock_pointer(Some(20.5)));
        assert!(!a.dock_pointer(Some(20.5)));
        frame(&mut a, id, 0.1, true);
        let big = frame(&mut a, id, 0.3, true);
        let sizes = icons(&big);
        for (i, expected) in [29., 31.9, 34.8, 31.9, 29.].into_iter().enumerate() {
            assert!((sizes[i].w - expected).abs() < 0.001);
            assert_eq!(big.hits[i].id, baseline.hits[i].id);
            assert_eq!(big.hits[i].rect, baseline.hits[i].rect);
        }
        assert!((sizes[2].y + sizes[2].h * 0.5 - 20.).abs() < 0.001);
        assert_eq!(icons(&frame(&mut a, "", 0.31, false)), icons(&baseline));
        assert_eq!(icons(&frame(&mut a, id, 0.32, true)), sizes);
        // Movement within one button smoothly transfers weight to the next.
        assert!(a.dock_pointer(Some(41.)));
        assert_eq!(icons(&frame(&mut a, id, 0.33, true)), sizes);
        let edge = icons(&frame(&mut a, id, 0.53, true));
        assert_eq!(edge[2].w, edge[3].w);
        assert!(a.dock_pointer(None));
        assert_eq!(icons(&frame(&mut a, "", 0.53, true)), edge);
        assert_eq!(icons(&frame(&mut a, "", 0.73, true)), icons(&baseline));
    }

    #[test]
    fn disabling_lens_preserves_the_original_single_button_hover() {
        let mut a = Apps::offline();
        a.preview_pins(4);
        a.set_dock_sizes(29, 12);
        a.set_dock_lens(false);
        assert!(!a.dock_pointer(Some(1.)));
        let base = frame(&mut a, "", 0., true);
        let id = &base.hits[1].id;
        frame(&mut a, id, 0.1, true);
        let rects = icons(&frame(&mut a, id, 0.3, true));
        assert_eq!(rects[1].w, 32.);
        assert_eq!(rects[1].y, 5.5);
        assert_eq!(rects[2], icons(&base)[2]);
        a.set_dock_lens(true);
        assert_eq!(icons(&frame(&mut a, id, 0.31, true)), icons(&base));
    }

    #[test]
    fn all_sizes_clear_neighbours_and_indicators_in_both_layouts() {
        for icon in 18..=32 {
            for gap in 5..=20 {
                let size = DockSize::new(icon, gap);
                let zoom = size.zoom(true);
                assert!(zoom.peak > zoom.rest && size.step - zoom.peak >= 3.);
                let title = (size.step - 1.).max((size.step + size.zoom(false).peak) * 0.5 + 3.);
                assert!(title >= (size.step + zoom.peak) * 0.5 + 1.);
                for i in 0..=32 {
                    let t = i as f32 / 32.;
                    let half = (zoom.rest + (zoom.peak - zoom.rest) * t) * 0.5;
                    let up = zoom.lift * t;
                    assert!(up <= 1.5 && 21. - up - half >= 2.);
                    assert!(21.5 - up + half <= 37.5);
                }
            }
        }
    }

    #[test]
    fn repeated_reversals_are_continuous_even_with_irregular_frames() {
        for calm in [false, true] {
            let mut lens = Lens::default();
            let mut time = 0.;
            for step in 0..160 {
                time += [0.002, 0.011, 0.007, 0.029][step % 4];
                lens.advance(time, calm, Some(1.));
                let old = lens.cells.map(|v| v.value);
                lens.advance(time, calm, Some(4.));
                assert_eq!(old, lens.cells.map(|v| v.value));
                assert!(old.iter().all(|v| (0. ..=1.).contains(v)));
            }
            lens.advance(time, calm, None);
            lens.advance(time + 0.16, calm, None);
            assert!(lens.cells.iter().all(|s| s.value == 0.));
        }
    }

    #[test]
    fn labels_and_active_marks_stay_fixed_across_window_peers_and_drag() {
        let mut a = Apps::offline();
        a.preview_pins(4);
        a.buttons = Buttons::Separate;
        a.set_dock_sizes(29, 12);
        for n in 1..=2 {
            a.groups[1].windows.push(Window {
                handle: n,
                pid: 5,
                title: format!("Title {n}"),
                exe: String::new(),
                model: String::new(),
            });
        }
        let base = frame(&mut a, "", 0., true);
        let target = &base.hits[2];
        let pin = &base.hits[0];
        frame(&mut a, &pin.id, 0.01, true);
        let compact = highlight(&frame(&mut a, &pin.id, 0.1, true)).unwrap().0;
        a.dock_pointer(Some(target.rect.w * 0.5));
        frame(&mut a, &target.id, 0.1, true);
        let crossing = highlight(&frame(&mut a, &target.id, 0.12, true)).unwrap().0;
        let over = frame(&mut a, &target.id, 0.3, true);
        let wide = highlight(&over).unwrap().0;
        assert!(compact.w < crossing.w && crossing.w < wide.w);
        assert!(wide.x > target.rect.x && wide.w == target.rect.w - 3.);
        let labels = |ui: &Ui| {
            ui.ops
                .iter()
                .filter_map(|op| match op {
                    Draw::Text(r, v, ..) if v.starts_with("Title") => Some(*r),
                    Draw::Box(r, ..) if r.y == 38.5 => Some(*r),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(labels(&base).len(), 4);
        assert_eq!(labels(&base), labels(&over));
        let big = icons(&over);
        assert!(big[2].w > big[1].w && big[1].w > 29.);
        a.begin_icons(
            &target.id,
            target.rect,
            (target.rect.x, target.rect.y),
            true,
        );
        let drag = frame(&mut a, &target.id, 0.3, true);
        assert_eq!(icons(&drag), big);
        assert!(highlight(&drag).is_none());
        assert_eq!(icons(&frame(&mut a, &target.id, 0.5, true)), icons(&base));
        a.finish_icons(false);
    }
}
