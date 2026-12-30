use crate::{
    bar::{Async, Bar},
    config,
    layout::*,
    system,
    ui::*,
};
use std::thread;
use windows::Win32::{Foundation::*, System::Com::*, UI::WindowsAndMessaging::*};
impl Bar {
    pub fn execute(&mut self, commands: Vec<Cmd>) {
        for cmd in commands {
            match cmd {
                Cmd::Context(choice) => crate::contextual::execute(self, choice),
                Cmd::Open(id) => self.switch(id),
                Cmd::Close => self.close(true),
                Cmd::Focus(id) => self.set_focus(id),
                Cmd::Toast(msg) => self.toast(&msg),
                Cmd::Alarm(source, text) => self.planner_notice(source, text),
                Cmd::Launch(path, args) => self.launch(&path, &args),
                Cmd::Copy(text) => {
                    if !self.safe && !crate::edit::copy(self.hwnd, &text) {
                        self.toast("Буфер обмена занят");
                    }
                }
                Cmd::AppVolume(pid, delta) => {
                    if !self.safe {
                        self.sound.adjust_app(pid, delta);
                    }
                }
                Cmd::Refresh => self.dirty_page(),
                Cmd::FilePicker => {
                    if !self.safe {
                        system::choose_async(false);
                    }
                }
                Cmd::Caret(pos) => {
                    self.editor.select(pos, false);
                    self.dirty_page();
                }
            }
        }
    }
    pub(crate) fn launch(&mut self, path: &str, args: &str) {
        self.close(false);
        if self.safe {
            return;
        }
        if !system::launch(path, args) {
            self.apps.launch_failed(path);
            self.apps.window_fx.cancel();
            self.toast("Не удалось открыть приложение");
        }
    }
    fn sound_change(&mut self, delta: i32) {
        if self.safe || self.routing.busy() {
            return;
        }
        if !self.sound.available() {
            self.toast("Устройство вывода недоступно");
            return;
        }
        let vol = (self.sound.volume() + delta).clamp(0, 100);
        self.sound.set_volume(vol);
        if self.sound.muted() && delta > 0 {
            self.sound.set_muted(false);
        }
        self.dirty(CONTROL);
        self.dirty(MUSIC);
        if !matches!(self.page, "controls" | "music" | "outputs") {
            self.toast(&format!("{}   {vol} %", crate::i18n::tr("Громкость")));
        }
    }
    pub(crate) fn mute(&mut self) {
        if self.safe || self.routing.busy() {
            return;
        }
        if !self.sound.available() {
            self.launch("ms-settings:sound", "");
            return;
        }
        self.sound.set_muted(!self.sound.muted());
        self.dirty(CONTROL);
        self.dirty(MUSIC);
    }
    pub fn video(&mut self, id: &str) {
        match id {
            "v:local" => {
                self.close(false);
                if !self.safe {
                    system::choose_async(true);
                }
            }
            "v:update" if !self.safe => self.pip.refresh(),
            "v:windows" => self.pip.manual_mode(),
            "v:prev" => self.pip.next(-1),
            "v:next" => self.pip.next(1),
            _ if matches!(id, "v:mirror" | "v:native") || id.starts_with("v:go:") => {
                if self.safe {
                    return;
                }
                if self.browser_pending {
                    // A second press can arrive while the browser is still
                    // constructing its floating window. Retain its exact id.
                    if let Some((key, again)) = &mut self.pip_action
                        && key == id
                    {
                        *again = !*again;
                    }
                    return;
                }
                let Some(player) = self.pip.click(id) else {
                    self.pip.refresh();
                    self.dirty(MUSIC);
                    self.toast("Источник изменился. Выберите видео ещё раз.");
                    return;
                };
                let source = player.window.hwnd;
                let title = player.title().to_string();
                if let Some(area) = self.pip.area_on_click(player, id) {
                    // A second press on a manually selected area must not
                    // also start Chrome's native PiP or restore its window.
                    self.close(true);
                    if !area.stop() {
                        self.toast("Выделенная область уже закрыта");
                    }
                    self.pip.refresh();
                    self.dirty(MUSIC);
                    return;
                }
                if id != "v:mirror" {
                    let mini = player
                        .mini
                        .as_ref()
                        .filter(|m| m.valid(true))
                        .map(|m| m.hwnd)
                        .or_else(|| crate::browser::active_mini(source).map(|p| p.0));
                    if let Some(expected) = mini {
                        self.close(true);
                        self.browser_pending = true;
                        self.pip_action = Some((id.to_owned(), false));
                        let tx = self.tx.clone();
                        thread::spawn(move || unsafe {
                            let init = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
                            let ok = init && crate::browser::exit_pip(source, &title, expected);
                            if init {
                                CoUninitialize();
                            }
                            let _ = tx.send(Async::BrowserExit(ok));
                        });
                        return;
                    }
                }
                self.close(id != "v:mirror");
                if id == "v:mirror" {
                    // Region selection is the only mode that needs the browser visible.
                    let h = HWND(source as _);
                    unsafe {
                        if IsIconic(h).as_bool() {
                            let _ = ShowWindowAsync(h, SW_RESTORE);
                        }
                        let _ = SetForegroundWindow(h);
                    }
                    if !system::spawn_mode(&["--mirror", &source.to_string()]) {
                        self.toast("Не удалось открыть выделение");
                    }
                } else {
                    self.browser_pending = true;
                    self.pip_action = Some((id.to_owned(), false));
                    let tx = self.tx.clone();

                    thread::spawn(move || unsafe {
                        let init = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
                        let ok = init && crate::browser::native_pip(source, &title);
                        if init {
                            CoUninitialize();
                        }
                        let _ = tx.send(Async::Browser(ok, source));
                    });
                }
            }
            _ => {}
        }
        self.dirty(MUSIC);
    }
    pub fn settings_changed(&mut self) {
        self.sync_sizes();
        if !self.safe {
            let saved = self.cfg.save(&self.data).is_ok();
            if saved || !(self.cfg.custom_pointers && self.cfg.system_pointers) {
                self.apply_pointers(false);
            }
            if !saved {
                self.toast("Не удалось сохранить настройки");
            }
            self.wall
                .sync(self.primary_hwnd, &self.cfg, std::time::Instant::now());
        }
        self.reposition(175, false);
        self.repaint();
    }
    fn setting(&mut self, id: &str) {
        let cfg = &mut self.cfg;
        match id {
            "s:flat" => cfg.flat = !cfg.flat,
            "s:motion" => {
                cfg.motion = !cfg.motion;
                self.apps.clear_zoom();
                if !cfg.motion {
                    self.apps.window_fx.cancel();
                }
            }
            "s:calm" => {
                cfg.motion = true;
                (cfg.calm, cfg.spring) = match (cfg.calm, cfg.spring) {
                    (false, false) => (true, false),
                    (true, _) => (false, true),
                    (false, true) => (false, false),
                };
            }
            "s:player" => cfg.music = !cfg.music,
            "s:seconds" => {
                cfg.taskbar.clock = true;
                cfg.seconds = !cfg.seconds;
            }
            "s:games" => cfg.hide_in_games = !cfg.hide_in_games,
            "s:overlay" => cfg.overlay_windows ^= true,
            "s:autohide" => cfg.auto_hide = !cfg.auto_hide,
            "s:start" => {
                cfg.start_key = !cfg.start_key;
                if let Some(keys) = &self.keys {
                    keys.enable(cfg.start_key);
                }
            }
            "s:reset" => cfg.restore_layout(),
            "s:auto" => {
                if !self.safe {
                    if config::toggle_auto(&self.data).is_err() {
                        self.toast("Не удалось изменить автозапуск");
                    }
                    self.auto = config::auto();
                }
            }
            id if id.starts_with("s:accent") => {
                cfg.accent = id[8..].parse::<usize>().unwrap_or(0).min(7);
            }
            _ => return,
        }
        self.settings_changed();
    }
    pub fn event(&mut self, index: usize, event: Event) {
        if self.banner_event(&event) {
            return;
        }
        if index == crate::peek::SLOT {
            self.peek_event(event);
            return;
        }
        let id = event.id.as_str();
        if index == CONTROL
            && self.page == "system_tools"
            && crate::system_tools::event(self, &event)
        {
            return;
        }
        if (self.page == "spaces" && crate::workspaces::event(self, &event))
            || (self.page == "personal" && self.personal_event(&event))
            || (self.page == "pointers" && crate::pointers::view::event(self, &event))
            || (self.page == "sizes" && index == N && self.sizing_event(&event))
            || (self.page == "colors" && index == N && self.color_event(&event))
        {
            return;
        }
        if self.page == "gallery" && index == CONTROL && self.gallery_event(&event) {
            return;
        }
        if (index == CONTROL && self.clips_event(&event))
            || self.arrange_event(&event)
            || self.dock_event(&event)
            || self.taskbar_event(&event)
        {
            return;
        }
        if event.kind == Kind::Right && crate::contextual::menu(self, index, id) {
            return;
        }
        if matches!(index, CONTROL | POWER)
            && (self.theme_event(&event) || self.notice_event(&event) || self.quick_event(&event))
        {
            return;
        }
        if index == CONTROL
            && matches!(self.page, "style" | "wallfiles")
            && self.style_event(&event)
        {
            return;
        }
        if index == CONTROL
            && self.page == "tray"
            && (id.starts_with("tray:") || matches!(event.kind, Kind::Wheel(_)))
        {
            self.tray_click(&event);
            return;
        }
        if self.routing.busy() && matches!(id, "m:volume" | "s:mute" | "s:dial") {
            return;
        }
        if index == CONTROL && self.page == "outputs" {
            if let Kind::Wheel(delta) = event.kind
                && id != "m:volume"
                && id != "s:mute"
            {
                self.routing.step(-delta.signum());
                self.dirty(CONTROL);
                return;
            }
            if id.starts_with("out:") && event.kind == Kind::Click {
                match id {
                    "out:back" if !self.output_back.is_empty() => self.switch(self.output_back),
                    "out:playback" => self
                        .routing
                        .change_flow(crate::outputs::Flow::Playback, self.safe),
                    "out:input" => self
                        .routing
                        .change_flow(crate::outputs::Flow::Input, self.safe),
                    "out:prev" => self.routing.step(-1),
                    "out:next" => self.routing.step(1),
                    "out:settings" => self.launch("ms-settings:sound", ""),
                    _ if !self.safe && id.starts_with("out:pick:") => self.routing.choose(id),
                    _ => {}
                }
                self.dirty(CONTROL);
                return;
            }
        }
        if id == "m:output" && event.kind == Kind::Click {
            self.switch("outputs");
            return;
        }
        if let Kind::Wheel(steps) = event.kind
            && (index == CONTROL
                && (self.expanded() != Some(CONTROL) || id == "s:dial" || id == "s:mute")
                || index == SOUND
                || index == MUSIC && self.expanded() != Some(MUSIC))
        {
            self.sound_change(steps.clamp(-6, 6) * 2);
            return;
        }
        if event.kind == Kind::Middle && id == "s:speaker" {
            self.mute();
            return;
        }
        if event.kind == Kind::Click && matches!(id, "m:prev" | "m:next" | "v:earlier" | "v:later")
        {
            let from_picker = id.starts_with("v:");
            let selected = if from_picker {
                self.pip.selected()
            } else if self.sound.showing_local() {
                None
            } else if self.expanded() != Some(MUSIC) {
                self.pip.pill_video()
            } else {
                self.pip.quick()
            };
            if let Some(player) = selected.cloned() {
                self.episode(player, matches!(id, "m:next" | "v:later"));
                return;
            }
            if from_picker {
                return;
            }
        }
        if id.starts_with("a:") || id.starts_with("p:") || id.starts_with("m:") {
            if self.safe
                && id.starts_with("m:")
                && !matches!(id, "m:pill" | "m:pip" | "m:close" | "m:lyrics")
            {
                return;
            }
            self.dirty(index);
            let result = if id.starts_with("a:") {
                let before = self.apps.width();
                let result = self.apps.event(&event);
                if (self.apps.width() - before).abs() > 0.01 {
                    self.reposition(155, false);
                }
                result
            } else if id.starts_with("p:") {
                self.planner.event(&event)
            } else {
                self.sound.event(&event)
            };
            self.execute(result);
            return;
        }
        if id == "s:dial" && matches!(event.kind, Kind::Down | Kind::Drag | Kind::Up) {
            if self.safe || !self.sound.volume_input(&event.kind) {
                return;
            }
            let Some(vol) = self.control_level(&event) else {
                return;
            };
            self.sound.set_volume(vol);
            if vol > 0 && self.sound.muted() {
                self.sound.set_muted(false);
            }
            self.dirty(CONTROL);
            return;
        }
        if event.kind != Kind::Click {
            return;
        }
        if id.starts_with("v:") {
            if index == MUSIC
                && self.expanded() != Some(MUSIC)
                && id.starts_with("v:go:")
                && (self.sound.showing_local()
                    || self.pip.pill_video().is_none_or(|p| p.label() != id))
            {
                return;
            }
            self.video(id);
            return;
        }
        match id {
            "s:close" => self.close(true),
            "s:exit" => self.running = false,
            "s:launcher" => self.toggle("launcher"),
            "s:search" => self.toggle("search"),
            "s:windows" => self.toggle("windows"),
            "s:clock" | "s:timer" => self.toggle("clock"),
            "s:calendar" => self.toggle("calendar"),
            "s:today" => {
                self.planner.today();
                self.switch("calendar");
            }
            "s:notes" => self.toggle("notes"),
            "s:calc" => self.toggle("calc"),
            "s:spaces" => self.toggle("spaces"),
            "s:personal" => self.toggle("personal"),
            "s:pointers" => self.toggle("pointers"),
            "s:sizes" => self.toggle("sizes"),
            "s:colors" => self.toggle("colors"),
            "s:gallery" => self.toggle("gallery"),
            "s:hub" => self.toggle("hub"),
            "s:clips" => self.toggle("clips"),
            "s:arrange" => self.toggle("arrange"),
            "s:controls" => self.toggle("controls"),
            "s:speaker" => self.toggle("outputs"),
            "s:look" => self.toggle("look"),
            "s:style" => self.switch("style"),
            "s:themes" => self.switch("themes"),
            "s:notices" => self.toggle("notices"),
            "quick:night" => self.launch("ms-settings:nightlight", ""),
            "quick:flight" => self.launch("ms-settings:network-airplanemode", ""),
            "quick:save" => self.launch("ms-settings:batterysaver", ""),
            "quick:sleep" | "quick:power-settings" => self.launch("ms-settings:powersleep", ""),
            "quick:wifi" => self.launch("ms-settings:network-wifi", ""),
            "quick:devices" => self.launch("ms-settings:connecteddevices", ""),
            "quick:net" => self.launch("ms-settings:network-status", ""),
            "quick:bluetooth" => self.launch("ms-settings:bluetooth", ""),
            "notice:privacy" => self.launch("ms-settings:privacy-notifications", ""),
            "notice:settings" => self.launch("ms-settings:notifications", ""),
            "s:hotkeys" => self.toggle("hotkeys"),
            "s:music" => self.toggle("music"),
            "s:tray" => self.toggle("tray"),
            "s:native" => self.native(true),
            "s:mute" => self.mute(),
            "s:lang" => {
                let active = self.external;
                self.close(true);
                if !self.safe && !system::switch_language(active) {
                    self.toast(crate::i18n::pick(
                        "Не удалось сменить раскладку",
                        "Could not switch input language",
                        "无法切换输入法",
                    ));
                }
                self.next_poll = std::time::Instant::now();
                self.next_tick = self
                    .next_tick
                    .min(self.next_poll + std::time::Duration::from_millis(32));
            }
            "s:display" => self.launch("ms-settings:display", ""),
            "s:snip" => self.launch("ms-screenclip:", ""),
            "s:audio" => self.toggle("outputs"),
            "s:settings" => self.launch("ms-settings:", ""),
            "s:ram" => self.launch("taskmgr.exe", ""),
            "s:disk" => self.launch("ms-settings:storagesense", ""),
            "s:downloads" => self.launch("explorer.exe", "shell:Downloads"),
            _ => self.setting(id),
        }
    }
    pub fn hotkey(&mut self, id: usize) {
        if let Some(key) = crate::keys::taskbar(id) {
            if self.cfg.start_key && !self.safe && self.pause_until.is_none() {
                if let crate::keys::Taskbar::Slot(i @ 0..=8, crate::keys::SlotAction::Menu) = key
                    && self.spaces.configured(i + 1)
                    && self.press.is_none()
                {
                    self.end_dock_focus(false);
                    crate::workspaces::activate(self, i + 1);
                } else {
                    self.dock_hotkey(key);
                }
            }
            return;
        }
        self.end_dock_focus(false);
        match id {
            0 => {
                if self.page.is_empty() {
                    self.switch("launcher")
                } else {
                    self.close(true)
                }
            }
            1 => self.running = false,
            2 => self.toggle("launcher"),
            3 => self.native(self.pause_until.is_none()),
            4 => self.toggle("hub"),
            5 => self.toggle("look"),
            6 => self.toggle("notes"),
            7 => self.toggle("clock"),
            8 => self.toggle("calendar"),
            9 => self.toggle("calc"),
            10 => self.toggle("clips"),
            _ => (),
        }
    }
}
