//! Episode controls beside a confirmed browser PiP window. This is a separate
//! non-activating Orbita window, outside the video and the browser's controls.
use crate::{bar::Bar, edit::Editor, graphics::Renderer, layout::Place, players::Player, ui::*};
use std::time::{Duration, Instant};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::{Result, w},
};
const WIDTH: f32 = 282.;
const HEIGHT: f32 = 41.;
const CLASS: windows::core::PCWSTR = w!("Orbita.Episodes.Float.1");

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if crate::pointers::client_message(h, msg, wp, lp, "button") {
        return LRESULT(1);
    }
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as _),
        WM_ERASEBKGND | WM_CLOSE => LRESULT(1),
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}
fn place(video: RECT, work: RECT, dpi: f32) -> Option<(POINT, SIZE)> {
    let gap = (5. * dpi).round() as i32;
    let size = SIZE {
        cx: (WIDTH * dpi).round() as i32,
        cy: (HEIGHT * dpi).round() as i32,
    };
    if work.right - work.left < size.cx + gap * 2
        || video.right - video.left < 90
        || video.bottom - video.top < 50
    {
        return None;
    }
    let above = video.top - size.cy - gap;
    let below = video.bottom + gap;
    let y = if above >= work.top + gap {
        above
    } else if below + size.cy + gap <= work.bottom {
        below
    } else {
        return None;
    };
    let x = ((video.left + video.right - size.cx) / 2)
        .clamp(work.left + gap, work.right - size.cx - gap);
    Some((POINT { x, y }, size))
}
fn contains(r: RECT, p: POINT) -> bool {
    p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
}

struct Floating {
    h: HWND,
    renderer: Renderer,
    key: u64,
    mini: isize,
    last: Instant,
    hover: Option<bool>,
    press: Option<bool>,
    busy: bool,
    visible: bool,
}
impl Drop for Floating {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.h);
        }
    }
}
impl Floating {
    fn new(pos: POINT, size: SIZE, dpi: f32) -> Result<Self> {
        let renderer = Renderer::new(size.cx, size.cy, pos.x, pos.y, dpi)?;
        unsafe {
            let inst = HINSTANCE(GetModuleHandleW(None)?.0);
            let cls = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: inst,
                hCursor: LoadCursorW(None, IDC_HAND)?,
                lpszClassName: CLASS,
                ..Default::default()
            };
            let _ = RegisterClassW(&cls);
            let h = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                CLASS,
                crate::i18n::pick(
                    w!("Лунокрай · Серии"),
                    w!("Lunokray · Episodes"),
                    w!("Lunokray · 剧集"),
                ),
                WS_POPUP,
                pos.x,
                pos.y,
                size.cx,
                size.cy,
                None,
                None,
                Some(inst),
                None,
            )?;
            Ok(Self {
                h,
                renderer,
                key: 0,
                mini: 0,
                last: Instant::now(),
                hover: None,
                press: None,
                busy: false,
                visible: false,
            })
        }
    }
    fn hide(&mut self) {
        if self.visible {
            unsafe {
                if GetCapture() == self.h {
                    let _ = ReleaseCapture();
                }
                let _ = ShowWindow(self.h, SW_HIDE);
            }
        }
        self.visible = false;
        self.press = None;
        self.hover = None;
    }
    fn render(&mut self, accent: u32) -> Result<()> {
        let mut ui = Ui::new(WIDTH, HEIGHT, accent);
        ui.rect(WIDTH * 0.5 - 0.5, 10., 1., 21., 0., 0xff38363f);
        for (next, x, icon, title) in [
            (false, 4., "\u{e892}", "Пред. серия"),
            (true, WIDTH * 0.5 + 3., "\u{e893}", "След. серия"),
        ] {
            let over = self.hover == Some(next);
            let ink = if self.busy {
                GREY
            } else if over {
                INK
            } else {
                WHITE
            };
            let w = WIDTH * 0.5 - 7.;
            if over && !self.busy {
                ui.rect(x, 4., w, HEIGHT - 8., 12., accent);
            }
            if self.press == Some(next) {
                ui.rect(x, 4., w, HEIGHT - 8., 12., 0x22000000);
            }
            ui.icon(
                x + if next { w - 33. } else { 9. },
                0.,
                24.,
                HEIGHT,
                icon,
                15.,
                if over { ink } else { accent },
            );
            ui.text(
                x + if next { 13. } else { 39. },
                0.,
                w - 43.,
                HEIGHT,
                title,
                13.,
                ink,
                600,
            );
        }
        let p = Place {
            x: 0.,
            bottom: HEIGHT,
            w: WIDTH,
            h: HEIGHT,
            r: 16.,
            alpha: 1.,
        };
        let layer = self.renderer.texture(ui, 0., &mut Editor::default())?;
        self.renderer.begin();
        self.renderer.backdrop(p, 0xff141419);
        self.renderer.composite(&layer.bmp, p, 1.)?;
        self.renderer.finish()?;
        self.renderer.surface.show(self.h, None)?;
        if !self.visible {
            unsafe {
                let _ = ShowWindow(self.h, SW_SHOWNOACTIVATE);
            }
            self.visible = true;
        }
        Ok(())
    }
    fn button(&self, x: i32, y: i32) -> Option<bool> {
        let dpi = self.renderer.surface.dpi;
        let (x, y) = (x as f32 / dpi, y as f32 / dpi);
        ((3. ..WIDTH - 3.).contains(&x)
            && (2. ..HEIGHT - 2.).contains(&y)
            && (x - WIDTH * 0.5).abs() > 1.)
            .then_some(x > WIDTH * 0.5)
    }
}
#[derive(Default)]
pub struct Toolbar(Option<Floating>);
impl Toolbar {
    pub fn visible(&self) -> bool {
        self.0.as_ref().is_some_and(|p| p.visible)
    }
    pub fn hide(&mut self) {
        if let Some(view) = &mut self.0 {
            view.hide()
        }
    }
    fn update(&mut self, player: &Player, now: Instant, accent: u32, busy: bool) -> Option<()> {
        let mut point = POINT::default();
        let root = unsafe {
            GetCursorPos(&mut point).ok()?;
            GetAncestor(WindowFromPoint(point), GA_ROOT)
        };
        self.update_at(player, now, accent, busy, point, root)
    }
    fn update_at(
        &mut self,
        player: &Player,
        now: Instant,
        accent: u32,
        busy: bool,
        point: POINT,
        root: HWND,
    ) -> Option<()> {
        let mini = player.mini.as_ref()?;
        if player.ambiguous || !mini.valid(true) || !player.window.valid(false) {
            return None;
        }
        let hwnd = HWND(mini.hwnd as _);
        let mut bounds = RECT::default();
        unsafe {
            GetWindowRect(hwnd, &mut bounds).ok()?;
            let inside = root == hwnd && contains(bounds, point);
            let previous = self
                .0
                .as_ref()
                .filter(|v| v.visible && v.mini == mini.hwnd && v.key == player.key);
            let over = previous.is_some_and(|v| v.h == root);
            if !inside
                && !over
                && previous.is_none_or(|v| {
                    now.saturating_duration_since(v.last) > Duration::from_millis(270)
                })
            {
                return None;
            }
            if crate::keys::held(1) && previous.is_none_or(|v| GetCapture() != v.h) {
                return None;
            }
            if let Some(v) = previous
                && v.press.is_some()
                && GetCapture() != v.h
            {
                return None;
            }
            let dpi = (GetDpiForWindow(hwnd).max(96) as f32 / 96.).min(5.);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi)
                .as_bool()
            {
                return None;
            }
            let (pos, size) = place(bounds, mi.rcWork, dpi)?;
            if self
                .0
                .as_ref()
                .is_none_or(|v| v.renderer.surface.dpi != dpi)
            {
                self.0 = Some(Floating::new(pos, size, dpi).ok()?);
            }
            let v = self.0.as_mut()?;
            if inside || over {
                v.last = now;
            }
            let origin = v.renderer.surface.origin;
            let redraw = !v.visible
                || origin != pos
                || v.key != player.key
                || v.mini != mini.hwnd
                || v.busy != busy
                || (!over && v.hover.is_some());
            if !over {
                v.hover = None;
            }
            if v.key != player.key || v.mini != mini.hwnd {
                v.press = None;
            }
            v.key = player.key;
            v.mini = mini.hwnd;
            v.busy = busy;
            v.renderer.surface.origin = pos;
            if redraw {
                v.render(accent).ok()?;
            }
        }
        Some(())
    }
}
impl Bar {
    #[cfg(feature = "review")]
    pub fn check_mini_press(&mut self, expected: &str, forward: bool) -> Option<()> {
        let p = self.pip.floating()?;
        if !self.safe || p.title() != expected || !expected.starts_with("Orbita Test ") {
            return None;
        }
        let hwnd = HWND(p.mini.as_ref()?.hwnd as _);
        let mut b = RECT::default();
        unsafe {
            GetWindowRect(hwnd, &mut b).ok()?;
        }
        let pt = POINT {
            x: (b.left + b.right) / 2,
            y: (b.top + b.bottom) / 2,
        };
        self.mini_bar
            .update_at(p, Instant::now(), self.cfg.color(), false, pt, hwnd)?;
        let view = self.mini_bar.0.as_ref()?;
        let h = view.h;
        let size = view.renderer.surface.size;
        let x = (if forward { 3 } else { 1 }) * size.cx / 4;
        let y = size.cy / 2;
        for message in [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP] {
            let msg = MSG {
                hwnd: h,
                message,
                lParam: LPARAM((x | (y << 16)) as isize),
                ..Default::default()
            };
            self.safe = false;
            let handled = self.mini_event(&msg);
            self.safe = true;
            if !handled {
                return None;
            }
        }
        Some(())
    }
    pub fn tick_mini(&mut self, now: Instant) {
        let keep = !self.safe
            && self.visible
            && self.cfg.music
            && self.page.is_empty()
            && self.peek.is_none()
            && !self.browser_pending
            && self.press.is_none()
            && self.pip.floating().is_some_and(|p| {
                self.mini_bar
                    .update(p, now, self.cfg.color(), self.episode_pending.is_some())
                    .is_some()
            });
        if !keep {
            self.mini_bar.hide();
        }
    }
    pub fn mini_event(&mut self, msg: &MSG) -> bool {
        let Some(v) = &mut self.mini_bar.0 else {
            return false;
        };
        if msg.hwnd != v.h || !v.visible {
            return false;
        }
        let at = v.button(
            msg.lParam.0 as i16 as i32,
            (msg.lParam.0 >> 16) as i16 as i32,
        );
        let mut run = None;
        match msg.message {
            WM_MOUSEMOVE => {
                v.last = Instant::now();
                if v.hover == at {
                    return true;
                }
                v.hover = at;
            }
            WM_LBUTTONDOWN if !v.busy => {
                v.press = at;
                if at.is_some() {
                    unsafe {
                        SetCapture(v.h);
                    }
                }
            }
            WM_LBUTTONUP => {
                let captured = unsafe { GetCapture() == v.h };
                if captured {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                }
                if captured && v.press.take() == at && !v.busy {
                    run = at;
                }
                v.press = None;
            }
            _ => return false,
        }
        let _ = v.render(self.cfg.color());
        if let Some(forward) = run
            && let Some(p) = self.pip.floating()
            && p.key == v.key
            && p.mini
                .as_ref()
                .is_some_and(|m| m.hwnd == v.mini && m.valid(true))
        {
            self.episode(p.clone(), forward);
        }
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn floating_buttons_remain_outside_the_video_and_work_area_edges() {
        for dpi in [1., 1.25, 1.5, 2.] {
            for left in [-1920, 0, 2560] {
                let work = RECT {
                    left,
                    top: 0,
                    right: left + 1920,
                    bottom: 1032,
                };
                for x in [left, left + 590, left + 1500] {
                    for y in [0, 500, 784] {
                        let video = RECT {
                            left: x,
                            top: y,
                            right: x + 420,
                            bottom: y + 240,
                        };
                        let (p, s) = place(video, work, dpi).unwrap();
                        assert!(
                            p.y >= work.top
                                && p.x >= work.left
                                && p.y + s.cy <= work.bottom
                                && p.x + s.cx <= work.right
                        );
                        assert!(p.y + s.cy <= video.top || p.y >= video.bottom);
                    }
                }
            }
        }
    }
}
