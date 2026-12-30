use crate::{bar::Bar, graphics::Layer, layout::*, ui::*, views};
use std::time::{Duration, Instant};
use windows::core::Result;
impl Bar {
    pub(crate) fn strip_scene(&mut self, slot: usize, mut ui: Ui, frame: Option<Instant>) -> Ui {
        let theme = self.theme_choice(slot, "");
        ui.accent = theme.color(self.cfg.accent);
        match slot {
            APPS => {
                self.apps.badges = self.cfg.taskbar.badges;
                self.apps.flash = self.cfg.taskbar.flash;
                views::apps(
                    &mut ui,
                    &mut self.apps,
                    frame,
                    &self.cfg.taskbar,
                    self.cfg.sizes.icon,
                );
            }
            MUSIC => {
                self.sound.pill(&mut ui, self.pip.quick(), &self.apps);
                self.pip.pill(&mut ui);
            }
            CONTROL if self.cfg.islands => crate::islands::strip(
                &mut ui,
                &self.sound,
                &self.status,
                &self.devices.state,
                self.safe,
                self.notices.unread(),
            ),
            CONTROL => views::system(
                &mut ui,
                &self.lang,
                &self.sound,
                &self.status,
                self.notices.unread(),
            ),
            DATE => views::date(&mut ui, &self.cfg, &self.planner.timer_label()),
            _ => {}
        }
        if frame.is_some()
            && let Some(state) = &self.dock_focus
            && let Some(hit) = ui.hits.iter().find(|h| h.id == state.id)
        {
            let r = hit.rect;
            ui.rect(r.x + 1., r.y + 2., r.w - 2., r.h - 4., 9., 0x35ffffff);
            ui.rect(r.x + 5., r.y + r.h - 4., r.w - 10., 2.5, 1.25, ui.accent);
        }
        if let Some(paint) = self.cfg.panel_colors.sections[slot] {
            paint.foreground(&mut ui, slot);
        } else {
            theme.decorate(&mut ui, 0., self.cfg.glass, None);
        }
        ui
    }
    pub(crate) fn scene(&mut self, slot: usize, w: f32, h: f32, page: &str, now: Instant) -> Ui {
        let theme = self.theme_choice(slot, page);
        let mut ui = Ui::new(w, h, theme.color(self.cfg.accent));
        ui.focus = self.editor.focus.clone();
        ui.time = now.saturating_duration_since(self.session).as_secs_f64();
        ui.motion = self.cfg.motion;
        ui.calm = self.cfg.calm;
        ui.hover = self.hover.clone();
        if let Some(press) = &self.press
            && !press.is_drag
            && !press.icon_drag
        {
            ui.pressed = press.target.id.clone();
        }
        if page.is_empty() {
            return self.strip_scene(slot, ui, Some(now));
        }
        let mut ui = self.page_content(ui, page, now, theme.design);
        if page == "appmenu" {
            let style = self.context_style();
            if style.paint.is_some() {
                style.dock_content(&mut ui);
                return ui;
            }
            if theme == style.theme {
                style.dock_content(&mut ui);
            }
        } else if let Some(paint) = self.cfg.panel_colors.sections[slot] {
            theme.tinted(&mut ui, paint);
            return ui;
        }
        theme.decorate(
            &mut ui,
            if page == "appmenu" { 10. } else { MARGIN },
            self.cfg.glass,
            self.theme_wallpaper(),
        );
        ui
    }
    pub(crate) fn page_content(&mut self, mut ui: Ui, page: &str, now: Instant, design: u8) -> Ui {
        match page {
            "launcher" | "search" | "windows" | "appmenu" => self.apps.draw(&mut ui, page),
            "clock" | "notes" | "calc" | "calendar" => self.planner.draw(&mut ui, page),
            "music" => {
                self.sound.player(&mut ui, self.pip.quick().is_some());
                self.pip.music(&mut ui);
            }
            "personal" => crate::personal::draw(self, &mut ui),
            "pointers" => crate::pointers::view::draw(self, &mut ui),
            "sizes" => self.draw_sizes(&mut ui),
            "colors" => self.draw_colors(&mut ui),
            "spaces" => crate::workspaces::draw(self, &mut ui),
            "controls" => crate::control_styles::draw(self, &mut ui, design),
            "gallery" => self.draw_gallery(&mut ui, now),
            "links" | "quick_power" => self.draw_quick(&mut ui, page),
            "themes" => self.themes.draw(&mut ui, &self.cfg, self.theme_wallpaper()),
            "notices" | "notices_access" => self.notices.draw(&mut ui, &self.cfg, page),
            "look" => views::appearance(&mut ui, &self.cfg, self.auto, &self.wall),
            "taskbar" => crate::taskbar::settings(&mut ui, &self.cfg.taskbar),
            "system_tools" => crate::system_tools::draw(&mut ui),
            "style" => crate::style::desktop(&mut ui, &self.cfg, &self.wall),
            "wallfiles" => crate::style::library(&mut ui, &self.cfg, &self.wall),
            "hub" => views::hub(&mut ui, &self.planner, &self.status),
            "pip" => self.pip.draw(&mut ui),
            "tray" => self.tray.draw(&mut ui),
            "outputs" => self.routing.draw(
                &mut ui,
                &self.sound,
                self.safe,
                !self.output_back.is_empty(),
            ),
            "hotkeys" => views::hotkeys(
                &mut ui,
                self.keys.as_ref().is_some_and(|k| k.active()),
                self.keys.as_ref().map(|k| k.labels).unwrap_or(["—"; 10]),
            ),
            _ => {}
        }
        ui
    }
    pub fn render_layers(&mut self, now: Instant) -> Result<()> {
        self.build_peek()?;
        if self.changed == 0 {
            return Ok(());
        }
        let widths = self.widths();
        for (i, width) in widths.iter().enumerate() {
            if self.changed & (1 << i) == 0 {
                continue;
            }
            let expanded = self.expanded() == Some(i);
            let id = if expanded { self.page } else { "" };
            let (w, h) = if expanded { body(id) } else { (*width, HEIGHT) };
            let ui = self.scene(i, w, h, id, now);
            let pad = if expanded { MARGIN } else { 0. };
            let place = (i == APPS || !expanded || id == "tray" || self.cfg.sizes.menus != 100)
                .then_some(self.motion.to[i]);
            self.layers[i] = Some(
                self.renderer
                    .texture_for(ui, pad, &mut self.editor, place)?,
            );
        }
        if matches!(self.page, "sizes" | "colors")
            && (self.changed & 16 != 0 || self.menu.is_none())
        {
            let (w, h) = body(self.page);
            let ui = self.scene(CONTROL, w, h, self.page, now);
            let place = crate::sizing::place(self.screen.logical(), self.screen.dpi);
            let layer = self
                .renderer
                .texture_for(ui, MARGIN, &mut self.editor, Some(place))?;
            self.menu = Some((layer, place));
        }
        if self.page == "appmenu" && (self.changed & 16 != 0 || self.menu.is_none()) {
            let (w, h) = self.apps.menu_size();
            let (w, h) = (w.max(8.), h.max(8.));
            let ui = self.scene(4, w, h, "appmenu", now);
            let (sw, sh) = self.screen.logical();
            let inset = self.strip_inset() + 8.;
            let scale = self
                .cfg
                .sizes
                .menu_scale()
                .min((sh - inset - 16.).max(1.) / (h + 20.))
                .min((sw - 30.) / (w + 20.));
            let (w, h) = ((w + 20.) * scale, (h + 20.) * scale);
            let x = (self.menu_anchor.0 - w / 2.)
                .clamp(7., (sw - w - 7.).max(7.))
                .round();
            let place = Place {
                x,
                bottom: sh - inset,
                w,
                h,
                r: self.context_style().radius * scale,
                alpha: 1.,
            }
            .aligned(self.screen.dpi);
            let layer = self
                .renderer
                .texture_for(ui, 10., &mut self.editor, Some(place))?;
            self.menu = Some((layer, place));
        }
        self.changed = 0;
        Ok(())
    }
    fn paint_one(&self, i: usize, p: Place, progress: f32) -> Result<()> {
        if p.alpha < 0.005 {
            return Ok(());
        }
        let over = !self.hover.is_empty()
            && self.layers[i]
                .as_ref()
                .is_some_and(|l| l.ui.hits.iter().any(|h| h.id == self.hover))
            && self.expanded() != Some(i);
        self.renderer
            .bar_backdrop(p, over, self.cfg.islands, self.cfg.panel_colors.sections[i]);
        if let Some(old) = &self.old[i]
            && progress < 1.
        {
            let smooth = |z: f32| {
                let a = z.clamp(0., 1.);
                a * a * (3. - 2. * a)
            };
            let leaving = 1. - smooth(progress * 2.9);
            let entering = smooth((progress - 0.09) * 1.62);
            self.renderer.reveal(
                old,
                p,
                self.motion.from[i],
                leaving,
                if self.motion.calm {
                    1.
                } else {
                    0.975 + 0.025 * leaving
                },
            )?;
            if let Some(layer) = &self.layers[i] {
                self.renderer.reveal(
                    &layer.bmp,
                    p,
                    if self.motion.spring
                        && p.h > self.motion.to[i].h
                        && self.motion.to[i].h > self.motion.from[i].h
                    {
                        Place {
                            h: p.h,
                            ..self.motion.to[i]
                        }
                    } else {
                        self.motion.to[i]
                    },
                    entering,
                    self.motion.content_scale(entering),
                )?;
            }
        } else if let Some(layer) = &self.layers[i] {
            self.renderer.composite(&layer.bmp, p, 1.)?;
        }
        Ok(())
    }
    pub fn render(&mut self, now: Instant) -> Result<()> {
        // A transparent host must stay alive for the Explorer guard. Do
        // not rasterise updates under a fullscreen game after it is clear.
        if !self.visible && self.pause_until.is_none() && !self.safe {
            // Closing a menu over a game can clear this surface before
            // the first closing frame. Finalize its layout immediately,
            // or the next Win press starts from the old expanded bounds.
            self.first_frame = None;
            self.shown = self.motion.to;
            self.motion = Motion::new(self.shown, now);
            self.old.fill(None);
            if self.visibility.blank
                && self.visibility.presented == self.visibility.offset(self.screen)
            {
                self.changed = 0;
                self.redraw = false;
                return Ok(());
            }
        }
        if self
            .renderer
            .set_glass(self.cfg.material(), self.cfg.color())
        {
            self.row_presented = false;
            self.can_reuse = false;
            self.repaint();
        }
        let mask = self.changed & 15;
        self.render_layers(now)?;
        // New content is rasterised once; only the four cached surfaces move after that.
        // Start the transition clock after rasterisation so the first frame cannot be skipped.
        let now = if self.first_frame.take().is_some() {
            let origin = Instant::now().max(now);
            self.motion.since = origin;
            if self.cfg.auto_hide && self.cfg.motion && !self.page.is_empty() && self.visible {
                self.visibility.begin_reveal(origin);
            }
            origin
        } else {
            now
        };
        let p = self.motion.progress(now);
        let mut row = self.motion.at(now);
        let mut drag = None;
        let mut lifting = false;
        if let Some(pressed) = &self.press
            && pressed.is_drag
        {
            let i = pressed.target.index;
            let width = self.screen.logical().0;
            let amount = if let Some(since) = pressed.drag_since {
                let t = (now.saturating_duration_since(since).as_secs_f32() / 0.128).min(1.);
                lifting = t < 1.;
                let amount = 1. - (1. - t).powi(3);
                let scale = (1. + amount * 0.045)
                    .min(68. / pressed.origin[i].h.max(1.))
                    .min(width / pressed.origin[i].w.max(1.));
                row[i].h = pressed.origin[i].h * scale;
                row[i].w = pressed.origin[i].w * scale;
                row[i].r = pressed.origin[i].r * scale;
                amount
            } else {
                1.
            };
            row[i].x = (pressed.origin[i].x
                + (self.pointer.0 - pressed.start.0)
                + (pressed.origin[i].w - row[i].w) * 0.5)
                .clamp(0., (width - row[i].w).max(0.));
            row[i].bottom -= 5. * amount;
            drag = Some(i);
        }
        // Once the shape is stationary, animated media and hover effects can update
        // just their own capsule in the retained DIB. Any geometry change repaints all.
        let clear_row =
            self.visible && self.peek.is_none() && self.toast.is_none() && drag.is_none();
        let row_only = clear_row && self.menu.is_none();
        let reusable = row_only && p >= 1.;
        let slide = self.visibility.offset(self.screen);
        // Keep the frame DWM already displays at t=0. Painting a frozen, rounded
        // bitmap through the same clip twice can change its edge by a pixel,
        // especially if a second click interrupts a transition at fractional DPI.
        // The first frame of an opening overlay is still the previous row.
        // Reset on material/monitor changes and never retain a visible overlay.
        if p == 0.
            && self.row_presented
            && clear_row
            && row == self.shown
            && slide == self.visibility.presented
        {
            self.can_reuse = false;
            self.redraw = true;
            self.pip.hide();
            self.stats
                .frame(Instant::now(), p, row, self.hwnd, &self.screen);
            return Ok(());
        }
        let dirty = if reusable
            && self.can_reuse
            && self.page.is_empty()
            && row == self.shown
            && (slide != 0. || self.visibility.presented != 0.)
        {
            self.renderer
                .region(row.into_iter().map(|p| self.visibility.sweep(p, slide)))
        } else if reusable && self.can_reuse && row == self.shown && mask != 0 && mask != 15 {
            self.renderer.region(
                row.iter()
                    .copied()
                    .enumerate()
                    .filter(|(i, _)| mask & (1 << i) != 0)
                    .map(|(_, place)| place),
            )
        } else {
            None
        };
        self.renderer.set_clip(dirty);
        self.renderer.begin();
        if self.review {
            let (sw, sh) = self.screen.logical();
            self.renderer.backdrop(
                Place {
                    x: 0.,
                    bottom: sh,
                    w: sw,
                    h: sh,
                    r: 0.,
                    alpha: 1.,
                },
                0xff45617e,
            );
        }
        if self.visible {
            for (i, place) in row.iter().enumerate() {
                if Some(i) != drag {
                    self.paint_one(i, self.visibility.translated(*place, self.screen), p)?;
                }
            }
            if let Some(i) = drag {
                self.paint_one(i, self.visibility.translated(row[i], self.screen), p)?;
            }
            if let Some(peek) = &self.peek
                && let Some(l) = &peek.layer
            {
                self.renderer.popup_backdrop(
                    peek.place,
                    0xff121217,
                    self.cfg.panel_colors.sections[APPS],
                );
                self.renderer.composite(&l.bmp, peek.place, 1.)?;
            }
            if let Some((layer, place)) = &self.menu {
                let mut pos = *place;
                pos.alpha = if matches!(self.page, "sizes" | "colors")
                    && (self.press.is_some()
                        || now.saturating_duration_since(self.opened) >= Duration::from_millis(148))
                {
                    1.
                } else {
                    (p * 2.6).min(1.)
                };
                if self.page == "appmenu" {
                    self.renderer.context_backdrop(pos, self.context_style());
                } else {
                    self.renderer.popup_backdrop(
                        pos,
                        0xff121217,
                        self.cfg.panel_colors.sections[CONTROL],
                    );
                }
                self.renderer.composite(&layer.bmp, pos, 1.)?;
            }
        }
        if (self.visible || self.pause_until.is_some())
            && let Some(n) = &mut self.toast
        {
            if let Some(banner) = &n.banner {
                n.place = banner.sample(now, n.until)
            }
            self.renderer.popup_backdrop(
                n.place,
                0xff24242b,
                self.cfg.panel_colors.sections[CONTROL],
            );
            self.renderer.composite(&n.layer.bmp, n.place, 1.)?;
        }
        self.renderer.finish()?;
        if !self.safe || self.review {
            self.renderer.surface.show(self.hwnd, dirty.as_ref())?;
        }
        if self.visible
            && (!self.safe || self.review)
            && let Some(peek) = &mut self.peek
        {
            peek.present(self.hwnd, self.screen.dpi);
        }
        self.row_presented = row_only;
        self.can_reuse = reusable;
        self.visibility.presented = slide;
        self.visibility.blank = !self.visible && self.pause_until.is_none() && !self.review;
        if dirty.is_some() {
            self.small_frames += 1;
        }
        self.frame_count += 1;
        self.shown = row;
        if !self.safe
            && self.visible
            && p >= 1.
            && drag.is_none()
            && matches!(self.page, "music" | "pip")
        {
            self.pip
                .present(self.hwnd, self.page, row[MUSIC], self.screen.dpi);
        } else {
            self.pip.hide();
        }
        self.stats
            .frame(Instant::now(), p, row, self.hwnd, &self.screen);
        if p >= 1.0 {
            self.old.fill(None);
        }
        self.redraw = p < 1.
            || lifting
            || self
                .toast
                .as_ref()
                .is_some_and(|n| n.banner.as_ref().is_some_and(|b| b.moving(now, n.until)))
            || self.visibility.moving()
            || self.peek.as_ref().is_some_and(|p| p.place.alpha < 1.);
        Ok(())
    }
    pub fn active_layer(&self) -> Option<&Layer> {
        if self.page == "colors" {
            return self.menu.as_ref().map(|(layer, _)| layer);
        }
        self.expanded().and_then(|i| self.layers[i].as_ref())
    }
    pub fn value(&self, which: &str) -> String {
        self.active_layer()
            .and_then(|l| l.value(which))
            .unwrap_or_default()
            .to_string()
    }
    pub fn set_focus(&mut self, id: String) {
        self.editor.reset();
        self.editor.focus = id.clone();
        self.dirty_page();
        let _ = self.render_layers(Instant::now());
        let value = self.value(&id);
        self.editor.focus(&id, &value);
        self.next_caret = Instant::now() + Duration::from_millis(620);
        self.dirty_page();
    }
}
