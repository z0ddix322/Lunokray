//! Temporary, per-display work areas. Explorer keeps its reservation even
//! for a hidden taskbar. The guardian leases each available edge separately.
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

// Both edges share one window property so the guardian never sees half of a
// move from one edge to the other. The old bottom-only token has top = 0.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Insets {
    bottom: i32,
    top: i32,
}
impl Insets {
    const BASE: usize = 1 << 10;
    fn token(self) -> Option<usize> {
        Some(encode(self.bottom)? + (encode(self.top)? - 1) * Self::BASE)
    }
    fn unpack(token: usize) -> Option<Self> {
        Some(Self {
            bottom: decode(token % Self::BASE)?,
            top: decode(token / Self::BASE + 1)?,
        })
    }
}

// None means leave that edge untouched. In particular a foreign reservation
// of any height must be preserved while updating the other edge.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
struct ChangeSet {
    bottom: Option<i32>,
    top: Option<i32>,
}
impl ChangeSet {
    fn empty(self) -> bool {
        self.bottom.is_none() && self.top.is_none()
    }
    fn confirmed(self, area: Area) -> Self {
        Self {
            bottom: self.bottom.filter(|&px| px == area.depth()),
            top: self.top.filter(|&px| px == area.top_depth()),
        }
    }
}

/// Publish only on one of our top-level taskbar hosts. A nonzero property
/// distinguishes a deliberate overlay (one) from an uninitialized host.
pub(crate) fn request(hwnd: HWND, bottom: i32, top: i32) -> bool {
    let pair = Insets { bottom, top };
    let Some(token) = pair.token() else {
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
    requested_pair(hwnd) == Some(pair)
        || unsafe { SetPropW(hwnd, DEPTH, Some(HANDLE(token as _))).is_ok() }
}

fn requested_pair(hwnd: HWND) -> Option<Insets> {
    if hwnd.is_invalid() {
        return None;
    }
    Insets::unpack(unsafe { GetPropW(hwnd, DEPTH) }.0 as usize)
}

pub(crate) fn requested(hwnd: HWND) -> Option<i32> {
    Some(requested_pair(hwnd)?.bottom)
}

pub(crate) fn requested_top(hwnd: HWND) -> Option<i32> {
    Some(requested_pair(hwnd)?.top)
}

pub(crate) fn top_depth(hwnd: HWND) -> Option<i32> {
    if hwnd.is_invalid() {
        return None;
    }
    Some(Area::read(monitor(hwnd))?.top_depth())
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

    fn top_depth(self) -> i32 {
        self.work.top.saturating_sub(self.bounds.top)
    }

    fn adjusted(self, px: i32) -> Option<RECT> {
        encode(px)?;
        let bottom = self.bounds.bottom.checked_sub(px)?;
        (bottom > self.work.top).then_some(RECT {
            bottom,
            ..self.work
        })
    }

    // Validate the final rectangle, not an intermediate state with two
    // reservations during a move. One SPI call changes both edges together.
    fn updated(mut self, change: ChangeSet) -> Option<RECT> {
        if let Some(px) = change.top {
            encode(px)?;
            self.work.top = self.bounds.top.checked_add(px)?;
        }
        if let Some(px) = change.bottom {
            self.adjusted(px)
        } else {
            (self.work.top < self.work.bottom).then_some(self.work)
        }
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
        tray.and_then(|t| self.tray_depth(t))
            .is_some_and(|native| depth.abs_diff(native) <= 1 || depth <= 2)
    }

    fn tray_depth(self, t: RECT) -> Option<i32> {
        let b = self.bounds;
        let width = t.right.min(b.right).saturating_sub(t.left.max(b.left));
        let height = t.bottom.saturating_sub(t.top);
        (width > height
            && width >= b.right.saturating_sub(b.left) / 2
            && t.bottom >= b.bottom.saturating_sub(1)
            && t.top < b.bottom
            && (1..=MAX_PX).contains(&height))
        .then(|| b.bottom.saturating_sub(t.top))
    }

    fn set(self, change: ChangeSet) -> Option<ChangeSet> {
        let Some(mut work) = self.updated(change) else {
            return Some(ChangeSet::default());
        };
        // Recheck the whole rectangle immediately before writing. A concurrent
        // change to a side edge will be incorporated on the next observation.
        if cfg!(test) || Self::read(self.output.monitor) != Some(self) {
            return None;
        }
        if work == self.work {
            return Some(change);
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
            return Some(ChangeSet::default());
        }
        // Explorer can reclaim just the bottom before the call returns.
        // Retain every confirmed edge for rollback, never an unverified one.
        let Some(now) = Self::read(self.output.monitor)
            .filter(|now| now.output == self.output && now.bounds == self.bounds)
        else {
            return Some(ChangeSet::default());
        };
        let applied = change.confirmed(now);
        if !applied.empty() && self.updated(applied) == Some(now.work) {
            frames::reflow(self, now);
        }
        Some(applied)
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Shell {
    process: u32,
    tray: HWND,
}

impl Shell {
    fn marked(self, owner: u32, mon: HMONITOR) -> bool {
        !self.tray.is_invalid()
            && pid(self.tray) == self.process
            && monitor(self.tray) == mon
            && state(self.tray) == (owner, false)
    }

    fn rectangle(self) -> Option<RECT> {
        let mut rect = RECT::default();
        (!self.tray.is_invalid() && unsafe { GetWindowRect(self.tray, &mut rect) }.is_ok())
            .then_some(rect)
    }
}

struct Target {
    host: HWND,
    shell: Shell,
    area: Area,
    wanted: Insets,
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
            let Some(wanted) = requested_pair(host) else {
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
            && requested_pair(self.host) == Some(self.wanted)
            && explorer() == self.shell.process
            && (tray.is_invalid() || self.shell.marked(owner, mon))
    }
}

/// A lease owns a depth, never an old screen rectangle. Preserve horizontal
/// and other rails, even if they changed between acquisition and restoration.
#[derive(Debug)]
struct Claim {
    before: i32,
    applied: Option<i32>,
    blocked: Option<i32>,
    first_reset: Option<Instant>,
    resets: u8,
    retry_after: Option<Instant>,
}
impl Claim {
    fn new(before: i32) -> Self {
        Self {
            before,
            applied: None,
            blocked: None,
            first_reset: None,
            resets: 0,
            retry_after: None,
        }
    }

    // Explorer sometimes reasserts the old tray repeatedly during one refresh.
    // Wait for that same hidden tray to be quiet before one last attempt.
    // A competing edge or a second wave of resets must stop automatic retries.
    fn allow_native_reset(&mut self, current: i32, native: bool, now: Instant) {
        if !native || current != self.before {
            self.retry_after = None;
            return;
        }
        if self.blocked.is_some() {
            if self.retry_after.is_some_and(|until| now >= until) {
                self.retry_after = None;
                self.applied = None;
                self.blocked = None;
            }
            return;
        }
        if self.applied.is_none() {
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
        } else if self.resets == 2 && current > 2 {
            self.defer_native(now);
        }
    }

    fn defer_native(&mut self, now: Instant) {
        if self.resets >= 3 || self.before <= 2 {
            return;
        }
        self.first_reset.get_or_insert(now);
        self.resets = 3;
        self.retry_after = Some(now + Duration::from_secs(3));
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
        self.retry_after = None;
        current != wanted
    }

    fn record(&mut self, wanted: i32, success: bool) {
        if success {
            self.applied = (wanted != self.before).then_some(wanted);
        } else {
            // Keep the last successful lease for rollback. The session can
            // schedule one late retry only on a verified native edge.
            self.blocked = Some(wanted);
        }
    }

    fn rollback(&self, current: i32) -> Option<i32> {
        (self.applied == Some(current)).then_some(self.before)
    }
}

#[derive(Default)]
struct Claims {
    bottom: Option<Claim>,
    top: Option<Claim>,
    tray_dpi: u32,
}
impl Claims {
    // WM_DPICHANGED need not replace either the monitor or the taskbar HWND.
    // The old baseline is then in the previous pixel scale. Accept an updated
    // baseline only from the same hidden native tray, never a guessed size.
    fn rescale(&mut self, area: Area, tray: RECT, dpi: u32) {
        if !(72..=480).contains(&dpi) || self.tray_dpi == dpi {
            return;
        }
        let Some(claim) = &mut self.bottom else {
            self.tray_dpi = dpi;
            return;
        };
        if self.tray_dpi == 0 {
            self.tray_dpi = dpi;
            return;
        }
        let Some(native) = area.tray_depth(tray) else {
            return;
        };
        // Leave Windows auto-hide and off-screen animation positions alone.
        // Wait for both DPI and geometry when the two change on different polls.
        if claim.before <= 2
            || !(3..=MAX_PX).contains(&native)
            || native == claim.before
            || tray.bottom.abs_diff(area.bounds.bottom) > 1
        {
            return;
        }
        let expected = (claim.before as u32 * dpi + self.tray_dpi / 2) / self.tray_dpi;
        let current = area.depth();
        let leased = claim.applied == Some(current);
        if expected.abs_diff(native as u32) > dpi.div_ceil(96).max(2)
            || (!leased && current.abs_diff(native) > 1)
        {
            return;
        }
        // A live lease can still be in force, or Explorer may already have
        // restored its own resized strip. Preserve only a verified lease.
        *claim = Claim::new(if leased { native } else { current });
        if leased {
            claim.record(current, true);
        }
        self.tray_dpi = dpi;
    }

    fn plan(
        &mut self,
        area: Area,
        wanted: Insets,
        available_bottom: bool,
        has_tray: bool,
        now: Instant,
    ) -> ChangeSet {
        let next = |slot: &mut Option<Claim>, current: i32, wanted: i32, available: bool| {
            if slot.is_none() && !available {
                return None;
            }
            let claim = slot.get_or_insert_with(|| Claim::new(current));
            if (claim.applied.is_some() && claim.before == current) || claim.retry_after.is_some() {
                // A secondary monitor may have no Explorer taskbar at all.
                // A reset to its verified zero baseline is still recoverable.
                claim.allow_native_reset(current, available && (has_tray || current == 0), now);
            }
            if claim.should_apply(current, wanted) && (claim.applied.is_some() || available) {
                Some(wanted)
            } else {
                None
            }
        };
        // An occupied top edge can disappear after a taskbar or toolbar is
        // closed. Never cache it as our baseline or fight it while occupied.
        // A reset to zero still goes through the bounded retry rules.
        let top = area.top_depth();
        if top > 0 && self.top.as_ref().and_then(|c| c.applied) != Some(top) {
            self.top = None;
        }
        ChangeSet {
            bottom: next(
                &mut self.bottom,
                area.depth(),
                wanted.bottom,
                available_bottom,
            ),
            // There is no hidden top taskbar to borrow. Only a genuinely
            // free upper edge or a matching lease can be changed.
            top: next(&mut self.top, top, wanted.top, top == 0),
        }
    }

    fn record(&mut self, wanted: ChangeSet, applied: ChangeSet, retry_native: bool, now: Instant) {
        if let (Some(claim), Some(px)) = (&mut self.bottom, wanted.bottom) {
            let ok = applied.bottom == Some(px);
            claim.record(px, ok);
            if !ok && claim.applied.is_none() && retry_native {
                claim.defer_native(now);
            }
        }
        if let (Some(claim), Some(px)) = (&mut self.top, wanted.top) {
            claim.record(px, applied.top == Some(px));
        }
    }

    fn rollback(&self, area: Area) -> ChangeSet {
        ChangeSet {
            bottom: self.bottom.as_ref().and_then(|c| c.rollback(area.depth())),
            top: self.top.as_ref().and_then(|c| c.rollback(area.top_depth())),
        }
    }
}

struct Lease {
    owner: u32,
    output: Output,
    bounds: RECT,
    shell: Shell,
    claims: Claims,
    retries: u8,
}

impl Lease {
    fn update(&mut self, target: &Target, owner: u32) {
        self.retries = 0;
        if !target.ready(owner) {
            return;
        }
        let bounds = target.shell.rectangle();
        let bottom = target.area.available(bounds);
        let tray = !target.shell.tray.is_invalid();
        if let Some(rect) = bounds {
            self.claims.rescale(target.area, rect, unsafe {
                GetDpiForWindow(target.shell.tray)
            });
        }
        let change = self
            .claims
            .plan(target.area, target.wanted, bottom, tray, Instant::now());
        if !change.empty()
            && target.ready(owner)
            && let Some(applied) = target.area.set(change)
        {
            self.claims
                .record(change, applied, tray && bottom, Instant::now());
        }
    }

    fn release(&mut self) -> bool {
        self.retries += 1;
        let Some(now) = Area::read(self.output.monitor) else {
            return self.retries >= 3;
        };
        // A display handle can be reused after a disconnect. Never copy
        // a saved coordinate to another monitor, including mirrored outputs.
        if now.output != self.output {
            return true;
        }
        if self.shell.marked(self.owner, now.output.monitor)
            && self.shell.process == explorer()
            && let Some(rect) = self.shell.rectangle()
        {
            self.claims
                .rescale(now, rect, unsafe { GetDpiForWindow(self.shell.tray) });
        }
        let change = self.claims.rollback(now);
        change.empty() || now.set(change) == Some(change) || self.retries >= 3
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
            if !target.ready(owner) {
                continue;
            }
            let mut lease = Lease {
                owner,
                output: target.area.output,
                bounds: target.area.bounds,
                shell: target.shell,
                claims: Claims::default(),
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
    fn one_delayed_reclaim_after_an_explorer_burst_is_bounded_and_cancelable() {
        let start = Instant::now();
        for interrupted in [None, Some((80, true)), Some((48, false))] {
            let mut c = Claim::new(48);
            c.record(66, true);
            for _ in 0..2 {
                c.allow_native_reset(48, true, start);
                assert!(c.should_apply(48, 66));
                c.record(66, true);
            }
            c.allow_native_reset(48, true, start);
            assert!(!c.should_apply(48, 66));
            assert_eq!(c.rollback(48), None);
            c.allow_native_reset(48, true, start + Duration::from_secs(2));
            assert!(!c.should_apply(48, 66));
            if let Some((other, valid)) = interrupted {
                c.allow_native_reset(other, valid, start + Duration::from_millis(2500));
                assert!(!c.should_apply(other, 66));
            }
            c.allow_native_reset(48, true, start + Duration::from_secs(4));
            assert_eq!(c.should_apply(48, 66), interrupted.is_none());
            if interrupted.is_none() {
                c.record(66, true);
                assert_eq!(c.rollback(66), Some(48));
            }
            for n in 5..120 {
                c.allow_native_reset(48, true, start + Duration::from_secs(n));
                assert!(!c.should_apply(48, 66));
            }
            assert!(c.should_apply(48, 70));
        }
    }
    #[test]
    fn one_failed_native_write_waits_for_a_stable_tray_and_never_loops() {
        let start = Instant::now();
        let mut c = Claim::new(48);
        c.record(66, false);
        c.defer_native(start);
        assert!(!c.should_apply(48, 66));
        c.allow_native_reset(48, true, start + Duration::from_secs(3));
        assert!(c.should_apply(48, 66));
        c.record(66, false);
        c.defer_native(start + Duration::from_secs(3));
        for n in 4..100 {
            c.allow_native_reset(48, true, start + Duration::from_secs(n));
            assert!(!c.should_apply(48, 66));
        }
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

    #[test]
    fn one_property_roundtrips_both_edges_and_all_old_bottom_tokens() {
        for bottom in 0..=MAX_PX {
            for top in [0, 1, 66, 186, MAX_PX] {
                let both = Insets { bottom, top };
                let token = both.token().unwrap();
                assert_eq!(Insets::unpack(token), Some(both));
                if top == 0 {
                    assert_eq!(Some(token), encode(bottom));
                }
            }
        }
        for bad in [0, 602, Insets::BASE, Insets::BASE * 601 + 1, usize::MAX] {
            assert_eq!(Insets::unpack(bad), None);
        }
        for (bottom, top) in [(0, -1), (-1, 0), (0, 601), (601, 0)] {
            assert!(Insets { bottom, top }.token().is_none());
        }
    }

    #[test]
    fn switching_rails_is_atomic_and_restores_the_original_rectangle() {
        let now = Instant::now();
        for (x, y, dpi) in [(0, 0, 1), (-3840, -2200, 3), (1920, 800, 2)] {
            let mut s = screen(x, y, dpi, 48 * dpi);
            s.work.left += 51;
            s.work.right -= 33;
            let original = s.work;
            let mut claims = Claims::default();
            for (bottom, top) in [(66, 0), (66, 62), (0, 62), (0, 0), (58, 60)] {
                let wanted = Insets {
                    bottom: bottom * dpi,
                    top: top * dpi,
                };
                let change = claims.plan(s, wanted, s.work.bottom == original.bottom, true, now);
                assert!(!change.empty());
                s.work = s.updated(change).unwrap();
                claims.record(change, change.confirmed(s), true, now);
                assert_eq!(s.depth(), wanted.bottom);
                assert_eq!(s.top_depth(), wanted.top);
                assert_eq!(s.work.left, original.left);
                assert_eq!(s.work.right, original.right);
                assert!(claims.plan(s, wanted, false, true, now).empty());
            }
            assert_eq!(s.updated(claims.rollback(s)), Some(original));
        }
    }

    #[test]
    fn a_foreign_edge_never_blocks_the_other_edge_or_gets_owned_by_coincidence() {
        let now = Instant::now();
        let wanted = Insets {
            bottom: 66,
            top: 62,
        };
        for foreign_top in [false, true] {
            for foreign_bottom in [false, true] {
                let mut s = screen(0, -720, 1, if foreign_bottom { 101 } else { 48 });
                if foreign_top {
                    s.work.top += 62;
                }
                let before = s.work;
                let mut claims = Claims::default();
                let change = claims.plan(s, wanted, !foreign_bottom, true, now);
                assert_eq!(change.top, (!foreign_top).then_some(62));
                assert_eq!(change.bottom, (!foreign_bottom).then_some(66));
                s.work = s.updated(change).unwrap();
                claims.record(change, change.confirmed(s), !foreign_bottom, now);
                let changed = Insets {
                    bottom: 55,
                    top: 54,
                };
                let next = claims.plan(s, changed, false, true, now);
                assert_eq!(next.top, (!foreign_top).then_some(54));
                assert_eq!(next.bottom, (!foreign_bottom).then_some(55));
                let rollback = claims.rollback(s);
                assert_eq!(rollback.top, (!foreign_top).then_some(0));
                assert_eq!(rollback.bottom, (!foreign_bottom).then_some(48));
                assert_eq!(s.updated(rollback), Some(before));
            }
        }
    }

    #[test]
    fn changed_edges_are_not_rolled_back_and_partial_success_is_kept() {
        let now = Instant::now();
        for upper in [true, false] {
            let wanted = Insets {
                bottom: 66,
                top: 62,
            };
            let mut s = screen(-1280, -720, 1, 48);
            let mut claims = Claims::default();
            let change = claims.plan(s, wanted, true, true, now);
            let mut applied = s;
            applied.work = s.updated(change).unwrap();
            if upper {
                applied.work.top = s.work.top + 20;
            } else {
                applied.work.bottom = s.work.bottom;
            }
            claims.record(change, change.confirmed(applied), true, now);
            let restore = claims.rollback(applied);
            assert_eq!(restore.top, (!upper).then_some(0));
            assert_eq!(restore.bottom, upper.then_some(48));
            s.work = s.updated(change).unwrap();
            if upper {
                s.work.bottom += 13;
            } else {
                s.work.top -= 20;
            }
            assert!(claims.rollback(s).empty());
        }
    }

    #[test]
    fn dpi_change_keeps_top_and_rebases_the_hidden_bottom_with_or_without_a_shell_reset() {
        let now = Instant::now();
        for (leased, current) in [(66, 66), (0, 0), (66, 96)] {
            let mut s = screen(-1920, -900, 1, 48);
            let tray = |depth| RECT {
                top: s.bounds.bottom - depth,
                ..s.bounds
            };
            let mut claims = Claims::default();
            claims.rescale(s, tray(48), 96);
            let old = Insets {
                bottom: leased,
                top: 62,
            };
            let first = claims.plan(s, old, true, true, now);
            s.work = s.updated(first).unwrap();
            claims.record(first, first.confirmed(s), true, now);
            s.work.bottom = s.bounds.bottom - current;

            // Explorer may publish the scale before it resizes the native tray.
            claims.rescale(s, tray(48), 192);
            assert_eq!(claims.tray_dpi, 96);
            claims.rescale(s, tray(96), 192);
            assert_eq!(claims.tray_dpi, 192);
            assert_eq!(claims.rollback(s).top, Some(0));
            assert_eq!(claims.rollback(s).bottom, (current != 96).then_some(96));

            let wanted = Insets {
                bottom: 132,
                top: 124,
            };
            let second = claims.plan(s, wanted, s.available(Some(tray(96))), true, now);
            assert_eq!(second.bottom, Some(132));
            assert_eq!(second.top, Some(124));
            s.work = s.updated(second).unwrap();
            claims.record(second, second.confirmed(s), true, now);
            assert_eq!(
                s.updated(claims.rollback(s)),
                Some(RECT {
                    bottom: s.bounds.bottom - 96,
                    ..s.bounds
                })
            );
        }
    }

    #[test]
    fn dpi_observation_rejects_foreign_autohide_and_unverified_baselines() {
        for (before, current, other, dpi) in [
            (48, 66, 96, 96),
            (48, 66, 96, 0),
            (48, 66, 88, 192),
            (48, 111, 96, 192),
            (48, 66, 2, 192),
            (2, 66, 96, 192),
            (0, 66, 96, 192),
        ] {
            let mut s = screen(1920, -900, 1, before);
            let mut claims = Claims::default();
            let tray = RECT {
                top: s.bounds.bottom - other,
                ..s.bounds
            };
            claims.rescale(s, tray, 96);
            let wanted = Insets { bottom: 66, top: 0 };
            let change = claims.plan(s, wanted, true, true, Instant::now());
            claims.record(change, change, true, Instant::now());
            s.work.bottom = s.bounds.bottom - current;
            claims.rescale(s, tray, dpi);
            assert_eq!(claims.tray_dpi, 96);
            assert_eq!(claims.rollback(s).bottom, (current == 66).then_some(before));
        }
    }

    #[test]
    fn a_secondary_display_without_an_explorer_tray_can_recover_free_rails() {
        let now = Instant::now();
        let wanted = Insets {
            bottom: 66,
            top: 62,
        };
        let mut s = screen(-1280, -720, 1, 0);
        let mut claims = Claims::default();
        for n in 0..6 {
            s.work = s.bounds;
            let change = claims.plan(s, wanted, s.available(None), false, now);
            if n < 3 {
                assert_eq!(change.bottom, Some(66));
                assert_eq!(change.top, Some(62));
                s.work = s.updated(change).unwrap();
                claims.record(change, change.confirmed(s), false, now);
                let undo = claims.rollback(s);
                assert_eq!(s.updated(undo), Some(s.bounds));
            } else {
                assert!(change.empty());
            }
        }
        s.work.top += 25;
        s.work.bottom -= 30;
        let resized = Insets {
            bottom: 132,
            top: 124,
        };
        assert!(
            claims
                .plan(s, resized, s.available(None), false, now)
                .empty()
        );
        assert!(claims.rollback(s).empty());
    }

    #[test]
    fn upper_edge_waits_for_a_foreign_toolbar_and_limits_native_resets() {
        let now = Instant::now();
        let wanted = Insets {
            bottom: 48,
            top: 54,
        };
        let mut current = screen(0, 0, 1, 48);
        let mut claims = Claims::default();
        for top in [0, 50, 50, 0, 35, 35] {
            current.work.top = top;
            let change = claims.plan(current, wanted, true, true, now);
            if top > 0 {
                assert!(change.empty());
                assert!(claims.rollback(current).empty());
            } else {
                assert_eq!(change.top, Some(54));
                current.work = current.updated(change).unwrap();
                claims.record(change, change, true, now);
            }
        }
        for i in 0..8 {
            current.work.top = 0;
            let change = claims.plan(current, wanted, true, true, now);
            if i < 3 {
                assert_eq!(change.top, Some(54));
                current.work = current.updated(change).unwrap();
                claims.record(change, change, true, now);
            } else {
                assert!(change.empty());
            }
        }
    }

    #[test]
    fn rails_cannot_cross_or_erase_a_tall_foreign_strip() {
        let mut s = screen(0, 0, 1, 600);
        let change = ChangeSet {
            top: Some(600),
            bottom: Some(0),
        };
        let moved = s.updated(change).unwrap();
        assert_eq!((moved.top, moved.bottom), (600, 720));
        assert!(
            s.updated(ChangeSet {
                top: Some(120),
                bottom: None
            })
            .is_none()
        );
        assert!(
            s.updated(ChangeSet {
                top: Some(601),
                bottom: Some(0)
            })
            .is_none()
        );
        s.work.top = 0;
        s.work.bottom = 77;
        assert_eq!(
            s.updated(ChangeSet {
                top: Some(60),
                bottom: None
            })
            .unwrap()
            .bottom,
            77
        );
    }
}
