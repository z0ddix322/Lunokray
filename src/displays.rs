//! One application model, guard, media session and keyboard owner. Each physical
//! display has its own stationary HWND, Direct2D resources and hit map. Only the
//! display receiving input needs to host a menu or animated pointer state.
mod drops;
use crate::{
    bar::Bar,
    edit::Editor,
    graphics::{Layer, Renderer},
    layout::*,
    shell::{self, Screen},
    ui::Ui,
};
use std::time::{Duration, Instant};
use windows::{
    Win32::{Foundation::*, UI::WindowsAndMessaging::*},
    core::Result,
};

struct View {
    h: HWND,
    screen: Screen,
    renderer: Renderer,
    layers: [Option<Layer>; N],
    row: Row,
    palette: crate::panel_color::Palette,
    visible: bool,
    visibility: crate::visibility::Visibility,
    dirty: Mask,
    next: Instant,
}
impl View {
    fn new(h: HWND, screen: Screen) -> Result<Self> {
        let (w, hg, x, y) = screen.canvas();
        Ok(Self {
            h,
            screen,
            renderer: Renderer::new(w, hg, x, y, screen.dpi)?,
            layers: std::array::from_fn(|_| None),
            row: Row::default(),
            palette: Default::default(),
            visible: false,
            visibility: Default::default(),
            dirty: STRIP,
            next: Instant::now(),
        })
    }
    fn paint(&mut self, bar: &mut Bar, now: Instant, force: bool) -> Result<()> {
        if !force
            && now < self.next
            && !self.visibility.moving()
            && !(self.visible && bar.wave.mask & (1 << MUSIC) != 0)
        {
            return Ok(());
        }
        let switched = bar.apps.select_projection(self.screen);
        let result = self.paint_projection(bar, now, force);
        if switched {
            bar.apps.select_projection(bar.screen);
        }
        result
    }
    fn paint_projection(&mut self, bar: &mut Bar, now: Instant, force: bool) -> Result<()> {
        self.next = now
            + Duration::from_millis(if bar.page == "colors" {
                16
            } else if bar.cfg.auto_hide {
                32
            } else {
                72
            });
        self.visibility.update(
            now,
            self.screen,
            &bar.cfg,
            crate::visibility::Activity {
                safe: bar.safe,
                portable: bar.devices.state.portable,
                paused: bar.pause_until.is_some(),
                ..Default::default()
            },
        );
        let visible = self.visibility.visible();
        let slide = self.visibility.offset(self.screen);
        let moving = slide != self.visibility.presented;
        let layout = bar.idle_for(self.screen);
        let mut row = layout.row();
        for p in &mut row {
            *p = p.aligned(self.screen.dpi);
        }
        let material = self.renderer.set_glass(bar.cfg.material(), bar.cfg.color());
        let changed_fill = self
            .palette
            .sections
            .iter()
            .zip(bar.cfg.panel_colors.sections)
            .enumerate()
            .fold(0, |mask, (i, (a, b))| {
                mask | if *a == b {
                    0
                } else if i == CONTROL {
                    SYSTEM
                } else {
                    1 << i
                }
            });
        let full = force || material || visible != self.visible || self.row != row;
        if full {
            self.dirty = STRIP;
        } else {
            self.dirty |= changed_fill;
        }
        let wave = bar.wave.mask & (1 << MUSIC);
        if !full && (!visible || self.dirty == 0 && !moving && wave == 0) {
            return Ok(());
        }
        if visible {
            let mut editor = Editor::default();
            for (i, &w) in layout.widths.iter().enumerate() {
                if w == 0. {
                    self.layers[i] = None;
                    self.dirty &= !(1 << i);
                    continue;
                }
                if self.dirty & (1 << i) == 0 && self.layers[i].is_some() {
                    continue;
                }
                let mut ui = Ui::new(w, HEIGHT, bar.cfg.color());
                ui.time = now.saturating_duration_since(bar.session).as_secs_f64();
                ui.motion = false;
                let ui = bar.strip_scene(i, ui, None);
                // A pointer animation on the other screen can invalidate this
                // block without actually changing any of its visible pixels.
                if !full
                    && let Some(layer) = self.layers[i].as_mut()
                    && layer.ui.hover.is_empty()
                    && layer.ui.pressed.is_empty()
                    && layer.ui.ops == ui.ops
                {
                    layer.ui = ui; // keep hit targets current even for identical art
                    // A paint change can use the existing foreground bitmap
                    // but the surface underneath it still needs a redraw.
                    if changed_fill & (1 << i) == 0 {
                        self.dirty &= !(1 << i);
                    }
                    continue;
                }
                self.layers[i] =
                    Some(
                        self.renderer
                            .texture_for(ui, 0., &mut editor, Some(row[i]))?,
                    );
            }
        }
        self.dirty |= wave;
        if !full && self.dirty == 0 && !moving {
            return Ok(());
        }
        let dirty = if full {
            None
        } else if moving || slide > 0. {
            self.renderer.region(
                row.into_iter()
                    .enumerate()
                    .map(|(i, p)| self.visibility.sweep(p, slide, bar.cfg.arrangement.top[i])),
            )
        } else {
            self.renderer.region(
                row.iter()
                    .copied()
                    .enumerate()
                    .filter(|(i, _)| self.dirty & (1 << i) != 0)
                    .map(|(_, p)| p),
            )
        };
        self.renderer.set_clip(dirty);
        self.renderer.begin();
        if visible {
            let painted: Row = std::array::from_fn(|i| {
                self.visibility
                    .translated(row[i], self.screen, bar.cfg.arrangement.top[i])
            });
            bar.cfg.paint_strip(&self.renderer, painted, None, None);
            for (i, (&p, layer)) in painted.iter().zip(&self.layers).enumerate() {
                if let Some(l) = layer {
                    self.renderer.composite(&l.bmp, p, 1.)?;
                    if i == MUSIC {
                        bar.player_wave(&self.renderer, p, false)?;
                    }
                }
            }
        }
        self.renderer.finish()?;
        if !bar.safe || bar.review {
            self.renderer.surface.show(self.h, dirty.as_ref())?;
        }
        self.palette = bar.cfg.panel_colors;
        self.visible = visible;
        self.visibility.presented = slide;
        self.visibility.blank = !visible;
        self.row = row;
        self.dirty = 0;
        Ok(())
    }
    fn sync(&mut self, bar: &mut Bar, now: Instant, force: bool) -> Result<()> {
        // A Direct2D target can become invalid on a display change. Rebuild only
        // this display's resources, keeping the other hit maps and HWNDs.
        if let Err(e) = self.paint(bar, now, force) {
            if shell::pid(self.h) != std::process::id() {
                return Err(e);
            }
            *self = Self::new(self.h, self.screen)?;
            self.paint(bar, now, true)?;
        }
        Ok(())
    }
    fn select(&mut self, bar: &mut Bar) -> Result<()> {
        let now = Instant::now();
        let reusable = bar.can_reuse
            && bar.page.is_empty()
            && bar.press.is_none()
            && !bar.motion.moving(now)
            && bar.first_frame.is_none();
        bar.apps.window_fx.cancel();
        let pending = bar.changed & STRIP;
        if bar.press.is_some() {
            bar.cancel_press()
        }
        bar.close(true);
        bar.leave();
        bar.hide_peek();
        bar.pip.hide();
        bar.menu = None;
        bar.center = Default::default();
        bar.toast = None;
        bar.tip.clear();
        bar.peek_suppress.clear();
        bar.old.fill(None);
        bar.owned_focus = false;
        bar.apps.clear_zoom();
        // Bring any pending media, application or layout changes up to date
        // before the first hit test at the destination DPI.
        self.dirty |= pending;
        self.next = now;
        self.sync(bar, now, false)?;
        let clear = (bar.changed & STRIP) | (1 << APPS) | (1 << MUSIC);
        std::mem::swap(&mut self.h, &mut bar.hwnd);
        std::mem::swap(&mut self.screen, &mut bar.screen);
        if bar.apps.select_projection(bar.screen) {
            bar.apps.reset_projection_motion();
        }
        std::mem::swap(&mut self.renderer, &mut bar.renderer);
        std::mem::swap(&mut self.layers, &mut bar.layers);
        std::mem::swap(&mut self.visible, &mut bar.visible);
        std::mem::swap(&mut self.visibility, &mut bar.visibility);
        std::mem::swap(&mut self.row, &mut bar.shown);
        bar.motion = Motion::new(bar.shown, now);
        bar.first_frame = None;
        bar.next_poll = now;
        if let Some(last) = bar.stats.recent.back_mut() {
            last.finished = true;
        }
        // The freshly selected bar has a complete, stationary strip already.
        // Leave that surface intact until input invalidates a specific block.
        bar.changed = 0;
        bar.redraw = false;
        bar.row_presented = bar.visible;
        bar.can_reuse = bar.visible;
        bar.overlays = None;
        bar.unpresented = 0;
        // The previous monitor only needs its hover cleared, unless it also
        // had a popup, animation, drag or fullscreen visibility change.
        self.dirty = clear;
        self.next = now;
        if unsafe { IsWindow(Some(self.h)).as_bool() } {
            self.sync(bar, now, !reusable)?;
        }
        Ok(())
    }
}
#[derive(Default)]
pub struct Displays {
    others: Vec<View>,
    owned: Vec<HWND>,
    poll: Option<Instant>,
    next_insets: Option<Instant>,
    drops: drops::Drops,
    edges: crate::desktop_edge::Edges,
}
fn includes(s: Screen, p: POINT) -> bool {
    (s.left..s.left + s.width).contains(&p.x) && (s.top..s.top + s.height).contains(&p.y)
}
/// Windows can relocate or hide a host during a display change even
/// when the monitor list has returned to its original configuration.
/// Repair the existing surface without taking focus or losing its menu.
fn ready(h: HWND, screen: Screen) -> bool {
    if shell::pid(h) != std::process::id()
        || !matches!(
            shell::class(h).as_str(),
            "Orbita.Rust.Desktop.2" | "Orbita.Rust.Screen.2" | "Orbita.Rust.Review.2"
        )
    {
        return false;
    }
    let (width, height, x, y) = screen.canvas();
    let placed = || unsafe {
        let mut r = RECT::default();
        IsWindowVisible(h).as_bool()
            && !IsIconic(h).as_bool()
            && GetWindowRect(h, &mut r).is_ok()
            && (r.right - r.left, r.bottom - r.top, r.left, r.top) == (width, height, x, y)
    };
    if placed() {
        return true;
    }
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        }
        SetWindowPos(
            h,
            None,
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOZORDER | SWP_SHOWWINDOW,
        )
        .is_ok()
            && placed()
    }
}
impl Displays {
    #[cfg(feature = "review")]
    pub fn check_surface(&self, h: HWND, expected: bool) {
        let v = self.others.iter().find(|v| v.h == h).unwrap();
        assert_eq!(v.visible, expected);
        assert!(unsafe { IsWindowVisible(v.h) }.as_bool());
        let painted = v
            .renderer
            .surface
            .pixels()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[3] != 0);
        assert_eq!(painted, expected);
    }
    pub(crate) fn select(&mut self, bar: &mut Bar, h: HWND) -> Result<()> {
        if bar.hwnd != h
            && shell::pid(h) == std::process::id()
            && let Some(view) = self.others.iter_mut().find(|v| v.h == h)
            && let Err(e) = view.select(bar)
        {
            // On failure view.h is always the inactive surface, both before
            // and after the swap. Never tear down the primary message owner.
            let failed = view.h;
            if failed == bar.primary_hwnd {
                return Err(e);
            }
            self.retire(bar, failed);
        }
        Ok(())
    }
    fn close_extra(h: HWND) {
        if shell::pid(h) == std::process::id() && shell::class(h) == "Orbita.Rust.Screen.2" {
            unsafe {
                let _ = DestroyWindow(h);
            }
        }
    }
    fn retire(&mut self, bar: &mut Bar, h: HWND) {
        self.drops.remove(h);
        self.others.retain(|v| v.h != h);
        self.owned.retain(|&w| w != h);
        bar.displays.retain(|&(raw, _)| raw != h.0 as isize);
        Self::close_extra(h);
        self.poll = None;
    }
    fn close_extras(&mut self) {
        self.drops.retire(&self.owned);
        self.others.clear();
        for h in self.owned.drain(..) {
            Self::close_extra(h);
        }
    }
    pub fn topology(&mut self, bar: &mut Bar, now: Instant, force: bool) -> Result<()> {
        if (bar.safe && !bar.review) || !force && self.poll.is_some_and(|t| t > now) {
            return Ok(());
        }
        self.poll = Some(now + Duration::from_millis(1700));
        let mut monitors = Screen::all();
        if !bar.cfg.taskbar.all_screens {
            monitors.truncate(1);
        }
        if monitors.len() == bar.displays.len()
            && monitors
                .iter()
                .zip(&bar.displays)
                .all(|(s, (h, existing))| {
                    let mut before = *existing;
                    before.reserved = s.reserved;
                    before.reserved_top = s.reserved_top;
                    *s == before && ready(HWND(*h as _), *s)
                })
        {
            // A work-area adjustment is not a topology change. Keep the
            // active monitor, slider capture, menu and secondary hosts.
            for (s, (raw, existing)) in monitors.iter().zip(&mut bar.displays) {
                if (s.reserved, s.reserved_top) != (existing.reserved, existing.reserved_top) {
                    *existing = *s;
                    if *raw == bar.hwnd.0 as isize {
                        bar.screen = *s;
                    }
                    if let Some(view) = self.others.iter_mut().find(|v| v.h.0 as isize == *raw) {
                        view.screen = *s;
                    }
                }
            }
            return Ok(());
        }
        self.next_insets = None;
        bar.apps.window_fx.cancel();
        self.select(bar, bar.primary_hwnd)?;
        self.close_extras();
        let Some(&primary) = monitors.first() else {
            return Ok(());
        };
        if primary != bar.screen {
            bar.reset_screen(primary)?;
        }
        bar.displays = vec![(bar.primary_hwnd.0 as isize, primary)];
        for &s in monitors.iter().skip(1) {
            let Ok(h) = crate::extra_host(s) else {
                continue;
            };
            let view = View::new(h, s).and_then(|mut v| {
                v.paint(bar, Instant::now(), true)?;
                Ok(v)
            });
            if let Ok(v) = view {
                unsafe {
                    let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
                }
                if unsafe { IsWindowVisible(h) }.as_bool() {
                    self.owned.push(h);
                    self.others.push(v);
                    bar.displays.push((h.0 as isize, s));
                    continue;
                }
            }
            // Let the guard leave this display's native taskbar alone.
            unsafe {
                let _ = DestroyWindow(h);
            }
        }
        Ok(())
    }
    pub fn sliding(&self) -> bool {
        self.others.iter().any(|v| v.visibility.moving())
    }
    pub fn refresh(&mut self, bar: &mut Bar, now: Instant) -> Result<()> {
        for view in &mut self.others {
            view.dirty |= bar.changed & STRIP;
            if now >= view.next
                && view.h != bar.primary_hwnd
                && shell::pid(view.h) != std::process::id()
            {
                let h = view.h;
                self.retire(bar, h);
                break;
            }
            if let Err(e) = view.sync(bar, now, false) {
                let h = view.h;
                if h == bar.primary_hwnd {
                    return Err(e);
                }
                self.retire(bar, h);
                break;
            }
        }
        bar.secondary_visible = self.others.iter().any(|v| v.visible);
        if !bar.safe {
            if bar.guard.is_some()
                && !bar.press.as_ref().is_some_and(|p| p.is_drag || p.icon_drag)
                && bar.pause_until.is_none()
                && self.next_insets.is_none_or(|t| now >= t)
            {
                self.next_insets = Some(now + Duration::from_millis(100));
                let overlay = bar.cfg.overlay_windows || bar.cfg.auto_hide;
                for &(h, screen) in &bar.displays {
                    let idle = bar.idle_for(screen);
                    let wanted = idle.work_depth(screen, overlay);
                    let top = idle.depth(screen, overlay, true);
                    let handle = HWND(h as _);
                    if (shell::work_area::requested(handle) != Some(wanted)
                        || shell::work_area::requested_top(handle) != Some(top))
                        && shell::work_area::request(handle, wanted, top)
                    {
                        // The guard changes the work area without broadcasting
                        // WM_SETTINGCHANGE to the entire desktop. Observe it
                        // on the next guard cycle instead of the slow poll.
                        self.poll = Some(now + Duration::from_millis(330));
                    }
                }
            }
            self.refresh_drops(bar);
            let enabled = |visible: bool, v: &crate::visibility::Visibility| {
                bar.cfg.taskbar.desktop
                    && bar.pause_until.is_none()
                    && visible
                    && !v.fullscreen
                    && !v.moving()
                    && v.presented == 0.
            };
            let upper = !bar
                .cfg
                .arrangement
                .edges(bar.cfg.music, bar.cfg.islands, bar.devices.state.portable)
                .1;
            let height = |row: &Row, screen: Screen| {
                row.iter()
                    .enumerate()
                    .find(|(slot, p)| {
                        bar.cfg.arrangement.top[*slot] == upper
                            && p.alpha >= 0.7
                            && p.h <= HEIGHT * 1.5
                    })
                    .map_or_else(|| bar.cfg.strip_height(screen.reserved), |(_, p)| p.h)
            };
            self.edges.sync(
                std::iter::once((
                    bar.hwnd,
                    bar.screen,
                    enabled(bar.visible, &bar.visibility),
                    height(&bar.shown, bar.screen),
                ))
                .chain(self.others.iter().map(|v| {
                    (
                        v.h,
                        v.screen,
                        enabled(v.visible, &v.visibility),
                        height(&v.row, v.screen),
                    )
                })),
                bar.cfg.bottom,
                upper,
            );
        }
        Ok(())
    }
    pub fn route(&mut self, bar: &mut Bar, m: &MSG) -> Result<bool> {
        if let Some(action) = self.edges.event(m) {
            self.select(bar, m.hwnd)?;
            if bar.hwnd == m.hwnd && !bar.safe && bar.visible && bar.cfg.taskbar.desktop {
                bar.end_dock_focus(false);
                match action {
                    crate::desktop_edge::Event::Desktop => {
                        crate::contextual::execute(bar, crate::contextual::Choice::Desktop)
                    }
                    crate::desktop_edge::Event::Menu => {
                        if !bar.page.is_empty() {
                            bar.close(false);
                        }
                        let (w, h) = bar.screen.logical();
                        let upper = !bar
                            .cfg
                            .arrangement
                            .edges(bar.cfg.music, bar.cfg.islands, bar.devices.state.portable)
                            .1;
                        bar.menu_anchor = (
                            w - 8.,
                            if upper {
                                bar.strip_inset()
                            } else {
                                h - bar.strip_inset()
                            },
                        );
                        crate::contextual::menu(bar, APPS, "");
                    }
                }
            }
            return Ok(true);
        }
        let command = matches!(
            m.message,
            WM_HOTKEY | shell::OPEN_WIN | shell::REQUEST | crate::OPEN_LOOK
        ) && m.hwnd == bar.primary_hwnd;
        if !self.others.is_empty() {
            if command && m.message != shell::REQUEST && bar.page.is_empty() && bar.press.is_none()
            {
                let mut pt = POINT::default();
                if unsafe { GetCursorPos(&mut pt) }.is_ok()
                    && let Some(&(h, _)) = bar.displays.iter().find(|(_, s)| includes(*s, pt))
                {
                    self.select(bar, HWND(h as _))?;
                }
            } else if m.hwnd != bar.hwnd
                && bar.press.is_none()
                && (matches!(
                    m.message,
                    WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_MOUSEWHEEL
                ) || m.message == WM_MOUSEMOVE && bar.page.is_empty())
            {
                self.select(bar, m.hwnd)?;
            }
        }
        Ok((command || m.hwnd == bar.hwnd) && crate::message(bar, m))
    }
}
impl Drop for Displays {
    fn drop(&mut self) {
        self.close_extras();
    }
}

#[cfg(test)]
#[test]
fn secondary_fill_updates_without_invalidating_unrelated_icons() {
    use crate::panel_color::Paint;
    let main = Screen {
        width: 1920,
        height: 1080,
        dpi: 1.,
        reserved: 48.,
        ..Default::default()
    };
    let mut bar = Bar::new(HWND::default(), main, Default::default(), true, false).unwrap();
    bar.cfg.glass = false;
    bar.cfg.auto_hide = false;
    bar.cfg.sizes.panel = 150;
    bar.cfg.sizes.icon = 32;
    bar.cfg.sizes.gap = 3;
    bar.cfg.sizes.spacing = 6;
    bar.sync_sizes();
    bar.apps.demo_catalogue();
    bar.switch("colors");
    for (width, height, dpi) in [(1920, 1080, 1.25), (3840, 2160, 2.), (1280, 720, 1.5)] {
        let screen = Screen {
            width,
            height,
            dpi,
            left: -width,
            ..main
        };
        let mut v = View::new(HWND::default(), screen).unwrap();
        let mut now = Instant::now();
        bar.cfg.panel_colors = Default::default();
        v.paint(&mut bar, now, true).unwrap();
        let sample = |v: &View, slot: usize| {
            let p = v.row[slot];
            let surface = &v.renderer.surface;
            let i = 4
                * ((p.bottom * dpi - p.h * dpi / 2.) as usize * surface.size.cx as usize
                    + ((p.x + 5.) * dpi) as usize);
            <[u8; 4]>::try_from(&surface.pixels()[i..i + 4]).unwrap()
        };
        let other = sample(&v, CONTROL);
        let original = v.row;
        for (transparency, expected) in [
            (0, 255u8),
            (20, 204),
            (51, 125),
            (70, 77),
            (100, 1),
            (0, 255),
        ] {
            bar.cfg.panel_colors.sections[DATE] = Some(Paint {
                rgb: 0x201040,
                transparency,
            });
            now += Duration::from_millis(17);
            assert_eq!(v.dirty, 0);
            v.paint(&mut bar, now, false).unwrap();
            let pixel = sample(&v, DATE);
            assert_ne!(pixel[3], 0);
            assert!(
                pixel[3].abs_diff(expected) <= 1,
                "dpi={dpi}, transparency={transparency}, {pixel:?}"
            );
            if transparency == 0 {
                assert_eq!(pixel, [64, 16, 32, 255]);
            }
            assert_eq!(sample(&v, CONTROL), other);
            assert_eq!(v.row, original);
        }
    }
}
