//! Dock views are a projection. The global app list, pins and file search
//! stay unchanged when a window moves or a display is disconnected.
use super::{App, Apps, Group, Window};
use crate::{bar::Bar, dock::Scope, layout::APPS, shell::Screen};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use windows::Win32::{
    Foundation::{HWND, POINT},
    Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint, MonitorFromWindow},
};

type Origin = (i32, i32);
fn origin(s: Screen) -> Origin {
    (s.left, s.top)
}

#[derive(Default, Debug, PartialEq)]
struct Routing {
    scope: Scope,
    // Primary is first. Display identities never go into the profile.
    displays: Vec<(Origin, isize)>,
    owners: HashMap<isize, isize>,
}

impl Routing {
    fn locate(w: &Window) -> isize {
        // Windows reports the pre-minimize monitor for an iconic window.
        unsafe { MonitorFromWindow(HWND(w.handle as _), MONITOR_DEFAULTTONEAREST) }.0 as isize
    }
    fn capture(scope: Scope, displays: &[(isize, Screen)], windows: &[Window]) -> Self {
        Self {
            scope,
            displays: displays
                .iter()
                .map(|(_, s)| {
                    let p = POINT {
                        x: s.left + s.width / 2,
                        y: s.top + s.height / 2,
                    };
                    (
                        origin(*s),
                        unsafe { MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST) }.0 as isize,
                    )
                })
                .collect(),
            owners: windows
                .iter()
                .map(|w| (w.handle, Self::locate(w)))
                .collect(),
        }
    }
    fn project(
        &self,
        target: Origin,
        all: &[Group],
        pins: &[App],
        shortcuts: &[App],
    ) -> Vec<Group> {
        let Some(&(_, monitor)) = self.displays.iter().find(|(pos, _)| *pos == target) else {
            return all.to_vec();
        };
        let primary = self.displays[0].1;
        if self.scope == Scope::All || (self.scope == Scope::Primary && monitor == primary) {
            return all.to_vec();
        }
        let mut local = Vec::with_capacity(all.len());
        for g in all {
            let windows: Vec<_> = g
                .windows
                .iter()
                .filter(|w| {
                    let owner = self.owners.get(&w.handle).copied().unwrap_or_default();
                    if self.displays.iter().any(|d| d.1 == owner) {
                        monitor == owner
                    } else {
                        monitor == primary
                    }
                })
                .cloned()
                .collect();
            if !windows.is_empty() || pins.iter().chain(shortcuts).any(|a| a.key == g.app.key) {
                local.push(Group {
                    app: g.app.clone(),
                    windows,
                });
            }
        }
        local
    }
}

#[derive(Default)]
pub(super) struct Projections {
    routing: Routing,
    target: Origin,
    all: Vec<Group>,
    others: HashMap<Origin, Vec<Group>>,
    next: Option<Instant>,
}

impl Projections {
    pub(super) fn all_or<'a>(&'a self, local: &'a [Group]) -> &'a [Group] {
        if self.routing.scope == Scope::All {
            local
        } else {
            &self.all
        }
    }
    pub(super) fn each_layer(&mut self, mut f: impl FnMut(&mut [Group])) {
        if self.routing.scope != Scope::All {
            f(&mut self.all);
            for list in self.others.values_mut() {
                f(list);
            }
        }
    }
    pub(super) fn populate(
        &mut self,
        current: &mut Vec<Group>,
        pins: &[App],
        shortcuts: &[App],
    ) -> bool {
        if self.routing.scope == Scope::All {
            self.others.clear();
            self.all.clear();
            return false;
        }
        // A catalog update can precede the next movement poll.
        for w in current.iter().flat_map(|g| &g.windows) {
            self.routing
                .owners
                .entry(w.handle)
                .or_insert_with(|| Routing::locate(w));
        }
        let changed = self.all.len() != current.len()
            || self
                .all
                .iter()
                .zip(current.iter())
                .any(|(a, b)| a.app != b.app);
        self.all = std::mem::take(current);
        self.others.clear();
        for &(pos, _) in &self.routing.displays {
            let list = self.routing.project(pos, &self.all, pins, shortcuts);
            if pos == self.target {
                *current = list;
            } else {
                self.others.insert(pos, list);
            }
        }
        changed
    }
    fn swap(&mut self, local: &mut Vec<Group>, to: Origin) -> bool {
        if self.routing.scope == Scope::All || self.target == to {
            return false;
        }
        let Some(mut target) = self.others.remove(&to) else {
            return false;
        };
        std::mem::swap(local, &mut target);
        self.others.insert(self.target, target);
        self.target = to;
        true
    }
}

impl Apps {
    /// Switch all consumers at once, including separate buttons, close actions
    /// and thumbnails. Secondary rendering swaps back before processing input.
    pub(crate) fn select_projection(&mut self, screen: Screen) -> bool {
        self.screens.swap(&mut self.groups, origin(screen))
    }
    pub(crate) fn reset_projection_motion(&mut self) {
        self.folders.cancel_drag();
        self.split_drag = None;
        self.arrangement.invalidate();
        self.clear_zoom();
        self.press_front = None;
    }
    fn projection(&self, screen: Screen) -> &[Group] {
        let pos = origin(screen);
        if self.screens.routing.scope == Scope::All || self.screens.target == pos {
            return &self.groups;
        }
        self.screens.others.get(&pos).unwrap_or(&self.groups)
    }
    /// Measure exactly what will be drawn without changing the current drag,
    /// hover or window identities on either display.
    pub(crate) fn projection_width(&self, screen: Screen) -> f32 {
        self.width_for(self.projection(screen))
    }
    pub(crate) fn projection_counts(&self, screen: Screen) -> (usize, usize) {
        let list = self.projection(screen);
        (list.len(), list.iter().map(|g| g.windows.len()).sum())
    }
    fn route_dock(
        &mut self,
        now: Instant,
        scope: Scope,
        screen: Screen,
        displays: &[(isize, Screen)],
    ) -> bool {
        let scope = if displays.len() >= 2 {
            scope
        } else {
            Scope::All
        };
        let state = &mut self.screens;
        if scope == Scope::All {
            if state.routing.scope == Scope::All {
                return false;
            }
            *state = Projections::default();
        } else {
            if scope == state.routing.scope
                && state.target == origin(screen)
                && state.next.is_some_and(|t| t > now)
                && state
                    .routing
                    .displays
                    .iter()
                    .map(|d| d.0)
                    .eq(displays.iter().map(|d| origin(d.1)))
            {
                return false;
            }
            state.next = Some(now + Duration::from_millis(240));
            let routing = Routing::capture(scope, displays, &self.windows);
            if state.routing == routing && state.target == origin(screen) {
                return false;
            }
            state.routing = routing;
            state.target = origin(screen);
        }
        self.rebuild(true);
        self.reset_projection_motion();
        true
    }
}

impl Bar {
    pub(crate) fn sync_monitor_apps(&mut self, now: Instant) {
        if self.press.is_some() || self.apps.drag_active() {
            return;
        }
        if self
            .apps
            .route_dock(now, self.cfg.dock.scope, self.screen, &self.displays)
        {
            self.hide_peek();
            self.dirty(APPS);
            self.reposition(155, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (Vec<Group>, Vec<App>, Routing) {
        let mut groups = Vec::new();
        let mut pins = Vec::new();
        for (i, ids) in [vec![1, 2], vec![], vec![3], vec![4], vec![5]]
            .into_iter()
            .enumerate()
        {
            let app = App::executable(&format!("Tool{i}.exe"));
            if i < 2 {
                pins.push(app.clone());
            }
            groups.push(Group {
                app,
                windows: ids
                    .into_iter()
                    .map(|handle| Window {
                        handle,
                        pid: 1,
                        title: String::new(),
                        exe: String::new(),
                        model: String::new(),
                    })
                    .collect(),
            });
        }
        (
            groups,
            pins,
            Routing {
                scope: Scope::Local,
                displays: vec![((0, 0), 11), ((-1920, 40), 12)],
                owners: HashMap::from([(1, 11), (2, 12), (3, 11), (4, 12), (5, 0)]),
            },
        )
    }
    fn ids(groups: &[Group]) -> Vec<isize> {
        groups
            .iter()
            .flat_map(|g| &g.windows)
            .map(|w| w.handle)
            .collect()
    }
    #[test]
    fn two_displays_keep_empty_pins_and_separate_each_window_in_a_group() {
        let (groups, pins, mut map) = fixture();
        let left = map.project((-1920, 40), &groups, &pins, &[]);
        let right = map.project((0, 0), &groups, &pins, &[]);
        assert_eq!(ids(&left), [2, 4]);
        assert_eq!(ids(&right), [1, 3, 5]);
        assert!(left[1].windows.is_empty());
        assert_eq!(left[1].app, right[1].app);
        map.owners.insert(2, 11);
        let left = map.project((-1920, 40), &groups, &pins, &[]);
        assert_eq!(ids(&left), [4]);
        assert!(left[0].windows.is_empty());
        assert_eq!(ids(&groups), [1, 2, 3, 4, 5]);
    }
    #[test]
    fn folder_shortcuts_remain_on_both_displays_without_duplicating_remote_windows() {
        let (groups, pins, routing) = fixture();
        let grouped = [groups[2].app.clone(), groups[3].app.clone()];
        let left = routing.project((-1920, 40), &groups, &pins, &grouped);
        let right = routing.project((0, 0), &groups, &pins, &grouped);
        assert_eq!(left[2].app, right[2].app);
        assert_eq!(left[3].app, right[3].app);
        assert!(left[2].windows.is_empty() && right[3].windows.is_empty());
        assert_eq!(ids(&left), [2, 4]);
        assert_eq!(ids(&right), [1, 3, 5]);
    }
    #[test]
    fn measured_width_tracks_the_exact_line_on_each_screen_without_swapping() {
        use crate::{keys::SlotAction, taskbar::Buttons};
        let primary = Screen::default();
        let other = Screen {
            left: -1920,
            top: 40,
            ..Default::default()
        };
        let (groups, pins, routing) = fixture();
        let mut a = Apps::offline();
        a.pins = pins.clone();
        assert!(a.put_in_folder(&pins[1], &pins[0]));
        a.screens.routing = routing;
        a.groups = groups;
        assert!(a.screens.populate(&mut a.groups, &pins, &[]));
        for open in [false, true] {
            if open {
                a.folder_key(1, SlotAction::Open);
            }
            assert_eq!(a.folder_counts().2, open);
            for mode in [Buttons::Grouped, Buttons::Separate, Buttons::Adaptive] {
                a.buttons = mode;
                let here = a.width();
                let there = a.projection_width(other);
                assert_ne!(here, there);
                assert_eq!(a.projection_counts(other), (3, 2));
                assert_eq!(a.projection_width(primary), here);
                assert_eq!(ids(&a.groups), [1, 3, 5]);
                assert!(a.select_projection(other));
                assert_eq!(a.width(), there);
                assert_eq!(a.projection_width(primary), here);
                assert_eq!(ids(&a.groups), [2, 4]);
                assert!(a.select_projection(primary));
            }
        }
        // A stale local snapshot must never leak into All while routing resets.
        a.screens.routing.scope = Scope::All;
        a.groups = a.screens.all.clone();
        assert_eq!(a.projection_counts(other), (5, 5));
        assert_eq!(a.projection_width(other), a.width());
        assert!(!a.select_projection(other));
        assert!(!a.screens.populate(&mut a.groups, &pins, &[]));
        assert!(a.screens.others.is_empty());
        assert!(a.screens.all.is_empty());
    }
    #[test]
    fn swapping_screens_is_reversible_and_never_overwrites_global_order() {
        let (mut current, pins, mut routing) = fixture();
        routing.scope = Scope::Primary;
        let mut p = Projections {
            routing,
            ..Default::default()
        };
        let original = current.clone();
        assert!(p.populate(&mut current, &pins, &[]));
        assert_eq!(current, original);
        for _ in 0..50 {
            assert!(p.swap(&mut current, (-1920, 40)));
            assert!(!p.swap(&mut current, (-1920, 40)));
            assert_eq!(ids(&current), [2, 4]);
            assert_eq!(p.all_or(&current), original);
            assert!(p.swap(&mut current, (0, 0)));
            assert_eq!(original, current);
        }
        assert!(!p.swap(&mut current, (9000, 9000)));
        assert_eq!(original, current);
    }
}
