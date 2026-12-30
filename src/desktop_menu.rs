//! Optional context menu for the Windows desktop. The input thread claims an
//! entire desktop click and asks for a Shell selection only after release.
//! The menu STA owns every Shell object and the layered window. Preview creates
//! neither a listener, a window, nor a real selection.
#[cfg(feature = "review")]
mod fixture;
#[cfg(feature = "review")]
mod folder_fixture;
mod health;
mod input;
mod model;
mod motion;
mod popup;
mod scene;
mod shell_view;

use crate::{panel_color::MenuStyle, shelf::Shelf};
use health::Fallback;
use input::{Event, Gesture};
#[cfg(feature = "review")]
pub(crate) use popup::check_private_popup;
use popup::{Closing, Decision, Popup};
use shell_view::{Plan, Resolver};
use std::sync::{
    Arc, Mutex,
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
const DRAG_TIMER: usize = 0x4c44;

// Hide/focus messages from an earlier use of the same HWND must never
// dismiss a new popup that has already replaced it.
thread_local! {
    static SHOWING: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

pub(crate) fn preview(items: bool) -> Result<(u32, u32, Vec<u8>)> {
    scene::preview(items)
}

pub(crate) use motion::set_spring;
pub(crate) use scene::preview_folder;
#[cfg(test)]
pub(crate) use scene::record_samples;
pub(crate) use scene::set_clearance;

#[derive(Default)]
struct Shared {
    style: Mutex<MenuStyle>,
    alive: AtomicBool,
    visible: AtomicBool,
    serial: AtomicU32,
    health: health::Health,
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
    // Per-session totals only. Never record the click location or selection.
    pub(crate) fn counts(&self) -> serde_json::Value {
        self.0.health.counts()
    }
    pub(crate) fn appearance(&self) -> serde_json::Value {
        let style = *self.0.style.lock().unwrap_or_else(|e| e.into_inner());
        serde_json::json!({
            "Source": "apps",
            "Design": style.theme.design,
            "Color": format!("#{:06X}", style.paint.map_or_else(||style.theme.strip_rgb(), |p|p.rgb)),
            "Custom": style.paint.is_some(),
            "CustomTransparency": style.paint.map(|p|p.transparency),
            "Glass": style.glass,
            "Accent": format!("#{:06X}", style.accent & 0x00ff_ffff),
            "Scale": (style.scale * 100.).round() as u32,
            "Radius": style.radius,
        })
    }
    pub(crate) fn ready(&self) -> bool {
        self.0.ready.load(Acquire) && !self.stopped()
    }

    pub(crate) fn stopped(&self) -> bool {
        !self.0.alive.load(Acquire)
    }

    pub(crate) fn start(parent: HWND, style: MenuStyle, shelf: Shelf) -> Option<Self> {
        Self::spawn(parent, false, style, shelf)
    }
    pub(crate) fn set_style(&self, style: MenuStyle) {
        *self.0.style.lock().unwrap_or_else(|e| e.into_inner()) = style;
    }
    fn spawn(parent: HWND, passive: bool, style: MenuStyle, shelf: Shelf) -> Option<Self> {
        if parent.is_invalid() || crate::shell::pid(parent) != std::process::id() {
            return None;
        }
        let shared = Arc::new(Shared {
            passive,
            style: Mutex::new(style),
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
                        run(HWND(host as _), &work, shelf);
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
    let Some(handle) = DesktopMenu::spawn(parent.0, true, MenuStyle::default(), Default::default())
    else {
        return false;
    };
    let state = handle.0.clone();
    let deadline = Instant::now() + Duration::from_secs(15);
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
    let Some((view, list, area)) = resolver.desktop_bounds() else {
        return false;
    };
    input::check_desktop_route(resolver, view, list, area);
    resolver.check_explorer();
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
                    let _ = PostMessageW(
                        Some(h),
                        DISMISS,
                        WPARAM(serial as usize),
                        LPARAM(msg as isize),
                    );
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(h, msg, w, l),
        }
    }
}
struct Host(HWND);
fn host_styles(outgoing: bool) -> (WINDOW_EX_STYLE, WINDOW_STYLE) {
    let style = WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TOPMOST;
    if outgoing {
        (
            style | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
            WS_POPUP | WS_DISABLED,
        )
    } else {
        (style, WS_POPUP)
    }
}
impl Host {
    fn new() -> Option<Self> {
        Self::create(false)
    }
    fn create(outgoing: bool) -> Option<Self> {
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
            let (extra, style) = host_styles(outgoing);
            let h = CreateWindowExW(
                extra,
                CLASS,
                w!("Lunokray"),
                style,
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
    point: POINT,
    plan: Plan,
    popup: Popup,
}
struct Worker<'a> {
    hwnd: HWND,
    parent: HWND,
    resolver: Resolver,
    shelf: Shelf,
    shared: &'a Arc<Shared>,
    drag: Option<(input::Drag, Plan)>,
    session: Option<Session>,
    outgoing: Option<Closing>,
    spare: Option<crate::graphics::Renderer>,
    events: Receiver<Event>,
}
impl Worker<'_> {
    fn cancel_exit(&mut self) {
        if let Some(exit) = self.outgoing.take() {
            self.spare = Some(exit.recycle());
        }
    }
    fn detach(&mut self) -> Option<Session> {
        SHOWING.set(None);
        if self.shared.visible.swap(false, AcqRel) {
            Popup::hide(self.hwnd);
        }
        self.session.take()
    }
    fn dismiss(&mut self) {
        if let Some(session) = self.detach() {
            self.outgoing = session
                .popup
                .dismiss(&mut self.spare, self.shared.serial.load(Acquire));
        }
    }
    fn close(&mut self) -> Option<Plan> {
        // A fresh click or a Shell command gets a clean desktop immediately.
        self.cancel_exit();
        let session = self.detach()?;
        self.spare = Some(session.popup.recycle());
        Some(session.plan)
    }
    fn stop_drag(&mut self) {
        if self.drag.take().is_some() {
            let _ = unsafe { KillTimer(Some(self.hwnd), DRAG_TIMER) };
        }
    }
    fn poll_drag(&mut self) {
        let Some((drag, _)) = self.drag.as_mut() else {
            return;
        };
        let state = drag.poll(self.shared);
        if state == input::DragProgress::Wait {
            return;
        }
        let _ = unsafe { KillTimer(Some(self.hwnd), DRAG_TIMER) };
        let Some((drag, plan)) = self.drag.take() else {
            return;
        };
        if state == input::DragProgress::Ready
            && drag.current(self.shared)
            && plan.still_at_origin(&self.resolver)
        {
            let gesture = drag.gesture(self.shared);
            if gesture.claim() {
                self.present(gesture, plan, drag.at);
            }
        }
    }
    fn receive(&mut self, event: Event) {
        self.stop_drag();
        let gesture = match event {
            Event::Outside => {
                if self.session.as_ref().is_some_and(|s| !s.gesture.active()) {
                    self.dismiss();
                }
                return;
            }
            Event::Drag(drag) => {
                if !drag.current(self.shared) {
                    return;
                }
                self.close();
                if let Some(plan) = self.resolver.drag_source(drag.site, drag.held)
                    && drag.current(self.shared)
                    && unsafe { SetTimer(Some(self.hwnd), DRAG_TIMER, 12, None) } != 0
                {
                    self.shared.health.drag_sources.fetch_add(1, AcqRel);
                    self.drag = Some((drag, plan));
                    self.poll_drag();
                }
                return;
            }
            Event::Show(g) => g,
        };
        if !gesture.claim() {
            return;
        }
        self.close();
        if !gesture.current() {
            return;
        }
        let plan = match self.resolver.prepare(gesture.site, || gesture.current()) {
            Ok(plan) => plan,
            Err(reason) => {
                gesture.fallback(reason);
                return;
            }
        };
        let point = plan.site.point;
        self.present(gesture, plan, point);
    }
    fn present(&mut self, gesture: Gesture, plan: Plan, point: POINT) {
        if !gesture.current() {
            return;
        }
        let style = *self.shared.style.lock().unwrap_or_else(|e| e.into_inner());
        let Some(mut popup) = Popup::styled(plan.target, point, &mut self.spare, style) else {
            gesture.fallback(Fallback::Render);
            return;
        };
        let selected = gesture.current() && plan.still_selected();
        if !selected || !gesture.current() {
            self.spare = Some(popup.recycle());
            gesture.fallback(Fallback::Stale);
            return;
        }
        SHOWING.set(Some(gesture.serial));
        let shown = popup.show(self.hwnd);
        if !shown || !gesture.finish() {
            SHOWING.set(None);
            Popup::hide(self.hwnd);
            self.spare = Some(popup.recycle());
            if !shown {
                gesture.fallback(Fallback::DisplayMenu);
            }
            return;
        }
        self.shared.visible.store(true, Release);
        // A second press can land between finish() and publishing visibility.
        // In that case the listener already cancelled the first request.
        if !gesture.active() {
            self.detach();
            self.spare = Some(popup.recycle());
            return;
        }
        if matches!(plan.target, model::Target::Selected(_)) {
            self.shared.health.file_menus.fetch_add(1, AcqRel);
        }
        if gesture.from_drag {
            self.shared.health.drag_shown.fetch_add(1, AcqRel);
        }
        self.shared.health.shown.fetch_add(1, AcqRel);
        self.session = Some(Session {
            gesture,
            point,
            plan,
            popup,
        });
    }
    fn dispatch(&mut self, msg: &MSG) {
        if msg.hwnd == self.hwnd && msg.message == WM_TIMER && msg.wParam.0 == DRAG_TIMER {
            self.poll_drag();
            return;
        }
        if let Some(exit) = &self.outgoing
            && msg.hwnd == exit.hwnd()
            && matches!(
                msg.message,
                WM_TIMER | WM_CLOSE | WM_DISPLAYCHANGE | WM_ENDSESSION
            )
        {
            if !exit.tick(msg, self.shared.serial.load(Acquire)) {
                self.cancel_exit();
            }
            return;
        }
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
                self.dismiss();
                return;
            }
            if msg.message == DISMISS {
                if SHOWING.get() == Some(msg.wParam.0 as u32) {
                    if msg.lParam.0 == WM_KILLFOCUS as isize {
                        self.dismiss();
                    } else {
                        self.close();
                    }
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
                if let Some(Decision::Invoke(sub, action)) = decision {
                    let gesture = s.gesture.clone();
                    let point = s.point;
                    if let Some(plan) = self.close()
                        && gesture.active()
                        && crate::shell::pid(self.parent) == std::process::id()
                    {
                        plan.execute(self.parent, sub, action, &self.shelf, &gesture, point);
                    }
                } else if decision == Some(Decision::Close) {
                    self.dismiss();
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
fn run(parent: HWND, shared: &Arc<Shared>, shelf: Shelf) {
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
        shelf,
        shared,
        drag: None,
        session: None,
        outgoing: None,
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
    worker.stop_drag();
    worker.close();
}
