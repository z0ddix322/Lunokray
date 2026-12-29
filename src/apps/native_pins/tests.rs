use super::*;

fn make_link(name: &str) -> App {
    App::new(
        name.to_owned(),
        format!(r"C:\Test\{name}"),
        String::from(r"C:\Test\tool.exe"),
        String::new(),
    )
}

fn make_package(id: &str) -> App {
    App::new(
        "Store".into(),
        format!("{SHELL}{id}"),
        String::new(),
        id.into(),
    )
}

#[test]
fn taskband_wins_over_stale_copies_and_preserves_order() {
    let store = make_package("Sample_pack!Application");
    let profile = make_link("Profile.lnk");
    let selected = make_link("Тест (2).lnk");
    let mut links = vec![make_link("Тест.lnk"), selected.clone()];
    let sources = vec![
        Some(Source::Catalog(store.model.clone())),
        Some(Source::Link("ТЕСТ (2).LNK".into())),
        Some(Source::Implicit(
            "aa11223344556677".into(),
            "Profile.lnk".into(),
        )),
    ];
    let full = merge(std::slice::from_ref(&store), &mut links, sources, |_| {
        vec![make_link("Other.lnk"), profile.clone()]
    });
    assert!(full);
    assert_eq!(links, [store, selected, profile]);
}

#[test]
fn partial_or_unknown_records_never_imply_removal_or_invent_launches() {
    let link = make_link("App.lnk");
    let mut links = vec![link.clone()];
    let sources = vec![
        None,
        Some(Source::Catalog("Gone_pack!App".into())),
        Some(Source::Link("pp.lnk".into())),
    ];
    assert!(!merge(&[], &mut links, sources, |_| vec![]));
    assert_eq!(links, [link]);
    assert!(merge(&[], &mut links, Vec::new(), |_| vec![]));
    assert!(links.is_empty());
}

fn push16(data: &mut Vec<u8>, n: usize) {
    data.extend((n as u16).to_le_bytes());
}
fn push32(data: &mut Vec<u8>, n: usize) {
    data.extend((n as u32).to_le_bytes());
}

fn pidl(guid: &[u8; 16]) -> Vec<u8> {
    let mut list = vec![20, 0, 0x1f, 0x80];
    list.extend(guid);
    list
}

fn item(path: &mut Vec<u8>, name: &str, kind: u8) {
    let utf16: Vec<_> = name.encode_utf16().chain([0]).collect();
    let mut ext = Vec::new();
    push16(&mut ext, 48 + 2 * utf16.len());
    push16(&mut ext, 9);
    push32(&mut ext, 0xbeef0004);
    ext.resize(46, 0);
    for unit in utf16 {
        ext.extend(unit.to_le_bytes());
    }
    push16(&mut ext, 22);
    push16(path, 22 + ext.len());
    path.push(kind);
    path.resize(path.len() + 19, 0);
    path.extend(ext);
}

fn link(folders: &[&str], name: &str) -> Vec<u8> {
    let mut list = pidl(USER_PINNED);
    for part in folders {
        item(&mut list, part, 0x31);
    }
    item(&mut list, name, 0x32);
    list.extend([0, 0]);
    list
}

fn package(id: &str, key: u32) -> Vec<u8> {
    let mut list = pidl(APPS_FOLDER);
    let chars: Vec<_> = id.encode_utf16().chain([0]).collect();
    let mut value = Vec::new();
    push32(&mut value, 17 + 2 * chars.len());
    value.extend(key.to_le_bytes());
    value.push(0);
    push32(&mut value, 31);
    push32(&mut value, chars.len());
    for unit in chars {
        value.extend(unit.to_le_bytes());
    }
    let mut block = Vec::new();
    push32(&mut block, 28 + value.len());
    block.extend(b"1SPS");
    block.extend(APP_MODEL);
    block.extend(value);
    block.extend([0; 8]);
    push16(&mut list, 24 + block.len());
    push16(&mut list, 0);
    push16(&mut list, 18 + block.len());
    list.extend(b"APPS");
    push16(&mut list, block.len());
    list.extend([0; 10]);
    list.extend(block);
    list.extend([0; 4]);
    list
}

fn encode(lists: &[Vec<u8>]) -> Vec<u8> {
    let mut data = Vec::new();
    for list in lists {
        data.push(0);
        push32(&mut data, list.len());
        data.extend(list);
    }
    data.push(0xff);
    data
}

#[test]
fn v3_detects_only_a_complete_app_model_property_and_exact_local_links() {
    let id = "Demo_publisher!App";
    let name = "Плеер 音 (2).lnk";
    let key = "0123456789abcdef";
    let data = encode(&[
        package(id, 5),
        package(id, 15),
        link(&["TaskBar"], name),
        link(&["ImplicitAppShortcuts", key], name),
        link(&["ImplicitAppShortcuts", ".."], name),
        link(&["TaskBar"], "..\\Other.lnk"),
        link(&["Elsewhere"], name),
        link(&["TaskBar"], "Document.txt"),
    ]);
    assert_eq!(
        records(&data).unwrap(),
        [
            Some(Source::Catalog(id.into())),
            None,
            Some(Source::Link(name.into())),
            Some(Source::Implicit(key.into(), name.into())),
            None,
            None,
            None,
            None,
        ]
    );
}

#[test]
fn profile_root_can_only_point_to_the_standard_implicit_apps_folder() {
    let key = "1234567890abcdef";
    let mut list = pidl(USER_FILES);
    for folder in [
        "AppData",
        "Roaming",
        "Microsoft",
        "Internet Explorer",
        "Quick Launch",
        "User Pinned",
        "ImplicitAppShortcuts",
        key,
    ] {
        item(&mut list, folder, 0x31);
    }
    item(&mut list, "Browser.lnk", 0x32);
    list.extend([0, 0]);
    assert_eq!(
        source(&list),
        Some(Source::Implicit(key.into(), "Browser.lnk".into()))
    );
    // Same filename and subfolder suffix outside this profile location.
    list[20 + 22 + 46] = b'X';
    assert_eq!(source(&list), None);
}

#[test]
fn invalid_offsets_and_truncation_yield_no_authoritative_snapshot() {
    let data = encode(&[package("Win_app!App", 5), link(&["TaskBar"], "Tool.lnk")]);
    for end in 0..data.len() {
        assert!(records(&data[..end]).is_none());
    }
    assert!(records(&[0, 255, 255, 255, 255, 0xff]).is_none());
    assert!(records(&[1, 0, 0, 0, 0, 0xff]).is_none());
    assert_eq!(records(&[0xff]), Some(vec![]));
    let mut bad = link(&["TaskBar"], "Tool.lnk");
    let end = bad.len();
    bad[end - 4..end - 2].fill(0xff);
    assert_eq!(source(&bad), None);
    let mut bad = package("App_pack!App", 5);
    bad[42..46].fill(0xff);
    assert_eq!(source(&bad), None);
}

#[test]
#[ignore = "read-only check of Explorer and real shell-generated Store item IDs"]
fn installed_taskband_and_store_ids_match_existing_apps() {
    use windows::{
        Win32::{
            System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree},
            UI::Shell::{ILGetSize, SHParseDisplayName, Shell},
        },
        core::HSTRING,
    };

    let _sta = os::Apartment::new();
    let shell: IShellDispatch =
        unsafe { CoCreateInstance(&Shell, None, CLSCTX_INPROC_SERVER) }.unwrap();
    let catalog = os::folder(&shell, "shell:AppsFolder", false);
    let mut links = os::folder(
        &shell,
        root().unwrap().join("TaskBar").to_str().unwrap(),
        true,
    );
    let before = fingerprint().unwrap();
    let n = records(&favorites().unwrap()).unwrap().len();
    assert!(supplement(&catalog, &mut links, &shell));
    assert_eq!(links.len(), n);
    assert_eq!(Some(before), fingerprint());
    let mut checked = 0;
    for app in catalog
        .iter()
        .filter(|a| a.model.starts_with("Microsoft.") && a.model.contains('!'))
        .take(8)
    {
        let path = HSTRING::from(app.launch.as_str());
        let mut pidl = std::ptr::null_mut();
        let ok = unsafe { SHParseDisplayName(&path, None, &raw mut pidl, 0, None) }.is_ok();
        if pidl.is_null() {
            continue;
        }
        let result = if ok {
            // This pointer comes directly from SHParseDisplayName, never from HKCU.
            let size = unsafe { ILGetSize(Some(pidl)) } as usize;
            source(unsafe { std::slice::from_raw_parts(pidl.cast(), size) })
        } else {
            None
        };
        unsafe { CoTaskMemFree(Some(pidl.cast())) };
        if ok {
            assert!(
                matches!(result, Some(Source::Catalog(id)) if app.model.eq_ignore_ascii_case(&id))
            );
            checked += 1;
        }
    }
    assert!(checked > 0);
    println!("Verified {n} Explorer pins and {checked} live packaged PIDLs");
}
