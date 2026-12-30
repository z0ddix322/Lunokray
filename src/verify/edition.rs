//! Exercise the real input, layout and renderer in an isolated synthetic profile.
use super::*;

fn tap(bar: &mut Bar, id: &str) {
    assert!(bar.click_id(id), "missing {id} on {}", bar.page);
    settle(bar).unwrap();
}
fn click_button(bar: &mut Bar, id: &str, button: u32) {
    let (x, y) = bar
        .hit_center(id)
        .unwrap_or_else(|| panic!("no {id} on {}", bar.page));
    bar.mouse_move(x, y);
    bar.mouse_down(x, y, button);
    bar.mouse_up(x, y, button);
    settle(bar).unwrap();
}
fn shut(bar: &mut Bar) {
    bar.close(false);
    bar.leave();
    settle(bar).unwrap();
    assert!(bar.page.is_empty() && bar.press.is_none());
}
fn output(bar: &Bar, dir: &Path, name: &str) {
    let (w, h, _, _) = bar.screen.canvas();
    let path = dir.join(format!("{name}-{w}x{h}.bgra"));
    fs::write(path, bar.renderer.surface.pixels()).unwrap();
}
fn connected(row: &Row, a: usize, b: usize) -> bool {
    let (a, b) = (row[a], row[b]);
    (a.x + a.w - b.x).abs() < 0.02 && (a.bottom - b.bottom).abs() < 0.02 && (a.h - b.h).abs() < 0.02
}
fn chips(bar: &mut Bar, dir: &Path) {
    use crate::clusters::{DWELL, Groups};
    let saved = bar.cfg.clone();
    let mobile = bar.devices.state.portable;
    bar.devices.state.portable = false;
    bar.cfg.restore_layout();
    bar.cfg.islands = true;
    bar.cfg.glass = true;
    bar.cfg.sizes.panel = 150;
    bar.cfg.sizes.gap = 10;
    bar.cfg.sizes.menus = 110;
    bar.cfg
        .panel_colors
        .sections
        .fill(Some(crate::panel_color::Paint {
            rgb: 723728,
            transparency: 29,
        }));
    bar.sync_sizes();
    bar.repaint();
    bar.reposition(0, true);
    settle(bar).unwrap();
    let normal = bar.shown;
    assert!(normal[POWER].alpha < 0.01 && normal[TRAY].alpha < 0.01);
    assert!(connected(&normal, CONTROL, SOUND) && connected(&normal, SOUND, LANG));
    assert!(!connected(&normal, LANG, DATE));
    assert_eq!(
        bar.target(
            bar.hit_center("s:lang").unwrap().0,
            bar.hit_center("s:lang").unwrap().1
        )
        .unwrap()
        .index,
        LANG
    );
    output(bar, dir, "language");
    bar.dock_hotkey(crate::keys::Taskbar::Cycle(1));
    for _ in 0..N {
        if bar
            .dock_focus
            .as_ref()
            .is_some_and(|f| f.id == "s:controls")
        {
            break;
        }
        assert!(bar.dock_key(9, false, false, false));
    }
    for (key, expected) in [
        (39, "s:speaker"),
        (39, "s:lang"),
        (36, "s:controls"),
        (35, "s:lang"),
    ] {
        assert!(bar.dock_key(key, false, false, false));
        assert_eq!(bar.dock_focus.as_ref().unwrap().id, expected);
    }
    assert!(bar.dock_key(37, false, true, true));
    assert_ne!(bar.cfg.sequence(), STANDARD);
    assert!(bar.dock_key(39, false, true, true));
    assert_eq!(bar.cfg.sequence(), STANDARD);
    assert!(bar.dock_key(27, false, false, false));
    settle(bar).unwrap();
    tap(bar, "s:lang");
    assert!(bar.page.is_empty() && bar.press.is_none());
    click_button(bar, "s:lang", 1);
    assert_eq!(bar.page, "appmenu");
    shut(bar);
    click_button(bar, "s:speaker", 1);
    assert_eq!(bar.page, "appmenu");
    shut(bar);
    tap(bar, "s:speaker");
    assert_eq!(bar.page, "outputs");
    shut(bar);
    let at = bar.hit_center("s:lang").unwrap();
    let away = (at.0, at.1 - 100.);
    bar.mouse_down(at.0, at.1, 0);
    bar.mouse_move(away.0, away.1);
    bar.mouse_up(away.0, away.1, 0);
    settle(bar).unwrap();
    assert!(bar.page.is_empty() && !connected(&bar.shown, SOUND, LANG));
    output(bar, dir, "detached");
    // A held language chip should insert immediately to the left of the clock.
    let at = bar.hit_center("s:lang").unwrap();
    let p = bar.shown[DATE];
    let over = (p.x + p.w * 0.32, p.bottom - p.h / 2.);
    bar.mouse_down(at.0, at.1, 0);
    bar.mouse_move(over.0, over.1);
    let press = bar.press.as_mut().unwrap();
    assert_eq!(press.join.unwrap().target, DATE);
    press.join.as_mut().unwrap().since = Instant::now() - DWELL;
    settle(bar).unwrap();
    output(bar, dir, "joining");
    assert!(bar.shown[LANG].bottom < p.bottom - p.h * 0.55);
    bar.mouse_up(over.0, over.1, 0);
    settle(bar).unwrap();
    assert!(connected(&bar.shown, LANG, DATE));
    assert!(!connected(&bar.shown, SOUND, LANG));
    output(bar, dir, "by-time");
    let before = bar.cfg.arrangement;
    let order = bar.cfg.order.clone();
    let (x, y) = bar.hit_center("s:lang").unwrap();
    bar.mouse_down(x, y, 0);
    bar.mouse_move(x, 14.);
    assert!(bar.cfg.arrangement.top[LANG]);
    assert!(bar.key_down(27, false, false));
    settle(bar).unwrap();
    assert_eq!(before, bar.cfg.arrangement);
    assert_eq!(order, bar.cfg.order);
    assert!(connected(&bar.shown, LANG, DATE));

    bar.switch("arrange");
    settle(bar).unwrap();
    output(bar, dir, "chips");
    tap(bar, "arrange:lang:0");
    assert!(connected(&bar.shown, SOUND, LANG));
    tap(bar, "arrange:move:5:0");
    assert!(connected(&bar.shown, LANG, SOUND));
    tap(bar, "arrange:move:5:1");
    assert!(connected(&bar.shown, SOUND, LANG));
    tap(bar, "arrange:seam:5");
    assert!(!connected(&bar.shown, SOUND, LANG));
    tap(bar, "arrange:seam:5");
    assert!(connected(&bar.shown, SOUND, LANG));
    tap(bar, "arrange:edge:5:0");
    assert!(bar.cfg.arrangement.top[LANG]);
    tap(bar, "arrange:lang:1");
    assert!(connected(&bar.shown, LANG, DATE));
    tap(bar, "arrange:lang:2");
    assert!(!connected(&bar.shown, LANG, DATE));
    tap(bar, "arrange:preset:1");
    tap(bar, "arrange:all");
    assert_eq!(bar.cfg.arrangement.groups, Groups::ONE);
    assert!(bar.cfg.arrangement.top.iter().all(|up| !*up));
    let seq: Vec<_> = bar.cfg.rail(false, false).collect();
    for pair in seq.windows(2) {
        assert!(connected(&bar.shown, pair[0], pair[1]));
    }
    let round: crate::config::Config =
        serde_json::from_slice(&serde_json::to_vec(&bar.cfg).unwrap()).unwrap();
    assert_eq!(round.sequence(), bar.cfg.sequence());
    assert_eq!(round.arrangement, bar.cfg.arrangement);
    shut(bar);
    bar.leave();
    settle(bar).unwrap();
    output(bar, dir, "one");
    // The alpha at a joint is the same as the surrounding material. It
    // must not be a transparent slit or a second translucent overlay.
    let (w, _, _, _) = bar.screen.canvas();
    let bytes = bar.renderer.surface.pixels();
    let rgba = |x: usize, y: usize| &bytes[(y * w as usize + x) * 4..(y * w as usize + x + 1) * 4];
    for pair in seq.windows(2) {
        let right = bar.shown[pair[1]];
        let x = right.x.round() as usize;
        let y = (right.bottom - right.h * 0.5).round() as usize;
        let a = rgba(x - 1, y)[3];
        let b = rgba(x, y)[3];
        assert!(
            (176..=186).contains(&a) && a.abs_diff(b) <= 1,
            "joint {} {} at x={x} alpha={a} vs {b}",
            pair[0],
            pair[1]
        );
    }
    for id in [
        "s:controls",
        "s:speaker",
        "s:lang",
        "s:calendar",
        "s:launcher",
    ] {
        let at = bar.hit_center(id).unwrap();
        bar.mouse_move(at.0, at.1);
        settle(bar).unwrap();
        assert_eq!(bar.target(at.0, at.1).unwrap().id, id);
        tap(bar, id);
        shut(bar);
    }
    bar.switch("arrange");
    settle(bar).unwrap();
    tap(bar, "arrange:apart");
    assert_eq!(bar.cfg.arrangement.groups, Groups::SEPARATE);
    for pair in seq.windows(2) {
        assert!(!connected(&bar.shown, pair[0], pair[1]));
    }
    tap(bar, "arrange:reset");
    assert_eq!(bar.cfg.sequence(), STANDARD);
    assert_eq!(bar.cfg.arrangement.groups, Groups::default());
    shut(bar);
    assert_eq!(bar.shown, normal);
    bar.cfg.islands = false;
    bar.repaint();
    bar.reposition(0, true);
    settle(bar).unwrap();
    for id in [
        "s:tray",
        "s:speaker",
        "s:lang",
        "s:notices",
        "s:hub",
        "s:controls",
    ] {
        assert!(bar.hit_center(id).is_some(), "missing {id}");
    }
    assert!(bar.hit_center("s:power").is_none());
    bar.switch("arrange");
    settle(bar).unwrap();
    output(bar, dir, "extended");
    shut(bar);
    bar.cfg = saved;
    bar.devices.state.portable = mobile;
    bar.sync_sizes();
    bar.repaint();
    bar.reposition(0, true);
    settle(bar).unwrap();
}

fn arrangement(bar: &mut Bar, dir: &Path) {
    tap(bar, "s:controls");
    bar.switch("look");
    settle(bar).unwrap();
    tap(bar, "s:arrange");
    assert_eq!(bar.page, "arrange");
    tap(bar, "arrange:preset:1");
    assert_eq!(bar.cfg.arrangement.top, crate::arrangement::SPLIT);
    output(bar, dir, "layout");
    tap(bar, "arrange:edge:1:0");
    assert!(bar.cfg.arrangement.top[MUSIC]);
    tap(bar, "arrange:flip:1");
    assert!(!bar.cfg.arrangement.top[MUSIC]);
    tap(bar, "arrange:center");
    assert!(!bar.cfg.arrangement.centered);
    shut(bar);
    let idle = bar.shown;
    tap(bar, "s:launcher");
    assert_eq!(bar.expanded(), Some(APPS));
    shut(bar);
    bar.switch("dock");
    settle(bar).unwrap();
    tap(bar, "s:arrange");
    tap(bar, "arrange:center");
    shut(bar);
    assert_eq!(bar.shown, idle);
    for id in ["s:launcher", "s:search"] {
        let px = bar.renderer.surface.pixels().to_vec();
        assert!(bar.click_id(id));
        bar.render(Instant::now()).unwrap();
        assert_eq!(bar.shown, idle);
        assert!(
            bar.renderer.surface.pixels() == px,
            "dock changed on the first frame of {id}"
        );
        let start = bar.motion.since;
        let mut last = 0.;
        let area = bar.banner_area();
        for ms in (16..=368).step_by(16) {
            bar.render(start + Duration::from_millis(ms)).unwrap();
            let pos = bar.center.last.unwrap();
            assert!(
                pos.alpha >= last
                    && pos.rect().y >= area.y + 4.
                    && pos.bottom <= area.y + area.h - 4.
            );
            assert_eq!(bar.shown, idle);
            last = pos.alpha;
        }
        settle(bar).unwrap();
        assert!(bar.hit_center("s:launcher").is_some());
        assert!(bar.hit_center("a:q").is_some());
        output(
            bar,
            dir,
            if id == "s:launcher" {
                "start"
            } else {
                "search"
            },
        );
        let before = bar.renderer.surface.pixels().to_vec();
        assert!(bar.click_id(id));
        bar.render(Instant::now()).unwrap();
        assert_eq!(bar.shown, idle);
        assert!(
            before == bar.renderer.surface.pixels(),
            "close jumped on {id}"
        );
        shut(bar);
        assert!(bar.center.last.is_none());
        assert!(bar.row_presented, "stationary row missing after {id}");
    }
    // Move one complete control between edges, then press Escape on a return drag.
    let point = bar.hit_center("s:calendar").unwrap();
    let height = bar.screen.logical().1;
    assert!(point.1 < height * 0.25);
    bar.mouse_down(point.0, point.1, 0);
    bar.mouse_move(point.0, height - 20.);
    bar.mouse_up(point.0, height - 20., 0);
    settle(bar).unwrap();
    assert!(!bar.cfg.arrangement.top[DATE]);
    let (x, y) = bar.hit_center("s:calendar").unwrap();
    assert!(y > height * 0.75);
    bar.mouse_down(x, y, 0);
    bar.mouse_move(x, 14.);
    assert!(bar.cfg.arrangement.top[DATE]);
    assert!(bar.key_down(27, false, false));
    settle(bar).unwrap();
    assert!(!bar.cfg.arrangement.top[DATE]);
    bar.switch("arrange");
    settle(bar).unwrap();
    tap(bar, "arrange:preset:2");
    shut(bar);
    for p in bar.shown.iter().filter(|p| p.alpha > 0.5) {
        assert!(p.rect().y < 30.)
    }
    tap(bar, "s:controls");
    assert!(bar.shown[CONTROL].rect().y >= 0.);
    shut(bar);
    bar.switch("arrange");
    settle(bar).unwrap();
    tap(bar, "arrange:preset:0");
    shut(bar);
}
fn groups(bar: &mut Bar, dir: &Path) {
    let dest = "a:t:f1";
    let points = icon_points(bar, "a:t:");
    assert!(points.len() >= 5, "demo shortcuts");
    let (_, x, y) = points[1];
    let (_, to, ty) = points[4];
    bar.mouse_down(x, y, 0);
    bar.mouse_move(to, ty);
    assert!(bar.apps.folder_drag_hint(), "no dwell indicator");
    std::thread::sleep(Duration::from_millis(248));
    bar.dirty(APPS);
    bar.render(Instant::now()).unwrap();
    output(bar, dir, "hover");
    std::thread::sleep(Duration::from_millis(256));
    bar.mouse_up(to, ty, 0);
    bar.leave();
    settle(bar).unwrap();
    assert_eq!(bar.apps.folder_counts(), (1, 2, false));
    assert_eq!(icon_points(bar, "a:t:").len(), points.len() - 1);
    output(bar, dir, "folded");
    tap(bar, dest);
    assert_eq!(bar.apps.folder_counts(), (1, 2, true));
    std::thread::sleep(Duration::from_millis(193));
    let _ = bar.apps.poll();
    bar.dirty(APPS);
    settle(bar).unwrap();
    assert_eq!(icon_points(bar, "a:t:").len(), points.len() + 1);
    output(bar, dir, "inline");
    tap(bar, dest);
    click_button(bar, dest, 1);
    assert_eq!(bar.page, "appmenu");
    let menu_start = bar.menu.as_ref().unwrap().1;
    tap(bar, "a:folder:name");
    bar.key_down(65, true, false);
    for code in crate::i18n::pick("Моя студия", "My studio", "我的工作室").encode_utf16()
    {
        bar.character(code)
    }
    settle(bar).unwrap();
    assert_eq!(
        bar.value("a:folder:name"),
        crate::i18n::pick("Моя студия", "My studio", "我的工作室")
    );
    assert_eq!(
        bar.menu.as_ref().unwrap().1,
        menu_start,
        "editing must not change the anchor"
    );
    tap(bar, "a:folder:check:2");
    tap(bar, "a:folder:popup");
    output(bar, dir, "editor");
    tap(bar, "a:folder:save");
    assert!(bar.page.is_empty());
    assert_eq!(bar.apps.folder_counts(), (1, 3, false));
    tap(bar, dest);
    output(bar, dir, "grid");
    assert_eq!(bar.page, "appmenu");
    tap(bar, "a:folder:edit");
    tap(bar, "a:folder:dissolve");
    tap(bar, "a:folder:confirm");
    shut(bar);
    assert_eq!(bar.apps.folder_counts(), (0, 0, false));
    assert_eq!(points, icon_points(bar, "a:t:"));
}

fn other_pages(bar: &mut Bar, dir: &Path) {
    bar.switch("hub");
    settle(bar).unwrap();
    tap(bar, "s:clips");
    assert_eq!(bar.editor.focus, "clips:search");
    tap(bar, "clips:pause");
    assert!(!bar.cfg.clip_history);
    tap(bar, "clips:pause");
    assert!(bar.cfg.clip_history);
    tap(bar, "clips:pin:6");
    tap(bar, "clips:tab:pins");
    output(bar, dir, "pins");
    tap(bar, "clips:pin:6");
    tap(bar, "clips:tab:recent");
    assert!(bar.key_down(70, true, false));
    for c in "Luno".encode_utf16() {
        bar.character(c)
    }
    settle(bar).unwrap();
    assert_eq!(bar.value("clips:search"), "Luno");
    tap(bar, "clips:reset");
    tap(bar, "clips:clear");
    tap(bar, "clips:cancel");
    tap(bar, "clips:clear");
    tap(bar, "clips:confirm");
    assert!(bar.hit_center("clips:copy:6").is_none());
    tap(bar, "clips:tab:pins");
    assert!(bar.hit_center("clips:copy:1").is_some());
    tap(bar, "clips:copy:1");
    assert!(bar.page.is_empty());
    bar.switch("tray");
    settle(bar).unwrap();
    tap(bar, "tray:manage");
    tap(bar, "tray:item:1");
    output(bar, dir, "tray-edit");
    tap(bar, "tray:manage");
    assert_eq!(bar.tray.items.len(), 7);
    assert!(bar.key_down(72, true, false));
    settle(bar).unwrap();
    tap(bar, "tray:restore");
    assert!(bar.key_down(27, false, false));
    settle(bar).unwrap();
    assert_eq!(bar.tray.items.len(), 8);
    assert_eq!(bar.tray.hidden_count(), 0);
    shut(bar);

    bar.switch("notices");
    settle(bar).unwrap();
    tap(bar, "notice:access");
    tap(bar, "notice:appearance");
    tap(bar, "notice:glow");
    assert!(!bar.cfg.banners.glow_enabled());
    tap(bar, "notice:glow");
    tap(bar, "notice:seconds:8");
    assert_eq!(bar.cfg.banners.duration(), 8);
    for id in [
        "top-left",
        "top-center",
        "top-right",
        "bottom-left",
        "bottom-center",
        "bottom-right",
    ] {
        tap(bar, &format!("notice:placement:{id}"));
        assert_eq!(bar.cfg.banners.position_name(), id);
        tap(bar, "notice:preview");
        // A notification has a separate timeline from the panel's transitions.
        let born = bar
            .toast
            .as_ref()
            .and_then(|n| n.banner.as_ref())
            .unwrap()
            .born;
        bar.render(born + Duration::from_millis(330)).unwrap();
        let p = bar
            .toast
            .as_ref()
            .and_then(|n| n.banner.as_ref().map(|_| n.place))
            .expect("preview should be visible");
        let area = bar.banner_area();
        let delta = p.x + p.w / 2. - area.w / 2.;
        assert!(p.rect().y >= area.y && p.bottom <= area.y + area.h);
        assert_eq!(p.bottom < area.y + area.h / 2., id.starts_with("top"));
        assert!(if id.ends_with("left") {
            delta < 0.
        } else if id.ends_with("right") {
            delta > 0.
        } else {
            delta.abs() < 1.
        });
        if id == "top-right" {
            output(bar, dir, "alerts")
        }
        let tx = p.x + p.w / 2.;
        let ty = p.rect().y + p.h / 2.;
        assert!(
            bar.target(tx, ty)
                .is_some_and(|t| t.id.starts_with("banner:"))
        );
        bar.mouse_down(tx, ty, 2);
        bar.mouse_up(tx, ty, 2);
        settle(bar).unwrap();
        assert!(bar.toast.as_ref().is_none_or(|n| n.banner.is_none()));
    }
    shut(bar);
}

#[test]
#[ignore = "uses an isolated synthetic panel to test Dock, groups, history, tray and banners"]
fn walkthrough() {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    crate::i18n::preview_language();
    let dir = PathBuf::from(std::env::var_os("LUNOKRAY_PREVIEW_DIR").unwrap());
    fs::create_dir(&dir).unwrap();
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() }
    let screen = Screen {
        width: 1440,
        height: 850,
        dpi: 1.,
        reserved: 48.,
        ..Default::default()
    };
    let mut bar = Bar::new(HWND::default(), screen, dir.clone(), true, false).unwrap();
    bar.apps.demo_catalogue();
    bar.cfg.islands = true;
    bar.cfg.sizes.panel = 135;
    bar.cfg.sizes.icon = 28;
    bar.sync_sizes();
    bar.reset_screen(screen).unwrap();
    settle(&mut bar).unwrap();
    println!("Groups");
    groups(&mut bar, &dir);
    println!("Layout");
    arrangement(&mut bar, &dir);
    println!("Keyboard, independent controls and joined strips");
    chips(&mut bar, &dir);
    println!("History, tray and banners");
    other_pages(&mut bar, &dir);
    assert!(bar.cfg.clip_history);
    // Negative desktop origin, high DPI and the largest panel expose any
    // positions that still assume a single bottom rail.
    let small = Screen {
        width: 1280,
        height: 720,
        left: -1280,
        top: -90,
        dpi: 1.5,
        ..screen
    };
    bar.cfg.sizes.panel = 150;
    bar.cfg.bottom = 24.;
    for rails in [[true; N], crate::arrangement::SPLIT.map(|t| !t), [false; N]] {
        bar.cfg.arrangement.top = rails;
        bar.sync_sizes();
        bar.reset_screen(small).unwrap();
        settle(&mut bar).unwrap();
        let area = bar.banner_area();
        for pointer in [2., small.logical().1 - 3.] {
            bar.pointer = (0., pointer);
            for sticky in [false, true] {
                bar.notice("Lunokray", sticky);
                let toast = bar.toast.as_ref().unwrap().place;
                assert!(toast.rect().y >= area.y + 5. && toast.bottom <= area.y + area.h - 5.);
                if sticky && rails == [true; N] {
                    assert!(toast.bottom < small.logical().1 / 2.)
                }
                bar.toast = None;
            }
        }
        for page in ["sizes", "colors", "launcher", "search", "arrange"] {
            bar.switch(page);
            settle(&mut bar).unwrap();
            let popup = bar.menu.as_ref().unwrap().1;
            assert!(
                popup.rect().y >= area.y + 4. && popup.bottom <= area.y + area.h - 4.,
                "{page} overlaps the rail {rails:?}"
            );
            shut(&mut bar);
        }
    }
    drop(bar);
    unsafe { CoUninitialize() }
}

/// Compare the sparse frame the user would see with a full redraw at the
/// identical timestamp. A previous frame can otherwise leave a faint halo.
fn check_retained(bar: &mut Bar, t: Instant, label: &str) -> f64 {
    bar.render(t).unwrap();
    let fraction = bar.renderer.painted_fraction();
    let before = bar.renderer.surface.pixels().to_vec();
    bar.overlays = None;
    bar.can_reuse = false;
    bar.render(t).unwrap();
    assert_eq!(bar.renderer.painted_fraction(), 1.);
    let full = bar.renderer.surface.pixels();
    if before != full {
        let i = before.iter().zip(full).position(|(a, b)| a != b).unwrap();
        let stride = bar.screen.canvas().0 as usize;
        panic!(
            "{label}, dpi {}, first difference at ({},{}), {} vs {}",
            bar.screen.dpi,
            i / 4 % stride,
            i / 4 / stride,
            before[i],
            full[i]
        );
    }
    fraction
}

fn test_retention(bar: &mut Bar) {
    let mut total = 0;
    for dpi in [1., 1.25, 1.5, 2., 3.] {
        let screen = Screen {
            width: (1280. * dpi) as i32,
            height: (720. * dpi) as i32,
            dpi,
            reserved: 48.,
            ..Default::default()
        };
        bar.cfg.islands = true;
        bar.cfg.arrangement.top = crate::arrangement::SPLIT;
        bar.cfg.sizes.panel = 120;
        bar.sync_sizes();
        bar.reset_screen(screen).unwrap();
        settle(bar).unwrap();
        let mut popup = 0f64;
        let mut pulse = 0f64;
        for id in ["launcher", "search", ""] {
            bar.switch(id);
            bar.render(Instant::now()).unwrap();
            let start = bar.motion.since;
            for ms in [30, 55, 104, 181, 215, 320, 500] {
                let fraction = check_retained(bar, start + Duration::from_millis(ms), id);
                if (55..=181).contains(&ms) {
                    popup = popup.max(fraction);
                }
                total += 1;
            }
            settle(bar).unwrap();
        }
        assert!(
            popup < 0.7,
            "no savings on floating panel at {dpi}: {popup}"
        );
        for pos in crate::banner::Position::ALL {
            bar.cfg.banners.position = pos;
            bar.preview_banner();
            let n = bar.toast.as_ref().unwrap();
            let start = n.banner.as_ref().unwrap().born;
            for ms in [12, 74, 185, 238, 850, 2050, 4890, 4975, 5000] {
                let fraction = check_retained(bar, start + Duration::from_millis(ms), pos.name());
                pulse = pulse.max(fraction);
                total += 1;
            }
            bar.toast = None;
            settle(bar).unwrap();
        }
        assert!(pulse < 0.1, "no savings on notification at {dpi}: {pulse}");
        // Replace a moving notification across edges, then dismiss mid-flight.
        for pos in [
            crate::banner::Position::BottomLeft,
            crate::banner::Position::TopRight,
        ] {
            bar.cfg.banners.position = pos;
            bar.preview_banner();
            let start = bar.toast.as_ref().unwrap().banner.as_ref().unwrap().born;
            check_retained(bar, start + Duration::from_millis(142), "replace");
            total += 1;
        }
        bar.toast = None;
        check_retained(bar, Instant::now(), "dismiss");
        total += 1;
        println!(
            "DPI {dpi}, worst retained rectangle: panel {:.2}%, glow {:.2}%",
            popup * 100.,
            pulse * 100.
        );
    }
    println!("{total} frames match full redraw");
}

#[test]
#[ignore = "compares retained overlays and the Direct2D full redraw"]
fn retained_motion() {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    let dir = PathBuf::from(std::env::var_os("LUNOKRAY_PREVIEW_DIR").unwrap());
    fs::create_dir(&dir).unwrap();
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() }
    let screen = Screen {
        width: 1280,
        height: 720,
        dpi: 1.,
        reserved: 48.,
        ..Default::default()
    };
    let mut bar = Bar::new(HWND::default(), screen, dir, true, false).unwrap();
    bar.apps.demo_catalogue();
    test_retention(&mut bar);
    drop(bar);
    unsafe { CoUninitialize() }
}
