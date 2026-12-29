use super::*;

fn member() -> Member {
    Member {
        target: Target::executable(r"C:\Program Files\Example\Example.exe").unwrap(),
        windows: vec![],
    }
}
#[test]
fn shortcuts_only_override_configured_slots_and_never_auto_activate() {
    let mut spaces = Spaces::new(Path::new(""), true);
    assert!(!(0..=10).any(|n| spaces.configured(n)));
    spaces.profile.spaces[0].name = "Само название".into();
    assert!(!spaces.configured(1));
    spaces.profile.spaces[8].members.push(member());
    spaces.profile.spaces[1].quiet = true;
    assert!(spaces.configured(2) && spaces.configured(9));
    assert!(!spaces.configured(10) && !spaces.configured(usize::MAX));
    let bytes = serde_json::to_vec(&spaces.profile).unwrap();
    let loaded: Profile = serde_json::from_slice(&bytes).unwrap();
    assert!(loaded.valid());
    assert_eq!(loaded.spaces[0].name, "Само название");
    assert!(!spaces.muted());
    spaces.active = Some(1);
    assert!(spaces.muted());
    spaces.profile.shortcuts = false;
    assert!(!spaces.configured(9) && !spaces.configured(2));
    assert!(spaces.profile.spaces[8].ready() && spaces.muted());
    spaces.active = Some(8);
    assert!(!spaces.muted());
}

#[test]
fn launch_targets_reject_documents_urls_arguments_and_hosts() {
    for s in [
        "",
        r"\\server\share\name.exe",
        r"C:\Windows\rundll32.exe",
        r"C:\Windows\System32\conhost.exe",
        r"C:\Windows\ApplicationFrameHost.exe",
        r"C:\App\..\Example.exe",
        r"C:\Test\doc.txt",
        r"C:\App\app.exe -open file",
        r"C:\App\app.exe:payload.exe",
        r"shell:AppsFolder\Example!App",
        "https://example.invalid/a.exe",
        "file:///C:/Test/app.exe",
        "a.exe",
        "app.lnk",
    ] {
        assert!(Target::executable(s).is_none(), "{s}");
    }
    for s in [
        "",
        "!app",
        "example!",
        "A!a!b",
        "https://example.invalid",
        "app -arg",
        "x\\y",
        "a/b",
        "abc\0",
    ] {
        assert!(Target::application(s).is_none(), "{s}");
    }
    assert!(Target::application("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App").is_some());
    assert!(Target::executable(r"D:\工具\Пример.EXE").is_some());
}

#[test]
fn malformed_or_duplicate_data_never_overwrites_a_good_profile() {
    let mut spaces = Spaces::new(Path::new(""), true);
    let mut good = Profile::default();
    good.spaces[0].members.push(member());
    spaces.commit(good.clone(), true).unwrap();
    let mut bad = good.clone();
    bad.spaces[0].members.push(member());
    assert!(spaces.commit(bad, true).is_err());
    let mut bad = good.clone();
    bad.spaces[0].members[0].target = Target::App("https://example.invalid".into());
    assert!(spaces.commit(bad, true).is_err());
    let mut bad = good;
    bad.version = 2;
    assert!(spaces.commit(bad, true).is_err());
    assert_eq!(spaces.profile.spaces[0].members.len(), 1);
    assert_eq!(spaces.profile.version, 1);
    spaces.readonly = true;
    assert!(spaces.commit(Profile::default(), true).is_err());
    assert!(spaces.configured(1));
}

#[test]
fn filtering_keeps_selection_stable_and_blocks_duplicate_entries() {
    let mut picker = Picker {
        options: ["Alpha", "工具", "БЕТА"]
            .into_iter()
            .enumerate()
            .map(|(i, name)| catalog::Choice {
                target: Target::App(format!("App_{i}!App")),
                label: name.into(),
                icon: None,
                pinned: true,
                running: true,
            })
            .collect(),
        selected: vec![],
        query: "бета".into(),
        page: 0,
    };
    assert_eq!(picker.filtered(), vec![2]);
    picker.toggle(2, &Space::default()).unwrap();
    picker.query = "工".into();
    assert_eq!(picker.filtered(), vec![1]);
    picker.toggle(1, &Space::default()).unwrap();
    assert_eq!(picker.selected.len(), 2);
    picker.toggle(2, &Space::default()).unwrap();
    assert_eq!(picker.selected.len(), 1);
    assert!(picker.selected[0].target.same(&picker.options[1].target));
}

#[test]
fn page_navigation_is_bounded_after_removal() {
    let mut spaces = Spaces::new(Path::new(""), true);
    spaces.profile.spaces[0].members = vec![member(); PAGE + 1];
    spaces.step(100);
    assert_eq!(spaces.page, 1);
    spaces.profile.spaces[0].members.pop();
    spaces.step(0);
    assert_eq!(spaces.page, 0);
    spaces.step(-1);
    assert_eq!(spaces.page, 0);
}
