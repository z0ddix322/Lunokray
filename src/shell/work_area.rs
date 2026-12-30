//! Temporary, per-display work areas. Explorer keeps its reservation even
//! for a hidden taskbar. The guardian owns just the bottom edge it replaced.
//! Only matching maximized frames are resized. No profile setting is written.
mod frames;
use super::*;
pub(crate) use frames::report;
use std::time::Instant;

const DEPTH: PCWSTR = w!("Lunokray.WorkAreaPixels.1");
const MAX_PX: i32 = 120 * 5;

fn encode(px: i32) -> Option<usize> {
    if (0..=MAX_PX).contains(&px) {
        Some(px as usize + 1)
    } else {
        None
    }
}

fn decode(value: usize) -> Option<i32> {
    let px = value.checked_sub(1)?;
    (px <= MAX_PX as usize).then_some(px as i32)
}

/// Publish only on one of our top-level taskbar hosts. A nonzero property
/// distinguishes a deliberate overlay (one) from an uninitialized host.
pub(crate) fn request(hwnd: HWND, bottom_px: i32) -> bool {
    let Some(token) = encode(bottom_px) else {
        return false;
    };
    if cfg!(test)
        || hwnd.is_invalid()
        || pid(hwnd) != std::process::id()
        || unsafe { GetAncestor(hwnd, GA_ROOT) } != hwnd
        || !matches!(
            class(hwnd).as_str(),
            "Orbita.Rust.Desktop.2" | "Orbita.Rust.Screen.2"
        )
    {
        return false;
    }
    requested(hwnd) == Some(bottom_px)
        || unsafe { SetPropW(hwnd, DEPTH, Some(HANDLE(token as _))).is_ok() }
}

pub(crate) fn requested(hwnd: HWND) -> Option<i32> {
    if hwnd.is_invalid() {
        return None;
    }
    decode(unsafe { GetPropW(hwnd, DEPTH) }.0 as usize)
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Output {
    monitor: HMONITOR,
    device: [u16; 32],
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Area {
    output: Output,
    bounds: RECT,
    work: RECT,
}

impl Area {
    fn read(mon: HMONITOR) -> Option<Self> {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if mon.is_invalid() || !unsafe { GetMonitorInfoW(mon, &mut info.monitorInfo) }.as_bool() {
            return None;
        }
        let bounds = info.monitorInfo.rcMonitor;
        let work = info.monitorInfo.rcWork;
        if info.szDevice[0] == 0
            || work.left < bounds.left
            || work.top < bounds.top
            || work.right > bounds.right
            || work.bottom > bounds.bottom
            || work.left >= work.right
            || work.top >= work.bottom
        {
            return None;
        }
        Some(Self {
            output: Output {
                monitor: mon,
                device: info.szDevice,
            },
            bounds,
            work,
        })
    }

    fn depth(self) -> i32 {
        self.bounds.bottom.saturating_sub(self.work.bottom)
    }

    fn adjusted(self, px: i32) -> Option<RECT> {
        encode(px)?;
        let bottom = self.bounds.bottom.checked_sub(px)?;
        (bottom > self.work.top).then_some(RECT {
            bottom,
            ..self.work
        })
    }

    // Only borrow a free edge or one which can be attributed to the
    // bottom taskbar we hid. A dock/tool strip stacked above it is not ours.
    fn available(self, tray: Option<RECT>) -> bool {
        let depth = self.depth();
        if depth == 0 {
            return true;
        }
        if depth > MAX_PX {
            return false;
        }
        let Some(t) = tray else { return false };
        let b = self.bounds;
        let width = t.right.min(b.right).saturating_sub(t.left.max(b.left));
        let height = t.bottom.saturating_sub(t.top);
        width > height
            && width >= b.right.saturating_sub(b.left) / 2
            && t.bottom >= b.bottom.saturating_sub(1)
            && t.top < b.bottom
            && (1..=MAX_PX).contains(&height)
            && (self.work.bottom.abs_diff(t.top) <= 1 || depth <= 2)
    }

    fn set(self, px: i32) -> Option<bool> {
        let Some(mut work) = self.adjusted(px) else {
            return Some(false);
        };
        // Recheck the whole rectangle immediately before writing. A concurrent
        // change to a side edge will be incorporated on the next observation.
        if cfg!(test) || Self::read(self.output.monitor) != Some(self) {
            return None;
        }
        if work == self.work {
            return Some(true);
        }
        // SPIF_SENDCHANGE wakes Explorer, which can restore the old tray
        // rectangle before the system call even returns. A session-only
        // work area needs neither a global broadcast nor a profile write.
        if unsafe {
            SystemParametersInfoW(
                SPI_SETWORKAREA,
                0,
                Some((&raw mut work).cast()),
                Default::default(),
            )
        }
        .is_err()
        {
            return Some(false);
        }
        // A successful API result alone cannot establish ownership.
        let Some(now) = Self::read(self.output.monitor).filter(|now| {
            now.output == self.output && now.bounds == self.bounds && now.depth() == px
        }) else {
            return Some(false);
        };
        frames::reflow(self, now);
        Some(true)
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Shell {
    process: u32,
    tray: HWND,
}

struct Target {
    host: HWND,
    shell: Shell,
    area: Area,
    wanted: i32,
}
impl Target {
    fn collect(owner: u32) -> Vec<Self> {
        let process = explorer();
        if owner == 0 || process == 0 {
            return Vec::new();
        }
        let taskbars = trays();
        let mut result = Vec::new();
        for host in hosts(owner) {
            let Some(wanted) = requested(host) else {
                continue;
            };
            let mon = monitor(host);
            if !covered(host, owner, mon)
                || result.iter().any(|t: &Self| t.area.output.monitor == mon)
            {
                continue;
            }
            let Some(area) = Area::read(mon) else {
                continue;
            };
            let mut candidates = taskbars.iter().copied().filter(|&t| monitor(t) == mon);
            let tray = candidates.next().unwrap_or_default();
            if candidates.next().is_some() || (!tray.is_invalid() && state(tray).0 != owner) {
                continue;
            }
            result.push(Self {
                host,
                shell: Shell { process, tray },
                area,
                wanted,
            });
        }
        result
    }

    fn ready(&self, owner: u32) -> bool {
        let tray = self.shell.tray;
        let mon = self.area.output.monitor;
        covered(self.host, owner, mon)
            && requested(self.host) == Some(self.wanted)
            && explorer() == self.shell.process
            && (tray.is_invalid()
                || (pid(tray) == self.shell.process
                    && monitor(tray) == mon
                    && state(tray) == (owner, false)))
    }

    fn available(&self) -> bool {
        let mut rect = RECT::default();
        let tray = self.shell.tray;
        let bounds = (!tray.is_invalid() && unsafe { GetWindowRect(tray, &mut rect) }.is_ok())
            .then_some(rect);
        self.area.available(bounds)
    }
}

/// A lease owns a depth, never an old screen rectangle. Preserve horizontal
/// and top rails, even if they changed between acquisition and restoration.
#[derive(Debug)]
struct Claim {
    before: i32,
    applied: Option<i32>,
    blocked: Option<i32>,
    first_reset: Option<Instant>,
    resets: u8,
}
impl Claim {
    fn new(before: i32) -> Self {
        Self {
            before,
            applied: None,
            blocked: None,
            first_reset: None,
            resets: 0,
        }
    }

    // Explorer can reclaim its own edge while reloading the tray. Reacquire
    // only the exact old depth on the same display with the same hidden tray.
    // A competing toolbar or repeated reset must stop all automatic retries.
    fn allow_native_reset(&mut self, current: i32, native: bool, now: Instant) {
        if !native || current != self.before || self.applied.is_none() || self.blocked.is_some() {
            return;
        }
        if self
            .first_reset
            .is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_secs(30))
        {
            self.first_reset = Some(now);
            self.resets = 0;
        }
        if self.resets < 2 {
            self.resets += 1;
            self.applied = None;
        }
    }

    fn should_apply(&mut self, current: i32, wanted: i32) -> bool {
        if current != self.applied.unwrap_or(self.before) {
            // Another toolbar or the user took over. Do not start a fight
            // with a component that keeps reasserting the native edge.
            self.applied = None;
            self.blocked = Some(wanted);
            return false;
        }
        if self.blocked == Some(wanted) {
            return false;
        }
        self.blocked = None;
        current != wanted
    }

    fn record(&mut self, wanted: i32, success: bool) {
        if success {
            self.applied = (wanted != self.before).then_some(wanted);
        } else {
            // Keep the last successful lease for rollback. Retry only on
            // an explicit new request or a fresh display/Shell generation.
            self.blocked = Some(wanted);
        }
    }

    fn rollback(&self, current: i32) -> Option<i32> {
        (self.applied == Some(current)).then_some(self.before)
    }
}

struct Lease {
    output: Output,
    bounds: RECT,
    shell: Shell,
    claim: Claim,
    retries: u8,
}

impl Lease {
    fn update(&mut self, target: &Target, owner: u32) {
        self.retries = 0;
        if self.claim.applied.is_some() && self.claim.before == target.area.depth() {
            self.claim.allow_native_reset(
                target.area.depth(),
                !target.shell.tray.is_invalid() && target.ready(owner) && target.available(),
                Instant::now(),
            );
        }
        if !self.claim.should_apply(target.area.depth(), target.wanted)
            || !target.ready(owner)
            || (self.claim.applied.is_none() && !target.available())
        {
            return;
        }
        if let Some(ok) = target.area.set(target.wanted) {
            self.claim.record(target.wanted, ok);
        }
    }

    fn release(&mut self) -> bool {
        if self.claim.applied.is_none() {
            return true;
        }
        self.retries += 1;
        let Some(now) = Area::read(self.output.monitor) else {
            return self.retries >= 3;
        };
        // A display handle can be reused after a disconnect. Never copy
        // a saved coordinate to another monitor, including mirrored outputs.
        if now.output != self.output {
            return true;
        }
        let Some(depth) = self.claim.rollback(now.depth()) else {
            return true;
        };
        now.set(depth) == Some(true) || self.retries >= 3
    }
}

#[derive(Default)]
pub(super) struct Session {
    leases: Vec<Lease>,
}
impl Session {
    pub(super) fn poll(&mut self, owner: u32, paused: bool) {
        if cfg!(test) {
            return;
        }
        let mut targets = if paused {
            Vec::new()
        } else {
            Target::collect(owner)
        };
        self.leases.retain_mut(|lease| {
            if let Some(i) = targets.iter().position(|t| t.area.output == lease.output) {
                let target = targets.swap_remove(i);
                if target.shell == lease.shell && target.area.bounds == lease.bounds {
                    lease.update(&target, owner);
                    return true;
                }
                // A restart of Explorer or a mode change invalidates the old
                // baseline. Reacquire from a fresh rcWork on the next poll.
            }
            !lease.release()
        });
        for target in targets {
            if !target.ready(owner) || !target.available() {
                continue;
            }
            let mut lease = Lease {
                output: target.area.output,
                bounds: target.area.bounds,
                shell: target.shell,
                claim: Claim::new(target.area.depth()),
                retries: 0,
            };
            lease.update(&target, owner);
            self.leases.push(lease);
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        for _ in 0..3 {
            self.leases.retain_mut(|lease| !lease.release());
            if self.leases.is_empty() {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "read-only check of the attached taskbar and work rectangles"]
    fn inspect_desktop_reservations() {
        let trays = trays();
        assert!(!trays.is_empty());
        for tray in trays {
            let area = Area::read(monitor(tray)).unwrap();
            let mut r = RECT::default();
            unsafe { GetWindowRect(tray, &mut r) }.unwrap();
            println!(
                "display {:?} work {:?} tray {:?} available {}",
                area.bounds,
                area.work,
                r,
                area.available(Some(r))
            );
        }
    }

    fn screen(x: i32, y: i32, dpi: i32, px: i32) -> Area {
        let bounds = RECT {
            left: x,
            top: y,
            right: x + 1280 * dpi,
            bottom: y + 720 * dpi,
        };
        Area {
            output: Output {
                monitor: HMONITOR::default(),
                device: [1; 32],
            },
            bounds,
            work: RECT {
                bottom: bounds.bottom - px,
                ..bounds
            },
        }
    }

    #[test]
    fn overlay_is_different_from_a_missing_or_malformed_request() {
        for px in 0..=600 {
            assert_eq!(decode(encode(px).unwrap()), Some(px));
        }
        assert_eq!(encode(-1), None);
        assert_eq!(encode(601), None);
        assert_eq!(decode(0), None);
        assert_eq!(decode(602), None);
        assert_eq!(decode(usize::MAX), None);
    }

    #[test]
    fn mixed_dpi_and_negative_origins_keep_all_other_rails() {
        for (x, y, dpi) in [(0, 0, 1), (-3840, -2170, 3), (1920, 200, 2)] {
            let mut s = screen(x, y, dpi, 48 * dpi);
            s.work.left += 45;
            s.work.right -= 27;
            s.work.top += 90;
            assert_eq!(
                s.adjusted(66 * dpi),
                Some(RECT {
                    bottom: y + 654 * dpi,
                    ..s.work
                })
            );
            assert_eq!(
                s.adjusted(0),
                Some(RECT {
                    bottom: s.bounds.bottom,
                    ..s.work
                })
            );
            assert_eq!(s.adjusted(48 * dpi), Some(s.work));
            s.work.top = s.work.bottom - 1;
            assert!(s.adjusted(66 * dpi).is_none());
        }
    }

    #[test]
    fn leave_a_foreign_lower_edge_alone_even_when_a_tray_also_exists() {
        let mut s = screen(-1280, 0, 1, 48);
        let t = RECT {
            top: s.work.bottom,
            ..s.bounds
        };
        assert!(s.available(Some(t)));
        assert!(!s.available(None));
        assert!(!s.available(Some(RECT {
            right: t.left + 25,
            ..t
        })));
        assert!(!s.available(Some(RECT {
            bottom: t.bottom - 8,
            ..t
        })));
        s.work.bottom -= 32;
        assert!(!s.available(Some(t)));
        s.work.bottom = s.bounds.bottom;
        assert!(s.available(None));
    }

    #[test]
    fn changing_scale_and_mode_keeps_the_first_baseline_and_avoids_repeat_writes() {
        let mut c = Claim::new(144);
        assert!(!c.should_apply(144, 144));
        assert_eq!(c.rollback(144), None);
        for (from, to) in [(144, 198), (198, 171), (171, 0), (0, 195)] {
            assert!(c.should_apply(from, to));
            c.record(to, true);
            assert!(!c.should_apply(to, to));
            assert_eq!(c.rollback(to), Some(144));
            assert_eq!(c.rollback(222), None);
        }
        assert!(c.should_apply(195, 144));
        c.record(144, true);
        assert_eq!(c.rollback(144), None);
    }

    #[test]
    fn a_native_tray_reset_can_be_reclaimed_but_two_quick_retries_are_the_limit() {
        let mut c = Claim::new(48);
        let now = Instant::now();
        c.record(66, true);
        for _ in 0..2 {
            c.allow_native_reset(48, true, now);
            assert!(c.should_apply(48, 66));
            c.record(66, true);
        }
        c.allow_native_reset(48, true, now);
        assert!(!c.should_apply(48, 66));
        assert_eq!(c.rollback(48), None);
        assert!(c.should_apply(48, 0));
        c.record(0, true);
        c.allow_native_reset(48, true, now + Duration::from_secs(31));
        assert!(c.should_apply(48, 0));
        c.record(0, true);
        c.allow_native_reset(48, false, now + Duration::from_secs(32));
        assert!(!c.should_apply(48, 0));
    }
    #[test]
    fn losing_the_bottom_edge_or_a_failed_write_does_not_start_a_loop() {
        let mut c = Claim::new(48);
        c.record(66, true);
        c.record(0, false);
        for _ in 0..100 {
            assert!(!c.should_apply(66, 0));
            assert_eq!(c.rollback(66), Some(48));
        }
        assert!(c.should_apply(66, 62));
        c.record(62, true);
        for other in [97, 48, 48, 48] {
            assert!(!c.should_apply(other, 62));
            assert_eq!(c.rollback(other), None);
        }
        assert_eq!(c.rollback(62), None);
        assert!(c.should_apply(48, 0));
    }
}
