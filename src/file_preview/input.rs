//! The keyboard thread sends only window identities and preview commands.
//! Explorer keeps native navigation and selection. No input text is retained.
use super::{DISMISS, FOLLOW, Shared, TOGGLE};
use crate::{keys::held, shell};
use std::{
    cell::{Cell, OnceCell},
    mem::size_of,
    sync::{
        Arc,
        atomic::Ordering::{Acquire, Release},
    },
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Target {
    pub frame: usize,
    pub view: usize,
    pub list: usize,
    pub desktop: bool,
    pid: u32,
}

fn list_class(name: &str) -> bool {
    matches!(name, "SysListView32" | "DirectUIHWND" | "SHELLDLL_DefView")
}

impl Target {
    /// Require the focused list and its exact Shell view, including the active
    /// Explorer tab. Text edit fields and menus must keep Space and Escape.
    pub fn focused() -> Option<Self> {
        unsafe {
            let frame = GetForegroundWindow();
            if frame.is_invalid() {
                return None;
            }
            let desktop = match shell::class(frame).as_str() {
                "CabinetWClass" => false,
                "Progman" | "WorkerW" => true,
                _ => return None,
            };
            let pid = shell::pid(frame);
            if pid == 0 || (desktop && pid != shell::pid(GetShellWindow())) {
                return None;
            }
            let mut info = GUITHREADINFO {
                cbSize: size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            GetGUIThreadInfo(0, &mut info).ok()?;
            if !info.hwndCapture.is_invalid()
                || !info.hwndMenuOwner.is_invalid()
                || (!info.hwndCaret.is_invalid() && info.flags.0 & GUI_CARETBLINKING.0 != 0)
                || (info.flags.0
                    & (GUI_INMENUMODE.0
                        | GUI_INMOVESIZE.0
                        | GUI_POPUPMENUMODE.0
                        | GUI_SYSTEMMENUMODE.0))
                    != 0
            {
                return None;
            }
            let list = info.hwndFocus;
            if list.is_invalid()
                || shell::pid(list) != pid
                || GetAncestor(list, GA_ROOT) != frame
                || !IsWindowVisible(list).as_bool()
                || !list_class(&shell::class(list))
            {
                return None;
            }
            let mut view = list;
            for _ in 0..10 {
                if view.is_invalid() || view == frame {
                    break;
                }
                if shell::class(view) == "SHELLDLL_DefView" && shell::pid(view) == pid {
                    return Some(Self {
                        frame: frame.0 as _,
                        view: view.0 as _,
                        list: list.0 as _,
                        desktop,
                        pid,
                    });
                }
                view = GetAncestor(view, GA_PARENT);
            }
            None
        }
    }
}

const SPACE: u32 = VK_SPACE.0 as u32;
const ESC: u32 = VK_ESCAPE.0 as u32;
const TYPE_AHEAD: Duration = Duration::from_millis(1200);
thread_local! {
    static CONTROLLER: OnceCell<Arc<Shared>> = const { OnceCell::new() };
    static TYPING: Cell<Option<(usize,Instant)>> = const { Cell::new(None) };
    // Balance only keys consumed when closing an already open preview.
    static TAKEN: Cell<u8> = const { Cell::new(0) };
    static SPACE_DOWN: Cell<bool> = const { Cell::new(false) };
}

fn typing_key(key: u32) -> bool {
    matches!(key,8 | 0x30..=0x39 | 0x41..=0x5a | 0x60..=0x6f | 0xba..=0xc0 | 0xdb..=0xdf | 0xe2 | 0xe5 | 0xe7)
}

fn guarded() -> bool {
    [1, 2, 4, 5, 6, 16, 17, 18, 91, 92].into_iter().any(held)
}

fn recent(view: usize, typing: Option<(usize, Instant)>, now: Instant) -> bool {
    typing.is_some_and(|(v, t)| v == view && now.saturating_duration_since(t) < TYPE_AHEAD)
}

fn dispatch(shared: &Shared, key: u32, down: bool) -> bool {
    let bit = match key {
        SPACE => 1,
        ESC => 2,
        _ => 0,
    };
    if bit != 0 && TAKEN.get() & bit != 0 {
        if !down {
            TAKEN.set(TAKEN.get() & !bit);
            if key == SPACE {
                SPACE_DOWN.set(false);
            }
        }
        return true;
    }
    if key == SPACE && SPACE_DOWN.replace(down) && down {
        return false;
    }
    if !down || !shared.running.load(Acquire) || !shared.ready.load(Acquire) {
        return false;
    }
    let view = shared.active.load(Acquire);
    let active = view != 0;
    if matches!(key, 0x21..=0x28) {
        TYPING.set(None);
        if active && !guarded() {
            shared.post(FOLLOW, 0, 0);
        }
        return false;
    }
    if typing_key(key) {
        if ![17, 18, 91, 92].into_iter().any(held)
            && let Some(target) = Target::focused()
        {
            TYPING.set(Some((target.view, Instant::now())));
            if active {
                shared.post(DISMISS, 0, 0);
            }
        }
        return false;
    }
    if bit == 0 || (key == ESC && !active) || guarded() {
        return false;
    }
    let Some(target) = Target::focused() else {
        return false;
    };
    if active {
        if shared.post(DISMISS, 0, 0) && target.view == view {
            TAKEN.set(TAKEN.get() | bit);
            return true;
        }
    } else if key == SPACE {
        let now = Instant::now();
        if recent(target.view, TYPING.get(), now) {
            TYPING.set(Some((target.view, now)));
        } else {
            // Let the first Space through so Explorer can select a focused
            // item. Selection is queried after the key has reached its owner.
            shared.post(TOGGLE, target.frame, target.view as isize);
        }
    }
    false
}

unsafe extern "system" fn filter(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == 0 && l.0 != 0 {
            let event = &*(l.0 as *const KBDLLHOOKSTRUCT);
            if !event.flags.contains(LLKHF_LOWER_IL_INJECTED)
                && CONTROLLER.with(|slot| {
                    slot.get().is_some_and(|s| {
                        dispatch(
                            s,
                            event.vkCode,
                            matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN),
                        )
                    })
                })
            {
                return LRESULT(1);
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}

pub(super) fn listen(shared: Arc<Shared>) {
    unsafe {
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        shared.listener.store(GetCurrentThreadId(), Release);
        let _ = CONTROLLER.with(|slot| slot.set(shared.clone()));
        let module = GetModuleHandleW(None).ok().map(|h| HINSTANCE(h.0));
        if let Ok(hook) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(filter), module, 0) {
            shared.ready.store(true, Release);
            while shared.running.load(Acquire) && GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                DispatchMessageW(&msg);
            }
            shared.ready.store(false, Release);
            let _ = UnhookWindowsHookEx(hook);
        }
        shared.listener.store(0, Release);
        shared.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ignores_edits_and_non_file_controls() {
        for name in [
            "Edit",
            "ComboBox",
            "RichEditD2DPT",
            "SysTreeView32",
            "Microsoft.UI.Content.DesktopChildSiteBridge",
            "Chrome_WidgetWin_1",
        ] {
            assert!(!list_class(name));
        }
        assert!(list_class("SysListView32") && list_class("DirectUIHWND"));
    }
    #[test]
    fn multi_word_typeahead_is_local_to_this_view() {
        let now = Instant::now();
        assert!(recent(
            17,
            Some((17, now)),
            now + Duration::from_millis(950)
        ));
        assert!(!recent(17, Some((17, now)), now + TYPE_AHEAD));
        assert!(!recent(18, Some((17, now)), now));
        assert!(typing_key(0x41) && typing_key(0xe5));
        assert!(!typing_key(SPACE) && !typing_key(ESC));
    }
}
