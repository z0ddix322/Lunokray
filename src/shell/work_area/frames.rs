//! Adjust the visible bottom edge of maximized windows once per work-area
//! change. DWM reports the visible frame, GetWindowRect includes resize
//! margins. Preserve those margins and the saved normal placement.
use super::*;
use windows::Win32::Graphics::Dwm::DWMWA_EXTENDED_FRAME_BOUNDS;

fn framed(style: WINDOW_STYLE, ex: WINDOW_EX_STYLE) -> bool {
    // Apps with their own title bar can drop WS_CAPTION while still
    // advertising both sizing commands and a normal taskbar window.
    let drawn = style.contains(WS_MINIMIZEBOX | WS_MAXIMIZEBOX) && ex.contains(WS_EX_APPWINDOW);
    style.contains(WS_THICKFRAME)
        && (style.contains(WS_CAPTION) || drawn)
        && style.0 & (WS_POPUP | WS_CHILD).0 == 0
        && ex.0 & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT).0 == 0
}

fn matches_rails(frame: RECT, work: RECT) -> bool {
    frame.left.abs_diff(work.left) <= 4
        && frame.right.abs_diff(work.right) <= 4
        && frame.top.abs_diff(work.top) <= 4
        && frame.right > frame.left
        && frame.bottom > frame.top
}

fn resize(old: RECT, new: RECT, frame: RECT, outer: RECT) -> Option<(i32, i32)> {
    if old.left != new.left
        || old.right != new.right
        || old.top != new.top
        || old.bottom == new.bottom
        || new.bottom <= new.top
        || !matches_rails(frame, old)
        || frame.bottom.abs_diff(old.bottom) > 1
        || frame.bottom == new.bottom
    {
        return None;
    }
    let width = outer.right.checked_sub(outer.left)?;
    let delta = new.bottom.checked_sub(frame.bottom)?;
    let height = outer.bottom.checked_sub(outer.top)?.checked_add(delta)?;
    (width > 0 && height > 0 && delta.unsigned_abs() <= MAX_PX as u32).then_some((width, height))
}

#[derive(Clone, Copy)]
struct Window {
    handle: HWND,
    process: u32,
}

fn zoomed(h: HWND) -> bool {
    unsafe { IsWindowVisible(h).as_bool() && IsZoomed(h).as_bool() && !IsIconic(h).as_bool() }
}

fn candidates() -> Vec<Window> {
    unsafe extern "system" fn gather(h: HWND, p: LPARAM) -> BOOL {
        if zoomed(h) {
            let process = pid(h);
            if process != 0 && process != std::process::id() {
                // EnumWindows calls back synchronously on the caller's thread.
                unsafe { &mut *(p.0 as *mut Vec<Window>) }.push(Window { handle: h, process });
            }
        }
        BOOL(1)
    }
    let mut list = Vec::<Window>::new();
    let _ = unsafe { EnumWindows(Some(gather), LPARAM((&raw mut list) as isize)) };
    list
}

impl Window {
    fn visible_frame(self, screen: HMONITOR) -> Option<RECT> {
        let h = self.handle;
        if monitor(h) != screen || pid(h) != self.process || !zoomed(h) {
            return None;
        }
        unsafe {
            let style = WINDOW_STYLE(GetWindowLongW(h, GWL_STYLE) as u32);
            let ex = WINDOW_EX_STYLE(GetWindowLongW(h, GWL_EXSTYLE) as u32);
            if !framed(style, ex) {
                return None;
            }
            let mut hidden = 0u32;
            DwmGetWindowAttribute(
                h,
                DWMWA_CLOAKED,
                (&raw mut hidden).cast(),
                size_of::<u32>() as u32,
            )
            .ok()?;
            if hidden != 0 {
                return None;
            }
            let mut frame = RECT::default();
            DwmGetWindowAttribute(
                h,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                (&raw mut frame).cast(),
                size_of::<RECT>() as u32,
            )
            .ok()?;
            Some(frame)
        }
    }
}

pub(super) fn reflow(old: Area, new: Area) {
    if cfg!(test) || old.output != new.output || old.bounds != new.bounds {
        return;
    }
    let mon = old.output.monitor;
    for window in candidates() {
        let Some(frame) = window.visible_frame(mon) else {
            continue;
        };
        let h = window.handle;
        let mut outer = RECT::default();
        if unsafe { GetWindowRect(h, &mut outer) }.is_err() {
            continue;
        }
        let Some((w, height)) = resize(old.work, new.work, frame, outer) else {
            continue;
        };
        if Area::read(mon) != Some(new) {
            break;
        }
        if window.visible_frame(mon) != Some(frame) {
            continue;
        }
        // Post only a size change. Never activate, reorder, restore or wait
        // synchronously on the message queue of a different application.
        let _ = unsafe {
            SetWindowPos(
                h,
                None,
                0,
                0,
                w,
                height,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS,
            )
        };
    }
}

/// --status only, totals without recording window identities or captions.
pub(crate) fn report(host: HWND) -> (usize, usize) {
    let mon = monitor(host);
    let Some(area) = Area::read(mon) else {
        return (0, 0);
    };
    let mut counts = (0, 0);
    for window in candidates() {
        if let Some(frame) = window.visible_frame(mon)
            && matches_rails(frame, area.work)
        {
            counts.0 += 1;
            counts.1 += usize::from(frame.bottom.abs_diff(area.work.bottom) <= 1);
        }
    }
    counts
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_resizable_desktop_frames_participate() {
        let plain = WS_CAPTION | WS_THICKFRAME | WS_MAXIMIZE;
        assert!(framed(plain, WINDOW_EX_STYLE(0)));
        let custom = WS_THICKFRAME | WS_MAXIMIZEBOX | WS_MINIMIZEBOX | WS_MAXIMIZE;
        assert!(framed(custom, WS_EX_APPWINDOW));
        assert!(!framed(custom, WINDOW_EX_STYLE(0)));
        assert!(!framed(custom | WS_POPUP, WS_EX_APPWINDOW));
        assert!(!framed(WS_THICKFRAME | WS_MAXIMIZE, WS_EX_APPWINDOW));
        for other in [
            WS_POPUP,
            WS_CHILD,
            plain | WS_POPUP,
            WS_THICKFRAME,
            WS_CAPTION,
        ] {
            assert!(!framed(other, WINDOW_EX_STYLE(0)));
        }
        for ex in [WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_EX_NOACTIVATE] {
            assert!(!framed(plain, ex));
        }
    }

    #[test]
    fn zoomed_frame_preserves_dwm_margins_through_scale_overlay_and_release() {
        for (x, y, dpi) in [(0, 0, 1), (1920, 0, 3), (-3840, -2160, 3), (-1730, 900, 2)] {
            let screen = RECT {
                left: x + 30,
                top: y + 12,
                right: x + 1280 * dpi - 34,
                bottom: y + 720 * dpi,
            };
            let mut work = RECT {
                bottom: screen.bottom - 48 * dpi,
                ..screen
            };
            let border = 8 * dpi;
            let mut outer = RECT {
                left: work.left - border,
                top: work.top - border,
                right: work.right + border,
                bottom: work.bottom + border,
            };
            let original = outer;
            for reserve in [66, 55, 0, 66, 65, 48] {
                let next = RECT {
                    bottom: screen.bottom - reserve * dpi,
                    ..screen
                };
                let (w, h) = resize(work, next, work, outer).unwrap();
                assert_eq!(w, original.right - original.left);
                outer.bottom = outer.top + h;
                assert_eq!(outer.bottom, next.bottom + border);
                assert!(resize(work, next, next, outer).is_none());
                work = next;
            }
            assert_eq!(outer, original);
        }
    }

    #[test]
    fn skip_fullscreen_snapped_and_changed_rectangles() {
        let old = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1032,
        };
        let new = RECT {
            bottom: 1014,
            ..old
        };
        for frame in [
            RECT {
                bottom: 1080,
                ..old
            },
            RECT { left: 960, ..old },
            RECT { right: 960, ..old },
            RECT { top: 80, ..old },
            RECT { bottom: 971, ..old },
            RECT::default(),
        ] {
            assert!(resize(old, new, frame, frame).is_none());
        }
        assert!(resize(old, old, old, old).is_none());
        assert!(resize(old, new, old, RECT::default()).is_none());
        assert!(resize(old, RECT { left: 2, ..new }, old, old).is_none());
        assert!(resize(old, RECT { bottom: 120, ..new }, old, old).is_none());
        assert!(
            resize(
                old,
                new,
                old,
                RECT {
                    left: i32::MIN,
                    ..old
                }
            )
            .is_none()
        );
    }
}
