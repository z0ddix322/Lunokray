//! The registration belongs to a physical HWND, not the current active view.
//! No platform callback ever borrows Bar; events are drained on the UI loop.
use super::*;
use crate::{
    drop_target::{Event, Target},
    ui::{Draw, Rect},
};

#[derive(Clone, Copy)]
struct ShelfFade {
    host: HWND,
    since: Instant,
    from: f32,
    entering: bool,
}

impl ShelfFade {
    fn amount(self, now: Instant, motion: bool) -> f32 {
        let progress = if motion {
            (now.saturating_duration_since(self.since).as_secs_f32() / 0.13).min(1.)
        } else {
            1.
        };
        if self.entering {
            (self.from + progress).min(1.)
        } else {
            (self.from - progress).max(0.)
        }
    }
}

#[derive(Default)]
pub(super) struct Drops {
    targets: Vec<(HWND, Option<Target>)>,
    active: Option<HWND>,
    file: Option<(String, Instant)>,
    fade: Option<ShelfFade>,
}
impl Drops {
    fn reset_glow(&mut self, bar: &mut Bar) {
        self.fade = None;
        bar.set_shelf_glow(0.);
    }
    fn tick_glow(&mut self, bar: &mut Bar, now: Instant) {
        if self.fade.is_some_and(|f| f.host != bar.hwnd) {
            self.reset_glow(bar);
        }
        if !bar.shelf_hover && bar.shelf_glow == 0. {
            self.fade = None;
            return;
        }
        // Reverse from the current intensity instead of restarting at a
        // fixed endpoint when the pointer skims the button repeatedly.
        let fade = self
            .fade
            .filter(|f| f.entering == bar.shelf_hover)
            .unwrap_or(ShelfFade {
                host: bar.hwnd,
                since: now,
                from: bar.shelf_glow,
                entering: bar.shelf_hover,
            });
        self.fade = Some(fade);
        bar.set_shelf_glow(fade.amount(now, bar.cfg.motion));
        let target = if bar.shelf_hover { 1. } else { 0. };
        if bar.shelf_glow != target {
            bar.hover_fx = bar.hover_fx.max(now + Duration::from_millis(32));
        }
    }
    pub(super) fn remove(&mut self, h: HWND) {
        self.targets.retain(|(hwnd, _)| *hwnd != h);
        if self.active == Some(h) {
            self.active = None;
            self.file = None;
        }
    }
    pub(super) fn retire(&mut self, windows: &[HWND]) {
        for &h in windows {
            self.remove(h)
        }
    }
    fn put(
        &mut self,
        h: HWND,
        zone: Option<RECT>,
        files: Option<RECT>,
        shelf: Option<RECT>,
        launcher: Option<RECT>,
    ) {
        if !self.targets.iter().any(|(window, _)| *window == h) {
            self.targets.push((h, Target::attach(h)));
        }
        if let Some((_, Some(target))) = self.targets.iter().find(|(window, _)| *window == h) {
            target.area(zone);
            target.launcher_area(launcher);
            target.file_area(files);
            target.shelf_area(shelf);
        }
    }
}

fn physical(screen: Screen, r: Rect) -> RECT {
    let (_, _, x, y) = screen.canvas();
    let px = |n: f32| (n * screen.dpi).round() as i32;
    RECT {
        left: x + px(r.x),
        top: y + px(r.y),
        right: x + px(r.x + r.w),
        bottom: y + px(r.y + r.h),
    }
}
fn logical(screen: Screen, p: POINT) -> (f32, f32) {
    let (_, _, x, y) = screen.canvas();
    ((p.x - x) as f32 / screen.dpi, (p.y - y) as f32 / screen.dpi)
}
/// Use the actual painted width of this display's APPS layer. A display can
/// have a different app list and scale even when both screens have equal DPI.
fn shelf_rect(screen: Screen, place: Place, width: f32, x: Option<f32>) -> Option<RECT> {
    let x = x?;
    if place.alpha < 0.7 || place.w <= 0. || place.h <= 0. || x < 0. || x + 36. > width {
        return None;
    }
    let mut button = place.rect();
    let scale = button.w / width;
    button.x += x * scale;
    button.w = 36. * scale;
    let rect = physical(screen, button);
    (rect.left < rect.right && rect.top < rect.bottom).then_some(rect)
}

fn shelf_button(
    screen: Screen,
    place: Place,
    layer: Option<&Layer>,
    x: Option<f32>,
) -> Option<RECT> {
    let layer = layer.filter(|l| l.pad == 0. && l.ui.height == HEIGHT)?;
    shelf_rect(screen, place, layer.ui.width, x)
}
fn band(row: &Row, expanded: Option<usize>) -> Rect {
    let mut r = row[APPS].rect();
    if expanded == Some(APPS) {
        let scale = r.h / (body("launcher").1 + 2. * MARGIN);
        let h = (60. * scale).min(r.h);
        r.y += r.h - h;
        r.h = h;
        return r;
    }
    // Accept a shortcut on any visible capsule. Transparent gaps remain
    // click-through. Documents are never sent to an application by us.
    for (i, p) in row.iter().enumerate() {
        if expanded != Some(i)
            && p.alpha > 0.7
            && p.w > 0.
            && (p.bottom - row[APPS].bottom).abs() < 2.
        {
            let right = (r.x + r.w).max(p.x + p.w);
            r.x = r.x.min(p.x);
            r.w = right - r.x;
        }
    }
    r
}
impl Bar {
    pub(crate) fn shelf_anchor(&self) -> Option<RECT> {
        if !self.visible
            || self.pause_until.is_some()
            || self.visibility.presented != 0.
            || self.expanded() == Some(APPS)
        {
            return None;
        }
        shelf_button(
            self.screen,
            self.shown[APPS],
            self.layers[APPS].as_ref(),
            self.cfg.taskbar.shelf_x(),
        )
    }

    fn shelf_highlight(&mut self, hover: bool) {
        if self.shelf_hover != hover {
            self.shelf_hover = hover;
            self.dirty(APPS);
        }
    }

    fn set_shelf_glow(&mut self, amount: f32) {
        if self.shelf_glow != amount {
            self.shelf_glow = amount;
            self.dirty(APPS);
        }
    }

    pub(crate) fn paint_shelf_drag(&self, ui: &mut Ui) {
        if !self.shelf_hover && self.shelf_glow == 0. {
            return;
        }
        let Some(x) = self.cfg.taskbar.shelf_x() else {
            return;
        };
        if ui.hover == "s:shelf" {
            ui.hover.clear();
        }
        let v = self.shelf_glow;
        let t = v * v * (3. - 2. * v);
        let radius = if ui.calm { 17. } else { 13. + 4. * t };
        let center = x + 18.;
        let alpha =
            |color: u32, peak: f32| (color & 0x00ff_ffff) | (((peak * t).round() as u32) << 24);
        ui.ops.push(Draw::Highlight(
            Rect::new(center - radius, 22. - radius, 2. * radius, 2. * radius),
            radius,
            alpha(0x00ff_ffff, 48.),
        ));
        let width = if ui.calm { 12. } else { 4. + 8. * t };
        ui.rect(
            center - width * 0.5,
            34.,
            width,
            2.,
            1.,
            alpha(ui.accent, 235.),
        );
    }

    fn launcher_strip(&self) -> Option<(Place, &Layer, Rect)> {
        let (l, goal) = self.menu.as_ref().filter(|_| self.centered_apps())?;
        let p = self.center.last.unwrap_or(*goal);
        if p.alpha < 0.7 || p.w <= 0. || p.h <= 0. {
            return None;
        }
        let sx = p.w / (l.ui.width + 2. * l.pad);
        let sy = p.h / (l.ui.height + 2. * l.pad);
        let h = (45. + l.pad) * sy;
        let area = Rect::new(p.x + l.pad * sx, p.bottom - h, l.ui.width * sx, h);
        Some((p, l, area))
    }

    /// Coordinate transform also handles fractional scaling and negative monitor origins.
    pub(crate) fn pin_slot_at(&self, x: f32, y: f32) -> Option<usize> {
        if !self.visible || self.pause_until.is_some() || self.shown[APPS].alpha < 0.7 {
            return None;
        }
        if let Some((p, l, area)) = self.launcher_strip()
            && p.rect().contains(x, y)
        {
            let grid_x = (x - p.x) * (l.ui.width + 2. * l.pad) / p.w - l.pad;
            return area
                .contains(x, y)
                .then(|| self.apps.row_slot(grid_x - crate::apps::GRID_PIN_X));
        }
        let p = self.shown[APPS];
        let r = p.rect();
        let layer = self.layers[APPS].as_ref()?;
        let lx = (x - r.x) * (layer.ui.width + 2. * layer.pad) / r.w - layer.pad;
        let dy = if self.cfg.arrangement.top[APPS] {
            -self.visibility.presented
        } else {
            self.visibility.presented
        };
        let ly = (y - r.y - dy) * (layer.ui.height + 2. * layer.pad) / r.h - layer.pad;
        if self.expanded() == Some(APPS) {
            if !matches!(self.page, "launcher" | "search" | "windows")
                || !(0. ..=layer.ui.width).contains(&lx)
                || !(layer.ui.height - 45. ..=layer.ui.height + layer.pad + 5.).contains(&ly)
            {
                return None;
            }
            return Some(self.apps.row_slot(lx - crate::apps::GRID_PIN_X));
        }
        // A captured launcher drag receives events even beyond the bar and on
        // other displays. A release there must not add an app to the last slot.
        if !(0. ..=layer.ui.height).contains(&ly)
            || (self.apps.pin_dragging() && !(0. ..=layer.ui.width).contains(&lx))
            || !band(&self.shown, self.expanded()).contains(x, y - dy)
        {
            return None;
        }
        Some(self.apps.pin_slot(lx - self.dock_start()))
    }
    pub(crate) fn dock_start(&self) -> f32 {
        self.cfg.taskbar.offset()
    }
    fn pin_preview(&mut self, value: Option<usize>) {
        if value != self.apps.pin_cursor {
            self.apps.pin_cursor = value;
            self.dirty(APPS);
        }
    }
    fn reveal_for_file(&mut self, id: &str) {
        let candidate = if let Some(action) = id.strip_prefix("win:activate:") {
            let Some((handle, pid)) = action.split_once(':') else {
                return;
            };
            let (Ok(h), Ok(pid)) = (handle.parse::<isize>(), pid.parse::<u32>()) else {
                return;
            };
            self.peek.as_ref().map(|p| (p.id.clone(), h, pid))
        } else {
            self.apps.peek(id).and_then(|p| {
                if p.windows.len() != 1 {
                    return None;
                }
                Some((id.to_owned(), p.windows[0].handle, p.windows[0].pid))
            })
        };
        if let Some((key, h, pid)) = candidate {
            self.hide_peek();
            self.peek_suppress = key.clone();
            let _ = self
                .apps
                .peek_action(&key, h, pid, crate::apps::PeekAction::Activate);
        }
    }
}

impl Displays {
    pub(super) fn refresh_drops(&mut self, bar: &mut Bar) {
        let visible = bar.visible
            && bar.pause_until.is_none()
            && bar.visibility.presented == 0.
            && bar.shown[APPS].alpha >= 0.7;
        let r = if bar.expanded() == Some(APPS) {
            let mut r = bar.shown[APPS].rect();
            let h = (60. * r.h / (body(bar.page).1 + 2. * MARGIN)).min(r.h);
            r.y += r.h - h;
            r.h = h;
            r
        } else {
            band(&bar.shown, bar.expanded())
        };
        let files = bar.peek.as_ref().filter(|_| visible).map(|p| {
            let mut body = p.place.rect();
            let end = (r.y + r.h).max(body.y + body.h);
            body.y = body.y.min(r.y);
            body.h = end - body.y;
            physical(bar.screen, body)
        });
        let shelf = bar.shelf_anchor();
        if shelf.is_none() || self.drops.active != Some(bar.hwnd) {
            bar.shelf_highlight(false);
        }
        if shelf.is_none() || self.drops.fade.is_some_and(|f| f.host != bar.hwnd) {
            self.drops.reset_glow(bar);
        }
        self.drops.put(
            bar.hwnd,
            visible.then(|| physical(bar.screen, r)),
            files,
            shelf,
            bar.launcher_strip()
                .filter(|_| visible)
                .map(|(_, _, area)| physical(bar.screen, area)),
        );
        for view in &self.others {
            let active =
                view.visible && bar.pause_until.is_none() && view.visibility.presented == 0.;
            let shelf = if active {
                shelf_button(
                    view.screen,
                    view.row[APPS],
                    view.layers[APPS].as_ref(),
                    bar.cfg.taskbar.shelf_x(),
                )
            } else {
                None
            };
            self.drops.put(
                view.h,
                active.then(|| physical(view.screen, band(&view.row, None))),
                None,
                shelf,
                None,
            );
        }
        bar.drop_targets = self
            .drops
            .targets
            .iter()
            .filter(|(_, t)| t.is_some())
            .count();
    }
    pub(crate) fn poll_drops(&mut self, bar: &mut Bar, now: Instant) -> Result<()> {
        let mut pending = Vec::new();
        for (h, target) in &self.drops.targets {
            if let Some(target) = target {
                pending.extend(target.take().into_iter().map(|e| (*h, e)));
            }
        }
        for (h, event) in pending {
            if event == Event::Leave {
                if self.drops.active == Some(h) {
                    self.drops.active = None;
                    self.drops.file = None;
                    bar.pin_preview(None);
                    bar.shelf_highlight(false);
                    bar.leave();
                }
                continue;
            }
            if bar.press.is_some() || bar.pause_until.is_some() {
                bar.shelf_highlight(false);
                continue;
            }
            if bar.hwnd != h {
                self.select(bar, h)?;
            }
            if bar.hwnd != h || !bar.visible || bar.visibility.presented != 0. {
                bar.shelf_highlight(false);
                continue;
            }
            self.drops.active = Some(h);
            if !matches!(event, Event::ShelfHover(_)) {
                bar.shelf_highlight(false);
            }
            match event {
                Event::ShelfHover(p) => {
                    bar.leave();
                    bar.pointer = logical(bar.screen, p);
                    bar.hide_peek();
                    bar.clear_tip();
                    self.drops.file = None;
                    bar.pin_preview(None);
                    bar.shelf_highlight(bar.shelf_anchor().is_some());
                }
                Event::ShelfDrop(anchor, paths) => {
                    self.drops.active = None;
                    self.drops.file = None;
                    bar.pin_preview(None);
                    bar.leave();
                    bar.hide_peek();
                    bar.clear_tip();
                    // This is the physical button on the receiving monitor at
                    // release, even if selecting it just changed the layout.
                    bar.shelf.add(paths);
                    bar.shelf.show(anchor);
                    bar.dirty(APPS);
                }
                Event::Hover(p) => {
                    let (x, y) = logical(bar.screen, p);
                    bar.pointer = (x, y);
                    bar.hide_peek();
                    bar.clear_tip();
                    bar.hover.clear();
                    self.drops.file = None;
                    bar.pin_preview(bar.pin_slot_at(x, y));
                }
                Event::Drop(p, paths) => {
                    let (x, y) = logical(bar.screen, p);
                    self.drops.active = None;
                    self.drops.file = None;
                    bar.pin_preview(None);
                    if let Some(slot) = bar.pin_slot_at(x, y) {
                        bar.close(false);
                        bar.apps.request_pin(slot, paths);
                    }
                }
                Event::FileHover(p) => {
                    bar.pin_preview(None);
                    let (x, y) = logical(bar.screen, p);
                    bar.mouse_move(x, y);
                    let current = bar.hover.as_str();
                    if !current.starts_with("a:t:") && !current.starts_with("win:activate:") {
                        self.drops.file = None;
                    } else if self.drops.file.as_ref().is_none_or(|(id, _)| id != current) {
                        self.drops.file = Some((current.into(), now));
                    }
                }
                Event::Leave => {}
            }
        }
        self.drops.tick_glow(bar, now);
        if let Some((id, since)) = &mut self.drops.file
            && self.drops.active == Some(bar.hwnd)
            && bar.visible
            && bar.pause_until.is_none()
            && bar.visibility.presented == 0.
            && !bar.shelf_hover
            && bar.hover == *id
            && now.saturating_duration_since(*since) >= Duration::from_millis(570)
        {
            *since = now + Duration::from_secs(60);
            bar.reveal_for_file(id);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shelf_highlight_reverses_without_jumping_and_respects_disabled_motion() {
        let start = Instant::now();
        let enter = ShelfFade {
            host: HWND::default(),
            since: start,
            from: 0.,
            entering: true,
        };
        let mid = start + Duration::from_millis(65);
        assert_eq!(enter.amount(start, true), 0.);
        assert_eq!(enter.amount(start, false), 1.);
        assert!((enter.amount(mid, true) - 0.5).abs() < 0.001);
        let exit = ShelfFade {
            since: mid,
            from: enter.amount(mid, true),
            entering: false,
            ..enter
        };
        assert_eq!(exit.amount(mid, true), enter.amount(mid, true));
        assert_eq!(exit.amount(mid, false), 0.);
        assert_eq!(exit.amount(mid + Duration::from_millis(66), true), 0.);
        assert_eq!(enter.amount(start + Duration::from_millis(131), true), 1.);
    }

    #[test]
    fn shelf_button_tracks_the_rendered_layer_per_monitor() {
        for (screen, width, scale) in [
            (
                Screen {
                    left: 0,
                    top: 0,
                    width: 1920,
                    height: 1080,
                    dpi: 1.,
                    ..Default::default()
                },
                420.,
                1.5,
            ),
            (
                Screen {
                    left: -2560,
                    top: -900,
                    width: 2560,
                    height: 1440,
                    dpi: 1.25,
                    ..Default::default()
                },
                780.,
                0.875,
            ),
        ] {
            let place = Place {
                x: 120.,
                bottom: screen.logical().1 - 8.,
                w: width * scale,
                h: HEIGHT * scale,
                alpha: 1.,
                ..Default::default()
            }
            .aligned(screen.dpi);
            let rect = shelf_rect(screen, place, width, Some(124.)).unwrap();
            let (left, top) = logical(
                screen,
                POINT {
                    x: rect.left,
                    y: rect.top,
                },
            );
            assert!((left - (120. + 124. * scale)).abs() < 1.);
            assert!((top - place.rect().y).abs() < 0.51);
            assert!(((rect.right - rect.left) as f32 - 36. * screen.dpi * scale).abs() <= 1.);
            assert_eq!(
                rect.bottom,
                screen.top + screen.height - (8. * screen.dpi) as i32
            );
            assert!(rect.left >= screen.left && rect.right <= screen.left + screen.width);
            assert!(shelf_rect(screen, place, width, None).is_none());
            assert!(shelf_rect(screen, Place { alpha: 0., ..place }, width, Some(124.)).is_none());
            assert!(shelf_rect(screen, place, 110., Some(124.)).is_none());
        }
    }

    #[test]
    fn physical_drop_point_roundtrips_across_canvas_origins() {
        for dpi in [1., 1.25, 1.5, 1.75, 2., 3.] {
            let screen = Screen {
                left: -2560,
                top: -900,
                width: 2560,
                height: 1440,
                dpi,
                ..Default::default()
            };
            let r = physical(screen, Rect::new(372., 308., 321., 44.));
            let (x, y) = logical(
                screen,
                POINT {
                    x: r.left,
                    y: r.top,
                },
            );
            assert!((x - 372.).abs() < 0.51 && (y - 308.).abs() < 0.51);
            assert!(r.right > r.left && r.bottom > r.top);
        }
    }
}
