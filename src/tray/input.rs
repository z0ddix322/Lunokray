use super::{PER_PAGE, item_key};
use crate::{
    bar::Bar,
    keys::{self, Nav, SlotAction},
    layout::CONTROL,
    ui::{Event, Kind},
};
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;

pub(super) struct Tap {
    key: u64,
    until: Instant,
}

impl Tap {
    fn matches(&self, key: u64, now: Instant) -> bool {
        key == self.key && now <= self.until
    }
}

impl Bar {
    pub fn tray_tick(&mut self, now: Instant) {
        if self.safe || self.page != "tray" {
            return;
        }
        if self.press.is_none() && self.tray.tap.as_ref().is_some_and(|tap| now >= tap.until) {
            self.close(false);
        } else if self.tray.poll() {
            self.dirty(CONTROL);
        }
    }

    fn tray_invoke(&mut self, key: u64, menu: bool, mouse: bool) {
        let now = Instant::now();
        let last = self.tray.tap.take();
        if self.safe || self.page != "tray" || self.tray.drag.is_some() {
            return;
        }
        if mouse && !menu && last.is_some_and(|tap| tap.matches(key, now)) {
            // Invoke is the shell's default action. Keep the second tap over
            // our own menu, never repeat a command that might toggle state.
            self.close(false);
            return;
        }
        if self.tray_pending {
            return;
        }
        let keep_open = mouse && !menu;
        if self.tray.activate(key, menu, keep_open) {
            self.tray_pending = true;
            if keep_open {
                // Dispatch immediately; only dismissal waits for the user's
                // double-click interval. A focus change closes the tray as usual.
                let interval = unsafe { GetDoubleClickTime() }.clamp(1, 5000);
                self.tray.tap = Some(Tap {
                    key,
                    until: now + Duration::from_millis(interval.into()),
                });
            } else {
                self.close(false);
            }
        } else {
            self.toast("Значок изменился. Обновите список.");
        }
    }

    pub fn tray_click(&mut self, e: &Event) {
        if self.page != "tray" {
            return;
        }
        self.tray.selected = None;
        match (e.id.as_str(), &e.kind) {
            (_, Kind::Wheel(delta)) => self.tray.scroll(-delta.signum()),
            ("tray:prev", Kind::Click) => self.tray.scroll(-1),
            ("tray:next", Kind::Click) => self.tray.scroll(1),
            ("tray:refresh", Kind::Click) => {
                self.tray.tap = None;
                self.tray.refresh();
            }
            (id, Kind::Click | Kind::Right) => {
                if let Some(key) = item_key(id) {
                    self.tray_invoke(key, e.kind == Kind::Right, true);
                }
            }
            _ => return,
        }
        self.dirty(CONTROL);
    }

    pub fn tray_key(&mut self, k: u32, ctrl: bool, shift: bool, alt: bool) -> bool {
        if self.page != "tray" || self.press.is_some() || self.tray.drag.is_some() {
            return false;
        }
        let win = !self.safe && (keys::held(91) || keys::held(92));
        if !win && !ctrl && !shift && !alt && matches!(k, 33 | 34 | 116) {
            self.tray.tap = None;
            if k == 116 {
                self.tray.refresh();
            } else {
                self.tray.scroll(if k == 33 { -1 } else { 1 });
                self.tray.selected.get_or_insert(self.tray.page * PER_PAGE);
            }
            self.dirty(CONTROL);
            return true;
        }
        let Some(command) = keys::navigation(k, ctrl, shift, alt, win) else {
            return false;
        };
        if command == Nav::Cancel {
            return false; // The normal page handler returns focus on Esc.
        }
        self.tray.tap = None;
        if command == Nav::Settings {
            self.switch("taskbar");
            return true;
        }
        let len = self.tray.items.len();
        if len == 0 {
            self.tray.focus_first();
            return true;
        }
        let selected = self.tray.selected.filter(|i| *i < len);
        let index = match command {
            Nav::Edge(end) => {
                if end {
                    len - 1
                } else {
                    0
                }
            }
            Nav::Area(dir) => self.tray.arrow(if dir < 0 { 37 } else { 39 }),
            Nav::Step(_) | Nav::Preview => self.tray.arrow(k),
            Nav::Move(_) => {
                let dst = self.tray.arrow(k);
                if let Some(src) = selected
                    && let Err(error) = self.tray.move_to(src, dst)
                {
                    self.toast(error);
                    return true;
                }
                dst
            }
            Nav::Select(action @ (SlotAction::Open | SlotAction::Menu)) => {
                if let Some(i) = selected {
                    self.tray_invoke(self.tray.items[i].key, action == SlotAction::Menu, false);
                    return true;
                }
                self.tray.page * PER_PAGE
            }
            _ => return false,
        };
        self.tray.selected = Some(index);
        self.tray.page = index / PER_PAGE;
        self.dirty(CONTROL);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_second_tap_on_the_same_item_in_time_is_coalesced() {
        let now = Instant::now();
        let tap = Tap {
            key: 82,
            until: now + Duration::from_millis(450),
        };
        assert!(tap.matches(82, now + Duration::from_millis(300)));
        assert!(!tap.matches(83, now + Duration::from_millis(300)));
        assert!(!tap.matches(82, now + Duration::from_millis(600)));
    }
}
