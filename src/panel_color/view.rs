use super::{
    Config, Hsv, N, Paint,
    editor::{ALPHA, HEX, HUE, PLANE, parse_hex},
    light,
};
use crate::{
    bar::Bar,
    i18n::pick,
    ui::{CARD, GREY, INK, Image, Ui, WHITE},
    views,
};
use std::sync::OnceLock;

pub(super) const SWATCHES: [u32; 10] = [
    0x000000, 0x100d16, 0x323747, 0xf5f6fb, 0xffbd77, 0xf46d83, 0xbd87fa, 0x4455cf, 0x1e9ed4,
    0x42c7a6,
];
pub(crate) const FIELD_HEIGHT: f32 = 116.;
pub(crate) const RAIL: f32 = 360.;
pub(crate) const MARGIN: f32 = 8.;
const START: f32 = 24.;

fn gradient(w: u32, h: u32, mut rgb: impl FnMut(u32, u32) -> u32) -> Image {
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            px.extend((0xff000000 | rgb(x, y)).to_le_bytes());
        }
    }
    Image::new(w, h, px)
}

pub(crate) fn field(hue: f32) -> Image {
    let end = Hsv {
        hue,
        saturation: 1.,
        value: 1.,
    }
    .rgb();
    let [_, red, green, blue] = end.to_be_bytes().map(u32::from);
    // Ui::image uses cover scaling. Match both aspect ratios exactly so
    // every gradient stop is under the same point used for hit testing.
    let (w, h) = (RAIL as u32 - 1, FIELD_HEIGHT as u32 - 1);
    gradient(w + 1, h + 1, |x, y| {
        let channel = |c| ((255 * (w - x) + c * x) * (h - y) + w * h / 2) / (h * w);
        (channel(red) << 16) | (channel(green) << 8) | channel(blue)
    })
}
pub(crate) fn hue_strip() -> &'static Image {
    static STRIP: OnceLock<Image> = OnceLock::new();
    STRIP.get_or_init(|| {
        gradient(RAIL as u32, 14, |x, _| {
            Hsv {
                hue: x as f32 * 360. / (RAIL - 1.),
                saturation: 1.,
                value: 1.,
            }
            .rgb()
        })
    })
}
fn checker(rgb: u32) -> Image {
    let [_, red, green, blue] = rgb.to_be_bytes().map(u32::from);
    let w = RAIL as u32 - 1;
    gradient(w + 1, 16, |x, y| {
        let gray = if (x / 8 + y / 8) % 2 == 0 {
            208u32
        } else {
            133
        };
        let channel = |c| (c * (w - x) + gray * x + w / 2) / w;
        (channel(red) << 16) | (channel(green) << 8) | channel(blue)
    })
}
pub(crate) fn knob(ui: &mut Ui, x: f32, y: f32, rgb: u32, on: bool) {
    let r = if on { 10. } else { 8.5 };
    for (size, c) in [
        (r + 1.2, 0x92000000),
        (r, WHITE),
        (r - 2., 0xff000000 | rgb),
    ] {
        ui.rect(x - size, y - size, size * 2., size * 2., size, c);
    }
}
#[cfg(test)]
#[test]
fn color_surfaces_match_the_pointer_coordinates_without_cover_cropping() {
    fn pixel(img: &Image, x: u32, y: u32) -> u32 {
        let i = (4 * (y * img.w + x)) as usize;
        u32::from_le_bytes(img.bgra[i..i + 4].try_into().unwrap()) & 0x00ff_ffff
    }
    let strip = hue_strip();
    assert_eq!((strip.w, strip.h), (RAIL as u32, 14));
    for (x, rgb) in [
        (0, 0xff0000),
        (60, 0xffff00),
        (120, 0x00ff00),
        (180, 0x00ffff),
        (240, 0x0000ff),
        (300, 0xff00ff),
        (359, 0xff0000),
    ] {
        let actual = pixel(strip, x, 7);
        for (c, target) in actual.to_le_bytes().into_iter().zip(u32::to_le_bytes(rgb)) {
            assert!(c.abs_diff(target) <= 4);
        }
    }
    let image = field(240.);
    assert_eq!((image.w, image.h), (RAIL as u32, FIELD_HEIGHT as u32));
    assert_eq!(pixel(&image, 0, 0), 0xffffff);
    assert_eq!(pixel(&image, image.w - 1, 0), 0x0000ff);
    assert_eq!(pixel(&image, 0, image.h - 1), 0);
    assert_eq!(pixel(&image, image.w - 1, image.h - 1), 0);
    let fade = checker(0xb34fa2);
    assert_eq!((fade.w, fade.h), (RAIL as u32, 16));
    assert_eq!(pixel(&fade, 0, 3), 0xb34fa2);
    assert_eq!(pixel(&fade, fade.w - 1, 3), 0xd0d0d0);
}

pub(crate) fn entry(ui: &mut Ui, o: &Config, y: f32) {
    let sections = o.panel_colors.sections;
    if sections == [None; N] {
        ui.raw_center(
            241.,
            y,
            83.,
            30.,
            pick("По теме", "Theme", "跟随主题"),
            12.6,
            GREY,
            500,
        );
    } else if let Some(p) = sections[0]
        && sections == [Some(p); N]
    {
        ui.rect(250., y + 6., 18., 18., 9., 0x6fffffff);
        ui.rect(251., y + 7., 16., 16., 8., 0xff000000 | p.rgb);
        ui.raw_center(
            270.,
            y,
            48.,
            30.,
            &format!("{}%", p.transparency),
            12.8,
            ui.accent,
            600,
        );
    } else {
        for i in 0..N {
            let x = 248. + i as f32 * 16.;
            let p = o.panel_colors.resolved(o, i);
            ui.rect(x, y + 6., 18., 18., 9., 0xff797985);
            ui.rect(x + 1., y + 7., 16., 16., 8., 0xff000000 | p.rgb);
        }
    }
}

impl Bar {
    pub(crate) fn draw_colors(&self, ui: &mut Ui) {
        views::header(
            ui,
            pick(
                "Цвет и прозрачность",
                "Color and transparency",
                "颜色与透明度",
            ),
            "s:look",
        );
        let o = &self.cfg;
        let ed = &self.colors;
        let palette = o.panel_colors;
        let p = ed.paint(o);
        let all = ed.slot.is_none();
        let same = |f: fn(Paint) -> u32| !all || (1..N).all(|s| f(palette.resolved(o, s)) == f(p));
        let one_color = same(|p| p.rgb);
        let one_alpha = same(|p| u32::from(p.transparency));
        let linked = ed.slot.map_or(palette.sections == [None; N], |i| {
            palette.sections[i].is_none()
        });
        let names = pick(
            ["Вся панель", "Значки", "Плеер", "Трей", "Часы"],
            ["All blocks", "Apps", "Player", "Tray", "Clock"],
            ["整条面板", "应用", "播放器", "托盘", "时钟"],
        );
        ui.rect(0., 43., 408., 42., 15., CARD);
        let mut x = 4.;
        for (i, (w, label)) in [106., 76., 74., 68., 76.]
            .into_iter()
            .zip(names)
            .enumerate()
        {
            let on = i == ed.slot.map_or(0, |s| s + 1);
            if on {
                ui.rect(x, 47., w, 34., 12., ui.accent);
            }
            ui.raw_button(&format!("color:scope:{i}"), x, 47., w, 34., 12., "");
            ui.raw_center(
                x,
                47.,
                w,
                34.,
                label,
                13.2,
                if on { INK } else { WHITE },
                600,
            );
            x += w;
        }
        ui.rect(0., 94., 408., 328., 19., CARD);
        // Keep the editable value and the swatch visible on a busy wallpaper.
        ui.rect(16., 105., 36., 36., 12., 0x68ffffff);
        ui.rect(17., 106., 34., 34., 11., 0xff000000 | p.rgb);
        let editing = ui.focus == HEX;
        let invalid = editing && parse_hex(&ed.hex).is_none();
        let border = if invalid {
            0xffff8c99
        } else if editing {
            ui.accent
        } else {
            0x36ffffff
        };
        ui.rect(61., 105., 111., 36., 11., border);
        ui.rect(62.3, 106.3, 108.4, 33.4, 10., 0xff15151d);
        ui.field(HEX, 72., 106., 93., 34., &ed.hex, "#RRGGBB", false);
        let rgb = format!(
            "R  {}     G  {}     B  {}",
            p.rgb >> 16,
            (p.rgb >> 8) & 255,
            p.rgb & 255
        );
        let secondary = if invalid {
            pick("Код вида #AABBCC", "Use #RRGGBB", "格式为 #RRGGBB")
        } else if !one_color {
            pick("Разные цвета", "Mixed colors", "多种颜色")
        } else {
            &rgb
        };
        ui.raw_center(
            181.,
            105.,
            211.,
            36.,
            secondary,
            13.,
            if invalid { 0xffff8c99 } else { GREY },
            500,
        );
        for (i, rgb) in SWATCHES.into_iter().enumerate() {
            let x = 31. + i as f32 * 38.45;
            let id = format!("color:swatch:{i}");
            let hot = ui.raw_hit(&id, x - 18., 145., 36., 39., "");
            let on = one_color && p.rgb == rgb && !linked;
            if on || hot {
                ui.rect(
                    x - 17.,
                    148.,
                    34.,
                    34.,
                    17.,
                    if on { WHITE } else { 0x60ffffff },
                );
            }
            ui.rect(x - 14., 151., 28., 28., 14., 0xff60606a);
            ui.rect(x - 13.25, 151.75, 26.5, 26.5, 13.25, 0xff000000 | rgb);
            if on {
                ui.icon(
                    x - 14.,
                    151.,
                    28.,
                    28.,
                    "\u{e73e}",
                    13.,
                    if light(rgb) { INK } else { WHITE },
                );
            }
        }
        let hsv = ed.hsv;
        let active = |i| ed.focus == Some(i) && !editing;
        let field_y = 194.;
        let id = "color:track:0";
        let hot = ui.raw_hit(
            id,
            START - MARGIN,
            field_y - MARGIN,
            RAIL + 2. * MARGIN,
            FIELD_HEIGHT + 2. * MARGIN,
            "",
        );
        let key = hsv.hue.to_bits();
        let mut cache = ed.field.borrow_mut();
        if cache.as_ref().is_none_or(|(k, _)| *k != key) {
            *cache = Some((key, field(hsv.hue)));
        }
        if let Some((_, plane)) = &*cache {
            ui.image(START, field_y, RAIL, FIELD_HEIGHT, 10., plane);
        }
        knob(
            ui,
            START + hsv.saturation * RAIL,
            field_y + (1. - hsv.value) * FIELD_HEIGHT,
            p.rgb,
            hot || active(PLANE),
        );
        let hot = ui.raw_hit(
            "color:track:1",
            START - MARGIN,
            319.,
            RAIL + 2. * MARGIN,
            34.,
            "",
        );
        ui.image(START, 329., RAIL, 14., 7., hue_strip());
        let hue = Hsv {
            hue: hsv.hue,
            saturation: 1.,
            value: 1.,
        }
        .rgb();
        knob(
            ui,
            START + hsv.hue / 360. * RAIL,
            336.,
            hue,
            hot || active(HUE),
        );
        ui.raw_hit("color:row:2", 8., 353., 392., 65., "");
        ui.raw_text(
            20.,
            351.,
            249.,
            28.,
            pick("Прозрачность", "Transparency", "透明度"),
            14.2,
            WHITE,
            600,
        );
        let percent = if one_alpha {
            format!("{}%", p.transparency)
        } else {
            pick("Разная", "Mixed", "混合").to_string()
        };
        ui.raw_center(327., 351., 62., 28., &percent, 14.2, ui.accent, 650);
        ui.image(START, 386., RAIL, 16., 8., &checker(p.rgb));
        let hot = ui.raw_hit(
            "color:track:2",
            START - MARGIN,
            376.,
            RAIL + 2. * MARGIN,
            36.,
            "",
        );
        knob(
            ui,
            START + p.transparency as f32 * 0.01 * RAIL,
            394.,
            p.rgb,
            hot || active(ALPHA),
        );

        for (x, w, id, label, enabled, tip) in [
            (
                0.,
                124.,
                "color:undo",
                pick("Как было", "Undo changes", "还原"),
                palette != ed.initial,
                pick(
                    "Вернуть цвета всех блоков на момент открытия",
                    "Restore all blocks to their starting colors",
                    "还原打开时所有区块的颜色",
                ),
            ),
            (
                132.,
                144.,
                "color:theme",
                pick("По теме", "Use theme", "跟随主题"),
                !linked,
                pick(
                    "Снова использовать фон выбранной темы",
                    "Use the selected theme’s background again",
                    "重新使用所选主题的背景",
                ),
            ),
            (
                284.,
                124.,
                "color:done",
                pick("Готово", "Done", "完成"),
                true,
                "",
            ),
        ] {
            let done = id == "color:done";
            ui.rect(x, 431., w, 41., 15., if done { ui.accent } else { CARD });
            ui.raw_button(id, x, 431., w, 41., 15., tip);
            ui.raw_center(
                x,
                431.,
                w,
                41.,
                label,
                13.5,
                if done {
                    INK
                } else if enabled {
                    WHITE
                } else {
                    GREY
                },
                600,
            );
        }
    }
}
