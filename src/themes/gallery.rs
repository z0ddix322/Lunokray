//! Use the same view as the live panel for the selected preview. It is
//! scaled down without importing any input targets or editable fields.
use super::{Choice, STYLES, Selection};
use crate::{bar::Bar, i18n::tr, layout::*, ui::*};
use std::time::Instant;

const ITEMS: [(&str, &str, &str); 15] = [
    ("controls", "\u{e9e9}", "Настройки"),
    ("links", "\u{e701}", "Сеть"),
    ("outputs", "\u{e767}", "Звук"),
    ("quick_power", "\u{e945}", "Питание"),
    ("notices", "\u{ea8f}", "Лента"),
    ("music", "\u{e8d6}", "Плеер"),
    ("launcher", "\u{e71d}", "Пуск"),
    ("search", "\u{e721}", "Поиск"),
    ("windows", "\u{e7c4}", "Окна"),
    ("hub", "\u{e787}", "Сегодня"),
    ("clock", "\u{e823}", "Часы"),
    ("calendar", "\u{e787}", "Календарь"),
    ("notes", "\u{e70f}", "Заметки"),
    ("calc", "\u{e8ef}", "Счёт"),
    ("pip", "\u{e8a7}", "Видео"),
];
const DETAILS: [&str; 7] = [
    "Мягкие формы и круглые регуляторы",
    "Чёткие линии и компактные списки",
    "Цветные плитки и вертикальные шкалы",
    "Крупные кнопки и мягкая сирень",
    "Крупные цифры и тёплые оттенки",
    "Изумрудные тона и широкие шкалы",
    "Тёмный фон и строгая типографика",
];
#[derive(Default)]
pub(crate) struct Gallery {
    index: usize,
    confirm: bool,
    start: Option<Instant>,
    direction: f32,
}
impl Gallery {
    pub(crate) fn open(&mut self) {
        self.confirm = false;
        self.start = None;
    }
    pub(crate) fn advance(&mut self, now: Instant) -> bool {
        let Some(t) = self.start else { return false };
        if now.saturating_duration_since(t).as_millis() >= 187 {
            self.start = None;
        }
        true
    }
    fn shift(&self, now: Instant) -> f32 {
        if let Some(t) = self.start {
            let progress = (now.saturating_duration_since(t).as_secs_f32() / 0.18).min(1.);
            return self.direction * 26. * (1. - progress).powi(3);
        }
        0.
    }
}
fn preview(ui: &mut Ui, mut child: Ui, scheme: Choice, shift: f32) {
    let w = child.width + 32.;
    let h = child.height + 32.;
    let k = (251. / w).min(187. / h);
    let x = (ui.width - w * k) * 0.5 + shift;
    let y = 207. + (187. - h * k) * 0.5;
    let s = scheme.scheme();
    ui.rect(x - 2., y - 2., w * k + 4., h * k + 4., 15., 0x38ffffff);
    ui.gradient(
        x,
        y,
        w * k,
        h * k,
        13.,
        if scheme.design == 0 { INK } else { s.top },
        if scheme.design == 0 { INK } else { s.bottom },
    );
    let scale = |r: Rect| Rect::new(x + (r.x + 16.) * k, y + (r.y + 16.) * k, r.w * k, r.h * k);
    for op in child.ops.drain(..) {
        let mini = match op {
            Draw::Box(r, rad, fill) => {
                if r.w >= w - 0.1 && r.h >= h - 0.1 {
                    continue;
                }
                Draw::Box(scale(r), rad * k, fill)
            }
            Draw::Gradient(r, rad, a, b) => {
                if r.w >= w - 0.1 && r.h >= h - 0.1 {
                    continue;
                }
                Draw::Gradient(scale(r), rad * k, a, b)
            }
            Draw::Text(r, t, z, c, wt, mid, g) => Draw::Text(scale(r), t, z * k, c, wt, mid, g),
            Draw::Line(a, b, c, d, z, ink) => Draw::Line(
                x + (a + 16.) * k,
                y + (b + 16.) * k,
                x + (c + 16.) * k,
                y + (d + 16.) * k,
                z * k,
                ink,
            ),
            Draw::Arc(cx, cy, r, b, e, z, ink) => Draw::Arc(
                x + (cx + 16.) * k,
                y + (cy + 16.) * k,
                r * k,
                b,
                e,
                z * k,
                ink,
            ),
            Draw::Art(r, d, image, _) => Draw::Art(scale(r), d * k, image, false),
            Draw::Underlay(r, image, opacity) => Draw::Underlay(scale(r), image, opacity),
            Draw::AppIcon(r, image, _) => Draw::AppIcon(scale(r), image, None),
            Draw::Field(r, _, _, hint, _) => {
                Draw::Text(scale(r), hint, 13. * k, GREY, 400, false, false)
            }
        };
        ui.ops.push(mini);
    }
    ui.button("gallery:open", x, y, w * k, h * k, 13., "Открыть панель");
}
impl Bar {
    pub(crate) fn draw_gallery(&mut self, ui: &mut Ui, now: Instant) {
        crate::views::header(ui, "Галерея стилей", "s:look");
        ui.button("s:themes", 302., 0., 39., 36., 13., "Темы блоков и цвет");
        ui.icon(302., 0., 39., 36., "\u{e790}", 17., ui.accent);
        ui.rect(0., 44., 384., 146., 20., CARD);
        let selected = self.gallery.index;
        for (i, (_, icon, title)) in ITEMS.into_iter().enumerate() {
            let x = 5. + (i % 5) as f32 * 75.;
            let y = 48. + (i / 5) as f32 * 46.;
            let chosen = i == selected;
            if chosen {
                ui.rect(x, y, 74., 46., 13., 0x22ffffff);
            }
            ui.button(&format!("gallery:page:{i}"), x, y, 74., 46., 13., title);
            ui.icon(
                x,
                y + 3.,
                74.,
                22.,
                icon,
                15.5,
                if chosen { ui.accent } else { WHITE },
            );
            ui.center(
                x + 1.,
                y + 23.,
                72.,
                21.,
                title,
                11.1,
                if chosen { WHITE } else { GREY },
                if chosen { 600 } else { 450 },
            );
        }
        let page = ITEMS[selected].0;
        let slot = slot(page);
        let (w, h) = body(page);
        let choice = self.theme_choice(slot, page);
        let index = choice.design as usize;
        let n = STYLES.len();
        let delta = self.gallery.shift(now);
        ui.rect(0., 198., 384., 291., 20., 0x0dffffff);
        for (idx, x) in [((index + n - 1) % n, 0.), ((index + 1) % n, 342.)] {
            let neighbor = &STYLES[idx];
            ui.gradient(x + 3., 233., 36., 133., 10., neighbor.top, neighbor.bottom);
            for j in 0..3 {
                ui.rect(x + 8., 242. + 37. * j as f32, 26., 32., 6., neighbor.card);
                ui.rect(x + 12., 248. + 37. * j as f32, 11., 3., 1.5, 0x88ffffff);
                ui.rect(x + 12., 256. + 37. * j as f32, 19., 2., 1., 0x38ffffff);
            }
            ui.rect(x + 3., 233., 36., 133., 10., 0x82070709);
        }
        let child = self.scene(slot, w, h, page, now);
        preview(ui, child, choice, delta);
        for (id, g, x, tip) in [
            ("gallery:prev", "\u{e76b}", 8., "Назад"),
            ("gallery:next", "\u{e76c}", 332., "Вперёд"),
        ] {
            ui.rect(x, 279., 44., 44., 22., 0xff292932);
            ui.button(id, x, 279., 44., 44., 22., tip);
            ui.icon(x, 279., 44., 44., g, 16., WHITE);
        }
        ui.center(8., 399., 368., 27., choice.scheme().name, 16.2, WHITE, 650);
        ui.center(
            8.,
            425.,
            368.,
            24.,
            if selected == 0 {
                DETAILS[index]
            } else {
                "Тема изменится только в этом меню"
            },
            12.4,
            GREY,
            450,
        );
        for (i, theme) in STYLES.iter().enumerate() {
            let x = ui.width / 2. - n as f32 * 11. + i as f32 * 22.;
            ui.hit(&format!("gallery:dot:{i}"), x, 451., 22., 30., theme.name);
            let d = if i == index { 16. } else { 5. };
            ui.rect(
                x + (22. - d) / 2.,
                463.,
                d,
                5.,
                2.5,
                if i == index { WHITE } else { 0x50ffffff },
            );
        }
        ui.rect(0., 497., 384., 69., 19., CARD);
        ui.button("gallery:all", 0., 497., 384., 69., 19., "Применить ко всем");
        ui.icon(10., 497., 36., 69., "\u{e8c8}", 18., ui.accent);
        ui.text(
            54.,
            507.,
            279.,
            25.,
            if self.gallery.confirm {
                "Заменить также отдельные темы блоков?"
            } else {
                "Применить ко всем"
            },
            14.,
            WHITE,
            600,
        );
        ui.text(
            54.,
            533.,
            284.,
            20.,
            if self.gallery.confirm {
                "Применение заменит отдельные темы блоков"
            } else {
                "Одна тема для всех блоков и меню"
            },
            12.2,
            GREY,
            450,
        );
        ui.icon(335., 497., 38., 69., "\u{e76c}", 14., WHITE);
    }

    pub(crate) fn gallery_event(&mut self, e: &Event) -> bool {
        let id = e.id.as_str();
        let page = ITEMS[self.gallery.index].0;
        let mut choice = self.theme_choice(slot(page), page);
        let n = STYLES.len() as i32;
        let current = choice.design as i32;
        let step = match e.kind {
            Kind::Wheel(s) => -s.signum(),
            Kind::Click if id.starts_with("gallery:") => {
                if id != "gallery:all" {
                    self.gallery.confirm = false;
                }
                match id {
                    "gallery:prev" => -1,
                    "gallery:next" => 1,
                    "gallery:open" => {
                        self.switch(page);
                        return true;
                    }
                    "gallery:all" => {
                        if !self.gallery.confirm && self.cfg.themes.picks.keys().any(|k| k != page)
                        {
                            self.gallery.confirm = true;
                            self.dirty(CONTROL);
                            return true;
                        }
                        self.cfg.accent = choice.accent.take().unwrap_or(self.cfg.accent);
                        self.cfg.themes = Selection {
                            base: choice,
                            picks: Default::default(),
                        };
                        self.gallery.confirm = false;
                        self.settings_changed();
                        self.toast(tr("Тема применена ко всем панелям"));
                        return true;
                    }
                    id if id.starts_with("gallery:page:") => {
                        if let Ok(index) = id[13..].parse::<usize>()
                            && index < ITEMS.len()
                        {
                            self.gallery.direction =
                                if index > self.gallery.index { 1. } else { -1. };
                            self.gallery.start = self.cfg.motion.then(Instant::now);
                            self.gallery.index = index;
                            self.dirty(CONTROL);
                        }
                        return true;
                    }
                    id if id.starts_with("gallery:dot:") => {
                        let Some(i) = id[12..].parse::<i32>().ok().filter(|v| (0..n).contains(v))
                        else {
                            return false;
                        };
                        i - current
                    }
                    _ => return false,
                }
            }
            _ => return false,
        };
        if step != 0 {
            self.gallery.confirm = false;
            choice.design = (current + step).rem_euclid(n) as u8;
            self.gallery.start = self.cfg.motion.then(Instant::now);
            self.gallery.direction = step.signum() as f32;
            self.cfg.themes.picks.remove(page);
            if choice != self.cfg.themes.pick(slot(page), page) {
                self.cfg.themes.picks.insert(page.to_owned(), choice);
            }
            self.settings_changed();
        }
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn previews_drop_hit_maps_and_input_values() {
        let mut ui = Ui::new(384., 566., 0);
        let mut child = Ui::new(334., 475., 0);
        child.field("field", 10., 10., 60., 20., "private text", "title", false);
        preview(&mut ui, child, Choice::default(), 0.);
        assert_eq!(ui.hits.len(), 1);
        assert!(ui.ops.iter().all(|op| !matches!(op, Draw::Field(..))));
        assert_eq!(ui.hits[0].id, "gallery:open");
    }
    #[test]
    fn every_gallery_item_is_a_supported_panel() {
        for (key, _, _) in ITEMS {
            assert!(
                super::super::TARGETS
                    .iter()
                    .flat_map(|g| g.iter())
                    .any(|(target, _)| *target == key)
            );
            assert_ne!(body(key), (0., 0.));
        }
    }
}
