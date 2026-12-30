//! Resolve paths only after an explicit "Add to shelf". All Shell objects stay
//! on the menu's STA. The hook, selection and system clipboard are untouched.
use super::{BATCH_THRESHOLD, Plan, Target};
use crate::{
    desktop_menu::Gesture,
    shelf::{MAX_ITEMS, MAX_UNITS, Shelf, drop_paths, shell_path},
};
use std::path::PathBuf;
use windows::Win32::{
    Foundation::{POINT, RECT},
    System::Com::IDataObject,
    UI::Shell::{BHID_DataObject, IShellItemArray},
};

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Problem {
    Stale,
    Unsupported,
    Capacity,
}

type Paths = Result<Vec<PathBuf>, Problem>;

fn collect(
    count: u32,
    active: impl Fn() -> bool,
    bulk: impl FnOnce() -> Option<Vec<PathBuf>>,
    mut one: impl FnMut(u32) -> Option<(PathBuf, usize)>,
) -> Paths {
    if count == 0 || !active() {
        return Err(Problem::Stale);
    }
    if count as usize > MAX_ITEMS {
        return Err(Problem::Capacity);
    }
    // A provider can omit some items from its file-drop format. In that case
    // discard the entire response and ask for every path in selection order.
    if count >= BATCH_THRESHOLD
        && let Some(paths) = bulk()
        && paths.len() == count as usize
    {
        return Ok(paths);
    }
    let mut paths = Vec::new();
    paths
        .try_reserve_exact(count as usize)
        .map_err(|_| Problem::Capacity)?;
    let mut remaining = MAX_UNITS;
    for i in 0..count {
        if !active() {
            return Err(Problem::Stale);
        }
        let (path, units) = one(i).ok_or(Problem::Unsupported)?;
        remaining = remaining.checked_sub(units).ok_or(Problem::Capacity)?;
        paths.push(path);
    }
    Ok(paths)
}

pub(super) fn read(items: &IShellItemArray, expected: u32, active: impl Fn() -> bool) -> Paths {
    if unsafe { items.GetCount() }.ok() != Some(expected) {
        return Err(Problem::Stale);
    }
    collect(
        expected,
        active,
        || {
            // This data object is bound directly to the captured selection.
            let data: IDataObject = unsafe { items.BindToHandler(None, &BHID_DataObject) }.ok()?;
            drop_paths(&data)
        },
        |i| {
            let item = unsafe { items.GetItemAt(i) }.ok()?;
            shell_path(&item)
        },
    )
}

impl Plan {
    pub(super) fn put_on_shelf(&self, shelf: &Shelf, gesture: &Gesture, point: POINT) {
        let (Target::Selected(selected), Some(items)) = (self.target, &self.selection) else {
            return;
        };
        let result = read(items, selected.count, || gesture.active());
        // A slow Shell provider can outlive the originating tab or selection.
        if !gesture.active() {
            return;
        }
        if self.unchanged().is_none() || !gesture.active() {
            return;
        }
        match result {
            Ok(paths) => {
                shelf.add(paths);
            }
            Err(Problem::Stale) => return,
            Err(Problem::Capacity) => shelf.reject_capacity(),
            Err(Problem::Unsupported) => shelf.reject_unsupported(),
        }
        // The shelf also displays the reason when a whole group is rejected.
        // A cancelled drag can end on a different monitor than the source.
        shelf.show(RECT {
            left: point.x,
            top: point.y,
            right: point.x.saturating_add(1),
            bottom: point.y.saturating_add(1),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        cell::Cell,
        ffi::OsString,
        os::windows::ffi::{OsStrExt, OsStringExt},
    };

    fn sample(i: u32) -> (PathBuf, usize) {
        let path = PathBuf::from(format!(r"D:\Выборка\项目 {i}.txt"));
        let units = path.as_os_str().encode_wide().count() + 1;
        (path, units)
    }

    #[test]
    fn single_shortcut_preserves_native_name_and_skips_bulk_read() {
        let wide: Vec<u16> = r"C:\personal\"
            .encode_utf16()
            .chain([0xd800])
            .chain(".lnk".encode_utf16())
            .collect();
        let path = PathBuf::from(OsString::from_wide(&wide));
        let paths = collect(
            1,
            || true,
            || panic!("unexpected batch read"),
            |index| {
                assert_eq!(index, 0);
                Some((path.clone(), wide.len() + 1))
            },
        )
        .unwrap();
        assert_eq!(paths, [path]);
    }

    #[test]
    fn large_selection_uses_one_transfer_or_retries_every_member() {
        let expected: Vec<_> = (0..653).map(|i| sample(i).0).collect();
        let fast = collect(
            653,
            || true,
            || Some(expected.clone()),
            |_| panic!("unexpected item read"),
        );
        assert_eq!(fast.unwrap(), expected);
        let retry = collect(
            653,
            || true,
            || Some(expected[1..].to_vec()),
            |i| Some(sample(i)),
        );
        assert_eq!(retry.unwrap(), expected);
        let shelf = Shelf::default();
        assert!(shelf.add(expected));
        assert_eq!(shelf.len(), 653);
    }

    #[test]
    fn never_returns_a_prefix_or_queries_an_oversized_group() {
        assert_eq!(
            collect(653, || true, || None, |i| (i != 652).then(|| sample(i))),
            Err(Problem::Unsupported)
        );
        assert_eq!(
            collect(MAX_ITEMS as u32 + 1, || true, || panic!(), |_| panic!()),
            Err(Problem::Capacity)
        );
        assert_eq!(
            collect(2, || true, || panic!(), |i| Some((sample(i).0, MAX_UNITS))),
            Err(Problem::Capacity)
        );
        let live = Cell::new(true);
        assert_eq!(
            collect(
                653,
                || live.get(),
                || None,
                |i| {
                    assert_eq!(i, 0);
                    live.set(false);
                    Some(sample(i))
                }
            ),
            Err(Problem::Stale)
        );
    }
}
