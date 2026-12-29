//! Optional acceptance tests only. A 128-bit test identifier is shared with the
//! independent, disposable localhost fixture. Never address a personal browser.
use crate::{browser, layout::Place, pip::Choice, players, shell::Screen, sound::Sound};
use std::time::{Duration, Instant};
use windows::Win32::{Foundation::*, System::Com::*, UI::WindowsAndMessaging::*};
/// Read-only counters for the discovery pipeline. No media content or captions.
pub fn discovery() {
    if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_err() } {
        return;
    }
    let mut sound = Sound::new();
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(4) && sound.browser_media().is_empty() {
        tick();
        sound.poll();
    }
    let windows = players::windows();
    let media = sound.browser_media();
    let mut list = players::match_sessions(&windows, media, 0);
    println!(
        "hosts={} sessions={} matched={}",
        windows.len(),
        media.len(),
        list.len()
    );
    for w in windows.iter().take(6) {
        let minimized = unsafe { IsIconic(HWND(w.hwnd as _)).as_bool() };
        let found = browser::active_mini(w.hwnd);
        let id = w.hwnd;
        let stamp = Instant::now();
        let tabs = browser::audible_tabs(id);
        let labels = tabs.iter().filter(|(_, v)| *v).count();
        let clean = found
            .as_ref()
            .is_some_and(|(mini, _)| crate::mirror::mini_bounds(*mini).is_some());
        println!(
            "host_minimized={minimized} live_tab_count={} mini_markers={labels} floating={} floating_bounds={clean} discovery_ms={}",
            tabs.len(),
            found.is_some(),
            stamp.elapsed().as_millis()
        );
        players::add_playing_tabs(&mut list, w, tabs);
    }
    for p in list.iter().take(8) {
        println!(
            "row active={} current={} has_title_match={} mini_bound={} has_art={} ambiguous={} visible_tag={}",
            p.playing(),
            p.current(),
            p.matched,
            p.mini.is_some(),
            p.media.as_ref().is_some_and(|m| m.art.is_some()),
            p.ambiguous,
            p.matched && p.mini.is_none() && browser::visible_video(p.window.hwnd).is_some()
        );
    }
    unsafe {
        CoUninitialize();
    }
}
fn tick() {
    unsafe {
        let mut m = MSG::default();
        for _ in 0..48 {
            if !PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                break;
            }
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    std::thread::sleep(Duration::from_millis(32));
}
pub fn run(token: &str, mode: &str) -> bool {
    if token.len() != 32 || !token.bytes().all(|c| c.is_ascii_hexdigit()) {
        return false;
    }
    if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_err() } {
        return false;
    }
    let ok = check(token, mode).unwrap_or(false);
    unsafe { CoUninitialize() };
    ok
}
// Full event path against the unique, synthetic browser instance only.
fn integration(
    test: HWND,
    screen: Screen,
    mut pip: Choice,
    sound: Sound,
    expected: &str,
    parent: &players::BrowserWindow,
    mode: &str,
) -> Option<bool> {
    let minimized = matches!(mode, "minbar" | "mincards");
    let source = HWND(parent.hwnd as _);
    let iconic = || unsafe { IsIconic(source).as_bool() && GetForegroundWindow() != source };
    let previous = unsafe { GetForegroundWindow() };
    let valid = |p: &players::Player| {
        p.window.hwnd == parent.hwnd
            && p.window.owner == parent.owner
            && p.title() == expected
            && parent.valid(true)
    };
    if !expected.starts_with("Orbita Test ") || !pip.selected().is_some_and(valid) {
        return None;
    }
    pip.hide();
    let data = std::env::temp_dir().join("Orbita-Review");
    let mut bar = crate::bar::Bar::new(test, screen, data, true, false).ok()?;
    bar.sound = sound;
    bar.pip = pip;
    let key = bar.pip.preview_target(&mut bar.sound)?;
    let settle = |bar: &mut crate::bar::Bar| -> Option<()> {
        bar.render(Instant::now()).ok()?;
        bar.motion.since = Instant::now() - Duration::from_secs(1);
        bar.render(Instant::now()).ok()
    };
    let respond = |bar: &mut crate::bar::Bar| -> Option<()> {
        let t = Instant::now();
        while (bar.episode_pending.is_some() || bar.browser_pending)
            && t.elapsed() < Duration::from_secs(6)
            && parent.valid(true)
        {
            if minimized && !iconic() {
                println!("minimized host unexpectedly restored");
                return None;
            }
            tick();
            bar.sound.poll();
            bar.asynchronous();
        }
        let ok = bar.episode_pending.is_none()
            && !bar.browser_pending
            && bar.toast.is_none()
            && (!minimized || iconic())
            && parent.valid(true);
        println!("action_completed={ok} ms={}", t.elapsed().as_millis());
        ok.then_some(())
    };
    for (page, id) in [
        ("music", "key_right"),
        ("pip", "v:earlier"),
        ("", key.as_str()),
    ] {
        if minimized && !page.is_empty() {
            continue;
        }
        bar.switch(page);
        bar.pip.preview_target(&mut bar.sound)?;
        settle(&mut bar)?;
        if !bar.pip.click(&key).is_some_and(valid) {
            return None;
        }
        if minimized && !iconic() {
            return None;
        }
        // A non-interactive Win32 desktop never has a foreground HWND to
        // wait for. Keep the token, exact caption and owner checks above;
        // the production PiP entry point still verifies its own target.
        let private_desktop = std::env::var_os("ORBITA_PRIVATE_FIXTURE").is_some()
            && previous.is_invalid()
            && unsafe { GetForegroundWindow() }.is_invalid();
        if !minimized && page.is_empty() && !private_desktop {
            let t = Instant::now();
            while unsafe { GetForegroundWindow() }.0 as isize != parent.hwnd
                && t.elapsed() < Duration::from_secs(6)
            {
                tick();
            }
            if unsafe { GetForegroundWindow() }.0 as isize != parent.hwnd {
                return None;
            }
        }
        bar.safe = false;
        let ok = if id == "key_right" {
            bar.key_down(39, false, false)
        } else {
            bar.click_id(id)
        };
        bar.safe = true;
        println!(
            "routed={page} hit={ok} step={} video={}",
            bar.episode_pending.is_some(),
            bar.browser_pending
        );
        if !ok || (!bar.browser_pending && bar.episode_pending.is_none()) {
            return None;
        }
        respond(&mut bar)?;
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(4) && parent.valid(true) {
        tick();
        bar.sound.poll();
        bar.pip
            .poll(&bar.sound, "pip", HWND(parent.hwnd as _), Instant::now());
        if bar.pip.floating().is_some_and(valid) {
            break;
        }
    }
    if !bar.pip.floating().is_some_and(valid) {
        return None;
    }
    bar.pip.preview_target(&mut bar.sound)?;
    if minimized {
        println!(
            "minbar_entered=true still_minimized={} same_focus={}",
            iconic(),
            unsafe { GetForegroundWindow() } == previous
        );
        if !iconic() || unsafe { GetForegroundWindow() } != previous {
            return None;
        }
    }
    if mode != "minbar" {
        for &forward in if mode == "mincards" {
            &[true, false, true][..]
        } else {
            &[true][..]
        } {
            bar.pip.preview_target(&mut bar.sound)?;
            bar.check_mini_press(expected, forward)?;
            println!(
                "floating_controls={} dispatched={}",
                bar.mini_bar.visible(),
                bar.episode_pending.is_some()
            );
            bar.episode_pending.as_ref()?;
            respond(&mut bar)?;
            bar.mini_bar.hide();
        }
    }
    bar.pip.preview_target(&mut bar.sound)?;
    bar.repaint();
    settle(&mut bar)?;
    if !bar.pip.click(&key).is_some_and(valid) {
        return None;
    }
    bar.safe = false;
    let hit = bar.click_id(&key);
    bar.safe = true;
    if !hit || !bar.browser_pending {
        return None;
    }
    respond(&mut bar)?;
    let exited = browser::active_mini(parent.hwnd).is_none();
    println!("integrated_exit={exited}");
    Some(exited && (!minimized || iconic() && unsafe { GetForegroundWindow() } == previous))
}
fn check(token: &str, mode: &str) -> Option<bool> {
    let id = format!("Orbita Test {token} ");
    let mut windows = players::windows()
        .into_iter()
        .filter(|w| w.name == "Google Chrome" && w.tab().starts_with(&id));
    let host = windows.next()?;
    if windows.next().is_some() {
        return None;
    }
    let which = host.tab().strip_prefix(&id)?;
    if !matches!(which, "Aurora" | "Plain" | "Lagoon" | "Blank") {
        return None;
    }
    if mode.starts_with("silent-") && which == "Aurora" && host.valid(true) {
        return browser::quiet_checks::run(&host, mode);
    }
    let wanted = match mode {
        "plain" => "Plain",
        "metadata" | "tabs" | "click" | "minimized" | "toggle" | "toggle-minimized"
        | "toggle-fast" | "integration" | "minbar" | "mincards" => "Aurora",
        "toggle-background" | "toggle-tabs" => "Lagoon",
        "tabs-background" | "background" => "Lagoon",
        "preview" | "visual" | "inspect" => {
            if which == "Blank" {
                "Lagoon"
            } else {
                which
            }
        }
        _ => return None,
    };
    let expected = format!("{id}{wanted}");
    let h = HWND(host.hwnd as _);
    let mut s = Sound::new();
    let mut pip = Choice::default();
    pip.test_token = Some(id.clone());
    let minimized = matches!(mode, "minbar" | "mincards");
    if minimized {
        if host.tab() != expected || !host.valid(true) {
            return None;
        }
        if mode == "mincards" {
            // Let the real, collapsed panel discover the new active
            // session before minimizing. Never prime the page in the test.
            let started = Instant::now();
            let found = || started.elapsed() < Duration::from_secs(5);
            while found() && host.valid(true) {
                tick();
                s.poll();
                pip.poll(&s, "", h, Instant::now());
                if pip.selected().is_some_and(|p| {
                    p.window.hwnd == host.hwnd && p.title() == expected && p.matched && !p.ambiguous
                }) {
                    break;
                }
            }
            println!(
                "session_match={} list={} quick={}",
                s.browser_media().iter().any(|m| m.title == expected),
                pip.count(),
                pip.quick().is_some()
            );
            if !found() || !host.valid(true) {
                return None;
            }
            println!("idle_player_identified=true");
            std::thread::sleep(Duration::from_millis(280));
        }
        if !unsafe { ShowWindowAsync(h, SW_MINIMIZE) }.as_bool() {
            return None;
        }
        std::thread::sleep(Duration::from_millis(650));
        if !unsafe { IsIconic(h) }.as_bool() || !host.valid(true) {
            return None;
        }
    }
    let mut screen = Screen::primary();
    screen.width = 450;
    screen.height = 576;
    screen.dpi = 1.0;
    screen.top += 310;
    screen.left += 1050;
    if matches!(mode, "click" | "integration" | "minbar" | "mincards") {
        screen.width = 1370;
        screen.height = 290;
        screen.top = 480;
        screen.left = 120;
    }
    let test = crate::host(screen, true).ok()?;
    let place = Place {
        x: 12.,
        bottom: 555.,
        w: 418.,
        h: 528.,
        r: 26.,
        alpha: 1.,
    };
    let mut last = String::new();
    let mut stable = None;
    let start = Instant::now();
    loop {
        tick();
        s.poll();
        pip.poll(&s, "pip", h, Instant::now());
        let mut trace = String::new();
        for m in s
            .browser_media()
            .iter()
            .filter(|m| m.title.starts_with(&id))
        {
            let short = m.title.strip_prefix(&id).unwrap_or_default();
            if !matches!(short, "Aurora" | "Plain" | "Lagoon") {
                continue;
            }
            let app = if m.source.to_lowercase().contains("chrome") {
                "chrome"
            } else {
                "other"
            };
            trace += &format!(
                "session={short} app={app} playing={} current={} video={:?} art={}x{} ",
                m.playing,
                m.current,
                m.video,
                m.art.as_ref().map_or(0, |v| v.w),
                m.art.as_ref().map_or(0, |v| v.h)
            );
        }
        if let Some(p) = pip.selected()
            && p.title() != expected
            && matches!(mode, "tabs-background" | "toggle-tabs")
        {
            pip.next(1);
        }
        pip.present(test, "pip", place, 1.);
        let choice = pip.selected();
        let correct = choice.is_some_and(|p| {
            p.title() == expected && p.window.owner == host.owner && p.window.hwnd == host.hwnd
        });
        let art = choice.is_some_and(|p| p.media.as_ref().is_some_and(|m| m.art.is_some()));
        let bound = choice.is_some_and(|p| p.matched);
        let accessible = choice.is_some_and(|p| pip.click(&p.label()).is_some());
        trace += &format!(
            "correct={correct} selected_art={art} matched={bound} live={} valid={accessible}",
            pip.live()
        );
        if last != trace {
            println!("{trace}");
            last = trace;
        }
        if correct
            && accessible
            && (!matches!(mode, "click" | "integration" | "minbar" | "mincards")
                || choice.is_some_and(|p| p.media.is_some()))
            && (art || pip.live() || mode != "preview")
        {
            if stable.get_or_insert_with(Instant::now).elapsed() >= Duration::from_millis(560) {
                break;
            }
        } else {
            stable = None;
        }
        if start.elapsed() > Duration::from_millis(6200) {
            println!("automatic match or image unavailable");
            break;
        }
    }
    let valid = host.valid(true)
        && pip.selected().is_some_and(|p| {
            p.title() == expected
                && p.window.hwnd == host.hwnd
                && p.window.owner == host.owner
                && pip.click(&p.label()).is_some()
        });
    let art = pip
        .selected()
        .is_some_and(|p| p.media.as_ref().is_some_and(|m| m.art.is_some()));
    let has_preview = valid && (art || pip.live()) && (which != "Blank" || !pip.live());
    println!(
        "player={valid} preview={has_preview} active_only={} time_ms={}",
        pip.live(),
        start.elapsed().as_millis()
    );
    if (mode == "integration" || minimized) && valid {
        let ok = integration(test, screen, pip, s, &expected, &host, mode);
        unsafe {
            let _ = DestroyWindow(test);
        }
        return ok;
    }
    if mode == "click" && valid {
        pip.hide();
        let data = std::env::temp_dir().join("Orbita-Review");
        let mut bar = crate::bar::Bar::new(test, screen, data, true, true).ok()?;
        let key = pip.preview_target(&mut bar.sound)?;
        bar.pip = pip;
        bar.render(Instant::now()).ok()?;
        unsafe {
            let _ = ShowWindow(test, SW_SHOWNOACTIVATE);
        }
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(40) && host.valid(true) {
            unsafe {
                let mut m = MSG::default();
                for _ in 0..64 {
                    if !PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                        break;
                    }
                    if m.hwnd == test
                        && matches!(m.message, WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP)
                        && !bar.browser_pending
                    {
                        let release = m.message == WM_LBUTTONUP
                            && bar.press.as_ref().is_some_and(|p| p.target.id == key)
                            && bar.pip.click(&key).is_some_and(|p| {
                                p.title() == expected
                                    && p.window.hwnd == host.hwnd
                                    && p.window.owner == host.owner
                            })
                            && host.valid(true);
                        bar.safe = !release;
                        crate::message(&mut bar, &m);
                        bar.safe = true;
                        if release {
                            println!("compact_click_delivered={}", bar.browser_pending);
                        }
                    } else {
                        DispatchMessageW(&m);
                    }
                }
            }
            if bar.redraw {
                bar.render(Instant::now()).ok()?;
            }
            if let Ok(crate::bar::Async::Browser(ok, id)) = bar.rx.try_recv() {
                unsafe {
                    let _ = DestroyWindow(test);
                }
                println!("native_pip={ok}");
                return Some(ok && id == host.hwnd);
            }
            std::thread::sleep(Duration::from_millis(12));
        }
        unsafe {
            let _ = DestroyWindow(test);
        }
        return None;
    }
    if mode == "visual" && has_preview {
        let (w, hg, x, y) = screen.canvas();
        let mut renderer = crate::graphics::Renderer::new(w, hg, x, y, 1.).ok()?;
        let mut ui = crate::ui::Ui::new(386., 496., 0xffb397f9);
        pip.draw(&mut ui);
        let texture = renderer
            .texture(ui, 16., &mut crate::edit::Editor::default())
            .ok()?;
        renderer.begin();
        renderer.backdrop(
            Place {
                x: 0.,
                bottom: hg as f32,
                w: w as f32,
                h: hg as f32,
                r: 0.,
                alpha: 1.,
            },
            0xff435873,
        );
        renderer.backdrop(place, 0xff0c0c10);
        renderer.composite(&texture.bmp, place, 1.).ok()?;
        renderer.finish().ok()?;
        renderer.surface.show(test, None).ok()?;
        unsafe {
            let _ = ShowWindow(test, SW_SHOWNOACTIVATE);
        }
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(22) && host.valid(true) {
            tick();
            s.poll();
            pip.poll(&s, "pip", h, Instant::now());
            pip.present(test, "pip", place, 1.);
        }
    }
    pip.hide();
    if matches!(mode, "preview" | "visual" | "inspect") {
        unsafe {
            let _ = DestroyWindow(test);
        }
        if mode == "inspect" {
            if host.valid(true) {
                println!(
                    "tag_detected={} tab_count={}",
                    browser::visible_video(host.hwnd).is_some(),
                    browser::audible_tabs(host.hwnd).len()
                );
            }
            return Some(valid);
        }
        return Some(has_preview);
    }
    if !valid || !host.valid(true) {
        return None;
    }
    let t = Instant::now();
    while unsafe { GetForegroundWindow() } != h && t.elapsed() < Duration::from_secs(6) {
        tick();
    }
    if unsafe { GetForegroundWindow() } != h || !host.valid(true) {
        println!("test window not foreground");
        return None;
    }
    let ok = browser::native_pip(host.hwnd, &expected);
    println!("native_pip={ok}");
    if ok && mode == "toggle-fast" && host.valid(true) {
        // Same action as the first click, deliberately before discovery polls again.
        let start = Instant::now();
        let exited = browser::native_pip(host.hwnd, &expected);
        let valid = host.valid(true) && browser::active_mini(host.hwnd).is_none();
        println!(
            "pip_exited={exited} same_host={valid} exit_ms={}",
            start.elapsed().as_millis()
        );
        unsafe {
            let _ = DestroyWindow(test);
        }
        return Some(exited && valid);
    }
    if ok {
        // This is the single disposable Chrome instance with our exact test
        // token. Confirm its identity again before minimizing the parent.
        if matches!(mode, "minimized" | "toggle-minimized") {
            if !host.valid(true) || !unsafe { ShowWindowAsync(h, SW_MINIMIZE) }.as_bool() {
                return None;
            }
            let start = Instant::now();
            while !unsafe { IsIconic(h) }.as_bool() && start.elapsed() < Duration::from_secs(2) {
                tick();
            }
            if !host.valid(true) || !unsafe { IsIconic(h) }.as_bool() {
                return None;
            }
            pip.hide();
            pip = Choice::default();
            pip.test_token = Some(id.clone());
            println!("test_host_minimized=true");
        }
        let start = Instant::now();
        pip.refresh();
        while start.elapsed() < Duration::from_secs(3) && host.valid(true) {
            tick();
            s.poll();
            pip.poll(&s, "pip", h, Instant::now());
            pip.present(test, "pip", place, 1.);
            if pip
                .selected()
                .is_some_and(|p| p.title() == expected && p.mini.is_some())
                && pip.live()
            {
                break;
            }
        }
        let mini = pip
            .selected()
            .is_some_and(|p| p.title() == expected && p.mini.is_some());
        println!(
            "mini_recognized={mini} mini_preview={} native_frame={} indicator={}",
            pip.live(),
            browser::active_mini(host.hwnd).is_some(),
            browser::audible_tabs(host.hwnd)
                .iter()
                .any(|(t, v)| *t == expected && *v)
        );
        if mode.starts_with("toggle") {
            if !host.valid(true) || !mini {
                return None;
            }
            let (frame, _) = browser::active_mini(host.hwnd)?;
            let wrong = format!("{id}Wrong");
            if browser::exit_pip(host.hwnd, &wrong, frame)
                || browser::exit_pip(host.hwnd, &expected, host.hwnd)
            {
                return None;
            }
            // Let the overlay auto-hide before clicking the panel again.
            let start = Instant::now();
            while start.elapsed() < Duration::from_millis(3300) {
                tick();
            }
            if !host.valid(true) {
                return None;
            }
            let start = Instant::now();
            let exited = browser::exit_pip(host.hwnd, &expected, frame);
            let elapsed = start.elapsed().as_millis();
            let valid = host.valid(true)
                && browser::active_mini(host.hwnd).is_none()
                && (mode != "toggle-minimized" || unsafe { IsIconic(h) }.as_bool());
            println!("pip_exited={exited} same_host={valid} exit_ms={elapsed}");
            pip.hide();
            unsafe {
                let _ = DestroyWindow(test);
            }
            return Some(exited && valid);
        }
        if mode == "minimized" {
            // Give the installed panel time to detect the same test player.
            let since = Instant::now();
            while since.elapsed() < Duration::from_secs(9) && host.valid(true) {
                tick();
                s.poll();
                pip.poll(&s, "pip", h, Instant::now());
                pip.present(test, "pip", place, 1.);
            }
            let stable = mini
                && pip.live()
                && host.valid(true)
                && unsafe { IsIconic(h) }.as_bool()
                && pip
                    .selected()
                    .is_some_and(|p| p.title() == expected && p.mini.is_some());
            println!("minimized_preview_stable={stable}");
            pip.hide();
            unsafe {
                let _ = DestroyWindow(test);
            }
            return Some(stable);
        }
        pip.hide();
    }
    unsafe {
        let _ = DestroyWindow(test);
    }
    Some(ok)
}
