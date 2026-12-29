//! Narrow adapter over the taskbar's existing catalog. This module is included
//! from apps.rs, so no titles, shortcut arguments or recent items leave Apps.
use super::{App, Apps, SHELL, Window, os};
use crate::{ui::Image, workspaces::Target};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone)]
pub(crate) struct Choice {
    pub target: Target,
    pub label: String,
    pub icon: Option<Image>,
    pub pinned: bool,
    pub running: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct WindowKey {
    pub handle: isize,
    pub pid: u32,
}

fn target(app: &App) -> Option<Target> {
    if app.model == "Orbita.Video" {
        return None;
    }
    // Never launch the process host of a packaged app directly.
    if app.model.contains('!') {
        return Target::application(&app.model);
    }
    if let Some(exe) = Target::executable(&app.exe) {
        return Some(exe);
    }
    if let Some(id) = app.launch.strip_prefix(SHELL) {
        return Target::application(id);
    }
    Target::executable(&app.launch)
}

pub(crate) fn choices(apps: &Apps) -> Vec<Choice> {
    let mut list: Vec<Choice> = Vec::new();
    for g in &apps.groups {
        let Some(target) = target(&g.app) else {
            continue;
        };
        let pinned = apps.pinned(&g.app);
        let running = !g.windows.is_empty();
        if let Some(existing) = list.iter_mut().find(|c| c.target.same(&target)) {
            existing.pinned |= pinned;
            existing.running |= running;
            continue;
        }
        list.push(Choice {
            target,
            label: apps.label(&g.app),
            icon: apps.images.get(&g.app.launch).cloned().flatten(),
            pinned,
            running,
        });
    }
    list
}

fn matches(app: &App, item: &Target) -> bool {
    let candidate = match item {
        Target::Exe(path) => {
            app.exe.eq_ignore_ascii_case(path) || app.launch.eq_ignore_ascii_case(path)
        }
        Target::App(id) => {
            app.model.eq_ignore_ascii_case(id)
                || app
                    .launch
                    .strip_prefix(SHELL)
                    .is_some_and(|s| s.eq_ignore_ascii_case(id))
        }
    };
    candidate && target(app).is_some_and(|id| id.same(item))
}

// Closed, unpinned apps may not be on the launcher's first page. Queue their
// icons through the same bounded cache, never load shell icons during paint.
pub(crate) fn request_icon(apps: &mut Apps, item: &Target) {
    if let Some(app) = apps.catalog.iter().find(|app| matches(app, item)) {
        Apps::request(&apps.workers, &mut apps.images, app);
    }
}

pub(crate) fn preview_icon(
    apps: &Apps,
    item: &Target,
    ui: &mut crate::ui::Ui,
    x: f32,
    y: f32,
) -> bool {
    apps.profile.as_os_str().is_empty()
        && apps
            .catalog
            .iter()
            .find(|app| matches(app, item))
            .is_some_and(|app| apps.demo_icon(ui, app, x, y, 23.))
}

pub(crate) fn label_icon(apps: &Apps, item: &Target) -> (String, Option<Image>) {
    let Some(app) = apps
        .groups
        .iter()
        .map(|g| &g.app)
        .chain(&apps.catalog)
        .find(|app| matches(app, item))
    else {
        return (item.fallback_name(), None);
    };
    (
        apps.label(app),
        apps.images.get(&app.launch).cloned().flatten(),
    )
}

fn key(w: &Window) -> WindowKey {
    WindowKey {
        handle: w.handle,
        pid: w.pid,
    }
}

fn ordinary(w: &Window) -> bool {
    let Some((h, style)) = os::peek_frame(w) else {
        return false;
    };
    let extended = unsafe { GetWindowLongW(h, GWL_EXSTYLE) } as u32;
    extended & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0 | WS_EX_TOPMOST.0) == 0
        && style & WS_DISABLED.0 == 0
        && (style & WS_POPUP.0 == 0 || style & (WS_CAPTION.0 | WS_THICKFRAME.0) != 0)
        && unsafe { GetWindow(h, GW_OWNER) }.is_err()
}

// An app can have a modal dialog, a splash screen or a full-screen window.
// Suppress a duplicate launch even if none of its windows may be repositioned.
pub(crate) fn windows(apps: &Apps, item: &Target) -> (bool, Vec<WindowKey>) {
    let mut running = false;
    let mut list = Vec::new();
    for g in &apps.groups {
        if g.windows.is_empty() || !matches(&g.app, item) {
            continue;
        }
        for w in &g.windows {
            if os::valid(w) {
                running = true;
            }
            if ordinary(w) {
                list.push(key(w));
            }
        }
    }
    (running, list)
}

pub(crate) fn current(apps: &Apps, item: &Target, expected: WindowKey) -> bool {
    apps.groups.iter().any(|g| {
        g.windows.iter().any(|w| key(w) == expected && ordinary(w)) && matches(&g.app, item)
    })
}

pub(crate) fn scan(apps: &Apps) {
    let _ = apps.workers.scan.send(());
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_executable_or_app_id_crosses_the_boundary() {
        let link = App::new(
            "Custom".into(),
            r"C:\Pinned\Custom.lnk".into(),
            r"C:\App\app.exe".into(),
            "Browser".into(),
        );
        assert_eq!(target(&link).unwrap().launch(), r"C:\App\app.exe");
        let store = App::new(
            "Store".into(),
            r"C:\Pinned\Store.lnk".into(),
            r"C:\Windows\ApplicationFrameHost.exe".into(),
            "Example_abcd!App".into(),
        );
        assert_eq!(
            target(&store).unwrap().launch(),
            r"shell:AppsFolder\Example_abcd!App"
        );
        for bad in [
            "https://example.invalid",
            r"C:\Test\title.txt",
            r"C:\Pinned\Custom.lnk",
            "ms-settings:display",
        ] {
            assert!(
                target(&App::new(
                    "Test".into(),
                    bad.into(),
                    String::new(),
                    String::new()
                ))
                .is_none()
            );
        }
    }
}
