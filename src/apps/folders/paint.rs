//! Folder previews use the original icon cache at the display's own scale.
//! The live hit grid stays fixed while member artwork settles.
use super::*;

fn tint(ink: u32, alpha: u32) -> u32 {
    (alpha << 24) | ink & 0x00ffffff
}

impl Apps {
    pub(in crate::apps) fn folder_tile(&self, ui: &mut Ui, id: u64, cx: f32, cy: f32, side: f32) {
        let x = cx - side * 0.5;
        let y = cy - side * 0.5;
        let r = side * 0.29;
        let hot = self.folders.open(id);
        ui.gradient(
            x,
            y,
            side,
            side,
            r,
            if hot {
                tint(ui.accent, 0x98)
            } else {
                0x6cf3f4ff
            },
            if hot {
                tint(ui.accent, 0x59)
            } else {
                0x2da8a9c5
            },
        );
        ui.rect(
            x + 0.85,
            y + 0.9,
            side - 1.7,
            side - 1.7,
            r - 0.7,
            0x84232533,
        );
        let edge = (side * 0.38).floor().max(6.);
        let gap = (side * 0.0625).max(1.);
        let offset = (side - edge * 2. - gap) * 0.5;
        for (i, (_, g)) in self.members(id).take(4).enumerate() {
            let left = x + offset + (edge + gap) * (i % 2) as f32;
            let top = y + offset + (edge + gap) * (i / 2) as f32;
            self.photo(ui, &g.app, left, top, edge);
        }
    }

    pub(in crate::apps) fn paint_folder(&self, ui: &mut Ui, id: u64, slot: (f32, f32), t: f32) {
        let (hit_x, x) = slot;
        let size = self.dock_size;
        let cx = x + size.step * 0.5;
        let open = self.folders.open(id);
        let mut active = false;
        let mut running = false;
        let mut flash = false;
        let mut unread = 0u32;
        let mut count = 0;
        for (_, group) in self.members(id) {
            count += 1;
            active |= group.windows.iter().any(|w| w.handle == self.front);
            running |= !group.windows.is_empty();
            let (attention, badge) = self.attention.indicators(group);
            flash |= attention;
            unread = unread.saturating_add(badge.unwrap_or(0));
        }
        let title = self.folders.title(id);
        let help = pick("ПКМ · Настроить", "Right-click to edit", "右键编辑");
        ui.raw_hit(
            &format!("a:t:f{id}"),
            hit_x,
            0.,
            size.step,
            44.,
            &format!("{title} · {count}  |  {help}"),
        );
        let zoom = size.zoom(self.dock_lens.is_some());
        let side = (size.icon + 1.5 + (zoom.peak - size.icon) * t)
            .min(size.step - 2.)
            .min(34.);
        if !open && self.flash && flash {
            ui.rect(x + 1., 3., size.step - 2., 38., 12., 0x52ff9860);
        }
        self.folder_tile(ui, id, cx, 21. - zoom.lift * t, side);
        if open {
            ui.line(cx - 3.2, 41., cx, 38.3, 1.6, ui.accent);
            ui.line(cx, 38.3, cx + 3.2, 41., 1.6, ui.accent);
        } else {
            if running {
                let w = if active { 13. } else { 6. };
                ui.rect(
                    cx - w / 2.,
                    39.,
                    w,
                    3.,
                    1.5,
                    if active { WHITE } else { 0xff9696a7 },
                );
            }
            if self.badges && unread != 0 {
                let text = if unread > 99 {
                    "99+".into()
                } else {
                    unread.to_string()
                };
                let w = if unread > 9 { 20. } else { 14. };
                let right = x + size.badge_right();
                ui.rect(right - w, 1., w, 14., 7., 0xfffa5268);
                ui.raw_center(right - w, 1., w, 14., &text, 9.5, WHITE, 700);
            }
        }
    }

    pub(in crate::apps) fn paint_member(
        &self,
        ui: &mut Ui,
        g: &Group,
        slot: (f32, f32),
        t: f32,
        now: Instant,
    ) {
        let (x, width) = slot;
        let size = self.dock_size;
        let zoom = size.zoom(self.dock_lens.is_some());
        let rank = self.folders.owners.get(&g.app.key).map_or(0, |pair| pair.1);
        let f = self
            .folders
            .opening
            .filter(|_| ui.motion)
            .map_or(1., |since| {
                let secs = now.saturating_duration_since(since).as_secs_f32();
                let delay = rank.min(6) as f32 * 0.008;
                let p = ((secs - delay) / 0.128).clamp(0., 1.);
                1. - (1. - p).powi(3)
            });
        let accent = ui.accent;
        ui.rect(
            x + 0.7,
            3.,
            width - 1.4,
            38.,
            11.,
            tint(accent, (f * 29.) as u32),
        );
        let cx = x + size.step * 0.5;
        if f == 1. {
            self.zoom_photo(ui, &g.app, (cx, 21.), zoom, t);
        } else {
            let side = (zoom.rest + (zoom.peak - zoom.rest) * t) * (0.63 + 0.37 * f);
            self.photo(
                ui,
                &g.app,
                cx - side * 0.5 - (1. - f) * size.step * 0.16,
                21. - side * 0.5 - zoom.lift * t,
                side,
            );
        }
    }

    pub(in crate::apps) fn paint_folder_drag(&self, ui: &mut Ui, now: Instant) {
        let Some(h) = &self.folders.hover else { return };
        let progress = h.progress(now);
        // Brief passes still show the ordinary reorder animation.
        if progress < 0.16 {
            return;
        }
        let key = |n| self.groups.iter().find(|g| app_token(&g.app) == n);
        let Some((source, target)) = key(h.source).zip(key(h.target)) else {
            return;
        };
        let ready = progress >= 1.;
        let ring = if ready { 0xff76e8be } else { ui.accent };
        let cx = h.center;
        let r = (self.dock_size.step * 0.5 - 2.).min(18.5);
        let side = r * 2.;
        let x = cx - r;
        let y = 21. - r;
        ui.rect(x, y, side, side, r, 0xff262837);
        ui.arc(cx, 21., r, -90., 359.99, 2., 0x42ffffff);
        ui.arc(cx, 21., r, -90., progress * 359.99, 2.2, ring);
        let edge = r * 0.91;
        if let Some(id) = self.folders.owner(&target.app) {
            self.folder_tile(ui, id, cx - r * 0.25, 21. - r * 0.25, edge + 1.);
        } else {
            self.photo(ui, &target.app, cx - r * 0.72, 21. - r * 0.72, edge);
        }
        ui.rect(
            cx - r * 0.23,
            21. - r * 0.23,
            edge + 1.5,
            edge + 1.5,
            4.,
            0xff262837,
        );
        self.photo(ui, &source.app, cx - r * 0.19, 21. - r * 0.19, edge);
        if ready {
            let badge = (r * 0.63).min(11.);
            let left = cx + r - badge + 0.5;
            ui.rect(left, y, badge, badge, badge / 2., ring);
            ui.icon(left, y, badge, badge, "\u{e710}", badge * 0.7, 0xff0a352b);
        }
    }
}
