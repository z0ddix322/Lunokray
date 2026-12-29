//! Placement records contain geometry and display identifiers only. Window
//! handles help match multiple windows during this session and never go to disk.
use super::{
    Target,
    catalog::{self, WindowKey},
};
use crate::{apps::Apps, shell::Screen};
use serde::{Deserialize, Serialize};
use std::mem::size_of;
use windows::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{
        GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONULL, MONITORINFOEXW, MonitorFromPoint,
        MonitorFromWindow,
    },
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        WindowsAndMessaging::*,
    },
};

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
enum State {
    Normal,
    Maximized,
    Minimized,
}

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Frame {
    display: String,
    dpi: u32,
    work: [i32; 2],
    // Offset from the work area's origin, then width and height in pixels.
    rect: [i32; 4],
    state: State,
    #[serde(skip)]
    key: Option<WindowKey>,
}

pub(super) struct Display {
    device: String,
    dpi: u32,
    monitor: RECT,
    work: RECT,
}

impl Display {
    fn read(h: HMONITOR) -> Option<Self> {
        if h.is_invalid() {
            return None;
        }
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if !unsafe { GetMonitorInfoW(h, &mut info.monitorInfo) }.as_bool() {
            return None;
        }
        let end = info
            .szDevice
            .iter()
            .position(|&n| n == 0)
            .unwrap_or(info.szDevice.len());
        let work = info.monitorInfo.rcWork;
        if end == 0 || work.right <= work.left || work.bottom <= work.top {
            return None;
        }
        let (mut dpi, mut y) = (96, 96);
        let _ = unsafe { GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut dpi, &mut y) };
        Some(Self {
            device: String::from_utf16_lossy(&info.szDevice[..end]),
            dpi: dpi.clamp(48, 960),
            monitor: info.monitorInfo.rcMonitor,
            work,
        })
    }

    fn size(&self) -> [i32; 2] {
        [
            self.work.right - self.work.left,
            self.work.bottom - self.work.top,
        ]
    }
}

pub(super) fn displays(screens: &[(isize, Screen)]) -> Vec<Display> {
    screens
        .iter()
        .filter_map(|(_, s)| {
            let p = POINT {
                x: s.left + s.width / 2,
                y: s.top + s.height / 2,
            };
            Display::read(unsafe { MonitorFromPoint(p, MONITOR_DEFAULTTONULL) })
        })
        .collect()
}

// The cached HWND can be recycled between a scan and a user action.
fn handle(key: WindowKey) -> Option<HWND> {
    let h = HWND(key.handle as *mut _);
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    (pid == key.pid
        && pid != 0
        && pid != std::process::id()
        && unsafe { IsWindowVisible(h) }.as_bool())
    .then_some(h)
}

pub(super) fn capture(key: WindowKey) -> Option<Frame> {
    let h = handle(key)?;
    let display = Display::read(unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONULL) })?;
    let mut placement = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    unsafe { GetWindowPlacement(h, &mut placement) }.ok()?;
    let state = if unsafe { IsIconic(h) }.as_bool() {
        State::Minimized
    } else if unsafe { IsZoomed(h) }.as_bool() {
        State::Maximized
    } else {
        State::Normal
    };
    // A snapped window's current rectangle can differ from its restore bounds.
    // GetWindowRect is in screen coordinates. WINDOWPLACEMENT for top-level
    // non-tool windows is in workspace coordinates, already excluding app bars.
    let (r, origin) = if state == State::Normal {
        let mut r = RECT::default();
        unsafe { GetWindowRect(h, &mut r) }.ok()?;
        (r, display.work)
    } else {
        (placement.rcNormalPosition, display.monitor)
    };
    let frame = Frame {
        work: display.size(),
        display: display.device,
        dpi: display.dpi,
        rect: [
            r.left.checked_sub(origin.left)?,
            r.top.checked_sub(origin.top)?,
            r.right.checked_sub(r.left)?,
            r.bottom.checked_sub(r.top)?,
        ],
        state,
        key: Some(key),
    };
    frame.valid().then_some(frame)
}

// Preserve edge alignment and common snap fractions across resolutions.
// Floating windows keep their logical size and proportional free margins.
fn axis(offset: i32, size: i32, old: i32, new: i32, ratio: f64) -> (i32, i32) {
    let tolerance = 16;
    if old == new && ratio == 1.0 && offset >= -tolerance && offset + size <= new + tolerance {
        return (offset, size);
    }
    let old_free = old - size;
    let anchored = offset.abs() <= tolerance || (old_free - offset).abs() <= tolerance;
    let fraction = [0.25, 1. / 3., 0.5, 2. / 3., 0.75, 1.]
        .into_iter()
        .find(|f| (old as f64 * f - size as f64).abs() <= 2. * tolerance as f64);
    let width = if let Some(f) = fraction.filter(|_| anchored) {
        (new as f64 * f).round() as i32
    } else {
        (size as f64 * ratio).round() as i32
    }
    .clamp(1, new);
    let bias = if old_free <= 0 {
        0.5
    } else if offset.abs() <= tolerance {
        0.
    } else if (old_free - offset).abs() <= tolerance {
        1.
    } else {
        (offset as f64 / old_free as f64).clamp(0., 1.)
    };
    (((new - width) as f64 * bias).round() as i32, width)
}

impl Frame {
    pub(super) fn valid(&self) -> bool {
        !self.display.is_empty()
            && self.display.len() <= 96
            && !self.display.chars().any(char::is_control)
            && (48..=960).contains(&self.dpi)
            && self.work.iter().all(|n| (1..=131072).contains(n))
            && self.rect[..2].iter().all(|n| n.unsigned_abs() <= 262144)
            && self.rect[2..].iter().all(|n| (1..=131072).contains(n))
    }
    fn project(&self, displays: &[Display]) -> Option<RECT> {
        if !self.valid() {
            return None;
        }
        let target = displays
            .iter()
            .find(|d| d.device.eq_ignore_ascii_case(&self.display))
            .or_else(|| displays.first())?;
        let ratio = target.dpi as f64 / self.dpi as f64;
        let [w, h] = target.size();
        let [x, y, width, height] = self.rect;
        let (x, width) = axis(x, width, self.work[0], w, ratio);
        let (y, height) = axis(y, height, self.work[1], h, ratio);
        let left = target.monitor.left.checked_add(x)?;
        let top = target.monitor.top.checked_add(y)?;
        Some(RECT {
            left,
            top,
            right: left.checked_add(width)?,
            bottom: top.checked_add(height)?,
        })
    }
}

// Reserve exact HWND/PID pairs first. Remaining windows use their enumeration
// order. Never inspect a caption to guess which file or tab is open.
fn bindings(frames: &[Frame], windows: &[WindowKey]) -> Vec<Option<WindowKey>> {
    let mut available = windows.to_owned();
    let mut out: Vec<_> = frames
        .iter()
        .map(|f| {
            let i = available.iter().position(|w| Some(*w) == f.key)?;
            Some(available.remove(i))
        })
        .collect();
    let mut spare = available.into_iter();
    for entry in &mut out {
        if entry.is_none() {
            *entry = spare.next()
        }
    }
    out
}

fn raise(h: HWND) -> bool {
    unsafe {
        SetWindowPos(
            h,
            Some(HWND_TOP),
            0,
            0,
            0,
            0,
            SWP_ASYNCWINDOWPOS | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        )
    }
    .is_ok()
}

fn restore(h: HWND, frame: &Frame, displays: &[Display]) -> bool {
    let Some(rect) = frame.project(displays) else {
        return false;
    };
    let cmd = match frame.state {
        State::Normal => SW_SHOWNOACTIVATE,
        State::Maximized => SW_SHOWMAXIMIZED,
        State::Minimized => SW_SHOWMINNOACTIVE,
    };
    let position = POINT { x: -1, y: -1 };
    let placement = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        flags: WPF_ASYNCWINDOWPLACEMENT,
        showCmd: cmd.0 as u32,
        rcNormalPosition: rect,
        ptMinPosition: position,
        ptMaxPosition: position,
    };
    if unsafe { SetWindowPlacement(h, &placement) }.is_err() {
        return false;
    }
    frame.state == State::Minimized || raise(h)
}

// Return the number of skipped windows, including closed extras. Opening
// copies to recreate missing document windows would require private arguments.
pub(super) fn apply(
    apps: &Apps,
    item: &Target,
    frames: &mut [Frame],
    windows: &[WindowKey],
    displays: &[Display],
) -> usize {
    let checked = |k| catalog::current(apps, item, k).then(|| handle(k)).flatten();
    if frames.is_empty() {
        let Some(h) = windows.iter().copied().find_map(checked) else {
            return 1;
        };
        if unsafe { IsIconic(h) }.as_bool() {
            return usize::from(!unsafe { ShowWindowAsync(h, SW_RESTORE) }.as_bool());
        }
        return usize::from(!raise(h));
    }
    let keys = bindings(frames, windows);
    let mut skipped = 0;
    for (frame, key) in frames.iter_mut().zip(keys).rev() {
        if let Some(h) = key.and_then(checked)
            && restore(h, frame, displays)
        {
            frame.key = key;
        } else {
            skipped += 1;
        }
    }
    skipped
}

#[cfg(test)]
mod tests {
    use super::*;
    fn frame(key: Option<WindowKey>) -> Frame {
        Frame {
            display: "left".into(),
            dpi: 96,
            work: [1920, 1080],
            rect: [960, 0, 960, 1080],
            state: State::Normal,
            key,
        }
    }
    fn display() -> Display {
        Display {
            device: "left".into(),
            dpi: 144,
            monitor: RECT {
                left: -2560,
                top: -200,
                right: 0,
                bottom: 1240,
            },
            work: RECT {
                left: -2520,
                top: -160,
                right: 0,
                bottom: 1240,
            },
        }
    }
    #[test]
    fn snap_projects_to_workspace_not_screen_origin() {
        let r = frame(None).project(&[display()]).unwrap();
        assert_eq!([r.left, r.top, r.right, r.bottom], [-1300, -200, -40, 1200]);
        assert_eq!(axis(0, 960, 1920, 2560, 1.5), (0, 1280));
        assert_eq!(axis(300, 600, 1200, 2400, 1.5), (750, 900));
        assert_eq!(axis(-8, 976, 1920, 1920, 1.), (-8, 976));
    }
    #[test]
    fn missing_display_falls_back_and_offscreen_bounds_are_clamped() {
        let mut f = frame(None);
        f.display = "gone".into();
        f.rect = [-3000, 8900, 6500, 3100];
        let r = f.project(&[display()]).unwrap();
        assert_eq!([r.left, r.top, r.right, r.bottom], [-2560, -200, -40, 1200]);
        f.dpi = 0;
        assert!(f.project(&[display()]).is_none());
    }
    #[test]
    fn closed_windows_are_skipped_and_handles_are_not_serialized() {
        let key = WindowKey {
            handle: 543210,
            pid: 45678,
        };
        let other = WindowKey {
            handle: 100,
            pid: 80,
        };
        let frames = [frame(None), frame(Some(key))];
        assert_eq!(bindings(&frames, &[key, other]), [Some(other), Some(key)]);
        assert_eq!(bindings(&frames, &[key]), [None, Some(key)]);
        let s = serde_json::to_string(&frames).unwrap();
        assert!(!s.contains("543210") && !s.contains("45678"));
    }
}
