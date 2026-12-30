//! Optional, read-only check on a fixture opened in the interactive Explorer.
//! Store only control types and aggregate results, never names or paths.
use super::*;
use serde_json::json;
use std::collections::BTreeMap;
use windows::Win32::UI::HiDpi::GetDpiForWindow;

unsafe extern "system" fn collect_views(hwnd: HWND, data: LPARAM) -> windows::core::BOOL {
    unsafe {
        if IsWindowVisible(hwnd).as_bool()
            && matches!(
                crate::shell::class(hwnd).as_str(),
                "SysListView32" | "DirectUIHWND"
            )
        {
            (*(data.0 as *mut Vec<HWND>)).push(hwnd)
        }
    }
    true.into()
}

impl Resolver {
    pub(crate) fn check_explorer(&self) {
        let Some(path) = std::env::var_os("LUNOKRAY_MENU_FIXTURE") else {
            return;
        };
        let report = self
            .explorer_report(&HSTRING::from(path.as_os_str()))
            .unwrap_or_default();
        let _ = std::fs::write("explorer-route.json", report.to_string());
    }
    fn explorer_report(&self, fixture: &HSTRING) -> Option<serde_json::Value> {
        unsafe {
            let item: IShellItem = SHCreateItemFromParsingName(fixture, None).ok()?;
            let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
            let mut reports = Vec::new();
            let count = windows.Count().ok()?;
            for index in 0..count {
                let Ok(disp) = windows.Item(&VARIANT::from(index)) else {
                    continue;
                };
                let Some(view) = active_view(disp) else {
                    continue;
                };
                let Ok(hwnd) = view.GetWindow() else {
                    continue;
                };
                if !IsWindowVisible(hwnd).as_bool() {
                    continue;
                }
                let Ok(folder) = view.cast::<IFolderView2>() else {
                    continue;
                };
                let Some(location) = explorer::location(&folder) else {
                    continue;
                };
                if !same_location(&item, &location) {
                    continue;
                }
                let mut controls = Vec::<HWND>::new();
                let _ = EnumChildWindows(
                    Some(hwnd),
                    Some(collect_views),
                    LPARAM(&raw mut controls as isize),
                );
                let Some(list) = controls.into_iter().max_by_key(|&h| {
                    let mut r = RECT::default();
                    let _ = GetWindowRect(h, &mut r);
                    (r.right - r.left) * (r.bottom - r.top)
                }) else {
                    continue;
                };
                let mut bounds = RECT::default();
                GetWindowRect(list, &mut bounds).ok()?;
                let mut visible = 0;
                let dpi = GetDpiForWindow(hwnd).max(96) as i32;
                let mut hits = BTreeMap::new();
                let mut roles = BTreeMap::new();
                let mut results = BTreeMap::new();
                let mut identity = false;
                let mut linked = false;
                let mut layers = BTreeMap::new();
                for y in [
                    12, 30, 44, 55, 64, 76, 88, 99, 111, 125, 155, 185, 235, 285, 320,
                ] {
                    let p = POINT {
                        x: bounds.left + 65 * dpi / 96,
                        y: bounds.top + y * dpi / 96,
                    };
                    if p.y >= bounds.bottom || p.x >= bounds.right {
                        continue;
                    }
                    let hit = list;
                    let exposed = WindowFromPoint(p) == hit;
                    if exposed {
                        visible += 1;
                    }
                    let mut node = hit;
                    let mut chain = Vec::new();
                    for _ in 0..8 {
                        if node.is_invalid() {
                            break;
                        }
                        chain.push(crate::shell::class(node));
                        if node == hwnd {
                            break;
                        }
                        node = GetAncestor(node, GA_PARENT);
                    }
                    *hits.entry(chain.join("/")).or_insert(0) += 1;
                    let Some(site) = Site::from_window(p, hit) else {
                        continue;
                    };
                    if !site.explorer() || site.view() != hwnd {
                        continue;
                    }
                    if !identity {
                        linked = explorer::active(site, &view);
                        identity = in_folder(site, &view, &folder, Some(&location));
                    }
                    if let Some(list) = list_client(site.list()) {
                        let role = list
                            .get_accRole(&VARIANT::from(0i32))
                            .ok()
                            .and_then(|v| i32::try_from(&v).ok());
                        let hit = list.accHitTest(p.x, p.y).ok();
                        let target = hit.as_ref().and_then(|v| {
                            if v.vt() == VT_DISPATCH {
                                let a = IDispatch::try_from(v).ok()?.cast::<IAccessible>().ok()?;
                                i32::try_from(&a.get_accRole(&VARIANT::from(0i32)).ok()?).ok()
                            } else if v.vt() == VT_I4 {
                                i32::try_from(&list.get_accRole(v).ok()?).ok()
                            } else {
                                None
                            }
                        });
                        *layers.entry(format!("{role:?}/{target:?}")).or_insert(0) += 1;
                    }
                    let result = match self.locate(site) {
                        Some(PointTarget::Background) => "Background",
                        Some(PointTarget::Icon(_)) => "Icon",
                        Some(PointTarget::Item(_)) => "Item",
                        Some(PointTarget::Unsupported) => "Control",
                        None => "Miss",
                    };
                    *results.entry(result).or_insert(0) += 1;
                    if !exposed {
                        continue;
                    }
                    let Ok(mut e) = self.api.ElementFromPoint(p) else {
                        continue;
                    };
                    let mut path = Vec::new();
                    for _ in 0..12 {
                        if e.CurrentProcessId().ok() != Some(site.pid as i32) {
                            path.push("overlay".to_owned());
                            break;
                        }
                        let kind = e.CurrentControlType().map(|id| id.0).unwrap_or_default();
                        let w = e.CurrentNativeWindowHandle().unwrap_or_default();
                        let owner = if w == site.list() {
                            "List"
                        } else if w == hwnd {
                            "View"
                        } else if w.is_invalid() {
                            ""
                        } else {
                            "Window"
                        };
                        path.push(format!("{kind}{owner}"));
                        if w == hwnd || w == site.list() {
                            break;
                        }
                        let Ok(parent) = self.walker.GetParentElement(&e) else {
                            break;
                        };
                        e = parent;
                    }
                    *roles.entry(path.join("/")).or_insert(0) += 1;
                }
                reports.push(json!({"exposed":visible,"hits":hits,"roles":roles,"results":results,"identity":identity,"linked":linked,"msaa":layers,"directory":directory(&location)}));
            }
            Some(json!({"fixture":reports}))
        }
    }
}

// The selection checks only run in our own disposable ExplorerBrowser.
pub(in crate::desktop_menu) fn test_folder_view(view: &IShellView, list: HWND) -> bool {
    let result = private_selection(view, list).and_then(|_| {
        if std::env::var("LUNOKRAY_REVIEW_LARGE_SELECTION").as_deref() == Ok("1") {
            large::run(view, list)
        } else {
            Ok(())
        }
    });
    let _ = std::fs::write("folder-selection.txt", format!("{result:?}"));
    result.is_ok()
}
fn private_selection(view: &IShellView, list: HWND) -> Result<(), &'static str> {
    let process = std::process::id();
    if crate::shell::tray().is_some() || crate::shell::pid(list) != process {
        return Err("not isolated");
    }
    unsafe {
        let hwnd = view.GetWindow().map_err(|_| "view window")?;
        if !IsChild(hwnd, list).as_bool() || crate::shell::pid(hwnd) != process {
            return Err("wrong process");
        }
        let folder: IFolderView2 = view.cast().map_err(|_| "folder view")?;
        let location = explorer::location(&folder).ok_or("location")?;
        if !directory(&location) || folder.ItemCount(SVGIO_ALLVIEW).ok() != Some(3) {
            return Err("test content");
        }
        let again = explorer::location(&folder).ok_or("second location")?;
        if location.Compare(&again, SICHINT_CANONICAL.0 as _).ok() != Some(0) {
            return Err("identity changed");
        }
        let bg = background(&folder, Some(&location));
        if !bg.explorer
            || !bg.can_create
            || Target::Background(bg).allows(None, Action::Personalize)
        {
            return Err("wrong commands");
        }
        let mut counts = BTreeMap::new();
        let mut selected = BTreeMap::new();
        let mut refused = 0;
        let mut rect = RECT::default();
        GetWindowRect(list, &mut rect).map_err(|_| "list rectangle")?;
        let dpi = GetDpiForWindow(list).max(96) as i32;
        for y in (6..(rect.bottom - rect.top).min(320)).step_by(6) {
            let pt = POINT {
                x: rect.left + 50 * dpi / 96,
                y: rect.top + y,
            };
            let class = match list::detect(list, pt) {
                Some(list::Target::Item(icon)) => {
                    if icon.select(|| crate::shell::pid(list) == process).is_some()
                        && let Ok(index) = folder.GetSelectedItem(-1)
                        && (0..3).contains(&index)
                        && selection_target(&folder, 1).is_ok()
                    {
                        selected.insert(index, pt);
                    } else {
                        refused += 1;
                    }
                    "item"
                }
                Some(list::Target::Background) => "background",
                Some(list::Target::OtherChild) => "child",
                None => "other",
            };
            *counts.entry(class).or_insert(0) += 1;
        }
        let _ = std::fs::write(
            "private-hit.json",
            json!({
                "counts":counts,"uniqueSelections":selected.len(),"refused":refused
            })
            .to_string(),
        );
        if selected.len() != 3 || refused != 0 {
            return Err("select all three sample items via their labels");
        }
        folder
            .SelectItem(0, (SVSI_SELECT.0 | SVSI_DESELECTOTHERS.0) as u32)
            .map_err(|_| "single")?;
        let (target, first) = selection_target(&folder, 1).map_err(|_| "read first")?;
        let current = folder.GetSelection(false).map_err(|_| "single query")?;
        if !crate::file_preview::check_folder(&folder) {
            return Err("file preview");
        }
        if !target.allows(None, Action::Open) || same_items(&first, &current).is_none() {
            return Err("single snapshot");
        }
        folder
            .SelectItem(1, SVSI_SELECT.0 as u32)
            .map_err(|_| "group")?;
        let (multi, group) = selection_target(&folder, 2).map_err(|_| "read group")?;
        if multi.allows(None, Action::Rename) || same_items(&first, &group).is_some() {
            return Err("wrong group commands");
        }
        for index in [0, 1, 0] {
            let pt = selected.get(&index).ok_or("missing group point")?;
            let Some(list::Target::Item(icon)) = list::detect(list, *pt) else {
                return Err("lost group point");
            };
            icon.select(|| crate::shell::pid(list) == process)
                .ok_or("reselect member")?;
            let current = folder.GetSelection(false).map_err(|_| "group query")?;
            same_items(&group, &current).ok_or("group snapshot")?;
        }
        folder
            .SelectItem(1, (SVSI_DESELECT.0 | SVSI_DESELECTOTHERS.0) as u32)
            .map_err(|_| "deselect")?;
        if folder.ItemCount(SVGIO_SELECTION).ok() != Some(0) {
            return Err("background still selected");
        }
        Ok(())
    }
}

// The normal three-item fixture has already passed. Grow that same verified
// private folder in place. Never enumerate interactive Explorer windows here.
mod large {
    use super::*;
    use crate::{desktop_menu::folder_fixture::isolated, shell};
    use std::{
        fs::{self, File},
        os::windows::fs::MetadataExt,
        path::{Path, PathBuf},
        time::{Duration, Instant},
    };
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

    const COUNT: i32 = 653;
    const TOTAL: i32 = COUNT + 1;
    type Check<T> = Result<T, &'static str>;

    fn plain_directory(path: &Path) -> bool {
        fs::symlink_metadata(path)
            .is_ok_and(|m| m.is_dir() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0)
    }

    struct Samples {
        root: PathBuf,
        extra_folder: PathBuf,
        files: Vec<PathBuf>,
    }

    impl Samples {
        fn create(root: PathBuf) -> Check<Self> {
            // With two folders, either selection must contain files and folders.
            let extra_folder = root.join("extra-folder");
            fs::create_dir(&extra_folder).map_err(|_| "create folder")?;
            let mut s = Self {
                root,
                extra_folder,
                files: Vec::new(),
            };
            for i in 0..TOTAL - 4 {
                let file = s.root.join(format!("extra-{i:04}.txt"));
                File::create_new(&file).map_err(|_| "create file")?;
                s.files.push(file);
            }
            Ok(s)
        }
    }

    impl Drop for Samples {
        fn drop(&mut self) {
            if plain_directory(&self.root) {
                for file in &self.files {
                    let _ = fs::remove_file(file);
                }
                let _ = fs::remove_dir(&self.extra_folder);
            }
        }
    }

    fn wait_for_refresh(folder: &IFolderView2) -> Check<()> {
        // Refresh can finish asynchronously. Pump only this private STA.
        let deadline = Instant::now() + Duration::from_secs(4);
        let mut ready = None;
        while Instant::now() < deadline {
            unsafe {
                let mut msg = MSG::default();
                for _ in 0..64 {
                    if !PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        break;
                    }
                    if msg.message == WM_QUIT {
                        PostQuitMessage(msg.wParam.0 as i32);
                        return Err("thread quitting");
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                if folder.ItemCount(SVGIO_ALLVIEW).ok() == Some(TOTAL) {
                    if ready.get_or_insert_with(Instant::now).elapsed() >= Duration::from_millis(80)
                    {
                        return Ok(());
                    }
                } else {
                    ready = None;
                }
            }
            std::thread::sleep(Duration::from_millis(8));
        }
        Err("waiting for 654 items")
    }

    fn owned(hwnd: HWND, list: HWND) -> bool {
        let process = std::process::id();
        isolated()
            && shell::pid(hwnd) == process
            && shell::pid(list) == process
            && unsafe { IsChild(hwnd, list).as_bool() }
    }

    fn visible_member(hwnd: HWND) -> Check<(HWND, POINT)> {
        // The view can replace its list during Refresh. Resolve a fresh hit
        // inside this specific owned window instead of reusing a stale HWND.
        unsafe {
            let mut controls = Vec::<HWND>::new();
            let _ = EnumChildWindows(
                Some(hwnd),
                Some(collect_views),
                LPARAM(&raw mut controls as isize),
            );
            for list in controls.into_iter().filter(|&list| owned(hwnd, list)) {
                let mut rect = RECT::default();
                GetWindowRect(list, &mut rect).map_err(|_| "list bounds")?;
                let dpi = GetDpiForWindow(list).max(96) as i32;
                for y in (6..(rect.bottom - rect.top).min(320)).step_by(6) {
                    let pt = POINT {
                        x: rect.left + 50 * dpi / 96,
                        y: rect.top + y,
                    };
                    if let Some(list::Target::Item(icon)) = list::detect(list, pt)
                        && icon.selected() == Some(true)
                    {
                        return Ok((list, pt));
                    }
                }
            }
        }
        Err("no visible selected member")
    }

    fn exercise(view: &IShellView, list: HWND, report: &mut serde_json::Value) -> Check<()> {
        unsafe {
            let hwnd = view.GetWindow().map_err(|_| "view HWND")?;
            if !owned(hwnd, list) {
                return Err("unowned list");
            }
            let folder: IFolderView2 = view.cast().map_err(|_| "folder view")?;
            let root = std::env::current_dir()
                .map_err(|_| "test directory")?
                .join("private-folder");
            if !plain_directory(&root) || folder.ItemCount(SVGIO_ALLVIEW).ok() != Some(3) {
                return Err("wrong test directory");
            }
            let expected: IShellItem =
                SHCreateItemFromParsingName(&HSTRING::from(root.as_path()), None)
                    .map_err(|_| "expected location")?;
            let verified = || {
                isolated()
                    && view.GetWindow().ok() == Some(hwnd)
                    && shell::pid(hwnd) == std::process::id()
                    && explorer::location(&folder).is_some_and(|p| same_location(&expected, &p))
            };
            if !verified() {
                return Err("wrong folder");
            }
            let _samples = Samples::create(root)?;
            view.Refresh().map_err(|_| "refresh")?;
            wait_for_refresh(&folder)?;
            if !verified() {
                return Err("folder changed");
            }
            report["items"] = json!(TOTAL);
            let start = Instant::now();
            folder
                .SelectItem(0, (SVSI_SELECT.0 | SVSI_DESELECTOTHERS.0) as u32)
                .map_err(|_| "first item")?;
            for i in 1..COUNT {
                folder
                    .SelectItem(i, SVSI_SELECT.0 as u32)
                    .map_err(|_| "select group")?;
            }
            report["selectUs"] = json!(start.elapsed().as_micros());
            report["selectedBefore"] = json!(folder.ItemCount(SVGIO_SELECTION).ok());
            let (list, point) = visible_member(hwnd)?;
            let valid = || owned(hwnd, list) && verified();
            let mut first: Option<IShellItemArray> = None;
            let mut rounds = Vec::new();
            for _ in 0..3 {
                let start = Instant::now();
                let Some(list::Target::Item(icon)) = list::detect(list, point) else {
                    return Err("lost selected member");
                };
                if icon.selected() != Some(true) || icon.select(valid).is_none() {
                    return Err("reselect member");
                }
                let count = folder
                    .ItemCount(SVGIO_SELECTION)
                    .map_err(|_| "selected count")?;
                report["selected"] = json!(count);
                if count != COUNT {
                    return Err("selection collapsed");
                }
                let read = Instant::now();
                let result = selection_target(&folder, count);
                let read_us = read.elapsed().as_micros();
                let prepare_us = start.elapsed().as_micros();
                report["lastPrepareUs"] = json!(prepare_us);
                let (target, snapshot) = result.map_err(|reason| {
                    report["fallback"] = json!(format!("{reason:?}"));
                    "read 653 items"
                })?;
                if !matches!(target, Target::Selected(s) if s.count == COUNT as u32)
                    || target.allows(None, Action::Rename)
                    || !target.allows(None, Action::AddToShelf)
                    || snapshot.GetCount().ok() != Some(COUNT as u32)
                {
                    return Err("invalid group target");
                }
                let baseline = first.get_or_insert(snapshot);
                let current = folder.GetSelection(false).map_err(|_| "repeat selection")?;
                let compare = Instant::now();
                let unchanged = same_items(baseline, &current).is_some();
                let same_us = compare.elapsed().as_micros();
                // Sample the optional batch path separately. Null means this
                // provider required canonical item-to-item comparison.
                if rounds.is_empty() {
                    report["batchUnchanged"] = json!(batch::same(baseline, &current, COUNT as u32));
                }
                rounds.push(json!({
                    "readUs":read_us, "prepareUs":prepare_us,
                    "sameItemsUs":same_us, "unchanged":unchanged
                }));
                report["rounds"] = json!(rounds);
                if !unchanged {
                    return Err("group changed on repeat");
                }
            }

            let baseline = first.ok_or("no snapshot")?;
            if !valid() {
                return Err("stale list");
            }
            // Exercise the file command only against this private view. Use
            // a detached shelf with no popup. Never record the item names.
            let scratch = crate::shelf::Shelf::default();
            let read = Instant::now();
            let paths = shelf::read(&baseline, COUNT as u32, || true).map_err(|_| "shelf read")?;
            report["shelfReadUs"] = json!(read.elapsed().as_micros());
            if !valid() || !scratch.add(paths) || scratch.len() != COUNT as usize {
                return Err("incomplete shelf selection");
            }
            report["shelfCount"] = json!(scratch.len());
            let after = folder.GetSelection(false).map_err(|_| "after shelf")?;
            same_items(&baseline, &after).ok_or("shelf changed selection")?;

            // Replace the last member, leaving the longest possible common
            // prefix. Count-only checks and partial comparisons must fail.
            folder
                .SelectItem(COUNT - 1, SVSI_DESELECT.0 as u32)
                .map_err(|_| "remove one")?;
            if folder.ItemCount(SVGIO_SELECTION).ok() != Some(COUNT - 1) {
                return Err("remove count");
            }
            folder
                .SelectItem(COUNT, SVSI_SELECT.0 as u32)
                .map_err(|_| "replace one")?;
            let changed = folder
                .GetSelection(false)
                .map_err(|_| "changed selection")?;
            if changed.GetCount().ok() != Some(COUNT as u32)
                || baseline.GetCount().ok() != Some(COUNT as u32)
            {
                return Err("replacement count");
            }
            let compare = Instant::now();
            let different = same_items(&baseline, &changed).is_none();
            report["changedUs"] = json!(compare.elapsed().as_micros());
            report["changedRejected"] = json!(different);
            report["batchAfterChange"] = json!(batch::same(&baseline, &changed, COUNT as u32));
            if !different {
                return Err("accepted changed selection of same size");
            }
            let fresh = folder.GetSelection(false).map_err(|_| "fresh selection")?;
            same_items(&changed, &fresh).ok_or("rejected fresh selection")?;
            folder
                .SelectItem(0, (SVSI_DESELECT.0 | SVSI_DESELECTOTHERS.0) as u32)
                .map_err(|_| "clear selection")?;
            if folder.ItemCount(SVGIO_SELECTION).ok() != Some(0) {
                return Err("clear count");
            }
            Ok(())
        }
    }

    pub(super) fn run(view: &IShellView, list: HWND) -> Check<()> {
        let mut report = json!({});
        let result = exercise(view, list, &mut report);
        report["ok"] = json!(result.is_ok());
        if let Err(reason) = result {
            report["error"] = json!(reason);
        }
        let file = File::create_new("private-large-selection.json").map_err(|_| "create report")?;
        serde_json::to_writer(file, &report).map_err(|_| "write report")?;
        result
    }
}
