//! Chromium media controls, scoped to a confirmed native browser toolbar.
//! Keep focus on the user's existing application. Never send a global key,
//! move the real cursor, change the host window placement or open a tab.
use super::*;
use windows::Win32::{
    Foundation::{POINT, WPARAM},
    Graphics::Gdi::ScreenToClient,
    UI::HiDpi::GetDpiForWindow,
};

fn bounds(w: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(w, &mut r) }.ok()?;
    Some(r)
}
fn centre(w: HWND, b: &IUIAutomationElement) -> Option<(POINT, RECT)> {
    unsafe {
        if !enabled(b)
            || b.CurrentControlType().ok()? != UIA_ButtonControlTypeId
            || b.CurrentProcessId().ok()? as u32 != process(w).0
        {
            return None;
        }
        let r = b.CurrentBoundingRectangle().ok()?;
        if !(8..=280).contains(&(r.right - r.left)) || !(8..=280).contains(&(r.bottom - r.top)) {
            return None;
        }
        let mut pt = POINT {
            x: (r.left + r.right) / 2,
            y: (r.top + r.bottom) / 2,
        };
        let mut client = RECT::default();
        GetClientRect(w, &mut client).ok()?;
        if !ScreenToClient(w, &mut pt).as_bool()
            || pt.x < 0
            || pt.y < 0
            || pt.x >= client.right.min(32767)
            || pt.y >= client.bottom.min(32767)
        {
            return None;
        }
        Some((pt, r))
    }
}
fn press(t: &Target, w: HWND, b: &IUIAutomationElement, hover: bool) -> bool {
    let Some((point, r)) = centre(w, b) else {
        return false;
    };
    if process(w) != (t.pid, t.thread) || !modifier_free() {
        return false;
    }
    let pos = LPARAM((point.x | (point.y << 16)) as isize);
    unsafe {
        if hover {
            if PostMessageW(Some(w), WM_MOUSEMOVE, WPARAM(0), pos).is_err() {
                return false;
            }
            thread::sleep(Duration::from_millis(32));
        }
        // Reconfirm the exact UIA rectangle after rollover and before pointer
        // down. In particular, never dispatch to a document or a reused HWND.
        if !t.alive()
            || process(w) != (t.pid, t.thread)
            || !modifier_free()
            || centre(w, b) != Some((point, r))
        {
            return false;
        }
        PostMessageW(Some(w), WM_LBUTTONDOWN, WPARAM(1), pos).is_ok()
            && PostMessageW(Some(w), WM_LBUTTONUP, WPARAM(0), pos).is_ok()
    }
}
fn minimized(h: HWND) -> bool {
    unsafe { IsIconic(h) }.as_bool()
}
fn host_state(t: &Target, iconic: bool) -> bool {
    t.alive() && minimized(t.hwnd) == iconic
}

// Chrome exposes its native toolbar through both UIA and MSAA. A minimized
// window has no useful client rectangle. Match the exact UIA button to its
// accessible object instead of translating a click into a collapsed window.
fn msaa_button(c: &Chrome<'_>, r: RECT, label: &str) -> Option<IAccessible> {
    use windows::Win32::System::Variant::VARIANT;
    use windows::core::Interface;
    let child = VARIANT::from(0i32);
    let mut stack = vec![(media_tag::from_window(c.target.hwnd)?, 0usize, false)];
    let mut seen = 0;
    while let Some((a, depth, toolbar)) = stack.pop() {
        seen += 1;
        if seen > 340 || depth > 16 || Instant::now() >= c.until {
            return None;
        }
        let Some(role) = unsafe { a.get_accRole(&child) }
            .ok()
            .and_then(|v| i32::try_from(&v).ok().map(|n| n as u32))
        else {
            continue;
        };
        if role == ROLE_SYSTEM_PUSHBUTTON && toolbar {
            let (mut x, mut y, mut w, mut h) = (0, 0, 0, 0);
            if unsafe { a.accLocation(&mut x, &mut y, &mut w, &mut h, &child) }.is_ok()
                && (x, y, w, h) == (r.left, r.top, r.right - r.left, r.bottom - r.top)
                && unsafe { a.get_accName(&child) }.is_ok_and(|s| s == label)
            {
                #[cfg(feature = "review")]
                println!("msaa_nodes={seen}");
                return Some(a);
            }
            continue;
        }
        // Never descend into documents, tabs, menus, or editable fields.
        if !matches!(
            role,
            ROLE_SYSTEM_PANE
                | ROLE_SYSTEM_TOOLBAR
                | ROLE_SYSTEM_GROUPING
                | ROLE_SYSTEM_WINDOW
                | ROLE_SYSTEM_CLIENT
                | ROLE_SYSTEM_APPLICATION
        ) {
            continue;
        }
        let count = unsafe { a.accChildCount() }.unwrap_or(0);
        if (1..=90).contains(&count) {
            for i in (1..=count).rev() {
                if Instant::now() >= c.until {
                    return None;
                }
                if let Ok(ch) = unsafe { a.get_accChild(&VARIANT::from(i)) }
                    .and_then(|c| c.cast::<IAccessible>())
                {
                    stack.push((ch, depth + 1, toolbar || role == ROLE_SYSTEM_TOOLBAR));
                }
            }
        }
    }
    None
}

fn collapsed_anchor(c: &Chrome<'_>, anchor: &IUIAutomationElement) -> Option<(RECT, IAccessible)> {
    let t = c.target;
    let title = name(anchor);
    if !toolbar_label(&title) || class(anchor) != "MediaToolbarButtonView" || !host_state(t, true) {
        return None;
    }
    let r = unsafe { anchor.CurrentBoundingRectangle() }.ok()?;
    if !(8..=280).contains(&(r.right - r.left)) || !(8..=280).contains(&(r.bottom - r.top)) {
        return None;
    }
    let a = msaa_button(c, r, &title)?;
    if !host_state(t, true)
        || unsafe { anchor.CurrentBoundingRectangle() }.ok()? != r
        || !enabled(anchor)
    {
        return None;
    }
    Some((r, a))
}

fn near_anchor(r: RECT, at: RECT, scale: f32) -> bool {
    let w = (r.right - r.left) as f32 / scale;
    let h = (r.bottom - r.top) as f32 / scale;
    let pad = (96. * scale) as i32;
    (255. ..=640.).contains(&w)
        && (85. ..=2100.).contains(&h)
        && at.left <= r.right + pad
        && at.right >= r.left - pad
        && ((r.top - at.bottom).abs() <= pad || (r.bottom - at.top).abs() <= pad)
}
/// If a partly off-screen Chrome frame has its toolbar beyond a display
/// edge, Chrome clamps the media popup to that edge. Keep requiring the
/// right popup size and anchor height before moving an unpainted window.
fn clamped_anchor(r: RECT, at: RECT, scale: f32, screen: crate::shell::Screen) -> bool {
    let edge = screen.left + screen.width;
    let limit = screen.top + screen.height;
    if r.top >= limit || r.bottom <= screen.top || at.top >= limit || at.bottom <= screen.top {
        return false;
    }
    let tolerance = scale.ceil() as i32;
    let x = if at.left >= edge && r.right.abs_diff(edge) <= tolerance as u32 {
        edge
    } else if at.right <= screen.left && r.left.abs_diff(screen.left) <= tolerance as u32 {
        screen.left
    } else {
        return false;
    };
    near_anchor(
        r,
        RECT {
            left: x,
            right: x,
            ..at
        },
        scale,
    )
}
fn desktop() -> RECT {
    unsafe {
        let left = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let top = GetSystemMetrics(SM_YVIRTUALSCREEN);
        RECT {
            left,
            top,
            right: left + GetSystemMetrics(SM_CXVIRTUALSCREEN),
            bottom: top + GetSystemMetrics(SM_CYVIRTUALSCREEN),
        }
    }
}

// Use the closest edge, keeping the transient dialog near its source display.
// Crossing onto another DPI can recreate the Chromium view during selection.
fn park(r: RECT, desk: RECT) -> POINT {
    let (x, y) = (r.left, r.top);
    let margin = 128;
    let choices = [
        (
            desk.right - r.right,
            POINT {
                x: desk.right + margin,
                y,
            },
        ),
        (
            r.left - desk.left,
            POINT {
                x: desk.left - (r.right - x) - margin,
                y,
            },
        ),
        (
            r.top - desk.top,
            POINT {
                x,
                y: desk.top - (r.bottom - y) - margin,
            },
        ),
        (
            desk.bottom - r.bottom,
            POINT {
                x,
                y: desk.bottom + margin,
            },
        ),
    ];
    choices.into_iter().min_by_key(|(d, _)| *d).unwrap().1
}
fn separate(r: RECT, desk: RECT) -> bool {
    r.right <= desk.left || r.left >= desk.right || r.bottom <= desk.top || r.top >= desk.bottom
}
struct Bubble<'a> {
    host: &'a Target,
    hwnd: HWND,
    original: RECT,
    known: bool,
    offset: POINT,
}
impl Bubble<'_> {
    fn attached(&self) -> bool {
        self.host.alive()
            && self.host.owns(self.hwnd)
            && matches!(
                class_name(self.hwnd).as_str(),
                "Chrome_WidgetWin_0" | "Chrome_WidgetWin_1" | "Chrome_WidgetWin_2"
            )
    }
    fn place(&self, x: i32, y: i32) -> bool {
        self.attached()
            && unsafe {
                SetWindowPos(
                    self.hwnd,
                    None,
                    x,
                    y,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE | SWP_NOOWNERZORDER,
                )
                .is_ok()
            }
    }
    fn outside(&self) -> bool {
        bounds(self.hwnd).is_some_and(|r| separate(r, desktop()))
    }
}
impl Drop for Bubble<'_> {
    fn drop(&mut self) {
        if !self.attached() {
            return;
        }
        if self.known {
            unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            let start = Instant::now();
            while start.elapsed() < Duration::from_millis(220) {
                if !self.attached() || !unsafe { IsWindowVisible(self.hwnd) }.as_bool() {
                    return;
                }
                thread::sleep(Duration::from_millis(7));
            }
        }
        // A non-media popup is never dismissed. If identification fails or
        // Chrome ignores the close, undo only our own displacement.
        if bounds(self.hwnd).is_some_and(|r| r.left == self.offset.x && r.top == self.offset.y) {
            let _ = self.place(self.original.left, self.original.top);
        }
    }
}
fn await_bubble<'a>(
    c: &Chrome<'a>,
    anchor: RECT,
    earlier: &[HWND],
    iconic: bool,
) -> Option<Bubble<'a>> {
    let t = c.target;
    let scale = (unsafe { GetDpiForWindow(t.hwnd) } as f32 / 96.).clamp(0.75, 5.);
    let start = Instant::now();
    let mut candidate = None;
    while start.elapsed() < Duration::from_millis(600)
        && Instant::now() < c.until
        && host_state(t, iconic)
    {
        let h = if let Some(h) = candidate {
            h
        } else {
            let next = t.all_windows()?.into_iter().find(|&w| {
                !earlier.contains(&w)
                    && t.owns(w)
                    && matches!(
                        class_name(w).as_str(),
                        "Chrome_WidgetWin_0" | "Chrome_WidgetWin_1" | "Chrome_WidgetWin_2"
                    )
                    && unsafe { GetWindowLongW(w, GWL_STYLE) } as u32 & WS_POPUP.0 != 0
                    && unsafe { GetWindowLongW(w, GWL_EXSTYLE) } as u32 & WS_EX_TOOLWINDOW.0 != 0
            });
            let Some(h) = next else {
                // The toolbar is normally built in the first few milliseconds.
                // Yield promptly instead of waiting a Windows timer tick.
                if start.elapsed() < Duration::from_millis(65) {
                    thread::yield_now()
                } else {
                    thread::sleep(Duration::from_millis(1))
                }
                continue;
            };
            candidate = Some(h);
            h
        };
        let r = bounds(h)?;
        if r.right <= r.left || r.bottom <= r.top {
            if start.elapsed() < Duration::from_millis(70) {
                thread::yield_now()
            } else {
                thread::sleep(Duration::from_millis(2))
            }
            continue;
        }
        let outside = separate(r, desktop());
        #[cfg(feature = "review")]
        if iconic {
            println!(
                "minimized_popup=true scale={scale} matches={} outside={outside}",
                near_anchor(r, anchor, scale)
            );
        }
        if !(near_anchor(r, anchor, scale)
            || iconic && outside
            || !iconic
                && crate::shell::Screen::all()
                    .into_iter()
                    .any(|s| clamped_anchor(r, anchor, scale, s)))
        {
            // A provisional rectangle can arrive before WM_DPICHANGED. Do
            // not reposition an unknown popup. A real media dialog can be
            // identified directly once its native controls are available.
            if !unsafe { IsWindowVisible(h) }.as_bool() || c.dialog(h).is_none() {
                if !t.owns(h) {
                    candidate = None;
                }
                thread::sleep(Duration::from_millis(4));
                continue;
            }
        }
        let offset = if outside {
            POINT {
                x: r.left,
                y: r.top,
            }
        } else {
            park(r, desktop())
        };
        let mut popup = Bubble {
            host: t,
            hwnd: h,
            original: r,
            known: false,
            offset,
        };
        #[cfg(feature = "review")]
        let before_show = !unsafe { IsWindowVisible(h) }.as_bool();
        if !outside && !popup.place(offset.x, offset.y) {
            return None;
        }
        #[cfg(feature = "review")]
        if std::env::var_os("ORBITA_PIP_REVIEW").is_some() {
            println!(
                "popup_before_show={before_show} at_ms={}",
                start.elapsed().as_millis()
            );
        }
        while start.elapsed() < Duration::from_millis(950)
            && Instant::now() < c.until
            && popup.attached()
        {
            if unsafe { IsWindowVisible(h) }.as_bool() && c.dialog(h).is_some() {
                popup.known = true;
                if popup.outside() || popup.place(offset.x, offset.y) && popup.outside() {
                    return Some(popup);
                }
                return None;
            }
            thread::sleep(Duration::from_millis(9));
        }
        return None;
    }
    None
}

// A newly created window can cross a monitor boundary at the wrong DPI.
// Correct only a verified new PiP overflowing the work area. Never change
// an already placed player or the browser's own normal/minimized bounds.
fn fit_frame(r: RECT, screens: &[crate::shell::Screen]) -> Option<RECT> {
    let overlap = |s: &&crate::shell::Screen| {
        let w = (r.right.min(s.left + s.width) - r.left.max(s.left)).max(0);
        let h = (r.bottom.min(s.top + s.height) - r.top.max(s.top)).max(0);
        i64::from(w) * i64::from(h)
    };
    let s = screens.iter().max_by_key(overlap)?;
    let s = if overlap(&s) > 0 { s } else { screens.first()? };
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w < 100 || h < 60 || s.width < 320 || s.height < 200 {
        return None;
    }
    let edge = s.left + s.width;
    let head = s.top + (s.reserved_top * s.dpi).round() as i32;
    let foot = s.top + s.height - (s.reserved * s.dpi).round() as i32;
    if r.left >= s.left && r.top >= head && r.right <= edge && r.bottom <= foot {
        return None;
    }
    let pad = (8. * s.dpi).round() as i32;
    let max_w = s.width - 2 * pad;
    let max_h = foot - head - 2 * pad;
    if max_w < 160 || max_h < 90 {
        return None;
    }
    let mut factor = 1.0_f32
        .min(max_w as f32 / w as f32)
        .min(max_h as f32 / h as f32);
    if s.dpi > 1.
        && (w > s.width / 2 || h > s.height / 2)
        && (r.right > edge + pad || r.bottom > foot + pad)
    {
        factor = factor.min((1. / s.dpi).max(270. * s.dpi / w as f32));
    }
    let w = ((w as f32 * factor).round() as i32).clamp(1, max_w);
    let h = ((h as f32 * factor).round() as i32).clamp(1, max_h);
    let left = r.left.clamp(s.left + pad, edge - pad - w);
    let top = r.top.clamp(head + pad, foot - pad - h);
    Some(RECT {
        left,
        top,
        right: left + w,
        bottom: top + h,
    })
}
fn contain_new_frame(t: &Target, frame: HWND) {
    let screens = crate::shell::Screen::all();
    let mut last = None;
    for _ in 0..6 {
        thread::sleep(Duration::from_millis(22));
        if !t.alive() || process(frame) != (t.pid, t.thread) || !modifier_free() {
            return;
        }
        let Some(r) = bounds(frame) else {
            return;
        };
        let stable = last == Some(r);
        last = Some(r);
        if !stable {
            continue;
        }
        let Some(place) = fit_frame(r, &screens) else {
            continue;
        };
        if active_mini(t.hwnd.0 as _).is_some_and(|(m, _)| m == frame.0 as isize)
            && bounds(frame) == Some(r)
            && t.floating(frame)
            && frame != t.hwnd
        {
            unsafe {
                let _ = SetWindowPos(
                    frame,
                    None,
                    place.left,
                    place.top,
                    place.right - place.left,
                    place.bottom - place.top,
                    SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER,
                );
            }
        }
        break;
    }
}

fn enter(t: &Target, title: &str) -> bool {
    let Some(mut c) = Chrome::new(t) else {
        return false;
    };
    let iconic = minimized(t.hwnd);
    if iconic {
        // Cold accessibility startup and the native toolbar walk can take
        // longer on a suspended renderer. The original host must stay iconic.
        c.until = Instant::now() + Duration::from_secs(4);
    }
    let Some(button) = c.anchor() else {
        return false;
    };
    let (r, accessible) = if iconic {
        let Some((r, a)) = collapsed_anchor(&c, &button) else {
            return false;
        };
        (r, Some(a))
    } else {
        let Some((at, r)) = centre(t.hwnd, &button) else {
            return false;
        };
        if at.y > 410 {
            return false;
        }
        (r, None)
    };
    let Some(previous) = t.all_windows() else {
        return false;
    };
    if previous.iter().any(|&w| {
        unsafe { IsWindowVisible(w) }.as_bool()
            && (t.floating(w) || t.owns(w) && c.dialog(w).is_some())
    }) {
        return false;
    }
    if !host_state(t, iconic) || Instant::now() >= c.until || !modifier_free() {
        return false;
    }
    if let Some(a) = accessible {
        let child = windows::Win32::System::Variant::VARIANT::from(0i32);
        if unsafe { a.accDoDefaultAction(&child) }.is_err() {
            return false;
        }
    } else if !press(t, t.hwnd, &button, false) {
        return false;
    }
    let Some(bubble) = await_bubble(&c, r, &previous, iconic) else {
        return false;
    };
    let until = (Instant::now() + Duration::from_millis(870)).min(c.until);
    while Instant::now() < until && host_state(t, iconic) && bubble.attached() && bubble.outside() {
        if let Some(dialog) = c.dialog(bubble.hwnd)
            && let Some(btn) = c.action(&dialog, title)
            && can_enter(&btn)
            && bubble.attached()
            && bubble.outside()
        {
            if !press(t, bubble.hwnd, &btn, false) {
                return false;
            }
            // Wait for the requested PiP window, not any other popup. The
            // toolbar is closed by Bubble on every return path.
            for _ in 0..45 {
                thread::sleep(Duration::from_millis(20));
                if !t.alive() {
                    return false;
                }
                if let Some((frame, _)) = active_mini(t.hwnd.0 as isize) {
                    let mini = HWND(frame as _);
                    drop(bubble);
                    if !previous.contains(&mini) {
                        contain_new_frame(t, mini);
                    }
                    return true;
                }
            }
            return false;
        }
        thread::sleep(Duration::from_millis(25));
    }
    false
}
pub(super) fn open(t: &Target, title: &str) -> bool {
    // Chromium shares the media list across its top-level windows. Using
    // the already active host avoids Chromium activating another browser
    // window when its owned media bubble closes.
    let foreground = unsafe { GetForegroundWindow() };
    if foreground != t.hwnd
        && process(foreground) == (t.pid, t.thread)
        && let Some(peer) = Target::new(foreground.0 as _)
        && peer.browser == t.browser
        && !t.floating(foreground)
    {
        return enter(&peer, title);
    }
    if t.valid() {
        return enter(t, title);
    }
    // The global media menu can also be hosted in another already-open
    // window of the same browser. Match the exact session, not a tab index.
    let mut visible = crate::players::windows()
        .into_iter()
        .filter(|w| w.owner == t.pid && w.hwnd != t.hwnd.0 as isize)
        .filter_map(|w| Target::new(w.hwnd))
        .filter(|peer| peer.thread == t.thread && peer.browser == t.browser);
    let Some(peer) = visible.next() else {
        return enter(t, title);
    };
    if visible.next().is_some() {
        return t.alive() && enter(t, title);
    }
    t.alive() && enter(&peer, title)
}

pub(super) fn dismiss(
    c: &Chrome<'_>,
    mini: HWND,
    source: isize,
    title: &str,
    button: &IUIAutomationElement,
) -> bool {
    let t = c.target;
    let visible =
        || unsafe { IsWindowVisible(mini) }.as_bool() && process(mini) == (t.pid, t.thread);
    for attempt in 0..2 {
        let b = if attempt == 0 {
            button.clone()
        } else {
            if !visible() || !sole_active_tab(&audible_tabs(source), title) {
                break;
            }
            let Some(b) = c.overlay_button(mini) else {
                break;
            };
            b
        };
        if !t.alive() || !visible() || class(&b) != "OverlayWindowMinimizeButton" {
            break;
        }
        if !press(t, mini, &b, true) {
            continue;
        }
        let until = Instant::now() + Duration::from_millis(360);
        while Instant::now() < until && visible() {
            thread::sleep(Duration::from_millis(12));
        }
        if !visible() {
            break;
        }
    }
    let until = Instant::now() + Duration::from_millis(490);
    while Instant::now() < until && t.alive() {
        if !visible() && !audible_tabs(source).iter().any(|(_, pip)| *pip) {
            return true;
        }
        thread::sleep(Duration::from_millis(28));
    }
    false
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pip_fits_different_origins_and_leaves_valid_user_position_unchanged() {
        use crate::shell::Screen;
        let screens = [
            Screen {
                width: 1920,
                height: 1080,
                dpi: 1.,
                reserved: 48.,
                ..Default::default()
            },
            Screen {
                left: 1920,
                top: 0,
                width: 3840,
                height: 2160,
                dpi: 3.,
                reserved: 48.,
                reserved_top: 0.,
            },
            Screen {
                left: -1920,
                top: -600,
                width: 1920,
                height: 1080,
                dpi: 1.,
                reserved: 0.,
                reserved_top: 0.,
            },
        ];
        let overflow = RECT {
            left: 4806,
            top: 1434,
            right: 7362,
            bottom: 2874,
        };
        let upper = [Screen {
            reserved: 0.,
            reserved_top: 48.,
            ..screens[0]
        }];
        let cover = RECT {
            left: 35,
            top: 10,
            right: 355,
            bottom: 190,
        };
        let shifted = fit_frame(cover, &upper).unwrap();
        assert_eq!((shifted.top, shifted.bottom), (56, 236));
        assert!(fit_frame(shifted, &upper).is_none());
        let corrected = fit_frame(overflow, &screens).unwrap();
        assert_eq!(
            corrected,
            RECT {
                left: 4806,
                top: 1434,
                right: 5658,
                bottom: 1914
            }
        );
        assert!(fit_frame(corrected, &screens).is_none());
        let valid = RECT {
            left: 380,
            top: 70,
            right: 860,
            bottom: 340,
        };
        assert!(fit_frame(valid, &screens).is_none());
        let west = RECT {
            left: -2020,
            top: -80,
            right: -1540,
            bottom: 190,
        };
        let placed = fit_frame(west, &screens).unwrap();
        assert_eq!(placed.left, -1912);
        assert_eq!(placed.right - placed.left, 480);
        assert!(fit_frame(placed, &screens).is_none());
        assert!(fit_frame(overflow, &[]).is_none());
    }
    #[test]
    fn keep_bubble_outside_mixed_dpi_displays() {
        let desk = RECT {
            left: 0,
            top: 0,
            right: 5760,
            bottom: 2160,
        };
        let r = RECT {
            left: 3375,
            top: 273,
            right: 4665,
            bottom: 1122,
        };
        let p = park(r, desk);
        assert!(p.x >= 1920 && p.y + 849 <= 0);
        for (x, y) in [(0, 0), (-2000, -190), (-4200, 0), (0, -2160)] {
            let desk = RECT {
                left: x,
                top: y,
                right: x + 5760,
                bottom: y + 2160,
            };
            for (dx, dy) in [(8, 220), (4400, 330), (1280, 2), (2200, 1240)] {
                let r = RECT {
                    left: x + dx,
                    top: y + dy,
                    right: x + dx + 1290,
                    bottom: y + dy + 849,
                };
                let p = park(r, desk);
                assert!(!separate(r, desk));
                assert!(separate(
                    RECT {
                        left: p.x,
                        top: p.y,
                        right: p.x + 1290,
                        bottom: p.y + 849
                    },
                    desk
                ));
            }
        }
    }
    #[test]
    fn accepts_a_clamped_popup_only_at_the_corresponding_display_edge() {
        let s = crate::shell::Screen {
            left: 1920,
            top: 0,
            width: 3840,
            height: 2160,
            dpi: 3.,
            reserved: 48.,
            reserved_top: 0.,
        };
        let at = RECT {
            left: 7386,
            top: 183,
            right: 7488,
            bottom: 285,
        };
        let r = RECT {
            left: 4470,
            top: 273,
            right: 5760,
            bottom: 1122,
        };
        assert!(!near_anchor(r, at, 3.));
        assert!(clamped_anchor(r, at, 3., s));
        assert!(!clamped_anchor(RECT { right: 5500, ..r }, at, 3., s));
        assert!(!clamped_anchor(
            RECT {
                top: 700,
                bottom: 1549,
                ..r
            },
            at,
            3.,
            s
        ));
        assert!(!clamped_anchor(
            r,
            RECT {
                left: 2686,
                right: 2788,
                ..at
            },
            3.,
            s
        ));
        let west = RECT {
            left: 1920,
            right: 3210,
            ..r
        };
        assert!(clamped_anchor(
            west,
            RECT {
                left: 990,
                right: 1092,
                ..at
            },
            3.,
            s
        ));
    }
    #[test]
    fn only_a_toolbar_sized_anchored_bubble() {
        let a = RECT {
            left: 930,
            top: 176,
            right: 964,
            bottom: 210,
        };
        let r = RECT {
            left: 550,
            top: 206,
            right: 980,
            bottom: 489,
        };
        assert!(near_anchor(r, a, 1.));
        assert!(!near_anchor(
            RECT {
                left: 40,
                right: 400,
                ..r
            },
            a,
            1.
        ));
        assert!(!near_anchor(
            RECT {
                top: 700,
                bottom: 990,
                ..r
            },
            a,
            1.
        ));
        assert!(!near_anchor(RECT { right: 2100, ..r }, a, 1.));
    }
}
