use super::*;

fn item(n: i32) -> Window {
    Window {
        handle: n as isize,
        pid: n as u32 + 10,
        title: format!("Окно {n}"),
        exe: r"Q:\Synthetic\chrome.exe".into(),
        model: String::new(),
    }
}
fn menu_preview(n: i32) -> (Apps, App) {
    let a = App::executable(&item(1).exe);
    let mut apps = Apps::offline();
    apps.catalog = vec![a.clone()];
    apps.pins = vec![a.clone()];
    apps.windows = (1..=n).map(item).collect();
    apps.rebuild(true);
    (apps, a)
}

#[test]
fn docking_menu_keeps_close_and_pin_within_first_page_and_targets_current_group_only() {
    let (mut apps, app) = menu_preview(15);
    assert!(matches!(
        apps.menu_for(&app, false).as_slice(),
        [Cmd::Open("appmenu")]
    ));
    apps.open("appmenu");
    let first = apps
        .menu
        .items
        .iter()
        .take(apps.menu.capacity())
        .collect::<Vec<_>>();
    assert!(
        first
            .iter()
            .any(|e| matches!(e.action, Action::SetPin(false)))
    );
    assert!(
        first
            .iter()
            .any(|e| matches!(e.action, Action::Program(FileCommand::Private)))
    );
    assert!(
        first
            .iter()
            .any(|e| matches!(e.action, Action::Program(FileCommand::Properties)))
    );
    let close = first
        .iter()
        .find(|e| matches!(e.action, Action::Batch(_, PeekAction::Close)))
        .unwrap();
    let Action::Batch(windows, _) = &close.action else {
        unreachable!()
    };
    assert_eq!(windows, &apps.windows);
    let snapshots = windows.clone();
    let before = apps.windows.clone();
    assert!(
        apps.batch_command(snapshots.clone(), PeekAction::Close)
            .is_empty()
    );
    assert_eq!(apps.windows, before);
    apps.windows.push(item(16));
    apps.windows[0].pid += 100;
    apps.rebuild(false);
    assert!(!apps.has_window(&snapshots[0]));
    assert!(apps.has_window(&snapshots[1]));
    assert!(!snapshots.iter().any(|w| w.handle == 16));
}

#[test]
fn application_menu_shortens_labels_without_retargeting_commands() {
    let (mut apps, a) = menu_preview(3);
    apps.windows[0].title = a.name.clone();
    apps.windows[1].title = format!("Заметки — {}", a.name);
    apps.windows[2].title = "Заметки".into();
    apps.rebuild(false);
    for shift in [false, true] {
        apps.menu_for(&a, shift);
        let rows: Vec<_> = apps
            .menu
            .items
            .iter()
            .filter_map(|e| {
                let Action::Activate(w) = &e.action else {
                    return None;
                };
                Some((e.label.as_str(), w.handle, w.title.as_str()))
            })
            .collect();
        assert_eq!(rows.len(), 3);
        assert!(rows.contains(&("Окно 1", 1, a.name.as_str())));
        assert!(rows.contains(&("2 · Заметки", 2, apps.windows[1].title.as_str())));
        assert!(rows.contains(&("3 · Заметки", 3, "Заметки")));
    }
}

#[test]
fn shift_group_dispatches_distinct_tasks_and_never_acts_in_preview() {
    let (mut apps, a) = menu_preview(3);
    apps.menu_for(&a, true);
    assert_eq!(apps.menu.items.len(), 6);
    for (i, want) in [PeekAction::Restore, PeekAction::Minimize, PeekAction::Close]
        .into_iter()
        .enumerate()
    {
        let entry = apps.menu.items[i].clone();
        assert!(matches!(&entry.action, Action::Batch(v,t) if v.len()==3 && *t==want));
        assert!(apps.entry_event(entry, &Kind::Click).is_empty());
    }
    assert!(apps.window_menu(0, 0).is_empty());
    assert!(matches!(
        apps.window_menu(1, 99).as_slice(),
        [Cmd::Toast(_)]
    ));
}

#[test]
fn window_menu_respects_resizing_support_and_current_state() {
    let (_, a) = menu_preview(1);
    let w = item(1);
    let mut state = PeekWindow {
        handle: w.handle,
        pid: w.pid,
        title: w.title.clone(),
        minimized: false,
        maximized: false,
        active: true,
        can_minimize: true,
        can_maximize: true,
    };
    let eligible = WS_CAPTION.0 | WS_SYSMENU.0 | WS_THICKFRAME.0;
    let list = |info: &PeekWindow, style| {
        window_commands(&a, &w, info, style)
            .items
            .into_iter()
            .filter_map(|e| match e.action {
                Action::Window(window, action) => {
                    assert_eq!(window, w);
                    Some(action)
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let choices = list(&state, eligible);
    assert!(choices.contains(&WindowCommand::Move));
    assert!(choices.contains(&WindowCommand::Size));
    assert!(choices.contains(&WindowCommand::State(PeekAction::Minimize)));
    assert!(choices.contains(&WindowCommand::State(PeekAction::Maximize)));
    assert!(!choices.contains(&WindowCommand::State(PeekAction::Restore)));
    assert!(!list(&state, eligible & !WS_THICKFRAME.0).contains(&WindowCommand::Size));
    state.maximized = true;
    let choices = list(&state, eligible);
    assert!(!choices.contains(&WindowCommand::Move));
    assert!(!choices.contains(&WindowCommand::State(PeekAction::Maximize)));
    assert!(choices.contains(&WindowCommand::State(PeekAction::Restore)));
    state.minimized = true;
    state.maximized = false;
    state.can_maximize = false;
    assert_eq!(
        list(&state, eligible),
        vec![
            WindowCommand::State(PeekAction::Restore),
            WindowCommand::State(PeekAction::Close)
        ]
    );
}

#[test]
fn shell_only_accepts_typed_actions_for_local_files() {
    for target in [
        r"\\example\app.exe",
        r"E:\f\..\app.exe",
        r"E:\note.txt:tool.exe",
        r"E:\WindowsApps\x\app.exe",
        r"E:\Tools\a.exe -test",
        "ms-settings:display",
        "shell:AppsFolder\\X!App",
        "sample.exe",
    ] {
        let app = App::executable(target);
        let mut menu = Menu::default();
        files::file_items(&mut menu, &app);
        assert!(menu.items.is_empty(), "invalid command source {target}");
    }
    let mut apps = Apps::offline();
    let link = App::new(
        "Ярлык".into(),
        r"E:\Tools\app.lnk".into(),
        String::new(),
        String::new(),
    );
    let mut menu = Menu::default();
    files::file_items(&mut menu, &link);
    assert_eq!(menu.items.len(), 2);
    assert!(
        !menu
            .items
            .iter()
            .any(|e| matches!(e.action, Action::Program(FileCommand::AsAdmin)))
    );
    for cmd in [
        FileCommand::NewWindow,
        FileCommand::Private,
        FileCommand::AsAdmin,
        FileCommand::Properties,
        FileCommand::Reveal,
    ] {
        assert!(
            apps.program_command(&App::executable(&item(1).exe), cmd)
                .is_empty()
        );
    }
    assert!(apps.take_menu_error().is_none());
}

#[test]
fn browser_actions_return_only_fixed_arguments() {
    let mut apps = Apps::offline();
    apps.set_interactive(true);
    for (name, expected) in [
        ("chrome", "--incognito"),
        ("msedge", "--inprivate"),
        ("firefox", "-private-window"),
    ] {
        let file = format!(r"Q:\Synthetic\{name}.exe");
        let a = App::new(
            "ignored --argument".into(),
            file.clone(),
            file.clone(),
            "opaque-id".into(),
        );
        let actions = apps.program_command(&a, FileCommand::Private);
        assert!(
            matches!(actions.as_slice(),[Cmd::Close,Cmd::Launch(path,args)] if path==&file && args==expected)
        );
    }
}

#[test]
fn long_menu_supports_mouse_and_keyboard_without_leaving_visible_bounds() {
    let (mut apps, a) = menu_preview(22);
    apps.menu_for(&a, false);
    apps.open("appmenu");
    let (w, h) = apps.menu_size();
    let mut ui = Ui::new(w, h, WHITE);
    apps.draw(&mut ui, "appmenu");
    let rows = ui
        .hits
        .iter()
        .filter(|hit| hit.id.starts_with("a:m:"))
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), MENU_PAGE);
    assert!(rows.iter().all(|hit| hit.rect.y + hit.rect.h <= h));
    apps.key(0x23, false, false);
    assert_eq!(apps.menu.selected + 1, apps.menu.items.len());
    assert_eq!(apps.menu.offset + MENU_PAGE, apps.menu.items.len());
    apps.key(0x24, false, false);
    assert_eq!((apps.menu.offset, apps.menu.selected), (0, 0));
    apps.menu_scroll(100);
    assert_eq!(apps.menu.offset + MENU_PAGE, apps.menu.items.len());
    assert!(apps.menu.selected >= apps.menu.offset);
}
