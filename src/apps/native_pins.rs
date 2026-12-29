//! Read Explorer's pinned set on the catalog worker. Never change Taskband,
//! execute a registry path or pass an untrusted PIDL to the shell. Favorites
//! is private to Explorer: only a complete, understood v3 snapshot may be used
//! to infer *removals*. A partial read can still confirm individual additions.
use super::{App, SHELL, local_path, os};
use std::collections::HashMap;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use windows::{
    Win32::{
        System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD, RegGetValueW},
        UI::Shell::IShellDispatch,
    },
    core::{PCWSTR, w},
};

const TASKBAND: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Taskband");
const PINNED: &str = r"Microsoft\Internet Explorer\Quick Launch\User Pinned";
const MAX_BYTES: usize = 1024 * 1024;
const MAX_PINS: usize = 512;

fn number(field: PCWSTR) -> Option<u32> {
    let mut value = 0u32;
    let mut size = size_of_val(&value) as u32;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            TASKBAND,
            field,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    }
    .ok()
    .ok()?;
    (size == 4).then_some(value)
}

fn favorites() -> Option<Vec<u8>> {
    let read = |ptr, count: &mut u32| unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            TASKBAND,
            w!("Favorites"),
            RRF_RT_REG_BINARY,
            None,
            ptr,
            Some(count),
        )
    };
    let mut size = 0;
    read(None, &mut size).ok().ok()?;
    if !(1..=MAX_BYTES).contains(&(size as usize)) {
        return None;
    }
    let mut bytes = vec![0u8; size as usize];
    read(Some(bytes.as_mut_ptr().cast()), &mut size).ok().ok()?;
    bytes.truncate(size as usize);
    Some(bytes)
}

fn root() -> Option<PathBuf> {
    let path = std::env::var("APPDATA").ok()?;
    local_path(&path).then(|| Path::new(&path).join(PINNED))
}

/// Cheap change detection on the catalog thread. Ignore desktop.ini and folder
/// enumeration order. The shell can write the .lnk and the pin list separately.
pub(super) fn fingerprint() -> Option<u64> {
    let changes = number(w!("FavoritesChanges"));
    let data = favorites();
    let dir = root().and_then(|path| fs::read_dir(path.join("TaskBar")).ok());
    if dir.is_none() && data.is_none() && changes.is_none() {
        return None;
    }
    let mut hash = DefaultHasher::new();
    changes.hash(&mut hash);
    data.hash(&mut hash);
    dir.is_some().hash(&mut hash);
    if let Some(dir) = dir {
        let mut files = Vec::new();
        for entry in dir.take(MAX_PINS * 2).flatten() {
            if entry
                .path()
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("lnk"))
            {
                let info = entry
                    .metadata()
                    .ok()
                    .map(|m| (m.file_size(), m.last_write_time()));
                files.push((entry.file_name(), info));
            }
        }
        files.sort_unstable();
        files.hash(&mut hash);
    }
    Some(hash.finish())
}

fn word(bytes: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?) as usize)
}

fn dword(bytes: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize)
}

fn wide(bytes: &[u8]) -> Option<String> {
    let mut chars = Vec::new();
    for pair in bytes.as_chunks::<2>().0.iter().take(261) {
        let c = u16::from_le_bytes([pair[0], pair[1]]);
        if c == 0 {
            return String::from_utf16(&chars).ok().filter(|s| !s.is_empty());
        }
        chars.push(c);
    }
    None
}

// Wire-order GUIDs. Validate both the folder and the item, never search the
// whole value for substrings (names, previous paths and icons can also occur).
const USER_PINNED: &[u8; 16] = &[
    0xc8, 0x27, 0x34, 0x1f, 0x10, 0x5c, 0x10, 0x42, 0xaa, 0x03, 0x2e, 0xe4, 0x52, 0x87, 0xd6, 0x68,
];
const USER_FILES: &[u8; 16] = &[
    0x47, 0x1a, 0x03, 0x59, 0x72, 0x3f, 0xa7, 0x44, 0x89, 0xc5, 0x55, 0x95, 0xfe, 0x6b, 0x30, 0xee,
];
const APPS_FOLDER: &[u8; 16] = &[
    0x9b, 0xd4, 0x34, 0x42, 0x45, 0x02, 0xf3, 0x4d, 0xb7, 0x80, 0x38, 0x93, 0x94, 0x34, 0x56, 0xe1,
];
const APP_MODEL: &[u8; 16] = &[
    0x55, 0x28, 0x4c, 0x9f, 0x79, 0x9f, 0x39, 0x4b, 0xa8, 0xd0, 0xe1, 0xd4, 0x2d, 0xe1, 0xd5, 0xf3,
];

// A serialized AppsFolder shell item contains several property sets. Read
// only PKEY_AppUserModel_ID (VT_LPWSTR, pid 5), not the icon/launch strings.
// Length fields can be unaligned, even when the PIDL itself is aligned.
fn app_id(item: &[u8]) -> Option<String> {
    if item.get(6..10)? != b"APPS" {
        return None;
    }
    let mut sets = item.get(22..22 + word(item, 10)?)?;
    let mut id = None;
    while sets != [0; 4] {
        let size = dword(sets, 0)?;
        if size < 28 || sets.get(4..8)? != b"1SPS" {
            return None;
        }
        let block = sets.get(..size)?;
        sets = sets.get(size..)?;
        if block.get(8..24)? != APP_MODEL {
            continue;
        }
        let mut values = block.get(24..)?;
        while values != [0; 4] {
            let len = dword(values, 0)?;
            if len < 13 {
                return None;
            }
            let value = values.get(..len)?;
            values = values.get(len..)?;
            if dword(value, 4)? != 5 {
                continue;
            }
            let units = dword(value, 13)?;
            if id.is_some() || word(value, 9)? != 31 || !(2..=261).contains(&units) {
                return None;
            }
            let text = wide(value.get(17..17 + 2 * units)?)?;
            if text.encode_utf16().count() + 1 != units {
                return None;
            }
            id = Some(text);
        }
    }
    id
}

// BEEF0004 v9: exact UTF-16 long name. The final word indexes the first
// extension, so subsequent metadata never gets mistaken for the filename.
fn leaf(item: &[u8]) -> Option<String> {
    let at = word(item, item.len().checked_sub(2)?)?;
    let ext = item.get(at..at + word(item, at)?)?;
    if word(ext, 2)? != 9 || dword(ext, 4)? != 0xbeef0004 {
        return None;
    }
    let name = wide(ext.get(46..)?)?;
    (!name.contains(['\\', '/', ':', '"']) && name != "." && name != "..").then_some(name)
}

#[derive(Debug, PartialEq, Eq)]
enum Source {
    Link(String),
    Implicit(String, String),
    Catalog(String),
}

fn source(mut pidl: &[u8]) -> Option<Source> {
    let mut parts = Vec::new();
    while pidl != [0, 0] {
        let len = word(pidl, 0)?;
        if len < 3 || parts.len() >= 16 {
            return None;
        }
        parts.push(pidl.get(..len)?);
        pidl = pidl.get(len..)?;
    }
    let (parent, rest) = parts.split_first()?;
    if parent[2] != 0x1f {
        return None;
    }
    let guid = parent.get(4..20)?;
    if guid == APPS_FOLDER && rest.len() == 1 {
        return app_id(rest[0]).map(Source::Catalog);
    }
    let (file, folders) = rest.split_last()?;
    if file[2] != 0x32 {
        return None;
    }
    let name = leaf(file)?;
    if !name.to_ascii_lowercase().ends_with(".lnk") {
        return None;
    }
    let path = folders
        .iter()
        .map(|part| leaf(part))
        .collect::<Option<Vec<_>>>()?;
    let path = if guid == USER_PINNED {
        path.as_slice()
    } else if guid == USER_FILES {
        let (head, tail) = path.split_at_checked(6)?;
        if !head
            .join("\\")
            .eq_ignore_ascii_case(&format!(r"AppData\Roaming\{PINNED}"))
        {
            return None;
        }
        tail
    } else {
        return None;
    };
    match path {
        [dir] if dir.eq_ignore_ascii_case("TaskBar") => Some(Source::Link(name)),
        [dir, key]
            if dir.eq_ignore_ascii_case("ImplicitAppShortcuts")
                && key.len() == 16
                && key.bytes().all(|c| c.is_ascii_hexdigit()) =>
        {
            Some(Source::Implicit(key.clone(), name))
        }
        _ => None,
    }
}

fn records(mut data: &[u8]) -> Option<Vec<Option<Source>>> {
    let mut out = Vec::new();
    while data != [0xff] {
        if *data.first()? != 0 || out.len() >= MAX_PINS {
            return None;
        }
        let len = dword(data, 1)?;
        data = data.get(5..)?;
        out.push(source(data.get(..len)?));
        data = data.get(len..)?;
    }
    Some(out)
}

fn by_name(list: &[App], name: &str) -> Option<App> {
    let name = name.to_lowercase();
    list.iter()
        .find(|app| {
            Path::new(&app.launch)
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.to_lowercase() == name)
        })
        .cloned()
}

fn implicit(shell: &IShellDispatch, key: &str) -> Vec<App> {
    let Some(base) = root() else {
        return Vec::new();
    };
    let folder = base.join("ImplicitAppShortcuts");
    let path = folder.join(key);
    // The only non-constant component is already validated as 16 hex digits.
    // Avoid following junctions from a profile into a different location.
    if [&base, &folder, &path].iter().any(|dir| {
        !fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir() && m.file_attributes() & 0x400 == 0)
    }) {
        return Vec::new();
    }
    path.to_str()
        .map(|dir| os::folder(shell, dir, true))
        .unwrap_or_default()
}

fn merge(
    catalog: &[App],
    shortcuts: &mut Vec<App>,
    sources: Vec<Option<Source>>,
    mut load: impl FnMut(&str) -> Vec<App>,
) -> bool {
    let mut folders = HashMap::new();
    let mut ordered = Vec::new();
    for entry in &sources {
        let app = match entry {
            Some(Source::Catalog(id)) => catalog
                .iter()
                .find(|app| app.launch.starts_with(SHELL) && app.model.eq_ignore_ascii_case(id))
                .cloned(),
            Some(Source::Link(name)) => by_name(shortcuts, name),
            Some(Source::Implicit(key, name)) => {
                let folder = folders.entry(key).or_insert_with(|| load(key));
                by_name(folder, name)
            }
            None => None,
        };
        if let Some(app) = app {
            ordered.push(app);
        }
    }

    let complete = ordered.len() == sources.len();
    if !complete {
        // An unknown item or a link still being created is not an unpin.
        // Leave inferred pins intact. The caller also keeps its last snapshot.
        for app in shortcuts.drain(..) {
            if !ordered.iter().any(|old| old.launch == app.launch) {
                ordered.push(app);
            }
        }
    }
    *shortcuts = ordered;
    complete
}

/// Reorder the raw TaskBar folder before deduplication (stale copies can have
/// the same target). Add valid AppsFolder apps and browser/profile shortcuts
/// only for the records that Explorer points at. Never synthesize a launch.
pub(super) fn supplement(
    catalog: &[App],
    shortcuts: &mut Vec<App>,
    shell: &IShellDispatch,
) -> bool {
    if number(w!("FavoritesVersion")) != Some(3) {
        return false;
    }
    let Some(sources) = favorites().and_then(|data| records(&data)) else {
        return false;
    };
    merge(catalog, shortcuts, sources, |key| implicit(shell, key))
}

#[cfg(test)]
mod tests;
