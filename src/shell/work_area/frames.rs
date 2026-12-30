//! Adjust the visible top and bottom of maximized windows once per work-area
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

fn spans(frame: RECT, work: RECT) -> bool {
    frame.left.abs_diff(work.left) <= 4
        && frame.right.abs_diff(work.right) <= 4
        && frame.right > frame.left
        && frame.bottom > frame.top
}

fn matches_rails(frame: RECT, work: RECT) -> bool {
    frame.top.abs_diff(work.top) <= 4 && frame.bottom.abs_diff(work.bottom) <= 1
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Placement {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

fn resize(old: RECT, new: RECT, frame: RECT, outer: RECT) -> Option<Placement> {
    if old.left != new.left
        || old.right != new.right
        || old == new
        || new.bottom <= new.top
        || old.bottom <= old.top
        || !spans(frame, old)
        || (frame.top.abs_diff(old.top) > 4 && frame.top.abs_diff(new.top) > 4)
        || (frame.bottom.abs_diff(old.bottom) > 1 && frame.bottom.abs_diff(new.bottom) > 1)
        || outer.bottom.checked_sub(outer.top)? <= 0
    {
        return None;
    }
    // A window can have adjusted one edge itself already. Compute from its
    // current visible bounds, preserving its own asymmetric resize margins.
    let top = if old.top == new.top {
        0
    } else {
        new.top.checked_sub(frame.top)?
    };
    let bottom = if old.bottom == new.bottom {
        0
    } else {
        new.bottom.checked_sub(frame.bottom)?
    };
    if (top == 0 && bottom == 0)
        || top.unsigned_abs() > MAX_PX as u32
        || bottom.unsigned_abs() > MAX_PX as u32
    {
        return None;
    }
    let y = outer.top.checked_add(top)?;
    let width = outer.right.checked_sub(outer.left)?;
    let height = outer.bottom.checked_add(bottom)?.checked_sub(y)?;
    (width > 0 && height > 0).then_some(Placement {
        x: outer.left,
        y,
        width,
        height,
    })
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
        let Some(next) = resize(old.work, new.work, frame, outer) else {
            continue;
        };
        if Area::read(mon) != Some(new) {
            break;
        }
        let mut current = RECT::default();
        if window.visible_frame(mon) != Some(frame)
            || unsafe { GetWindowRect(h, &mut current) }.is_err()
            || current != outer
        {
            continue;
        }
        // Keep normal placement, focus and Z order. The top rail needs a
        // move, possibly without any size change when switching edges.
        let mut flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS;
        if next.y == outer.top {
            flags |= SWP_NOMOVE;
        }
        if next.height == outer.bottom - outer.top {
            flags |= SWP_NOSIZE;
        }
        let _ = unsafe { SetWindowPos(h, None, next.x, next.y, next.width, next.height, flags) };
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
            && spans(frame, area.work)
        {
            counts.0 += 1;
            counts.1 += usize::from(matches_rails(frame, area.work));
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
                let fit = resize(work, next, work, outer).unwrap();
                assert_eq!((fit.x, fit.y), (outer.left, outer.top));
                assert_eq!(fit.width, original.right - original.left);
                outer.bottom = outer.top + fit.height;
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

    #[test]
    fn move_and_resize_preserves_asymmetric_dwm_margins_and_never_drifts() {
        for (x, y, dpi) in [(0, 0, 1), (-3840, -2160, 3), (1920, -80, 2)] {
            let at = |bottom, top| RECT {
                left: x + 24,
                right: x + 1280 * dpi - 18,
                top: y + top * dpi,
                bottom: y + (720 - bottom) * dpi,
            };
            let border = |r: RECT| RECT {
                left: r.left - 7 * dpi,
                top: r.top - 4 * dpi,
                right: r.right + 9 * dpi,
                bottom: r.bottom + 11 * dpi,
            };
            let mut work = at(48, 0);
            let mut outer = border(work);
            let original = outer;
            for (bottom, top) in [(66, 0), (0, 66), (55, 66), (55, 50), (0, 0), (48, 0)] {
                let next = at(bottom, top);
                let fitted = resize(work, next, work, outer).unwrap();
                outer = RECT {
                    left: fitted.x,
                    top: fitted.y,
                    right: fitted.x + fitted.width,
                    bottom: fitted.y + fitted.height,
                };
                assert_eq!(outer, border(next));
                assert!(!matches_rails(work, next));
                assert!(matches_rails(next, next));
                assert!(resize(work, next, next, outer).is_none());
                work = next;
            }
            assert_eq!(outer, original);
        }
    }

    #[test]
    fn accommodate_one_already_reflowed_edge_and_skip_unrelated_coordinates() {
        let old = RECT {
            left: 1920,
            top: -1080,
            right: 3840,
            bottom: -48,
        };
        let next = RECT {
            top: -1020,
            bottom: -66,
            ..old
        };
        for frame in [
            RECT {
                top: next.top,
                ..old
            },
            RECT {
                bottom: next.bottom,
                ..old
            },
        ] {
            let fitted = resize(old, next, frame, frame).unwrap();
            assert_eq!(fitted.y, next.top);
            assert_eq!(fitted.y + fitted.height, next.bottom);
        }
        let other = RECT { top: -1032, ..old };
        assert!(resize(old, next, other, other).is_none());
        let invalid = RECT {
            top: i32::MIN,
            bottom: 1,
            ..old
        };
        assert!(resize(old, next, old, invalid).is_none());
        let huge = RECT { top: -200, ..old };
        assert!(resize(old, huge, old, old).is_none());
    }
}
