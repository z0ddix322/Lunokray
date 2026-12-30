//! Live layouts for the control panel. A particular slider's drawing and
//! pointer conversion use the same local track, including on secondary screens.
use crate::{bar::Bar, i18n::tr, layout::CONTROL, quick, ui::*, views};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Track {
    Dial,
    Column,
    Line,
    Meter,
}
impl Track {
    fn layout(design: u8) -> Self {
        match design {
            2 | 3 => Self::Column,
            4 => Self::Meter,
            1 | 5 | 6 => Self::Line,
            _ => Self::Dial,
        }
    }
    fn value(self, e: &Event) -> Option<i32> {
        let t = match self {
            Self::Dial => return crate::input::dial_value(e),
            Self::Column => 1. - (e.y - 9.) / 157.,
            Self::Line => (e.x - 12.) / 212.,
            Self::Meter => (e.x - 10.) / 139.,
        };
        Some((t * 100.).round().clamp(0., 100.) as i32)
    }
}
impl Bar {
    pub(crate) fn control_level(&self, e: &Event) -> Option<i32> {
        Track::layout(self.theme_choice(CONTROL, "controls").design).value(e)
    }
}
fn level(bar: &Bar, i: usize) -> Option<u8> {
    if i == 1 {
        bar.devices.state.brightness
    } else if bar.safe {
        Some(62)
    } else if bar.sound.available() {
        Some(bar.sound.volume().clamp(0, 100) as u8)
    } else {
        None
    }
}
fn control(ui: &mut Ui, bar: &Bar, i: usize, r: Rect) {
    let id = match (i, level(bar, i).is_some()) {
        (0, true) => "s:dial",
        (0, false) => "s:audio",
        (_, true) => "s:light",
        (_, false) => "s:display",
    };
    let tip = if i == 0 {
        "Громкость"
    } else if id == "s:light" {
        "Яркость"
    } else {
        "Параметры экрана Windows"
    };
    ui.hit(id, r.x, r.y, r.w, r.h, tip);
}
fn symbol(bar: &Bar, i: usize) -> &'static str {
    if i == 1 {
        "\u{e706}"
    } else if bar.safe {
        "\u{e995}"
    } else {
        views::speaker(&bar.sound)
    }
}
fn level_text(n: Option<u8>) -> String {
    n.map_or_else(|| "—".to_string(), |v| v.to_string())
}
fn pairing(bar: &Bar, ui: &mut Ui, y: f32, columns: bool, bright: bool) {
    let d = &bar.devices.state;
    let (a, b) = quick::network(d, &bar.status);
    let (c, e) = quick::bluetooth(d, &bar.status);
    for (i, (id, glyph, title, detail, fill, user)) in [
        (
            "s:net",
            if d.wifi == Some(true) {
                "\u{e701}"
            } else {
                views::net(&bar.status)
            },
            a,
            b,
            0xff65cdff,
            d.ssid.is_some() && d.wifi == Some(true),
        ),
        ("s:bt", "\u{e702}", c, e, ui.accent, d.headset.is_some()),
    ]
    .into_iter()
    .enumerate()
    {
        let title = if user { title.as_str() } else { tr(&title) };
        let (x, y, w, h) = if columns {
            (i as f32 * 171., y, 163., 112.)
        } else {
            (0., y + i as f32 * 56., 334., 53.)
        };
        let dark = columns && bright;
        let ink = if dark { INK } else { WHITE };
        ui.rect(x, y, w, h, 21., if dark { fill } else { CARD });
        ui.raw_button(id, x, y, w, h, 21., title);
        if columns {
            ui.icon(
                x + 12.,
                y + 10.,
                26.,
                28.,
                glyph,
                20.,
                if dark { INK } else { fill },
            );
            ui.icon(x + 127., y + 10., 26., 28., "\u{e76c}", 12., ink);
            ui.raw_text(x + 16., y + 52., 133., 26., title, 15., ink, 650);
            ui.text(
                x + 16.,
                y + 76.,
                135.,
                22.,
                &detail,
                12.,
                if dark { 0xff242233 } else { GREY },
                450,
            );
        } else {
            ui.icon(12., y, 34., h, glyph, 17., fill);
            ui.raw_text(52., y, 151., h, title, 13.8, WHITE, 600);
            ui.center(202., y, 100., h, &detail, 11.8, GREY, 450);
            ui.icon(303., y, 21., h, "\u{e76c}", 11., GREY);
        }
    }
}
fn line(bar: &Bar, ui: &mut Ui, i: usize, y: f32, thick: bool) {
    let n = level(bar, i);
    let t = f32::from(n.unwrap_or_default()) / 100.;
    let ink = if i == 0 { ui.accent } else { WHITE };
    let (id, tip) = if i == 0 {
        ("s:mute", "Выключить или включить звук")
    } else {
        ("s:display", "Параметры экрана Windows")
    };
    ui.rect(0., y, 334., 49., 18., if thick { CARD } else { 0x0dffffff });
    ui.button(id, 3., y + 3., 43., 43., 16., tip);
    ui.icon(3., y, 43., 49., symbol(bar, i), 17., WHITE);
    control(ui, bar, i, Rect::new(46., y, 236., 49.));
    let h = if thick { 20. } else { 4. };
    let top = y + (49. - h) / 2.;
    ui.rect(58., top, 212., h, h / 2., 0x35ffffff);
    if t > 0. {
        ui.rect(58., top, 212. * t, h, h / 2., ink);
    }
    if !thick && n.is_some() {
        ui.rect(52. + 212. * t, y + 18.5, 12., 12., 6., ink);
    }
    ui.button(
        if i == 0 { "s:audio" } else { "s:display" },
        282.,
        y + 2.,
        48.,
        45.,
        12.,
        if i == 0 {
            "Вывод звука"
        } else {
            "Экран Windows"
        },
    );
    ui.center(282., y, 46., 49., &level_text(n), 14., WHITE, 650);
}
fn meter(bar: &Bar, ui: &mut Ui, i: usize) {
    let v = level(bar, i);
    let x = i as f32 * 171.;
    let t = f32::from(v.unwrap_or_default()) / 100.;
    let ink = if i == 0 { ui.accent } else { 0xffffca65 };
    ui.rect(x, 0., 163., 134., 19., ink);
    let icon = if i == 0 { "s:mute" } else { "s:display" };
    ui.button(
        icon,
        x + 116.,
        6.,
        41.,
        42.,
        14.,
        if i == 0 {
            "Выключить или включить звук"
        } else {
            "Экран Windows"
        },
    );
    ui.icon(x + 116., 6., 41., 42., symbol(bar, i), 18., INK);
    ui.text(x + 14., 5., 112., 62., &level_text(v), 45., INK, 700);
    ui.text(
        x + 16.,
        60.,
        131.,
        24.,
        if i == 0 {
            "Громкость"
        } else {
            "Яркость"
        },
        13.2,
        INK,
        600,
    );
    control(ui, bar, i, Rect::new(x + 2., 85., 159., 47.));
    for n in 0..24 {
        let c = if n as f32 / 24. < t { INK } else { 0x23000000 };
        ui.rect(x + 12. + n as f32 * 5.9, 96., 3.2, 23., 1.5, c);
    }
}
fn column(bar: &Bar, ui: &mut Ui, i: usize, y: f32, round: bool) {
    let t = level(bar, i);
    let x = i as f32 * 85.;
    let radius = if round { 36. } else { 20. };
    let pct = f32::from(t.unwrap_or_default()) / 100.;
    let fill = if round { ui.accent } else { WHITE };
    ui.rect(x, y, 78., 175., radius, CARD);
    let h = 175. * pct.clamp(0., 1.);
    if h > 0. {
        ui.rect(x, y + 175. - h, 78., h, radius.min(h / 2.), fill);
        if h > radius && h < 175. - radius {
            ui.rect(x, y + 175. - h, 78., radius.min(h - radius), 0., fill);
        }
    }
    // Keep digits and icons legible when the fill crosses the glyphs.
    if (139. ..=163.).contains(&h) {
        ui.rect(x + 16., y + 12., 46., 24., 12., fill);
    }
    if (14. ..=40.).contains(&h) {
        ui.rect(x + 24., y + 133., 30., 30., 15., fill);
    }
    let top_ink = if h >= 139. { INK } else { WHITE };
    ui.center(x, y + 9., 78., 30., &level_text(t), 14., top_ink, 650);
    ui.icon(
        x,
        y + 130.,
        78.,
        36.,
        symbol(bar, i),
        18.,
        if h >= 14. { INK } else { WHITE },
    );
    control(ui, bar, i, Rect::new(x, y, 78., 175.));
}
const ACTIONS: [(&str, &str, &str, &str); 8] = [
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
        "\u{e7f6}",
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
];
fn round_controls(bar: &Bar, ui: &mut Ui, y: f32) {
    for (i, (id, glyph, _, hint)) in ACTIONS.into_iter().enumerate() {
        let (x, top) = if i < 4 {
            (174. + 84. * (i % 2) as f32, y + 4. + 88. * (i / 2) as f32)
        } else {
            (3. + 85. * (i - 4) as f32, 345.)
        };
        let charge = bar.devices.state.charge.filter(|n| *n <= 100);
        let power = i == 5 && charge.is_some();
        ui.rect(
            x,
            top,
            72.,
            72.,
            36.,
            if power { 0xff6adeaa } else { 0xff292932 },
        );
        ui.button(id, x, top, 72., 72., 36., hint);
        if let Some(n) = charge.filter(|_| power) {
            ui.center(x, top, 72., 72., &n.to_string(), 23., INK, 700);
        } else {
            ui.icon(x, top, 72., 72., glyph, 21., WHITE);
        }
    }
    ui.button(
        "s:mute",
        0.,
        299.,
        334.,
        39.,
        16.,
        "Выключить или включить звук",
    );
    ui.icon(3., 299., 36., 39., symbol(bar, 0), 15., ui.accent);
    ui.text(
        42.,
        299.,
        284.,
        39.,
        if bar.sound.muted() && !bar.safe {
            "Звук выключен"
        } else {
            "Выключить или включить звук"
        },
        13.,
        WHITE,
        500,
    );
}
pub(crate) fn draw(bar: &Bar, ui: &mut Ui, design: u8) {
    let d = &bar.devices.state;
    match Track::layout(design) {
        Track::Dial => views::center(ui, &bar.sound, &bar.status, d, bar.safe),
        Track::Column => {
            let round = design == 3;
            let (top, links) = if round { (0., 182.) } else { (119., 0.) };
            pairing(bar, ui, links, true, !round);
            for i in 0..2 {
                column(bar, ui, i, top, round);
            }
            round_controls(bar, ui, top);
        }
        Track::Meter => {
            meter(bar, ui, 0);
            meter(bar, ui, 1);
            ui.button(
                "s:audio",
                0.,
                138.,
                334.,
                40.,
                16.,
                "Устройства воспроизведения",
            );
            ui.icon(4., 138., 32., 40., "\u{e7f6}", 16., ui.accent);
            ui.text(42., 138., 247., 40., "Вывод звука", 14., WHITE, 500);
            ui.icon(300., 138., 25., 40., "\u{e76c}", 12., GREY);
            pairing(bar, ui, 180., false, false);
            views::tiles(ui, 296., ACTIONS);
        }
        Track::Line => {
            if design == 6 {
                let (value, detail) = quick::battery(d);
                ui.button("s:power", 0., 0., 334., 69., 19., "Питание");
                ui.text(8., 0., 165., 69., &value, 32., WHITE, 600);
                ui.text(179., 0., 148., 69., detail, 13.5, ui.accent, 500);
            } else {
                ui.text(10., 0., 246., 68., "Быстрые настройки", 20., WHITE, 650);
                ui.button("s:gallery", 280., 9., 48., 48., 15., "Сменить тему");
                ui.icon(280., 9., 48., 48., "\u{e790}", 19., ui.accent);
            }
            let (links, meters) = if design == 1 {
                (182., 71.)
            } else {
                (71., 182.)
            };
            pairing(bar, ui, links, false, false);
            for i in 0..2 {
                line(bar, ui, i, meters + 56. * i as f32, design == 5);
            }
            views::tiles(ui, 296., ACTIONS);
        }
    }
    crate::islands::shortcuts(ui, &bar.lang, bar.notices.unread(), bar.spaces.muted());
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drag_positions_match_each_control_style() {
        for (track, x, y) in [
            (Track::Line, 118., 0.),
            (Track::Column, 0., 87.5),
            (Track::Meter, 79.5, 0.),
        ] {
            let mut e = Event {
                id: "s:light".into(),
                kind: Kind::Drag,
                x,
                y,
            };
            assert_eq!(track.value(&e), Some(50));
            e.x = 999.;
            e.y = -20.;
            assert_eq!(track.value(&e), Some(100));
            e.x = -1.;
            e.y = 200.;
            assert_eq!(track.value(&e), Some(0));
        }
    }
}
