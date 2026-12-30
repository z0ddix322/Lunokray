//! Dock folders are a view over the normal app groups. A folder never owns a
//! window, changes an Explorer pin, or replaces an application's launch target.
use super::{
    App, Apps, Cmd, Duration, Entry, Event, GREY, Group, HashMap, HashSet, Instant, Kind, Menu,
    Path, Ui, WHITE, app_token, pins::Pin,
};
use crate::i18n::pick;

mod book;
mod drag;
mod paint;
mod panel;
#[cfg(test)]
mod tests;

use book::{Book, Folder, MAX_MEMBERS};
use drag::Hover;
use panel::Panel;

#[derive(Clone, Copy)]
pub(super) enum Command {
    New,
    Choose,
    Add(u64),
    Detach(u64),
    Edit(u64),
    Show(u64),
}

#[derive(Default)]
pub(super) struct Folders {
    book: Book,
    invalid: bool,
    // Snapshot once per catalogue change, never read links while painting.
    pub(super) shortcuts: Vec<App>,
    owners: HashMap<String, (u64, usize, bool)>,
    expanded: Option<u64>,
    opening: Option<Instant>,
    hover: Option<Hover>,
    panel: Option<Panel>,
}

pub(super) fn id(hit: &str) -> Option<u64> {
    hit.strip_prefix("a:t:f")?.parse().ok()
}

fn stable(app: &App) -> bool {
    app.can_launch() && !app.key.is_empty() && !app.key.starts_with("pid-")
}

impl Folders {
    pub(super) fn load(profile: &Path) -> Self {
        match Book::read(profile) {
            Some(book) => Self {
                book,
                ..Default::default()
            },
            None => Self {
                invalid: true,
                ..Default::default()
            },
        }
    }
    pub(super) fn any(&self) -> bool {
        !self.book.groups.is_empty()
    }
    pub(super) fn owner(&self, app: &App) -> Option<u64> {
        self.owners.get(&app.key).map(|p| p.0)
    }
    pub(super) fn open(&self, id: u64) -> bool {
        self.expanded == Some(id)
    }
    pub(super) fn title(&self, id: u64) -> String {
        self.book.find(id).map_or_else(String::new, Folder::title)
    }
    pub(super) fn resolve(
        &mut self,
        pins: &[App],
        catalog: &[App],
        imported: &[App],
        profile: &Path,
    ) {
        self.owners.clear();
        self.shortcuts.clear();
        for folder in &self.book.groups {
            for (rank, item) in folder.members.iter().enumerate() {
                let key = item.group_key();
                self.owners
                    .insert(key.clone(), (folder.id, rank, rank == folder.anchor));
                if !pins.iter().any(|a| a.key == key)
                    && let Some(a) = item.restore(catalog, imported, profile)
                    && a.key == key
                    && stable(&a)
                {
                    self.shortcuts.push(a);
                }
            }
        }
    }
    /// Keep a folder at its first member's original place. The independent
    /// launcher order and the saved Dock order survive grouping/ungrouping.
    pub(super) fn pack(&self, groups: &mut [Group]) {
        if self.owners.is_empty() {
            return;
        }
        let mut anchors = HashMap::new();
        for (index, group) in groups.iter().enumerate() {
            if let Some(&(id, rank, primary)) = self.owners.get(&group.app.key) {
                let priority = if primary { 0 } else { rank + 1 };
                let anchor = anchors.entry(id).or_insert((priority, index));
                if priority < anchor.0 {
                    *anchor = (priority, index);
                }
            }
        }
        let order: HashMap<_, _> = groups
            .iter()
            .enumerate()
            .map(|(index, g)| {
                let rank = self
                    .owners
                    .get(&g.app.key)
                    .map_or((index, 0), |&(id, rank, _)| (anchors[&id].1, rank));
                (g.app.key.clone(), rank)
            })
            .collect();
        groups.sort_by_cached_key(|g| order[&g.app.key]);
    }
    pub(super) fn close_panel(&mut self) {
        self.panel = None;
    }
}

impl Apps {
    /// Diagnostics expose counts only, never names, program paths or commands.
    pub(crate) fn folder_counts(&self) -> (usize, usize, bool) {
        (
            self.folders.book.groups.len(),
            self.folders.owners.len(),
            self.folders.expanded.is_some(),
        )
    }
    fn members(&self, id: u64) -> impl Iterator<Item = (usize, &Group)> {
        self.groups
            .iter()
            .enumerate()
            .filter(move |(_, g)| self.folders.owner(&g.app) == Some(id))
    }
    fn store_folders(&mut self, next: Book) -> bool {
        let path = &self.profile;
        if self.folders.invalid
            || !next.valid()
            || !path.as_os_str().is_empty()
                && (!self.interactive || !next.write(path, &self.folders.book))
        {
            return false;
        }
        self.folders.book = next;
        self.folders.expanded = None;
        self.folders.opening = None;
        self.folders.cancel_drag();
        self.split_drag = None;
        self.arrangement.invalidate();
        self.clear_zoom();
        self.press_front = None;
        self.rebuild(true);
        true
    }
    pub(super) fn put_in_folder(&mut self, source: &App, dest: &App) -> bool {
        if !stable(source) || !stable(dest) || source.key == dest.key {
            return false;
        }
        let target = self.folders.owner(dest);
        if target.is_some() && self.folders.owner(source) == target {
            return false;
        }
        let mut next = self.folders.book.clone();
        if let Some(old) = self.folders.owner(source) {
            next.detach(old, source);
        }
        if let Some(target) = target {
            if !next.add(target, source) {
                return false;
            }
        } else if !next.create(
            String::new(),
            false,
            vec![Pin::from_app(dest), Pin::from_app(source)],
        ) {
            return false;
        }
        self.store_folders(next)
    }
    fn folder_saved(&mut self, ok: bool) -> Vec<Cmd> {
        if ok {
            self.folders.close_panel();
            vec![Cmd::Close, Cmd::Refresh]
        } else {
            vec![Cmd::Toast(save_error().into())]
        }
    }
    pub(super) fn folder_context(&self, app: &App, menu: &mut Menu) {
        if !stable(app) {
            return;
        }
        let mut push = |label, glyph, action| {
            menu.items.push(Entry::new(
                label,
                "",
                glyph,
                Some(app),
                super::Action::DockFolder(action),
            ));
        };
        if let Some(id) = self.folders.owner(app) {
            push(
                pick("Изменить группу", "Edit group", "编辑分组"),
                "\u{e70f}",
                Command::Edit(id),
            );
            push(
                pick("Убрать из группы", "Remove from group", "移出分组"),
                "\u{e738}",
                Command::Detach(id),
            );
        } else if self.folders.any() {
            push(
                pick("Добавить в группу", "Add to group", "添加到分组"),
                "\u{e8b7}",
                Command::Choose,
            );
        } else {
            push(
                pick("Создать группу", "Create group", "创建分组"),
                "\u{e8f4}",
                Command::New,
            );
        }
    }
    pub(super) fn folder_command(&mut self, action: Command, app: Option<App>) -> Vec<Cmd> {
        let mut next = self.folders.book.clone();
        match action {
            Command::Show(id) => self.open_folder_popup(id),
            Command::Edit(id) => self.edit_folder(Some(id), None),
            Command::New => self.edit_folder(None, app),
            Command::Choose => {
                let Some(app) = app else {
                    return vec![Cmd::Close];
                };
                let mut menu = Menu {
                    name: self.label(&app),
                    app: Some(app.clone()),
                    ..Default::default()
                };
                menu.items.push(Entry::new(
                    pick("Создать группу", "Create group", "创建分组"),
                    "",
                    "\u{e8f4}",
                    Some(&app),
                    super::Action::DockFolder(Command::New),
                ));
                for group in next.groups.iter().filter(|g| g.members.len() < MAX_MEMBERS) {
                    menu.items.push(Entry::new(
                        group.title(),
                        "",
                        "\u{e8b7}",
                        Some(&app),
                        super::Action::DockFolder(Command::Add(group.id)),
                    ));
                }
                self.set_menu(menu)
            }
            Command::Add(id) | Command::Detach(id) => {
                let Some(app) = app else {
                    return vec![Cmd::Close];
                };
                let changed = if matches!(action, Command::Add(_)) {
                    self.folders.owner(&app).is_none() && next.add(id, &app)
                } else {
                    next.detach(id, &app)
                };
                if !changed {
                    return vec![Cmd::Close];
                }
                let ok = self.store_folders(next);
                self.folder_saved(ok)
            }
        }
    }
    pub(super) fn folder_key(&mut self, id: u64, action: crate::keys::SlotAction) -> Vec<Cmd> {
        use crate::keys::SlotAction;
        match action {
            SlotAction::Menu => self.edit_folder(Some(id), None),
            SlotAction::Open | SlotAction::Last => self.toggle_folder(id),
            SlotAction::New => self.open_folder_popup(id),
            SlotAction::Admin => vec![],
        }
    }
    fn toggle_folder(&mut self, id: u64) -> Vec<Cmd> {
        let Some(folder) = self.folders.book.find(id) else {
            return vec![];
        };
        if self.folders.open(id) {
            self.folders.expanded = None;
            self.folders.opening = None;
        } else {
            if folder.popup || self.members(id).next().is_none() {
                return self.open_folder_popup(id);
            }
            self.folders.expanded = Some(id);
            // Never strand a member behind the overflow control. A large
            // folder always has a paged grid, even on a narrow display.
            if !self.all_members_visible(id) {
                self.folders.expanded = None;
                return self.open_folder_popup(id);
            }
            self.folders.opening = Some(Instant::now());
        }
        self.arrangement.invalidate();
        self.clear_zoom();
        self.press_front = None;
        vec![Cmd::Close, Cmd::Refresh]
    }
    pub(super) fn folder_event(&mut self, e: &Event) -> Option<Vec<Cmd>> {
        if let Some(group) = id(&e.id) {
            return Some(match e.kind {
                Kind::Click => self.toggle_folder(group),
                Kind::Right => self.edit_folder(Some(group), None),
                Kind::Middle => self.open_folder_popup(group),
                _ => vec![],
            });
        }
        if self.panel == "appmenu"
            && self.folders.panel.is_some()
            && (e.id.starts_with("a:folder:") || matches!(e.id.as_str(), "a:" | "a:esc"))
        {
            return Some(self.folder_panel_event(e));
        }
        None
    }
}

fn save_error() -> &'static str {
    pick(
        "Не удалось сохранить группу",
        "Could not save group",
        "无法保存分组",
    )
}
