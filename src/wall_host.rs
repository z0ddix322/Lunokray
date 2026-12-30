//! Windows 11's raised desktop. Only an opaque, click-through child of the
//! real shell can be displayed. Never fall back to a desktop-sized popup.
//! Child windows use physical coordinates relative to Progman, even on a
//! secondary monitor with a different scale or a negative desktop origin.
use crate::shell::{Screen, class, pid};
use std::{
    cell::Cell,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::*, Graphics::Gdi::ScreenToClient, System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    core::{PCWSTR, w},
};

const CLASS: PCWSTR = w!("Orbita.Wallpaper.Surface.1");
const DEF_VIEW: PCWSTR = w!("SHELLDLL_DefView");
const WORKER: PCWSTR = w!("WorkerW");

#[derive(Clone, Copy, PartialEq)]
struct Desktop {
    root: HWND,
    icons: HWND,
    process: u32,
    #[cfg(feature = "review")]
    fixture_back: Option<HWND>,
}
impl Desktop {
    fn locate() -> Option<Self> {
        unsafe {
            let root = GetShellWindow();
            if root.is_invalid()
                || class(root) != "Progman"
                || GetAncestor(root, GA_ROOT) != root
                || !IsWindowVisible(root).as_bool()
                || GetWindowLongW(root, GWL_EXSTYLE) as u32 & WS_EX_NOREDIRECTIONBITMAP.0 == 0
            {
                return None;
            }
            let process = pid(root);
            let icons = FindWindowExW(Some(root), None, DEF_VIEW, PCWSTR::null()).ok()?;
            if process == 0
                || process == std::process::id()
                || pid(icons) != process
                || GetAncestor(icons, GA_PARENT) != root
                || GetWindowLongW(icons, GWL_EXSTYLE) as u32 & WS_EX_LAYERED.0 == 0
                || !IsWindowVisible(icons).as_bool()
            {
                return None;
            }
            Some(Self {
                root,
                icons,
                process,
                #[cfg(feature = "review")]
                fixture_back: None,
            })
        }
    }

    fn current_root(&self) -> bool {
        #[cfg(feature = "review")]
        if self.fixture_back.is_some() {
            return pid(self.root) == std::process::id();
        }
        unsafe { GetShellWindow() == self.root }
    }
    fn current(&self) -> bool {
        #[cfg(feature = "review")]
        if let Some(back) = self.fixture_back {
            return self.current_root()
                && pid(self.icons) == self.process
                && pid(back) == self.process;
        }
        Self::locate() == Some(*self)
    }
    fn worker(&self) -> Option<HWND> {
        #[cfg(feature = "review")]
        if self.fixture_back.is_some() {
            return self.fixture_back;
        }
        unsafe {
            let h = FindWindowExW(Some(self.root), None, WORKER, PCWSTR::null()).ok()?;
            (pid(h) == self.process && GetAncestor(h, GA_PARENT) == self.root).then_some(h)
        }
    }
}

// Bounded walk of one parent's child windows, in front-to-back order.
// Several monitors may each have their own surface between the same two layers.
fn below(front: HWND, back: HWND) -> bool {
    let mut previous = front;
    for _ in 0..128 {
        let Ok(next) = (unsafe { GetWindow(previous, GW_HWNDNEXT) }) else {
            return false;
        };
        if next == back {
            return true;
        }
        if next == previous || next == front {
            return false;
        }
        previous = next;
    }
    false
}

/// Call only when live wallpaper is explicitly enabled, from its own process.
/// On build 26xxx, DefView needs a system wallpaper plane to become transparent.
/// Explorer owns that plane. Do not hide, restyle, move or destroy it.
pub fn prepare() -> bool {
    let Some(shell) = Desktop::locate() else {
        return false;
    };
    if let Some(worker) = shell.worker() {
        return below(shell.icons, worker);
    }
    // Throttle unsupported shells and guard against re-entrant startup.
    static LAST: Mutex<Option<(isize, u32, Instant)>> = Mutex::new(None);
    {
        let Ok(mut last) = LAST.lock() else {
            return false;
        };
        let key = shell.root.0 as isize;
        if last.is_some_and(|(root, process, t)| {
            root == key && process == shell.process && t.elapsed() < Duration::from_secs(10)
        }) {
            return false;
        }
        *last = Some((key, shell.process, Instant::now()));
    }
    // Explorer's private request to separate desktop layers. Some versions
    // use the zero-parameter variant. Never broadcast or target a guessed HWND.
    for (w, l) in [(0xd, 1), (0, 0)] {
        if Desktop::locate() != Some(shell) {
            return false;
        }
        if let Some(worker) = shell.worker() {
            return below(shell.icons, worker);
        }
        let sent = unsafe {
            SendMessageTimeoutW(
                shell.root,
                0x052c,
                WPARAM(w),
                LPARAM(l),
                SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT,
                650,
                None,
            )
        };
        if sent.0 == 0 {
            return false;
        }
        for _ in 0..6 {
            if let Some(worker) = shell.worker() {
                return Desktop::locate() == Some(shell) && below(shell.icons, worker);
            }
            std::thread::sleep(Duration::from_millis(12));
        }
    }
    false
}

unsafe extern "system" fn procedure(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => LRESULT(1),
        _ => unsafe { DefWindowProcW(h, msg, w, l) },
    }
}

fn register() -> Option<HINSTANCE> {
    static READY: OnceLock<bool> = OnceLock::new();
    let instance = HINSTANCE(unsafe { GetModuleHandleW(None) }.ok()?.0);
    let ok = READY.get_or_init(|| {
        let cls = WNDCLASSW {
            hInstance: instance,
            lpfnWndProc: Some(procedure),
            lpszClassName: CLASS,
            ..Default::default()
        };
        unsafe { RegisterClassW(&cls) != 0 }
    });
    ok.then_some(instance)
}

fn rect(screen: Screen) -> Option<RECT> {
    if screen.width <= 0 || screen.height <= 0 {
        return None;
    }
    Some(RECT {
        left: screen.left,
        top: screen.top,
        right: screen.left.checked_add(screen.width)?,
        bottom: screen.top.checked_add(screen.height)?,
    })
}

fn contains(frame: HWND, r: RECT) -> bool {
    let mut parent = RECT::default();
    unsafe { GetWindowRect(frame, &mut parent) }.is_ok()
        && r.left >= parent.left
        && r.top >= parent.top
        && r.right <= parent.right
        && r.bottom <= parent.bottom
}

pub struct Host {
    window: HWND,
    shell: Desktop,
    area: RECT,
    shown: Cell<bool>,
}

impl Host {
    pub fn new(screen: Screen) -> Option<Self> {
        Self::under(Desktop::locate()?, screen)
    }
    fn under(shell: Desktop, screen: Screen) -> Option<Self> {
        let area = rect(screen)?;
        if !contains(shell.root, area) || !contains(shell.icons, area) {
            return None;
        }
        let instance = register()?;
        let mut origin = POINT {
            x: area.left,
            y: area.top,
        };
        let window = unsafe {
            if !ScreenToClient(shell.root, &mut origin).as_bool() {
                return None;
            }
            // Creating directly as a child avoids any top-level frame, even
            // during creation. WS_VISIBLE is set only by show(), after drawing.
            CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_NOACTIVATE
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOPARENTNOTIFY,
                CLASS,
                PCWSTR::null(),
                WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
                origin.x,
                origin.y,
                screen.width,
                screen.height,
                Some(shell.root),
                None,
                Some(instance),
                None,
            )
            .ok()?
        };
        let host = Self {
            window,
            shell,
            area,
            shown: Cell::new(false),
        };
        if !host.alive() || !shell.current() {
            return None;
        }
        unsafe {
            SetLayeredWindowAttributes(window, COLORREF(0), 255, LWA_ALPHA).ok()?;
            SetWindowPos(
                window,
                Some(shell.icons),
                origin.x,
                origin.y,
                screen.width,
                screen.height,
                SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            )
            .ok()?;
        }
        host.valid().then_some(host)
    }
    pub fn hwnd(&self) -> HWND {
        self.window
    }

    /// Cheap per-frame check. valid() additionally checks the full layer order.
    pub fn alive(&self) -> bool {
        pid(self.window) == std::process::id()
            && unsafe {
                GetAncestor(self.window, GA_PARENT) == self.shell.root && self.shell.current_root()
            }
    }

    pub fn valid(&self) -> bool {
        if !self.alive() || !self.shell.current() || !below(self.shell.icons, self.window) {
            return false;
        }
        if let Some(worker) = self.shell.worker() {
            if !below(self.window, worker) {
                return false;
            }
        } else if self.shown.get() {
            return false;
        }
        let mut r = RECT::default();
        let mut client = RECT::default();
        let required = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE;
        unsafe {
            GetWindowRect(self.window, &mut r).is_ok()
                && r == self.area
                && GetClientRect(self.window, &mut client).is_ok()
                && client.right == r.right - r.left
                && client.bottom == r.bottom - r.top
                && GetWindowLongW(self.window, GWL_EXSTYLE) as u32 & required.0 == required.0
                && IsWindowVisible(self.window).as_bool() == self.shown.get()
        }
    }

    pub fn show(&self) -> bool {
        if !self.valid() || self.shell.worker().is_none() {
            return false;
        }
        if self.shown.get() {
            return true;
        }
        if unsafe {
            SetWindowPos(
                self.window,
                Some(self.shell.icons),
                0,
                0,
                0,
                0,
                SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOMOVE | SWP_NOSIZE,
            )
        }
        .is_err()
        {
            return false;
        }
        self.shown.set(true);
        if self.valid() {
            return true;
        }
        if self.owned() {
            unsafe {
                let _ = ShowWindow(self.window, SW_HIDE);
            }
        }
        self.shown.set(false);
        false
    }

    fn owned(&self) -> bool {
        pid(self.window) == std::process::id() && class(self.window) == "Orbita.Wallpaper.Surface.1"
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        if self.owned() {
            unsafe {
                let _ = DestroyWindow(self.window);
            }
        }
    }
}

/// Only called on --check-ui's noninteractive desktop. The three windows
/// are owned by this process. No discovery, messages or changes to Explorer.
#[cfg(feature = "review")]
pub(crate) struct Fixture(Desktop);
#[cfg(feature = "review")]
impl Fixture {
    pub fn private() -> Self {
        assert!(crate::shell::tray().is_none());
        let pid_self = std::process::id();
        unsafe {
            let root = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                PCWSTR::null(),
                WS_POPUP | WS_VISIBLE | WS_CLIPCHILDREN,
                0,
                0,
                1280,
                360,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let plane = || {
                CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_NOACTIVATE,
                    w!("STATIC"),
                    PCWSTR::null(),
                    WS_CHILD | WS_VISIBLE,
                    0,
                    0,
                    1280,
                    360,
                    Some(root),
                    None,
                    None,
                    None,
                )
                .unwrap()
            };
            let back = plane();
            let icons = plane();
            SetLayeredWindowAttributes(back, COLORREF(0), 255, LWA_ALPHA).unwrap();
            SetLayeredWindowAttributes(icons, COLORREF(0), 0, LWA_ALPHA).unwrap();
            SetWindowPos(
                icons,
                Some(HWND_TOP),
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
            )
            .unwrap();
            assert!(below(icons, back));
            Self(Desktop {
                root,
                icons,
                process: pid_self,
                fixture_back: Some(back),
            })
        }
    }
    pub fn make(&self, screen: Screen) -> Option<Host> {
        Host::under(self.0, screen)
    }
    pub fn count(&self) -> usize {
        let mut count = 0;
        let mut after = None;
        while let Ok(h) = unsafe { FindWindowExW(Some(self.0.root), after, CLASS, PCWSTR::null()) }
        {
            if unsafe { IsWindowVisible(h) }.as_bool() {
                count += 1;
            }
            after = Some(h);
        }
        count
    }
}
#[cfg(feature = "review")]
impl Drop for Fixture {
    fn drop(&mut self) {
        if pid(self.0.root) == std::process::id() {
            unsafe {
                let _ = DestroyWindow(self.0.root);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Read-only check of live Orbita wallpaper geometry and input transparency"]
    fn installed_layer_order() {
        let shell = Desktop::locate().expect("Windows desktop");
        let back = shell.worker().expect("Windows background plane");
        let screens = Screen::all();
        let mut found = vec![false; screens.len()];
        let mut child = None;
        let mut owner = None;
        let needed = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        unsafe {
            while let Ok(h) = FindWindowExW(Some(shell.root), child, CLASS, PCWSTR::null()) {
                assert_ne!(child, Some(h));
                child = Some(h);
                if !IsWindowVisible(h).as_bool() {
                    continue;
                }
                assert!(below(shell.icons, h) && below(h, back));
                assert_eq!(GetAncestor(h, GA_PARENT), shell.root);
                assert_eq!(GetWindowLongW(h, GWL_EXSTYLE) as u32 & needed.0, needed.0);
                assert_eq!(GetWindowLongW(h, GWL_STYLE) as u32 & WS_CHILD.0, WS_CHILD.0);
                assert_eq!(*owner.get_or_insert(pid(h)), pid(h));
                assert_ne!(GetForegroundWindow(), h);
                let mut area = RECT::default();
                GetWindowRect(h, &mut area).unwrap();
                let i = screens
                    .iter()
                    .position(|&s| rect(s) == Some(area))
                    .expect("full physical display");
                assert!(!found[i], "duplicate wallpaper on {i}");
                found[i] = true;
                let screen = screens[i];
                for (x, y) in [(1, 1), (3, 3), (5, 5), (7, 7), (3, 5), (5, 3)] {
                    let hit = WindowFromPoint(POINT {
                        x: screen.left + screen.width * x / 8,
                        y: screen.top + screen.height * y / 8,
                    });
                    assert_ne!(hit, h);
                    assert_ne!(pid(hit), pid(h));
                }
                println!(
                    "desktop_layer={i} size={}x{} dpi={} worker={} under_icons=true above_background=true click_through=true",
                    screen.width,
                    screen.height,
                    screen.dpi,
                    pid(h)
                );
            }
        }
        assert!(!found.is_empty() && found.iter().all(|v| *v));
    }
    #[test]
    fn child_uses_physical_pixels_and_checks_dimensions() {
        let screen = Screen {
            left: -3840,
            top: -600,
            width: 3840,
            height: 2160,
            dpi: 3.,
            reserved: 48.,
            reserved_top: 0.,
        };
        assert_eq!(
            rect(screen),
            Some(RECT {
                left: -3840,
                top: -600,
                right: 0,
                bottom: 1560
            })
        );
        assert_eq!(rect(Screen { width: 0, ..screen }), None);
        assert_eq!(
            rect(Screen {
                top: i32::MAX,
                ..screen
            }),
            None
        );
    }
}
