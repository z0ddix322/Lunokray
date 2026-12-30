use super::*;

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "Lunokray-test-pins-{}-{}-{id}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn profile(&self) -> PathBuf {
        self.0.join("app-pins.json")
    }
    fn open(&self) -> Apps {
        let mut a = Apps::offline();
        a.profile = self.profile();
        a.interactive = true;
        a.arrangement = reorder::Arrangement::load(&a.profile);
        a.book = Book::read(&a.profile);
        a.catalog = ('A'..='Z').map(sample).collect();
        a
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        for name in ["app-pins.json", "icon-order.json"] {
            let _ = fs::remove_file(self.0.join(name));
        }
        let _ = fs::remove_dir(&self.0);
    }
}
fn sample(c: char) -> App {
    App::executable(&format!(r"Q:\Samples\{c}.exe"))
}
fn update(a: &mut Apps, list: &str, complete: bool) {
    a.imported = list.chars().map(sample).collect();
    a.native_complete = complete;
    a.sync_pins();
    a.rebuild(true);
}
fn order(a: &Apps) -> String {
    a.groups.iter().map(|g| g.app.name.as_str()).collect()
}
#[test]
fn legacy_profile_imports_new_windows_pins_and_preserves_a_manual_unpin() {
    let dir = Temp::new();
    fs::write(
        dir.profile(),
        br#"[{"Id":"Q:\\Samples\\A.exe","Exe":null},{"id":"Q:\\Samples\\C.exe"}]"#,
    )
    .unwrap();
    let mut a = dir.open();
    update(&mut a, "AB", true);
    assert_eq!(order(&a), "ACB");
    assert!(a.unpin(&sample('B')));
    update(&mut a, "AB", true);
    assert_eq!(order(&a), "AC");
    drop(a);
    let mut a = dir.open();
    update(&mut a, "ABD", true);
    assert_eq!(order(&a), "ACD");
    update(&mut a, "AD", true);
    update(&mut a, "ADB", true);
    assert_eq!(order(&a), "ACDB");
    update(&mut a, "DB", true);
    assert_eq!(order(&a), "CDB");
    let mut a = dir.open();
    update(&mut a, "DBE", true);
    assert_eq!(order(&a), "CDBE");
}

#[test]
fn transient_or_unknown_taskband_does_not_evict_pins() {
    let dir = Temp::new();
    let mut a = dir.open();
    update(&mut a, "ABC", true);
    update(&mut a, "", false);
    assert_eq!(order(&a), "ABC");
    update(&mut a, "CDE", false);
    assert_eq!(order(&a), "ABCDE");
    let mut b = dir.open();
    update(&mut b, "ACDE", true);
    assert_eq!(order(&b), "ACDE");
}

#[test]
fn drag_moves_existing_apps_inserts_many_and_survives_restart() {
    let dir = Temp::new();
    let mut a = dir.open();
    update(&mut a, "AC", true);
    let place = a.place(1);
    a.insert_pins(place, vec![sample('B'), sample('D'), sample('B')], 3);
    assert_eq!(order(&a), "ABDC");
    let place = a.place(1);
    a.insert_pins(place, vec![sample('C')], 1);
    assert_eq!(order(&a), "ACBD");
    assert_eq!(a.pins.len(), 4);
    let mut again = dir.open();
    update(&mut again, "AC", true);
    assert_eq!(order(&again), "ACBD");
    let place = again.place(4);
    again.insert_pins(place, vec![sample('A')], 1);
    assert_eq!(order(&again), "CBDA");
    let mut again = dir.open();
    update(&mut again, "ACE", true);
    assert_eq!(order(&again), "CBDAE");
    assert!(again.unpin(&sample('B')));
    assert_eq!(order(&again), "CDAE");
}

#[test]
fn damaged_profile_is_not_overwritten() {
    let dir = Temp::new();
    fs::write(dir.profile(), b"malformed").unwrap();
    let mut a = dir.open();
    update(&mut a, "AB", true);
    assert!(a.pin_here(sample('D')).contains("Не удалось"));
    assert_eq!(fs::read(dir.profile()).unwrap(), b"malformed");
    assert!(!a.unpin(&sample('A')));
}

#[test]
fn added_pin_stays_visible_when_dock_is_full() {
    let dir = Temp::new();
    let mut a = dir.open();
    update(&mut a, "ABCDEFGHIJKLM", true);
    assert!(a.pin_here(sample('Z')).contains("Закреплено"));
    assert!(a.on_strip(&sample('Z').key));
    update(&mut a, "ABCDEFGHIJKLMX", true);
    assert!(a.on_strip(&sample('X').key));
    let mut again = dir.open();
    update(&mut again, "ABCDEFGHIJKLMX", true);
    assert_eq!(order(&a), order(&again));
    assert!(again.on_strip(&sample('X').key));
    assert_eq!(again.groups.len(), 15);
}

#[test]
fn legacy_exe_and_native_model_use_the_original_position_only_once() {
    let dir = Temp::new();
    fs::write(
        dir.profile(),
        br#"[{"Id":"Q:\\Samples\\G.exe","Exe":null},{"Id":"Q:\\Samples\\B.exe"}]"#,
    )
    .unwrap();
    let mut a = dir.open();
    let app = App::new(
        "G".into(),
        format!("{SHELL}Example.G"),
        sample('G').exe,
        "Example.G".into(),
    );
    a.catalog[6] = app.clone();
    a.imported = vec![app.clone()];
    a.native_complete = true;
    a.sync_pins();
    a.rebuild(true);
    assert_eq!(a.pins[0], app);
    assert_eq!(order(&a), "GB");
    assert_eq!(Book::read(&dir.profile()).items.len(), 2);
    update(&mut a, "", true);
    assert_eq!(order(&a), "B");
}

#[test]
fn legacy_path_and_matching_exe_do_not_double_a_new_native_model() {
    let dir = Temp::new();
    fs::write(
        dir.profile(),
        br#"[{"Id":"Q:\\Samples\\G.exe","Exe":"q:\\samples\\g.exe"},{"Id":"Q:\\Samples\\B.exe"}]"#,
    )
    .unwrap();
    let model = App::new(
        "G".into(),
        format!("{SHELL}Example.G"),
        sample('G').exe,
        "Example.G".into(),
    );
    for _ in 0..2 {
        let mut a = dir.open();
        a.catalog[6] = model.clone();
        a.imported = vec![model.clone(), sample('C')];
        a.native_complete = true;
        a.sync_pins();
        a.rebuild(true);
        assert_eq!(a.pins[0], model);
        assert_eq!(order(&a), "GBC");
        assert_eq!(Book::read(&dir.profile()).items.len(), 3);
    }
}

#[test]
fn duplicate_models_and_ambiguous_aliases_do_not_merge_unrelated_profiles() {
    let plain = sample('G');
    let app = |id: &str| {
        App::new(
            "App".into(),
            format!("{SHELL}{id}"),
            plain.exe.clone(),
            id.into(),
        )
    };
    let a = app("App.1");
    let b = app("App.2");
    assert!(unambiguous(&[a.clone(), b.clone()], &plain.exe).is_none());
    assert_eq!(unambiguous(std::slice::from_ref(&a), &plain.exe), Some(&a));
    let mut book = Book::default();
    book.reconcile(&[a.clone(), a, b], true);
    assert_eq!(book.items.len(), 2);
}

#[test]
fn drops_from_launcher_keep_shortcuts_and_never_execute() {
    let dir = Temp::new();
    let mut a = dir.open();
    update(&mut a, "AC", true);
    a.open("launcher");
    let id = format!("a:g:{}", app_token(&sample('B')));
    a.begin_icons(
        &id,
        crate::ui::Rect::new(200., 120., 93., 78.),
        (235., 147.),
        true,
    );
    assert!(a.pin_dragging());
    assert!(a.pin_drop(1).unwrap().contains("Закреплено"));
    assert_eq!(order(&a), "ABC");
    a.open("search");
    a.change("D");
    let token = a
        .results
        .iter()
        .find(|r| r.app.as_ref().is_some_and(|app| app.key == sample('D').key))
        .unwrap()
        .result_token();
    a.begin_icons(
        &format!("a:r:{token}"),
        crate::ui::Rect::default(),
        (1., 1.),
        true,
    );
    assert!(a.pin_dragging());
    a.finish_icons(false);
    assert!(!a.pin_dragging());
    assert_eq!(order(&a), "ABC");
    a.begin_icons(
        &format!("a:r:{token}"),
        crate::ui::Rect::default(),
        (1., 1.),
        true,
    );
    a.pin_drop(2).unwrap();
    assert_eq!(order(&a), "ABDC");
    let mut a = dir.open();
    update(&mut a, "AC", true);
    assert_eq!(order(&a), "ABDC");
}
