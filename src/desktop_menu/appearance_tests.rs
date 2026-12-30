//! Compare the actual premultiplied surfaces without opening a window.
use super::*;
use crate::{
    config::{COLORS, Config},
    layout::{APPS, DATE, HEIGHT},
    panel_color::Paint,
    ui::{Draw, INK, WHITE},
};

// Sample the quiet margin inside the bevel, clear of glyphs and separators.
fn sample(r: &Renderer, bounds: Rect) -> [u8; 4] {
    let x = (bounds.x + 6.) as usize;
    let y = (bounds.y + bounds.h * 0.5) as usize;
    let i = (y * r.surface.size.cx as usize + x) * 4;
    r.surface.pixels()[i..i + 4].try_into().unwrap()
}

// Build the reference independently of MenuStyle using the resting Dock path.
fn dock(cfg: &Config) -> [u8; 4] {
    let mut r = Renderer::new(WIDTH as i32, 80, 0, 0, 1.).unwrap();
    r.set_glass(cfg.material(), cfg.color());
    let h = cfg.strip_height(48.);
    let pos = Place {
        x: 0.,
        bottom: h,
        w: WIDTH,
        h,
        r: h / 2.,
        alpha: 1.,
    };
    let paint = cfg.panel_colors.sections[APPS];
    let theme = cfg.themes.pick(APPS, "");
    let mut ui = Ui::new(WIDTH, HEIGHT, theme.color(cfg.accent));
    if paint.is_none() {
        theme.decorate(&mut ui, 0., cfg.glass, None);
    }
    let layer = r
        .texture_for(ui, 0., &mut Editor::default(), Some(pos))
        .unwrap();
    r.begin();
    r.bar_backdrop(pos, false, cfg.islands, paint);
    r.composite(&layer.bmp, pos, 1.).unwrap();
    r.finish().unwrap();
    sample(&r, pos.rect())
}

fn compare(r: &mut Renderer, cfg: &Config) -> [u8; 4] {
    let style = MenuStyle::from_config(cfg, 48.);
    let target = Target::Background(Background {
        explorer: true,
        can_create: true,
        ..Default::default()
    });
    let mut root = Panel::styled(target, None, style);
    root.bounds.x = SHADOW;
    root.bounds.y = SHADOW;
    let mut child = Panel::new(target, Some(Flyout::View));
    child.attach(&root, Flyout::View, false);
    assert_eq!(child.style, style);
    root.update(r, None, None, Some(Flyout::View), false)
        .unwrap();
    child.update(r, None, None, None, false).unwrap();
    assert_eq!(r.glass_active(), cfg.glass);
    let reference = dock(cfg);
    r.begin();
    for panel in [&root, &child] {
        panel.paint_at(r, panel.pose(1., false, false)).unwrap();
    }
    r.finish().unwrap();
    for panel in [&root, &child] {
        let actual = sample(r, panel.bounds);
        assert!(actual[3] > 0);
        // Pixel centers differ slightly at different gradient heights.
        for (a, b) in actual.into_iter().zip(reference) {
            assert!(a.abs_diff(b) <= 2, "{actual:?} vs {reference:?}, {style:?}");
        }
    }
    assert_eq!(r.surface.pixels()[3], 0);
    if style.paint.is_some_and(|p| p.transparency == 100) {
        for t in [1., 0.] {
            r.begin();
            for panel in [&root, &child] {
                panel.paint_at(r, panel.pose(t, false, false)).unwrap();
            }
            r.finish().unwrap();
            for panel in [&root, &child] {
                assert_eq!(sample(r, panel.bounds)[3], 1);
            }
        }
    }
    sample(r, root.bounds)
}

#[test]
fn desktop_and_flyout_follow_dock_glass_and_custom_opacity() {
    let mut r = Renderer::new(600, 370, 0, 0, 1.).unwrap();
    let mut cfg = Config::default();
    cfg.sizes.panel = 150;
    for islands in [false, true] {
        cfg.islands = islands;
        for level in 0..=3 {
            cfg.glass = level != 0;
            cfg.glass_level = level.max(1);
            let original = compare(&mut r, &cfg);
            if level == 0 {
                assert_eq!(original, [16, 11, 11, 255]);
            }
            for transparency in [0, 37, 99, 100] {
                cfg.panel_colors.sections[APPS] = Some(Paint {
                    rgb: 0x84b0de,
                    transparency,
                });
                let pixel = compare(&mut r, &cfg);
                let alpha = (255. * f32::from(100 - transparency) / 100.).max(1.);
                assert!((f32::from(pixel[3]) - alpha).abs() <= 1.);
            }
            cfg.panel_colors.sections[APPS] = None;
            assert_eq!(compare(&mut r, &cfg), original);
        }
    }
}

#[test]
fn reordered_dock_keeps_its_theme_after_tint_reset() {
    let mut cfg: Config = serde_json::from_str(
        r#"{"Order":["date","music","controls","apps"],"Accent":7,"Themes":{"Picks":{
            "block.apps":{"Design":2,"Accent":1},"appmenu":{"Design":4}}}}"#,
    )
    .unwrap();
    let mut r = Renderer::new(600, 370, 0, 0, 1.).unwrap();
    cfg.panel_colors.sections[DATE] = Some(Paint::default());
    let style = MenuStyle::from_config(&cfg, 48.);
    assert_eq!(style.theme.design, 2);
    assert_eq!(style.accent, COLORS[1]);
    assert_eq!(style.glass_tint, COLORS[7]);
    for glass in [false, true] {
        cfg.glass = glass;
        let original = compare(&mut r, &cfg);
        cfg.panel_colors.sections[APPS] = Some(Paint {
            rgb: 0xf3eeab,
            transparency: 0,
        });
        assert_eq!(compare(&mut r, &cfg), [171, 238, 243, 255]);
        cfg.panel_colors.sections[APPS] = None;
        assert_eq!(compare(&mut r, &cfg), original);
    }
}

#[test]
fn file_actions_and_shortcuts_keep_contrast_on_light_and_dark_tints() {
    let target = Target::Selected(Selection {
        count: 1,
        copy: true,
        delete: true,
        ..Default::default()
    });
    for (rgb, text) in [(0xffffff, INK), (0x010108, WHITE)] {
        let style = MenuStyle {
            paint: Some(Paint {
                rgb,
                transparency: 0,
            }),
            ..MenuStyle::default()
        };
        let ink = style.ink();
        assert_eq!(ink.text, text);
        let ui = Panel::styled(target, None, style).display_list(None, None, None, false);
        let has = |label: &str, color| {
            ui.ops
                .iter()
                .any(|op| matches!(op, Draw::Text(_, s, _, c, ..) if s == label && *c == color))
        };
        assert!(has(tr("Копировать"), text));
        assert!(has(tr("Удалить"), ink.danger));
        assert!(has("Enter", ink.secondary));
        assert!(has("\u{e8c8}", ink.symbol));
    }
}

#[test]
fn scaled_menus_have_a_pixel_matched_texture_and_no_click_through_rows() {
    let output = std::env::var_os("LUNOKRAY_MENU_SAMPLES").map(std::path::PathBuf::from);
    if let Some(dir) = &output {
        std::fs::create_dir(dir).unwrap();
    }
    let mut cfg = Config::default();
    cfg.sizes.menus = 110;
    cfg.sizes.panel = 150;
    cfg.accent = 7;
    let target = Target::Background(Background {
        can_create: true,
        size: 48,
        snap: true,
        ..Default::default()
    });
    let cases = [
        ("dark", false, None),
        (
            "light",
            false,
            Some(Paint {
                rgb: 0xe9edf8,
                transparency: 0,
            }),
        ),
        (
            "glass",
            true,
            Some(Paint {
                rgb: 0x173659,
                transparency: 37,
            }),
        ),
        (
            "clear",
            false,
            Some(Paint {
                rgb: 0x101321,
                transparency: 100,
            }),
        ),
    ];
    for dpi in [1., 3.] {
        for (key, glass, paint) in cases {
            cfg.glass = glass;
            cfg.panel_colors.sections[APPS] = paint;
            let style = MenuStyle::from_config(&cfg, 48.);
            let scale = style.scale * dpi;
            let mut root = Panel::styled(target, None, style);
            root.bounds.x = SHADOW;
            root.bounds.y = SHADOW;
            let pos = root.pose(1., false, false);
            let w = (pos.w * scale).ceil() as i32;
            let h = (pos.h * scale).ceil() as i32;
            let mut r = Renderer::new(w, h, 0, 0, scale).unwrap();
            root.update(&mut r, Some(Action::Settings), None, None, false)
                .unwrap();
            let size = unsafe { root.layer.as_ref().unwrap().bmp.GetPixelSize() };
            assert_eq!(size.width, (pos.w * scale).round() as u32);
            assert_eq!(size.height, (pos.h * scale).round() as u32);
            r.begin();
            root.paint_at(&r, pos).unwrap();
            r.finish().unwrap();
            let data = r.surface.pixels();
            for button in &root.buttons {
                let px = SHADOW + button.rect.x + 2.;
                let py = SHADOW + button.rect.y + button.rect.h * 0.5;
                let offset = ((py * scale) as usize * w as usize + (px * scale) as usize) * 4;
                assert_ne!(data[offset + 3], 0, "{dpi} {key} {:?}", button.row.action);
                assert_eq!(root.hit((px, py)), Some(button.row.action));
            }
            if let Some(dir) = &output {
                std::fs::write(dir.join(format!("{key}-{w}x{h}.bgra")), data).unwrap();
            }
        }
    }
}
