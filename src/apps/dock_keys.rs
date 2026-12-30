//! Slot actions are resolved against the current visual order. A number
//! saved before a reorder must never launch a different shortcut by accident.
use super::*;
use crate::keys::SlotAction;

impl Apps {
    fn task_app(&self, id: &str) -> Option<App> {
        let token = id
            .strip_prefix("a:t:")?
            .split(':')
            .next()?
            .parse::<u64>()
            .ok()?;
        self.groups
            .iter()
            .find(|g| app_token(&g.app) == token)
            .map(|g| g.app.clone())
    }
    pub(crate) fn shift_dock_key(&mut self, id: &str, step: i32) -> bool {
        if let Some(folder) = super::folders::id(id) {
            return self.nudge_folder(folder, step);
        }
        self.task_app(id)
            .is_some_and(|app| self.nudge_icon(&app, step))
    }
    pub(crate) fn dock_command(&mut self, id: &str, action: SlotAction) -> Vec<Cmd> {
        if let Some(folder) = super::folders::id(id) {
            return self.folder_key(folder, action);
        }
        let Some(app) = self.task_app(id) else {
            return vec![];
        };
        if let Some((_, Some(_))) = super::buttons::token(id) {
            let Some(w) = self.one_window(id) else {
                return vec![];
            };
            if action == SlotAction::Open {
                return self.window_click(w);
            }
            if action == SlotAction::Last {
                return self.activate(&w, false);
            }
        }
        match action {
            SlotAction::Menu => self.menu_for(&app, false),
            SlotAction::Admin => {
                if !app.can_launch()
                    || app.model.contains('!')
                    || app.exe.eq_ignore_ascii_case(&explorer())
                {
                    return vec![Cmd::Toast("Запуск от администратора недоступен".into())];
                }
                self.program_command(&app, FileCommand::AsAdmin)
            }
            SlotAction::New => self.launch(&app.launch),
            SlotAction::Last => {
                if let Some(window) = self.group(&app).and_then(|g| g.windows.first()) {
                    self.activate(window, false)
                } else {
                    self.launch_once(&app, true)
                }
            }
            SlotAction::Open => self.group_click(&app),
        }
    }

    pub(super) fn click_or_cycle(&mut self, app: &App) -> Vec<Cmd> {
        if !self.interactive {
            return vec![];
        }
        if crate::keys::held(17) {
            if os::shift() {
                return self.program_command(app, FileCommand::AsAdmin);
            }
            if let Some(group) = self.group(app)
                && !group.windows.is_empty()
            {
                let root = os::root(
                    self.press_front
                        .map(|(h, _)| h)
                        .unwrap_or_else(os::foreground),
                );
                let mut tasks: Vec<&Window> = group.windows.iter().collect();
                // Z order is different on the next click. Stable window IDs
                // keep cycling past the first two members of a large group.
                let first = tasks[0];
                tasks.sort_by_key(|w| (w.pid, w.handle));
                let target = tasks
                    .iter()
                    .position(|w| w.handle == root)
                    .map_or(first, |i| tasks[(i + 1) % tasks.len()]);
                let result = self.activate(target, false);
                self.press_front = None;
                return result;
            }
        }
        self.group_click(app)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shortcut_uses_current_order_and_disappearing_apps_do_nothing() {
        let mut a = Apps::offline();
        a.demo_catalogue();
        let id = format!("a:t:{}", app_token(&a.groups[3].app));
        let launch = a.groups[3].app.launch.clone();
        assert!(a.shift_dock_key(&id, -1));
        assert_eq!(a.groups[2].app.launch, launch);
        a.set_interactive(true);
        assert!(
            matches!(a.dock_command(&id,SlotAction::New).as_slice(),[Cmd::Close,Cmd::Launch(path,_)] if path==&launch)
        );
        a.set_interactive(false);
        a.groups.clear();
        assert!(a.dock_command(&id, SlotAction::New).is_empty());
    }
}
