//! Screens live inside the application's regular context-menu window. The
//! editor is a draft. Closing it or pressing Esc never changes the profile.
use super::*;
use crate::apps::{alternative, normalize, rank, suffix};
use book::MAX_NAME;
mod view;

const PAGE: usize = 6;
const COLS: usize = 4;
const GRID_PAGE: usize = COLS * 3;
const NAME: &str = "a:folder:name";
const FIND: &str = "a:folder:find";
const PREV: &str = "a:folder:prev";
const NEXT: &str = "a:folder:next";
const WIDTH: f32 = 352.;
const HEIGHT: f32 = 458.;
const ROW: f32 = 76.;

struct Choice {
    label: String,
    pin: Pin,
    app: Option<App>,
}
pub(super) struct Draft {
    id: Option<u64>,
    name: String,
    popup: bool,
    rows: Vec<Choice>,
    chosen: Vec<usize>,
    filtered: Vec<usize>,
    page: usize,
    query: String,
    confirm: bool,
}

impl Draft {
    fn new(apps: &Apps, id: Option<u64>, seed: Option<App>) -> Option<Self> {
        let group = match id {
            Some(id) => Some(apps.folders.book.find(id)?),
            None => None,
        };
        let mut rows = vec![];
        let mut seen = HashSet::new();
        if let Some(folder) = group {
            for pin in &folder.members {
                let key = pin.group_key();
                let app = apps
                    .groups
                    .iter()
                    .find(|g| g.app.key == key)
                    .map(|g| g.app.clone());
                let label = app.as_ref().map_or_else(
                    || {
                        if pin.group_label().is_empty() {
                            pick("Недоступно", "Unavailable", "不可用").into()
                        } else {
                            pin.group_label().to_owned()
                        }
                    },
                    |a| apps.label(a),
                );
                seen.insert(key);
                rows.push(Choice {
                    pin: pin.clone(),
                    app,
                    label,
                });
            }
        } else {
            let app = seed?;
            if !stable(&app) || apps.folders.owner(&app).is_some() {
                return None;
            }
            seen.insert(app.key.clone());
            rows.push(Choice {
                pin: Pin::from_app(&app),
                label: apps.label(&app),
                app: Some(app),
            });
        }
        let chosen = (0..rows.len()).collect();
        for app in apps.groups.iter().map(|g| &g.app).chain(&apps.library) {
            if stable(app) && apps.folders.owner(app).is_none() && seen.insert(app.key.clone()) {
                rows.push(Choice {
                    pin: Pin::from_app(app),
                    label: apps.label(app),
                    app: Some(app.clone()),
                });
            }
        }
        let filtered = (0..rows.len()).collect();
        Some(Self {
            id,
            name: group.map_or_else(String::new, |g| g.name.clone()),
            popup: group.is_some_and(|g| g.popup),
            rows,
            chosen,
            filtered,
            page: 0,
            query: String::new(),
            confirm: false,
        })
    }

    fn set_query(&mut self, text: String) {
        self.page = 0;
        self.query = text;
        let q = normalize(&self.query);
        if q.is_empty() {
            self.filtered = (0..self.rows.len()).collect();
            return;
        }
        let alt = alternative(&q);
        let mut hits: Vec<_> = self
            .rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| {
                let score = rank(&row.label, &q, &alt);
                (score < 100).then_some((score, i))
            })
            .collect();
        hits.sort_unstable();
        self.filtered = hits.into_iter().map(|(_, index)| index).collect();
    }
    fn visible(&self) -> impl Iterator<Item = usize> + '_ {
        self.filtered
            .iter()
            .skip(self.page * PAGE)
            .take(PAGE)
            .copied()
    }
    fn can_save(&self) -> bool {
        (2..=MAX_MEMBERS).contains(&self.chosen.len())
    }
    fn commit(&self, mut book: Book) -> Option<Book> {
        if self.confirm {
            let id = self.id?;
            book.find(id)?;
            book.groups.retain(|group| group.id != id);
        } else {
            if !self.can_save() {
                return None;
            }
            let members = self
                .chosen
                .iter()
                .map(|&i| self.rows[i].pin.clone())
                .collect();
            let name = self.name.trim().to_owned();
            if let Some(id) = self.id {
                let folder = book.find_mut(id)?;
                folder.name = name;
                folder.replace_members(members);
                folder.popup = self.popup;
            } else if !book.create(name, self.popup, members) {
                return None;
            }
        }
        Some(book)
    }
    fn event(&mut self, e: &Event) -> Intent {
        let id = e.id.as_str();
        if self.confirm {
            match (id, &e.kind) {
                ("a:folder:confirm", Kind::Click) => return Intent::Save,
                ("a:folder:cancel", Kind::Click) | (_, Kind::Key(27, _, _)) => self.confirm = false,
                _ => {}
            }
            return Intent::Refresh;
        }
        if let Some(delta) = page_change(e) {
            move_page(&mut self.page, self.filtered.len(), PAGE, delta);
            return Intent::Refresh;
        }
        if let Kind::Change(text) = &e.kind {
            let limit = if id == NAME { MAX_NAME } else { 96 };
            let value: String = text
                .chars()
                .filter(|c| !c.is_control())
                .take(limit)
                .collect();
            let end = value.len();
            match id {
                NAME => self.name = value,
                FIND => self.set_query(value),
                _ => return Intent::Refresh,
            }
            return if e.x as usize > end {
                Intent::Caret(end)
            } else {
                Intent::Refresh
            };
        }
        if let Kind::Key(k, ctrl, _) = e.kind {
            return match k {
                13 if self.can_save() => Intent::Save,
                27 => Intent::Close,
                70 if ctrl => Intent::Focus(FIND),
                78 if ctrl => Intent::Focus(NAME),
                _ => Intent::Refresh,
            };
        }
        if e.kind != Kind::Click {
            return Intent::Refresh;
        }
        if let Some(index) = suffix(id, "a:folder:check:") {
            if !self.visible().any(|i| i == index) {
                return Intent::Refresh;
            }
            if let Some(at) = self.chosen.iter().position(|&i| i == index) {
                self.chosen.remove(at);
            } else if self.chosen.len() < MAX_MEMBERS {
                self.chosen.push(index);
            } else {
                return Intent::Full;
            }
        } else {
            match id {
                "a:folder:save" if self.can_save() => return Intent::Save,
                "a:folder:cancel" => return Intent::Close,
                "a:folder:dissolve" if self.id.is_some() => self.confirm = true,
                "a:folder:inline" => self.popup = false,
                "a:folder:popup" => self.popup = true,
                "a:folder:clear" => {
                    self.set_query(String::new());
                    return Intent::Focus(FIND);
                }
                _ => {}
            }
        }
        Intent::Refresh
    }
}

pub(super) struct Grid {
    id: u64,
    apps: Vec<App>,
    page: usize,
    cursor: Option<usize>,
}
impl Grid {
    fn visible(&self) -> impl Iterator<Item = &App> {
        self.apps.iter().skip(self.page * GRID_PAGE).take(GRID_PAGE)
    }
    fn event(&mut self, e: &Event) -> Intent {
        if let Some(delta) = page_change(e) {
            move_page(&mut self.page, self.apps.len(), GRID_PAGE, delta);
            self.cursor = None;
        } else if let Kind::Key(key, _, shift) = e.kind {
            let mut cursor = self.cursor.unwrap_or(self.page * GRID_PAGE);
            let last = self.apps.len().saturating_sub(1);
            match key {
                27 => return Intent::Close,
                13 => return Intent::Open(app_token(&self.apps[cursor]), Kind::Click),
                0x5d => return Intent::Open(app_token(&self.apps[cursor]), Kind::Right),
                0x79 if shift => return Intent::Open(app_token(&self.apps[cursor]), Kind::Right),
                0x25 => cursor = cursor.saturating_sub(1),
                0x27 => cursor = (cursor + 1).min(last),
                0x26 => cursor = cursor.saturating_sub(COLS),
                0x28 => cursor = (cursor + COLS).min(last),
                0x24 => cursor = 0,
                0x23 => cursor = last,
                _ => return Intent::Refresh,
            }
            self.cursor = Some(cursor);
            self.page = cursor / GRID_PAGE;
        } else if e.id == "a:folder:edit" && e.kind == Kind::Click {
            return Intent::Edit(self.id);
        } else if let Some(token) =
            e.id.strip_prefix("a:folder:open:")
                .and_then(|s| s.parse().ok())
            && self.visible().any(|app| app_token(app) == token)
        {
            return Intent::Open(token, e.kind.clone());
        }
        Intent::Refresh
    }
}

fn page_change(e: &Event) -> Option<i32> {
    match (e.id.as_str(), &e.kind) {
        (NEXT, Kind::Click) | (_, Kind::Key(34, _, _)) => Some(1),
        (PREV, Kind::Click) | (_, Kind::Key(33, _, _)) => Some(-1),
        (_, Kind::Wheel(delta)) => Some(-delta.signum()),
        _ => None,
    }
}

fn move_page(page: &mut usize, length: usize, capacity: usize, delta: i32) {
    let count = length.div_ceil(capacity).max(1);
    *page = (*page as i32 + delta).clamp(0, count as i32 - 1) as usize;
}

enum Intent {
    Save,
    Edit(u64),
    Open(u64, Kind),
    Focus(&'static str),
    Caret(usize),
    Close,
    Full,
    Refresh,
}

pub(super) enum Panel {
    Grid(Grid),
    Edit(Box<Draft>),
}

impl Folders {
    pub(in crate::apps) fn panel_size(&self) -> Option<(f32, f32)> {
        let height = match self.panel.as_ref()? {
            Panel::Edit(_) => HEIGHT,
            Panel::Grid(grid) => {
                let rows = grid.apps.len().min(GRID_PAGE).div_ceil(COLS);
                48. + ROW * rows as f32 + if grid.apps.len() > GRID_PAGE { 34. } else { 0. }
            }
        };
        Some((WIDTH, height))
    }
}
impl Apps {
    fn show_folder_panel(&mut self, panel: Panel) -> Vec<Cmd> {
        self.menu = Menu::default();
        self.folders.panel = Some(panel);
        vec![Cmd::Open("appmenu")]
    }
    pub(super) fn edit_folder(&mut self, id: Option<u64>, app: Option<App>) -> Vec<Cmd> {
        let Some(draft) = Draft::new(self, id, app) else {
            return vec![Cmd::Close];
        };
        self.show_folder_panel(Panel::Edit(Box::new(draft)))
    }
    pub(super) fn open_folder_popup(&mut self, id: u64) -> Vec<Cmd> {
        let apps: Vec<_> = self.members(id).map(|(_, g)| g.app.clone()).collect();
        if apps.is_empty() {
            return self.edit_folder(Some(id), None);
        }
        self.show_folder_panel(Panel::Grid(Grid {
            id,
            apps,
            page: 0,
            cursor: None,
        }))
    }
    pub(super) fn folder_panel_event(&mut self, e: &Event) -> Vec<Cmd> {
        if e.id == "a:esc" && e.kind == Kind::Click {
            return vec![Cmd::Close];
        }
        let action = match self.folders.panel.as_mut() {
            Some(Panel::Edit(d)) => d.event(e),
            Some(Panel::Grid(p)) => p.event(e),
            None => return vec![],
        };
        match action {
            Intent::Save => {
                let Some(Panel::Edit(draft)) = self.folders.panel.as_ref() else {
                    return vec![];
                };
                let Some(next) = draft.commit(self.folders.book.clone()) else {
                    return vec![];
                };
                let ok = self.store_folders(next);
                self.folder_saved(ok)
            }
            Intent::Open(token, kind) => {
                let Some(Panel::Grid(grid)) = self.folders.panel.as_ref() else {
                    return vec![];
                };
                let Some(app) = self
                    .members(grid.id)
                    .find(|(_, g)| app_token(&g.app) == token)
                    .map(|(_, g)| g.app.clone())
                else {
                    return vec![Cmd::Close];
                };
                match kind {
                    Kind::Click => self.click_or_cycle(&app),
                    Kind::Middle => self.launch(&app.launch),
                    Kind::Right => self.menu_for(&app, false),
                    _ => vec![],
                }
            }
            Intent::Edit(id) => self.edit_folder(Some(id), None),
            Intent::Focus(field) => vec![Cmd::Focus(field.into())],
            Intent::Caret(position) => vec![Cmd::Caret(position)],
            Intent::Close => vec![Cmd::Close],
            Intent::Refresh => vec![Cmd::Refresh],
            Intent::Full => vec![Cmd::Toast(
                pick(
                    "В группе может быть до 64 приложений",
                    "A group holds up to 64 apps",
                    "每个分组最多可包含 64 个应用",
                )
                .into(),
            )],
        }
    }
    pub(in crate::apps) fn draw_folder_panel(&mut self, ui: &mut Ui) -> bool {
        let Some(panel) = &self.folders.panel else {
            return false;
        };
        ui.hit("a:folder:bg", 0., 0., ui.width, ui.height, "");
        match panel {
            Panel::Grid(p) => {
                for app in p.visible() {
                    Self::request(&self.workers, &mut self.images, app);
                }
                self.paint_grid(ui, p);
            }
            Panel::Edit(draft) => {
                for i in draft.visible() {
                    if let Some(app) = &draft.rows[i].app {
                        Self::request(&self.workers, &mut self.images, app);
                    }
                }
                self.paint_draft(ui, draft);
            }
        }
        true
    }
}
