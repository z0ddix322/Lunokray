//! Session-only path references. A drop is always accepted as a whole or rejected.
use std::{
    collections::HashSet,
    os::windows::ffi::OsStrExt,
    path::{Component, Path, PathBuf, Prefix},
    sync::Arc,
};

pub(crate) const MAX_ITEMS: usize = 65_536;
pub(crate) const MAX_UNITS: usize = 32 * 1024 * 1024;
pub(super) const MAX_PATH_UNITS: usize = 32_767;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Notice {
    Unsupported,
    Capacity,
    Duplicate,
    Added(usize),
    Copied(usize),
    ClipboardBusy,
    RevealFailed,
    PickerFailed,
    DropUnavailable,
}

#[derive(Default, Clone)]
pub(super) struct Bucket {
    pub paths: Arc<Vec<PathBuf>>,
    pub notice: Option<Notice>,
    units: usize,
}

pub(super) fn path_units(path: &Path) -> Option<usize> {
    let mut parts = path.components();
    match parts.next() {
        Some(Component::Prefix(p))
            if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)) => {}
        _ => return None,
    }
    if !matches!(parts.next(), Some(Component::RootDir)) || path.file_name().is_none() {
        return None;
    }
    // Local file-system paths only. Shell names, URLs, network paths and
    // alternate data streams cannot be used as deferred clipboard entries.
    for part in parts {
        let Component::Normal(name) = part else {
            return None;
        };
        if name.as_encoded_bytes().iter().any(|&b| b < 32 || b == b':') {
            return None;
        }
    }
    let len = path.as_os_str().encode_wide().count();
    (len <= MAX_PATH_UNITS).then_some(len + 1)
}

impl Bucket {
    pub fn add(&mut self, incoming: Vec<PathBuf>) -> bool {
        match self.append(incoming) {
            Ok(0) => self.notice = Some(Notice::Duplicate),
            Ok(n) => self.notice = Some(Notice::Added(n)),
            Err(e) => {
                self.notice = Some(e);
                return false;
            }
        }
        true
    }

    fn append(&mut self, mut incoming: Vec<PathBuf>) -> Result<usize, Notice> {
        if incoming.is_empty() {
            return Err(Notice::Unsupported);
        }
        if incoming.len() > MAX_ITEMS {
            return Err(Notice::Capacity);
        }

        // Preserve the Explorer order and case-distinct names. Do not query
        // metadata, resolve links or open cloud placeholders while collecting.
        let mut seen: HashSet<&Path> = self.paths.iter().map(PathBuf::as_path).collect();
        let mut keep = Vec::with_capacity(incoming.len());
        let mut units = self.units;
        for path in &incoming {
            let n = path_units(path).ok_or(Notice::Unsupported)?;
            let unique = seen.insert(path);
            if unique {
                units += n;
                if units > MAX_UNITS || seen.len() > MAX_ITEMS {
                    return Err(Notice::Capacity);
                }
            }
            keep.push(unique);
        }
        drop(seen);
        let mut flags = keep.into_iter();
        incoming.retain(|_| flags.next().unwrap_or(false));
        let added = incoming.len();
        if added != 0 {
            self.units = units;
            Arc::make_mut(&mut self.paths).extend(incoming);
        }
        Ok(added)
    }

    pub fn remove(&mut self, path: &Path) {
        if let Some(i) = self.paths.iter().position(|p| p == path) {
            let old = Arc::make_mut(&mut self.paths).remove(i);
            self.units -= old.as_os_str().encode_wide().count() + 1;
            self.notice = None;
        }
    }

    pub fn clear_snapshot(&mut self, expected: &Arc<Vec<PathBuf>>) {
        // Do not discard new drops received between arming and confirming.
        if Arc::ptr_eq(&self.paths, expected) {
            *self = Self::default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_group_is_atomic_and_stable() {
        let mut bucket = Bucket::default();
        let paths: Vec<_> = (0..700)
            .map(|i| PathBuf::from(format!(r"D:\Выборка\项目 {i}.txt")))
            .collect();
        assert!(bucket.add(paths.clone()));
        assert!(bucket.add(paths.clone()));
        assert_eq!(*bucket.paths, paths);
        assert_eq!(bucket.notice, Some(Notice::Duplicate));
        let snapshot = bucket.paths.clone();
        let before = bucket.units;
        assert!(!bucket.add(vec![r"E:\a.txt".into(), r"https://example.org".into()]));
        assert_eq!(before, bucket.units);
        assert!(Arc::ptr_eq(&bucket.paths, &snapshot));
        bucket.remove(&snapshot[300]);
        assert_eq!(bucket.paths[300], snapshot[301]);
        bucket.clear_snapshot(&snapshot);
        assert_eq!(bucket.paths.len(), 699);
        assert!(bucket.add(vec![snapshot[300].clone()]));
        assert_eq!(bucket.units, before);
        bucket.clear_snapshot(&bucket.paths.clone());
        assert_eq!(bucket.units, 0);
        assert!(bucket.paths.is_empty());
    }

    #[test]
    fn disallowed_names_never_enter_a_drop() {
        for s in [
            r"D:\",
            r"\\server\share\file",
            r"\\.\COM1",
            "shell:AppsFolder",
            r"C:relative",
            r"C:\folder\..\file",
            r"C:\item:ads",
            "E:\\embed\0nul",
        ] {
            assert!(path_units(Path::new(s)).is_none(), "{s:?}");
        }
        for s in [r"C:\mixed\Case.文", r"\\?\D:\folder\long", r"E:\app.lnk"] {
            assert!(path_units(Path::new(s)).is_some());
        }
    }

    #[test]
    fn no_partial_batch_at_capacity() {
        let mut bucket = Bucket {
            units: MAX_UNITS - 7,
            ..Default::default()
        };
        assert!(!bucket.add(vec![r"C:\a".into(), r"C:\b".into()]));
        assert_eq!(bucket.notice, Some(Notice::Capacity));
        assert!(bucket.paths.is_empty());
    }
}
