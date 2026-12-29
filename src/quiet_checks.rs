//! Only the disposable Chrome fixture created with a unique, per-run title.
use super::*;
use crate::players::BrowserWindow;
pub fn run(host: &BrowserWindow, mode: &str) -> Option<bool> {
    let source = host.hwnd;
    let title = host.tab();
    if !title.starts_with("Orbita Test ") || !title.ends_with(" Aurora") || !host.valid(true) {
        return None;
    }
    let target = Target::passive(source)?;
    let h = target.hwnd;
    if mode.starts_with("silent-high") || mode.contains("startmin") {
        let slot = usize::from(mode.starts_with("silent-high"));
        let s = crate::shell::Screen::all().get(slot).copied()?;
        if !host.valid(true) {
            return None;
        }
        unsafe {
            SetWindowPos(
                h,
                None,
                s.left + 40,
                s.top + 45,
                (980. * s.dpi).round() as i32,
                (630. * s.dpi).round() as i32,
                SWP_NOACTIVATE | SWP_NOZORDER,
            )
        }
        .ok()?;
        // A cross-DPI move may cause Chrome to rescale its requested
        // width a second time. Test both a normal and a clipped toolbar.
        thread::sleep(Duration::from_millis(320));
        if !host.valid(true) {
            return None;
        }
        let width = (980. * s.dpi).round() as i32;
        let x = if mode == "silent-highedge" {
            s.left + s.width - width / 2
        } else {
            s.left + 40
        };
        unsafe {
            SetWindowPos(
                h,
                None,
                x,
                s.top + 45,
                width,
                (630. * s.dpi).round() as i32,
                SWP_NOACTIVATE | SWP_NOZORDER,
            )
        }
        .ok()?;
        thread::sleep(Duration::from_millis(330));
        let dpi = unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(h) };
        println!("fixture_dpi={dpi}");
    }
    let minimize = || {
        if host.valid(true) {
            unsafe {
                let _ = ShowWindowAsync(h, SW_MINIMIZE);
            }
        }
        thread::sleep(Duration::from_millis(330));
        unsafe { IsIconic(h) }.as_bool() && host.valid(true)
    };
    let cold = mode.contains("startmin");
    let mut watch = vec![source];
    if mode.contains("multistartmin") {
        let token = title
            .strip_prefix("Orbita Test ")?
            .strip_suffix(" Aurora")?;
        let expected = format!("Orbita Companion {token}");
        let peer = crate::players::windows()
            .into_iter()
            .find(|peer| peer.owner == host.owner && peer.tab() == expected && peer.valid(true))?;
        let w = HWND(peer.hwnd as _);
        if !unsafe { ShowWindowAsync(w, SW_MINIMIZE) }.as_bool() {
            return None;
        }
        watch.push(peer.hwnd);
    }
    if (cold || mode == "silent-peer") && !minimize() {
        return None;
    }
    if cold {
        if watch
            .iter()
            .any(|&v| !unsafe { IsIconic(HWND(v as _)) }.as_bool())
        {
            return None;
        }
        println!("minimized_test_hosts={}", watch.len());
        if mode.contains("delayed") {
            thread::sleep(Duration::from_secs(8));
        }
    }
    let dummy = if mode == "silent-other" {
        let mut screen = crate::shell::Screen::primary();
        screen.width = 280;
        screen.height = 78;
        screen.top += 220;
        screen.left += 310;
        screen.dpi = 1.;
        let dummy = crate::host(screen, true).ok()?;
        let test = crate::graphics::Renderer::new(280, 78, screen.left, screen.top, 1.).ok()?;
        test.begin();
        let p = crate::layout::Place {
            x: 0.,
            bottom: 78.,
            w: 280.,
            h: 78.,
            r: 16.,
            alpha: 1.,
        };
        test.backdrop(p, 0xff16151c);
        test.finish().ok()?;
        test.surface.show(dummy, None).ok()?;
        unsafe {
            let _ = ShowWindow(dummy, SW_SHOWNOACTIVATE);
        }
        let start = Instant::now();
        while unsafe { GetForegroundWindow() } != dummy && start.elapsed() < Duration::from_secs(8)
        {
            let mut msg = MSG::default();
            while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
                unsafe {
                    DispatchMessageW(&msg);
                }
            }
            thread::sleep(Duration::from_millis(15));
        }
        if unsafe { GetForegroundWindow() } != dummy {
            println!("test window not in foreground");
            return None;
        }
        Some(dummy)
    } else {
        None
    };
    let earlier = target.windows()?;
    let base = unsafe { GetForegroundWindow() };
    let t = Instant::now();
    let finished = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let end = finished.clone();
    let observer = std::thread::spawn(move || {
        let mut violation = false;
        while !end.load(std::sync::atomic::Ordering::Acquire)
            && t.elapsed() < Duration::from_secs(8)
        {
            violation |= watch.iter().any(|&v| {
                let h = HWND(v as _);
                unsafe { !IsIconic(h).as_bool() || GetForegroundWindow() == h }
            });
            thread::sleep(Duration::from_millis(2));
        }
        violation
    });
    let ok = native_pip(source, title);
    thread::sleep(Duration::from_millis(210));
    let now = unsafe { GetForegroundWindow() };
    finished.store(true, std::sync::atomic::Ordering::Release);
    let changed = observer.join().ok()?;
    let mini = active_mini(source);
    let dialog = target.windows()?.iter().any(|&w| {
        !earlier.contains(&w)
            && target.owns(w)
            && Chrome::new(&target).is_some_and(|c| c.dialog(w).is_some())
    });
    let ring = Chrome::new(&target)?.anchor().is_some_and(|b| {
        unsafe { b.CurrentHasKeyboardFocus() }
            .ok()
            .is_some_and(|v| v.as_bool())
    });
    println!(
        "opened={ok} entered={} ms={} initial_front={} focus_same={} browser_active={} popup_visible={dialog} anchor_focus={ring}",
        mini.is_some(),
        t.elapsed().as_millis(),
        base == h,
        base == now,
        now == h
    );
    let mut visible = true;
    if cold {
        println!(
            "restore_detected={changed} player_focus={}",
            mini.as_ref().is_some_and(|(v, _)| *v == now.0 as isize)
        );
        visible = mini.as_ref().is_some_and(|(v, _)| {
            let mut r = RECT::default();
            let valid = unsafe { GetWindowRect(HWND(*v as _), &mut r) }.is_ok();
            println!("pip_size={}x{}", r.right - r.left, r.bottom - r.top);
            valid
                && crate::shell::Screen::all().iter().any(|d| {
                    r.left >= d.left
                        && r.right <= d.left + d.width
                        && r.top >= d.top
                        && r.bottom <= d.top + d.height - (d.dpi * d.reserved).round() as i32
                })
        });
        println!(
            "still_minimized={} mini_on_screen={visible}",
            unsafe { IsIconic(h) }.as_bool()
        );
    }
    if !ok || !host.valid(true) {
        return Some(false);
    }
    let (frame, _) = mini?;
    if matches!(mode, "silent-min" | "silent-highmin") && !minimize() {
        return None;
    }
    if mode.ends_with("late") || mode.ends_with("min") {
        thread::sleep(Duration::from_millis(3320))
    }
    let front = unsafe { GetForegroundWindow() };
    let start = Instant::now();
    let done = exit_pip(source, title, frame);
    thread::sleep(Duration::from_millis(130));
    let after = unsafe { GetForegroundWindow() };
    let minimized = unsafe { IsIconic(h) }.as_bool();
    let clean = active_mini(source).is_none();
    println!(
        "exit={done} gone={clean} ms={} focus_same={} front_before_exit={} front_browser={} minimized={minimized}",
        start.elapsed().as_millis(),
        front == after,
        front == h,
        after == h
    );
    if let Some(d) = dummy {
        unsafe {
            let _ = DestroyWindow(d);
        }
    }
    Some(
        done && clean
            && host.valid(true)
            && (!cold || (base == now && front == after && minimized && !changed && visible))
            && !ring
            && !dialog
            && (!matches!(mode, "silent-min" | "silent-highmin" | "silent-peer") || minimized)
            && (base == h || now != h)
            && (front == h || after != h),
    )
}
