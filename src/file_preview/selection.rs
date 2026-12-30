//! Resolve the focused Shell view on the reader's STA. Never ask Explorer
//! to change selection or obtain data from the clipboard.
use super::input::Target;
use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
use windows::{
    Win32::{
        Foundation::{HWND, POINT},
        Graphics::Gdi::ClientToScreen,
        System::{
            Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, IDispatch, IServiceProvider},
            Variant::VARIANT,
        },
        UI::Shell::{
            CSIDL_DESKTOP, IFolderView2, IShellBrowser, IShellItem, IShellView, IShellWindows,
            SID_STopLevelBrowser, SIGDN_FILESYSPATH, SVSI_SELECT, SWC_DESKTOP, SWFO_NEEDDISPATCH,
            ShellWindows,
        },
    },
    core::Interface,
};

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Selection {
    pub path: PathBuf,
    pub point: Option<(i32, i32)>,
}

fn match_view(dispatch: IDispatch, target: Target) -> Option<IFolderView2> {
    unsafe {
        let services: IServiceProvider = dispatch.cast().ok()?;
        let browser: IShellBrowser = services.QueryService(&SID_STopLevelBrowser).ok()?;
        let view: IShellView = browser.QueryActiveShellView().ok()?;
        if view.GetWindow().ok()?.0 as usize != target.view {
            return None;
        }
        view.cast().ok()
    }
}

fn lookup(target: Target, hint: &mut i32) -> Option<IFolderView2> {
    unsafe {
        let catalog: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        if target.desktop {
            let mut handle = 0;
            let desktop = catalog
                .FindWindowSW(
                    &VARIANT::from(CSIDL_DESKTOP as i32),
                    &VARIANT::default(),
                    SWC_DESKTOP,
                    &mut handle,
                    SWFO_NEEDDISPATCH,
                )
                .ok()?;
            return match_view(desktop, target);
        }
        let count = catalog.Count().ok()?;
        let first = if (0..count).contains(hint) { *hint } else { 0 };
        for index in (first..count).chain(0..first) {
            if let Ok(entry) = catalog.Item(&VARIANT::from(index))
                && let Some(view) = match_view(entry, target)
            {
                *hint = index;
                return Some(view);
            }
        }
        None
    }
}

// Large groups need only the focused item. The point on the virtual desktop
// also identifies the correct display when selection was moved by keyboard.
fn focused(folder: &IFolderView2, desktop: bool) -> Option<(IShellItem, Option<POINT>)> {
    unsafe {
        let index = folder.GetFocusedItem().ok()?;
        if index < 0 {
            return None;
        }
        let child = folder.Item(index).ok()?;
        if child.is_null() {
            return None;
        }
        let selected = folder
            .GetSelectionState(child)
            .ok()
            .is_some_and(|s| s & SVSI_SELECT.0 as u32 != 0);
        let point = if selected && desktop {
            folder.GetItemPosition(child).ok()
        } else {
            None
        };
        CoTaskMemFree(Some(child.cast()));
        if !selected {
            return None;
        }
        let item: IShellItem = folder.GetItem(index).ok()?;
        Some((item, point))
    }
}

pub(super) fn read(target: Target, hint: &mut i32) -> Option<(Selection, IShellItem)> {
    let folder = lookup(target, hint)?;
    selected(&folder, target.desktop.then_some(target.list))
}

pub(super) fn selected(
    folder: &IFolderView2,
    desktop_list: Option<usize>,
) -> Option<(Selection, IShellItem)> {
    let (item, point) = focused(folder, desktop_list.is_some()).or_else(|| unsafe {
        let selected = folder.GetSelection(false).ok()?;
        Some((selected.GetItemAt(0).ok()?, None))
    })?;
    describe(item, point, desktop_list)
}

pub(super) fn describe(
    item: IShellItem,
    point: Option<POINT>,
    desktop_list: Option<usize>,
) -> Option<(Selection, IShellItem)> {
    unsafe {
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        if name.is_null() {
            return None;
        }
        let text = name.as_wide();
        let path = (!text.is_empty() && text.len() <= 32767)
            .then(|| PathBuf::from(OsString::from_wide(text)));
        CoTaskMemFree(Some(name.0.cast()));
        let point = point.and_then(|mut pt| {
            ClientToScreen(HWND(desktop_list? as _), &mut pt)
                .as_bool()
                .then_some((pt.x, pt.y))
        });
        Some((Selection { path: path?, point }, item))
    }
}
