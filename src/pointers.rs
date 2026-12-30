//! Window-local pointers. The cache and animation belong to this UI thread.
//! The optional system-wide mode has a separate lifetime in the guard process.
mod art;
mod design;
mod native;
pub(crate) use design::{Design, Palette};
pub mod scheme;
pub(crate) mod view;

use crate::{shell, ui::Image};
use art::{ALL, FRAMES, Kind};
use std::{
    cell::RefCell,
    collections::HashMap,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE, HWND, LPARAM, POINT, WPARAM},
    System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    UI::{
        HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
        WindowsAndMessaging::*,
    },
};
use windows::core::{PCWSTR, w};

const ANIMATION: usize = 0x4c4e_4352;
const LEAVE: u32 = 0x02a3;
const LOCAL: PCWSTR = w!("Lunokray.LocalPointers.2");

// Already-open player processes should also respond to switching off the option,
// temporarily returning to Windows, or losing the taskbar. They only read a
// compact design on the verified owner, never set properties on other windows.
struct Owner {
    hwnd: HWND,
    pid: u32,
    next_check: Instant,
}

impl Owner {
    fn connect(style: Option<Design>) -> Option<Self> {
        if cfg!(test) {
            return None;
        }
        unsafe {
            let hwnd = FindWindowW(shell::CLASS, None).ok()?;
            let pid = shell::pid(hwnd);
            if pid == std::process::id() {
                if let Some(style) = style {
                    let _ = SetPropW(hwnd, LOCAL, Some(HANDLE(style.code() as _)));
                } else {
                    let _ = RemovePropW(hwnd, LOCAL);
                }
                return None;
            }
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let peer = shell::is_peer(process) && shell::pid(hwnd) == pid;
            let _ = CloseHandle(process);
            peer.then_some(Self {
                hwnd,
                pid,
                next_check: Instant::now(),
            })
        }
    }

    fn design(&self) -> Option<Design> {
        (shell::pid(self.hwnd) == self.pid)
            .then(|| unsafe { GetPropW(self.hwnd, LOCAL).0 as usize })
            .and_then(Design::decode)
    }
}

impl Kind {
    fn stock(self) -> PCWSTR {
        match self {
            Self::Arrow | Self::Pen => IDC_ARROW,
            Self::Link => IDC_HAND,
            Self::Text => IDC_IBEAM,
            Self::Wait => IDC_WAIT,
            Self::Working => IDC_APPSTARTING,
            Self::Help => IDC_HELP,
            Self::Move => IDC_SIZEALL,
            Self::NwSe => IDC_SIZENWSE,
            Self::NeSw => IDC_SIZENESW,
            Self::Vertical => IDC_SIZENS,
            Self::Horizontal => IDC_SIZEWE,
            Self::Precision => IDC_CROSS,
            Self::No => IDC_NO,
            Self::Up => IDC_UPARROW,
            Self::Pin => IDC_PIN,
            Self::Person => IDC_PERSON,
        }
    }
}

fn role(id: &str, dragging: bool) -> Kind {
    if dragging {
        return Kind::Move;
    }
    if let Some(i) = id
        .strip_prefix("pointer:")
        .and_then(|n| n.parse::<usize>().ok())
        && let Some(&kind) = ALL.get(i)
    {
        return kind;
    }
    match id {
        "" => Kind::Arrow,
        "a:q" | "p:task" | "p:edit" | "p:add-folder" | "p:search" | "p:time" | "space:name"
        | "space:filter" | "color:hex" | "wave:hex" | "clips:search" | "a:folder:name"
        | "a:folder:find" => Kind::Text,
        "seek" | "volume" | "m:seek" | "m:volume" | "s:light" | "quick:slider" => Kind::Horizontal,
        _ => Kind::Link,
    }
}

fn hit_role(hit: u32, client: Kind) -> Option<Kind> {
    Some(match hit {
        HTCLIENT => client,
        HTCAPTION => Kind::Move,
        HTLEFT | HTRIGHT => Kind::Horizontal,
        HTTOP | HTBOTTOM => Kind::Vertical,
        HTTOPLEFT | HTBOTTOMRIGHT => Kind::NwSe,
        HTTOPRIGHT | HTBOTTOMLEFT => Kind::NeSw,
        HTHELP => Kind::Help,
        _ => return None,
    })
}

fn window_under_mouse(hwnd: HWND) -> bool {
    unsafe {
        let mut p = POINT::default();
        GetCursorPos(&mut p).is_ok() && WindowFromPoint(p) == hwnd
    }
}

#[derive(Clone, Copy)]
struct Active {
    hwnd: HWND,
    kind: Kind,
    side: u32,
    frame: u8,
    handle: HCURSOR,
}

#[derive(Default)]
struct Theme {
    owner: Option<Owner>,
    enabled: bool,
    design: Design,
    visible: bool,
    animation: bool,
    timing: Option<HWND>,
    active: Option<Active>,
    client: Option<(HWND, Kind)>,
    cache: HashMap<(Kind, u32, u8), native::Owned>,
}

impl Theme {
    fn follow_owner(&mut self) {
        let Some(owner) = self.owner.as_mut() else {
            return;
        };
        let now = Instant::now();
        if now < owner.next_check {
            return;
        }
        owner.next_check = now + Duration::from_millis(180);
        let design = owner.design();
        self.set_style(design);
    }

    fn set_style(&mut self, design: Option<Design>) -> bool {
        if self.enabled.then_some(self.design) == design {
            return false;
        }
        self.design = design.unwrap_or_default();
        self.reset(design.is_some());
        true
    }

    fn stop_timer(&mut self) {
        if let Some(hwnd) = self.timing.take() {
            unsafe {
                let _ = KillTimer(Some(hwnd), ANIMATION);
            }
        }
    }

    fn release(&mut self) {
        self.stop_timer();
        let Some(active) = self.active.take() else {
            return;
        };
        unsafe {
            // A new window may have selected a different cursor already.
            if GetCursor() == active.handle
                && let Ok(stock) =
                    LoadCursorW(None, active.kind.stock()).or_else(|_| LoadCursorW(None, IDC_ARROW))
            {
                let _ = SetCursor(Some(stock));
            }
        }
    }

    fn reset(&mut self, enabled: bool) {
        self.release();
        self.client = None;
        self.cache.clear();
        self.enabled = enabled;
        self.visible = enabled && native::permitted();
        self.animation = self.visible && self.design.animated && native::motion();
    }

    fn activate(&mut self, hwnd: HWND, kind: Kind, side: u32, frame: u8) -> bool {
        let key = (kind, side, frame);
        let cursor = if let Some(cursor) = self.cache.get(&key) {
            cursor.0
        } else {
            let Some(cursor) = native::styled(kind, side, frame, self.design) else {
                self.release();
                return false;
            };
            let handle = cursor.0;
            self.cache.insert(key, cursor);
            handle
        };
        unsafe {
            if GetCursor() != cursor {
                let _ = SetCursor(Some(cursor));
            }
        }
        self.active = Some(Active {
            hwnd,
            kind,
            side,
            frame,
            handle: cursor,
        });
        true
    }

    fn select(&mut self, hwnd: HWND, kind: Kind) -> bool {
        if !self.visible {
            return false;
        }
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        if dpi == 0 {
            self.release();
            return false;
        }
        let side = unsafe { GetSystemMetricsForDpi(SM_CXCURSOR, dpi) };
        if !(16..=256).contains(&side) {
            self.release();
            return false;
        }
        let side = self.design.pixels(side as u32);
        let frame = self
            .active
            .filter(|a| a.hwnd == hwnd && a.kind == kind && a.side == side)
            .map_or(0, |a| a.frame);
        let animate = self.animation && kind.animated();
        if self.timing != Some(hwnd) || !animate {
            self.stop_timer();
        }
        if !self.activate(hwnd, kind, side, frame) {
            return false;
        }
        if animate
            && self.timing.is_none()
            && unsafe { SetTimer(Some(hwnd), ANIMATION, 55, None) } != 0
        {
            self.timing = Some(hwnd);
        }
        true
    }

    fn tick(&mut self, hwnd: HWND) {
        if self.timing != Some(hwnd) {
            return;
        }
        let Some(active) = self.active else {
            self.stop_timer();
            return;
        };
        if active.hwnd != hwnd
            || unsafe { GetCursor() } != active.handle
            || !window_under_mouse(hwnd)
        {
            self.release();
            return;
        }
        self.activate(hwnd, active.kind, active.side, (active.frame + 1) % FRAMES);
    }
}

impl Drop for Theme {
    fn drop(&mut self) {
        self.release();
    }
}

thread_local! {
    static THEME: RefCell<Theme> = RefCell::default();
}

pub(crate) fn configure(design: Option<Design>) -> bool {
    THEME.with(|state| {
        let Ok(mut theme) = state.try_borrow_mut() else {
            return false;
        };
        theme.owner = Owner::connect(design);
        let style = match &theme.owner {
            Some(owner) => owner.design(),
            None => design,
        };
        theme.set_style(style)
    })
}

// The desktop menu is a different STA within the same process. It should
// follow the main window's preference without writing the property itself.
pub(crate) fn follow_panel(hwnd: HWND) {
    let owner = Owner {
        hwnd,
        pid: std::process::id(),
        next_check: Instant::now(),
    };
    THEME.with(|state| {
        let mut theme = state.borrow_mut();
        theme.owner = Some(owner);
        theme.follow_owner();
    });
}

pub fn hover(hwnd: HWND, id: &str, dragging: bool) -> bool {
    THEME.with(|state| {
        let Ok(mut theme) = state.try_borrow_mut() else {
            return false;
        };
        if !theme.visible {
            return false;
        }
        let kind = role(id, dragging);
        theme.client = Some((hwnd, kind));
        if !window_under_mouse(hwnd) {
            return false;
        }
        theme.select(hwnd, kind)
    })
}

pub fn message(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> bool {
    client_message(hwnd, msg, w, l, "")
}

pub fn client_message(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM, default_id: &str) -> bool {
    if !matches!(
        msg,
        WM_SETCURSOR
            | WM_TIMER
            | LEAVE
            | WM_NCDESTROY
            | WM_THEMECHANGED
            | WM_SETTINGCHANGE
            | WM_DPICHANGED
            | WM_DISPLAYCHANGE
    ) {
        return false;
    }
    THEME.with(|state| {
        // WindowFromPoint and theme queries may enter the window procedure again.
        let Ok(mut theme) = state.try_borrow_mut() else {
            return false;
        };
        if matches!(msg, WM_SETCURSOR | WM_TIMER) {
            theme.follow_owner();
        }
        if !theme.enabled {
            return false;
        }
        match msg {
            WM_SETCURSOR if w.0 == hwnd.0 as usize => {
                let client = theme
                    .client
                    .filter(|(h, _)| *h == hwnd)
                    .map_or_else(|| role(default_id, false), |(_, kind)| kind);
                if let Some(kind) = hit_role(l.0 as u32 & 0xffff, client) {
                    return theme.select(hwnd, kind);
                }
            }
            WM_TIMER if w.0 == ANIMATION => {
                theme.tick(hwnd);
                return true;
            }
            LEAVE | WM_NCDESTROY => {
                if theme.active.is_some_and(|active| active.hwnd == hwnd) {
                    theme.release();
                }
                if theme.client.is_some_and(|(h, _)| h == hwnd) {
                    theme.client = None;
                }
            }
            WM_THEMECHANGED | WM_SETTINGCHANGE | WM_DPICHANGED | WM_DISPLAYCHANGE => {
                theme.reset(true)
            }
            _ => {}
        }
        false
    })
}

/// Nine cells on the first row and eight on the second, centered on transparency.
/// Same rasterizer, order and frame as the pointer previews in the settings.
pub fn gallery(cell: u32) -> Image {
    styled_gallery(cell, Design::default())
}
fn styled_gallery(cell: u32, design: Design) -> Image {
    let cell = cell.clamp(16, 256);
    let w = cell * 9;
    let h = cell * 2;
    let side = cell * 4 / 5;
    let pad = (cell - side) / 2;
    let mut image = vec![0; (w * h * 4) as usize];
    for (index, kind) in ALL.into_iter().enumerate() {
        let tile = art::render_styled(kind, side, 0, design);
        let row = index as u32 / 9;
        let x = index as u32 % 9 * cell + row * (cell / 2) + pad;
        let y = row * cell + pad;
        for (dy, src) in tile.bgra.chunks_exact((side * 4) as usize).enumerate() {
            let start = (((y + dy as u32) * w + x) * 4) as usize;
            image[start..start + src.len()].copy_from_slice(src);
        }
    }
    Image::new(w, h, image)
}

#[cfg(test)]
mod tests;
