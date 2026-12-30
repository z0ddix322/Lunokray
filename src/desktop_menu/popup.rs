use super::{
    Host,
    model::{Action, Flyout, Target},
    motion::{self, Spring},
    scene::{Bounds, Panel},
};
use crate::graphics::Renderer;
use crate::panel_color::MenuStyle;
use std::time::{Duration, Instant};
use windows::{
    Win32::{
        Foundation::*,
        UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::Result,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Decision {
    Close,
    Invoke(Option<Flyout>, Action),
}
const INTRO: Duration = Duration::from_millis(130);
const OPEN_DELAY: Duration = Duration::from_millis(155);
const FRAME: usize = 17;
fn animations_enabled() -> bool {
    let mut enabled = 0i32;
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut enabled).cast()),
            Default::default(),
        )
        .is_ok()
            && enabled != 0
    }
}
fn elapsed(start: Option<Instant>, now: Instant) -> f32 {
    progress(start, now, INTRO)
}
fn progress(start: Option<Instant>, now: Instant, duration: Duration) -> f32 {
    start.map_or(1., |s| {
        (now.saturating_duration_since(s).as_secs_f32() / duration.as_secs_f32()).min(1.)
    })
}
fn step(panel: &Panel, hot: Option<Action>, forward: bool) -> Option<Action> {
    let list = panel
        .buttons
        .iter()
        .filter(|b| b.row.enabled)
        .map(|b| b.row.action)
        .collect::<Vec<_>>();
    if list.is_empty() {
        return None;
    }
    let selected = list.iter().position(|&a| Some(a) == hot);
    let next = if forward {
        selected.map_or(0, |i| (i + 1) % list.len())
    } else {
        selected
            .unwrap_or(0)
            .checked_sub(1)
            .unwrap_or(list.len() - 1)
    };
    Some(list[next])
}

pub(super) struct Popup {
    target: Target,
    layout: Bounds,
    root: Panel,
    child: Option<(Flyout, Panel)>,
    renderer: Renderer,
    hot: Option<Action>,
    pressed: Option<Action>,
    dismiss_on_up: Option<u32>,
    foreground: HWND,
    pending: Option<(Instant, Option<Flyout>)>,
    animate: bool,
    spring: Option<Spring>,
    pointer: Option<(f32, f32)>,
    started: Option<Instant>,
    unfolded: Option<Instant>,
    redraw: bool,
    watching_leave: bool,
    cadence: u32,
}
impl Popup {
    pub fn prepare(target: Target, point: POINT, spare: &mut Option<Renderer>) -> Option<Self> {
        Self::styled(target, point, spare, MenuStyle::default())
    }
    pub fn styled(
        target: Target,
        point: POINT,
        spare: &mut Option<Renderer>,
        style: MenuStyle,
    ) -> Option<Self> {
        let mut root = Panel::styled(target, None, style);
        let b = Bounds::locate(point, &mut root)?;
        // Keep only one reusable surface and font cache. Never retain a
        // selection, hit test, foreground window or menu model between clicks.
        let mut renderer = match spare.take() {
            Some(r)
                if r.surface.size.cx == b.width
                    && r.surface.size.cy == b.height
                    && r.surface.dpi == b.dpi =>
            {
                r
            }
            _ => Renderer::new(b.width, b.height, b.origin.x, b.origin.y, b.dpi).ok()?,
        };
        renderer.surface.origin = b.origin;
        root.update(&mut renderer, None, None, None, b.left).ok()?;
        let animate = animations_enabled();
        let spring = Spring::selected(animate, point, b, root.pose(1., b.left, b.up));
        Some(Self {
            target,
            layout: b,
            root,
            child: None,
            renderer,
            hot: None,
            pressed: None,
            dismiss_on_up: None,
            foreground: HWND::default(),
            pending: None,
            animate,
            spring,
            pointer: None,
            started: None,
            unfolded: None,
            redraw: false,
            watching_leave: false,
            cadence: 0,
        })
    }
    pub fn recycle(self) -> Renderer {
        self.renderer
    }
    // The interactive HWND has already been hidden and capture released.
    // The short exit uses only cached artwork on a disabled, click-through
    // surface. Neither the selection nor a command handler travels with it.
    pub fn dismiss(self, spare: &mut Option<Renderer>, serial: u32) -> Option<Closing> {
        if let Some(spring) = self.spring
            && let Some(host) = Host::create(true)
            && self.renderer.surface.show(host.0, None).is_ok()
            && unsafe { SetTimer(Some(host.0), FRAME, 12, None) } != 0
        {
            let duration = spring.outro(self.root.pose(1., self.layout.left, self.layout.up));
            unsafe {
                let _ = ShowWindow(host.0, SW_SHOWNOACTIVATE);
            }
            return Some(Closing {
                host,
                serial,
                spring,
                duration,
                started: Instant::now(),
                renderer: self.renderer,
                root: self.root,
                child: self.child.map(|(_, panel)| panel),
            });
        }
        *spare = Some(self.recycle());
        None
    }
    pub fn warm() -> Option<Renderer> {
        let screen = crate::shell::Screen::primary();
        let center = POINT {
            x: screen.left + screen.width / 2,
            y: screen.top + screen.height / 2,
        };
        let mut sample = Self::prepare(Target::Background(Default::default()), center, &mut None)?;
        sample.paint(Instant::now()).ok()?;
        Some(sample.recycle())
    }
    pub fn show(&mut self, hwnd: HWND) -> bool {
        // A claimed click never focused Explorer. Windows may keep the
        // previous foreground app even when this topmost popup is visible.
        self.foreground = unsafe { GetForegroundWindow() };
        self.started = self.animate.then(Instant::now);
        if !self.frame(hwnd, true) {
            return false;
        }
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = SetForegroundWindow(hwnd);
            IsWindowVisible(hwnd).as_bool()
        }
    }
    pub fn hide(hwnd: HWND) {
        unsafe {
            let _ = KillTimer(Some(hwnd), FRAME);
            if GetCapture() == hwnd {
                let _ = ReleaseCapture();
            }
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
    }
    fn sub(&self) -> Option<Flyout> {
        self.child.as_ref().map(|(f, _)| *f)
    }
    fn hover(&mut self, a: Option<Action>) {
        if self.hot != a {
            self.redraw = true;
            self.hot = a;
        }
    }
    fn expand(&mut self, f: Option<Flyout>, keyboard: bool) {
        self.pending = None;
        if self.sub() != f {
            if self.spring.is_some() {
                self.started = None;
                self.pointer = None;
            }
            self.child = f.map(|s| {
                let mut panel = Panel::styled(self.target, Some(s), self.root.style);
                panel.attach(&self.root, s, self.layout.left);
                (s, panel)
            });
            self.unfolded = (f.is_some() && self.animate).then(Instant::now);
            self.redraw = true;
        }
        if keyboard && let Some((_, panel)) = &self.child {
            self.hover(step(panel, None, true));
        }
    }
    fn back(&mut self) -> Option<Decision> {
        let Some(f) = self.sub() else {
            return Some(Decision::Close);
        };
        self.expand(None, false);
        self.hover(Some(Action::Fly(f)));
        None
    }
    fn map_point(&self, p: (f32, f32)) -> (f32, f32) {
        if self.started.is_some()
            && let Some(s) = self.spring
        {
            s.inverse(self.root.pose(1., self.layout.left, self.layout.up), p)
        } else {
            p
        }
    }
    fn hit(&self, p: (f32, f32)) -> Option<Action> {
        self.child
            .as_ref()
            .and_then(|(_, panel)| panel.hit(p))
            .or_else(|| self.root.hit(p))
    }
    fn mouse(&mut self, p: (f32, f32)) {
        let a = self.hit(p);
        if self.hot == a {
            return;
        }
        self.hover(a);
        self.pending = None;
        if self.root.bounds.contains(p.0, p.1) {
            let next = match a {
                Some(Action::Fly(Flyout::Delete)) => return, // Only an explicit click asks for confirmation.
                Some(Action::Fly(f)) => Some(f),
                _ => None,
            };
            if self.sub() != next {
                self.pending = Some((Instant::now(), next));
            }
        }
    }
    fn commit(&mut self, a: Action, keyboard: bool) -> Option<Decision> {
        if self.target.allows(None, a) {
            if let Action::Fly(sub) = a {
                self.expand(Some(sub), keyboard);
                return None;
            }
            return Some(Decision::Invoke(None, a));
        }
        if self.target.allows(self.sub(), a) {
            if a == Action::Cancel {
                return self.back();
            }
            return Some(Decision::Invoke(self.sub(), a));
        }
        None
    }
    fn key(&mut self, key: VIRTUAL_KEY) -> Option<Decision> {
        self.pending = None;
        let child = self
            .child
            .as_ref()
            .filter(|(_, p)| p.buttons.iter().any(|b| Some(b.row.action) == self.hot));
        let panel = child.map_or(&self.root, |(_, p)| p);
        let shift = unsafe { GetAsyncKeyState(VK_SHIFT.0 as _) } < 0;
        let alt = unsafe { GetAsyncKeyState(VK_MENU.0 as _) } < 0;
        let control = unsafe { GetAsyncKeyState(VK_CONTROL.0 as _) } < 0;
        if (key == VK_RIGHT || (key == VK_LEFT && self.layout.left && self.sub().is_none()))
            && let Some(Action::Fly(f)) = self.hot
        {
            self.expand(Some(f), true);
            return None;
        }
        match key {
            VK_ESCAPE => self.back(),
            VK_F10 if shift => self.commit(Action::Native, true),
            VK_F5 if self.sub().is_none() => self.commit(Action::Refresh, true),
            VK_RETURN if alt && self.sub().is_none() => self.commit(
                if matches!(self.target, Target::Background(b) if b.explorer) {
                    Action::FolderProperties
                } else {
                    Action::Properties
                },
                true,
            ),
            VK_V if control && self.sub().is_none() => self.commit(Action::Paste, true),
            VK_C if control && self.sub().is_none() => self.commit(Action::Copy, true),
            VK_X if control && self.sub().is_none() => self.commit(Action::Cut, true),
            VK_F2 if self.sub().is_none() => self.commit(Action::Rename, true),
            VK_DELETE if !shift && self.sub().is_none() => {
                self.commit(Action::Fly(Flyout::Delete), true)
            }
            VK_RETURN if self.hot.is_none() && self.sub().is_none() => {
                self.commit(Action::Open, true)
            }
            VK_RETURN | VK_SPACE => {
                if let Some(a) = self.hot {
                    self.commit(a, true)
                } else {
                    None
                }
            }
            VK_LEFT if self.sub().is_some() => self.back(),
            VK_RIGHT if self.layout.left && child.is_some() => self.back(),
            VK_HOME | VK_END | VK_UP | VK_DOWN | VK_TAB | VK_LEFT | VK_RIGHT => {
                let start = if matches!(key, VK_HOME | VK_END) {
                    None
                } else {
                    self.hot
                };
                let forward =
                    matches!(key, VK_HOME | VK_DOWN | VK_RIGHT) || (key == VK_TAB && !shift);
                let next = step(panel, start, forward);
                if child.is_none() {
                    self.expand(None, false);
                }
                self.hover(next);
                None
            }
            _ => None,
        }
    }
    fn opening(&self, now: Instant) -> f32 {
        if self.spring.is_some() {
            progress(self.started, now, motion::INTRO)
        } else {
            elapsed(self.started, now)
        }
    }
    fn hold(&self) -> bool {
        self.spring.is_some()
            && self.started.is_some()
            && (self.pressed.is_some() || self.dismiss_on_up.is_some())
    }
    fn paint(&mut self, now: Instant) -> Result<()> {
        if self.redraw {
            let sub = self.sub();
            self.root.update(
                &mut self.renderer,
                self.hot,
                self.pressed,
                sub,
                self.layout.left,
            )?;
            if let Some((_, panel)) = self.child.as_mut() {
                panel.update(
                    &mut self.renderer,
                    self.hot,
                    self.pressed,
                    None,
                    self.layout.left,
                )?;
            }
            self.redraw = false;
        }
        let pose = if let Some(s) = self.spring {
            let end = self.root.pose(1., self.layout.left, self.layout.up);
            if self.hold() {
                s.root
            } else {
                s.opening(end, self.opening(now))
            }
        } else {
            self.root
                .pose(self.opening(now), self.layout.left, self.layout.up)
        };
        let mut child_pose = None;
        self.renderer.begin();
        let mut result = self.root.paint_at(&self.renderer, pose);
        if result.is_ok()
            && let Some((_, panel)) = self.child.as_ref()
        {
            let p = panel.pose(elapsed(self.unfolded, now), self.layout.left, false);
            result = panel.paint_at(&self.renderer, p);
            child_pose = Some(p.aligned(self.layout.dpi));
        }
        let finish = self.renderer.finish();
        result.and(finish)?;
        if let Some(s) = self.spring.as_mut() {
            s.root = pose.aligned(self.layout.dpi);
            s.child = child_pose;
        }
        Ok(())
    }
    fn frame(&mut self, hwnd: HWND, force: bool) -> bool {
        let now = Instant::now();
        let moving = self.started.is_some() && !self.hold();
        // A stationary pointer can cross several moving rows. Mark the one
        // under it now and defer opening any submenu until the root settles.
        if moving && let (Some(mut s), Some(point)) = (self.spring, self.pointer) {
            let end = self.root.pose(1., self.layout.left, self.layout.up);
            s.root = s.opening(end, self.opening(now)).aligned(self.layout.dpi);
            self.mouse(s.inverse(end, point));
        }
        if let Some((time, next)) = self.pending
            && (self.spring.is_none() || self.started.is_none())
            && now.duration_since(time) >= OPEN_DELAY
        {
            self.expand(next, false);
        }
        if force || self.redraw || moving || self.unfolded.is_some() {
            if self.paint(now).is_err() || self.renderer.surface.show(hwnd, None).is_err() {
                return false;
            }
            if moving && self.opening(now) >= 1. {
                self.started = None;
                if let Some(point) = self.pointer.take() {
                    self.mouse(point);
                }
            }
            if elapsed(self.unfolded, now) >= 1. {
                self.unfolded = None;
            }
        }
        let cadence = if self.started.is_some() && !self.hold()
            || self.unfolded.is_some()
            || self.pending.is_some()
            || self.redraw
        {
            12
        } else {
            100
        };
        if self.cadence != cadence {
            if unsafe { SetTimer(Some(hwnd), FRAME, cadence, None) } == 0 {
                return false;
            }
            self.cadence = cadence;
        }
        true
    }
    pub fn handle(&mut self, msg: &MSG, source: HWND) -> Option<Decision> {
        let hwnd = msg.hwnd;
        let pos = msg.lParam.0;
        let raw = (
            (pos as i16) as f32 / self.layout.dpi,
            ((pos >> 16) as i16) as f32 / self.layout.dpi,
        );
        let point = self.map_point(raw);
        match msg.message {
            WM_MOUSEMOVE => {
                if self.spring.is_some() && self.started.is_some() {
                    self.pointer = Some(raw);
                }
                if !self.watching_leave {
                    let mut tracking = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    self.watching_leave = unsafe { TrackMouseEvent(&mut tracking) }.is_ok();
                }
                self.mouse(point);
                let id = if self.hit(point).is_some() {
                    "button"
                } else {
                    ""
                };
                crate::pointers::hover(hwnd, id, false);
            }
            WM_MOUSELEAVE => {
                self.pointer = None;
                crate::pointers::message(hwnd, msg.message, msg.wParam, msg.lParam);
                self.watching_leave = false;
                self.pending = None;
                self.hover(None);
            }
            WM_LBUTTONDOWN => {
                if self.dismiss_on_up.is_some() {
                    return None;
                }
                self.pending = None;
                // Hold the last presented transform from down to up. A
                // growing row must never turn a click into another action.
                if self.spring.is_none() {
                    self.started = None;
                }
                self.unfolded = None;
                self.pressed = self.hit(point);
                self.hover(self.pressed);
                self.redraw = true;
                if self.pressed.is_some() {
                    unsafe {
                        let _ = SetCapture(hwnd);
                    }
                } else if !self.root.bounds.contains(point.0, point.1)
                    && !self
                        .child
                        .as_ref()
                        .is_some_and(|(_, p)| p.bounds.contains(point.0, point.1))
                {
                    // This is the shadow of our own layered window. Keep
                    // its matching release here instead of exposing Explorer.
                    self.dismiss_on_up = Some(WM_LBUTTONUP);
                    unsafe {
                        let _ = SetCapture(hwnd);
                    }
                }
            }
            WM_LBUTTONUP => {
                if let Some(expected) = self.dismiss_on_up {
                    return (expected == WM_LBUTTONUP).then_some(Decision::Close);
                }
                let captured = unsafe { GetCapture() } == hwnd;
                if captured {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                }
                self.redraw = true;
                if let Some(a) = self.pressed.take()
                    && captured
                    && self.hit(point) == Some(a)
                {
                    return self.commit(a, false);
                }
            }
            // The input listener consumes a physical second right click
            // as a pair. Locally delivered clicks also wait for their up.
            WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
                self.pending = None;
                self.pressed = None;
                self.dismiss_on_up = Some(if msg.message == WM_RBUTTONDOWN {
                    WM_RBUTTONUP
                } else {
                    WM_MBUTTONUP
                });
                unsafe {
                    let _ = SetCapture(hwnd);
                }
            }
            WM_RBUTTONUP | WM_MBUTTONUP if self.dismiss_on_up == Some(msg.message) => {
                return Some(Decision::Close);
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                self.pointer = None;
                let key = VIRTUAL_KEY(msg.wParam.0 as u16);
                if msg.lParam.0 & (1 << 30) == 0
                    || matches!(key, VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT)
                {
                    return self.key(key);
                }
            }
            WM_TIMER if msg.wParam.0 == FRAME => {
                let foreground = unsafe { GetForegroundWindow() };
                if foreground != hwnd
                    && ((foreground != source && foreground != self.foreground)
                        || unsafe { GetAsyncKeyState(VK_ESCAPE.0 as _) } < 0)
                {
                    return Some(Decision::Close);
                }
            }
            _ => {}
        }
        None
    }
    pub fn refresh(&mut self, msg: &MSG) -> bool {
        // A high-polling mouse must not drive the animation clock. Paint
        // immediately on a hit change and let the frame timer handle motion.
        if msg.message == WM_MOUSEMOVE && !self.redraw {
            return true;
        }
        self.frame(msg.hwnd, false)
    }
}

pub(super) struct Closing {
    host: Host,
    serial: u32,
    spring: Spring,
    started: Instant,
    duration: Duration,
    renderer: Renderer,
    root: Panel,
    child: Option<Panel>,
}

impl Closing {
    pub fn hwnd(&self) -> HWND {
        self.host.0
    }
    pub fn recycle(self) -> Renderer {
        self.renderer
    }
    pub fn tick(&self, msg: &MSG, serial: u32) -> bool {
        if self.serial != serial || msg.message != WM_TIMER || msg.wParam.0 != FRAME {
            return false;
        }
        self.frame(Instant::now())
    }
    fn frame(&self, now: Instant) -> bool {
        let t = progress(Some(self.started), now, self.duration);
        if t >= 1. {
            return false;
        }
        let motion = self.spring;
        self.renderer.begin();
        let mut result = self
            .root
            .paint_at(&self.renderer, motion.closing(motion.root, t));
        if result.is_ok()
            && let (Some(panel), Some(p)) = (&self.child, motion.child)
        {
            result = panel.paint_at(&self.renderer, motion.closing(p, t));
        }
        let finish = self.renderer.finish();
        result.and(finish).is_ok() && self.renderer.surface.show(self.hwnd(), None).is_ok()
    }
}

/// Run on the private acceptance desktop. Exercise a real layered HWND,
/// capture and release. Stop at the decision boundary, before any Shell verbs.
#[cfg(feature = "review")]
pub(crate) fn check_private_popup() {
    use super::{Host, model::Selection};
    assert!(crate::shell::tray().is_none());
    let screen = crate::shell::Screen::primary();
    super::fixture::check_list();
    super::folder_fixture::check_folder();
    let host = Host::new().expect("private desktop menu");
    let hwnd = host.0;
    let center = POINT {
        x: screen.left + screen.width / 2,
        y: screen.top + screen.height / 2,
    };
    let mut spare = None;
    for (down, up, shadow, item) in [
        (WM_RBUTTONDOWN, WM_RBUTTONUP, false, false),
        (WM_LBUTTONDOWN, WM_LBUTTONUP, false, false),
        (WM_LBUTTONDOWN, WM_LBUTTONUP, true, false),
        (WM_MBUTTONDOWN, WM_MBUTTONUP, false, true),
        (WM_LBUTTONDOWN, WM_LBUTTONUP, false, true),
        (WM_LBUTTONDOWN, WM_LBUTTONUP, false, false),
    ] {
        let (target, action) = if item {
            (
                Target::Selected(Selection {
                    count: 1,
                    copy: true,
                    ..Selection::default()
                }),
                Action::Copy,
            )
        } else {
            (Target::Background(Default::default()), Action::Settings)
        };
        let mut menu = Popup::prepare(target, center, &mut spare).expect("popup layout");
        menu.spring = None;
        let panel = &menu.root;
        let r = panel
            .buttons
            .iter()
            .find(|b| b.row.action == action)
            .unwrap()
            .rect;
        let px = |value: f32| (value * menu.layout.dpi).round() as isize;
        let point = if shadow {
            0
        } else {
            px(panel.bounds.x + r.x + r.w * 0.5) | (px(panel.bounds.y + r.y + r.h * 0.5) << 16)
        };
        let event = |message| MSG {
            hwnd,
            message,
            lParam: LPARAM(point),
            ..Default::default()
        };
        assert!(menu.show(hwnd));
        assert_eq!(menu.handle(&event(down), hwnd), None);
        assert_eq!(unsafe { GetCapture() }, hwnd);
        assert!(menu.refresh(&event(down)));
        let expected = if down == WM_LBUTTONDOWN && !shadow {
            Decision::Invoke(None, action)
        } else {
            if down == WM_RBUTTONDOWN {
                assert_eq!(menu.handle(&event(WM_LBUTTONDOWN), hwnd), None);
                assert_eq!(menu.handle(&event(WM_LBUTTONUP), hwnd), None);
            }
            Decision::Close
        };
        assert_eq!(menu.handle(&event(up), hwnd), Some(expected));
        Popup::hide(hwnd);
        assert!(unsafe { GetCapture() }.is_invalid());
        assert!(!unsafe { IsWindowVisible(hwnd) }.as_bool());
        spare = Some(menu.recycle());
    }
    super::input::check_repeat(hwnd, center, &mut spare);
    check_private_spring(hwnd, center, &mut spare);
}

#[cfg(feature = "review")]
fn check_private_spring(hwnd: HWND, point: POINT, spare: &mut Option<Renderer>) {
    // The test uses an explicit synthetic motion mode regardless of the
    // machine's settings. No global setting or real command is touched.
    let mut menu = Popup::prepare(Target::Background(Default::default()), point, spare).unwrap();
    let b = menu.layout;
    let end = menu.root.pose(1., b.left, b.up);
    menu.animate = true;
    menu.spring = Some(Spring::new(point, b, end));
    assert!(menu.show(hwnd));
    let start = Instant::now();
    menu.started = Some(start);
    menu.paint(start + Duration::from_millis(70)).unwrap();
    menu.renderer.surface.show(hwnd, None).unwrap();
    let shown = menu.spring.unwrap().root;
    assert!(shown.w < end.w);
    let button = menu
        .root
        .buttons
        .iter()
        .find(|b| b.row.action == Action::Settings)
        .unwrap()
        .rect;
    let x = menu.root.bounds.x + button.x + button.w / 2.;
    let y = menu.root.bounds.y + button.y + button.h / 2.;
    let px = ((shown.x + (x - end.x) * shown.w / end.w) * b.dpi).round() as i32;
    let py = ((shown.bottom + (y - end.bottom) * shown.h / end.h) * b.dpi).round() as i32;
    let click = |message| MSG {
        hwnd,
        message,
        lParam: LPARAM((px | (py << 16)) as isize),
        ..Default::default()
    };
    assert_eq!(menu.handle(&click(WM_LBUTTONDOWN), hwnd), None);
    assert_eq!(menu.pressed, Some(Action::Settings));
    assert!(menu.refresh(&click(WM_LBUTTONDOWN)));
    assert_eq!(menu.spring.unwrap().root, shown);
    assert_eq!(
        menu.handle(&click(WM_LBUTTONUP), hwnd),
        Some(Decision::Invoke(None, Action::Settings))
    );
    Popup::hide(hwnd);
    let exit = menu.dismiss(spare, 11).expect("passive exit");
    let ghost = exit.hwnd();
    assert_ne!(ghost, hwnd);
    unsafe {
        assert!(GetCapture().is_invalid());
        assert!(IsWindowVisible(ghost).as_bool());
        assert_ne!(GetForegroundWindow(), ghost);
        assert_ne!(
            WindowFromPoint(POINT {
                x: b.origin.x + px,
                y: b.origin.y + py
            }),
            ghost
        );
    }
    let coverage = || {
        exit.renderer
            .surface
            .pixels()
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] > 8)
            .count()
    };
    let area = coverage();
    assert!(exit.frame(exit.started + exit.duration / 2));
    let remaining = coverage();
    assert!(remaining > 0 && remaining < area);
    assert!(!exit.frame(exit.started + exit.duration));
    let timer = MSG {
        hwnd: ghost,
        message: WM_TIMER,
        wParam: WPARAM(FRAME),
        ..Default::default()
    };
    assert!(!exit.tick(&timer, 12));
    *spare = Some(exit.recycle());
    assert!(!unsafe { IsWindowVisible(ghost) }.as_bool());
}

#[cfg(test)]
mod tests {
    use super::super::model::Selection;
    use super::*;
    #[test]
    fn only_the_outgoing_window_is_disabled_and_click_through() {
        let (interactive, normal) = super::super::host_styles(false);
        let (passive, ghost) = super::super::host_styles(true);
        assert_eq!(
            interactive,
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW
        );
        assert_eq!(normal, WS_POPUP);
        assert_eq!(passive, interactive | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT);
        assert_eq!(ghost, normal | WS_DISABLED);
    }
    #[test]
    fn disabled_items_are_skipped_in_both_directions() {
        let panel = Panel::new(
            Target::Selected(Selection {
                count: 1,
                copy: true,
                ..Selection::default()
            }),
            None,
        );
        assert_eq!(step(&panel, None, true), Some(Action::Copy));
        assert_eq!(step(&panel, Some(Action::Copy), true), Some(Action::Open));
        assert_eq!(step(&panel, Some(Action::Open), false), Some(Action::Copy));
        assert_eq!(
            step(&panel, Some(Action::Copy), false),
            Some(Action::Native)
        );
    }
}
