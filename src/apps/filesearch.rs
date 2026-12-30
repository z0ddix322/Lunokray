//! Cancellable, name-only local search. No work starts until the interactive
//! launcher supplies a query. One worker owns directory I/O and a small,
//! short-lived cache. Neither names nor queries are written to disk.
use super::{alternative, normalize};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs,
    os::windows::fs::MetadataExt,
    path::{Component, Path, PathBuf, Prefix},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Storage::FileSystem::{
            FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
            FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SYSTEM,
            FILE_ATTRIBUTE_TEMPORARY, GetDriveTypeW, GetLogicalDrives, QueryDosDeviceW,
        },
        System::Com::CoTaskMemFree,
        UI::Shell::{
            FOLDERID_Profile, FOLDERID_UserProfiles, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath,
        },
    },
    core::{GUID, HSTRING},
};

const LIMIT: usize = 60;
const DEBOUNCE: Duration = Duration::from_millis(125);
const UPDATE: Duration = Duration::from_millis(90);
const MAX_PATH_BYTES: usize = 4096;
const MAX_PENDING: usize = 1024;
const MAX_DEPTH: u8 = 80;
const CACHE_BYTES: usize = 6 * 1024 * 1024;
const CACHE_AGE: Duration = Duration::from_secs(12);

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Hit {
    pub path: PathBuf,
    pub directory: bool,
    /// Lower scores come first, as in the application launcher.
    pub score: i32,
}

#[derive(Default)]
pub(super) struct Search {
    worker: Option<Arc<Mailbox>>,
    key: Option<(String, bool)>,
    hits: Vec<Hit>,
    busy: bool,
    dirty: bool,
}

impl Search {
    // The preview harness supplies its own names. Never start a worker
    // or touch real files while rendering synthetic desktop frames.
    pub(super) fn preview(&mut self, text: &str, hits: Vec<Hit>) {
        assert!(self.worker.is_none());
        self.key = Some((text.to_owned(), true));
        self.hits = hits;
        self.busy = false;
        self.dirty = true;
    }

    pub(super) fn set(&mut self, text: &str, all_drives: bool) {
        let next = query_text(text).map(|s| (s, all_drives));
        if self.key == next {
            return;
        }
        self.key = next;
        self.dirty = true;
        self.hits.clear();
        if self.key.is_some() && self.worker.is_none() {
            self.worker = Mailbox::start(Roots::system);
        }
        self.busy = self.key.is_some() && self.worker.is_some();
        if let Some(worker) = &self.worker {
            let command = match &self.key {
                None => Command::Clear,
                Some((text, all)) => Command::Find {
                    text: text.clone(),
                    all: *all,
                    reset: false,
                    ready: Instant::now() + DEBOUNCE,
                },
            };
            worker.post(command);
        }
    }

    pub(super) fn poll(&mut self) -> bool {
        let mut changed = std::mem::take(&mut self.dirty);
        if let Some(worker) = &self.worker
            && let Ok(mut output) = worker.output.try_lock()
            && let Some(reply) = output.take()
            && worker.live(reply.id)
        {
            changed |= self.busy != reply.busy || self.hits != reply.hits;
            self.busy = reply.busy;
            self.hits = reply.hits;
        }
        changed
    }

    pub(super) fn busy(&self) -> bool {
        self.busy
    }

    pub(super) fn hits(&self) -> &[Hit] {
        &self.hits
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        if let Some(worker) = &self.worker {
            // Never join a possibly blocked directory read on the UI thread.
            worker.post(Command::Quit);
        }
    }
}

#[derive(Default)]
enum Command {
    #[default]
    Idle,
    Clear,
    Quit,
    Find {
        text: String,
        all: bool,
        reset: bool,
        ready: Instant,
    },
}

struct Reply {
    id: u64,
    busy: bool,
    hits: Vec<Hit>,
}

// A single replaceable command and reply prevent a burst of keystrokes or a
// paused UI from accumulating work. No filesystem call holds either lock.
#[derive(Default)]
struct Mailbox {
    generation: AtomicU64,
    input: Mutex<Command>,
    wake: Condvar,
    output: Mutex<Option<Reply>>,
}

impl Mailbox {
    fn start(roots: impl Fn(bool) -> Roots + Send + 'static) -> Option<Arc<Self>> {
        let mailbox = Arc::new(Self::default());
        let worker = mailbox.clone();
        thread::Builder::new()
            .name("Local file search".into())
            .spawn(move || {
                let _apartment = super::os::Apartment::new();
                let mut cache = Cache::default();
                loop {
                    let (id, command) = worker.wait();
                    match command {
                        Command::Quit => break,
                        Command::Clear => cache = Cache::default(),
                        Command::Find {
                            text, all, reset, ..
                        } => {
                            if reset {
                                cache = Cache::default();
                            }
                            cache.prepare(all);
                            let scope = roots(all);
                            if worker.live(id) {
                                Walk::run(&worker, id, scope, &mut cache, Query::new(text));
                            }
                        }
                        Command::Idle => unreachable!(),
                    }
                }
            })
            .ok()?;
        Some(mailbox)
    }

    fn post(&self, mut command: Command) {
        let mut slot = self.input.lock().unwrap_or_else(|e| e.into_inner());
        // F5 and close/reopen can replace Clear before the worker wakes.
        // Carry the invalidation through every replacement in a typing burst.
        if let Command::Find { reset, .. } = &mut command {
            *reset |= matches!(*slot, Command::Clear | Command::Find { reset: true, .. });
        }
        self.generation.fetch_add(1, Ordering::AcqRel);
        *slot = command;
        self.wake.notify_one();
    }

    fn wait(&self) -> (u64, Command) {
        let mut slot = self.input.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            let now = Instant::now();
            match &*slot {
                Command::Idle => slot = self.wake.wait(slot).unwrap_or_else(|e| e.into_inner()),
                Command::Find { ready, .. } if *ready > now => {
                    let delay = *ready - now;
                    slot = self
                        .wake
                        .wait_timeout(slot, delay)
                        .unwrap_or_else(|e| e.into_inner())
                        .0;
                }
                _ => {
                    return (
                        self.generation.load(Ordering::Acquire),
                        std::mem::take(&mut *slot),
                    );
                }
            }
        }
    }

    fn live(&self, id: u64) -> bool {
        self.generation.load(Ordering::Acquire) == id
    }

    fn publish(&self, id: u64, hits: &[Hit], busy: bool) {
        if self.live(id) {
            let reply = Reply {
                id,
                busy,
                hits: hits.to_vec(),
            };
            let mut slot = self.output.lock().unwrap_or_else(|e| e.into_inner());
            if self.live(id) {
                *slot = Some(reply);
            }
        }
    }
}

fn query_text(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() || text.len() > 1024 {
        return None;
    }
    let mut chars = text.chars().filter(|c| !c.is_whitespace());
    let first = chars.next()?;
    let han = matches!(first, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}'
        | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{323af}');
    if (!han && chars.next().is_none()) || !text.chars().any(char::is_alphanumeric) {
        return None;
    }
    Some(normalize(text))
}

struct Word {
    literal: String,
    other: String,
    extension: bool,
}

impl Word {
    fn new(token: &str) -> Self {
        let token = token
            .strip_prefix('*')
            .filter(|t| t.starts_with('.'))
            .unwrap_or(token);
        let extension = token.starts_with('.') && token.len() > 1;
        // Correct keyboard layout per word, keeping an already typed file
        // extension intact (for example, jnxtn.pdf -> отчет.pdf).
        let other = if extension {
            String::new()
        } else if let Some((stem, ext)) = token.rsplit_once('.') {
            format!("{}.{ext}", alternative(stem))
        } else {
            alternative(token)
        };
        Self {
            literal: token.to_owned(),
            other: if other == token { String::new() } else { other },
            extension,
        }
    }
}

struct Query {
    text: String,
    words: Vec<Word>,
}

impl Query {
    fn new(text: String) -> Self {
        Self {
            words: text.split_whitespace().map(Word::new).collect(),
            text,
        }
    }

    fn rank(&self, name: &str, directory: bool) -> Option<i32> {
        let name = normalize(name);
        let mut other = false;
        let mut boundary = true;
        let mut prefix = false;
        for word in &self.words {
            if word.extension {
                if directory || !name.ends_with(&word.literal) {
                    return None;
                }
                continue;
            }
            let pos = if let Some(i) = name.find(&word.literal) {
                i
            } else if !word.other.is_empty() {
                other = true;
                name.find(&word.other)?
            } else {
                return None;
            };
            prefix |= pos == 0;
            boundary &= !name[..pos].ends_with(char::is_alphanumeric);
        }
        let stem = !directory && name.rsplit_once('.').is_some_and(|(s, _)| s == self.text);
        let class = if name == self.text {
            0
        } else if stem {
            1
        } else if name.starts_with(&self.text) {
            2
        } else if boundary && prefix {
            3
        } else if boundary {
            4
        } else {
            5
        };
        Some(
            class * 1024
                + i32::from(other) * 512
                + name
                    .chars()
                    .count()
                    .saturating_sub(self.text.chars().count())
                    .min(99) as i32,
        )
    }
}

const EXCLUDED: u32 = FILE_ATTRIBUTE_HIDDEN.0
    | FILE_ATTRIBUTE_SYSTEM.0
    | FILE_ATTRIBUTE_TEMPORARY.0
    | FILE_ATTRIBUTE_OFFLINE.0
    | FILE_ATTRIBUTE_REPARSE_POINT.0
    | FILE_ATTRIBUTE_RECALL_ON_OPEN.0
    | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0;

fn visible(name: &str, directory: bool, attributes: u32) -> bool {
    if attributes & EXCLUDED != 0
        || name.is_empty()
        || name.starts_with(['.', '$', '~'])
        || name.ends_with(['.', ' ', '~'])
        || name.contains(['\\', '/', ':'])
        || name.contains(char::is_control)
    {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    if directory {
        !matches!(
            lower.as_str(),
            "users"
                | "profiles"
                | "documents and settings"
                | "all users"
                | "appdata"
                | "application data"
                | "local settings"
                | "windows"
                | "windows.old"
                | "programdata"
                | "program files"
                | "program files (x86)"
                | "windowsapps"
                | "system volume information"
                | "recovery"
                | "boot"
                | "efi"
                | "perflogs"
                | "msocache"
                | "installer"
                | "config.msi"
                | "recycler"
                | "temp"
                | "tmp"
                | "cache"
                | "caches"
                | "code cache"
                | "gpucache"
                | "shadercache"
                | "cachestorage"
                | "node_modules"
                | "target"
                | "__pycache__"
                | "venv"
        )
    } else {
        !matches!(lower.as_str(), "thumbs.db" | "desktop.ini" | "ntuser.dat")
            && !lower.rsplit_once('.').is_some_and(|(_, ext)| {
                matches!(
                    ext,
                    "tmp" | "temp" | "part" | "partial" | "crdownload" | "download"
                )
            })
    }
}

fn known(id: &GUID) -> Option<PathBuf> {
    // Resolve only the configured path, never verify a network location.
    let raw = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None).ok()? };
    let value = unsafe { raw.to_string() };
    unsafe { CoTaskMemFree(Some(raw.0.cast())) };
    value.ok().map(PathBuf::from)
}

fn device(letter: char) -> Option<String> {
    let name = HSTRING::from(format!("{letter}:"));
    let mut buffer = [0u16; 1024];
    let len = unsafe { QueryDosDeviceW(&name, Some(&mut buffer)) } as usize;
    if len == 0 {
        return None;
    }
    let first = buffer[..len].split(|x| *x == 0).next()?;
    let target = String::from_utf16(first).ok()?.to_ascii_lowercase();
    // Reject folder substitutions and remote redirectors before any directory
    // access. Two letters for the same volume need only one traversal.
    let volume = target.strip_prefix(r"\device\")?;
    (!volume.is_empty() && !volume.contains('\\')).then_some(target)
}

fn fixed(letter: char) -> Option<(PathBuf, String)> {
    let id = device(letter)?;
    let root = PathBuf::from(format!("{letter}:\\"));
    const DRIVE_FIXED: u32 = 3;
    (unsafe { GetDriveTypeW(&HSTRING::from(root.as_os_str())) } == DRIVE_FIXED)
        .then_some((root, id))
}

fn local_profile(path: &Path) -> Option<(PathBuf, String)> {
    let mut parts = path.components();
    let Component::Prefix(prefix) = parts.next()? else {
        return None;
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return None;
    };
    if parts.next()? != Component::RootDir || path.as_os_str().len() > MAX_PATH_BYTES {
        return None;
    }
    let (root, id) = fixed(char::from(letter))?;
    let mut checked = root.clone();
    for part in parts {
        let Component::Normal(name) = part else {
            return None;
        };
        checked.push(name);
        let meta = fs::symlink_metadata(&checked).ok()?;
        if !meta.is_dir() || meta.file_attributes() & EXCLUDED != 0 {
            return None;
        }
    }
    (checked != root).then_some((checked, id))
}

impl Hit {
    /// Resolve only a path from the latest result set. A shortcut typed into
    /// the search box is never itself a shell command. A file can disappear
    /// or a parent can become a reparse point after a row was displayed.
    pub(in crate::apps) fn still_local(&self) -> bool {
        let mut parts = self.path.components();
        let Some(Component::Prefix(prefix)) = parts.next() else {
            return false;
        };
        let Prefix::Disk(letter) = prefix.kind() else {
            return false;
        };
        if !matches!(parts.next(), Some(Component::RootDir))
            || self.path.as_os_str().len() > MAX_PATH_BYTES
        {
            return false;
        }
        let Some((mut checked, _)) = fixed(char::from(letter)) else {
            return false;
        };
        let mut chain = parts.peekable();
        if chain.peek().is_none() {
            return false;
        }
        while let Some(part) = chain.next() {
            let Component::Normal(name) = part else {
                return false;
            };
            let Some(name) = name.to_str() else {
                return false;
            };
            if name.contains(['"', ':', '<', '>', '|', '*', '?']) || name.contains(char::is_control)
            {
                return false;
            }
            checked.push(name);
            let Ok(meta) = fs::symlink_metadata(&checked) else {
                return false;
            };
            let last = chain.peek().is_none();
            if meta.file_attributes() & EXCLUDED != 0
                || (if last && !self.directory {
                    !meta.is_file()
                } else {
                    !meta.is_dir()
                })
                || last && !visible(name, self.directory, meta.file_attributes())
            {
                return false;
            }
        }
        same_path(&checked, &self.path)
    }
}

#[derive(Default)]
struct Roots {
    home: Option<PathBuf>,
    drives: Vec<PathBuf>,
    blocked: Vec<PathBuf>,
}

impl Roots {
    /// Honor relocated Windows and scratch directories even if their names
    /// look like ordinary user folders. Normalize the spelling locally,
    /// without probing a network path supplied by the environment.
    fn exclude_location(&mut self, location: &Path) {
        let mut parts = location.components();
        let Some(Component::Prefix(prefix)) = parts.next() else {
            return;
        };
        let (Prefix::Disk(drive) | Prefix::VerbatimDisk(drive)) = prefix.kind() else {
            return;
        };
        if parts.next() != Some(Component::RootDir) {
            return;
        }
        let mut path = PathBuf::from(format!("{}:\\", char::from(drive)));
        for part in parts {
            match part {
                Component::Normal(name) => path.push(name),
                Component::CurDir => (),
                Component::ParentDir if path.pop() => (),
                _ => return,
            }
        }
        if path.file_name().is_some() && !self.blocked.iter().any(|p| same_path(p, &path)) {
            self.blocked.push(path);
        }
    }

    fn system(all: bool) -> Self {
        // Unit tests explicitly supply their own isolated roots.
        if cfg!(test) {
            return Self::default();
        }
        Self::discover(all)
    }

    fn discover(all: bool) -> Self {
        let home = known(&FOLDERID_Profile).as_deref().and_then(local_profile);
        let mut roots = Self::default();
        roots.exclude_location(&std::env::temp_dir());
        for key in [
            "TEMP",
            "TMP",
            "SystemRoot",
            "ProgramFiles",
            "ProgramFiles(x86)",
            "ProgramData",
            "LOCALAPPDATA",
            "APPDATA",
        ] {
            if let Some(path) = std::env::var_os(key) {
                roots.exclude_location(Path::new(&path));
            }
        }
        let mut ids = HashSet::new();
        if let Some((home, home_id)) = home {
            if let Some(parent) = home.parent() {
                roots.blocked.push(parent.to_owned());
            }
            roots.blocked.push(home.clone());
            ids.insert(home_id);
            roots.home = Some(home);
        }
        if all {
            if let Some(profiles) = known(&FOLDERID_UserProfiles) {
                roots.blocked.push(profiles);
            }
            // Prefer the same drive letter as the current profile.
            if let Some(root) = roots.home.as_deref().and_then(|p| p.ancestors().last()) {
                roots.drives.push(root.to_owned());
            }
            let mask = unsafe { GetLogicalDrives() };
            for i in 0..26u8 {
                if mask & (1 << i) != 0
                    && let Some((root, id)) = fixed(char::from(b'A' + i))
                    && ids.insert(id)
                {
                    roots.drives.push(root);
                }
            }
        }
        roots
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Area {
    Favorite,
    Profile,
    Volume,
}

struct Folder {
    path: PathBuf,
    depth: u8,
    area: Area,
}

impl Folder {
    fn child(&self, name: &str) -> Area {
        if self.depth == 0
            && self.area == Area::Profile
            && matches!(
                name.to_ascii_lowercase().as_str(),
                "desktop" | "downloads" | "documents" | "pictures" | "music" | "videos"
            )
        {
            Area::Favorite
        } else {
            self.area
        }
    }

    fn penalty(&self) -> i32 {
        let area = match self.area {
            Area::Favorite => 0,
            Area::Profile => 100,
            Area::Volume => 200,
        };
        area + i32::from(self.depth)
    }
}

struct Name {
    value: Box<str>,
    directory: bool,
}

struct Listing {
    modified: u64,
    entries: Arc<[Name]>,
}

#[derive(Default)]
struct Cache {
    folders: HashMap<PathBuf, Listing>,
    bytes: usize,
    since: Option<Instant>,
    all: bool,
}

impl Cache {
    fn prepare(&mut self, all: bool) {
        if self.all != all || self.since.is_none_or(|t| t.elapsed() >= CACHE_AGE) {
            *self = Self {
                since: Some(Instant::now()),
                all,
                ..Self::default()
            };
        }
    }

    fn get(&self, path: &Path, modified: u64) -> Option<Arc<[Name]>> {
        let old = self.folders.get(path)?;
        (old.modified == modified).then(|| old.entries.clone())
    }
}

// Keep at most LIMIT items, sorted even in intermediate replies. Ties use the
// complete path so the final order is independent of enumeration order.
#[derive(Default)]
struct Best {
    items: Vec<Hit>,
}

impl Best {
    fn offer(&mut self, hit: Hit, cached: bool) -> bool {
        let at = self
            .items
            .partition_point(|prev| (prev.score, &prev.path) < (hit.score, &hit.path));
        if at >= LIMIT || self.items.iter().any(|e| same_path(&e.path, &hit.path)) {
            return false;
        }
        if cached {
            let Ok(meta) = fs::symlink_metadata(&hit.path) else {
                return false;
            };
            if meta.is_dir() != hit.directory || meta.file_attributes() & EXCLUDED != 0 {
                return false;
            }
        }
        self.items.insert(at, hit);
        self.items.truncate(LIMIT);
        true
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    if a.as_os_str().eq_ignore_ascii_case(b.as_os_str()) {
        return true;
    }
    let (Some(a), Some(b)) = (a.to_str(), b.to_str()) else {
        return false;
    };
    a.len() == b.len()
        && !a.is_ascii()
        && a.chars()
            .flat_map(char::to_lowercase)
            .eq(b.chars().flat_map(char::to_lowercase))
}

struct Walk<'a> {
    worker: &'a Mailbox,
    id: u64,
    cache: &'a mut Cache,
    query: Query,
    pending: VecDeque<Folder>,
    blocked: Vec<PathBuf>,
    best: Best,
    dirty: bool,
    next_update: Instant,
    work: usize,
}

impl<'a> Walk<'a> {
    fn run(worker: &'a Mailbox, id: u64, roots: Roots, cache: &'a mut Cache, query: Query) {
        let mut pending = VecDeque::new();
        if let Some(home) = roots.home {
            pending.push_back(Folder {
                path: home,
                depth: 0,
                area: Area::Profile,
            });
        }
        for path in roots.drives {
            pending.push_back(Folder {
                path,
                depth: 0,
                area: Area::Volume,
            });
        }
        let mut walk = Self {
            worker,
            id,
            cache,
            query,
            pending,
            blocked: roots.blocked,
            best: Best::default(),
            dirty: false,
            next_update: Instant::now(),
            work: 0,
        };
        while let Some(folder) = walk.pending.pop_front() {
            if !walk.step(32) {
                return;
            }
            walk.directory(folder);
        }
        worker.publish(id, &walk.best.items, false);
    }

    fn step(&mut self, cost: usize) -> bool {
        if !self.worker.live(self.id) {
            return false;
        }
        if self.dirty && Instant::now() >= self.next_update {
            self.worker.publish(self.id, &self.best.items, true);
            self.next_update = Instant::now() + UPDATE;
            self.dirty = false;
        }
        self.work += cost;
        if self.work >= 1024 {
            thread::sleep(Duration::from_millis(2));
            self.work = 0;
        }
        self.worker.live(self.id)
    }

    fn directory(&mut self, folder: Folder) {
        let path = &folder.path;
        let Ok(meta) = fs::symlink_metadata(path) else {
            return;
        };
        // A volume root may itself carry SYSTEM and HIDDEN.
        let root = folder.area == Area::Volume && folder.depth == 0;
        if !meta.is_dir()
            || (!root && meta.file_attributes() & EXCLUDED != 0)
            || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
        {
            return;
        }
        // A profile relocated outside the standard profile tree must not be
        // enumerated. Probe the marker by metadata only, never open its data.
        if folder.area == Area::Volume
            && !root
            && !matches!(fs::symlink_metadata(path.join("NTUSER.DAT")),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound)
        {
            return;
        }

        let modified = meta.last_write_time();
        if let Some(entries) = self.cache.get(path, modified) {
            for entry in entries.iter() {
                if !self.step(1) {
                    return;
                }
                self.accept(&folder, &entry.value, entry.directory, true);
            }
            return;
        }

        let Ok(entries) = fs::read_dir(path) else {
            return;
        };
        // Only complete listings are reusable. At the memory limit keep
        // walking, without dropping results or retaining additional paths.
        let mut saved = Vec::new();
        let mut cost = 192 + path.as_os_str().len();
        let mut keep = self.cache.bytes + cost <= CACHE_BYTES;
        for entry in entries {
            if !self.step(1) {
                return;
            }
            let Ok(entry) = entry else {
                keep = false;
                continue;
            };
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let Ok(meta) = entry.metadata() else {
                keep = false;
                continue;
            };
            let directory = meta.is_dir();
            if !visible(&name, directory, meta.file_attributes()) {
                continue;
            }
            self.accept(&folder, &name, directory, false);
            if keep {
                cost += name.len() + 48;
                if cost > 128 * 1024 || self.cache.bytes + cost > CACHE_BYTES {
                    keep = false;
                    saved = Vec::new();
                } else {
                    saved.push(Name {
                        value: name.into_boxed_str(),
                        directory,
                    });
                }
            }
        }
        if keep && self.cache.bytes + cost <= CACHE_BYTES && self.worker.live(self.id) {
            self.cache.bytes += cost;
            self.cache.folders.insert(
                folder.path,
                Listing {
                    modified,
                    entries: saved.into(),
                },
            );
        }
    }

    fn accept(&mut self, parent: &Folder, name: &str, directory: bool, cached: bool) {
        let score = self.query.rank(name, directory).filter(|r| {
            self.best.items.len() < LIMIT
                || *r + parent.penalty() <= self.best.items[LIMIT - 1].score
        });
        if !directory && score.is_none() {
            return;
        }
        let path = parent.path.join(name);
        if path.as_os_str().len() > MAX_PATH_BYTES
            || (directory && self.blocked.iter().any(|p| same_path(p, &path)))
        {
            return;
        }
        if let Some(rank) = score {
            let hit = Hit {
                path: path.clone(),
                directory,
                score: rank + parent.penalty(),
            };
            self.dirty |= self.best.offer(hit, cached);
        }
        if !directory || parent.depth >= MAX_DEPTH {
            return;
        }
        let child = Folder {
            path,
            depth: parent.depth + 1,
            area: parent.child(name),
        };
        if self.pending.len() >= MAX_PENDING {
            // Bound the breadth-first queue. Wide trees spill into a bounded
            // depth-first visit rather than losing all remaining siblings.
            if self.step(32) {
                self.directory(child);
            }
        } else if child.area == Area::Favorite && parent.depth == 0 {
            self.pending.push_front(child);
        } else {
            self.pending.push_back(child);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    #[ignore = "read-only check of attached volume types and profile metadata; never enumerates files"]
    fn attached_local_volumes_are_discovered_without_enumerating_files() {
        let _apartment = super::super::os::Apartment::new();
        let roots = Roots::discover(true);
        assert!(!roots.drives.is_empty());
        assert!(roots.home.is_some());
        let mut ids = HashSet::new();
        for root in &roots.drives {
            let Some(Component::Prefix(prefix)) = root.components().next() else {
                panic!("missing drive")
            };
            let Prefix::Disk(letter) = prefix.kind() else {
                panic!("nonlocal root")
            };
            let (path, id) = fixed(char::from(letter)).unwrap();
            assert!(same_path(&path, root));
            assert!(ids.insert(id));
        }
        println!(
            "fixed volumes={}, profile={}, blocked roots={}",
            ids.len(),
            roots.home.is_some(),
            roots.blocked.len()
        );
        assert!(Roots::discover(false).drives.is_empty());
    }

    #[test]
    fn rapid_refresh_and_reopen_keep_cache_invalidation_through_typing() {
        let pending = Mailbox::default();
        let post = |text: &str| {
            pending.post(Command::Find {
                text: text.to_owned(),
                all: true,
                ready: Instant::now(),
                reset: false,
            })
        };
        pending.post(Command::Clear);
        post("doc");
        post("docs");
        assert!(
            matches!(pending.wait(), (_,Command::Find {reset:true, text, ..}) if text == "docs")
        );
        post("docs2");
        assert!(matches!(
            pending.wait(),
            (_, Command::Find { reset: false, .. })
        ));
    }

    fn query(text: &str) -> Query {
        Query::new(query_text(text).unwrap())
    }

    #[test]
    fn layout_extension_and_unordered_terms_match_names_only() {
        for text in ["", " ", "а ", "z", "*.*"] {
            assert!(query_text(text).is_none());
        }
        assert!(query("图").rank("图纸.png", false).is_some());
        assert!(query("март отчет").rank("отчет март.pdf", false).is_some());
        assert!(query("jnxtn.pdf").rank("отчет.pdf", false).is_some());
        assert!(query("кузщке").rank("report.pdf", false).is_some());
        assert!(query("*.PDF отчЁт").rank("отчет 40.pdf", false).is_some());
        assert!(query(".pdf").rank("draft.pdf.bak", false).is_none());
        assert!(query(".pdf").rank("draft.pdf", true).is_none());
        assert!(query("budget march").rank("march.csv", false).is_none());
        let rank = |s| query("plan").rank(s, false).unwrap();
        assert!(rank("plan") < rank("plan.pdf"));
        assert!(rank("plan.pdf") < rank("planet.txt"));
        assert!(rank("planet.txt") < rank("my_plan.txt"));
    }

    #[test]
    fn relocated_temporary_and_system_paths_are_excluded_by_location() {
        let mut roots = Roots::default();
        for path in [
            r"D:\Данные\A\..\Промежуточные\",
            r"d:\данные\промежуточные",
            r"\\?\C:\SysRoot\",
            r"\\server\shared\staging",
            r"D:\",
            r"X:\..\Data",
            "relative",
        ] {
            roots.exclude_location(Path::new(path));
        }
        assert_eq!(roots.blocked.len(), 2);
        assert!(same_path(
            &roots.blocked[0],
            Path::new(r"D:\ДАННЫЕ\Промежуточные")
        ));
        assert!(same_path(&roots.blocked[1], Path::new(r"C:\SysRoot")));
        assert!(!same_path(
            &roots.blocked[0],
            Path::new(r"D:\Названия\Промежуточные")
        ));
    }

    #[test]
    fn ignores_special_entries_before_descent() {
        for name in [
            ".git",
            "CACHE",
            "AppData",
            "Node_Modules",
            "Users",
            "Temp",
            "Windows",
        ] {
            assert!(!visible(name, true, 0));
        }
        for name in [
            "..",
            "~$notes.docx",
            "image.tmp",
            "track.part",
            "abc.txt:stream",
        ] {
            assert!(!visible(name, false, 0));
        }
        for bit in 0..32 {
            if EXCLUDED & (1 << bit) != 0 {
                assert!(!visible("report", true, 1 << bit));
                assert!(!visible("report.txt", false, 1 << bit));
            }
        }
        assert!(visible("Каталог", true, 0));
        assert!(visible("notes.txt", false, 0));
    }

    #[test]
    fn bounded_hits_are_sorted_and_unique_across_arrival_orders() {
        let run = |order: Vec<usize>| {
            let mut list = Best::default();
            for index in order {
                let hit = Hit {
                    path: format!("C:\\Files\\sample-{index:03}.txt").into(),
                    directory: false,
                    score: (index % 4) as i32,
                };
                list.offer(hit.clone(), false);
                assert!(!list.offer(hit, false));
            }
            list.items
        };
        let first = run((0..100).collect());
        assert_eq!(first.len(), LIMIT);
        assert_eq!(first, run((0..100).rev().collect()));
        assert!(first.windows(2).all(|p| p[0].score <= p[1].score));
    }

    #[test]
    fn cancelling_switching_scope_and_typing_reject_old_replies() {
        let mut search = Search::default();
        search.set("x", false);
        assert!(!search.busy() && search.worker.is_none());
        // Drive the mailbox directly. No system worker or scan is started.
        let worker = Arc::new(Mailbox::default());
        search.worker = Some(worker.clone());
        search.set("notes", false);
        assert!(search.busy() && search.poll());
        let previous = worker.generation.load(Ordering::Acquire);
        search.set("notes", true);
        assert!(!worker.live(previous));
        let current = worker.generation.load(Ordering::Acquire);
        let sample = Hit {
            path: "notes.txt".into(),
            directory: false,
            score: 0,
        };
        worker.publish(current, std::slice::from_ref(&sample), true);
        assert!(search.poll() && search.busy());
        assert_eq!(search.hits(), std::slice::from_ref(&sample));
        worker.publish(current, std::slice::from_ref(&sample), false);
        search.set("novel", true);
        assert!(search.poll() && search.hits().is_empty() && search.busy());
        worker.publish(current, &[sample], false);
        assert!(!search.poll());
        search.set("", true);
        assert!(search.poll() && search.hits().is_empty() && !search.busy());
    }

    struct Fixture(PathBuf);

    impl Fixture {
        fn create() -> Self {
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir()
                .join(format!("Lunokray-search-{}-{nonce}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            if self.0.parent() == Some(std::env::temp_dir().as_path())
                && self
                    .0
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("Lunokray-search-")
            {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
    }

    #[test]
    fn own_tree_respects_scope_cache_limits_and_user_folder_priority() {
        let fixture = Fixture::create();
        let profile = fixture.0.join("MyProfile");
        let volume = fixture.0.join("Disk");
        let public = volume.join("Work");
        let private = volume.join("OtherHome");
        let blocked = volume.join("ProfileRoot");
        let documents = profile.join("Documents");
        let hidden = profile.join("AppData");
        for folder in [&public, &private, &blocked, &documents, &hidden] {
            fs::create_dir_all(folder).unwrap();
            fs::write(folder.join("Report.csv"), []).unwrap();
        }
        fs::write(private.join("NTUSER.DAT"), []).unwrap();
        fs::write(documents.join("unrelated.txt"), b"report").unwrap();
        fs::create_dir(documents.join("Report archive")).unwrap();
        let run = |all: bool, cache: &mut Cache| {
            let roots = Roots {
                home: Some(profile.clone()),
                drives: if all {
                    vec![volume.clone()]
                } else {
                    Vec::new()
                },
                blocked: vec![blocked.clone()],
            };
            let mailbox = Mailbox::default();
            Walk::run(&mailbox, 0, roots, cache, query("report"));
            let reply = mailbox.output.into_inner().unwrap().unwrap();
            assert!(!reply.busy);
            reply.hits
        };
        let mut cache = Cache::default();
        cache.prepare(false);
        let local = run(false, &mut cache);
        assert_eq!(local.len(), 2);
        assert!(local.iter().any(|h| h.directory));
        assert!(local.iter().all(|h| h.path.starts_with(&documents)));
        cache.prepare(true);
        assert!(cache.folders.is_empty());
        let all = run(true, &mut cache);
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].path, documents.join("Report.csv"));
        assert_eq!(all[1].path, public.join("Report.csv"));
        assert_eq!(all, run(true, &mut cache));
        let mut full = Cache {
            bytes: CACHE_BYTES,
            ..Cache::default()
        };
        assert_eq!(all, run(true, &mut full));
        assert!(full.folders.is_empty());
    }
}
