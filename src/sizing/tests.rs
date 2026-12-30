use super::*;
use crate::{
    layout::*,
    shell::Screen,
    visibility::{Activity, Visibility},
};
use std::time::Instant;

#[test]
fn legacy_density_and_partial_files_preserve_unrelated_preferences() {
    let path = std::env::temp_dir().join(format!(
        "Lunokray-size-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::create_dir(&path).unwrap();
    let file = path.join("preferences.json");
    for (json, pct, gap) in [
        (r#"{"Compact":true,"ExtraKey":1}"#, 90, 5),
        (r#"{"Compact":true,"Islands":false,"ExtraKey":1}"#, 87, 5),
        (r#"{"Sizes":{"Panel":140},"ExtraKey":1}"#, 140, 7),
        (r#"{"ExtraKey":1}"#, 100, 7),
        (
            r#"{"Bottom":32,"Sizes":{"Panel":220,"Gap":0},"ExtraKey":1}"#,
            150,
            3,
        ),
    ] {
        std::fs::write(&file, json).unwrap();
        let mut cfg = Config::load(&path);
        assert_eq!((cfg.sizes.panel, cfg.sizes.gap), (pct, gap));
        assert_eq!(cfg.sizes.icon, 26);
        assert!(cfg.bottom <= 24.);
        cfg.bottom = 0.;
        cfg.save(&path).unwrap();
        let saved = Config::load(&path);
        assert_eq!(Snapshot::get(&saved).sizes, cfg.sizes);
        assert_eq!(saved.bottom, 0.);
        let doc: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(doc["ExtraKey"], 1);
    }
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(path).unwrap();
}
#[test]
fn sliders_reach_their_limits_and_honor_hit_target_minimum() {
    let mut cfg = Config::default();
    for row in ROWS {
        let (lo, hi, step) = row.range(&cfg);
        row.track(&mut cfg, -200.);
        assert_eq!(row.get(&cfg), lo);
        row.nudge(&mut cfg, 1);
        assert_eq!(row.get(&cfg), lo + step);
        row.track(&mut cfg, TRACK + 250.);
        assert_eq!(row.get(&cfg), hi);
        row.nudge(&mut cfg, 1);
        assert_eq!(row.get(&cfg), hi);
    }
    Control::Icon.set(&mut cfg, 18);
    Control::Spacing.set(&mut cfg, 5);
    assert_eq!(Control::Spacing.get(&cfg), 10);
}
#[test]
fn live_editor_clears_the_tallest_bar_at_each_display_scale() {
    for dpi in [1., 1.25, 1.5, 1.75, 2., 3.] {
        for (width, height) in [(380., 350.), (800., 450.), (1280., 618.), (1900., 618.)] {
            for lower in [true, false] {
                let p = place((width, height), dpi, (true, lower));
                assert!(p.rect().y >= 1.5 * HEIGHT + MAX_BOTTOM as f32 + 9.);
                assert!(
                    p.bottom
                        <= height
                            - if lower {
                                1.5 * HEIGHT + MAX_BOTTOM as f32 + 9.
                            } else {
                                7.
                            }
                );
            }
            let p = place((width, height), dpi, (false, true));
            assert!(p.x > 1. && p.x + p.w < width && p.rect().y >= 8.);
            assert!(p.bottom <= height - 1.5 * HEIGHT - 24. - 10.);
        }
    }
}
#[test]
fn short_and_long_layouts_fit_and_keep_an_independent_inset() {
    for panel in [75, 90, 100, 125, 150] {
        for gap in [3, 7, 22] {
            for islands in [false, true] {
                for width in [380., 520., 800., 1024., 1280., 1900.] {
                    let mut g = Geometry {
                        left: false,
                        screen: (width, 510.),
                        widths: [791., 254., 195., 232., 0., 0., 0., 0., 0., 0.],
                        groups: crate::clusters::Groups::SEPARATE,
                        bottom: 0.,
                        islands,
                        sizes: Sizes {
                            panel,
                            gap,
                            menus: 125,
                            ..Default::default()
                        },
                        flat: false,
                        order: [2, 1, 3, 0, 4, 5, 6, 7, 8, 9],
                        top: [false; N],
                        music: true,
                        active: None,
                        reserve: 48.,
                    };
                    let idle = g.row();
                    g.bottom = 24.;
                    let raised = g.row();
                    for i in 0..4 {
                        assert_eq!(idle[i].h, raised[i].h);
                        assert_eq!(idle[i].bottom - raised[i].bottom, 24.);
                    }
                    for page in [
                        "", "look", "launcher", "gallery", "music", "controls", "clock",
                    ] {
                        g.active = (!page.is_empty()).then_some((slot(page), body(page)));
                        let mut right = 0.;
                        let row = g.row();
                        for i in g.order {
                            let p = row[i];
                            assert!(p.x >= 0. && p.x + p.w <= width && p.rect().y >= 0.);
                            if p.alpha > 0. {
                                assert!(p.x > right, "{width} {page} {row:?}");
                                right = p.x + p.w;
                            }
                        }
                    }
                }
            }
        }
    }
}
#[test]
fn autohide_clears_the_tallest_raised_strip_on_every_monitor() {
    let mut cfg = Config::default();
    cfg.bottom = 24.;
    cfg.islands = false;
    cfg.sizes.panel = 150;
    let now = Instant::now();
    for dpi in [1., 1.25, 1.5, 1.75, 2., 3.] {
        let screen = Screen {
            left: 0,
            top: 0,
            width: 1920,
            height: 1080,
            dpi,
            reserved: 48.,
            reserved_top: 0.,
        };
        let mut visibility = Visibility::default();
        visibility.update(
            now,
            screen,
            &cfg,
            Activity {
                paused: true,
                ..Default::default()
            },
        );
        assert!(visibility.offset(screen) >= 90.);
        assert!(!visibility.visible());
    }
}
