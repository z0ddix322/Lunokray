use super::*;
use crate::{
    apps::{Action, Window},
    taskbar::Buttons,
    ui::{Draw, Rect},
};
use std::{fs, path::PathBuf};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "Lunokray-Folders-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn apps(&self) -> Apps {
        let mut a = demo();
        a.profile = self.0.join("app-pins.json");
        a.interactive = true;
        a.folders = Folders::load(&a.profile);
        a.rebuild(true);
        a
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        for name in ["app-pins.json", "app-groups.json"] {
            let _ = fs::remove_file(self.0.join(name));
        }
        let _ = fs::remove_dir(&self.0);
    }
}

fn demo() -> Apps {
    let mut a = Apps::offline();
    a.demo_catalogue();
    a
}
fn scene(a: &mut Apps) -> Ui {
    let mut ui = Ui::new(a.width(), 44., 0xffb397f9);
    a.strip(&mut ui, Some(Instant::now()));
    assert!(
        ui.hits
            .iter()
            .all(|h| h.rect.x >= 0. && h.rect.x + h.rect.w <= ui.width + 0.01)
    );
    assert_eq!(
        ui.hits.iter().map(|h| &h.id).collect::<HashSet<_>>().len(),
        ui.hits.len()
    );
    ui
}
fn ids(a: &mut Apps) -> Vec<String> {
    scene(a).hits.into_iter().map(|h| h.id).collect()
}
fn send(a: &mut Apps, id: &str, kind: Kind) -> Vec<Cmd> {
    a.event(&Event {
        id: id.into(),
        kind,
        x: 0.,
        y: 0.,
    })
}
fn menu(a: &mut Apps) -> Ui {
    a.open("appmenu");
    let (width, height) = a.menu_size();
    let mut ui = Ui::new(width, height, 0xffb397f9);
    a.draw(&mut ui, "appmenu");
    for hit in &ui.hits {
        let r = hit.rect;
        assert!(
            r.x >= 0. && r.y >= 0. && r.x + r.w <= width + 0.01 && r.y + r.h <= height + 0.01,
            "Out-of-bounds hit {} {:?} in {width} {height}",
            hit.id,
            r
        );
    }
    ui
}
fn drag(a: &mut Apps, from: usize, to: usize, scale: f32, exchange: bool) {
    let line = scene(a);
    let source = &line.hits[from];
    let hit = source.rect;
    let bounds = Rect::new(-522. + hit.x * scale, 94., hit.w * scale, 44. * scale);
    let start = (bounds.x + bounds.w * 0.5, 94. + bounds.h * 0.5);
    a.begin_icons(&source.id, bounds, start, true);
    assert!(a.drag_active());
    let target = line.hits[to].rect;
    a.follow_icons(
        -522. + (target.x + target.w * 0.5) * scale,
        start.1,
        exchange,
    );
}
fn held(a: &mut Apps) {
    let hover = a
        .folders
        .hover
        .as_mut()
        .expect("expected an eligible app pair");
    hover.start = Instant::now() - Duration::from_secs(1);
}

#[test]
fn dwell_uses_stationary_cells_and_keeps_regular_dock_and_launcher_orders() {
    for dpi in [0.65, 1., 1.25, 1.5, 3.] {
        let mut a = demo();
        let library = a.library.clone();
        let original = ids(&mut a);
        drag(&mut a, 1, 4, dpi, false);
        assert!(a.folder_drag_hint());
        held(&mut a);
        assert!(
            scene(&mut a)
                .ops
                .iter()
                .any(|op| matches!(op, Draw::Arc(..)))
        );
        let mut other = Ui::new(a.width(), 44., WHITE);
        a.strip(&mut other, None);
        assert!(!other.ops.iter().any(|op| matches!(op, Draw::Arc(..))));
        assert!(a.finish_icons(true));
        assert_eq!(a.folder_counts(), (1, 2, false));
        let grouped = ids(&mut a);
        assert_eq!(grouped.len(), 5);
        assert_eq!(grouped[3], "a:t:f1");
        assert_eq!(a.library, library);
        assert!(a.arrangement_is_empty());
        send(&mut a, "a:t:f1", Kind::Click);
        assert_eq!(a.folder_counts(), (1, 2, true));
        let expanded = ids(&mut a);
        assert_eq!(expanded.len(), 7);
        assert_eq!(expanded[4], original[4]);
        assert_eq!(expanded[5], original[1]);
        send(&mut a, "a:t:f1", Kind::Click);
        assert_eq!(ids(&mut a), grouped);
        drag(&mut a, 0, 3, dpi, false);
        held(&mut a);
        assert!(a.finish_icons(true));
        assert_eq!(a.folder_counts(), (1, 3, false));
        assert_eq!(ids(&mut a).len(), 4);
    }
}

#[test]
fn grouped_drag_moves_artwork_once_but_keeps_all_hit_boxes_fixed() {
    let mut a = demo();
    assert!(a.put_in_folder(&a.pins[3].clone(), &a.pins[2].clone()));
    let step = a.dock_size.step;
    let original = scene(&mut a);
    let overs = |a: &mut Apps| {
        let mut ui = Ui::new(a.width(), 44., WHITE);
        a.strip(&mut ui, Some(Instant::now() + Duration::from_secs(1)));
        ui
    };
    let cells = |ui: &Ui| {
        ui.ops
            .iter()
            .filter_map(|op| match op {
                Draw::Gradient(r, ..) if r.w > 18. => {
                    Some(((r.x + r.w * 0.5) / step).floor() as usize)
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(cells(&original), [0, 1, 2, 3, 4]);
    drag(&mut a, 0, 4, 1., true);
    let preview = overs(&mut a);
    assert_eq!(cells(&preview), [1, 2, 3, 0, 4]);
    assert!(
        preview
            .hits
            .iter()
            .map(|h| (&h.id, h.rect))
            .eq(original.hits.iter().map(|h| (&h.id, h.rect)))
    );
    assert!(a.finish_icons(true));
    let after = overs(&mut a);
    assert_eq!(cells(&after), [0, 1, 2, 3, 4]);
    assert_eq!(after.hits[4].id, original.hits[0].id);
    assert_eq!(after.hits[0].id, original.hits[4].id);
}

#[test]
fn short_move_exchange_exit_cancel_and_resize_are_not_grouping_gestures() {
    let mut a = demo();
    let before = ids(&mut a);
    drag(&mut a, 0, 3, 1., false);
    assert!(a.finish_icons(true));
    assert_eq!(ids(&mut a)[3], before[0]);
    drag(&mut a, 3, 0, 1., true);
    assert!(a.folders.hover.is_none());
    assert!(a.finish_icons(true));
    assert_eq!(ids(&mut a)[0], before[0]);
    let reordered = ids(&mut a);
    drag(&mut a, 0, 1, 1., false);
    held(&mut a);
    assert!(a.finish_icons(false));
    drag(&mut a, 1, 3, 1., false);
    held(&mut a);
    a.follow_icons(650., -500., false);
    assert!(a.finish_icons(true));
    drag(&mut a, 1, 3, 1., false);
    held(&mut a);
    assert!(a.exchange_icons(true));
    assert!(a.folders.hover.is_none());
    assert!(a.finish_icons(false));
    drag(&mut a, 2, 4, 1., false);
    held(&mut a);
    a.set_dock_sizes(18, 8);
    assert!(a.finish_icons(true));
    assert_eq!(a.folder_counts(), (0, 0, false));
    assert_eq!(ids(&mut a), reordered);
}

#[test]
fn app_context_creation_grid_and_confirmation_round_trip_without_changing_pins() {
    let mut a = demo();
    let initial = ids(&mut a);
    let pins = a.pins.clone();
    send(&mut a, &initial[0], Kind::Right);
    let entry = a
        .menu
        .items
        .iter()
        .find(|e| matches!(e.action, Action::DockFolder(Command::New)))
        .unwrap()
        .clone();
    a.entry_event(entry, &Kind::Click);
    let draft = menu(&mut a);
    assert!(draft.hits.iter().any(|h| h.id == "a:folder:name"));
    assert!(!draft.hits.iter().any(|h| h.id == "a:folder:save"));
    send(
        &mut a,
        "a:folder:name",
        Kind::Change("Работа ⟡ 工作".into()),
    );
    send(&mut a, "a:folder:check:1", Kind::Click);
    send(&mut a, "a:folder:popup", Kind::Click);
    assert!(menu(&mut a).hits.iter().any(|h| h.id == "a:folder:save"));
    send(&mut a, "a:folder:save", Kind::Click);
    assert_eq!(a.folders.title(1), "Работа ⟡ 工作");
    assert_eq!(a.pins, pins);
    assert!(matches!(
        send(&mut a, "a:t:f1", Kind::Click).as_slice(),
        [Cmd::Open("appmenu")]
    ));
    let grid = menu(&mut a);
    assert_eq!(
        grid.hits
            .iter()
            .filter(|h| h.id.starts_with("a:folder:open:"))
            .count(),
        2
    );
    send(&mut a, "a:folder:edit", Kind::Click);
    menu(&mut a);
    send(&mut a, "a:folder:name", Kind::Change("Discard".into()));
    send(&mut a, "a:folder:dissolve", Kind::Click);
    send(&mut a, "a:folder:cancel", Kind::Click);
    assert_eq!(a.folders.title(1), "Работа ⟡ 工作");
    send(&mut a, "a:folder:dissolve", Kind::Click);
    assert!(menu(&mut a).hits.iter().any(|h| h.id == "a:folder:confirm"));
    send(&mut a, "a:folder:confirm", Kind::Click);
    assert_eq!(ids(&mut a), initial);
    assert_eq!(a.pins, pins);
    assert_eq!(a.folder_counts(), (0, 0, false));
    assert!(send(&mut a, "a:t:f1", Kind::Click).is_empty());
}

#[test]
fn paged_grid_keeps_all_members_available_and_retains_filtered_selections() {
    let mut a = demo();
    a.edit_folder(None, Some(a.pins[0].clone()));
    menu(&mut a);
    for i in 1..16 {
        if i % 6 == 0 {
            send(&mut a, "a:", Kind::Wheel(-1));
        }
        send(&mut a, &format!("a:folder:check:{i}"), Kind::Click);
    }
    let query = a.library.last().unwrap().name.clone();
    send(&mut a, "a:folder:find", Kind::Change(query));
    let search = menu(&mut a);
    let result = search
        .hits
        .iter()
        .find(|h| h.id.starts_with("a:folder:check:"))
        .unwrap();
    send(&mut a, &result.id, Kind::Click);
    send(&mut a, "a:folder:save", Kind::Click);
    assert_eq!(a.folder_counts(), (1, 17, false));
    assert_eq!(ids(&mut a), ["a:t:f1"]);
    assert!(matches!(
        send(&mut a, "a:t:f1", Kind::Click).as_slice(),
        [Cmd::Open("appmenu")]
    ));
    assert_eq!(a.folder_counts(), (1, 17, false));
    let first = menu(&mut a);
    let filter = |scene: &Ui| {
        scene
            .hits
            .iter()
            .filter(|h| h.id.starts_with("a:folder:open:"))
            .map(|h| h.id.clone())
            .collect::<HashSet<_>>()
    };
    let first = filter(&first);
    assert_eq!(first.len(), 12);
    send(&mut a, "a:folder:next", Kind::Click);
    let last = filter(&menu(&mut a));
    assert_eq!(last.len(), 5);
    assert!(first.is_disjoint(&last));
    send(&mut a, "a:", Kind::Key(36, false, false));
    assert_eq!(filter(&menu(&mut a)), first);
}

#[test]
fn launcher_pin_row_matches_a_folder_and_moves_it_as_one_tile() {
    use crate::apps::STEP;
    for buttons in [Buttons::Grouped, Buttons::Adaptive, Buttons::Separate] {
        let mut a = demo();
        a.buttons = buttons;
        let member = a.pins[4].clone();
        let host = a.pins[1].clone();
        assert!(a.put_in_folder(&member, &host));
        let before = ids(&mut a);
        assert_eq!(before[1], "a:t:f1");
        assert_eq!(a.row_slot(2. * STEP), 3);
        a.open("launcher");
        let mut launcher = Ui::new(692., 460., WHITE);
        a.draw(&mut launcher, "launcher");
        let source = format!("a:g:{}", app_token(&member));
        let hit = launcher.hits.iter().find(|h| h.id == source).unwrap();
        let start = (hit.rect.x + hit.rect.w * 0.5, hit.rect.y + 24.);
        a.begin_icons(&source, hit.rect, start, true);
        assert!(a.pin_dragging());
        let target = a.row_slot(5. * STEP);
        assert_eq!(target, 6);
        a.follow_icons(400., 440., false);
        a.pin_cursor = Some(target);
        let mut row = Ui::new(692., 460., WHITE);
        a.draw(&mut row, "launcher");
        assert!(a.pin_drop(target).is_some());
        assert!(!a.drag_active());
        let moved = ids(&mut a);
        assert_eq!(moved.last().unwrap(), "a:t:f1");
        assert_eq!(moved.len(), before.len());
        assert_eq!(a.folder_counts(), (1, 2, false));
        assert_eq!(a.pins.len(), 6);
        assert_eq!(a.groups[4].app, host);
        assert_eq!(a.groups[5].app, member);
        a.rebuild(true);
        assert_eq!(ids(&mut a), moved);
    }
}

#[test]
fn folder_reorder_survives_member_reorder_and_ctrl_over_another_folder() {
    let mut a = demo();
    let original = ids(&mut a);
    drag(&mut a, 4, 1, 1., false);
    held(&mut a);
    a.finish_icons(true);
    let order = ids(&mut a);
    assert_eq!(order[1], "a:t:f1");
    assert!(a.nudge_folder(1, 1));
    assert_eq!(ids(&mut a)[2], "a:t:f1");
    send(&mut a, "a:t:f1", Kind::Click);
    let line = ids(&mut a);
    assert_eq!(&line[3..5], &[original[1].clone(), original[4].clone()]);
    drag(&mut a, 3, 4, 1., false);
    assert!(a.folders.hover.is_none());
    a.finish_icons(true);
    let changed = ids(&mut a);
    assert_eq!(changed[2], "a:t:f1");
    assert_eq!(changed[3], original[4]);
    send(&mut a, "a:t:f1", Kind::Click);
    drag(&mut a, 3, 4, 1., false);
    held(&mut a);
    a.finish_icons(true);
    let before = ids(&mut a);
    assert_eq!(a.folder_counts(), (2, 4, false));
    let src = before.iter().position(|v| v == "a:t:f1").unwrap();
    let dst = before.iter().position(|v| v == "a:t:f2").unwrap();
    drag(&mut a, src, dst, 1., true);
    a.finish_icons(true);
    let after = ids(&mut a);
    assert_eq!(after[src], "a:t:f2");
    assert_eq!(after[dst], "a:t:f1");
}

#[test]
fn labelled_window_buttons_keep_exact_targets_and_unpinned_closed_members_reopen() {
    for buttons in [Buttons::Grouped, Buttons::Adaptive, Buttons::Separate] {
        let mut a = demo();
        a.buttons = buttons;
        let item = a.catalog[10].clone();
        for handle in [3, 4] {
            a.windows.push(Window {
                handle,
                pid: 7,
                title: format!("Window {handle}"),
                exe: String::new(),
                model: item.model.clone(),
            });
        }
        a.rebuild(true);
        let target = a.pins[1].clone();
        assert!(a.put_in_folder(&item, &target));
        assert!(!a.pinned(&item));
        assert_eq!(a.group(&item).unwrap().windows.len(), 2);
        send(&mut a, "a:t:f1", Kind::Click);
        let hits = ids(&mut a);
        if buttons == Buttons::Grouped {
            assert!(hits.contains(&format!("a:t:{}", app_token(&item))));
        } else {
            for handle in [3, 4] {
                let id = format!("a:t:{}:{handle}:7", app_token(&item));
                assert!(hits.contains(&id));
                assert_eq!(a.one_window(&id).unwrap().handle, handle);
            }
        }
        a.windows.clear();
        a.rebuild(false);
        assert!(a.group(&item).is_some_and(|g| g.windows.is_empty()));
        assert!(ids(&mut a).contains(&format!("a:t:{}", app_token(&item))));
        a.folder_command(Command::Detach(1), Some(item.clone()));
        assert!(a.group(&item).is_none());
        assert_eq!(a.pins.len(), 6);
    }
}

#[test]
fn hidden_folder_can_be_opened_and_edited_from_overflow_without_losing_other_apps() {
    let mut a = demo();
    a.preview_pins(13);
    let source = a.catalog[15].clone();
    let target = a.catalog[17].clone();
    assert!(a.put_in_folder(&source, &target));
    assert_eq!(ids(&mut a).last().unwrap(), "a:more");
    a.overflow();
    let folder = a
        .menu
        .items
        .iter()
        .find(|e| matches!(e.action, Action::DockFolder(Command::Show(1))))
        .unwrap()
        .clone();
    assert!(matches!(
        a.entry_event(folder.clone(), &Kind::Click).as_slice(),
        [Cmd::Open("appmenu")]
    ));
    assert!(menu(&mut a).hits.iter().any(|h| h.id == "a:folder:edit"));
    a.entry_event(folder, &Kind::Right);
    assert!(menu(&mut a).hits.iter().any(|h| h.id == "a:folder:find"));
}

#[test]
fn persisted_folder_excludes_titles_and_recovers_independently_of_pin_and_order_files() {
    let disk = Fixture::new();
    let sentinel = disk.0.join("app-pins.json");
    fs::write(&sentinel, b"[]").unwrap();
    let mut a = disk.apps();
    let source = a.pins[1].clone();
    let target = a.pins[4].clone();
    a.windows.push(Window {
        handle: 56789,
        pid: 87654,
        title: "Not a shortcut title".into(),
        exe: String::new(),
        model: source.model.clone(),
    });
    a.rebuild(true);
    assert!(a.put_in_folder(&source, &target));
    let path = disk.0.join("app-groups.json");
    let text = fs::read_to_string(&path).unwrap();
    assert!(
        !text.contains("Not a shortcut title")
            && !text.contains("56789")
            && !text.contains("87654")
    );
    let mut reopened = disk.apps();
    assert_eq!(ids(&mut reopened), ids(&mut a));
    assert_eq!(reopened.folder_counts(), (1, 2, false));
    assert_eq!(fs::read(&sentinel).unwrap(), b"[]");
    assert!(!disk.0.join("icon-order.json").exists());
    fs::write(&path, b"{").unwrap();
    assert!(!reopened.put_in_folder(&reopened.pins[3].clone(), &target));
    assert_eq!(reopened.folder_counts(), (1, 2, false));
    let mut failed = disk.apps();
    assert_eq!(failed.folder_counts(), (0, 0, false));
    assert!(!failed.put_in_folder(&source, &target));
    assert_eq!(fs::read(path).unwrap(), b"{");
}

#[test]
fn duplicate_members_broken_anchors_and_unlaunchable_windows_never_become_shortcuts() {
    let mut a = demo();
    let item = a.pins[0].clone();
    let mut unlaunchable = a.pins[1].clone();
    unlaunchable.launch.clear();
    assert!(!a.put_in_folder(&unlaunchable, &item));
    assert!(!a.put_in_folder(&item, &item));
    let mut book = Book::default();
    let duplicate = Pin::from_app(&item);
    assert!(book.create("First".into(), false, vec![duplicate.clone(), duplicate]));
    assert!(!book.valid());
    assert!(!a.store_folders(book));
    assert!(a.put_in_folder(&a.pins[2].clone(), &item));
    let mut invalid = a.folders.book.clone();
    invalid.groups[0].anchor = 99;
    assert!(!a.store_folders(invalid));
    assert_eq!(a.folder_counts(), (1, 2, false));
}
