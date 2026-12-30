//! End-to-end presentation in --check-ui's private desktop. This test
//! operates on two local fixture surfaces and never opens a user file.
use super::*;

pub(crate) fn exercise(dir: &Path) -> Duration {
    let fixture = wall_host::Fixture::private();
    let mut media = None;
    let screens = [0, 640].map(|left| Screen {
        left,
        top: 0,
        width: 640,
        height: 360,
        dpi: 1.,
        reserved: 0.,
        reserved_top: 0.,
    });
    let mut req = Request::new(&Config::default(), 1);
    let load = |req: &Request, media: &mut Option<Media>| {
        Gallery::load(req, &screens, media, || true, |s| fixture.make(s))
    };
    req.palette = 3;
    req.snow = true;
    let before_start = Instant::now();
    let mut stage = load(&req, &mut media).unwrap();
    assert_eq!(fixture.count(), 0);
    for p in &mut stage.planes {
        p.hidden = false;
    }
    stage.step(false, true).unwrap();
    let first_frame = before_start.elapsed();
    assert_eq!(stage.status().snow_screens, 2);
    assert_eq!(stage.status().moving, 2);
    assert_eq!(fixture.count(), 2);
    for palette in 0..4 {
        stage.request.palette = palette;
        stage.request.snow = palette == 3;
        stage.step(false, true).unwrap();
        assert_eq!(stage.status().moving, 2);
        assert_eq!(
            stage.status().snow_screens,
            if palette == 3 { 2 } else { 0 }
        );
        assert!(stage.status().under_icons && stage.valid(&screens));
        assert_eq!(fixture.count(), 2);
    }
    for palette in 0..4 {
        stage.request.palette = palette;
        for snow in [true, false] {
            stage.request.snow = snow;
            stage.step(false, true).unwrap();
            assert_eq!(stage.status().snow_screens, if snow { 2 } else { 0 });
        }
    }
    let before = stage.frames;
    for _ in 0..50 {
        stage.step(false, false).unwrap();
    }
    assert_eq!(stage.frames, before);
    stage.planes[1].hidden = true;
    for _ in 0..4 {
        stage.step(false, true).unwrap();
    }
    assert_eq!(stage.status().moving, 1);
    assert_eq!(stage.frames - before, 4);
    stage.request.paused = true;
    stage.step(false, true).unwrap();
    let hold = (stage.frames, stage.clock);
    for _ in 0..3 {
        stage.step(false, true).unwrap();
    }
    assert_eq!(stage.status().phase, Phase::Paused);
    assert_eq!(hold, (stage.frames, stage.clock));
    req.snow = false;
    req.file = Some(dir.join("missing-picture-should-not-exist.png"));
    assert!(matches!(
        load(&req, &mut media),
        Err(Phase::FileUnavailable)
    ));
    assert_eq!(fixture.count(), 2);
    assert!(stage.valid(&screens));
    req.file = Some(dir.join("aurora.png"));
    let mut photo = load(&req, &mut media).unwrap();
    assert_eq!(fixture.count(), 2);
    photo.step(false, true).unwrap();
    stage = photo;
    assert_eq!(stage.status().phase, Phase::Static);
    assert!(stage.valid(&screens));
    assert_eq!(fixture.count(), 2);
    for p in &mut stage.planes {
        p.hidden = false;
    }
    check_file_snow(&mut stage, false);
    req.file = Some(dir.join("aurora-12s.mp4"));
    let mut movie = load(&req, &mut media).unwrap();
    assert!(stage.valid(&screens));
    for plane in &mut movie.planes {
        plane.hidden = false;
    }
    let began = Instant::now();
    loop {
        let mut msg = MSG::default();
        for _ in 0..96 {
            if !unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
                break;
            }
            if !movie.receive(&msg) && !stage.receive(&msg) {
                unsafe {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        movie.step(false, true).unwrap();
        if movie.shown {
            break;
        }
        assert_eq!(fixture.count(), 2);
        assert!(began.elapsed() < Duration::from_secs(8));
        std::thread::sleep(Duration::from_millis(15));
    }
    stage = movie;
    check_file_snow(&mut stage, true);
    assert_eq!(fixture.count(), 2);
    assert!(stage.valid(&screens));
    assert_eq!(stage.status().phase, Phase::Running);
    assert_eq!(stage.status().moving, 2);
    stage.request.paused = true;
    stage.step(false, true).unwrap();
    assert_eq!(stage.status().moving, 0);
    stage.request.paused = false;
    stage.planes[0].hidden = true;
    stage.step(false, true).unwrap();
    assert_eq!(stage.status().moving, 1);
    drop(stage);
    assert_eq!(fixture.count(), 0);
    drop(media);
    first_frame
}

fn check_file_snow(stage: &mut Gallery, film: bool) {
    let windows = stage
        .planes
        .iter()
        .map(|p| p.host.hwnd())
        .collect::<Vec<_>>();
    for snow in [true, false, true, false] {
        stage.request.snow = snow;
        for p in &mut stage.planes {
            p.dirty = true;
        }
        for _ in 0..4 {
            stage.step(false, true).unwrap();
        }
        let status = stage.status();
        assert_eq!(
            status.snow_screens,
            if snow { 2 } else { 0 },
            "overlay above video={film}"
        );
        assert_eq!(status.moving, if snow || film { 2 } else { 0 });
        assert_eq!(stage.running_gpu(), snow);
        assert_eq!(
            status.phase,
            if snow || film {
                Phase::Running
            } else {
                Phase::Static
            }
        );
        for (i, p) in stage.planes.iter().enumerate() {
            assert_eq!(p.host.hwnd(), windows[i], "snow must not reload the file");
            assert!(p.host.valid());
        }
        if snow {
            let held = stage.clock;
            stage.request.paused = true;
            stage.step(false, true).unwrap();
            assert_eq!(stage.status().moving, 0);
            assert_eq!(stage.clock, held);
            stage.request.paused = false;
            stage.planes[1].hidden = true;
            stage.step(false, true).unwrap();
            assert_eq!(stage.status().moving, 1);
            stage.planes[1].hidden = false;
        }
    }
}
