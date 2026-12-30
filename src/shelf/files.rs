//! Shell interactions are limited to explicit user commands.
use super::{
    MAX_ITEMS, MAX_UNITS,
    model::{MAX_PATH_UNITS, Notice},
};
use crate::i18n::pick;
use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        Foundation::{ERROR_CANCELLED, HWND},
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree},
        UI::Shell::{
            FOS_ALLOWMULTISELECT, FOS_DONTADDTORECENT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM,
            FOS_NOCHANGEDIR, FOS_NODEREFERENCELINKS, FileOpenDialog, IFileOpenDialog, IShellItem,
            SHOpenFolderAndSelectItems, SHParseDisplayName, SIGDN_FILESYSPATH,
        },
    },
    core::{HRESULT, HSTRING, w},
};

/// Copy an Explorer path before releasing the task allocator's buffer.
/// The returned unit count includes its single UTF-16 terminator.
pub(crate) fn shell_path(item: &IShellItem) -> Option<(PathBuf, usize)> {
    unsafe {
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        if name.is_null() {
            return None;
        }
        let wide = name.as_wide();
        let result = (!wide.is_empty() && wide.len() <= MAX_PATH_UNITS)
            .then(|| (PathBuf::from(OsString::from_wide(wide)), wide.len() + 1));
        CoTaskMemFree(Some(name.0.cast()));
        result
    }
}

pub(super) fn choose(hwnd: HWND) -> Result<Option<Vec<PathBuf>>, Notice> {
    let failure = |_| Notice::PickerFailed;
    unsafe {
        let picker: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).map_err(failure)?;
        let flags = picker.GetOptions().map_err(failure)?
            | FOS_DONTADDTORECENT
            | FOS_ALLOWMULTISELECT
            | FOS_FILEMUSTEXIST
            | FOS_FORCEFILESYSTEM
            | FOS_NOCHANGEDIR
            | FOS_NODEREFERENCELINKS;
        picker.SetOptions(flags).map_err(failure)?;
        picker
            .SetTitle(pick(w!("На полку"), w!("Add to shelf"), w!("添加到暂存架")))
            .map_err(failure)?;
        picker
            .SetOkButtonLabel(pick(w!("Добавить"), w!("Add"), w!("添加")))
            .map_err(failure)?;
        if let Err(e) = picker.Show(Some(hwnd)) {
            if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) {
                return Ok(None);
            }
            return Err(Notice::PickerFailed);
        }
        let items = picker.GetResults().map_err(failure)?;
        let count = items.GetCount().map_err(failure)? as usize;
        if count > MAX_ITEMS {
            return Err(Notice::Capacity);
        }
        let mut paths = Vec::with_capacity(count);
        let mut units = 0;
        for i in 0..count {
            let item = items.GetItemAt(i as u32).map_err(failure)?;
            let (path, n) = shell_path(&item).ok_or(Notice::Unsupported)?;
            units += n;
            if units > MAX_UNITS {
                return Err(Notice::Capacity);
            }
            paths.push(path);
        }
        Ok(Some(paths))
    }
}

/// Pass a PIDL directly, avoiding command-line quoting or executing the file.
pub(super) fn reveal(path: &Path) -> bool {
    let mut pidl = std::ptr::null_mut();
    let name = HSTRING::from(path.as_os_str());
    unsafe {
        let parsed = SHParseDisplayName(&name, None, &raw mut pidl, 0, None);
        if pidl.is_null() {
            return false;
        }
        let shown = parsed.is_ok() && SHOpenFolderAndSelectItems(pidl, None, 0).is_ok();
        CoTaskMemFree(Some(pidl.cast()));
        shown
    }
}
