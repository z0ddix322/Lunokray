//! Optional guard-owned banner overrides. The guard touches only ShowBanner
//! in existing notification sender keys. There is no notification content here.
//! A failed read is never treated as a missing value or permission to write.
use std::collections::{BTreeMap, BTreeSet};

const MAX_SENDERS: usize = 128;
type Values = BTreeMap<String, Option<u32>>;

// A sender must be a single, ordinary app ID. No paths, aliases or nested keys.
// Exclude dedicated call/alert senders even when their settings look ordinary.
fn sender(id: &str) -> bool {
    if id.is_empty()
        || id.len() > 128
        || !id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-_!".contains(&c))
        || id.split('!').count() > 2
        || id
            .split(['!', '.'])
            .any(|s| s.is_empty() || !s.bytes().any(|c| c.is_ascii_alphanumeric()))
    {
        return false;
    }
    let lower = id.to_ascii_lowercase();
    let reserved = [
        "windows",
        "systemtoast",
        "security",
        "firewall",
        "defender",
        "smartscreen",
        "antivirus",
        "antimalware",
        "malware",
        "kaspersky",
        "bitdefender",
        "mcafee",
        "avast",
        "norton",
        "authenticator",
        "credential",
        "safety",
        "emergency",
        "elevation",
        "alert",
        "alarm",
        "clock",
        "calendar",
        "reminder",
        "dialer",
        "phone",
        "voip",
        "call",
        "skype",
        "meeting",
        "teams",
        "zoom",
        "lunokray",
    ];
    !lower.starts_with("microsoft.")
        && !lower.starts_with("system.")
        && !reserved.iter().any(|&word| lower.contains(word))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Flags {
    banner: Option<u32>,
    enabled: Option<u32>,
    center: Option<u32>,
    urgent: Option<u32>,
    activity: bool,
}
impl Flags {
    fn ordinary(self) -> bool {
        self.activity
            && matches!(self.enabled, None | Some(1))
            && matches!(self.center, None | Some(1))
            && matches!(self.urgent, None | Some(0))
    }
    fn candidate(self) -> bool {
        self.ordinary() && matches!(self.banner, None | Some(1))
    }
}

enum Read {
    Missing,
    Unavailable,
    Present(Flags),
}

trait Store {
    fn names(&self) -> Vec<String>;
    fn read(&self, id: &str) -> Read;
    // The backend checks the exact expected state again in the write transaction.
    fn change(&mut self, id: &str, expected: Flags, to: Option<u32>) -> bool;
    fn save(&mut self, values: &Values) -> bool;
}

#[derive(Default)]
struct Lease {
    previous: Values,
    // Once the owner changes a value, leave it alone until a new explicit session.
    skipped: BTreeSet<String>,
    dirty: bool,
}
impl Lease {
    fn recover(bytes: &[u8]) -> Option<Self> {
        let records: Vec<(String, Option<u32>)> = serde_json::from_slice(bytes).ok()?;
        if records.is_empty() || records.len() > MAX_SENDERS {
            return None;
        }
        let mut previous = Values::new();
        for (id, before) in records {
            if !sender(&id)
                || !matches!(before, None | Some(1))
                || previous.insert(id.to_ascii_lowercase(), before).is_some()
            {
                return None;
            }
        }
        Some(Self {
            previous,
            ..Default::default()
        })
    }

    fn flush(&mut self, store: &mut impl Store) -> bool {
        if self.dirty && store.save(&self.previous) {
            self.dirty = false;
        }
        !self.dirty
    }

    fn poll(&mut self, store: &mut impl Store, active: bool) {
        self.previous.retain(|id, previous| {
            match store.read(id) {
                Read::Unavailable => return true,
                Read::Present(now) if now.banner == Some(0) => {
                    if (active && now.ordinary()) || !store.change(id, now, *previous) {
                        return true;
                    }
                }
                // A missing key/value or an external change relinquishes ownership.
                Read::Missing | Read::Present(_) => (),
            }
            self.skipped.insert(id.clone());
            self.dirty = true;
            false
        });
        if !self.flush(store) || !active {
            return;
        }

        let mut planned = self.previous.clone();
        let mut pending = Vec::new();
        for name in store.names() {
            if planned.len() >= MAX_SENDERS {
                break;
            }
            let id = name.to_ascii_lowercase();
            if !sender(&id) || self.skipped.contains(&id) || planned.contains_key(&id) {
                continue;
            }
            if let Read::Present(now) = store.read(&id)
                && now.candidate()
            {
                planned.insert(id.clone(), now.banner);
                pending.push((id, now));
            }
        }
        // Persist the originals before the first write. Never write on I/O failure.
        if pending.is_empty() || !store.save(&planned) {
            return;
        }
        for (id, now) in pending {
            if store.change(&id, now, Some(0)) {
                self.previous.insert(id, now.banner);
            } else {
                self.skipped.insert(id);
                self.dirty = true;
            }
        }
        self.flush(store);
    }
}

#[cfg(not(test))]
mod native {
    use super::*;
    use std::{
        ffi::c_void,
        fs::{self, File, OpenOptions},
        io::{ErrorKind, Read as IoRead, Write},
        os::windows::fs::{MetadataExt, OpenOptionsExt},
        path::{Path, PathBuf},
        ptr::{null, null_mut},
        time::{Duration, Instant},
    };
    use windows::{
        Win32::{
            Foundation::{
                CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, HANDLE,
                HLOCAL, LocalFree,
            },
            Storage::FileSystem::{
                CommitTransaction, CreateTransaction, FILE_ATTRIBUTE_REPARSE_POINT,
                FILE_FLAG_OPEN_REPARSE_POINT,
            },
            System::Registry::*,
        },
        core::{PCWSTR, PWSTR, w},
    };

    const REFRESH: Duration = Duration::from_secs(4);
    const LIMIT: usize = 64 * 1024;
    const JOURNAL: &str = "banner-recovery-v1.dat";
    const BANNER: PCWSTR = w!("ShowBanner");

    struct Key(HKEY);
    impl Drop for Key {
        fn drop(&mut self) {
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }

    impl Key {
        fn open(parent: HKEY, path: PCWSTR, access: REG_SAM_FLAGS) -> Result<Self, Read> {
            let mut handle = HKEY::default();
            let status = unsafe {
                RegOpenKeyExW(
                    parent,
                    path,
                    Some(REG_OPTION_OPEN_LINK.0),
                    access,
                    &mut handle,
                )
            };
            match status {
                ERROR_SUCCESS => (),
                ERROR_FILE_NOT_FOUND => return Err(Read::Missing),
                _ => return Err(Read::Unavailable),
            }
            let key = Self(handle);
            // Open a link itself, never follow it to a different registry subtree.
            let probe =
                unsafe { RegQueryValueExW(key.0, w!("SymbolicLinkValue"), None, None, None, None) };
            if probe != ERROR_FILE_NOT_FOUND {
                return Err(Read::Unavailable);
            }
            Ok(key)
        }
        fn settings() -> Result<Self, Read> {
            let mut key = Self::open(HKEY_CURRENT_USER, w!("Software"), KEY_READ)?;
            for part in [
                w!("Microsoft"),
                w!("Windows"),
                w!("CurrentVersion"),
                w!("Notifications"),
                w!("Settings"),
            ] {
                key = Self::open(key.0, part, KEY_READ)?;
            }
            Ok(key)
        }
        fn app(&self, id: &str, writable: bool) -> Result<Self, Read> {
            if !sender(id) {
                return Err(Read::Unavailable);
            }
            let name: Vec<_> = id.encode_utf16().chain([0]).collect();
            let rights = if writable {
                KEY_QUERY_VALUE | KEY_SET_VALUE
            } else {
                KEY_QUERY_VALUE
            };
            Self::open(self.0, PCWSTR(name.as_ptr()), rights)
        }
        fn names(&self) -> Vec<String> {
            let mut names = Vec::new();
            for index in 0..2048 {
                let mut buf = [0u16; 256];
                let mut n = buf.len() as u32;
                let status = unsafe {
                    RegEnumKeyExW(
                        self.0,
                        index,
                        Some(PWSTR(buf.as_mut_ptr())),
                        &mut n,
                        None,
                        None,
                        None,
                        None,
                    )
                };
                match status {
                    ERROR_NO_MORE_ITEMS => break,
                    ERROR_SUCCESS if n <= 128 => {
                        if let Ok(name) = String::from_utf16(&buf[..n as usize])
                            && sender(&name)
                        {
                            names.push(name);
                        }
                    }
                    ERROR_SUCCESS => (),
                    _ => return Vec::new(),
                }
            }
            names
        }
        fn bytes<const N: usize>(
            &self,
            name: PCWSTR,
            expected: REG_VALUE_TYPE,
        ) -> Result<Option<[u8; N]>, Read> {
            let mut kind = REG_VALUE_TYPE::default();
            let mut data = [0u8; N];
            let mut len = N as u32;
            let status = unsafe {
                RegQueryValueExW(
                    self.0,
                    name,
                    None,
                    Some(&mut kind),
                    Some(data.as_mut_ptr()),
                    Some(&mut len),
                )
            };
            match status {
                ERROR_FILE_NOT_FOUND => Ok(None),
                ERROR_SUCCESS if len == N as u32 && kind == expected => Ok(Some(data)),
                _ => Err(Read::Unavailable),
            }
        }
        fn flags(&self) -> Result<Flags, Read> {
            let dword = |name| {
                self.bytes(name, REG_DWORD)
                    .map(|v| v.map(u32::from_le_bytes))
            };
            Ok(Flags {
                banner: dword(BANNER)?,
                enabled: dword(w!("Enabled"))?,
                center: dword(w!("ShowInActionCenter"))?,
                urgent: dword(w!("AllowUrgentNotifications"))?,
                activity: self
                    .bytes(w!("LastNotificationAddedTime"), REG_QWORD)?
                    .is_some_and(|v| u64::from_le_bytes(v) != 0),
            })
        }
        fn change(&self, expected: Flags, to: Option<u32>) -> bool {
            if !(expected.candidate() && to == Some(0)
                || expected.banner == Some(0) && matches!(to, None | Some(1)))
            {
                return false;
            }
            // Reopen the already-verified handle, not a path taken from disk.
            // Failure or a conflicting change rolls back when the last handle closes.
            struct Transaction(HANDLE);
            impl Drop for Transaction {
                fn drop(&mut self) {
                    unsafe {
                        let _ = CloseHandle(self.0);
                    }
                }
            }
            unsafe {
                let Ok(tx) =
                    CreateTransaction(null_mut(), null_mut(), 0, 0, 0, 500, PCWSTR::null())
                else {
                    return false;
                };
                let tx = Transaction(tx);
                let mut raw = HKEY::default();
                if RegOpenKeyTransactedW(
                    self.0,
                    PCWSTR::null(),
                    None,
                    KEY_QUERY_VALUE | KEY_SET_VALUE,
                    &mut raw,
                    tx.0,
                    None,
                )
                .is_err()
                {
                    return false;
                }
                let key = Key(raw);
                if key.flags().ok() != Some(expected) {
                    return false;
                }
                let result = match to {
                    Some(val) => {
                        RegSetValueExW(key.0, BANNER, None, REG_DWORD, Some(&val.to_le_bytes()))
                    }
                    None => RegDeleteValueW(key.0, BANNER),
                };
                result.is_ok() && CommitTransaction(tx.0).is_ok()
            }
        }
    }

    pub(crate) fn muted(model: &str) -> bool {
        sender(model)
            && Key::settings()
                .and_then(|k| k.app(model, false))
                .and_then(|k| k.flags())
                .is_ok_and(|flags| flags.ordinary() && flags.banner == Some(0))
    }

    // User-bound DPAPI protection isolates the rollback journal from other
    // accounts. The schema check and single-segment filter still apply on read.
    #[repr(C)]
    struct Blob {
        len: u32,
        data: *mut u8,
    }
    #[link(name = "crypt32")]
    unsafe extern "system" {
        fn CryptProtectData(
            input: *const Blob,
            description: *const u16,
            entropy: *const Blob,
            reserved: *const c_void,
            prompt: *const c_void,
            flags: u32,
            output: *mut Blob,
        ) -> i32;
        fn CryptUnprotectData(
            input: *const Blob,
            description: *mut *mut u16,
            entropy: *const Blob,
            reserved: *const c_void,
            prompt: *const c_void,
            flags: u32,
            output: *mut Blob,
        ) -> i32;
    }
    fn protect(data: &[u8], encrypt: bool) -> Option<Vec<u8>> {
        const NO_UI: u32 = 1;
        if data.is_empty() || data.len() > LIMIT {
            return None;
        }
        let blob = |v: &[u8]| Blob {
            len: v.len() as u32,
            data: v.as_ptr().cast_mut(),
        };
        let input = blob(data);
        let purpose = blob(b"Lunokray.ShowBanner.Recovery.1");
        let mut output = Blob {
            len: 0,
            data: null_mut(),
        };
        unsafe {
            let ok = if encrypt {
                CryptProtectData(&input, null(), &purpose, null(), null(), NO_UI, &mut output)
            } else {
                CryptUnprotectData(
                    &input,
                    null_mut(),
                    &purpose,
                    null(),
                    null(),
                    NO_UI,
                    &mut output,
                )
            };
            if ok == 0 || output.data.is_null() {
                return None;
            }
            let n = output.len as usize;
            let bytes = (1..=LIMIT)
                .contains(&n)
                .then(|| std::slice::from_raw_parts(output.data, n).to_vec());
            let _ = LocalFree(Some(HLOCAL(output.data.cast())));
            bytes
        }
    }

    fn plain(path: &Path) -> bool {
        fs::symlink_metadata(path)
            .is_ok_and(|m| m.is_file() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0)
    }
    struct Journal {
        path: PathBuf,
        _lock: File,
    }
    impl Journal {
        fn open(path: PathBuf) -> Option<(Self, Lease)> {
            let dir = path.parent()?;
            let meta = fs::symlink_metadata(dir).ok()?;
            if !dir.is_absolute()
                || !meta.is_dir()
                || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
            {
                return None;
            }
            // A guard replacing another guard must wait for its rollback.
            let lock = OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .share_mode(0)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
                .open(dir.join("banner-recovery-v1.lock"))
                .ok()?;
            let meta = lock.metadata().ok()?;
            if !meta.is_file() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
                return None;
            }
            let lease = match OpenOptions::new()
                .read(true)
                .share_mode(0)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
                .open(&path)
            {
                Ok(file) => {
                    let meta = file.metadata().ok()?;
                    if !meta.is_file()
                        || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
                        || meta.len() > LIMIT as u64
                    {
                        return None;
                    }
                    let mut data = Vec::new();
                    file.take(LIMIT as u64 + 1).read_to_end(&mut data).ok()?;
                    Lease::recover(&protect(&data, false)?)?
                }
                Err(e) if e.kind() == ErrorKind::NotFound => Lease::default(),
                _ => return None,
            };
            Some((Self { path, _lock: lock }, lease))
        }
        fn write(&self, values: &Values) -> Option<()> {
            let exists = self.path.try_exists().ok()?;
            if exists && !plain(&self.path) {
                return None;
            }
            if values.is_empty() {
                if exists {
                    fs::remove_file(&self.path).ok()?;
                }
                return Some(());
            }
            let records: Vec<_> = values.iter().collect();
            let bytes = protect(&serde_json::to_vec(&records).ok()?, true)?;
            let temp = self
                .path
                .with_extension(format!("{}.new", std::process::id()));
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .share_mode(0)
                .open(&temp)
                .ok()?;
            let saved = file.write_all(&bytes).and_then(|_| file.sync_all());
            drop(file);
            if saved.is_ok() && fs::rename(&temp, &self.path).is_ok() {
                return Some(());
            }
            let _ = fs::remove_file(temp);
            None
        }
    }

    struct Backend<'a> {
        root: Key,
        journal: &'a Journal,
    }
    impl Store for Backend<'_> {
        fn names(&self) -> Vec<String> {
            self.root.names()
        }
        fn read(&self, id: &str) -> Read {
            match self.root.app(id, false).and_then(|key| key.flags()) {
                Ok(state) => Read::Present(state),
                Err(e) => e,
            }
        }
        fn change(&mut self, id: &str, expected: Flags, to: Option<u32>) -> bool {
            self.root
                .app(id, true)
                .is_ok_and(|key| key.change(expected, to))
        }
        fn save(&mut self, values: &Values) -> bool {
            self.journal.write(values).is_some()
        }
    }

    #[derive(Default)]
    pub(crate) struct Session {
        journal: Option<Journal>,
        lease: Lease,
        active: bool,
        next: Option<Instant>,
        idle: bool,
    }

    impl Session {
        pub(crate) fn count(&self) -> usize {
            self.lease.previous.len()
        }
        pub(crate) fn poll(&mut self, active: bool) {
            let now = Instant::now();
            if active == self.active && (self.idle || self.next.is_some_and(|t| now < t)) {
                return;
            }
            self.next = Some(now + REFRESH);
            self.active = active;
            self.idle = false;
            if self.journal.is_none() {
                let path = crate::config::Config::path().join(JOURNAL);
                if !active && matches!(path.try_exists(), Ok(false)) {
                    self.idle = true;
                    return;
                }
                let Some((journal, lease)) = Journal::open(path) else {
                    return;
                };
                self.journal = Some(journal);
                self.lease = lease;
            }
            let Some(journal) = self.journal.as_ref() else {
                return;
            };
            let Ok(root) = Key::settings() else { return };
            self.lease.poll(&mut Backend { root, journal }, active);
            if !active && self.lease.previous.is_empty() && !self.lease.dirty {
                self.journal = None;
                self.lease = Lease::default();
                self.idle = true;
            }
        }
    }
    impl Drop for Session {
        fn drop(&mut self) {
            // If shutdown cannot restore a role, leave the protected journal
            // intact for the next guard. Never reset unrelated user settings.
            if self.journal.is_some() {
                self.next = None;
                self.poll(false);
            }
        }
    }
}

#[cfg(not(test))]
pub(crate) use native::{Session, muted};

// The real registry and file backend is not even compiled into test binaries.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct Session {
    _empty: (),
}
#[cfg(test)]
impl Session {
    pub(crate) fn poll(&mut self, _active: bool) {}
    pub(crate) fn count(&self) -> usize {
        0
    }
}
#[cfg(test)]
pub(crate) fn muted(_model: &str) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    const APP: &str = "studio.client_12!main";

    fn standard() -> Flags {
        Flags {
            banner: None,
            enabled: None,
            center: None,
            urgent: None,
            activity: true,
        }
    }

    #[derive(Default)]
    struct Fake {
        values: BTreeMap<String, Flags>,
        journal: Values,
        changes: Vec<(String, Option<u32>)>,
        inaccessible: bool,
        io_error: bool,
        conflict: bool,
    }

    impl Fake {
        fn one() -> Self {
            let mut store = Self::default();
            store.values.insert(APP.into(), standard());
            store
        }
    }

    impl Store for Fake {
        fn names(&self) -> Vec<String> {
            self.values.keys().cloned().collect()
        }
        fn read(&self, id: &str) -> Read {
            if self.inaccessible {
                return Read::Unavailable;
            }
            self.values
                .get(id)
                .copied()
                .map_or(Read::Missing, Read::Present)
        }
        fn change(&mut self, id: &str, expected: Flags, to: Option<u32>) -> bool {
            assert!(
                self.journal.contains_key(id),
                "must preserve the original first"
            );
            let state = self.values.get_mut(id).unwrap();
            if self.conflict {
                state.banner = Some(1);
            }
            if *state != expected {
                return false;
            }
            state.banner = to;
            self.changes.push((id.to_owned(), to));
            true
        }
        fn save(&mut self, values: &Values) -> bool {
            if self.io_error {
                return false;
            }
            self.journal = values.clone();
            true
        }
    }

    #[test]
    fn only_enabled_noncritical_senders_with_center_delivery_get_a_lease() {
        let mut store = Fake::one();
        for (i, flags) in [
            Flags {
                activity: false,
                ..standard()
            },
            Flags {
                enabled: Some(0),
                ..standard()
            },
            Flags {
                center: Some(0),
                ..standard()
            },
            Flags {
                banner: Some(0),
                ..standard()
            },
            Flags {
                banner: Some(2),
                ..standard()
            },
            Flags {
                urgent: Some(1),
                ..standard()
            },
        ]
        .into_iter()
        .enumerate()
        {
            store.values.insert(format!("example.app{i}"), flags);
        }
        for id in [
            "Windows.SystemToast.SecurityAndMaintenance",
            "Microsoft.Company!App",
            "system.protection",
            "safety.firewall",
            "Vendor.Alarm",
            "some.dialer",
            "incomingcalls",
            "clock",
            "Vendor.Meeting",
            "Vendor.VoIP",
            "Vendor.Reminder",
            "Vendor.Calendar",
        ] {
            store.values.insert(id.into(), standard());
        }
        let mut lease = Lease::default();
        lease.poll(&mut store, true);
        lease.poll(&mut store, true);
        assert_eq!(lease.previous.len(), 1);
        assert_eq!(store.changes, [(APP.to_owned(), Some(0))]);
        lease.poll(&mut store, false);
        assert_eq!(store.values[APP], standard());
        assert_eq!(store.changes.last().unwrap().1, None);
        assert!(store.journal.is_empty());
    }

    #[test]
    fn a_new_guard_can_restore_both_inherited_and_explicit_values() {
        let mut store = Fake::one();
        store.values.insert(
            "editor".into(),
            Flags {
                banner: Some(1),
                ..standard()
            },
        );
        let originals = store.values.clone();
        let mut lease = Lease::default();
        lease.poll(&mut store, true);
        assert_eq!(store.journal.len(), 2);
        let bytes = serde_json::to_vec(&store.journal.iter().collect::<Vec<_>>()).unwrap();
        let mut replacement = Lease::recover(&bytes).unwrap();
        store.inaccessible = true;
        replacement.poll(&mut store, false);
        assert_eq!(store.journal.len(), 2);
        store.inaccessible = false;
        replacement.poll(&mut store, false);
        assert_eq!(store.values, originals);
        assert!(store.journal.is_empty());
    }

    #[test]
    fn external_changes_and_removed_senders_stay_untouched() {
        let mut store = Fake::one();
        store.values.insert("editor".into(), standard());
        store.values.insert("request".into(), standard());
        let mut lease = Lease::default();
        lease.poll(&mut store, true);
        store.values.get_mut(APP).unwrap().banner = Some(1);
        store.values.remove("editor");
        store.values.insert("request".into(), standard());
        lease.poll(&mut store, true);
        lease.poll(&mut store, true);
        lease.poll(&mut store, false);
        assert!(store.journal.is_empty());
        assert_eq!(store.changes.len(), 3);
        assert_eq!(store.values[APP].banner, Some(1));
        assert_eq!(store.values["request"].banner, None);
        assert!(!store.values.contains_key("editor"));
    }

    #[test]
    fn losing_center_delivery_restores_only_the_previous_banner() {
        let mut store = Fake::one();
        let mut lease = Lease::default();
        lease.poll(&mut store, true);
        store.values.get_mut(APP).unwrap().center = Some(0);
        lease.poll(&mut store, true);
        assert_eq!(
            store.values[APP],
            Flags {
                center: Some(0),
                ..standard()
            }
        );
        assert!(store.journal.is_empty());
    }

    #[test]
    fn no_write_on_journal_failure_or_concurrent_edit() {
        let mut store = Fake::one();
        let mut lease = Lease::default();
        store.io_error = true;
        lease.poll(&mut store, true);
        assert!(store.changes.is_empty());
        store.io_error = false;
        store.conflict = true;
        lease.poll(&mut store, true);
        assert_eq!(store.values[APP].banner, Some(1));
        assert!(store.changes.is_empty());
        assert!(store.journal.is_empty());
    }

    #[test]
    fn malformed_or_aliased_recovery_input_is_rejected_as_a_whole() {
        for id in [
            "",
            ".",
            "..",
            "Bad..Name",
            r"App\Nested",
            "/Other",
            "Link:App",
            "x\0y",
            "A!B!C",
            "Microsoft.Windows.Shell",
            "vendor.call",
        ] {
            let bytes = serde_json::to_vec(&[(APP, Some(1)), (id, None)]).unwrap();
            assert!(Lease::recover(&bytes).is_none());
        }
        assert!(Lease::recover(br#"[["App",1],["app",null]]"#).is_none());
        assert!(Lease::recover(br#"[["App",0]]"#).is_none());
        assert!(Lease::recover(br#"[["App",55]]"#).is_none());
        assert!(Lease::recover(b"partial").is_none());
        assert!(!sender(&"a".repeat(129)));
    }

    #[test]
    fn native_backend_is_inert_in_every_test_binary() {
        let mut session = Session::default();
        session.poll(true);
        assert_eq!(session.count(), 0);
        assert!(!muted(APP));
    }
}
