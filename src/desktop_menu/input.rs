//! Own both edges of an eligible Shell click or neither.
//! Never wait for Explorer, COM, a lock or drawing inside the hook.
use super::{
    Shared, WAKE,
    health::{Delivery, Fallback},
};
use crate::shell;
use std::{
    cell::{Cell, RefCell},
    mem::size_of,
    sync::{
        Arc,
        atomic::{
            AtomicU8,
            Ordering::{AcqRel, Acquire, Relaxed, Release},
        },
        mpsc::SyncSender,
    },
    thread,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
    UI::{
        HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
        Input::KeyboardAndMouse::*,
        WindowsAndMessaging::*,
    },
};

mod drag;
pub(super) use drag::{Drag, Progress as DragProgress};

#[derive(Clone, Copy, Debug)]
pub(super) struct Site {
    pub point: POINT,
    list: isize,
    view: isize,
    root: isize,
    pub pid: u32,
    explorer: bool,
}

impl Site {
    pub fn explorer(self) -> bool {
        self.explorer
    }
    pub fn list(self) -> HWND {
        HWND(self.list as _)
    }
    pub fn view(self) -> HWND {
        HWND(self.view as _)
    }
    pub fn root(self) -> HWND {
        HWND(self.root as _)
    }
    pub(super) fn at(point: POINT) -> Option<Self> {
        Self::from_window(point, unsafe { WindowFromPoint(point) })
    }
    pub(super) fn from_window(point: POINT, list: HWND) -> Option<Self> {
        unsafe {
            if list.is_invalid() {
                return None;
            }
            let class = shell::class(list);
            if !matches!(class.as_str(), "SysListView32" | "DirectUIHWND") {
                return None;
            }
            let root = GetAncestor(list, GA_ROOT);
            let pid = shell::pid(root);
            if pid == 0 || shell::pid(list) != pid {
                return None;
            }
            let explorer = match shell::class(root).as_str() {
                "Progman" | "WorkerW"
                    if class == "SysListView32" && pid == shell::pid(GetShellWindow()) =>
                {
                    false
                }
                // On Windows 11 folders may run in a separate Explorer process.
                // Before using the view, the STA also verifies it with IShellWindows.
                "CabinetWClass" => true,
                _ => return None,
            };
            let mut view = GetAncestor(list, GA_PARENT);
            for _ in 0..10 {
                if view.is_invalid() || view == root || shell::pid(view) != pid {
                    return None;
                }
                if shell::class(view) == "SHELLDLL_DefView" {
                    return Some(Self {
                        point,
                        list: list.0 as _,
                        view: view.0 as _,
                        root: root.0 as _,
                        pid,
                        explorer,
                    });
                }
                view = GetAncestor(view, GA_PARENT);
            }
            None
        }
    }
    fn same(self, other: Self) -> bool {
        self.list == other.list
            && self.view == other.view
            && self.root == other.root
            && self.pid == other.pid
            && self.explorer == other.explorer
    }
    pub fn attached(self) -> bool {
        Self::from_window(self.point, self.list()).is_some_and(|s| self.same(s))
    }
    pub fn current(self) -> bool {
        Self::at(self.point).is_some_and(|s| self.same(s))
    }
    pub fn native(self) {
        if !self.current() {
            return;
        }
        let coords = self.point.x as u16 as u32 | ((self.point.y as u16 as u32) << 16);
        unsafe {
            let _ = PostMessageW(
                Some(self.list()),
                WM_CONTEXTMENU,
                WPARAM(self.list as usize),
                LPARAM(coords as isize),
            );
        }
    }
    fn available(self) -> bool {
        let tid = unsafe { GetWindowThreadProcessId(self.list(), None) };
        desktop_idle(tid, foreground_thread, idle_thread)
    }
}
fn foreground_thread() -> Option<u32> {
    let hwnd = unsafe { GetForegroundWindow() };
    (!hwnd.is_invalid()).then(|| unsafe { GetWindowThreadProcessId(hwnd, None) })
}
// Hiding our active menu can leave the foreground slot empty. That is
// different from a failed lookup of a real window. Always check Explorer
// first. Never claim a click during a drag, resize or another menu.
fn desktop_idle(
    tid: u32,
    foreground: impl Fn() -> Option<u32>,
    idle: impl Fn(u32) -> Option<bool>,
) -> bool {
    if tid == 0 || idle(tid) != Some(true) {
        return false;
    }
    for _ in 0..2 {
        let Some(fg) = foreground() else {
            return true;
        };
        if fg == tid {
            return true;
        }
        if fg != 0
            && let Some(free) = idle(fg)
        {
            return free;
        }
        // This window may have disappeared between the two calls.
    }
    false
}
fn thread_info(tid: u32) -> Option<GUITHREADINFO> {
    if tid == 0 {
        return None;
    }
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    unsafe { GetGUIThreadInfo(tid, &mut info) }.ok()?;
    Some(info)
}
fn idle_thread(tid: u32) -> Option<bool> {
    let info = thread_info(tid)?;
    Some(
        info.hwndCapture.is_invalid()
            && info.flags.0
                & (GUI_INMENUMODE.0
                    | GUI_INMOVESIZE.0
                    | GUI_POPUPMENUMODE.0
                    | GUI_SYSTEMMENUMODE.0)
                == 0,
    )
}

fn down(key: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(key.0 as i32) < 0 }
}
// A keyboard modifier changes shortcuts, not which menu owns the click.
// Pointer chords still belong to their drag source until both buttons are up.
fn pointer_chord(pressed: impl Fn(VIRTUAL_KEY) -> bool) -> bool {
    [VK_LBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2]
        .into_iter()
        .any(pressed)
}
pub(super) fn pointer_busy() -> bool {
    pointer_chord(down)
}
// Destructive commands have a stricter guard. In particular a held Shift
// must never turn an ordinary delete confirmation into a permanent delete.
pub(super) fn modified() -> bool {
    pointer_busy()
        || [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN]
            .iter()
            .any(|key| unsafe { GetAsyncKeyState(key.0 as i32) } < 0)
}
const QUEUED: u8 = 0;
const PREPARING: u8 = 1;
const FINISHED: u8 = 2;
const PREPARE_LIMIT: Duration = Duration::from_millis(1250);

/// Posted only after a complete click. A newer press invalidates any
/// outstanding Shell query, including one that has not started yet.
#[derive(Clone)]
pub(super) struct Gesture {
    pub site: Site,
    pub serial: u32,
    shared: Arc<Shared>,
    state: Arc<AtomicU8>,
    released: Instant,
    pub from_drag: bool,
}
impl Gesture {
    fn new(site: Site, shared: &Arc<Shared>) -> Self {
        Self {
            site,
            serial: shared.serial.load(Acquire),
            shared: shared.clone(),
            state: Arc::new(AtomicU8::new(QUEUED)),
            released: Instant::now(),
            from_drag: false,
        }
    }
    pub fn active(&self) -> bool {
        self.shared.alive.load(Acquire) && self.serial == self.shared.serial.load(Acquire)
    }
    pub fn current(&self) -> bool {
        self.active() && self.released.elapsed() < PREPARE_LIMIT
    }
    /// A failed thread wake can race with a previous wake draining the
    /// queue. Exactly one of the listener and the worker may take this item.
    pub fn claim(&self) -> bool {
        self.current()
            && self
                .state
                .compare_exchange(QUEUED, PREPARING, AcqRel, Acquire)
                .is_ok()
    }
    pub fn finish(&self) -> bool {
        self.current()
            && self
                .state
                .compare_exchange(PREPARING, FINISHED, AcqRel, Acquire)
                .is_ok()
    }
    pub fn fallback(&self, reason: Fallback) {
        // Explorer already received the cancellation gesture. Never generate
        // another context menu if its original selection can no longer be used.
        if self.finish() && !self.from_drag && !self.shared.visible.load(Acquire) && self.active() {
            self.shared.health.fallback(reason);
            self.site.native();
        }
    }
}

pub(super) enum Event {
    Show(Gesture),
    Drag(Drag),
    Outside,
}
#[derive(Clone, Copy)]
struct Press {
    site: Site,
    tolerance: (i32, i32),
}
fn moved(a: POINT, b: POINT, tolerance: (i32, i32)) -> bool {
    a.x.abs_diff(b.x) >= tolerance.0.max(1) as u32 || a.y.abs_diff(b.y) >= tolerance.1.max(1) as u32
}

/// Never change who owns an in-flight button. Cancelling an accepted
/// click cancels the command only. Its release still belongs to us.
#[derive(Default)]
enum Pair {
    #[default]
    Native,
    Dismiss,
    Desktop(Press),
}
impl Pair {
    fn owned(&self) -> bool {
        !matches!(self, Self::Native)
    }
    fn cancel(&mut self) {
        if self.owned() {
            *self = Self::Dismiss;
        }
    }
    fn motion(&mut self, point: POINT) {
        if let Self::Desktop(p) = self
            && moved(p.site.point, point, p.tolerance)
        {
            self.cancel();
        }
    }
    fn release(
        &mut self,
        point: POINT,
        still_valid: impl FnOnce(Site) -> bool,
    ) -> (bool, Option<Site>) {
        self.motion(point);
        match std::mem::take(self) {
            Self::Native => (false, None),
            Self::Dismiss => (true, None),
            Self::Desktop(p) => (true, still_valid(p.site).then_some(p.site)),
        }
    }
}

// A touchpad or a mouse driver can provide a translated right click.
// Match both edges by origin. An unrelated release must not steal a
// physical press, and events from a lower integrity level always pass.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Hardware,
    Translated,
}
impl Source {
    fn for_event(flags: u32) -> Option<Self> {
        if flags & LLMHF_LOWER_IL_INJECTED != 0 {
            None
        } else if flags & LLMHF_INJECTED != 0 {
            Some(Self::Translated)
        } else {
            Some(Self::Hardware)
        }
    }
}

// A driver and a physical device can interleave edges. Keep their releases
// separate, but only the most recent press is ever allowed to open a menu.
#[derive(Default)]
struct Pairs {
    hardware: Pair,
    translated: Pair,
}
impl Pairs {
    fn get(&mut self, source: Source) -> &mut Pair {
        match source {
            Source::Hardware => &mut self.hardware,
            Source::Translated => &mut self.translated,
        }
    }
    fn owned(&self) -> bool {
        self.hardware.owned() || self.translated.owned()
    }
    fn cancel(&mut self) {
        self.hardware.cancel();
        self.translated.cancel();
    }
    fn motion(&mut self, point: POINT) {
        self.hardware.motion(point);
        self.translated.motion(point);
    }
}
struct Listener {
    popup: HWND,
    sender: SyncSender<Event>,
    shared: Arc<Shared>,
    pair: Pairs,
    drag: drag::Tracker,
}
impl Listener {
    fn send(&self, ev: Event) -> bool {
        let worker = self.shared.worker.load(Acquire);
        worker != 0
            && self.sender.try_send(ev).is_ok()
            && unsafe { PostThreadMessageW(worker, WAKE, WPARAM(0), LPARAM(0)).is_ok() }
    }
    fn outside(&self) {
        self.shared.serial.fetch_add(1, AcqRel);
        if self.shared.visible.load(Acquire) {
            self.send(Event::Outside);
        }
    }
    fn over_popup(&self, window: HWND) -> bool {
        !window.is_invalid() && window == self.popup
    }
    fn begin(&self, point: POINT, window: HWND) -> Pair {
        let health = &self.shared.health;
        if !self.shared.ready.load(Acquire) || self.shared.worker.load(Acquire) == 0 {
            return Pair::Native;
        }
        let eligible = !pointer_busy() && unsafe { GetSystemMetrics(SM_SWAPBUTTON) } == 0;
        let site = Site::from_window(point, window);
        if let Some(site) = site {
            if site.explorer() {
                health.explorer.fetch_add(1, Relaxed);
            } else {
                health.desktop.fetch_add(1, Relaxed);
            }
            if !eligible {
                health.modified.fetch_add(1, Relaxed);
            }
        }
        self.choose_pair(window, eligible, || {
            let site = site?;
            if !site.available() {
                health.busy.fetch_add(1, Relaxed);
                return None;
            }
            let dpi = unsafe { GetDpiForWindow(site.list()) }.max(96);
            let tolerance = unsafe {
                (
                    GetSystemMetricsForDpi(SM_CXDRAG, dpi),
                    GetSystemMetricsForDpi(SM_CYDRAG, dpi),
                )
            };
            Some(Press { site, tolerance })
        })
    }
    fn choose_pair(
        &self,
        window: HWND,
        eligible: bool,
        desktop: impl FnOnce() -> Option<Press>,
    ) -> Pair {
        if !eligible {
            return Pair::Native;
        }
        if self.over_popup(window) {
            // Even while hiding, our window must own its matching up.
            return Pair::Dismiss;
        }
        desktop().map_or(Pair::Native, Pair::Desktop)
    }
    fn route(
        &mut self,
        msg: u32,
        event: &MSLLHOOKSTRUCT,
        inside: bool,
        begin: impl FnOnce(&Self) -> Pair,
        validate: impl FnOnce(Site) -> bool,
    ) -> (bool, Option<Site>) {
        let alive = self.shared.alive.load(Acquire);
        let source = Source::for_event(event.flags);
        if msg == WM_MOUSEMOVE {
            self.pair.motion(event.pt);
            return (false, None);
        }
        if msg == WM_RBUTTONUP {
            return match source {
                Some(origin) => self
                    .pair
                    .get(origin)
                    .release(event.pt, |site| alive && validate(site)),
                None => (false, None),
            };
        }
        if !is_down(msg) {
            return (false, None);
        }
        self.pair.cancel();
        if !alive {
            return (false, None);
        }
        let Some(origin) = source.filter(|_| msg == WM_RBUTTONDOWN) else {
            if !inside {
                self.outside();
            }
            return (false, None);
        };
        if self.pair.get(origin).owned() {
            return (true, None);
        }
        let press = begin(self);
        match press {
            Pair::Desktop(_) => {
                self.shared.health.claimed.fetch_add(1, Relaxed);
                if origin == Source::Translated {
                    self.shared.health.translated.fetch_add(1, Relaxed);
                }
            }
            Pair::Dismiss => {
                self.shared.health.dismissed.fetch_add(1, Relaxed);
            }
            Pair::Native => {}
        }
        let owned = press.owned();
        *self.pair.get(origin) = press;
        if !inside || owned {
            self.outside();
        }
        (owned, None)
    }
    fn handle(&mut self, msg: u32, event: &MSLLHOOKSTRUCT) -> bool {
        let point = event.pt;
        // One HWND snapshot owns this down edge. ShowWindow and the worker's
        // visible flag cannot be published atomically across threads.
        let window = if is_down(msg)
            && (matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN) || self.shared.visible.load(Acquire))
        {
            unsafe { WindowFromPoint(point) }
        } else {
            HWND::default()
        };
        let inside = self.over_popup(window);
        let held = if msg == WM_RBUTTONDOWN && !inside && !self.pair.owned() {
            self.drag.stationary(event, window, &self.shared)
        } else {
            None
        };
        let (owned, target) = self.route(
            msg,
            event,
            inside,
            |this| {
                if held.is_some() {
                    Pair::Dismiss
                } else {
                    this.begin(point, window)
                }
            },
            |site| {
                !pointer_busy() && Site::at(point).is_some_and(|s| site.same(s)) && site.available()
            },
        );
        if owned && msg == WM_RBUTTONDOWN {
            crate::keys::context_chord();
        }
        if let Some(start) = held.filter(|_| owned) {
            self.shared.health.drag_requests.fetch_add(1, Relaxed);
            let chord = self.drag.hold(
                start,
                point,
                self.shared.serial.load(Acquire),
                down(VK_LBUTTON),
            );
            self.send(Event::Drag(chord));
        } else if let Some(drag) = self.drag.observe(msg, event, window, owned, &self.shared) {
            crate::keys::context_chord();
            self.send(Event::Drag(drag));
        }
        if let Some(site) = target {
            self.shared.health.released.fetch_add(1, Relaxed);
            let click = Gesture::new(site, &self.shared);
            if !self.send(Event::Show(click.clone())) && click.claim() {
                click.fallback(Fallback::Delivery);
            }
        }
        if owned && msg == WM_RBUTTONUP && !self.shared.alive.load(Acquire) {
            // A hook waiting to drain an already claimed pair can now exit.
            unsafe {
                let _ = PostThreadMessageW(GetCurrentThreadId(), WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
        owned
    }
}
fn is_down(msg: u32) -> bool {
    matches!(
        msg,
        WM_LBUTTONDOWN | WM_MBUTTONDOWN | WM_RBUTTONDOWN | WM_XBUTTONDOWN
    )
}
thread_local! {
    static ACTIVE: RefCell<Option<Listener>> = const { RefCell::new(None) };
    static PULSE: Cell<bool> = const { Cell::new(false) };
}
fn held_pair() -> bool {
    ACTIVE.with(|s| s.borrow().as_ref().is_some_and(|a| a.pair.owned()))
}
fn delivery_lost(shared: &Shared, delivery: &mut Delivery) -> bool {
    let delivered = PULSE.replace(false);
    if delivered {
        shared.health.responding.store(true, Relaxed);
    }
    let mut point = POINT::default();
    let sample = unsafe { GetCursorPos(&mut point) }.ok().map(|_| point);
    let down = !delivered && unsafe { GetAsyncKeyState(VK_RBUTTON.0 as i32) } < 0;
    let pending = held_pair() || shared.visible.load(Acquire);
    delivery.lost(sample, delivered, down, pending)
}
unsafe extern "system" fn hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32
            && l.0 != 0
            && ACTIVE.with(|s| {
                PULSE.set(true);
                s.try_borrow_mut()
                    .ok()
                    .and_then(|mut slot| {
                        slot.as_mut()
                            .map(|a| a.handle(w.0 as u32, &*(l.0 as *const MSLLHOOKSTRUCT)))
                    })
                    .unwrap_or(false)
            })
        {
            return LRESULT(1);
        }
        CallNextHookEx(None, code, w, l)
    }
}
pub(super) fn start(popup: HWND, sender: SyncSender<Event>, shared: Arc<Shared>) -> bool {
    let popup = popup.0 as isize;
    thread::Builder::new()
        .name("Desktop pointer".into())
        .spawn(move || unsafe {
            let mut msg = MSG::default();
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
            shared.listener.store(GetCurrentThreadId(), Release);
            let module = GetModuleHandleW(None).ok().map(|m| HINSTANCE(m.0));
            if let Ok(mut h) = SetWindowsHookExW(WH_MOUSE_LL, Some(hook), module, 0) {
                // The review probe leaves ACTIVE empty. Its hook immediately
                // forwards every event without even dereferencing lParam.
                if !shared.passive {
                    ACTIVE.with(|s| {
                        *s.borrow_mut() = Some(Listener {
                            popup: HWND(popup as _),
                            sender,
                            shared: shared.clone(),
                            pair: Pairs::default(),
                            drag: drag::Tracker::default(),
                        })
                    });
                }
                shared.ready.store(true, Release);
                let mut drain = 0;
                let mut delivery = Delivery::default();
                let watch = if shared.passive {
                    0
                } else {
                    SetTimer(None, 0, 800, None)
                };
                loop {
                    if !shared.alive.load(Acquire) {
                        if !held_pair() {
                            break;
                        }
                        // Disabling the feature must not split a held button.
                        // A disconnected mouse must not retain an idle hook forever.
                        if drain == 0 {
                            drain = SetTimer(None, 0, 5000, None);
                            if drain == 0 {
                                break;
                            }
                        }
                    }
                    match GetMessageW(&mut msg, None, 0, 0).0 {
                        n if n < 0 => break,
                        0 if shared.alive.load(Acquire) => break,
                        0 => continue,
                        _ if drain != 0 && msg.message == WM_TIMER && msg.wParam.0 == drain => {
                            break;
                        }
                        _ if watch != 0 && msg.message == WM_TIMER && msg.wParam.0 == watch => {
                            if shared.alive.load(Acquire) && delivery_lost(&shared, &mut delivery) {
                                // Keep one listener on the owning thread. A stale
                                // handle can already have been removed by Windows.
                                shared.ready.store(false, Release);
                                shared.health.responding.store(false, Relaxed);
                                ACTIVE.with(|s| {
                                    if let Some(listener) = s.borrow_mut().as_mut() {
                                        listener.pair = Pairs::default();
                                        listener.drag = drag::Tracker::default();
                                        listener.outside();
                                    }
                                });
                                let _ = UnhookWindowsHookEx(h);
                                let Ok(next) =
                                    SetWindowsHookExW(WH_MOUSE_LL, Some(hook), module, 0)
                                else {
                                    break;
                                };
                                h = next;
                                shared.health.recoveries.fetch_add(1, Relaxed);
                                shared.ready.store(true, Release);
                            }
                        }
                        _ => {
                            let _ = DispatchMessageW(&msg);
                        }
                    }
                }
                if watch != 0 {
                    let _ = KillTimer(None, watch);
                }
                if drain != 0 {
                    let _ = KillTimer(None, drain);
                }
                shared.ready.store(false, Release);
                let _ = UnhookWindowsHookEx(h);
                ACTIVE.with(|s| *s.borrow_mut() = None);
            }
            shared.listener.store(0, Release);
            shared.stop();
        })
        .is_ok()
}

// Read-only routing probe for the interactive Shell. Check class identity and
// hit eligibility. Never change focus, simulate input or inspect item names.
#[cfg(feature = "review")]
pub(super) fn check_desktop_route(resolver: &super::Resolver, view: HWND, list: HWND, area: RECT) {
    use serde_json::json;
    use std::collections::BTreeMap;
    unsafe {
        let shell_window = GetShellWindow();
        let root = GetAncestor(view, GA_ROOT);
        let owner = shell::pid(shell_window);
        let tid = GetWindowThreadProcessId(list, None);
        let mut screens = Vec::new();
        for screen in shell::Screen::all() {
            let mut active = 0;
            let mut matched = 0;
            let mut total = 0;
            let mut classes = BTreeMap::new();
            let mut results = BTreeMap::new();
            let mut checked = 0;
            let mut pairs = 0;
            let shared = Arc::new(Shared::default());
            shared.alive.store(true, Release);
            shared.ready.store(true, Release);
            shared.worker.store(GetCurrentThreadId(), Release);
            let mut listener = Listener {
                popup: HWND::default(),
                sender: std::sync::mpsc::sync_channel(1).0,
                shared,
                pair: Pairs::default(),
                drag: drag::Tracker::default(),
            };
            for iy in 0..15 {
                for ix in 0..21 {
                    let p = POINT {
                        x: screen.left + screen.width * (ix * 2 + 1) / 42,
                        y: screen.top + screen.height * (iy * 2 + 1) / 30,
                    };
                    if p.x < area.left || p.x >= area.right || p.y < area.top || p.y >= area.bottom
                    {
                        continue;
                    }
                    total += 1;
                    let hit = WindowFromPoint(p);
                    let class = if hit == list {
                        "List"
                    } else if hit == view {
                        "View"
                    } else if hit == root {
                        "Root"
                    } else if hit == shell_window {
                        "Shell"
                    } else if shell::pid(hit) == owner && shell::class(hit) == "WorkerW" {
                        "Worker"
                    } else {
                        "Other"
                    };
                    *classes.entry(class).or_insert(0) += 1;
                    if class == "Other" {
                        continue;
                    }
                    if let Some(site) = Site::from_window(p, hit) {
                        matched += 1;
                        active += usize::from(site.available());
                        if checked < 5 {
                            checked += 1;
                            let event = MSLLHOOKSTRUCT {
                                pt: p,
                                ..Default::default()
                            };
                            let down = listener.route(
                                WM_RBUTTONDOWN,
                                &event,
                                false,
                                |s| s.begin(p, hit),
                                |_| unreachable!(),
                            );
                            let up = listener.route(
                                WM_RBUTTONUP,
                                &event,
                                false,
                                |_| unreachable!(),
                                |s| !pointer_busy() && s.current() && s.available(),
                            );
                            let result = if let (true, (true, Some(released))) = (down.0, up) {
                                pairs += 1;
                                resolver.check_background(released)
                            } else {
                                "Skipped"
                            };
                            *results.entry(result).or_insert(0) += 1;
                        }
                    }
                }
            }
            screens.push(json!({
                "points": total, "classes": classes, "sites": matched,
                "eligible": active, "samples": checked, "pairs": pairs, "shell": results,
            }));
        }
        let direct = Site::from_window(POINT::default(), list);
        let out = json!({
            "shellRoot": root == shell_window,
            "shellClass": shell::class(root),
            "viewDirect": GetAncestor(list, GA_PARENT) == view,
            "validList": direct.is_some(),
            "available": direct.is_some_and(|s| s.available()),
            "listVisible": IsWindowVisible(list).as_bool(),
            "listEnabled": GetWindowLongW(list, GWL_STYLE) as u32 & WS_DISABLED.0 == 0,
            "idleList": idle_thread(tid),
            "idleForeground": foreground_thread().and_then(idle_thread),
            "swapped": GetSystemMetrics(SM_SWAPBUTTON) != 0,
            "icons": resolver.check_list_item(list),
            "screens": screens,
        });
        let _ = std::fs::write("desktop-route.json", out.to_string());
    }
}

#[cfg(feature = "review")]
pub(super) fn check_repeat(
    hwnd: HWND,
    point: POINT,
    spare: &mut Option<crate::graphics::Renderer>,
) {
    // The test desktop has no Explorer. Use a fixture for the desktop
    // target, and real HWNDs for presenting and hiding the menu. Feed
    // only this listener, never the interactive desktop's input queue.
    use super::{model::Target, popup::Popup};
    assert!(crate::shell::tray().is_none());
    let shared = Arc::new(Shared::default());
    shared.alive.store(true, Release);
    let mut listener = Listener {
        popup: hwnd,
        sender: std::sync::mpsc::sync_channel(1).0,
        shared: shared.clone(),
        pair: Pairs::default(),
        drag: drag::Tracker::default(),
    };
    let press = Press {
        site: Site {
            point,
            list: 0,
            view: 0,
            root: 0,
            pid: 0,
            explorer: false,
        },
        tolerance: (4, 4),
    };
    let event = MSLLHOOKSTRUCT {
        pt: point,
        ..Default::default()
    };
    let tid = unsafe { GetWindowThreadProcessId(hwnd, None) };
    let available = || desktop_idle(tid, foreground_thread, idle_thread);
    let mut menu: Option<Popup> = None;
    for i in 0..12 {
        let own = unsafe { IsWindowVisible(hwnd) }.as_bool();
        assert_eq!(own, i % 2 == 1);
        let under = if own { hwnd } else { HWND::default() };
        let (down, result) = listener.route(
            WM_RBUTTONDOWN,
            &event,
            own,
            |l| l.choose_pair(under, true, || available().then_some(press)),
            |_| unreachable!(),
        );
        assert!(down && result.is_none(), "unowned press {i}");
        if let Some(previous) = menu.take() {
            shared.visible.store(false, Release);
            Popup::hide(hwnd);
            *spare = Some(previous.recycle());
        }
        let (up, result) = listener.route(
            WM_RBUTTONUP,
            &event,
            false,
            |_| unreachable!(),
            |_| available(),
        );
        assert!(up && !listener.pair.owned());
        assert_eq!(result.is_some(), !own);
        if result.is_some() {
            let mut next =
                Popup::prepare(Target::Background(Default::default()), point, spare).unwrap();
            assert!(next.show(hwnd));
            shared.visible.store(true, Release);
            menu = Some(next);
        }
    }
    assert!(menu.is_none() && unsafe { GetCapture() }.is_invalid());
    drag::check_popup();
    for msg in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
        assert!(
            !listener
                .route(msg, &event, false, |_| unreachable!(), |_| unreachable!())
                .0
        );
    }
    assert_eq!(shared.health.fallbacks.load(Acquire), 0);
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::sync_channel;
    const POINT_A: POINT = POINT { x: -2000, y: -30 };
    fn test_press() -> Press {
        Press {
            site: Site {
                point: POINT_A,
                list: 0,
                view: 0,
                root: 0,
                pid: 0,
                explorer: false,
            },
            tolerance: (4, 5),
        }
    }
    fn listener() -> Listener {
        let shared = Arc::new(Shared::default());
        shared.alive.store(true, Release);
        Listener {
            popup: HWND::default(),
            sender: sync_channel(1).0,
            shared,
            pair: Pairs::default(),
            drag: drag::Tracker::default(),
        }
    }
    // No OS calls are required to exercise the state machine.
    #[test]
    fn drag_threshold_and_negative_monitor_coordinates() {
        assert!(!moved(POINT_A, POINT { x: -1998, y: -34 }, (4, 5)));
        assert!(moved(POINT_A, POINT { x: -2004, y: -30 }, (4, 5)));
        assert!(moved(POINT_A, POINT { x: -1999, y: -25 }, (4, 5)));
    }
    fn input(l: &mut Listener, msg: u32, event: &MSLLHOOKSTRUCT) -> (bool, Option<Site>) {
        l.route(msg, event, false, |_| Pair::Desktop(test_press()), |_| true)
    }
    #[test]
    fn desktop_click_yields_one_show_and_later_left_clicks_pass() {
        let mut l = listener();
        let event = MSLLHOOKSTRUCT {
            pt: POINT_A,
            ..Default::default()
        };
        let mut requests = 0;
        for (msg, consume) in [
            (WM_RBUTTONDOWN, true),
            (WM_RBUTTONUP, true),
            (WM_LBUTTONDOWN, false),
            (WM_LBUTTONUP, false),
            (WM_LBUTTONDOWN, false),
            (WM_LBUTTONUP, false),
            (WM_RBUTTONUP, false),
        ] {
            let (owned, site) = input(&mut l, msg, &event);
            assert_eq!(owned, consume);
            requests += usize::from(site.is_some());
        }
        assert_eq!(requests, 1);
        assert!(!l.pair.owned());
    }
    #[test]
    fn native_and_lower_integrity_presses_keep_both_edges() {
        let mut l = listener();
        for flags in [
            0,
            LLMHF_INJECTED,
            LLMHF_LOWER_IL_INJECTED,
            LLMHF_INJECTED | LLMHF_LOWER_IL_INJECTED,
        ] {
            let event = MSLLHOOKSTRUCT {
                pt: POINT_A,
                flags,
                ..Default::default()
            };
            for msg in [WM_RBUTTONDOWN, WM_RBUTTONUP] {
                let (owned, site) = l.route(
                    msg,
                    &event,
                    false,
                    |_| {
                        assert_eq!(flags & LLMHF_LOWER_IL_INJECTED, 0);
                        Pair::Native
                    },
                    |_| panic!("a native release was claimed"),
                );
                assert!(!owned && site.is_none());
            }
        }
    }
    #[test]
    fn desktop_pairs_keep_their_own_source() {
        for source in [0, LLMHF_INJECTED] {
            let mut l = listener();
            let click = MSLLHOOKSTRUCT {
                pt: POINT_A,
                flags: source,
                ..Default::default()
            };
            for _ in 0..3 {
                assert!(input(&mut l, WM_RBUTTONDOWN, &click).0);
                for flags in [
                    source ^ LLMHF_INJECTED,
                    LLMHF_LOWER_IL_INJECTED | LLMHF_INJECTED,
                ] {
                    let unrelated = MSLLHOOKSTRUCT { flags, ..click };
                    let (owned, target) = input(&mut l, WM_RBUTTONUP, &unrelated);
                    assert!(!owned && target.is_none() && l.pair.owned());
                }
                let (owned, target) = input(&mut l, WM_RBUTTONUP, &click);
                assert!(owned && target.is_some() && !l.pair.owned());
                assert!(!input(&mut l, WM_LBUTTONDOWN, &click).0);
                assert!(!input(&mut l, WM_LBUTTONUP, &click).0);
            }
        }
    }
    #[test]
    fn interleaved_downs_allow_one_menu_and_drain_both_releases() {
        for first in [0, LLMHF_INJECTED] {
            for reverse in [true, false] {
                let mut l = listener();
                let a = MSLLHOOKSTRUCT {
                    pt: POINT_A,
                    flags: first,
                    ..Default::default()
                };
                let b = MSLLHOOKSTRUCT {
                    flags: first ^ LLMHF_INJECTED,
                    ..a
                };
                assert!(input(&mut l, WM_RBUTTONDOWN, &a).0);
                assert!(input(&mut l, WM_RBUTTONDOWN, &b).0);
                for e in if reverse { [a, b] } else { [b, a] } {
                    let (owned, target) = input(&mut l, WM_RBUTTONUP, &e);
                    assert!(owned);
                    assert_eq!(target.is_some(), e.flags == b.flags);
                }
                assert!(!l.pair.owned());
            }
        }
    }
    #[test]
    fn native_second_press_cancels_the_first_menu_without_stealing_its_release() {
        for flags in [LLMHF_INJECTED, LLMHF_LOWER_IL_INJECTED | LLMHF_INJECTED] {
            let mut l = listener();
            let a = MSLLHOOKSTRUCT {
                pt: POINT_A,
                ..Default::default()
            };
            let b = MSLLHOOKSTRUCT { flags, ..a };
            assert!(input(&mut l, WM_RBUTTONDOWN, &a).0);
            for msg in [WM_RBUTTONDOWN, WM_RBUTTONUP] {
                let (owned, target) = l.route(msg, &b, false, |_| Pair::Native, |_| unreachable!());
                assert!(!owned && target.is_none());
            }
            let (owned, target) = input(&mut l, WM_RBUTTONUP, &a);
            assert!(owned && target.is_none() && !l.pair.owned());
        }
    }
    #[test]
    fn repeat_click_on_popup_closes_without_sending_an_up_to_explorer() {
        let mut l = listener();
        let event = MSLLHOOKSTRUCT {
            pt: POINT_A,
            ..Default::default()
        };
        let shown = Gesture::new(test_press().site, &l.shared);
        let (owned, target) = l.route(WM_RBUTTONDOWN, &event, true, |_| Pair::Dismiss, |_| true);
        assert!(owned && target.is_none() && !shown.active());
        let (owned, target) = input(&mut l, WM_RBUTTONUP, &event);
        assert!(owned && target.is_none() && !l.pair.owned());
    }
    #[test]
    fn no_foreground_after_popup_hide_is_not_a_native_menu_or_mouse_capture() {
        let available = |active, fg_idle| {
            desktop_idle(
                1,
                || active,
                |tid| if tid == 1 { Some(true) } else { fg_idle },
            )
        };
        assert!(available(None, None));
        assert!(available(Some(1), None));
        assert!(available(Some(2), Some(true)));
        assert!(!available(Some(2), Some(false)));
        assert!(!available(Some(2), None));
        assert!(!available(Some(0), None));
        assert!(!desktop_idle(1, || None, |_| Some(false)));
        assert!(!desktop_idle(1, || None, |_| None));
        let active = std::cell::Cell::new(Some(2));
        assert!(desktop_idle(
            1,
            || active.take(),
            |t| (t == 1).then_some(true)
        ));
    }
    #[test]
    fn triples_in_one_place_keep_both_edges_across_visibility_and_focus_changes() {
        let mut l = listener();
        l.popup = HWND(std::ptr::without_provenance_mut(41));
        let desktop = HWND(std::ptr::without_provenance_mut(42));
        let event = MSLLHOOKSTRUCT {
            pt: POINT_A,
            ..Default::default()
        };
        for published in [true, false] {
            for _ in 0..32 {
                for (i, window) in [desktop, l.popup, desktop].into_iter().enumerate() {
                    let inside = l.over_popup(window);
                    l.shared
                        .visible
                        .store(if published { inside } else { !inside }, Release);
                    let idle = || {
                        desktop_idle(
                            7,
                            || if i == 2 { None } else { Some(7) },
                            |t| (t == 7).then_some(true),
                        )
                    };
                    let down = l.route(
                        WM_RBUTTONDOWN,
                        &event,
                        inside,
                        |this| {
                            this.choose_pair(window, true, || {
                                assert_eq!(window, desktop);
                                idle().then_some(test_press())
                            })
                        },
                        |_| unreachable!(),
                    );
                    assert!(down.0 && down.1.is_none());
                    l.shared.visible.store(false, Release);
                    let (owned, target) =
                        l.route(WM_RBUTTONUP, &event, false, |_| unreachable!(), |_| idle());
                    assert!(owned);
                    assert_eq!(target.is_some(), i != 1);
                    assert!(!l.pair.owned());
                }
                for msg in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
                    let (owned, site) = input(&mut l, msg, &event);
                    assert!(!owned && site.is_none());
                }
            }
        }
        for window in [desktop, l.popup] {
            assert!(matches!(
                l.choose_pair(window, false, || panic!("pointer chord bypass")),
                Pair::Native
            ));
        }
        assert!(matches!(
            l.choose_pair(desktop, true, || None),
            Pair::Native
        ));
    }
    #[test]
    fn cancelled_click_still_owns_its_release() {
        for interruption in [
            WM_LBUTTONDOWN,
            WM_MOUSEMOVE,
            WM_RBUTTONDOWN,
            WM_QUIT,
            WM_CANCELMODE,
        ] {
            let mut l = listener();
            let e = MSLLHOOKSTRUCT {
                pt: POINT_A,
                ..Default::default()
            };
            assert!(input(&mut l, WM_RBUTTONDOWN, &e).0);
            match interruption {
                WM_QUIT => l.shared.alive.store(false, Release),
                WM_MOUSEMOVE => {
                    let movement = MSLLHOOKSTRUCT {
                        pt: POINT { x: -1996, y: -30 },
                        ..e
                    };
                    assert!(!input(&mut l, WM_MOUSEMOVE, &movement).0);
                    assert!(!input(&mut l, WM_MOUSEMOVE, &e).0);
                }
                WM_CANCELMODE => l.pair.cancel(),
                _ => assert_eq!(
                    input(&mut l, interruption, &e).0,
                    interruption == WM_RBUTTONDOWN
                ),
            }
            let (owned, target) = input(&mut l, WM_RBUTTONUP, &e);
            assert!(owned && target.is_none() && !l.pair.owned());
            assert!(!input(&mut l, WM_LBUTTONUP, &e).0);
        }
    }
    #[test]
    fn keyboard_modifiers_keep_the_same_menu_for_both_edges() {
        let keys = [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN, VK_A];
        let event = MSLLHOOKSTRUCT {
            pt: POINT_A,
            ..Default::default()
        };
        for mask in 0..(1usize << keys.len()) {
            let down = |key| {
                keys.iter()
                    .enumerate()
                    .any(|(i, k)| *k == key && mask & (1 << i) != 0)
            };
            let mut l = listener();
            let (owned, target) = l.route(
                WM_RBUTTONDOWN,
                &event,
                false,
                |s| s.choose_pair(HWND::default(), !pointer_chord(down), || Some(test_press())),
                |_| unreachable!(),
            );
            assert!(owned && target.is_none());
            let (owned, target) = l.route(
                WM_RBUTTONUP,
                &event,
                false,
                |_| unreachable!(),
                |_| !pointer_chord(down),
            );
            assert!(owned && target.is_some() && !l.pair.owned());
            assert!(!input(&mut l, WM_LBUTTONDOWN, &event).0);
            assert!(!input(&mut l, WM_LBUTTONUP, &event).0);
        }
        for button in [VK_LBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2] {
            assert!(pointer_chord(|key| key == button));
        }
    }
    #[test]
    fn late_pointer_chord_or_lost_desktop_cancels_the_command_only() {
        let mut l = listener();
        let e = MSLLHOOKSTRUCT {
            pt: POINT_A,
            ..Default::default()
        };
        assert!(input(&mut l, WM_RBUTTONDOWN, &e).0);
        let (owned, target) = l.route(WM_RBUTTONUP, &e, false, |_| unreachable!(), |_| false);
        assert!(owned && target.is_none() && !l.pair.owned());
    }
    #[test]
    fn queued_click_can_choose_only_one_menu_even_if_wake_fails() {
        let l = listener();
        for worker_wins in [true, false] {
            let event = Gesture::new(test_press().site, &l.shared);
            let retry = event.clone();
            let (owner, other) = if worker_wins {
                (event, retry)
            } else {
                (retry, event)
            };
            assert!(owner.claim());
            assert!(!other.claim());
            assert!(owner.finish());
            assert!(!owner.finish() && !other.finish());
        }
    }
    #[test]
    fn new_press_or_shutdown_blocks_late_com_result() {
        let mut l = listener();
        let event = Gesture::new(test_press().site, &l.shared);
        assert!(event.claim());
        assert!(!l.handle(WM_LBUTTONDOWN, &MSLLHOOKSTRUCT::default()));
        assert!(!event.current() && !event.finish());
        let next = Gesture::new(test_press().site, &l.shared);
        assert!(next.claim());
        l.outside();
        assert!(!next.finish());
        let mut old = Gesture::new(test_press().site, &l.shared);
        old.released -= PREPARE_LIMIT;
        assert!(!old.claim());
        let last = Gesture::new(test_press().site, &l.shared);
        l.shared.alive.store(false, Release);
        assert!(!last.claim());
    }
}
