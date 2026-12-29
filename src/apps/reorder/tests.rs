use super::super::Window;
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "Orbita-Order-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        for file in ["app-pins.json", "icon-order.json"] {
            let _ = fs::remove_file(self.0.join(file));
        }
        let _ = fs::remove_dir(&self.0);
    }
}
fn fixture(temp: &Temp) -> Apps {
    let mut a = Apps::offline();
    a.profile = temp.0.join("app-pins.json");
    a.arrangement = Arrangement::load(&a.profile);
    a.interactive = true;
    a.catalog = ["A", "B", "C", "D"]
        .into_iter()
        .map(|name| {
            let path = format!(r"Q:\Synthetic\{name}.exe");
            App::new(name.into(), path.clone(), path, String::new())
        })
        .collect();
    a.pins = vec![a.catalog[0].clone(), a.catalog[2].clone()];
    for i in [1, 3] {
        a.windows.push(Window {
            handle: i as isize + 1,
            pid: i as u32 + 10,
            title: format!("Fixture {i}"),
            exe: a.catalog[i].exe.clone(),
            model: String::new(),
        });
    }
    a.rebuild(true);
    a
}
fn ids(a: &Apps) -> String {
    a.groups
        .iter()
        .map(|g| g.app.name.as_str())
        .collect::<String>()
}
fn drag(a: &mut Apps, src: usize, dst: usize, swap: bool, scale: f32) {
    let name = format!("a:t:{}", app_token(&a.groups[src].app));
    let step = a.dock_size.step;
    let rect = Rect::new(
        123. + src as f32 * step * scale,
        71.,
        step * scale,
        44. * scale,
    );
    let at = (rect.x + rect.w * 0.56, rect.y + rect.h * 0.57);
    a.begin_icons(&name, rect, at, true);
    assert!(a.drag_active());
    a.follow_icons(at.0 + (dst as f32 - src as f32) * step * scale, at.1, swap);
}

#[test]
fn custom_icon_cells_match_hits_hover_and_external_pin_targets() {
    use crate::ui::Draw;
    let mut a = Apps::offline();
    a.preview_pins(MAX_VISIBLE + 1);
    let default = a.width();
    assert_eq!(default, MAX_VISIBLE as f32 * STEP);
    let mut pin_strip = Ui::new(692., 460., WHITE);
    a.draw_pin_row(&mut pin_strip);
    for (icon, gap, step, image) in [
        (0, 0, 28., 18.),
        (18, 19, 37., 18.),
        (26, 11, 37., 26.),
        (32, 5, 37., 32.),
        (u8::MAX, u8::MAX, 52., 32.),
    ] {
        a.set_dock_sizes(icon, gap);
        assert_eq!(a.width(), MAX_VISIBLE as f32 * step);
        assert_eq!(a.row_slot(STEP * 1.49), 1);
        let mut pins = Ui::new(692., 460., WHITE);
        a.draw_pin_row(&mut pins);
        assert!(pins.ops == pin_strip.ops);
        let mut bar = Ui::new(a.width(), 44., WHITE);
        a.strip(&mut bar, Some(Instant::now()));
        assert_eq!(bar.hits.len(), MAX_VISIBLE);
        for (i, h) in bar.hits.iter().enumerate() {
            let x = i as f32 * step;
            assert_eq!(h.rect, Rect::new(x, 0., step, 44.));
            assert_eq!(a.pin_slot(x + step * 0.49), i);
            assert_eq!(a.pin_slot(x + step * 0.51), (i + 1).min(MAX_VISIBLE - 1));
        }
        assert_eq!(bar.hits.last().unwrap().id, "a:more");
        let icon_rects = |ui: &Ui| {
            ui.ops
                .iter()
                .filter_map(|op| match op {
                    Draw::Gradient(r, ..) => Some(*r),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let images = icon_rects(&bar);
        assert_eq!(images.len(), MAX_VISIBLE - 1);
        for (i, r) in images.iter().enumerate() {
            assert_eq!(r.w, image);
            assert_eq!(r.x + image * 0.5, (i as f32 + 0.5) * step);
        }
        let mut hover = Ui::new(a.width(), 44., WHITE);
        hover.hover = bar.hits[1].id.clone();
        a.strip(&mut hover, Some(Instant::now()));
        hover.ops.clear();
        hover.hits.clear();
        hover.time += 0.2;
        a.strip(&mut hover, Some(Instant::now()));
        let over = icon_rects(&hover)[1];
        assert!(over.w > image && over.w < step && over.y + over.h <= 38.);
        assert_eq!(over.x + over.w * 0.5, 1.5 * step);
        assert_eq!(bar.hits[1].rect, hover.hits[1].rect);
    }
}

#[test]
fn resizing_cancels_stale_drag_but_preserves_the_original_order() {
    let mut a = Apps::offline();
    a.demo_catalogue();
    let mut expected = a.icon_ids(Lane::Dock);
    a.set_dock_sizes(18, 5);
    drag(&mut a, 1, 4, false, 1.25);
    a.set_dock_sizes(18, 5);
    assert!(a.drag_active());
    a.set_dock_sizes(32, 20);
    assert!(!a.drag_active());
    assert!(a.finish_icons(true));
    assert_eq!(a.icon_ids(Lane::Dock), expected);
    drag(&mut a, 4, 1, true, 0.75);
    assert!(a.finish_icons(true));
    expected.swap(4, 1);
    assert_eq!(a.icon_ids(Lane::Dock), expected);
    a.set_dock_sizes(26, 11);
    assert_eq!(a.icon_ids(Lane::Dock), expected);
}

#[test]
fn dock_mixes_pins_and_open_apps_without_pinning_or_modifying_the_launcher() {
    let dir = Temp::new();
    let mut a = fixture(&dir);
    fs::write(&a.profile, b"[]").unwrap();
    let original = a.library.clone();
    assert_eq!(ids(&a), "ACBD");
    drag(&mut a, 3, 1, false, 0.87);
    assert_eq!(ids(&a), "ACBD");
    assert_eq!(a.arrangement.grab.as_ref().unwrap().target, Some(1));
    let mut main = Ui::new(a.width(), 44., WHITE);
    let mut secondary = Ui::new(a.width(), 44., WHITE);
    a.strip(&mut main, Some(Instant::now()));
    a.strip(&mut secondary, None);
    assert!(main.ops != secondary.ops);
    assert_eq!(main.hits.len(), secondary.hits.len());
    assert!(a.finish_icons(true));
    assert_eq!(ids(&a), "ADCB");
    assert!(!a.pinned(&a.catalog[3]));
    assert_eq!(fs::read(&a.profile).unwrap(), b"[]");
    assert_eq!(a.library, original);
    a.rebuild(true);
    assert_eq!(a.library, original);
    let mut window = a.windows.pop().unwrap();
    a.rebuild(false);
    assert_eq!(ids(&a), "ACB");
    window.pid += 30;
    window.handle += 100;
    a.windows.insert(0, window);
    a.rebuild(false);
    assert_eq!(ids(&a), "ADCB");
    let mut b = fixture(&dir);
    assert_eq!(ids(&b), "ADCB");
    assert_eq!(b.library, original);
    drag(&mut b, 0, 3, true, 1.);
    assert!(b.finish_icons(true));
    assert_eq!(ids(&b), "BDCA");
    assert_eq!(ids(&fixture(&dir)), "BDCA");
    let raw = fs::read_to_string(dir.0.join("icon-order.json")).unwrap();
    assert!(!raw.contains("Fixture") && !raw.contains(".exe") && !raw.contains("Synthetic"));
}
#[test]
fn release_outside_cancellation_and_disappearing_source_never_commit() {
    let dir = Temp::new();
    let mut a = fixture(&dir);
    drag(&mut a, 0, 3, false, 0.55);
    a.follow_icons(44., -200., false);
    assert!(a.finish_icons(true));
    assert_eq!(ids(&a), "ACBD");
    drag(&mut a, 0, 3, false, 0.55);
    assert!(a.finish_icons(false));
    assert_eq!(ids(&a), "ACBD");
    drag(&mut a, 3, 0, false, 0.55);
    a.windows.pop();
    a.rebuild(false);
    assert!(!a.drag_active());
    assert!(a.finish_icons(true));
    assert_eq!(ids(&a), "ACB");
    assert!(!dir.0.join("icon-order.json").exists());
    drag(&mut a, 1, 1, false, 1.);
    assert!(a.finish_icons(true));
    assert!(!dir.0.join("icon-order.json").exists());
}
#[test]
fn order_files_are_not_overwritten_on_parse_error_and_move_is_rolled_back() {
    let dir = Temp::new();
    let path = dir.0.join("icon-order.json");
    fs::write(&path, "{").unwrap();
    let mut a = fixture(&dir);
    drag(&mut a, 1, 3, false, 1.);
    assert!(!a.finish_icons(true));
    assert_eq!(ids(&a), "ACBD");
    assert_eq!(fs::read_to_string(path).unwrap(), "{");
}
#[test]
fn menu_moves_respect_the_visual_order_including_unpinned_groups() {
    let dir = Temp::new();
    let mut a = fixture(&dir);
    drag(&mut a, 3, 1, false, 0.75);
    assert!(a.finish_icons(true));
    let app = a.catalog[3].clone();
    assert!(a.nudge_icon(&app, -1));
    assert_eq!(ids(&a), "DACB");
    let mut b = fixture(&dir);
    assert_eq!(ids(&b), "DACB");
    assert!(b.nudge_icon(&app, 1));
    assert_eq!(ids(&b), "ADCB");
    assert!(b.nudge_icon(&app, 1));
    assert_eq!(ids(&b), "ACDB");
    assert_eq!(ids(&fixture(&dir)), "ACDB");
}
#[test]
fn moving_visible_icons_retains_places_for_temporarily_closed_apps() {
    let mut s = Saved::default();
    assert!(s.arrange(Lane::Dock, &[1, 2, 3, 4, 5]));
    assert!(s.arrange(Lane::Dock, &[4, 3, 1, 6]));
    assert_eq!(s.dock, vec![4, 2, 3, 1, 5, 6]);
    let saved = s.clone();
    assert!(!s.arrange(Lane::Dock, &[4, 3, 4]));
    assert_eq!(s, saved);
    assert!(s.arrange(Lane::Grid, &[3, 2, 1]));
    assert_eq!(s.dock, saved.dock);
}
#[test]
fn launcher_can_swap_across_pages_and_persist_without_affecting_the_dock() {
    let dir = Temp::new();
    let populate = |a: &mut Apps| {
        for i in 0..35 {
            let path = format!(r"Q:\Synthetic\Gallery-{i}.exe");
            a.catalog.push(App::new(
                format!("Demo {i}"),
                path.clone(),
                path,
                String::new(),
            ));
        }
        a.rebuild(true);
        a.open("launcher");
    };
    let mut a = fixture(&dir);
    populate(&mut a);
    let mut expected = a.library.clone();
    let z = 0.78;
    let r = Rect::new(34. + 2. * z, 55. + 2. * z, (GRID_W - 4.) * z, 78. * z);
    let at = (r.x + r.w / 2., r.y + r.h / 2.);
    let token = format!("a:g:{}", app_token(&a.library[0]));
    let (x, y) = (at.0 + GRID_W * z * 2., at.1);
    a.begin_icons(&token, r, at, true);
    a.follow_icons(x, y, false);
    assert_eq!(a.arrangement.grab.as_ref().unwrap().target, Some(2));
    a.wheel_icons(x, y, -1);
    assert_eq!(a.page, 1);
    assert_eq!(a.arrangement.grab.as_ref().unwrap().target, Some(30));
    let mut ui = Ui::new(692., 460., WHITE);
    a.draw(&mut ui, "launcher");
    assert!(a.finish_icons(false));
    assert_eq!(a.page, 0);
    assert_eq!(a.library, expected);
    a.begin_icons(&token, r, at, false);
    a.wheel_icons(x, y, -1);
    assert!(a.finish_icons(true));
    expected.swap(0, 30);
    assert_eq!(a.library, expected);
    assert_eq!(a.page, 1);
    assert_eq!(a.selected, 30);
    assert_eq!(ids(&a), "ACBD");
    let mut b = fixture(&dir);
    populate(&mut b);
    assert_eq!(b.library, expected);
    assert_eq!(ids(&b), "ACBD");
    b.change("Demo 11");
    let id = format!("a:g:{}", app_token(&b.library[0]));
    b.begin_icons(&id, r, at, true);
    assert!(!b.drag_active());
}
#[test]
fn overflow_and_every_source_target_pair_remain_bounded() {
    let mut apps = Apps::offline();
    let n = MAX_VISIBLE - 1;
    apps.preview_pins(MAX_VISIBLE + 1);
    let hidden = apps.icon_ids(Lane::Dock)[n..].to_vec();
    for swap in [false, true] {
        for src in 0..n {
            for dst in 0..n {
                let mut expected = apps.icon_ids(Lane::Dock);
                drag(&mut apps, src, dst, swap, 0.64);
                let g = apps.arrangement.grab.as_ref().unwrap();
                let mut projected = expected.clone();
                for i in 0..n {
                    projected[g.position(i)] = expected[i];
                }
                shift(&mut expected, src, dst, swap);
                assert_eq!(projected, expected);
                assert!(apps.finish_icons(true));
                assert_eq!(apps.icon_ids(Lane::Dock), expected);
                assert_eq!(apps.icon_ids(Lane::Dock)[n..], hidden);
            }
        }
    }
    let key = format!("a:t:{}", hidden[0]);
    apps.begin_icons(&key, Rect::new(0., 0., 37., 44.), (18., 22.), true);
    assert!(!apps.drag_active());
}
#[test]
fn ctrl_changes_drop_preview_without_moving_the_pointer() {
    let dir = Temp::new();
    let mut a = fixture(&dir);
    drag(&mut a, 0, 3, false, 1.);
    assert_eq!(a.arrangement.grab.as_ref().unwrap().position(1), 0);
    assert!(a.exchange_icons(true));
    assert_eq!(a.arrangement.grab.as_ref().unwrap().position(1), 1);
    assert_eq!(a.arrangement.grab.as_ref().unwrap().position(3), 0);
    assert!(!a.exchange_icons(true));
    assert!(a.exchange_icons(false));
    assert_eq!(a.arrangement.grab.as_ref().unwrap().position(3), 2);
    assert!(a.exchange_icons(true));
    assert!(a.finish_icons(true));
    assert_eq!(ids(&a), "DCBA");
    assert!(!a.exchange_icons(false));
}

#[test]
fn overflow_menu_promotes_a_hidden_icon_without_pin_or_launch() {
    use super::super::{Action, Kind};
    let temp = Temp::new();
    let mut a = Apps::offline();
    a.preview_pins(MAX_VISIBLE + 1);
    a.profile = temp.0.join("app-pins.json");
    a.arrangement = Arrangement::load(&a.profile);
    a.interactive = true;
    let before = a.pins.clone();
    let mut expected = a.icon_ids(Lane::Dock);
    let promoted = a.groups[MAX_VISIBLE].app.clone();
    a.overflow();
    let hidden = a.menu.items[1].clone();
    assert_eq!(hidden.app.as_ref(), Some(&promoted));
    a.entry_event(hidden, &Kind::Right);
    let action = a
        .menu
        .items
        .iter()
        .find(|e| matches!(e.action, Action::ShowInDock))
        .unwrap()
        .clone();
    expected.swap(MAX_VISIBLE - 2, MAX_VISIBLE);
    a.entry_event(action.clone(), &Kind::Click);
    assert_eq!(a.icon_ids(Lane::Dock), expected);
    // Stale command when the item is visible must not be interpreted as a pin.
    a.entry_event(action, &Kind::Click);
    assert_eq!(a.pins, before);
    assert!(!a.profile.exists());
    assert_eq!(a.icon_ids(Lane::Dock), expected);
    a.rebuild(false);
    assert_eq!(a.icon_ids(Lane::Dock), expected);
}

#[test]
fn slides_reverse_at_current_position_and_turn_off_immediately() {
    let start = Instant::now();
    let mut s = Slide::still(6, start);
    s.set(start, 3, true);
    let t = start + Duration::from_millis(32);
    let actual = s.at(t);
    assert!(actual > 3. && actual < 6.);
    s.set(t, 6, true);
    assert!((actual - s.at(t)).abs() <= 0.00001);
    assert_eq!(s.at(t + SNAP), 6.);
    s.set(t, 2, false);
    assert_eq!(s.at(t), 2.);
}
