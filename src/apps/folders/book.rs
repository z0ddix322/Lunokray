//! Separate, bounded local store. Each member reuses the same validated
//! shortcut rules as an ordinary pin. Never save a window title, PID or HWND.
use super::{App, HashSet, Path, Pin, pick, stable};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Read, Write};

const MAX_GROUPS: usize = 64;
const MAX_ALL: usize = 256;
const MAX_BYTES: usize = 1024 * 1024;
pub(super) const MAX_MEMBERS: usize = 64;
pub(super) const MAX_NAME: usize = 40;

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
pub(super) struct Folder {
    pub(super) id: u64,
    pub(super) name: String,
    #[serde(default)]
    pub(super) popup: bool,
    #[serde(default)]
    pub(super) anchor: usize,
    pub(super) members: Vec<Pin>,
}
impl Folder {
    pub(super) fn replace_members(&mut self, members: Vec<Pin>) {
        let key = self.members[self.anchor].group_key();
        self.anchor = members
            .iter()
            .position(|m| m.group_key() == key)
            .unwrap_or(0);
        self.members = members;
    }
    pub(super) fn title(&self) -> String {
        if self.name.is_empty() {
            format!("{} {}", pick("Группа", "Group", "分组"), self.id)
        } else {
            self.name.clone()
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
pub(super) struct Book {
    next_id: u64,
    pub(super) groups: Vec<Folder>,
}

impl Default for Book {
    fn default() -> Self {
        Self {
            next_id: 1,
            groups: vec![],
        }
    }
}

impl Book {
    pub(super) fn read(profile: &Path) -> Option<Self> {
        if profile.as_os_str().is_empty() {
            return Some(Self::default());
        }
        let path = profile.with_file_name("app-groups.json");
        let file = match fs::File::open(&path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(Self::default()),
            _ => return None,
        };
        let mut bytes = vec![];
        file.take(MAX_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() > MAX_BYTES {
            return None;
        }
        let parsed: Book =
            serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes))
                .ok()?;
        parsed.valid().then_some(parsed)
    }
    pub(super) fn write(&self, profile: &Path, previous: &Self) -> bool {
        if profile.as_os_str().is_empty()
            || !self.valid()
            || Book::read(profile).as_ref() != Some(previous)
        {
            return false;
        }
        let path = profile.with_file_name("app-groups.json");
        if let Some(parent) = path.parent()
            && fs::create_dir_all(parent).is_err()
        {
            return false;
        }
        let Ok(bytes) = serde_json::to_vec_pretty(self) else {
            return false;
        };
        if bytes.len() > MAX_BYTES {
            return false;
        }
        let tmp = path.with_extension(format!("json.{}.new", std::process::id()));
        let Ok(mut file) = fs::File::create_new(&tmp) else {
            return false;
        };
        let result = file.write_all(&bytes).and_then(|_| file.sync_all());
        drop(file);
        if result.and_then(|_| fs::rename(&tmp, &path)).is_err() {
            let _ = fs::remove_file(tmp);
            return false;
        }
        true
    }
    pub(super) fn valid(&self) -> bool {
        let mut folder_ids = HashSet::new();
        let mut keys = HashSet::new();
        self.next_id > 0
            && self.groups.len() <= MAX_GROUPS
            && self.groups.iter().all(|folder| {
                folder.id > 0
                    && folder.id < self.next_id
                    && folder_ids.insert(folder.id)
                    && folder.name.chars().count() <= MAX_NAME
                    && !folder.name.chars().any(char::is_control)
                    && folder.anchor < folder.members.len()
                    && (2..=MAX_MEMBERS).contains(&folder.members.len())
                    && folder
                        .members
                        .iter()
                        .all(|p| p.group_valid() && keys.insert(p.group_key()))
                    && keys.len() <= MAX_ALL
            })
    }
    pub(super) fn find(&self, id: u64) -> Option<&Folder> {
        self.groups.iter().find(|f| f.id == id)
    }
    pub(super) fn find_mut(&mut self, id: u64) -> Option<&mut Folder> {
        self.groups.iter_mut().find(|f| f.id == id)
    }
    pub(super) fn create(&mut self, name: String, popup: bool, members: Vec<Pin>) -> bool {
        let id = self.next_id;
        let Some(next) = id.checked_add(1) else {
            return false;
        };
        if self.groups.len() >= MAX_GROUPS || !(2..=MAX_MEMBERS).contains(&members.len()) {
            return false;
        }
        self.next_id = next;
        self.groups.push(Folder {
            id,
            name,
            popup,
            anchor: 0,
            members,
        });
        true
    }
    pub(super) fn add(&mut self, id: u64, app: &App) -> bool {
        let Some(folder) = self.find_mut(id) else {
            return false;
        };
        if !stable(app)
            || folder.members.len() >= MAX_MEMBERS
            || folder.members.iter().any(|m| m.group_key() == app.key)
        {
            return false;
        }
        folder.members.push(Pin::from_app(app));
        true
    }
    pub(super) fn detach(&mut self, id: u64, app: &App) -> bool {
        let Some(folder) = self.find_mut(id) else {
            return false;
        };
        let Some(index) = folder.members.iter().position(|p| p.group_key() == app.key) else {
            return false;
        };
        folder.members.remove(index);
        if index <= folder.anchor {
            folder.anchor = folder.anchor.saturating_sub(1);
        }
        if folder.members.len() < 2 {
            self.groups.retain(|f| f.id != id);
        }
        true
    }
}
