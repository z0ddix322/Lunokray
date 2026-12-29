//! Take both edges of an unmodified physical desktop click or neither.
//! Never wait for Explorer, COM, a lock or drawing inside the hook.
use super::{Shared, WAKE};
use crate::shell;
use std::{
    cell::RefCell,
    mem::size_of,
    sync::{
        Arc,
        atomic::{
            AtomicU8,
            Ordering::{AcqRel, Acquire, Release},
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

#[derive(Clone, Copy, Debug)]
pub(super) struct Site {
    pub point: POINT,
    list: isize,
    view: isize,
    root: isize,
    pub pid: u32,
}

impl Site {
    pub fn list(self) -> HWND {
        HWND(self.list as _)
    }
    pub fn view(self) -> HWND {
        HWND(self.view as _)
    }
    pub fn root(self) -> HWND {
        HWND(self.root as _)
    }
    fn at(point: POINT) -> Option<Self> {
        unsafe {
            let list = WindowFromPoint(point);
            if list.is_invalid() || shell::class(list) != "SysListView32" {
                return None;
            }
            let root = GetAncestor(list, GA_ROOT);
            let pid = shell::pid(root);
            if pid == 0
                || pid != shell::pid(GetShellWindow())
                || shell::pid(list) != pid
                || !matches!(shell::class(root).as_str(), "Progman" | "WorkerW")
            {
                return None;
            }
            let mut view = GetAncestor(list, GA_PARENT);
            for _ in 0..5 {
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
    // Never disturb a drag, popup, resize or captured click in Explorer
    // or in the foreground app. A failed query also leaves Windows in charge.
    fn available(self) -> bool {
        let tid = unsafe { GetWindowThreadProcessId(self.list(), None) };
        tid != 0 && idle_thread(tid) && idle_thread(0)
    }
}
fn idle_thread(tid: u32) -> bool {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    unsafe { GetGUIThreadInfo(tid, &mut info) }.is_ok()
        && info.hwndCapture.is_invalid()
        && info.flags.0
            & (GUI_INMENUMODE.0 | GUI_INMOVESIZE.0 | GUI_POPUPMENUMODE.0 | GUI_SYSTEMMENUMODE.0)
            == 0
}

pub(super) fn modified() -> bool {
    [
        VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN, VK_LBUTTON, VK_MBUTTON,
    ]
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
}
impl Gesture {
    fn new(site: Site, shared: &Arc<Shared>) -> Self {
        Self {
            site,
            serial: shared.serial.load(Acquire),
            shared: shared.clone(),
            state: Arc::new(AtomicU8::new(QUEUED)),
            released: Instant::now(),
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
    pub fn fallback(&self) {
        if self.finish() && !self.shared.visible.load(Acquire) && self.active() {
            self.site.native();
        }
    }
}

pub(super) enum Event {
    Show(Gesture),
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

struct Listener {
    popup: HWND,
    sender: SyncSender<Event>,
    shared: Arc<Shared>,
    pair: Pair,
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
    fn begin(&self, point: POINT, inside: bool) -> Pair {
        if modified()
            || unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0
            || !self.shared.ready.load(Acquire)
            || self.shared.worker.load(Acquire) == 0
        {
            return Pair::Native;
        }
        if inside {
            // Close on a second click without leaking the up to the
            // desktop that will be exposed as the popup disappears.
            return Pair::Dismiss;
        }
        let Some(site) = Site::at(point).filter(|s| s.available()) else {
            return Pair::Native;
        };
        let dpi = unsafe { GetDpiForWindow(site.list()) }.max(96);
        let tolerance = unsafe {
            (
                GetSystemMetricsForDpi(SM_CXDRAG, dpi),
                GetSystemMetricsForDpi(SM_CYDRAG, dpi),
            )
        };
        Pair::Desktop(Press { site, tolerance })
    }
    fn route(
        &mut self,
        msg: u32,
        event: &MSLLHOOKSTRUCT,
        inside: bool,
        begin: impl FnOnce(&Self) -> Pair,
        validate: impl FnOnce(Site) -> bool,
    ) -> (bool, Option<Site>) {
        let physical = event.flags & (LLMHF_INJECTED | LLMHF_LOWER_IL_INJECTED) == 0;
        let alive = self.shared.alive.load(Acquire);
        if msg == WM_MOUSEMOVE {
            self.pair.motion(event.pt);
            return (false, None);
        }
        if msg == WM_RBUTTONUP && physical {
            return self.pair.release(event.pt, |site| alive && validate(site));
        }
        if !is_down(msg) {
            return (false, None);
        }
        self.pair.cancel();
        if !alive {
            return (false, None);
        }
        if msg != WM_RBUTTONDOWN || !physical {
            if !inside {
                self.outside();
            }
            return (false, None);
        }
        if self.pair.owned() {
            return (true, None);
        }
        self.pair = begin(self);
        if !inside || self.pair.owned() {
            self.outside();
        }
        (self.pair.owned(), None)
    }
    fn handle(&mut self, msg: u32, event: &MSLLHOOKSTRUCT) -> bool {
        let point = event.pt;
        let inside = is_down(msg)
            && self.shared.visible.load(Acquire)
            && unsafe { WindowFromPoint(point) } == self.popup;
        let (owned, target) = self.route(
            msg,
            event,
            inside,
            |this| this.begin(point, inside),
            |site| !modified() && Site::at(point).is_some_and(|s| site.same(s)) && site.available(),
        );
        if let Some(site) = target {
            let click = Gesture::new(site, &self.shared);
            if !self.send(Event::Show(click.clone())) && click.claim() {
                click.fallback();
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
thread_local! { static ACTIVE:RefCell<Option<Listener>>=const{RefCell::new(None)}; }
unsafe extern "system" fn hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32
            && l.0 != 0
            && ACTIVE.with(|s| {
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
            if let Ok(h) = SetWindowsHookExW(WH_MOUSE_LL, Some(hook), module, 0) {
                // The review probe leaves ACTIVE empty. Its hook immediately
                // forwards every event without even dereferencing lParam.
                if !shared.passive {
                    ACTIVE.with(|s| {
                        *s.borrow_mut() = Some(Listener {
                            popup: HWND(popup as _),
                            sender,
                            shared: shared.clone(),
                            pair: Pair::default(),
                        })
                    });
                }
                shared.ready.store(true, Release);
                let mut drain = 0;
                loop {
                    if !shared.alive.load(Acquire) {
                        let owned =
                            ACTIVE.with(|s| s.borrow().as_ref().is_some_and(|a| a.pair.owned()));
                        if !owned {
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
                        _ => {
                            let _ = DispatchMessageW(&msg);
                        }
                    }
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
            pair: Pair::default(),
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
    fn native_and_injected_presses_keep_both_edges() {
        let mut l = listener();
        for flags in [0, LLMHF_INJECTED, LLMHF_LOWER_IL_INJECTED] {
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
                        assert_eq!(flags, 0);
                        Pair::Native
                    },
                    |_| panic!("a native release was claimed"),
                );
                assert!(!owned && site.is_none());
            }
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
    fn late_modifier_or_lost_desktop_cancels_the_command_only() {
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
