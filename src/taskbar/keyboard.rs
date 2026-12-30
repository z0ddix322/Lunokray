use super::*;
use crate::{
    keys::{self, Nav, SlotAction, Taskbar},
    peek,
};
use std::time::Instant;
use windows::Win32::UI::{
    Input::KeyboardAndMouse::SetFocus,
    WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow},
};

pub struct Focus {
    pub id: String,
    slot: usize,
    pub window: Option<(isize, u32)>,
}
fn rolled(at: usize, delta: i32, len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    (at as i64 + delta as i64).rem_euclid(len as i64) as usize
}
impl Bar {
    fn button_hits(&self, slot: usize, apps_only: bool) -> Vec<&Hit> {
        self.layers[slot]
            .as_ref()
            .filter(|_| self.expanded() != Some(slot))
            .into_iter()
            .flat_map(|l| &l.ui.hits)
            .filter(|h| !h.id.is_empty() && (!apps_only || h.id.starts_with("a:t:")))
            .collect()
    }
    fn button_box(&self, slot: usize, id: &str) -> Option<Rect> {
        let l = self.layers[slot].as_ref()?;
        let hit = &l.ui.hits.iter().find(|h| h.id == id)?.rect;
        let p = self.shown[slot];
        let sx = p.w / (l.ui.width + 2. * l.pad);
        let sy = p.h / (l.ui.height + 2. * l.pad);
        Some(Rect::new(
            p.x + (hit.x + l.pad) * sx,
            p.rect().y + (hit.y + l.pad) * sy,
            hit.w * sx,
            hit.h * sy,
        ))
    }
    pub(crate) fn end_dock_focus(&mut self, restore: bool) {
        if let Some(state) = self.dock_focus.take() {
            if let Some(keys) = &self.keys {
                keys.taskbar_focus(false);
            }
            self.dirty(state.slot);
            if restore {
                self.hide_peek();
                self.return_keyboard();
            }
        }
    }
    fn focus_button(&mut self, slot: usize, id: String) {
        if !self.page.is_empty() {
            self.close(false);
        }
        if self.dock_focus.is_none() {
            if !self.safe {
                let fg = unsafe { GetForegroundWindow() };
                self.remember_window(fg);
                unsafe {
                    let _ = SetForegroundWindow(self.hwnd);
                    let _ = SetFocus(Some(self.hwnd));
                }
                if unsafe { GetForegroundWindow() } != self.hwnd {
                    return;
                }
            }
            if let Some(keys) = &self.keys {
                keys.taskbar_focus(true);
            }
        }
        let now = Instant::now();
        self.visible = true;
        self.visibility
            .open(now, self.cfg.motion && self.cfg.auto_hide);
        self.clear_tip();
        self.hide_peek();
        self.hover.clear();
        self.hover_at = now;
        if let Some(old) = self.dock_focus.replace(Focus {
            slot,
            id: id.clone(),
            window: None,
        }) {
            self.dirty(old.slot);
        }
        self.dirty(slot);
        if slot == APPS && id.starts_with("a:t:") {
            self.keyboard_preview(&id, false);
        }
    }
    fn focus_step(&mut self, slot: usize, delta: i32, apps_only: bool) {
        let hits = self.button_hits(slot, apps_only);
        let n = hits.len();
        if n == 0 {
            if apps_only {
                self.focus_step(APPS, delta, false)
            }
            return;
        }
        let current = self
            .dock_focus
            .as_ref()
            .and_then(|f| hits.iter().position(|h| h.id == f.id));
        let next = current.map_or(if delta > 0 { 0 } else { n - 1 }, |i| rolled(i, delta, n));
        self.focus_button(slot, hits[next].id.clone());
    }
    // Arrow keys traverse a continuous strip, even when its controls live
    // on distinct layers. Win+T keeps its application-only order.
    fn focus_run(&mut self, slot: usize, id: &str, step: i32, edge: Option<bool>) {
        let cfg = &self.cfg;
        let rail: Vec<_> = cfg
            .rail(cfg.arrangement.top[slot], self.devices.state.portable)
            .filter(|&i| self.shown[i].alpha > 0.5)
            .collect();
        let Some(at) = rail.iter().position(|&i| i == slot) else {
            self.end_dock_focus(true);
            return;
        };
        let (mut first, mut last) = (at, at);
        while first > 0 && cfg.arrangement.groups.linked(slot, rail[first - 1]) {
            first -= 1
        }
        while last + 1 < rail.len() && cfg.arrangement.groups.linked(slot, rail[last + 1]) {
            last += 1
        }
        let buttons: Vec<_> = rail[first..=last]
            .iter()
            .flat_map(|&k| {
                self.button_hits(k, false)
                    .into_iter()
                    .map(move |hit| (k, hit.id.as_str()))
            })
            .collect();
        if buttons.is_empty() {
            return;
        }
        let cur = buttons
            .iter()
            .position(|&(k, key)| k == slot && id == key)
            .unwrap_or_default();
        let index = match edge {
            Some(true) => buttons.len() - 1,
            Some(false) => 0,
            None => rolled(cur, step, buttons.len()),
        };
        let (slot, id) = buttons[index];
        self.focus_button(slot, id.to_string());
    }
    fn shift_button(&mut self, slot: usize, step: i32) {
        let top = self.cfg.arrangement.top[slot];
        let rail: Vec<_> = self.cfg.rail(top, self.devices.state.portable).collect();
        let Some(at) = rail.iter().position(|&i| i == slot) else {
            return;
        };
        let Some(&next) = rail.get(at.wrapping_add_signed(step as isize)) else {
            return;
        };
        self.cfg.position_by(slot, next, step > 0);
        self.settings_changed();
    }
    pub(crate) fn dock_letter(&mut self, letter: char) {
        let Some(focus) = &self.dock_focus else {
            return;
        };
        let slot = focus.slot;
        let hits = self.button_hits(slot, false);
        let start = hits
            .iter()
            .position(|h| h.id == focus.id)
            .unwrap_or_default();
        let lower = letter.to_lowercase().to_string();
        let next = (1..=hits.len())
            .map(|n| hits[(start + n) % hits.len()])
            .find(|h| h.tip.to_lowercase().starts_with(&lower));
        if let Some(hit) = next {
            self.focus_button(slot, hit.id.clone());
        }
    }
    fn keyboard_preview(&mut self, id: &str, select: bool) {
        let Some(anchor) = self.button_box(APPS, id) else {
            return;
        };
        let Some(group) = self.apps.peek(id) else {
            return;
        };
        if select && let Some(focus) = &mut self.dock_focus {
            focus.window = group
                .windows
                .iter()
                .find(|w| w.active)
                .or_else(|| group.windows.first())
                .map(|w| (w.handle, w.pid));
        }
        self.peek = Some(peek::Popup::new(
            id.to_owned(),
            group,
            self.screen.logical(),
            anchor,
            Instant::now(),
            self.cfg.motion,
        ));
        self.dirty(peek::SLOT);
    }
    fn preview_nav(&mut self, key: Nav) -> bool {
        let Some((handle, pid)) = self.dock_focus.as_ref().and_then(|f| f.window) else {
            return false;
        };
        let Some(popup) = &mut self.peek else {
            if let Some(f) = &mut self.dock_focus {
                f.window = None;
            }
            return false;
        };
        let list = &popup.group.windows;
        let Some(i) = list.iter().position(|w| w.handle == handle && w.pid == pid) else {
            if let Some(f) = &mut self.dock_focus {
                f.window = None
            }
            return true;
        };
        let next = match key {
            Nav::Step(delta) => rolled(i, delta, list.len()),
            Nav::Edge(last) => {
                if last {
                    list.len() - 1
                } else {
                    0
                }
            }
            Nav::Cancel | Nav::Preview => {
                if let Some(f) = &mut self.dock_focus {
                    f.window = None;
                }
                self.dirty(peek::SLOT);
                return true;
            }
            Nav::Select(action @ (SlotAction::Open | SlotAction::Menu)) => {
                let kind = if action == SlotAction::Menu {
                    Kind::Right
                } else {
                    Kind::Click
                };
                self.end_dock_focus(false);
                self.peek_event(Event {
                    id: format!("win:activate:{handle}:{pid}"),
                    kind,
                    x: 0.,
                    y: 0.,
                });
                return true;
            }
            _ => return false,
        };
        let key = (list[next].handle, list[next].pid);
        popup.show_index(next);
        if let Some(focus) = &mut self.dock_focus {
            focus.window = Some(key);
        }
        self.dirty(peek::SLOT);
        true
    }
    fn run_button(&mut self, slot: usize, id: String, action: SlotAction) {
        let bounds = self.button_box(slot, &id);
        if let Some(r) = bounds {
            self.menu_anchor = (r.x + r.w * 0.5, r.y);
        }
        self.end_dock_focus(false);
        self.hide_peek();
        if id.starts_with("a:t:") {
            if self.cfg.motion
                && !self.safe
                && let Some(bounds) = bounds
            {
                self.apps.window_fx.anchor(
                    self.hwnd,
                    self.screen,
                    bounds,
                    self.cfg.calm,
                    self.cfg.sizes,
                );
            }
            let commands = self.apps.dock_command(&id, action);
            self.execute(commands);
        } else {
            let kind = if action == SlotAction::Menu {
                Kind::Right
            } else {
                Kind::Click
            };
            self.event(
                slot,
                Event {
                    id,
                    kind,
                    x: 0.,
                    y: 0.,
                },
            );
        }
    }
    pub(crate) fn dock_hotkey(&mut self, command: Taskbar) {
        if self.press.is_some() {
            return;
        }
        if !self.page.is_empty() {
            self.close(false);
            if self.layers[APPS]
                .as_ref()
                .is_none_or(|l| l.ui.hits.iter().all(|h| !h.id.starts_with("a:t:")))
            {
                self.dirty(APPS);
                let _ = self.render_layers(Instant::now());
            }
        }
        match command {
            Taskbar::Cycle(step) => self.focus_step(APPS, step, true),
            Taskbar::Tray => {
                self.switch("tray");
                self.tray.focus_first();
                self.dirty(CONTROL);
            }
            Taskbar::Slot(i, action) => {
                if let Some(hit) = self.button_hits(APPS, true).get(i) {
                    self.run_button(APPS, hit.id.clone(), action);
                } else {
                    self.end_dock_focus(true);
                }
            }
        }
    }
    pub(crate) fn dock_key(&mut self, k: u32, ctrl: bool, shift: bool, alt: bool) -> bool {
        let Some(f) = &self.dock_focus else {
            return false;
        };
        let slot = f.slot;
        let id = f.id.clone();
        let win = !self.safe && (keys::held(91) || keys::held(92));
        let Some(key) = keys::navigation(k, ctrl, shift, alt, win) else {
            return false;
        };
        if self.preview_nav(key) {
            return true;
        }
        match key {
            Nav::Step(step) => self.focus_run(slot, &id, step, None),
            Nav::Edge(last) => self.focus_run(slot, &id, 0, Some(last)),
            Nav::Area(step) => {
                let seq = self.cfg.sequence();
                let start = seq.iter().position(|&s| s == slot).unwrap_or_default();
                for i in 1..=seq.len() {
                    let new = seq[rolled(start, step * i as i32, seq.len())];
                    if self.shown[new].alpha > 0.5 && !self.button_hits(new, false).is_empty() {
                        self.focus_step(new, step, false);
                        break;
                    }
                }
            }
            Nav::Move(step) if slot == APPS && id.starts_with("a:t:") => {
                if self.apps.shift_dock_key(&id, step) {
                    self.hide_peek();
                    self.dirty(APPS);
                } else {
                    self.toast("Не удалось сохранить порядок значков");
                }
            }
            Nav::Move(step) => self.shift_button(slot, step),
            Nav::Preview if id.starts_with("a:t:") => self.keyboard_preview(&id, true),
            Nav::Preview => self.run_button(slot, id, SlotAction::Open),
            Nav::Cancel => self.end_dock_focus(true),
            Nav::Settings => self.switch("taskbar"),
            Nav::Select(action) => self.run_button(slot, id, action),
        }
        true
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn navigation_wraps() {
        assert_eq!(super::rolled(0, -1, 8), 7);
        assert_eq!(super::rolled(5, 1, 6), 0);
        assert_eq!(super::rolled(0, -1, 0), 0);
    }
}
