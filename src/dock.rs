//! Options and actions shared by the taskbars on all displays.
use crate::{
    bar::Bar,
    layout::{APPS, CONTROL},
    taskbar::{link, row},
    ui::*,
    views,
};
use serde::{Deserialize, Serialize};
use std::time::Instant;
use windows::Win32::Foundation::RECT;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub(crate) enum Scope {
    #[default]
    All,
    Primary,
    Local,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub(crate) struct Options {
    pub scope: Scope,
    pub lens: bool,
    pub preview: bool,
    pub wave: bool,
    pub strength: u8,
    pub colors: crate::wave::Colors,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            scope: Scope::All,
            lens: true,
            preview: true,
            wave: true,
            strength: 78,
            colors: Default::default(),
        }
    }
}

impl Options {
    fn apply(&mut self, id: &str) -> bool {
        match id {
            "dock:scope" => {
                self.scope = match self.scope {
                    Scope::All => Scope::Local,
                    Scope::Local => Scope::Primary,
                    Scope::Primary => Scope::All,
                }
            }
            "dock:lens" => self.lens = !self.lens,
            "dock:preview" => self.preview = !self.preview,
            "dock:wave" => self.wave = !self.wave,
            _ => return false,
        }
        true
    }
}

const TRACK: f32 = 234.;
pub(crate) const DEMO: Rect = Rect {
    x: 65.,
    y: 70.,
    w: 254.,
    h: 44.,
};

fn strength(x: f32) -> u8 {
    (100. * (x / TRACK).clamp(0., 1.)).round().clamp(1., 100.) as u8
}

impl Bar {
    pub(crate) fn wave_top(&self, ui: &mut Ui) {
        let o = &self.cfg.dock;
        let level = self.wave.drag.unwrap_or(o.strength);
        ui.rect(0., 46., 384., 211., 18., CARD);
        ui.gradient(5., 51., 374., 82., 14., 0xff212549, 0xff264354);
        ui.rect(DEMO.x, DEMO.y, DEMO.w, DEMO.h, 22., 0xff090b18);
        ui.gradient(75., 78., 28., 28., 14., 0xff76efe8, 0xff9267fd);
        ui.rect(83., 86., 12., 12., 6., 0xff171732);
        ui.rect(87., 90., 4., 4., 2., 0xffd5eeee);
        ui.text(114., 70., 154., 44., "Предпросмотр", 13., WHITE, 600);
        ui.icon(273., 70., 32., 44., "\u{e8d6}", 17., 0xffa4eaff);
        row(ui, 136., "dock:wave", "Волна по краю плеера", o.wave);
        ui.text(14., 171., 82., 40., "Сила", 13.3, WHITE, 400);
        let x = 82.;
        let on = ui.hit("dock:strength", x, 171., TRACK, 40., "Сила волны");
        let c = if o.wave { ui.accent } else { GREY };
        let filled = (TRACK * level as f32 / 100.).min(TRACK);
        ui.rect(x, 188., TRACK, 6., 3., 0x30ffffff);
        ui.rect(x, 188., filled.max(3.), 6., 3., c);
        let r = if on || self.wave.drag.is_some() {
            9.
        } else {
            7.
        };
        ui.rect(x + filled - r, 191. - r, 2. * r, 2. * r, r, WHITE);
        ui.rect(x + filled - 4., 187., 8., 8., 4., c);
        ui.raw_center(324., 171., 54., 40., &format!("{level}%"), 13., c, 600);
        if self.page == "dock" {
            ui.button("s:wave", 4., 211., 376., 40., 13., "Цвета и сила волны");
            ui.text(14., 211., 220., 40., "Цвета и сила волны", 13.4, WHITE, 600);
            crate::wave::indicator(ui, o.colors, 261., 231.);
            ui.icon(345., 211., 28., 40., "\u{e76c}", 12., GREY);
            return;
        }
        ui.text(
            14.,
            213.,
            357.,
            31.,
            if !self.cfg.music {
                "Включите «Музыка и видео на панели»"
            } else if !self.cfg.motion {
                "Для волны включите «Плавные переходы»"
            } else {
                "Звук с выхода Windows, без микрофона"
            },
            12.,
            GREY,
            400,
        );
    }
    pub(crate) fn dock_settings(&self, ui: &mut Ui) {
        views::header(ui, "Dock и эффекты", "s:look");
        self.wave_top(ui);
        let o = &self.cfg.dock;
        ui.rect(0., 265., 384., 106., 17., CARD);
        row(ui, 269., "dock:lens", "Увеличивать соседние значки", o.lens);
        link(
            ui,
            302.,
            "dock:scope",
            "Окна на панелях",
            match o.scope {
                Scope::All => "Все окна",
                Scope::Local => "Только свои",
                Scope::Primary => "Главный и свой",
            },
        );
        ui.text(
            14.,
            335.,
            356.,
            28.,
            "Закреплённые значки видны на всех экранах",
            12.,
            GREY,
            400,
        );

        ui.rect(0., 379., 384., 145., 17., CARD);
        row(
            ui,
            383.,
            "dock:preview",
            "Просмотр файлов по пробелу",
            o.preview,
        );
        row(
            ui,
            416.,
            "dock:shelf",
            "Кнопка полки на панели",
            self.cfg.taskbar.shelf,
        );
        ui.rect(14., 454., 356., 1., 0., 0x21ffffff);
        ui.button("dock:open-shelf", 0., 460., 384., 62., 15., "Открыть полку");
        ui.icon(9., 464., 32., 27., "\u{e8b7}", 16., ui.accent);
        ui.text(44., 464., 212., 27., "Полка файлов", 14., WHITE, 600);
        ui.raw_center(
            271.,
            464.,
            64.,
            27.,
            &self.shelf.len().to_string(),
            13.,
            ui.accent,
            600,
        );
        ui.icon(343., 464., 27., 27., "\u{e76c}", 12., WHITE);
        let title = crate::arrangement::title();
        ui.rect(0., 530., 384., 42., 14., CARD);
        ui.raw_button("s:arrange", 0., 530., 384., 42., 14., title);
        ui.icon(9., 530., 32., 42., "\u{e8a7}", 16., ui.accent);
        ui.raw_text(44., 530., 298., 42., title, 13.8, WHITE, 600);
        ui.icon(343., 530., 27., 42., "\u{e76c}", 12., WHITE);
        ui.text(
            14.,
            490.,
            356.,
            26.,
            if self.cfg.taskbar.shelf {
                "Перетащите файлы на кнопку полки в Dock"
            } else {
                "Выберите «На полку» в меню файла"
            },
            12.,
            GREY,
            400,
        );
    }

    pub(crate) fn dock_event(&mut self, e: &Event) -> bool {
        if (e.id == "s:shelf" || e.id == "dock:open-shelf" && self.page == "dock")
            && e.kind == Kind::Click
        {
            if !self.safe {
                if !self.page.is_empty() {
                    self.close(false);
                }
                self.toggle_shelf();
            }
            return true;
        }
        if e.id == "s:dock" && e.kind == Kind::Click {
            self.switch("dock");
            return true;
        }
        if e.id == "s:wave" && e.kind == Kind::Click {
            self.switch("wave");
            return true;
        }
        if !matches!(self.page, "dock" | "wave") {
            return false;
        }
        if self.page == "wave" && self.wave_event(e) {
            return true;
        }
        if e.id == "dock:strength" {
            let o = &mut self.cfg.dock;
            match e.kind {
                Kind::Down | Kind::Drag => {
                    self.wave.drag = Some(strength(e.x));
                    self.dirty(CONTROL);
                    return true;
                }
                Kind::Up => {
                    if self.wave.drag.take().is_none() {
                        return true;
                    }
                    o.strength = strength(e.x);
                }
                Kind::Wheel(steps) => {
                    o.strength =
                        (i32::from(o.strength) + steps.clamp(-20, 20) * 5).clamp(1, 100) as u8
                }
                _ => return true,
            }
            o.wave = true;
            if !self.safe && self.cfg.save(&self.data).is_err() {
                self.toast("Не удалось сохранить настройки");
            }
            self.dirty(CONTROL);
            return true;
        }
        if e.kind != Kind::Click {
            return false;
        }
        if e.id == "dock:shelf" {
            self.cfg.taskbar.shelf = !self.cfg.taskbar.shelf;
            self.dirty(APPS);
        } else if !self.cfg.dock.apply(&e.id) {
            return false;
        }
        self.sync_extras();
        self.sync_monitor_apps(Instant::now());
        self.settings_changed();
        self.dirty(CONTROL);
        true
    }

    pub(crate) fn toggle_shelf(&self) {
        if self.safe || self.pause_until.is_some() {
            return;
        }
        let anchor = self.shelf_anchor().unwrap_or_else(|| {
            let s = self.screen;
            let x = s.left + s.width / 2;
            let inset = (self.strip_inset() * s.dpi).round() as i32;
            let y = if self.cfg.arrangement.top[crate::layout::APPS] {
                s.top + inset
            } else {
                s.top + s.height - inset
            };
            RECT {
                left: x - 1,
                right: x + 1,
                top: y,
                bottom: y + 1,
            }
        });
        self.shelf.toggle(anchor);
    }

    pub(crate) fn sync_extras(&mut self) {
        if self.safe {
            return;
        }
        let active = self.pause_until.is_none();
        if !active {
            self.shelf.hide();
            self.wave.stop();
        }
        self.shelf.set_style(self.context_style());
        if active && self.cfg.dock.preview {
            if self.file_preview.is_none() {
                self.file_preview = Some(crate::file_preview::FilePreview::start(
                    self.context_style(),
                ));
            }
        } else {
            self.file_preview.take();
        }
    }

    pub(crate) fn shelf_badge(&self, ui: &mut Ui) {
        if self.shelf_count == 0 || !self.cfg.taskbar.badges {
            return;
        }
        let Some(x) = self.cfg.taskbar.shelf_x() else {
            return;
        };
        let n = self.shelf_count;
        let label = if n > 99 {
            "99+".to_owned()
        } else {
            n.to_string()
        };
        let w = if n > 99 {
            21.
        } else if n > 9 {
            17.
        } else {
            14.
        };
        let left = x + 37. - w;
        ui.rect(left, 1., w, 14., 7., ui.accent);
        ui.raw_center(left, 1., w, 14., &label, 9., INK, 700);
    }
    pub(crate) fn tick_dock(&mut self, now: Instant) {
        let files = self.shelf.len();
        if self.shelf_count != files {
            self.shelf_count = files;
            if self.page == "dock" {
                self.dirty(CONTROL);
            }
            if self.cfg.taskbar.shelf && self.cfg.taskbar.badges {
                self.dirty(APPS);
            }
        }
        if self.wave.drag.is_some()
            && (!matches!(self.page, "dock" | "wave") || self.press.is_none())
        {
            self.wave.drag = None;
            if matches!(self.page, "dock" | "wave") {
                self.dirty(CONTROL);
            }
        }
        self.tick_wave(now);
    }

    pub(crate) fn dock_status(&self) -> serde_json::Value {
        let monitors: Vec<_> = self
            .displays
            .iter()
            .map(|(_, screen)| {
                let (apps, windows) = self.apps.projection_counts(*screen);
                serde_json::json!({"Apps":apps,"Windows":windows})
            })
            .collect();
        serde_json::json!({
            "Settings": self.cfg.dock,
            "Monitors": monitors,
            "Wave": self.wave.status(),
            "ShelfButton": self.cfg.taskbar.shelf,
            "Files": self.shelf.len(),
            "Shelf": self.shelf.is_visible(),
            "PreviewReady": self.file_preview.as_ref().is_some_and(|p|p.ready()),
            "PreviewVisible": self.file_preview.as_ref().is_some_and(|p|p.visible())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_preferences_keep_the_dock_and_drop_the_top_window() {
        let s = r#"{"Music":false,"Crown":{"Island":true,"Location":"Second","Scope":"Local","Lens":false,"Preview":false},"Taskbar":{"Widgets":true}}"#;
        let cfg: crate::config::Config = serde_json::from_str(s).unwrap();
        assert!(!cfg.music && !cfg.dock.lens && !cfg.dock.preview);
        assert!(cfg.taskbar.widgets && cfg.taskbar.shelf && cfg.dock.wave);
        assert_eq!(cfg.dock.scope, Scope::Local);
        let next = serde_json::to_value(cfg).unwrap();
        assert!(next.get("Crown").is_none());
        assert_eq!(next["Dock"]["Scope"], "Local");
    }
    #[test]
    fn switches_are_independent_and_round_trip() {
        let mut o = Options::default();
        for (id, n) in [
            ("dock:wave", 2),
            ("dock:lens", 2),
            ("dock:scope", 3),
            ("dock:preview", 2),
        ] {
            for _ in 0..n {
                assert!(o.apply(id));
                let data = serde_json::to_string(&o).unwrap();
                assert_eq!(o, serde_json::from_str(&data).unwrap());
            }
            assert_eq!(o, Options::default());
        }
        assert!(!o.apply("s:exit"));
        assert_eq!(
            [strength(-9.), strength(TRACK / 2.), strength(TRACK + 10.)],
            [1, 50, 100]
        );
    }
}
