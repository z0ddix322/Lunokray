//! Hit-test the displayed frame. The host HWND stays still during every transition.
use crate::{
    bar::{Bar, Press, Target},
    edit,
    graphics::Layer,
    keys,
    layout::*,
    shell,
    ui::*,
};
use std::time::{Duration, Instant};
use windows::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
/// The volume label and the centre of the dial are not a jump-to-value
/// control. Reject the entire gesture before taking capture, including Up.
pub(crate) fn dial_value(event: &Event) -> Option<i32> {
    let x = event.x - 83.5;
    let y = event.y - 73.;
    let r = x.hypot(y);
    if r < 18. || event.kind == Kind::Down && !(33. ..=64.).contains(&r) {
        return None;
    }
    let degrees = (y.atan2(x).to_degrees() + 225.) % 360.;
    // Empty sector between the two ends of the arc, with a small tolerance
    // for the rounded caps. Dragging through it should not jump 0 <-> 100.
    if degrees > 280. && degrees < 350. {
        return None;
    }
    Some(if degrees >= 350. {
        0
    } else {
        (degrees.min(270.) / 2.7).round() as i32
    })
}
fn icon_id(id: &str) -> bool {
    ["a:t:", "a:g:", "a:r:", "a:w:"]
        .iter()
        .any(|prefix| id.starts_with(prefix))
}
fn slider(id: &str) -> bool {
    matches!(
        id,
        "m:seek" | "m:volume" | "s:dial" | "s:light" | "quick:slider" | "dock:strength"
    ) || id.starts_with("size:track:")
        || id.starts_with("color:track:")
        || id.starts_with("wave:track:")
}
fn item(i: usize, l: &Layer, p: Place, expanded: bool, x: f32, y: f32) -> Option<Target> {
    if p.alpha < 0.7 || !p.rect().contains(x, y) {
        return None;
    }
    let (id, tip, bounds) = l.hit(p, x, y).unwrap_or_else(|| {
        let id = match (i, expanded) {
            (CONTROL, false) => "s:controls",
            (DATE, false) => "s:calendar",
            (MUSIC, false) => "m:pill",
            _ => "",
        };
        (id.to_string(), String::new(), p.rect())
    });
    let scale = p.w / (l.ui.width + 2. * l.pad);
    Some(Target {
        index: i,
        id,
        tip,
        bounds,
        inside: expanded,
        scale: scale.max(0.01),
    })
}
impl Bar {
    pub fn target(&self, x: f32, y: f32) -> Option<Target> {
        if !self.visible {
            return None;
        }
        if let Some(n) = &self.toast
            && n.banner.is_some()
            && let Some(t) = item(CONTROL, &n.layer, n.place, true, x, y)
        {
            return Some(t);
        }
        if let Some(p) = &self.peek
            && let Some(layer) = &p.layer
            && let Some(t) = item(crate::peek::SLOT, layer, p.place, true, x, y)
        {
            return Some(t);
        }
        if let Some((l, p)) = &self.menu
            && let Some(t) = item(
                if self.centered_apps() { APPS } else { N },
                l,
                if self.centered() {
                    self.center.last.unwrap_or(*p)
                } else {
                    *p
                },
                true,
                x,
                y,
            )
        {
            return Some(t);
        }
        for i in 0..N {
            if let Some(l) = &self.layers[i] {
                let mut place = self.shown[i];
                place.bottom += if self.cfg.arrangement.top[i] {
                    -self.visibility.presented
                } else {
                    self.visibility.presented
                };
                if let Some(t) = item(i, l, place, self.expanded() == Some(i), x, y) {
                    return Some(t);
                }
            }
        }
        None
    }
    fn hover_to(&mut self, candidate: Option<Target>) {
        let now = Instant::now();
        let local_x = candidate
            .as_ref()
            .filter(|t| t.index == APPS && !t.inside && t.id.starts_with("a:t:"))
            .map(|t| (self.pointer.0 - t.bounds.x) / t.scale);
        if self.apps.dock_pointer(local_x) {
            self.dirty(APPS);
            if self.cfg.motion {
                self.hover_fx = now + Duration::from_millis(155);
            }
        }
        let id = candidate
            .as_ref()
            .map(|t| t.id.as_str())
            .unwrap_or_default();
        if self.hover == id {
            return;
        }
        if let Some(popup) = &mut self.peek {
            popup.clear_large();
        }
        if !self.hover.is_empty() {
            for i in 0..N {
                if self.layers[i]
                    .as_ref()
                    .is_some_and(|l| l.ui.hits.iter().any(|h| h.id == self.hover))
                {
                    self.dirty(i);
                }
            }
            if self.peek.is_some() {
                self.dirty(crate::peek::SLOT);
            }
            if self.menu.is_some() {
                self.dirty(N);
            }
        }
        self.hover = id.to_owned();
        self.clear_tip();
        self.hover_at = now;
        if let Some(t) = candidate {
            self.tip = t.tip;
            self.dirty(t.index);
        }
        if self.cfg.motion {
            self.hover_fx = now + Duration::from_millis(155);
        }
    }
    pub fn leave(&mut self) {
        if self.press.is_none() {
            self.pointer = (-100., -100.);
            self.hover_to(None);
        }
    }
    fn field_select(&mut self, t: &Target, x: f32, y: f32, extend: bool) -> bool {
        if !t.inside {
            return false;
        }
        let Some(f) = self
            .active_layer()
            .and_then(|l| l.fields.get(&t.id))
            .cloned()
        else {
            return false;
        };
        let e = t.event(x, y, Kind::Down);
        let value = self.value(&t.id);
        let pos = f.hit(&value, e.x, e.y);
        let old = self.editor.focus == t.id;

        if !old {
            self.editor.reset();
            self.editor.focus(&t.id, &value);
        }
        if !old && matches!(t.id.as_str(), "color:hex" | "wave:hex") {
            self.editor.base = 0;
        } else {
            self.editor.select(pos, old && extend);
        }
        self.dirty_page();
        self.next_caret = Instant::now() + Duration::from_millis(520);
        true
    }
    pub fn mouse_down(&mut self, x: f32, y: f32, button: u32) {
        self.end_dock_focus(false);
        self.pointer = (x, y);
        if self.press.is_some() {
            return;
        }
        let Some(t) = self.target(x, y) else {
            self.close(true);
            return;
        };
        if t.inside
            && self.motion.moving(Instant::now())
            && self.motion.progress(Instant::now()) < 0.42
        {
            return;
        }
        if button == 0
            && matches!(t.id.as_str(), "s:dial" | "s:light")
            && self.control_level(&t.event(x, y, Kind::Down)).is_none()
        {
            return;
        }
        if t.index == crate::peek::SLOT
            && let Some(popup) = &mut self.peek
        {
            popup.clear_large();
        }
        if t.index != crate::peek::SLOT {
            self.hide_peek();
            if t.id.starts_with("a:t:") {
                self.peek_suppress = t.id.clone();
            }
        }
        let mut fg = unsafe { GetForegroundWindow() };
        if fg == self.hwnd || fg.is_invalid() {
            fg = self.external;
        }
        if !fg.is_invalid() && shell::pid(fg) != std::process::id() {
            self.remember_window(fg);
            self.apps.remember_foreground(fg.0 as isize);
        }
        if !self.hwnd.is_invalid() {
            unsafe {
                SetCapture(self.hwnd);
            }
        }
        self.clear_tip();
        self.hover_to(Some(t.clone()));
        self.dirty(t.index);
        self.press = Some(Press {
            target: t.clone(),
            start: (x, y),
            is_drag: false,
            drag_since: None,
            origin: self.shown,
            order: self.cfg.order.clone(),
            top: self.cfg.arrangement.top,
            groups: self.cfg.arrangement.groups,
            join: None,
            button,
            icon_drag: false,
        });
        if button == 0 {
            if self.field_select(&t, x, y, keys::held(16)) {
                return;
            }
            if slider(&t.id) {
                self.event(t.index, t.event(x, y, Kind::Down));
            }
        }
    }
    fn reorder(&mut self, i: usize, center: f32) {
        let (x, y) = self.pointer;
        let h = self.screen.logical().1;
        let top = self.cfg.arrangement.top[i];
        let upper = if top { y < h * 0.68 } else { y <= h * 0.32 };
        let Some(press) = self.press.as_ref() else {
            return;
        };
        let row = self.motion.to;
        let now = Instant::now();
        let same_rail =
            |k: usize| i != k && row[k].alpha > 0.5 && self.cfg.arrangement.top[k] == upper;
        let pulled = (y - press.start.1).abs() > (press.origin[i].h * 0.60).clamp(16., 50.);
        let ordered = self.cfg.sequence();
        let mut changed = top != upper;
        let mut groups = self.cfg.arrangement.groups;
        let linked_here = ordered.iter().any(|&k| same_rail(k) && groups.linked(i, k));
        let outside = linked_here
            && !ordered.iter().any(|&k| {
                (i == k || (same_rail(k) && groups.linked(i, k)))
                    && x >= row[k].x - 7.
                    && x <= row[k].x + row[k].w + 7.
            });
        if changed || pulled || outside {
            groups.detach(i);
        }
        let in_target = |k: usize| {
            if !same_rail(k) || groups.linked(i, k) {
                return false;
            }
            let mut r = row[k].rect();
            let margin = (r.w * 0.13).min(12.);
            r.x += margin;
            r.w -= 2. * margin;
            r.y -= 5.;
            r.h += 10.;
            r.contains(x, y)
        };
        // Do not move the prospective neighbour out from under the pointer.
        // Quick crossings still reorder. A steady 380 ms dwell joins on Up.
        let candidate = ordered.into_iter().find(|&k| in_target(k));
        let keep = press.join.filter(|j| Some(j.target) == candidate);
        self.press.as_mut().unwrap().join =
            keep.or_else(|| candidate.map(|target| crate::clusters::Join { target, since: now }));
        changed |= groups != self.cfg.arrangement.groups;
        self.cfg.arrangement.top[i] = upper;
        self.cfg.arrangement.groups = groups;
        if candidate.is_none() {
            let src = ordered.iter().position(|&k| k == i).unwrap_or_default();
            let mut dst = src;
            for (j, &k) in ordered.iter().enumerate() {
                if k == i || row[k].alpha < 0.5 || self.cfg.arrangement.top[k] != upper {
                    continue;
                }
                let mid = row[k].x + row[k].w * 0.5;
                if j < src && center < mid {
                    dst = dst.min(j)
                }
                if j > src && center > mid {
                    dst = dst.max(j)
                }
            }
            if src != dst {
                self.cfg.position_by(i, ordered[dst], dst > src);
                changed = true;
            }
        }
        if changed {
            self.reposition(158, false);
        }
        self.redraw = true;
    }
    pub fn mouse_move(&mut self, x: f32, y: f32) {
        self.pointer = (x, y);
        if let Some(p) = &mut self.press {
            if p.button != 0 {
                return;
            }
            let t = p.target.clone();
            let delta = x - p.start.0;
            let d = delta.abs().max((y - p.start.1).abs());
            if t.id.starts_with("tray:item:") {
                if !p.icon_drag && d > 5. {
                    p.icon_drag = true;
                    self.tray.begin_drag(&t.id, t.bounds);
                    self.hover.clear();
                    self.tip.clear();
                }
                if p.icon_drag {
                    self.tray.follow_drag(x, y);
                    self.dirty(CONTROL);
                }
                return;
            }
            // A desktop icon is a separate drag target from its parent
            // capsule. Its original press is consumed even if the app vanishes.
            if t.index == APPS && icon_id(&t.id) {
                if !p.icon_drag && d > 5. {
                    p.icon_drag = true;
                    self.apps
                        .begin_icons(&t.id, t.bounds, p.start, self.cfg.motion);
                    self.hover.clear();
                    self.tip.clear();
                }
                if p.icon_drag {
                    self.apps.follow_icons(x, y, !self.safe && keys::held(17));
                    if self.apps.pin_dragging() {
                        self.apps.pin_cursor = self.pin_slot_at(x, y);
                    }
                    self.hover_fx = Instant::now() + Duration::from_millis(135);
                    self.dirty(APPS);
                }
                return;
            }
            if !p.is_drag && !t.inside && t.index < N && self.page.is_empty() && d > 9. {
                p.is_drag = true;
                p.drag_since = self.cfg.spring_enabled().then(Instant::now);
            }
            if p.is_drag {
                let center = p.origin[t.index].x + p.origin[t.index].w * 0.5 + delta;
                self.reorder(t.index, center);
                return;
            }
            if slider(&t.id) {
                self.event(t.index, t.event(x, y, Kind::Drag));
            } else if self.editor.focus == t.id && !t.id.is_empty() {
                self.field_select(&t, x, y, true);
            }
        } else {
            self.hover_to(self.target(x, y));
        }
    }
    pub fn cancel_press(&mut self) {
        if let Some(p) = self.press.take() {
            if p.target.id.starts_with("size:track:") {
                self.cancel_size_drag();
            }
            if p.target.id.starts_with("color:track:") {
                self.cancel_color_drag();
            }
            if p.target.id.starts_with("wave:track:") || p.target.id == "dock:strength" {
                self.cancel_wave_drag();
            }
            if p.target.id == "m:seek" {
                self.sound.cancel_seek();
            }
            if p.icon_drag {
                let _ = self.tray.finish_drag(false);
                self.apps.finish_icons(false);
                self.hover.clear();
                self.clear_tip();
                self.hover_fx = Instant::now() + Duration::from_millis(135);
            }
            if p.is_drag {
                self.cfg.order = p.order;
                self.cfg.arrangement.top = p.top;
                self.cfg.arrangement.groups = p.groups;
                self.reposition(155, true);
            }
            self.dirty(p.target.index);
        }
        unsafe {
            if !self.hwnd.is_invalid() && GetCapture() == self.hwnd {
                let _ = ReleaseCapture();
            }
        }
    }
    pub fn mouse_up(&mut self, x: f32, y: f32, button: u32) {
        if self.press.as_ref().is_none_or(|p| p.button != button) {
            return;
        }
        if button == 0
            && self.press.as_ref().is_some_and(|p| {
                p.is_drag
                    || p.target.index == APPS && icon_id(&p.target.id)
                    || p.target.id.starts_with("tray:item:")
            })
        {
            // Account for a coalesced final move in the button-up message.
            self.mouse_move(x, y);
        }
        let Some(p) = self.press.take() else { return };
        let captured = self.hwnd.is_invalid() || unsafe { GetCapture() } == self.hwnd;
        unsafe {
            if !self.hwnd.is_invalid() && GetCapture() == self.hwnd {
                let _ = ReleaseCapture();
            }
        }
        let t = p.target;
        self.dirty(t.index);
        if p.icon_drag {
            let commit = captured && (self.safe || !keys::held(27));
            if t.id.starts_with("tray:item:") {
                if let Err(message) = self.tray.finish_drag(commit) {
                    self.toast(message);
                }
                self.hover.clear();
                self.clear_tip();
                return;
            }
            if commit
                && let Some(slot) = self.apps.pin_cursor
                && let Some(message) = self.apps.pin_drop(slot)
            {
                self.hover.clear();
                self.clear_tip();
                self.close(true);
                self.toast(&message);
                self.dirty(APPS);
                return;
            }
            if commit && t.id.starts_with("a:t:") {
                self.apps.follow_icons(x, y, !self.safe && keys::held(17));
            }
            if !self.apps.finish_icons(commit) {
                self.toast("Не удалось сохранить порядок значков");
            }
            self.reposition(155, false);
            self.hover.clear();
            self.clear_tip();
            self.hover_fx = Instant::now() + Duration::from_millis(135);
            return;
        }
        if p.is_drag {
            if !captured || (!self.safe && keys::held(27)) {
                self.cfg.order = p.order;
                self.cfg.arrangement.top = p.top;
                self.cfg.arrangement.groups = p.groups;
            } else if let Some(join) = p.join {
                let k = join.target;
                let pl = self.motion.to[k];
                let mid = pl.x + pl.w * 0.5;
                let after = if (x - mid).abs() < 2. {
                    p.origin[t.index].x < p.origin[k].x
                } else {
                    x > mid
                };
                if join.progress(Instant::now()) >= 1. {
                    self.cfg.join_by(t.index, k, after);
                } else {
                    self.cfg.position_by(t.index, k, after);
                }
            }
            self.hover.clear();
            self.clear_tip();
            self.settings_changed();
            self.reposition(165, true);
            return;
        }
        if button == 0 && slider(&t.id) {
            if t.id.starts_with("size:track:") && !captured {
                self.cancel_size_drag();
                return;
            }
            if !captured && (t.id.starts_with("wave:track:") || t.id == "dock:strength") {
                self.cancel_wave_drag();
                return;
            }
            if t.id.starts_with("color:track:") && !captured {
                self.cancel_color_drag();
                return;
            }
            self.event(t.index, t.event(x, y, Kind::Up));
            return;
        }
        if t.index == crate::peek::SLOT && self.target(x, y).is_none_or(|s| s.id != t.id) {
            return;
        }
        let bare_context = button == 1 && !t.inside && t.index < N;
        if !t.bounds.contains(x, y) || t.id.is_empty() && !bare_context {
            return;
        }
        if t.inside
            && self
                .active_layer()
                .is_some_and(|l| l.fields.contains_key(&t.id))
        {
            return;
        }
        // Keep a context menu pinned to its opener while editing its own controls.
        if self.page != "appmenu" || t.index != N {
            self.menu_anchor = (x, y);
        }
        let kind = match button {
            1 => Kind::Right,
            2 => Kind::Middle,
            _ => Kind::Click,
        };
        if kind == Kind::Click
            && t.id.starts_with("a:t:")
            && self.cfg.taskbar.group_click
            && self.page.is_empty()
            && !self.safe
            && !keys::held(16)
            && !keys::held(17)
            && self.apps.multiple_windows(&t.id)
            && let Some(group) = self.apps.peek(&t.id)
            && group.windows.len() > 1
        {
            self.hover.clone_from(&t.id);
            self.peek = Some(crate::peek::Popup::new(
                t.id.clone(),
                group,
                self.screen.logical(),
                t.bounds,
                Instant::now(),
                self.cfg.motion,
            ));
            self.dirty(crate::peek::SLOT);
            return;
        }
        if kind == Kind::Click && t.id.starts_with("a:t:") && self.cfg.motion && !self.safe {
            self.apps.window_fx.anchor(
                self.hwnd,
                self.screen,
                t.bounds,
                self.cfg.calm,
                self.cfg.sizes,
            );
        }
        if t.id == "p:check" && self.editor.focus == "p:edit" && kind == Kind::Click {
            // Use the same undoable edit for the toolbar and Ctrl+L.
            self.key_down(0x4c, true, false);
        } else {
            let mut action = t.event(x, y, kind);
            if bare_context
                && t.tip.is_empty()
                && matches!(action.id.as_str(), "s:controls" | "s:calendar")
            {
                action.id.clear();
            }
            self.event(t.index, action);
        }
    }
    pub fn wheel(&mut self, x: f32, y: f32, steps: i32) {
        if self.press.as_ref().is_some_and(|p| p.icon_drag) {
            if self
                .press
                .as_ref()
                .is_some_and(|p| p.target.id.starts_with("tray:item:"))
            {
                self.tray.scroll(-steps.signum());
                self.tray.follow_drag(x, y);
                self.dirty(CONTROL);
                return;
            }
            self.apps.wheel_icons(x, y, steps);
            if self.apps.pin_dragging() {
                self.apps.pin_cursor = self.pin_slot_at(x, y);
            }
            self.dirty(APPS);
            return;
        }
        let Some(t) = self.target(x, y) else { return };
        if steps == 0 {
            return;
        }
        if t.inside && t.id == "p:edit" && self.page == "notes" {
            self.editor.scroll_note(steps);
            self.dirty_page();
            return;
        }
        let mut e = t.event(x, y, Kind::Wheel(steps));
        if t.inside {
            if self.is_apps() {
                e.id = "a:".into();
            }
            if self.is_planner() && !e.id.starts_with("p:") {
                e.id = "p:".into();
            }
            if self.page == "pip" {
                self.pip.next(-steps.signum());
                self.dirty(MUSIC);
                return;
            }
            if self.page == "music" && e.id != "m:seek" {
                e.id = "m:volume".into();
            }
        }
        self.event(t.index, e);
    }
    fn changed_text(&mut self, value: String) {
        if let Some(i) = self
            .expanded()
            .or_else(|| self.floating_page().then_some(N))
        {
            let e = Event {
                id: self.editor.focus.clone(),
                kind: Kind::Change(value),
                x: self.editor.head as f32,
                y: 0.,
            };
            self.event(i, e);
            self.dirty(i);
            // Handle multiple characters in a single message batch in order.
            let _ = self.render_layers(Instant::now());
            self.next_caret = Instant::now() + Duration::from_millis(535);
        }
    }
    pub fn character(&mut self, unit: u16) {
        if self.dock_focus.is_some() {
            if let Some(c) = char::from_u32(unit as u32).filter(|c| c.is_alphabetic()) {
                self.dock_letter(c);
            }
            return;
        }
        if self.apps.drag_active() {
            return;
        }
        if unit < 32 || unit == 127 || self.editor.focus.is_empty() {
            return;
        }
        if (0xd800..=0xdbff).contains(&unit) {
            self.editor.surrogate = unit;
            return;
        }
        let hi = std::mem::take(&mut self.editor.surrogate);
        let ch = if hi != 0 && (0xdc00..=0xdfff).contains(&unit) {
            String::from_utf16_lossy(&[hi, unit])
        } else {
            String::from_utf16_lossy(&[unit])
        };
        let key = &self.editor.focus;
        let Some(multi) = self
            .active_layer()
            .and_then(|l| l.fields.get(key))
            .map(|f| f.multi)
        else {
            return;
        };
        let s = self.value(key);
        let v = self.editor.insert(&s, &ch, multi);
        self.changed_text(v);
    }
    pub fn key_down(&mut self, k: u32, ctrl: bool, shift: bool) -> bool {
        if k == 27 && self.press.is_some() {
            self.cancel_press();
            return true;
        }
        if self.apps.drag_active() {
            return true;
        }
        if self.dock_key(k, ctrl, shift, false) || self.tray_key(k, ctrl, shift, false) {
            return true;
        }
        if k == 27 && self.peek.is_some() {
            self.hide_peek();
            self.peek_suppress = self.hover.clone();
            return true;
        }
        if self.page.is_empty() {
            return false;
        }
        if self.page == "clips" && self.clips_key(k, ctrl, shift) {
            return true;
        }
        if self.page == "wave" && !ctrl && self.wave_key(k, shift) {
            return true;
        }
        if self.page == "colors" && !ctrl && self.color_key(k, shift) {
            return true;
        }
        if self.page == "sizes" && !ctrl && self.sizing_key(k, shift) {
            return true;
        }
        if self.page == "gallery" && !ctrl && matches!(k, 37 | 39 | 13) {
            return self.gallery_event(&Event {
                id: match k {
                    37 => "gallery:prev",
                    39 => "gallery:next",
                    _ => "gallery:open",
                }
                .into(),
                kind: Kind::Click,
                x: 0.,
                y: 0.,
            });
        }
        if self.page == "themes" && self.themes.catalogue_key(k, &self.cfg) {
            self.dirty(CONTROL);
            return true;
        }
        if self.page == "themes" && !ctrl && matches!(k, 37 | 39 | 13) {
            self.event(
                CONTROL,
                Event {
                    id: match k {
                        37 => "theme:design:prev",
                        39 => "theme:design:next",
                        _ => "theme:apply",
                    }
                    .into(),
                    kind: Kind::Click,
                    x: 0.,
                    y: 0.,
                },
            );
            return true;
        }
        if self.page == "spaces" && matches!(k, 13 | 27) && crate::workspaces::key(self, k) {
            return true;
        }
        if k == 27 && !self.is_apps() {
            self.close(true);
            return true;
        }
        let id = self.editor.focus.clone();
        if !id.is_empty()
            && let Some(f) = self.active_layer().and_then(|l| l.fields.get(&id)).cloned()
        {
            let s = self.value(&id);
            if !(self.is_apps() && s.is_empty() && matches!(k, 37..=40)) {
                let (consumed, change) = self.editor.key(k, ctrl, shift, &s, &f, self.hwnd);
                if let Some(value) = change {
                    self.changed_text(value);
                }
                if consumed {
                    self.dirty_page();
                    return true;
                }
            }
        }
        if !ctrl
            && matches!(k, 33 | 34 | 37 | 39)
            && self.editor.focus.is_empty()
            && (self.page == "music" && (self.sound.showing_local() || self.pip.quick().is_some())
                || self.page == "pip" && self.pip.can_step())
        {
            let forward = matches!(k, 34 | 39);
            let name = if self.page == "pip" {
                if forward { "v:later" } else { "v:earlier" }
            } else if forward {
                "m:next"
            } else {
                "m:prev"
            };
            self.event(
                MUSIC,
                Event {
                    id: name.into(),
                    kind: Kind::Click,
                    x: 0.,
                    y: 0.,
                },
            );
            return true;
        }
        let mut kind = Kind::Key(k, ctrl, shift);
        let name = if self.is_apps() {
            "a:"
        } else if self.is_planner() {
            if self.page == "calc" && ctrl && k == 86 && !self.safe {
                if let Some(v) = edit::paste(self.hwnd) {
                    kind = Kind::Change(v);
                }
                "p:expr"
            } else if id.starts_with("p:") {
                &id
            } else {
                "p:"
            }
        } else if self.page == "music" && matches!(k, 32 | 37..=40) {
            if k == 32 {
                kind = Kind::Click;
                "m:toggle"
            } else if matches!(k, 37 | 39) {
                "m:seek"
            } else {
                "m:volume"
            }
        } else {
            return false;
        };
        self.event(
            self.expanded().unwrap_or(4),
            Event {
                id: name.to_string(),
                kind,
                x: self.editor.head as f32,
                y: 0.,
            },
        );
        ctrl || matches!(k, 8 | 9 | 13 | 27 | 33..=40 | 46)
    }
}

#[cfg(test)]
mod dial_tests {
    use super::*;
    #[test]
    fn only_the_arc_can_start_a_volume_change() {
        let value = |x, y, kind| {
            dial_value(&Event {
                id: "s:dial".into(),
                kind,
                x,
                y,
            })
        };
        for (x, y) in [
            (84., 73.),
            (83., 73.),
            (84., 148.),
            (15., 165.),
            (83.5, 124.),
            (0., 0.),
        ] {
            assert_eq!(value(x, y, Kind::Down), None);
        }
        for (x, y, v) in [(48., 108., 0), (83.5, 23., 50), (119., 108., 100)] {
            assert_eq!(value(x, y, Kind::Down), Some(v));
        }
        assert_eq!(value(84., 73., Kind::Up), None);
        assert_eq!(value(83.5, -100., Kind::Drag), Some(50));
    }
}
