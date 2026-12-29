//! Observe only unmodified, physical right-clicks over Shell file views.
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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Scope {
    Desktop,
    Explorer,
}

#[derive(Clone, Copy)]
pub(super) struct Site {
    pub point: POINT,
    list: isize,
    view: isize,
    root: isize,
    pub pid: u32,
    pub scope: Scope,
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
            if list.is_invalid() {
                return None;
            }
            let class = shell::class(list);
            if !matches!(class.as_str(), "SysListView32" | "DirectUIHWND") {
                return None;
            }
            let root = GetAncestor(list, GA_ROOT);
            let pid = shell::pid(root);
            if pid == 0 || pid != shell::pid(GetShellWindow()) || shell::pid(list) != pid {
                return None;
            }
            let scope = match (shell::class(root).as_str(), class.as_str()) {
                ("Progman" | "WorkerW", "SysListView32") => Scope::Desktop,
                ("CabinetWClass", _) => Scope::Explorer,
                _ => return None,
            };
            let mut view = GetAncestor(list, GA_PARENT);
            for _ in 0..5 {
                if view.is_invalid() || view == root {
                    return None;
                }
                if shell::class(view) == "SHELLDLL_DefView" {
                    return Some(Self {
                        point,
                        list: list.0 as _,
                        view: view.0 as _,
                        root: root.0 as _,
                        pid,
                        scope,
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
            && self.scope == other.scope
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
    fn release_capture(self) -> bool {
        unsafe {
            let mut info = GUITHREADINFO {
                cbSize: size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            let tid = GetWindowThreadProcessId(self.list(), None);
            if tid == 0
                || GetGUIThreadInfo(tid, &mut info).is_err()
                || info.flags.0
                    & (GUI_INMENUMODE.0
                        | GUI_INMOVESIZE.0
                        | GUI_POPUPMENUMODE.0
                        | GUI_SYSTEMMENUMODE.0)
                    != 0
            {
                return false;
            }
            let capture = info.hwndCapture;
            capture.is_invalid()
                || ((capture == self.list() || capture == self.view())
                    && PostMessageW(Some(capture), WM_CANCELMODE, WPARAM(0), LPARAM(0)).is_ok())
        }
    }
}

pub(super) fn modified() -> bool {
    [
        VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN, VK_LBUTTON, VK_MBUTTON,
    ]
    .iter()
    .any(|key| unsafe { GetAsyncKeyState(key.0 as i32) } < 0)
}
const PROBING: u8 = 0;
const READY: u8 = 1;
const ACCEPTED: u8 = 2;
const CANCELLED: u8 = 3;

#[derive(Clone)]
pub(super) struct Gesture {
    pub site: Site,
    state: Arc<AtomicU8>,
}
impl Gesture {
    pub fn live(&self) -> bool {
        self.state.load(Acquire) == PROBING
    }
    pub fn ready(&self) -> bool {
        self.state
            .compare_exchange(PROBING, READY, AcqRel, Acquire)
            .is_ok()
    }
    pub fn accepted(&self) -> bool {
        self.state.load(Acquire) == ACCEPTED
    }
    fn cancel(&self) {
        self.state.store(CANCELLED, Release);
    }
}

pub(super) enum Event {
    Prepare(Gesture),
    Show,
    Cancel,
    Outside,
}
struct Press {
    click: Gesture,
    tolerance: (i32, i32),
}
fn moved(a: POINT, b: POINT, tolerance: (i32, i32)) -> bool {
    a.x.abs_diff(b.x) >= tolerance.0.max(1) as u32 || a.y.abs_diff(b.y) >= tolerance.1.max(1) as u32
}
struct Listener {
    popup: HWND,
    sender: SyncSender<Event>,
    shared: Arc<Shared>,
    press: Option<Press>,
}
impl Listener {
    fn send(&self, ev: Event) -> bool {
        self.sender.try_send(ev).is_ok()
            && unsafe {
                PostThreadMessageW(self.shared.worker.load(Acquire), WAKE, WPARAM(0), LPARAM(0))
                    .is_ok()
            }
    }
    fn cancel(&mut self) {
        if let Some(p) = self.press.take() {
            p.click.cancel();
            self.send(Event::Cancel);
        }
    }
    fn handle(&mut self, msg: u32, event: &MSLLHOOKSTRUCT) -> bool {
        if !self.shared.alive.load(Acquire) {
            return false;
        }
        if event.flags & (LLMHF_INJECTED | LLMHF_LOWER_IL_INJECTED) != 0 {
            if msg == WM_RBUTTONUP {
                self.cancel();
            }
            return false;
        }
        let point = event.pt;
        if msg == WM_MOUSEMOVE {
            if self
                .press
                .as_ref()
                .is_some_and(|p| moved(p.click.site.point, point, p.tolerance))
            {
                self.cancel();
            }
            return false;
        }
        if matches!(
            msg,
            WM_LBUTTONDOWN | WM_MBUTTONDOWN | WM_RBUTTONDOWN | WM_XBUTTONDOWN
        ) {
            self.cancel();
            if self.shared.visible.load(Acquire) {
                if unsafe { WindowFromPoint(point) } == self.popup {
                    return false;
                }
                self.send(Event::Outside);
            }
        }
        match msg {
            WM_RBUTTONDOWN if !modified() => {
                let Some(site) = Site::at(point) else {
                    return false;
                };
                let dpi = unsafe { GetDpiForWindow(site.list()) }.max(96);
                let tolerance = unsafe {
                    (
                        GetSystemMetricsForDpi(SM_CXDRAG, dpi),
                        GetSystemMetricsForDpi(SM_CYDRAG, dpi),
                    )
                };
                let click = Gesture {
                    site,
                    state: Arc::new(AtomicU8::new(PROBING)),
                };
                if self.send(Event::Prepare(click.clone())) {
                    self.press = Some(Press { click, tolerance });
                }
                false // Let Explorer perform its usual selection and drag handling.
            }
            WM_RBUTTONUP => {
                let Some(press) = self.press.take() else {
                    return false;
                };
                let click = press.click;
                if !modified()
                    && !moved(click.site.point, point, press.tolerance)
                    && click.state.load(Acquire) == READY
                    && Site::at(point).is_some_and(|s| click.site.same(s))
                    && click.site.release_capture()
                {
                    click.state.store(ACCEPTED, Release);
                    if self.send(Event::Show) {
                        return true;
                    }
                }
                click.cancel();
                self.send(Event::Cancel);
                false
            }
            _ => false,
        }
    }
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
                            press: None,
                        })
                    });
                }
                shared.ready.store(true, Release);
                while shared.alive.load(Acquire) && GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                    let _ = DispatchMessageW(&msg);
                }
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
    #[test]
    fn drag_threshold_and_negative_monitor_coordinates() {
        let a = POINT { x: -2000, y: -30 };
        assert!(!moved(a, POINT { x: -1998, y: -34 }, (4, 5)));
        assert!(moved(a, POINT { x: -2004, y: -30 }, (4, 5)));
        assert!(moved(a, POINT { x: -2000, y: -25 }, (4, 5)));
    }
    #[test]
    fn late_shell_result_cannot_claim_a_cancelled_click() {
        let c = Gesture {
            site: Site {
                point: POINT::default(),
                list: 0,
                view: 0,
                root: 0,
                pid: 0,
                scope: Scope::Desktop,
            },
            state: Arc::new(AtomicU8::new(PROBING)),
        };
        c.cancel();
        assert!(!c.ready() && !c.accepted());
    }
}
