//! OLE receiver for the shelf window and source for outgoing drags.
//! Dragging never touches the clipboard and advertises only COPY.
use super::{Inner, Shared, Shelf, model::Notice, payload};
use std::{
    path::PathBuf,
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, Ordering},
    },
};
use windows::{
    Win32::{
        Foundation::{
            DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, E_POINTER, HWND,
            POINTL, S_OK,
        },
        System::{
            Com::IDataObject,
            Ole::{
                DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, DoDragDrop, IDropSource,
                IDropSource_Impl, IDropTarget, IDropTarget_Impl, OleInitialize, OleUninitialize,
                RegisterDragDrop, RevokeDragDrop,
            },
            SystemServices::{MK_LBUTTON, MK_RBUTTON, MODIFIERKEYS_FLAGS},
        },
    },
    core::{BOOL, Error, HRESULT, Ref, Result, implement},
};

pub(super) struct DropZone {
    hwnd: HWND,
    hovered: Arc<AtomicBool>,
}

impl DropZone {
    pub(super) fn attach(hwnd: HWND, owner: Weak<Inner>) -> Option<Self> {
        unsafe { OleInitialize(None) }.ok()?;
        let hovered = Arc::new(AtomicBool::new(false));
        let target: IDropTarget = Receiver {
            owner,
            hovered: hovered.clone(),
            supported: AtomicBool::new(false),
        }
        .into();
        if unsafe { RegisterDragDrop(hwnd, &target) }.is_err() {
            drop(target);
            unsafe { OleUninitialize() };
            return None;
        }
        Some(Self { hwnd, hovered })
    }

    pub fn hovered(&self) -> bool {
        self.hovered.load(Ordering::Acquire)
    }
}

impl Drop for DropZone {
    fn drop(&mut self) {
        unsafe {
            let _ = RevokeDragDrop(self.hwnd);
            OleUninitialize();
        }
    }
}

fn accept(mask: DROPEFFECT) -> DROPEFFECT {
    if mask.contains(DROPEFFECT_COPY) {
        DROPEFFECT_COPY
    } else {
        DROPEFFECT_NONE
    }
}

#[implement(IDropTarget)]
struct Receiver {
    owner: Weak<Inner>,
    supported: AtomicBool,
    hovered: Arc<AtomicBool>,
}

impl Receiver {
    fn feedback(&self, effect: *mut DROPEFFECT) -> Result<()> {
        let mask = unsafe { effect.as_mut() }.ok_or_else(|| Error::from_hresult(E_POINTER))?;
        *mask = if self.supported.load(Ordering::Acquire) {
            accept(*mask)
        } else {
            DROPEFFECT_NONE
        };
        self.hovered
            .store(*mask != DROPEFFECT_NONE, Ordering::Release);
        Ok(())
    }
}

impl IDropTarget_Impl for Receiver_Impl {
    fn DragEnter(
        &self,
        data: Ref<'_, IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        _: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        // Query format only: no data rendering, file access or model locks on hover.
        let supported = self
            .owner
            .upgrade()
            .is_some_and(|inner| !inner.state.dragging.load(Ordering::Acquire))
            && data
                .as_ref()
                .is_some_and(|object| unsafe { object.QueryGetData(&payload::format()) }.is_ok());
        self.supported.store(supported, Ordering::Release);
        self.feedback(effect)
    }

    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.feedback(effect)
    }

    fn DragLeave(&self) -> Result<()> {
        self.hovered.store(false, Ordering::Release);
        self.supported.store(false, Ordering::Release);
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<'_, IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        _: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let mask = unsafe { effect.as_mut() }.ok_or_else(|| Error::from_hresult(E_POINTER))?;
        let offered = accept(*mask);
        *mask = DROPEFFECT_NONE;
        self.hovered.store(false, Ordering::Release);
        let supported = self.supported.swap(false, Ordering::AcqRel);
        if !supported || offered == DROPEFFECT_NONE {
            return Ok(());
        }
        let Some(inner) = self.owner.upgrade() else {
            return Ok(());
        };
        if inner.state.dragging.load(Ordering::Acquire) {
            return Ok(());
        }
        let shelf = Shelf(inner);
        let paths = data
            .as_ref()
            .ok_or(Notice::Unsupported)
            .and_then(payload::read);
        if shelf.receive(paths) {
            *mask = offered;
        }
        Ok(())
    }
}

#[implement(IDropSource)]
struct Source {}

impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        if escape.as_bool() || keys.contains(MK_RBUTTON) {
            DRAGDROP_S_CANCEL
        } else if !keys.contains(MK_LBUTTON) {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }

    fn GiveFeedback(&self, _: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

pub(super) fn drag(state: &Shared, paths: &[PathBuf]) {
    if paths.is_empty() {
        return;
    }
    let data = payload::object(paths);
    let source: IDropSource = Source {}.into();
    let mut effect = DROPEFFECT_NONE;
    state.dragging.store(true, Ordering::Release);
    // Keep references even on successful copy. A cancelled operation changes
    // neither the original files nor the shelf.
    unsafe {
        let _ = DoDragDrop(&data, &source, DROPEFFECT_COPY, &mut effect);
    }
    state.dragging.store(false, Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Ole::{DROPEFFECT_LINK, DROPEFFECT_MOVE};

    #[test]
    fn sources_are_never_told_to_delete_a_path() {
        assert_eq!(accept(DROPEFFECT_MOVE), DROPEFFECT_NONE);
        assert_eq!(accept(DROPEFFECT_COPY | DROPEFFECT_MOVE), DROPEFFECT_COPY);
        assert_eq!(accept(DROPEFFECT_MOVE | DROPEFFECT_LINK), DROPEFFECT_NONE);
        assert_eq!(accept(DROPEFFECT_COPY | DROPEFFECT_LINK), DROPEFFECT_COPY);
    }

    #[test]
    fn in_process_ole_drag_only_commits_on_drop() {
        let shelf = Shelf::new();
        let hovered = Arc::new(AtomicBool::new(false));
        let target: IDropTarget = Receiver {
            owner: Arc::downgrade(&shelf.0),
            hovered: hovered.clone(),
            supported: AtomicBool::new(false),
        }
        .into();
        let group: Vec<_> = (0..653)
            .map(|i| PathBuf::from(format!(r"D:\test\item {i}")))
            .collect();
        let data = payload::object(&group);
        let point = POINTL::default();
        let mut effect = DROPEFFECT_MOVE | DROPEFFECT_COPY;
        unsafe {
            target
                .DragEnter(&data, MK_LBUTTON, point, &mut effect)
                .unwrap();
            assert!(hovered.load(Ordering::Acquire));
            assert_eq!(effect, DROPEFFECT_COPY);
            target.DragOver(MK_LBUTTON, point, &mut effect).unwrap();
            assert_eq!(shelf.len(), 0);
            target.DragLeave().unwrap();
            assert!(!hovered.load(Ordering::Acquire));
            target
                .Drop(&data, MODIFIERKEYS_FLAGS(0), point, &mut effect)
                .unwrap();
            assert_eq!(effect, DROPEFFECT_NONE);
            assert_eq!(shelf.len(), 0);
            effect = DROPEFFECT_COPY;
            target
                .DragEnter(&data, MK_LBUTTON, point, &mut effect)
                .unwrap();
            target
                .Drop(&data, MODIFIERKEYS_FLAGS(0), point, &mut effect)
                .unwrap();
        }
        assert_eq!(effect, DROPEFFECT_COPY);
        assert_eq!(shelf.len(), 653);
        assert!(!hovered.load(Ordering::Acquire));
        assert!(!shelf.is_visible());
    }

    #[test]
    fn drag_source_cancels_only_on_escape_or_secondary_button() {
        let source: IDropSource = Source {}.into();
        unsafe {
            assert_eq!(source.QueryContinueDrag(false, MK_LBUTTON), S_OK);
            assert_eq!(
                source.QueryContinueDrag(true, MK_LBUTTON),
                DRAGDROP_S_CANCEL
            );
            assert_eq!(
                source.QueryContinueDrag(false, MK_RBUTTON | MK_LBUTTON),
                DRAGDROP_S_CANCEL
            );
            assert_eq!(
                source.QueryContinueDrag(false, MODIFIERKEYS_FLAGS(0)),
                DRAGDROP_S_DROP
            );
        }
    }
}
