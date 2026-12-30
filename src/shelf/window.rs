//! Window messages and OLE callbacks may re-enter through COM. The window
//! procedure posts commands only, and the outer pump alone owns mutable UI.
use super::{
    Command, DropZone, Inner, Shared, WAKE, files, lock,
    model::{Bucket, Notice},
    payload, transfer,
    view::{Canvas, Geometry, Hit, PAGE, Panel},
};
use crate::{
    i18n::{self, Language},
    panel_color::MenuStyle,
};
use std::{
    sync::{
        Arc, Weak,
        atomic::{AtomicIsize, Ordering},
        mpsc::Receiver,
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{
            ERROR_CLASS_ALREADY_EXISTS, GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, RECT,
            WPARAM,
        },
        System::{
            LibraryLoader::GetModuleHandleW,
            Ole::{OleInitialize, OleUninitialize},
            SystemServices::MK_LBUTTON,
        },
        UI::{
            HiDpi::GetSystemMetricsForDpi,
            Input::KeyboardAndMouse::{
                GetCapture, GetKeyState, ReleaseCapture, SetCapture, VIRTUAL_KEY, VK_C, VK_CONTROL,
                VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR,
                VK_RETURN, VK_RIGHT, VK_UP,
            },
            WindowsAndMessaging::*,
        },
    },
    core::{Error, PCWSTR, Result, w},
};

const CLASS: PCWSTR = w!("Lunokray.FileShelf.1");
const DISMISS: u32 = WAKE + 1;
const LAYOUT: u32 = WAKE + 2;
const TICK: usize = 1;

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_CLOSE {
            let _ = PostMessageW(Some(hwnd), DISMISS, WPARAM(0), LPARAM(0));
            return LRESULT(0);
        }
        if matches!(msg, WM_DPICHANGED | WM_DISPLAYCHANGE | WM_SETTINGCHANGE) {
            let _ = PostMessageW(Some(hwnd), LAYOUT, WPARAM(0), LPARAM(0));
        }
        DefWindowProcW(hwnd, msg, w, l)
    }
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { OleUninitialize() };
    }
}

struct Host(HWND);
impl Host {
    fn create() -> Result<Self> {
        unsafe {
            let module = HINSTANCE(GetModuleHandleW(None)?.0);
            let cls = WNDCLASSW {
                hInstance: module,
                lpszClassName: CLASS,
                lpfnWndProc: Some(procedure),
                style: CS_DBLCLKS,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                ..Default::default()
            };
            if RegisterClassW(&cls) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return Err(Error::from_thread());
            }
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TOPMOST,
                CLASS,
                w!("Lunokray"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(module),
                None,
            )
            .map(Self)
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

pub(super) fn run(
    state: &Shared,
    owner: Weak<Inner>,
    rx: Receiver<Command>,
    addr: &AtomicIsize,
) -> Result<()> {
    unsafe {
        OleInitialize(None)?;
    }
    let _sta = Apartment;
    let host = Host::create()?;
    let hwnd = host.0;
    let mut popup = Popup {
        state,
        hwnd,
        zone: DropZone::attach(hwnd, owner),
        panel: Panel::default(),
        bucket: Bucket::default(),
        style: *lock(&state.style),
        language: i18n::language(),
        anchor: RECT::default(),
        canvas: None,
        notice_since: Instant::now(),
        pressed_at: (0, 0),
        wheel: 0,
        open: false,
        dirty: false,
    };
    addr.store(hwnd.0 as isize, Ordering::Release);
    let mut msg = MSG::default();
    'pump: loop {
        while let Ok(command) = rx.try_recv() {
            match command {
                Command::Show(anchor) => popup.show(anchor),
                Command::Toggle(_) if popup.open => popup.hide(),
                Command::Toggle(anchor) => popup.show(anchor),
                Command::Hide => popup.hide(),
                Command::Refresh => popup.sync(),
                Command::Stop => break 'pump,
            }
        }
        if popup.open && popup.dirty && popup.paint().is_err() {
            // Never leave an invisible input surface over the user's work.
            popup.hide();
        }
        if unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 <= 0 {
            break;
        }
        if msg.hwnd == hwnd && popup.dispatch(&msg) {
            continue;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    addr.store(0, Ordering::Release);
    popup.hide();
    // Revocation and COM destruction must happen while HWND and STA are alive.
    drop(popup);
    Ok(())
}

struct Popup<'a> {
    state: &'a Shared,
    hwnd: HWND,
    zone: Option<DropZone>,
    panel: Panel,
    bucket: Bucket,
    style: MenuStyle,
    language: Language,
    anchor: RECT,
    canvas: Option<Canvas>,
    notice_since: Instant,
    pressed_at: (i32, i32),
    wheel: i32,
    open: bool,
    dirty: bool,
}

impl Popup<'_> {
    fn show(&mut self, anchor: RECT) {
        self.anchor = anchor;
        self.open = true;
        self.panel.hot = None;
        self.panel.confirm = false;
        self.release();
        self.sync();
        if self.zone.is_none() {
            self.notify(Notice::DropUnavailable);
        }
        self.dirty = true;
        self.paint().unwrap_or_else(|_| self.hide());
        if self.open {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOW);
                let _ = SetForegroundWindow(self.hwnd);
                SetTimer(Some(self.hwnd), TICK, 80, None);
            }
            self.state.visible.store(true, Ordering::Release);
        }
    }

    fn hide(&mut self) {
        if !self.open {
            return;
        }
        self.state.visible.store(false, Ordering::Release);
        self.open = false;
        self.release();
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TICK);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        self.canvas = None;
        self.bucket = Bucket::default();
        self.panel = Panel::default();
        self.wheel = 0;
    }

    fn release(&mut self) {
        self.panel.held = None;
        unsafe {
            if GetCapture() == self.hwnd {
                let _ = ReleaseCapture();
            }
        }
    }

    fn sync(&mut self) {
        if !self.open {
            return;
        }
        let mut next = {
            let mut model = lock(&self.state.bucket);
            let snapshot = model.clone();
            model.notice = None;
            snapshot
        };
        let changed = !Arc::ptr_eq(&next.paths, &self.bucket.paths);
        if changed {
            self.release();
            self.panel.hot = None;
            self.panel.confirm = false;
            self.panel.focus = match next.notice {
                Some(Notice::Added(n)) => next.paths.len().saturating_sub(n),
                _ => self.panel.focus.min(next.paths.len().saturating_sub(1)),
            };
        }
        if next.notice.is_some() {
            self.notice_since = Instant::now();
        } else if !changed {
            next.notice = self.bucket.notice;
        }
        self.bucket = next;
        self.style = *lock(&self.state.style);
        self.dirty = true;
    }

    fn notify(&mut self, notice: Notice) {
        self.bucket.notice = Some(notice);
        self.notice_since = Instant::now();
        self.dirty = true;
    }

    fn paint(&mut self) -> Result<()> {
        self.dirty = false;
        let area = Geometry::locate(self.anchor, self.style, self.bucket.paths.len())
            .ok_or_else(Error::from_thread)?;
        if self.canvas.as_ref().map(Canvas::geometry) != Some(area) {
            self.canvas = Some(Canvas::new(area)?);
        }
        if let Some(canvas) = self.canvas.as_mut() {
            canvas.draw(self.hwnd, &self.panel, &self.bucket, self.style)?;
        }
        Ok(())
    }

    fn tick(&mut self) {
        let over = self.zone.as_ref().is_some_and(DropZone::hovered);
        if self.panel.dropping != over {
            self.panel.dropping = over;
            self.dirty = true;
        }
        if self.bucket.notice.is_some() && self.notice_since.elapsed() >= Duration::from_secs(3) {
            self.bucket.notice = None;
            self.dirty = true;
        }
        if self.language != i18n::language() {
            self.language = i18n::language();
            self.dirty = true;
        }
        if self.panel.held.is_some() && unsafe { GetCapture() } != self.hwnd {
            self.panel.held = None;
            self.dirty = true;
        }
        if self.panel.hot.is_some()
            && self.panel.held.is_none()
            && let Some(canvas) = &self.canvas
        {
            let area = canvas.geometry();
            let mut pt = windows::Win32::Foundation::POINT::default();
            if unsafe { GetCursorPos(&mut pt) }.is_ok()
                && canvas.hit(pt.x - area.left, pt.y - area.top).is_none()
            {
                self.panel.hot = None;
                self.dirty = true;
            }
        }
    }

    fn dispatch(&mut self, msg: &MSG) -> bool {
        if msg.message == WAKE {
            return true;
        }
        if !self.open {
            return false;
        }
        let x = msg.lParam.0 as i16 as i32;
        let y = (msg.lParam.0 >> 16) as i16 as i32;
        match msg.message {
            DISMISS => self.hide(),
            LAYOUT => self.dirty = true,
            WM_TIMER if msg.wParam.0 == TICK => self.tick(),
            WM_KEYDOWN => self.key(VIRTUAL_KEY(msg.wParam.0 as u16)),
            WM_MOUSEMOVE => self.motion(x, y, msg.wParam.0 as u32 & MK_LBUTTON.0 != 0),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let target = self.hit(x, y);
                self.release();
                self.panel.hot = target;
                self.dirty = true;
                if msg.message == WM_LBUTTONDBLCLK {
                    if let Some(Hit::Item(idx)) = target {
                        self.activate(Hit::Reveal(idx));
                    }
                } else if let Some(hit) = target {
                    if let Hit::Item(idx) = hit {
                        self.panel.focus = idx;
                    }
                    self.pressed_at = (x, y);
                    self.panel.held = Some(hit);
                    unsafe {
                        SetCapture(self.hwnd);
                    }
                }
            }
            WM_LBUTTONUP => {
                let held = self.panel.held;
                let captured = unsafe { GetCapture() } == self.hwnd;
                self.release();
                self.dirty = true;
                if captured
                    && let Some(target) = held
                    && self.hit(x, y) == Some(target)
                {
                    self.activate(target);
                }
            }
            WM_RBUTTONDOWN | WM_CANCELMODE => {
                self.release();
                self.panel.confirm = false;
                self.dirty = true;
            }
            WM_MOUSEWHEEL => {
                self.wheel += (msg.wParam.0 >> 16) as i16 as i32;
                let pages = self.wheel / 120;
                self.wheel %= 120;
                if pages != 0 {
                    self.page(-pages);
                }
            }
            _ => return false,
        }
        true
    }

    fn key(&mut self, key: VIRTUAL_KEY) {
        let focused = self.panel.focus;
        match key {
            VK_ESCAPE if self.panel.confirm => self.activate(Hit::Cancel),
            VK_ESCAPE => self.hide(),
            VK_UP => self.focus(focused.saturating_sub(1)),
            VK_DOWN => self.focus(focused + 1),
            VK_LEFT | VK_PRIOR => self.page(-1),
            VK_RIGHT | VK_NEXT => self.page(1),
            VK_HOME => self.focus(0),
            VK_END => self.focus(self.bucket.paths.len().saturating_sub(1)),
            VK_DELETE => self.activate(Hit::Remove(focused)),
            VK_RETURN => self.activate(Hit::Reveal(focused)),
            VK_C if unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0 => self.activate(Hit::Copy),
            _ => {}
        }
    }

    fn focus(&mut self, index: usize) {
        self.release();
        self.panel.focus = index.min(self.bucket.paths.len().saturating_sub(1));
        self.panel.confirm = false;
        self.panel.hot = None;
        self.dirty = true;
    }

    fn page(&mut self, delta: i32) {
        let page = self.panel.focus / PAGE;
        let last = self.bucket.paths.len().saturating_sub(1) / PAGE;
        let next = page.saturating_add_signed(delta as isize).min(last);
        if next != page {
            self.focus(next * PAGE);
        }
    }

    fn hit(&self, x: i32, y: i32) -> Option<Hit> {
        self.canvas.as_ref().and_then(|canvas| canvas.hit(x, y))
    }

    fn motion(&mut self, x: i32, y: i32, left: bool) {
        let hit = self.hit(x, y);
        if self.panel.hot != hit {
            self.panel.hot = hit;
            self.dirty = true;
        }
        let Some(held) = self.panel.held else { return };
        if !left || unsafe { GetCapture() } != self.hwnd {
            self.release();
            self.dirty = true;
            return;
        }
        if !matches!(held, Hit::Item(_) | Hit::DragAll) {
            return;
        }
        let scale = self.canvas.as_ref().map_or(1., |c| c.geometry().scale);
        let dpi = (scale * 96.).round() as u32;
        let dx = unsafe { GetSystemMetricsForDpi(SM_CXDRAG, dpi) }.max(4);
        let dy = unsafe { GetSystemMetricsForDpi(SM_CYDRAG, dpi) }.max(4);
        if (x - self.pressed_at.0).abs() < dx && (y - self.pressed_at.1).abs() < dy {
            return;
        }
        self.release();
        self.panel.hot = None;
        self.panel.confirm = false;
        self.dirty = true;
        let paths = self.bucket.paths.clone();
        let selection = match held {
            Hit::Item(idx) => paths.get(idx).map(std::slice::from_ref).unwrap_or_default(),
            _ => paths.as_slice(),
        };
        // DoDragDrop runs its own nested pump. The Arc snapshot protects the
        // exact user selection if another display adds files meanwhile.
        transfer::drag(self.state, selection);
    }

    fn activate(&mut self, hit: Hit) {
        self.dirty = true;
        let armed = self.panel.confirm;
        self.panel.confirm = false;
        match hit {
            Hit::Close => self.hide(),
            Hit::Add => match files::choose(self.hwnd) {
                Ok(Some(files)) => {
                    lock(&self.state.bucket).add(files);
                    self.sync();
                }
                Ok(None) => {}
                Err(error) => self.notify(error),
            },
            Hit::Prev => self.page(-1),
            Hit::Next => self.page(1),
            Hit::Item(idx) => self.focus(idx),
            Hit::DragAll => self.bucket.notice = None,
            Hit::Clear => self.panel.confirm = true,
            Hit::Cancel => {}
            Hit::Confirm => {
                if armed {
                    lock(&self.state.bucket).clear_snapshot(&self.bucket.paths);
                    self.sync();
                }
            }
            Hit::Remove(idx) => {
                if let Some(path) = self.bucket.paths.get(idx) {
                    lock(&self.state.bucket).remove(path);
                    self.sync();
                }
            }
            Hit::Reveal(idx) => {
                if let Some(path) = self.bucket.paths.get(idx)
                    && !files::reveal(path)
                {
                    self.notify(Notice::RevealFailed);
                }
            }
            Hit::Copy => {
                let n = self.bucket.paths.len();
                if n > 0 {
                    self.notify(if payload::copy(self.hwnd, &self.bucket.paths) {
                        Notice::Copied(n)
                    } else {
                        Notice::ClipboardBusy
                    });
                }
            }
        }
    }
}
