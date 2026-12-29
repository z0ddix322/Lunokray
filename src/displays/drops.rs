//! The registration belongs to a physical HWND, not the current active view.
//! No platform callback ever borrows Bar; events are drained on the UI loop.
use super::*;
use crate::{
    drop_target::{Event, Target},
    ui::Rect,
};

#[derive(Default)]
pub(super) struct Drops {
    targets: Vec<(HWND, Option<Target>)>,
    active: Option<HWND>,
    file: Option<(String, Instant)>,
}
impl Drops {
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
    fn put(&mut self, h: HWND, zone: Option<RECT>, files: Option<RECT>) {
        if !self.targets.iter().any(|(window, _)| *window == h) {
            self.targets.push((h, Target::attach(h)));
        }
        if let Some((_, Some(target))) = self.targets.iter().find(|(window, _)| *window == h) {
            target.area(zone);
            target.file_area(files);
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
        if expanded != Some(i) && p.alpha > 0.7 && p.w > 0. {
            let right = (r.x + r.w).max(p.x + p.w);
            r.x = r.x.min(p.x);
            r.w = right - r.x;
        }
    }
    r
}
impl Bar {
    /// Coordinate transform also handles fractional scaling and negative monitor origins.
    pub(crate) fn pin_slot_at(&self, x: f32, y: f32) -> Option<usize> {
        if !self.visible || self.pause_until.is_some() || self.shown[APPS].alpha < 0.7 {
            return None;
        }
        let p = self.shown[APPS];
        let r = p.rect();
        let layer = self.layers[APPS].as_ref()?;
        let lx = (x - r.x) * (layer.ui.width + 2. * layer.pad) / r.w - layer.pad;
        let ly = (y - r.y - self.visibility.presented) * (layer.ui.height + 2. * layer.pad) / r.h
            - layer.pad;
        if self.expanded() == Some(APPS) {
            if !matches!(self.page, "launcher" | "search" | "windows")
                || !(0. ..=layer.ui.width).contains(&lx)
                || !(layer.ui.height - 45. ..=layer.ui.height + layer.pad + 5.).contains(&ly)
            {
                return None;
            }
            return Some(self.apps.row_slot(lx - crate::apps::GRID_PIN_X));
        }
        if !(0. ..=layer.ui.height).contains(&ly) {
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
            body.h = (r.y + r.h - body.y).max(body.h);
            physical(bar.screen, body)
        });
        self.drops
            .put(bar.hwnd, visible.then(|| physical(bar.screen, r)), files);
        for view in &self.others {
            let active =
                view.visible && bar.pause_until.is_none() && view.visibility.presented == 0.;
            self.drops.put(
                view.h,
                active.then(|| physical(view.screen, band(&view.row, None))),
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
                    bar.leave();
                }
                continue;
            }
            if bar.press.is_some() {
                continue;
            }
            if bar.hwnd != h {
                self.select(bar, h)?;
            }
            if bar.hwnd != h || !bar.visible {
                continue;
            }
            self.drops.active = Some(h);
            match event {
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
        if let Some((id, since)) = &mut self.drops.file
            && self.drops.active == Some(bar.hwnd)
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
