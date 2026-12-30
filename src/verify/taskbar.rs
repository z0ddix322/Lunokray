//! Exercise real pointer and keyboard handling with a disposable application list.
use super::*;
use crate::{
    apps::{Apps, GRID_PIN_X, STEP},
    contextual,
    keys::Taskbar,
};
use serde_json::{Value, json};

fn check(actions: &mut Vec<Value>, id: &str, ok: bool) {
    actions.push(json!({"id":id, "clicked":true, "ok":ok}));
}

fn click(bar: &mut Bar, id: &str) -> Result<bool> {
    let hit = bar.click_id(id);
    settle(bar)?;
    Ok(hit)
}

fn shortcuts(bar: &mut Bar, actions: &mut Vec<Value>) -> Result<()> {
    let icons = icon_points(bar, "a:t:");
    let mut ok = icons.len() >= 2;
    for (delta, index) in [(1, 0), (1, 1), (-1, 0), (-1, icons.len().saturating_sub(1))] {
        bar.dock_hotkey(Taskbar::Cycle(delta));
        settle(bar)?;
        ok &= bar
            .dock_focus
            .as_ref()
            .is_some_and(|f| icons.get(index).is_some_and(|i| i.0 == f.id));
    }
    ok &= bar.key_down(27, false, false) && bar.dock_focus.is_none();
    check(actions, "cycle-apps-and-cancel", ok);
    bar.dock_hotkey(Taskbar::Tray);
    settle(bar)?;
    let opened = bar.page == "tray";
    bar.key_down(27, false, false);
    settle(bar)?;
    check(
        actions,
        "open-and-close-tray",
        opened && bar.page.is_empty(),
    );
    bar.close(false);
    settle(bar)
}

fn settings(bar: &mut Bar, actions: &mut Vec<Value>) -> Result<()> {
    bar.switch("look");
    settle(bar)?;
    let entered = click(bar, "s:taskbar")? && bar.page == "taskbar";
    check(actions, "open-taskbar-preferences", entered);
    for (id, count) in [
        ("task:align", 2),
        ("task:buttons", 3),
        ("task:click", 2),
        ("task:displays", 2),
        ("task:search", 3),
        ("task:tasks", 3),
        ("task:widgets", 2),
        ("task:edge", 2),
        ("task:badges", 2),
        ("task:flash", 2),
        ("task:quick", 2),
        ("task:notices", 2),
    ] {
        let start = json!(bar.cfg.taskbar);
        let mut states = vec![start.clone()];
        let mut ok = true;
        for i in 1..=count {
            ok &= click(bar, id)? && bar.page == "taskbar";
            let current = json!(bar.cfg.taskbar);
            ok &= if i == count {
                current == start
            } else {
                !states.contains(&current)
            };
            states.push(current);
        }
        check(actions, id, ok);
    }
    let linked = click(bar, "s:system_tools")?
        && bar.page == "system_tools"
        && click(bar, "s:taskbar")?
        && bar.page == "taskbar"
        && click(bar, "s:look")?
        && bar.page == "look";
    check(actions, "system-tools-and-back", linked);
    bar.close(false);
    settle(bar)?;
    let original = bar.shown[DATE].w;
    let has = |bar: &Bar, id: &str| {
        bar.layers[DATE]
            .as_ref()
            .is_some_and(|l| l.ui.hits.iter().any(|h| h.id == id))
    };
    contextual::execute(bar, contextual::Choice::ToggleClock);
    settle(bar)?;
    let compact = bar.shown[DATE].w < original && has(bar, "s:calendar") && !has(bar, "s:clock");
    contextual::execute(bar, contextual::Choice::ToggleClock);
    settle(bar)?;
    check(
        actions,
        "clock-hide-and-restore",
        compact && bar.shown[DATE].w == original && has(bar, "s:clock"),
    );
    Ok(())
}

pub(super) fn exercise(bar: &mut Bar, dir: &Path, actions: &mut Vec<Value>) -> Result<()> {
    let screen = bar.screen;
    let cfg = bar.cfg.clone();
    let original = std::mem::replace(&mut bar.apps, Apps::offline());
    bar.apps.demo_catalogue();
    bar.cfg.taskbar = Default::default();
    bar.reset_screen(screen)?;
    settle(bar)?;
    shortcuts(bar, actions)?;
    settings(bar, actions)?;
    let order = icon_points(bar, "a:t:");
    let (_, x, y) = order[0];
    let (_, dx, dy) = order[2];
    bar.mouse_down(x, y, 0);
    bar.mouse_move(dx, dy);
    let mut dragging = bar.apps.drag_active();
    bar.launcher_key(true);
    settle(bar)?;
    dragging &= bar.page == "launcher" && bar.press.is_none() && !bar.apps.drag_active();
    bar.mouse_up(dx, dy, 0);
    for _ in 0..4 {
        dragging &= bar.track_launcher_drop(true, false) && bar.page == "launcher";
    }
    dragging &= bar.track_launcher_drop(false, false) && !bar.apps.launcher_drop;
    bar.launcher_key(false);
    settle(bar)?;
    dragging &= bar.page.is_empty() && icon_points(bar, "a:t:") == order;
    check(actions, "win-while-dragging-dock", dragging);
    bar.launcher_key(true);
    settle(bar)?;
    let mut external = bar.page == "launcher" && bar.apps.launcher_drop && !bar.owned_focus;
    external &= bar.track_launcher_drop(true, true);
    settle(bar)?;
    external &= bar.page.is_empty() && !bar.apps.launcher_drop && icon_points(bar, "a:t:") == order;
    check(actions, "win-drag-from-explorer-cancel", external);
    for dpi in [1., 1.25, 1.5, 2., 3.] {
        bar.apps = Apps::offline();
        bar.apps.demo_catalogue();
        let width = ((if dpi == 1. { 1920. } else { 1280. }) * dpi) as i32;
        bar.reset_screen(Screen {
            width,
            height: ((if dpi == 1. { 1080. } else { 720. }) * dpi) as i32,
            dpi,
            left: if dpi == 1.25 || dpi == 2. { -width } else { 0 },
            ..screen
        })?;
        settle(bar)?;
        let pinned = icon_points(bar, "a:t:");
        bar.switch("launcher");
        settle(bar)?;
        let icons = icon_points(bar, "a:g:");
        let (id, x, y) = icons
            .iter()
            .find(|(id, _, _)| {
                let dock = id.replace("a:g:", "a:t:");
                !pinned.iter().any(|p| p.0 == dock)
            })
            .ok_or_else(|| Error::from_hresult(E_FAIL))?;
        let p = if bar.centered_apps() {
            bar.center.last.ok_or_else(|| Error::from_hresult(E_FAIL))?
        } else {
            bar.shown[APPS]
        };
        let l = bar
            .active_layer()
            .ok_or_else(|| Error::from_hresult(E_FAIL))?;
        let dx = p.x + (l.pad + GRID_PIN_X + STEP) * p.w / (l.ui.width + 2. * l.pad);
        let dy = p.rect().y + (l.pad + l.ui.height - 23.) * p.h / (l.ui.height + 2. * l.pad);
        let mut ok = pinned.len() == 6;
        for cancel in [true, false] {
            bar.mouse_down(*x, *y, 0);
            bar.mouse_move(dx, dy);
            if bar.centered_apps() {
                let r = bar.shown[APPS].rect();
                ok &= bar.pin_slot_at(-10., r.y + r.h * 0.5).is_none();
                ok &= bar.pin_slot_at(r.x + r.w + 20., r.y + r.h * 0.5).is_none();
                ok &= bar.pin_slot_at(r.x + r.w * 0.5, r.y + r.h * 0.5).is_some();
                ok &= bar.pin_slot_at(dx, (p.bottom + r.y) * 0.5).is_none();
            }
            bar.launcher_key(true);
            bar.render(Instant::now())?;
            ok &= bar.page == "launcher"
                && !bar.apps.launcher_drop
                && bar.apps.pin_cursor == Some(1)
                && bar.apps.pin_dragging();
            if cancel {
                ok &= bar.key_down(27, false, false);
            } else if dpi == 1. {
                save(bar, dir, "pin-launcher")?;
            }
            bar.mouse_up(dx, dy, 0);
            settle(bar)?;
            ok &= bar.press.is_none() && !bar.apps.drag_active() && bar.apps.pin_cursor.is_none();
            if cancel {
                ok &= bar.page == "launcher" && icon_points(bar, "a:g:") == icons;
            }
        }
        let mut expected = pinned.iter().map(|p| p.0.clone()).collect::<Vec<_>>();
        expected.insert(1, id.replace("a:g:", "a:t:"));
        let actual: Vec<_> = icon_points(bar, "a:t:").into_iter().map(|p| p.0).collect();
        ok &= bar.page.is_empty() && actual == expected;
        check(actions, &format!("pin-from-launcher-{dpi}"), ok);
        bar.close(false);
    }
    bar.apps = original;
    bar.cfg = cfg;
    bar.reset_screen(screen)?;
    settle(bar)
}
