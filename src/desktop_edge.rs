//! The last six logical pixels of each visible taskbar. A separate, owned
//! layered popup keeps the main surface, capsule layout and its free edges intact.
use crate::{
    graphics::Renderer,
    layout::Place,
    shell::{self, Screen},
};
use windows::{
    Win32::{
        Foundation::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Controls::WM_MOUSELEAVE,
            Input::KeyboardAndMouse::{
                GetCapture, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
            },
            WindowsAndMessaging::*,
        },
    },
    core::{PCWSTR, Result, w},
};

const CLASS: PCWSTR = w!("Lunokray.DesktopEdge.1");
const CLICK: u32 = WM_APP + 193;
const HOT: isize = 1;
const LEFT: isize = 2;
const RIGHT: isize = 4;
const HELD: isize = LEFT | RIGHT;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Event {
    Desktop,
    Menu,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Bounds {
    left: i32,
    top: i32,
    width: i32,
    height: i32,
    gap: i32,
    upper: bool,
    dpi: f32,
}

impl Bounds {
    fn new(screen: Screen, bottom: f32, height: f32, upper: bool) -> Option<Self> {
        let dpi = screen.dpi;
        if !(0.75..=5.).contains(&dpi) || !bottom.is_finite() || !height.is_finite() {
            return None;
        }
        let bottom = bottom.clamp(0., crate::sizing::MAX_BOTTOM as f32);
        let height = height.clamp(20., crate::layout::HEIGHT * 1.5);
        // Include the gap all the way to the corner, but paint the line
        // inside the strip. Never round a fractional width past six DIPs.
        let width = (6. * dpi).floor() as i32;
        let height = ((height + bottom) * dpi).round() as i32;
        if screen.width < width || screen.height < height {
            return None;
        }
        Some(Self {
            left: screen.left.checked_add(screen.width)?.checked_sub(width)?,
            top: if upper {
                screen.top
            } else {
                screen.top.checked_add(screen.height)?.checked_sub(height)?
            },
            upper,
            width,
            height,
            gap: (bottom * dpi).round() as i32,
            dpi,
        })
    }

    fn draw(self, render: &Renderer, state: isize) -> Result<()> {
        let hot = state & HOT != 0;
        let down = hot && state & HELD != 0;
        let width = self.width as f32;
        let height = self.height as f32;
        let inset = (8. * self.dpi).round();
        let stroke = self.dpi.round().max(1.2);
        let line = Place {
            x: ((width - stroke) * 0.5).round(),
            w: stroke,
            bottom: height - if self.upper { 0. } else { self.gap as f32 } - inset,
            h: height - self.gap as f32 - 2. * inset,
            r: stroke * 0.5,
            alpha: 1.,
        };
        render.begin();
        // Alpha zero would make part of a layered popup click-through.
        render.backdrop(
            Place {
                x: 0.,
                w: width,
                bottom: height,
                h: height,
                r: 0.,
                alpha: 1.,
            },
            if down {
                0x30000000
            } else if hot {
                0x14000000
            } else {
                0x01000000
            },
        );
        render.backdrop(
            Place {
                x: line.x - 1.,
                w: line.w + 2.,
                ..line
            },
            if hot { 0x54000000 } else { 0x0f000000 },
        );
        render.backdrop(
            line,
            if down {
                0xffffffff
            } else if hot {
                0xd8ffffff
            } else {
                0x28ffffff
            },
        );
        render.finish()
    }
}

fn inside(window: HWND, lp: LPARAM) -> bool {
    let point = POINT {
        x: i32::from(lp.0 as i16),
        y: i32::from((lp.0 >> 16) as i16),
    };
    let mut r = RECT::default();
    unsafe { GetClientRect(window, &mut r) }.is_ok()
        && (0..r.right).contains(&point.x)
        && (0..r.bottom).contains(&point.y)
}

fn watch_leave(hwnd: HWND) {
    let mut tracking = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    unsafe {
        let _ = TrackMouseEvent(&mut tracking);
    }
}

fn cancel(hwnd: HWND) {
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        if GetCapture() == hwnd {
            let _ = ReleaseCapture();
        }
    }
}

// GWLP_USERDATA contains just three bits. No callback ever borrows the
// application model. A matching press/release posts exactly one action.
unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_POINTERACTIVATE => return LRESULT(PA_NOACTIVATE as isize),
            WM_NCHITTEST => return LRESULT(HTCLIENT as isize),
            WM_ERASEBKGND => return LRESULT(1),
            WM_CLOSE | WM_DPICHANGED | WM_CONTEXTMENU => return LRESULT(0),
            WM_MOUSEMOVE => {
                let state = GetWindowLongPtrW(h, GWLP_USERDATA);
                let hot = inside(h, lp);
                if hot && state & HOT == 0 {
                    watch_leave(h);
                }
                SetWindowLongPtrW(h, GWLP_USERDATA, (state & HELD) | (hot as isize));
            }
            WM_MOUSELEAVE | WM_CAPTURECHANGED => {
                let state = GetWindowLongPtrW(h, GWLP_USERDATA);
                let keep = if msg == WM_MOUSELEAVE { HELD } else { HOT };
                SetWindowLongPtrW(h, GWLP_USERDATA, state & keep);
            }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
                if inside(h, lp) && IsWindowVisible(h).as_bool() {
                    let button = if msg == WM_LBUTTONDOWN { LEFT } else { RIGHT };
                    if GetWindowLongPtrW(h, GWLP_USERDATA) & HELD != 0 {
                        cancel(h);
                        return LRESULT(0);
                    }
                    watch_leave(h);
                    SetCapture(h);
                    if GetCapture() == h {
                        SetWindowLongPtrW(h, GWLP_USERDATA, HOT | button);
                    }
                }
            }
            WM_LBUTTONUP | WM_RBUTTONUP => {
                let button = if msg == WM_LBUTTONUP { LEFT } else { RIGHT };
                let down = GetWindowLongPtrW(h, GWLP_USERDATA) & HELD;
                let here = inside(h, lp) && IsWindowVisible(h).as_bool();
                let accepted = down == button && here && GetCapture() == h;
                cancel(h);
                if here {
                    watch_leave(h);
                    SetWindowLongPtrW(h, GWLP_USERDATA, HOT);
                }
                if accepted && let Ok(owner) = GetWindow(h, GW_OWNER) {
                    let _ = PostMessageW(
                        Some(owner),
                        CLICK,
                        WPARAM(button as usize),
                        LPARAM(h.0 as isize),
                    );
                }
            }
            WM_CANCELMODE | WM_DESTROY => cancel(h),
            _ => return DefWindowProcW(h, msg, wp, lp),
        }
        LRESULT(0)
    }
}

struct Edge {
    owner: HWND,
    hwnd: HWND,
    bounds: Bounds,
    render: Renderer,
    last: isize,
    keep: bool,
}

impl Edge {
    fn create(owner: HWND, bounds: Bounds) -> Option<Self> {
        // Physical pixels here, unlike the main floating surfaces.
        let render =
            Renderer::new(bounds.width, bounds.height, bounds.left, bounds.top, 1.).ok()?;
        unsafe {
            let module = HINSTANCE(GetModuleHandleW(None).ok()?.0);
            let class = WNDCLASSW {
                lpfnWndProc: Some(proc),
                lpszClassName: CLASS,
                hInstance: module,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return None;
            }
            let z = WINDOW_EX_STYLE(GetWindowLongW(owner, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0);
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | z,
                CLASS,
                crate::i18n::pick(
                    w!("Показать рабочий стол"),
                    w!("Show desktop"),
                    w!("显示桌面"),
                ),
                WS_POPUP,
                bounds.left,
                bounds.top,
                bounds.width,
                bounds.height,
                Some(owner),
                None,
                Some(module),
                None,
            )
            .ok()?;
            let mut edge = Self {
                owner,
                hwnd,
                bounds,
                render,
                last: -1,
                keep: true,
            };
            edge.refresh().ok()?;
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            Some(edge)
        }
    }

    fn refresh(&mut self) -> Result<()> {
        let state = unsafe { GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) };
        if state != self.last {
            self.bounds.draw(&self.render, state)?;
            self.render.surface.show(self.hwnd, None)?;
            self.last = state;
        }
        Ok(())
    }

    fn owns(&self) -> bool {
        unsafe { GetWindow(self.hwnd, GW_OWNER) }.ok() == Some(self.owner)
    }
}

impl Drop for Edge {
    fn drop(&mut self) {
        // The owner may already have destroyed its popups during a topology change.
        if self.owns()
            && shell::pid(self.hwnd) == std::process::id()
            && shell::class(self.hwnd) == "Lunokray.DesktopEdge.1"
        {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

#[derive(Default)]
pub struct Edges(Vec<Edge>);

impl Edges {
    /// Pass all monitor hosts on each refresh. Disabled, hidden, moving or
    /// fullscreen panels must pass false. No invisible hit zones survive.
    pub fn sync(
        &mut self,
        hosts: impl IntoIterator<Item = (HWND, Screen, bool, f32)>,
        bottom: f32,
        upper: bool,
    ) {
        for edge in &mut self.0 {
            edge.keep = false;
        }
        for (host, screen, enabled, height) in hosts {
            if !enabled
                || host.is_invalid()
                || !unsafe { IsWindowVisible(host) }.as_bool()
                || unsafe { IsIconic(host) }.as_bool()
            {
                continue;
            }
            let Some(bounds) = Bounds::new(screen, bottom, height, upper) else {
                continue;
            };
            if let Some(edge) = self
                .0
                .iter_mut()
                .find(|e| e.owner == host && e.bounds == bounds && e.owns())
            {
                edge.keep = edge.refresh().is_ok();
                if edge.keep && !unsafe { IsWindowVisible(edge.hwnd) }.as_bool() {
                    unsafe {
                        let _ = ShowWindow(edge.hwnd, SW_SHOWNOACTIVATE);
                    }
                }
            } else if let Some(edge) = Edge::create(host, bounds) {
                self.0.push(edge);
            }
        }
        self.0.retain(|edge| edge.keep);
    }

    pub fn event(&self, message: &MSG) -> Option<Event> {
        if message.message != CLICK
            || !self.0.iter().any(|e| {
                e.owner == message.hwnd
                    && e.hwnd.0 as isize == message.lParam.0
                    && e.owns()
                    && unsafe { IsWindowVisible(e.hwnd) }.as_bool()
            })
        {
            return None;
        }
        match message.wParam.0 as isize {
            LEFT => Some(Event::Desktop),
            RIGHT => Some(Event::Menu),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;
