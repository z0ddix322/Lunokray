//! Resolve an icon on Explorer's own list. Use its client and child ID
//! directly, with no global point lookup, focus change or path lookup.
use super::{list_client, list_result};
use windows::{
    Win32::{
        Foundation::{HWND, POINT},
        System::{
            Com::IDispatch,
            Variant::{VARIANT, VT_DISPATCH, VT_I4},
        },
        UI::{Accessibility::*, WindowsAndMessaging::*},
    },
    core::Interface,
};

pub(super) enum Target {
    Background,
    Item(Icon),
    OtherChild,
}

pub(super) struct Icon {
    owner: IAccessible,
    child: i32,
}
fn signed(value: &VARIANT) -> Option<i32> {
    (value.vt() == VT_I4)
        .then(|| i32::try_from(value).ok())
        .flatten()
}
fn selected_state(role: i32, state: u32) -> Option<bool> {
    if role != ROLE_SYSTEM_LISTITEM as i32
        || state & (STATE_SYSTEM_SELECTABLE | STATE_SYSTEM_SELECTED) == 0
    {
        return None;
    }
    Some(state & STATE_SYSTEM_SELECTED != 0)
}
// Explorer's Details view exposes the file name as a text child of the
// selectable row. A real editor, checkbox or column heading is independent.
fn row_part(role: u32, state: u32) -> bool {
    match role {
        ROLE_SYSTEM_TEXT => state & STATE_SYSTEM_FOCUSED == 0 || state & STATE_SYSTEM_READONLY != 0,
        ROLE_SYSTEM_GRAPHIC | ROLE_SYSTEM_STATICTEXT | ROLE_SYSTEM_CELL => true,
        _ => false,
    }
}
impl Icon {
    fn from_variant(list: IAccessible, hit: &VARIANT) -> Option<Self> {
        let mut icon = match hit.vt() {
            VT_I4 => {
                let child = signed(hit)?;
                if child <= 0 {
                    return None;
                }
                Self { owner: list, child }
            }
            VT_DISPATCH => {
                let owner = IDispatch::try_from(hit).ok()?.cast::<IAccessible>().ok()?;
                Self {
                    owner,
                    child: CHILDID_SELF as i32,
                }
            }
            _ => return None,
        };
        // Start on the verified list itself, never on a global UIA hit.
        // Stop as soon as the ancestor is not a part of an item.
        for _ in 0..4 {
            let (role, state) = icon.role_and_state()?;
            if selected_state(role, state).is_some() {
                return Some(icon);
            }
            if !row_part(role as u32, state) {
                return None;
            }
            if icon.child == CHILDID_SELF as i32 {
                icon.owner = unsafe { icon.owner.accParent() }.ok()?.cast().ok()?;
            }
            icon.child = CHILDID_SELF as i32;
        }
        None
    }
    fn role_and_state(&self) -> Option<(i32, u32)> {
        let id = VARIANT::from(self.child);
        unsafe {
            let role = signed(&self.owner.get_accRole(&id).ok()?)?;
            let state = signed(&self.owner.get_accState(&id).ok()?)?;
            Some((role, state as u32))
        }
    }
    pub(super) fn selected(&self) -> Option<bool> {
        let (role, state) = self.role_and_state()?;
        selected_state(role, state)
    }
    /// Right-clicking an existing member must preserve the whole selection.
    /// Recheck the request before changing anything and never retry a write.
    pub fn select(&self, current: impl Fn() -> bool) -> Option<()> {
        if !self.selected()? {
            if !current() {
                return None;
            }
            unsafe {
                self.owner
                    .accSelect(SELFLAG_TAKESELECTION as i32, &VARIANT::from(self.child))
                    .ok()?;
            }
        }
        (current() && self.selected()?).then_some(())
    }
}

pub(super) fn detect(hwnd: HWND, point: POINT) -> Option<Target> {
    let list = list_client(hwnd)?;
    let (role, hit) = unsafe {
        let role = list.get_accRole(&VARIANT::from(CHILDID_SELF as i32)).ok()?;
        let hit = list.accHitTest(point.x, point.y).ok()?;
        (role, hit)
    };
    if list_result(&role, &hit)? {
        return Some(Target::Background);
    }
    Some(Icon::from_variant(list, &hit).map_or(Target::OtherChild, Target::Item))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_label_or_icon_can_resolve_to_a_parent_row() {
        assert!(row_part(ROLE_SYSTEM_TEXT, 0));
        assert!(row_part(
            ROLE_SYSTEM_TEXT,
            STATE_SYSTEM_READONLY | STATE_SYSTEM_FOCUSED
        ));
        assert!(!row_part(ROLE_SYSTEM_TEXT, STATE_SYSTEM_FOCUSED));
        assert!(row_part(ROLE_SYSTEM_GRAPHIC, 0));
        for role in [
            ROLE_SYSTEM_LIST,
            ROLE_SYSTEM_COLUMNHEADER,
            ROLE_SYSTEM_SPLITBUTTON,
            ROLE_SYSTEM_CHECKBUTTON,
            ROLE_SYSTEM_PUSHBUTTON,
        ] {
            assert!(!row_part(role, 0))
        }
    }
    #[test]
    fn only_a_selectable_list_item_can_change_selection() {
        let item = ROLE_SYSTEM_LISTITEM as i32;
        assert_eq!(selected_state(item, STATE_SYSTEM_SELECTABLE), Some(false));
        assert_eq!(
            selected_state(item, STATE_SYSTEM_SELECTABLE | STATE_SYSTEM_SELECTED),
            Some(true)
        );
        assert_eq!(selected_state(item, 0), None);
        assert_eq!(
            selected_state(ROLE_SYSTEM_LIST as i32, STATE_SYSTEM_SELECTABLE),
            None
        );
        assert_eq!(
            selected_state(ROLE_SYSTEM_TEXT as i32, STATE_SYSTEM_SELECTED),
            None
        );
    }
}
