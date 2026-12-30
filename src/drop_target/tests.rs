use super::*;
use std::path::{Path, PathBuf};
use windows::{
    Win32::{
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateGuid, CoCreateInstance,
                CoInitializeEx, CoUninitialize, IPersistFile,
            },
            Ole::DROPEFFECT_MOVE,
        },
        UI::{
            Shell::{BHID_DataObject, IShellLinkW, SHCreateItemFromParsingName, ShellLink},
            WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, IsWindowVisible, WS_EX_NOACTIVATE,
                WS_EX_TOOLWINDOW, WS_POPUP,
            },
        },
    },
    core::{HSTRING, Interface, w},
};

const ZONE: RECT = RECT {
    left: -460,
    top: -25,
    right: -80,
    bottom: 20,
};
const HERE: POINT = POINT { x: -135, y: 8 };
const SHELF: RECT = RECT {
    left: HERE.x - 18,
    top: ZONE.top,
    right: HERE.x + 18,
    bottom: ZONE.bottom,
};
const BOTH: DROPEFFECT = DROPEFFECT(DROPEFFECT_COPY.0 | DROPEFFECT_LINK.0);

fn shortcuts() -> Offer {
    Offer::Apps(vec![
        r"C:\Папка\Ярлык.lnk".into(),
        r"D:\Tools\Portable.exe".into(),
    ])
}

fn active() -> State {
    State {
        area: Some(ZONE),
        offer: Some(shortcuts()),
        ..Default::default()
    }
}

#[test]
fn accepts_shortcuts_and_virtual_catalog_keys_but_no_commands_or_nonlocal_paths() {
    for name in [
        r"C:\Users\Public\Рабочий стол\Ярлык.LNK",
        r"D:\игры\Space (1).URL",
        r"E:\Редактор.exe",
    ] {
        assert!(local_app(name), "{name}");
    }
    for name in [
        "",
        "а",
        ".lnk",
        "C:foo.exe",
        r"\\server\share\a.lnk",
        r"\\?\C:\a.lnk",
        r"C:\a.txt",
        r"C:\a.lnk:stream.exe",
        r"C:\..\test.exe",
        r"C:\a.exe -x",
        r"C:\a.exe.bat",
        r"C:\dir.\foo.lnk",
        r"C:\a?.exe",
        "C:\\a\0.lnk",
        "https://example.test/a.exe",
    ] {
        assert!(!local_app(name), "{name}");
    }
    for folder in [
        "shell:AppsFolder",
        "::{4234D49B-0245-4DF3-B780-3893943456E1}",
        "::{1e87508d-89c2-42f0-8a7e-645a0f50ca58}",
    ] {
        assert_eq!(
            virtual_app(folder, "Example_App!Main").as_deref(),
            Some(r"shell:AppsFolder\Example_App!Main")
        );
    }
    assert!(virtual_app("shell:AppsFolder", "").is_none());
    assert!(virtual_app("shell:AppsFolder", r"..\Hidden").is_none());
    assert!(virtual_app("shell:Desktop", "Example_App!Main").is_none());
    assert!(virtual_app("shell:AppsFolder", "ms-settings:display").is_none());
}

#[test]
fn launcher_and_dock_are_independent_drop_areas() {
    let mut s = active();
    let popup = RECT {
        top: -400,
        bottom: -348,
        ..ZONE
    };
    let grid = POINT { x: HERE.x, y: -376 };
    s.set_launcher_area(Some(popup));
    assert_eq!(s.motion(grid, BOTH), DROPEFFECT_LINK);
    s.set_launcher_area(None);
    assert_eq!(s.events.last(), Some(&Event::Leave));
    assert_eq!(s.motion(grid, BOTH), DROPEFFECT_NONE);
    s.set_launcher_area(Some(popup));
    assert_eq!(s.motion(POINT { y: -200, ..grid }, BOTH), DROPEFFECT_NONE);
    assert_eq!(s.motion(HERE, BOTH), DROPEFFECT_LINK);
    assert_eq!(s.motion(grid, BOTH), DROPEFFECT_LINK);
    assert_eq!(s.commit(grid, BOTH, Some(shortcuts())), DROPEFFECT_LINK);
    assert!(matches!(s.events.last(),Some(Event::Drop(p,names)) if *p==grid && names.len()==2));
}

#[test]
fn physical_boundaries_visibility_and_cancellation_stop_hover() {
    let mut s = active();
    assert_eq!(
        s.motion(
            POINT {
                x: ZONE.right,
                ..HERE
            },
            BOTH
        ),
        DROPEFFECT_NONE
    );
    assert_eq!(
        s.motion(
            POINT {
                y: ZONE.bottom,
                ..HERE
            },
            BOTH
        ),
        DROPEFFECT_NONE
    );
    assert!(s.events.is_empty());
    assert_eq!(
        s.motion(
            POINT {
                x: ZONE.left,
                y: ZONE.top
            },
            BOTH
        ),
        DROPEFFECT_LINK
    );
    s.set_area(None);
    assert_eq!(s.events, [Event::Leave]);
    assert_eq!(s.motion(HERE, BOTH), DROPEFFECT_NONE);
    s.set_area(Some(ZONE));
    assert_eq!(s.motion(HERE, DROPEFFECT_COPY), DROPEFFECT_COPY);
    assert_eq!(s.events, [Event::Leave, Event::Hover(HERE)]);
    s.leave();
    assert_eq!(s.commit(HERE, BOTH, Some(shortcuts())), DROPEFFECT_NONE);
    assert_eq!(s.events, [Event::Leave]);
}

#[test]
fn document_reveals_window_without_consuming_the_file() {
    let mut s = active();
    s.offer = Some(Offer::Other);
    assert_eq!(s.motion(HERE, BOTH), DROPEFFECT_NONE);
    assert_eq!(s.events, [Event::FileHover(HERE)]);
    assert_eq!(s.commit(HERE, BOTH, Some(Offer::Other)), DROPEFFECT_NONE);
    assert_eq!(s.events, [Event::Leave]);
}

#[test]
fn thumbnail_row_only_previews_documents_and_never_accepts_pins() {
    let mut s = active();
    let row = RECT {
        top: -160,
        bottom: ZONE.top,
        ..ZONE
    };
    let card = POINT { y: -105, ..HERE };
    s.set_file_area(Some(row));
    assert_eq!(s.motion(card, BOTH), DROPEFFECT_NONE);
    assert!(s.events.is_empty());
    assert_eq!(s.motion(HERE, BOTH), DROPEFFECT_LINK);
    assert_eq!(s.motion(card, BOTH), DROPEFFECT_NONE);
    assert_eq!(s.commit(card, BOTH, Some(shortcuts())), DROPEFFECT_NONE);
    assert_eq!(s.events, [Event::Leave]);
    s.events.clear();
    s.offer = Some(Offer::Other);
    s.motion(HERE, BOTH);
    assert_eq!(s.motion(card, BOTH), DROPEFFECT_NONE);
    s.set_area(Some(ZONE));
    s.set_file_area(Some(row));
    assert_eq!(s.events, [Event::FileHover(card)]);
    s.set_file_area(None);
    assert_eq!(s.events, [Event::Leave]);
    s.set_file_area(Some(row));
    assert_eq!(s.motion(card, BOTH), DROPEFFECT_NONE);
    assert_eq!(s.commit(card, BOTH, Some(Offer::Other)), DROPEFFECT_NONE);
    assert_eq!(s.events, [Event::Leave]);
}

#[test]
fn rejects_move_only_expired_replaced_and_off_target_drops() {
    let mut s = active();
    assert_eq!(s.motion(HERE, DROPEFFECT_MOVE), DROPEFFECT_NONE);
    assert_eq!(
        s.commit(HERE, DROPEFFECT_MOVE, Some(shortcuts())),
        DROPEFFECT_NONE
    );
    for incoming in [
        None,
        Some(Offer::Other),
        Some(Offer::Apps(vec![r"C:\Different.exe".into()])),
    ] {
        s.offer = Some(shortcuts());
        s.motion(HERE, BOTH);
        assert_eq!(s.commit(HERE, BOTH, incoming), DROPEFFECT_NONE);
    }
    s.offer = Some(shortcuts());
    s.motion(HERE, BOTH);
    assert_eq!(
        s.commit(POINT::default(), BOTH, Some(shortcuts())),
        DROPEFFECT_NONE
    );
    assert_eq!(s.events, [Event::Leave]);
}

#[test]
fn motion_is_coalesced_and_backpressure_never_discards_an_accepted_drop() {
    let mut s = active();
    for _ in 0..1024 {
        s.motion(HERE, BOTH);
    }
    assert_eq!(s.events, [Event::Hover(HERE)]);
    for i in 0..MAX_EVENTS {
        s.offer = Some(shortcuts());
        let pt = POINT {
            x: HERE.x + i as i32,
            ..HERE
        };
        assert_eq!(s.motion(pt, BOTH | DROPEFFECT_MOVE), DROPEFFECT_LINK);
        assert_eq!(
            s.commit(pt, BOTH | DROPEFFECT_MOVE, Some(shortcuts())),
            DROPEFFECT_LINK
        );
    }
    s.offer = Some(shortcuts());
    assert_eq!(s.motion(HERE, BOTH), DROPEFFECT_NONE);
    assert_eq!(s.commit(HERE, BOTH, Some(shortcuts())), DROPEFFECT_NONE);
    assert_eq!(s.events.len(), MAX_EVENTS);
    for (i, event) in s.events.iter().enumerate() {
        let Event::Drop(pt, names) = event else {
            panic!("missing drop")
        };
        assert_eq!(pt.x, HERE.x + i as i32);
        assert_eq!(names.len(), 2);
    }
}

struct Fixture(HWND);
impl Fixture {
    fn new() -> Self {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                None,
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            assert!(!IsWindowVisible(hwnd).as_bool());
            Self(hwnd)
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
            CoUninitialize();
        }
    }
}

struct Shortcut(PathBuf);
impl Shortcut {
    fn new() -> Self {
        let key = unsafe { CoCreateGuid() }.unwrap();
        let dir = std::env::temp_dir().join(format!("Orbita-{key:?}"));
        std::fs::create_dir(&dir).unwrap();
        let path = Self(dir.join("Ярлык программы.lnk"));
        let exe = std::env::current_exe().unwrap();
        unsafe {
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            link.SetPath(&HSTRING::from(exe.as_os_str())).unwrap();
            let file: IPersistFile = link.cast().unwrap();
            file.Save(&HSTRING::from(path.0.as_os_str()), true).unwrap();
        }
        path
    }
}
impl Drop for Shortcut {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let _ = std::fs::remove_dir(self.0.parent().unwrap());
    }
}

fn data_object(source: &Path) -> Result<IDataObject> {
    unsafe {
        let item: IShellItem =
            SHCreateItemFromParsingName(&HSTRING::from(source.as_os_str()), None)?;
        item.BindToHandler(None, &BHID_DataObject)
    }
}

#[test]
fn shelf_never_falls_through_to_pin_or_preview_after_cancel_or_layout_change() {
    let file = |path: &str| {
        let paths = vec![PathBuf::from(path)];
        Offer::Files {
            pins: pin_names(&paths),
            paths,
        }
    };
    let item = || file(r"D:\app.lnk");
    let mut s = active();
    s.set_shelf_area(Some(SHELF));
    for mask in [
        DROPEFFECT_MOVE,
        DROPEFFECT_LINK,
        DROPEFFECT_LINK | DROPEFFECT_MOVE,
    ] {
        s.offer = Some(item());
        assert_eq!(s.motion(HERE, mask), DROPEFFECT_NONE);
        assert_eq!(s.commit(HERE, mask, Some(item())), DROPEFFECT_NONE);
        assert!(s.events.is_empty());
    }
    s.offer = Some(item());
    assert_eq!(s.motion(HERE, BOTH), DROPEFFECT_COPY);
    s.set_shelf_area(None);
    assert_eq!(s.commit(HERE, BOTH, Some(item())), DROPEFFECT_NONE);
    assert_eq!(s.events, [Event::Leave]);
    s.set_shelf_area(Some(SHELF));
    s.offer = Some(item());
    s.motion(HERE, BOTH);
    s.set_area(None);
    s.set_area(Some(ZONE));
    assert_eq!(s.commit(HERE, BOTH, Some(item())), DROPEFFECT_NONE);
    s.offer = Some(item());
    s.motion(HERE, BOTH);
    s.leave();
    assert_eq!(s.commit(HERE, BOTH, Some(item())), DROPEFFECT_NONE);
    s.offer = Some(item());
    s.motion(HERE, BOTH);
    assert_eq!(
        s.commit(HERE, BOTH, Some(file(r"D:\other.lnk"))),
        DROPEFFECT_NONE
    );
    s.offer = Some(item());
    s.motion(HERE, BOTH);
    assert_eq!(
        s.commit(HERE, DROPEFFECT_LINK, Some(item())),
        DROPEFFECT_NONE
    );
    assert_eq!(s.events, [Event::Leave]);
}

#[test]
fn shelf_and_pin_targets_share_one_drag_without_stealing_each_others_actions() {
    let mut s = active();
    s.set_shelf_area(Some(SHELF));
    let source = crate::shelf::test_drag(&[r"D:\Приложение.lnk".into()]);
    let pin = POINT {
        x: SHELF.right,
        ..HERE
    };
    s.offer = Some(read_offer(&source));
    assert_eq!(s.motion(pin, BOTH), DROPEFFECT_LINK);
    assert_eq!(s.events, [Event::Hover(pin)]);
    assert_eq!(s.motion(HERE, BOTH), DROPEFFECT_COPY);
    assert_eq!(s.events, [Event::ShelfHover(HERE)]);
    assert_eq!(s.motion(pin, BOTH), DROPEFFECT_LINK);
    assert_eq!(
        s.commit(pin, BOTH, Some(read_offer(&source))),
        DROPEFFECT_LINK
    );
    assert_eq!(
        s.events,
        [Event::Drop(pin, vec![r"D:\Приложение.lnk".into()])]
    );
    s.events.clear();
    s.offer = Some(read_offer(&source));
    assert_eq!(s.motion(HERE, BOTH), DROPEFFECT_COPY);
    assert_eq!(
        s.commit(HERE, BOTH, Some(read_offer(&source))),
        DROPEFFECT_COPY
    );
    assert_eq!(
        s.events,
        [Event::ShelfDrop(SHELF, vec![r"D:\Приложение.lnk".into()])]
    );
    // The second drop is rejected until the pending batch is drained. Never
    // discard the original selection or accidentally switch to pinning.
    s.offer = Some(read_offer(&source));
    assert_eq!(s.motion(HERE, BOTH), DROPEFFECT_NONE);
    assert_eq!(
        s.commit(HERE, BOTH, Some(read_offer(&source))),
        DROPEFFECT_NONE
    );
    assert_eq!(s.events.len(), 1);
    s.events.clear();
    s.offer = Some(read_offer(&crate::shelf::test_drag(&[
        r"D:\folder".into(),
        r"\\server\doc".into(),
    ])));
    assert_eq!(s.motion(HERE, BOTH), DROPEFFECT_NONE);
    assert!(s.events.is_empty());
}

#[test]
fn registered_dock_shelf_receives_complete_large_mixed_group_only_on_release() {
    let fixture = Fixture::new();
    let (target, receiver) = Target::register(fixture.0).unwrap();
    target.area(Some(ZONE));
    target.shelf_area(Some(SHELF));
    let mut paths: Vec<PathBuf> = (0..653)
        .map(|i| format!(r"D:\Экспорт\报告 {i}.md").into())
        .collect();
    paths.extend([
        PathBuf::from(r"E:\A folder"),
        PathBuf::from(r"E:\Ярлык.lnk"),
    ]);
    let source = crate::shelf::test_drag(&paths);
    let keys = MODIFIERKEYS_FLAGS(0);
    let pt = POINTL {
        x: HERE.x,
        y: HERE.y,
    };
    let document = POINTL {
        x: SHELF.left - 1,
        y: HERE.y,
    };
    let mut mask = BOTH | DROPEFFECT_MOVE;
    unsafe { receiver.DragEnter(&source, keys, document, &mut mask) }.unwrap();
    assert_eq!(mask, DROPEFFECT_NONE);
    assert_eq!(
        target.take(),
        [Event::FileHover(POINT {
            x: document.x,
            y: document.y
        })]
    );
    mask = BOTH | DROPEFFECT_MOVE;
    unsafe { receiver.DragOver(keys, pt, &mut mask) }.unwrap();
    assert_eq!(mask, DROPEFFECT_COPY);
    assert_eq!(target.take(), [Event::ShelfHover(HERE)]);
    mask = BOTH | DROPEFFECT_MOVE;
    unsafe { receiver.Drop(&source, keys, pt, &mut mask) }.unwrap();
    assert_eq!(mask, DROPEFFECT_COPY);
    assert_eq!(target.take(), [Event::ShelfDrop(SHELF, paths)]);
    unsafe { receiver.DragLeave() }.unwrap();
    assert!(target.take().is_empty());
}

#[test]
fn registered_hidden_window_accepts_shell_data_and_preserves_original_shortcut() {
    let fixture = Fixture::new();
    let (target, receiver) = Target::register(fixture.0).unwrap();
    target.area(Some(ZONE));
    assert!(Target::attach(fixture.0).is_none());
    {
        let shortcut = Shortcut::new();
        let original = std::fs::read(&shortcut.0).unwrap();
        let data = data_object(&shortcut.0).unwrap();
        let p = POINTL {
            x: HERE.x,
            y: HERE.y,
        };
        let keys = MODIFIERKEYS_FLAGS(0);
        let mut allowed = BOTH | DROPEFFECT_MOVE;
        unsafe { receiver.DragEnter(&data, keys, p, &mut allowed) }.unwrap();
        assert_eq!(allowed, DROPEFFECT_LINK);
        assert_eq!(target.take(), [Event::Hover(HERE)]);
        allowed = DROPEFFECT_COPY;
        unsafe { receiver.DragOver(keys, p, &mut allowed) }.unwrap();
        assert_eq!(allowed, DROPEFFECT_COPY);
        unsafe { receiver.DragLeave() }.unwrap();
        assert_eq!(target.take(), [Event::Leave]);
        allowed = BOTH;
        unsafe { receiver.DragEnter(&data, keys, p, &mut allowed) }.unwrap();
        unsafe { receiver.Drop(&data, keys, p, &mut allowed) }.unwrap();
        assert_eq!(allowed, DROPEFFECT_LINK);
        assert_eq!(
            target.take(),
            [Event::Drop(
                HERE,
                vec![shortcut.0.to_string_lossy().into_owned()]
            )]
        );
        assert!(target.take().is_empty());
        target.shelf_area(Some(SHELF));
        allowed = BOTH | DROPEFFECT_MOVE;
        unsafe { receiver.DragEnter(&data, keys, p, &mut allowed) }.unwrap();
        assert_eq!(allowed, DROPEFFECT_COPY);
        unsafe { receiver.Drop(&data, keys, p, &mut allowed) }.unwrap();
        assert_eq!(allowed, DROPEFFECT_COPY);
        assert_eq!(
            target.take(),
            [Event::ShelfDrop(SHELF, vec![shortcut.0.clone()])]
        );
        assert_eq!(std::fs::read(&shortcut.0).unwrap(), original);
    }
    drop(receiver);
    drop(target);
    drop(Target::attach(fixture.0).expect("registration must have been revoked"));
}

#[test]
#[ignore = "requires a Windows AppsFolder provider and an installed inbox app"]
fn apps_folder_data_preserves_the_installed_model_id() {
    let _fixture = Fixture::new();
    let _target = Target::attach(_fixture.0).unwrap();
    for id in [
        "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App",
        "Microsoft.WindowsStore_8wekyb3d8bbwe!App",
        "Microsoft.Windows.Explorer",
    ] {
        let path = format!("shell:AppsFolder\\{id}");
        let Ok(data) = data_object(Path::new(&path)) else {
            continue;
        };
        let Offer::Apps(names) = read_offer(&data) else {
            panic!("unrecognized {id}")
        };
        assert_eq!(names, [path]);
        return;
    }
    panic!("no inbox app supplied a shell data object");
}
