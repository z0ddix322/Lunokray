use crate::{
    bar::{Async, Bar},
    keys,
    layout::*,
    shell, system,
};
use chrono::{Local, Timelike};
use std::time::{Duration, Instant};
use windows::Win32::{
    Foundation::*,
    UI::{Input::KeyboardAndMouse::GetCapture, WindowsAndMessaging::*},
};
fn after(now: Instant, ms: u64) -> Instant {
    now + Duration::from_millis(ms)
}
impl Bar {
    fn finish_pip(&mut self, ok: bool) {
        self.browser_pending = false;
        self.pip.refresh();
        self.dirty(MUSIC);
        let last = self.pip_action.take();
        if ok
            && let Some((key, true)) = last
            && self.pip.click(&key).is_some()
        {
            self.video(&key);
        }
    }
    fn quick_panels(&mut self, now: Instant) {
        if self.devices.tick_with_strip(
            self.screen,
            crate::quick::device_page(self.page),
            self.cfg.islands && (self.visible || self.secondary_visible),
        ) {
            self.dirty(CONTROL)
        }
        if self.safe {
            return;
        }
        self.tick_notices(now);
        if self.page == "tray" {
            self.tray_tick(now);
        }
        let (changed, msg) = self
            .routing
            .poll(self.page == "outputs", now, &mut self.sound);
        if changed && self.page == "outputs" {
            self.dirty(CONTROL);
        }
        if let Some(text) = msg {
            self.toast(text);
        }
    }
    pub(crate) fn asynchronous(&mut self) {
        while let Ok(update) = self.info.try_recv() {
            if self.status != update {
                self.status = update;
                self.dirty(CONTROL);
                if self.page == "hub" {
                    self.dirty(MUSIC);
                }
            }
        }
        while let Ok(update) = self.rx.try_recv() {
            match update {
                Async::Radio(link, on, ok) => {
                    self.radio_choice.complete();
                    if ok {
                        self.devices
                            .radio_changed(link == crate::quick::Link::Network);
                        if link == crate::quick::Link::Bluetooth {
                            self.status.bluetooth = Some(on);
                        } else {
                            self.status.wifi_radio = Some(on);
                        }
                        self.toast(if on {
                            "Устройство включено"
                        } else {
                            "Устройство выключено"
                        });
                    } else {
                        self.toast("Не удалось переключить. Проверьте параметры Windows");
                    }
                    self.dirty(CONTROL);
                }
                Async::Tray(ok) => {
                    self.tray_pending = false;
                    if let Err(message) = ok {
                        self.toast(message);
                    }
                }
                Async::ContextError(message) => self.toast(message),
                Async::Episode(number, result) => self.episode_reply(number, result),
                Async::WallpaperFile(picked) => self.accept_wallpaper(picked),
                Async::BrowserExit(ok) => {
                    self.finish_pip(ok);
                    if !ok {
                        self.toast("Не удалось вернуть это видео во вкладку");
                    }
                }
                Async::Browser(ok, prev) => {
                    self.finish_pip(ok);
                    if !ok {
                        // Do not reopen a player list over another application.
                        self.pip.remember(prev);
                        if self.page.is_empty() {
                            let minimized = unsafe { IsIconic(HWND(prev as _)) }.as_bool();
                            self.toast(if minimized {
                                "Для этого видео команда PiP недоступна"
                            } else {
                                "Не удалось включить PiP. В плеере доступна «Область»"
                            });
                        }
                    }
                }
            }
        }
        if !self.safe && self.sound.poll() {
            if self.expanded() != Some(MUSIC) || self.page == "music" {
                self.dirty(MUSIC);
            }
            self.dirty(CONTROL);
        }
        if let Some((number, result)) = self.sound.episode_reply() {
            self.episode_reply(number, result);
        }
        self.expire_episode();
        if !self.safe
            && (self.cfg.music || matches!(self.page, "music" | "pip"))
            && !self.browser_pending
        {
            if self
                .pip
                .poll(&self.sound, self.page, self.external, Instant::now())
                && (self.expanded() != Some(MUSIC) || matches!(self.page, "music" | "pip"))
            {
                self.dirty(MUSIC);
            }
            if self.pip.live() {
                if self.visible && matches!(self.page, "music" | "pip") {
                    self.pip
                        .present(self.hwnd, self.page, self.shown[MUSIC], self.screen.dpi);
                } else {
                    self.pip.hide();
                }
            }
        }
        if let Some(message) = self.sound.take_toast() {
            self.toast(&message);
        }
        let commands = self.planner.poll();
        if !commands.is_empty() {
            self.dirty(DATE);
            self.execute(commands);
        }
    }
    fn focus_and_visibility(&mut self, now: Instant) {
        if self.safe && !self.review {
            return;
        }
        let current = unsafe { GetForegroundWindow() };
        if self.press.is_some()
            && (unsafe { GetCapture() } != self.hwnd
                || self.press.as_ref().is_some_and(|p| p.icon_drag) && keys::held(27))
        {
            self.cancel_press();
        } else if !self.safe && self.apps.drag_active() && self.apps.exchange_icons(keys::held(17))
        {
            self.dirty(APPS);
        }
        if self.dock_focus.is_some() && current != self.hwnd {
            self.end_dock_focus(false);
        }
        if current == self.hwnd {
            if self.page.is_empty()
                && self.dock_focus.is_none()
                && now >= self.return_after
                && !self.tray_pending
                && !self.browser_pending
            {
                self.return_keyboard();
                self.return_after = after(now, 750);
            } else if !self.page.is_empty() {
                self.owned_focus = true;
            }
        }
        let dragging = self.apps.launcher_drop
            && self.track_launcher_drop(keys::mouse_pressed(), keys::held(27));
        if !dragging && !self.page.is_empty() && self.press.is_none() {
            let other = !current.is_invalid() && current != self.hwnd;
            // The local LRC chooser runs on our own STA. Let it temporarily
            // own focus without dismissing or reactivating the player. A click
            // in any other program keeps the usual dismissal behaviour.
            let own_picker = self.page == "music"
                && self.sound.choosing_lyrics()
                && other
                && shell::pid(current) == std::process::id();
            let lost = self.owned_focus && other;
            let pressed_elsewhere = if keys::mouse_pressed() {
                let mut pt = POINT::default();
                unsafe { GetCursorPos(&mut pt).is_ok() && WindowFromPoint(pt) != self.hwnd }
            } else {
                false
            };
            if now.saturating_duration_since(self.opened) > Duration::from_millis(55)
                && !own_picker
                && (lost || pressed_elsewhere)
            {
                self.close(false);
            }
        }
        if current != self.external || self.previous_window.is_none() {
            self.remember_window(current);
        }
        if self.pause_until.is_some_and(|t| t <= now) {
            self.native(false);
        }
    }
    pub fn update_visibility(&mut self, now: Instant) {
        let state = crate::visibility::Activity {
            portable: self.devices.state.portable,
            safe: self.safe,
            paused: self.pause_until.is_some(),
            menu: !self.page.is_empty() || self.dock_focus.is_some(),
            busy: self.peek.is_some()
                || self.press.is_some()
                || self.motion.moving(now)
                || self.first_frame.is_some()
                || self.toast.as_ref().is_some_and(|t| t.sticky),
        };
        self.visibility.update(now, self.screen, &self.cfg, state);
        let visible = self.visibility.visible();
        if self.visibility.offset(self.screen) != self.visibility.presented
            || self.visibility.moving()
        {
            self.redraw = true;
        }
        if visible != self.visible {
            self.visible = visible;
            self.redraw = true;
            self.hover.clear();
            self.clear_tip();
            if !visible {
                self.hide_peek();
                self.toast = None;
                self.cancel_press();
            } else {
                self.repaint();
            }
        }
    }
    pub fn tick(&mut self, now: Instant) {
        self.apps.window_fx.tick(
            now,
            self.cfg.motion && !self.safe && self.pause_until.is_none(),
        );
        if self.page == "gallery" && self.gallery.advance(now) {
            self.dirty(CONTROL);
        }
        let over_player = self.over_player_strip();
        self.pip.pill_hover(over_player);
        let composing = self.motion.moving(now) && self.first_frame.is_none();
        if now >= self.next_poll {
            self.next_poll = after(now, if self.page.is_empty() { 75 } else { 42 });
            self.quick_panels(now);
            if !self.safe
                && self.clips.poll(
                    self.hwnd,
                    self.cfg.clip_history && self.pause_until.is_none(),
                )
                && self.page == "clips"
            {
                self.dirty(CONTROL)
            }
            if !composing {
                self.asynchronous();
            }
            self.focus_and_visibility(now);
            self.tick_mini(now);
        }
        self.update_visibility(now);
        if now >= self.next_tick {
            self.next_tick = after(now, 225);
            // A Shell provider can fail asynchronously during warm-up.
            // Keep the setting accurate and allow a fresh attempt.
            if self.desktop_menu.as_ref().is_some_and(|m| m.stopped()) {
                self.desktop_menu = None;
                self.cfg.desktop_menu = false;
                self.dirty(CONTROL);
                self.toast(crate::i18n::tr("Сейчас доступно меню Windows"));
            }
            if !self.safe
                && (matches!(self.page, "look" | "style" | "wallfiles" | "themes")
                    || !self.page.is_empty() && self.cfg.themes.wants_wallpaper())
            {
                self.wall_previews();
            }
            if !self.safe && self.wall.poll(self.primary_hwnd, &self.cfg, now) {
                if self.wall.reconcile_file(&mut self.cfg) {
                    self.settings_changed();
                } else if matches!(self.page, "look" | "style" | "wallfiles") {
                    self.dirty(CONTROL);
                }
            }
            if let Some(g) = self.guard.as_mut() {
                if !g.update() {
                    // A suspended PC can outlive a heartbeat. Re-arm only if it is still our window.
                    if unsafe { IsWindowVisible(self.hwnd).as_bool() } && self.pause_until.is_none()
                    {
                        self.guard.take();
                        match shell::Guard::launch(self.primary_hwnd) {
                            Ok(next) => self.guard = Some(next),
                            Err(_) => self.running = false,
                        }
                    } else {
                        self.running = false;
                    }
                }
                let (owner, visible) = shell::shell_state();
                self.ready_tray = !visible && owner == std::process::id();
            }
            if self.visible || self.secondary_visible {
                if matches!(self.page, "personal" | "pointers") && self.cfg.system_pointers {
                    let state = crate::pointers::scheme::status(self.primary_hwnd);
                    if self.pointer_state != state {
                        self.pointer_state = state;
                        self.dirty(CONTROL);
                    }
                }
                let lang = system::locale(self.external);
                if lang != self.lang {
                    self.lang = lang;
                    self.dirty(LANG);
                    if self.page == "arrange" {
                        self.dirty(N);
                    }
                    if self.page == "controls" {
                        self.dirty(CONTROL);
                    }
                }
            }
        }
        // A transition only composites cached layers. Keep the heartbeat, clicks
        // and focus active, then collect clock, library and media changes at rest.
        if composing {
            return;
        }
        if now >= self.next_second {
            let time = Local::now();
            let show_sec = self.cfg.seconds
                || !self.planner.timer_label().is_empty()
                || matches!(self.page, "clock" | "hub");
            let key = if show_sec {
                time.timestamp() as i32
            } else {
                (time.timestamp() / 60) as i32
            };
            if self.clock_key != key {
                self.clock_key = key;
                self.dirty(DATE);
                if self.page == "hub" {
                    self.dirty(MUSIC);
                }
            }
            self.next_second = after(now, 1005 - (time.nanosecond() / 1_000_000) as u64);
        }
        if self.apps.poll() {
            if self.page == "spaces" {
                self.dirty(CONTROL);
            }
            self.dirty(APPS);
            if self.page == "appmenu" {
                self.dirty(crate::layout::N);
            }
        }
        crate::workspaces::tick(self, now);
        if let Some(message) = self.apps.take_menu_error() {
            self.toast(message);
        }
        if let Some(message) = self.apps.take_pin_notice() {
            self.toast(&message);
        }
        self.tick_peek(now);
        self.tick_dock(now);
        if self.apps.folder_drag_hint() {
            self.dirty(APPS)
        }
        self.tick_player_strip(now, over_player);
        if self.press.is_none() && !self.motion.moving(now) && self.first_frame.is_none() {
            self.reposition(155, false);
        }
        if now >= self.next_media
            && (self.visible || self.secondary_visible)
            && self.sound.pill_playing(self.pip.quick())
            && self.cfg.music
            && (self.expanded() != Some(MUSIC) || self.page == "music" || self.secondary_visible)
        {
            self.sound.sample_meter(
                now,
                self.wave.meter().is_none()
                    && self.cfg.motion
                    && (self.expanded() != Some(MUSIC) || self.secondary_visible),
            );
            self.next_media = after(
                now,
                if self.cfg.motion {
                    if self.page == "music" { 60 } else { 32 }
                } else {
                    850
                },
            );
            self.dirty(MUSIC);
        }
        if !self.editor.focus.is_empty() && now >= self.next_caret {
            self.next_caret = after(now, 550);
            self.editor.caret = !self.editor.caret;
            self.dirty_page();
        }
        if self
            .toast
            .as_ref()
            .is_some_and(|n| n.banner.as_ref().is_some_and(|b| b.moving(now, n.until)))
        {
            self.redraw = true;
        }
        if self.toast.as_ref().is_some_and(|n| now >= n.until) {
            self.toast = None;
            self.redraw = true;
        }
        if !self.tip.is_empty()
            && self.toast.is_none()
            && self.peek.is_none()
            && self.press.is_none()
            && self.visible
            && !self.motion.moving(now)
            && now.saturating_duration_since(self.hover_at) > Duration::from_millis(620)
        {
            let text = std::mem::take(&mut self.tip);
            self.notice(&text, false);
        }
    }
}
