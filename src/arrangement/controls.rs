//! Live placement controls. Each command changes the same model used by
//! dragging on the desktop, including the shortcuts for keyboard layout.
use super::{PRESETS, title};
use crate::{bar::Bar, clusters::Groups, i18n::pick, layout::*, ui::*};

fn names() -> [&'static str; N] {
    [
        pick("Приложения", "Applications", "应用"),
        pick("Плеер", "Player", "播放器"),
        pick("Сеть", "Network", "网络"),
        pick("Часы и дата", "Time and date", "时间和日期"),
        pick("Звук", "Sound", "声音"),
        pick("Язык ввода", "Input language", "输入语言"),
        pick("Батарея", "Battery", "电池"),
        pick("Системный трей", "System tray", "系统托盘"),
        pick("Сегодня", "Today", "今天"),
        pick("Уведомления", "Notifications", "通知"),
    ]
}
const ICONS: [&str; N] = [
    "\u{e71d}", "\u{e8d6}", "\u{e701}", "\u{e917}", "\u{e767}", "\u{e765}", "\u{e850}", "\u{e70e}",
    "\u{e787}", "\u{ea8f}",
];

fn tint(color: u32, a: u32) -> u32 {
    (color & 0xffffff) | (a << 24)
}

fn preview(ui: &mut Ui, bar: &Bar) {
    let hi = ui.accent;
    ui.gradient(0., 44., 432., 105., 18., 0xff0c1022, 0xff293e5b);
    for i in 0..29 {
        let x = (i * 163 % 392) as f32 + 20.;
        let y = 68. + (i * 101 % 55) as f32;
        let r = if i % 3 == 0 { 1.6 } else { 1. };
        ui.rect(x, y, r, r, r * 0.5, 0x80e0eafe)
    }
    for (r, alpha) in [(31., 0x0b), (26., 0x11), (22., 0x16)] {
        ui.rect(216. - r, 96. - r, 2. * r, 2. * r, r, tint(hi, alpha));
    }
    ui.gradient(200., 80., 32., 32., 16., 0xffedf6ff, hi);
    ui.rect(210., 79., 26., 26., 13., 0xff263556);
    let widths = [96., 68., 25., 42., 25., 31., 25., 23., 25., 25.];
    for upper in [true, false] {
        let rail: Vec<_> = bar.cfg.rail(upper, bar.devices.state.portable).collect();
        let links = bar.cfg.arrangement.groups;
        let gap = |j: usize| {
            if j == 0 || links.linked(rail[j - 1], rail[j]) {
                0.
            } else {
                4.
            }
        };
        let total: f32 = rail
            .iter()
            .enumerate()
            .map(|(j, &i)| widths[i] + gap(j))
            .sum();
        let mut x = if bar.cfg.taskbar.left {
            12.
        } else {
            (432. - total) * 0.5
        };
        let y = if upper { 51. } else { 121. };
        for (j, &i) in rail.iter().enumerate() {
            x += gap(j);
            let w = widths[i];
            if j == 0 || gap(j) > 0. {
                let mut span = w;
                for k in j + 1..rail.len() {
                    if gap(k) > 0. {
                        break;
                    }
                    span += widths[rail[k]];
                }
                ui.rect(x, y, span, 21., 10.5, 0xfa0b0c14);
            }
            ui.raw_button(&format!("arrange:flip:{i}"), x, y, w, 21., 10., names()[i]);
            match i {
                APPS => {
                    for (n, c) in [
                        0xff51bcff, 0xffffa853, 0xff99dbab, hi, 0xfffa7884, 0xff78d3e6,
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        ui.rect(x + 8. + n as f32 * 14., y + 5.5, 10., 10., 3., c);
                    }
                }
                MUSIC => {
                    ui.gradient(x + 4., y + 4., 13., 13., 4., 0xfffdac8b, 0xff51396f);
                    ui.rect(x + 21., y + 8.5, 24., 4., 2., 0xc0ffffff);
                    for (k, h) in [4., 10., 7., 3.].into_iter().enumerate() {
                        ui.rect(x + 50. + k as f32 * 3.5, y + 10.5 - h * 0.5, 2., h, 1., hi);
                    }
                }
                LANG => ui.raw_center(x, y, w, 21., &bar.lang, 9.5, WHITE, 700),
                DATE => ui.raw_center(x, y, w, 21., "9:41", 10., WHITE, 600),
                _ => ui.icon(x, y, w, 21., ICONS[i], 10.5, WHITE),
            }
            x += w;
        }
    }
}

fn action(ui: &mut Ui, x: f32, w: f32, id: &str, label: &str, icon: &str) {
    ui.rect(x, 201., w, 37., 13., CARD);
    ui.raw_button(id, x, 201., w, 37., 13., label);
    if w < 60. {
        ui.icon(x, 201., w, 37., icon, 15., ui.accent);
    } else {
        ui.icon(x + 9., 201., 28., 37., icon, 15., ui.accent);
        ui.raw_center(x + 31., 201., w - 40., 37., label, 13.2, WHITE, 600);
    }
}
fn side(ui: &mut Ui, i: usize, y: f32, h: f32, top: bool) {
    let bh = (h - 5.).min(29.);
    let cy = y + (h - bh) * 0.5;
    ui.rect(272., cy, 153., bh, 9., 0x40000000);
    for (d, label) in [pick("Вверх", "Top", "顶部"), pick("Вниз", "Bottom", "底部")]
        .into_iter()
        .enumerate()
    {
        let x = 274. + d as f32 * 75.;
        let active = top == (d == 0);
        if active {
            ui.rect(x, cy + 1.5, 74., bh - 3., 7.5, tint(ui.accent, 54))
        }
        ui.raw_button(&format!("arrange:edge:{i}:{d}"), x, cy, 74., bh, 8., label);
        let ink = if active { ui.accent } else { GREY };
        ui.icon(
            x + 3.,
            cy,
            19.,
            bh,
            if d == 0 { "\u{e74a}" } else { "\u{e74b}" },
            11.,
            ink,
        );
        ui.raw_center(x + 19., cy, 51., bh, label, 12., ink, 600);
    }
}
fn positions(bar: &Bar, ui: &mut Ui) {
    let opts = bar.cfg.arrangement;
    let portable = bar.devices.state.portable;
    let count = bar.cfg.rail(true, portable).count() + bar.cfg.rail(false, portable).count();
    let h = 222. / count.max(1) as f32;
    let mut y = 299.;
    ui.rect(0., 295., 432., 230., 16., CARD);
    for top in [true, false] {
        let rail: Vec<_> = bar.cfg.rail(top, portable).collect();
        for (j, &i) in rail.iter().enumerate() {
            let linked = j > 0 && opts.groups.linked(rail[j - 1], i);
            if j > 0 {
                let label = if linked {
                    pick(
                        "Разделить с предыдущим",
                        "Split from previous",
                        "与前一项分开",
                    )
                } else {
                    pick("Соединить с предыдущим", "Join previous", "与前一项合并")
                };
                let id = format!("arrange:seam:{i}");
                let cy = y + h * 0.5;
                if linked {
                    ui.rect(7., cy - 10., 25., 20., 7., tint(ui.accent, 29));
                }
                ui.raw_button(&id, 5., y + 0.5, 29., h - 1., 8., label);
                ui.icon(
                    5.,
                    y,
                    29.,
                    h,
                    "\u{e71b}",
                    13.,
                    if linked { ui.accent } else { 0x91cecedb },
                );
            } else if y > 300. {
                ui.rect(13., y - 0.5, 406., 1., 0.5, 0x24ffffff);
            }
            ui.icon(36., y, 26., h, ICONS[i], 14.5, ui.accent);
            ui.raw_text(68., y, 135., h, names()[i], 13., WHITE, 500);
            for (d, label) in [
                pick("Влево", "Move left", "向左移动"),
                pick("Вправо", "Move right", "向右移动"),
            ]
            .into_iter()
            .enumerate()
            {
                let active = if d == 0 { j > 0 } else { j + 1 < rail.len() };
                let x = 204. + 30. * d as f32;
                if active {
                    ui.raw_button(
                        &format!("arrange:move:{i}:{d}"),
                        x,
                        y + 1.,
                        29.,
                        h - 2.,
                        8.,
                        label,
                    );
                }
                ui.icon(
                    x,
                    y,
                    29.,
                    h,
                    if d == 0 { "\u{e76b}" } else { "\u{e76c}" },
                    11.,
                    if active { WHITE } else { 0x45ffffff },
                );
            }
            side(ui, i, y, h, top);
            y += h;
        }
    }
}
fn layout_shortcuts(bar: &Bar, ui: &mut Ui) {
    let opts = bar.cfg.arrangement;
    let here: Vec<_> = bar
        .cfg
        .rail(opts.top[LANG], bar.devices.state.portable)
        .collect();
    let connected =
        |l: usize, r: usize| opts.groups.linked(l, r) && here.windows(2).any(|p| p == [l, r]);
    let at_sound = connected(SOUND, LANG);
    let at_date = connected(LANG, DATE);
    let alone = !here
        .windows(2)
        .any(|p| p.contains(&LANG) && opts.groups.linked(p[0], p[1]));
    ui.rect(0., 245., 432., 43., 14., CARD);
    ui.raw_text(13., 245., 117., 43., names()[LANG], 13.2, WHITE, 600);
    for (n, (label, active)) in [
        (pick("За звуком", "By sound", "音量后"), at_sound),
        (pick("У часов", "By clock", "时钟前"), at_date && !at_sound),
        (pick("Отдельно", "Separate", "独立"), alone),
    ]
    .into_iter()
    .enumerate()
    {
        let x = 130. + 99. * n as f32;
        if active {
            ui.rect(x, 251., 96., 31., 10., tint(ui.accent, 50));
        }
        ui.raw_button(&format!("arrange:lang:{n}"), x, 251., 96., 31., 10., label);
        ui.raw_center(
            x,
            251.,
            96.,
            31.,
            label,
            12.5,
            if active { ui.accent } else { GREY },
            600,
        );
    }
}

impl Bar {
    pub(crate) fn draw_arrangement(&self, ui: &mut Ui) {
        crate::views::header(ui, title(), "s:look");
        preview(ui, self);
        let opts = self.cfg.arrangement;
        ui.rect(0., 156., 432., 38., 13., CARD);
        for (j, text) in [
            pick("Внизу", "Bottom", "底部"),
            pick("Два ряда", "Split", "分上下两排"),
            pick("Вверху", "Top", "顶部"),
        ]
        .into_iter()
        .enumerate()
        {
            let x = 4. + 142. * j as f32;
            let on = (0..N)
                .filter(|&i| {
                    present(
                        i,
                        self.cfg.music,
                        self.cfg.islands,
                        self.devices.state.portable,
                    )
                })
                .all(|i| opts.top[i] == PRESETS[j][i]);
            if on {
                ui.rect(x, 160., 140., 30., 10., ui.accent);
            }
            ui.raw_button(
                &format!("arrange:preset:{j}"),
                x,
                160.,
                140.,
                30.,
                10.,
                text,
            );
            ui.raw_center(
                x,
                160.,
                140.,
                30.,
                text,
                13.,
                if on { INK } else { WHITE },
                600,
            );
        }
        action(
            ui,
            0.,
            192.,
            "arrange:all",
            pick("Объединить всё", "Join all", "全部合并"),
            "\u{e71b}",
        );
        action(
            ui,
            199.,
            179.,
            "arrange:apart",
            pick("Разделить", "Separate all", "全部分开"),
            "\u{e8a7}",
        );
        action(
            ui,
            385.,
            47.,
            "arrange:reset",
            pick(
                "Вернуть исходное расположение",
                "Restore default layout",
                "恢复默认布局",
            ),
            "\u{e777}",
        );
        layout_shortcuts(self, ui);
        positions(self, ui);
        let label = pick(
            "«Пуск» и поиск по центру",
            "Center Start and search",
            "开始菜单和搜索居中",
        );
        ui.rect(0., 532., 432., 49., 15., CARD);
        ui.raw_button("arrange:center", 0., 532., 432., 49., 15., label);
        ui.raw_text(14., 536., 343., 21., label, 13.8, WHITE, 600);
        ui.raw_text(
            14.,
            557.,
            351.,
            20.,
            if opts.centered {
                pick(
                    "Оставлять Dock на экране",
                    "Keep the Dock visible",
                    "保留屏幕上的程序坞",
                )
            } else {
                pick(
                    "Раскрывать в панели",
                    "Expand within the bar",
                    "在面板中展开",
                )
            },
            12.4,
            GREY,
            400,
        );
        ui.rect(
            380.,
            546.,
            38.,
            21.,
            10.5,
            if opts.centered { ui.accent } else { 0xff3d3d4b },
        );
        ui.rect(
            if opts.centered { 399. } else { 382. },
            548.,
            17.,
            17.,
            8.5,
            if opts.centered { INK } else { WHITE },
        );
        for (i, (id, icon, label)) in [
            (
                "s:notices",
                "\u{e7f4}",
                pick("Уведомления", "Notifications", "通知"),
            ),
            ("s:tray", "\u{e70e}", pick("Трей", "Tray", "托盘")),
            (
                "s:clips",
                "\u{e77f}",
                pick("Буфер обмена", "Clipboard", "剪贴板"),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let x = 146. * i as f32;
            ui.rect(x, 588., 140., 40., 12., CARD);
            ui.raw_button(id, x, 588., 140., 40., 12., label);
            ui.icon(x + 6., 588., 26., 40., icon, 14., ui.accent);
            ui.raw_center(x + 27., 588., 109., 40., label, 12., WHITE, 500);
        }
        ui.raw_center(
            0.,
            633.,
            432.,
            24.,
            pick(
                "Для соединения подержите один блок над другим",
                "Hold a block over another to join them",
                "将一个区块拖放并停留在另一个区块上即可合并",
            ),
            12.2,
            GREY,
            400,
        );
    }
    pub(crate) fn arrange_event(&mut self, e: &Event) -> bool {
        if self.page != "arrange" || e.kind != Kind::Click {
            return false;
        }
        let Some(id) = e.id.strip_prefix("arrange:") else {
            return false;
        };
        let before = self.cfg.arrangement;
        let old_order = self.cfg.sequence();
        let portable = self.devices.state.portable;
        let o = &mut self.cfg;
        match id {
            "center" => o.arrangement.centered ^= true,
            "all" => {
                let top = o.arrangement.top[APPS];
                o.arrangement.top.fill(top);
                o.arrangement.groups = Groups::ONE;
            }
            "apart" => o.arrangement.groups = Groups::SEPARATE,
            "reset" => o.restore_layout(),
            "lang:0" => o.join_by(LANG, SOUND, true),
            "lang:1" => o.join_by(LANG, DATE, false),
            "lang:2" => o.arrangement.groups.detach(LANG),
            _ => {
                let mut fields = id.split(':');
                let Some(cmd) = fields.next() else {
                    return false;
                };
                let Some(i) = fields
                    .next()
                    .and_then(|v| v.parse::<usize>().ok())
                    .filter(|i| *i < N)
                else {
                    return false;
                };
                let d = fields.next();
                if fields.next().is_some() {
                    return false;
                }
                match (cmd, d) {
                    ("preset", None) if i < PRESETS.len() => o.arrangement.top = PRESETS[i],
                    ("edge", Some("0" | "1")) | ("flip", None) => {
                        let top = if cmd == "flip" {
                            !o.arrangement.top[i]
                        } else {
                            d == Some("0")
                        };
                        if top != o.arrangement.top[i] {
                            o.arrangement.groups.detach(i);
                            o.arrangement.top[i] = top;
                        }
                    }
                    ("move", Some("0" | "1")) | ("seam", None) => {
                        let top = o.arrangement.top[i];
                        let rail: Vec<_> = o.rail(top, portable).collect();
                        if cmd == "seam" {
                            o.arrangement.groups.seam(i, &rail);
                        } else if let Some(j) = rail.iter().position(|&k| k == i) {
                            let after = d == Some("1");
                            let adjacent = if after { j + 1 } else { j.wrapping_sub(1) };
                            if let Some(&next) = rail.get(adjacent) {
                                o.position_by(i, next, after);
                            }
                        }
                    }
                    _ => return false,
                }
            }
        }
        if before != o.arrangement || old_order != o.sequence() {
            self.settings_changed();
        }
        true
    }
}
