//! A right press during a left drag first belongs to Explorer's drag source.
//! Observe both releases without splitting either input pair. Only a verified
//! source item may produce a menu, never the object at the drop point.
//! With a stationary pointer we own the right-button pair and wait for
//! the other buttons to be released, including either thumb button.
use super::*;

const LEFT: u8 = 1;
const RIGHT: u8 = 2;
const BOTH: u8 = LEFT | RIGHT;
const LIFETIME: Duration = Duration::from_secs(12);
const SETTLE: Duration = Duration::from_millis(32);

#[derive(Clone, Copy)]
pub(super) struct Start {
    origin: Source,
    press: Press,
    crossed: bool,
}
impl Start {
    fn moved_to(&mut self, p: POINT) {
        self.crossed |= moved(self.press.site.point, p, self.press.tolerance);
    }
    fn matches(self, other: Site, origin: Source) -> bool {
        self.crossed && origin == self.origin && self.press.site.same(other)
    }
    fn stationary(self, other: Site, origin: Source) -> bool {
        !self.crossed
            && origin == self.origin
            && self.press.site.same(other)
            && !moved(self.press.site.point, other.point, self.press.tolerance)
    }
}

#[derive(Default)]
pub(super) struct Tracker {
    start: Option<Start>,
    pending: Option<(Source, Arc<AtomicU8>)>,
}
impl Tracker {
    fn release(&mut self, source: Source, button: u8) {
        if button == LEFT && self.start.is_some_and(|s| s.origin == source) {
            self.start = None;
        }
        if let Some((origin, bits)) = &self.pending
            && source == *origin
            && bits.fetch_or(button, AcqRel) | button == BOTH
        {
            self.pending = None;
        }
    }
    fn arm(&mut self, start: Start, at: POINT, serial: u32) -> Drag {
        let released = Arc::new(AtomicU8::new(0));
        self.pending = Some((start.origin, released.clone()));
        Drag {
            site: start.press.site,
            at,
            serial,
            released,
            began: Instant::now(),
            quiet: None,
            cancelled_popup: false,
            held: !start.crossed,
        }
    }

    // Never swallow the right button if Explorer needs it to cancel a drag.
    // Accept a stationary chord only in a verified Shell list which owns its
    // own capture (if any). A prior left press in another app is not ours.
    pub(super) fn stationary(
        &self,
        event: &MSLLHOOKSTRUCT,
        window: HWND,
        shared: &Shared,
    ) -> Option<Start> {
        if !pointer_busy()
            || !shared.alive.load(Acquire)
            || !shared.ready.load(Acquire)
            || shared.worker.load(Acquire) == 0
            || down(VK_ESCAPE)
            || unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0
        {
            return None;
        }
        let origin = Source::for_event(event.flags)?;
        let site = Site::from_window(event.pt, window)?;
        let start = if down(VK_LBUTTON) {
            let previous = self.start?;
            if !previous.stationary(site, origin) {
                return None;
            }
            previous
        } else {
            Start {
                origin,
                press: Press {
                    site,
                    tolerance: (4, 4),
                },
                crossed: false,
            }
        };
        let info = thread_info(thread_of(site.list()))?;
        if info.flags.0
            & (GUI_INMENUMODE.0 | GUI_POPUPMENUMODE.0 | GUI_SYSTEMMENUMODE.0 | GUI_INMOVESIZE.0)
            != 0
            || (!info.hwndCapture.is_invalid()
                && ![site.list(), site.view()].contains(&info.hwndCapture))
        {
            return None;
        }
        Some(start)
    }

    pub(super) fn hold(&mut self, start: Start, point: POINT, serial: u32, left: bool) -> Drag {
        self.start = None;
        let drag = self.arm(start, point, serial);
        if !left {
            self.release(start.origin, LEFT);
        }
        drag
    }

    pub(super) fn observe(
        &mut self,
        msg: u32,
        event: &MSLLHOOKSTRUCT,
        window: HWND,
        owned: bool,
        shared: &Shared,
    ) -> Option<Drag> {
        let source = Source::for_event(event.flags);
        match msg {
            WM_MOUSEMOVE => {
                if let Some(start) = self.start.as_mut()
                    && source == Some(start.origin)
                {
                    start.moved_to(event.pt);
                }
                return None;
            }
            WM_LBUTTONUP | WM_RBUTTONUP => {
                self.release(source?, if msg == WM_LBUTTONUP { LEFT } else { RIGHT });
                return None;
            }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN => (),
            _ => {
                if is_down(msg) {
                    *self = Self::default();
                }
                return None;
            }
        }
        let previous = self.start.take();
        self.pending = None;
        if owned || !shared.alive.load(Acquire) || !shared.ready.load(Acquire) {
            return None;
        }
        let origin = source?;
        if msg == WM_LBUTTONDOWN {
            // Keep only an in-memory Shell window and point while the button
            // is held. Do not query COM or inspect a selection in the hook.
            let site = Site::from_window(event.pt, window)?;
            if down(VK_RBUTTON) || unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0 {
                return None;
            }
            let dpi = unsafe { GetDpiForWindow(site.list()) }.max(96);
            let tolerance = unsafe {
                (
                    GetSystemMetricsForDpi(SM_CXDRAG, dpi),
                    GetSystemMetricsForDpi(SM_CYDRAG, dpi),
                )
            };
            self.start = Some(Start {
                origin,
                press: Press { site, tolerance },
                crossed: false,
            });
            return None;
        }
        let mut start = previous?;
        start.moved_to(event.pt);
        if !down(VK_LBUTTON)
            || down(VK_ESCAPE)
            || !start.matches(Site::from_window(event.pt, window)?, origin)
        {
            return None;
        }
        let site = start.press.site;
        let info = thread_info(thread_of(site.list()))?;
        if info.flags.0
            & (GUI_INMENUMODE.0 | GUI_POPUPMENUMODE.0 | GUI_SYSTEMMENUMODE.0 | GUI_INMOVESIZE.0)
            != 0
            || (!info.hwndCapture.is_invalid() && shell::pid(info.hwndCapture) != site.pid)
        {
            return None;
        }
        shared.health.drag_requests.fetch_add(1, Relaxed);
        Some(self.arm(start, event.pt, shared.serial.load(Acquire)))
    }
}

fn thread_of(hwnd: HWND) -> u32 {
    unsafe { GetWindowThreadProcessId(hwnd, None) }
}

fn owns_popup(site: Site, owner: HWND, tid: u32) -> bool {
    !owner.is_invalid()
        && tid != 0
        && [site.list(), site.view(), site.root()].contains(&owner)
        && thread_of(owner) == tid
        && shell::pid(owner) == site.pid
}

// A bounded request on the menu thread, never the hook. Do not send an
// Escape key, click, mouse-up or a file operation to the drag source.
fn cancel_popup(owner: HWND) -> bool {
    unsafe {
        SendMessageTimeoutW(
            owner,
            WM_CANCELMODE,
            WPARAM(0),
            LPARAM(0),
            SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT,
            36,
            None,
        )
        .0 != 0
    }
}

#[cfg(feature = "review")]
mod fixture;
#[cfg(feature = "review")]
pub(super) use fixture::check_popup;

pub(in crate::desktop_menu) struct Drag {
    pub(in crate::desktop_menu) site: Site,
    pub(in crate::desktop_menu) at: POINT,
    serial: u32,
    released: Arc<AtomicU8>,
    began: Instant,
    quiet: Option<Instant>,
    cancelled_popup: bool,
    pub(in crate::desktop_menu) held: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(in crate::desktop_menu) enum Progress {
    Wait,
    Abort,
    Ready,
}

impl Drag {
    fn active(&self, shared: &Shared) -> bool {
        shared.alive.load(Acquire)
            && self.serial == shared.serial.load(Acquire)
            && self.began.elapsed() < LIFETIME
    }
    pub(in crate::desktop_menu) fn current(&self, shared: &Shared) -> bool {
        self.active(shared) && self.site.attached() && !down(VK_ESCAPE)
    }
    fn settled(&mut self, now: Instant, idle: bool) -> Progress {
        if self.released.load(Acquire) != BOTH || !idle {
            self.quiet = None;
            return Progress::Wait;
        }
        let since = *self.quiet.get_or_insert(now);
        if now.saturating_duration_since(since) < SETTLE {
            Progress::Wait
        } else {
            Progress::Ready
        }
    }
    pub(in crate::desktop_menu) fn poll(&mut self, shared: &Shared) -> Progress {
        if !self.current(shared) {
            return Progress::Abort;
        }
        let tid = thread_of(self.site.list());
        let Some(info) = thread_info(tid) else {
            return Progress::Abort;
        };
        if info.flags.0 & (GUI_INMOVESIZE.0 | GUI_SYSTEMMENUMODE.0) != 0 {
            return Progress::Abort;
        }
        if info.flags.0 & (GUI_POPUPMENUMODE.0 | GUI_INMENUMODE.0) != 0 {
            self.quiet = None;
            let owner = info.hwndMenuOwner;
            // Do not touch the capture window of the drag loop. Only close
            // a new standard popup owned by this exact desktop view.
            if self.held || !owns_popup(self.site, owner, tid) {
                return Progress::Abort;
            }
            if !self.cancelled_popup
                && info.flags.0 & GUI_POPUPMENUMODE.0 != 0
                && self.active(shared)
            {
                self.cancelled_popup = true;
                if cancel_popup(owner) {
                    shared.health.drag_popups.fetch_add(1, Relaxed);
                } else {
                    return Progress::Abort;
                }
            }
            return Progress::Wait;
        }
        if !info.hwndCapture.is_invalid() && shell::pid(info.hwndCapture) != self.site.pid {
            return Progress::Abort;
        }
        let idle = info.hwndCapture.is_invalid() && !pointer_busy() && !down(VK_RBUTTON);
        let state = self.settled(Instant::now(), idle);
        if state == Progress::Ready
            && (!self.site.current()
                || !self.site.available()
                || !Site::at(self.at).is_some_and(|s| self.site.same(s)))
        {
            return Progress::Abort;
        }
        state
    }

    pub(in crate::desktop_menu) fn gesture(&self, shared: &Arc<Shared>) -> Gesture {
        let mut result = Gesture::new(self.site, shared);
        // Keep the original serial even if another mouse down races this call.
        result.serial = self.serial;
        result.from_drag = true;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SRC: POINT = POINT { x: -180, y: 460 };
    const DST: POINT = POINT { x: 630, y: 374 };

    fn source() -> Start {
        Start {
            origin: Source::Hardware,
            press: Press {
                site: Site {
                    point: SRC,
                    list: 1,
                    view: 2,
                    root: 3,
                    pid: 4,
                    explorer: false,
                },
                tolerance: (4, 5),
            },
            crossed: false,
        }
    }

    #[test]
    fn movement_must_start_in_the_same_view_and_on_the_same_device() {
        let mut start = source();
        let other = Site {
            point: DST,
            ..start.press.site
        };
        start.moved_to(POINT {
            x: SRC.x + 3,
            y: SRC.y + 4,
        });
        assert!(!start.matches(other, Source::Hardware));
        start.moved_to(DST);
        assert!(start.matches(other, Source::Hardware));
        assert!(!start.matches(other, Source::Translated));
        assert!(!start.matches(
            Site {
                explorer: true,
                ..other
            },
            Source::Hardware
        ));
        assert!(!start.matches(Site { list: 9, ..other }, Source::Hardware));
        assert!(!start.matches(Site { pid: 99, ..other }, Source::Hardware));
        start.moved_to(SRC);
        assert!(start.matches(other, Source::Hardware));
    }

    #[test]
    fn held_mouse_buttons_wait_without_claiming_an_ole_drag() {
        for explorer in [false, true] {
            let mut start = source();
            start.press.site.explorer = explorer;
            let here = start.press.site;
            assert!(start.stationary(here, Source::Hardware));
            assert!(!start.stationary(here, Source::Translated));
            assert!(!start.stationary(Site { point: DST, ..here }, Source::Hardware));
            assert!(!start.stationary(Site { view: 73, ..here }, Source::Hardware));
            for left in [false, true] {
                for reverse in [false, true] {
                    let mut state = Tracker::default();
                    let mut drag = state.hold(start, SRC, 0, left);
                    assert!(drag.held);
                    let now = Instant::now();
                    let first = if reverse && left { LEFT } else { RIGHT };
                    state.release(Source::Translated, first);
                    assert_eq!(drag.settled(now, true), Progress::Wait);
                    state.release(Source::Hardware, first);
                    assert_eq!(drag.settled(now, false), Progress::Wait);
                    if left {
                        assert_eq!(drag.settled(now + SETTLE, true), Progress::Wait);
                        state.release(Source::Hardware, BOTH ^ first);
                    }
                    assert!(state.pending.is_none());
                    assert_eq!(drag.settled(now + SETTLE, true), Progress::Wait);
                    assert_eq!(drag.settled(now + SETTLE * 2, true), Progress::Ready);
                }
            }
            start.moved_to(DST);
            assert!(start.matches(Site { point: DST, ..here }, Source::Hardware));
            assert!(!start.stationary(here, Source::Hardware));
        }
    }

    #[test]
    fn both_release_orders_wait_for_capture_and_target_only_the_drag_source() {
        let shared = Arc::new(Shared::default());
        shared.alive.store(true, Release);
        for (first, last) in [(RIGHT, LEFT), (LEFT, RIGHT)] {
            let mut state = Tracker::default();
            let mut start = source();
            start.moved_to(DST);
            let mut drag = state.arm(start, DST, 0);
            let now = Instant::now();
            let later = now + Duration::from_secs(1);
            state.release(Source::Translated, first);
            state.release(Source::Translated, last);
            assert_eq!(drag.released.load(Acquire), 0);
            state.release(Source::Hardware, first);
            state.release(Source::Hardware, first);
            assert_eq!(drag.settled(now, true), Progress::Wait);
            assert_eq!(drag.settled(later, true), Progress::Wait);
            state.release(Source::Hardware, last);
            assert!(state.pending.is_none());
            assert_eq!(drag.settled(later, true), Progress::Wait);
            assert_eq!(drag.settled(later + SETTLE, false), Progress::Wait);
            assert_eq!(drag.settled(later + SETTLE * 2, true), Progress::Wait);
            assert_eq!(drag.settled(later + SETTLE * 3, true), Progress::Ready);
            let gesture = drag.gesture(&shared);
            assert!(gesture.from_drag && gesture.claim());
            assert_eq!(gesture.site.point, SRC);
            assert_eq!(drag.at, DST);
            gesture.fallback(Fallback::Stale);
            assert_eq!(shared.health.fallbacks.load(Relaxed), 0);
        }
    }

    #[test]
    fn ordinary_release_and_a_new_click_or_shutdown_disarm_the_gesture() {
        let mut tracker = Tracker {
            start: Some(source()),
            ..Default::default()
        };
        tracker.release(Source::Hardware, LEFT);
        assert!(tracker.start.is_none());
        let shared = Arc::new(Shared::default());
        shared.alive.store(true, Release);
        let drag = tracker.arm(source(), DST, 0);
        assert!(drag.active(&shared));
        shared.serial.fetch_add(1, AcqRel);
        assert!(!drag.active(&shared));
        assert!(!drag.gesture(&shared).claim());
        let mut drag = tracker.arm(source(), DST, 1);
        drag.began -= LIFETIME;
        assert!(!drag.active(&shared));
        let drag = tracker.arm(source(), DST, 1);
        shared.alive.store(false, Release);
        assert!(!drag.active(&shared));
    }
}
