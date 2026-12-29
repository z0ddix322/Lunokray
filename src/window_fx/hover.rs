//! Full-size preview of a single dock card. DWM owns the image, including the
//! last available frame of a minimized window. Only our own popups move.
use super::{Host, Source, WindowThumb, envelope, shell, smooth, system_motion};
use std::{mem::size_of, time::Instant};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{
            Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
            Gdi::*,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    core::{BOOL, PCWSTR, w},
};

const CLASS: PCWSTR = w!("Orbita.Rust.WindowPeek.1");

// Unlike the travelling click animation, a stationary picture must never
// forward a click to controls hidden behind it. The dock stays above both
// layers and owns all hover, close, and activation decisions.
unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATEANDEAT as isize),
        WM_POINTERACTIVATE => LRESULT(PA_NOACTIVATE as isize),
        WM_NCHITTEST => LRESULT(HTCLIENT as isize),
        WM_MOUSEFIRST..=WM_MOUSELAST | WM_CONTEXTMENU | WM_CLOSE | WM_DPICHANGED => LRESULT(0),
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

fn surface(at: RECT) -> Option<Host> {
    unsafe {
        let module = HINSTANCE(GetModuleHandleW(None).ok()?.0);
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: module,
            lpszClassName: CLASS,
            hCursor: LoadCursorW(None, IDC_ARROW).ok()?,
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return None;
        }
        // Keep this window hidden until the compositor accepts the thumbnail.
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            CLASS,
            PCWSTR::null(),
            WS_POPUP,
            at.left,
            at.top,
            1,
            1,
            None,
            None,
            Some(module),
            None,
        )
        .ok()
        .map(Host)
    }
}

fn opacity(h: HWND, alpha: u8) -> Option<()> {
    unsafe { SetLayeredWindowAttributes(h, COLORREF(0), alpha, LWA_ALPHA).ok() }
}

fn place(h: HWND, after: HWND, bounds: RECT, show: bool) -> Option<()> {
    let mut flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER;
    if show {
        flags |= SWP_SHOWWINDOW;
    }
    unsafe {
        SetWindowPos(
            h,
            Some(after),
            bounds.left,
            bounds.top,
            bounds.right - bounds.left,
            bounds.bottom - bounds.top,
            flags,
        )
        .ok()
    }
}

fn overlaps(a: RECT, b: RECT) -> bool {
    a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
}

fn size(r: RECT) -> SIZE {
    SIZE {
        cx: r.right.saturating_sub(r.left),
        cy: r.bottom.saturating_sub(r.top),
    }
}

// For non-tool windows rcNormalPosition is in workspace coordinates. Shift
// only by the reserved top/left edges, retaining negative monitor origins.
fn from_workspace(r: RECT, screen: RECT, work: RECT) -> Option<RECT> {
    let dx = work.left.checked_sub(screen.left)?;
    let dy = work.top.checked_sub(screen.top)?;
    Some(RECT {
        left: r.left.checked_add(dx)?,
        right: r.right.checked_add(dx)?,
        top: r.top.checked_add(dy)?,
        bottom: r.bottom.checked_add(dy)?,
    })
}

#[derive(Clone, Copy, PartialEq)]
struct Layout {
    monitor: HMONITOR,
    display: RECT,
    work: RECT,
    window: RECT,
    extended: Option<RECT>,
    minimized: bool,
}

impl Layout {
    fn read(h: HWND) -> Option<Self> {
        unsafe {
            // MonitorFromWindow uses the pre-minimize rectangle. Never fall
            // back to the primary screen after a display disconnects.
            let monitor = MonitorFromWindow(h, MONITOR_DEFAULTTONULL);
            let mut mi = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if monitor.is_invalid() || !GetMonitorInfoW(monitor, &mut mi).as_bool() {
                return None;
            }
            let minimized = IsIconic(h).as_bool();
            let mut window = RECT::default();
            let mut extended = RECT::default();
            let extended = if minimized {
                let mut wp = WINDOWPLACEMENT {
                    length: size_of::<WINDOWPLACEMENT>() as u32,
                    ..Default::default()
                };
                GetWindowPlacement(h, &mut wp).ok()?;
                window = from_workspace(wp.rcNormalPosition, mi.rcMonitor, mi.rcWork)?;
                None
            } else {
                GetWindowRect(h, &mut window).ok()?;
                DwmGetWindowAttribute(
                    h,
                    DWMWA_EXTENDED_FRAME_BOUNDS,
                    (&raw mut extended).cast(),
                    size_of::<RECT>() as u32,
                )
                .ok()
                .map(|_| extended)
            };
            Some(Self {
                monitor,
                display: mi.rcMonitor,
                work: mi.rcWork,
                window,
                extended,
                minimized,
            })
        }
    }

    fn destination(self, image: SIZE) -> Option<RECT> {
        if image.cx <= 0 || image.cy <= 0 || !overlaps(self.window, self.display) {
            return None;
        }
        let close = |r| {
            let s = size(r);
            s.cx.abs_diff(image.cx) <= 48 && s.cy.abs_diff(image.cy) <= 48
        };
        // A minimized, formerly maximized window often has an unrelated
        // rcNormalPosition. GetWindowPlacement does not retain its flags.
        // Prefer the actual DWM extent when it matches the monitor work area.
        let frame = if self.minimized && !close(self.window) && close(self.work) {
            self.work
        } else if let Some(ext) = self.extended
            && size(ext) == image
        {
            ext
        } else {
            self.window
        };
        envelope(frame, frame)?;
        let s = size(frame);
        // Normally project 1:1, including any invisible resize borders. Fit
        // custom iconic images without stretching or cutting off their edges.
        let scale = if close(frame) {
            1.
        } else {
            (s.cx as f64 / image.cx as f64).min(s.cy as f64 / image.cy as f64)
        };
        let w = (image.cx as f64 * scale).round() as i32;
        let h = (image.cy as f64 * scale).round() as i32;
        let left = frame.left.checked_add((s.cx - w) / 2)?;
        let top = frame.top.checked_add((s.cy - h) / 2)?;
        let dest = RECT {
            left,
            top,
            right: left.checked_add(w)?,
            bottom: top.checked_add(h)?,
        };
        overlaps(dest, self.display).then_some(())?;
        envelope(dest, dest)
    }

    fn needs_shade(self, dest: RECT) -> bool {
        if envelope(self.display, self.display).is_none() {
            return false;
        }
        let area = |r| {
            let s = size(r);
            i64::from(s.cx) * i64::from(s.cy)
        };
        area(dest) * 10 < area(self.display) * 9
    }
}

fn shade_allowed() -> bool {
    let mut disabled = BOOL(0);
    unsafe {
        SystemParametersInfoW(
            SPI_GETDISABLEOVERLAPPEDCONTENT,
            0,
            Some((&raw mut disabled).cast()),
            Default::default(),
        )
        .is_ok()
            && !disabled.as_bool()
    }
}

fn alpha(start: Option<Instant>, now: Instant) -> u8 {
    let Some(t) = start else { return 255 };
    let amount = smooth(now.saturating_duration_since(t).as_secs_f32() / 0.110);
    (88. + amount * 167.).round() as u8
}

struct Preview {
    // Drop the DWM relationship first and release the two local HWNDs last.
    thumb: WindowThumb,
    image: Host,
    shade: Option<Host>,
    bar: HWND,
    source: Source,
    layout: Layout,
    local: RECT,
    since: Option<Instant>,
    opacity: u8,
}
impl Preview {
    fn bind(bar: HWND, source: Source, layout: Layout, since: Option<Instant>) -> Option<Self> {
        let image = surface(layout.window)?;
        let mut thumb = WindowThumb::bind(image.0, source.hwnd.0 as isize, source.pid)?;
        let dest = layout.destination(thumb.size()?)?;
        let local = RECT {
            right: size(dest).cx,
            bottom: size(dest).cy,
            ..Default::default()
        };
        // A non-topmost popup at HWND_TOP is below *every* topmost dock,
        // including a second monitor's dock. A review panel is non-topmost.
        let after = if unsafe { GetWindowLongW(bar, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST.0 != 0 {
            HWND_TOP
        } else {
            bar
        };
        let a = if since.is_some() { 88 } else { 255 };
        opacity(image.0, a)?;
        place(image.0, after, dest, false)?;
        if !thumb.show(local, 255) {
            return None;
        }
        place(image.0, after, dest, true)?;
        let shade = (layout.needs_shade(dest) && shade_allowed())
            .then(|| {
                let shade = surface(layout.display)?;
                opacity(shade.0, a / 4)?;
                place(shade.0, image.0, layout.display, true)?;
                Some(shade)
            })
            .flatten();
        Some(Self {
            thumb,
            image,
            shade,
            bar,
            source,
            layout,
            local,
            since,
            opacity: a,
        })
    }

    fn refresh(&mut self, now: Instant, motion: bool) -> bool {
        // WindowThumb rechecks the owner and cloaking even when its geometry
        // is unchanged. DWM updates the contents independently of this tick.
        if !unsafe { IsWindowVisible(self.image.0) }.as_bool() || !self.thumb.show(self.local, 255)
        {
            return false;
        }
        if !motion {
            self.since = None;
        }
        let a = alpha(self.since, now);
        if a != self.opacity {
            if opacity(self.image.0, a).is_none() {
                return false;
            }
            if self
                .shade
                .as_ref()
                .is_some_and(|s| opacity(s.0, a / 4).is_none())
            {
                self.shade = None;
            }
            self.opacity = a;
        }
        true
    }
}

#[derive(Default)]
pub(crate) struct Hover {
    current: Option<Preview>,
}

impl Hover {
    pub(crate) fn update(
        &mut self,
        bar: HWND,
        handle: isize,
        pid: u32,
        now: Instant,
        motion: bool,
    ) -> bool {
        let mut old = self.current.take();
        if shell::pid(bar) != std::process::id() || !unsafe { IsWindowVisible(bar) }.as_bool() {
            return false;
        }
        let Some(source) = Source::read(HWND(handle as _), pid) else {
            return false;
        };
        let Some(layout) = Layout::read(source.hwnd) else {
            return false;
        };
        if let Some(p) = &mut old
            && p.source.hwnd == source.hwnd
        {
            if p.source != source
                || p.bar != bar
                || p.layout.monitor != layout.monitor
                || p.layout.display != layout.display
            {
                return false;
            }
            if p.layout == layout {
                if !p.refresh(now, motion) {
                    return false;
                }
                self.current = old;
                return true;
            }
        }
        // Remove the previous source before registering a neighbouring card.
        let fade = old.is_none() && motion && system_motion();
        drop(old);
        self.current = Preview::bind(bar, source, layout, fade.then_some(now));
        self.shown()
    }

    pub(crate) fn clear(&mut self) {
        self.current = None;
    }

    pub(crate) fn shown(&self) -> bool {
        self.current.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    fn minimized() -> Layout {
        let display = rect(-3840, -2160, 0, 0);
        let work = rect(-3750, -2100, 0, 0);
        let window = from_workspace(rect(-3200, -1800, -2300, -1200), display, work).unwrap();
        Layout {
            monitor: HMONITOR::default(),
            display,
            work,
            window,
            extended: None,
            minimized: true,
        }
    }

    #[test]
    fn minimized_placement_keeps_negative_screen_origin_and_reserved_edges() {
        let l = minimized();
        let natural = rect(-3110, -1740, -2210, -1140);
        assert_eq!(l.destination(size(natural)), Some(natural));
        assert!(l.needs_shade(natural));
        let both_edges = rect(40, 30, 1500, 990);
        let invalid = rect(i32::MAX - 5, 0, i32::MAX, 80);
        assert_eq!(
            from_workspace(invalid, rect(0, 0, 1600, 1000), both_edges),
            None
        );
    }

    #[test]
    fn minimized_maximized_image_uses_monitor_work_area() {
        let l = minimized();
        assert_ne!(l.window, l.work);
        assert_eq!(l.destination(size(l.work)), Some(l.work));
        assert!(!l.needs_shade(l.work));
    }

    #[test]
    fn visible_windows_use_matching_dwm_frame_without_double_scaling() {
        let mut l = minimized();
        l.minimized = false;
        let ext = rect(-3102, -1740, -2218, -1148);
        l.extended = Some(ext);
        assert_eq!(l.destination(size(ext)), Some(ext));
        assert_eq!(l.destination(size(l.window)), Some(l.window));
        // A custom iconic image must be centred and fitted without a crop.
        assert_eq!(
            l.destination(SIZE { cx: 300, cy: 300 }),
            Some(rect(-2960, -1740, -2360, -1140))
        );
    }

    #[test]
    fn missing_monitor_or_compositor_frame_stops_preview() {
        let mut l = minimized();
        assert!(l.destination(SIZE::default()).is_none());
        l.window = rect(-32000, -32000, -31500, -31700);
        assert!(l.destination(size(l.window)).is_none());
        l.window = rect(0, 0, 800, 700);
        assert!(l.destination(size(l.window)).is_none());
        assert!(!Hover::default().shown());
    }

    #[test]
    fn disabled_motion_shows_the_full_frame_immediately() {
        let now = Instant::now();
        assert_eq!(alpha(None, now), 255);
        let start = Some(now);
        let end = now + Duration::from_millis(110);
        assert_eq!(alpha(start, now), 88);
        assert!((89..255).contains(&alpha(start, now + Duration::from_millis(50))));
        assert_eq!(alpha(start, end), 255);
    }

    #[test]
    #[ignore = "requires a Windows desktop with DWM composition"]
    fn offscreen_hover_thumbnail_lifecycle() {
        unsafe {
            let before = GetForegroundWindow();
            let (fixture, source, window) = super::super::tests::offscreen_fixture();
            let original = GetWindowLongW(fixture.0, GWL_EXSTYLE);
            let display = rect(
                window.left,
                window.top,
                window.right + 200,
                window.bottom + 140,
            );
            let layout = Layout {
                monitor: HMONITOR::default(),
                display,
                work: display,
                window,
                extended: None,
                minimized: false,
            };
            let now = Instant::now();
            let active = Preview::bind(fixture.0, source, layout, Some(now)).unwrap();
            let mut hover = Hover {
                current: Some(active),
            };
            assert!(hover.shown());
            let preview = hover.current.as_mut().unwrap();
            let h = preview.image.0;
            let shade = preview.shade.as_ref().map(|s| s.0);
            let mut actual = RECT::default();
            GetWindowRect(h, &mut actual).unwrap();
            assert_eq!(actual, window);
            for popup in [Some(h), shade].into_iter().flatten() {
                assert!(MonitorFromWindow(popup, MONITOR_DEFAULTTONULL).is_invalid());
                assert!(IsWindowVisible(popup).as_bool());
                let style = GetWindowLongW(popup, GWL_EXSTYLE) as u32;
                assert_eq!(style & (WS_EX_TRANSPARENT.0 | WS_EX_TOPMOST.0), 0);
                assert_ne!(style & WS_EX_NOACTIVATE.0, 0);
                assert_eq!(
                    SendMessageW(popup, WM_NCHITTEST, None, None).0,
                    HTCLIENT as isize
                );
                assert_eq!(
                    SendMessageW(popup, WM_MOUSEACTIVATE, None, None).0,
                    MA_NOACTIVATEANDEAT as isize
                );
                assert_eq!(
                    SendMessageW(popup, WM_POINTERACTIVATE, None, None).0,
                    PA_NOACTIVATE as isize
                );
            }
            assert!(preview.refresh(now + Duration::from_millis(55), true));
            assert!(preview.refresh(now + Duration::from_millis(120), true));
            assert_eq!(preview.opacity, 255);
            assert_eq!(GetWindowLongW(fixture.0, GWL_EXSTYLE), original);
            GetWindowRect(fixture.0, &mut actual).unwrap();
            assert_eq!(actual, window);
            drop(fixture);
            assert!(!preview.refresh(now + Duration::from_millis(130), true));
            hover.clear();
            assert!(!hover.shown());
            assert!(!IsWindow(Some(h)).as_bool());
            assert!(shade.is_none_or(|s| !IsWindow(Some(s)).as_bool()));
            assert_eq!(GetForegroundWindow(), before);
        }
    }
}
