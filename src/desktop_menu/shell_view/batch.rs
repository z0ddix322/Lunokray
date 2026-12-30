//! Bulk identity check for large selections on the menu's STA.
//! The Shell supplies an in-memory data object. No clipboard access or paths.
use std::mem::size_of;
use windows::Win32::{
    Foundation::HGLOBAL,
    System::{
        Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, TYMED_HGLOBAL},
        DataExchange::RegisterClipboardFormatW,
        Memory::{GlobalLock, GlobalSize, GlobalUnlock},
        Ole::ReleaseStgMedium,
    },
    UI::Shell::{BHID_DataObject, CFSTR_SHELLIDLIST, IShellItemArray},
};

const MAX_BYTES: usize = 64 * 1024 * 1024;

struct Medium(STGMEDIUM);
impl Drop for Medium {
    fn drop(&mut self) {
        unsafe { ReleaseStgMedium(&mut self.0) };
    }
}

struct Lock(HGLOBAL);
impl Drop for Lock {
    fn drop(&mut self) {
        let _ = unsafe { GlobalUnlock(self.0) };
    }
}

fn word(bytes: &[u8], pos: usize) -> Option<usize> {
    Some(u32::from_le_bytes(bytes.get(pos..pos.checked_add(4)?)?.try_into().ok()?) as usize)
}

// CIDA holds one parent followed by relative item ID lists. Compare the IDs,
// including every terminator, but not allocation slack or alignment padding.
fn identity(bytes: &[u8], count: u32) -> Option<Vec<u8>> {
    if count == 0 || bytes.len() > MAX_BYTES || word(bytes, 0)? != count as usize {
        return None;
    }
    let entries = (count as usize).checked_add(1)?;
    let table = entries.checked_add(1)?.checked_mul(size_of::<u32>())?;
    if table > bytes.len() {
        return None;
    }
    let mut ids = Vec::new();
    ids.try_reserve_exact(bytes.len() - table).ok()?;
    let mut previous_end = table;
    for index in 0..entries {
        let start = word(bytes, 4 * (index + 1))?;
        if start < previous_end {
            return None;
        }
        let mut pos = start;
        loop {
            let tail = bytes.get(pos..)?;
            let len = u16::from_le_bytes(tail.get(..2)?.try_into().ok()?) as usize;
            if len == 0 {
                if index > 0 && pos == start {
                    return None;
                }
                previous_end = pos + 2;
                ids.extend_from_slice(&bytes[start..previous_end]);
                break;
            }
            if len < 2 || len > tail.len() {
                return None;
            }
            pos += len;
        }
    }
    Some(ids)
}

fn snapshot(items: &IShellItemArray, count: u32) -> Option<Vec<u8>> {
    unsafe {
        let object: IDataObject = items.BindToHandler(None, &BHID_DataObject).ok()?;
        let cf = RegisterClipboardFormatW(CFSTR_SHELLIDLIST);
        if cf == 0 {
            return None;
        }
        let fmt = FORMATETC {
            cfFormat: u16::try_from(cf).ok()?,
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
            ..Default::default()
        };
        let data = Medium(object.GetData(&fmt).ok()?);
        if data.0.tymed != fmt.tymed {
            return None;
        }
        let h = data.0.u.hGlobal;
        let size = GlobalSize(h);
        if !(12..=MAX_BYTES).contains(&size) {
            return None;
        }
        let ptr = GlobalLock(h).cast::<u8>();
        if ptr.is_null() {
            return None;
        }
        let _lock = Lock(h);
        // Keep both the medium and its lock alive through the bounded read.
        identity(std::slice::from_raw_parts(ptr, size), count)
    }
}

pub(super) fn same(a: &IShellItemArray, b: &IShellItemArray, count: u32) -> Option<bool> {
    Some(snapshot(a, count)? == snapshot(b, count)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(count: u32) -> Vec<u8> {
        let table = 4 * (count + 2);
        let mut data = count.to_le_bytes().to_vec();
        for i in 0..=count {
            data.extend((table + i * 8).to_le_bytes());
        }
        for i in 0..=count {
            data.extend([6, 0]);
            data.extend(i.to_le_bytes());
            data.extend([0, 0]);
        }
        data
    }

    #[test]
    fn large_groups_compare_parent_and_last_item_and_ignore_padding() {
        let mut group = fixture(653);
        let original = identity(&group, 653).unwrap();
        group.extend([21, 33, 99]);
        assert_eq!(identity(&group, 653).unwrap(), original);
        let end = group.len();
        group[end - 6] ^= 1;
        assert_ne!(identity(&group, 653).unwrap(), original);
        let mut changed_parent = fixture(653);
        changed_parent[4 * 655 + 2] ^= 1;
        assert_ne!(identity(&changed_parent, 653).unwrap(), original);
        assert!(identity(&group, 654).is_none());
    }

    #[test]
    fn reject_incomplete_ids_and_bad_offsets() {
        let sample = fixture(2);
        for size in 0..sample.len() {
            assert!(identity(&sample[..size], 2).is_none());
        }
        for offset in [0u32, 4, 16, 20, u32::MAX] {
            let mut bad = sample.clone();
            bad[8..12].copy_from_slice(&offset.to_le_bytes());
            assert!(identity(&bad, 2).is_none());
        }
        for len in [0u16, 1, 200] {
            let mut bad = sample.clone();
            bad[24..26].copy_from_slice(&len.to_le_bytes());
            assert!(identity(&bad, 2).is_none());
        }
        assert!(identity(&u32::MAX.to_le_bytes(), u32::MAX).is_none());
        assert!(identity(&fixture(0), 0).is_none());
    }
}
