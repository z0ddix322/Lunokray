//! Optional, temporary system pointers. Only the guardian process ever changes
//! a shared role. The UI requests it on its own HWND after saving explicit consent.
//! The guardian owns independent snapshots for its entire lifetime, including
//! when the main window exits unexpectedly. No scheme is written to the registry.
mod check;
mod win;

use check::{CHECK_INTERVAL, Cause, Issue, READ_AGAIN, Retries, STARTUP_GRACE};

use super::Kind;
use crate::config::Config;
use std::{
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};
use windows::{
    Win32::{
        Foundation::{HANDLE, HWND},
        UI::WindowsAndMessaging::{GetPropW, RemovePropW, SetPropW},
    },
    core::{PCWSTR, w},
};

const REQUEST: PCWSTR = w!("Lunokray.PointerRequest.1");
const RESULT: PCWSTR = w!("Lunokray.PointerResult.1");
const DETAIL: PCWSTR = w!("Lunokray.PointerCheck.1");
static NEXT: AtomicUsize = AtomicUsize::new(1);

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Status {
    #[default]
    Off,
    Pending,
    Active,
    Suspended,
    Failed,
}

impl Status {
    pub(crate) fn can_retry(self, cfg: &Config) -> bool {
        cfg.custom_pointers && cfg.system_pointers && matches!(self, Self::Suspended | Self::Failed)
    }
}

fn generation(hwnd: HWND) -> usize {
    unsafe { GetPropW(hwnd, REQUEST).0 as usize }
}

pub fn request(hwnd: HWND, enabled: bool, refresh: bool) -> bool {
    if hwnd.is_invalid() || crate::shell::pid(hwnd) != std::process::id() {
        return false;
    }
    unsafe {
        if enabled {
            if !refresh && generation(hwnd) != 0 {
                return true;
            }
            // Distinguish a quick off/on between two guardian ticks. The low
            // three bits of the corresponding reply are reserved for status.
            let token = (NEXT.fetch_add(1, Ordering::Relaxed) % (usize::MAX >> 3)) + 1;
            SetPropW(hwnd, REQUEST, Some(HANDLE(token as _))).is_ok()
        } else {
            let _ = RemovePropW(hwnd, REQUEST);
            let _ = RemovePropW(hwnd, RESULT);
            let _ = RemovePropW(hwnd, DETAIL);
            generation(hwnd) == 0
        }
    }
}

fn decode(token: usize, reply: usize) -> Status {
    if token == 0 {
        return Status::Off;
    }
    if token != reply >> 3 {
        return Status::Pending;
    }
    match reply & 7 {
        n if n == Status::Active as usize => Status::Active,
        n if n == Status::Suspended as usize => Status::Suspended,
        n if n == Status::Failed as usize => Status::Failed,
        _ => Status::Pending,
    }
}

pub fn status(hwnd: HWND) -> Status {
    decode(generation(hwnd), unsafe {
        GetPropW(hwnd, RESULT).0 as usize
    })
}

pub(crate) fn diagnostic(hwnd: HWND) -> Option<serde_json::Value> {
    if !matches!(status(hwnd), Status::Suspended | Status::Failed) {
        return None;
    }
    Issue::unpack(unsafe { GetPropW(hwnd, DETAIL).0 as usize }).map(Issue::report)
}

fn publish(hwnd: HWND, token: usize, status: Status, problem: Option<Issue>) -> bool {
    if generation(hwnd) != token || token == 0 {
        return false;
    }
    let reply = (token << 3) | status as usize;
    unsafe {
        if let Some(issue) = problem {
            let _ = SetPropW(hwnd, DETAIL, Some(HANDLE(issue.pack() as _)));
        } else {
            let _ = RemovePropW(hwnd, DETAIL);
        }
        SetPropW(hwnd, RESULT, Some(HANDLE(reply as _))).is_ok()
    }
}

// Only the roles documented for SetSystemCursor. Other artwork remains local.
const ROLES: [Kind; 13] = [
    Kind::Arrow,
    Kind::Link,
    Kind::Text,
    Kind::Wait,
    Kind::Working,
    Kind::Move,
    Kind::NwSe,
    Kind::Horizontal,
    Kind::Precision,
    Kind::No,
    Kind::Vertical,
    Kind::NeSw,
    Kind::Up,
];

trait Desktop {
    type Cursor;
    type Shape: Eq;
    fn permitted(&self) -> bool;
    fn snapshot(&self, role: Kind) -> Option<Self::Cursor>;
    fn shape(&self, cursor: &Self::Cursor) -> Option<Self::Shape>;
    fn design(&self, role: Kind, original: &Self::Shape) -> Result<Self::Cursor, Issue>;
    fn dimensions(_shape: &Self::Shape) -> (i32, i32) {
        (0, 0)
    }
    fn current(&self, role: Kind) -> Option<Self::Shape>;
    fn set(&mut self, role: Kind, cursor: &Self::Cursor) -> bool;
}

fn verify<D: Desktop>(
    desktop: &D,
    kind: Kind,
    expected: &D::Shape,
    mismatch: Cause,
) -> Result<(), Issue> {
    let current = desktop
        .current(kind)
        .ok_or(Issue::at(Cause::ReadUnavailable, kind))?;
    if &current == expected {
        Ok(())
    } else {
        let (w, h) = D::dimensions(&current);
        Err(Issue::at(mismatch, kind).dimensions(w, h))
    }
}

struct Role<D: Desktop> {
    kind: Kind,
    original: D::Cursor,
    before: D::Shape,
    design: D::Cursor,
    installed: D::Shape,
    changed: bool,
}

struct Lease<D: Desktop> {
    desktop: D,
    roles: Vec<Role<D>>,
}

impl<D: Desktop> Lease<D> {
    fn new(desktop: D) -> Self {
        Self {
            desktop,
            roles: Vec::with_capacity(ROLES.len()),
        }
    }

    fn install(&mut self, requested: impl Fn() -> bool) -> Result<(), Issue> {
        if !self.desktop.permitted() {
            return Err(Issue::new(Cause::AccessBlocked));
        }
        if !requested() {
            return Err(Issue::new(Cause::RequestExpired));
        }
        // Capture every role first. Preflight can be repeated after an
        // unavailable read, but never after a write or an ownership change.
        for kind in ROLES {
            let original = self
                .desktop
                .snapshot(kind)
                .ok_or(Issue::at(Cause::Snapshot, kind))?;
            let before = self
                .desktop
                .shape(&original)
                .ok_or(Issue::at(Cause::ReadUnavailable, kind))?;
            verify(&self.desktop, kind, &before, Cause::SourceChanged)?;
            let design = self.desktop.design(kind, &before)?;
            let installed = self
                .desktop
                .shape(&design)
                .ok_or(Issue::at(Cause::DesignCopy, kind))?;
            self.roles.push(Role {
                kind,
                original,
                before,
                design,
                installed,
                changed: false,
            });
        }
        for item in &mut self.roles {
            if !requested() {
                return Err(Issue::new(Cause::RequestExpired));
            }
            if !self.desktop.permitted() {
                return Err(Issue::new(Cause::AccessBlocked));
            }
            verify(&self.desktop, item.kind, &item.before, Cause::SourceChanged)?;
            if item.before == item.installed {
                continue;
            }
            if !self.desktop.set(item.kind, &item.design) {
                return Err(Issue::at(Cause::Apply, item.kind));
            }
            item.changed = true;
            verify(&self.desktop, item.kind, &item.installed, Cause::Verify)?;
        }
        if !requested() {
            return Err(Issue::new(Cause::RequestExpired));
        }
        self.inspect()
    }

    fn inspect(&self) -> Result<(), Issue> {
        if !self.desktop.permitted() {
            return Err(Issue::new(Cause::AccessBlocked));
        }
        for item in &self.roles {
            verify(
                &self.desktop,
                item.kind,
                &item.installed,
                Cause::ShapeChanged,
            )?;
        }
        Ok(())
    }

    fn untouched(&self) -> bool {
        self.roles.iter().all(|role| !role.changed)
    }

    fn restore(&mut self) -> bool {
        for item in self.roles.iter_mut().rev().filter(|item| item.changed) {
            // Compare actual mask, alpha pixels, dimensions and hotspot. Shared
            // handles can outlive theme changes and are not an ownership token.
            let Some(current) = self.desktop.current(item.kind) else {
                continue;
            };
            if current != item.installed {
                // User or another theme has taken ownership. Never overwrite it.
                item.changed = false;
                continue;
            }
            if self.desktop.set(item.kind, &item.original)
                && self
                    .desktop
                    .current(item.kind)
                    .is_some_and(|s| s == item.before)
            {
                item.changed = false;
            }
        }
        self.roles.iter().all(|r| !r.changed)
    }
}

impl<D: Desktop> Drop for Lease<D> {
    fn drop(&mut self) {
        for _ in 0..3 {
            if self.restore() {
                break;
            }
        }
    }
}

/// Held by the existing guard, never by a child player or by the UI. Dropping
/// this value rolls back even if the owner process or its HWND no longer exists.
#[derive(Default)]
pub struct Session {
    token: usize,
    state: Status,
    lease: Option<Lease<win::Windows>>,
    next_check: Option<Instant>,
    retries: Retries,
}

impl Session {
    // A replacement guard must never adopt installed artwork as the
    // previous scheme after an unexpected loss of the original guard.
    pub(crate) fn finish(&mut self, hwnd: HWND, owner: u32) {
        let check = self.lease.as_ref().map(Lease::inspect);
        let clean_pending = self.state == Status::Pending && self.lease.is_none();
        let healthy = self.state == Status::Active && check == Some(Ok(()));
        let restored = self.restore();
        if self.token != 0 && crate::shell::pid(hwnd) == owner && generation(hwnd) == self.token {
            if !restored {
                let _ = publish(
                    hwnd,
                    self.token,
                    Status::Failed,
                    Some(Issue::new(Cause::Restore)),
                );
            } else if healthy || clean_pending {
                let _ = publish(hwnd, self.token, Status::Pending, None);
            } else if self.state == Status::Active {
                let _ = publish(
                    hwnd,
                    self.token,
                    Status::Suspended,
                    check.and_then(Result::err),
                );
            }
        }
    }

    fn restore(&mut self) -> bool {
        if self.lease.as_mut().is_some_and(|lease| !lease.restore()) {
            return false;
        }
        self.lease = None;
        true
    }

    fn begin(&mut self, hwnd: HWND) -> Result<(), Issue> {
        let token = self.token;
        if cfg!(test) || status(hwnd) != Status::Pending {
            return Err(Issue::new(Cause::PreviousOwner));
        }
        let config = Config::load(&Config::path());
        if !config.system_pointers || !config.custom_pointers {
            return Err(Issue::new(Cause::MissingSetting));
        }
        let mut lease = Lease::new(win::Windows(super::Design::from_config(&config)));
        let result = lease.install(|| generation(hwnd) == token);
        self.lease = Some(lease);
        result
    }

    fn report(&mut self, hwnd: HWND, state: Status, problem: Option<Issue>) {
        self.state = if publish(hwnd, self.token, state, problem) {
            state
        } else {
            Status::Failed
        };
    }

    pub fn poll(&mut self, hwnd: HWND) {
        let token = generation(hwnd);
        let now = Instant::now();
        if token != self.token {
            if !self.restore() {
                return;
            }
            let initial = self.token == 0;
            self.token = token;
            self.retries.clear();
            self.next_check = None;
            if token == 0 {
                self.state = Status::Off;
                return;
            }
            if status(hwnd) != Status::Pending {
                self.report(
                    hwnd,
                    Status::Suspended,
                    Some(Issue::new(Cause::PreviousOwner)),
                );
                return;
            }
            // Let the shell finish taskbar and work-area changes before
            // sampling shared cursors. Later explicit style changes are immediate.
            self.state = Status::Pending;
            if initial {
                self.next_check = Some(now + STARTUP_GRACE);
                return;
            }
        }
        if self.next_check.is_some_and(|t| now < t) {
            return;
        }
        self.next_check = None;
        match self.state {
            Status::Pending => match self.begin(hwnd) {
                Ok(()) => {
                    self.retries.clear();
                    self.report(hwnd, Status::Active, None);
                    self.next_check = Some(now + CHECK_INTERVAL);
                }
                Err(problem) => {
                    if self.lease.as_ref().is_some_and(Lease::untouched)
                        && self.retries.allow(problem)
                    {
                        self.lease = None;
                        self.next_check = Some(now + READ_AGAIN);
                        return;
                    }
                    self.report(hwnd, problem.status(), Some(problem));
                }
            },
            Status::Active => {
                let result = self
                    .lease
                    .as_ref()
                    .ok_or(Issue::new(Cause::PreviousOwner))
                    .and_then(Lease::inspect);
                match result {
                    Ok(()) => {
                        self.retries.clear();
                        self.next_check = Some(now + CHECK_INTERVAL);
                    }
                    Err(problem) if self.retries.allow(problem) => {
                        // Only read again. Never write into a role whose owner
                        // could not be established.
                        self.next_check = Some(now + READ_AGAIN);
                        return;
                    }
                    Err(problem) => self.report(hwnd, problem.status(), Some(problem)),
                }
            }
            _ => (),
        }
        if self.state != Status::Active && !self.restore() {
            self.report(hwnd, Status::Failed, Some(Issue::new(Cause::Restore)));
        }
    }
}
#[cfg(test)]
mod tests;
