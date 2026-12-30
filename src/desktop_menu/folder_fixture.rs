//! One in-process Shell folder view on the non-interactive acceptance desktop.
use super::shell_view::test_folder_view;
use crate::shell;
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::*,
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            Ole::{OleInitialize, OleUninitialize},
            Threading::GetCurrentThreadId,
        },
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{BOOL, HSTRING, Interface, PCWSTR, w},
};

// The acceptance harness creates a separate desktop. Independently refuse to
// show a window on an input desktop, even if its Explorer tray is unavailable.
#[link(name = "user32")]
unsafe extern "system" {
    fn GetThreadDesktop(thread: u32) -> HANDLE;
    fn GetUserObjectInformationW(
        object: HANDLE,
        index: i32,
        value: *mut BOOL,
        bytes: u32,
        needed: *mut u32,
    ) -> BOOL;
}
pub(super) fn isolated() -> bool {
    const UOI_IO: i32 = 6;
    unsafe {
        let desktop = GetThreadDesktop(GetCurrentThreadId());
        let mut active = BOOL(1);
        !desktop.is_invalid()
            && GetUserObjectInformationW(
                desktop,
                UOI_IO,
                &mut active,
                size_of::<BOOL>() as u32,
                std::ptr::null_mut(),
            )
            .as_bool()
            && !active.as_bool()
            && shell::tray().is_none()
    }
}

struct Samples {
    root: PathBuf,
    files: Vec<PathBuf>,
    child: Option<PathBuf>,
}
impl Samples {
    fn create() -> std::io::Result<Self> {
        let root = std::env::current_dir()?.join("private-folder");
        // Never reuse an existing directory or follow a pre-existing junction.
        fs::create_dir(&root)?;
        let mut samples = Self {
            root,
            files: Vec::new(),
            child: None,
        };
        for name in ["first.txt", "second.txt"] {
            let path = samples.root.join(name);
            let mut file = File::create_new(&path)?;
            samples.files.push(path);
            writeln!(file, "Private folder fixture")?;
        }
        let child = samples.root.join("child");
        fs::create_dir(&child)?;
        samples.child = Some(child);
        Ok(samples)
    }
}
impl Drop for Samples {
    fn drop(&mut self) {
        for file in &self.files {
            let _ = fs::remove_file(file);
        }
        if let Some(child) = &self.child {
            let _ = fs::remove_dir(child);
        }
        let _ = fs::remove_dir(&self.root);
    }
}
struct Ole;
impl Drop for Ole {
    fn drop(&mut self) {
        unsafe { OleUninitialize() };
    }
}
struct Host(HWND);
impl Drop for Host {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.0) };
    }
}
struct Browser(IExplorerBrowser);
impl Drop for Browser {
    fn drop(&mut self) {
        let _ = unsafe { self.0.Destroy() };
    }
}

#[cfg(feature = "review")]
pub(super) fn check_folder() {
    let result = if isolated() {
        Samples::create()
            .map_err(|e| format!("fixture directory: {e}"))
            .and_then(|samples| exercise(&samples.root))
    } else {
        Err("private desktop required".into())
    };
    let report = match result {
        Ok(true) => "PASS private Explorer folder, 3 items".to_owned(),
        Ok(false) => "FAIL test_folder_view returned false".to_owned(),
        Err(reason) => format!("SKIP {reason}"),
    };
    if let Ok(mut log) = File::create_new("private-folder-test.txt") {
        let _ = writeln!(log, "{report}");
    }
}

fn exercise(root: &Path) -> Result<bool, String> {
    unsafe {
        OleInitialize(None).map_err(|e| format!("OleInitialize: {e}"))?;
        let _ole = Ole;
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(root), None)
            .map_err(|e| format!("test folder: {e}"))?;
        let host = Host(
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                w!("STATIC"),
                PCWSTR::null(),
                WS_POPUP | WS_CLIPCHILDREN,
                32,
                32,
                720,
                440,
                None,
                None,
                None,
                None,
            )
            .map_err(|e| format!("host: {e}"))?,
        );
        let mut bounds = RECT::default();
        GetClientRect(host.0, &mut bounds).map_err(|e| format!("host bounds: {e}"))?;
        let settings = FOLDERSETTINGS {
            ViewMode: FVM_DETAILS.0 as u32,
            fFlags: FWF_NOBROWSERVIEWSTATE.0 as u32,
        };
        let browser: IExplorerBrowser =
            CoCreateInstance(&ExplorerBrowser, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("ExplorerBrowser: {e}"))?;
        browser
            .Initialize(host.0, &bounds, Some(&settings))
            .map_err(|e| format!("Initialize: {e}"))?;
        // The initialized browser must be destroyed before its parent and OLE.
        let browser = Browser(browser);
        browser
            .0
            .SetOptions(EBO_NAVIGATEONCE | EBO_NOPERSISTVIEWSTATE | EBO_NOTRAVELLOG)
            .map_err(|e| format!("SetOptions: {e}"))?;
        browser
            .0
            .BrowseToObject(&item, SBSP_ABSOLUTE)
            .map_err(|e| format!("BrowseToObject: {e}"))?;
        if !isolated() {
            return Err("desktop changed".into());
        }
        let _ = ShowWindow(host.0, SW_SHOWNOACTIVATE);
        wait_for_view(host.0, &browser.0, &item)
    }
}

// EnumChildWindows is synchronous and restricted to the verified view.
unsafe extern "system" fn find_list(hwnd: HWND, data: LPARAM) -> BOOL {
    unsafe {
        if shell::pid(hwnd) == std::process::id()
            && IsWindowVisible(hwnd).as_bool()
            && shell::class(hwnd) == "DirectUIHWND"
        {
            *(data.0 as *mut HWND) = hwnd;
            return BOOL(0);
        }
        BOOL(1)
    }
}

fn ready(
    host: HWND,
    browser: &IExplorerBrowser,
    item: &IShellItem,
) -> Result<(IShellView, HWND), &'static str> {
    unsafe {
        let view: IShellView = browser.GetCurrentView().map_err(|_| "IShellView")?;
        let window = view.GetWindow().map_err(|_| "view HWND")?;
        if !IsChild(host, window).as_bool() || shell::pid(window) != std::process::id() {
            return Err("view outside test host");
        }
        let folder: IFolderView2 = view.cast().map_err(|_| "IFolderView2")?;
        let persist: IPersistFolder2 = folder.GetFolder().map_err(|_| "IPersistFolder2")?;
        let current: IShellItem = SHGetItemFromObject(&persist).map_err(|_| "folder identity")?;
        let hint = SICHINT_CANONICAL.0 as u32 | SICHINT_TEST_FILESYSPATH_IF_NOT_EQUAL.0 as u32;
        if current.Compare(item, hint).ok() != Some(0) {
            return Err("unexpected folder");
        }
        if folder.ItemCount(SVGIO_ALLVIEW).ok() != Some(3) {
            return Err("waiting for three items");
        }
        let mut list = HWND::default();
        let _ = EnumChildWindows(
            Some(window),
            Some(find_list),
            LPARAM(&raw mut list as isize),
        );
        if list.is_invalid() || !IsChild(window, list).as_bool() {
            return Err("DirectUIHWND unavailable");
        }
        Ok((view, list))
    }
}

fn wait_for_view(
    host: HWND,
    browser: &IExplorerBrowser,
    item: &IShellItem,
) -> Result<bool, String> {
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut previous = HWND::default();
    loop {
        unsafe {
            let mut msg = MSG::default();
            for _ in 0..64 {
                if !PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    break;
                }
                if msg.message == WM_QUIT {
                    PostQuitMessage(msg.wParam.0 as i32);
                    return Err("acceptance thread quitting".into());
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        // Give the view one additional dispatch cycle to finish its layout.
        let waiting = match ready(host, browser, item) {
            Ok((view, list)) if list == previous => return Ok(test_folder_view(&view, list)),
            Ok((_, list)) => {
                previous = list;
                "folder layout"
            }
            Err(reason) => {
                previous = HWND::default();
                reason
            }
        };
        if Instant::now() >= deadline {
            return Err(format!("timeout: {waiting}"));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
