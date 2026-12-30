//! Recent local documents, requested only after selecting the menu command.
//! The Shell supplies items for the chosen AppUserModelID. No profile parsing,
//! link resolution, background enumeration of other applications or logging.
use super::{Action, App, Apps, Cmd, Entry, Menu};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS},
        Storage::FileSystem::{
            FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
            FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_ATTRIBUTE_REPARSE_POINT, GetDriveTypeW,
            GetFileAttributesW, INVALID_FILE_ATTRIBUTES,
        },
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoTaskMemFree, CoUninitialize,
            },
            Registry::{
                HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW,
            },
        },
        UI::Shell::{
            ADLT_RECENT, ApplicationDocumentLists, Common::IObjectArray, IApplicationDocumentLists,
            IShellItem, SIGDN_FILESYSPATH,
        },
    },
    core::{HSTRING, PCWSTR, w},
};

const LIMIT: usize = 8;
const REQUEST: u32 = 24;
const WAIT: Duration = Duration::from_secs(5);
const DISABLED: &str = "Список отключён";
const FAILED: &str = "Список недоступен";
type Reply = Result<Vec<String>, &'static str>;

pub(super) struct Pending {
    receiver: Receiver<Reply>,
    deadline: Instant,
    cancelled: Arc<AtomicBool>,
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

// SetAppID must never be omitted. An implicit ID would refer to the panel.
pub(super) fn available(app: &App) -> bool {
    let model = app.model.as_str();
    app.can_launch()
        && !model.is_empty()
        && !model.starts_with("pid-")
        && model != "Orbita.Video"
        && model.encode_utf16().count() <= 128
        && model
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | '!'))
}

fn setting(hive: HKEY, path: PCWSTR, name: PCWSTR, enabled: u32) -> bool {
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    let result = unsafe {
        RegGetValueW(
            hive,
            path,
            name,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    };
    match result {
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => true,
        ERROR_SUCCESS => size == size_of::<u32>() as u32 && value == enabled,
        _ => false,
    }
}
fn enabled() -> bool {
    const ADVANCED: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced");
    const POLICIES: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Policies\\Explorer");
    setting(HKEY_CURRENT_USER, ADVANCED, w!("Start_TrackDocs"), 1)
        && [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
            .into_iter()
            .all(|hive| {
                setting(hive, POLICIES, w!("NoRecentDocsHistory"), 0)
                    && setting(hive, POLICIES, w!("NoRecentDocsMenu"), 0)
            })
}

fn component_ok(part: &str) -> bool {
    if part.is_empty()
        || part.ends_with(['.', ' '])
        || part.contains(['/', ':', '"', '|', '?', '*', '<', '>'])
        || part.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
    {
        return false;
    }
    let base = part
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    !matches!(
        base.as_str(),
        "AUX" | "CON" | "NUL" | "PRN" | "CONIN$" | "CONOUT$"
    ) && !["COM", "LPT"].into_iter().any(|prefix| {
        base.strip_prefix(prefix).is_some_and(|suffix| {
            (suffix.len() == 1 && suffix.as_bytes()[0].is_ascii_digit())
                || matches!(suffix, "¹" | "²" | "³")
        })
    })
}

fn document_path(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() < 5
        || bytes.len() > 4096
        || !bytes[0].is_ascii_alphabetic()
        || &bytes[1..3] != b":\\"
        || !value[3..].split('\\').all(component_ok)
    {
        return false;
    }
    let Some((base, ext)) = value.rsplit('\\').next().and_then(|s| s.rsplit_once('.')) else {
        return false;
    };
    !base.trim().is_empty()
        && matches!(
            ext.to_ascii_lowercase().as_str(),
            "txt"
                | "md"
                | "pdf"
                | "rtf"
                | "epub"
                | "fb2"
                | "doc"
                | "docx"
                | "odt"
                | "xls"
                | "xlsx"
                | "ods"
                | "csv"
                | "ppt"
                | "pptx"
                | "odp"
                | "png"
                | "jpg"
                | "jpeg"
                | "gif"
                | "webp"
                | "bmp"
                | "tif"
                | "tiff"
                | "heic"
                | "avif"
                | "mp4"
                | "mov"
                | "webm"
                | "mkv"
                | "avi"
                | "mp3"
                | "wav"
                | "ogg"
                | "m4a"
                | "flac"
        )
}

// Reject redirected folders, mapped network drives and cloud placeholders
// before looking at a descendant. Repeat the check immediately before launch.
fn local_document(value: &str) -> bool {
    if !document_path(value) {
        return false;
    }
    let mut file = PathBuf::from(&value[..3]);
    // DRIVE_REMOVABLE, DRIVE_FIXED, DRIVE_CDROM, DRIVE_RAMDISK.
    if !matches!(
        unsafe { GetDriveTypeW(&HSTRING::from(file.as_os_str())) },
        2 | 3 | 5 | 6
    ) {
        return false;
    }
    let skip = FILE_ATTRIBUTE_REPARSE_POINT.0
        | FILE_ATTRIBUTE_OFFLINE.0
        | FILE_ATTRIBUTE_RECALL_ON_OPEN.0
        | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0;
    let mut parts = value[3..].split('\\').peekable();
    while let Some(part) = parts.next() {
        file.push(part);
        let attrs = unsafe { GetFileAttributesW(&HSTRING::from(file.as_os_str())) };
        if attrs == INVALID_FILE_ATTRIBUTES
            || attrs & skip != 0
            || (attrs & FILE_ATTRIBUTE_DIRECTORY.0 != 0) != parts.peek().is_some()
        {
            return false;
        }
    }
    true
}

fn read(model: &str, deadline: Instant, cancelled: &AtomicBool) -> Reply {
    if cancelled.load(Ordering::Acquire) {
        return Err(FAILED);
    }
    let list: IApplicationDocumentLists =
        unsafe { CoCreateInstance(&ApplicationDocumentLists, None, CLSCTX_INPROC_SERVER) }
            .map_err(|_| FAILED)?;
    unsafe { list.SetAppID(&HSTRING::from(model)) }.map_err(|_| FAILED)?;
    if cancelled.load(Ordering::Acquire) {
        return Err(FAILED);
    }
    let items: IObjectArray = unsafe { list.GetList(ADLT_RECENT, REQUEST) }.map_err(|_| FAILED)?;
    let count = unsafe { items.GetCount() }.map_err(|_| FAILED)?;
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    for index in 0..count.min(REQUEST) {
        if result.len() >= LIMIT || Instant::now() >= deadline || cancelled.load(Ordering::Acquire)
        {
            break;
        }
        // Never ask for an IShellLink or resolve a shortcut.
        let Ok(raw) = (unsafe {
            items
                .GetAt::<IShellItem>(index)
                .and_then(|item| item.GetDisplayName(SIGDN_FILESYSPATH))
        }) else {
            continue;
        };
        if raw.is_null() {
            continue;
        }
        let value = unsafe { raw.to_string() };
        unsafe { CoTaskMemFree(Some(raw.0.cast())) };
        if let Ok(path) = value
            && !cancelled.load(Ordering::Acquire)
            && local_document(&path)
            && seen.insert(path.to_lowercase())
        {
            result.push(path);
        }
    }
    if enabled() { Ok(result) } else { Err(DISABLED) }
}

fn request(model: String) -> Result<Pending, &'static str> {
    static RUNNING: AtomicBool = AtomicBool::new(false);
    if RUNNING.swap(true, Ordering::AcqRel) {
        return Err("Повторите чуть позже");
    }
    let (tx, receiver) = mpsc::channel();
    let deadline = Instant::now() + WAIT;
    let cancelled = Arc::new(AtomicBool::new(false));
    let stop = cancelled.clone();
    let worker = std::thread::Builder::new()
        .name("recent-documents".into())
        .spawn(move || {
            let reply = if !enabled() {
                Err(DISABLED)
            } else if unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok() {
                let docs = read(&model, deadline, &stop);
                unsafe { CoUninitialize() };
                docs
            } else {
                Err(FAILED)
            };
            RUNNING.store(false, Ordering::Release);
            let _ = tx.send(reply);
        });
    if worker.is_err() {
        RUNNING.store(false, Ordering::Release);
        return Err(FAILED);
    }
    Ok(Pending {
        receiver,
        deadline,
        cancelled,
    })
}

fn document_label(path: &str, paths: &[String]) -> Option<String> {
    let source = Path::new(path);
    let name = source.file_name()?.to_str()?;
    let key = name.to_lowercase();
    let repeated = paths.iter().any(|other| {
        other != path
            && Path::new(other)
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.to_lowercase() == key)
    });
    if repeated {
        let parent = source.parent()?;
        let folder = parent.file_name().unwrap_or(parent.as_os_str()).to_str()?;
        Some(format!("{name} · {folder}"))
    } else {
        Some(name.into())
    }
}

impl Apps {
    pub fn clear_context(&mut self) {
        self.folders.close_panel();
        self.menu = Menu::default();
    }
    pub(super) fn recent_for(&mut self, a: &App) -> Vec<Cmd> {
        if !self.interactive || !available(a) {
            return vec![];
        }
        let (name, recent) = match request(a.model.clone()) {
            Ok(pending) => ("Загрузка…", Some(pending)),
            Err(msg) => (msg, None),
        };
        self.set_menu(Menu {
            name: crate::i18n::tr(name).into(),
            recent,
            app: Some(a.clone()),
            items: vec![Entry::new(
                crate::i18n::pick(
                    format!("Назад к «{}»", a.name),
                    format!("Back to {}", a.name),
                    format!("返回“{}”", a.name),
                ),
                "",
                "\u{e72b}",
                None,
                Action::RecentBack,
            )],
            ..Default::default()
        })
    }
    pub(super) fn recent_back(&mut self) -> Vec<Cmd> {
        if let Some(app) = self.menu.app.clone() {
            self.menu_for(&app, false)
        } else {
            vec![Cmd::Close]
        }
    }
    pub(super) fn poll_recent(&mut self) -> bool {
        let Some(pending) = &self.menu.recent else {
            return false;
        };
        let reply = match pending.receiver.try_recv() {
            Ok(value) => value,
            Err(TryRecvError::Empty) if Instant::now() < pending.deadline => return false,
            Err(_) => Err(FAILED),
        };
        self.menu.recent = None;
        if !self.interactive || self.panel != "appmenu" {
            return false;
        }
        self.menu.name = crate::i18n::tr(match reply {
            Ok(paths) if paths.is_empty() => "Нет недавних файлов",
            Ok(paths) => {
                // Keep the original Back target in slot zero across the refresh.
                for path in &paths {
                    let Some(name) = document_label(path, &paths) else {
                        continue;
                    };
                    self.menu.items.push(Entry::new(
                        name,
                        "",
                        "\u{e8a5}",
                        None,
                        Action::Document(path.clone()),
                    ));
                }
                "Недавние файлы"
            }
            Err(msg) => msg,
        })
        .into();
        true
    }
    pub(super) fn open_document(&self, path: &str) -> Vec<Cmd> {
        if !self.interactive
            || self.panel != "appmenu"
            || !self
                .menu
                .items
                .iter()
                .any(|e| matches!(&e.action, Action::Document(p) if p == path))
        {
            return vec![];
        }
        if !enabled() {
            return vec![
                Cmd::Close,
                Cmd::Toast("Недавние файлы отключены в Windows".into()),
            ];
        }
        if !local_document(path) {
            return vec![Cmd::Toast("Файл больше недоступен".into())];
        }
        self.launch(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn app(model: &str) -> App {
        App::new(
            "Блокнот".into(),
            "fixture.exe".into(),
            String::new(),
            model.into(),
        )
    }

    #[test]
    fn only_explicit_application_ids_enable_the_action() {
        for id in ["Microsoft.Windows.Explorer", "TestApp_9abc!Main", "Chrome"] {
            assert!(available(&app(id)));
        }
        for id in [
            "",
            "pid-4",
            "Orbita.Video",
            r"Q:\Synthetic\tool.exe",
            "app.exe --flag",
            "shell:tool",
            "app\0name",
        ] {
            assert!(!available(&app(id)));
        }
        assert!(!available(&app(&"x".repeat(129))));
        let mut a = app("Example.App");
        a.launch.clear();
        assert!(!available(&a));
    }

    #[test]
    fn local_document_names_only_no_device_paths_commands_or_links() {
        for path in [
            r"Q:\Список файлов\Отчёт 2.PDF",
            r"D:\A & B\Plan.xlsx",
            r"x:\mix.ogg",
            r"D:\work\.docs\Photo 2025.PNG",
        ] {
            assert!(document_path(path), "{path}");
        }
        for path in [
            r"\\server\share\doc.txt",
            r"\\?\D:\file.pdf",
            "https://example.invalid/a.txt",
            r"D:file.txt",
            r"X:\.\note.txt",
            r"X:\..\file.pdf",
            r"Z:\X:stream.txt",
            r"X:\file.txt.",
            r"X:\file.txt ",
            r"X:\aux.txt",
            r"X:\COM1\foo.png",
            r"X:\doc.txt.lnk",
            r"X:\file.url",
            r"X:\doc.pdf.exe",
            r"X:\file.cmd",
            r"X:\file.ps1",
            r"X:\a.hta",
            r"X:\a.js",
            r"X:\a.html",
            r"X:\a.docm",
            r"X:\a.bat",
            "X:\\evil\0file.pdf",
            "X:\\report\u{202e}txt.pdf",
            "你:\\a.txt",
            "a",
            "",
        ] {
            assert!(!document_path(path), "{path:?}");
        }
    }

    fn fake() -> (Apps, mpsc::Sender<Reply>) {
        let mut apps = Apps::offline();
        let (tx, receiver) = mpsc::channel();
        apps.interactive = true;
        apps.panel = "appmenu".into();
        apps.menu
            .items
            .push(Entry::new("Назад", "", "", None, Action::RecentBack));
        apps.menu.recent = Some(Pending {
            receiver,
            deadline: Instant::now() + WAIT,
            cancelled: Arc::new(AtomicBool::new(false)),
        });
        (apps, tx)
    }

    #[test]
    fn asynchronous_completion_keeps_back_first_and_never_restores_a_closed_list() {
        let (mut a, tx) = fake();
        assert!(!a.poll_recent());
        tx.send(Ok(vec![r"X:\Synthetic\report.pdf".to_string()]))
            .unwrap();
        assert!(a.poll_recent());
        assert_eq!(a.menu.items.len(), 2);
        assert!(matches!(a.menu.items[0].action, Action::RecentBack));
        assert_eq!(a.menu.items[1].label, "report.pdf");
        assert!(!a.poll_recent());
        a.clear_context();
        assert!(a.menu.items.is_empty());
        assert!(a.open_document(r"X:\Synthetic\report.pdf").is_empty());
        let (mut a, tx) = fake();
        let cancelled = a.menu.recent.as_ref().unwrap().cancelled.clone();
        a.clear_context();
        assert!(cancelled.load(Ordering::Acquire));
        assert!(tx.send(Ok(vec![])).is_err());
        assert!(!a.poll_recent());
    }

    #[test]
    fn same_filename_has_a_folder_hint_instead_of_two_identical_rows() {
        let paths = vec![
            r"X:\Первый\Отчёт.pdf".to_string(),
            r"X:\Второй\отчёт.PDF".to_string(),
        ];
        assert_eq!(
            document_label(&paths[0], &paths).as_deref(),
            Some("Отчёт.pdf · Первый")
        );
        assert_eq!(
            document_label(&paths[1], &paths).as_deref(),
            Some("отчёт.PDF · Второй")
        );
    }

    #[test]
    fn preview_and_missing_documents_have_no_side_effects() {
        let mut viewer = Apps::offline();
        assert!(viewer.recent_for(&app("TestApp!Main")).is_empty());
        assert!(viewer.menu.recent.is_none());
        for (msg, data) in [
            ("Нет недавних файлов", Ok(vec![])),
            (DISABLED, Err(DISABLED)),
            (FAILED, Err(FAILED)),
        ] {
            let (mut a, tx) = fake();
            tx.send(data).unwrap();
            assert!(a.poll_recent());
            assert_eq!(a.menu.items.len(), 1);
            assert_eq!(a.menu.name, msg);
        }
    }
}
