use crate::{bar::Bar, graphics::Layer, layout::*, ui::*, views};
use std::time::{Duration, Instant};
use windows::core::Result;
impl Bar {
    pub(crate) fn strip_scene(&mut self, slot: usize, mut ui: Ui, frame: Option<Instant>) -> Ui {
        let theme = self.theme_choice(slot, "");
        ui.accent = theme.color(self.cfg.accent);
        match slot {
            APPS => {
                if frame.is_some() {
                    self.paint_shelf_drag(&mut ui);
                }
                self.apps.badges = self.cfg.taskbar.badges;
                self.apps.flash = self.cfg.taskbar.flash;
                views::apps(
                    &mut ui,
                    &mut self.apps,
                    frame,
                    &self.cfg.taskbar,
                    self.cfg.sizes.icon,
                );
                self.shelf_badge(&mut ui);
            }
            MUSIC => {
                if frame.is_some()
                    && let Some(focus) = &self.dock_focus
                    && crate::sound::video_target(&focus.id)
                {
                    ui.hover.clone_from(&focus.id);
                }
                self.sound
                    .pill(&mut ui, Some(&self.pip), &self.apps, self.wave.meter());
            }
            CONTROL | SOUND | LANG | POWER | TRAY | TODAY | ALERTS => crate::islands::chip(
                &mut ui,
                slot,
                &self.lang,
                &self.sound,
                &self.status,
                &self.devices.state,
                self.safe,
                if slot == CONTROL && !self.cfg.islands {
                    0
                } else {
                    self.notices.unread()
                },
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
        if let Some(paint) = self.cfg.panel_colors.sections[family(slot)] {
            paint.foreground(&mut ui, family(slot));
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
        } else if let Some(paint) = self.cfg.panel_colors.sections[family(slot)] {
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
            "look" => views::appearance(
                &mut ui,
                &self.cfg,
                self.auto,
                &self.wall,
                self.devices.state.portable,
            ),
            "taskbar" => crate::taskbar::settings(&mut ui, &self.cfg.taskbar),
            "dock" => self.dock_settings(&mut ui),
            "clips" => self.draw_clips(&mut ui),
            "arrange" => self.draw_arrangement(&mut ui),
            "wave" => self.wave_settings(&mut ui),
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
                self.keys.as_ref().map(|k| k.labels).unwrap_or(["—"; 11]),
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
        let partial = self.changed & STRIP != STRIP && self.can_reuse;
        for (i, width) in widths.iter().enumerate() {
            if self.changed & (1 << i) == 0 {
                continue;
            }
            let expanded = self.expanded() == Some(i);
            if !expanded && *width == 0. {
                self.layers[i] = None;
                self.changed &= !(1 << i);
                continue;
            }
            let id = if expanded { self.page } else { "" };
            let (w, h) = if expanded { body(id) } else { (*width, HEIGHT) };
            let ui = self.scene(i, w, h, id, now);
            // Status samples can change independent fields. Preserve the
            // original, device-scaled texture of every unchanged button.
            if partial
                && i >= FAMILIES
                && self.motion.to[i] == self.shown[i]
                && let Some(layer) = self.layers[i].as_mut()
                && layer.ui.width == w
                && layer.ui.height == h
                && layer.ui.ops == ui.ops
            {
                layer.ui = ui;
                self.changed &= !(1 << i);
                continue;
            }
            let pad = if expanded { MARGIN } else { 0. };
            let place = (i == APPS || !expanded || id == "tray" || self.cfg.sizes.menus != 100)
                .then_some(self.motion.to[i]);
            self.layers[i] = Some(
                self.renderer
                    .texture_for(ui, pad, &mut self.editor, place)?,
            );
        }
        if (self.centered() || matches!(self.page, "sizes" | "colors"))
            && (self.changed & OVERLAY != 0 || self.menu.is_none())
        {
            let (w, h) = body(self.page);
            let slot = if self.centered_apps() { APPS } else { CONTROL };
            let ui = self.scene(slot, w, h, self.page, now);
            let place = if self.centered() {
                self.float_place()
            } else {
                crate::sizing::place(
                    self.screen.logical(),
                    self.screen.dpi,
                    self.cfg.arrangement.edges(
                        self.cfg.music,
                        self.cfg.islands,
                        self.devices.state.portable,
                    ),
                )
            };
            let layer = self
                .renderer
                .texture_for(ui, MARGIN, &mut self.editor, Some(place))?;
            self.menu = Some((layer, place));
        }
        if self.page == "appmenu" && (self.changed & OVERLAY != 0 || self.menu.is_none()) {
            let (w, h) = self.apps.menu_size();
            let (w, h) = (w.max(8.), h.max(8.));
            let ui = self.scene(APPS, w, h, "appmenu", now);
            let (sw, sh) = self.screen.logical();
            let area = self.banner_area();
            let at_top = self.menu_anchor.1 < sh * 0.5;
            let inset = sh - (area.y + area.h) + 8.;
            let scale = self
                .cfg
                .sizes
                .menu_scale()
                .min((area.h - 18.).max(1.) / (h + 20.))
                .min((sw - 30.) / (w + 20.));
            let (w, h) = ((w + 20.) * scale, (h + 20.) * scale);
            let x = (self.menu_anchor.0 - w / 2.)
                .clamp(7., (sw - w - 7.).max(7.))
                .round();
            let place = Place {
                x,
                bottom: if at_top { area.y + 8. + h } else { sh - inset },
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
        // Editor focus and synchronous input may rebuild a texture before
        // render(). Its pixels still need to reach the next submitted frame.
        self.unpresented |= self.changed & STRIP;
        self.changed = 0;
        Ok(())
    }
    fn paint_one(&self, i: usize, p: Place, progress: f32) -> Result<()> {
        if p.alpha < 0.005 {
            return Ok(());
        }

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
        if i == MUSIC {
            self.player_wave(&self.renderer, p, true)?;
        } else if i == CONTROL && matches!(self.page, "dock" | "wave") {
            self.wave_preview(p, progress)?;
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
            self.center = Default::default();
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
            self.overlays = None;
            self.repaint();
        }
        self.render_layers(now)?;
        let mask = self.unpresented | self.wave.mask;
        // New content is rasterised once; only the cached surfaces move after that.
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
            let dy = self.pointer.1 - pressed.start.1;
            let sh = self.screen.logical().1;
            // Keep the target legible while the join ring fills, even with a
            // translucent dragged button. Lift inward on either edge.
            let lift = if let Some(join) = pressed.join {
                let t = if self.cfg.motion {
                    (join.progress(now) * 2.7).min(1.)
                } else {
                    1.
                };
                let inward = if self.cfg.arrangement.top[join.target] {
                    1.
                } else {
                    -1.
                };
                inward * (5. + (row[i].h * 0.68 - 5.).max(0.) * (1. - (1. - t).powi(3)))
            } else if pressed.top[i] {
                5.
            } else {
                -5.
            };
            row[i].bottom = (pressed.origin[i].bottom + dy + lift * amount)
                .clamp(row[i].h.max(1.), sh.max(row[i].h));
            drag = Some(i);
        }
        // Once the shape is stationary, animated media and hover effects can update
        // just their own capsule in the retained DIB. Any geometry change repaints all.
        let clear_row =
            self.visible && self.peek.is_none() && self.toast.is_none() && drag.is_none();
        // The last frame closing a floating popup already *is* an idle row.
        // Its old texture is released by paint_center later in this pass.
        let center = self.center_pose(p);
        let row_only = clear_row && self.menu.is_none() && center.is_none();
        let reusable = row_only && p >= 1.;
        let slide = self.visibility.offset(self.screen);
        // Keep the frame DWM already displays at t=0. Painting a frozen, rounded
        // bitmap through the same clip twice can change its edge by a pixel,
        // especially if a second click interrupts a transition at fractional DPI.
        // The first frame of an opening overlay is still the previous row.
        // Reset on material/monitor changes and never retain a visible overlay.
        if p == 0.
            && (self.row_presented || self.center.last.is_some())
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
        let notice = self.toast.as_mut().map(|n| {
            if let Some(banner) = &n.banner {
                n.place = banner.sample(now, n.until);
                banner.extent(n.place)
            } else {
                n.place
            }
        });
        // The host spans both edges of a monitor. Keep an idle row intact
        // while a notification pulses or a floating launcher moves. Include
        // both sides of the motion, also when the last overlay disappears.
        let overlays = [center.map(|v| v.0), notice];
        let stable = self.visible
            && drag.is_none()
            && self.peek.is_none()
            && (self.menu.is_none() || self.centered())
            && (p >= 1. || self.old.iter().all(Option::is_none))
            && slide == 0.;
        let has_overlay = overlays.iter().any(Option::is_some);
        let dirty = if stable
            && (has_overlay || self.overlays.is_some())
            && (self.overlays.is_some() || self.can_reuse)
            && self.visibility.presented == 0.
            && row == self.shown
            && mask != STRIP
        {
            let prev = self.overlays.unwrap_or_default();
            self.renderer.region(
                prev.into_iter().chain(overlays).flatten().chain(
                    row.iter()
                        .copied()
                        .enumerate()
                        .filter(|(i, _)| mask & (1 << i) != 0)
                        .map(|(_, place)| place),
                ),
            )
        } else if reusable
            && self.can_reuse
            && self.page.is_empty()
            && row == self.shown
            && (slide != 0. || self.visibility.presented != 0.)
        {
            self.renderer.region(
                row.into_iter()
                    .enumerate()
                    .map(|(i, p)| self.visibility.sweep(p, slide, self.cfg.arrangement.top[i])),
            )
        } else if reusable && self.can_reuse && row == self.shown && mask != 0 && mask != STRIP {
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
            let painted: Row = std::array::from_fn(|i| {
                self.visibility
                    .translated(row[i], self.screen, self.cfg.arrangement.top[i])
            });
            let over = (!self.hover.is_empty())
                .then(|| {
                    self.layers.iter().enumerate().find_map(|(i, layer)| {
                        (self.expanded() != Some(i)
                            && layer
                                .as_ref()
                                .is_some_and(|l| l.ui.hits.iter().any(|h| h.id == self.hover)))
                        .then_some(i)
                    })
                })
                .flatten();
            self.cfg.paint_strip(&self.renderer, painted, drag, over);
            for (i, &place) in painted.iter().enumerate() {
                if Some(i) != drag {
                    self.paint_one(i, place, p)?;
                }
            }
            if let Some(i) = drag {
                self.renderer.bar_backdrop(
                    painted[i],
                    false,
                    self.cfg.islands,
                    self.cfg.panel_colors.sections[family(i)],
                );
                self.paint_one(i, painted[i], p)?;
                if let Some(join) = self.press.as_ref().and_then(|pr| pr.join) {
                    let t = join.progress(now);
                    lifting |= t < 1.;
                    self.renderer
                        .join_hint(painted[join.target], self.cfg.color(), t);
                }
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
            self.paint_center(center, p)?;
            if !self.centered()
                && let Some((layer, place)) = &self.menu
            {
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
                banner.paint_glow(&self.renderer, n.place, now)?;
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
        self.overlays = (stable && has_overlay).then_some(overlays);
        self.unpresented = 0;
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
        if self.floating_page() {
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
