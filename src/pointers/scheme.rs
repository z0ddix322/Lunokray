//! Optional, temporary system pointers. Only the guardian process ever changes
//! a shared role. The UI requests it on its own HWND after saving explicit consent.
//! The guardian owns independent snapshots for its entire lifetime, including
//! when the main window exits unexpectedly. No scheme is written to the registry.
mod win;

use super::Kind;
use crate::config::Config;
use std::{
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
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

fn generation(hwnd: HWND) -> usize {
    unsafe { GetPropW(hwnd, REQUEST).0 as usize }
}

pub fn request(hwnd: HWND, enabled: bool) -> bool {
    if hwnd.is_invalid() || crate::shell::pid(hwnd) != std::process::id() {
        return false;
    }
    unsafe {
        if enabled {
            if generation(hwnd) != 0 {
                return true;
            }
            // Distinguish a quick off/on between two guardian ticks. The low
            // three bits of the corresponding reply are reserved for status.
            let token = (NEXT.fetch_add(1, Ordering::Relaxed) % (usize::MAX >> 3)) + 1;
            SetPropW(hwnd, REQUEST, Some(HANDLE(token as _))).is_ok()
        } else {
            let _ = RemovePropW(hwnd, REQUEST);
            let _ = RemovePropW(hwnd, RESULT);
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

fn publish(hwnd: HWND, token: usize, status: Status) -> bool {
    if generation(hwnd) != token || token == 0 {
        return false;
    }
    let reply = (token << 3) | status as usize;
    unsafe { SetPropW(hwnd, RESULT, Some(HANDLE(reply as _))).is_ok() }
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
    fn design(&self, role: Kind, original: &Self::Shape) -> Option<Self::Cursor>;
    fn current(&self, role: Kind) -> Option<Self::Shape>;
    fn set(&mut self, role: Kind, cursor: &Self::Cursor) -> bool;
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

    fn install(&mut self, requested: impl Fn() -> bool) -> Result<(), Status> {
        if !self.desktop.permitted() || !requested() {
            return Err(Status::Suspended);
        }
        // Complete and validate every independent snapshot and replacement
        // before any mutation. A missing role leaves the whole desktop alone.
        for kind in ROLES {
            let original = self.desktop.snapshot(kind).ok_or(Status::Failed)?;
            let before = self.desktop.shape(&original).ok_or(Status::Failed)?;
            if self.desktop.current(kind).as_ref() != Some(&before) {
                return Err(Status::Suspended);
            }
            let design = self
                .desktop
                .design(kind, &before)
                .ok_or(Status::Suspended)?;
            let installed = self.desktop.shape(&design).ok_or(Status::Failed)?;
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
            if !requested()
                || !self.desktop.permitted()
                || self.desktop.current(item.kind).as_ref() != Some(&item.before)
            {
                return Err(Status::Suspended);
            }
            if item.before == item.installed {
                continue;
            }
            if !self.desktop.set(item.kind, &item.design) {
                return Err(Status::Failed);
            }
            item.changed = true;
            if self.desktop.current(item.kind).as_ref() != Some(&item.installed) {
                return Err(Status::Failed);
            }
        }
        if !requested() || !self.intact() {
            return Err(Status::Suspended);
        }
        Ok(())
    }

    fn intact(&self) -> bool {
        self.desktop.permitted()
            && self
                .roles
                .iter()
                .all(|item| self.desktop.current(item.kind).as_ref() == Some(&item.installed))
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
                    .is_some_and(|s| s != item.installed)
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
}

impl Session {
    fn restore(&mut self) -> bool {
        if self.lease.as_mut().is_some_and(|lease| !lease.restore()) {
            return false;
        }
        self.lease = None;
        true
    }

    fn begin(&mut self, hwnd: HWND, token: usize) -> Status {
        // A replacement guard must never adopt installed artwork as the
        // previous scheme after an unexpected loss of the original guard.
        if cfg!(test) || status(hwnd) != Status::Pending {
            return Status::Suspended;
        }
        let config = Config::load(&Config::path());
        if !config.system_pointers || !config.custom_pointers {
            return Status::Failed;
        }
        let mut lease = Lease::new(win::Windows);
        let result = lease.install(|| generation(hwnd) == token);
        self.lease = Some(lease);
        result.err().unwrap_or(Status::Active)
    }

    pub fn poll(&mut self, hwnd: HWND) {
        let token = generation(hwnd);
        if token != self.token {
            if !self.restore() {
                return;
            }
            self.token = token;
            if token == 0 {
                self.state = Status::Off;
                self.next_check = None;
                return;
            }
            self.state = self.begin(hwnd, token);
            self.next_check = Some(Instant::now() + Duration::from_secs(1));
            if !publish(hwnd, token, self.state) {
                self.state = Status::Failed;
            }
        } else if self.state == Status::Active
            && self.next_check.is_none_or(|t| Instant::now() >= t)
        {
            self.next_check = Some(Instant::now() + Duration::from_secs(1));
            if self.lease.as_ref().is_none_or(|lease| !lease.intact()) {
                self.state = Status::Suspended;
                let _ = publish(hwnd, token, self.state);
            }
        }
        if self.state != Status::Active && !self.restore() {
            self.state = Status::Failed;
            let _ = publish(hwnd, token, self.state);
        }
    }
}

#[cfg(test)]
mod tests;
