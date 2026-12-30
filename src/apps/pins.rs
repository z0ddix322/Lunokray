//! Windows and the dock own separate lists. Compare consecutive Windows
//! snapshots, so an explicit local unpin survives a catalog refresh and
//! changes made in Explorer while the panel was closed are still picked up.
use super::*;

const LIMIT: usize = 128;
const MAX_PROFILE: u64 = 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Pin {
    #[serde(alias = "id")]
    id: String,
    #[serde(default, alias = "exe", skip_serializing_if = "Option::is_none")]
    exe: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    link: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    title: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Book {
    items: Vec<Pin>,
    windows: Option<Vec<String>>,
    #[serde(skip)]
    invalid: bool,
}

impl Book {
    pub(super) fn read(path: &Path) -> Self {
        let bytes = match fs::metadata(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Self::default(),
            Ok(m) if m.len() <= MAX_PROFILE => fs::read(path).ok(),
            _ => None,
        };
        let parsed = bytes.and_then(|data| {
            let bytes = data.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&data);
            serde_json::from_slice::<Self>(bytes).ok().or_else(|| {
                serde_json::from_slice::<Vec<Pin>>(bytes)
                    .ok()
                    .map(|items| Self {
                        items,
                        ..Default::default()
                    })
            })
        });
        parsed
            .filter(|b| {
                b.items.len() <= LIMIT && b.windows.as_ref().is_none_or(|v| v.len() <= 4096)
            })
            .unwrap_or_else(|| Self {
                invalid: true,
                ..Default::default()
            })
    }

    fn write(&self, path: &Path) -> bool {
        use std::io::Write;
        if self.invalid || self.items.len() > LIMIT || path.as_os_str().is_empty() {
            return false;
        }
        let Ok(bytes) = serde_json::to_vec_pretty(self) else {
            return false;
        };
        if bytes.len() as u64 > MAX_PROFILE {
            return false;
        }
        let tmp = path.with_extension(format!("json.{}.new", std::process::id()));
        if let Some(dir) = path.parent()
            && fs::create_dir_all(dir).is_err()
        {
            return false;
        }
        let Ok(mut f) = fs::File::create_new(&tmp) else {
            return false;
        };
        let wrote = f.write_all(&bytes);
        drop(f);
        if wrote.and_then(|_| fs::rename(&tmp, path)).is_err() {
            let _ = fs::remove_file(tmp);
            return false;
        }
        true
    }

    fn contains(&self, key: &str) -> bool {
        self.items.iter().any(|p| p.id.to_lowercase() == key)
    }

    fn upgrade_legacy_paths(&mut self, catalog: &[App]) {
        // An older profile sometimes retained only the executable path.
        // Resolve it before computing changes, preserving explicit profile
        // shortcuts and apps with multiple identities on the same host.
        let mut seen = HashSet::new();
        self.items.retain_mut(|p| {
            if p.exe
                .as_deref()
                .is_none_or(|exe| exe.eq_ignore_ascii_case(&p.id))
                && p.link.is_none()
                && is_exe(&p.id)
                && let Some(a) = unambiguous(catalog, &p.id)
                && !a.model.is_empty()
            {
                p.id.clone_from(&a.model);
                p.exe = Some(a.exe.clone());
            }
            seen.insert(p.id.to_lowercase())
        });
    }

    fn reconcile(&mut self, imported: &[App], complete: bool) -> Vec<App> {
        let mut current: Vec<_> = imported.iter().map(|a| a.key.clone()).collect();
        current.sort_unstable();
        current.dedup();
        let before = self.windows.as_deref().unwrap_or_default();
        if complete {
            self.items.retain(|p| {
                let key = p.id.to_lowercase();
                !before.contains(&key) || current.contains(&key)
            });
        }
        let mut additions = vec![];
        // If a taskbar snapshot is temporarily incomplete we can still accept
        // new shortcuts. Never infer a removal from an inaccessible folder.
        let mut next = if complete {
            Vec::new()
        } else {
            before.to_vec()
        };
        for app in imported {
            let key = &app.key;
            let known = self.contains(key);
            if !known && !before.contains(key) {
                if self.items.len() >= LIMIT {
                    continue;
                }
                let mut pin = Pin::from_app(app);
                // Explorer owns the link. Match via the actual native list on
                // refresh, not a stale link copied into the program's profile.
                pin.link = None;
                self.items.push(pin);
                additions.push(app.clone());
            }
            next.push(key.clone());
        }
        next.sort_unstable();
        next.dedup();
        if complete || !next.is_empty() || self.windows.is_some() {
            self.windows = Some(next);
        }
        additions
    }
}

impl Pin {
    pub(super) fn group_key(&self) -> String {
        self.id.to_lowercase()
    }

    pub(super) fn group_label(&self) -> &str {
        self.title.as_deref().unwrap_or_default()
    }

    pub(super) fn group_valid(&self) -> bool {
        !self.id.is_empty()
            && self.id.len() <= 32768
            && !self.id.contains(['\0', '"'])
            && !self.id.starts_with("pid-")
            && !self.group_label().contains(['\0', '\n', '\r'])
    }

    pub(super) fn from_app(a: &App) -> Self {
        let keep = shortcuts::allowed_link(&a.launch);
        Self {
            id: a.id().to_owned(),
            exe: is_exe(&a.exe).then(|| a.exe.clone()),
            link: keep.then(|| a.launch.clone()),
            title: (!a.name.is_empty()).then(|| a.name.clone()),
        }
    }

    pub(super) fn restore(&self, catalog: &[App], imported: &[App], profile: &Path) -> Option<App> {
        let key = self.id.to_lowercase();
        if key.is_empty() || key.contains(['\0', '"']) {
            return None;
        }
        let exe = self
            .exe
            .as_deref()
            .filter(|s| is_exe(s))
            .unwrap_or_default();
        let name = self.title.as_deref().filter(|name| !name.is_empty());
        let build = |launch: &str| {
            let model = if key == exe.to_lowercase() || key == launch.to_lowercase() {
                String::new()
            } else {
                self.id.clone()
            };
            App::new(
                name.map(str::to_owned)
                    .unwrap_or_else(|| friendly(stem(launch))),
                launch.into(),
                exe.into(),
                model,
            )
        };
        // A deliberately dropped shortcut can carry a profile or launcher
        // arguments. Keep that shortcut in preference to a generic EXE.
        if let Some(link) = self.link.as_deref()
            && shortcuts::allowed_link(link)
            && !profile.as_os_str().is_empty()
            && Path::new(link)
                .parent()
                .is_some_and(|p| p == profile.with_file_name("Shortcuts"))
            && Path::new(link).is_file()
        {
            return Some(build(link));
        }
        if let Some(app) = imported.iter().chain(catalog).find(|a| a.key == key) {
            return Some(app.clone());
        }
        // Never reinterpret a missing shortcut with arguments as a raw command.
        if self.link.is_some() {
            return None;
        }
        if !exe.is_empty() && (key == exe.to_lowercase() || Path::new(exe).is_file()) {
            return Some(build(exe));
        }
        None
    }
}

/// A shared executable (e.g. a web app host) cannot identify a shortcut.
pub(super) fn unambiguous<'a>(apps: &'a [App], exe: &str) -> Option<&'a App> {
    if exe.is_empty() {
        return None;
    }
    let mut found = apps.iter().filter(|a| a.exe.eq_ignore_ascii_case(exe));
    let first = found.next()?;
    found.all(|a| a.key == first.key).then_some(first)
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Insert {
    at: usize,
    before: Option<u64>,
}

impl Apps {
    fn restore_book(&mut self) {
        let mut seen = HashSet::new();
        self.pins = self
            .book
            .items
            .iter()
            .filter_map(|p| p.restore(&self.catalog, &self.imported, &self.profile))
            .filter(|a| seen.insert(a.key.clone()))
            .collect();
    }
    pub(super) fn sync_pins(&mut self) {
        let mut next = self.book.clone();
        let first = next.windows.is_none();
        if first {
            next.upgrade_legacy_paths(&self.catalog);
        }
        let added = next.reconcile(&self.imported, self.native_complete);
        if next != self.book
            && self.interactive
            && !self.profile.as_os_str().is_empty()
            && !next.write(&self.profile)
        {
            self.pin_notice = Some("Не удалось обновить список закреплений".into());
        }
        self.book = next;
        self.restore_book();
        if self.book.windows.is_none()
            && self.book.items.is_empty()
            && let Some(a) = self
                .catalog
                .iter()
                .find(|a| a.exe.eq_ignore_ascii_case(&explorer()))
        {
            self.pins.push(a.clone());
        }
        if !added.is_empty() && self.interactive && !self.profile.as_os_str().is_empty() {
            // With a saved layout a new pin could otherwise land in overflow.
            let place = self.place(self.default_insert());
            if !first || !self.groups.is_empty() || !self.arrangement_is_empty() {
                self.rebuild(true);
                let new: Vec<_> = added
                    .iter()
                    .filter(|a| !self.on_strip(&a.key))
                    .cloned()
                    .collect();
                if !new.is_empty() && !self.place_pins(place, &new) {
                    self.pin_notice =
                        Some("Значок добавлен, но позицию сохранить не удалось".into());
                }
            }
        }
    }
    fn on_strip(&self, key: &str) -> bool {
        self.groups
            .iter()
            .take(self.visible_groups())
            .any(|g| g.app.key == key)
    }
    pub(crate) fn pin_status(&self) -> (usize, usize, bool) {
        (self.pins.len(), self.imported.len(), self.native_complete)
    }
    pub(crate) fn take_pin_notice(&mut self) -> Option<String> {
        self.pin_notice.take()
    }
    fn default_insert(&self) -> usize {
        self.groups
            .iter()
            .rposition(|g| self.pinned(&g.app))
            .map_or(0, |i| i + 1)
            .min(self.visible_groups())
    }
    fn place(&self, at: usize) -> Insert {
        Insert {
            at,
            before: self.groups.get(at).map(|g| app_token(&g.app)),
        }
    }
    pub(crate) fn request_pin(&mut self, at: usize, sources: Vec<String>) {
        if !self.interactive || sources.is_empty() || sources.len() > 32 {
            return;
        }
        if self
            .workers
            .refresh
            .send(CatalogRequest::Drop(self.place(at), sources))
            .is_err()
        {
            self.pin_notice = Some("Служба ярлыков недоступна".into());
        }
    }
    pub(super) fn unpin(&mut self, app: &App) -> bool {
        let mut next = self.book.clone();
        next.items.retain(|p| p.id.to_lowercase() != app.key);
        if !self.interactive || !next.write(&self.profile) {
            return false;
        }
        self.book = next;
        self.pins.retain(|a| a.key != app.key);
        self.rebuild(true);
        true
    }
    pub(super) fn pin_here(&mut self, app: App) -> String {
        let at = self
            .groups
            .iter()
            .position(|g| g.app.key == app.key)
            .filter(|i| *i < self.visible_groups())
            .unwrap_or_else(|| self.default_insert());
        self.insert_pins(self.place(at), vec![app], 1)
    }
    pub(super) fn pin_from_launcher(&mut self, app: App, at: usize) -> String {
        self.insert_pins(self.place(at), vec![app], 1)
    }
    pub(super) fn insert_pins(&mut self, place: Insert, apps: Vec<App>, total: usize) -> String {
        let mut seen = HashSet::new();
        let apps: Vec<_> = apps
            .into_iter()
            .filter(|a| a.can_launch() && seen.insert(a.key.clone()))
            .collect();
        if apps.is_empty() {
            return "Перетащите приложение или ярлык программы".into();
        }
        let mut next = self.book.clone();
        let mut changes = 0;
        for app in &apps {
            let pin = Pin::from_app(app);
            if let Some(old) = next
                .items
                .iter_mut()
                .find(|p| p.id.to_lowercase() == app.key)
            {
                // A plain EXE dropped over an existing shortcut must not
                // discard its profile arguments or custom icon.
                if pin.link.is_some() && pin != *old {
                    *old = pin;
                    changes += 1;
                }
            } else {
                if next.items.len() >= LIMIT {
                    return "Достигнут предел закреплённых приложений".into();
                }
                next.items.push(pin);
                changes += 1;
            }
        }
        if !self.interactive && !self.profile.as_os_str().is_empty() {
            return "Режим просмотра".into();
        }
        if self.interactive && !next.write(&self.profile) {
            return "Не удалось сохранить закрепление".into();
        }
        self.book = next;
        for app in &apps {
            if let Some(existing) = self.pins.iter_mut().find(|a| a.key == app.key) {
                if shortcuts::allowed_link(&app.launch) {
                    existing.clone_from(app);
                }
            } else {
                self.pins.push(app.clone());
            }
        }
        self.rebuild(true);
        if !self.place_pins(place, &apps) {
            return "Закреплено, но позицию сохранить не удалось".into();
        }
        if apps.len() < total || apps.len() > 1 {
            crate::i18n::pick(
                format!("Закреплено {} из {total}", apps.len()),
                format!("Pinned {} of {total}", apps.len()),
                format!("已固定 {} 项，共 {total} 项", apps.len()),
            )
        } else if changes > 0 {
            "Закреплено на панели".into()
        } else {
            "Значок перемещён".into()
        }
    }

    fn place_pins(&mut self, place: Insert, apps: &[App]) -> bool {
        // Dropping a member from the launcher moves its folder as one unit.
        // Moving only the member silently snaps it back to its saved anchor.
        let mut selected = Vec::new();
        let mut folders = HashSet::new();
        for app in apps {
            if let Some(id) = self.folders.owner(app) {
                if folders.insert(id) {
                    selected.extend(
                        self.groups
                            .iter()
                            .filter(|g| self.folders.owner(&g.app) == Some(id))
                            .map(|g| app_token(&g.app)),
                    );
                }
            } else {
                selected.push(app_token(app));
            }
        }
        let mut ids: Vec<_> = self.groups.iter().map(|g| app_token(&g.app)).collect();
        let pivot = place
            .before
            .and_then(|id| ids.iter().position(|i| *i == id))
            .unwrap_or(place.at.min(ids.len()));
        let mut at = ids[..pivot]
            .iter()
            .filter(|i| !selected.contains(i))
            .count();
        ids.retain(|i| !selected.contains(i));
        at = at.min(self.last_insert(&selected)).min(ids.len());
        ids.splice(at..at, selected);
        if !self.position_pins(&ids) {
            return false;
        }
        self.clear_zoom();
        true
    }
}

#[cfg(test)]
mod tests;
