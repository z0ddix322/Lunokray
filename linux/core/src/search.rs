//! One bounded, name-only search per invocation. Stdout is newline-delimited
//! JSON. No background service, index, file contents or stored queries.
use std::{
    collections::{BinaryHeap, HashMap, HashSet, VecDeque},
    env,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawFd,
    },
    path::{Component, Path, PathBuf},
    time::{Duration, Instant},
};

const MAX_RESULTS: usize = 100;
const MAX_ENTRIES: usize = 200_000;
const MAX_FOLDERS: usize = 24_000;
const MAX_PENDING: usize = 64;
const MAX_DEPTH: u32 = 40;
const BUDGET: Duration = Duration::from_millis(1500);

struct Options {
    home_only: bool,
    roots: Vec<PathBuf>,
    limit: usize,
}

impl Options {
    fn parse(args: &[String]) -> Result<Self, String> {
        let mut options = Self {
            home_only: false,
            roots: Vec::new(),
            limit: 60,
        };
        let mut args = args.iter();
        while let Some(flag) = args.next() {
            match flag.as_str() {
                "--home-only" => options.home_only = true,
                "--limit" => {
                    options.limit = args
                        .next()
                        .and_then(|n| n.parse().ok())
                        .filter(|n| (1..=MAX_RESULTS).contains(n))
                        .ok_or("--limit must be between 1 and 100")?;
                }
                "--root" => {
                    let path = args
                        .next()
                        .filter(|s| !s.is_empty() && !s.starts_with("--"))
                        .ok_or("--root requires a directory")?;
                    if options.roots.len() >= 32 {
                        return Err("At most 32 search roots are supported".into());
                    }
                    // Do not canonicalize: it would follow symlinks or touch
                    // remote mounts before the directory has been checked.
                    let root = std::path::absolute(path).map_err(|e| e.to_string())?;
                    if root.components().any(|c| c == Component::ParentDir) {
                        return Err("Search roots cannot contain '..'".into());
                    }
                    options.roots.push(root);
                }
                _ => return Err("Unexpected search option".into()),
            }
        }
        if options.home_only && !options.roots.is_empty() {
            return Err("Use either --home-only or --root".into());
        }
        Ok(options)
    }
}

fn normalize(text: &str) -> String {
    text.trim().to_lowercase().replace('ё', "е")
}

// Same per-word keyboard layout fallback as the Windows launcher.
fn alternative(word: &str) -> String {
    let (stem, extension) = word
        .rsplit_once('.')
        .map_or((word, ""), |(s, _)| (s, &word[s.len()..]));
    let en = "qwertyuiop[]asdfghjkl;'zxcvbnm,.";
    let ru = "йцукенгшщзхъфывапролджэячсмитьбю";
    let (from, to) = if stem.chars().any(|c| matches!(c, 'а'..='я')) {
        (ru, en)
    } else {
        (en, ru)
    };
    let mut other: String = stem
        .chars()
        .map(|c| {
            from.chars()
                .position(|v| v == c)
                .and_then(|i| to.chars().nth(i))
                .unwrap_or(c)
        })
        .collect();
    other.push_str(extension);
    if other == word {
        String::new()
    } else {
        other
    }
}

// Anchored glob. '?' consumes one Unicode scalar, not a byte. A mismatch
// retries only the most recent '*', avoiding a recursive backtracking tree.
fn glob(pattern: &str, name: &str) -> bool {
    let (mut p, mut text) = (pattern, name);
    let mut star = None;
    while let Some(c) = text.chars().next() {
        match p.chars().next() {
            Some('*') => {
                p = p.trim_start_matches('*');
                if p.is_empty() {
                    return true;
                }
                star = Some((p, text));
            }
            Some(x) if x == '?' || x == c => {
                p = &p[x.len_utf8()..];
                text = &text[c.len_utf8()..];
            }
            _ => {
                let Some((rest, retry)) = star else {
                    return false;
                };
                let Some(skip) = retry.chars().next() else {
                    return false;
                };
                p = rest;
                text = &retry[skip.len_utf8()..];
                star = Some((p, text));
            }
        }
    }
    p.trim_start_matches('*').is_empty()
}

enum Word {
    Extension(String),
    Glob(String),
    Literal(String, String),
}

struct Query {
    text: String,
    words: Vec<Word>,
}

impl Query {
    fn new(raw: &str) -> Option<Self> {
        if raw.len() > 1024 || raw.contains('/') || !raw.chars().any(char::is_alphanumeric) {
            return None;
        }
        let text = normalize(raw);
        let mut chars = text.chars().filter(|c| !c.is_whitespace());
        let han = matches!(chars.next()?, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}'
            | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{323af}');
        if !han && chars.next().is_none() {
            return None;
        }
        let words: Vec<_> = text
            .split_whitespace()
            .map(|token| {
                let suffix = token.strip_prefix('*').unwrap_or(token);
                if suffix.starts_with('.') && suffix.len() > 1 && !suffix.contains(['*', '?']) {
                    Word::Extension(suffix.to_owned())
                } else if token.contains(['*', '?']) {
                    Word::Glob(token.to_owned())
                } else {
                    Word::Literal(token.to_owned(), alternative(token))
                }
            })
            .collect();
        (words.len() <= 32).then_some(Self { text, words })
    }

    fn rank(&self, name: &str, directory: bool) -> Option<u32> {
        let name = normalize(name);
        let (mut alternate, mut prefix, mut boundary) = (false, false, true);
        for word in &self.words {
            match word {
                Word::Extension(ext) if directory || !name.ends_with(ext) => return None,
                Word::Glob(mask) if !glob(mask, &name) => return None,
                Word::Literal(literal, other) => {
                    let pos = if let Some(i) = name.find(literal) {
                        i
                    } else if !other.is_empty() {
                        alternate = true;
                        name.find(other)?
                    } else {
                        return None;
                    };
                    prefix |= pos == 0;
                    boundary &= !name[..pos].ends_with(char::is_alphanumeric);
                }
                _ => (),
            }
        }
        let class = if name == self.text {
            0
        } else if !directory && name.rsplit_once('.').is_some_and(|(s, _)| s == self.text) {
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
        let extra = name
            .chars()
            .count()
            .saturating_sub(self.text.chars().count())
            .min(99) as u32;
        Some(class * 1024 + u32::from(alternate) * 512 + extra)
    }
}

// A mount beneath the home directory can be remote. Consult mountinfo
// before even asking for an entry's type. Unknown filesystems, automounts,
// network shares and arbitrary FUSE providers are not assumed to be local.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Volume {
    Local,
    Volatile,
    Blocked,
}

type Mounts = HashMap<PathBuf, Volume>;

fn mounts(data: &str) -> Mounts {
    let mut table = Mounts::new();
    for line in data.lines() {
        let Some((fields, info)) = line.split_once(" - ") else {
            continue;
        };
        let Some(raw) = fields.split_ascii_whitespace().nth(4) else {
            continue;
        };
        let path = raw
            .replace("\\040", " ")
            .replace("\\011", "\t")
            .replace("\\012", "\n")
            .replace("\\134", "\\");
        let mut parts = info.split_ascii_whitespace();
        let kind = match parts.next().unwrap_or_default() {
            "ext2" | "ext3" | "ext4" | "xfs" | "btrfs" | "zfs" | "f2fs" | "bcachefs" | "jfs"
            | "reiserfs" | "vfat" | "exfat" | "msdos" | "ntfs" | "ntfs3" | "hfs" | "hfsplus"
            | "udf" | "iso9660" | "overlay" | "rootfs" => Volume::Local,
            "fuseblk" if parts.next().is_some_and(|p| p.starts_with("/dev/")) => Volume::Local,
            "tmpfs" | "ramfs" => Volume::Volatile,
            _ => Volume::Blocked,
        };
        // Conservatively reject stacked mounts if any layer is remote.
        let v = table.entry(PathBuf::from(path)).or_insert(kind);
        *v = (*v).max(kind);
    }
    table
}

fn read_mounts() -> Result<Mounts, String> {
    let mut data = Vec::new();
    const MAX: u64 = 4 * 1024 * 1024;
    File::open("/proc/self/mountinfo")
        .and_then(|f| f.take(MAX + 1).read_to_end(&mut data))
        .map_err(|e| format!("Cannot inspect local mounts: {e}"))?;
    let table = mounts(&String::from_utf8_lossy(&data));
    if data.len() as u64 > MAX || !table.contains_key(Path::new("/")) {
        return Err("Incomplete mount table".into());
    }
    Ok(table)
}

fn system_tree(path: &Path) -> bool {
    if path.starts_with("/run/media") {
        return false;
    }
    matches!(
        path.iter().nth(1).and_then(|n| n.to_str()),
        Some(
            "bin"
                | "boot"
                | "dev"
                | "efi"
                | "etc"
                | "lib"
                | "lib32"
                | "lib64"
                | "libx32"
                | "nix"
                | "opt"
                | "proc"
                | "run"
                | "sbin"
                | "snap"
                | "srv"
                | "sys"
                | "usr"
                | "var"
        )
    )
}

fn excluded(name: &str, directory: bool) -> bool {
    if name.starts_with('.') || name.starts_with("~$") || name.ends_with('~') {
        return true;
    }
    let lower = name.to_ascii_lowercase();
    if directory {
        matches!(
            lower.as_str(),
            "tmp"
                | "temp"
                | "cache"
                | "caches"
                | "lost+found"
                | "node_modules"
                | "target"
                | "__pycache__"
                | "venv"
                | "windows"
                | "windows.old"
                | "programdata"
                | "program files"
                | "program files (x86)"
                | "system volume information"
                | "$recycle.bin"
                | "appdata"
        )
    } else {
        matches!(lower.as_str(), "thumbs.db" | "desktop.ini" | "ntuser.dat")
            || lower.rsplit_once('.').is_some_and(|(_, ext)| {
                matches!(
                    ext,
                    "tmp" | "temp" | "part" | "partial" | "crdownload" | "download" | "swp"
                )
            })
    }
}

// Root /home is not scanned wholesale. Individual profiles can share a disk.
// Explicit paths are allowed on tmpfs for sandboxed clients and test fixtures.
fn roots(options: &Options, table: &Mounts, home: Option<&Path>) -> Vec<PathBuf> {
    if !options.roots.is_empty() {
        return options.roots.clone();
    }
    let mut roots: Vec<_> = home
        .filter(|p| p.is_absolute() && *p != Path::new("/"))
        .map(Path::to_owned)
        .into_iter()
        .collect();
    if !options.home_only {
        let mut disks: Vec<_> = table
            .iter()
            .filter(|(p, v)| {
                **v == Volume::Local
                    && !p.starts_with("/home")
                    && !p.starts_with("/root")
                    && !p.starts_with("/tmp")
                    && !system_tree(p)
                    && !p
                        .iter()
                        .any(|name| name.to_str().map_or(true, |s| excluded(s, true)))
            })
            .map(|(p, _)| p.clone())
            .collect();
        disks.sort();
        roots.extend(disks);
    }
    roots
}

// Open one path component at a time, anchored at an already open directory.
// Linux O_DIRECTORY | O_NOFOLLOW prevents a symlink swap between enumeration
// and descent, and avoids blocking on special files substituted for folders.
fn open_folder(path: &Path) -> io::Result<File> {
    let flags = if cfg!(any(
        target_arch = "arm",
        target_arch = "aarch64",
        target_arch = "powerpc",
        target_arch = "powerpc64"
    )) {
        (1 << 14) | (1 << 15)
    } else {
        (1 << 16) | (1 << 17)
    };
    OpenOptions::new().read(true).custom_flags(flags).open(path)
}

fn fd_path(dir: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", dir.as_raw_fd()))
}

fn open_root(root: &Path, table: &Mounts) -> Option<File> {
    if !root.is_absolute()
        || system_tree(root)
        || root.as_os_str().len() > 4096
        || root
            .ancestors()
            .any(|p| table.get(p) == Some(&Volume::Blocked))
    {
        return None;
    }
    let mut dir = open_folder(Path::new("/")).ok()?;
    for part in root.components() {
        match part {
            Component::RootDir | Component::CurDir => continue,
            Component::Normal(name) if !name.to_str()?.starts_with('.') => {
                dir = open_folder(&fd_path(&dir).join(name)).ok()?;
            }
            _ => return None,
        }
    }
    Some(dir)
}

#[derive(Eq, PartialEq, Ord, PartialOrd, Debug)]
struct Hit {
    score: u32,
    path: PathBuf,
    directory: bool,
}

struct Folder {
    path: PathBuf,
    dir: File,
    depth: u32,
}

struct Walk<'a> {
    table: &'a Mounts,
    query: &'a Query,
    deadline: Instant,
    limit: usize,
    entries: usize,
    pending: VecDeque<Folder>,
    visited: HashSet<(u64, u64)>,
    best: BinaryHeap<Hit>,
}

impl<'a> Walk<'a> {
    fn full(&self) -> bool {
        self.entries >= MAX_ENTRIES || Instant::now() >= self.deadline
    }

    fn enqueue(&mut self, path: PathBuf, dir: File, depth: u32) {
        let Ok(meta) = dir.metadata() else {
            return;
        };
        if self.visited.len() >= MAX_FOLDERS || !self.visited.insert((meta.dev(), meta.ino())) {
            return;
        }
        let folder = Folder { path, dir, depth };
        if self.pending.len() >= MAX_PENDING {
            // Bounded depth-first overflow keeps the queue and FD count small.
            self.visit(folder);
        } else {
            self.pending.push_back(folder);
        }
    }

    fn visit(&mut self, folder: Folder) {
        if self.full() {
            return;
        }
        let Ok(entries) = fs::read_dir(fd_path(&folder.dir)) else {
            return;
        };
        for result in entries {
            if self.full() {
                break;
            }
            self.entries += 1;
            let Ok(entry) = result else {
                continue;
            };
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            let path = folder.path.join(name);
            if path.as_os_str().len() > 4096
                || self.table.get(&path).is_some_and(|v| *v != Volume::Local)
                || (folder.path == Path::new("/")
                    && (system_tree(&path)
                        || matches!(
                            name,
                            "home" | "root" | "mnt" | "media" | "tmp" | "swapfile" | "swap.img"
                        )))
            {
                continue;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let directory = kind.is_dir();
            if !(directory || kind.is_file()) || excluded(name, directory) {
                continue;
            }
            if let Some(rank) = self.query.rank(name, directory) {
                let score = rank + folder.depth;
                let candidate = Hit {
                    score,
                    directory,
                    path: path.clone(),
                };
                if self.best.len() < self.limit {
                    self.best.push(candidate);
                } else if let Some(mut worst) = self.best.peek_mut() {
                    if candidate < *worst {
                        *worst = candidate;
                    }
                }
            }
            if directory && folder.depth < MAX_DEPTH && self.visited.len() < MAX_FOLDERS {
                if let Ok(child) = open_folder(&entry.path()) {
                    self.enqueue(path, child, folder.depth + 1);
                }
            }
        }
    }

    fn search(
        query: &'a Query,
        options: &Options,
        table: &'a Mounts,
        home: Option<&Path>,
    ) -> Vec<Hit> {
        let mut walk = Self {
            query,
            table,
            limit: options.limit,
            entries: 0,
            deadline: Instant::now() + BUDGET,
            pending: VecDeque::new(),
            visited: HashSet::new(),
            best: BinaryHeap::new(),
        };
        for root in roots(options, table, home) {
            if walk.full() {
                break;
            }
            if let Some(dir) = open_root(&root, table) {
                walk.enqueue(root, dir, 0);
            }
        }
        while let Some(folder) = walk.pending.pop_front() {
            if walk.full() {
                break;
            }
            walk.visit(folder);
        }
        walk.best.into_sorted_vec()
    }
}

fn write_hit(out: &mut impl Write, hit: &Hit) -> io::Result<()> {
    let Some(path) = hit.path.to_str() else {
        return Ok(());
    };
    write!(out, "{{\"path\":\"")?;
    for c in path.chars() {
        match c {
            '"' | '\\' => write!(out, "\\{c}")?,
            _ if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') => {
                write!(out, "\\u{:04x}", u32::from(c))?
            }
            _ => write!(out, "{c}")?,
        }
    }
    writeln!(
        out,
        "\",\"directory\":{},\"score\":{}}}",
        hit.directory, hit.score
    )
}

pub fn run(args: &[String]) -> Result<(), String> {
    let (text, args) = args
        .split_first()
        .ok_or("Usage: search QUERY [--home-only | --root DIR ...] [--limit N]")?;
    let options = Options::parse(args)?;
    let Some(query) = Query::new(text) else {
        return Ok(());
    };
    let table = read_mounts()?;
    let home = env::var_os("HOME").map(PathBuf::from);
    let hits = Walk::search(&query, &options, &table, home.as_deref());
    let mut out = io::stdout().lock();
    for hit in hits {
        if let Err(e) = write_hit(&mut out, &hit) {
            if e.kind() == io::ErrorKind::BrokenPipe {
                break;
            }
            return Err(e.to_string());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        ffi::OsString,
        os::unix::{ffi::OsStringExt, fs::symlink},
        time::{SystemTime, UNIX_EPOCH},
    };

    struct Tree(PathBuf);

    impl Tree {
        fn new() -> Self {
            let time = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let root =
                env::temp_dir().join(format!("lunokray-search-{}-{time}", std::process::id()));
            fs::create_dir(&root).unwrap();
            Self(root)
        }

        fn file(&self, name: &str) {
            let path = self.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"secret needle in file content").unwrap();
        }

        fn query(&self, text: &str, limit: usize, table: &Mounts) -> Vec<Hit> {
            let options = Options {
                roots: vec![self.0.clone(), self.0.clone()],
                home_only: false,
                limit,
            };
            Walk::search(&Query::new(text).unwrap(), &options, table, None)
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn unicode_layout_and_globs() {
        for invalid in ["", " ", "а ", "z", "*.*", "../notes"] {
            assert!(Query::new(invalid).is_none());
        }
        let matches = |q, name| Query::new(q).unwrap().rank(name, false).is_some();
        assert!(matches("图", "图纸.png"));
        assert!(matches("март отчет", "Отчёт МАРТ.pdf"));
        assert!(matches("jnxtn.pdf", "отчёт.pdf"));
        assert!(matches("кузщке", "report.pdf"));
        assert!(matches("*.PDF отчЁт", "отчет 40.pdf"));
        assert!(matches("图?稿*.pdf", "图文稿4.PDF"));
        assert!(!matches("图?稿*.pdf", "图稿.pdf"));
        assert!(matches("*?***b?a", "aabbba"));
        assert!(!matches(".pdf", "draft.pdf.bak"));
        assert!(Query::new("*.pdf")
            .unwrap()
            .rank("draft.pdf", true)
            .is_none());
        assert!(!matches("budget march", "march.csv"));
    }

    #[test]
    fn refuses_ambiguous_scopes_and_invalid_limits() {
        let options =
            |args: &[&str]| Options::parse(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        for args in [
            &["--root"][..],
            &["--root", ""],
            &["--root", "/one/../two"],
            &["--home-only", "--root", "/tmp"],
            &["--limit", "0"],
            &["--limit", "101"],
            &["--limit", "-1"],
            &["--other"],
        ] {
            assert!(options(args).is_err());
        }
        let opt = options(&["--root", "/one", "--limit", "12", "--root", "/two"]).unwrap();
        assert_eq!(opt.roots.len(), 2);
        assert_eq!(opt.limit, 12);
    }

    #[test]
    fn filters_mounts_and_scopes_without_scanning_real_homes() {
        let info = "1 0 8:1 / / rw - ext4 /dev/sda1 rw\n\
                    2 1 0:2 / /tmp rw - tmpfs tmpfs rw\n\
                    3 1 0:3 / /home/user/cloud rw - fuse.sshfs host:/files rw\n\
                    4 1 8:4 / /media/Big\\040Disk rw shared:1 - exfat /dev/sdb1 rw\n\
                    5 1 0:5 / /media/public rw - nfs4 host:/path rw\n\
                    6 1 0:6 / /mnt/auto rw - autofs systemd-1 rw\n\
                    7 1 8:7 / /var/lib/data rw - ext4 /dev/sdc1 rw";
        let table = mounts(info);
        let mut options = Options::parse(&[]).unwrap();
        let home = Path::new("/home/user");
        assert_eq!(
            roots(&options, &table, Some(home)),
            [
                home.to_owned(),
                PathBuf::from("/"),
                PathBuf::from("/media/Big Disk")
            ]
        );
        assert!(open_root(Path::new("/home/user/cloud/child"), &table).is_none());
        options.home_only = true;
        assert_eq!(roots(&options, &table, Some(home)), [home.to_owned()]);
        assert!(roots(&options, &table, None).is_empty());
    }

    #[test]
    fn walks_only_requested_directories_and_never_opens_links() {
        let tree = Tree::new();
        let other = Tree::new();
        tree.file("Docs/Отчёт.pdf");
        tree.file("Docs/Отчёт.pdf.part");
        tree.file("Docs/Отчёт.pdf~");
        tree.file("Docs/.Отчёт.pdf");
        tree.file("tmp/отчёт.txt");
        tree.file("node_modules/отчёт.txt");
        tree.file(".private/отчёт.txt");
        tree.file("cloud/отчёт.txt");
        tree.file("Отчёт/child.txt");
        other.file("Docs/отчёт.txt");
        symlink(&other.0, tree.0.join("отчёт-link")).unwrap();
        symlink(&tree.0, tree.0.join("loop")).unwrap();
        symlink(other.0.join("Docs/отчёт.txt"), tree.0.join("отчёт-alias")).unwrap();
        fs::write(
            tree.0.join(OsString::from_vec(b"report\xff.pdf".to_vec())),
            b"",
        )
        .unwrap();
        let mut table = Mounts::new();
        table.insert(tree.0.join("cloud"), Volume::Blocked);
        assert!(open_root(&tree.0.join("отчёт-link/Docs"), &table).is_none());
        assert!(tree.query("secret needle", 10, &table).is_empty());
        let hits = tree.query("отчет", 10, &table);
        assert_eq!(hits.len(), 2);
        assert!(hits[0].directory);
        assert_eq!(hits[0].path, tree.0.join("Отчёт"));
        assert_eq!(hits[1].path, tree.0.join("Docs/Отчёт.pdf"));
        assert_eq!(tree.query("*.pdf", 10, &table).len(), 1);
    }

    #[test]
    fn home_and_repeated_roots_do_not_leak_into_each_other() {
        let tree = Tree::new();
        for area in ["home", "disk", "other"] {
            tree.file(&format!("{area}/entry.txt"));
        }
        let query = Query::new("entry").unwrap();
        let table = Mounts::new();
        let home = tree.0.join("home");
        let only_home = Options::parse(&["--home-only".into()]).unwrap();
        let hits = Walk::search(&query, &only_home, &table, Some(&home));
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].path, home.join("entry.txt"));
        let disk = tree.0.join("disk");
        let multiple = Options {
            roots: vec![home.clone(), disk.clone(), disk],
            home_only: false,
            limit: 5,
        };
        let hits = Walk::search(&query, &multiple, &table, Some(&home));
        assert_eq!(hits.len(), 2);
        assert!(hits
            .iter()
            .all(|h| !h.path.starts_with(tree.0.join("other"))));
    }

    #[test]
    fn wide_directory_does_not_drop_siblings_when_queue_fills() {
        let tree = Tree::new();
        for i in 0..MAX_PENDING + 3 {
            tree.file(&format!("folder-{i}/entry.txt"));
        }
        let hits = tree.query("entry", MAX_RESULTS, &Mounts::new());
        assert_eq!(hits.len(), MAX_PENDING + 3);
    }

    #[test]
    fn limited_results_sort_by_quality_then_path() {
        let tree = Tree::new();
        for path in ["my_plan.txt", "planet.txt", "plan.pdf", "plan", "plan.csv"] {
            tree.file(path);
        }
        let hits = tree.query("plan", 3, &Mounts::new());
        assert_eq!(
            hits.iter()
                .map(|h| h.path.file_name().unwrap().to_str().unwrap())
                .collect::<Vec<_>>(),
            ["plan", "plan.csv", "plan.pdf"]
        );
        assert!(hits[0].score < hits[1].score);
    }

    #[test]
    fn json_is_one_line_even_for_unusual_names() {
        let mut json = Vec::new();
        let hit = Hit {
            path: PathBuf::from("/图/\"\\\n\t\u{2028}"),
            score: 9,
            directory: false,
        };
        write_hit(&mut json, &hit).unwrap();
        assert_eq!(
            String::from_utf8(json).unwrap(),
            "{\"path\":\"/图/\\\"\\\\\\u000a\\u0009\\u2028\",\"directory\":false,\"score\":9}\n"
        );
    }
}
