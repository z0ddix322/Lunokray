//! Dock animations follow native window commands. Hover previews never send
//! a window command. Neither path captures the desktop or activates a surface.
mod hover;
use crate::{
    mirror::WindowThumb,
    shell::{self, Screen},
    ui::Rect,
};
pub(crate) use hover::Hover;
use std::{
    mem::size_of,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::{
            BLACK_BRUSH, GetStockObject, HBRUSH, MONITOR_DEFAULTTONULL, MonitorFromWindow,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    core::{BOOL, PCWSTR, w},
};

const CLASS: PCWSTR = w!("Orbita.Rust.WindowFx.1");
const ACK_LIMIT: Duration = Duration::from_millis(110);

#[derive(Clone, Copy, PartialEq)]
struct Anchor {
    panel: HWND,
    icon: RECT,
    calm: bool,
}

// Hit rectangles are already transformed into the *displayed* panel canvas,
// including its auto-hide offset. Both rails use the same monitor origin.
fn icon_rect(screen: Screen, hit: Rect, sizes: crate::sizing::Sizes) -> RECT {
    let (_, _, x, y) = screen.canvas();
    let scale = hit.h / crate::layout::HEIGHT;
    let side = (scale * f32::from(sizes.icon) * screen.dpi).round().max(1.) as i32;
    // The title of an ungrouped window extends to the right of its icon.
    // Changing that width or the gap must not change the destination size.
    let cell = hit.w.min(sizes.icon_step() * scale);
    let left = x + ((hit.x + cell * 0.5) * screen.dpi - side as f32 * 0.5).round() as i32;
    let top = y + ((hit.y + hit.h * (21.5 / 44.)) * screen.dpi - side as f32 * 0.5).round() as i32;
    RECT {
        left,
        top,
        right: left + side,
        bottom: top + side,
    }
}

fn envelope(full: RECT, icon: RECT) -> Option<RECT> {
    let bounds = RECT {
        left: full.left.min(icon.left),
        top: full.top.min(icon.top),
        right: full.right.max(icon.right),
        bottom: full.bottom.max(icon.bottom),
    };
    let w = bounds.right.checked_sub(bounds.left)?;
    let h = bounds.bottom.checked_sub(bounds.top)?;
    // Bound the temporary layered surface even for a broken virtual layout.
    // Two adjacent UHD displays fit. Larger spans keep the native transition.
    (full.right.saturating_sub(full.left) >= 48
        && full.bottom.saturating_sub(full.top) >= 32
        && w <= 8192
        && h <= 8192
        && w * h <= 17_000_000)
        .then_some(bounds)
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

struct Motion {
    since: Instant,
    duration: f32,
    from: f32,
    minimize: bool,
    calm: bool,
}
impl Motion {
    fn new(now: Instant, from: f32, minimize: bool, calm: bool) -> Self {
        let distance = if minimize { from } else { 1. - from };
        let seconds = if calm {
            0.135
        } else if minimize {
            0.270
        } else {
            0.205
        };
        Self {
            since: now,
            duration: (seconds * distance.sqrt()).max(0.04),
            from,
            minimize,
            calm,
        }
    }

    // A single openness parameter drives both size and position. Start a
    // reversal at the last presented sample, even after a stalled UI frame.
    fn sample(&self, now: Instant) -> Option<f32> {
        let age = now.saturating_duration_since(self.since).as_secs_f32();
        if age >= self.duration {
            return None;
        }
        let t = age / self.duration;
        let remaining = if self.calm {
            1. - smooth(t)
        } else if self.minimize {
            (1. + 3. * t) * (1. - t).powi(3)
        } else {
            (1. + 6. * t) * (1. - t).powi(6)
        };
        Some(
            if self.minimize {
                self.from * remaining
            } else {
                1. - (1. - self.from) * remaining
            }
            .clamp(0., 1.),
        )
    }
}

fn frame(full: RECT, icon: RECT, bounds: RECT, open: f32, calm: bool) -> (RECT, u8) {
    let mix = |a: i32, b: i32| a + ((b - a) as f32 * open).round() as i32;
    let mut r = RECT {
        left: mix(icon.left, full.left) - bounds.left,
        top: mix(icon.top, full.top) - bounds.top,
        right: mix(icon.right, full.right) - bounds.left,
        bottom: mix(icon.bottom, full.bottom) - bounds.top,
    };
    if !calm {
        let lift =
            ((icon.top - full.top).abs() as f32 * 0.07).min(1.6 * (icon.right - icon.left) as f32);
        let dy = ((4. * open * (1. - open) * lift).round() as i32).min(r.top);
        r.top -= dy;
        r.bottom -= dy;
    }
    (r, (255. * smooth(open / 0.09)).round() as u8)
}

fn system_motion() -> bool {
    let mut animations = ANIMATIONINFO {
        cbSize: size_of::<ANIMATIONINFO>() as u32,
        ..Default::default()
    };
    let mut client = BOOL(0);
    unsafe {
        SystemParametersInfoW(
            SPI_GETANIMATION,
            animations.cbSize,
            Some((&raw mut animations).cast()),
            Default::default(),
        )
        .is_ok()
            && animations.iMinAnimate != 0
            && SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                Some((&raw mut client).cast()),
                Default::default(),
            )
            .is_ok()
            && client.as_bool()
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_CLOSE | WM_DPICHANGED => LRESULT(0),
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

struct Host(HWND);
impl Host {
    fn new(r: RECT, panel: HWND) -> Option<Self> {
        unsafe {
            let module = HINSTANCE(GetModuleHandleW(None).ok()?.0);
            let class = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: module,
                lpszClassName: CLASS,
                hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return None;
            }
            // WS_EX_TRANSPARENT on a layered popup passes input through even
            // to a window on a different UI thread. Only DWM paints content.
            let z = WINDOW_EX_STYLE(GetWindowLongW(panel, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0);
            let host = Self(
                CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | z,
                    CLASS,
                    PCWSTR::null(),
                    WS_POPUP,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    None,
                    None,
                    Some(module),
                    None,
                )
                .ok()?,
            );
            SetLayeredWindowAttributes(host.0, COLORREF(0), 255, LWA_COLORKEY).ok()?;
            Some(host)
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

#[derive(Clone, Copy, PartialEq)]
struct Source {
    hwnd: HWND,
    pid: u32,
    tid: u32,
}
impl Source {
    fn read(hwnd: HWND, pid: u32) -> Option<Self> {
        let mut actual = 0;
        let mut affinity = 0;
        unsafe {
            let tid = GetWindowThreadProcessId(hwnd, Some(&raw mut actual));
            if tid == 0
                || pid == 0
                || actual != pid
                || pid == std::process::id()
                || !IsWindowVisible(hwnd).as_bool()
                || GetWindowLongW(hwnd, GWL_STYLE) as u32 & (WS_DISABLED.0 | WS_CHILD.0) != 0
                || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32
                    & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0)
                    != 0
                || (GetWindowDisplayAffinity(hwnd, &raw mut affinity).is_ok() && affinity != 0)
            {
                return None;
            }
            Some(Self { hwnd, pid, tid })
        }
    }
}

struct Overlay {
    // Field order unregisters the thumbnail before destroying its destination.
    thumb: WindowThumb,
    host: Host,
    full: RECT,
    bounds: RECT,
}
impl Overlay {
    fn create(source: Source, anchor: Anchor, open: f32) -> Option<Self> {
        let mut full = RECT::default();
        unsafe {
            if IsIconic(source.hwnd).as_bool()
                || MonitorFromWindow(source.hwnd, MONITOR_DEFAULTTONULL).is_invalid()
            {
                return None;
            }
            GetWindowRect(source.hwnd, &mut full).ok()?;
        }
        Self::bind(source, full, anchor, open)
    }

    fn bind(source: Source, full: RECT, anchor: Anchor, open: f32) -> Option<Self> {
        let bounds = envelope(full, anchor.icon)?;
        let host = Host::new(bounds, anchor.panel)?;
        let thumb = WindowThumb::bind(host.0, source.hwnd.0 as isize, source.pid)?;
        let mut layer = Self {
            thumb,
            host,
            full,
            bounds,
        };
        if !layer.show(anchor, open) {
            return None;
        }
        unsafe {
            // Keep the dock above the animation. Do not activate either HWND.
            SetWindowPos(
                layer.host.0,
                Some(anchor.panel),
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            )
            .ok()?;
        }
        Some(layer)
    }
    fn show(&mut self, anchor: Anchor, open: f32) -> bool {
        let (area, alpha) = frame(self.full, anchor.icon, self.bounds, open, anchor.calm);
        self.thumb.show(area, alpha)
    }
}

struct Transition {
    source: Source,
    anchor: Anchor,
    motion: Motion,
    last: f32,
    acknowledged: bool,
    layer: Option<Overlay>,
}
impl Transition {
    // After Windows has restored the owner, a move or a switch to an
    // unrelated app takes precedence over the remaining frames.
    fn still_current(&self) -> bool {
        if !self.acknowledged {
            return true;
        }
        let h = self.source.hwnd;
        unsafe {
            if IsIconic(h).as_bool() != self.motion.minimize {
                return false;
            }
            if self.motion.minimize {
                return true;
            }
            let front = GetForegroundWindow();
            let mut r = RECT::default();
            (front == h || GetAncestor(front, GA_ROOTOWNER) == h)
                && GetWindowRect(h, &mut r).is_ok()
                && self.layer.as_ref().is_some_and(|layer| layer.full == r)
        }
    }

    fn advance(&mut self, now: Instant) -> bool {
        let Some(open) = self.motion.sample(now) else {
            return false;
        };
        let h = self.source.hwnd;
        if Source::read(h, self.source.pid) != Some(self.source)
            || shell::pid(self.anchor.panel) != std::process::id()
            || !unsafe { IsWindowVisible(self.anchor.panel) }.as_bool()
        {
            return false;
        }
        if !self.still_current() {
            return false;
        }
        if !self.acknowledged && unsafe { IsIconic(h) }.as_bool() != self.motion.minimize {
            // The async command may still be queued on the owner's UI thread.
            return now.saturating_duration_since(self.motion.since) < ACK_LIMIT;
        }
        self.acknowledged = true;
        self.last = open;
        if let Some(layer) = self.layer.as_mut() {
            return layer.show(self.anchor, open);
        }
        // For a restore wait for the real screen rect. A minimized HWND can
        // be at -32000 and rcNormalPosition misses maximized and snapped bounds.
        self.layer = Overlay::create(self.source, self.anchor, open);
        self.layer.is_some()
    }
}

struct Launch {
    key: String,
    anchor: Anchor,
    until: Instant,
}

#[derive(Default)]
pub(crate) struct Controller {
    launch: Option<Launch>,
    anchor: Option<Anchor>,
    active: Option<Transition>,
}
impl Controller {
    pub fn anchor(
        &mut self,
        panel: HWND,
        screen: Screen,
        hit: Rect,
        calm: bool,
        sizes: crate::sizing::Sizes,
    ) {
        self.launch = None;
        self.anchor = Some(Anchor {
            panel,
            icon: icon_rect(screen, hit, sizes),
            calm,
        });
    }
    // A pin can be clicked before its application has a window. Wait for
    // the first matching foreground HWND in the regular task list update.
    // Watching a launch never activates, minimizes or repositions an app.
    pub fn watch_launch(&mut self, key: &str) {
        self.active = None;
        self.launch = self
            .anchor
            .take()
            .filter(|_| !key.is_empty())
            .map(|anchor| Launch {
                key: key.to_owned(),
                anchor,
                until: Instant::now() + Duration::from_secs(4),
            });
    }
    pub fn launch_key(&self) -> Option<&str> {
        self.launch.as_ref().map(|launch| launch.key.as_str())
    }
    pub fn appeared(&mut self, handle: isize, pid: u32) {
        let Some(launch) = self.launch.take() else {
            return;
        };
        let now = Instant::now();
        if now >= launch.until || !system_motion() {
            return;
        }
        let Some(source) = Source::read(HWND(handle as _), pid) else {
            return;
        };
        if unsafe { GetForegroundWindow() } != source.hwnd
            || shell::pid(launch.anchor.panel) != std::process::id()
        {
            return;
        }
        let anchor = launch.anchor;
        let Some(layer) = Overlay::create(source, anchor, 0.) else {
            return;
        };
        self.active = Some(Transition {
            source,
            anchor,
            motion: Motion::new(Instant::now(), 0., false, anchor.calm),
            last: 0.,
            acknowledged: true,
            layer: Some(layer),
        });
    }
    pub fn running(&self) -> bool {
        self.active.is_some()
    }
    pub fn cancel(&mut self) {
        self.launch = None;
        self.anchor = None;
        self.active = None;
    }
    pub fn tick(&mut self, now: Instant, enabled: bool) {
        // A hit is valid for one input dispatch only.
        self.anchor = None;
        if !enabled || self.launch.as_ref().is_some_and(|l| now >= l.until) {
            self.launch = None;
        }
        if !enabled || self.active.as_mut().is_some_and(|t| !t.advance(now)) {
            self.active = None;
        }
    }
    pub fn reverse_target(&self) -> Option<(isize, u32, bool)> {
        let active = self.active.as_ref()?;
        self.anchor?;
        active.motion.sample(Instant::now())?;
        let src = active.source;
        (active.still_current() && Source::read(src.hwnd, src.pid) == Some(src)).then_some((
            src.hwnd.0 as isize,
            src.pid,
            !active.motion.minimize,
        ))
    }
    pub fn begin(&mut self, handle: isize, pid: u32, minimize: bool) {
        let old = self.active.take();
        let Some(anchor) = self.anchor.take() else {
            return;
        };
        let Some(source) = Source::read(HWND(handle as _), pid) else {
            return;
        };
        if !system_motion() || shell::pid(anchor.panel) != std::process::id() {
            return;
        }
        let now = Instant::now();
        if let Some(mut t) = old
            && t.source == source
            && t.anchor == anchor
            && t.motion.minimize != minimize
            && t.motion.sample(now).is_some()
            && t.still_current()
        {
            t.motion = Motion::new(now, t.last, minimize, anchor.calm);
            t.acknowledged = false;
            self.active = Some(t);
            return;
        }
        if unsafe { IsIconic(source.hwnd) }.as_bool() == minimize {
            return;
        }
        let from = if minimize { 1. } else { 0. };
        let layer = if minimize {
            let Some(layer) = Overlay::create(source, anchor, from) else {
                return;
            };
            Some(layer)
        } else {
            None
        };
        self.active = Some(Transition {
            source,
            anchor,
            motion: Motion::new(Instant::now(), from, minimize, anchor.calm),
            last: from,
            acknowledged: false,
            layer,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn pending_launch_is_bounded_and_stale_anchor_never_restores_a_window() {
        let mut fx = Controller::default();
        fx.anchor(
            HWND::default(),
            Screen::default(),
            Rect::new(15., 18., 30., 30.),
            false,
            Default::default(),
        );
        fx.watch_launch("test");
        assert_eq!(fx.launch_key(), Some("test"));
        assert!(!fx.running());
        fx.tick(Instant::now() + Duration::from_secs(5), true);
        assert!(fx.launch_key().is_none());
        fx.watch_launch("orphan");
        assert!(fx.launch_key().is_none());
        fx.anchor(
            HWND::default(),
            Screen::default(),
            Rect::new(15., 18., 30., 30.),
            false,
            Default::default(),
        );
        fx.watch_launch("test");
        fx.tick(Instant::now(), false);
        assert!(fx.launch_key().is_none());
    }
    #[test]
    fn icon_uses_presented_canvas_and_monitor_dpi_once() {
        let hit = Rect::new(110., 510., 37., 44.);
        let wide = Screen {
            left: -3440,
            top: -420,
            width: 3440,
            height: 1440,
            dpi: 1.25,
            reserved: 48.,
            reserved_top: 0.,
        };
        assert_eq!(
            icon_rect(wide, hit, Default::default()),
            rect(-3296, 228, -3263, 261)
        );
        // A hit near the lower row on a wide second display must retain the
        // physical destination it had before the top rail was introduced.
        assert_eq!(
            icon_rect(
                wide,
                Rect {
                    x: 535.6,
                    y: 1043.6,
                    ..hit
                },
                Default::default()
            ),
            rect(-2764, 895, -2731, 928)
        );
        let upper = Screen {
            left: 0,
            top: -2160,
            width: 3840,
            height: 2160,
            dpi: 3.,
            reserved: 48.,
            reserved_top: 0.,
        };
        assert_eq!(
            icon_rect(upper, hit, Default::default()),
            rect(347, -604, 425, -526)
        );
        assert_eq!(
            icon_rect(upper, Rect { y: 612., ..hit }, Default::default()),
            rect(347, -298, 425, -220)
        );
        for icon in [18, 26, 32] {
            for spacing in [5, 11, 20] {
                let sizes = crate::sizing::Sizes {
                    icon,
                    spacing,
                    ..Default::default()
                };
                let plain = icon_rect(
                    upper,
                    Rect {
                        w: sizes.icon_step(),
                        ..hit
                    },
                    sizes,
                );
                let titled = icon_rect(upper, Rect { w: 140., ..hit }, sizes);
                assert_eq!(plain, titled);
                assert_eq!(plain.right - plain.left, i32::from(icon) * 3);
            }
        }
    }

    #[test]
    fn frame_crosses_displays_without_clipping_or_negative_local_coordinates() {
        let full = rect(-3840, -900, 0, 1260);
        let icon = rect(917, 1024, 944, 1051);
        let bounds = envelope(full, icon).unwrap();
        for calm in [false, true] {
            assert_eq!(
                frame(full, icon, bounds, 0., calm),
                (rect(4757, 1924, 4784, 1951), 0)
            );
            assert_eq!(
                frame(full, icon, bounds, 1., calm),
                (rect(0, 0, 3840, 2160), 255)
            );
            let mut alpha = 0;
            for i in 0..=100 {
                let (r, a) = frame(full, icon, bounds, i as f32 / 100., calm);
                assert!(r.left >= 0 && r.top >= 0 && r.left < r.right && r.top < r.bottom);
                assert!(r.right <= 4784 && r.bottom <= 2160);
                assert!(a >= alpha);
                alpha = a;
            }
        }
        let normal = frame(full, icon, bounds, 0.5, false).0;
        let reduced = frame(full, icon, bounds, 0.5, true).0;
        assert!(normal.top < reduced.top);
    }

    #[test]
    fn implausible_window_bounds_never_allocate_a_surface() {
        let icon = rect(500, 1010, 528, 1038);
        assert!(envelope(rect(-32000, -32000, -31850, -31970), icon).is_none());
        assert!(envelope(rect(i32::MIN, 0, i32::MAX, 700), icon).is_none());
        assert!(envelope(rect(-7000, 0, 0, 5200), icon).is_none());
        assert!(envelope(rect(640, 250, 600, 700), icon).is_none());
        assert!(envelope(rect(-3840, 0, 3840, 2160), icon).is_some());
    }

    #[test]
    fn reversed_leg_begins_at_last_presented_frame_in_both_modes() {
        let now = Instant::now();
        for calm in [false, true] {
            let down = Motion::new(now, 1., true, calm);
            assert_eq!(down.sample(now), Some(1.));
            let at = now + Duration::from_millis(59);
            let open = down.sample(at).unwrap();
            assert!(open > 0. && open < 1.);
            let later = at + Duration::from_millis(12);
            let up = Motion::new(later, open, false, calm);
            assert!((up.sample(later).unwrap() - open).abs() < 0.00001);
            let mut last = open;
            for i in 1..=250 {
                let Some(next) = up.sample(later + Duration::from_millis(i)) else {
                    break;
                };
                assert!(next >= last - 1e-6 && next <= 1.);
                last = next;
            }
            assert!(last > 0.995);
            assert!(up.sample(later + Duration::from_millis(250)).is_none());
            assert_eq!(
                down.sample(now + Duration::from_millis(145)).is_none(),
                calm
            );
            assert!(down.sample(now + Duration::from_secs(2)).is_none());
        }
    }

    #[test]
    fn disabled_motion_drops_pending_restore_and_forgets_the_anchor() {
        let now = Instant::now();
        let mut controller = Controller::default();
        controller.anchor(
            HWND::default(),
            Screen::default(),
            Rect::default(),
            false,
            Default::default(),
        );
        controller.active = Some(Transition {
            source: Source {
                hwnd: HWND::default(),
                pid: 0,
                tid: 0,
            },
            anchor: controller.anchor.unwrap(),
            motion: Motion::new(now, 0., false, false),
            last: 0.,
            acknowledged: false,
            layer: None,
        });
        assert!(controller.running());
        controller.tick(now, false);
        assert!(!controller.running() && controller.anchor.is_none());
        controller.cancel();
        assert!(controller.reverse_target().is_none());
    }

    pub(super) fn offscreen_fixture() -> (Host, Source, RECT) {
        unsafe {
            let x =
                GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN) + 600;
            let y = GetSystemMetrics(SM_YVIRTUALSCREEN) + 100;
            let fixture = Host(
                CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    w!("STATIC"),
                    w!("Orbita"),
                    WS_POPUP,
                    x,
                    y,
                    640,
                    380,
                    None,
                    None,
                    None,
                    None,
                )
                .unwrap(),
            );
            // The test window doubles as the Z-order reference. The entire
            // flight is outside the virtual screen and behind this bottom HWND.
            let source = Source {
                hwnd: fixture.0,
                pid: std::process::id(),
                tid: GetWindowThreadProcessId(fixture.0, None),
            };
            let offscreen = |h| MonitorFromWindow(h, MONITOR_DEFAULTTONULL).is_invalid();
            assert!(offscreen(fixture.0));
            SetWindowPos(
                fixture.0,
                Some(HWND_BOTTOM),
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            )
            .unwrap();
            assert!(offscreen(fixture.0));
            let mut full = RECT::default();
            GetWindowRect(fixture.0, &mut full).unwrap();
            (fixture, source, full)
        }
    }

    #[test]
    #[ignore = "requires a Windows desktop with DWM composition"]
    fn offscreen_dock_thumbnail_lifecycle() {
        unsafe {
            let before = GetForegroundWindow();
            let (fixture, source, full) = offscreen_fixture();
            let offscreen = |h| MonitorFromWindow(h, MONITOR_DEFAULTTONULL).is_invalid();
            let original_style = GetWindowLongW(fixture.0, GWL_EXSTYLE);
            let anchor = Anchor {
                panel: fixture.0,
                icon: rect(
                    full.left + 124,
                    full.bottom + 50,
                    full.left + 151,
                    full.bottom + 77,
                ),
                calm: false,
            };
            let mut layer = Overlay::bind(source, full, anchor, 1.).expect("register thumbnail");
            let h = layer.host.0;
            assert!(offscreen(h) && IsWindowVisible(h).as_bool());
            let flags = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
            assert_eq!(GetWindowLongW(h, GWL_EXSTYLE) as u32 & flags.0, flags.0);
            assert_eq!(GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0, 0);
            assert_eq!(
                SendMessageW(h, WM_NCHITTEST, None, None).0,
                HTTRANSPARENT as isize
            );
            assert_eq!(
                SendMessageW(h, WM_MOUSEACTIVATE, None, None).0,
                MA_NOACTIVATE as isize
            );
            for open in [0.83, 0.51, 0.24, 0.04, 0.19, 0.61, 0.95, 1.] {
                assert!(layer.show(anchor, open));
            }
            assert_eq!(GetWindowLongW(fixture.0, GWL_EXSTYLE), original_style);
            drop(fixture);
            assert!(!layer.show(anchor, 0.33));
            drop(layer);
            assert!(!IsWindow(Some(h)).as_bool());
            assert_eq!(GetForegroundWindow(), before);
        }
    }
}
