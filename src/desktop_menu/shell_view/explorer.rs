//! Resolve Explorer tabs on the menu STA. An HWND identifies the view that
//! received the click. Folder names and top-level windows can span many tabs.
use super::{Site, active_view};
use crate::shell;
use std::cell::Cell;
use windows::{
    Win32::{
        System::{
            Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree},
            Variant::VARIANT,
        },
        UI::{
            Shell::{
                IFolderView2, IPersistFolder2, IShellItem, IShellView, IShellWindows,
                SHCreateItemFromIDList, ShellWindows,
            },
            WindowsAndMessaging::{GA_ROOT, GetAncestor, IsChild, IsIconic, IsWindowVisible},
        },
    },
    core::{IUnknown, Interface},
};

// Keep only a lookup hint. A tab can move or close between calls and no COM
// reference should survive the menu's apartment.
thread_local! {
    static LAST_INDEX: Cell<Option<i32>> = const { Cell::new(None) };
}
fn indices(count: i32, hint: Option<i32>) -> impl Iterator<Item = i32> {
    let first = hint.filter(|index| (0..count).contains(index));
    first
        .into_iter()
        .chain((0..count).filter(move |&i| Some(i) != first))
}

fn attached(site: Site) -> bool {
    if !site.explorer() || site.pid == 0 {
        return false;
    }
    let (root, view, list) = (site.root(), site.view(), site.list());
    unsafe {
        [root, view, list].into_iter().all(|hwnd| {
            !hwnd.is_invalid()
                && shell::pid(hwnd) == site.pid
                && GetAncestor(hwnd, GA_ROOT) == root
                && IsWindowVisible(hwnd).as_bool()
        }) && !IsIconic(root).as_bool()
            && IsChild(view, list).as_bool()
            && shell::class(root) == "CabinetWClass"
            && shell::class(view) == "SHELLDLL_DefView"
    }
}

pub(super) fn resolve(site: Site) -> Option<IShellView> {
    if !attached(site) {
        return None;
    }
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        for index in indices(windows.Count().ok()?, LAST_INDEX.get()) {
            // Entries can disappear during enumeration. A different tab in
            // the same frame can also have its own active Shell browser.
            let Ok(disp) = windows.Item(&VARIANT::from(index)) else {
                continue;
            };
            let Some(view) = active_view(disp) else {
                continue;
            };
            if view.GetWindow().ok() == Some(site.view()) {
                if !attached(site) {
                    return None;
                }
                LAST_INDEX.set(Some(index));
                return Some(view);
            }
        }
    }
    None
}

/// Check the active view's COM identity as well as the window hierarchy.
/// The caller checks the click point separately, with the popup hidden.
pub(super) fn active(site: Site, view: &IShellView) -> bool {
    let Some(live) = resolve(site) else {
        return false;
    };
    let (Ok(original), Ok(current)) = (view.cast::<IUnknown>(), live.cast::<IUnknown>()) else {
        return false;
    };
    original.as_raw() == current.as_raw()
}

/// Capture the absolute folder identity even if the same view is later
/// reused to navigate elsewhere. A null PIDL means an uninitialized folder.
pub(super) fn location(folder: &IFolderView2) -> Option<IShellItem> {
    unsafe {
        let persist: IPersistFolder2 = folder.GetFolder().ok()?;
        let pidl = persist.GetCurFolder().ok()?;
        if pidl.is_null() {
            return None;
        }
        let item = SHCreateItemFromIDList::<IShellItem>(pidl);
        CoTaskMemFree(Some(pidl.cast()));
        item.ok()
    }
}

#[cfg(test)]
mod tests {
    use super::indices;

    #[test]
    fn a_reordered_tab_can_move_to_either_side_of_the_hint() {
        assert_eq!(indices(4, Some(2)).collect::<Vec<_>>(), [2, 0, 1, 3]);
        assert_eq!(indices(1, Some(0)).collect::<Vec<_>>(), [0]);
    }

    #[test]
    fn closed_tabs_and_stale_indices_are_never_queried() {
        for hint in [None, Some(-1), Some(2), Some(i32::MAX)] {
            assert_eq!(indices(2, hint).collect::<Vec<_>>(), [0, 1]);
            assert_eq!(indices(0, hint).next(), None);
        }
    }
}
