//! Handle a Win tap and the taskbar's Win chords on a dedicated message thread.
//! Other navigation keys are interpreted locally, only by a focused taskbar.
use crate::shell;
use std::{
    mem::size_of,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::*},
    },
    thread::{self, JoinHandle},
};
use windows::Win32::{
    Foundation::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

static WINDOW: AtomicUsize = AtomicUsize::new(0);
static PENDING: AtomicU32 = AtomicU32::new(0);
static MENU_CHORD: AtomicBool = AtomicBool::new(false);

// Keep the normal balanced Win release, but do not launch over a Shell menu.
pub(crate) fn context_chord() {
    if matches!(PENDING.load(Acquire), 91 | 92) {
        MENU_CHORD.store(true, Release);
    }
}
static FOCUSED: AtomicBool = AtomicBool::new(false);
static CLAIMED: AtomicU32 = AtomicU32::new(0);
const TAG: usize = 0x4f524232;
const RECONFIGURE: u32 = WM_APP + 66;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SlotAction {
    Open,
    New,
    Last,
    Admin,
    Menu,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Taskbar {
    /// Zero-based index in the current visual order, including 0 as the tenth key.
    Slot(usize, SlotAction),
    Cycle(i32),
    Tray,
}

// Keep our WM_HOTKEY ids separate from the registered panel hotkeys (1..=10).
// The lower byte identifies the virtual key, the next nibble the exact modifiers.
const TASKBAR_ID: usize = 0x4000;
const ALT: u32 = MOD_ALT.0;
const CTRL: u32 = MOD_CONTROL.0;
const SHIFT: u32 = MOD_SHIFT.0;
const WIN: u32 = MOD_WIN.0;
const CTRL_SHIFT: u32 = CTRL | SHIFT;

pub fn taskbar(id: usize) -> Option<Taskbar> {
    if (id & !0x7ff) != (TASKBAR_ID | ((WIN as usize) << 8)) {
        return None;
    }
    let modifiers = (id >> 8) as u32 & (ALT | CTRL | SHIFT);
    match (id as u8, modifiers) {
        (b'T', 0) => Some(Taskbar::Cycle(1)),
        (b'T', SHIFT) => Some(Taskbar::Cycle(-1)),
        (b'B', 0) => Some(Taskbar::Tray),
        (key @ b'0'..=b'9', m) => {
            let action = match m {
                0 => SlotAction::Open,
                SHIFT => SlotAction::New,
                CTRL => SlotAction::Last,
                CTRL_SHIFT => SlotAction::Admin,
                ALT => SlotAction::Menu,
                _ => return None,
            };
            let index = if key == b'0' {
                9
            } else {
                (key - b'1') as usize
            };
            Some(Taskbar::Slot(index, action))
        }
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Nav {
    Step(i32),
    Edge(bool),
    Area(i32),
    Move(i32),
    Select(SlotAction),
    Preview,
    Cancel,
    Settings,
}

/// Called only on keydown in the focused dock or notification area.
pub fn navigation(k: u32, ctrl: bool, shift: bool, alt: bool, win: bool) -> Option<Nav> {
    let direction = |reverse| if reverse { -1 } else { 1 };
    match (win, ctrl, shift, alt, k) {
        (true, false, false, true, 13) => Some(Nav::Settings),
        (false, false, true, true, 37..=40) => Some(Nav::Move(direction(k <= 38))),
        (false, false, false, false, 37 | 39) => Some(Nav::Step(direction(k == 37))),
        (false, false, false, false, 38 | 40) => Some(Nav::Preview),
        (false, false, false, false, 35 | 36) => Some(Nav::Edge(k == 35)),
        (false, false, _, false, 9) => Some(Nav::Area(direction(shift))),
        (false, false, false, false, 27) => Some(Nav::Cancel),
        (false, false, true, false, 121) | (false, false, false, false, 93) => {
            Some(Nav::Select(SlotAction::Menu))
        }
        (false, _, _, false, 13 | 32) => Some(Nav::Select(match (ctrl, shift) {
            (true, true) => SlotAction::Admin,
            (true, false) => SlotAction::Last,
            (false, true) => SlotAction::New,
            (false, false) => SlotAction::Open,
        })),
        _ => None,
    }
}

pub fn held(vk: i32) -> bool {
    unsafe { GetAsyncKeyState(vk) < 0 }
}
// A pressed mouse button is part of a drag, not a keyboard chord. Treat both
// Win keys identically even if the drag begins or ends between down and up.
fn win_modifiers(key: u32, pressed: impl Fn(i32) -> bool) -> bool {
    let opposite = if key == 91 { 92 } else { 91 };
    [16, 17, 18, opposite].into_iter().any(pressed)
}
pub(crate) fn mouse_pressed() -> bool {
    held(1) || held(2)
}
fn gesture(pending: &AtomicU32, key: u32, down: bool, other: bool) -> bool {
    if key != 91 && key != 92 {
        if down {
            pending.store(0, Relaxed)
        }
        return false;
    }
    if down {
        pending.store(if other { 0 } else { key }, Relaxed);
        false
    } else {
        pending.swap(0, Relaxed) == key && !other
    }
}
/// Run a single shell gesture selected explicitly from a taskbar button.
pub(crate) fn shell_button(key: u16) -> bool {
    if !matches!(key, 0x09 | 0x57 | 0x53 | 0x4e | 0x41 | 0x55)
        || [16, 17, 18, 91, 92, key as i32].iter().any(|k| held(*k))
    {
        return false;
    }
    let keys = [input(0x5b, 1), input(key, 0), input(key, 2), input(0x5b, 3)];
    unsafe {
        let sent = SendInput(&keys, size_of::<INPUT>() as i32);
        if (1..=3).contains(&sent) {
            let restore = if sent == 2 { &keys[2..] } else { &keys[3..] };
            let _ = SendInput(restore, size_of::<INPUT>() as i32);
        }
        sent == 4
    }
}
fn input(key: u16, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(key),
                dwFlags: KEYBD_EVENT_FLAGS(flags),
                dwExtraInfo: TAG,
                ..Default::default()
            },
        },
    }
}
fn taskbar_key(
    key: u32,
    down: bool,
    claimed: &AtomicU32,
    win: impl FnOnce() -> bool,
    send: impl FnOnce(u32) -> bool,
) -> bool {
    // Nothing outside this small set enters the taskbar shortcut handler.
    let bit = match key {
        48..=57 => 1 << (key - 48),
        66 => 1 << 10,
        84 => 1 << 11,
        _ => return false,
    };
    if !down {
        return claimed.fetch_and(!bit, Relaxed) & bit != 0;
    }
    if !win() {
        // A secure desktop switch (e.g. UAC) can hide a key-up. Never lose
        // the next ordinary digit or letter if that happens.
        claimed.fetch_and(!bit, Relaxed);
        return false;
    }
    if claimed.load(Relaxed) & bit != 0 {
        return true; // No repeated launches or UAC prompts from a held key.
    }
    if !send(key) {
        return false;
    }
    claimed.fetch_or(bit, Relaxed);
    true
}

fn shortcut_id(key: u32, mods: u32, focused: bool) -> Option<usize> {
    let id = TASKBAR_ID | ((mods as usize) << 8) | key as usize;
    match taskbar(id)? {
        // Recent Snipping Tool versions also use Win+Shift+T for OCR.
        // Respect that binding until the user has entered taskbar navigation.
        Taskbar::Cycle(-1) if !focused => None,
        _ => Some(id),
    }
}

fn post_shortcut(hwnd: HWND, key: u32) -> bool {
    if hwnd.is_invalid() || held(key as i32) {
        return false;
    }
    let mut mods = WIN;
    for (vk, flag) in [(16, SHIFT), (17, CTRL), (18, ALT)] {
        if held(vk) {
            mods |= flag;
        }
    }
    let Some(id) = shortcut_id(key, mods, FOCUSED.load(Acquire)) else {
        return false;
    };
    unsafe {
        // The shell saw Win go down. Mask a standalone release without
        // releasing the user's modifier: Win+T, T, E must still open Explorer.
        let neutral = [input(0xe8, 0), input(0xe8, 2)];
        if SendInput(&neutral, size_of::<INPUT>() as i32) != 2 {
            return false;
        }
        let details = LPARAM(((key << 16) | mods) as isize);
        PostMessageW(Some(hwnd), WM_HOTKEY, WPARAM(id), details).is_ok()
    }
}

unsafe extern "system" fn filter(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == 0 && l.0 != 0 {
            let e = &*(l.0 as *const KBDLLHOOKSTRUCT);
            if e.dwExtraInfo != TAG && WINDOW.load(Acquire) != 0 {
                let down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                let windows_key = matches!(e.vkCode, 91 | 92);
                if windows_key && down && !held(e.vkCode as i32) {
                    CLAIMED.store(0, Relaxed);
                    MENU_CHORD.store(false, Release);
                }
                let modified = windows_key && win_modifiers(e.vkCode, held);
                if gesture(&PENDING, e.vkCode, down, modified) {
                    let h = HWND(WINDOW.load(Acquire) as _);
                    // Balance the original modifier down. A neutral unassigned VK suppresses the system menu.
                    if !h.is_invalid()
                        && SendInput(
                            &[input(0xe8, 0), input(0xe8, 2), input(e.vkCode as u16, 3)],
                            size_of::<INPUT>() as i32,
                        ) == 3
                    {
                        if MENU_CHORD.swap(false, AcqRel) {
                            return LRESULT(1);
                        }
                        let drag = usize::from(mouse_pressed());
                        let _ = PostMessageW(Some(h), shell::OPEN_WIN, WPARAM(drag), LPARAM(0));
                        return LRESULT(1);
                    }
                }
                if !e.flags.contains(LLKHF_LOWER_IL_INJECTED)
                    && taskbar_key(
                        e.vkCode,
                        down,
                        &CLAIMED,
                        || held(91) || held(92),
                        |key| post_shortcut(HWND(WINDOW.load(Acquire) as _), key),
                    )
                {
                    return LRESULT(1);
                }
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}
struct State {
    enabled: AtomicBool,
    hooked: AtomicBool,
    stop: AtomicBool,
    id: AtomicU32,
}
pub struct Keys {
    state: Arc<State>,
    thread: Option<JoinHandle<()>>,
    pub labels: [&'static str; 11],
    hwnd: HWND,
}
impl Keys {
    pub fn new(hwnd: HWND, enabled: bool) -> Self {
        WINDOW.store(if enabled { hwnd.0 as usize } else { 0 }, Release);
        let state = Arc::new(State {
            enabled: AtomicBool::new(enabled),
            hooked: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            id: AtomicU32::new(0),
        });
        let worker = state.clone();
        let thread = thread::Builder::new()
            .name("Win".into())
            .spawn(move || unsafe {
                let mut msg = MSG::default();
                let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                worker.id.store(GetCurrentThreadId(), Release);
                let mut hook = None;
                loop {
                    if worker.stop.load(Acquire) {
                        break;
                    }
                    if worker.enabled.load(Acquire) {
                        if hook.is_none() {
                            let module = GetModuleHandleW(None).ok().map(|m| HINSTANCE(m.0));
                            hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(filter), module, 0).ok();
                        }
                    } else if let Some(h) = hook.take() {
                        let _ = UnhookWindowsHookEx(h);
                        PENDING.store(0, Relaxed);
                        CLAIMED.store(0, Relaxed);
                    }
                    worker.hooked.store(hook.is_some(), Release);
                    if GetMessageW(&mut msg, None, 0, 0).0 <= 0 {
                        break;
                    }
                    if msg.message != RECONFIGURE {
                        DispatchMessageW(&msg);
                    }
                }
                if let Some(h) = hook {
                    let _ = UnhookWindowsHookEx(h);
                }
                PENDING.store(0, Relaxed);
                CLAIMED.store(0, Relaxed);
                worker.hooked.store(false, Release);
            })
            .ok();
        let mut labels = ["Занято"; 11];
        labels[0] = "Win";
        for (i, key, mods, title, alternate) in [
            (1, 0x7b, 3, "Ctrl + Alt + F12", ""),
            (2, 32, 3, "Ctrl + Alt + Пробел", ""),
            (3, 0x79, 3, "Ctrl + Alt + F10", ""),
            (4, 79, 3, "Ctrl + Alt + O", ""),
            (5, 0xbc, 3, "Ctrl + Alt + ,", ""),
            (6, 78, 9, "Win + Alt + N", "Ctrl + Alt + N"),
            (7, 84, 9, "Win + Alt + T", "Ctrl + Alt + T"),
            (8, 68, 9, "Win + Alt + D", "Ctrl + Alt + D"),
            (9, 67, 9, "Win + Alt + C", "Ctrl + Alt + C"),
            (10, 86, 3, "Ctrl + Alt + V", ""),
        ] {
            let reg = |m| unsafe {
                RegisterHotKey(Some(hwnd), i, HOT_KEY_MODIFIERS(m | MOD_NOREPEAT.0), key).is_ok()
            };
            if reg(mods) {
                labels[i as usize] = title
            } else if !alternate.is_empty() && reg(3) {
                labels[i as usize] = alternate
            }
        }
        Self {
            state,
            thread,
            labels,
            hwnd,
        }
    }
    pub fn active(&self) -> bool {
        self.state.hooked.load(Acquire)
    }
    pub fn taskbar_focus(&self, active: bool) {
        FOCUSED.store(active && self.state.enabled.load(Acquire), Release);
    }
    pub fn enable(&self, yes: bool) {
        if !yes {
            self.taskbar_focus(false);
        }
        WINDOW.store(if yes { self.hwnd.0 as usize } else { 0 }, Release);
        self.state.enabled.store(yes, Release);
        self.wake();
    }
    fn wake(&self) {
        let tid = self.state.id.load(Acquire);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, RECONFIGURE, WPARAM(0), LPARAM(0));
            }
        }
    }
}
impl Drop for Keys {
    fn drop(&mut self) {
        self.taskbar_focus(false);
        WINDOW.store(0, Release);
        self.state.stop.store(true, Release);
        self.wake();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        for i in 1..self.labels.len() {
            if self.labels[i] != "Занято" {
                unsafe {
                    let _ = UnregisterHotKey(Some(self.hwnd), i as i32);
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_windows_keys_work_during_a_mouse_drag_but_keep_keyboard_shortcuts() {
        let pending = AtomicU32::new(0);
        for key in [91, 92] {
            for button in [1, 2] {
                for (start, end) in [(true, true), (true, false), (false, true)] {
                    let down = win_modifiers(key, |vk| start && vk == button);
                    let up = win_modifiers(key, |vk| end && vk == button);
                    assert!(!gesture(&pending, key, true, down));
                    assert!(gesture(&pending, key, false, up));
                    assert!(!gesture(&pending, key, false, up));
                    for other in [69, 68, 9, 88, 82, 49] {
                        assert!(!gesture(&pending, key, true, down));
                        assert!(!gesture(&pending, other, true, false));
                        assert!(!gesture(&pending, key, false, up));
                    }
                }
                for modifier in [16, 17, 18, if key == 91 { 92 } else { 91 }] {
                    assert!(win_modifiers(key, |vk| vk == button || vk == modifier));
                }
            }
        }
    }

    #[test]
    fn combinations_do_not_trigger_standalone_win() {
        let pending = AtomicU32::new(0);
        for w in [91, 92] {
            assert!(!gesture(&pending, w, true, false));
            assert!(gesture(&pending, w, false, false));
            assert!(!gesture(&pending, w, false, false));
            for k in [69, 68, 76, 82, 88, 9, 32, 49, 16, 27] {
                assert!(!gesture(&pending, w, true, false));
                assert!(!gesture(&pending, k, true, false));
                assert!(!gesture(&pending, k, false, false));
                assert!(!gesture(&pending, w, false, false));
            }
            assert!(!gesture(&pending, w, true, true));
            assert!(!gesture(&pending, w, false, false));
        }
    }
    #[test]
    fn numeric_shortcuts_map_ten_slots_and_five_actions() {
        for (slot, &key) in b"1234567890".iter().enumerate() {
            for (extra, action) in [
                (0, SlotAction::Open),
                (SHIFT, SlotAction::New),
                (CTRL, SlotAction::Last),
                (CTRL | SHIFT, SlotAction::Admin),
                (ALT, SlotAction::Menu),
            ] {
                for focus in [false, true] {
                    let id = shortcut_id(key.into(), WIN | extra, focus);
                    assert_eq!(id.and_then(taskbar), Some(Taskbar::Slot(slot, action)));
                }
            }
        }
    }

    #[test]
    fn only_taskbar_chords_are_handled() {
        for focus in [false, true] {
            let mut handled = 0;
            for vk in 0..=255 {
                for mods in 0..=15 {
                    if shortcut_id(vk, mods, focus).is_some() {
                        assert_ne!(mods & WIN, 0);
                        assert!(matches!(vk, 48..=57 | 66 | 84));
                        handled += 1;
                    }
                }
            }
            assert_eq!(handled, if focus { 53 } else { 52 });
            for key in [9, 32, 65, 68, 69, 78, 88, 37, 39] {
                assert_eq!(shortcut_id(key, WIN, focus), None);
            }
            for &key in b"NTDC" {
                assert_eq!(shortcut_id(key.into(), WIN | ALT, focus), None);
            }
        }
        for id in (0..=9).chain([usize::MAX, 0x4800, 0x14831]) {
            assert_eq!(taskbar(id), None);
        }
        assert_eq!(
            shortcut_id(84, WIN, false).and_then(taskbar),
            Some(Taskbar::Cycle(1))
        );
        assert_eq!(
            shortcut_id(66, WIN, false).and_then(taskbar),
            Some(Taskbar::Tray)
        );
        assert_eq!(shortcut_id(84, WIN | SHIFT, false), None);
        assert_eq!(
            shortcut_id(84, WIN | SHIFT, true).and_then(taskbar),
            Some(Taskbar::Cycle(-1))
        );
    }

    #[test]
    fn only_claimed_keys_consume_repeat_and_release() {
        let claimed = AtomicU32::new(0);
        let emit = |key, down, win, send| taskbar_key(key, down, &claimed, || win, |_| send);
        assert!(!emit(9, true, true, true)); // Task View
        assert!(!emit(49, true, true, false)); // Failed post falls through.
        assert!(!emit(49, false, true, false));
        assert!(emit(49, true, true, true));
        assert!(taskbar_key(49, true, &claimed, || true, |_| unreachable!()));
        assert!(emit(50, true, true, true));
        assert!(emit(49, false, false, false));
        assert!(!emit(49, false, false, false));
        assert!(emit(50, false, false, false));
        assert!(emit(66, true, true, true));
        assert!(!emit(66, true, false, true)); // A lost key-up cannot swallow typed text.
        assert!(!emit(66, false, false, false));
        assert_eq!(claimed.load(Relaxed), 0);
    }

    #[test]
    fn focused_navigation_respects_other_windows_shortcuts() {
        for (vk, mods, expected) in [
            (37, 0, Nav::Step(-1)),
            (39, 0, Nav::Step(1)),
            (38, 0, Nav::Preview),
            (40, 0, Nav::Preview),
            (35, 0, Nav::Edge(true)),
            (36, 0, Nav::Edge(false)),
            (9, 0, Nav::Area(1)),
            (9, SHIFT, Nav::Area(-1)),
            (37, ALT | SHIFT, Nav::Move(-1)),
            (39, ALT | SHIFT, Nav::Move(1)),
            (13, 0, Nav::Select(SlotAction::Open)),
            (32, SHIFT, Nav::Select(SlotAction::New)),
            (13, CTRL, Nav::Select(SlotAction::Last)),
            (13, CTRL | SHIFT, Nav::Select(SlotAction::Admin)),
            (93, 0, Nav::Select(SlotAction::Menu)),
            (121, SHIFT, Nav::Select(SlotAction::Menu)),
            (27, 0, Nav::Cancel),
            (13, WIN | ALT, Nav::Settings),
        ] {
            assert_eq!(
                navigation(
                    vk,
                    mods & CTRL != 0,
                    mods & SHIFT != 0,
                    mods & ALT != 0,
                    mods & WIN != 0
                ),
                Some(expected)
            );
        }
        for vk in [9, 13, 27, 32, 37, 38, 39, 40] {
            assert_eq!(navigation(vk, false, false, false, true), None);
            assert_eq!(navigation(vk, false, false, true, false), None);
        }
    }
}
