use crate::{
    apps::Apps,
    config::{self, Config},
    edit::Editor,
    graphics::{Layer, Renderer},
    keys::Keys,
    layout::*,
    pip::Choice,
    planner::Planner,
    shell::{self, Guard, Screen},
    sound::Sound,
    system::{self, Status},
    ui::*,
    views,
};
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Direct2D::ID2D1Bitmap,
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::Result,
};

pub enum Async {
    ContextError(&'static str),
    Tray(std::result::Result<(), &'static str>),
    Radio(crate::quick::Link, bool, bool),
    Browser(bool, isize),
    BrowserExit(bool),
    Episode(u64, crate::sound::EpisodeReply),
    WallpaperFile(Vec<PathBuf>),
}
#[derive(Clone, Debug)]
pub struct Target {
    pub index: usize,
    pub id: String,
    pub tip: String,
    pub bounds: Rect,
    pub inside: bool,
    pub scale: f32,
}
impl Target {
    pub fn event(&self, x: f32, y: f32, kind: Kind) -> Event {
        Event {
            id: self.id.clone(),
            kind,
            x: (x - self.bounds.x) / self.scale,
            y: (y - self.bounds.y) / self.scale,
        }
    }
}
pub struct Press {
    pub target: Target,
    pub start: (f32, f32),
    pub is_drag: bool,
    pub drag_since: Option<Instant>,
    pub origin: Row,
    pub order: [String; N],
    pub groups: crate::clusters::Groups,
    pub join: Option<crate::clusters::Join>,
    pub top: [bool; N],
    pub button: u32,
    pub icon_drag: bool,
}
pub struct Notice {
    pub layer: Layer,
    pub place: Place,
    pub until: Instant,
    pub sticky: bool,
    pub banner: Option<crate::banner::Banner>,
}
pub struct Bar {
    pub hwnd: HWND,
    pub screen: Screen,
    pub primary_hwnd: HWND,
    pub displays: Vec<(isize, Screen)>,
    pub renderer: Renderer,
    pub data: PathBuf,
    pub cfg: Config,
    pub sizing: crate::sizing::Editor,
    pub colors: crate::panel_color::Editor,
    pub clips: crate::clips::Clips,
    pub center: crate::arrangement::Transition,
    pub wall: crate::wallpaper::Controller,
    pub auto: bool,
    pub apps: Apps,
    pub dock_focus: Option<crate::taskbar::Focus>,
    pub sound: Sound,
    pub tray: crate::tray::Tray,
    pub devices: crate::devices::Devices,
    pub link_page: crate::quick::Link,
    pub radio_choice: crate::quick::RadioChoice,
    pub spaces: crate::workspaces::Spaces,
    pub pointer_confirm: bool,
    pub pointer_state: crate::pointers::scheme::Status,
    pub desktop_menu: Option<crate::desktop_menu::DesktopMenu>,
    pub wave: crate::wave::Water,
    pub wave_picker: crate::wave::Picker,
    pub shelf_hover: bool,
    pub shelf_glow: f32,
    pub shelf_count: usize,
    pub shelf: crate::shelf::Shelf,
    pub file_preview: Option<crate::file_preview::FilePreview>,
    pub gallery: crate::themes::Gallery,
    pub themes: crate::themes::Editor,
    pub notices: crate::notices::Center,
    pub routing: crate::routing::Routing,
    pub output_back: &'static str,
    pub planner: Planner,
    pub status: Status,
    pub pip: Choice,
    pub mini_bar: crate::mini_bar::Toolbar,
    pub lang: String,
    pub info: Receiver<Status>,
    pub tx: Sender<Async>,
    pub rx: Receiver<Async>,
    pub keys: Option<Keys>,
    pub guard: Option<Guard>,
    pub session: Instant,
    pub motion: Motion,
    pub shown: Row,
    pub layers: [Option<Layer>; N],
    pub old: [Option<ID2D1Bitmap>; N],
    pub page: &'static str,
    pub changed: Mask,
    pub redraw: bool,
    pub running: bool,
    pub visible: bool,
    pub secondary_visible: bool,
    pub visibility: crate::visibility::Visibility,
    pub external: HWND,
    pub previous_window: Option<(HWND, u32)>,
    pub prior_window: Option<(HWND, u32)>,
    pub return_after: Instant,
    pub editor: Editor,
    pub press: Option<Press>,
    pub hover: String,
    pub pointer: (f32, f32),
    pub tip: String,
    pub hover_at: Instant,
    pub hover_fx: Instant,
    pub next_poll: Instant,
    pub next_tick: Instant,
    pub next_second: Instant,
    pub next_media: Instant,
    pub next_caret: Instant,
    pub clock_key: i32,
    pub toast: Option<Notice>,
    pub menu: Option<(Layer, Place)>,
    pub peek: Option<crate::peek::Popup>,
    pub peek_suppress: String,
    pub menu_anchor: (f32, f32),
    pub pause_until: Option<Instant>,
    pub owned_focus: bool,
    pub opened: Instant,
    pub safe: bool,
    pub review: bool,
    pub tray_pending: bool,
    pub browser_pending: bool,
    pub pip_action: Option<(String, bool)>,
    pub episode_pending: Option<crate::navigation::Pending>,
    pub episode_serial: u64,
    pub first_frame: Option<Instant>,
    pub stats: crate::stats::Stats,
    pub ready_tray: bool,
    pub drop_targets: usize,
    pub frame_count: u64,
    // The DIB already holds exactly the four capsules, potentially mid-transition.
    pub row_presented: bool,
    pub can_reuse: bool,
    // Last submitted overlay extents. Never infer them from the next animation.
    pub overlays: Option<[Option<Place>; 2]>,
    pub unpresented: Mask,
    pub small_frames: u64,
}
impl Bar {
    pub fn new(
        hwnd: HWND,
        screen: Screen,
        data: PathBuf,
        safe: bool,
        review: bool,
    ) -> Result<Self> {
        let now = Instant::now();
        let offline = safe && hwnd.is_invalid();
        let cfg = if offline {
            Config::default()
        } else {
            Config::load(&data)
        };
        let (w, h, x, y) = screen.canvas();
        let renderer = Renderer::new(w, h, x, y, screen.dpi)?;
        let (tx, rx) = mpsc::channel();
        let mut this = Self {
            hwnd,
            screen,
            primary_hwnd: hwnd,
            displays: vec![(hwnd.0 as isize, screen)],
            renderer,
            cfg,
            wall: Default::default(),
            auto: !offline && config::auto(),
            dock_focus: None,
            apps: if offline {
                Apps::offline()
            } else {
                Apps::new(&data)
            },
            sound: if offline || review {
                Sound::offline()
            } else {
                Sound::new()
            },
            tray: Default::default(),
            devices: crate::devices::Devices::new(safe),
            link_page: Default::default(),
            radio_choice: Default::default(),
            spaces: crate::workspaces::Spaces::new(&data, safe || offline),
            pointer_confirm: false,
            pointer_state: Default::default(),
            desktop_menu: None,
            wave: Default::default(),
            wave_picker: Default::default(),
            shelf_hover: false,
            shelf_glow: 0.,
            shelf_count: 0,
            shelf: crate::shelf::Shelf::new(),
            file_preview: None,
            sizing: Default::default(),
            colors: Default::default(),
            clips: crate::clips::Clips::new(&data, safe),
            center: Default::default(),
            gallery: Default::default(),
            themes: Default::default(),
            notices: crate::notices::Center::new(safe),
            routing: Default::default(),
            output_back: "",
            planner: Planner::new(&data),
            data,
            status: Status::default(),
            info: if safe {
                mpsc::channel().1
            } else {
                Status::spawn()
            },
            pip: Choice::default(),
            mini_bar: Default::default(),
            lang: if offline {
                "RU".into()
            } else {
                system::locale(unsafe { GetForegroundWindow() })
            },
            tx,
            rx,
            keys: None,
            guard: None,
            session: now,
            motion: Motion::new([Place::default(); N], now),
            shown: [Place::default(); N],
            layers: std::array::from_fn(|_| None),
            old: std::array::from_fn(|_| None),
            page: "",
            changed: STRIP,
            redraw: true,
            running: true,
            visible: true,
            secondary_visible: false,
            visibility: Default::default(),
            external: unsafe { GetForegroundWindow() },
            previous_window: None,
            prior_window: None,
            return_after: now,
            editor: Editor::default(),
            press: None,
            hover: String::new(),
            pointer: (-100., -100.),
            tip: String::new(),
            hover_at: now,
            hover_fx: now,
            next_poll: now,
            next_tick: now,
            next_second: now,
            next_media: now,
            next_caret: now,
            clock_key: -1,
            toast: None,
            menu: None,
            peek: None,
            peek_suppress: String::new(),
            menu_anchor: (0., 0.),
            pause_until: None,
            owned_focus: false,
            opened: now,
            safe,
            review,
            tray_pending: false,
            browser_pending: false,
            pip_action: None,
            episode_pending: None,
            episode_serial: 0,
            first_frame: None,
            stats: Default::default(),
            ready_tray: false,
            drop_targets: 0,
            frame_count: 0,
            row_presented: false,
            can_reuse: false,
            overlays: None,
            unpresented: 0,
            small_frames: 0,
        };
        this.apps.set_interactive(!safe);
        this.apps.buttons = this.cfg.taskbar.buttons;
        this.sync_sizes();
        let row = this.target_row();
        this.shown = row;
        this.motion = Motion::new(row, now);
        Ok(this)
    }
    pub fn activate_guard(&mut self) -> std::io::Result<()> {
        if !self.safe {
            self.keys = Some(Keys::new(self.hwnd, self.cfg.start_key));
            self.guard = Some(Guard::launch(self.hwnd)?);
        }
        Ok(())
    }
    pub fn expanded(&self) -> Option<usize> {
        if self.floating_page() || self.page.is_empty() {
            None
        } else {
            Some(slot(self.page))
        }
    }
    pub fn widths(&self) -> [f32; N] {
        let o = &self.cfg;
        let mut widths = [0.; N];
        for (i, w) in widths.iter_mut().enumerate() {
            if i != MUSIC && !present(i, o.music, o.islands, self.devices.state.portable) {
                continue;
            }
            *w = match i {
                APPS => self.dock_start() + 7. + self.apps.width(),
                MUSIC => 254.,
                DATE => views::date_width(o, &self.planner.timer_label()),
                POWER => 72.,
                LANG => 44.,
                _ => 40.,
            };
        }
        widths
    }
    pub fn geometry(&self) -> Geometry {
        Geometry {
            screen: self.screen.logical(),
            widths: self.widths(),
            bottom: self.cfg.bottom,
            islands: self.cfg.islands,
            sizes: self.cfg.sizes,
            left: self.cfg.taskbar.left,
            flat: self.cfg.flat,
            order: self.cfg.sequence(),
            top: self.cfg.arrangement.top,
            groups: self.cfg.arrangement.groups,
            music: self.cfg.music,
            active: self.expanded().map(|k| (k, body(self.page))),
            reserve: self.screen.reserved,
        }
    }
    /// Idle layout in this monitor's coordinate system. The active monitor
    /// can have a different number of unpinned apps and separate buttons.
    pub(crate) fn idle_for(&self, screen: Screen) -> Geometry {
        let mut g = self.geometry();
        g.active = None;
        g.screen = screen.logical();
        g.reserve = screen.reserved;
        g.widths[APPS] = self.dock_start() + 7. + self.apps.projection_width(screen);
        g
    }
    pub(crate) fn target_row(&self) -> Row {
        let mut row = self.geometry().row();
        for (i, p) in row.iter_mut().enumerate() {
            if i == APPS
                || self.expanded() != Some(i)
                || self.page == "tray"
                || self.cfg.sizes.menus != 100
            {
                *p = p.aligned(self.screen.dpi);
            } else {
                p.bottom = (p.bottom * self.screen.dpi).round() / self.screen.dpi;
            }
        }
        row
    }
    pub fn dirty(&mut self, i: usize) {
        if i == APPS && self.centered() {
            self.changed |= OVERLAY;
        }
        if i <= crate::peek::SLOT {
            self.changed |= if i == CONTROL { SYSTEM } else { 1 << i };
        } else {
            self.changed |= OVERLAY;
        }
        self.redraw = true;
    }
    pub fn repaint(&mut self) {
        self.changed = ALL_LAYERS;
        self.redraw = true;
    }
    pub fn dirty_page(&mut self) {
        if self.floating_page() {
            self.dirty(N);
        } else if let Some(i) = self.expanded() {
            self.dirty(i);
        }
    }
    pub fn reposition(&mut self, ms: u64, force: bool) {
        let now = Instant::now();
        let target = self.target_row();
        for (i, p) in target.iter().enumerate() {
            if self.motion.to[i].w != p.w || self.motion.to[i].h != p.h {
                self.dirty(i);
            }
        }
        if !force
            && self.motion.to.iter().zip(target).all(|(p, q)| {
                p.x == q.x
                    && p.bottom == q.bottom
                    && p.w == q.w
                    && p.h == q.h
                    && p.r == q.r
                    && p.alpha == q.alpha
            })
        {
            return;
        }
        // A newly opened window can make the row shrink to fit even
        // without a slider change. Refresh the actual height in the editor.
        if self.page == "sizes" || self.page == "arrange" || self.centered() {
            self.dirty(N);
        }
        self.hide_peek();
        self.motion.calm = self.cfg.calm;
        self.motion.spring = self.cfg.spring_enabled() && ms == MS;
        self.motion.transition(
            self.shown,
            target,
            now,
            if !self.cfg.motion {
                0
            } else if self.cfg.calm {
                ms * 9 / 10
            } else if self.motion.spring && self.expanded().is_some() {
                SPRING_MS
            } else {
                ms
            },
        );
        self.first_frame = Some(now);
        self.redraw = true;
    }
    pub fn reset_screen(&mut self, new: Screen) -> Result<()> {
        if self.press.is_some() {
            self.cancel_press()
        }
        self.apps.window_fx.cancel();
        self.hide_peek();
        if self.screen.canvas() != new.canvas() || self.screen.dpi != new.dpi {
            let (w, h, x, y) = new.canvas();
            self.renderer = Renderer::new(w, h, x, y, new.dpi)?;
            self.center = Default::default();
            self.layers = std::array::from_fn(|_| None);
            self.old = std::array::from_fn(|_| None);
            self.menu = None;
            self.toast = None;
        }
        self.row_presented = false;
        self.can_reuse = false;
        self.overlays = None;
        self.unpresented = 0;
        self.screen = new;
        self.visibility = Default::default();
        self.repaint();
        self.reposition(0, true);
        Ok(())
    }
    pub fn is_planner(&self) -> bool {
        matches!(self.page, "clock" | "notes" | "calendar" | "calc")
    }
    pub fn is_apps(&self) -> bool {
        matches!(self.page, "launcher" | "windows" | "search" | "appmenu")
    }
    pub fn clear_tip(&mut self) {
        if self.toast.as_ref().is_some_and(|t| !t.sticky) {
            self.toast = None;
            self.redraw = true;
        }
        self.tip.clear();
    }
    pub fn remember_window(&mut self, h: HWND) {
        if h.is_invalid() || h == self.hwnd {
            return;
        }
        let pid = shell::pid(h);
        if pid == 0 || pid == std::process::id() {
            return;
        }
        self.external = h;
        // Never nominate a temporary tool window or a thumbnail as the
        // destination of keyboard input when the current menu is dismissed.
        if self.previous_window == Some((h, pid)) {
            return;
        }
        unsafe {
            let exstyle = GetWindowLongW(h, GWL_EXSTYLE) as u32;
            if exstyle & (WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0) != 0
                || !IsWindowVisible(h).as_bool()
                || IsIconic(h).as_bool()
            {
                return;
            }
            if matches!(
                shell::class(h).as_str(),
                "Orbita.Rust.Review.2"
                    | "Shell_TrayWnd"
                    | "Shell_SecondaryTrayWnd"
                    | "Progman"
                    | "WorkerW"
            ) {
                return;
            }
        }
        self.prior_window = self.previous_window.replace((h, pid));
    }
    pub fn return_keyboard(&mut self) {
        if self.safe || !self.page.is_empty() || self.press.is_some() {
            return;
        }
        unsafe {
            if GetForegroundWindow() != self.hwnd {
                return;
            }
            for (h, pid) in [self.previous_window, self.prior_window]
                .into_iter()
                .flatten()
            {
                if pid != 0
                    && shell::pid(h) == pid
                    && IsWindowVisible(h).as_bool()
                    && !IsIconic(h).as_bool()
                    && GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE.0 == 0
                {
                    let mut cloaked = 0u32;
                    let _ = windows::Win32::Graphics::Dwm::DwmGetWindowAttribute(
                        h,
                        windows::Win32::Graphics::Dwm::DWMWA_CLOAKED,
                        (&raw mut cloaked).cast(),
                        4,
                    );
                    if cloaked == 0
                        && GetForegroundWindow() == self.hwnd
                        && SetForegroundWindow(h).as_bool()
                    {
                        return;
                    }
                }
            }
            if GetForegroundWindow() == self.hwnd {
                let _ = SetFocus(None);
                let _ = SetActiveWindow(HWND::default());
            }
        }
    }
    fn focus_menu(&mut self) {
        if !self.safe || self.review {
            let fg = unsafe { GetForegroundWindow() };
            self.remember_window(fg);
            unsafe {
                let _ = SetForegroundWindow(self.hwnd);
                let _ = SetFocus(Some(self.hwnd));
            }
            self.owned_focus = unsafe { GetForegroundWindow() == self.hwnd };
        }
    }
    pub(crate) fn launcher_key(&mut self, dragging: bool) {
        if !dragging {
            self.hotkey(0);
            return;
        }
        // A tile is already being moved within the menu. Preserve capture.
        if self.press.is_some() && self.apps.pin_dragging() {
            return;
        }
        // Leave the source in charge of the OLE drag. Opening the launcher
        // must not take keyboard focus, capture or synthesize a mouse-up.
        self.apps.launcher_drop = true;
        self.switch("launcher");
        self.dirty(APPS);
    }
    pub(crate) fn track_launcher_drop(&mut self, pressed: bool, cancelled: bool) -> bool {
        if !self.apps.launcher_drop {
            return false;
        }
        if cancelled {
            self.close(false);
            return true;
        }
        if !pressed {
            self.apps.launcher_drop = false;
            self.dirty(APPS);
            if self.page == "launcher" && self.apps.pin_cursor.is_none() {
                self.focus_menu();
            }
        }
        true
    }
    pub fn switch(&mut self, id: &'static str) {
        if id != "launcher" {
            self.apps.launcher_drop = false;
        }
        self.end_dock_focus(false);
        self.hide_peek();
        self.mini_bar.hide();
        if id == self.page && id != "appmenu" {
            return;
        }
        if self.pause_until.is_some() {
            self.native(false);
        }
        let now = Instant::now();
        if self.toast.as_ref().is_some_and(|n| n.banner.is_some()) {
            self.toast = None;
        }
        let prior = self.expanded();
        let was = self.page;
        self.prepare_center(id);
        if was == "clips" {
            self.clips.close();
        }
        if matches!(was, "launcher" | "search") && was != id {
            self.apps.stop_search();
        }
        if was == "appmenu" && id != "appmenu" {
            self.apps.clear_context();
        }
        self.radio_choice.clear();
        if was == "tray" {
            self.tray.close()
        }
        if id == "tray" {
            if self.safe {
                self.tray.demo()
            } else {
                self.tray.open(self.tx.clone());
            }
        }
        self.pointer_confirm = false;
        self.notices.reset_confirmation();
        if id == "gallery" {
            self.gallery.open();
        }
        if id == "spaces" {
            self.spaces.open();
        }
        if id == "themes" {
            self.themes.open(&self.cfg);
        }
        if id == "notices" {
            self.notices.open();
        }
        if crate::quick::device_page(id) {
            self.devices.tick(self.screen, true);
        }
        if id == "outputs" {
            self.output_back = if matches!(was, "music" | "controls" | "links") {
                was
            } else {
                ""
            };
            if self.safe {
                self.routing.open();
                self.routing.demo()
            } else {
                self.routing.open();
            }
        }
        if self.is_planner() {
            self.planner.close();
        }
        if matches!(was, "music" | "pip") || matches!(id, "music" | "pip") {
            self.pip.reset();
        }
        self.clear_tip();
        self.hover.clear();
        self.editor.reset();
        self.menu = None;
        if self.press.is_some() {
            self.cancel_press();
        }
        self.page = id;
        if id == "clips" {
            self.clips.open();
            self.editor.focus("clips:search", "");
        }
        if id == "wave" {
            self.open_wave_picker(was);
        } else if id == "sizes" {
            self.sizing.open(&self.cfg);
        } else if id == "colors" {
            self.colors.open(&self.cfg);
        }
        let active = self.expanded();
        for i in 0..N {
            // The last *presented* frame decides what to freeze. A busy UI thread
            // can pass the timer deadline before the final frame reaches DWM.
            if self.old[i].is_some() {
                let mut at = self.shown[i];
                at.bottom += if self.cfg.arrangement.top[i] {
                    -self.visibility.presented
                } else {
                    self.visibility.presented
                };
                self.old[i] = self.renderer.freeze(at);
            } else if Some(i) == prior || Some(i) == active {
                self.old[i] = self.layers[i].as_ref().map(|l| l.bmp.clone());
            } else {
                self.old[i] = None;
            }
        }
        let mut response = vec![];
        if self.is_planner() {
            response = self.planner.open(id);
        } else if self.is_apps() {
            response = self.apps.open(id);
        } else if matches!(id, "music" | "pip") && !self.safe {
            self.pip.poll(&self.sound, id, self.external, now);
        }
        if !id.is_empty() {
            self.visibility
                .open(now, self.cfg.auto_hide && self.cfg.motion);
            self.visible = true;
            self.opened = now;
            if !self.apps.launcher_drop {
                self.focus_menu();
            }
        } else {
            self.owned_focus = false;
        }
        self.repaint();
        self.reposition(
            if matches!(id, "appmenu" | "sizes" | "colors")
                || matches!(was, "appmenu" | "sizes" | "colors")
            {
                148
            } else {
                MS
            },
            true,
        );
        self.stats.start(was, id, self.shown);
        self.execute(response);
    }
    pub fn close(&mut self, focus: bool) {
        if self.page.is_empty() {
            return;
        }
        self.switch("");
        self.return_after = Instant::now() + Duration::from_millis(330);
        if focus {
            self.return_keyboard();
        }
    }
    pub fn toggle(&mut self, id: &'static str) {
        if self.page == id {
            self.close(true)
        } else {
            self.switch(id)
        }
    }
    pub fn notice(&mut self, message: &str, sticky: bool) {
        if message.is_empty() {
            return;
        }
        let (sw, _) = self.screen.logical();
        let message = if sticky {
            crate::i18n::tr(message)
        } else {
            message
        };
        let ems: f32 = message
            .chars()
            .map(|c| if c >= '\u{2e80}' { 13. } else { 7. })
            .sum();
        let width = (ems + 30.).clamp(90., 670.).min((sw - 10.).max(1.));
        let mut ui = Ui::new(width, 34., self.cfg.color());
        ui.raw_center(10., 0., width - 20., 34., message, 12.6, WHITE, 500);
        let mut x = if sticky {
            (sw - width) / 2.
        } else {
            self.pointer.0 - width / 2.
        };
        x = x.clamp(5., (sw - width - 5.).max(5.));
        let bottom = self.feedback_bottom(sticky);
        if let Ok(layer) = self.renderer.texture(ui, 0., &mut self.editor) {
            self.toast = Some(Notice {
                layer,
                place: Place {
                    x: x.round(),
                    bottom: bottom.round(),
                    w: width,
                    h: 34.,
                    r: 12.,
                    alpha: 1.,
                },
                until: Instant::now() + Duration::from_millis(if sticky { 2400 } else { 3300 }),
                sticky,
                banner: None,
            });
            self.redraw = true;
        }
    }
    pub fn toast(&mut self, s: &str) {
        self.hide_peek();
        self.notice(s, true);
    }
    pub fn native(&mut self, yes: bool) {
        if self.safe {
            return;
        }
        if yes {
            self.close(true);
        }
        self.pause_until = yes.then(|| Instant::now() + Duration::from_secs(16));
        if let Some(g) = self.guard.as_ref() {
            g.pause(yes);
        }
        if let Some(keys) = self.keys.as_ref() {
            keys.enable(!yes && self.cfg.start_key);
        }
        self.visible = !yes;
        self.apply_personal();
        if yes {
            self.toast("Панель Windows на 16 секунд   ·   Ctrl + Alt + F10 для возврата");
        } else {
            self.toast = None;
        }
        self.redraw = true;
    }
}
