//! Hover-only task switcher. It has its own layer and never activates the bar.
//! Each press includes the process and window identity, even after reordering.
use crate::{
    apps::{PeekAction, PeekGroup, PeekWindow},
    bar::Bar,
    graphics::Layer,
    layout::{APPS, Place},
    mirror::WindowThumb,
    ui::*,
};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, RECT};

pub const SLOT: usize = crate::layout::N + 1;
const SHOW: Duration = Duration::from_millis(280);
const TRANSFER: Duration = Duration::from_millis(225);
const SWITCH: Duration = Duration::from_millis(85);
const HEIGHT: f32 = 188.;
const PAGER: f32 = 30.;
const PAD: f32 = 6.;
const GAP: f32 = 7.;

fn captions(group: &PeekGroup) -> Vec<String> {
    crate::apps::window_labels(
        &group.name,
        group.windows.iter().map(|w| w.title.as_str()),
        false,
    )
}
fn command(w: &PeekWindow, action: &str) -> String {
    format!("win:{action}:{}:{}", w.handle, w.pid)
}
fn layout(sw: f32, sh: f32, anchor: Rect, total: usize) -> (Place, usize) {
    let available = (sw - 16.).max(60.);
    let cap = (((available - PAD * 2. + GAP) / 210.).floor() as usize).clamp(1, 5);
    let columns = cap.min(total.max(1));
    let width = (if columns == 1 {
        282.
    } else {
        (columns as f32) * 247. + PAD * 2. - GAP
    })
    .min(available);
    let natural = HEIGHT + if total > columns { PAGER } else { 0. };
    let under = anchor.y < sh * 0.5;
    let room = if under {
        sh - anchor.y - anchor.h - 14.
    } else {
        anchor.y - 14.
    };
    let h = natural.min(room.max(86.));
    let bottom = if under {
        anchor.y + anchor.h + 8. + h
    } else {
        anchor.y - 8.
    }
    .min(sh - 2.)
    .round();
    let x = (anchor.x + (anchor.w - width) / 2.)
        .clamp(8., (sw - width - 8.).max(8.))
        .round();
    (
        Place {
            x,
            w: width,
            h,
            bottom,
            r: 20.,
            alpha: 1.,
        },
        columns,
    )
}
const PREVIEW_DELAY: Duration = Duration::from_millis(380);
#[derive(Clone, Copy)]
struct HoverStart {
    id: (isize, u32),
    at: (f32, f32),
    since: Instant,
}
#[derive(Default)]
struct Dwell {
    waiting: Option<HoverStart>,
    failed: bool,
}
impl Dwell {
    fn ready(&mut self, key: (isize, u32), point: (f32, f32), now: Instant, shown: bool) -> bool {
        if let Some(HoverStart {
            id,
            at: (x, y),
            since,
        }) = self.waiting
            && id == key
            && (shown || (point.0 - x).hypot(point.1 - y) <= 5.)
        {
            return !self.failed && now.saturating_duration_since(since) >= PREVIEW_DELAY;
        }
        self.waiting = Some(HoverStart {
            id: key,
            at: point,
            since: now,
        });
        self.failed = false;
        false
    }
}
pub struct Popup {
    pub id: String,
    pub group: PeekGroup,
    labels: Vec<String>,
    pub layer: Option<Layer>,
    pub place: Place,
    goal: Place,
    birth: Instant,
    last_over: Instant,
    next_check: Instant,
    first: usize,
    cols: usize,
    refresh: bool,
    dwell: Dwell,
    large: crate::window_fx::Hover,
    frames: Vec<(isize, u32, Rect, Option<WindowThumb>)>,
}
impl Popup {
    pub fn new(
        id: String,
        group: PeekGroup,
        screen: (f32, f32),
        anchor: Rect,
        now: Instant,
        motion: bool,
    ) -> Self {
        let (goal, cols) = layout(screen.0, screen.1, anchor, group.windows.len());
        let first = group.windows.iter().position(|w| w.active).unwrap_or(0) / cols * cols;
        let mut this = Self {
            id,
            labels: captions(&group),
            group,
            layer: None,
            place: goal,
            goal,
            birth: now,
            last_over: now,
            next_check: now + Duration::from_millis(180),
            first,
            cols,
            refresh: true,
            dwell: Dwell::default(),
            large: Default::default(),
            frames: vec![],
        };
        this.animate(now, motion);
        this
    }
    fn animate(&mut self, now: Instant, motion: bool) -> bool {
        let t = if motion {
            (now.saturating_duration_since(self.birth).as_secs_f32() / 0.14).clamp(0., 1.)
        } else {
            1.
        };
        self.place = self.goal;
        self.place.alpha = 1. - (1. - t).powi(3);
        let sign = if self.goal.rect().y < 100. { -1. } else { 1. };
        self.place.bottom += sign * (1. - self.place.alpha) * 6.;
        t < 1.
    }
    pub fn shown(&self) -> usize {
        self.frames.len()
    }
    pub fn live(&self) -> usize {
        self.frames.iter().filter(|v| v.3.is_some()).count()
    }
    pub fn clear_large(&mut self) {
        self.dwell = Dwell::default();
        self.large.clear();
    }
    pub(crate) fn large_visible(&self) -> bool {
        self.large.shown()
    }
    fn preview_window(
        &mut self,
        bar: HWND,
        hit: &str,
        point: (f32, f32),
        now: Instant,
        motion: bool,
    ) {
        let target = hit
            .strip_prefix("win:activate:")
            .and_then(|s| s.split_once(':'))
            .and_then(|(a, b)| Some((a.parse::<isize>().ok()?, b.parse::<u32>().ok()?)))
            .filter(|&(h, pid)| {
                self.frames
                    .iter()
                    .any(|f| f.0 == h && f.1 == pid && f.3.is_some())
                    && self
                        .group
                        .windows
                        .iter()
                        .any(|w| (w.handle, w.pid) == (h, pid))
            });
        let Some((handle, pid)) = target else {
            self.clear_large();
            return;
        };
        if !self
            .dwell
            .ready((handle, pid), point, now, self.large.shown())
        {
            self.large.clear();
            return;
        }
        if !self.large.update(bar, handle, pid, now, motion) {
            self.large.clear();
            self.dwell.failed = true;
        }
    }
    pub(crate) fn show_index(&mut self, index: usize) {
        if index < self.group.windows.len() {
            self.first = (index / self.cols) * self.cols;
            self.refresh = true;
        }
    }
    fn scroll(&mut self, delta: i32) {
        self.clear_large();
        let size = self.group.windows.len();
        if size <= self.cols {
            return;
        }
        let pages = size.div_ceil(self.cols);
        let page = (self.first as i32 / self.cols as i32 + delta).rem_euclid(pages as i32);
        self.first = page as usize * self.cols;
        self.refresh = true;
    }
    fn sync(&mut self, mut group: PeekGroup, screen: (f32, f32), anchor: Rect) {
        // Activation changes desktop z-order. Keep each thumbnail under the
        // pointer in its previous slot for the lifetime of this popup.
        let prior = &self.group.windows;
        group.windows.sort_by_key(|w| {
            prior
                .iter()
                .position(|p| (p.handle, p.pid) == (w.handle, w.pid))
                .unwrap_or(usize::MAX)
        });
        let (goal, cols) = layout(screen.0, screen.1, anchor, group.windows.len());
        let changed = group.windows != self.group.windows
            || group.name != self.group.name
            || group.icon.is_some() != self.group.icon.is_some()
            || self.goal != goal;
        self.cols = cols;
        self.first = self
            .first
            .min((group.windows.len().saturating_sub(1) / cols) * cols);
        if changed {
            // Animated window titles can change each second. Only reset the
            // dwell when the identity or location below the pointer changes.
            if goal != self.goal
                || !group.windows.iter().map(|w| (w.handle, w.pid)).eq(self
                    .group
                    .windows
                    .iter()
                    .map(|w| (w.handle, w.pid)))
            {
                self.clear_large();
            }
            self.goal = goal;
            self.place = goal;
            self.labels = captions(&group);
            self.group = group;
            self.refresh = true;
        }
    }
    fn draw(&mut self, ui: &mut Ui, offline_photos: bool) {
        let w = ui.width;
        let total = self.group.windows.len();
        let single = total == 1;
        let paged = total > self.cols;
        let y = PAD;
        let width = (w - 2. * PAD + GAP) / self.cols as f32 - GAP;
        let height = ui.height - 2. * PAD - if paged { PAGER } else { 0. };
        if paged {
            let bottom = ui.height - PAGER - 2.;
            for (id, x, g, tip) in [
                ("win:back", w / 2. - 39., "\u{e76b}", "Предыдущие окна"),
                ("win:more", w / 2. + 3., "\u{e76c}", "Следующие окна"),
            ] {
                ui.button(id, x, bottom, 36., 26., 9., tip);
                ui.icon(x, bottom, 36., 26., g, 12., WHITE);
            }
        }
        let visible = total.saturating_sub(self.first).min(self.cols);
        let edge = PAD + (self.cols - visible) as f32 * (width + GAP) * 0.5;
        let mut old = std::mem::take(&mut self.frames);
        for (i, window) in self
            .group
            .windows
            .iter()
            .skip(self.first)
            .take(self.cols)
            .enumerate()
        {
            let x = (edge + i as f32 * (width + GAP)).round();
            let id = command(window, "activate");
            let on_card = ui.hit(&id, x, y, width, height, "");
            let active = window.active && !window.minimized;
            let tint = if on_card {
                0xff363641
            } else if active {
                0xff2b2936
            } else {
                0xff202027
            };
            if !single {
                ui.rect(x, y, width, height, 13., tint);
                if active {
                    ui.rect(x + 10., y + 29., 12., 2., 1., ui.accent);
                }
            }
            let size = if single { 20. } else { 17. };
            if let Some(icon) = &self.group.icon {
                ui.app_icon(x + 8., y + 16. - size / 2., size, icon);
            } else {
                ui.icon(x + 8., y + 4., size, 24., "\u{e737}", 15., ui.accent)
            }
            let mut end = x + width - 4.;
            for (action, icon, shown) in [
                ("close", "\u{e8bb}", true),
                (
                    if window.maximized || window.minimized {
                        "restore"
                    } else {
                        "max"
                    },
                    if window.maximized || window.minimized {
                        "\u{e923}"
                    } else {
                        "\u{e922}"
                    },
                    window.can_maximize || window.minimized || window.maximized,
                ),
                ("min", "\u{e921}", window.can_minimize && !window.minimized),
            ] {
                if !shown {
                    continue;
                }
                end -= 26.;
                let button = command(window, action);
                let hover = ui.hit(&button, end, y + 3., 26., 27., "");
                let down = ui.pressed == button;
                if hover || down {
                    let bg = if action == "close" {
                        if down { 0xffae2038 } else { 0xffd9374c }
                    } else if down {
                        0x36ffffff
                    } else {
                        0x1dffffff
                    };
                    ui.rect(end, y + 3., 26., 27., 8., bg);
                }
                ui.icon(
                    end,
                    y + 3.,
                    26.,
                    27.,
                    icon,
                    10.7,
                    if hover || down { WHITE } else { 0xffdddde5 },
                );
            }
            let title_x = x + if single { 36. } else { 31. };
            ui.raw_text(
                title_x,
                y + 1.,
                (end - title_x - 3.).max(12.),
                31.,
                &self.labels[self.first + i],
                if single { 13.4 } else { 12. },
                WHITE,
                if single { 600 } else { 500 },
            );
            let inset = if single { 4. } else { 6. };
            let area = Rect::new(x + inset, y + 33., width - inset * 2., height - 33. - inset);
            ui.rect(area.x, area.y, area.w, area.h, 8., 0xff101015);
            // Letterboxing must remain empty when a portrait or ultrawide
            // thumbnail is available. Only paint the placeholder on failure.
            let fallback = old
                .iter()
                .find(|f| f.0 == window.handle && f.1 == window.pid)
                .is_none_or(|f| f.3.is_none());
            if offline_photos {
                // --preview has no HWND or user windows. Use the bundled
                // photo collection in the same bounds as the live thumbnail.
                let poster = crate::style::poster([0, 1, 3][i % 3]);
                ui.image(area.x, area.y, area.w, area.h, 8., poster);
            } else if fallback {
                let mid = area.y + area.h * 0.5;
                if let Some(icon) = &self.group.icon {
                    ui.app_icon(area.x + (area.w - 30.) / 2., mid - 26., 30., icon);
                } else {
                    ui.icon(area.x, mid - 26., area.w, 30., "\u{e737}", 24., GREY);
                }
                ui.center(
                    area.x,
                    mid + 9.,
                    area.w,
                    21.,
                    if window.minimized {
                        "Свёрнуто"
                    } else {
                        "Открыть окно"
                    },
                    12.,
                    GREY,
                    500,
                );
            }
            let thumb = old
                .iter_mut()
                .find(|f| f.0 == window.handle && f.1 == window.pid)
                .and_then(|f| f.3.take());
            self.frames.push((window.handle, window.pid, area, thumb));
        }
    }
    pub fn present(&mut self, dest: HWND, dpi: f32) {
        let at = self.place.rect();
        let px = |v: f32| (v * dpi).round() as i32;
        let alpha = (self.place.alpha * 255.).round() as u8;
        for (handle, pid, r, slot) in &mut self.frames {
            let area = RECT {
                left: px(at.x + r.x),
                top: px(at.y + r.y),
                right: px(at.x + r.x + r.w),
                bottom: px(at.y + r.y + r.h),
            };
            let had = slot.is_some();
            if slot.is_none() {
                *slot = WindowThumb::bind(dest, *handle, *pid)
            }
            if slot.as_mut().is_some_and(|t| !t.show(area, alpha)) {
                slot.take();
            }
            if had != slot.is_some() {
                self.refresh = true
            }
        }
    }
}

impl Bar {
    pub fn hide_peek(&mut self) {
        if let Some(mut popup) = self.peek.take() {
            popup.clear_large();
            self.redraw = true;
            if self.hover.starts_with("win:") {
                self.hover.clear();
            }
            self.clear_tip();
        }
    }
    pub fn tick_peek(&mut self, now: Instant) {
        if self.peek.is_none() && !self.hover.starts_with("a:t:") {
            self.peek_suppress.clear();
            return;
        }
        if !self.visible
            || !self.page.is_empty()
            || self.pause_until.is_some()
            || self.motion.moving(now)
            || self.first_frame.is_some()
            || self.toast.as_ref().is_some_and(|t| t.sticky)
            || self.press.as_ref().is_some_and(|p| p.target.index != SLOT)
        {
            self.hide_peek();
            return;
        }
        let (x, y) = self.pointer;
        let over = self.target(x, y);
        let anchor = over
            .as_ref()
            .filter(|t| t.index == APPS && t.id.starts_with("a:t:"));
        let under = anchor.map(|t| t.id.as_str()).unwrap_or_default();
        if self.peek_suppress != under {
            self.peek_suppress.clear();
        }
        let held = self.press.as_ref().is_some_and(|p| p.target.index == SLOT);
        let current = self.peek.as_ref().is_some_and(|p| p.id == under);
        if !current
            && !held
            && let Some(t) = anchor
            && t.id == self.hover
            && t.id != self.peek_suppress
            && now.saturating_duration_since(self.hover_at)
                >= if self.peek.is_some() { SWITCH } else { SHOW }
        {
            if let Some(group) = self.apps.peek(&t.id) {
                let first = self.peek.is_none();
                self.clear_tip();
                self.peek = Some(Popup::new(
                    t.id.clone(),
                    group,
                    self.screen.logical(),
                    t.bounds,
                    now,
                    first && self.cfg.motion,
                ));
                if !first && let Some(p) = &mut self.peek {
                    p.birth = now - Duration::from_millis(170);
                }
                self.redraw = true;
            } else {
                self.hide_peek();
                self.peek_suppress = t.id.clone();
            }
        }
        let Some(p) = &mut self.peek else { return };
        if p.id == under
            || p.place.rect().contains(x, y)
            || held
            || self.dock_focus.as_ref().is_some_and(|f| f.id == p.id)
        {
            p.last_over = now;
        } else if now.saturating_duration_since(p.last_over) >= TRANSFER {
            self.hide_peek();
            return;
        }
        if p.animate(now, self.cfg.motion) || p.place.alpha < 1. || p.refresh {
            self.redraw = true;
        }
        if now >= p.next_check && !held {
            let Some(g) = self.apps.peek(&p.id) else {
                self.hide_peek();
                return;
            };
            let Some(l) = self.layers[APPS].as_ref() else {
                self.hide_peek();
                return;
            };
            let Some(hit) = l.ui.hits.iter().find(|h| h.id == p.id) else {
                self.hide_peek();
                return;
            };
            let pos = self.shown[APPS];
            let sx = pos.w / l.ui.width;
            let anchor = Rect::new(
                pos.x + hit.rect.x * sx,
                pos.rect().y,
                hit.rect.w * sx,
                pos.h,
            );
            p.sync(g, self.screen.logical(), anchor);
            p.next_check = now + Duration::from_millis(190);
            if p.refresh {
                self.redraw = true;
            } else if !self.safe || self.review {
                p.present(self.hwnd, self.screen.dpi);
            }
        }
        if (!self.safe || self.review)
            && !held
            && !self.apps.window_fx.running()
            && let Some(t) = over
                .as_ref()
                .filter(|t| t.index == SLOT && t.id == self.hover)
        {
            p.preview_window(self.hwnd, &t.id, (x, y), now, self.cfg.motion);
        } else {
            p.clear_large();
        }
    }
    pub fn build_peek(&mut self) -> windows::core::Result<()> {
        if let Some(p) = &mut self.peek
            && (p.refresh || p.layer.is_none() || self.changed & (1 << SLOT) != 0)
        {
            let mut ui = Ui::new(p.goal.w, p.goal.h, self.cfg.color());
            ui.hover = self.hover.clone();
            if let Some((h, pid)) = self.dock_focus.as_ref().and_then(|f| f.window) {
                ui.hover = format!("win:activate:{h}:{pid}");
            }
            if let Some(press) = &self.press {
                ui.pressed = press.target.id.clone();
            }
            p.draw(&mut ui, self.hwnd.is_invalid() && self.safe && !self.review);
            if let Some(tint) = self.cfg.panel_colors.sections[crate::layout::APPS] {
                tint.page(&mut ui);
            }
            p.layer = Some(self.renderer.texture(ui, 0., &mut self.editor)?);
            p.refresh = false;
        }
        Ok(())
    }
    pub fn peek_event(&mut self, e: Event) {
        let Some(p) = &mut self.peek else { return };
        let delta = match (&e.kind, e.id.as_str()) {
            (Kind::Wheel(n), _) => -n.signum(),
            (Kind::Click, "win:back") => -1,
            (Kind::Click, "win:more") => 1,
            _ => 0,
        };
        if delta != 0 {
            p.scroll(delta);
            self.dirty(SLOT);
            return;
        }
        if !matches!(e.kind, Kind::Middle | Kind::Click | Kind::Right) {
            return;
        }
        let mut parts = e.id.split(':');
        let (Some("win"), Some(verb), Some(handle), Some(pid), None) = (
            parts.next(),
            parts.next(),
            parts.next().and_then(|s| s.parse::<isize>().ok()),
            parts.next().and_then(|s| s.parse::<u32>().ok()),
            parts.next(),
        ) else {
            return;
        };
        if !p.frames.iter().any(|f| f.0 == handle && f.1 == pid) {
            return;
        }
        if e.kind == Kind::Right {
            let commands = self.apps.window_menu(handle, pid);
            self.hide_peek();
            self.execute(commands);
            return;
        }
        let action = match (verb, e.kind) {
            ("activate", Kind::Middle) => PeekAction::Close,
            ("activate", _) => PeekAction::Activate,
            ("close", Kind::Click) => PeekAction::Close,
            ("restore", Kind::Click) => PeekAction::Restore,
            ("min", Kind::Click) => PeekAction::Minimize,
            ("max", Kind::Click) => PeekAction::Maximize,
            _ => return,
        };
        let id = p.id.clone();
        let result = self.apps.peek_action(&id, handle, pid, action);
        if action == PeekAction::Close && p.group.windows.len() > 1 && result.is_ok() {
            p.next_check = Instant::now() + Duration::from_millis(58);
            self.hover.clear();
            self.dirty(SLOT);
        } else {
            self.hide_peek();
        }
        if let Err(msg) = result {
            self.toast(msg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn preview_fixture(n: usize) -> PeekGroup {
        PeekGroup {
            name: "Записки".into(),
            icon: None,
            windows: (0..n)
                .map(|i| PeekWindow {
                    handle: 10 + i as isize,
                    pid: 7,
                    title: "Записки".into(),
                    minimized: i == 0,
                    maximized: false,
                    can_maximize: true,
                    can_minimize: true,
                    active: i == 1,
                })
                .collect(),
        }
    }
    #[test]
    fn large_preview_requires_a_steady_pointer_on_the_same_window() {
        let mut d = Dwell::default();
        let a = (11, 15);
        let b = (12, 15);
        let pos = (215., 183.);
        let start = Instant::now();
        assert!(!d.ready(a, pos, start, false));
        assert!(!d.ready(
            a,
            (213., 184.),
            start + PREVIEW_DELAY - Duration::from_millis(1),
            false
        ));
        let moved = start + PREVIEW_DELAY;
        assert!(!d.ready(a, (224., 183.), moved, false));
        assert!(d.ready(a, (225., 184.), moved + PREVIEW_DELAY, false));
        assert!(d.ready(a, pos, moved + PREVIEW_DELAY, true));
        assert!(!d.ready(b, pos, moved + PREVIEW_DELAY, true));
        d.failed = true;
        assert!(!d.ready(b, pos, moved + PREVIEW_DELAY * 2, false));
        assert!(!d.ready((12, 99), pos, moved + PREVIEW_DELAY * 2, false));
        assert!(d.ready((12, 99), pos, moved + PREVIEW_DELAY * 3, false));
    }
    #[test]
    fn one_window_has_one_header_without_count_and_keeps_actions() {
        let single = preview_fixture(1);
        let anchor = Rect::new(240., 495., 36., 44.);
        let mut popup = Popup::new(
            "a:t:9".into(),
            single.clone(),
            (960., 560.),
            anchor,
            Instant::now(),
            false,
        );
        let mut ui = Ui::new(popup.place.w, popup.place.h, WHITE);
        popup.draw(&mut ui, false);
        let labels: Vec<_> = ui
            .ops
            .iter()
            .filter_map(|op| match op {
                Draw::Text(_, text, _, _, _, _, false) => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(labels.iter().filter(|&&s| s == "Записки").count(), 1);
        assert!(!labels.contains(&"1 окно"));
        for action in ["activate", "restore", "close"] {
            assert!(
                ui.hits
                    .iter()
                    .any(|h| h.id == command(&single.windows[0], action))
            );
        }
        let one = popup.place;
        let area = popup.frames[0].2;
        popup.sync(preview_fixture(2), (960., 560.), anchor);
        let mut multi = Ui::new(popup.place.w, popup.place.h, WHITE);
        popup.draw(&mut multi, false);
        assert!(
            !multi
                .ops
                .iter()
                .any(|op| matches!(op,Draw::Text(_,s,..) if s=="2 окна" || s=="Записки"))
        );
        for expected in ["Окно 1", "Окно 2"] {
            assert_eq!(
                multi
                    .ops
                    .iter()
                    .filter(|op| matches!(op,Draw::Text(_,s,..) if s==expected))
                    .count(),
                1
            );
        }
        assert!(one.h == popup.place.h && one.bottom == popup.place.bottom);
        assert!(area.h >= popup.frames[0].2.h && area.w > popup.frames[0].2.w);
        popup.sync(single, (960., 560.), anchor);
        assert!(popup.place == one);
    }
    #[test]
    fn title_change_keeps_hover_but_replacing_the_window_clears_it() {
        let start = Instant::now();
        let anchor = Rect::new(220., 495., 36., 44.);
        let screen = (960., 560.);
        let mut group = preview_fixture(2);
        let mut p = Popup::new("a:t:9".into(), group.clone(), screen, anchor, start, false);
        let first = &group.windows[0];
        let key = (first.handle, first.pid);
        let at = (130., 404.);
        assert!(!p.dwell.ready(key, at, start, false));
        group.windows[0].title = "Новости — Записки".into();
        group.windows.reverse();
        p.sync(group.clone(), screen, anchor);
        assert!(p.dwell.ready(key, at, start + PREVIEW_DELAY, false));
        assert_eq!(p.labels, ["Новости", "Окно 2"]);
        group.windows[1].pid += 1;
        p.sync(group, screen, anchor);
        assert!(p.dwell.waiting.is_none());
    }
    #[test]
    fn only_overflowing_groups_have_navigation() {
        for n in 1..=8 {
            let mut popup = Popup::new(
                "a:t:9".into(),
                preview_fixture(n),
                (960., 560.),
                Rect::new(4., 478., 32., 44.),
                Instant::now(),
                false,
            );
            let mut ui = Ui::new(popup.place.w, popup.place.h, WHITE);
            popup.draw(&mut ui, false);
            assert_eq!(ui.hits.iter().any(|h| h.id == "win:more"), n > popup.cols);
            assert_eq!(ui.hits.iter().any(|h| h.id == "win:back"), n > popup.cols);
            assert!(!ui.ops.iter().any(|op|matches!(op,Draw::Text(_,s,..) if s.ends_with(" окна")||s.ends_with(" окон")||s.ends_with(" окно")&&s.starts_with(char::is_numeric))));
        }
    }
    #[test]
    fn task_preview_fits_edges_with_many_windows() {
        for sw in [352., 640., 800., 1100., 1900.] {
            for x in [0., sw * 0.5, sw - 32.] {
                for n in 1..36 {
                    let (p, c) = layout(sw, 400., Rect::new(x, 340., 32., 38.), n);
                    assert!(
                        p.x >= 7. && p.x + p.w <= sw - 7. && p.rect().y > 0. && p.bottom < 340.
                    );
                    assert!((1..=5).contains(&c) && c <= n);
                }
            }
        }
    }
    #[test]
    fn controls_are_distinct_and_paged_by_window_id() {
        let group = PeekGroup {
            name: "Test".into(),
            icon: None,
            windows: (0..7)
                .map(|i| PeekWindow {
                    handle: 10 + i,
                    pid: 7,
                    title: "Окно".into(),
                    minimized: false,
                    maximized: false,
                    can_maximize: true,
                    can_minimize: true,
                    active: false,
                })
                .collect(),
        };
        let mut p = Popup::new(
            "a:t:1".into(),
            group,
            (640., 530.),
            Rect::new(4., 478., 32., 44.),
            Instant::now(),
            false,
        );
        for page in [0, 1, 2, 3, 0] {
            let mut ui = Ui::new(p.place.w, p.place.h, WHITE);
            p.draw(&mut ui, false);
            assert_eq!(p.frames[0].0, 10 + page * 2);
            for h in &ui.hits {
                assert!(h.rect.x >= 0. && h.rect.x + h.rect.w <= ui.width);
                let top = ui
                    .hits
                    .iter()
                    .rev()
                    .find(|b| {
                        b.rect
                            .contains(h.rect.x + h.rect.w / 2., h.rect.y + h.rect.h / 2.)
                    })
                    .unwrap();
                assert_eq!(h.id, top.id);
            }
            p.scroll(1);
        }
    }
}
