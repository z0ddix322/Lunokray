//! Native taskbar controls; panels use the same local coordinates at every scale.
#![allow(clippy::too_many_arguments)]
use crate::i18n::{pick, tr};
use crate::{
    apps::Apps,
    config::{COLORS, Config},
    planner::Planner,
    sound::Sound,
    system::Status,
    ui::*,
};
use chrono::{Local, Timelike};
const VIOLET: u32 = 0xffd5c5fe;
pub fn apps(
    ui: &mut Ui,
    a: &mut Apps,
    frame: Option<std::time::Instant>,
    opts: &crate::taskbar::Options,
    icon: u8,
) {
    let scale = icon as f32 / 26.;
    ui.button("s:launcher", 6., 4., 36., 36., 10., "Приложения  ·  Win");
    for i in 0..4 {
        let x = 24. + ((i % 2) as f32 * 10.6 - 10.) * scale;
        let y = 22. + ((i / 2) as f32 * 10.6 - 10.) * scale;
        let (c, b) = if i < 2 {
            (0xff98e6fe, 0xff47baff)
        } else {
            (0xff65c4ff, 0xff2788fc)
        };
        ui.gradient(x, y, 9. * scale, 9. * scale, 2.2 * scale, c, b);
    }
    let mut x = 42.;
    for (enabled, id, glyph, hint) in [
        (
            opts.search,
            "s:search",
            "\u{e721}",
            if opts.system_search {
                "Поиск Windows"
            } else {
                "Поиск и вычисления"
            },
        ),
        (
            opts.tasks,
            "s:windows",
            "\u{e7c4}",
            if opts.task_view {
                "Представление задач  ·  Win + Tab"
            } else {
                "Все окна"
            },
        ),
        (opts.widgets, "s:widgets", "\u{e80f}", "Виджеты  ·  Win + W"),
    ] {
        if !enabled {
            continue;
        }
        ui.button(id, x, 4., 36., 36., 10., hint);
        ui.icon(x, 3., 36., 37., glyph, 17.4 * scale, WHITE);
        x += 36.;
    }
    ui.rect(x + 4., 11., 1., 22., 0., 0x33ffffff);
    let mut items = Ui::new(a.width(), 44., ui.accent);
    items.hover = ui.hover.clone();
    items.pressed = ui.pressed.clone();
    items.motion = ui.motion;
    items.calm = ui.calm;
    items.time = ui.time;
    a.strip(&mut items, frame);
    ui.append(items, opts.offset(), 0.);
}
pub(crate) fn speaker(s: &Sound) -> &'static str {
    if s.muted() || !s.available() || s.volume() <= 0 {
        "\u{e74f}"
    } else if s.volume() < 33 {
        "\u{e993}"
    } else if s.volume() < 66 {
        "\u{e994}"
    } else {
        "\u{e995}"
    }
}
pub(crate) fn net(s: &Status) -> &'static str {
    if s.wifi {
        "\u{e701}"
    } else if s.connected {
        "\u{e839}"
    } else {
        "\u{e774}"
    }
}
pub(crate) fn volume_label(s: &Sound) -> String {
    if !s.available() {
        tr("Устройство вывода недоступно").to_string()
    } else if s.muted() {
        tr("Звук выключен").to_string()
    } else {
        format!(
            "{}  ·  {} %  ·  {}",
            tr("Вывод звука"),
            s.volume(),
            tr("Колесо меняет громкость")
        )
    }
}
pub fn system(ui: &mut Ui, lang: &str, s: &Sound, info: &Status, unread: usize) {
    let label = volume_label(s);
    let mut x = 9.;
    for (width, id, g, size, hint) in [
        (27., "s:tray", "\u{e70e}", 13., "Значки в трее"),
        (30., "s:controls", net(info), 16., "Быстрые настройки"),
        (30., "s:speaker", speaker(s), 17., label.as_str()),
        (30., "s:lang", lang, 12.4, "Сменить раскладку"),
        (30., "s:hub", "\u{e787}", 16., "Сегодня и быстрый доступ"),
        (30., "s:notices", "\u{ea8f}", 16., "Уведомления"),
    ] {
        ui.button(id, x, 5., width, 34., 10., hint);
        if id == "s:lang" {
            ui.center(x, 0., width, 44., g, size, WHITE, 600)
        } else {
            ui.icon(x, 0., width, 44., g, size, WHITE)
        }
        if id == "s:notices" && unread > 0 {
            ui.rect(x + 16., 6., 14., 14., 7., ui.accent);
            let count = if unread > 9 {
                "9+".to_string()
            } else {
                unread.to_string()
            };
            ui.center(x + 16., 6., 14., 14., &count, 9., INK, 700);
        }
        x += width;
    }
}
fn day_width() -> f32 {
    crate::i18n::pick(46., 54., 52.)
}
pub fn date_width(o: &Config, timer: &str) -> f32 {
    (if !o.taskbar.clock {
        48.
    } else if o.seconds {
        100. + day_width()
    } else {
        72. + day_width()
    }) + if timer.is_empty() {
        0.
    } else if timer.len() > 5 {
        78.
    } else {
        60.
    }
}
pub fn date(ui: &mut Ui, o: &Config, timer: &str) {
    if !o.taskbar.clock {
        ui.button(
            "s:calendar",
            6.,
            4.,
            36.,
            36.,
            10.,
            "Календарь · ПКМ для настройки часов",
        );
        ui.icon(6., 0., 36., 44., "\u{e787}", 17., WHITE);
        if !timer.is_empty() {
            let width = ui.width - 48.;
            ui.button("s:timer", 42., 5., width, 34., 10., "Показать таймер");
            ui.center(42., 0., width, 44., timer, 13., 0xffffbc72, 600);
        }
        return;
    }
    let n = Local::now();
    let w = if o.seconds { 80. } else { 52. };
    let time = n
        .format(if o.seconds { "%H:%M:%S" } else { "%H:%M" })
        .to_string();
    let day = crate::i18n::planner::bar_day(n.date_naive());
    let tip = format!(
        "{}  ·  {}",
        crate::i18n::planner::full_date(n.date_naive()),
        tr("Календарь")
    );
    ui.button("s:clock", 10., 5., w, 34., 10., "Часы и таймер");
    ui.center(10., 0., w, 44., &time, 14.4, WHITE, 600);
    ui.button("s:calendar", 10. + w, 5., day_width(), 34., 10., &tip);
    ui.center(10. + w, 0., day_width(), 44., &day, 13.4, 0xffcdcdd5, 400);
    if !timer.is_empty() {
        let width = ui.width - w - 20. - day_width();
        ui.button(
            "s:timer",
            10. + w + day_width(),
            5.,
            width,
            34.,
            10.,
            "Показать таймер",
        );
        ui.center(
            10. + w + day_width(),
            0.,
            width,
            44.,
            timer,
            13.,
            0xffffbc72,
            600,
        );
    }
}
pub(crate) fn tiles(ui: &mut Ui, y: f32, entries: [(&str, &str, &str, &str); 8]) {
    let w = (ui.width - 21.) * 0.25;
    for (i, (id, g, title, tip)) in entries.into_iter().enumerate() {
        let x = (i % 4) as f32 * (w + 7.);
        let y = y + (i / 4) as f32 * 68.;
        ui.rect(x, y, w, 61., 17., CARD);
        ui.button(id, x, y, w, 61., 17., tip);
        ui.icon(x, y + 5., w, 30., g, 18., WHITE);
        ui.center(x + 2., y + 31., w - 4., 24., title, 11.8, WHITE, 400);
    }
}
pub fn center(ui: &mut Ui, s: &Sound, st: &Status, dev: &crate::devices::State, preview: bool) {
    let light = dev.brightness;
    let light_hint = if dev.reading {
        "Запрашиваем яркость экрана"
    } else if light.is_some() {
        "Изменить яркость этого экрана жестом или колесом"
    } else {
        dev.brightness_error
            .unwrap_or("Открыть параметры экрана Windows")
    };
    ui.rect(0., 0., 334., 170., 21., CARD);
    for (i, (num, g, desc, tip)) in [
        (
            if preview {
                62
            } else if s.available() {
                s.volume()
            } else {
                -1
            },
            if preview { "\u{e767}" } else { speaker(s) },
            "Громкость",
            "Перетащите регулятор или прокрутите колесо",
        ),
        (
            light.map(i32::from).unwrap_or(-1),
            "\u{e706}",
            if light.is_some() {
                "Яркость"
            } else if dev.reading {
                "Чтение…"
            } else {
                "Экран Windows"
            },
            light_hint,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let x = i as f32 * 167.;
        let cx = x + 83.5;
        ui.hit(
            if i == 0 {
                "s:dial"
            } else if light.is_some() {
                "s:light"
            } else if dev.reading {
                "quick:reading"
            } else {
                "s:display"
            },
            x,
            0.,
            167.,
            170.,
            tip,
        );
        ui.arc(cx, 73., 50., 135., 270., 8., 0xff37373f);
        if num > 0 {
            ui.arc(cx, 73., 50., 135., num as f32 * 2.7, 8., ui.accent);
        }
        let t = if num >= 0 {
            num.to_string()
        } else {
            "—".to_string()
        };
        ui.center(x, 47., 167., 46., &t, 31., WHITE, 600);
        if i == 0 {
            ui.button(
                "s:mute",
                cx - 16.,
                95.,
                32.,
                28.,
                10.,
                "Выключить или включить звук",
            );
        }
        ui.icon(
            x,
            95.,
            167.,
            28.,
            g,
            17.,
            if i == 0 && s.muted() && !preview {
                0xffffa290
            } else {
                WHITE
            },
        );
        if i == 0 {
            ui.button(
                "s:audio",
                x + 13.,
                128.,
                141.,
                32.,
                12.,
                "Устройства воспроизведения",
            );
            ui.center(x + 12., 129., 127., 29., "Вывод звука", 13., WHITE, 500);
            ui.icon(x + 125., 129., 23., 29., "\u{e76c}", 11., ui.accent);
        } else {
            ui.button(
                "s:display",
                x + 13.,
                128.,
                141.,
                32.,
                12.,
                "Параметры экрана Windows",
            );
            ui.center(x + 10., 129., 129., 29., desc, 13., WHITE, 500);
            ui.icon(x + 125., 129., 23., 29., "\u{e76c}", 11., ui.accent);
        }
    }
    ui.rect(0., 177., 334., 112., 20., CARD);
    let (network, network_hint) = crate::quick::network(dev, st);
    let (headset, headset_hint) = crate::quick::bluetooth(dev, st);
    for (i, (id, g, title, description, active)) in [
        (
            "s:net",
            if dev.wifi == Some(true) {
                "\u{e701}"
            } else {
                net(st)
            },
            network.as_str(),
            network_hint.as_str(),
            st.connected || dev.wifi == Some(true),
        ),
        (
            "s:bt",
            "\u{e702}",
            headset.as_str(),
            headset_hint.as_str(),
            st.bluetooth.unwrap_or(false) || dev.headset.is_some(),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 177. + i as f32 * 56.;
        let supplied = if i == 0 {
            dev.ssid.is_some() && dev.wifi == Some(true)
        } else {
            dev.headset.is_some()
        };
        let title = if supplied { title } else { tr(title) };
        ui.raw_button(id, 0., y, 334., 56., 18., title);
        ui.rect(
            12.,
            y + 10.,
            36.,
            36.,
            18.,
            if active { ui.accent } else { 0xff39393f },
        );
        ui.icon(
            12.,
            y + 10.,
            36.,
            36.,
            g,
            16.5,
            if active { INK } else { WHITE },
        );
        ui.raw_text(60., y + 7., 232., 22., title, 14., WHITE, 600);
        ui.text(60., y + 28., 232., 19., description, 12.5, GREY, 400);
        ui.icon(298., y, 28., 56., "\u{e76c}", 12., GREY);
    }
    ui.rect(60., 232., 258., 1., 0., 0x18ffffff);
    tiles(
        ui,
        296.,
        [
            (
                "quick:night",
                "\u{e708}",
                "Ночь",
                "Ночной свет в параметрах Windows",
            ),
            (
                "quick:flight",
                "\u{e709}",
                "В полёте",
                "Режим в самолёте в параметрах Windows",
            ),
            ("s:snip", "\u{e722}", "Снимок", "Выделить область экрана"),
            (
                "quick:lock",
                "\u{e72e}",
                "Блокировка",
                "Блокировка компьютера с подтверждением",
            ),
            (
                "s:audio",
                "\u{e7f5}",
                "Звук",
                "Вывод звука, микрофон и микшер",
            ),
            (
                "s:power",
                "\u{e7e8}",
                "Питание",
                "Заряд, экран и параметры питания",
            ),
            ("s:look", "\u{e790}", "Вид", "Настроить «Лунокрай»"),
            ("s:settings", "\u{e713}", "Система", "Параметры Windows"),
        ],
    );
}
pub(crate) fn header(ui: &mut Ui, title: &str, back: &str) {
    ui.button(back, 0., 0., 34., 36., 11., "Назад");
    ui.icon(0., 0., 34., 36., "\u{e76b}", 16., WHITE);
    ui.text(41., 0., ui.width - 86., 36., title, 19., WHITE, 600);
    ui.button(
        "s:close",
        ui.width - 34.,
        0.,
        34.,
        36.,
        11.,
        "Закрыть  ·  Esc",
    );
    ui.icon(ui.width - 34., 0., 34., 36., "\u{e8bb}", 16., WHITE);
}
pub fn hub(ui: &mut Ui, organizer: &Planner, status: &Status) {
    let now = Local::now();
    let greeting = match now.hour() {
        0..=4 => "Доброй ночи",
        5..=11 => "Доброе утро",
        12..=17 => "Добрый день",
        _ => "Добрый вечер",
    };
    let day = crate::i18n::planner::compact_date(now.date_naive());
    ui.button("s:clock", 0., 0., 246., 48., 12., "Часы и таймер");
    ui.text(
        4.,
        0.,
        94.,
        50.,
        &now.format("%H:%M").to_string(),
        30.,
        WHITE,
        600,
    );
    ui.text(102., 4., 158., 22., greeting, 13.4, WHITE, 600);
    ui.text(102., 25., 158., 20., &day, 12.3, GREY, 400);
    for (i, (id, icon, label)) in [
        ("s:spaces", "\u{e8a9}", "Рабочие наборы"),
        ("s:launcher", "\u{e71d}", "Приложения"),
        ("s:look", "\u{e713}", "Вид панели"),
        ("s:close", "\u{e8bb}", "Закрыть"),
    ]
    .into_iter()
    .enumerate()
    {
        let x = 254. + 34. * i as f32;
        ui.button(id, x, 7., 34., 36., 12., label);
        ui.icon(x, 7., 34., 36., icon, 16., WHITE);
    }
    let count = organizer.tasks_today();
    let text = if count == 0 {
        tr("Планов на сегодня пока нет").to_string()
    } else {
        organizer.next_task()
    };
    let title = if count == 0 {
        "Мой день".to_string()
    } else {
        format!("{}   {count}", tr("Осталось на сегодня"))
    };
    ui.gradient(0., 58., 390., 80., 18., 0xff453953, 0xff241f32);
    ui.button("s:today", 0., 58., 390., 80., 18., "Задачи на сегодня");
    ui.text(18., 74., 307., 19., &title, 12.5, VIOLET, 500);
    ui.raw_text(18., 96., 304., 25., &text, 16.4, WHITE, 600);
    ui.rect(340., 81., 34., 34., 17., ui.accent);
    ui.icon(340., 81., 34., 34., "\u{e710}", 14., INK);
    let (p, v) = Status::ram();
    for (i, (id, g, title, c, value)) in [
        (
            "s:ram",
            "\u{e964}",
            "Занято памяти",
            0xff79cdf8,
            format!("{v:.1} {}  ·  {p} %", tr("ГБ")),
        ),
        (
            "s:disk",
            "\u{eda2}",
            "Место на диске",
            0xff61dda5,
            format!(
                "{:.1} {}",
                status.free as f64 / 1073741824.,
                tr("ГБ свободно")
            ),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let x = i as f32 * 199.;
        ui.rect(x, 146., 191., 83., 18., CARD);
        ui.button(id, x, 146., 191., 83., 18., title);
        ui.icon(x + 14., 160., 20., 24., g, 17.5, c);
        ui.text(x + 42., 160., 140., 24., title, 12.3, GREY, 400);
        ui.text(
            x + 15.,
            188.,
            166.,
            26.,
            &value.replace('.', pick(",", ".", ".")),
            15.,
            WHITE,
            600,
        );
    }
    tiles(
        ui,
        237.,
        [
            ("s:notes", "\u{e70f}", "Заметки", "Заметки и поиск"),
            ("s:calendar", "\u{e787}", "Календарь", "Календарь и задачи"),
            ("s:clock", "\u{e917}", "Таймер", "Таймер и секундомер"),
            ("s:calc", "\u{e8ef}", "Посчитать", "Калькулятор"),
            ("s:downloads", "\u{e896}", "Загрузки", "Открыть загрузки"),
            ("s:music", "\u{e8d6}", "Медиа", "Музыка и видео"),
            ("s:hotkeys", "\u{e765}", "Клавиши", "Горячие клавиши"),
            ("s:controls", "\u{e9e9}", "Управление", "Быстрые настройки"),
        ],
    );
    ui.button(
        "s:native",
        0.,
        372.,
        ui.width,
        38.,
        14.,
        "Показать штатную панель",
    );
    ui.icon(39., 372., 27., 38., "\u{e737}", 15., WHITE);
    ui.center(
        66.,
        372.,
        287.,
        38.,
        "Показать панель Windows на 16 секунд",
        13.1,
        WHITE,
        400,
    );
}
pub const ACCENT_NAMES: [&str; 8] = [
    "Лаванда",
    "Небо",
    "Мята",
    "Лайм",
    "Абрикос",
    "Коралл",
    "Роза",
    "Лёд",
];
pub fn appearance(ui: &mut Ui, o: &Config, login: bool, wall: &crate::wallpaper::Controller) {
    header(ui, "Вид и поведение", "s:controls");
    crate::style::entry(ui, o, wall);
    ui.rect(0., 105., 360., 73., 18., CARD);
    ui.button(
        "s:gallery",
        2.,
        105.,
        313.,
        28.,
        14.,
        "Выбрать тему отдельного блока или всей панели",
    );
    ui.icon(9., 106., 30., 27., "\u{e790}", 15., ui.accent);
    ui.text(44., 106., 151., 27., "Галерея стилей", 13.5, WHITE, 600);
    let label = if o.themes.overrides() > 0 {
        "Свои темы"
    } else {
        o.themes.name()
    };
    ui.center(195., 106., 96., 27., label, 12.5, ui.accent, 500);
    ui.icon(289., 106., 25., 27., "\u{e76c}", 12., WHITE);
    ui.rect(315., 111., 1., 17., 0.5, 0x33ffffff);
    ui.button("s:themes", 316., 105., 41., 28., 13., "Темы блоков и цвет");
    ui.icon(320., 106., 33., 27., "\u{e9e9}", 15., WHITE);
    let labels = ACCENT_NAMES;
    ui.raw_text(
        16.,
        133.,
        64.,
        38.,
        pick("Акцент", "Accent", "强调色"),
        12.6,
        GREY,
        500,
    );
    for (i, c) in COLORS.iter().enumerate() {
        let x = 72. + i as f32 * 35.;
        ui.round_button(
            &format!("s:accent{i}"),
            Rect::new(x, 133., 35., 38.),
            32.,
            labels[i],
        );
        ui.rect(x + 5.5, 140., 24., 24., 12., *c);
        if i == o.accent {
            ui.icon(x, 133., 35., 38., "\u{e73e}", 14., INK);
        }
    }
    for (x, w, id, label, icon) in [
        (
            0.,
            207.,
            "s:personal",
            pick("Язык и интерфейс", "Language and UI", "语言与界面"),
            "\u{e774}",
        ),
        (
            214.,
            146.,
            "s:pointers",
            pick("Курсоры", "Pointers", "鼠标指针"),
            "\u{e7c9}",
        ),
    ] {
        ui.rect(x, 186., w, 36., 15., CARD);
        ui.raw_button(id, x, 186., w, 36., 15., label);
        ui.icon(x + 6., 186., 30., 36., icon, 15., ui.accent);
        ui.raw_text(x + 37., 186., w - 64., 36., label, 13.2, WHITE, 600);
        ui.icon(x + w - 30., 186., 26., 36., "\u{e76c}", 12., GREY);
    }
    ui.rect(0., 229., 360., 335., 18., CARD);
    for (i, (id, icon, label, on)) in [
        (
            "s:colors",
            "\u{e790}",
            pick(
                "Цвет и прозрачность",
                "Color and transparency",
                "颜色与透明度",
            ),
            true,
        ),
        (
            "s:sizes",
            "\u{e9e9}",
            pick("Размеры и отступы", "Size and spacing", "大小与间距"),
            true,
        ),
        ("s:flat", "\u{ea3a}", "Скруглённые капсулы", !o.flat),
        ("s:motion", "\u{e945}", "Плавные переходы", o.motion),
        ("s:player", "\u{e8d6}", "Музыка и видео на панели", o.music),
        ("s:seconds", "\u{e823}", "Секунды на часах", o.seconds),
        ("s:overlay", "\u{e8a9}", "Поверх окон", o.overlay_windows),
        (
            "s:autohide",
            "\u{e70d}",
            "Автоскрытие у нижнего края",
            o.auto_hide,
        ),
        (
            "s:games",
            "\u{e740}",
            "Скрывать в полноэкранном режиме",
            o.hide_in_games,
        ),
        (
            "s:start",
            "\u{e765}",
            "Win открывает приложения",
            o.start_key,
        ),
        ("s:auto", "\u{e768}", "Запускать при входе", login),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 231.5 + 30. * i as f32;
        if matches!(id, "s:sizes" | "s:colors") {
            ui.raw_button(id, 3., y, 354., 30., 13., "");
            ui.icon(12., y, 25., 30., icon, 15., ui.accent);
            ui.raw_text(44., y, 212., 30., label, 13.5, WHITE, 600);
            if id == "s:colors" {
                crate::panel_color::entry(ui, o, y);
            } else {
                ui.raw_center(
                    257.,
                    y,
                    62.,
                    30.,
                    &format!("{}%", o.sizes.panel),
                    12.8,
                    ui.accent,
                    600,
                );
            }
            ui.icon(322., y, 31., 30., "\u{e76c}", 13., WHITE);
            continue;
        }
        let tip = match id {
            "s:overlay" => "Развёрнутые окна займут весь экран за панелью",
            "s:autohide" => "Подведите курсор к нижнему краю, чтобы показать панель",
            "s:games" => "Скрывать на экране с полноэкранным видео или игрой",
            _ => label,
        };
        ui.button(
            id,
            3.,
            y,
            if id == "s:motion" { 195. } else { 354. },
            30.,
            13.,
            tip,
        );
        if id == "s:motion" {
            ui.rect(199., y + 2., 100., 26., 10., 0x20ffffff);
            ui.button(
                "s:calm",
                199.,
                y + 2.,
                100.,
                26.,
                10.,
                "Сменить характер анимации",
            );
            ui.center(
                199.,
                y + 2.,
                100.,
                26.,
                if o.calm {
                    "Спокойно"
                } else if o.spring {
                    "Пружина"
                } else {
                    "Динамично"
                },
                12.1,
                if on { ui.accent } else { GREY },
                600,
            );
            ui.button("s:motion", 300., y, 54., 30., 12., tip);
        }
        ui.icon(12., y, 25., 30., icon, 15., 0xffc5c6d3);
        ui.text(
            44.,
            y,
            if id == "s:motion" { 154. } else { 257. },
            30.,
            label,
            13.3,
            WHITE,
            400,
        );
        ui.rect(
            307.,
            y + 5.,
            36.,
            20.,
            10.,
            if on { ui.accent } else { 0xff393941 },
        );
        ui.rect(
            if on { 326. } else { 310. },
            y + 8.,
            14.,
            14.,
            7.,
            if on { INK } else { 0xffc1c1ca },
        );
    }
    for (i, (id, g, label, c, tip)) in [
        (
            "s:taskbar",
            "\u{e9d2}",
            "Панель",
            WHITE,
            "Кнопки и поведение панели задач",
        ),
        (
            "s:hotkeys",
            "\u{e765}",
            "Клавиши",
            WHITE,
            "Жесты и сочетания клавиш",
        ),
        (
            "s:exit",
            "\u{e7e8}",
            "Выйти",
            0xffffbcbc,
            "Закрыть «Лунокрай» и вернуть панель Windows",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let x = 122. * i as f32;
        ui.rect(x, 571., 116., 44., 15., CARD);
        ui.button(id, x, 571., 116., 44., 15., tip);
        let x = x + 10.;
        ui.icon(x, 571., 24., 44., g, 15., c);
        ui.text(x + 27., 571., 77., 44., label, 13., c, 500);
    }
}
pub fn hotkeys(ui: &mut Ui, win: bool, labels: [&'static str; 10]) {
    header(ui, "Управление", "s:look");
    ui.rect(0., 44., ui.width, 327., 17., CARD);
    for (i, (idx, title)) in [
        (0, "Меню приложений"),
        (2, "Открыть меню"),
        (4, "Сегодня"),
        (7, "Таймер"),
        (8, "Календарь"),
        (6, "Заметки"),
        (9, "Калькулятор"),
        (3, "Временно показать Windows"),
        (1, "Выйти из «Лунокрая»"),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 50. + i as f32 * 35.;
        let key = if idx == 0 {
            if win { "Win" } else { "Выключено" }
        } else {
            labels[idx]
        };
        let key = tr(key);
        let w = 18. + (key.chars().count() as f32) * 6.45;
        ui.text(19., y, 217., 35., title, 13.4, WHITE, 400);
        ui.rect(ui.width - 18. - w, y + 6., w, 23., 7., 0xff313139);
        ui.center(
            ui.width - 18. - w,
            y + 6.,
            w,
            23.,
            key,
            12.2,
            0xffdedee9,
            500,
        );
    }
    for (i, line) in [
        "Потяните блок в сторону, чтобы изменить порядок.",
        "Колесо над значком меняет громкость приложения.",
        "Правый щелчок по значку открывает список окон.",
    ]
    .into_iter()
    .enumerate()
    {
        ui.text(
            6.,
            381. + i as f32 * 19.,
            ui.width - 12.,
            19.,
            line,
            12.6,
            GREY,
            400,
        );
    }
    ui.rect(0., 449., ui.width, 38., 14., CARD);
    ui.button(
        "s:reset",
        0.,
        449.,
        ui.width,
        38.,
        14.,
        "Восстановить порядок блоков",
    );
    ui.center(
        0.,
        449.,
        ui.width,
        38.,
        "Вернуть исходный порядок блоков",
        13.,
        WHITE,
        500,
    );
}
