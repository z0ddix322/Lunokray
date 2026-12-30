//! Model the guard transaction without touching any shared Windows cursors.
use super::*;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

#[derive(Clone, Default)]
struct Fake {
    roles: Rc<RefCell<HashMap<Kind, i32>>>,
    writes: Rc<Cell<usize>>,
    missing: Option<Kind>,
    fail: Option<Kind>,
    unreadable: Option<Kind>,
    accessible: bool,
}

impl Fake {
    fn new() -> Self {
        let desktop = Self::default();
        for (i, role) in ROLES.into_iter().enumerate() {
            desktop.roles.borrow_mut().insert(role, i as i32 + 1);
        }
        desktop
    }
}

impl Desktop for Fake {
    type Cursor = i32;
    type Shape = i32;

    fn permitted(&self) -> bool {
        !self.accessible
    }
    fn snapshot(&self, role: Kind) -> Option<i32> {
        if self.missing == Some(role) {
            None
        } else {
            self.current(role)
        }
    }
    fn shape(&self, cursor: &i32) -> Option<i32> {
        Some(*cursor)
    }
    fn design(&self, _role: Kind, original: &i32) -> Result<i32, Issue> {
        Ok(-original)
    }
    fn current(&self, role: Kind) -> Option<i32> {
        if self.unreadable == Some(role) {
            return None;
        }
        self.roles.borrow().get(&role).copied()
    }
    fn set(&mut self, role: Kind, cursor: &i32) -> bool {
        if self.fail == Some(role) {
            return false;
        }
        self.writes.set(self.writes.get() + 1);
        self.roles.borrow_mut().insert(role, *cursor);
        true
    }
}

#[test]
fn retry_never_grants_consent_or_resets_an_active_lease() {
    let mut config = Config::default();
    for local in [false, true] {
        config.custom_pointers = local;
        for system in [false, true] {
            config.system_pointers = system;
            for state in [Status::Off, Status::Pending, Status::Active] {
                assert!(!state.can_retry(&config));
            }
            for interrupted in [Status::Suspended, Status::Failed] {
                assert_eq!(interrupted.can_retry(&config), local && system);
            }
        }
    }
}

#[test]
fn guard_drop_restores_prior_values_even_after_an_owner_exit() {
    let desktop = Fake::new();
    let before = desktop.roles.borrow().clone();
    {
        let mut lease = Lease::new(desktop.clone());
        assert_eq!(lease.install(|| true), Ok(()));
        assert_eq!(lease.inspect(), Ok(()));
        assert_eq!(desktop.writes.get(), 13);
    }
    assert_eq!(*desktop.roles.borrow(), before);
    assert_eq!(desktop.writes.get(), 26);
}

#[test]
fn preflight_failure_and_accessibility_never_modify_a_single_role() {
    let mut lease = Lease::new(Fake::new());
    lease.desktop.missing = Some(Kind::Up);
    assert_eq!(
        lease.install(|| true),
        Err(Issue::at(Cause::Snapshot, Kind::Up))
    );
    assert_eq!(lease.desktop.writes.get(), 0);
    let mut lease = Lease::new(Fake::new());
    lease.desktop.accessible = true;
    assert_eq!(
        lease.install(|| true),
        Err(Issue::new(Cause::AccessBlocked))
    );
    assert_eq!(lease.desktop.writes.get(), 0);
}

#[test]
fn partial_installation_rolls_back_only_the_successful_writes() {
    let desktop = Fake::new();
    let before = desktop.roles.borrow().clone();
    {
        let mut lease = Lease::new(desktop.clone());
        lease.desktop.fail = Some(Kind::Text);
        assert_eq!(
            lease.install(|| true),
            Err(Issue::at(Cause::Apply, Kind::Text))
        );
    }
    assert_eq!(desktop.writes.get(), 4);
    assert_eq!(*desktop.roles.borrow(), before);
}

#[test]
fn replacement_during_installation_aborts_before_modifying_the_changed_slot() {
    let desktop = Fake::new();
    let mut lease = Lease::new(desktop.clone());
    let mut expected = desktop.roles.borrow().clone();
    expected.insert(Kind::No, 700);
    let result = lease.install(|| {
        if desktop.writes.get() != 0 {
            desktop.roles.borrow_mut().insert(Kind::No, 700);
        }
        true
    });
    assert_eq!(result, Err(Issue::at(Cause::SourceChanged, Kind::No)));
    drop(lease);
    assert_eq!(*desktop.roles.borrow(), expected);
}

#[test]
fn changed_theme_wins_and_unreadable_roles_are_retried_without_blind_restore() {
    let desktop = Fake::new();
    let mut expected = desktop.roles.borrow().clone();
    let mut lease = Lease::new(desktop.clone());
    lease.install(|| true).unwrap();
    desktop.roles.borrow_mut().insert(Kind::Arrow, 81);
    expected.insert(Kind::Arrow, 81);
    assert_eq!(
        lease.inspect(),
        Err(Issue::at(Cause::ShapeChanged, Kind::Arrow))
    );
    lease.desktop.unreadable = Some(Kind::Link);
    assert!(!lease.restore());
    assert_eq!(desktop.current(Kind::Arrow), Some(81));
    assert_eq!(desktop.current(Kind::Link), Some(-2));
    lease.desktop.unreadable = None;
    assert!(lease.restore());
    assert_eq!(*desktop.roles.borrow(), expected);
}

#[test]
fn deactivation_between_guard_ticks_invalidates_the_old_acknowledgment() {
    let reply = (17 << 3) | Status::Active as usize;
    assert_eq!(decode(17, reply), Status::Active);
    assert_eq!(decode(0, reply), Status::Off);
    assert_eq!(decode(18, reply), Status::Pending);
}

#[test]
fn short_unavailable_read_rechecks_without_writes_or_reinstall() {
    let desktop = Fake::new();
    let mut lease = Lease::new(desktop.clone());
    lease.install(|| true).unwrap();
    let mut retry = Retries::default();
    let applied = desktop.roles.borrow().clone();
    lease.desktop.unreadable = Some(Kind::Link);
    for _ in 0..2 {
        let issue = lease.inspect().unwrap_err();
        assert_eq!(issue, Issue::at(Cause::ReadUnavailable, Kind::Link));
        assert!(retry.allow(issue));
        assert_eq!(*desktop.roles.borrow(), applied);
    }
    lease.desktop.unreadable = None;
    assert_eq!(lease.inspect(), Ok(()));
    assert_eq!(desktop.writes.get(), ROLES.len());
    retry.clear();
    desktop.roles.borrow_mut().insert(Kind::Text, 55);
    assert!(!retry.allow(lease.inspect().unwrap_err()));
    lease.restore();
    assert_eq!(desktop.current(Kind::Text), Some(55));
}

#[test]
fn deny_reacquisition_on_a_new_scheme_or_an_accessibility_change() {
    let desktop = Fake::new();
    let mut lease = Lease::new(desktop);
    assert!(lease.untouched());
    lease.install(|| true).unwrap();
    assert!(!lease.untouched());
    lease.desktop.accessible = true;
    let problem = lease.inspect().unwrap_err();
    assert_eq!(problem, Issue::new(Cause::AccessBlocked));
    assert!(!Retries::default().allow(problem));
}
