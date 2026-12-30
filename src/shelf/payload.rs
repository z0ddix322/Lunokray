//! CF_HDROP is a sequence of fully qualified native paths. Keep only the
//! Unicode file list, never request virtual-file streams or shell extensions.
use super::model::{MAX_ITEMS, MAX_PATH_UNITS, MAX_UNITS, Notice};
use std::{
    ffi::OsString,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::PathBuf,
};
use windows::{
    Win32::{
        Foundation::{
            DV_E_FORMATETC, E_NOTIMPL, E_OUTOFMEMORY, GlobalFree, HANDLE, HGLOBAL, HWND,
            OLE_E_ADVISENOTSUPPORTED, S_OK,
        },
        System::{
            Com::{
                DATADIR_GET, DVASPECT_CONTENT, FORMATETC, IAdviseSink, IDataObject,
                IDataObject_Impl, IEnumFORMATETC, IEnumSTATDATA, STGMEDIUM, STGMEDIUM_0,
                TYMED_HGLOBAL,
            },
            DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
            Ole::{CF_HDROP, ReleaseStgMedium},
        },
        UI::Shell::{DROPFILES, SHCreateStdEnumFmtEtc},
    },
    core::{BOOL, Error, HRESULT, Ref, Result, implement},
};

const HEADER: usize = size_of::<DROPFILES>();
const MEMORY: u32 = TYMED_HGLOBAL.0 as u32;

pub(super) fn format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP.0,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: MEMORY,
        ..Default::default()
    }
}

fn encode(paths: &[PathBuf]) -> Vec<u8> {
    let mut bytes = vec![0; HEADER];
    bytes[..4].copy_from_slice(&(HEADER as u32).to_le_bytes());
    bytes[16..20].copy_from_slice(&1u32.to_le_bytes()); // fWide
    for path in paths {
        bytes.extend(
            path.as_os_str()
                .encode_wide()
                .chain([0])
                .flat_map(u16::to_le_bytes),
        );
    }
    bytes.extend([0, 0]);
    bytes
}

type Selection = std::result::Result<Vec<PathBuf>, Notice>;

fn decode(bytes: &[u8]) -> Selection {
    if bytes.len() < HEADER + 4 || bytes[16..20] == [0; 4] {
        return Err(Notice::Unsupported);
    }
    let offset = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    if offset < HEADER || offset > bytes.len() - 4 || !offset.is_multiple_of(2) {
        return Err(Notice::Unsupported);
    }
    let mut paths = Vec::new();
    let mut name = Vec::new();
    for (i, pair) in bytes[offset..].as_chunks::<2>().0.iter().enumerate() {
        let v = u16::from_le_bytes([pair[0], pair[1]]);
        if i > MAX_UNITS {
            return Err(Notice::Capacity);
        }
        if v != 0 {
            if name.len() == MAX_PATH_UNITS {
                return Err(Notice::Capacity);
            }
            name.push(v);
        } else if name.is_empty() {
            if paths.is_empty() {
                break;
            }
            return Ok(paths);
        } else {
            if paths.len() == MAX_ITEMS {
                return Err(Notice::Capacity);
            }
            paths.push(PathBuf::from(OsString::from_wide(&name)));
            name.clear();
        }
    }
    // A missing second NUL could mean a truncated selection.
    Err(Notice::Unsupported)
}

pub(super) fn read(data: &IDataObject) -> Selection {
    let mut medium = unsafe { data.GetData(&format()) }.map_err(|_| Notice::Unsupported)?;
    let result = if medium.tymed == MEMORY {
        let handle = unsafe { medium.u.hGlobal };
        let len = unsafe { GlobalSize(handle) };
        if len > MAX_UNITS * 2 + 4096 {
            Err(Notice::Capacity)
        } else if len < HEADER + 4 {
            Err(Notice::Unsupported)
        } else {
            let ptr = unsafe { GlobalLock(handle) }.cast::<u8>();
            if ptr.is_null() {
                Err(Notice::Unsupported)
            } else {
                // GlobalLock keeps this validated OLE allocation stable until
                // GlobalUnlock. No pointer outlives the incoming medium.
                let result = decode(unsafe { std::slice::from_raw_parts(ptr, len) });
                unsafe {
                    let _ = GlobalUnlock(handle);
                }
                result
            }
        }
    } else {
        Err(Notice::Unsupported)
    };
    unsafe {
        ReleaseStgMedium(&mut medium);
    }
    result
}

fn allocate(bytes: &[u8]) -> Result<HGLOBAL> {
    let handle = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len())? };
    let ptr = unsafe { GlobalLock(handle) }.cast::<u8>();
    if ptr.is_null() {
        unsafe {
            let _ = GlobalFree(Some(handle));
        }
        return Err(Error::from_hresult(E_OUTOFMEMORY));
    }
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
        let _ = GlobalUnlock(handle);
    }
    Ok(handle)
}

/// Invoked by the explicit Copy button or Ctrl+C only. Dragging never uses
/// the shared clipboard. Windows takes ownership only on success.
pub(super) fn copy(hwnd: HWND, paths: &[PathBuf]) -> bool {
    if paths.is_empty() {
        return false;
    }
    let Ok(handle) = allocate(&encode(paths)) else {
        return false;
    };
    unsafe {
        if OpenClipboard(Some(hwnd)).is_ok() {
            let set = EmptyClipboard().is_ok()
                && SetClipboardData(CF_HDROP.0 as u32, Some(HANDLE(handle.0))).is_ok();
            let _ = CloseClipboard();
            if set {
                return true;
            }
        }
        let _ = GlobalFree(Some(handle));
    }
    false
}

pub(super) fn object(paths: &[PathBuf]) -> IDataObject {
    FileList {
        bytes: encode(paths),
    }
    .into()
}

#[implement(IDataObject)]
struct FileList {
    bytes: Vec<u8>,
}

impl IDataObject_Impl for FileList_Impl {
    fn GetData(&self, format: *const FORMATETC) -> Result<STGMEDIUM> {
        self.QueryGetData(format).ok()?;
        Ok(STGMEDIUM {
            tymed: MEMORY,
            u: STGMEDIUM_0 {
                hGlobal: allocate(&self.bytes)?,
            },
            ..Default::default()
        })
    }

    fn QueryGetData(&self, requested: *const FORMATETC) -> HRESULT {
        let Some(f) = (unsafe { requested.as_ref() }) else {
            return DV_E_FORMATETC;
        };
        if f.cfFormat == CF_HDROP.0
            && f.dwAspect == DVASPECT_CONTENT.0
            && f.lindex == -1
            && f.tymed & MEMORY != 0
        {
            S_OK
        } else {
            DV_E_FORMATETC
        }
    }

    fn EnumFormatEtc(&self, direction: u32) -> Result<IEnumFORMATETC> {
        if direction != DATADIR_GET.0 as u32 {
            return Err(Error::from_hresult(E_NOTIMPL));
        }
        unsafe { SHCreateStdEnumFmtEtc(&[format()]) }
    }

    fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> Result<()> {
        Err(Error::from_hresult(E_NOTIMPL))
    }
    fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, output: *mut FORMATETC) -> HRESULT {
        if !output.is_null() {
            unsafe {
                output.write(FORMATETC::default());
            }
        }
        E_NOTIMPL
    }
    fn SetData(&self, _: *const FORMATETC, _: *const STGMEDIUM, _: BOOL) -> Result<()> {
        Err(Error::from_hresult(E_NOTIMPL))
    }
    fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<'_, IAdviseSink>) -> Result<u32> {
        Err(Error::from_hresult(OLE_E_ADVISENOTSUPPORTED))
    }
    fn DUnadvise(&self, _: u32) -> Result<()> {
        Err(Error::from_hresult(OLE_E_ADVISENOTSUPPORTED))
    }
    fn EnumDAdvise(&self) -> Result<IEnumSTATDATA> {
        Err(Error::from_hresult(OLE_E_ADVISENOTSUPPORTED))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unicode_multifolder_group_round_trips_as_ole_file_list() {
        let mut group: Vec<_> = (0..653)
            .map(|i| PathBuf::from(format!(r"D:\Экспорт\报告 {i}.md")))
            .collect();
        group.push(PathBuf::from(r"E:\🎵.ogg"));
        let data = object(&group);
        assert_eq!(read(&data), Ok(group.clone()));
        assert_eq!(read(&data), Ok(group));
        let bad = FORMATETC {
            lindex: 4,
            ..format()
        };
        assert_eq!(unsafe { data.QueryGetData(&bad) }, DV_E_FORMATETC);
    }

    #[test]
    fn rejects_truncated_and_malformed_file_lists() {
        let bytes = encode(&[r"D:\x".into(), r"E:\y".into()]);
        for i in 0..bytes.len() {
            assert!(decode(&bytes[..i]).is_err());
        }
        let mut bad = bytes.clone();
        bad[16] = 0;
        assert!(decode(&bad).is_err());
        bad = bytes;
        bad[..4].fill(0xff);
        assert!(decode(&bad).is_err());
    }
}
