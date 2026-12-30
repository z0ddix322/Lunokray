//! Панель запуска, закреплённые приложения, окна и локальный поиск.
//! COM-объекты, дескрипторы процессов и GDI не покидают свой рабочий поток.
pub(crate) mod attention;
mod buttons;
mod context;
mod dock_keys;
mod file_results;
mod filesearch;
mod folders;
mod labels;
mod lens;
mod native_pins;
mod pending;
mod pins;
mod recent;
mod reorder;
mod screens;
mod shortcuts;
#[path = "workspaces/catalog.rs"]
pub(crate) mod workspace_catalog;
use crate::ui::{Cmd, Event, GREY, IconZoom, Image, Kind, Ui, WHITE};
use context::{FileCommand, WindowCommand};
pub(crate) use labels::window_labels;
use pins::{Book, Insert};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, mpsc};
use std::thread;
use std::time::{Duration, Instant};

const SHELL: &str = "shell:AppsFolder\\";
const MAX_VISIBLE: usize = 12;
// The launcher pin strip has a fixed grid independent of the Dock.
pub(crate) const STEP: f32 = 37.0;
pub(crate) const GRID_PIN_X: f32 = 214.0;
const GRID_PAGE: usize = 28;
const WINDOWS_PAGE: usize = 12;
const MENU_PAGE: usize = 11;
const DIM: u32 = 0xffa5a5b0;
const CHIP: u32 = 0xff2d2d35;
const SURFACE: u32 = 0xff1c1c22;
const QUERY: &str = "a:q";

#[derive(Clone, Copy, PartialEq)]
struct DockSize {
    icon: f32,
    step: f32,
}
impl DockSize {
    fn new(icon: u8, spacing: u8) -> Self {
        let icon = f32::from(icon.clamp(18, 32));
        Self {
            icon,
            step: (icon + f32::from(spacing.clamp(5, 20))).max(28.),
        }
    }
    fn zoom(self, lens: bool) -> IconZoom {
        // Even two full peaks leave three logical pixels between images.
        // At the highest lift the bottom edge stays above the status marks.
        let (peak, lift) = if lens {
            ((self.icon * 1.2).min(self.step - 3.).min(34.8), 1.5)
        } else {
            ((self.icon + 3.).min(33.), 0.)
        };
        IconZoom {
            rest: self.icon,
            peak,
            lift,
        }
    }
    fn badge_right(self) -> f32 {
        ((self.step + self.icon) * 0.5 + 5.5).min(self.step)
    }
    fn more(self, ui: &mut Ui, x: f32) {
        ui.hit("a:more", x, 0., self.step, 44., "Ещё приложения");
        let size = (19. * self.icon / 26.).clamp(16., 23.);
        ui.icon(x, 0., self.step, 44., "\u{e712}", size, WHITE);
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct App {
    name: String,
    launch: String,
    exe: String,
    model: String,
    // Стабильный идентификатор не зависит от заголовка окна.
    key: String,
}
impl App {
    fn new(name: String, launch: String, exe: String, model: String) -> Self {
        let key = if !model.is_empty() {
            &model
        } else if !exe.is_empty() {
            &exe
        } else {
            &launch
        }
        .to_lowercase();
        Self {
            name,
            launch,
            exe,
            model,
            key,
        }
    }
    fn executable(file: &str) -> Self {
        Self::new(
            friendly(stem(file)),
            file.into(),
            file.into(),
            String::new(),
        )
    }
    fn id(&self) -> &str {
        if !self.model.is_empty() {
            &self.model
        } else if !self.exe.is_empty() {
            &self.exe
        } else {
            &self.launch
        }
    }
    fn can_launch(&self) -> bool {
        !self.launch.is_empty()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Window {
    handle: isize,
    pid: u32,
    title: String,
    exe: String,
    model: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Group {
    app: App,
    windows: Vec<Window>,
}

/// A hover card is a snapshot, never a reusable handle to the current group.
#[derive(Clone, Debug)]
pub struct PeekGroup {
    pub name: String,
    pub icon: Option<Image>,
    pub windows: Vec<PeekWindow>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PeekWindow {
    pub handle: isize,
    pub pid: u32,
    pub title: String,
    pub minimized: bool,
    pub maximized: bool,
    pub can_maximize: bool,
    pub can_minimize: bool,
    pub active: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PeekAction {
    Activate,
    Minimize,
    Maximize,
    Restore,
    Close,
}

fn strip_count(groups: &[Group]) -> usize {
    if groups.len() > MAX_VISIBLE {
        MAX_VISIBLE - 1
    } else {
        groups.len()
    }
}

fn peek_group<'a>(groups: &'a [Group], id: &str) -> Option<&'a Group> {
    let (token, window) = buttons::token(id)?;
    let visible = strip_count(groups);
    let mut matching = groups
        .iter()
        .take(visible)
        .filter(|g| app_token(&g.app) == token);
    let group = matching.next()?;
    (!group.windows.is_empty()
        && matching.next().is_none()
        && window.is_none_or(|(h, pid)| group.peek_target(h, pid).is_some()))
    .then_some(group)
}

impl Group {
    fn peek_target(&self, handle: isize, pid: u32) -> Option<&Window> {
        self.windows
            .iter()
            .find(|w| w.handle == handle && w.pid == pid)
    }
}

fn local_path(s: &str) -> bool {
    s.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && s.as_bytes().get(1..3) == Some(b":\\")
        && !s.contains(['\0', '"'])
}
fn is_exe(s: &str) -> bool {
    local_path(s)
        && Path::new(s)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
}
fn stem(s: &str) -> &str {
    Path::new(s)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
}
fn win_dir() -> &'static str {
    static DIR: OnceLock<String> = OnceLock::new();
    DIR.get_or_init(|| std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into()))
}
fn explorer() -> String {
    format!("{}\\explorer.exe", win_dir())
}
// A portable copy of tool.exe and the installed copy can be different
// applications. Accept basename-only matches for real aliases and system paths.
fn executable_alias(exe: &str, candidate: &str) -> bool {
    if candidate.is_empty() {
        return false;
    }
    let from = stem(exe);
    let to = stem(candidate);
    if from.eq_ignore_ascii_case("steamwebhelper") && to.eq_ignore_ascii_case("steam") {
        return true;
    }
    if !from.eq_ignore_ascii_case(to) {
        return false;
    }
    if !is_exe(exe) || !is_exe(candidate) {
        return true;
    }
    let windows = format!("{}\\", win_dir().to_lowercase());
    let system = |p: &str| p.starts_with(&windows) || p.contains("\\windowsapps\\");
    let (a, b) = (exe.to_lowercase(), candidate.to_lowercase());
    a == b || (system(&a) && system(&b))
}
fn friendly(s: &str) -> String {
    let known = match s.to_lowercase().as_str() {
        "explorer" | "windows explorer" | "file explorer" => "Проводник",
        "applicationframehost" => "Приложение Windows",
        "chrome" | "chrome_proxy" => "Google Chrome",
        "msedge" | "msedge_proxy" => "Microsoft Edge",
        "notepad" => "Блокнот",
        "mspaint" => "Paint",
        "snippingtool" => "Ножницы",
        "taskmgr" => "Диспетчер задач",
        "systemsettings" | "windows settings" => "Параметры",
        "windowsterminal" | "windows terminal" => "Терминал",
        "интегрированная среда сценариев windows powershell" => {
            "PowerShell ISE"
        }
        "интегрированная среда сценариев windows powershell (x86)" => {
            "PowerShell ISE (x86)"
        }
        "источники данных odbc (64-разрядная версия)" => {
            "Источники ODBC (x64)"
        }
        "источники данных odbc (32-разрядная версия)" => {
            "Источники ODBC (x86)"
        }
        "cmd" => "Командная строка",
        "calculator" | "calculatorapp" => "Калькулятор",
        "powershell" | "pwsh" => "PowerShell",
        "code" => "Visual Studio Code",
        "telegram" | "telegram desktop" => "Telegram",
        "discord" => "Discord",
        "utorrent" => "µTorrent",
        "steam" | "steamwebhelper" => "Steam",
        "" => "Окно",
        _ => return s.to_owned(),
    };
    crate::i18n::tr(known).to_owned()
}

pub(crate) use os::bitmap as shell_bitmap;

mod os {
    use super::*;
    use std::ffi::c_void;
    use windows::Win32::{
        Foundation::{CloseHandle, HWND, LPARAM, PROPERTYKEY, SIZE, WPARAM},
        Graphics::{
            Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
            Gdi::*,
        },
        Storage::Packaging::Appx::GetApplicationUserModelId,
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoUninitialize,
            },
            Threading::{
                OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                QueryFullProcessImageNameW,
            },
            Variant::VARIANT,
        },
        UI::{
            Input::KeyboardAndMouse::{GetKeyState, VK_SHIFT},
            Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow},
            Shell::{
                FolderItem2, IShellDispatch, IShellItemImageFactory, SHCreateItemFromParsingName,
                SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY, Shell,
            },
            WindowsAndMessaging::*,
        },
    };
    use windows::core::{BOOL, BSTR, GUID, HSTRING, Interface, PWSTR};

    // PKEY_AppUserModel_ID. Прямое объявление не требует подключения EnhancedStorage.
    pub(super) const APP_ID: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
        pid: 5,
    };

    pub(super) struct Apartment(bool);
    impl Apartment {
        pub(super) fn new() -> Self {
            Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() })
        }
    }
    impl Drop for Apartment {
        fn drop(&mut self) {
            if self.0 {
                unsafe {
                    CoUninitialize();
                }
            }
        }
    }

    fn property(item: &FolderItem2, name: &str) -> String {
        unsafe { item.ExtendedProperty(&BSTR::from(name)) }
            .ok()
            .and_then(|v| BSTR::try_from(&v).ok())
            .map(|v| v.to_string().trim().to_owned())
            .unwrap_or_default()
    }

    pub(super) fn folder(shell: &IShellDispatch, path: &str, pinned: bool) -> Vec<App> {
        let Ok(folder) = (unsafe { shell.NameSpace(&VARIANT::from(path)) }) else {
            return Vec::new();
        };
        let Ok(entries) = (unsafe { folder.Items() }) else {
            return Vec::new();
        };
        let mut apps = Vec::<App>::new();
        let process = std::env::current_exe()
            .ok()
            .and_then(|p| p.into_os_string().into_string().ok())
            .unwrap_or_default();
        let count = unsafe { entries.Count() }.unwrap_or(0);
        for i in 0..count {
            let Ok(item) = (unsafe { entries.Item(&VARIANT::from(i)) }) else {
                continue;
            };
            let Ok(it) = item.cast::<FolderItem2>() else {
                continue;
            };
            let (Ok(raw_name), Ok(raw_path)) = (unsafe { it.Name() }, unsafe { it.Path() }) else {
                continue;
            };
            let name = raw_name.to_string();
            let name = name.trim();
            let name = if name.to_lowercase().ends_with(".lnk") {
                stem(name)
            } else {
                name
            };
            let source = raw_path.to_string().trim().to_owned();
            let lower = name.to_lowercase();
            if name.is_empty()
                || source.is_empty()
                || source.contains(['\0', '"'])
                || lower.contains("uninstall")
                || lower.contains("деинстал")
                || lower.ends_with("unins")
                || lower.starts_with("удалить ")
                || lower.starts_with("орбита")
                || lower == "orbita"
                || lower.starts_with("лунокрай")
                || lower == "lunokray"
            {
                continue;
            }
            if pinned && (!local_path(&source) || !source.to_lowercase().ends_with(".lnk")) {
                continue;
            }
            let mut model = property(&it, "System.AppUserModel.ID");
            let mut target = property(&it, "System.Link.TargetParsingPath");
            if target.starts_with("\\\\") {
                continue;
            }
            if model.eq_ignore_ascii_case("Microsoft.Windows.Explorer")
                || matches!(name, "Проводник" | "File Explorer")
            {
                target = explorer();
            }
            if !is_exe(&target) {
                target.clear();
            }
            if !target.is_empty() {
                if target.eq_ignore_ascii_case(&process) {
                    continue;
                }
                if !model.contains('!')
                    && !target.to_lowercase().contains("\\windowsapps\\")
                    && !Path::new(&target).exists()
                {
                    continue;
                }
            }
            let launch = if pinned {
                source.clone()
            } else {
                format!("{SHELL}{source}")
            };
            if !pinned && model.is_empty() {
                model = source;
            }
            let display = if model.contains('!') && name.eq_ignore_ascii_case("Telegram Desktop") {
                name.to_owned()
            } else {
                friendly(name)
            };
            let app = App::new(display, launch, target, model);
            // Several links may point to the same executable. Match the live
            // Explorer pin by its actual shortcut before deduplicating.
            if pinned || !apps.iter().any(|a| a.key == app.key) {
                apps.push(app);
            }
        }
        apps
    }

    fn fallback(path: &Path, depth: u32, out: &mut Vec<App>) {
        use std::os::windows::fs::MetadataExt;
        if depth > 5 {
            return;
        }
        let Ok(entries) = fs::read_dir(path) else {
            return;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            // Не пересекаем точки повторной обработки.
            if meta.file_attributes() & 0x400 != 0 {
                continue;
            }
            let path = entry.path();
            if meta.is_dir() {
                fallback(&path, depth + 1, out);
            } else if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
            {
                let file = path.to_string_lossy();
                let name = stem(&file);
                if !name.starts_with("Орбита")
                    && !name.starts_with("Лунокрай")
                    && !name.to_lowercase().contains("uninstall")
                {
                    out.push(App::new(
                        friendly(name),
                        file.into_owned(),
                        String::new(),
                        String::new(),
                    ));
                }
            }
        }
    }

    pub(super) fn discover() -> (Vec<App>, Vec<App>, bool) {
        let mut apps = Vec::new();
        let mut pins = Vec::new();
        let shell: windows::core::Result<IShellDispatch> =
            unsafe { CoCreateInstance(&Shell, None, CLSCTX_INPROC_SERVER) };
        if let Ok(shell) = &shell {
            if let Ok(base) = std::env::var("APPDATA") {
                let path = format!(
                    "{base}\\Microsoft\\Internet Explorer\\Quick Launch\\User Pinned\\TaskBar"
                );
                pins = folder(shell, &path, true);
            }
            apps = folder(shell, "shell:AppsFolder", false);
        }
        if apps.is_empty() {
            for root in ["APPDATA", "ProgramData"] {
                if let Ok(base) = std::env::var(root) {
                    let path = Path::new(&base).join("Microsoft\\Windows\\Start Menu\\Programs");
                    fallback(&path, 0, &mut apps);
                }
            }
        }
        let packages: HashSet<_> = apps
            .iter()
            .filter(|a| a.model.contains('!'))
            .map(|a| a.name.to_lowercase())
            .collect();
        apps.retain(|a| {
            !(!a.model.contains('!')
                && packages.contains(&a.name.to_lowercase())
                && a.exe.to_lowercase().contains("\\windowsapps\\")
                && !Path::new(&a.exe).exists())
        });
        let explorer = explorer();
        if !apps.iter().any(|a| a.exe.eq_ignore_ascii_case(&explorer)) {
            apps.push(App::executable(&explorer));
        }
        let complete = shell
            .as_ref()
            .is_ok_and(|s| native_pins::supplement(&apps, &mut pins, s));
        for pin in &mut pins {
            if pin.model.is_empty()
                && !pin.exe.is_empty()
                && let Some(a) = pins::unambiguous(&apps, &pin.exe)
            {
                pin.model = a.model.clone();
                pin.key = pin.id().to_lowercase();
            }
            if !apps.iter().any(|a| a.key == pin.key) {
                apps.push(pin.clone());
            }
        }
        let mut seen = HashSet::new();
        pins.retain(|a| seen.insert(a.key.clone()));
        apps.sort_by_cached_key(|a| {
            (
                !a.name
                    .chars()
                    .next()
                    .is_some_and(|c| matches!(c, 'А'..='я' | 'Ё' | 'ё')),
                a.name.to_lowercase(),
            )
        });
        (apps, pins, complete)
    }

    pub(crate) fn bitmap(h: HBITMAP) -> Option<Image> {
        let mut bm = BITMAP::default();
        let ok = unsafe {
            GetObjectW(
                h.into(),
                size_of::<BITMAP>() as i32,
                Some((&raw mut bm).cast()),
            )
        };
        if ok == 0 || !(1..=512).contains(&bm.bmWidth) || !(1..=512).contains(&bm.bmHeight) {
            return None;
        }
        let (w, hg) = (bm.bmWidth as u32, bm.bmHeight as u32);
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(hg as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u8; (w * hg * 4) as usize];
        let dc = unsafe { CreateCompatibleDC(None) };
        if dc.is_invalid() {
            return None;
        }
        let count = unsafe {
            GetDIBits(
                dc,
                h,
                0,
                hg,
                Some(pixels.as_mut_ptr().cast()),
                &raw mut info,
                DIB_RGB_COLORS,
            )
        };
        unsafe {
            let _ = DeleteDC(dc);
        }
        if count != hg as i32 {
            return None;
        }
        let has_alpha = pixels.as_chunks::<4>().0.iter().any(|p| p[3] != 0);
        let straight = pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[3] != 0 && p[..3].iter().any(|&v| v > p[3]));
        for pixel in pixels.as_chunks_mut::<4>().0 {
            if !has_alpha {
                pixel[3] = 255;
            } else if pixel[3] == 0 {
                pixel[..3].fill(0);
            } else if straight && pixel[3] < 255 {
                let a = pixel[3] as u16;
                for v in &mut pixel[..3] {
                    *v = ((*v as u16 * a + 127) / 255) as u8;
                }
            }
        }
        Some(Image::new(w, hg, pixels))
    }

    fn shell_image(factory: &IShellItemImageFactory, edge: i32) -> Option<Image> {
        let flags = if edge == 256 {
            SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK
        } else {
            SIIGBF_ICONONLY
        };
        let handle = unsafe { factory.GetImage(SIZE { cx: edge, cy: edge }, flags) }.ok()?;
        let result = bitmap(handle);
        unsafe {
            let _ = DeleteObject(handle.into());
        }
        result
    }

    // Some legacy entries are a tiny 48 px icon on a 256 px canvas. Ignore
    // the faint outline Explorer adds across the entire padded bitmap.
    fn padded(image: &Image) -> bool {
        let (w, h) = (image.w as usize, image.h as usize);
        let (mut left, mut top, mut right, mut bottom) = (w, h, 0, 0);
        for (i, p) in image.bgra.as_chunks::<4>().0.iter().enumerate() {
            if p[3] < 128 {
                continue;
            }
            let (x, y) = (i % w, i / w);
            left = left.min(x);
            top = top.min(y);
            right = right.max(x + 1);
            bottom = bottom.max(y + 1);
            if (right - left) * 2 >= w || (bottom - top) * 2 >= h {
                return false;
            }
        }
        true
    }

    pub(super) fn icon(source: &str) -> Option<Image> {
        if source.is_empty() {
            return None;
        }
        let factory: IShellItemImageFactory =
            unsafe { SHCreateItemFromParsingName(&HSTRING::from(source), None) }.ok()?;
        let Some(large) = shell_image(&factory, 256) else {
            return shell_image(&factory, 64).or_else(|| shell_image(&factory, 48));
        };
        if padded(&large)
            && let Some(small) = shell_image(&factory, 48)
            && !padded(&small)
        {
            return Some(small);
        }
        // Keep a bounded, prefiltered master in the existing worker cache.
        if large.w.max(large.h) > 128 {
            Some(crate::icon_scale::resize(&large, 128))
        } else {
            Some(large)
        }
    }

    #[test]
    fn padded_icon_ignores_shell_outline_but_keeps_narrow_glyphs() {
        let mut pixels = vec![0u8; 256 * 256 * 4];
        for p in pixels.as_chunks_mut::<4>().0 {
            p[3] = 38;
        }
        for y in 104..152 {
            for x in 104..152 {
                pixels[(y * 256 + x) * 4 + 3] = 255;
            }
        }
        assert!(padded(&Image::new(256, 256, pixels.clone())));
        for y in 64..192 {
            pixels[(y * 256 + 128) * 4 + 3] = 255;
        }
        assert!(!padded(&Image::new(256, 256, pixels)));
        assert!(!padded(&Image::new(48, 48, vec![255; 48 * 48 * 4])));
    }

    fn process_info(pid: u32) -> (String, String) {
        let Ok(process) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
        else {
            return Default::default();
        };
        let mut path = [0u16; 2048];
        let mut len = path.len() as u32;
        let exe = if unsafe {
            QueryFullProcessImageNameW(
                process,
                PROCESS_NAME_WIN32,
                PWSTR(path.as_mut_ptr()),
                &raw mut len,
            )
        }
        .is_ok()
        {
            String::from_utf16_lossy(&path[..(len as usize).min(path.len())])
        } else {
            String::new()
        };
        let mut id = [0u16; 256];
        len = id.len() as u32;
        let model = if unsafe {
            GetApplicationUserModelId(process, &raw mut len, Some(PWSTR(id.as_mut_ptr())))
        }
        .0 == 0
        {
            String::from_utf16_lossy(&id[..(len.saturating_sub(1) as usize).min(id.len())])
        } else {
            String::new()
        };
        unsafe {
            let _ = CloseHandle(process);
        }
        (exe, model)
    }

    fn window_id(handle: HWND) -> Option<String> {
        let store: IPropertyStore = unsafe { SHGetPropertyStoreForWindow(handle) }.ok()?;
        let prop = unsafe { store.GetValue(&APP_ID) }.ok()?;
        let model = BSTR::try_from(&prop).ok()?.to_string();
        (!model.is_empty()).then_some(model)
    }

    pub(super) fn foreground() -> isize {
        unsafe { GetForegroundWindow().0 as isize }
    }
    pub(super) fn external(hwnd: isize) -> bool {
        let pid = owner(HWND(hwnd as *mut c_void));
        pid != 0 && pid != std::process::id()
    }
    pub(super) fn root(hwnd: isize) -> isize {
        unsafe { GetAncestor(HWND(hwnd as *mut c_void), GA_ROOTOWNER).0 as isize }
    }
    pub(super) fn iconic(w: &Window) -> bool {
        unsafe { IsIconic(HWND(w.handle as *mut c_void)).as_bool() }
    }
    pub(super) fn shift() -> bool {
        unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 }
    }
    fn owner(h: HWND) -> u32 {
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(h, Some(&raw mut pid));
        }
        pid
    }
    unsafe extern "system" fn collect_window(h: HWND, ptr: LPARAM) -> BOOL {
        // EnumWindows вызывает callback синхронно, адрес живёт только до возврата функции.
        unsafe {
            (&mut *(ptr.0 as *mut Vec<HWND>)).push(h);
        }
        BOOL(1)
    }
    pub(super) fn enumerate(previous: &[Window]) -> Vec<Window> {
        let mut handles = Vec::<HWND>::new();
        if unsafe { EnumWindows(Some(collect_window), LPARAM((&raw mut handles) as isize)) }
            .is_err()
        {
            return previous.to_vec();
        }
        let own = std::process::id();
        let mut tasks = Vec::new();
        let mut infos = HashMap::<u32, (String, String)>::new();
        let mut buffer = [0u16; 512];
        for h in handles {
            if !unsafe { IsWindowVisible(h) }.as_bool() {
                continue;
            }
            let pid = owner(h);
            if pid == 0 || pid == own {
                continue;
            }
            let style = unsafe { GetWindowLongW(h, GWL_EXSTYLE) } as u32;
            if style & WS_EX_APPWINDOW.0 == 0
                && (style & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0
                    || unsafe { GetWindow(h, GW_OWNER) }.is_ok())
            {
                continue;
            }
            let mut hidden = 0u32;
            unsafe {
                let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut hidden).cast(), 4);
            }
            if hidden != 0 {
                continue;
            }
            let n = unsafe { GetClassNameW(h, &mut buffer) };
            if n <= 0 {
                continue;
            }
            let class = String::from_utf16_lossy(&buffer[..n as usize]);
            if matches!(
                class.as_str(),
                "Progman"
                    | "WorkerW"
                    | "Shell_TrayWnd"
                    | "Shell_SecondaryTrayWnd"
                    | "Windows.UI.Input.InputSite.WindowClass"
                    | "MultitaskingViewFrame"
                    | "XamlExplorerHostIslandWindow"
                    | "NotifyIconOverflowWindow"
                    | "TopLevelWindowForOverflowXamlIsland"
                    | "ForegroundStaging"
            ) {
                continue;
            }
            let n = unsafe { GetWindowTextW(h, &mut buffer) };
            if n <= 0 {
                continue;
            }
            let title = String::from_utf16_lossy(&buffer[..n as usize])
                .trim()
                .to_owned();
            if title.is_empty() {
                continue;
            }
            let handle = h.0 as isize;
            if let Some(prior) = previous.iter().find(|w| w.handle == handle && w.pid == pid) {
                tasks.push(Window {
                    handle,
                    pid,
                    title,
                    exe: prior.exe.clone(),
                    model: prior.model.clone(),
                });
                continue;
            }
            let (exe, default_id) = infos.entry(pid).or_insert_with(|| process_info(pid));
            if matches!(
                stem(exe).to_lowercase().as_str(),
                "searchhost"
                    | "startmenuexperiencehost"
                    | "shellexperiencehost"
                    | "textinputhost"
                    | "shellhost"
                    | "lockapp"
                    | "widgets"
                    | "gamebar"
                    | "nvidia overlay"
            ) {
                continue;
            }
            let model = if class == "Orbita.Video.Frame" {
                "Orbita.Video".into()
            } else {
                window_id(h).unwrap_or_else(|| default_id.clone())
            };
            tasks.push(Window {
                handle,
                pid,
                title,
                exe: exe.clone(),
                model,
            });
        }
        tasks
    }

    fn checked(w: &Window) -> Option<HWND> {
        let h = HWND(w.handle as *mut c_void);
        (w.pid != 0
            && w.pid != std::process::id()
            && owner(h) == w.pid
            && unsafe { IsWindowVisible(h) }.as_bool())
        .then_some(h)
    }
    // Revalidate the cached group without doing shell, process or icon lookups
    // on the render thread. A switch of virtual desktops may precede the scan.
    pub(super) fn peek_frame(w: &Window) -> Option<(HWND, u32)> {
        let h = checked(w)?;
        let style = unsafe { GetWindowLongW(h, GWL_STYLE) } as u32;
        if style & WS_VISIBLE.0 == 0 || style & WS_CHILD.0 != 0 {
            return None;
        }
        let mut hidden = 0u32;
        unsafe {
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut hidden).cast(), 4);
        }
        (hidden == 0).then_some((h, style))
    }
    fn has_control(style: u32, control: WINDOW_STYLE) -> bool {
        style & WS_DISABLED.0 == 0 && style & WS_SYSMENU.0 != 0 && style & control.0 != 0
    }

    pub(super) fn peek_window(w: &Window, front: isize, root: isize) -> Option<PeekWindow> {
        let (h, style) = peek_frame(w)?;
        let minimized = unsafe { IsIconic(h) }.as_bool();
        Some(PeekWindow {
            handle: w.handle,
            pid: w.pid,
            title: w.title.clone(),
            minimized,
            maximized: unsafe { IsZoomed(h) }.as_bool(),
            can_minimize: has_control(style, WS_MINIMIZEBOX),
            can_maximize: has_control(style, WS_MAXIMIZEBOX),
            active: !minimized && (w.handle == front || w.handle == root),
        })
    }

    pub(super) fn peek_command(w: &Window, action: PeekAction) -> Result<(), &'static str> {
        let (h, style) = peek_frame(w).ok_or("Окно уже закрыто или скрыто")?;
        match action {
            PeekAction::Activate => focus(w, false, false),
            _ if style & WS_DISABLED.0 != 0 => Err("Сначала закройте диалог приложения"),
            PeekAction::Close => close(w),
            PeekAction::Restore => focus(w, false, true),
            // These are explicit state requests. The regular taskbar toggle
            // would restore a window if it changed state between down and up.
            PeekAction::Minimize if has_control(style, WS_MINIMIZEBOX) => {
                if unsafe { IsIconic(h) }.as_bool()
                    || unsafe { ShowWindowAsync(h, SW_MINIMIZE) }.as_bool()
                {
                    Ok(())
                } else {
                    Err("Не удалось свернуть окно")
                }
            }
            PeekAction::Maximize if has_control(style, WS_MAXIMIZEBOX) => {
                if unsafe { !ShowWindowAsync(h, SW_MAXIMIZE).as_bool() } {
                    return Err("Не удалось развернуть окно");
                }
                unsafe {
                    let _ = SetForegroundWindow(h);
                }
                Ok(())
            }
            _ => Err("Действие недоступно для этого окна"),
        }
    }

    pub(super) fn focus(w: &Window, minimize: bool, restore: bool) -> Result<(), &'static str> {
        let Some(h) = checked(w) else {
            return Err("Окно уже закрыто");
        };
        let iconic = unsafe { IsIconic(h) }.as_bool();
        // A rapid reversal can arrive before an earlier SW_RESTORE has
        // reached this window. Always queue the explicitly requested state.
        if minimize {
            if !unsafe { ShowWindowAsync(h, SW_MINIMIZE) }.as_bool() {
                return Err("Не удалось свернуть окно");
            }
        } else {
            if (iconic || restore) && !unsafe { ShowWindowAsync(h, SW_RESTORE) }.as_bool() {
                return Err("Не удалось восстановить окно");
            }
            // SW_RESTORE уже поставлен в очередь другого потока. Окончательный фокус
            // назначается позднее, отсутствие синхронного ответа не означает ошибку.
            if !unsafe { SetForegroundWindow(h) }.as_bool()
                && !iconic
                && !restore
                && foreground() != w.handle
            {
                return Err("Windows не разрешила переключиться на окно");
            }
        }
        Ok(())
    }
    pub(super) fn close(w: &Window) -> Result<(), &'static str> {
        let Some(h) = checked(w) else {
            return Err("Окно уже закрыто");
        };
        // Только обычная просьба закрыть окно. Приложение само предлагает сохранение.
        unsafe { PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)) }
            .map_err(|_| "Окно не принимает команду закрытия")
    }
    pub(super) fn valid(w: &Window) -> bool {
        checked(w).is_some()
    }
}

enum CatalogRequest {
    Refresh,
    Drop(Insert, Vec<String>),
}
enum Update {
    Catalog(Vec<App>, Vec<App>, bool),
    Dropped(Insert, Vec<App>, usize),
    Windows(Vec<Window>, isize),
    Icon(String, Option<Image>),
}
struct Workers {
    rx: mpsc::Receiver<Update>,
    scan: mpsc::Sender<()>,
    refresh: mpsc::Sender<CatalogRequest>,
    icons: mpsc::Sender<(String, String)>,
}
impl Workers {
    fn new(profile: &Path) -> Self {
        let links = profile.with_file_name("Shortcuts");
        let (tx, rx) = mpsc::channel::<Update>();
        let (scan, scans) = mpsc::channel();
        let (refresh, refreshes) = mpsc::channel();
        let (icons, requests) = mpsc::channel::<(String, String)>();
        let sender = tx.clone();
        let _ = thread::Builder::new()
            .name("Лунокрай · окна".into())
            .spawn(move || {
                let _com = os::Apartment::new();
                let mut old = Vec::new();
                let mut front = 0;
                let mut next = Instant::now();
                let mut clear = next;
                loop {
                    let now = Instant::now();
                    let fg = os::foreground();
                    if fg != front || now >= next {
                        let tasks = if now >= clear {
                            clear = now + Duration::from_secs(30);
                            os::enumerate(&[])
                        } else {
                            os::enumerate(&old)
                        };
                        next = now + Duration::from_millis(650);
                        if old != tasks || front != fg {
                            old = tasks;
                            front = fg;
                            if sender.send(Update::Windows(old.clone(), fg)).is_err() {
                                break;
                            }
                        }
                    }
                    match scans.recv_timeout(Duration::from_millis(90)) {
                        Ok(()) => next = Instant::now(),
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        _ => {}
                    }
                }
            });
        let sender = tx.clone();
        let _ = thread::Builder::new()
            .name("Лунокрай · приложения".into())
            .spawn(move || {
                let _com = os::Apartment::new();
                let mut scan = true;
                let mut stamp = None;
                let mut expiry = Instant::now();
                let mut catalog = vec![];
                loop {
                    if scan {
                        stamp = native_pins::fingerprint();
                        let (apps, pins, complete) = os::discover();
                        catalog.clone_from(&apps);
                        if sender.send(Update::Catalog(apps, pins, complete)).is_err() {
                            break;
                        }
                        scan = false;
                        expiry =
                            Instant::now() + Duration::from_secs(if complete { 180 } else { 30 });
                    }
                    match refreshes.recv_timeout(Duration::from_millis(900)) {
                        Ok(CatalogRequest::Refresh) => scan = true,
                        Ok(CatalogRequest::Drop(place, sources)) => {
                            let apps = shortcuts::resolve(&sources, &catalog, &links);
                            if sender
                                .send(Update::Dropped(place, apps, sources.len()))
                                .is_err()
                            {
                                break;
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            scan = Instant::now() >= expiry || native_pins::fingerprint() != stamp;
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
            });
        let _ = thread::Builder::new()
            .name("Лунокрай · значки".into())
            .spawn(move || {
                let _com = os::Apartment::new();
                while let Ok((key, alternative)) = requests.recv() {
                    let image = os::icon(&key).or_else(|| {
                        if alternative != key {
                            os::icon(&alternative)
                        } else {
                            None
                        }
                    });
                    if tx.send(Update::Icon(key, image)).is_err() {
                        break;
                    }
                }
            });
        Self {
            rx,
            scan,
            refresh,
            icons,
        }
    }
}

#[derive(Clone)]
enum Action {
    Open(&'static str),
    Launch,
    Group,
    Activate(Window),
    Window(Window, WindowCommand),
    Batch(Vec<Window>, PeekAction),
    Program(FileCommand),
    Manage,
    Context(crate::contextual::Choice),
    Recent,
    Document(String),
    Found(filesearch::Hit),
    RecentBack,
    Copy(String),
    Folder(&'static str),
    SetPin(bool),
    ShiftIcon(i32),
    ShowInDock,
    DockFolder(folders::Command),
}

#[derive(Clone)]
struct Entry {
    label: String,
    info: String,
    icon: &'static str,
    app: Option<App>,
    action: Action,
}
impl Entry {
    fn new(
        label: impl Into<String>,
        info: impl Into<String>,
        icon: &'static str,
        app: Option<&App>,
        action: Action,
    ) -> Self {
        Self {
            label: label.into(),
            info: info.into(),
            icon,
            app: app.cloned(),
            action,
        }
    }
    // A row can move when a window retitles or a pin changes ranking. Keep
    // both keyboard focus and the pending mouse press on the original action.
    fn result_token(&self) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        std::mem::discriminant(&self.action).hash(&mut h);
        match &self.action {
            Action::Activate(w) => (w.handle, w.pid).hash(&mut h),
            Action::Launch => self.app.as_ref().map(|a| &a.key).hash(&mut h),
            Action::Open(id) | Action::Folder(id) => id.hash(&mut h),
            Action::Copy(value) => value.hash(&mut h),
            Action::Found(hit) => (hit.path.as_os_str(), hit.directory).hash(&mut h),
            _ => self.label.hash(&mut h),
        }
        h.finish()
    }
    fn name(&self) -> &'static str {
        match self.action {
            Action::Activate(_) => "Переключиться",
            Action::Copy(_) => "Скопировать результат",
            Action::Folder(_)
            | Action::Found(filesearch::Hit {
                directory: true, ..
            }) => "Открыть папку",
            _ => "Открыть",
        }
    }
}

#[derive(Default)]
struct Menu {
    recent: Option<recent::Pending>,
    name: String,
    app: Option<App>,
    items: Vec<Entry>,
    offset: usize,
    selected: usize,
}

// Each icon resumes at its sampled size, including a fast A → B → A
// reversal. Retain the tails while crossing several neighbours in one frame.
struct Zoom {
    from: f32,
    to: f32,
    started: f64,
    calm: bool,
}
impl Zoom {
    fn sample(&self, now: f64) -> f32 {
        let secs = if self.calm { 0.120 } else { 0.105 };
        let t = ((now - self.started) / secs).clamp(0., 1.) as f32;
        if t >= 1. {
            return self.to;
        }
        let ease = if self.calm {
            t * t * (3. - 2. * t)
        } else {
            1. - (1. - t).powi(3)
        };
        self.from + (self.to - self.from) * ease
    }
}
#[derive(Default)]
struct Animation {
    id: String,
    zooms: HashMap<String, Zoom>,
    wake: Option<Instant>,
}
impl Animation {
    fn update(&mut self, ui: &Ui, prefix: &str) {
        if !ui.motion {
            *self = Self::default();
            return;
        }
        let next = if ui.hover.starts_with(prefix) {
            ui.hover.as_str()
        } else {
            ""
        };
        self.zooms
            .retain(|_, z| z.to > 0. || z.sample(ui.time) > 0.);
        if self.id == next {
            return;
        }
        let old = std::mem::replace(&mut self.id, next.into());
        for (id, to) in [(old, 0.), (next.to_owned(), 1.)] {
            if id.is_empty() {
                continue;
            }
            let from = self.zooms.get(&id).map_or(0., |z| z.sample(ui.time));
            self.zooms.insert(
                id,
                Zoom {
                    from,
                    to,
                    started: ui.time,
                    calm: ui.calm,
                },
            );
        }
        self.wake = Some(Instant::now() + Duration::from_millis(130));
    }
    fn progress(&self, ui: &Ui, id: &str) -> f32 {
        if !ui.motion {
            return 0.;
        }
        self.zooms.get(id).map_or(0., |z| z.sample(ui.time))
    }
    fn running(&mut self) -> bool {
        if let Some(end) = self.wake {
            if Instant::now() >= end {
                self.wake = None;
            }
            return true;
        }
        false
    }
}

pub struct Apps {
    interactive: bool,
    attention: attention::Attention,
    pub(crate) badges: bool,
    pub(crate) buttons: crate::taskbar::Buttons,
    dock_size: DockSize,
    split_drag: Option<buttons::SplitDrag>,
    pub(crate) flash: bool,
    arrangement: reorder::Arrangement,
    folders: folders::Folders,
    pending: pending::Pending,
    pub(crate) window_fx: crate::window_fx::Controller,
    workers: Workers,
    profile: PathBuf,
    book: Book,
    pin_notice: Option<String>,
    pub(crate) pin_cursor: Option<usize>,
    pub(crate) launcher_drop: bool,
    drag_pin: Option<App>,
    native_complete: bool,
    catalog: Vec<App>,
    imported: Vec<App>,
    pins: Vec<App>,
    windows: Vec<Window>,
    front: isize,
    press_front: Option<(isize, Instant)>,
    minimized: Option<(String, isize, u32, Instant)>,
    groups: Vec<Group>,
    screens: screens::Projections,
    library: Vec<App>,
    images: HashMap<String, Option<Image>>,
    strip_motion: Animation,
    dock_highlight: lens::Highlight,
    dock_lens: Option<lens::Lens>,
    grid_motion: Animation,
    grid_keys: bool,
    last_hover: String,
    panel: String,
    query: String,
    page: usize,
    selected: usize,
    results: Vec<Entry>,
    files: filesearch::Search,
    files_only: bool,
    tasks: Vec<Window>,
    menu: Menu,
    file_commands: context::FileCommands,
}

fn category(a: &App) -> u8 {
    if matches!(
        stem(&a.exe).to_lowercase().as_str(),
        "notepad"
            | "chrome"
            | "msedge"
            | "firefox"
            | "taskmgr"
            | "mspaint"
            | "snippingtool"
            | "code"
            | "explorer"
            | "winword"
            | "excel"
    ) || matches!(
        a.name.as_str(),
        "Параметры"
            | "Настройки"
            | "Блокнот"
            | "Терминал"
            | "Ножницы"
            | "Калькулятор"
            | "Фотографии"
            | "Microsoft Store"
    ) {
        return 0;
    }
    if a.exe
        .to_lowercase()
        .starts_with(&format!("{}\\", win_dir().to_lowercase()))
        || a.exe.is_empty() && !a.model.contains('!')
        || ["faq", "manual", "release notes", "config file"]
            .iter()
            .any(|needle| a.name.to_lowercase().contains(needle))
    {
        return 3;
    }
    if a.key.starts_with("microsoft.windows") || a.key.starts_with("microsoftwindows") {
        return 2;
    }
    1
}

fn app_token(app: &App) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    app.key.hash(&mut hasher);
    hasher.finish()
}

impl Apps {
    /// Offline render checks never need a catalogue, desktop windows or icon workers.
    pub fn offline() -> Self {
        let workers = Workers {
            rx: mpsc::channel().1,
            scan: mpsc::channel().0,
            refresh: mpsc::channel().0,
            icons: mpsc::channel().0,
        };
        let mut apps = Self::with_workers(PathBuf::new(), None, workers);
        apps.set_interactive(false);
        apps
    }
    pub fn preview_pins(&mut self, count: usize) {
        if self.interactive || !self.profile.as_os_str().is_empty() {
            return;
        }
        self.pins = (0..count.min(MAX_VISIBLE + 1))
            .map(reorder::demo_app)
            .collect();
        self.rebuild(true);
    }
    pub fn new(data: &Path) -> Self {
        let profile = data.join("app-pins.json");
        let book = Book::read(&profile);
        let workers = Workers::new(&profile);
        let mut apps = Self::with_workers(profile, Some(book), workers);
        if apps.folders.any() {
            apps.rebuild(true);
        }
        apps
    }

    fn with_workers(profile: PathBuf, saved: Option<Book>, workers: Workers) -> Self {
        Self {
            workers,
            interactive: true,
            attention: Default::default(),
            badges: true,
            buttons: Default::default(),
            dock_size: DockSize::new(26, 11),
            split_drag: None,
            flash: true,
            arrangement: reorder::Arrangement::load(&profile),
            folders: folders::Folders::load(&profile),
            pending: Default::default(),
            window_fx: Default::default(),
            profile,
            book: saved.unwrap_or_default(),
            pin_notice: None,
            pin_cursor: None,
            launcher_drop: false,
            drag_pin: None,
            native_complete: false,
            catalog: vec![],
            imported: vec![],
            pins: vec![],
            windows: vec![],
            front: 0,
            press_front: None,
            minimized: None,
            groups: vec![],
            screens: Default::default(),
            library: vec![],
            images: HashMap::new(),
            strip_motion: Animation::default(),
            dock_highlight: lens::Highlight::default(),
            dock_lens: Some(lens::Lens::default()),
            grid_motion: Animation::default(),
            grid_keys: false,
            last_hover: String::new(),
            panel: String::new(),
            query: String::new(),
            page: 0,
            selected: 0,
            results: Vec::new(),
            files: Default::default(),
            files_only: false,
            tasks: Vec::new(),
            menu: Menu::default(),
            file_commands: context::FileCommands::new(),
        }
    }

    /// Предпросмотр позволяет открывать внутренние панели без команд рабочему столу.
    pub fn set_interactive(&mut self, yes: bool) {
        self.interactive = yes;
        if !yes {
            self.pending = Default::default();
            self.stop_search();
            self.press_front = None;
            self.minimized = None;
            self.window_fx.cancel();
        }
    }

    /// До обработки щелчка Windows может передать фокус самой панели.
    /// Второй вызов из WM_LBUTTONDOWN не должен затереть внешний HWND из WM_MOUSEACTIVATE.
    pub fn remember_foreground(&mut self, hwnd: isize) {
        if self.interactive && hwnd != 0 && os::external(hwnd) {
            self.press_front = Some((hwnd, Instant::now()));
        }
    }
    pub fn poll(&mut self) -> bool {
        let mut rebuild = false;
        let mut dirty = self.poll_recent()
            | self.strip_motion.running()
            | self.grid_motion.running()
            | self.arrangement.animating(Instant::now())
            | self.folder_animation();
        let mut changed_library = false;
        while let Ok(update) = self.workers.rx.try_recv() {
            match update {
                Update::Icon(key, pic) => {
                    self.images.insert(key, pic);
                    dirty = true;
                }
                Update::Catalog(apps, pins, complete) => {
                    if self.catalog != apps
                        || self.imported != pins
                        || self.native_complete != complete
                    {
                        self.catalog = apps;
                        self.imported = pins;
                        self.native_complete = complete;
                        self.sync_pins();
                        changed_library = true;
                        rebuild = true;
                    }
                }
                Update::Dropped(place, apps, count) => {
                    self.pin_notice = Some(self.insert_pins(place, apps, count));
                    dirty = true;
                }
                Update::Windows(windows, front) => {
                    dirty |= front != self.front;
                    self.front = front;
                    if windows != self.windows {
                        self.windows = windows;
                        rebuild = true;
                    }
                }
            }
        }
        if rebuild {
            self.rebuild(changed_library);
        }
        if let Some(key) = self.window_fx.launch_key()
            && let Some(w) = self
                .groups
                .iter()
                .find(|g| g.app.key == key)
                .and_then(|g| g.windows.iter().find(|w| w.handle == self.front))
        {
            self.window_fx.appeared(w.handle, w.pid);
        }
        if self.files.poll() && self.searching() {
            self.refresh_results();
            dirty = true;
        }
        dirty |= self.poll_attention();
        dirty || rebuild
    }

    fn pinned(&self, a: &App) -> bool {
        self.pins.iter().any(|p| p.key == a.key)
    }
    fn group(&self, a: &App) -> Option<&Group> {
        self.groups.iter().find(|g| g.app.key == a.key)
    }
    fn label(&self, a: &App) -> String {
        if a.model.contains('!')
            && self
                .groups
                .iter()
                .any(|g| !g.app.model.contains('!') && g.app.name == a.name)
        {
            format!(
                "{} · {}",
                a.name,
                crate::i18n::pick("Store", "Store", "商店")
            )
        } else {
            a.name.clone()
        }
    }

    fn identify(&self, w: &Window) -> App {
        if w.model == "Orbita.Video" {
            return App::new(
                crate::i18n::tr("Видео · Лунокрай").into(),
                String::new(),
                w.exe.clone(),
                w.model.clone(),
            );
        }
        let entries = || {
            self.pins
                .iter()
                .chain(&self.catalog)
                .chain(&self.folders.shortcuts)
        };
        if !w.model.is_empty() {
            let key = w.model.to_lowercase();
            if let Some(app) = entries().find(|a| a.key == key) {
                return app.clone();
            }
        }
        if !w.exe.is_empty() {
            if let Some(app) = entries().find(|a| a.exe.eq_ignore_ascii_case(&w.exe)) {
                return app.clone();
            }
            if let Some(app) = entries().find(|a| executable_alias(&w.exe, &a.exe)) {
                return app.clone();
            }
        }
        if is_exe(&w.exe) {
            return App::executable(&w.exe);
        }
        App::new(
            crate::i18n::tr("Приложение Windows").into(),
            String::new(),
            String::new(),
            format!("pid-{}", w.pid),
        )
    }

    fn rebuild(&mut self, catalog_changed: bool) {
        if catalog_changed {
            self.folders
                .resolve(&self.pins, &self.catalog, &self.imported, &self.profile);
        }
        let mut new: Vec<Group> = self
            .pins
            .iter()
            .chain(&self.folders.shortcuts)
            .map(|a| Group {
                app: a.clone(),
                windows: Vec::new(),
            })
            .collect();
        for w in &self.windows {
            let app = self.identify(w);
            if let Some(g) = new.iter_mut().find(|g| g.app.key == app.key) {
                g.windows.push(w.clone());
            } else {
                new.push(Group {
                    app,
                    windows: vec![w.clone()],
                });
            }
        }
        // Preserve the automatic window order first, then apply the saved
        // layout. Closing an unpinned app never turns it into a shortcut.
        self.arrangement
            .dock(&mut new, self.pins.len() + self.folders.shortcuts.len());
        self.folders.pack(&mut new);
        self.pending.observe(&new, Instant::now());
        let all_changed = self
            .screens
            .populate(&mut new, &self.pins, &self.folders.shortcuts);
        let changed = catalog_changed
            || all_changed
            || new.len() != self.groups.len()
            || new
                .iter()
                .zip(&self.groups)
                .any(|(n, o)| n.app != o.app || n.windows.is_empty() != o.windows.is_empty());
        self.groups = new;
        if changed {
            self.folders.cancel_drag();
            self.arrangement.invalidate();
            self.drag_pin = None;
            self.split_drag = None;
            self.pin_cursor = None;
            let library = self.ordered();
            if self.panel == "launcher"
                && self.grid_keys
                && !self.searching()
                && let Some(old) = self.library.get(self.selected)
                && let Some(i) = library.iter().position(|a| a.key == old.key)
            {
                self.selected = i;
            }
            self.library = library;
            if self.images.len() > 384 {
                self.images
                    .retain(|key, _| self.library.iter().any(|a| a.launch == *key));
            }
            for app in self
                .screens
                .all_or(&self.groups)
                .iter()
                .map(|g| &g.app)
                .chain(self.library.iter().take(GRID_PAGE))
            {
                Self::request(&self.workers, &mut self.images, app);
            }
        }
        if self.panel == "windows" || self.panel == "search" || self.panel == "launcher" {
            self.refresh_results();
        }
    }

    fn ordered(&self) -> Vec<App> {
        let mut rest: Vec<&App> = self.catalog.iter().collect();
        rest.sort_by_cached_key(|a| (category(a), a.exe.eq_ignore_ascii_case(a.id())));
        let mut seen = HashSet::new();
        let mut registered = HashSet::new();
        let mut direct = HashSet::new();
        let mut library = Vec::new();
        let mut running = self
            .screens
            .all_or(&self.groups)
            .iter()
            .filter(|g| !g.windows.is_empty() || self.folders.owner(&g.app).is_none())
            .map(|g| &g.app)
            .collect::<Vec<_>>();
        self.arrangement.native(&mut running);
        for a in self.pins.iter().chain(running).chain(rest) {
            if !a.can_launch() || !seen.insert(a.key.clone()) {
                continue;
            }
            if !a.exe.is_empty() {
                let key = (a.exe.to_lowercase(), a.name.to_lowercase());
                let plain = a.exe.eq_ignore_ascii_case(a.id());
                if direct.contains(&key) || plain && registered.contains(&key) {
                    continue;
                }
                registered.insert(key.clone());
                if plain {
                    direct.insert(key);
                }
            }
            library.push(a.clone());
        }
        self.arrangement.grid(&mut library);
        library
    }

    fn request(workers: &Workers, images: &mut HashMap<String, Option<Image>>, a: &App) {
        if a.can_launch() && !images.contains_key(&a.launch) {
            images.insert(a.launch.clone(), None);
            let _ = workers.icons.send((a.launch.clone(), a.exe.clone()));
        }
    }

    fn photo(&self, ui: &mut Ui, a: &App, x: f32, y: f32, size: f32) {
        if self.demo_icon(ui, a, x, y, size) {
            return;
        }
        if a.model == "Orbita.Video" {
            ui.gradient(x, y, size, size, size * 0.28, 0xffa587ff, 0xff644bd9);
            ui.icon(x, y, size, size, "\u{e8b2}", size * 0.64, WHITE);
            return;
        }
        if let Some(Some(image)) = self.images.get(&a.launch) {
            ui.app_icon(x, y, size, image);
        } else {
            ui.icon(x, y, size, size, "\u{ecaa}", size * 0.8, DIM);
        }
    }

    fn zoom_photo(&self, ui: &mut Ui, a: &App, center: (f32, f32), range: IconZoom, t: f32) {
        let size = range.rest + (range.peak - range.rest) * t;
        let (x, y) = (center.0 - size / 2., center.1 - range.lift * t - size / 2.);
        if t > 0.
            && t < 1.
            && a.model != "Orbita.Video"
            && let Some(Some(image)) = self.images.get(&a.launch)
        {
            ui.zoom_icon(crate::ui::Rect::new(x, y, size, size), image, range);
        } else {
            self.photo(ui, a, x, y, size);
        }
    }

    pub(crate) fn multiple_windows(&self, id: &str) -> bool {
        matches!(buttons::token(id), Some((_, None)))
            && self
                .preview_group(id)
                .is_some_and(|group| group.windows.len() > 1)
    }

    pub fn peek(&self, id: &str) -> Option<PeekGroup> {
        let group = self.preview_group(id)?;
        let (_, only) = buttons::token(id)?;
        let front = os::foreground();
        let root = os::root(front);
        let windows: Vec<_> = group
            .windows
            .iter()
            .filter(|w| only.is_none_or(|key| key == (w.handle, w.pid)))
            .filter_map(|w| os::peek_window(w, front, root))
            .collect();
        (!windows.is_empty()).then(|| PeekGroup {
            name: group.app.name.clone(),
            icon: self.images.get(&group.app.launch).cloned().flatten(),
            windows,
        })
    }

    pub fn peek_action(
        &mut self,
        id: &str,
        handle: isize,
        pid: u32,
        action: PeekAction,
    ) -> Result<(), &'static str> {
        if !self.interactive {
            return Err("Управление окнами отключено в режиме проверки");
        }
        let group = self.preview_group(id).ok_or("Группа окон изменилась")?;
        if buttons::token(id)
            .and_then(|(_, w)| w)
            .is_some_and(|key| key != (handle, pid))
        {
            return Err("Выбрано другое окно");
        }
        let w = group
            .peek_target(handle, pid)
            .ok_or("Окно уже закрыто")?
            .clone();
        let minimized = (action == PeekAction::Minimize)
            .then(|| (group.app.key.clone(), handle, pid, Instant::now()));
        self.window_fx.cancel();
        let result = os::peek_command(&w, action);
        if result.is_ok() {
            self.press_front = None;
            self.minimized = minimized;
        }
        let _ = self.workers.scan.send(());
        result
    }

    pub fn width(&self) -> f32 {
        self.width_for(&self.groups)
    }
    /// Same cached source the Dock uses. Match the exact HWND/PID, not a title.
    pub fn window_icon(&self, hwnd: isize, pid: u32) -> Option<&Image> {
        let group = self
            .screens
            .all_or(&self.groups)
            .iter()
            .find(|g| g.windows.iter().any(|w| w.handle == hwnd && w.pid == pid))?;
        self.images.get(&group.app.launch)?.as_ref()
    }
    pub fn clear_zoom(&mut self) {
        self.clear_dock_motion();
        self.grid_motion = Animation::default();
    }
    /// Aggregate counts only. Avoid writing window names or paths to diagnostics.
    pub fn icon_counts(&self) -> (usize, usize, usize) {
        let n = self.visible_groups();
        let mut ready = 0;
        let mut large = 0;
        for g in self.groups.iter().take(n) {
            if g.app.model == "Orbita.Video" {
                ready += 1;
                large += 1;
            } else if let Some(Some(image)) = self.images.get(&g.app.launch) {
                ready += 1;
                large += usize::from(image.w.min(image.h) >= 96);
            }
        }
        (n, ready, large)
    }
    pub fn open(&mut self, id: &str) -> Vec<Cmd> {
        self.stop_search();
        self.panel = id.into();
        self.grid_keys = false;
        self.last_hover.clear();
        self.query.clear();
        self.page = 0;
        self.selected = 0;
        self.tasks.clear();
        self.results.clear();
        if id == "appmenu" {
            return Vec::new();
        }
        self.folders.close_panel();
        self.menu = Menu::default();
        self.refresh_results();
        if matches!(id, "launcher" | "search" | "windows") {
            vec![Cmd::Focus(QUERY.into())]
        } else {
            Vec::new()
        }
    }

    fn searching(&self) -> bool {
        self.panel == "search" || self.panel == "launcher" && !self.query.trim().is_empty()
    }
    fn page_size(&self) -> usize {
        match self.panel.as_str() {
            "windows" => WINDOWS_PAGE,
            "search" => 5,
            "launcher" if self.searching() => 8,
            "appmenu" => self.menu.capacity(),
            _ => GRID_PAGE,
        }
    }
    fn total(&self) -> usize {
        if self.panel == "windows" {
            self.tasks.len()
        } else if self.panel == "appmenu" {
            self.menu.items.len()
        } else if self.searching() {
            self.results.len()
        } else {
            self.library.len()
        }
    }
    fn pages(&self) -> usize {
        self.total().div_ceil(self.page_size()).max(1)
    }
    fn refresh_results(&mut self) {
        if self.panel == "windows" {
            let old = self.tasks.get(self.selected).map(|w| (w.handle, w.pid));
            let q = normalize(&self.query);
            let alt = alternative(&q);
            self.tasks = self
                .windows
                .iter()
                .filter(|w| {
                    rank(&w.title, &q, &alt) < 100 || rank(&self.identify(w).name, &q, &alt) < 100
                })
                .cloned()
                .collect();
            self.selected = old
                .and_then(|key| self.tasks.iter().position(|w| (w.handle, w.pid) == key))
                .unwrap_or(0);
        } else if self.searching() {
            let old = self.results.get(self.selected).map(Entry::result_token);
            self.results = self.find(&self.query);
            if let Some(token) = old
                && let Some(i) = self.results.iter().position(|e| e.result_token() == token)
            {
                self.selected = i;
            }
        }
        self.selected = self.selected.min(self.total().saturating_sub(1));
        self.page = self.selected / self.page_size();
        self.request_page();
    }
    fn request_page(&mut self) {
        let count = self.page_size();
        let start = self.page * count;
        if self.panel == "appmenu" {
            for app in self
                .menu
                .items
                .iter()
                .skip(self.menu.offset)
                .take(self.menu.capacity())
                .filter_map(|row| row.app.as_ref())
            {
                Self::request(&self.workers, &mut self.images, app);
            }
        } else if self.searching() {
            for app in self
                .results
                .iter()
                .skip(start)
                .take(count)
                .filter_map(|row| row.app.as_ref())
            {
                Self::request(&self.workers, &mut self.images, app);
            }
        } else if self.panel == "launcher" {
            for app in self.library.iter().skip(start).take(count) {
                Self::request(&self.workers, &mut self.images, app);
            }
        }
    }

    fn find(&self, text: &str) -> Vec<Entry> {
        let q = normalize(text);
        let alt = alternative(&q);
        let mut matches: Vec<(i32, Entry)> = Vec::new();
        if q.chars().any(|c| c.is_ascii_digit())
            && q.chars().any(|c| "+-−*/×÷%()^".contains(c))
            && let Some(answer) = crate::planner::calculate(&q)
        {
            matches.push((
                -100,
                Entry::new(
                    answer.clone(),
                    crate::i18n::tr("Вычисление"),
                    "\u{e8ef}",
                    None,
                    Action::Copy(answer),
                ),
            ));
        }
        let mut add = |mut entry: Entry, priority: i32, alias: &str| {
            let mut r = rank(&entry.label, &q, &alt);
            // Index built-in tools in all supported languages. Window titles
            // and user-provided shortcuts must never go through the dictionary.
            if matches!(entry.action, Action::Open(_) | Action::Folder(_))
                && let Some((en, zh)) = crate::i18n::apps::search_names(&entry.label)
            {
                r = r.min(rank(en, &q, &alt)).min(rank(zh, &q, &alt));
                entry.label = crate::i18n::tr(&entry.label).to_owned();
            }
            if !alias.is_empty() {
                r = r.min(rank(alias, &q, &alt) + 1);
            }
            if r < 100 {
                matches.push((r * 10 + priority, entry));
            }
        };
        for a in &self.library {
            let exe = stem(&a.exe).to_lowercase();
            let alias = match exe.as_str() {
                "chrome" => "chrome хром гугл google 谷歌浏览器 谷歌",
                "msedge" => "msedge edge эдж 微软浏览器",
                "telegram" => "telegram телеграм 电报",
                "discord" => "discord дискорд",
                "explorer" => "explorer file explorer проводник файлы 文件资源管理器 文件",
                "notepad" => "notepad блокнот 记事本",
                "mspaint" => "mspaint paint рисование 画图",
                "snippingtool" => "snippingtool snipping tool ножницы 截图工具",
                "taskmgr" => "taskmgr task manager диспетчер задач 任务管理器",
                "cmd" => "cmd command prompt командная строка 命令提示符",
                "windowsterminal" => "windowsterminal terminal терминал 终端",
                _ => &exe,
            };
            let (info, priority) = if self.pinned(a) {
                ("На панели", 0)
            } else if self.group(a).is_some_and(|g| !g.windows.is_empty()) {
                ("Запущено", 1)
            } else {
                ("Приложение", 4)
            };
            add(
                Entry::new(
                    self.label(a),
                    crate::i18n::tr(info),
                    "",
                    Some(a),
                    Action::Launch,
                ),
                priority,
                alias,
            );
        }
        for w in &self.windows {
            let app = self.identify(w);
            add(
                Entry::new(
                    &w.title,
                    format!(
                        "{} · {}",
                        app.name,
                        crate::i18n::pick("окно", "window", "窗口")
                    ),
                    "",
                    Some(&app),
                    Action::Activate(w.clone()),
                ),
                3,
                "",
            );
        }
        for (name, glyph, id, alias) in [
            (
                "Калькулятор",
                "\u{e8ef}",
                "calc",
                "посчитать calc calculate 计算",
            ),
            ("Заметки", "\u{e70b}", "notes", "notes текст text 笔记 文本"),
            (
                "Календарь",
                "\u{e787}",
                "calendar",
                "calendar дата date 日期",
            ),
            (
                "Таймер",
                "\u{e916}",
                "clock",
                "часы время timer clock time 时钟 时间",
            ),
            (
                "Музыка",
                "\u{e8d6}",
                "music",
                "media плеер player 媒体 播放器",
            ),
            (
                "Все окна",
                "\u{e7f4}",
                "windows",
                "переключить окна switch windows 切换窗口",
            ),
            (
                "Быстрые настройки",
                "\u{e713}",
                "controls",
                "звук сеть громкость sound network volume 声音 网络 音量",
            ),
            (
                "Вид панели",
                "\u{e790}",
                "look",
                "параметры лунокрая цвет тема lunokray color theme 颜色 主题",
            ),
        ] {
            add(
                Entry::new(
                    name,
                    crate::i18n::tr("Лунокрай"),
                    glyph,
                    None,
                    Action::Open(id),
                ),
                1,
                alias,
            );
        }
        for (name, path, alias) in [
            (
                "Загрузки",
                "shell:Downloads",
                "downloads скачать download 下载",
            ),
            ("Документы", "shell:Personal", "documents"),
            ("Рабочий стол", "shell:Desktop", "desktop"),
            (
                "Изображения",
                "shell:My Pictures",
                "pictures фото photos 照片",
            ),
        ] {
            add(
                Entry::new(
                    name,
                    crate::i18n::tr("Папка"),
                    "\u{e8b7}",
                    None,
                    Action::Folder(path),
                ),
                2,
                alias,
            );
        }
        add(
            Entry::new(
                "Параметры Windows",
                crate::i18n::tr("Система"),
                "\u{e713}",
                None,
                Action::Folder("ms-settings:"),
            ),
            2,
            "настройки settings windows 设置 系统设置",
        );
        if self.files_only {
            matches.clear();
        }
        self.add_files(&mut matches);
        matches.sort_by_key(|(score, _)| *score);
        matches.into_iter().take(120).map(|(_, e)| e).collect()
    }

    fn header(&self, ui: &mut Ui) {
        let windows = self.panel == "windows";
        let compact = self.panel == "search";
        ui.hit("a:panel", 0.0, 0.0, ui.width, ui.height, "");
        ui.icon(0.0, 1.0, 43.0, 44.0, "\u{e721}", 18.0, WHITE);
        let placeholder = if windows {
            "Поиск по открытым окнам"
        } else {
            "Поиск приложений, файлов, папок и окон"
        };
        ui.field(
            QUERY,
            43.0,
            2.0,
            556.0,
            42.0,
            &self.query,
            placeholder,
            false,
        );
        if !self.query.is_empty() {
            symbol(
                ui,
                "a:clear",
                (605.0, 8.0),
                29.0,
                "\u{e711}",
                12.0,
                "Очистить",
            );
        }
        ui.rect(653.0, 10.0, 30.0, 25.0, 7.0, CHIP);
        ui.button("a:esc", 648.0, 6.0, 40.0, 33.0, 8.0, "Закрыть");
        ui.center(648.0, 6.0, 40.0, 33.0, "Esc", 11.5, WHITE, 400);
        let y = if compact { 263.0 } else { 52.0 };
        let caption = if windows {
            format!(
                "{} · {}",
                crate::i18n::tr("Открытые окна"),
                self.tasks.len()
            )
        } else if compact {
            match self.results.len() {
                0 => "Поиск".into(),
                1 => format!("Enter   {}", crate::i18n::tr(self.results[0].name())),
                _ => "↑  ↓   Выбор      Enter   Открыть".into(),
            }
        } else if self.searching() {
            format!("{} · {}", crate::i18n::tr("Найдено"), self.results.len())
        } else {
            format!("{} · {}", crate::i18n::tr("Приложения"), self.library.len())
        };
        if self.searching() && !self.query.trim().is_empty() {
            self.draw_filters(ui, y);
        } else {
            ui.text(
                12.0,
                y,
                345.0,
                35.0,
                &caption,
                if compact { 12.5 } else { 14.5 },
                if compact { GREY } else { WHITE },
                if compact { 400 } else { 600 },
            );
        }
        if self.pages() > 1 {
            let x = if windows {
                546.0
            } else if compact {
                367.0
            } else {
                501.0
            };
            let before = self.page > 0;
            let after = self.page + 1 < self.pages();
            if before {
                ui.button("a:prev", x + 5.0, y + 2.0, 31.0, 31.0, 9.0, "Назад");
            }
            if after {
                ui.button("a:next", x + 112.0, y + 2.0, 31.0, 31.0, 9.0, "Дальше");
            }
            ui.icon(
                x + 5.0,
                y + 2.0,
                31.0,
                31.0,
                "\u{e76b}",
                13.0,
                if before { WHITE } else { 0xff5d5d63 },
            );
            ui.center(
                x + 42.0,
                y,
                65.0,
                35.0,
                &format!("{} / {}", self.page + 1, self.pages()),
                12.0,
                DIM,
                400,
            );
            ui.icon(
                x + 112.0,
                y + 2.0,
                31.0,
                31.0,
                "\u{e76c}",
                13.0,
                if after { WHITE } else { 0xff5d5d63 },
            );
        }
        if !compact && !windows {
            symbol(
                ui,
                "a:refresh",
                (656.0, 54.0),
                30.0,
                "\u{e72c}",
                14.0,
                "Обновить список  ·  F5",
            );
        }
    }

    fn footer(&self, ui: &mut Ui) {
        if self.panel == "windows" {
            ui.text(
                10.0,
                429.0,
                500.0,
                41.0,
                "Стрелки для выбора    ·    Enter для перехода",
                12.0,
                DIM,
                400,
            );
            tab(
                ui,
                "launcher",
                554.0,
                432.0,
                135.0,
                "\u{e71d}",
                "Приложения",
            );
        } else if self.panel == "search" {
            for (i, (id, glyph, label)) in [
                ("a:open:launcher", "\u{e71d}", "Приложения"),
                ("a:open:windows", "\u{e7f4}", "Все окна"),
                ("a:open:calc", "\u{e8ef}", "Калькулятор"),
                ("a:open:controls", "\u{e713}", "Быстрые настройки"),
            ]
            .iter()
            .enumerate()
            {
                symbol(
                    ui,
                    id,
                    (540.0 + i as f32 * 38.0, 260.5),
                    38.0,
                    glyph,
                    16.0,
                    label,
                );
            }
        } else {
            for (id, x, w, glyph, name) in [
                ("windows", 2.0, 84.0, "\u{e7f4}", "Окна"),
                ("notes", 90.0, 106.0, "\u{e70b}", "Заметки"),
                ("calendar", 200.0, 113.0, "\u{e787}", "Календарь"),
                ("clock", 317.0, 103.0, "\u{e916}", "Таймер"),
                ("calc", 424.0, 134.0, "\u{e8ef}", "Калькулятор"),
            ] {
                tab(ui, id, x, 422.0, w, glyph, name);
            }
            symbol(
                ui,
                "a:downloads",
                (569.0, 422.0),
                34.0,
                "\u{e896}",
                16.0,
                "Загрузки",
            );
            symbol(
                ui,
                "a:open:look",
                (615.0, 422.0),
                34.0,
                "\u{e790}",
                16.0,
                "Вид панели",
            );
            symbol(
                ui,
                "a:open:controls",
                (655.0, 422.0),
                34.0,
                "\u{e713}",
                16.0,
                "Быстрые настройки",
            );
        }
    }

    pub fn draw(&mut self, ui: &mut Ui, id: &str) {
        if self.panel != id {
            self.open(id);
        }
        if id == "appmenu" {
            self.draw_menu(ui);
            return;
        }
        self.header(ui);
        let pin_row = self.launcher_drop || self.drag_pin.is_some() || self.pin_cursor.is_some();
        if !pin_row {
            self.footer(ui);
        } else if self.total() == 0 {
            self.draw_pin_row(ui);
        }
        if self.total() == 0 {
            let label = if self.files.busy() && self.searching() {
                "Поиск файлов на дисках…"
            } else if self.catalog.is_empty() && id == "launcher" && self.query.is_empty() {
                "Загружаем приложения…"
            } else if id == "windows" && self.query.is_empty() {
                "Нет открытых окон"
            } else {
                "Ничего не найдено"
            };
            ui.center(
                0.0,
                ui.height * 0.5 - 20.0,
                ui.width,
                40.0,
                label,
                16.0,
                DIM,
                400,
            );
            return;
        }
        if ui.hover != self.last_hover {
            self.last_hover.clone_from(&ui.hover);
            if let Some(token) = suffix(&ui.hover, "a:r:")
                && let Some(i) = self
                    .results
                    .iter()
                    .position(|e| e.result_token() == token as u64)
            {
                self.selected = i;
            }
            if let Some(h) = suffix(&ui.hover, "a:w:")
                && let Some(i) = self.tasks.iter().position(|w| w.handle as usize == h)
            {
                self.selected = i;
            }
        }
        if id == "windows" {
            self.draw_windows(ui);
        } else if self.searching() {
            self.draw_results(ui);
        } else {
            self.draw_grid(ui);
        }
        if pin_row {
            self.draw_pin_row(ui);
        }
    }

    fn draw_windows(&self, ui: &mut Ui) {
        for (i, w) in self
            .tasks
            .iter()
            .skip(self.page * WINDOWS_PAGE)
            .take(WINDOWS_PAGE)
            .enumerate()
        {
            let x = (i % 3) as f32 * (692.0 / 3.0) + 4.0;
            let y = 93.0 + (i / 3) as f32 * 85.0;
            let width = 692.0 / 3.0 - 8.0;
            let selected = self.selected == self.page * WINDOWS_PAGE + i;
            if selected {
                ui.rect(x, y, width, 77.0, 15.0, ui.accent);
            }
            ui.rect(
                x + 1.0,
                y + 1.0,
                width - 2.0,
                75.0,
                14.0,
                if selected { 0xff292933 } else { SURFACE },
            );
            let id = format!("a:w:{}", w.handle as usize);
            ui.raw_button(&id, x + 1.0, y + 1.0, width - 2.0, 75.0, 14.0, &w.title);
            let a = self.identify(w);
            self.photo(ui, &a, x + 15.0, y + 13.0, 27.0);
            ui.raw_text(
                x + 51.0,
                y + 7.0,
                width - 92.0,
                38.0,
                &a.name,
                13.0,
                WHITE,
                600,
            );
            ui.raw_text(
                x + 16.0,
                y + 45.0,
                width - 32.0,
                22.0,
                &w.title,
                12.0,
                DIM,
                400,
            );
            symbol(
                ui,
                &format!("a:x:{}", w.handle as usize),
                (x + width - 35.0, y + 11.0),
                25.0,
                "\u{e711}",
                11.0,
                "Закрыть окно",
            );
        }
    }

    fn draw_results(&self, ui: &mut Ui) {
        let compact = self.panel == "search";
        let y0 = if compact { 52.0 } else { 87.0 };
        let height = if compact { 205.0 } else { 326.0 };
        let first = self.page * self.page_size();
        for (j, entry) in self
            .results
            .iter()
            .skip(first)
            .take(self.page_size())
            .enumerate()
        {
            let y = y0 + 1.0 + j as f32 * 40.0;
            let i = first + j;
            let id = format!("a:r:{}", entry.result_token());
            if i == self.selected {
                ui.rect(0.0, y, 438.0, 38.0, 12.0, CHIP);
            }
            if let Action::Found(hit) = &entry.action {
                file_results::draw_row(ui, &id, entry, hit, y);
                continue;
            }
            ui.raw_button(
                &id,
                0.0,
                y,
                438.0,
                38.0,
                12.0,
                if entry.label.chars().count() > 36 {
                    &entry.label
                } else {
                    ""
                },
            );
            if let Some(a) = &entry.app {
                self.photo(ui, a, 10.0, y + 7.0, 24.0);
            } else {
                ui.icon(1.0, y, 41.0, 38.0, entry.icon, 17.0, WHITE);
            }
            ui.raw_text(46.0, y, 263.0, 38.0, &entry.label, 14.0, WHITE, 400);
            ui.raw_center(315.0, y, 118.0, 38.0, &entry.info, 11.5, DIM, 400);
        }
        if let Some(e) = self.results.get(self.selected) {
            if let Action::Found(hit) = &e.action {
                file_results::preview(ui, e, hit, y0, height);
                return;
            }
            let x = 449.0;
            let side = if compact { 43.0 } else { 50.0 };
            let cx = x + 121.5;
            let pin = e.app.as_ref().is_some_and(|a| a.can_launch()) && !self.catalog.is_empty();
            let room = height - 20.0 - 39.0 - if pin { 40.0 } else { 0.0 };
            let top = y0 + 10.0 + (room - side - 48.0) * 0.5;
            ui.rect(x, y0, 243.0, height, 19.0, SURFACE);
            if let Some(a) = &e.app {
                self.photo(ui, a, cx - side / 2.0, top, side);
            } else {
                ui.rect(cx - side / 2.0, top, side, side, 14.0, 0xff393941);
                ui.icon(
                    cx - side / 2.0,
                    top,
                    side,
                    side,
                    e.icon,
                    if compact { 23.0 } else { 28.0 },
                    WHITE,
                );
            }
            ui.raw_center(
                x + 13.0,
                top + side + 3.0,
                217.0,
                26.0,
                &e.label,
                15.5,
                WHITE,
                600,
            );
            ui.raw_center(
                x + 13.0,
                top + side + 28.0,
                217.0,
                20.0,
                &e.info,
                12.0,
                DIM,
                400,
            );
            let actions = y0 + height - 47.0;
            if pin {
                let on = e.app.as_ref().is_some_and(|a| self.pinned(a));
                preview_action(
                    ui,
                    "a:pin",
                    actions - 40.0,
                    if on { "\u{e77a}" } else { "\u{e718}" },
                    if on {
                        "Открепить от панели"
                    } else {
                        "Закрепить на панели"
                    },
                    false,
                );
            }
            preview_action(
                ui,
                "a:go",
                actions,
                if matches!(e.action, Action::Copy(_)) {
                    "\u{e8c8}"
                } else {
                    "\u{e8a7}"
                },
                e.name(),
                true,
            );
        }
    }

    pub fn menu_size(&self) -> (f32, f32) {
        if let Some(size) = self.folders.panel_size() {
            return size;
        }
        (
            300.0,
            43.0 + self.menu.items.len().min(self.menu.capacity()) as f32 * self.menu.row_height(),
        )
    }

    fn set_menu(&mut self, menu: Menu) -> Vec<Cmd> {
        if menu.items.is_empty() {
            return Vec::new();
        }
        for app in menu
            .items
            .iter()
            .take(menu.capacity())
            .filter_map(|row| row.app.as_ref())
        {
            Self::request(&self.workers, &mut self.images, app);
        }
        self.folders.close_panel();
        self.menu = menu;
        vec![Cmd::Open("appmenu")]
    }

    fn overflow(&mut self) -> Vec<Cmd> {
        let mut menu = Menu {
            name: crate::i18n::tr("Ещё приложения").into(),
            ..Default::default()
        };
        if !self.separate_more(&mut menu) {
            for g in self.groups.iter().skip(MAX_VISIBLE - 1) {
                menu.items
                    .push(Entry::new(&g.app.name, "", "", Some(&g.app), Action::Group));
            }
        }
        menu.items.push(Entry::new(
            crate::i18n::tr("Все окна"),
            "",
            "\u{e7f4}",
            None,
            Action::Open("windows"),
        ));
        self.set_menu(menu)
    }

    fn draw_menu(&mut self, ui: &mut Ui) {
        if self.draw_folder_panel(ui) {
            return;
        }
        let (width, height) = self.menu_size();
        ui.hit("a:menubg", 0.0, 0.0, width, height, "");
        if let Some(app) = &self.menu.app {
            self.photo(ui, app, 7.0, 6.0, 25.0);
        } else {
            ui.icon(1.0, 0.0, 37.0, 37.0, "\u{e71d}", 18.0, WHITE);
        }
        let capacity = self.menu.capacity();
        let stride = self.menu.row_height();
        let line = stride - 1.;
        let scroll = self.menu.items.len() > capacity;
        ui.raw_text(
            43.0,
            0.0,
            width - if scroll { 118.0 } else { 53.0 },
            37.0,
            &self.menu.name,
            14.0,
            WHITE,
            600,
        );
        if scroll {
            symbol(
                ui,
                "a:mup",
                (width - 72.0, 2.0),
                32.0,
                "\u{e70e}",
                12.0,
                "Вверх",
            );
            symbol(
                ui,
                "a:mdown",
                (width - 36.0, 2.0),
                32.0,
                "\u{e70d}",
                12.0,
                "Вниз",
            );
        }
        ui.line(8.0, 39.0, width - 8.0, 39.0, 1.0, 0xff34343c);
        if self.last_hover != ui.hover {
            self.last_hover.clone_from(&ui.hover);
            if let Some(i) = suffix(&ui.hover, "a:m:")
                && i < self.menu.items.len()
            {
                self.menu.selected = i;
            }
        }
        for (j, e) in self
            .menu
            .items
            .iter()
            .skip(self.menu.offset)
            .take(capacity)
            .enumerate()
        {
            let i = j + self.menu.offset;
            let y = 43.0 + stride * j as f32;
            if j != 0 && self.menu.separator(i) {
                ui.line(8., y - 0.5, width - 8., y - 0.5, 1., 0xff383842);
            }
            if self.menu.selected == i {
                ui.rect(0.0, y, width, line, 8.0, 0xff25252d);
            }
            let tip = match &e.action {
                Action::Document(path) => path.as_str(),
                _ if e.label.chars().count() > 28 => e.label.as_str(),
                _ => "",
            };
            ui.raw_button(&format!("a:m:{i}"), 0.0, y, width, line, 8.0, tip);
            if let Some(app) = e.app.as_ref().filter(|_| matches!(e.action, Action::Group)) {
                self.photo(ui, app, 8.0, y + (line - 21.) * 0.5, 21.0);
            } else {
                ui.icon(
                    0.0,
                    y,
                    37.0,
                    line,
                    e.icon,
                    15.0,
                    if e.icon == "\u{e73e}" {
                        ui.accent
                    } else {
                        GREY
                    },
                );
            }
            ui.raw_text(41.0, y, width - 50.0, line, &e.label, 13.0, WHITE, 400);
        }
        if scroll {
            let track = height - 45.0;
            let h = track * capacity as f32 / self.menu.items.len() as f32;
            let y = 44.0 + track * self.menu.offset as f32 / self.menu.items.len() as f32;
            ui.rect(width - 3.0, y, 3.0, h, 1.5, 0xff656570);
        }
    }

    fn activate(&self, w: &Window, restore: bool) -> Vec<Cmd> {
        if !self.interactive {
            return Vec::new();
        }
        let result = os::focus(w, false, restore);
        let _ = self.workers.scan.send(());
        let mut commands = vec![Cmd::Close];
        if let Err(message) = result {
            commands.push(Cmd::Toast(message.into()));
        }
        commands
    }
    // Notification text is untrusted. Only the identity Windows supplied
    // may match a running window or an entry in the local AppsFolder.
    pub(crate) fn notification_source(&self, model: &str) -> bool {
        if !self.interactive || crate::workspaces::Target::application(model).is_none() {
            return false;
        }
        let matches = |id: &str| !id.is_empty() && id.eq_ignore_ascii_case(model);
        let mut windows = self
            .windows
            .iter()
            .filter(|w| matches(&w.model) && os::valid(w));
        if let Some(window) = windows.next()
            && windows.next().is_none()
        {
            return os::focus(window, false, false).is_ok();
        }
        let mut catalog = self
            .catalog
            .iter()
            .filter(|a| matches(&a.model) && a.can_launch());
        let Some(app) = catalog.next() else {
            return false;
        };
        if catalog.any(|other| !other.launch.eq_ignore_ascii_case(&app.launch)) {
            return false;
        }
        crate::workspaces::Target::application(&app.model)
            .is_some_and(|target| crate::system::launch(&target.launch(), ""))
    }
    fn close_window(&self, w: &Window) -> Vec<Cmd> {
        if !self.interactive {
            return Vec::new();
        }
        let result = os::close(w);
        let _ = self.workers.scan.send(());
        let mut commands = vec![if self.panel == "appmenu" {
            Cmd::Close
        } else {
            Cmd::Refresh
        }];
        if let Err(message) = result {
            commands.push(Cmd::Toast(message.into()));
        }
        commands
    }
    fn launch(&self, target: &str) -> Vec<Cmd> {
        if !self.interactive {
            return Vec::new();
        }
        if target.is_empty() {
            return vec![Cmd::Toast("Нет ярлыка для запуска".into())];
        }
        let _ = self.workers.scan.send(());
        vec![Cmd::Close, Cmd::Launch(target.into(), String::new())]
    }
    fn group_click(&mut self, a: &App) -> Vec<Cmd> {
        if !self.interactive {
            return Vec::new();
        }
        let before = self
            .press_front
            .take()
            .filter(|(_, t)| t.elapsed() < Duration::from_secs(3))
            .map(|(h, _)| h)
            .unwrap_or_else(os::foreground);
        let minimized = self.minimized.take();
        let windows = self
            .groups
            .iter()
            .find(|g| g.app.key == a.key)
            .map(|g| g.windows.as_slice())
            .unwrap_or_default();
        if windows.is_empty() || (a.can_launch() && os::shift()) {
            if windows.is_empty() && a.can_launch() && !os::shift() {
                return self.launch_once(a, true);
            }
            self.window_fx.cancel();
            return self.launch(&a.launch);
        }
        // После сворачивания Проводник или браузер может активировать соседнее окно.
        // Следующий клик обязан вернуть именно то окно, которое только что свернули.
        let root = os::root(before);
        let same = |h, pid| windows.iter().find(|w| w.handle == h && w.pid == pid);
        let (w, minimize, restore) = if let Some((h, pid, minimize)) =
            self.window_fx.reverse_target()
            && let Some(w) = same(h, pid)
        {
            (w, minimize, !minimize)
        } else if let Some((key, h, pid, when)) = minimized
            && key == a.key
            && let Some(w) = same(h, pid)
            && (os::iconic(w) || when.elapsed() < Duration::from_millis(180))
        {
            (w, false, true)
        } else if let Some(w) = windows
            .iter()
            .find(|w| w.handle == before)
            .or_else(|| windows.iter().find(|w| w.handle == root))
            && !os::iconic(w)
        {
            (w, true, false)
        } else {
            (&windows[0], false, false)
        };
        self.window_fx.begin(w.handle, w.pid, minimize);
        let result = os::focus(w, minimize, restore);
        let _ = self.workers.scan.send(());
        if let Err(message) = result {
            self.window_fx.cancel();
            let mut commands = Vec::new();
            if !minimize {
                commands.push(Cmd::Close);
            }
            commands.push(Cmd::Toast(message.into()));
            return commands;
        }
        if minimize {
            self.minimized = Some((a.key.clone(), w.handle, w.pid, Instant::now()));
        }
        vec![Cmd::Close]
    }
    fn pin_action(&mut self, a: &App, shift: i32) -> Vec<Cmd> {
        if !self.interactive {
            return Vec::new();
        }
        let ok = if shift != 0 {
            self.nudge_icon(a, shift)
        } else {
            if !a.can_launch() || self.catalog.is_empty() {
                return vec![];
            }
            if self.pinned(a) {
                self.unpin(a)
            } else {
                let message = self.pin_here(a.clone());
                let mut commands = vec![Cmd::Refresh];
                if self.panel == "appmenu" {
                    commands.push(Cmd::Close);
                }
                commands.push(Cmd::Toast(message));
                return commands;
            }
        };
        let mut commands = vec![Cmd::Refresh];
        if self.panel == "appmenu" {
            commands.push(Cmd::Close);
        }
        if !ok {
            commands.push(Cmd::Toast("Порядок значков не удалось сохранить".into()));
        }
        commands
    }

    fn entry_event(&mut self, entry: Entry, kind: &Kind) -> Vec<Cmd> {
        if let Action::DockFolder(folders::Command::Show(id)) = entry.action
            && *kind == Kind::Right
        {
            return self.folder_command(folders::Command::Edit(id), None);
        }
        if let Action::Found(hit) = &entry.action
            && *kind == Kind::Right
        {
            return self.file_result(hit, true);
        }
        if *kind == Kind::Right
            && let Action::Activate(w) = &entry.action
        {
            return self.window_menu(w.handle, w.pid);
        }
        if let Some(a) = &entry.app
            && matches!(
                entry.action,
                Action::Group | Action::Launch | Action::Program(FileCommand::NewWindow)
            )
        {
            if matches!(kind, Kind::Right) {
                return self.menu_for(a, false);
            }
            if matches!(kind, Kind::Middle) && a.can_launch() {
                return self.launch(&a.launch);
            }
        }
        if !matches!(kind, Kind::Click) {
            return vec![];
        }
        match entry.action {
            Action::Open(id) => vec![Cmd::Open(id)],
            Action::DockFolder(action) => self.folder_command(action, entry.app),
            Action::Launch => entry
                .app
                .map(|a| self.launch_once(&a, false))
                .unwrap_or_default(),
            Action::Group => entry.app.map(|a| self.group_click(&a)).unwrap_or_default(),
            Action::Activate(w) => self.activate(&w, false),
            Action::Manage => entry
                .app
                .map(|a| self.menu_for(&a, true))
                .unwrap_or_default(),
            Action::Window(window, task) => self.window_command(window, task),
            Action::Batch(windows, task) => self.batch_command(windows, task),
            Action::Context(choice) => vec![Cmd::Context(choice)],
            Action::Recent => entry.app.map(|a| self.recent_for(&a)).unwrap_or_default(),
            Action::RecentBack => self.recent_back(),
            Action::Document(path) => self.open_document(&path),
            Action::Found(hit) => self.file_result(&hit, false),
            Action::Program(command) => entry
                .app
                .map(|a| self.program_command(&a, command))
                .unwrap_or_default(),
            Action::Folder(path) => self.launch(path),
            Action::Copy(_) if !self.interactive => Vec::new(),
            Action::Copy(text) => vec![Cmd::Copy(text), Cmd::Toast("Результат скопирован".into())],
            Action::SetPin(value) => {
                let Some(a) = entry.app else { return vec![] };
                if self.pinned(&a) == value {
                    return vec![Cmd::Close];
                }
                self.pin_action(&a, 0)
            }
            Action::ShowInDock => {
                let Some(a) = entry.app else { return vec![] };
                let n = self.visible_groups();
                let Some(i) = self.groups.iter().position(|g| g.app.key == a.key) else {
                    return vec![Cmd::Close];
                };
                if i < n || n == 0 {
                    return vec![Cmd::Close];
                }
                // Calculate at click time. While the menu was open, another
                // application may have appeared, closed or changed position.
                self.pin_action(&a, n as i32 - 1 - i as i32)
            }
            Action::ShiftIcon(offset) => entry
                .app
                .map(|a| self.pin_action(&a, offset))
                .unwrap_or_default(),
        }
    }

    fn menu_scroll(&mut self, delta: i32) -> Vec<Cmd> {
        let capacity = self.menu.capacity();
        let max = self.menu.items.len().saturating_sub(capacity);
        self.menu.offset = (self.menu.offset as i32 + delta).clamp(0, max as i32) as usize;
        self.menu.selected = self
            .menu
            .selected
            .clamp(self.menu.offset, self.menu.offset + capacity - 1)
            .min(self.menu.items.len().saturating_sub(1));
        vec![Cmd::Refresh]
    }

    fn jump(&mut self, delta: i32) -> Vec<Cmd> {
        if self.panel == "appmenu" {
            self.menu.selected = (self.menu.selected as i32 + delta)
                .clamp(0, self.menu.items.len().saturating_sub(1) as i32)
                as usize;
            if self.menu.selected < self.menu.offset {
                self.menu.offset = self.menu.selected;
            }
            let capacity = self.menu.capacity();
            if self.menu.selected >= self.menu.offset + capacity {
                self.menu.offset = self.menu.selected + 1 - capacity;
            }
            self.request_page();
        } else {
            self.selected = (self.selected as i32 + delta)
                .clamp(0, self.total().saturating_sub(1) as i32)
                as usize;
            self.page = self.selected / self.page_size();
            self.request_page();
        }
        vec![Cmd::Refresh]
    }

    fn turn(&mut self, delta: i32) -> Vec<Cmd> {
        if self.panel == "appmenu" {
            let result = self.menu_scroll(delta);
            self.request_page();
            return result;
        }
        if self.pages() <= 1 {
            return vec![];
        }
        let page = (self.page as i32 + delta).clamp(0, self.pages() as i32 - 1) as usize;
        let size = self.page_size();
        self.selected = page * size;
        self.page = page;
        self.grid_keys = false;
        self.request_page();
        vec![Cmd::Refresh]
    }
    fn change(&mut self, q: &str) -> Vec<Cmd> {
        self.query = q.chars().take(192).collect();
        if self.interactive && self.searching() {
            self.files.set(&self.query, true);
        }
        if self.query.trim().is_empty() {
            self.stop_search();
        }
        self.page = 0;
        self.selected = 0;
        self.grid_keys = false;
        self.tasks.clear();
        self.results.clear();
        self.refresh_results();
        vec![Cmd::Refresh]
    }
    fn clear(&mut self) -> Vec<Cmd> {
        let mut commands = self.change("");
        commands.push(Cmd::Focus(QUERY.into()));
        commands.push(Cmd::Caret(0));
        commands
    }
    fn key(&mut self, key: u32, ctrl: bool, shift: bool) -> Vec<Cmd> {
        if key == 0x1b {
            if self.panel != "appmenu" && !self.query.is_empty() {
                return self.clear();
            }
            return vec![Cmd::Close];
        }
        if key == 0x74 {
            self.rescan_files();
            let _ = self.workers.refresh.send(CatalogRequest::Refresh);
            return vec![Cmd::Refresh];
        }
        if key == 0x46 && ctrl && self.panel != "appmenu" {
            return vec![Cmd::Focus(QUERY.into())];
        }
        if self.panel == "appmenu" {
            return match key {
                0x26 => self.jump(-1),
                0x28 => self.jump(1),
                0x21 => self.jump(-(self.menu.capacity() as i32)),
                0x22 => self.jump(self.menu.capacity() as i32),
                0x24 => self.jump(-(self.menu.items.len() as i32)),
                0x23 => self.jump(self.menu.items.len() as i32),
                0x0d => self
                    .menu
                    .items
                    .get(self.menu.selected)
                    .cloned()
                    .map(|e| self.entry_event(e, &Kind::Click))
                    .unwrap_or_default(),
                _ => vec![],
            };
        }
        let menu = key == 0x5d || (key == 0x79 && shift);
        if ctrl
            && key == 0x0d
            && self.searching()
            && let Some(Entry {
                action: Action::Found(hit),
                ..
            }) = self.results.get(self.selected)
        {
            return self.file_result(hit, true);
        }
        let kind = if menu { Kind::Right } else { Kind::Click };
        if key == 0x0d || menu {
            return if self.panel == "windows" {
                if let Some(w) = self.tasks.get(self.selected).cloned() {
                    if menu {
                        self.window_menu(w.handle, w.pid)
                    } else {
                        self.activate(&w, false)
                    }
                } else {
                    vec![]
                }
            } else if self.searching() {
                self.results
                    .get(self.selected)
                    .cloned()
                    .map(|e| self.entry_event(e, &kind))
                    .unwrap_or_default()
            } else if let Some(app) = self.library.get(self.selected).cloned() {
                if menu {
                    self.menu_for(&app, false)
                } else {
                    self.launch_once(&app, false)
                }
            } else {
                vec![]
            };
        }
        if key == 0x21 || key == 0x22 {
            return self.turn(if key == 0x21 { -1 } else { 1 });
        }
        let grid = self.panel == "launcher" && !self.searching();
        let columns = if grid {
            7
        } else if self.panel == "windows" && self.query.is_empty() {
            3
        } else {
            // With a query, left/right move the text caret. Up/down must
            // therefore reach every match, including the middle column.
            1
        };
        if grid && !self.grid_keys && matches!(key, 0x26 | 0x28) {
            self.grid_keys = true;
            return vec![Cmd::Refresh];
        }
        if grid && matches!(key, 0x25 | 0x27) {
            self.grid_keys = true;
        }
        match key {
            0x26 => self.jump(-columns),
            0x28 => self.jump(columns),
            0x25 if self.query.is_empty() && columns > 1 => self.jump(-1),
            0x27 if self.query.is_empty() && columns > 1 => self.jump(1),
            _ => vec![],
        }
    }

    pub fn event(&mut self, e: &Event) -> Vec<Cmd> {
        if let Some(commands) = self.folder_event(e) {
            return commands;
        }
        let id = e.id.as_str();
        if let Kind::Key(key, ctrl, shift) = &e.kind {
            return self.key(*key, *ctrl, *shift);
        }
        if !id.starts_with("a:") {
            return vec![];
        }
        if id == QUERY
            && let Kind::Change(text) = &e.kind
        {
            return self.change(text);
        }
        if let Some((token, only)) = buttons::token(id) {
            if let Some(g) = self.groups.iter().find(|g| app_token(&g.app) == token) {
                let a = g.app.clone();
                if only.is_some() {
                    let Some(w) = self.one_window(id) else {
                        return vec![];
                    };
                    if self.interactive {
                        match e.kind {
                            Kind::Click if !os::shift() && !crate::keys::held(17) => {
                                return self.window_click(w);
                            }
                            Kind::Right if os::shift() => return self.window_menu(w.handle, w.pid),
                            Kind::Wheel(steps) if os::valid(&w) => {
                                return vec![Cmd::AppVolume(w.pid, steps.clamp(-10, 10) * 4)];
                            }
                            _ => {}
                        }
                    }
                }
                return match &e.kind {
                    Kind::Click => self.click_or_cycle(&a),
                    Kind::Right => self.menu_for(&a, self.interactive && os::shift()),
                    Kind::Middle if a.can_launch() => self.launch(&a.launch),
                    Kind::Wheel(steps) if self.interactive => {
                        let task = g
                            .windows
                            .iter()
                            .find(|w| w.handle == self.front)
                            .or_else(|| g.windows.first());
                        task.filter(|w| os::valid(w))
                            .map(|w| vec![Cmd::AppVolume(w.pid, (*steps).clamp(-10, 10) * 4)])
                            .unwrap_or_default()
                    }
                    _ => vec![],
                };
            }
            return vec![];
        }
        if id == "a:more" && matches!(e.kind, Kind::Click | Kind::Right) {
            return self.overflow();
        }
        if let Kind::Wheel(steps) = e.kind {
            return self.turn(-steps.clamp(-10, 10));
        }
        if !matches!(e.kind, Kind::Click | Kind::Right | Kind::Middle) {
            return vec![];
        }
        if let Some(token) = suffix(id, "a:g:")
            && let Some(app) = self
                .library
                .iter()
                .find(|a| app_token(a) == token as u64)
                .cloned()
        {
            return if matches!(e.kind, Kind::Right) {
                self.menu_for(&app, false)
            } else if matches!(e.kind, Kind::Middle) {
                self.launch(&app.launch)
            } else {
                self.launch_once(&app, false)
            };
        }
        if let Some(token) = suffix(id, "a:r:") {
            if let Some(i) = self
                .results
                .iter()
                .position(|e| e.result_token() == token as u64)
            {
                self.selected = i;
                return self.entry_event(self.results[i].clone(), &e.kind);
            }
            return vec![];
        }
        if let Some(i) = suffix(id, "a:m:")
            && let Some(entry) = self.menu.items.get(i).cloned()
        {
            return self.entry_event(entry, &e.kind);
        }
        if let Some(h) = suffix(id, "a:w:").or_else(|| suffix(id, "a:x:"))
            && let Some(w) = self.tasks.iter().find(|w| w.handle as usize == h).cloned()
        {
            let a = self.identify(&w);
            if matches!(e.kind, Kind::Right) {
                return self.window_menu(w.handle, w.pid);
            }
            if matches!(e.kind, Kind::Middle) {
                return self.launch(&a.launch);
            }
            if id.starts_with("a:x:") {
                return self.close_window(&w);
            }
            return self.activate(&w, false);
        }
        if !matches!(e.kind, Kind::Click) {
            return vec![];
        }
        if let Some(token) = suffix(id, "a:loc:").or_else(|| suffix(id, "a:file:")) {
            if let Some(entry) = self
                .results
                .iter()
                .find(|row| row.result_token() == token as u64)
                && let Action::Found(hit) = &entry.action
            {
                return self.file_result(hit, id.starts_with("a:loc:"));
            }
            return vec![];
        }
        match id {
            "a:esc" => vec![Cmd::Close],
            "a:clear" => self.clear(),
            "a:files" | "a:all" if self.searching() => {
                self.files_only = id == "a:files";
                self.selected = 0;
                self.results.clear();
                self.refresh_results();
                vec![Cmd::Refresh]
            }
            "a:refresh" => {
                self.rescan_files();
                let _ = self.workers.refresh.send(CatalogRequest::Refresh);
                vec![Cmd::Refresh]
            }
            "a:prev" | "a:mup" => self.turn(-1),
            "a:next" | "a:mdown" => self.turn(1),
            "a:pin" => self
                .results
                .get(self.selected)
                .and_then(|e| e.app.clone())
                .map(|a| self.pin_action(&a, 0))
                .unwrap_or_default(),
            "a:go" => self
                .results
                .get(self.selected)
                .cloned()
                .map(|entry| self.entry_event(entry, &Kind::Click))
                .unwrap_or_default(),
            "a:downloads" => self.launch("shell:Downloads"),
            "a:open:launcher" => vec![Cmd::Open("launcher")],
            "a:open:windows" => vec![Cmd::Open("windows")],
            "a:open:calendar" => vec![Cmd::Open("calendar")],
            "a:open:clock" => vec![Cmd::Open("clock")],
            "a:open:notes" => vec![Cmd::Open("notes")],
            "a:open:calc" => vec![Cmd::Open("calc")],
            "a:open:look" => vec![Cmd::Open("look")],
            "a:open:controls" => vec![Cmd::Open("controls")],
            _ => vec![],
        }
    }
}

fn suffix(s: &str, prefix: &str) -> Option<usize> {
    s.strip_prefix(prefix)?.parse().ok()
}
fn normalize(text: &str) -> String {
    text.trim().to_lowercase().replace('ё', "е")
}
fn alternative(text: &str) -> String {
    let en = "qwertyuiop[]asdfghjkl;'zxcvbnm,.";
    let ru = "йцукенгшщзхъфывапролджэячсмитьбю";
    let (a, b) = if text.chars().any(|c| matches!(c, 'а'..='я')) {
        (ru, en)
    } else {
        (en, ru)
    };
    text.chars()
        .map(|c| {
            a.chars()
                .position(|v| v == c)
                .and_then(|i| b.chars().nth(i))
                .unwrap_or(c)
        })
        .collect()
}
fn rank(text: &str, q: &str, alternate: &str) -> i32 {
    if q.is_empty() {
        return 1;
    }
    let v = normalize(text);
    if v == q {
        return 0;
    }
    if v.starts_with(q) {
        return 1;
    }
    if v.contains(&format!(" {q}")) {
        return 2;
    }
    if v.contains(q) {
        return 3;
    }
    if v.contains(alternate) {
        return 4;
    }
    if (2..=6).contains(&q.chars().count()) {
        let initials: String = v
            .split([' ', '-', '.', '_'])
            .filter_map(|word| word.chars().next())
            .collect();
        if initials.starts_with(q) {
            return 5;
        }
    }
    100
}

fn symbol(ui: &mut Ui, id: &str, (x, y): (f32, f32), side: f32, glyph: &str, size: f32, tip: &str) {
    ui.button(id, x, y, side, side, 10.0, tip);
    ui.icon(x, y, side, side, glyph, size, WHITE);
}
fn tab(ui: &mut Ui, key: &str, x: f32, y: f32, w: f32, glyph: &str, name: &str) {
    let name = crate::i18n::tr(name);
    let label = (name
        .chars()
        .map(|c| if is_wide_label(c) { 12.5 } else { 6.8 })
        .sum::<f32>()
        + 3.0)
        .min(w - 23.0);
    let offset = (w - label - 22.0) * 0.5;
    ui.button(&format!("a:open:{key}"), x, y, w, 35.0, 10.0, "");
    ui.icon(x + offset, y, 15.0, 35.0, glyph, 15.0, 0xffe4e4ef);
    ui.raw_text(
        x + offset + 22.0,
        y,
        w - offset - 23.0,
        35.0,
        name,
        12.5,
        WHITE,
        400,
    );
}
fn preview_action(ui: &mut Ui, id: &str, y: f32, glyph: &str, name: &str, enter: bool) {
    ui.rect(
        459.0,
        y,
        223.0,
        36.0,
        11.0,
        if enter { 0xff313139 } else { 0xff23232b },
    );
    ui.button(id, 459.0, y, 223.0, 36.0, 11.0, "");
    ui.icon(459.0, y, 34.0, 36.0, glyph, 14.0, WHITE);
    ui.text(493.0, y, 164.0, 36.0, name, 12.5, WHITE, 400);
    if enter {
        ui.icon(653.0, y, 28.0, 36.0, "\u{e751}", 12.0, DIM);
    }
}
fn is_wide_label(c: char) -> bool {
    matches!(c, '\u{2e80}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{ff01}'..='\u{ff60}' | '\u{20000}'..='\u{323af}')
}
fn split_label(text: &str) -> (&str, &str) {
    let mut width = 0.0;
    let mut separator = 0;
    for (i, c) in text.char_indices() {
        if matches!(c, ' ' | '-' | '_') {
            separator = i + c.len_utf8();
        } else if is_wide_label(c) {
            separator = i;
        }
        width += match c {
            _ if is_wide_label(c) => 11.8,
            'i' | 'j' | 'l' | 'I' | ' ' | '.' | ',' | '!' | ':' | ';' | '\'' => 3.2,
            'Ж' | 'Ш' | 'Щ' | 'М' | 'Ю' | 'W' | 'M' | 'm' | 'ш' | 'щ' | 'ю' => 10.0,
            _ if c.is_uppercase() => 7.7,
            _ => 6.25,
        };
        if width > 91.0 {
            let at = if separator > 0 {
                separator
            } else {
                text[i..].find(' ').map_or(text.len(), |n| n + i)
            };
            return (text[..at].trim_end(), text[at..].trim_start());
        }
    }
    (text, "")
}

#[cfg(test)]
mod hover_tests {
    use super::*;
    #[test]
    fn tools_use_stable_actions_in_all_search_languages() {
        let apps = Apps::offline();
        for query in ["Калькулятор", "calculator", "计算器"] {
            let rows = apps.find(query);
            assert!(
                rows.iter()
                    .any(|e| matches!(e.action, Action::Open("calc"))),
                "{query}"
            );
        }
        for query in ["Документы", "documents", "文档"] {
            let rows = apps.find(query);
            assert!(
                rows.iter()
                    .any(|e| matches!(e.action, Action::Folder("shell:Personal"))),
                "{query}"
            );
        }
    }
    #[test]
    fn long_chinese_app_names_wrap_between_characters() {
        let original = "这是一个较长的应用程序名称";
        let (first, last) = split_label(original);
        assert!(!first.is_empty() && !last.is_empty());
        assert_eq!(format!("{first}{last}"), original);
    }
    #[test]
    fn fast_reverse_and_three_neighbours_keep_the_same_presented_sizes() {
        for calm in [false, true] {
            let mut a = Animation::default();
            let mut ui = Ui::new(220., 44., 0xff7799ee);
            ui.calm = calm;
            let ids = ["a:t:a", "a:t:b", "a:t:c", "a:t:d"];
            for step in 0..120 {
                ui.time = step as f64 * 0.008;
                let before = ids.map(|name| a.progress(&ui, name));
                ui.hover = ids[[0, 1, 0, 2, 1, 3][step % 6]].into();
                a.update(&ui, "a:t:");
                assert_eq!(ids.map(|name| a.progress(&ui, name)), before);
                assert!(before.into_iter().all(|n| (0.0..=1.0).contains(&n)));
                assert!(a.zooms.len() <= ids.len());
            }
            ui.time += 0.150;
            a.update(&ui, "a:t:");
            assert_eq!(a.zooms.len(), 1);
            assert_eq!(a.progress(&ui, &ui.hover), 1.);
            ui.hover.clear();
            a.update(&ui, "a:t:");
            ui.time += 0.150;
            a.update(&ui, "a:t:");
            assert!(a.zooms.is_empty());
            ui.motion = false;
            ui.hover = ids[0].into();
            a.update(&ui, "a:t:");
            assert_eq!(a.progress(&ui, ids[0]), 0.);
            assert!(!a.running());
        }
    }
}

#[cfg(test)]
#[path = "apps_tests.rs"]
mod apps_tests;

#[cfg(test)]
#[path = "icon_checks.rs"]
mod icon_checks;

#[cfg(test)]
mod peek_tests {
    use super::*;

    fn frames(name: &str, ids: &[(isize, u32)]) -> Group {
        Group {
            app: App::new(name.into(), name.into(), String::new(), String::new()),
            windows: ids
                .iter()
                .map(|&(handle, pid)| Window {
                    handle,
                    pid,
                    title: "Одинаковый заголовок".into(),
                    exe: String::new(),
                    model: String::new(),
                })
                .collect(),
        }
    }

    fn key(group: &Group) -> String {
        format!("a:t:{}", app_token(&group.app))
    }

    #[test]
    fn exact_window_stays_selected_after_group_reordering() {
        let mut groups = [
            frames("A", &[(101, 10), (102, 10)]),
            frames("B", &[(201, 20)]),
        ];
        let id = key(&groups[0]);
        groups[0].windows.reverse();
        groups.reverse();
        let same = peek_group(&groups, &id).unwrap();
        assert_eq!(same.peek_target(101, 10).unwrap().handle, 101);
        assert!(same.peek_target(201, 20).is_none());
        assert!(same.peek_target(101, 11).is_none());
        groups[1].windows.pop();
        assert!(
            peek_group(&groups, &id)
                .unwrap()
                .peek_target(101, 10)
                .is_none()
        );
    }

    #[test]
    fn hidden_pinned_and_invalid_icons_never_target_windows() {
        let mut groups: Vec<_> = (0..=MAX_VISIBLE)
            .map(|idx| frames(&format!("app-{idx}"), &[(100 + idx as isize, 10)]))
            .collect();
        let hidden = key(&groups[MAX_VISIBLE - 1]);
        assert!(peek_group(&groups, &hidden).is_none());
        groups.pop();
        assert!(peek_group(&groups, &hidden).is_some());
        groups[0].windows.clear();
        assert!(peek_group(&groups, &key(&groups[0])).is_none());
        for malformed in ["a:more", "a:t:", "a:t:-1", "a:t:1x", "a:g:01"] {
            assert!(peek_group(&groups, malformed).is_none());
        }
        let duplicate = groups[1].clone();
        groups[2] = duplicate;
        assert!(peek_group(&groups, &key(&groups[1])).is_none());
    }
}
