//! Only coalesce requests that still have no window. Explicit new-window
//! gestures, already running apps and different shortcuts remain independent.
use super::{App, Apps, Cmd, Duration, Group, HashMap, Instant, os};

const TIMEOUT: Duration = Duration::from_secs(6);

struct Request {
    launch: String,
    since: Instant,
    existing: Vec<(isize, u32)>,
}
#[derive(Default)]
pub(super) struct Pending(HashMap<String, Request>);

impl Pending {
    fn reserve(&mut self, app: &App, now: Instant, all: &[Group]) -> bool {
        self.0
            .retain(|_, pending| now.saturating_duration_since(pending.since) < TIMEOUT);
        if self.0.contains_key(&app.key) {
            return false;
        }
        // Local projections can be empty while this app already has a window
        // on a different monitor. A title update there is not a new launch.
        let existing = all
            .iter()
            .filter(|g| g.app.key == app.key)
            .flat_map(|g| &g.windows)
            .map(|w| (w.handle, w.pid))
            .collect();
        self.0.insert(
            app.key.clone(),
            Request {
                launch: app.launch.clone(),
                since: now,
                existing,
            },
        );
        true
    }
    pub(super) fn observe(&mut self, groups: &[Group], now: Instant) {
        self.0.retain(|key, pending| {
            now.saturating_duration_since(pending.since) < TIMEOUT
                && !groups
                    .iter()
                    .filter(|g| g.app.key == *key)
                    .flat_map(|g| &g.windows)
                    .any(|w| !pending.existing.contains(&(w.handle, w.pid)))
        });
    }
}
impl Apps {
    pub(crate) fn launch_failed(&mut self, path: &str) {
        self.pending.0.retain(|_, pending| pending.launch != path);
    }
    pub(super) fn launch_once(&mut self, app: &App, from_dock: bool) -> Vec<Cmd> {
        if self.interactive
            && app.can_launch()
            && (self.profile.as_os_str().is_empty() || !os::shift() && !crate::keys::held(17))
            && self.group(app).is_none_or(|g| g.windows.is_empty())
        {
            let all = self.screens.all_or(&self.groups);
            if !self.pending.reserve(app, Instant::now(), all) {
                return vec![Cmd::Close];
            }
            if from_dock {
                self.window_fx.watch_launch(&app.key);
            }
        }
        self.launch(&app.launch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_existing_remote_window_cannot_release_a_pending_local_launch() {
        let start = Instant::now();
        let mut pending = Pending::default();
        let app = App::executable("offline-1.exe");
        let mut groups = [Group {
            app: app.clone(),
            windows: vec![super::super::Window {
                handle: 10,
                pid: 1,
                title: String::new(),
                exe: String::new(),
                model: String::new(),
            }],
        }];
        assert!(pending.reserve(&app, start, &groups));
        groups[0].windows[0].title = "Title changed".into();
        pending.observe(&groups, start);
        assert!(!pending.reserve(&app, start, &groups));
        let mut new = groups[0].windows[0].clone();
        new.handle = 11;
        groups[0].windows.push(new);
        pending.observe(&groups, start);
        assert!(pending.reserve(&app, start, &groups));
        groups[0].windows[0].pid = 2;
        pending.observe(&groups, start);
        assert!(pending.reserve(&app, start, &groups));
    }

    #[test]
    fn unrelated_apps_retries_and_explicit_new_windows_do_not_share_a_guard() {
        let start = Instant::now();
        let mut apps = Apps::offline();
        apps.demo_catalogue();
        let a = apps.pins[0].clone();
        let b = apps.pins[1].clone();
        assert!(apps.pending.reserve(&a, start, &[]));
        assert!(apps.pending.reserve(&b, start, &[]));
        assert!(
            !apps
                .pending
                .reserve(&a, start + Duration::from_secs(1), &[])
        );
        apps.launch_failed(&b.launch);
        assert!(
            apps.pending
                .reserve(&b, start + Duration::from_secs(2), &[])
        );
        assert!(
            !apps
                .pending
                .reserve(&a, start + Duration::from_secs(5), &[])
        );
        assert!(apps.pending.reserve(&a, start + TIMEOUT, &[]));
        assert!(!apps.pending.reserve(&b, start + TIMEOUT, &[]));
        apps.groups[0].windows.push(super::super::Window {
            handle: 10,
            pid: 1,
            title: String::new(),
            exe: String::new(),
            model: String::new(),
        });
        apps.pending.observe(&apps.groups, start + TIMEOUT);
        assert!(apps.pending.reserve(&a, start + TIMEOUT, &[]));
        assert!(!apps.pending.reserve(&b, start + TIMEOUT, &[]));
        apps.set_interactive(true);
        assert!(matches!(
            apps.launch(&b.launch).as_slice(),
            [Cmd::Close, Cmd::Launch(_, _)]
        ));
    }
}
