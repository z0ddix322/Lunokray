//! Optional capture from the synthetic host for the illustrated guide.
//! The real desktop, app list, wallpaper and user settings are never sampled.
use super::{sizing::point, *};
use std::io::Write;

#[test]
#[ignore = "writes a silent demo into a new LUNOKRAY_GUIDE_DIR"]
fn record_color_guide() {
    crate::i18n::preview_language();
    let dir = PathBuf::from(std::env::var_os("LUNOKRAY_GUIDE_DIR").expect("output directory"));
    fs::create_dir(&dir).unwrap();
    let data = dir.join("scratch");
    fs::create_dir(&data).unwrap();
    let screen = Screen {
        width: 1280,
        height: 720,
        dpi: 1.,
        reserved: 48.,
        ..Default::default()
    };
    let (width, height, _, _) = screen.canvas();
    let mut bar = Bar::new(HWND::default(), screen, data, true, false).unwrap();
    assert!(bar.safe && !bar.review && bar.hwnd.is_invalid() && bar.guard.is_none());
    bar.apps.demo_catalogue();
    bar.cfg.spring = true;
    bar.cfg.motion = true;
    bar.cfg.calm = false;
    bar.cfg.islands = true;
    bar.devices.state.portable = false;
    bar.cfg.glass = true;
    bar.cfg.sizes.panel = 120;
    bar.cfg.sizes.icon = 28;
    bar.cfg.bottom = 8.;
    bar.cfg.order = IDS.map(str::to_string);
    bar.lang = crate::i18n::pick("RU", "EN", "中").into();
    bar.sound.preview_music(false);
    bar.sync_sizes();
    bar.reset_screen(screen).unwrap();
    settle(&mut bar).unwrap();
    let mut file = fs::File::create_new(dir.join("colors.bgra")).unwrap();
    let mut repeats = Vec::<u32>::new();
    let mut cues = vec![];
    let mut frame = 0u32;
    let mut peaks = vec![];
    for (command, pause) in [
        ("idle", 30),
        ("s:controls", 43),
        ("s:look", 61),
        ("s:colors", 55),
        ("color:swatch:7", 39),
        ("fade", 18),
        ("color:scope:3", 20),
        ("color:swatch:9", 25),
        ("solid", 45),
        ("color:done", 35),
        ("s:controls", 39),
        ("dismiss", 32),
    ] {
        cues.push(serde_json::json!({"action":command,"start":frame}));
        if matches!(command, "fade" | "solid") {
            let (x, y) = point(&bar, "color:track:2", 0.5).unwrap();
            let (edge, _) = point(&bar, "color:track:2", 0.).unwrap();
            let start = if command == "fade" { 0.08 } else { 0.52 };
            let end = if command == "fade" { 0.52 } else { 0. };
            let position = |v: f32| edge + (x - edge) * 2. * (8. + 360. * v) / 376.;
            bar.mouse_down(position(start), y, 0);
            let steps = if command == "fade" { 72 } else { 41 };
            for step in 1..=steps {
                let t = step as f32 / steps as f32;
                let u = if command == "fade" {
                    // Show the completely clear state before settling on 52%.
                    if t < 0.58 {
                        let k = t / 0.58;
                        start + (1. - start) * k * k * (3. - 2. * k)
                    } else {
                        let k = (t - 0.58) / 0.42;
                        1. + (end - 1.) * k * k * (3. - 2. * k)
                    }
                } else {
                    start + (end - start) * t * t * (3. - 2. * t)
                };
                bar.mouse_move(position(u), y);
                if step == steps {
                    bar.mouse_up(position(end), y, 0);
                }
                bar.render(Instant::now()).unwrap();
                file.write_all(bar.renderer.surface.pixels()).unwrap();
                let count = if step == steps { pause } else { 1 };
                frame += count;
                repeats.push(count);
            }
            assert_eq!(
                bar.cfg.panel_colors.sections[CONTROL].unwrap().transparency,
                (end * 100.).round() as u8
            );
            continue;
        }
        let was = bar.shown;
        if command == "dismiss" {
            bar.close(false);
        } else if command != "idle" {
            assert!(bar.click_id(command), "missing {command} in {}", bar.page);
        }
        let animate = bar.first_frame.is_some();
        bar.render(Instant::now()).unwrap();
        let start = bar.motion.since;
        let ticks = if animate {
            (bar.motion.length.as_secs_f32() * 60.).ceil() as u32
        } else {
            0
        };
        let mut peak = 0f32;
        for tick in 0..=ticks {
            if tick > 0 {
                bar.render(start + Duration::from_secs_f64(tick as f64 / 60.))
                    .unwrap();
            } else if animate {
                assert_eq!(bar.shown, was);
            }
            for (p, prior) in bar.shown.iter().zip(was) {
                assert_eq!(p.bottom, prior.bottom);
                assert!(p.x >= 0. && p.x + p.w <= width as f32 && p.rect().y >= 0.);
            }
            peak = peak.max(bar.shown[CONTROL].h);
            file.write_all(bar.renderer.surface.pixels()).unwrap();
            let count = if tick == ticks { pause } else { 1 };
            repeats.push(count);
            frame += count;
        }
        if command == "s:controls" {
            let h = bar.shown[CONTROL].h;
            assert!(peak > h && peak < h * 1.04);
            peaks.push(
                serde_json::json!({"start":was[CONTROL].h,"target":h,"peak":peak,"ticks":ticks}),
            );
        }
        settle(&mut bar).unwrap();
    }
    assert!(bar.page.is_empty());
    assert_eq!(
        bar.cfg.panel_colors.sections[CONTROL].unwrap().rgb,
        0x42c7a6
    );
    let meta = serde_json::json!({"width":width,"height":height,"fps":60,"repeats":repeats,"cues":cues,"openings":peaks,"frames":frame});
    fs::write(dir.join("colors.json"), meta.to_string()).unwrap();
    assert_eq!(
        file.metadata().unwrap().len(),
        width as u64 * height as u64 * 4 * repeats.len() as u64
    );
}
