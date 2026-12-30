//! Only the guard hides Explorer taskbars on displays served by Orbita.
//! Ownership is tracked per HWND. Explorer's styles and auto-hide preference
//! stay untouched, and a missing replacement releases only its own taskbar.
use std::{
    ffi::OsString,
    mem::size_of,
    os::windows::{ffi::OsStringExt, process::CommandExt},
    path::PathBuf,
    process::{Child, Command},
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{
            Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
            Gdi::*,
        },
        System::{SystemInformation::*, Threading::*},
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
    core::{BOOL, PCWSTR, PWSTR, w},
};

pub(crate) mod work_area;

pub const CLASS: PCWSTR = w!("Orbita.Rust.Desktop.2");
pub const SECONDARY: PCWSTR = w!("Orbita.Rust.Screen.2");
const MAIN_TRAY: PCWSTR = w!("Shell_TrayWnd");
const SECONDARY_TRAY: PCWSTR = w!("Shell_SecondaryTrayWnd");
const MARK: PCWSTR = w!("Orbita.Taskbar.Hidden.1");
const PULSE: PCWSTR = w!("Orbita.Responsive.v2");
const PAUSE: PCWSTR = w!("Orbita.NativeTaskbar.v2");
pub const REQUEST: u32 = WM_APP + 20;
pub const OPEN_WIN: u32 = WM_APP + 21;
pub const LAUNCH: usize = 1;
pub const LOOK: usize = 2;
pub const EXIT: usize = 3;
pub const STATUS: usize = 4;
pub const PLAYER: usize = 5;
pub const SOURCES: usize = 6;
pub const DISMISS: usize = 7;
pub const TRAY_MENU: usize = 8;
pub const OUTPUTS: usize = 9;
pub const GALLERY: usize = 10;
pub const SIZES: usize = 11;
pub const DOCK: usize = 15;
pub const FILE_SHELF: usize = 16;
pub const WAVE: usize = 17;
pub const ARRANGE: usize = 18;
pub const CLIPS: usize = 19;
pub const ALERTS: usize = 20;
pub const SEARCH: usize = 21;
pub const COLORS: usize = 12;
pub const POINTERS: usize = 13;
pub const RETRY_POINTERS: usize = 14;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Screen {
    pub width: i32,
    pub height: i32,
    pub left: i32,
    pub top: i32,
    pub dpi: f32,
    pub reserved: f32,
    pub reserved_top: f32,
}
impl Screen {
    fn from_monitor(mon: HMONITOR) -> Option<Self> {
        unsafe {
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(mon, &mut info).as_bool() {
                return None;
            }
            let r = info.rcMonitor;
            if r.right <= r.left || r.bottom <= r.top {
                return None;
            }
            let (mut dx, mut dy) = (96, 96);
            let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            let dpi = (dx as f32 / 96.).clamp(0.75, 5.0);
            Some(Self {
                width: r.right - r.left,
                height: r.bottom - r.top,
                left: r.left,
                top: r.top,
                dpi,
                reserved: ((r.bottom - info.rcWork.bottom) as f32 / dpi).clamp(0., 120.),
                reserved_top: ((info.rcWork.top - r.top) as f32 / dpi).clamp(0., 120.),
            })
        }
    }
    pub fn primary() -> Self {
        let mon = unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) };
        Self::from_monitor(mon).unwrap_or(Self {
            width: 1920,
            height: 1080,
            dpi: 1.,
            reserved: 48.,
            ..Default::default()
        })
    }
    /// Keep monitor zero stable even when a secondary display is left of it.
    /// Mirrored outputs sharing a desktop rectangle need only one host.
    pub fn all() -> Vec<Self> {
        unsafe extern "system" fn collect(
            mon: HMONITOR,
            _: HDC,
            _: *mut RECT,
            data: LPARAM,
        ) -> BOOL {
            let list = unsafe { &mut *(data.0 as *mut Vec<Screen>) };
            if let Some(screen) = Screen::from_monitor(mon) {
                list.push(screen);
            }
            BOOL(1)
        }
        let mut screens = vec![Self::primary()];
        let ok = unsafe {
            EnumDisplayMonitors(
                None,
                None,
                Some(collect),
                LPARAM((&raw mut screens) as isize),
            )
        };
        if !ok.as_bool() {
            screens.truncate(1);
        }
        Self::ordered(screens)
    }
    fn ordered(mut screens: Vec<Self>) -> Vec<Self> {
        let key = |s: &Self| (s.left, s.top, s.width, s.height);
        let primary = key(&screens[0]);
        screens.sort_by_key(|s| (key(s) != primary, key(s)));
        screens.dedup_by_key(|s| key(s));
        screens
    }
    pub fn canvas(&self) -> (i32, i32, i32, i32) {
        // Both edges and all six notification positions use the same local coordinates.
        // Keep the device-independent desktop intact on portrait and mixed-DPI displays.
        let w = self.width.min(8192);
        let h = self.height.min(8192);
        (
            w,
            h,
            self.left + (self.width - w) / 2,
            self.top + self.height - h,
        )
    }
    pub fn logical(&self) -> (f32, f32) {
        let (w, h, _, _) = self.canvas();
        (w as f32 / self.dpi, h as f32 / self.dpi)
    }
    // The projected output rectangle is in physical pixels, just like
    // GetWindowRect on our per-monitor-aware UI thread. Never use rcWork:
    // a maximized desktop window normally ends at the reserved taskbar.
    fn covers(&self, r: RECT) -> bool {
        self.width > 0
            && self.height > 0
            && r.left <= self.left + 1
            && r.top <= self.top + 1
            && r.right >= self.left + self.width - 1
            && r.bottom >= self.top + self.height - 1
    }
    fn relevant(&self, r: RECT, ex: u32, active: bool) -> bool {
        // Some borderless games use a tool window to suppress Alt+Tab.
        // Small tools and click-through overlays must not mask a game.
        if ex & (WS_EX_NOACTIVATE.0 | WS_EX_TRANSPARENT.0) != 0
            || ex & WS_EX_TOOLWINDOW.0 != 0 && !self.covers(r)
        {
            return false;
        }
        let w = r
            .right
            .min(self.left + self.width)
            .saturating_sub(r.left.max(self.left));
        let h = r
            .bottom
            .min(self.top + self.height)
            .saturating_sub(r.top.max(self.top));
        // Invisible resize margins on a maximized window on the *other*
        // display can cross the seam by several physical pixels.
        if w < (64. * self.dpi) as i32 || h < (40. * self.dpi) as i32 {
            return false;
        }
        let area = i64::from(w) * i64::from(h);
        let display = i64::from(self.width) * i64::from(self.height);
        // A small floating player or HUD can sit above fullscreen video.
        if ex & WS_EX_TOPMOST.0 != 0 && area * 8 < display {
            return false;
        }
        // A sizeable foreground workspace takes precedence over any player
        // behind it. Disregard a narrow slice spanning the monitor boundary.
        let window =
            i64::from(r.right.saturating_sub(r.left)) * i64::from(r.bottom.saturating_sub(r.top));
        area * 8 >= display || area * 2 >= window && (active || area * 40 >= display)
    }
    fn video_surface(&self, client: RECT, zoomed: bool, style: u32) -> bool {
        // With no reserved strip a regular maximize may fill every pixel,
        // especially in apps drawing their own non-client frame.
        let framed = style & (WS_CAPTION.0 | WS_THICKFRAME.0) != 0;
        self.covers(client) && !(zoomed && framed && self.reserved.max(self.reserved_top) < 2.)
    }
    // None skips a non-participant. Some(false) ends the search: a normal
    // application obscures any fullscreen window behind it on this display.
    fn surface(&self, window: HWND, foreground: HWND) -> Option<bool> {
        unsafe {
            if window.is_invalid()
                || !IsWindowVisible(window).as_bool()
                || IsIconic(window).as_bool()
            {
                return None;
            }
            let mut r = RECT::default();
            GetWindowRect(window, &mut r).ok()?;
            let ex = GetWindowLongW(window, GWL_EXSTYLE) as u32;
            if !self.relevant(r, ex, window == foreground)
                || matches!(
                    class(window).as_str(),
                    "Progman"
                        | "WorkerW"
                        | "Shell_TrayWnd"
                        | "Shell_SecondaryTrayWnd"
                        | "Orbita.Rust.Desktop.2"
                        | "Orbita.Rust.Screen.2"
                        | "Orbita.Rust.Review.2"
                        | "Windows.UI.Core.CoreWindow"
                        | "Windows.UI.Input.InputSite.WindowClass"
                        | "XamlExplorerHostIslandWindow"
                        | "MultitaskingViewFrame"
                        | "NotifyIconOverflowWindow"
                        | "TopLevelWindowForOverflowXamlIsland"
                        | "ForegroundStaging"
                        | "#32768"
                        | "tooltips_class32"
                )
            {
                return None;
            }
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
            if cloaked != 0 {
                return None;
            }
            if !self.covers(r) {
                return Some(false);
            }
            // Visible client geometry excludes invisible borders and chrome.
            let mut client = RECT::default();
            GetClientRect(window, &mut client).ok()?;
            let mut origin = POINT::default();
            if !ClientToScreen(window, &mut origin).as_bool() {
                return None;
            }
            client.left += origin.x;
            client.top += origin.y;
            client.right += origin.x;
            client.bottom += origin.y;
            Some(self.video_surface(
                client,
                IsZoomed(window).as_bool(),
                GetWindowLongW(window, GWL_STYLE) as u32,
            ))
        }
    }
    pub fn fullscreen(&self, window: HWND) -> bool {
        self.surface(window, window) == Some(true)
    }
    /// Query only geometry and flags. No captions, capture or process inspection.
    /// The first participating window in front-to-back order decides. A window
    /// on another monitor cannot cause this screen's bar to reappear.
    pub fn covered_fullscreen(&self) -> bool {
        let foreground = unsafe { GetForegroundWindow() };
        if self.fullscreen(foreground) {
            return true;
        }
        struct Scan {
            screen: Screen,
            foreground: HWND,
            full: bool,
        }
        unsafe extern "system" fn visit(window: HWND, param: LPARAM) -> BOOL {
            let scan = unsafe { &mut *(param.0 as *mut Scan) };
            if let Some(full) = scan.screen.surface(window, scan.foreground) {
                scan.full = full;
                return BOOL(0);
            }
            BOOL(1)
        }
        let mut scan = Scan {
            screen: *self,
            foreground,
            full: false,
        };
        // EnumWindows reports an error on an intentional early stop too.
        let _ = unsafe { EnumWindows(Some(visit), LPARAM((&raw mut scan) as isize)) };
        scan.full
    }
}
pub fn pid(w: HWND) -> u32 {
    let mut p = 0;
    unsafe {
        GetWindowThreadProcessId(w, Some(&mut p));
    }
    p
}
pub fn class(w: HWND) -> String {
    let mut b = [0u16; 160];
    let n = unsafe { GetClassNameW(w, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}
/// Enumerate only windows with the requested class, including our hidden
/// Explorer taskbars. Recheck the process before any change to an HWND.
fn matching(class_name: PCWSTR, process: u32) -> Vec<HWND> {
    let mut found = Vec::new();
    if process == 0 {
        return found;
    }
    let mut after = None;
    for _ in 0..128 {
        let Ok(hwnd) = (unsafe { FindWindowExW(None, after, class_name, PCWSTR::null()) }) else {
            break;
        };
        if hwnd.is_invalid() || Some(hwnd) == after || found.contains(&hwnd) {
            break;
        }
        after = Some(hwnd);
        if pid(hwnd) == process && unsafe { GetAncestor(hwnd, GA_ROOT) == hwnd } {
            found.push(hwnd);
        }
    }
    found
}
fn explorer() -> u32 {
    let owner = unsafe { GetShellWindow() };
    if owner.is_invalid() { 0 } else { pid(owner) }
}
fn monitor(hwnd: HWND) -> HMONITOR {
    unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL) }
}
fn trays() -> Vec<HWND> {
    let shell = explorer();
    let mut result = matching(MAIN_TRAY, shell);
    let mut secondary = matching(SECONDARY_TRAY, shell);
    secondary.sort_by_key(|&h| Screen::from_monitor(monitor(h)).map(|d| (d.left, d.top)));
    result.extend(secondary);
    result
}
pub fn tray() -> Option<HWND> {
    matching(MAIN_TRAY, explorer()).into_iter().next()
}
fn state(h: HWND) -> (u32, bool) {
    unsafe { (GetPropW(h, MARK).0 as u32, IsWindowVisible(h).as_bool()) }
}
pub fn shell_state() -> (u32, bool) {
    tray().map(state).unwrap_or_default()
}
pub fn tray_states() -> Vec<(u32, bool)> {
    trays().into_iter().map(state).collect()
}
fn shell_window(h: HWND) -> bool {
    let shell = explorer();
    shell != 0
        && pid(h) == shell
        && matches!(
            class(h).as_str(),
            "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        )
}
fn covered(h: HWND, owner: u32, mon: HMONITOR) -> bool {
    !mon.is_invalid()
        && pid(h) == owner
        && unsafe { IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() }
        && monitor(h) == mon
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Change {
    Keep,
    Hide,
    Restore,
    Release,
}
fn decide(mark: u32, visible: bool, owner: u32, served: bool) -> Change {
    if mark != 0 && owner != 0 && mark != owner {
        return Change::Keep;
    }
    if served && owner != 0 {
        if visible { Change::Hide } else { Change::Keep }
    } else if mark == 0 {
        Change::Keep
    } else if visible {
        Change::Release
    } else {
        Change::Restore
    }
}
// Return true only if Explorer still needs time to process a show request.
fn apply(h: HWND, owner: u32, served: bool) -> bool {
    let (mark, visible) = state(h);
    let change = decide(mark, visible, owner, served);
    if change == Change::Keep || !shell_window(h) || state(h) != (mark, visible) {
        return false;
    }
    unsafe {
        match change {
            Change::Hide => {
                if SetPropW(h, MARK, Some(HANDLE(owner as usize as _))).is_ok() {
                    let _ = ShowWindowAsync(h, SW_HIDE);
                }
            }
            Change::Restore => {
                let _ = ShowWindowAsync(h, SW_SHOWNA);
                return true;
            }
            Change::Release => {
                // A just-queued SW_HIDE can still be in the Explorer queue
                // when pause/exit observes the original visible state.
                if !ShowWindowAsync(h, SW_SHOWNA).as_bool() {
                    return true;
                }
                let _ = RemovePropW(h, MARK);
            }
            Change::Keep => (),
        }
    }
    false
}
fn hide(owner: u32) {
    let hosts = hosts(owner);
    for tray in trays() {
        let mon = monitor(tray);
        let served = hosts.iter().any(|&h| covered(h, owner, mon));
        apply(tray, owner, served);
    }
}
fn hosts(owner: u32) -> Vec<HWND> {
    let mut hosts = matching(CLASS, owner);
    hosts.extend(matching(SECONDARY, owner));
    hosts
}
pub fn restore(owner: u32) {
    // All displays are restored together, with one shared wait budget.
    for _ in 0..10 {
        let mut pending = false;
        for tray in trays() {
            pending |= apply(tray, owner, false);
        }
        if !pending {
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}
pub(crate) fn is_peer(process: HANDLE) -> bool {
    let mut buffer = vec![0u16; 32768];
    let mut len = buffer.len() as u32;
    unsafe {
        if QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut len,
        )
        .is_err()
        {
            return false;
        }
    }
    let path = PathBuf::from(OsString::from_wide(&buffer[..len as usize]));
    std::env::current_exe().is_ok_and(|exe| exe.as_os_str().eq_ignore_ascii_case(path.as_os_str()))
}
pub fn guard_main(owner: u32, window: usize) {
    unsafe {
        let hwnd = HWND(window as _);
        if owner == 0 || window == 0 || class(hwnd) != "Orbita.Rust.Desktop.2" || pid(hwnd) != owner
        {
            return;
        }
        let Ok(parent) = OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            false,
            owner,
        ) else {
            return;
        };
        if !is_peer(parent) {
            let _ = CloseHandle(parent);
            return;
        }
        let mut cursors = crate::pointers::scheme::Session::default();
        let mut work_areas = work_area::Session::default();
        let mut banners = crate::notices::lease::Guard::default();
        while WaitForSingleObject(parent, 0) == WAIT_TIMEOUT {
            let pulse = GetPropW(hwnd, PULSE).0 as u64;
            if pulse == 0 || GetTickCount64().saturating_sub(pulse) > 7200 || pid(hwnd) != owner {
                break;
            }
            let paused = !GetPropW(hwnd, PAUSE).is_invalid();
            banners.poll(hwnd, paused);
            if !paused {
                hide(owner);
                work_areas.poll(owner, false);
            } else {
                work_areas.poll(owner, true);
                restore(owner)
            }
            cursors.poll(hwnd);
            if WaitForSingleObject(parent, 180) != WAIT_TIMEOUT {
                break;
            }
        }
        if pid(hwnd) == owner {
            banners.poll(hwnd, true);
        }
        drop(work_areas);
        cursors.finish(hwnd, owner);
        drop(cursors);
        restore(owner);
        let _ = CloseHandle(parent);
    }
}
pub struct Guard {
    child: Child,
    hwnd: HWND,
}
fn beat(hwnd: HWND) -> bool {
    unsafe {
        SetPropW(
            hwnd,
            PULSE,
            Some(HANDLE(GetTickCount64().max(1) as usize as _)),
        )
        .is_ok()
    }
}
impl Guard {
    pub fn launch(hwnd: HWND) -> std::io::Result<Self> {
        if !beat(hwnd) {
            return Err(std::io::Error::last_os_error());
        }
        let child = Command::new(std::env::current_exe()?)
            .arg("--guard")
            .arg(std::process::id().to_string())
            .arg((hwnd.0 as usize).to_string())
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn()?;
        Ok(Self { child, hwnd })
    }
    pub fn update(&mut self) -> bool {
        beat(self.hwnd) && matches!(self.child.try_wait(), Ok(None))
    }
    pub fn id(&self) -> u32 {
        self.child.id()
    }
    pub fn pause(&self, pause: bool) {
        unsafe {
            if pause {
                let _ = SetPropW(self.hwnd, PAUSE, Some(HANDLE(1usize as _)));
            } else {
                let _ = RemovePropW(self.hwnd, PAUSE);
            }
        }
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        unsafe {
            let _ = RemovePropW(self.hwnd, PULSE);
            let _ = RemovePropW(self.hwnd, PAUSE);
        }
        for _ in 0..22 {
            if !matches!(self.child.try_wait(), Ok(None)) {
                break;
            }
            std::thread::sleep(Duration::from_millis(18));
        }
        restore(std::process::id());
    }
}
pub fn existing(request: usize) -> bool {
    unsafe {
        let Ok(h) = FindWindowW(CLASS, None) else {
            return false;
        };
        if matches!(request, LOOK | LAUNCH | GALLERY | SIZES | COLORS | POINTERS) {
            let _ = AllowSetForegroundWindow(pid(h));
        }
        let _ = PostMessageW(Some(h), REQUEST, WPARAM(request), LPARAM(0));
        true
    }
}
pub fn recover() {
    if existing(EXIT) {
        for _ in 0..35 {
            if tray_states().iter().all(|(mark, _)| *mark == 0) {
                break;
            }
            std::thread::sleep(Duration::from_millis(50))
        }
    }
    restore(0);
}
pub struct Instance(HANDLE);
impl Instance {
    pub fn acquire() -> Option<Self> {
        unsafe {
            let h = CreateMutexW(None, false, w!("Local\\Orbita.Rust.Desktop.2")).ok()?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(h);
                None
            } else {
                Some(Self(h))
            }
        }
    }
}
impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn screen_layout_primary_first_stable_and_mirror_safe() {
        let main = Screen {
            width: 1920,
            height: 1080,
            dpi: 1.,
            reserved: 48.,
            ..Default::default()
        };
        let left = Screen {
            left: -2560,
            top: -600,
            width: 2560,
            height: 1440,
            dpi: 1.5,
            ..main
        };
        let right = Screen {
            left: 1920,
            top: 200,
            width: 1080,
            height: 1920,
            dpi: 1.25,
            ..main
        };
        let mirror = Screen { dpi: 2., ..main };
        let sorted = Screen::ordered(vec![main, right, mirror, left, right]);
        assert_eq!(sorted, [main, left, right]);
        for s in sorted {
            let (w, h, x, y) = s.canvas();
            assert!(x >= s.left && y >= s.top && x + w <= s.left + s.width);
            assert_eq!(y + h, s.top + s.height);
            assert!((s.logical().0 * s.dpi - w as f32).abs() < 0.1);
        }
    }

    #[test]
    fn only_a_full_display_client_suppresses_the_bar() {
        for (x, y, w, h, dpi) in [
            (0, 0, 1920, 1080, 1.),
            (1920, 0, 3840, 2160, 3.),
            (-2560, -450, 2560, 1440, 1.5),
        ] {
            let s = Screen {
                left: x,
                top: y,
                width: w,
                height: h,
                dpi,
                reserved: 48.,
                reserved_top: 0.,
            };
            let display = RECT {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            };
            let max = RECT {
                bottom: y + h - (48. * dpi) as i32,
                ..display
            };
            let title = RECT {
                top: y + (30. * dpi) as i32,
                ..display
            };
            let classic = WS_OVERLAPPEDWINDOW.0;
            assert!(s.relevant(display, 0, false));
            assert!(s.covers(display));
            assert!(s.video_surface(display, false, WS_POPUP.0));
            assert!(s.video_surface(display, true, WS_POPUP.0));
            assert!(!s.covers(max));
            assert!(!s.video_surface(max, true, classic));
            assert!(!s.video_surface(title, false, classic));
            // Ignore even a maximized custom frame that draws edge to edge
            // when the taskbar reservation has been removed.
            let unrestricted = Screen { reserved: 0., ..s };
            assert!(!unrestricted.video_surface(display, true, classic));
            let upper = Screen {
                reserved_top: 48.,
                ..unrestricted
            };
            assert!(upper.video_surface(display, true, classic));
            assert!(!upper.video_surface(
                RECT {
                    top: y + (48. * dpi) as i32,
                    ..display
                },
                true,
                classic
            ));
            assert!(unrestricted.video_surface(display, false, WS_POPUP.0));
            let scaled = RECT {
                left: x + 1,
                right: x + w - 1,
                ..display
            };
            assert!(s.covers(scaled));
            assert!(!s.covers(RECT {
                bottom: display.bottom - 2,
                ..display
            }));
            assert!(s.relevant(display, WS_EX_TOOLWINDOW.0, true));
            assert!(!s.relevant(max, WS_EX_TOOLWINDOW.0, true));
            for style in [WS_EX_NOACTIVATE, WS_EX_TRANSPARENT] {
                assert!(!s.relevant(display, style.0, true));
            }
        }
    }

    #[test]
    fn another_screen_and_small_overlays_are_not_occluders() {
        let s = Screen {
            left: 1920,
            top: 0,
            width: 3840,
            height: 2160,
            dpi: 3.,
            reserved: 48.,
            reserved_top: 0.,
        };
        let primary = RECT {
            left: -8,
            top: -8,
            right: 1928,
            bottom: 1040,
        };
        let sliver = RECT {
            left: 1000,
            top: 100,
            right: 2160,
            bottom: 800,
        };
        let editor = RECT {
            left: 2040,
            top: 150,
            right: 3720,
            bottom: 1050,
        };
        let mini = RECT {
            left: 4230,
            top: 1220,
            right: 5210,
            bottom: 1830,
        };
        let movie = RECT {
            left: 1920,
            top: 0,
            right: 5760,
            bottom: 2160,
        };
        assert!(!s.relevant(primary, 0, true));
        assert!(!s.relevant(sliver, 0, true));
        assert!(!s.relevant(mini, WS_EX_TOPMOST.0, false));
        assert!(s.relevant(editor, 0, true));
        assert!(!s.covers(editor));
        let z_order = |layers: &[(RECT, u32)]| {
            layers
                .iter()
                .find(|(r, style)| s.relevant(*r, *style, *r == editor))
                .is_some_and(|(r, _)| s.covers(*r))
        };
        assert!(z_order(&[
            (primary, 0),
            (mini, WS_EX_TOPMOST.0),
            (movie, 0)
        ]));
        assert!(!z_order(&[(primary, 0), (editor, 0), (movie, 0)]));
        assert!(!z_order(&[(primary, 0)]));
    }

    #[test]
    fn only_release_a_taskbar_we_own() {
        use Change::*;
        let owner = 42;
        assert_eq!(decide(0, true, owner, true), Hide);
        assert_eq!(decide(owner, false, owner, true), Keep);
        assert_eq!(decide(owner, true, owner, true), Hide);
        assert_eq!(decide(owner, false, owner, false), Restore);
        assert_eq!(decide(owner, true, owner, false), Release);
        assert_eq!(decide(owner, false, 0, false), Restore);
        for served in [true, false] {
            for visible in [true, false] {
                assert_eq!(decide(12, visible, owner, served), Keep);
            }
            assert_eq!(decide(0, false, owner, served), Keep);
        }
        assert_eq!(decide(0, true, owner, false), Keep);
        assert_eq!(decide(0, false, 0, false), Keep);
    }

    #[test]
    #[ignore = "read-only topology of a connected Windows desktop"]
    fn read_display_layout() {
        let screens = Screen::all();
        assert_eq!(screens[0], Screen::primary());
        let owner = shell_state().0;
        let replacements = hosts(owner);
        println!(
            "screens={} trays={} replacements={}",
            screens.len(),
            trays().len(),
            replacements.len()
        );
        for (i, s) in screens.iter().enumerate() {
            let matches = trays()
                .into_iter()
                .filter(|&t| Screen::from_monitor(monitor(t)) == Some(*s))
                .map(state)
                .collect::<Vec<_>>();
            let mon = unsafe {
                MonitorFromPoint(
                    POINT {
                        x: s.left + s.width / 2,
                        y: s.top + s.height / 2,
                    },
                    MONITOR_DEFAULTTONULL,
                )
            };
            let ready = replacements
                .iter()
                .filter(|&&h| covered(h, owner, mon))
                .count();
            println!(
                "display={i} rect=({},{},{},{}) dpi={} reserved={} tray_count={} visible={} marked={} hosts={ready}",
                s.left,
                s.top,
                s.width,
                s.height,
                s.dpi,
                s.reserved,
                matches.len(),
                matches.iter().filter(|(_, vis)| *vis).count(),
                matches.iter().filter(|(mark, _)| *mark != 0).count()
            );
            assert!(s.width > 0 && s.height > 0 && s.dpi > 0.);
            // Read only display geometry, without reporting the playback state
            // or recording any identifying information about the windows.
            // Probe the bar's normal input strip without moving the mouse
            // or sending input. Report matches to our own HWNDs only.
            let y = s.top + s.height - (24. * s.dpi).round() as i32;
            let hits = (0..96)
                .filter(|&n| {
                    let x = s.left + (2 * n + 1) * s.width / 192;
                    let h = unsafe { WindowFromPoint(POINT { x, y }) };
                    replacements.contains(&h)
                })
                .count();
            println!(
                "display={i} covered={} orbita_hits={hits}/96",
                s.covered_fullscreen()
            );
            let mut timings = [0u128; 17];
            for time in &mut timings {
                let started = std::time::Instant::now();
                std::hint::black_box(s.covered_fullscreen());
                *time = started.elapsed().as_micros();
            }
            timings.sort_unstable();
            println!(
                "display={i} fullscreen_scan_median_us={} max_us={}",
                timings[8], timings[16]
            );
        }
    }
}
