//! Manual, transient PiP fallback. DWM composites only the rectangle picked by
//! the user. No source pixels are read, copied into process memory or saved.
#![allow(unsafe_op_in_unsafe_fn)]
use std::{
    cell::{Cell, RefCell},
    mem::size_of,
    path::Path,
    rc::Rc,
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{LibraryLoader::GetModuleHandleW, Threading::*},
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
            HiDpi::*,
            Input::KeyboardAndMouse::{
                GetCapture, ReleaseCapture, SetCapture, SetFocus, TME_LEAVE, TRACKMOUSEEVENT,
                TrackMouseEvent,
            },
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, HSTRING, PCWSTR, PWSTR, w},
};

const PICK_CLASS: PCWSTR = w!("Orbita.Mirror.Pick.v1");
const VIEW_CLASS: PCWSTR = w!("Orbita.Mirror.View.v1");
const SOURCE_PROP: PCWSTR = w!("Orbita.Mirror.Source.v1");
const END_AREA: u32 = WM_APP + 107;

// A manual crop is owned by a separate instance of this executable. Bind
// its toggle to the exact browser HWND and PID. Never send Close to Chrome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    view: isize,
    helper: u32,
    source: isize,
    owner: u32,
}
impl Area {
    pub fn matches(self, source: isize, owner: u32) -> bool {
        self.source == source && self.owner == owner
    }
    pub fn stop(self) -> bool {
        let view = HWND(self.view as _);
        if area_for(view) != Some(self) {
            return false;
        }
        unsafe {
            PostMessageW(
                Some(view),
                END_AREA,
                WPARAM(self.owner as usize),
                LPARAM(self.source),
            )
            .is_ok()
        }
    }
}
fn area_for(view: HWND) -> Option<Area> {
    use crate::shell;
    unsafe {
        if shell::class(view) != "Orbita.Mirror.View.v1" || !IsWindowVisible(view).as_bool() {
            return None;
        }
        let source = GetPropW(view, SOURCE_PROP).0 as isize;
        if source == 0 {
            return None;
        }
        let owner = shell::pid(HWND(source as _));
        let helper = shell::pid(view);
        if owner == 0 || helper == 0 {
            return None;
        }
        let process = Process(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, helper).ok()?);
        if !shell::is_peer(process.0) || shell::pid(view) != helper {
            return None;
        }
        Some(Area {
            view: view.0 as isize,
            helper,
            source,
            owner,
        })
    }
}
pub fn areas() -> Vec<Area> {
    let mut result = Vec::new();
    let mut previous = None;
    for _ in 0..32 {
        let Ok(view) = (unsafe { FindWindowExW(None, previous, VIEW_CLASS, PCWSTR::null()) })
        else {
            break;
        };
        if Some(view) == previous || view.is_invalid() {
            break;
        }
        previous = Some(view);
        if let Some(area) = area_for(view) {
            result.push(area);
        }
    }
    result.sort_unstable_by_key(|a| a.view);
    result
}
fn window_name() -> HSTRING {
    HSTRING::from(crate::i18n::tr("Лунокрай · Видео поверх окон"))
}
const PICK_MESSAGE: &str = "Выделите область видео мышью  ·  Esc — отмена";
const KEY: COLORREF = COLORREF(0x00ff00ff);
const CHECK_ID: usize = 302;
const WM_LEAVE: u32 = 0x02a3;
const BROWSERS: [&str; 7] = [
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "browser.exe",
    "opera.exe",
    "brave.exe",
    "vivaldi.exe",
];

fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
fn width(r: RECT) -> i32 {
    (r.right - r.left).max(0)
}
fn height(r: RECT) -> i32 {
    (r.bottom - r.top).max(0)
}
fn inset(r: RECT, n: i32) -> RECT {
    RECT {
        left: r.left + n,
        top: r.top + n,
        right: r.right - n,
        bottom: r.bottom - n,
    }
}
fn translate(r: RECT, x: i32, y: i32) -> RECT {
    rect(r.left + x, r.top + y, width(r), height(r))
}
fn intersection(a: RECT, b: RECT) -> Option<RECT> {
    let out = RECT {
        left: a.left.max(b.left),
        top: a.top.max(b.top),
        right: a.right.min(b.right),
        bottom: a.bottom.min(b.bottom),
    };
    (width(out) > 0 && height(out) > 0).then_some(out)
}
fn contains(r: RECT, p: POINT) -> bool {
    p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
}
fn point(l: LPARAM) -> POINT {
    POINT {
        x: l.0 as i16 as i32,
        y: (l.0 >> 16) as i16 as i32,
    }
}
fn scale(hwnd: HWND) -> f32 {
    unsafe { (GetDpiForWindow(hwnd).max(96) as f32 / 96.).min(5.) }
}
fn px(scale: f32, n: i32) -> i32 {
    (scale * n as f32).round() as i32
}
fn area(a: POINT, b: POINT, bounds: RECT) -> Option<RECT> {
    let r = RECT {
        left: a.x.min(b.x),
        top: a.y.min(b.y),
        right: a.x.max(b.x),
        bottom: a.y.max(b.y),
    };
    intersection(r, bounds)
}
fn fit(crop: RECT, frame: RECT) -> Option<RECT> {
    if width(crop) < 1 || height(crop) < 1 || width(frame) < 1 || height(frame) < 1 {
        return None;
    }
    let f =
        (width(frame) as f64 / width(crop) as f64).min(height(frame) as f64 / height(crop) as f64);
    let w = (width(crop) as f64 * f).round() as i32;
    let h = (height(crop) as f64 * f).round() as i32;
    (w > 0 && h > 0).then(|| {
        rect(
            frame.left + (width(frame) - w) / 2,
            frame.top + (height(frame) - h) / 2,
            w,
            h,
        )
    })
}
fn client(hwnd: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut r);
    }
    r
}
fn work(hwnd: HWND) -> Option<MONITORINFO> {
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi)
            .as_bool()
            .then_some(mi)
    }
}
fn is_browser(path: &str) -> bool {
    Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| {
            BROWSERS
                .iter()
                .any(|allowed| n.eq_ignore_ascii_case(allowed))
        })
}

struct Process(HANDLE);
impl Drop for Process {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
struct Source {
    hwnd: HWND,
    pid: u32,
    tid: u32,
    process: Process,
}
#[derive(Clone, PartialEq)]
struct Frame {
    // Never log, persist, or display the title. It is an in-memory change guard.
    title: Vec<u16>,
    window: RECT,
    extended: RECT,
    client: RECT,
    monitor: RECT,
    work: RECT,
}
impl Frame {
    fn visible(&self) -> Option<RECT> {
        intersection(self.client, self.monitor)
    }
    fn map(&self, selection: RECT, size: SIZE) -> Option<RECT> {
        if size.cx < 1 || size.cy < 1 {
            return None;
        }
        let selected = intersection(selection, self.client)?;
        // Maximized and frameless windows report different border margins.
        // Match the physical source size returned by DWM, then scale inward.
        let reference = [self.window, self.extended, self.client]
            .into_iter()
            .filter(|&r| width(r) > 0 && height(r) > 0)
            .min_by_key(|&r| (width(r) - size.cx).abs() + (height(r) - size.cy).abs())?;
        let region = intersection(selected, reference)?;
        let x = |v: i32| (v - reference.left) as f64 * size.cx as f64 / width(reference) as f64;
        let y = |v: i32| (v - reference.top) as f64 * size.cy as f64 / height(reference) as f64;
        let result = RECT {
            left: x(region.left).ceil() as i32,
            top: y(region.top).ceil() as i32,
            right: x(region.right).floor() as i32,
            bottom: y(region.bottom).floor() as i32,
        };
        intersection(result, rect(0, 0, size.cx, size.cy))
    }
}
impl Source {
    fn open(hwnd: HWND) -> Option<Self> {
        unsafe {
            if hwnd.is_invalid()
                || !IsWindow(Some(hwnd)).as_bool()
                || !IsWindowVisible(hwnd).as_bool()
                || GetAncestor(hwnd, GA_ROOT) != hwnd
                || (GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CHILD.0) != 0
            {
                return None;
            }
            let mut pid = 0;
            let tid = GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == 0 || tid == 0 {
                return None;
            }
            let process = Process(
                OpenProcess(
                    PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                    false,
                    pid,
                )
                .ok()?,
            );
            let mut buffer = vec![0u16; 32768];
            let mut len = buffer.len() as u32;
            QueryFullProcessImageNameW(
                process.0,
                PROCESS_NAME_WIN32,
                PWSTR(buffer.as_mut_ptr()),
                &mut len,
            )
            .ok()?;
            let allowed = is_browser(&String::from_utf16_lossy(&buffer[..len as usize]));
            #[cfg(test)]
            let allowed = allowed || {
                let mut class = [0u16; 128];
                let n = GetClassNameW(hwnd, &mut class).max(0) as usize;
                pid == std::process::id()
                    && String::from_utf16_lossy(&class[..n]) == "Orbita.Mirror.TestSource"
            };
            if !allowed {
                return None;
            }
            let source = Self {
                hwnd,
                pid,
                tid,
                process,
            };
            source.frame()?;
            Some(source)
        }
    }
    fn alive(&self) -> bool {
        unsafe {
            let mut actual = 0;
            WaitForSingleObject(self.process.0, 0) == WAIT_TIMEOUT
                && IsWindow(Some(self.hwnd)).as_bool()
                && GetWindowThreadProcessId(self.hwnd, Some(&mut actual)) == self.tid
                && actual == self.pid
        }
    }
    fn frame(&self) -> Option<Frame> {
        unsafe {
            let hwnd = self.hwnd;
            if !self.alive() || !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
                return None;
            }
            let mut cloaked = 0u32;
            DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4)
                .ok()?;
            if cloaked != 0 {
                return None;
            }
            let n = GetWindowTextLengthW(hwnd);
            if !(1..=4096).contains(&n) {
                return None;
            }
            let mut title = vec![0u16; n as usize + 2];
            if GetWindowTextW(hwnd, &mut title) != n {
                return None;
            }
            title.truncate(n as usize);
            let mut window = RECT::default();
            GetWindowRect(hwnd, &mut window).ok()?;
            let mut extended = window;
            let _ = DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                (&mut extended as *mut RECT).cast(),
                size_of::<RECT>() as u32,
            );
            let mut origin = POINT::default();
            if !ClientToScreen(hwnd, &mut origin).as_bool() {
                return None;
            }
            let client = translate(client(hwnd), origin.x, origin.y);
            if width(client) < 80 || height(client) < 44 {
                return None;
            }
            let mi = work(hwnd)?;
            Some(Frame {
                title,
                window,
                extended,
                client,
                monitor: mi.rcMonitor,
                work: mi.rcWork,
            })
        }
    }
}

struct Thumbnail(isize);
impl Thumbnail {
    fn register(dest: HWND, source: HWND) -> Option<Self> {
        unsafe {
            DwmRegisterThumbnail(dest, source)
                .ok()
                .filter(|&h| h != 0)
                .map(Self)
        }
    }
    fn size(&self) -> Option<SIZE> {
        unsafe { DwmQueryThumbnailSourceSize(self.0).ok() }
    }
    fn update(handle: isize, crop: RECT, dest: RECT) -> bool {
        Self::fade(handle, crop, dest, 255)
    }
    fn fade(handle: isize, crop: RECT, dest: RECT, opacity: u8) -> bool {
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTSOURCE
                | DWM_TNP_RECTDESTINATION
                | DWM_TNP_VISIBLE
                | DWM_TNP_OPACITY
                | DWM_TNP_SOURCECLIENTAREAONLY,
            rcSource: crop,
            rcDestination: dest,
            opacity,
            fVisible: BOOL(1),
            fSourceClientAreaOnly: BOOL(0),
        };
        unsafe { DwmUpdateThumbnailProperties(handle, &props).is_ok() }
    }
}
impl Drop for Thumbnail {
    fn drop(&mut self) {
        unsafe {
            let hide = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_VISIBLE,
                fVisible: BOOL(0),
                ..Default::default()
            };
            let _ = DwmUpdateThumbnailProperties(self.0, &hide);
            let _ = DwmUnregisterThumbnail(self.0);
        }
    }
}

/// Taskbar previews use the compositor's entire source, including its last
/// available frame when minimized. Never sample pixels from the desktop.
pub struct WindowThumb {
    thumb: Thumbnail,
    hwnd: HWND,
    pid: u32,
    last: Option<(RECT, RECT, u8)>,
}
impl WindowThumb {
    pub(crate) fn size(&self) -> Option<SIZE> {
        self.thumb.size()
    }
    pub fn bind(dest: HWND, handle: isize, pid: u32) -> Option<Self> {
        let hwnd = HWND(handle as _);
        if hwnd == dest || pid == 0 || !Self::valid(hwnd, pid) {
            return None;
        }
        let thumb = Thumbnail::register(dest, hwnd)?;
        Some(Self {
            thumb,
            hwnd,
            pid,
            last: None,
        })
    }
    fn valid(hwnd: HWND, pid: u32) -> bool {
        let mut hidden = 0u32;
        unsafe {
            crate::shell::pid(hwnd) == pid
                && IsWindowVisible(hwnd).as_bool()
                && DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut hidden).cast(), 4).is_ok()
                && hidden == 0
        }
    }
    pub fn show(&mut self, area: RECT, opacity: u8) -> bool {
        if !Self::valid(self.hwnd, self.pid) {
            return false;
        }
        let Some(size) = self.thumb.size() else {
            return false;
        };
        let src = rect(0, 0, size.cx, size.cy);
        let Some(dest) = fit(src, area) else {
            return false;
        };
        let spec = (src, dest, opacity);
        if self.last == Some(spec) {
            return true;
        }
        if !Thumbnail::fade(self.thumb.0, src, dest, opacity) {
            return false;
        }
        self.last = Some(spec);
        true
    }
}

/// A live preview is owned by the open panel, not by a recording thread. The
/// compositor receives an explicit, verified video rectangle. Nothing is read
/// back from the desktop or written to disk.
pub struct Preview {
    _thumbnail: Thumbnail,
    source: Source,
    frame: Frame,
    region: RECT,
    destination: RECT,
}
pub fn mini_bounds(handle: isize) -> Option<RECT> {
    let source = Source::open(HWND(handle as _))?;
    let frame = source.frame()?;
    frame.visible().map(|r| inset(r, 3))
}
impl Preview {
    pub fn bind(
        window: HWND,
        handle: isize,
        owner: u32,
        title: &str,
        region: RECT,
        dest: RECT,
    ) -> Option<Self> {
        let source = Source::open(HWND(handle as _))?;
        let frame = source.frame()?;
        if source.pid != owner
            || !frame.title.iter().copied().eq(title.encode_utf16())
            || intersection(region, frame.visible()?)? != region
            || width(region) < 128
            || height(region) < 72
        {
            return None;
        }
        let thumbnail = Thumbnail::register(window, source.hwnd)?;
        let crop = frame.map(inset(region, 1), thumbnail.size()?)?;
        let destination = fit(crop, dest)?;
        if frame != source.frame()? || !Thumbnail::update(thumbnail.0, crop, destination) {
            return None;
        }
        Some(Self {
            _thumbnail: thumbnail,
            source,
            frame,
            region,
            destination: dest,
        })
    }
    pub fn current(&self, handle: isize, owner: u32, region: RECT, dest: RECT) -> bool {
        self.source.hwnd.0 as isize == handle
            && self.source.pid == owner
            && self.region == region
            && self.destination == dest
            && self.source.frame().is_some_and(|frame| frame == self.frame)
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reason {
    Changed,
    Hidden,
    Return,
    Unavailable,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Initial,
    Picking,
    Playing,
    Paused(Reason),
    Closing,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    None,
    Pick,
    Close,
}
struct Session {
    source: Source,
    pick: HWND,
    view: HWND,
    phase: Cell<Phase>,
    frame: RefCell<Option<Frame>>,
    preview: RefCell<Option<Thumbnail>>,
    crop: Cell<RECT>,
    last_view: Cell<Option<RECT>>,
    start: Cell<Option<POINT>>,
    end: Cell<POINT>,
    small: Cell<bool>,
    hover: Cell<Action>,
    down: Cell<Action>,
}
thread_local! {static ACTIVE:RefCell<Option<Rc<Session>>>=const{RefCell::new(None)};}
fn session() -> Option<Rc<Session>> {
    ACTIVE.with(|c| c.borrow().clone())
}
fn paint_again(hwnd: HWND) {
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}
fn header(d: f32) -> i32 {
    px(d, 42)
}
fn actions(w: i32, d: f32) -> [(Action, RECT, &'static str); 2] {
    [
        (
            Action::Pick,
            rect(w - px(d, 183), px(d, 7), px(d, 136), px(d, 29)),
            "Выбрать область",
        ),
        (
            Action::Close,
            rect(w - px(d, 43), px(d, 7), px(d, 34), px(d, 29)),
            "×",
        ),
    ]
}
fn action(hwnd: HWND, pt: POINT) -> Action {
    actions(width(client(hwnd)), scale(hwnd))
        .iter()
        .find(|(_, r, _)| contains(*r, pt))
        .map(|a| a.0)
        .unwrap_or(Action::None)
}

impl Drop for Session {
    fn drop(&mut self) {
        unsafe {
            let _ = RemovePropW(self.view, SOURCE_PROP);
        }
    }
}
impl Session {
    fn new(source: Source, pick: HWND, view: HWND) -> Self {
        unsafe {
            let _ = SetPropW(view, SOURCE_PROP, Some(HANDLE(source.hwnd.0)));
        }
        Self {
            source,
            pick,
            view,
            phase: Cell::new(Phase::Initial),
            frame: RefCell::new(None),
            preview: RefCell::new(None),
            crop: Cell::new(RECT::default()),
            last_view: Cell::new(None),
            start: Cell::new(None),
            end: Cell::new(POINT::default()),
            small: Cell::new(false),
            hover: Cell::new(Action::None),
            down: Cell::new(Action::None),
        }
    }
    fn detach(&self) {
        let old = self.preview.borrow_mut().take();
        drop(old);
    }
    fn close(&self) {
        if self.phase.replace(Phase::Closing) == Phase::Closing {
            return;
        }
        self.detach();
        unsafe {
            if GetCapture() == self.pick || GetCapture() == self.view {
                let _ = ReleaseCapture();
            }
            let _ = ShowWindow(self.pick, SW_HIDE);
            let _ = ShowWindow(self.view, SW_HIDE);
            PostQuitMessage(0);
        }
    }
    fn pick_again(&self) -> bool {
        unsafe {
            if !self.source.alive() {
                return false;
            }
            self.remember_position();
            self.phase.set(Phase::Initial);
            self.detach();
            self.hover.set(Action::None);
            self.down.set(Action::None);
            self.start.set(None);
            self.small.set(false);
            let _ = ShowWindow(self.view, SW_HIDE);
            let hwnd = self.source.hwnd;
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            if GetForegroundWindow() != hwnd && !SetForegroundWindow(hwnd).as_bool() {
                return false;
            }
            let _ = DwmFlush();
            if GetForegroundWindow() != hwnd {
                return false;
            }
            let Some(frame) = self.source.frame() else {
                return false;
            };
            let Some(bounds) = frame.visible() else {
                return false;
            };
            if width(bounds) < px(scale(hwnd), 200) || height(bounds) < px(scale(hwnd), 110) {
                return false;
            }
            *self.frame.borrow_mut() = Some(frame);
            self.phase.set(Phase::Picking);
            if SetWindowPos(
                self.pick,
                Some(HWND_TOPMOST),
                bounds.left,
                bounds.top,
                width(bounds),
                height(bounds),
                SWP_SHOWWINDOW | SWP_NOOWNERZORDER,
            )
            .is_err()
            {
                return false;
            }
            let _ = SetForegroundWindow(self.pick);
            let _ = SetFocus(Some(self.pick));
            paint_again(self.pick);
            let _ = UpdateWindow(self.pick);
            true
        }
    }
    fn remember_position(&self) {
        unsafe {
            if IsWindowVisible(self.view).as_bool() && !IsIconic(self.view).as_bool() {
                let mut r = RECT::default();
                if GetWindowRect(self.view, &mut r).is_ok() && width(r) > 0 && height(r) > 0 {
                    self.last_view.set(Some(r));
                }
            }
        }
    }
    fn choose_rect(&self, frame: &Frame, selection: RECT) -> RECT {
        let d = scale(self.source.hwnd);
        let work = frame.work;
        let pad = px(d, 17);
        let max_w = (width(work) - 2 * pad).max(1);
        let max_h = (height(work) - 2 * pad).max(1);
        if let Some(old) = self.last_view.get() {
            let w = width(old).min(max_w);
            let h = height(old).min(max_h);
            return rect(
                old.left.clamp(work.left, work.right - w),
                old.top.clamp(work.top, work.bottom - h),
                w,
                h,
            );
        }
        let mut w = px(d, 452).min(max_w);
        let aspect = width(selection) as f32 / (height(selection).max(1) as f32);
        let target_h = (height(work) as f32 * 0.58) as i32;
        let mut h = ((w - px(d, 12)) as f32 / aspect) as i32 + header(d) + px(d, 6);
        if h > target_h {
            h = target_h;
            w = (((h - header(d) - px(d, 6)) as f32 * aspect) as i32 + px(d, 12))
                .max(px(d, 318))
                .min(max_w);
        }
        h = h.max(px(d, 158)).min(max_h);
        rect(work.right - pad - w, work.bottom - pad - h, w, h)
    }
    fn update_view(&self) -> bool {
        if self.phase.get() != Phase::Playing {
            return false;
        }
        let d = scale(self.view);
        let bounds = client(self.view);
        let margin = px(d, 6);
        let space = rect(
            margin,
            header(d),
            width(bounds) - 2 * margin,
            height(bounds) - header(d) - margin,
        );
        let Some(dest) = fit(self.crop.get(), space) else {
            return false;
        };
        let handle = self.preview.borrow().as_ref().map(|thumbnail| thumbnail.0);
        handle.is_some_and(|h| Thumbnail::update(h, self.crop.get(), dest))
    }
    fn bind(&self, selection: RECT) -> bool {
        let Some(frame) = self.source.frame() else {
            return false;
        };
        if self.frame.borrow().as_ref() != Some(&frame) {
            return false;
        }
        let Some(preview) = Thumbnail::register(self.view, self.source.hwnd) else {
            return false;
        };
        let Some(crop) = preview.size().and_then(|size| frame.map(selection, size)) else {
            return false;
        };
        if width(crop) < 16 || height(crop) < 12 {
            return false;
        }
        self.crop.set(crop);
        *self.preview.borrow_mut() = Some(preview);
        self.phase.set(Phase::Playing);
        if !self.update_view() {
            self.detach();
            self.phase.set(Phase::Paused(Reason::Unavailable));
            return false;
        }
        true
    }
    fn finish_pick(&self, second: POINT) {
        unsafe {
            let Some(first) = self.start.take() else {
                return;
            };
            if GetCapture() == self.pick {
                let _ = ReleaseCapture();
            }
            let chosen = area(first, second, client(self.pick));
            let d = scale(self.pick);
            let Some(chosen) = chosen.filter(|r| width(*r) >= px(d, 64) && height(*r) >= px(d, 36))
            else {
                self.small.set(true);
                paint_again(self.pick);
                return;
            };
            let mut origin = POINT::default();
            if !ClientToScreen(self.pick, &mut origin).as_bool() {
                self.close();
                return;
            }
            let selection = translate(chosen, origin.x, origin.y);
            let Some(frame) = self.frame.borrow().clone() else {
                self.close();
                return;
            };
            let pos = self.choose_rect(&frame, selection);
            self.phase.set(Phase::Initial);
            if SetWindowPos(
                self.view,
                Some(HWND_TOPMOST),
                pos.left,
                pos.top,
                width(pos),
                height(pos),
                SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_FRAMECHANGED,
            )
            .is_err()
            {
                self.close();
                return;
            }
            if !self.bind(selection) {
                self.phase.set(Phase::Paused(Reason::Unavailable));
            }
            let _ = ShowWindow(self.view, SW_SHOW);
            let _ = SetForegroundWindow(self.view);
            let _ = SetFocus(Some(self.view));
            let _ = ShowWindow(self.pick, SW_HIDE);
            paint_again(self.view);
            let _ = UpdateWindow(self.view);
        }
    }
    fn pause(&self, reason: Reason) {
        if self.phase.get() != Phase::Playing {
            return;
        }
        self.phase.set(Phase::Paused(reason));
        self.detach();
        paint_again(self.view);
    }
    fn check(&self) {
        let phase = self.phase.get();
        if matches!(phase, Phase::Closing | Phase::Initial) {
            return;
        }
        if !self.source.alive() {
            self.close();
            return;
        }
        if matches!(phase, Phase::Paused(_)) {
            return;
        }
        let current = self.source.frame();
        let same = current.is_some() && self.frame.borrow().as_ref() == current.as_ref();
        if phase == Phase::Picking {
            if !same {
                self.close();
            }
            return;
        }
        if !same {
            self.pause(if current.is_some() {
                Reason::Changed
            } else {
                Reason::Hidden
            });
        } else if unsafe { GetForegroundWindow() } == self.source.hwnd {
            // A foreground browser can switch between two tabs with identical
            // titles. Stop compositing before the user interacts with it.
            self.pause(Reason::Return);
        }
    }
    fn invoke(&self, action: Action) {
        match action {
            Action::Pick => {
                if !self.pick_again() {
                    self.close();
                    hint(
                        "Откройте нужную вкладку, разверните окно браузера и снова выберите область видео.",
                    );
                }
            }
            Action::Close => self.close(),
            Action::None => {}
        }
    }
}

// Observe window lifecycle only for the process selected by the user. Out-of-
// context delivery stays on this helper's window thread; no code runs in the browser.
struct Hooks(Vec<HWINEVENTHOOK>);
impl Hooks {
    fn install(pid: u32) -> Self {
        let mut v = vec![];
        for event in [
            EVENT_OBJECT_NAMECHANGE,
            EVENT_OBJECT_HIDE,
            EVENT_OBJECT_DESTROY,
            EVENT_OBJECT_SELECTION,
            EVENT_SYSTEM_FOREGROUND,
        ] {
            let handle = unsafe {
                SetWinEventHook(
                    event,
                    event,
                    None,
                    Some(winevent),
                    pid,
                    0,
                    WINEVENT_OUTOFCONTEXT,
                )
            };
            if !handle.is_invalid() {
                v.push(handle);
            }
        }
        Self(v)
    }
}
impl Drop for Hooks {
    fn drop(&mut self) {
        for h in self.0.drain(..) {
            unsafe {
                let _ = UnhookWinEvent(h);
            }
        }
    }
}
unsafe extern "system" fn winevent(
    _: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    let Some(s) = session() else {
        return;
    };
    if s.phase.get() != Phase::Playing {
        return;
    }
    if event == EVENT_OBJECT_SELECTION {
        if hwnd == s.source.hwnd || GetAncestor(hwnd, GA_ROOT) == s.source.hwnd {
            s.pause(Reason::Changed);
        }
        return;
    }
    if hwnd != s.source.hwnd {
        return;
    }
    if event == EVENT_SYSTEM_FOREGROUND {
        if GetForegroundWindow() == hwnd {
            s.pause(Reason::Return);
        }
    } else if object == OBJID_WINDOW.0 && child == 0 {
        match event {
            EVENT_OBJECT_DESTROY => s.close(),
            EVENT_OBJECT_HIDE => s.pause(Reason::Hidden),
            EVENT_OBJECT_NAMECHANGE => s.pause(Reason::Changed),
            _ => {}
        }
    }
}

fn rgb(hex: u32) -> COLORREF {
    COLORREF((hex & 0xff00) | ((hex >> 16) & 0xff) | ((hex & 0xff) << 16))
}
unsafe fn fill(dc: HDC, r: RECT, c: COLORREF) {
    if width(r) == 0 || height(r) == 0 {
        return;
    }
    let brush = CreateSolidBrush(c);
    let _ = FillRect(dc, &r, brush);
    let _ = DeleteObject(brush.into());
}
unsafe fn round(dc: HDC, r: RECT, rad: i32, c: u32) {
    let brush = CreateSolidBrush(rgb(c));
    let old_b = SelectObject(dc, brush.into());
    let old_p = SelectObject(dc, GetStockObject(NULL_PEN));
    let _ = RoundRect(dc, r.left, r.top, r.right, r.bottom, rad * 2, rad * 2);
    let _ = SelectObject(dc, old_p);
    let _ = SelectObject(dc, old_b);
    let _ = DeleteObject(brush.into());
}
unsafe fn label(dc: HDC, mut r: RECT, text: &str, size: i32, color: u32, bold: bool) {
    let font = CreateFontW(
        -size,
        0,
        0,
        0,
        if bold { 600 } else { 400 },
        0,
        0,
        0,
        DEFAULT_CHARSET,
        OUT_DEFAULT_PRECIS,
        CLIP_DEFAULT_PRECIS,
        ANTIALIASED_QUALITY,
        0,
        w!("Segoe UI Variable Text"),
    );
    let old = SelectObject(dc, font.into());
    let _ = SetBkMode(dc, TRANSPARENT);
    let _ = SetTextColor(dc, rgb(color));
    let mut buffer: Vec<_> = crate::i18n::tr(text).encode_utf16().collect();
    let _ = DrawTextW(
        dc,
        &mut buffer,
        &mut r,
        DT_NOPREFIX | DT_SINGLELINE | DT_CENTER | DT_VCENTER | DT_END_ELLIPSIS,
    );
    let _ = SelectObject(dc, old);
    let _ = DeleteObject(font.into());
}
unsafe fn paint_selection(hwnd: HWND, s: &Session) {
    let mut ps = PAINTSTRUCT::default();
    let dc = BeginPaint(hwnd, &mut ps);
    let bounds = client(hwnd);
    let w = width(bounds);
    let d = scale(hwnd);
    fill(dc, bounds, rgb(0x04040b));
    if let Some(selected) = s.start.get().and_then(|a| area(a, s.end.get(), bounds)) {
        fill(dc, inset(selected, -px(d, 2)), rgb(0xdac6ff));
        fill(dc, selected, KEY);
        let side = px(d, 9);
        for x in [selected.left, selected.right] {
            for y in [selected.top, selected.bottom] {
                let corner = rect(x - side / 2, y - side / 2, side, side);
                round(dc, corner, side / 3, 0xffffff);
            }
        }
        let text = format!("{} × {}", width(selected), height(selected));
        let bw = px(d, 125);
        let bh = px(d, 30);
        let bx = (selected.left + (width(selected) - bw) / 2).clamp(0, (w - bw).max(0));
        let by = if selected.top > bh + px(d, 12) {
            selected.top - bh - px(d, 8)
        } else {
            (selected.bottom + px(d, 8))
                .min(height(bounds) - bh - px(d, 5))
                .max(0)
        };
        let badge = rect(bx, by, bw, bh);
        round(dc, badge, bh / 2, 0x191520);
        label(dc, badge, &text, px(d, 13), 0xffffff, true);
    } else {
        let text = if s.small.get() {
            "Выделите область побольше  ·  Esc — отмена"
        } else if w < px(d, 430) {
            "Выделите видео  ·  Esc — отмена"
        } else {
            PICK_MESSAGE
        };
        let bw = (w - px(d, 14)).min(px(d, 472)).max(1);
        let bh = px(d, 44);
        let badge = rect((w - bw) / 2, px(d, 17), bw, bh);
        round(dc, badge, bh / 2, 0xa38ad6);
        round(dc, inset(badge, px(d, 1)), bh / 2, 0x100e16);
        label(
            dc,
            inset(badge, px(d, 6)),
            text,
            px(d, if w < px(d, 330) { 12 } else { 15 }),
            0xffffff,
            true,
        );
    }
    let _ = EndPaint(hwnd, &ps);
}
unsafe fn paint_video(hwnd: HWND, s: &Session) {
    let mut ps = PAINTSTRUCT::default();
    let dc = BeginPaint(hwnd, &mut ps);
    let bounds = client(hwnd);
    let d = scale(hwnd);
    let w = width(bounds);
    let h = height(bounds);
    fill(dc, bounds, rgb(0x0b0b10));
    let body = rect(px(d, 6), header(d), w - px(d, 12), h - header(d) - px(d, 6));
    let reason = if let Phase::Paused(r) = s.phase.get() {
        Some(r)
    } else {
        None
    };
    round(
        dc,
        body,
        px(d, 11),
        if reason.is_some() { 0x1d1d23 } else { 0x030304 },
    );
    round(
        dc,
        rect(px(d, 14), px(d, 18), px(d, 8), px(d, 8)),
        px(d, 4),
        if reason.is_some() { 0xffb95c } else { 0xb397f9 },
    );
    let left_w = w - px(d, 215);
    if left_w > px(d, 36) {
        let text = if reason.is_some() {
            "Пауза"
        } else if left_w >= px(d, 130) {
            "Видео  ·  Лунокрай"
        } else {
            "Видео"
        };
        label(
            dc,
            rect(px(d, 26), 0, left_w.min(px(d, 128)), header(d)),
            text,
            px(d, 13),
            0xf6f6fa,
            true,
        );
    }
    for (a, r, t) in actions(w, d) {
        let hot = a == s.hover.get();
        let pressed = a == s.down.get();
        let color = match a {
            Action::Close if pressed || hot => 0xb83a50,
            Action::Pick if reason.is_some() => {
                if hot {
                    0xc3affe
                } else {
                    0xb397f9
                }
            }
            _ if pressed => 0x41414c,
            _ if hot => 0x333340,
            _ => 0x1e1e25,
        };
        round(dc, r, px(d, 13), color);
        label(
            dc,
            r,
            t,
            px(d, if a == Action::Close { 20 } else { 12 }),
            if a == Action::Pick && reason.is_some() {
                0x0b0b10
            } else {
                0xf6f6fa
            },
            true,
        );
    }
    if let Some(r) = reason {
        let title = match r {
            Reason::Hidden => "Окно браузера скрыто",
            Reason::Changed => "Окно или вкладка изменились",
            Reason::Return => "Вы вернулись в браузер",
            Reason::Unavailable => "Предпросмотр недоступен",
        };
        let cy = body.top + height(body) / 2;
        if height(body) > px(d, 125) {
            let dot = rect(w / 2 - px(d, 18), cy - px(d, 56), px(d, 36), px(d, 36));
            round(dc, dot, px(d, 18), 0x36303f);
            for x in [-6, 2] {
                round(
                    dc,
                    rect(w / 2 + px(d, x), cy - px(d, 45), px(d, 4), px(d, 14)),
                    px(d, 2),
                    0xceb9ff,
                );
            }
        }
        let y = if height(body) > px(d, 125) {
            cy - px(d, 11)
        } else {
            cy - px(d, 32)
        };
        label(
            dc,
            rect(px(d, 12), y, w - px(d, 24), px(d, 24)),
            title,
            px(d, 15),
            0xf6f6fa,
            true,
        );
        let msg = if r == Reason::Unavailable {
            "Попробуйте встроенный режим браузера."
        } else {
            "Нажмите «Выбрать область»."
        };
        label(
            dc,
            rect(px(d, 10), y + px(d, 29), w - px(d, 20), px(d, 21)),
            msg,
            px(d, 12),
            0xbabac6,
            false,
        );
    }
    let _ = EndPaint(hwnd, &ps);
}

unsafe extern "system" fn pick_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if crate::pointers::client_message(hwnd, msg, wp, lp, "pointer:9") {
        return LRESULT(1);
    }
    let Some(s) = session() else {
        return DefWindowProcW(hwnd, msg, wp, lp);
    };
    match msg {
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => paint_selection(hwnd, &s),
        WM_CLOSE | WM_RBUTTONDOWN => s.close(),
        WM_KEYDOWN if wp.0 == 27 => s.close(),
        WM_ACTIVATEAPP if wp.0 == 0 && s.phase.get() == Phase::Picking => s.close(),
        WM_LBUTTONDOWN if s.phase.get() == Phase::Picking => {
            let p = point(lp);
            s.start.set(Some(p));
            s.end.set(p);
            s.small.set(false);
            let _ = SetCapture(hwnd);
            paint_again(hwnd);
        }
        WM_MOUSEMOVE if s.start.get().is_some() => {
            s.end.set(point(lp));
            paint_again(hwnd);
        }
        WM_LBUTTONUP if s.phase.get() == Phase::Picking => s.finish_pick(point(lp)),
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            s.start.set(None);
            paint_again(hwnd);
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}
fn hit(hwnd: HWND, lp: LPARAM) -> LRESULT {
    unsafe {
        let mut pt = point(lp);
        if !ScreenToClient(hwnd, &mut pt).as_bool() {
            return LRESULT(HTCLIENT as isize);
        }
        let r = client(hwnd);
        let edge = px(scale(hwnd), 6);
        let x = if pt.x < edge {
            -1
        } else if pt.x >= r.right - edge {
            1
        } else {
            0
        };
        let y = if pt.y < edge {
            -1
        } else if pt.y >= r.bottom - edge {
            1
        } else {
            0
        };
        let code = match (x, y) {
            (-1, -1) => HTTOPLEFT,
            (1, -1) => HTTOPRIGHT,
            (-1, 1) => HTBOTTOMLEFT,
            (1, 1) => HTBOTTOMRIGHT,
            (0, -1) => HTTOP,
            (0, 1) => HTBOTTOM,
            (-1, 0) => HTLEFT,
            (1, 0) => HTRIGHT,
            _ if action(hwnd, pt) != Action::None => HTCLIENT,
            _ => HTCAPTION,
        };
        LRESULT(code as isize)
    }
}
unsafe extern "system" fn view_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if crate::pointers::client_message(hwnd, msg, wp, lp, "button") {
        return LRESULT(1);
    }
    if msg == WM_NCCALCSIZE {
        return LRESULT(0);
    }
    let Some(s) = session() else {
        return DefWindowProcW(hwnd, msg, wp, lp);
    };
    match msg {
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => paint_video(hwnd, &s),
        END_AREA => {
            if s.view == hwnd
                && wp.0 == s.source.pid as usize
                && lp.0 == s.source.hwnd.0 as isize
                && s.source.alive()
            {
                s.close();
            }
            return LRESULT(0);
        }
        WM_TIMER if wp.0 == CHECK_ID => s.check(),
        WM_NCHITTEST => return hit(hwnd, lp),
        WM_GETMINMAXINFO if lp.0 != 0 => {
            let info = &mut *(lp.0 as *mut MINMAXINFO);
            let d = scale(hwnd);
            info.ptMinTrackSize = POINT {
                x: px(d, 318),
                y: px(d, 158),
            };
        }
        WM_SIZE => {
            if s.phase.get() == Phase::Playing && !s.update_view() {
                s.pause(Reason::Unavailable);
            }
            paint_again(hwnd);
        }
        WM_DPICHANGED if lp.0 != 0 => {
            let r = *(lp.0 as *const RECT);
            let _ = SetWindowPos(
                hwnd,
                None,
                r.left,
                r.top,
                width(r),
                height(r),
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            paint_again(hwnd);
        }
        WM_CLOSE => s.close(),
        WM_KEYDOWN => match wp.0 {
            13 | 27 => s.close(),
            82 => s.invoke(Action::Pick),
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        },
        WM_MOUSEMOVE => {
            let over = action(hwnd, point(lp));
            if s.hover.replace(over) != over {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut track);
                paint_again(hwnd);
            }
        }
        WM_LEAVE => {
            s.hover.set(Action::None);
            paint_again(hwnd);
        }
        WM_LBUTTONDOWN => {
            let a = action(hwnd, point(lp));
            if a != Action::None {
                s.down.set(a);
                let _ = SetCapture(hwnd);
                paint_again(hwnd);
            }
        }
        WM_LBUTTONUP => {
            let a = s.down.replace(Action::None);
            if GetCapture() == hwnd {
                let _ = ReleaseCapture();
            }
            paint_again(hwnd);
            if a == action(hwnd, point(lp)) {
                s.invoke(a);
            }
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            s.down.set(Action::None);
            paint_again(hwnd);
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}

struct OwnedWindow {
    hwnd: HWND,
    class: PCWSTR,
    module: HINSTANCE,
}
impl OwnedWindow {
    fn create(
        class: PCWSTR,
        proc: WNDPROC,
        ex: WINDOW_EX_STYLE,
        style: WINDOW_STYLE,
        cursor: PCWSTR,
    ) -> Option<Self> {
        unsafe {
            let module: HINSTANCE = GetModuleHandleW(None).ok()?.into();
            let wc = WNDCLASSW {
                hInstance: module,
                lpfnWndProc: proc,
                lpszClassName: class,
                hCursor: LoadCursorW(None, cursor).ok()?,
                ..Default::default()
            };
            if RegisterClassW(&wc) == 0 {
                return None;
            }
            match CreateWindowExW(
                ex,
                class,
                &window_name(),
                style,
                0,
                0,
                440,
                280,
                None,
                None,
                Some(module),
                None,
            ) {
                Ok(hwnd) => Some(Self {
                    hwnd,
                    class,
                    module,
                }),
                Err(_) => {
                    let _ = UnregisterClassW(class, Some(module));
                    None
                }
            }
        }
    }
    fn picker() -> Option<Self> {
        unsafe {
            let w = Self::create(
                PICK_CLASS,
                Some(pick_proc),
                WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TOOLWINDOW,
                WS_POPUP,
                IDC_CROSS,
            )?;
            SetLayeredWindowAttributes(w.hwnd, KEY, 151, LWA_ALPHA | LWA_COLORKEY).ok()?;
            Some(w)
        }
    }
    fn view() -> Option<Self> {
        unsafe {
            let w = Self::create(
                VIEW_CLASS,
                Some(view_proc),
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                WS_POPUP | WS_THICKFRAME | WS_SYSMENU,
                IDC_ARROW,
            )?;
            let corner = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                w.hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&corner as *const DWM_WINDOW_CORNER_PREFERENCE).cast(),
                size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
            );
            Some(w)
        }
    }
}
impl Drop for OwnedWindow {
    fn drop(&mut self) {
        unsafe {
            if IsWindow(Some(self.hwnd)).as_bool() {
                let _ = DestroyWindow(self.hwnd);
            }
            let _ = UnregisterClassW(self.class, Some(self.module));
        }
    }
}
fn hint(_text: &str) {
    #[cfg(not(test))]
    unsafe {
        let _ = MessageBoxW(
            None,
            &HSTRING::from(crate::i18n::tr(_text)),
            &window_name(),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}
struct Dpi(DPI_AWARENESS_CONTEXT);
impl Drop for Dpi {
    fn drop(&mut self) {
        unsafe {
            let _ = SetThreadDpiAwarenessContext(self.0);
        }
    }
}
/// Called in a dedicated --mirror process, before starting the desktop bar.
pub fn mirror_main(source: isize) {
    let _dpi =
        Dpi(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) });
    let Some(source) = Source::open(HWND(source as _)) else {
        hint("Откройте видимую вкладку с видео в поддерживаемом браузере и повторите выбор.");
        return;
    };
    let (Some(picker), Some(view)) = (OwnedWindow::picker(), OwnedWindow::view()) else {
        hint("Не удалось открыть окно поверх рабочего стола.");
        return;
    };
    let s = Rc::new(Session::new(source, picker.hwnd, view.hwnd));
    ACTIVE.with(|c| c.replace(Some(s.clone())));
    let hooks = Hooks::install(s.source.pid);
    let timer = unsafe { SetTimer(Some(view.hwnd), CHECK_ID, 110, None) };
    if timer == 0 || !s.pick_again() {
        unsafe {
            let _ = ShowWindow(picker.hwnd, SW_HIDE);
        }
        hint(
            "Перейдите в нужную вкладку, разверните окно браузера и снова выберите область видео.",
        );
    } else {
        let mut msg = MSG::default();
        unsafe {
            while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                let _ = TranslateMessage(&msg);
                let _ = DispatchMessageW(&msg);
            }
        }
    }
    s.phase.set(Phase::Closing);
    if timer != 0 {
        unsafe {
            let _ = KillTimer(Some(view.hwnd), CHECK_ID);
        }
    }
    drop(hooks);
    s.detach();
    ACTIVE.with(|c| c.replace(None));
}

#[cfg(test)]
mod tests {
    use super::*;
    unsafe extern "system" fn source_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        DefWindowProcW(hwnd, msg, wp, lp)
    }
    #[test]
    fn permitted_files_and_geometry() {
        for n in BROWSERS {
            assert!(is_browser(&format!(r"C:\Apps\{}", n.to_uppercase())));
        }
        for n in [
            "chrome.exe.bak",
            "chromium.exe",
            "msedgewebview2.exe",
            "notbrowser.exe",
            "chrome.exe .exe",
            "explorer.exe",
        ] {
            assert!(!is_browser(n));
        }
        assert!(Source::open(HWND::default()).is_none());
        let bounds = rect(0, 0, 800, 550);
        let crop = area(POINT { x: 730, y: 430 }, POINT { x: 90, y: 70 }, bounds).unwrap();
        assert_eq!(crop, rect(90, 70, 640, 360));
        assert_eq!(
            area(POINT { x: -50, y: 30 }, POINT { x: 500, y: 900 }, bounds),
            Some(rect(0, 30, 500, 520))
        );
        assert_eq!(
            fit(crop, rect(5, 42, 480, 320)),
            Some(rect(5, 67, 480, 270))
        );
        let f = Frame {
            title: vec![10],
            window: rect(-1928, -8, 1936, 1056),
            extended: rect(-1920, 0, 1920, 1040),
            client: rect(-1920, 0, 1920, 1040),
            monitor: rect(-1920, 0, 1920, 1080),
            work: rect(-1920, 0, 1920, 1040),
        };
        let selection = rect(-1820, 90, 640, 360);
        assert_eq!(
            f.map(selection, SIZE { cx: 1936, cy: 1056 }),
            Some(rect(108, 98, 640, 360))
        );
        assert_eq!(
            f.map(selection, SIZE { cx: 1920, cy: 1040 }),
            Some(rect(100, 90, 640, 360))
        );
        assert_eq!(
            f.map(rect(250, 40, 100, 100), SIZE { cx: 1920, cy: 1040 }),
            None
        );
    }

    #[test]
    fn offscreen_private_source_dwm_lifecycle() {
        unsafe {
            let _dpi = Dpi(SetThreadDpiAwarenessContext(
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            ));
            let x =
                GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN) + 300;
            let y = GetSystemMetrics(SM_YVIRTUALSCREEN) + 40;
            let source = OwnedWindow::create(
                w!("Orbita.Mirror.TestSource"),
                Some(source_proc),
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                WS_POPUP,
                IDC_ARROW,
            )
            .unwrap();
            assert!(Source::open(source.hwnd).is_none());
            let picker = OwnedWindow::picker().unwrap();
            let view = OwnedWindow::view().unwrap();
            let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOZORDER | SWP_NOOWNERZORDER;
            SetWindowPos(source.hwnd, None, x, y, 800, 500, flags).unwrap();
            SetWindowPos(view.hwnd, None, x + 820, y, 400, 267, flags).unwrap();
            assert!(Source::open(view.hwnd).is_none());
            let source_ref = Source::open(source.hwnd)
                .expect("only this test process and the designated class are accepted");
            let s = Rc::new(Session::new(source_ref, picker.hwnd, view.hwnd));
            ACTIVE.with(|c| c.replace(Some(s.clone())));
            let hooks = Hooks::install(s.source.pid);
            assert_eq!(hooks.0.len(), 5);
            // Exercise the overlay and its colour-key aperture on a synthetic
            // off-screen client without activating a window or moving the cursor.
            SetWindowPos(picker.hwnd, None, x, y, 800, 500, flags).unwrap();
            let _ = UpdateWindow(picker.hwnd);
            s.start.set(Some(POINT { x: 50, y: 60 }));
            s.end.set(POINT { x: 690, y: 420 });
            paint_again(picker.hwnd);
            let _ = UpdateWindow(picker.hwnd);
            s.start.set(None);
            let _ = ShowWindow(picker.hwnd, SW_HIDE);
            let prior = s.source.frame().unwrap();
            let selected = translate(rect(50, 60, 640, 360), prior.client.left, prior.client.top);
            *s.frame.borrow_mut() = Some(prior);
            assert!(s.bind(selected));
            assert_eq!(s.crop.get(), rect(50, 60, 640, 360));
            assert!(s.preview.borrow().is_some());
            let _ = UpdateWindow(view.hwnd);
            SetWindowPos(view.hwnd, None, x + 820, y, 540, 360, flags).unwrap();
            assert!(s.update_view());
            for (a, r, _) in actions(width(client(view.hwnd)), scale(view.hwnd)) {
                assert!(
                    action(
                        view.hwnd,
                        POINT {
                            x: r.left + 2,
                            y: r.top + 2
                        }
                    ) == a
                );
            }
            SetWindowTextW(source.hwnd, w!("Вторая тестовая вкладка")).unwrap();
            let deadline = std::time::Instant::now() + std::time::Duration::from_millis(400);
            let mut msg = MSG::default();
            while s.phase.get() == Phase::Playing && std::time::Instant::now() < deadline {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = DispatchMessageW(&msg);
                }
                std::thread::yield_now();
            }
            assert!(s.phase.get() == Phase::Paused(Reason::Changed));
            assert!(s.preview.borrow().is_none());
            drop(hooks);
            *s.frame.borrow_mut() = s.source.frame();
            assert!(s.bind(selected));
            winevent(
                HWINEVENTHOOK::default(),
                EVENT_OBJECT_SELECTION,
                source.hwnd,
                0,
                0,
                0,
                0,
            );
            assert!(s.phase.get() == Phase::Paused(Reason::Changed));
            assert!(s.preview.borrow().is_none());
            assert!(s.bind(selected));
            let _ = ShowWindow(source.hwnd, SW_HIDE);
            s.check();
            assert!(s.phase.get() == Phase::Paused(Reason::Hidden));
            assert!(s.preview.borrow().is_none());
            let _ = ShowWindow(source.hwnd, SW_SHOWNOACTIVATE);
            *s.frame.borrow_mut() = s.source.frame();
            assert!(s.bind(selected));
            SetWindowPos(source.hwnd, None, x, y, 730, 490, flags).unwrap();
            s.check();
            assert!(s.phase.get() == Phase::Paused(Reason::Changed));
            assert!(s.preview.borrow().is_none());
            let area = areas()
                .into_iter()
                .find(|a| a.matches(source.hwnd.0 as isize, s.source.pid))
                .unwrap();
            assert!(!area.matches(source.hwnd.0 as isize, 0));
            assert!(area_for(source.hwnd).is_none());
            let _ = ShowWindow(source.hwnd, SW_SHOWMINNOACTIVE);
            assert!(IsIconic(source.hwnd).as_bool());
            crate::pip::check_manual_toggle(
                crate::players::BrowserWindow {
                    hwnd: source.hwnd.0 as isize,
                    owner: s.source.pid,
                    name: "Google Chrome",
                    title: "Вторая тестовая вкладка".into(),
                },
                area,
            );
            let before = GetForegroundWindow();
            let _ = SendMessageW(
                view.hwnd,
                END_AREA,
                Some(WPARAM(s.source.pid as usize)),
                Some(LPARAM(0)),
            );
            assert!(s.phase.get() != Phase::Closing);
            assert!(area.stop());
            let mut stop = MSG::default();
            assert!(
                PeekMessageW(&mut stop, Some(view.hwnd), END_AREA, END_AREA, PM_REMOVE).as_bool()
            );
            let _ = DispatchMessageW(&stop);
            assert!(s.phase.get() == Phase::Closing);
            assert!(!IsWindowVisible(view.hwnd).as_bool() && IsIconic(source.hwnd).as_bool());
            assert_eq!(GetForegroundWindow(), before);
            assert!(!area.stop());
            let _ = PeekMessageW(&mut stop, None, WM_QUIT, WM_QUIT, PM_REMOVE);
            ACTIVE.with(|c| c.replace(None));
        }
    }
}
