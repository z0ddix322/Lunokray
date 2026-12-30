use super::editor::parse_hex;
use super::*;
#[test]
fn malformed_paint_does_not_discard_other_blocks_or_user_preferences() {
    let json = r#"{"Accent":4,"Motion":false,"PanelColors":{"Sections":[{"Rgb":16711680,"Transparency":155},{"Rgb":"bad"},{"Rgb":5}]}}"#;
    let cfg: Config = serde_json::from_str(json).unwrap();
    assert_eq!(cfg.accent, 4);
    assert!(!cfg.motion);
    assert_eq!(
        cfg.panel_colors.sections[APPS],
        Some(Paint {
            rgb: 0xff0000,
            transparency: 100
        })
    );
    assert!(cfg.panel_colors.sections[MUSIC].is_none());
    assert_eq!(
        cfg.panel_colors.sections[CONTROL],
        Some(Paint {
            rgb: 5,
            transparency: 0
        })
    );
    assert!(cfg.panel_colors.sections[DATE].is_none());
}
use crate::{
    layout::DATE,
    ui::{Image, Rect},
};

#[test]
fn old_settings_keep_the_material_and_future_settings() {
    let settings =
        r#"{"Accent":4,"Glass":false,"Order":["date","apps","controls","music"],"FutureFlag":47}"#;
    let mut cfg: Config = serde_json::from_str(settings).unwrap();
    assert_eq!(cfg.panel_colors, Palette::default());
    cfg.panel_colors.sections[DATE] = Some(Paint {
        rgb: 0x5bc011,
        transparency: 79,
    });
    let json = serde_json::to_value(&cfg).unwrap();
    assert_eq!(json["FutureFlag"], 47);
    assert_eq!(json["Order"][0], "date");
    assert_eq!(json["PanelColors"]["Sections"][DATE]["Transparency"], 79);
    let restored: Config = serde_json::from_value(json).unwrap();
    assert_eq!(restored.panel_colors, cfg.panel_colors);
    assert_eq!(restored.accent, 4);
    assert!(!restored.glass);
}
#[test]
fn palette_clamps_and_can_restore_only_one_section() {
    let mut p = Palette::default();
    let base = [Paint {
        rgb: 0x0000ff,
        transparency: 22,
    }; N];
    p.edit(None, base, |paint| paint.transparency = 48);
    p.edit(Some(CONTROL), base, |paint| paint.rgb = 0xffff0000);
    p.edit(Some(MUSIC), base, |paint| paint.transparency = 255);
    p.validate();
    assert_eq!(
        p.sections[CONTROL],
        Some(Paint {
            rgb: 0xff0000,
            transparency: 48
        })
    );
    assert_eq!(p.sections[MUSIC].unwrap().transparency, 100);
    p.reset(Some(MUSIC));
    assert!(p.sections[MUSIC].is_none());
    assert_eq!(p.sections[APPS].unwrap().rgb, 0x0000ff);
    assert_eq!(p.sections[DATE].unwrap().transparency, 48);
    p.reset(None);
    assert_eq!(p, Palette::default());
}
#[test]
fn hue_picker_round_trips_and_keeps_hue_on_grey() {
    for r in (0..256).step_by(7) {
        for g in (0..256).step_by(5) {
            for b in (0..256).step_by(3) {
                let rgb = (r << 16) | (g << 8) | b;
                let hsv = Hsv::from_rgb(rgb, 312.);
                assert_eq!(hsv.rgb(), rgb);
                if r == b && b == g {
                    assert_eq!(hsv.hue, 312.);
                }
            }
        }
    }
    assert_eq!(
        Hsv {
            hue: 360.,
            saturation: 1.,
            value: 1.
        }
        .rgb(),
        0xff0000
    );
}
#[test]
fn hex_accepts_exact_colors_and_rejects_partials() {
    for value in [" #1122Af ", "1122af", "#1122AF"] {
        assert_eq!(parse_hex(value), Some(0x1122af));
    }
    for value in [
        "",
        "#",
        "#FF",
        "##123456",
        "#102030FF",
        "-00000",
        "+00000",
        "ААА",
        "12 345",
    ] {
        assert_eq!(parse_hex(value), None);
    }
}
#[test]
fn foreground_adapts_without_modifying_images_or_hits() {
    let mut ui = Ui::new(280., 44., 0xff87a2f5);
    let icon = Image::new(2, 2, vec![255; 16]);
    ui.raw_hit("m:pill", 0., 0., 278., 44., "");
    ui.image(4., 4., 36., 36., 9., &icon);
    ui.ops
        .push(Draw::AppIcon(Rect::new(4., 4., 36., 36.), icon, None));
    ui.raw_text(47., 0., 110., 44., "Title", 14., WHITE, 600);
    ui.raw_text(150., 0., 78., 44., "Artist", 12., 0xffc6c3cc, 400);
    let original = ui.ops.clone();
    Paint {
        rgb: 0xf8f8ff,
        transparency: 0,
    }
    .foreground(&mut ui, MUSIC);
    assert!(matches!(ui.ops[2], Draw::Text(_, _, _, INK, ..)));
    assert!(matches!(ui.ops[3], Draw::Text(_, _, _, 0xff272832, ..)));
    assert!(ui.ops[..2] == original[..2]);
    assert_eq!(ui.hits.len(), 1);
    ui.ops = original.clone();
    Paint {
        rgb: 0,
        transparency: 100,
    }
    .foreground(&mut ui, MUSIC);
    assert!(ui.ops[..2] == original[..2]);
    assert!(matches!(ui.ops[3], Draw::Text(_, _, _, WHITE, ..)));
    assert_eq!(ui.hits.len(), 1);
    assert!(light(0xffffff));
    assert!(!light(0x100d16));
}
