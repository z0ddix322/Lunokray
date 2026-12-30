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
    offset: f32,
    duration: f32,
    spring: bool,
}
fn wrap(delta: f32) -> f32 {
    let n = STYLES.len() as f32;
    (delta + n * 0.5).rem_euclid(n) - n * 0.5
}
impl Gallery {
    pub(crate) fn open(&mut self) {
        self.confirm = false;
        self.start = None;
    }
    pub(crate) fn advance(&mut self, now: Instant) -> bool {
        let Some(t) = self.start else { return false };
        if now.saturating_duration_since(t).as_secs_f32() >= self.duration {
            self.start = None;
        }
        true
    }
    fn shift(&self, now: Instant) -> f32 {
        let Some(t) = self.start else {
            return 0.;
        };
        let p = (now.saturating_duration_since(t).as_secs_f32() / self.duration).min(1.);
        let rest = (1. - p).powi(3) * (1. + 3. * p - if self.spring { 9.5 * p * p } else { 0. });
        self.offset * rest
    }
    fn slide(&mut self, now: Instant, step: i32, cfg: &crate::config::Config) {
        // Keep the visual position if a wheel tick reverses a transition.
        self.offset = wrap(self.shift(now) + step as f32);
        self.spring = cfg.spring_enabled();
        self.duration = if self.spring {
            0.26
        } else if cfg.calm {
            0.14
        } else {
            0.20
        };
        self.start = (cfg.motion && self.offset.abs() > 0.0001).then_some(now);
    }
}
fn card(w: f32, h: f32, distance: f32) -> Rect {
    let scale = (251. / w).min(187. / h);
    let center = w * scale;
    let side = (center * 0.71).min((384. - center - 34.) * 0.5);
    let d = distance.abs().min(2.);
    let width = if d <= 1. {
        center + (side - center) * d
    } else {
        side * (2. - d)
    };
    let dx = if d <= 1. {
        (184. - side * 0.5) * d
    } else {
        184. - width * 0.5
    };
    let height = h * (width / w);
    Rect::new(
        192. + distance.signum() * dx - width * 0.5,
        300.5 - height * 0.5,
        width,
        height,
    )
}
fn preview(ui: &mut Ui, mut child: Ui, scheme: Choice, distance: f32) {
    let w = child.width + 32.;
    let h = child.height + 32.;
    let r = card(w, h, distance);
    if r.w < 1. || r.h < 1. {
        return;
    }
    let (x, y, k) = (r.x, r.y, r.w / w);
    let s = scheme.scheme();
    let radius = 13f32.min(r.w.min(r.h) * 0.28);
    ui.rect(x - 2., y - 2., r.w + 4., r.h + 4., radius + 2., 0x38ffffff);
    ui.gradient(
        x,
        y,
        r.w,
        r.h,
        radius,
        if scheme.design == 0 { INK } else { s.top },
        if scheme.design == 0 { INK } else { s.bottom },
    );
    // Bound the text format cache while the miniatures change scale.
    let font = |pt: f32| ((pt * k * 4.).round() * 0.25).max(0.5);
    let scale = |r: Rect| Rect::new(x + (r.x + 16.) * k, y + (r.y + 16.) * k, r.w * k, r.h * k);
    if r.w > 14. && r.h > 12. {
        for op in child.ops.drain(..) {
            let mini = match op {
                Draw::Highlight(..) => continue,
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
                Draw::Text(r, t, z, c, wt, mid, g) => {
                    Draw::Text(scale(r), t, font(z), c, wt, mid, g)
                }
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
                Draw::Field(r, _, _, hint, ..) => {
                    Draw::Text(scale(r), hint, font(13.), GREY, 400, false, false)
                }
            };
            ui.ops.push(mini);
        }
    }
    let veil = (distance.abs().min(1.) * 128.).round() as u32;
    if veil > 0 {
        ui.rect(x, y, r.w, r.h, radius, (veil << 24) | 0x070709);
    }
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
        // Draw non-interactive neighbors with the real layouts. All pages
        // except Quick settings share their controls between designs, so
        // read live content only once and restyle the recording.
        let accent = choice.color(self.cfg.accent);
        let empty = || Ui::new(w, h, accent);
        let base = if page == "controls" {
            None
        } else {
            Some(self.page_content(empty(), page, now, choice.design).ops)
        };
        for idx in 0..n {
            let distance = wrap(idx as f32 - index as f32 + delta);
            if distance.abs() >= 2. {
                continue;
            }
            let design = idx as u8;
            let style = Choice { design, ..choice };
            let mut child = empty();
            if let Some(ops) = &base {
                child.ops.clone_from(ops);
            } else {
                crate::control_styles::draw(self, &mut child, design);
            }
            style.decorate(&mut child, MARGIN, self.cfg.glass, self.theme_wallpaper());
            preview(ui, child, style, distance);
        }
        // The three hit targets remain stationary during rapid scrolling.
        let center = card(w + 32., h + 32., 0.);
        ui.hit(
            "gallery:open",
            center.x,
            center.y,
            center.w,
            center.h,
            "Открыть панель",
        );
        for (id, g, x, side, tip) in [
            ("gallery:prev", "\u{e76b}", 8., 0., "Назад"),
            ("gallery:next", "\u{e76c}", 332., 384. - center.x, "Вперёд"),
        ] {
            let over = ui.hit(id, side, 230., center.x, 141., tip);
            let fill = if ui.pressed == id {
                0xff272732
            } else if over {
                0xff545366
            } else {
                0xff333340
            };
            ui.rect(x, 279., 44., 44., 22., fill);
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
                            self.gallery.open();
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
            self.gallery.slide(Instant::now(), step, &self.cfg);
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
        assert!(ui.hits.is_empty());
        assert!(ui.ops.iter().all(|op| !matches!(op, Draw::Field(..))));
        assert!(
            !ui.ops
                .iter()
                .any(|op| matches!(op,Draw::Text(_,s,..) if s=="private text"))
        );
    }
    #[test]
    fn miniatures_stay_in_bounds_and_separate_through_wraparound() {
        for (page, _, _) in ITEMS {
            let (w, h) = body(page);
            for step in -200..=200 {
                let t = step as f32 / 100.;
                let mut visible = (0..STYLES.len())
                    .map(|i| wrap(i as f32 + t))
                    .filter(|d| d.abs() < 2.)
                    .map(|d| card(w + 32., h + 32., d))
                    .collect::<Vec<_>>();
                visible.sort_by(|a, b| a.x.total_cmp(&b.x));
                assert!((3..=4).contains(&visible.len()));
                assert!(visible.iter().all(|r| r.x >= 7.99
                    && r.x + r.w <= 376.01
                    && r.y >= 206.99
                    && r.y + r.h <= 394.01));
                assert!(
                    visible.windows(2).all(|p| p[0].x + p[0].w <= p[1].x + 0.01),
                    "{page} at {t} {visible:?}"
                );
            }
        }
    }
    #[test]
    fn scrolling_back_during_a_slide_keeps_every_style_in_place() {
        let mut gallery = Gallery::default();
        for spring in [false, true] {
            let mut cfg = crate::config::Config::default();
            cfg.spring = spring;
            let start = Instant::now();
            gallery.slide(start, 1, &cfg);
            for i in 0..20 {
                let now = start + std::time::Duration::from_millis(i * 13);
                let before = gallery.shift(now);
                gallery.slide(now, -1, &cfg);
                assert!(wrap(gallery.shift(now) - before + 1.).abs() < 0.001);
                gallery.slide(now, 1, &cfg);
                assert!(wrap(gallery.shift(now) - before).abs() < 0.001);
            }
            assert_eq!(gallery.shift(start + std::time::Duration::from_secs(1)), 0.);
            cfg.motion = false;
            gallery.slide(start, 1, &cfg);
            assert!(gallery.start.is_none());
            assert_eq!(gallery.shift(start), 0.);
        }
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
