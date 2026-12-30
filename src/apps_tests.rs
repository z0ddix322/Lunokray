//! Synthetic list and command tests. No shell scans, launches or live windows.
use super::*;

fn isolated() -> Apps {
    let workers = Workers {
        rx: mpsc::channel().1,
        scan: mpsc::channel().0,
        refresh: mpsc::channel().0,
        icons: mpsc::channel().0,
    };
    let mut apps = Apps::with_workers(PathBuf::new(), None, workers);
    apps.catalog = ["A", "B", "C"]
        .map(|name| {
            let exe = format!(r"Q:\Synthetic\{name}.exe");
            App::new(format!("Demo {name}"), exe.clone(), exe, String::new())
        })
        .to_vec();
    apps.rebuild(true);
    apps
}

fn window(handle: isize) -> Window {
    Window {
        handle,
        pid: handle as u32,
        title: format!("Письмо {handle}"),
        exe: r"Q:\Synthetic\mail.exe".into(),
        model: String::new(),
    }
}

fn expect_launch_b(commands: Vec<Cmd>) {
    assert!(matches!(
        commands.as_slice(),
        [Cmd::Close, Cmd::Launch(path, _)] if path == r"Q:\Synthetic\B.exe"
    ));
}

#[test]
fn pin_rerank_preserves_enter_and_pending_click() {
    let mut apps = isolated();
    apps.open("search");
    apps.change("demo");
    apps.key(40, false, false);
    assert_eq!(apps.results[apps.selected].label, "Demo B");
    let press = format!("a:r:{}", apps.results[apps.selected].result_token());
    // Simulate save_pins' list rebuild without writing a profile.
    apps.pins.push(apps.catalog[1].clone());
    apps.rebuild(true);
    assert_eq!(apps.selected, 0);
    expect_launch_b(apps.key(13, false, false));
    // The pending press still points at B, so the launch guard must absorb it.
    assert!(matches!(
        apps.event(&Event {
            id: press.clone(),
            x: 0.,
            y: 0.,
            kind: Kind::Click
        })
        .as_slice(),
        [Cmd::Close]
    ));
    // An OS failure clears the guard, and the same stable result retries B.
    apps.launch_failed(r"Q:\Synthetic\B.exe");
    expect_launch_b(apps.event(&Event {
        id: press,
        x: 0.,
        y: 0.,
        kind: Kind::Click,
    }));
    apps.change("demo a");
    assert_eq!(apps.results[apps.selected].label, "Demo A");
}

#[test]
fn new_window_keeps_search_and_launcher_selection() {
    for page in ["search", "launcher"] {
        let mut apps = isolated();
        apps.open(page);
        if page == "search" {
            apps.change("demo");
            apps.key(40, false, false);
        } else {
            apps.key(39, false, false);
        }
        let mut new = window(25);
        new.exe = apps.catalog[2].exe.clone();
        new.title = "Demo".into();
        apps.windows.push(new);
        apps.rebuild(false);
        if page == "search" {
            assert!(matches!(apps.results[apps.selected].action, Action::Launch));
        }
        expect_launch_b(apps.key(13, false, false));
    }
}

#[test]
fn windows_filter_reaches_middle_column_and_preserves_window_identity() {
    let mut apps = isolated();
    apps.set_interactive(false);
    apps.windows = (1..=4).map(window).collect();
    apps.rebuild(false);
    apps.open("windows");
    apps.key(40, false, false);
    assert_eq!(apps.selected, 3);
    apps.change("письмо");
    apps.key(40, false, false);
    assert_eq!(apps.tasks[apps.selected].handle, 2);
    apps.windows.reverse();
    apps.rebuild(false);
    assert_eq!(apps.tasks[apps.selected].handle, 2);
    apps.key(38, false, false);
    assert_eq!(apps.tasks[apps.selected].handle, 3);
}

#[test]
fn executable_paths_and_known_shell_aliases_are_distinct() {
    let mut apps = isolated();
    let mut w = window(10);
    w.exe = r"Q:\Synthetic\Portable\tool.exe".into();
    apps.pins
        .push(App::executable(r"Q:\Synthetic\Installed\tool.exe"));
    apps.windows.push(w.clone());
    apps.rebuild(true);
    assert_eq!(apps.groups.len(), 2);
    assert_eq!(apps.groups[1].app.launch, w.exe);

    let steam = App::executable(r"Q:\Synthetic\Steam\steam.exe");
    apps.pins.push(steam.clone());
    w.exe = r"Q:\Synthetic\Steam\bin\steamwebhelper.exe".into();
    assert_eq!(apps.identify(&w), steam);
    w.model = "Orbita.Video".into();
    assert_eq!(apps.identify(&w).name, "Видео · Лунокрай");
    assert!(!apps.identify(&w).can_launch());
    w.model = "Shell.Custom".into();
    let packaged = App::new(
        "Почта".into(),
        "shell:custom".into(),
        String::new(),
        w.model.clone(),
    );
    apps.catalog.push(packaged.clone());
    assert_eq!(apps.identify(&w), packaged);
    assert!(executable_alias(
        &format!(r"{}\System32\notepad.exe", win_dir()),
        &format!(r"{}\SysWOW64\NOTEPAD.exe", win_dir()),
    ));
}
