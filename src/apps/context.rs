//! Right-click menus for the Dock, launcher, search and window previews.
//! A window command targets the original (HWND, PID) or a bounded snapshot
//! of the original group. It never follows a later foreground window.
use super::*;
use windows::Win32::{
    Foundation::{LPARAM, WPARAM},
    UI::WindowsAndMessaging::*,
};
mod files;
pub(super) use files::{FileCommand, FileCommands};
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum WindowCommand {
    State(PeekAction),
    Move,
    Size,
}

impl Menu {
    fn system(&self) -> bool {
        self.items
            .first()
            .is_some_and(|e| matches!(e.action, Action::Context(_)))
    }

    pub(super) fn capacity(&self) -> usize {
        if self.system() { 18 } else { MENU_PAGE }
    }

    pub(super) fn row_height(&self) -> f32 {
        if self.system() { 32. } else { 33. }
    }

    pub(super) fn separator(&self, i: usize) -> bool {
        if self.system() {
            use crate::contextual::Choice;
            return i > 0
                && self.items.get(i).is_some_and(|e| {
                    matches!(
                        e.action,
                        Action::Context(
                            Choice::PowerDialog
                                | Choice::SystemFile("taskmgr.exe")
                                | Choice::Panel("look")
                        )
                    )
                });
        }
        let section = |e: &Entry| match &e.action {
            Action::Activate(_) => 1,
            Action::Launch
            | Action::Program(FileCommand::NewWindow | FileCommand::Private)
            | Action::Recent => 2,
            Action::SetPin(_)
            | Action::Manage
            | Action::Window(_, WindowCommand::State(PeekAction::Close))
            | Action::Batch(_, PeekAction::Close) => 3,
            Action::Program(_) => 4,
            Action::ShowInDock | Action::ShiftIcon(_) | Action::DockFolder(_) => 5,
            Action::Document(_) => 6,
            _ => 0,
        };
        i > 0 && i < self.items.len() && section(&self.items[i - 1]) != section(&self.items[i])
    }
    fn push(&mut self, label: &str, glyph: &'static str, action: Action) {
        self.items
            .push(Entry::new(crate::i18n::tr(label), "", glyph, None, action));
    }
    fn program(&mut self, label: &str, glyph: &'static str, action: Action) {
        self.items.push(Entry::new(
            crate::i18n::tr(label),
            "",
            glyph,
            self.app.as_ref(),
            action,
        ));
    }
    fn windows(&mut self, windows: &[Window], front: isize) {
        let app = self
            .app
            .as_ref()
            .map(|a| a.name.as_str())
            .unwrap_or(&self.name);
        let labels = super::window_labels(app, windows.iter().map(|w| w.title.as_str()), true);
        for (w, label) in windows.iter().zip(labels) {
            let glyph = if w.handle == front {
                "\u{e73e}"
            } else {
                "\u{e8b4}"
            };
            self.items.push(Entry::new(
                label,
                "",
                glyph,
                None,
                Action::Activate(w.clone()),
            ));
        }
    }
    fn close_windows(&mut self, windows: &[Window]) {
        match windows {
            [] => {}
            [w] => self.push(
                "Закрыть окно",
                "\u{e8bb}",
                Action::Window(w.clone(), WindowCommand::State(PeekAction::Close)),
            ),
            _ => self.push(
                "Закрыть все окна",
                "\u{e8bb}",
                Action::Batch(windows.to_vec(), PeekAction::Close),
            ),
        }
    }
    fn placement(&mut self, i: usize, total: usize, visible: usize) {
        if i >= visible {
            self.program("Показать в Dock", "\u{e73f}", Action::ShowInDock);
        }
        if i > 0 {
            self.program("Переместить влево", "\u{e72b}", Action::ShiftIcon(-1));
        }
        if i + 1 < total {
            self.program("Переместить вправо", "\u{e72a}", Action::ShiftIcon(1));
        }
    }
}

impl Apps {
    /// System menus reuse the focus, keyboard, scrolling and rendering of app menus.
    pub fn context_menu(
        &mut self,
        title: &'static str,
        items: Vec<(&'static str, &'static str, crate::contextual::Choice)>,
    ) -> Vec<Cmd> {
        let mut menu = Menu {
            name: crate::i18n::tr(title).into(),
            ..Default::default()
        };
        for (text, icon, choice) in items {
            menu.push(text, icon, Action::Context(choice));
        }
        self.set_menu(menu)
    }

    pub(super) fn menu_for(&mut self, a: &App, windows_only: bool) -> Vec<Cmd> {
        let windows = self
            .group(a)
            .map(|g| g.windows.as_slice())
            .unwrap_or_default();
        let mut menu = Menu {
            name: self.label(a),
            app: Some(a.clone()),
            ..Default::default()
        };
        if windows_only && !windows.is_empty() {
            if let [w] = windows {
                return self.window_menu(w.handle, w.pid);
            }
            menu.push(
                "Восстановить все окна",
                "\u{e923}",
                Action::Batch(windows.to_vec(), PeekAction::Restore),
            );
            menu.push(
                "Свернуть все окна",
                "\u{e921}",
                Action::Batch(windows.to_vec(), PeekAction::Minimize),
            );
            menu.close_windows(windows);
            menu.windows(windows, self.front);
            return self.set_menu(menu);
        }
        // Keep the application actions within reach even if it has dozens
        // of open windows. The per-window list follows these commands.
        if a.can_launch() {
            files::launch_items(&mut menu, a, !windows.is_empty());
            if self.interactive && recent::available(a) {
                menu.program("Недавние файлы", "\u{e81c}", Action::Recent);
            }
            if !self.catalog.is_empty() {
                let (name, glyph, target) = if self.pinned(a) {
                    ("Открепить от панели задач", "\u{e77a}", false)
                } else {
                    ("Закрепить на панели задач", "\u{e718}", true)
                };
                menu.program(name, glyph, Action::SetPin(target));
            }
        }
        if !windows.is_empty() {
            let name = if windows.len() == 1 {
                "Управление окном"
            } else {
                "Управление окнами"
            };
            menu.program(name, "\u{e7f4}", Action::Manage);
            menu.close_windows(windows);
        }
        self.folder_context(a, &mut menu);
        if a.can_launch() {
            files::file_items(&mut menu, a);
        }
        if let Some(i) = self.groups.iter().position(|g| g.app.key == a.key) {
            menu.placement(i, self.groups.len(), self.visible_groups());
        }
        menu.windows(windows, self.front);
        self.set_menu(menu)
    }

    pub fn window_menu(&mut self, hwnd: isize, pid: u32) -> Vec<Cmd> {
        if hwnd == 0 || pid == 0 {
            return vec![];
        }
        let Some((a, w)) = self
            .groups
            .iter()
            .find_map(|g| Some((&g.app, g.peek_target(hwnd, pid)?)))
        else {
            return vec![Cmd::Toast("Окно уже закрыто".into())];
        };
        let Some(info) = os::peek_window(w, self.front, 0) else {
            return vec![Cmd::Toast("Окно уже закрыто или скрыто".into())];
        };
        let style = os::peek_frame(w)
            .map(|(_, style)| style)
            .unwrap_or_default();
        let menu = window_commands(a, w, &info, style);
        self.set_menu(menu)
    }

    fn has_window(&self, w: &Window) -> bool {
        self.groups.iter().any(|g| {
            self.menu.app.as_ref().is_none_or(|a| g.app.key == a.key)
                && g.peek_target(w.handle, w.pid)
                    .is_some_and(|live| live.exe == w.exe && live.model == w.model)
        })
    }

    pub(super) fn window_command(&mut self, w: Window, command: WindowCommand) -> Vec<Cmd> {
        if !self.interactive {
            return vec![];
        }
        self.window_fx.cancel();
        self.press_front = None;
        self.minimized = None;
        if !self.has_window(&w) {
            return vec![Cmd::Close, Cmd::Toast("Окно уже закрыто".into())];
        }
        let result = match command {
            WindowCommand::State(action) => os::peek_command(&w, action),
            WindowCommand::Move | WindowCommand::Size => position_window(&w, command),
        };
        if command == WindowCommand::State(PeekAction::Minimize)
            && result.is_ok()
            && let Some(a) = self.menu.app.as_ref()
        {
            self.minimized = Some((a.key.clone(), w.handle, w.pid, Instant::now()));
        }
        let _ = self.workers.scan.send(());
        let mut cmds = vec![Cmd::Close];
        if let Err(message) = result {
            cmds.push(Cmd::Toast(message.into()));
        }
        cmds
    }

    pub(super) fn batch_command(&mut self, windows: Vec<Window>, task: PeekAction) -> Vec<Cmd> {
        if !self.interactive
            || !matches!(
                task,
                PeekAction::Minimize | PeekAction::Restore | PeekAction::Close
            )
        {
            return vec![];
        }
        self.window_fx.cancel();
        self.press_front = None;
        self.minimized = None;
        let mut handled = HashSet::new();
        let mut failed = 0;
        // Only windows offered in this menu, even if a new one joined the group.
        // Restore from the back so the most recent window gets focus last.
        for w in windows.iter().rev() {
            if !handled.insert((w.handle, w.pid)) || !self.has_window(w) {
                continue;
            }
            if os::peek_command(w, task).is_err() {
                failed += 1;
            }
        }
        let _ = self.workers.scan.send(());
        let mut cmds = vec![Cmd::Close];
        if failed > 0 {
            cmds.push(Cmd::Toast("Не все окна приняли команду".into()));
        }
        cmds
    }
}

fn window_commands(a: &App, w: &Window, info: &PeekWindow, style: u32) -> Menu {
    let mut menu = Menu {
        app: Some(a.clone()),
        name: w.title.clone(),
        ..Default::default()
    };
    let apply = |what| Action::Window(w.clone(), WindowCommand::State(what));
    if info.minimized || info.maximized {
        menu.push("Восстановить", "\u{e923}", apply(PeekAction::Restore));
    }
    if !info.minimized {
        menu.push("Переключиться", "\u{e8b4}", Action::Activate(w.clone()));
    }
    if !info.minimized && !info.maximized {
        if movable(style, WindowCommand::Move) {
            menu.push(
                "Переместить",
                "\u{e7c2}",
                Action::Window(w.clone(), WindowCommand::Move),
            );
        }
        if movable(style, WindowCommand::Size) {
            menu.push(
                "Изменить размер",
                "\u{e740}",
                Action::Window(w.clone(), WindowCommand::Size),
            );
        }
    }
    if !info.minimized && info.can_minimize {
        menu.push("Свернуть", "\u{e921}", apply(PeekAction::Minimize));
    }
    if !info.maximized && info.can_maximize {
        menu.push("Развернуть", "\u{e922}", apply(PeekAction::Maximize));
    }
    menu.close_windows(std::slice::from_ref(w));
    menu
}

fn movable(style: u32, action: WindowCommand) -> bool {
    style & WS_DISABLED.0 == 0
        && style & WS_SYSMENU.0 != 0
        && match action {
            WindowCommand::Move => style & WS_CAPTION.0 == WS_CAPTION.0,
            WindowCommand::Size => style & WS_THICKFRAME.0 != 0,
            WindowCommand::State(_) => false,
        }
}

fn position_window(w: &Window, what: WindowCommand) -> Result<(), &'static str> {
    let unavailable = "Действие недоступно для этого окна";
    let check = || {
        let (h, style) = os::peek_frame(w)?;
        (movable(style, what) && !unsafe { IsZoomed(h).as_bool() || IsIconic(h).as_bool() })
            .then_some(h)
    };
    let h = check().ok_or(unavailable)?;
    let command = match what {
        WindowCommand::Move => SC_MOVE,
        WindowCommand::Size => SC_SIZE,
        _ => return Err(unavailable),
    };
    os::focus(w, false, false)?;
    if check() != Some(h) {
        return Err(unavailable);
    }
    // SC_MOVE/SC_SIZE use the target's standard interactive keyboard loop.
    unsafe { PostMessageW(Some(h), WM_SYSCOMMAND, WPARAM(command as usize), LPARAM(0)) }
        .map_err(|_| unavailable)
}
