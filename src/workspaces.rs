//! User-invoked app sets. Nothing starts on login. A workspace changes only
//! Lunokray notifications and windows that belong to explicitly chosen apps.
mod layout;
mod run;
#[cfg(test)]
mod tests;
mod view;

use crate::{
    apps::{Apps, workspace_catalog as catalog},
    bar::Bar,
    i18n::tr,
    ui::{Event, Kind},
};
use layout::Frame;
pub(crate) use run::{activate, tick};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::Instant,
};
pub(crate) use view::draw;

const SLOT_COUNT: usize = 9;
const MAX_APPS: usize = 48;
const MAX_FRAMES: usize = 128;
const NAME_LENGTH: usize = 40;
const PAGE: usize = 4;
const PICK_PAGE: usize = 7;
const NAME: &str = "space:name";
const FILTER: &str = "space:filter";

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Target {
    Exe(String),
    App(String),
}

impl Target {
    fn valid_exe(path: &str) -> bool {
        let bytes = path.as_bytes();
        let lower = path.to_ascii_lowercase();
        bytes.first().is_some_and(u8::is_ascii_alphabetic)
            && bytes.get(1..3) == Some(b":\\")
            && path.len() <= 4096
            && lower.ends_with(".exe")
            && !path.chars().any(char::is_control)
            && !path[3..].contains([':', '/', '"', '<', '>', '|', '?', '*'])
            && path[3..]
                .split('\\')
                .all(|s| !s.is_empty() && !s.ends_with([' ', '.']))
            && !matches!(
                lower.rsplit('\\').next().unwrap_or(""),
                ".exe"
                    | "applicationframehost.exe"
                    | "dllhost.exe"
                    | "conhost.exe"
                    | "rundll32.exe"
                    | "shellexperiencehost.exe"
                    | "lunokray.exe"
                    | "orbita.exe"
            )
    }
    fn valid_app(s: &str) -> bool {
        !s.is_empty()
            && s.len() <= 256
            && s.split('!').count() <= 2
            && s.split('!').all(|piece| {
                !piece.is_empty()
                    && piece.chars().any(char::is_alphanumeric)
                    && piece
                        .chars()
                        .all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | '{' | '}'))
            })
    }
    pub(crate) fn application(s: &str) -> Option<Self> {
        Self::valid_app(s).then(|| Self::App(s.to_owned()))
    }
    pub(crate) fn executable(s: &str) -> Option<Self> {
        Self::valid_exe(s).then(|| Self::Exe(s.to_owned()))
    }
    fn valid(&self) -> bool {
        match self {
            Self::Exe(s) => Self::valid_exe(s),
            Self::App(s) => Self::valid_app(s),
        }
    }
    pub(crate) fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Exe(a), Self::Exe(b)) | (Self::App(a), Self::App(b)) => {
                a.eq_ignore_ascii_case(b)
            }
            _ => false,
        }
    }
    pub(crate) fn fallback_name(&self) -> String {
        match self {
            Self::Exe(s) => Path::new(s)
                .file_stem()
                .and_then(|n| n.to_str())
                .unwrap_or(s)
                .to_owned(),
            Self::App(s) => s
                .split(['_', '!'])
                .next()
                .unwrap_or(s)
                .rsplit('.')
                .next()
                .unwrap_or(s)
                .to_owned(),
        }
    }
    pub(crate) fn launch(&self) -> String {
        match self {
            Self::Exe(s) => s.clone(),
            Self::App(s) => format!("shell:AppsFolder\\{s}"),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct Member {
    target: Target,
    windows: Vec<Frame>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Space {
    name: String,
    quiet: bool,
    members: Vec<Member>,
}
impl Space {
    fn ready(&self) -> bool {
        self.quiet || !self.members.is_empty()
    }
    fn count(&self) -> usize {
        self.members.iter().map(|m| m.windows.len()).sum()
    }
    fn valid(&self) -> bool {
        self.name.chars().count() <= NAME_LENGTH
            && !self.name.chars().any(char::is_control)
            && self.members.len() <= MAX_APPS
            && self.count() <= MAX_FRAMES
            && self.members.iter().enumerate().all(|(i, m)| {
                m.target.valid()
                    && m.windows.iter().all(Frame::valid)
                    && !self.members[..i]
                        .iter()
                        .any(|other| m.target.same(&other.target))
            })
    }
    fn title(&self, index: usize) -> String {
        if !self.name.is_empty() {
            return self.name.clone();
        }
        match index {
            0 => tr("Работа").into(),
            1 => tr("Игры").into(),
            2 => tr("Учёба").into(),
            3 => tr("Вечер").into(),
            _ => format!("{} {}", tr("Набор"), index + 1),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    version: u8,
    shortcuts: bool,
    spaces: [Space; SLOT_COUNT],
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            version: 1,
            shortcuts: true,
            spaces: Default::default(),
        }
    }
}
impl Profile {
    fn valid(&self) -> bool {
        self.version == 1 && self.spaces.iter().all(Space::valid)
    }
    fn load(dir: &Path) -> io::Result<Self> {
        let path = dir.join("workspaces.json");
        match fs::metadata(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e),
            Ok(info) if info.len() > 4 * 1024 * 1024 => {
                return Err(io::ErrorKind::InvalidData.into());
            }
            Ok(_) => {}
        }
        let profile: Self = serde_json::from_slice(&fs::read(path)?)?;
        if !profile.valid() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(profile)
    }
    fn store(&self, dir: &Path) -> io::Result<()> {
        let bytes = serde_json::to_vec_pretty(self)?;
        if !self.valid() || bytes.len() > 4 * 1024 * 1024 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        fs::create_dir_all(dir)?;
        let tmp = dir.join("workspaces.new");
        fs::write(&tmp, bytes)?;
        fs::rename(tmp, dir.join("workspaces.json"))
    }
}

struct Picker {
    options: Vec<catalog::Choice>,
    selected: Vec<Member>,
    query: String,
    page: usize,
}
impl Picker {
    fn filtered(&self) -> Vec<usize> {
        let q = self.query.trim().to_lowercase();
        self.options
            .iter()
            .enumerate()
            .filter(|(_, c)| q.is_empty() || c.label.to_lowercase().contains(&q))
            .map(|(i, _)| i)
            .collect()
    }
    fn checked(&self, target: &Target) -> Option<usize> {
        self.selected.iter().position(|m| m.target.same(target))
    }
    fn toggle(&mut self, i: usize, original: &Space) -> Result<(), &'static str> {
        let Some(c) = self.options.get(i) else {
            return Ok(());
        };
        if let Some(idx) = self.checked(&c.target) {
            self.selected.remove(idx);
        } else if self.selected.len() >= MAX_APPS {
            return Err("В наборе может быть до 48 приложений");
        } else {
            // Toggling an item twice must not clear its saved geometry.
            let m = original
                .members
                .iter()
                .find(|m| m.target.same(&c.target))
                .cloned()
                .unwrap_or_else(|| Member {
                    target: c.target.clone(),
                    windows: Vec::new(),
                });
            self.selected.push(m);
        }
        Ok(())
    }
}

#[derive(Default)]
enum Mode {
    #[default]
    Detail,
    Rename(String),
    Picker(Picker),
    Replace(Vec<Member>),
    Clear,
}

pub(crate) struct Spaces {
    dir: PathBuf,
    readonly: bool,
    profile: Profile,
    selected: usize,
    active: Option<usize>,
    mode: Mode,
    page: usize,
    pending: Option<run::Pending>,
    recent: Vec<(Target, Instant)>,
    next_icons: Option<Instant>,
}
impl Spaces {
    pub(crate) fn new(dir: &Path, safe: bool) -> Self {
        let loaded = if safe {
            Ok(Profile::default())
        } else {
            Profile::load(dir)
        };
        Self {
            dir: dir.to_owned(),
            readonly: loaded.is_err(),
            profile: loaded.unwrap_or_default(),
            selected: 0,
            active: None,
            mode: Mode::default(),
            page: 0,
            pending: None,
            recent: Vec::new(),
            next_icons: None,
        }
    }
    pub(crate) fn open(&mut self) {
        self.mode = Mode::Detail;
        self.next_icons = None;
        self.page = 0;
        if let Some(active) = self.active {
            self.selected = active;
        }
    }
    pub(crate) fn configured(&self, number: usize) -> bool {
        self.profile.shortcuts
            && (1..=SLOT_COUNT).contains(&number)
            && self.profile.spaces[number - 1].ready()
    }
    pub(crate) fn muted(&self) -> bool {
        self.active.is_some_and(|i| self.profile.spaces[i].quiet)
    }
    fn current(&self) -> &Space {
        &self.profile.spaces[self.selected]
    }
    fn page_count(&self) -> usize {
        match &self.mode {
            Mode::Picker(p) => p.filtered().len().div_ceil(PICK_PAGE),
            _ => self.current().members.len().div_ceil(PAGE),
        }
        .max(1)
    }
    fn step(&mut self, by: isize) {
        let max = self.page_count() - 1;
        let page = match &mut self.mode {
            Mode::Picker(p) => &mut p.page,
            Mode::Detail => &mut self.page,
            _ => return,
        };
        *page = page.saturating_add_signed(by).min(max);
    }
    fn commit(&mut self, profile: Profile, safe: bool) -> Result<(), &'static str> {
        if self.readonly {
            return Err("Не удалось прочитать наборы. Сохранение отключено.");
        }
        if !profile.valid() {
            return Err("Проверьте состав и расположение окон");
        }
        if !safe && profile.store(&self.dir).is_err() {
            return Err("Не удалось сохранить наборы");
        }
        self.profile = profile;
        if self.active.is_some_and(|i| !self.profile.spaces[i].ready()) {
            self.active = None;
            self.pending = None;
        }
        self.mode = Mode::Detail;
        self.step(0);
        Ok(())
    }
}

fn capture(apps: &Apps, existing: Option<&Space>) -> Result<Vec<Member>, &'static str> {
    let mut members = match existing {
        Some(s) => s.members.clone(),
        None => catalog::choices(apps)
            .into_iter()
            .filter(|c| c.running)
            .map(|c| Member {
                target: c.target,
                windows: Vec::new(),
            })
            .collect(),
    };
    let mut found = 0;
    for member in &mut members {
        let (_, keys) = catalog::windows(apps, &member.target);
        let windows: Vec<_> = keys.into_iter().filter_map(layout::capture).collect();
        if !windows.is_empty() {
            found += windows.len();
            member.windows = windows;
        }
    }
    if existing.is_none() {
        members.retain(|m| !m.windows.is_empty())
    }
    if found == 0 {
        return Err("Откройте обычные окна приложений для снимка");
    }
    if members.len() > MAX_APPS
        || members.iter().map(|m| m.windows.len()).sum::<usize>() > MAX_FRAMES
    {
        return Err("Для снимка выберите до 48 приложений и 128 окон");
    }
    Ok(members)
}

fn reset_editor(bar: &mut Bar) {
    bar.editor.reset();
    bar.spaces.mode = Mode::Detail;
}

fn save(bar: &mut Bar, profile: Profile) -> Result<(), &'static str> {
    let old_muted = bar.spaces.muted();
    let changed = profile.spaces[bar.spaces.selected].members != bar.spaces.current().members;
    bar.spaces.commit(profile, bar.safe)?;
    reset_editor(bar);
    if changed && bar.spaces.active == Some(bar.spaces.selected) {
        bar.spaces.pending = None;
    }
    bar.planner.workspace_muted = bar.spaces.muted();
    if old_muted != bar.spaces.muted() {
        bar.dirty_page()
    }
    Ok(())
}

pub(crate) fn key(bar: &mut Bar, k: u32) -> bool {
    let id = match (&bar.spaces.mode, k) {
        (Mode::Detail, _) => return false,
        (_, 27) => "space:cancel",
        (Mode::Rename(_) | Mode::Picker(_), 13) => "space:ok",
        _ => return false,
    };
    command(bar, id);
    true
}

pub(crate) fn event(bar: &mut Bar, e: &Event) -> bool {
    if !e.id.starts_with("space:") {
        return false;
    }
    match &e.kind {
        Kind::Change(text) if e.id == NAME => {
            if let Mode::Rename(name) = &mut bar.spaces.mode {
                *name = text
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(NAME_LENGTH)
                    .collect()
            }
        }
        Kind::Change(text) if e.id == FILTER => {
            if let Mode::Picker(p) = &mut bar.spaces.mode {
                p.query = text.chars().filter(|c| !c.is_control()).take(100).collect();
                p.page = 0
            }
        }
        Kind::Wheel(delta) => bar.spaces.step(-delta.signum() as isize),
        Kind::Click => command(bar, &e.id),
        _ => return true,
    }
    bar.dirty_page();
    true
}

fn command(bar: &mut Bar, id: &str) {
    if let Err(message) = click(bar, id) {
        bar.toast(message)
    }
    bar.dirty_page()
}

fn click(bar: &mut Bar, id: &str) -> Result<(), &'static str> {
    use Mode::*;
    let Some(action) = id.strip_prefix("space:") else {
        return Ok(());
    };
    let index = |prefix: &str| action.strip_prefix(prefix)?.parse::<usize>().ok();
    let i = bar.spaces.selected;
    match action {
        "cancel" => reset_editor(bar),
        "prev" => bar.spaces.step(-1),
        "next" => bar.spaces.step(1),
        "stop" => {
            bar.spaces.active = None;
            bar.spaces.pending = None;
            bar.planner.workspace_muted = false;
            reset_editor(bar);
            bar.toast("Набор отключён. Окна остались открыты.");
        }
        "run" => activate(bar, i + 1),
        "rename" => {
            bar.spaces.mode = Rename(bar.spaces.current().name.clone());
            bar.set_focus(NAME.into());
        }
        "add" | "setup" => {
            let mut options = catalog::choices(&bar.apps);
            options.sort_by_key(|c| !c.pinned);
            bar.spaces.mode = Picker(self::Picker {
                options,
                selected: bar.spaces.current().members.clone(),
                query: String::new(),
                page: 0,
            });
            bar.set_focus(FILTER.into());
        }
        "snapshot" => {
            if bar.safe {
                return Err("Снимок недоступен в режиме проверки");
            }
            let members = capture(&bar.apps, None)?;
            bar.spaces.mode = Replace(members);
        }
        "clear" => bar.spaces.mode = Clear,
        _ if index("slot:").is_some_and(|n| n < SLOT_COUNT) => {
            reset_editor(bar);
            bar.spaces.selected = index("slot:").unwrap_or(0);
            bar.spaces.page = 0;
        }
        _ if index("pick:").is_some() => {
            let n = index("pick:").unwrap_or(usize::MAX);
            let spaces = &mut bar.spaces;
            if let Picker(p) = &mut spaces.mode {
                p.toggle(n, &spaces.profile.spaces[i])?;
            }
        }
        _ => {
            let mut profile = bar.spaces.profile.clone();
            let slot = &mut profile.spaces[i];
            let mut notice = None;
            match action {
                "ok" => match &bar.spaces.mode {
                    Rename(s) => slot.name = s.trim().to_owned(),
                    Picker(p) => slot.members = p.selected.clone(),
                    Clear => *slot = Space::default(),
                    Replace(members) => {
                        slot.members = members.clone();
                        notice = Some("Состав и позиции окон сохранены");
                    }
                    Detail => return Ok(()),
                },
                "hotkeys" => profile.shortcuts = !profile.shortcuts,
                "quiet" => slot.quiet = !slot.quiet,
                "layout" => {
                    if bar.safe {
                        return Err("Снимок недоступен в режиме проверки");
                    }
                    if slot.members.is_empty() {
                        return Err("Сначала выберите приложения");
                    }
                    slot.members = capture(&bar.apps, Some(slot))?;
                    notice = Some("Позиции открытых окон сохранены");
                }
                _ if index("remove:").is_some_and(|n| n < slot.members.len()) => {
                    slot.members.remove(index("remove:").unwrap_or_default());
                }
                _ if index("forget:").is_some_and(|n| n < slot.members.len()) => slot.members
                    [index("forget:").unwrap_or_default()]
                .windows
                .clear(),
                _ => return Ok(()),
            }
            save(bar, profile)?;
            if let Some(s) = notice {
                bar.toast(s)
            }
        }
    }
    Ok(())
}
