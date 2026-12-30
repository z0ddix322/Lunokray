//! Optional Space preview for the active File Explorer list or desktop.
//! The listener never waits for a file, COM or a paint. A dedicated STA
//! resolves selections and reads one item at a time for a non-activating UI.
#[cfg(feature = "review")]
mod check;
#[cfg(feature = "review")]
pub(crate) use check::check_folder;
mod content;
mod input;
mod picture;
mod scene;
mod selection;

use crate::{
    i18n::{self, Language},
    panel_color::MenuStyle,
};
use content::Card;
use input::Target;
use scene::Frame;
#[cfg(feature = "review")]
pub(crate) use scene::preview;
use selection::Selection;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{
            AtomicBool, AtomicU32, AtomicUsize,
            Ordering::{AcqRel, Acquire, Release},
        },
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::*,
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
            LibraryLoader::GetModuleHandleW,
            Threading::GetCurrentThreadId,
        },
        UI::WindowsAndMessaging::*,
    },
    core::{PCWSTR, w},
};

const CLASS: PCWSTR = w!("Lunokray.FilePreview.1");
const TOGGLE: u32 = WM_APP + 10;
const DISMISS: u32 = WM_APP + 11;
const FOLLOW: u32 = WM_APP + 12;
const UPDATE: u32 = WM_APP + 13;
const STYLE: u32 = WM_APP + 14;
const TIMER: usize = 1;
const FOLLOW_DELAY: Duration = Duration::from_millis(220);
const LIMIT: Duration = Duration::from_secs(3);

struct Shared {
    running: AtomicBool,
    ready: AtomicBool,
    active: AtomicUsize,
    visible: AtomicBool,
    listener: AtomicU32,
    ui: AtomicU32,
    style: Mutex<(MenuStyle, Language)>,
}
impl Shared {
    fn post(&self, msg: u32, w: usize, l: isize) -> bool {
        let id = self.ui.load(Acquire);
        id != 0
            && self.running.load(Acquire)
            && unsafe { PostThreadMessageW(id, msg, WPARAM(w), LPARAM(l)) }.is_ok()
    }
    fn stop(&self) {
        if self.running.swap(false, AcqRel) {
            for id in [&self.listener, &self.ui] {
                let thread = id.load(Acquire);
                if thread != 0 {
                    unsafe {
                        let _ = PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0));
                    }
                }
            }
        }
    }
}

pub(crate) struct FilePreview(Arc<Shared>);
impl FilePreview {
    pub(crate) fn start(style: MenuStyle) -> Self {
        let controller = Self(Arc::new(Shared {
            running: AtomicBool::new(true),
            ready: AtomicBool::new(false),
            active: AtomicUsize::new(0),
            visible: AtomicBool::new(false),
            listener: AtomicU32::new(0),
            ui: AtomicU32::new(0),
            style: Mutex::new((style, i18n::language())),
        }));
        let state = controller.0.clone();
        if thread::Builder::new()
            .name("File preview".into())
            .spawn(move || {
                run(&state);
                state.ui.store(0, Release);
                state.stop();
            })
            .is_err()
        {
            controller.0.stop();
        }
        controller
    }
    pub(crate) fn ready(&self) -> bool {
        self.0.running.load(Acquire) && self.0.ready.load(Acquire)
    }
    pub(crate) fn visible(&self) -> bool {
        self.ready() && self.0.visible.load(Acquire)
    }
    pub(crate) fn set_style(&self, style: MenuStyle) {
        let now = (style, i18n::language());
        let mut current = self.0.style.lock().unwrap_or_else(|p| p.into_inner());
        if *current != now {
            *current = now;
            drop(current);
            if self.0.active.load(Acquire) != 0 {
                self.0.post(STYLE, 0, 0);
            }
        }
    }
}
impl Drop for FilePreview {
    fn drop(&mut self) {
        self.0.stop();
    }
}

struct Request {
    epoch: u64,
    target: Target,
    previous: Option<Selection>,
}
enum Change {
    Clear,
    Unchanged,
    Show(Selection, Card),
}
struct Reply {
    epoch: u64,
    change: Change,
}

fn reader(shared: Arc<Shared>, rx: Receiver<Request>, tx: SyncSender<Reply>) {
    let Ok(_apartment) = Apartment::open() else {
        shared.stop();
        return;
    };
    let mut hint = 0;
    while let Ok(request) = rx.recv() {
        if !shared.running.load(Acquire) {
            break;
        }
        let change = if shared.active.load(Acquire) == request.target.view
            && Target::focused() == Some(request.target)
        {
            match selection::read(request.target, &mut hint) {
                Some((selected, _)) if Some(&selected) == request.previous.as_ref() => {
                    Change::Unchanged
                }
                Some((selected, item)) if shared.active.load(Acquire) == request.target.view => {
                    let card = content::read(&selected.path, &item);
                    Change::Show(selected, card)
                }
                _ => Change::Clear,
            }
        } else {
            Change::Clear
        };
        if tx
            .send(Reply {
                epoch: request.epoch,
                change,
            })
            .is_err()
            || !shared.post(UPDATE, 0, 0)
        {
            break;
        }
    }
    shared.stop();
}

struct Apartment;
impl Apartment {
    fn open() -> windows::core::Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        }
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe {
            CoUninitialize();
        }
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if crate::pointers::message(hwnd, msg, w, l) {
        return LRESULT(1);
    }
    unsafe {
        match msg {
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_ERASEBKGND => LRESULT(1),
            WM_CLOSE | WM_CANCELMODE | WM_DISPLAYCHANGE | WM_ENDSESSION => {
                let _ = PostThreadMessageW(GetCurrentThreadId(), DISMISS, WPARAM(0), LPARAM(0));
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}
struct Window(HWND);
impl Window {
    fn new() -> Option<Self> {
        unsafe {
            let module = HINSTANCE(GetModuleHandleW(None).ok()?.0);
            let cls = WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: module,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: CLASS,
                ..Default::default()
            };
            if RegisterClassW(&cls) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return None;
            }
            let handle = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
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
            .ok()?;
            Some(Self(handle))
        }
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

struct Session {
    target: Target,
    due: Instant,
    started: Instant,
    frame: Option<Frame>,
    item: Option<(Selection, Card)>,
    offset: usize,
    surface: Option<crate::graphics::Renderer>,
}
struct Host<'a> {
    hwnd: HWND,
    state: &'a Shared,
    session: Option<Session>,
    epoch: u64,
    busy: Option<Instant>,
    requests: SyncSender<Request>,
    replies: Receiver<Reply>,
}
impl Host<'_> {
    fn close(&mut self) {
        self.state.active.store(0, Release);
        self.state.visible.store(false, Release);
        self.session = None;
        self.epoch = self.epoch.wrapping_add(1);
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }
    fn toggle(&mut self, w: WPARAM, l: LPARAM) {
        if self.session.is_some() {
            self.close();
            return;
        }
        let Some(target) = Target::focused() else {
            return;
        };
        if target.frame != w.0 || target.view != l.0 as usize {
            return;
        }
        if unsafe { SetTimer(Some(self.hwnd), TIMER, 50, None) } == 0 {
            return;
        }
        let now = Instant::now();
        self.epoch = self.epoch.wrapping_add(1);
        self.session = Some(Session {
            target,
            due: now,
            started: now,
            frame: None,
            item: None,
            offset: 0,
            surface: None,
        });
        self.state.active.store(target.view, Release);
    }
    fn tick(&mut self) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        let now = Instant::now();
        if Target::focused() != Some(session.target)
            || (session.item.is_none() && now.duration_since(session.started) > LIMIT)
            || self.busy.is_some_and(|t| now.duration_since(t) > LIMIT)
        {
            self.close();
            return;
        }
        if self.busy.is_none() && now >= session.due {
            let previous = session.item.as_ref().map(|(key, _)| key.clone());
            let request = Request {
                target: session.target,
                epoch: self.epoch,
                previous,
            };
            if self.requests.try_send(request).is_err() {
                self.close();
                return;
            }
            self.busy = Some(now);
            session.due = now + FOLLOW_DELAY;
        }
    }
    fn update(&mut self) {
        let Ok(reply) = self.replies.try_recv() else {
            return;
        };
        self.busy = None;
        if reply.epoch != self.epoch {
            return;
        }
        let Some(session) = self.session.as_mut() else {
            return;
        };
        if Target::focused() != Some(session.target) {
            self.close();
            return;
        }
        match reply.change {
            Change::Clear => self.close(),
            Change::Unchanged => {}
            Change::Show(selection, card) => {
                session.item = Some((selection, card));
                session.offset = 0;
                self.paint();
            }
        }
    }
    fn paint(&mut self) {
        if self.draw().is_none() {
            self.close();
        }
    }
    fn draw(&mut self) -> Option<()> {
        let session = self.session.as_mut()?;
        let Some((selection, card)) = session.item.as_ref() else {
            return Some(());
        };
        let style = self.state.style.lock().unwrap_or_else(|p| p.into_inner()).0;
        let frame = Frame::locate(session.target, selection, style)?;
        let renderer = frame
            .paint(style, card, session.offset, session.surface.take())
            .ok()?;
        if !self.state.running.load(Acquire) || Target::focused() != Some(session.target) {
            return None;
        }
        renderer.surface.show(self.hwnd, None).ok()?;
        session.frame = Some(frame);
        if scene::last(card) > 0 {
            session.surface = Some(renderer);
        }
        if !self.state.visible.swap(true, AcqRel) {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
        }
        Some(())
    }
    fn wheel(&mut self, w: WPARAM) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        let Some((_, card)) = session.item.as_ref() else {
            return;
        };
        let direction = (w.0 >> 16) as i16;
        let next = if direction > 0 {
            session.offset.saturating_sub(3)
        } else {
            (session.offset + 3).min(scene::last(card))
        };
        if next != session.offset {
            session.offset = next;
            self.paint();
        }
    }
    fn event(&mut self, msg: &MSG) {
        match msg.message {
            TOGGLE => self.toggle(msg.wParam, msg.lParam),
            DISMISS => self.close(),
            UPDATE => self.update(),
            FOLLOW => {
                if let Some(session) = &mut self.session {
                    self.epoch = self.epoch.wrapping_add(1);
                    session.due = Instant::now();
                }
            }
            STYLE => self.paint(),
            WM_TIMER if msg.hwnd == self.hwnd && msg.wParam.0 == TIMER => self.tick(),
            WM_MOUSEWHEEL if msg.hwnd == self.hwnd => self.wheel(msg.wParam),
            WM_LBUTTONUP if msg.hwnd == self.hwnd => {
                let (x, y) = (
                    msg.lParam.0 as i16 as i32,
                    (msg.lParam.0 >> 16) as i16 as i32,
                );
                if self
                    .session
                    .as_ref()
                    .and_then(|s| s.frame)
                    .is_some_and(|frame| frame.close_hit(x, y))
                {
                    self.close();
                }
            }
            _ => unsafe {
                DispatchMessageW(msg);
            },
        }
    }
}

fn run(shared: &Arc<Shared>) {
    let Ok(_apartment) = Apartment::open() else {
        return;
    };
    let Some(window) = Window::new() else {
        return;
    };
    shared.ui.store(unsafe { GetCurrentThreadId() }, Release);
    let (requests, rx) = sync_channel(1);
    let (tx, replies) = sync_channel(1);
    let worker = shared.clone();
    if thread::Builder::new()
        .name("Preview reader".into())
        .spawn(move || reader(worker, rx, tx))
        .is_err()
    {
        return;
    }
    let listener = shared.clone();
    if thread::Builder::new()
        .name("Preview key".into())
        .spawn(move || input::listen(listener))
        .is_err()
    {
        return;
    }
    let mut host = Host {
        hwnd: window.0,
        state: shared,
        session: None,
        epoch: 0,
        busy: None,
        requests,
        replies,
    };
    let mut msg = MSG::default();
    while shared.running.load(Acquire) && unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
        host.event(&msg);
    }
    host.close();
}
