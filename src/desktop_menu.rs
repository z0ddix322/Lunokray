//! Optional context menu for the Windows desktop. The input thread claims an
//! entire physical click and asks for a Shell selection only after release.
//! The menu STA owns every Shell object and the layered window. Preview creates
//! neither a listener, a window, nor a real selection.
mod input;
mod model;
mod popup;
mod scene;
mod shell_view;

use input::{Event, Gesture};
#[cfg(feature = "review")]
pub(crate) use popup::check_private_popup;
use popup::{Decision, Popup};
use shell_view::{Plan, Resolver};
use std::sync::{
    Arc,
    atomic::{
        AtomicBool, AtomicU32,
        Ordering::{AcqRel, Acquire, Release},
    },
    mpsc::{Receiver, sync_channel},
};
use windows::{
    Win32::{
        Foundation::*,
        System::{
            LibraryLoader::GetModuleHandleW,
            Ole::{OleInitialize, OleUninitialize},
            Threading::GetCurrentThreadId,
        },
        UI::{Controls::WM_MOUSELEAVE, WindowsAndMessaging::*},
    },
    core::{PCWSTR, Result, w},
};

const CLASS: PCWSTR = w!("Lunokray.DesktopMenu.1");
const WAKE: u32 = WM_APP + 47;
const DISMISS: u32 = WM_APP + 48;

// Hide/focus messages from an earlier use of the same HWND must never
// dismiss a new popup that has already replaced it.
thread_local! {
    static SHOWING: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

pub(crate) fn preview(items: bool) -> Result<(u32, u32, Vec<u8>)> {
    scene::preview(items)
}

#[cfg(test)]
pub(crate) use scene::record_samples;
pub(crate) use scene::set_clearance;

#[derive(Default)]
struct Shared {
    alive: AtomicBool,
    visible: AtomicBool,
    serial: AtomicU32,
    passive: bool,
    ready: AtomicBool,
    worker: AtomicU32,
    listener: AtomicU32,
}
impl Shared {
    fn stop(&self) {
        if self.alive.swap(false, AcqRel) {
            for thread in [&self.listener, &self.worker] {
                let id = thread.load(Acquire);
                if id != 0 {
                    unsafe {
                        let _ = PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0));
                    }
                }
            }
        }
    }
}
pub(crate) struct DesktopMenu(Arc<Shared>);
impl DesktopMenu {
    pub(crate) fn ready(&self) -> bool {
        self.0.ready.load(Acquire) && !self.stopped()
    }

    pub(crate) fn stopped(&self) -> bool {
        !self.0.alive.load(Acquire)
    }

    pub(crate) fn start(parent: HWND) -> Option<Self> {
        Self::spawn(parent, false)
    }
    fn spawn(parent: HWND, passive: bool) -> Option<Self> {
        if parent.is_invalid() || crate::shell::pid(parent) != std::process::id() {
            return None;
        }
        let shared = Arc::new(Shared {
            passive,
            ..Shared::default()
        });
        shared.alive.store(true, Release);
        let work = shared.clone();
        let host = parent.0 as isize;
        std::thread::Builder::new()
            .name("Desktop menu".into())
            .spawn(move || {
                unsafe {
                    if OleInitialize(None).is_ok() {
                        run(HWND(host as _), &work);
                        OleUninitialize();
                    }
                }
                work.worker.store(0, Release);
                work.stop();
            })
            .ok()?;
        Some(Self(shared))
    }
}
/// Exercise startup, geometry and shutdown. The listener has no event sink in
/// this mode. Nothing is selected, shown, clicked, sent to Explorer or saved.
#[cfg(feature = "review")]
pub(crate) fn probe() -> bool {
    use std::time::{Duration, Instant};
    let Some(parent) = Host::new() else {
        return false;
    };
    let Some(handle) = DesktopMenu::spawn(parent.0, true) else {
        return false;
    };
    let state = handle.0.clone();
    let deadline = Instant::now() + Duration::from_secs(5);
    while state.alive.load(Acquire) && !state.ready.load(Acquire) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(2));
    }
    let ready = handle.ready() && !state.visible.load(Acquire);
    drop(handle);
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        if state.worker.load(Acquire) == 0 && state.listener.load(Acquire) == 0 {
            return ready;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    false
}

#[cfg(feature = "review")]
fn valid_geometry(resolver: &Resolver) -> bool {
    let Some(area) = resolver.desktop_bounds() else {
        return false;
    };
    let mut matched = false;
    for screen in crate::shell::Screen::all() {
        let l = screen.left.max(area.left);
        let r = (screen.left + screen.width).min(area.right);
        let t = screen.top.max(area.top);
        let b = (screen.top + screen.height).min(area.bottom);
        if l >= r || t >= b {
            continue;
        }
        // Pure layout at the corners of each actual monitor intersection.
        // Deliberately never ask what is displayed at those coordinates.
        for point in [POINT { x: l, y: t }, POINT { x: r - 1, y: b - 1 }] {
            let mut menu = scene::Panel::new(model::Target::Background(Default::default()), None);
            let Some(rect) = scene::Bounds::locate(point, &mut menu) else {
                continue;
            };
            if rect.origin.x < screen.left
                || rect.origin.y < screen.top
                || rect.origin.x + rect.width > screen.left + screen.width
                || rect.origin.y + rect.height > screen.top + screen.height
            {
                return false;
            }
            matched = true;
        }
    }
    matched
}
impl Drop for DesktopMenu {
    fn drop(&mut self) {
        // Disarm synchronously. A slow external Shell provider must not block
        // the main taskbar thread while its apartment finishes shutting down.
        self.0.stop();
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if crate::pointers::message(h, msg, w, l) {
        return LRESULT(1);
    }
    unsafe {
        match msg {
            WM_ERASEBKGND => LRESULT(1),
            WM_CLOSE | WM_CANCELMODE | WM_DISPLAYCHANGE | WM_ENDSESSION | WM_KILLFOCUS => {
                if let Some(serial) = SHOWING.get() {
                    let _ = PostMessageW(Some(h), DISMISS, WPARAM(serial as usize), LPARAM(0));
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(h, msg, w, l),
        }
    }
}
struct Host(HWND);
impl Host {
    fn new() -> Option<Self> {
        unsafe {
            let module = HINSTANCE(GetModuleHandleW(None).ok()?.0);
            let cls = WNDCLASSW {
                lpfnWndProc: Some(proc),
                lpszClassName: CLASS,
                hInstance: module,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                ..Default::default()
            };
            if RegisterClassW(&cls) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return None;
            }
            let h = CreateWindowExW(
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
            .ok()?;
            Some(Self(h))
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

struct Session {
    gesture: Gesture,
    plan: Plan,
    popup: Popup,
}
struct Worker<'a> {
    hwnd: HWND,
    parent: HWND,
    resolver: Resolver,
    shared: &'a Shared,
    session: Option<Session>,
    spare: Option<crate::graphics::Renderer>,
    events: Receiver<Event>,
}
impl Worker<'_> {
    fn close(&mut self) -> Option<Plan> {
        SHOWING.set(None);
        if self.shared.visible.swap(false, AcqRel) {
            Popup::hide(self.hwnd);
        }
        let session = self.session.take()?;
        self.spare = Some(session.popup.recycle());
        Some(session.plan)
    }
    fn receive(&mut self, event: Event) {
        let Event::Show(gesture) = event else {
            if self.session.as_ref().is_some_and(|s| !s.gesture.active()) {
                self.close();
            }
            return;
        };
        if !gesture.claim() {
            return;
        }
        self.close();
        if !gesture.current() {
            return;
        }
        let Some(plan) = self.resolver.prepare(gesture.site, || gesture.current()) else {
            gesture.fallback();
            return;
        };
        if !gesture.current() {
            return;
        }
        let Some(mut popup) = Popup::prepare(plan.target, plan.site.point, &mut self.spare) else {
            gesture.fallback();
            return;
        };
        let selected = gesture.current() && plan.still_selected();
        if !selected || !gesture.current() {
            self.spare = Some(popup.recycle());
            gesture.fallback();
            return;
        }
        SHOWING.set(Some(gesture.serial));
        let shown = popup.show(self.hwnd);
        if !shown || !gesture.finish() {
            SHOWING.set(None);
            Popup::hide(self.hwnd);
            self.spare = Some(popup.recycle());
            if !shown {
                gesture.fallback();
            }
            return;
        }
        self.shared.visible.store(true, Release);
        self.session = Some(Session {
            gesture,
            plan,
            popup,
        });
    }
    fn dispatch(&mut self, msg: &MSG) {
        if msg.hwnd.is_invalid() && msg.message == WAKE {
            while self.shared.alive.load(Acquire)
                && let Ok(event) = self.events.try_recv()
            {
                self.receive(event);
            }
            return;
        }
        if msg.hwnd == self.hwnd && self.shared.visible.load(Acquire) {
            if self.session.as_ref().is_some_and(|s| !s.gesture.active()) {
                self.close();
                return;
            }
            if msg.message == DISMISS {
                if SHOWING.get() == Some(msg.wParam.0 as u32) {
                    self.close();
                }
                return;
            }
            if matches!(
                msg.message,
                WM_MOUSEMOVE
                    | WM_MOUSELEAVE
                    | WM_LBUTTONDOWN
                    | WM_LBUTTONUP
                    | WM_RBUTTONDOWN
                    | WM_RBUTTONUP
                    | WM_MBUTTONDOWN
                    | WM_MBUTTONUP
                    | WM_TIMER
                    | WM_KEYDOWN
                    | WM_SYSKEYDOWN
            ) {
                let Some(s) = self.session.as_mut() else {
                    return;
                };
                let decision = s.popup.handle(msg, s.plan.site.root());
                if let Some(d) = decision {
                    let gesture = s.gesture.clone();
                    if let Some(plan) = self.close()
                        && let Decision::Invoke(sub, action) = d
                        && gesture.active()
                        && crate::shell::pid(self.parent) == std::process::id()
                    {
                        plan.execute(self.parent, sub, action);
                    }
                } else if !s.popup.refresh(msg) {
                    // Once the custom menu appeared, a later paint failure
                    // must not open another context menu behind it.
                    self.close();
                }
                return;
            }
        }
        unsafe {
            let _ = TranslateMessage(msg);
            let _ = DispatchMessageW(msg);
        }
    }
}
fn run(parent: HWND, shared: &Arc<Shared>) {
    if !shared.passive {
        crate::pointers::follow_panel(parent);
    }
    let Some(host) = Host::new() else {
        return;
    };
    let Some(resolver) = Resolver::new() else {
        return;
    };
    let spare = Popup::warm();
    #[cfg(feature = "review")]
    if shared.passive && (spare.is_none() || !valid_geometry(&resolver)) {
        return;
    }
    let (sender, events) = sync_channel(12);
    shared
        .worker
        .store(unsafe { GetCurrentThreadId() }, Release);
    if !shared.alive.load(Acquire) || !input::start(host.0, sender, shared.clone()) {
        return;
    }
    let mut worker = Worker {
        hwnd: host.0,
        parent,
        resolver,
        shared,
        session: None,
        spare,
        events,
    };
    let mut msg = MSG::default();
    while shared.alive.load(Acquire) && unsafe { GetMessageW(&mut msg, None, 0, 0).0 } > 0 {
        if !shared.alive.load(Acquire) {
            break;
        }
        worker.dispatch(&msg);
    }
    shared.stop();
    worker.close();
}
