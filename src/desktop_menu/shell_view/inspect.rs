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

// The only selection-changing check runs in our private ExplorerBrowser with
// a verified disposable three-item directory and an in-process view.
pub(in crate::desktop_menu) fn test_folder_view(view: &IShellView, list: HWND) -> bool {
    let result = private_selection(view, list);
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
