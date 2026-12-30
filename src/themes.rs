//! Local styles. Saved picks are independent of panel order and translated labels.
//! The editor owns an unsaved draft, so browsing never overwrites a preference.
use crate::{
    bar::Bar,
    config::{COLORS, Config},
    layout::*,
    ui::*,
    views::header,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
mod gallery;
pub(crate) use gallery::Gallery;

const BLOCKS: [&str; 4] = ["block.apps", "block.media", "block.system", "block.clock"];
const SCOPES: [&str; 5] = ["Все", "Пуск", "Медиа", "Система", "Часы"];
const TARGETS: [&[(&str, &str)]; 5] = [
    &[("", "Вся панель")],
    &[
        (BLOCKS[0], "Весь блок приложений"),
        ("launcher", "Меню приложений"),
        ("search", "Поиск"),
        ("windows", "Все окна"),
        ("appmenu", "Меню приложения"),
    ],
    &[
        (BLOCKS[1], "Весь блок медиа"),
        ("music", "Плеер"),
        ("pip", "Картинка в картинке"),
        ("hub", "Сегодня"),
        ("calc", "Калькулятор"),
        ("notes", "Заметки"),
    ],
    &[
        (BLOCKS[2], "Весь системный блок"),
        ("controls", "Быстрые настройки"),
        ("outputs", "Звук"),
        ("tray", "Значки в трее"),
        ("notices", "Уведомления"),
        ("quick_power", "Питание"),
        ("links", "Подключения"),
        ("look", "Оформление"),
    ],
    &[
        (BLOCKS[3], "Весь блок часов"),
        ("clock", "Таймер и секундомер"),
        ("calendar", "Календарь"),
    ],
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Choice {
    pub design: u8,
    pub accent: Option<usize>,
    pub wallpaper: bool,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "PascalCase")]
pub struct Selection {
    base: Choice,
    picks: BTreeMap<String, Choice>,
}
impl Selection {
    pub fn validate(&mut self) {
        if !self.base.valid() {
            self.base = Choice::default()
        }
        self.base.accent = None;
        self.picks.retain(|key, choice| {
            !key.is_empty()
                && choice.valid()
                && TARGETS
                    .iter()
                    .flat_map(|group| group.iter())
                    .any(|(x, _)| x == key)
        });
    }
    pub(crate) fn pick(&self, group: usize, page: &str) -> Choice {
        let key = match page {
            "themes" | "style" | "wallfiles" | "hotkeys" | "personal" | "pointers" | "gallery"
            | "sizes" | "colors" | "dock" | "wave" => "look",
            "notices_access" => "notices",
            p => p,
        };
        let group = if group == 4 { APPS } else { group.min(3) };
        self.picks
            .get(key)
            .or_else(|| self.picks.get(BLOCKS[group]))
            .copied()
            .unwrap_or(self.base)
    }
    fn scope(&self, group: usize, key: &str) -> Choice {
        if group == 0 {
            self.base
        } else {
            self.pick(group - 1, key)
        }
    }
    pub fn wants_wallpaper(&self) -> bool {
        self.base.wallpaper || self.picks.values().any(|c| c.wallpaper)
    }
    pub fn name(&self) -> &'static str {
        self.base.scheme().name
    }
    pub fn overrides(&self) -> usize {
        self.picks.len()
    }
}
struct Scheme {
    name: &'static str,
    top: u32,
    bottom: u32,
    card: u32,
    secondary: u32,
    radius: f32,
    weight: u16,
}
const STYLES: [Scheme; 7] = [
    Scheme {
        name: "Лунокрай",
        top: 0xff2a3043,
        bottom: 0xff101523,
        card: 0xff2b3245,
        secondary: 0xffc7d1e5,
        radius: 16.,
        weight: 0,
    },
    Scheme {
        name: "Графит",
        top: 0xff1a1b1f,
        bottom: 0xff08090c,
        card: 0xff27292e,
        secondary: 0xffc5c6cb,
        radius: 8.,
        weight: 0,
    },
    Scheme {
        name: "Север",
        top: 0xff10425a,
        bottom: 0xff0a1626,
        card: 0xff16435a,
        secondary: 0xffb6e4f2,
        radius: 20.,
        weight: 0,
    },
    Scheme {
        name: "Слива",
        top: 0xff482e5f,
        bottom: 0xff1f132e,
        card: 0xff50375e,
        secondary: 0xffedd5ff,
        radius: 26.,
        weight: 100,
    },
    Scheme {
        name: "Янтарь",
        top: 0xff54311b,
        bottom: 0xff1c1412,
        card: 0xff493327,
        secondary: 0xffebccac,
        radius: 11.,
        weight: 100,
    },
    Scheme {
        name: "Хвоя",
        top: 0xff103f39,
        bottom: 0xff091d1b,
        card: 0xff1d463a,
        secondary: 0xffbae7d8,
        radius: 17.,
        weight: 0,
    },
    Scheme {
        name: "Чернила",
        top: 0xff111524,
        bottom: 0xff040610,
        card: 0xff191f35,
        secondary: 0xffbcc9f3,
        radius: 4.,
        weight: 100,
    },
];
impl Choice {
    fn valid(self) -> bool {
        (self.design as usize) < STYLES.len() && self.accent.is_none_or(|i| i < COLORS.len())
    }
    fn scheme(self) -> &'static Scheme {
        STYLES.get(self.design as usize).unwrap_or(&STYLES[0])
    }
    pub fn color(self, default: usize) -> u32 {
        COLORS[self.accent.unwrap_or(default).min(COLORS.len() - 1)]
    }
    pub(crate) fn strip_rgb(self) -> u32 {
        if self.design == 0 {
            return INK & 0x00ff_ffff;
        }
        let s = self.scheme();
        let avg = |n: u32| (((s.top >> n) & 255) + ((s.bottom >> n) & 255)) / 2;
        (avg(16) << 16) | (avg(8) << 8) | avg(0)
    }
    // Transform semantic surfaces only. Covers, icon pixels, status colours, and
    // the hit map stay intact. Glass keeps its own edge and reflection layers.
    pub(crate) fn tinted(self, ui: &mut Ui, paint: crate::panel_color::Paint) {
        // The user owns the background. Keep typography and corner radii,
        // plus all actual album art, previews, swatches and app icons.
        if self.design != 0 {
            let s = self.scheme();
            for op in &mut ui.ops {
                match op {
                    Draw::Box(r, rad, c) if *c == CARD && *rad > 0. && r.h >= 24. => {
                        *rad = s.radius.min(r.w.min(r.h) * 0.49);
                    }
                    Draw::Text(_, _, size, _, weight, _, false)
                        if *size >= 16. && *weight >= 500 =>
                    {
                        *weight = (*weight + s.weight).min(800);
                    }
                    _ => {}
                }
            }
        }
        paint.page(ui);
    }
    pub fn decorate(self, ui: &mut Ui, pad: f32, glass: bool, wall: Option<&Image>) {
        let s = self.scheme();
        let whole = Rect::new(-pad, -pad, ui.width + pad * 2., ui.height + pad * 2.);
        // Some players supply their own full-bleed colour before their cover.
        // Tint above that surface, while keeping the actual artwork unchanged.
        let backdrop = usize::from(
            matches!(ui.ops.first(),Some(Draw::Box(r,..)|Draw::Gradient(r,..)) if *r==whole),
        );
        if self.design != 0 {
            for op in &mut ui.ops {
                match op {
                    Draw::Box(r, rad, c) if *c == CARD && *rad > 0. && r.h >= 24. => {
                        *rad = s.radius.min(r.w.min(r.h) * 0.49);
                        *c = (s.card & 0xffffff) | if glass { 0xb8000000 } else { 0xff000000 };
                    }
                    Draw::Text(_, _, size, c, weight, _, icon) => {
                        if *c == GREY {
                            *c = s.secondary
                        }
                        if !*icon && *size >= 16. && *weight >= 500 {
                            *weight = (*weight + s.weight).min(800)
                        }
                    }
                    Draw::Arc(_, _, _, _, _, _, c) if *c == 0xff37373f => *c = 0xff606778,
                    _ => (),
                }
            }
            let tint = |c| {
                if glass {
                    (c & 0xffffff) | 0x99000000
                } else {
                    c
                }
            };
            ui.ops.insert(
                backdrop,
                Draw::Gradient(whole, 0., tint(s.top), tint(s.bottom)),
            );
        }
        if self.wallpaper
            && pad > 0.
            && let Some(image) = wall
        {
            ui.ops.insert(
                backdrop + usize::from(self.design != 0),
                Draw::Underlay(whole, image.clone(), 0.28),
            );
        }
    }
}

#[derive(Default)]
pub struct Editor {
    group: usize,
    target: usize,
    draft: Choice,
    confirm_all: bool,
    cursor: Option<usize>,
}
impl Editor {
    fn current(&self) -> (&'static str, &'static str) {
        TARGETS[self.group][self.target]
    }
    fn reload(&mut self, cfg: &Config) {
        self.cursor = None;
        self.draft = cfg.themes.scope(self.group, self.current().0);
        self.confirm_all = false;
    }
    pub fn open(&mut self, cfg: &Config) {
        self.reload(cfg)
    }
    fn group(&mut self, group: usize, cfg: &Config) {
        self.group = group.min(SCOPES.len() - 1);
        self.target = 0;
        self.reload(cfg);
    }
    fn page(&mut self, step: i32, cfg: &Config) {
        self.target =
            (self.target as i32 + step).rem_euclid(TARGETS[self.group].len() as i32) as usize;
        self.reload(cfg);
    }
    fn cycle(&mut self, delta: i32) {
        self.draft.design =
            (self.draft.design as i32 + delta).rem_euclid(STYLES.len() as i32) as u8;
        self.confirm_all = false;
    }
    fn apply(&mut self, cfg: &mut Config) -> bool {
        if self.group == 0 {
            if !cfg.themes.picks.is_empty() && !self.confirm_all {
                self.confirm_all = true;
                return false;
            }
            cfg.accent = self.draft.accent.unwrap_or(cfg.accent);
            self.draft.accent = None;
            cfg.themes = Selection {
                base: self.draft,
                picks: BTreeMap::new(),
            };
        } else {
            cfg.themes
                .picks
                .insert(self.current().0.to_string(), self.draft);
        }
        self.reload(cfg);
        true
    }
    fn reset(&mut self, cfg: &mut Config) {
        if self.group == 0 {
            cfg.themes.base = Choice::default();
        } else {
            cfg.themes.picks.remove(self.current().0);
        }
        self.reload(cfg);
    }
    fn sample(&self, ui: &mut Ui, wall: Option<&Image>) {
        let s = self.draft.scheme();
        let col = ui.accent;
        let y = 133.;
        let w = ui.width;
        ui.gradient(0., y, w, 164., 20., s.top, s.bottom);
        if self.draft.wallpaper
            && let Some(im) = wall
        {
            ui.ops
                .push(Draw::Underlay(Rect::new(0., y, w, 164.), im.clone(), 0.34));
        }
        let card = (s.card & 0xffffff) | 0xe2000000;
        let weight = 600 + s.weight;
        let rad = s.radius;
        let key = self.current().0;
        let variant = match key {
            "clock" | "calendar" | "block.clock" => 3,
            "launcher" | "search" | "windows" | "appmenu" | "block.apps" => 1,
            "music" | "pip" | "block.media" => 2,
            "notes" | "hub" | "notices" => 4,
            "calc" => 5,
            _ => 0,
        };
        match variant {
            0 => {
                ui.rect(14., y + 13., 186., 138., rad, card);
                for (i, (value, g)) in [("62", "\u{e767}"), ("70", "\u{e706}")]
                    .into_iter()
                    .enumerate()
                {
                    let x = 61. + i as f32 * 90.;
                    ui.arc(x, y + 76., 32., 135., 270., 5., 0xff68758c);
                    ui.arc(
                        x,
                        y + 76.,
                        32.,
                        135.,
                        if i == 0 { 167.4 } else { 189. },
                        5.,
                        col,
                    );
                    ui.center(x - 40., y + 54., 80., 28., value, 19., WHITE, weight);
                    ui.icon(x - 16., y + 81., 32., 20., g, 13., s.secondary);
                }
                for (i, (glyph, label)) in [("\u{e701}", "Wi-Fi"), ("\u{e7f6}", "Наушники")]
                    .into_iter()
                    .enumerate()
                {
                    let top = y + 13. + i as f32 * 73.;
                    ui.rect(209., top, 181., 65., rad, card);
                    ui.rect(221., top + 16., 33., 33., 16.5, col);
                    ui.icon(221., top + 16., 33., 33., glyph, 15., INK);
                    ui.text(264., top, 115., 65., label, 14., WHITE, weight);
                }
            }
            1 | 4 => {
                let entries = if variant == 1 {
                    [
                        ("\u{e721}", "Поиск приложений"),
                        ("\u{e8ef}", "Калькулятор"),
                        ("\u{e787}", "Календарь"),
                    ]
                } else {
                    [
                        ("\u{ea8f}", "Сегодня"),
                        ("\u{e73e}", "Проверить список дел"),
                        ("\u{e823}", "Таймер на 25 минут"),
                    ]
                };
                for (i, (icon, label)) in entries.into_iter().enumerate() {
                    let a = y + 13. + i as f32 * 48.;
                    ui.rect(
                        14.,
                        a,
                        376.,
                        42.,
                        rad.min(21.),
                        if i == 1 { col } else { card },
                    );
                    ui.icon(23., a, 35., 42., icon, 16., if i == 1 { INK } else { col });
                    ui.text(
                        66.,
                        a,
                        303.,
                        42.,
                        label,
                        14.4,
                        if i == 1 { INK } else { WHITE },
                        weight,
                    );
                }
            }
            2 => {
                ui.rect(14., y + 13., 376., 138., rad, card);
                ui.gradient(26., y + 25., 114., 114., rad, 0xffcb82b0, 0xff372466);
                ui.icon(26., y + 25., 114., 114., "\u{e8d6}", 42., WHITE);
                ui.text(159., y + 26., 200., 30., "Ночной город", 18., WHITE, weight);
                ui.text(
                    159.,
                    y + 53.,
                    200.,
                    23.,
                    "Воспроизведение",
                    13.,
                    s.secondary,
                    400,
                );
                ui.rect(159., y + 84., 207., 4., 2., 0xff636579);
                ui.rect(159., y + 84., 98., 4., 2., col);
                for (i, g) in ["\u{e892}", "\u{e769}", "\u{e893}"].into_iter().enumerate() {
                    ui.icon(
                        169. + i as f32 * 69.,
                        y + 94.,
                        44.,
                        42.,
                        g,
                        17.,
                        if i == 1 { col } else { WHITE },
                    )
                }
            }
            3 => {
                ui.rect(14., y + 13., 153., 138., rad, card);
                ui.center(14., y + 34., 153., 51., "09:41", 31., WHITE, weight);
                ui.center(14., y + 82., 153., 34., "Среда", 14., s.secondary, 500);
                ui.rect(176., y + 13., 214., 138., rad, card);
                for n in 0..15 {
                    let x = 186. + (n % 5) as f32 * 39.;
                    let top = y + 26. + (n / 5) as f32 * 39.;
                    if n == 7 {
                        ui.rect(x, top, 34., 34., 17., col)
                    }
                    ui.center(
                        x,
                        top,
                        34.,
                        34.,
                        &(n + 1).to_string(),
                        13.5,
                        if n == 7 { INK } else { WHITE },
                        600,
                    );
                }
            }
            _ => {
                ui.rect(14., y + 13., 376., 138., rad, card);
                ui.text(32., y + 26., 170., 35., "15% от 249", 15., s.secondary, 400);
                ui.text(32., y + 58., 176., 60., "37,35", 32., WHITE, weight);
                for (i, n) in ["1", "2", "3", "+", "4", "5", "6", "="]
                    .into_iter()
                    .enumerate()
                {
                    let x = 205. + (i % 4) as f32 * 43.;
                    let top = y + 39. + (i / 4) as f32 * 44.;
                    ui.rect(
                        x,
                        top,
                        38.,
                        38.,
                        rad.min(19.),
                        if i == 7 { col } else { 0x26ffffff },
                    );
                    ui.center(
                        x,
                        top,
                        38.,
                        38.,
                        n,
                        15.,
                        if i == 7 { INK } else { WHITE },
                        600,
                    );
                }
            }
        }
    }
    fn count() -> usize {
        TARGETS.iter().map(|g| g.len()).sum()
    }
    fn at(index: usize) -> Option<(usize, usize)> {
        TARGETS
            .iter()
            .enumerate()
            .flat_map(|(group, entries)| (0..entries.len()).map(move |target| (group, target)))
            .nth(index)
    }
    fn catalogue(&mut self) {
        self.cursor = Some(
            TARGETS
                .iter()
                .take(self.group)
                .map(|t| t.len())
                .sum::<usize>()
                + self.target,
        );
        self.confirm_all = false;
    }
    fn choose(&mut self, idx: usize, cfg: &Config) {
        if let Some((group, target)) = Self::at(idx) {
            self.cursor = None;
            if (self.group, self.target) != (group, target) {
                self.group = group;
                self.target = target;
                self.reload(cfg)
            }
        }
    }
    fn move_cursor(&mut self, delta: i32) {
        if let Some(from) = self.cursor {
            self.cursor = Some((from as i32 + delta).rem_euclid(Self::count() as i32) as usize);
        }
    }
    pub fn catalogue_key(&mut self, k: u32, cfg: &Config) -> bool {
        let Some(idx) = self.cursor else { return false };
        match k {
            13 => self.choose(idx, cfg),
            27 => self.cursor = None,
            37 => self.move_cursor(-1),
            38 => self.move_cursor(-5),
            39 => self.move_cursor(1),
            40 => self.move_cursor(5),
            _ => return false,
        }
        true
    }
    fn draw_catalogue(&self, ui: &mut Ui, cfg: &Config, idx: usize) {
        header(ui, "Что оформить", "theme:catalogue");
        let count = Self::count();
        let columns = 5;
        let step = 82.;
        let mut current = "";
        for j in 0..count {
            let Some((group, entry)) = Self::at(j) else {
                continue;
            };
            let (key, title) = TARGETS[group][entry];
            let (glyph, label) = match key {
                "" => ("\u{e737}", "Всё"),
                "block.apps" => ("\u{e80f}", "Весь Пуск"),
                "block.media" => ("\u{e768}", "Все медиа"),
                "block.system" => ("\u{e713}", "Система"),
                "block.clock" => ("\u{e917}", "Все часы"),
                "launcher" => ("\u{e71d}", "Пуск"),
                "search" => ("\u{e721}", "Поиск"),
                "windows" => ("\u{e7f4}", "Окна"),
                "appmenu" => ("\u{e712}", "Меню"),
                "music" => ("\u{e8d6}", "Плеер"),
                "pip" => ("\u{e8a7}", "Видео"),
                "hub" => ("\u{e80a}", "Сегодня"),
                "calc" => ("\u{e8ef}", "Счёт"),
                "notes" => ("\u{e70b}", "Заметки"),
                "controls" => ("\u{e9e9}", "Панель"),
                "outputs" => ("\u{e767}", "Звук"),
                "tray" => ("\u{e70e}", "Трей"),
                "notices" => ("\u{ea8f}", "Лента"),
                "quick_power" => ("\u{e945}", "Питание"),
                "links" => ("\u{e701}", "Сеть"),
                "look" => ("\u{e790}", "Вид"),
                "clock" => ("\u{e823}", "Таймер"),
                "calendar" => ("\u{e787}", "Календарь"),
                _ => ("\u{e713}", title),
            };
            let on = j == idx;
            let name = format!("theme:jump:{j}");
            if on {
                current = title
            }
            let row = j / columns;
            let size = (count - row * columns).min(columns);
            let x = (columns - size) as f32 * step / 2. + (j % columns) as f32 * step;
            let y = 50. + row as f32 * 81.;
            let color = if on { INK } else { WHITE };
            ui.rect(x, y, 76., 74., 16., if on { ui.accent } else { CARD });
            ui.button(&name, x, y, 76., 74., 16., title);
            ui.icon(x, y + 6., 76., 36., glyph, 20., color);
            ui.center(x + 1., y + 40., 74., 25., label, 11.4, color, 500);
            if let Some(choice) = cfg.themes.picks.get(key) {
                ui.rect(
                    x + 60.,
                    y + 9.,
                    7.,
                    7.,
                    3.5,
                    if on { INK } else { choice.color(cfg.accent) },
                );
            }
        }
        ui.center(0., 458., 404., 30., current, 15., ui.accent, 600);
        ui.center(
            0.,
            490.,
            404.,
            25.,
            "Точкой отмечены меню со своей темой",
            12.5,
            GREY,
            400,
        );
    }
    pub fn draw(&self, ui: &mut Ui, cfg: &Config, wall: Option<&Image>) {
        if let Some(idx) = self.cursor {
            self.draw_catalogue(ui, cfg, idx);
            return;
        }
        header(ui, "Темы блоков", "s:look");
        let w = ui.width;
        ui.rect(0., 44., w, 41., 15., CARD);
        let cell = (w - 8.) / 5.;
        for (i, t) in SCOPES.into_iter().enumerate() {
            let x = 4. + i as f32 * cell;
            let on = i == self.group;
            if on {
                ui.rect(x, 48., cell, 33., 11., ui.accent);
            }
            ui.button(&format!("theme:g:{i}"), x, 48., cell, 33., 11., t);
            ui.center(x, 48., cell, 33., t, 13., if on { INK } else { WHITE }, 600);
        }
        for (prefix, y, label) in [
            ("target", 89., self.current().1),
            ("design", 302., self.draft.scheme().name),
        ] {
            if prefix == "design" || self.group != 0 {
                for (i, (which, g, tip)) in [
                    ("prev", "\u{e76b}", "Назад"),
                    ("next", "\u{e76c}", "Вперёд"),
                ]
                .into_iter()
                .enumerate()
                {
                    let x = i as f32 * (w - 42.);
                    ui.rect(x, y + 1., 42., 36., 13., CARD);
                    ui.button(
                        &format!("theme:{prefix}:{which}"),
                        x,
                        y + 1.,
                        42.,
                        36.,
                        13.,
                        tip,
                    );
                    ui.icon(x, y + 1., 42., 36., g, 13., WHITE);
                }
            }
            if prefix == "design" {
                ui.center(47., y, w - 94., 23., label, 15., WHITE, 600);
                let pitch = 22.;
                for (i, s) in STYLES.iter().enumerate() {
                    let on = i == self.draft.design as usize;
                    let x = (w - pitch * STYLES.len() as f32) * 0.5 + i as f32 * pitch;
                    ui.hit(&format!("theme:dot:{i}"), x, y + 21., pitch, 21., s.name);
                    let width = if on { 15. } else { 5. };
                    ui.rect(
                        x + (pitch - width) * 0.5,
                        y + 29.,
                        width,
                        5.,
                        2.5,
                        if on { ui.accent } else { 0x60ffffff },
                    );
                }
            } else {
                ui.rect(48., y + 1., w - 96., 36., 13., CARD);
                ui.button(
                    "theme:catalogue",
                    48.,
                    y + 1.,
                    w - 96.,
                    36.,
                    13.,
                    "Выбрать блок или меню из списка",
                );
                ui.icon(51., y, 37., 38., "\u{e71d}", 15., ui.accent);
                ui.center(85., y, w - 170., 38., label, 13.8, WHITE, 600);
                ui.icon(w - 88., y, 37., 38., "\u{e70d}", 13., WHITE);
            }
        }
        self.sample(ui, wall);
        let cell = w / 8.;
        for (i, c) in COLORS.iter().copied().enumerate() {
            let x = i as f32 * cell;
            ui.round_button(
                &format!("theme:c:{i}"),
                Rect::new(x, 346., cell, 44.),
                38.,
                crate::views::ACCENT_NAMES[i],
            );
            ui.rect(x + (cell - 30.) * 0.5, 353., 30., 30., 15., c);
            if self.draft.accent.unwrap_or(cfg.accent) == i {
                ui.icon(x, 346., cell, 44., "\u{e73e}", 15., INK);
            }
        }
        ui.rect(0., 398., w, 44., 15., CARD);
        ui.button(
            "theme:wall",
            0.,
            398.,
            w,
            44.,
            15.,
            "Использовать кадр выбранных обоев под меню",
        );
        ui.icon(9., 398., 34., 44., "\u{eb9f}", 16., ui.accent);
        ui.text(
            51.,
            398.,
            w - 118.,
            44.,
            "Обои на фоне меню",
            14.,
            WHITE,
            500,
        );
        let on = self.draft.wallpaper;
        ui.rect(
            w - 52.,
            410.,
            38.,
            20.,
            10.,
            if on { ui.accent } else { 0xff474857 },
        );
        ui.rect(
            if on { w - 31. } else { w - 49. },
            413.,
            14.,
            14.,
            7.,
            if on { INK } else { WHITE },
        );
        let note = if self.confirm_all {
            "Заменить также отдельные темы блоков?"
        } else if self.group == 0 && cfg.themes.overrides() > 0 {
            "Применение заменит отдельные темы блоков"
        } else if self.group == 0 {
            "Одна тема для всех блоков и меню"
        } else if self.target == 0 {
            "Отдельно настроенные меню сохранят свой вид"
        } else {
            "Тема изменится только в этом меню"
        };
        ui.center(
            0.,
            445.,
            w,
            28.,
            note,
            12.7,
            if self.confirm_all { 0xffffca82 } else { GREY },
            400,
        );
        let text = if self.confirm_all {
            "Да, ко всем"
        } else if self.group == 0 {
            "Применить ко всем"
        } else {
            "Применить"
        };
        for (x, width, id, label, on) in [
            (
                0.,
                157.,
                "theme:reset",
                if self.group == 0 {
                    "Стандартная"
                } else {
                    "Как у блока"
                },
                false,
            ),
            (165., 239., "theme:apply", text, true),
        ] {
            ui.rect(x, 479., width, 46., 15., if on { ui.accent } else { CARD });
            ui.button(id, x, 479., width, 46., 15., label);
            ui.center(
                x,
                479.,
                width,
                46.,
                label,
                14.,
                if on { INK } else { WHITE },
                600,
            );
        }
    }
}

impl Bar {
    pub fn theme_choice(&self, slot: usize, page: &str) -> Choice {
        if page == "themes" {
            self.themes.draft
        } else {
            self.cfg.themes.pick(crate::layout::family(slot), page)
        }
    }
    pub fn theme_wallpaper(&self) -> Option<&Image> {
        if let Some(path) = self.cfg.wallpaper_file() {
            self.wall.thumbnails.get(path)
        } else {
            Some(crate::style::poster(self.cfg.wallpaper_palette as usize))
        }
    }
    pub fn theme_event(&mut self, event: &Event) -> bool {
        if self.page != "themes" {
            return false;
        }
        let mut save = false;
        if self.themes.cursor.is_some() {
            if let Kind::Wheel(steps) = event.kind {
                self.themes.move_cursor(-steps.signum());
            } else if event.kind == Kind::Click {
                if event.id == "theme:catalogue" {
                    self.themes.cursor = None;
                } else if let Some(i) = event
                    .id
                    .strip_prefix("theme:jump:")
                    .and_then(|s| s.parse().ok())
                {
                    self.themes.choose(i, &self.cfg)
                } else {
                    return false;
                }
            } else {
                return false;
            }
            self.dirty(CONTROL);
            return true;
        }
        if let Kind::Wheel(steps) = event.kind {
            self.themes.cycle(-steps.signum());
        } else if event.kind == Kind::Click {
            let key = event.id.as_str();
            if key != "theme:apply" {
                self.themes.confirm_all = false
            }
            match key {
                "theme:catalogue" => self.themes.catalogue(),
                k if k.starts_with("theme:dot:") => {
                    if let Ok(index) = k[10..].parse::<usize>()
                        && index < STYLES.len()
                    {
                        self.themes.draft.design = index as u8;
                    }
                }
                "theme:target:prev" => self.themes.page(-1, &self.cfg),
                "theme:target:next" => self.themes.page(1, &self.cfg),
                "theme:design:prev" => self.themes.cycle(-1),
                "theme:design:next" => self.themes.cycle(1),
                "theme:wall" => self.themes.draft.wallpaper ^= true,
                "theme:apply" => save = self.themes.apply(&mut self.cfg),
                "theme:reset" => {
                    self.themes.reset(&mut self.cfg);
                    save = true
                }
                k if k.starts_with("theme:c:") => {
                    if let Ok(i) = k[8..].parse::<usize>()
                        && i < COLORS.len()
                    {
                        self.themes.draft.accent = Some(i)
                    }
                }
                k if k.starts_with("theme:g:") => {
                    if let Ok(i) = k[8..].parse::<usize>()
                        && i < SCOPES.len()
                    {
                        self.themes.group(i, &self.cfg)
                    }
                }
                _ => return false,
            }
        } else {
            return false;
        }
        if save {
            self.settings_changed();
            self.switch("look");
        } else {
            self.dirty(CONTROL)
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_defaults_bad_styles_and_foreign_settings_survive() {
        let mut cfg:Config=serde_json::from_str(r#"{"Motion":true,"ExtraKey":2,"Themes":{"Base":{"Design":255},"Picks":{"unknown":{},"clock":{"Accent":99}}}}"#).unwrap();
        cfg.themes.validate();
        assert_eq!(cfg.themes, Selection::default());
        assert_eq!(serde_json::to_value(&cfg).unwrap()["ExtraKey"], 2);
        assert!(cfg.motion && !cfg.calm && !cfg.windows_notices);
    }
    #[test]
    fn custom_page_wins_and_global_reset_asks_before_replacing() {
        let mut cfg = Config::default();
        let mut editor = Editor::default();
        editor.group(4, &cfg);
        editor.cycle(2);
        assert_eq!(cfg.themes, Selection::default());
        assert!(editor.apply(&mut cfg));
        editor.page(-1, &cfg);
        editor.cycle(1);
        editor.draft.accent = Some(6);
        assert!(editor.apply(&mut cfg));
        assert_eq!(cfg.themes.pick(DATE, "calendar").design, 3);
        assert_eq!(cfg.themes.pick(DATE, "clock").design, 2);
        assert_eq!(cfg.themes.pick(DATE, "").design, 2);
        assert_eq!(cfg.themes.pick(CONTROL, "").design, 0);
        let copy: Config = serde_json::from_slice(&serde_json::to_vec(&cfg).unwrap()).unwrap();
        assert_eq!(copy.themes, cfg.themes);
        editor.group(0, &cfg);
        editor.cycle(-1);
        assert!(!editor.apply(&mut cfg));
        assert_eq!(cfg.themes.overrides(), 2);
        assert!(editor.apply(&mut cfg));
        assert_eq!(cfg.themes.overrides(), 0);
        assert_eq!(cfg.themes.pick(DATE, "calendar").design, 6);
    }
    #[test]
    fn catalogue_visits_every_target_without_changing_preferences() {
        let cfg = Config::default();
        let mut editor = Editor::default();
        editor.catalogue();
        let mut ui = Ui::new(404., 526., cfg.color());
        editor.draw(&mut ui, &cfg, None);
        assert!(ui.hits.iter().all(|h| h.rect.x >= 0.
            && h.rect.y >= 0.
            && h.rect.x + h.rect.w <= ui.width + 0.01
            && h.rect.y + h.rect.h <= ui.height + 0.01));
        let cells: Vec<_> = ui
            .hits
            .iter()
            .filter(|h| h.id.starts_with("theme:jump:"))
            .collect();
        assert_eq!(cells.len(), 23);
        for (i, c) in cells.iter().enumerate() {
            editor.choose(i, &cfg);
            assert_eq!(editor.current().1, c.tip);
            editor.catalogue();
            assert_eq!(editor.cursor, Some(i));
        }
        assert!(editor.catalogue_key(39, &cfg));
        assert_eq!(editor.cursor, Some(0));
        assert!(editor.catalogue_key(13, &cfg));
        assert_eq!(editor.group, 0);
        editor.cycle(3);
        editor.catalogue();
        editor.catalogue_key(27, &cfg);
        assert_eq!(editor.draft.design, 3);
        assert_eq!(cfg.themes, Selection::default());
    }
    #[test]
    fn hover_and_pressed_follow_themed_tiles_without_changing_click_targets() {
        for design in 0..STYLES.len() {
            for pressed in [false, true] {
                let mut ui = Ui::new(334., 480., COLORS[0]);
                ui.hover = "s:net".into();
                if pressed {
                    ui.pressed = ui.hover.clone();
                }
                ui.rect(0., 0., 163., 112., 21., CARD);
                ui.icon(4., 4., 14., 14., "+", 13., WHITE);
                ui.button("s:net", 0., 0., 163., 112., 18., "");
                Choice {
                    design: design as u8,
                    ..Default::default()
                }
                .decorate(&mut ui, 16., true, None);
                let (i, r, rad) = ui
                    .ops
                    .iter()
                    .enumerate()
                    .find_map(|(i, op)| match op {
                        Draw::Highlight(r, rad, _) => Some((i, *r, *rad)),
                        _ => None,
                    })
                    .unwrap();
                let bg = ui
                    .ops
                    .iter()
                    .find_map(|op| match op {
                        Draw::Box(rect, rad, _) if *rect == r => Some(*rad),
                        _ => None,
                    })
                    .unwrap();
                assert_eq!(r, ui.hits[0].rect);
                assert_eq!(ui.highlight_radius(i, r, rad), bg);
                assert_eq!(ui.highlight_radius(i, Rect::new(0., 0., 30., 20.), 7.), 7.);
                let mut swatch = Ui::new(360., 44., COLORS[0]);
                swatch.hover = "color".into();
                if pressed {
                    swatch.pressed = swatch.hover.clone();
                }
                let cell = Rect::new(72., 0., 35., 38.);
                swatch.round_button("color", cell, 32., "");
                assert_eq!(swatch.hits[0].rect, cell);
                assert!(
                    matches!(swatch.ops.as_slice(),[Draw::Box(r,16.,_)] if *r==Rect::new(73.5,3.,32.,32.))
                );
            }
        }
    }
    #[test]
    fn opaque_player_background_does_not_cover_a_custom_theme() {
        let mut ui = Ui::new(348., 494., COLORS[0]);
        ui.rect(-16., -16., 380., 526., 26., INK);
        ui.text(12., 100., 200., 30., "Песня", 20., WHITE, 600);
        Choice {
            design: 2,
            ..Default::default()
        }
        .decorate(&mut ui, 16., true, None);
        assert!(matches!(ui.ops[1], Draw::Gradient(..)));
        assert!(matches!(ui.ops[2], Draw::Text(..)));
    }
    #[test]
    fn all_drafts_keep_hit_targets_and_expose_each_design() {
        let cfg = Config::default();
        let mut e = Editor::default();
        assert_eq!(SCOPES.len(), TARGETS.len());
        for (group, &targets) in TARGETS.iter().enumerate() {
            e.group(group, &cfg);
            for _ in targets {
                for _ in STYLES {
                    let mut ui = Ui::new(404., 526., cfg.color());
                    e.draw(&mut ui, &cfg, None);
                    let count = ui.hits.len();
                    e.draft.decorate(&mut ui, 16., true, None);
                    assert_eq!(count, ui.hits.len());
                    assert!(ui.hits.iter().all(|h| h.rect.x >= 0.
                        && h.rect.y >= 0.
                        && h.rect.w + h.rect.x <= ui.width + 0.01
                        && h.rect.y + h.rect.h <= ui.height + 0.01));
                    e.cycle(1);
                }
                e.page(1, &cfg);
            }
        }
    }
}
