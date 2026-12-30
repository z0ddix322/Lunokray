//! Native off-screen checks. No system audio is opened and no screen is read.
use super::*;
use crate::{edit::Editor, graphics::Renderer, panel_color::Paint, sound::Sound, ui::Ui};
use std::{fs, io::Write, path::Path};

fn signal(n: usize, t: &Tide) -> Levels {
    match n {
        0..=17 | 360.. => Levels::default(),
        18..=89 => Levels {
            bass: 0.19
                + 0.74
                    * ((n as f32 - 18.) * std::f32::consts::PI / 36.)
                        .cos()
                        .powi(10),
            volume: 0.55,
            ..Levels::default()
        },
        90..=149 => Levels {
            mid: 0.74,
            treble: 0.35 + 0.31 * (n as f32 * 0.35).sin(),
            volume: 0.51,
            ..Levels::default()
        },
        _ => t.demonstration(),
    }
}

pub(crate) fn frames(bar: &mut Bar, dir: &Path) -> Result<()> {
    assert!(bar.safe && bar.hwnd.is_invalid());
    let mut music = Sound::offline();
    music.wave_fixture();
    let mut report = Vec::new();
    for (name, dpi, radius, paint) in [
        ("night", 3., 22., None),
        (
            "light",
            1.25,
            13.,
            Some(Paint {
                rgb: 0xeeeef4,
                transparency: 8,
            }),
        ),
        (
            "glass",
            1.,
            22.,
            Some(Paint {
                rgb: 0x0b0b10,
                transparency: 29,
            }),
        ),
    ] {
        let w = (288. * dpi) as i32;
        let h = (76. * dpi) as i32;
        let mut renderer = Renderer::new(w, h, 0, 0, dpi)?;
        if name == "glass" {
            renderer.set_glass(2, bar.cfg.color());
        }
        let place = Place {
            x: 17.,
            bottom: 60.,
            w: 254.,
            h: 44.,
            r: radius,
            alpha: 1.,
        }
        .aligned(dpi);
        let mut ui = Ui::new(254., 44., bar.cfg.color());
        music.pill(&mut ui, None, &bar.apps, None);
        if let Some(p) = paint {
            p.foreground(&mut ui, MUSIC);
        }
        let mut layer = renderer.texture_for(ui, 0., &mut Editor::default(), Some(place))?;
        let mut tide = Tide::default();
        let mut frames = if name == "night" && std::env::var_os("LUNOKRAY_REVIEW_MOVIE").is_some() {
            Some(fs::File::create(dir.join(format!("water-{w}x{h}.raw"))).unwrap())
        } else {
            None
        };
        let mut reference = Vec::<u8>::new();
        let mut max_diff = 0;
        let mut timings = Vec::new();
        for n in 0..420 {
            tide.advance(1. / 60., signal(n, &tide), 0.78, false);
            if frames.is_none() && !matches!(n, 0 | 20 | 56 | 119 | 183..=215 | 330 | 366 | 419) {
                continue;
            }
            if frames.is_some() {
                let mut live = Ui::new(254., 44., bar.cfg.color());
                music.pill(&mut live, None, &bar.apps, Some(tide.meter()));
                layer = renderer.texture_for(live, 0., &mut Editor::default(), Some(place))?;
            }
            let start = Instant::now();
            renderer.begin();
            renderer.bar_backdrop(place, false, true, paint);
            renderer.composite(&layer.bmp, place, 1.)?;
            renderer.liquid(
                place,
                &tide,
                bar.cfg
                    .dock
                    .colors
                    .resolve(bar.cfg.color(), name == "light"),
                name == "light",
            )?;
            renderer.finish()?;
            timings.push(start.elapsed().as_micros());
            let pixels = renderer.surface.pixels();
            if let Some(f) = &mut frames {
                f.write_all(pixels).unwrap();
            }
            if n == 0 {
                reference = pixels.to_vec();
            }
            if let Some(tag) = match n {
                0 => Some("idle"),
                56 => Some("bass"),
                119 => Some("high"),
                184 => Some("mix"),
                366 => Some("decay"),
                419 => Some("pause"),
                _ => None,
            } {
                fs::write(dir.join(format!("wave-{name}-{tag}-{w}x{h}.bgra")), pixels).unwrap();
                let mut diff = 0;
                for (j, (src, dst)) in reference
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(pixels.as_chunks::<4>().0)
                    .enumerate()
                {
                    if src == dst {
                        continue;
                    }
                    let x = (j % w as usize) as f32 / dpi;
                    let y = (j / w as usize) as f32 / dpi;
                    assert!(
                        (15. ..=273.).contains(&x) && (14. ..=62.).contains(&y),
                        "outside the player {x}x{y}"
                    );
                    let meter = frames.is_some()
                        && (237. ..=261.).contains(&x)
                        && (28. ..=48.).contains(&y);
                    assert!(
                        meter || !(x > 38. && x < 250. && y > 26. && y < 50.),
                        "changed label {x}x{y}"
                    );
                    diff += 1;
                }
                if n == 419 {
                    assert_eq!(diff, 0, "paused frame has a residual border");
                }
                if matches!(n, 56 | 119 | 184) {
                    assert!(diff > 400, "no water on {name}");
                }
                max_diff = max_diff.max(diff);
            }
        }
        timings.sort_unstable();
        report.push(serde_json::json!({"theme":name,"dpi":dpi,"maxChangedPixels":max_diff,
            "samples":timings.len(),"medianMicros":timings[timings.len()/2],"p95Micros":timings[timings.len()*95/100]}));
    }
    fs::write(
        dir.join("water.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    Ok(())
}

#[cfg(test)]
#[test]
#[ignore = "offscreen render on the available Direct2D software target"]
fn isolated_player() {
    use crate::shell::Screen;
    use windows::Win32::Foundation::HWND;
    let dir = std::path::PathBuf::from(std::env::var_os("LUNOKRAY_PREVIEW_DIR").unwrap());
    std::fs::create_dir_all(&dir).unwrap();
    let screen = Screen {
        width: 1920,
        height: 1080,
        dpi: 1.,
        reserved: 48.,
        ..Default::default()
    };
    let mut bar = Bar::new(HWND::default(), screen, dir.join("scratch"), true, false).unwrap();
    frames(&mut bar, &dir).unwrap();
}

/// A complete rendered hover cycle in the real small player's drawing code.
/// Only synthetic levels and the built-in test video card are used here.
#[cfg(test)]
#[test]
#[ignore = "native composition at 200%, optional raw frames for a local preview"]
fn video_meter_reveals_pip_and_returns_to_rest() {
    use crate::{
        shell::Screen,
        ui::{Draw, Rect},
    };
    use windows::Win32::Foundation::HWND;
    let dir = std::path::PathBuf::from(std::env::var_os("LUNOKRAY_PREVIEW_DIR").unwrap());
    std::fs::create_dir_all(&dir).unwrap();
    let mut bar = Bar::new(
        HWND::default(),
        Screen {
            width: 1920,
            height: 1080,
            dpi: 1.,
            reserved: 66.,
            ..Default::default()
        },
        dir.join("scratch"),
        true,
        false,
    )
    .unwrap();
    bar.cfg.music = true;
    bar.cfg.motion = true;
    bar.cfg.calm = false;
    bar.visible = true;
    bar.sound.wave_fixture();
    bar.pip.preview_demo(&mut bar.sound);
    let id = bar.pip.pill_video().unwrap().label();
    let mut renderer = Renderer::new(576, 152, 0, 0, 2.).unwrap();
    let place = Place {
        x: 17.,
        bottom: 60.,
        w: 254.,
        h: 44.,
        r: 22.,
        alpha: 1.,
    }
    .aligned(2.);
    let mut tide = Tide::default();
    let start = Instant::now();
    let mut frames = std::env::var_os("LUNOKRAY_REVIEW_MOVIE")
        .map(|_| fs::File::create(dir.join("mini-576x152.raw")).unwrap());
    let mut alpha = Vec::new();
    let mut still = Vec::new();
    for n in 0..360 {
        let over = (100..225).contains(&n);
        bar.hover = match n {
            100..=129 | 201..=224 => "m:pill".into(),
            130..=200 => id.clone(),
            _ => String::new(),
        };
        let now = start + PERIOD * (n as u32);
        assert_eq!(bar.over_player_strip(), over);
        bar.tick_player_strip(now, over);
        let sample = if n >= 300 {
            Levels::default()
        } else {
            signal(n, &tide)
        };
        tide.advance(1. / 60., sample, 0.78, false);
        let mut ui = Ui::new(254., 44., bar.cfg.color());
        ui.motion = true;
        ui.hover.clone_from(&bar.hover);
        bar.sound
            .pill(&mut ui, Some(&bar.pip), &bar.apps, Some(tide.meter()));
        let target = ui.hits.iter().find(|h| h.id == id).unwrap();
        assert_eq!(target.rect, Rect::new(212., 3., 40., 38.));
        let value = ui
            .ops
            .iter()
            .find_map(|op| match op {
                Draw::Box(r, _, c) if r.x == 212. && r.w == 38. => Some(c >> 24),
                _ => None,
            })
            .unwrap_or(0);
        alpha.push(value);
        let layer = renderer
            .texture_for(ui, 0., &mut Editor::default(), Some(place))
            .unwrap();
        renderer.begin();
        renderer.bar_backdrop(place, false, true, None);
        renderer.composite(&layer.bmp, place, 1.).unwrap();
        let mut colors = Colors::default();
        colors.preset = match n {
            0..=139 => 0,
            140..=239 => 1,
            240..=309 => 2,
            _ => 0,
        };
        renderer
            .liquid(place, &tide, colors.resolve(bar.cfg.color(), false), false)
            .unwrap();
        renderer.finish().unwrap();
        let pixels = renderer.surface.pixels();
        if let Some(output) = &mut frames {
            output.write_all(pixels).unwrap();
        }
        if n == 0 {
            still = pixels.to_vec();
        }
        if n == 359 {
            assert!(still == pixels, "residual wave or icon after pointer left");
        }
    }
    assert!(alpha[..100].iter().all(|v| *v == 0));
    assert!(alpha[100..120].windows(2).all(|pair| pair[0] <= pair[1]));
    assert!(alpha[120..225].iter().all(|v| *v == 255));
    assert!(alpha[225..245].windows(2).all(|pair| pair[0] >= pair[1]));
    assert!(alpha[245..].iter().all(|v| *v == 0));
    assert!(alpha.iter().filter(|v| **v > 0 && **v < 255).count() >= 10);
    eprintln!(
        "360 native frames, PiP in {:?}, out {:?}",
        &alpha[100..110],
        &alpha[225..235]
    );
}

#[cfg(test)]
#[test]
#[ignore = "offscreen native player transitions, pixel comparison at four scales"]
fn retained_wave_follows_player_without_moving_the_row() {
    use crate::{layout::APPS, shell::Screen};
    use windows::Win32::Foundation::HWND;
    let dir = std::path::PathBuf::from(std::env::var_os("LUNOKRAY_PREVIEW_DIR").unwrap());
    std::fs::create_dir_all(&dir).unwrap();
    let mut bar = Bar::new(
        HWND::default(),
        Screen {
            width: 1920,
            height: 1080,
            dpi: 1.,
            reserved: 66.,
            ..Default::default()
        },
        dir.join("scratch"),
        true,
        false,
    )
    .unwrap();
    bar.cfg.music = true;
    bar.cfg.motion = true;
    bar.cfg.sizes.panel = 150;
    bar.cfg.sizes.icon = 29;
    bar.cfg.sizes.spacing = 12;
    bar.cfg.sizes.menus = 110;
    bar.cfg.sizes.gap = 10;
    bar.cfg.bottom = 7.;
    bar.cfg.glass = true;
    bar.cfg.glass_level = 1;
    bar.cfg.panel_colors.sections.fill(Some(Paint {
        rgb: 0x0b0b10,
        transparency: 29,
    }));
    bar.apps.demo_catalogue();
    bar.sound.preview_music(false);
    bar.sync_sizes();
    for (width, height, dpi) in [
        (1920, 1080, 1.),
        (1920, 1080, 1.25),
        (2560, 1440, 1.5),
        (3840, 2160, 3.),
    ] {
        let screen = Screen {
            width,
            height,
            dpi,
            reserved: 66.,
            ..Default::default()
        };
        bar.reset_screen(screen).unwrap();
        bar.wave.stop();
        bar.render(Instant::now()).unwrap();
        let start = Instant::now() + Duration::from_secs(1);
        bar.render(start).unwrap();
        let baseline = bar.renderer.surface.pixels().to_vec();
        let row = bar.shown;
        assert!(row[MUSIC].alpha > 0.95);
        let count = bar.small_frames;
        let mut timings = Vec::new();
        for n in 0..24 {
            let at = start + PERIOD * (n + 1);
            let input = bar.wave.tide.demonstration();
            bar.wave.step(at, input, false, 0.78, false);
            let clock = Instant::now();
            bar.render(at).unwrap();
            timings.push(clock.elapsed().as_micros());
            assert_eq!(row, bar.shown);
        }
        assert_eq!(bar.small_frames, count + 24);
        let active = bar.renderer.surface.pixels().to_vec();
        assert!(active != baseline);
        bar.wave.mask = 0;
        bar.render(start + PERIOD * 24).unwrap();
        let whole = bar.renderer.surface.pixels();
        assert!(
            whole.iter().zip(&active).all(|(a, b)| a.abs_diff(*b) <= 1),
            "retained and full disagree at {dpi}"
        );
        for page in ["music", "launcher", "controls"] {
            let before = bar.renderer.surface.pixels().to_vec();
            bar.switch(page);
            bar.render(Instant::now()).unwrap();
            assert_eq!(row, bar.shown);
            assert!(
                bar.renderer.surface.pixels() == before,
                "first-frame displacement on {page} at {dpi}"
            );
            let t = bar.motion.since;
            let duration = bar.motion.length;
            for k in 1..=12 {
                let frame = t + duration * k / 12;
                bar.wave.step(
                    frame,
                    Levels {
                        bass: 0.72,
                        mid: 0.5,
                        treble: 0.36,
                        volume: 0.63,
                    },
                    false,
                    0.78,
                    false,
                );
                bar.render(frame).unwrap();
                for p in bar.shown {
                    assert!(p.x.is_finite() && p.w.is_finite() && p.h.is_finite());
                }
            }
            bar.close(false);
            bar.render(Instant::now()).unwrap();
            let finish = bar.motion.since + bar.motion.length + PERIOD;
            bar.render(finish).unwrap();
            assert_eq!(row[APPS], bar.shown[APPS]);
            assert_eq!(row[MUSIC], bar.shown[MUSIC]);
        }
        bar.cfg.dock.wave = false;
        bar.tick_wave(Instant::now());
        assert!(!bar.wave.moving());
        bar.render(Instant::now() + Duration::from_secs(1)).unwrap();
        let px = bar.renderer.surface.pixels();
        let crop = bar.renderer.region([row[MUSIC]].into_iter()).unwrap();
        for y in crop.top..crop.bottom {
            let base = y as usize * bar.renderer.surface.size.cx as usize;
            let i = (base + crop.left as usize) * 4;
            let j = (base + crop.right as usize) * 4;
            assert!(
                px[i..j]
                    .iter()
                    .zip(&baseline[i..j])
                    .all(|(a, b)| a.abs_diff(*b) <= 1),
                "residue after disable at {dpi}"
            );
        }
        bar.cfg.dock.wave = true;
        timings.sort_unstable();
        println!(
            "dpi={dpi} 24 partial frames, 3 opens, zero initial movement, no residue. median={}us p95={}us",
            timings[12], timings[22]
        );
    }
}
