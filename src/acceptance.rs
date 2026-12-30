//! Optional acceptance test. Only own throwaway fixture windows, never the active desktop.
mod dock;
use crate::{
    bar::Bar,
    displays::Displays,
    host,
    layout::{APPS, CONTROL},
    message,
    shell::{Screen, pid},
};
use dock::{dock_shelf, local_video};
use std::{
    fs,
    io::Write,
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::*,
        System::{Com::*, LibraryLoader::GetModuleHandleW, Threading::*},
        UI::WindowsAndMessaging::*,
    },
    core::{BOOL, HSTRING, PCWSTR, PWSTR, w},
};
#[link(name = "user32")]
unsafe extern "system" {
    fn CreateDesktopW(
        name: PCWSTR,
        device: PCWSTR,
        mode: usize,
        flags: u32,
        access: u32,
        attr: usize,
    ) -> isize;
    fn CloseDesktop(desktop: isize) -> BOOL;
}
fn log(s: &str) {
    if let Ok(mut f) = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open("acceptance.txt")
    {
        let _ = writeln!(f, "{s}");
    }
}
fn child(desktop: &str, which: &str) -> PROCESS_INFORMATION {
    let exe = std::env::current_exe().unwrap();
    in_desktop(desktop, &exe, &format!("--check-ui {which} {desktop}"))
}
fn in_desktop(desktop: &str, exe: &std::path::Path, args: &str) -> PROCESS_INFORMATION {
    let mut command: Vec<u16> = format!("\"{}\" {args}", exe.display())
        .encode_utf16()
        .chain([0])
        .collect();
    let mut desk: Vec<u16> = desktop.encode_utf16().chain([0]).collect();
    let startup = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        lpDesktop: PWSTR(desk.as_mut_ptr()),
        ..Default::default()
    };
    let mut pi = PROCESS_INFORMATION::default();
    unsafe {
        CreateProcessW(
            &HSTRING::from(exe.to_string_lossy().as_ref()),
            Some(PWSTR(command.as_mut_ptr())),
            None,
            None,
            false,
            CREATE_NO_WINDOW,
            None,
            PCWSTR::null(),
            &startup,
            &mut pi,
        )
        .unwrap();
        let _ = CloseHandle(pi.hThread);
    }
    pi
}
fn finish(p: PROCESS_INFORMATION) {
    unsafe {
        assert_eq!(WaitForSingleObject(p.hProcess, 25000), WAIT_OBJECT_0);
        let mut code = 0;
        GetExitCodeProcess(p.hProcess, &raw mut code).unwrap();
        let _ = CloseHandle(p.hProcess);
        assert_eq!(code, 0);
    }
}
// Run the project's local Chrome fixtures where they cannot change the
// user's foreground app, media tab, taskbar or pointer. Test binaries only.
#[cfg(test)]
#[test]
#[ignore = "requires Node, Chrome and an external test driver in LUNOKRAY_BROWSER_FIXTURE"]
fn isolated_browser() {
    use std::{env, path::PathBuf};
    let js = PathBuf::from(env::var_os("LUNOKRAY_BROWSER_FIXTURE").unwrap());
    let node = PathBuf::from(env::var_os("LUNOKRAY_NODE").unwrap());
    assert!(js.is_absolute() && js.is_file() && node.is_absolute() && node.is_file());
    assert_eq!(node.file_name().unwrap(), "node.exe");
    let desktop = format!("OrbitaTestCards{}", std::process::id());
    let desk = unsafe {
        CreateDesktopW(
            PCWSTR(HSTRING::from(&desktop).as_ptr()),
            PCWSTR::null(),
            0,
            0,
            0x10000000,
            0,
        )
    };
    assert_ne!(desk, 0);
    let this = env::current_exe().unwrap();
    let p = in_desktop(
        &desktop,
        &node,
        &format!("\"{}\" \"{}\"", js.display(), this.display()),
    );
    let mut code = 1;
    unsafe {
        let signal = WaitForSingleObject(p.hProcess, 155_000);
        let got = GetExitCodeProcess(p.hProcess, &raw mut code);
        let _ = CloseHandle(p.hProcess);
        let _ = CloseDesktop(desk);
        assert_eq!(signal, WAIT_OBJECT_0);
        got.unwrap();
    }
    assert_eq!(code, 0);
}
const A: PCWSTR = w!("Лунокрай · Тест A");
const B: PCWSTR = w!("Лунокрай · Тест Б");
const CLASS: PCWSTR = w!("Orbita.Video.Frame");
unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_INPUTLANGCHANGEREQUEST {
        // Verify the actual OS delivery on the isolated desktop, without
        // asking Windows to activate anything in the user's session.
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            GetKeyboardLayout, GetKeyboardLayoutList, HKL,
        };
        unsafe {
            let count = GetKeyboardLayoutList(None);
            let mut list = vec![HKL::default(); count.clamp(0, 512) as usize];
            if count > 1
                && GetKeyboardLayoutList(Some(&mut list)) > 1
                && list
                    .iter()
                    .any(|key| key.0 as isize == l.0 && *key != GetKeyboardLayout(0))
            {
                let _ = fs::write("fixture-input-ok", b"received");
            }
        }
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(h, msg, w, l) }
}
fn fixture() {
    unsafe {
        let instance = HINSTANCE(GetModuleHandleW(None).unwrap().0);
        let cls = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: CLASS,
            ..Default::default()
        };
        assert_ne!(RegisterClassW(&cls), 0);
        let create = |title| {
            CreateWindowExW(
                WS_EX_APPWINDOW,
                CLASS,
                title,
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                100,
                100,
                360,
                240,
                None,
                None,
                Some(instance),
                None,
            )
            .unwrap()
        };
        let a = create(A);
        let b = create(B);
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(17)
            && (IsWindow(Some(a)).as_bool() || IsWindow(Some(b)).as_bool())
        {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            dispatch_for(Duration::from_millis(6));
        }
    }
}
fn settle(bar: &mut Bar) {
    let now = Instant::now();
    bar.render(now).unwrap();
    bar.motion.since = now - Duration::from_millis(310);
    bar.render(Instant::now()).unwrap();
}
fn center(
    layer: &crate::graphics::Layer,
    p: crate::layout::Place,
    dpi: f32,
    hit: &crate::ui::Hit,
) -> (i32, i32) {
    let r = hit.rect;
    let x = p.x + (layer.pad + r.x + r.w / 2.) * p.w / (layer.ui.width + layer.pad * 2.);
    let y = p.rect().y + (layer.pad + r.y + r.h / 2.) * p.h / (layer.ui.height + layer.pad * 2.);
    ((x * dpi).round() as i32, (y * dpi).round() as i32)
}
fn coords(bar: &Bar, slot: usize, id: &str) -> (i32, i32) {
    let (layer, place) = if let Some((l, p)) = &bar.menu
        && l.ui.hits.iter().any(|h| h.id == id)
    {
        (
            l,
            if bar.centered() {
                bar.center.last.unwrap_or(*p)
            } else {
                *p
            },
        )
    } else {
        (bar.layers[slot].as_ref().unwrap(), bar.shown[slot])
    };
    let hit = layer
        .ui
        .hits
        .iter()
        .find(|h| h.id == id)
        .unwrap_or_else(|| panic!("no hit for {id}"));
    let dpi = bar.screen.dpi;
    let (x, y) = center(layer, place, dpi, hit);
    assert_eq!(bar.target(x as f32 / dpi, y as f32 / dpi).unwrap().id, id);
    (x, y)
}
fn point(bar: &Bar) -> Option<(i32, i32)> {
    let l = bar.layers[APPS].as_ref()?;
    let key = l.ui.hits.iter().find(|h| h.tip == "Видео · Лунокрай")?;
    Some(coords(bar, APPS, &key.id))
}
fn click(bar: &mut Bar, right: bool) {
    let (x, y) = point(bar).expect("fixture hit");
    for m in [
        WM_MOUSEMOVE,
        if right {
            WM_RBUTTONDOWN
        } else {
            WM_LBUTTONDOWN
        },
        if right { WM_RBUTTONUP } else { WM_LBUTTONUP },
    ] {
        let msg = MSG {
            hwnd: bar.hwnd,
            message: m,
            lParam: LPARAM((x | (y << 16)) as isize),
            ..Default::default()
        };
        assert!(message(bar, &msg));
        bar.render(Instant::now()).unwrap();
    }
    settle(bar);
}
/// Only called on our private test desktop. Keep the safe-mode guards on
/// ordinary actions, but give the transition the real icon bounds for the
/// two fixture windows, exactly as mouse_up does in the desktop host.
fn fixture_dock_click(bar: &mut Bar) {
    assert!(bar.safe && bar.review && bar.guard.is_none() && bar.keys.is_none());
    assert!(crate::shell::tray().is_none());
    let (x, y) = point(bar).expect("fixture icon");
    let scale = bar.screen.dpi;
    let hit = bar
        .target(x as f32 / scale, y as f32 / scale)
        .expect("fixture bounds");
    assert!(hit.id.starts_with("a:t:"));
    bar.apps.window_fx.anchor(
        bar.hwnd,
        bar.screen,
        hit.bounds,
        bar.cfg.calm,
        bar.cfg.sizes,
    );
    click(bar, false);
}
fn exercise_frames(bar: &mut Bar, finish: bool) -> usize {
    let now = Instant::now();
    let mut active = 0;
    for ms in [0, 8, 16, 24, 32] {
        bar.apps
            .window_fx
            .tick(now + Duration::from_millis(ms), true);
        active += usize::from(bar.apps.window_fx.running());
    }
    if finish {
        bar.apps
            .window_fx
            .tick(now + Duration::from_millis(310), true);
        assert!(!bar.apps.window_fx.running());
    }
    active
}
fn wait_iconic(h: HWND, yes: bool) {
    let t = Instant::now();
    while unsafe { IsIconic(h) }.as_bool() != yes && t.elapsed() < Duration::from_millis(900) {
        dispatch_for(Duration::from_millis(7));
    }
    assert_eq!(unsafe { IsIconic(h) }.as_bool(), yes);
}
fn bring(bar: &mut Bar, h: HWND) -> bool {
    unsafe {
        let _ = SetForegroundWindow(h);
        dispatch_for(Duration::from_millis(45));
        let active = GetForegroundWindow();
        if active != h {
            // Noninteractive desktops may have a null foreground. Supply the remembered owner.
            assert!(active.is_invalid() || active == bar.hwnd);
            bar.external = h;
        }
        active == h
    }
}
// Hover the test group, cross the transparent gap and click individual
// window controls. The isolated desktop contains only fixture-owned windows.
fn group_hover(bar: &mut Bar, how_many: usize) {
    bar.leave();
    bar.hide_peek();
    bar.peek_suppress.clear();
    bar.toast = None;
    let (a, b) = point(bar).unwrap();
    let x = a as f32 / bar.screen.dpi;
    let y = b as f32 / bar.screen.dpi;
    let start = Instant::now();
    bar.mouse_move(x, y);
    bar.tick_peek(start + Duration::from_millis(100));
    assert!(bar.peek.is_none());
    bar.hover_at = start - Duration::from_millis(340);
    bar.tick_peek(start);
    settle(bar);
    bar.tick_peek(start + Duration::from_millis(175));
    settle(bar);
    let p = bar.peek.as_ref().expect("task switcher on hover");
    assert_eq!(p.group.windows.len(), how_many);
    assert_eq!(p.shown(), how_many);
    log(&format!(
        "Hover: {} windows, {} compositor thumbnails.",
        p.shown(),
        p.live()
    ));
    bar.leave();
    bar.tick_peek(start + Duration::from_millis(204));
    assert!(bar.peek.is_some());
    let place = bar.peek.as_ref().unwrap().place;
    bar.mouse_move(place.x + 32., place.bottom - 25.);
    bar.tick_peek(start + Duration::from_millis(550));
    assert!(bar.peek.is_some());
}
fn thumbnail_button(bar: &mut Bar, h: HWND, name: &str) {
    let p = bar.peek.as_ref().unwrap();
    let id = format!("win:{name}:{}:{}", h.0 as isize, pid(h));
    let b = p
        .layer
        .as_ref()
        .unwrap()
        .ui
        .hits
        .iter()
        .find(|t| t.id == id)
        .unwrap()
        .rect;
    let x = p.place.x + b.x + b.w / 2.;
    let y = p.place.rect().y + b.y + b.h / 2.;
    assert_eq!(bar.target(x, y).unwrap().id, id);
    bar.mouse_move(x, y);
    bar.mouse_down(x, y, 0);
    bar.mouse_up(x, y, 0);
    dispatch_for(Duration::from_millis(140));
    settle(bar);
}
fn window_menu_click(bar: &mut Bar, target: HWND, title: &str) {
    let popup = bar.peek.as_ref().unwrap();
    let id = format!("win:activate:{}:{}", target.0 as isize, pid(target));
    let rect = popup
        .layer
        .as_ref()
        .unwrap()
        .ui
        .hits
        .iter()
        .find(|h| h.id == id)
        .unwrap()
        .rect;
    let x = popup.place.x + rect.x + rect.w / 2.;
    let y = popup.place.rect().y + rect.y + rect.h / 2.;
    assert_eq!(bar.target(x, y).unwrap().id, id);
    bar.mouse_move(x, y);
    bar.mouse_down(x, y, 1);
    bar.mouse_up(x, y, 1);
    settle(bar);
    assert_eq!(bar.page, "appmenu");
    assert!(bar.peek.is_none());
    let (menu, p) = bar.menu.as_ref().unwrap();
    let label = menu
        .ui
        .ops
        .iter()
        .find_map(|op| match op {
            crate::ui::Draw::Text(r, s, ..) if s == title => Some(*r),
            _ => None,
        })
        .expect("missing window command");
    let row = menu
        .ui
        .hits
        .iter()
        .find(|h| h.id.starts_with("a:m:") && h.rect.contains(label.x + 4., label.y + label.h / 2.))
        .unwrap();
    let (x, y) = center(menu, *p, 1., row);
    let (x, y) = (x as f32, y as f32);
    assert_eq!(bar.target(x, y).unwrap().id, row.id);
    bar.motion.since = Instant::now() - Duration::from_secs(2);
    bar.mouse_move(x, y);
    bar.mouse_down(x, y, 0);
    bar.mouse_up(x, y, 0);
    dispatch_for(Duration::from_millis(180));
    settle(bar);
    assert!(bar.page.is_empty());
}
fn check_large_hover(bar: &mut Bar, targets: &[HWND]) {
    assert!(bar.safe && bar.review);
    let status = |h: HWND| unsafe {
        let mut r = RECT::default();
        GetWindowRect(h, &mut r).unwrap();
        (r, IsIconic(h).as_bool(), IsZoomed(h).as_bool(), pid(h))
    };
    let states = targets.iter().copied().map(status).collect::<Vec<_>>();
    let fg = unsafe { GetForegroundWindow() };
    let mut time = Instant::now() + Duration::from_secs(2);
    for &h in targets {
        let p = bar.peek.as_ref().unwrap();
        let id = format!("win:activate:{}:{}", h.0 as isize, pid(h));
        let rect = p
            .layer
            .as_ref()
            .unwrap()
            .ui
            .hits
            .iter()
            .find(|t| t.id == id)
            .unwrap()
            .rect;
        let x = p.place.x + rect.x + rect.w / 2.;
        let y = p.place.rect().y + rect.y + rect.h / 2.;
        bar.mouse_move(x + 18., y);
        bar.tick_peek(time);
        assert!(bar.peek.as_ref().is_some_and(|p| !p.large_visible()));
        bar.mouse_move(x, y);
        time += Duration::from_millis(290);
        bar.tick_peek(time);
        bar.tick_peek(time + Duration::from_millis(330));
        assert!(bar.peek.as_ref().is_some_and(|p| !p.large_visible()));
        for ms in [390, 430, 480, 550] {
            bar.tick_peek(time + Duration::from_millis(ms));
            dispatch_for(Duration::from_millis(16));
        }
        let p = bar.peek.as_ref().unwrap();
        let shown = p.large_visible();
        let (_, min, max, _) = status(h);
        log(&format!(
            "Full-size dwell preview shown={shown} minimized={min} maximized={max} without resize or focus change."
        ));
        if p.live() > 0 && !min {
            assert!(shown, "DWM preview should be shown for the fixture");
        }
        assert_eq!(unsafe { GetForegroundWindow() }, fg);
        assert_eq!(
            states,
            targets.iter().copied().map(status).collect::<Vec<_>>()
        );
        // Moving onto an action must clear the full-size overlay without
        // requiring a click. Lingering there must leave the window alone.
        let close = format!("win:close:{}:{}", h.0 as isize, pid(h));
        let button = p
            .layer
            .as_ref()
            .unwrap()
            .ui
            .hits
            .iter()
            .find(|t| t.id == close)
            .unwrap()
            .rect;
        let x = p.place.x + button.x + button.w / 2.;
        let y = p.place.rect().y + button.y + button.h / 2.;
        bar.mouse_move(x, y);
        assert_eq!(bar.hover, close);
        assert!(bar.peek.as_ref().is_some_and(|p| !p.large_visible()));
        time += Duration::from_secs(1);
        bar.tick_peek(time);
        assert!(bar.peek.as_ref().is_some_and(|p| !p.large_visible()));
        assert_eq!(unsafe { GetForegroundWindow() }, fg);
        assert_eq!(
            states,
            targets.iter().copied().map(status).collect::<Vec<_>>()
        );
    }
    log("Hover over close control cancels preview and preserves the source.");
    bar.leave();
    assert!(bar.peek.as_ref().is_some_and(|p| !p.large_visible()));
    bar.tick_peek(time + Duration::from_secs(1));
    assert!(bar.peek.is_none());
}
fn check_group(bar: &mut Bar, a: HWND, b: HWND) {
    group_hover(bar, 2);
    bar.leave();
    bar.tick_peek(Instant::now() + Duration::from_millis(1500));
    assert!(bar.peek.is_none());
    group_hover(bar, 2);
    check_large_hover(bar, &[a, b]);
    group_hover(bar, 2);
    thumbnail_button(bar, a, "min");
    wait_iconic(a, true);
    wait_iconic(b, false);
    group_hover(bar, 2);
    check_large_hover(bar, &[a]);
    group_hover(bar, 2);
    thumbnail_button(bar, a, "activate");
    wait_iconic(a, false);
    group_hover(bar, 2);
    window_menu_click(bar, b, "Свернуть");
    wait_iconic(b, true);
    wait_iconic(a, false);
    group_hover(bar, 2);
    window_menu_click(bar, b, "Восстановить");
    wait_iconic(b, false);
    wait_iconic(a, false);
    log("Thumbnail right-click minimized and restored the selected window only.");
    group_hover(bar, 2);
    thumbnail_button(bar, b, "max");
    assert!(unsafe { IsZoomed(b) }.as_bool());
    assert!(!unsafe { IsZoomed(a) }.as_bool());
    group_hover(bar, 2);
    check_large_hover(bar, &[b]);
    group_hover(bar, 2);
    thumbnail_button(bar, b, "restore");
    assert!(!unsafe { IsZoomed(b) }.as_bool());
    group_hover(bar, 2);
    thumbnail_button(bar, b, "close");
    assert!(!unsafe { IsWindow(Some(b)) }.as_bool());
    assert!(unsafe { IsWindow(Some(a)) }.as_bool());
    group_hover(bar, 1);
    check_large_hover(bar, &[a]);
    group_hover(bar, 1);
    thumbnail_button(bar, a, "close");
    assert!(!unsafe { IsWindow(Some(a)) }.as_bool());
    log("Hover, transfer, leave, minimize, activate, maximize, restore, close, recount passed.");
}
// Messages enter the same monitor dispatcher as the interactive panel.
// They never leave the private desktop or move the system cursor.
fn route_point(
    displays: &mut Displays,
    bar: &mut Bar,
    hwnd: HWND,
    message: u32,
    (x, y): (i32, i32),
) {
    assert_eq!(pid(hwnd), std::process::id());
    assert!(x >= 0 && y >= 0 && x <= i16::MAX as i32 && y <= i16::MAX as i32);
    let msg = MSG {
        hwnd,
        message,
        lParam: LPARAM((x | (y << 16)) as isize),
        ..Default::default()
    };
    assert!(displays.route(bar, &msg).unwrap());
    assert_eq!(bar.hwnd, hwnd);
    assert_eq!(bar.primary_hwnd.0 as isize, bar.displays[0].0);
}
fn route_click(displays: &mut Displays, bar: &mut Bar, point: (i32, i32)) {
    for msg in [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP] {
        route_point(displays, bar, bar.hwnd, msg, point);
    }
    assert!(bar.press.is_none());
    displays.refresh(bar, Instant::now()).unwrap();
    settle(bar);
}
fn cross(displays: &mut Displays, bar: &mut Bar, slot: usize) {
    let (raw, screen) = bar.displays[slot];
    let h = HWND(raw as _);
    assert!(bar.page.is_empty() && bar.hwnd != h);
    let mut model = bar.geometry();
    model.screen = screen.logical();
    model.reserve = screen.reserved;
    let p = model.row()[APPS].aligned(screen.dpi);
    let layer = bar.layers[APPS].as_ref().unwrap();
    let launcher = layer.ui.hits.iter().find(|h| h.id == "s:launcher").unwrap();
    let xy = center(layer, p, screen.dpi, launcher);
    let old = bar.hwnd;
    let began = Instant::now();
    route_point(displays, bar, h, WM_MOUSEMOVE, xy);
    let routed = began.elapsed().as_micros();
    // A delayed leave from the old host must not erase the new hover.
    let leave = MSG {
        hwnd: old,
        message: windows::Win32::UI::Controls::WM_MOUSELEAVE,
        ..Default::default()
    };
    assert!(!displays.route(bar, &leave).unwrap());
    assert_eq!(bar.screen, screen);
    assert_eq!(bar.hover, "s:launcher");
    assert!(bar.peek.is_none() && bar.menu.is_none());
    displays.refresh(bar, Instant::now()).unwrap();
    bar.render(Instant::now()).unwrap();
    let first = began.elapsed().as_micros();
    settle(bar);
    assert_eq!(coords(bar, APPS, "s:launcher"), xy);
    let mut r = RECT::default();
    unsafe {
        GetWindowRect(h, &mut r).unwrap();
    }
    assert_eq!(
        (r.right - r.left, r.bottom - r.top, r.left, r.top),
        screen.canvas()
    );
    assert_eq!(bar.renderer.surface.dpi, screen.dpi);
    assert_eq!(
        unsafe { SendMessageW(h, WM_MOUSEACTIVATE, None, None) }.0,
        MA_NOACTIVATE as isize
    );
    log(&format!(
        "Pointer on monitor {slot}, {}x{}, dpi={}, hit confirmed, correct host bounds. route={routed}us frame={first}us",
        screen.width, screen.height, screen.dpi
    ));
}
/// Exercise real Win32 geometry and actual layered surfaces on the private
/// desktop only. The game has no caption, resize frame or exclusive mode.
fn borderless(displays: &mut Displays, bar: &mut Bar, secondary: HWND) {
    assert!(bar.safe && bar.review && bar.guard.is_none() && bar.keys.is_none());
    assert!(crate::shell::tray().is_none() && bar.page.is_empty());
    let screens = [bar.screen, bar.displays[1].1];
    let h = unsafe {
        let instance = HINSTANCE(GetModuleHandleW(None).unwrap().0);
        let class = w!("Orbita.Test.BorderlessGame.24");
        let cls = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: class,
            ..Default::default()
        };
        assert_ne!(RegisterClassW(&cls), 0);
        CreateWindowExW(
            WS_EX_APPWINDOW,
            class,
            w!("Borderless fixture"),
            WS_POPUP,
            0,
            0,
            640,
            360,
            None,
            None,
            Some(instance),
            None,
        )
        .unwrap()
    };
    let config = bar.cfg.clone();
    let launcher = coords(bar, APPS, "s:launcher");
    bar.cfg.hide_in_games = true;
    bar.cfg.auto_hide = false;
    // Render transparent pixels as on the real desktop, without starting
    // hotkeys, system tray management, polling or any shell operations.
    bar.safe = false;
    bar.review = false;
    bar.repaint();
    let mut now = Instant::now();
    for (slot, full, enabled) in [
        (0, true, true),
        (1, true, true),
        (1, false, true),
        (0, true, false),
        (0, true, true),
        (0, false, true),
    ] {
        let s = screens[slot];
        let height = if full {
            s.height
        } else {
            s.height - (48. * s.dpi) as i32
        };
        bar.cfg.hide_in_games = enabled;
        unsafe {
            SetWindowPos(
                h,
                Some(HWND_TOP),
                s.left,
                s.top,
                s.width,
                height,
                SWP_SHOWWINDOW | SWP_NOACTIVATE,
            )
            .unwrap();
        }
        assert_eq!(s.covered_fullscreen(), full);
        assert!(!screens[1 - slot].covered_fullscreen());
        now += Duration::from_millis(250);
        bar.update_visibility(now);
        displays.refresh(bar, now).unwrap();
        bar.render(now).unwrap();
        let visible = !(slot == 0 && full && enabled);
        assert_eq!(bar.visible, visible);
        assert!(unsafe { IsWindowVisible(bar.hwnd) }.as_bool());
        let painted = bar
            .renderer
            .surface
            .pixels()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[3] != 0);
        assert_eq!(painted, visible);
        let (x, y) = launcher;
        assert_eq!(
            bar.target(x as f32 / bar.screen.dpi, y as f32 / bar.screen.dpi)
                .is_some(),
            visible
        );
        if !visible {
            let (_, _, left, top) = bar.screen.canvas();
            let found = unsafe {
                WindowFromPoint(POINT {
                    x: left + x,
                    y: top + y,
                })
            };
            assert_eq!(found, h, "the game must get the physical mouse hit");
        }
        displays.check_surface(secondary, !(slot == 1 && full && enabled));
        log(&format!(
            "Borderless monitor={slot} full={full} active={enabled} pixels and mouse targets OK"
        ));
    }
    unsafe {
        DestroyWindow(h).unwrap();
    }
    bar.cfg = config;
    bar.safe = true;
    bar.review = true;
    bar.visibility = Default::default();
    bar.repaint();
    settle(bar);
}
/// Send the system command that Windows normally generates for Alt+F4.
/// It must dismiss only the active menu on either panel, without shutdown.
fn close_menu(displays: &mut Displays, bar: &mut Bar) {
    assert!(bar.safe && bar.review && bar.page.is_empty());
    assert_eq!(pid(bar.hwnd), std::process::id());
    bar.switch("launcher");
    settle(bar);
    assert_eq!(bar.page, "launcher");
    let mut msg = MSG::default();
    unsafe {
        SendMessageW(
            bar.hwnd,
            WM_SYSCOMMAND,
            Some(WPARAM(SC_CLOSE as usize)),
            None,
        );
        assert!(
            PeekMessageW(
                &mut msg,
                Some(bar.hwnd),
                crate::CLOSE_MENU,
                crate::CLOSE_MENU,
                PM_REMOVE,
            )
            .as_bool()
        );
    }
    assert!(displays.route(bar, &msg).unwrap());
    assert!(bar.page.is_empty() && bar.running);
    assert!(!crate::END.load(std::sync::atomic::Ordering::Relaxed));
    settle(bar);
    log("SC_CLOSE dismissed the active launcher and retained the panel.");
}

/// Reproduce a transient layout change that finishes with exactly the
/// original monitor list. Only the fixture's secondary HWND is disturbed.
fn recover_bounds(displays: &mut Displays, bar: &mut Bar, h: HWND) {
    assert!(bar.safe && bar.review && crate::shell::tray().is_none());
    assert_eq!(pid(h), std::process::id());
    assert_eq!(crate::shell::class(h), "Orbita.Rust.Screen.2");
    let hosts = bar.displays.clone();
    let (w, height, x, y) = hosts[1].1.canvas();
    let mut r = RECT::default();
    for hide in [false, true] {
        unsafe {
            if hide {
                let _ = ShowWindow(h, SW_HIDE);
                assert!(!IsWindowVisible(h).as_bool());
            } else {
                SetWindowPos(
                    h,
                    None,
                    x + 31,
                    y + 23,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE,
                )
                .unwrap();
                GetWindowRect(h, &mut r).unwrap();
                assert_ne!((r.left, r.top), (x, y));
            }
        }
        let foreground = unsafe { GetForegroundWindow() };
        displays.topology(bar, Instant::now(), true).unwrap();
        assert_eq!(bar.displays, hosts);
        unsafe {
            assert_eq!(GetForegroundWindow(), foreground);
            assert!(IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool());
            GetWindowRect(h, &mut r).unwrap();
        }
        assert_eq!(
            (r.left, r.top, r.right - x, r.bottom - y),
            (x, y, w, height)
        );
    }
    log("Moved and hidden secondary host restored in place without taking focus.");
}

/// Render a delayed first Win frame without invoking a real keyboard hook.
/// No guard, native taskbar, input injection or app polling is involved.
fn hidden_win(bar: &mut Bar) {
    assert!(bar.safe && bar.review && bar.guard.is_none() && bar.keys.is_none());
    assert!(crate::shell::tray().is_none() && bar.page.is_empty());
    let saved = bar.cfg.clone();
    bar.cfg.auto_hide = true;
    bar.cfg.motion = true;
    bar.review = false;
    bar.leave();
    bar.visibility = Default::default();
    bar.visibility.set(Instant::now(), false, false);
    bar.visible = false;
    bar.repaint();
    settle(bar);
    let collapsed = bar.shown;
    let mut offset = bar.visibility.presented;
    assert!(offset > 0.);
    bar.hotkey(0);
    assert_eq!(bar.page, "launcher");
    // Run only the visibility and rendering code in the live drawing mode.
    bar.safe = false;
    let start = Instant::now() + Duration::from_millis(260);
    bar.update_visibility(start);
    bar.render(start).unwrap();
    assert_eq!(bar.visibility.presented, offset);
    assert_eq!(bar.shown, collapsed);
    assert!(bar.renderer.surface.pixels().iter().all(|v| *v == 0));
    for ms in [16, 48, 96, 128, 160, 260] {
        let now = start + Duration::from_millis(ms);
        bar.update_visibility(now);
        bar.render(now).unwrap();
        assert!(bar.visibility.presented <= offset);
        offset = bar.visibility.presented;
        if ms == 48 {
            assert!(offset > 0. && offset < crate::layout::HEIGHT + 14.);
        }
    }
    assert_eq!(offset, 0.);
    if bar.cfg.arrangement.centered {
        assert_eq!(bar.shown, collapsed);
        let popup = bar.center.last.expect("floating launcher");
        assert!(popup.h > collapsed[APPS].h && popup.alpha > 0.95);
        assert!(popup.bottom < collapsed[APPS].rect().y);
        let _ = coords(bar, APPS, "a:esc");
    } else {
        assert!(bar.shown[APPS].h > collapsed[APPS].h);
    }
    // Simulate closing over a fullscreen game, then pressing Win again.
    bar.safe = true;
    bar.close(false);
    bar.safe = false;
    bar.visibility.fullscreen = true;
    bar.visibility.set(start, false, false);
    bar.visible = false;
    for ms in [270, 570] {
        bar.render(start + Duration::from_millis(ms)).unwrap();
        assert_eq!(bar.shown, bar.motion.to);
        assert_eq!(bar.shown[APPS].h, collapsed[APPS].h);
        assert!(bar.visibility.blank && bar.old.iter().all(Option::is_none));
    }
    bar.safe = true;
    bar.hotkey(0);
    bar.render(Instant::now()).unwrap();
    assert_eq!(bar.shown[APPS].h, collapsed[APPS].h);
    assert_eq!(bar.visibility.presented, 0.);
    settle(bar);
    bar.close(false);
    bar.review = true;
    bar.cfg = saved;
    bar.visibility = Default::default();
    bar.repaint();
    settle(bar);
    log("Win retained the first hidden frame and reopened from the correct fullscreen bounds.");
}

fn monitor_filters(bar: &mut Bar, displays: &mut Displays, a: HWND, b: HWND) {
    use crate::dock::Scope;
    assert!(bar.safe && bar.review && crate::shell::tray().is_none());
    assert_eq!(unsafe { FindWindowW(CLASS, A) }.unwrap(), a);
    assert_eq!(unsafe { FindWindowW(CLASS, B) }.unwrap(), b);
    let original = bar.cfg.dock.scope;
    let primary = bar.primary_hwnd;
    let (other, second) = bar.displays[1];
    let secondary = HWND(other as _);
    let first = bar.displays[0].1;
    let moved = |h: HWND, x, y| unsafe {
        SetWindowPos(
            h,
            None,
            x,
            y,
            0,
            0,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSIZE,
        )
        .unwrap();
    };
    let mut before_a = RECT::default();
    let mut before_b = RECT::default();
    unsafe {
        GetWindowRect(a, &mut before_a).unwrap();
        GetWindowRect(b, &mut before_b).unwrap();
    }
    moved(a, first.left + 36, first.top + 36);
    moved(b, second.left + 36, second.top + 36);
    let mut elapsed = Instant::now();
    for (mode, number_on_primary) in [(Scope::Local, 1), (Scope::Primary, 2), (Scope::All, 2)] {
        bar.cfg.dock.scope = mode;
        elapsed += Duration::from_secs(1);
        bar.sync_monitor_apps(elapsed);
        displays.refresh(bar, elapsed).unwrap();
        settle(bar);
        for (host, n, single) in [
            (primary, number_on_primary, a),
            (secondary, if mode == Scope::All { 2 } else { 1 }, b),
        ] {
            displays.select(bar, host).unwrap();
            assert_eq!(bar.hwnd, host);
            group_hover(bar, n);
            if n == 1 {
                assert_eq!(
                    bar.peek.as_ref().unwrap().group.windows[0].handle,
                    single.0 as isize
                );
            }
            bar.leave();
            bar.hide_peek();
            settle(bar);
        }
        displays.select(bar, primary).unwrap();
        if mode == Scope::Local {
            // Same HWND and title, different monitor. No task-list update.
            moved(b, first.left + 70, first.top + 72);
            elapsed += Duration::from_secs(1);
            bar.sync_monitor_apps(elapsed);
            displays.refresh(bar, elapsed).unwrap();
            settle(bar);
            group_hover(bar, 2);
            bar.leave();
            bar.hide_peek();
            settle(bar);
            moved(b, second.left + 36, second.top + 36);
        }
    }
    moved(a, before_a.left, before_a.top);
    moved(b, before_b.left, before_b.top);
    bar.cfg.dock.scope = original;
    bar.sync_monitor_apps(elapsed + Duration::from_secs(1));
    bar.leave();
    bar.hide_peek();
    settle(bar);
    log(
        "Dock device filters: local, primary plus local, all. Two thumbnails, handoffs and a live move verified.",
    );
}

fn multi_display(bar: &mut Bar, a: HWND, b: HWND) {
    assert!(bar.safe && bar.review && bar.guard.is_none() && bar.keys.is_none());
    assert!(crate::shell::tray().is_none());
    close_menu(&mut Displays::default(), bar);
    let prior = bar.cfg.arrangement.centered;
    for centered in [false, true] {
        bar.cfg.arrangement.centered = centered;
        hidden_win(bar);
    }
    bar.cfg.arrangement.centered = prior;
    let screens = Screen::all();
    if screens.len() < 2 {
        log("A single display is available. Additional monitor test skipped.");
        return;
    }
    let primary = bar.primary_hwnd;
    let mut displays = Displays::default();
    displays.topology(bar, Instant::now(), true).unwrap();
    assert_eq!(bar.displays.len(), screens.len());
    assert_eq!(bar.displays[0], (primary.0 as isize, screens[0]));
    let secondary = HWND(bar.displays[1].0 as _);
    assert_eq!(crate::shell::class(secondary), "Orbita.Rust.Screen.2");
    let main_launch = coords(bar, APPS, "s:launcher");
    recover_bounds(&mut displays, bar, secondary);
    borderless(&mut displays, bar, secondary);
    dock_shelf(bar, &mut displays);
    monitor_filters(bar, &mut displays, a, b);
    cross(&mut displays, bar, 1);
    close_menu(&mut displays, bar);
    let known = bar.displays.clone();
    displays.topology(bar, Instant::now(), true).unwrap();
    assert_eq!(known, bar.displays);
    assert_eq!(bar.hwnd, secondary);
    for (slot, button, page, exit) in [
        (APPS, "s:launcher", "launcher", "a:esc"),
        (CONTROL, "s:speaker", "outputs", "s:close"),
        (APPS, "s:windows", "windows", "a:esc"),
        (CONTROL, "s:tray", "tray", "s:close"),
    ] {
        if bar.cfg.islands && button == "s:tray" {
            let at = coords(bar, CONTROL, "s:controls");
            route_click(&mut displays, bar, at);
            assert_eq!(bar.page, "controls");
        }
        let source = match button {
            "s:speaker" => crate::layout::SOUND,
            "s:tray" if !bar.cfg.islands => crate::layout::TRAY,
            _ => slot,
        };
        let at = coords(bar, source, button);
        route_click(&mut displays, bar, at);
        assert_eq!(bar.page, page);
        assert_eq!(bar.hwnd, secondary);
        let back = coords(bar, slot, exit);
        route_click(&mut displays, bar, back);
        assert!(bar.page.is_empty());
        log(&format!(
            "Secondary monitor: {page} opened and closed through routed mouse events."
        ));
    }
    // Real pointer input at the second monitor's physical DPI, including
    // the speed, pause, transparency and gallery controls.
    bar.switch("controls");
    settle(bar);
    let original = bar.cfg.clone();
    for (button, page) in [
        ("s:look", "look"),
        ("s:wave", "wave"),
        ("wave:preset:2", "wave"),
        ("wave:solid", "wave"),
        ("wave:stop:4", "wave"),
        ("wave:gradient", "wave"),
        ("wave:track:plane", "wave"),
        ("wave:track:hue", "wave"),
        ("wave:reset", "wave"),
        ("s:look", "look"),
        ("s:dock", "dock"),
        ("s:wave", "wave"),
        ("s:dock", "dock"),
        ("dock:wave", "dock"),
        ("dock:wave", "dock"),
        ("dock:strength", "dock"),
        ("dock:shelf", "dock"),
        ("dock:shelf", "dock"),
        ("dock:preview", "dock"),
        ("dock:preview", "dock"),
        ("dock:lens", "dock"),
        ("dock:lens", "dock"),
        ("dock:scope", "dock"),
        ("dock:scope", "dock"),
        ("dock:scope", "dock"),
        ("s:look", "look"),
        ("s:style", "style"),
        ("w:glass", "style"),
        ("w:level:0", "style"),
        ("w:scene:2", "style"),
        ("w:scene:3", "style"),
        ("w:snow", "style"),
        ("w:snow", "style"),
        ("w:pause", "style"),
        ("w:files", "wallfiles"),
        ("s:style", "style"),
        ("s:close", ""),
    ] {
        let at = coords(bar, CONTROL, button);
        route_click(&mut displays, bar, at);
        assert_eq!(bar.page, page, "secondary action {button}");
        if button == "dock:strength" {
            assert_eq!(bar.cfg.dock.strength, 50);
        }
        assert_eq!(bar.hwnd, secondary);
    }
    assert!(
        bar.cfg.glass
            && bar.cfg.glass_level == 1
            && bar.cfg.live_desktop
            && bar.cfg.wallpaper_palette == 3
            && bar.cfg.snowfall()
            && bar.cfg.wallpaper_paused
    );
    bar.cfg = original;
    bar.repaint();
    settle(bar);
    log("Secondary monitor: Glass, winter scene, snowfall, pause and wallpaper library passed.");
    for (target, minimized) in [(a, true), (b, false)] {
        let _ = bring(bar, target);
        let at = point(bar).expect("secondary icon");
        route_click(&mut displays, bar, at);
        wait_iconic(a, minimized);
        wait_iconic(b, false);
    }
    log("Secondary monitor: same window minimized and restored, neighbor untouched.");
    group_hover(bar, 2);
    cross(&mut displays, bar, 0);
    group_hover(bar, 2);
    cross(&mut displays, bar, 1);
    let speaker = coords(bar, crate::layout::SOUND, "s:speaker");
    route_click(&mut displays, bar, speaker);
    assert_eq!(bar.page, "outputs");
    for event in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
        route_point(&mut displays, bar, primary, event, main_launch);
    }
    displays.refresh(bar, Instant::now()).unwrap();
    settle(bar);
    assert_eq!(bar.page, "launcher");
    let dismiss = coords(bar, APPS, "a:esc");
    route_click(&mut displays, bar, dismiss);
    assert!(bar.page.is_empty());
    log("A direct cross-screen click transfers the open menu without a stale hover.");
    assert_eq!(bar.hwnd, primary);
    assert_eq!(bar.primary_hwnd, primary);

    for _ in 0..4 {
        cross(&mut displays, bar, 1);
        cross(&mut displays, bar, 0);
    }
    log("Eight alternating handoffs hit the expected controls at native pixel sizes.");
    // Reproduce losing the active extra HWND while the application still
    // has a live primary. Only our private secondary host is destroyed here.
    cross(&mut displays, bar, 1);
    let at = coords(bar, APPS, "s:launcher");
    route_click(&mut displays, bar, at);
    assert_eq!(bar.page, "launcher");
    assert_eq!(bar.hwnd, secondary);
    assert_ne!(primary, secondary);
    assert_eq!(pid(secondary), std::process::id());
    assert_eq!(crate::shell::class(secondary), "Orbita.Rust.Screen.2");
    unsafe {
        DestroyWindow(secondary).unwrap();
    }
    assert!(!unsafe { IsWindow(Some(secondary)) }.as_bool());
    assert!(!crate::END.load(std::sync::atomic::Ordering::Relaxed));
    displays.topology(bar, Instant::now(), true).unwrap();
    displays.refresh(bar, Instant::now()).unwrap();
    settle(bar);
    assert_eq!(bar.primary_hwnd, primary);
    assert_eq!(bar.hwnd, primary);
    assert!(bar.page.is_empty() && bar.press.is_none());
    assert_eq!(bar.displays.len(), screens.len());
    let replacement = HWND(bar.displays[1].0 as _);
    assert_ne!(replacement, primary);
    assert!(unsafe { IsWindowVisible(replacement) }.as_bool());
    cross(&mut displays, bar, 1);
    cross(&mut displays, bar, 0);
    log(
        "Active secondary host destroyed during launcher: primary retained, replacement interactive.",
    );
    assert_eq!(pid(replacement), std::process::id());
    assert_eq!(crate::shell::class(replacement), "Orbita.Rust.Screen.2");
    unsafe {
        DestroyWindow(replacement).unwrap();
    }
    assert!(crate::RESIZE.swap(false, std::sync::atomic::Ordering::Relaxed));
    displays
        .refresh(bar, Instant::now() + Duration::from_secs(1))
        .unwrap();
    displays.topology(bar, Instant::now(), true).unwrap();
    assert_eq!(bar.hwnd, primary);
    assert_eq!(bar.displays.len(), screens.len());
    let latest = HWND(bar.displays[1].0 as _);
    assert_ne!(latest, primary);
    cross(&mut displays, bar, 1);
    cross(&mut displays, bar, 0);
    log("Inactive secondary host loss and reattachment passed.");
    drop(displays);
    assert!(!unsafe { IsWindow(Some(latest)) }.as_bool());
    assert!(unsafe { IsWindowVisible(primary) }.as_bool());
    assert!(!crate::END.load(std::sync::atomic::Ordering::Relaxed));
    bar.displays.truncate(1);
    bar.leave();
    settle(bar);
    log(
        "Multi-display handoff, hover, local DPI, stable primary HWND and secondary teardown passed.",
    );
}
// End-to-end mouse capture test. Only use the six built-in dummy icons and
// the panel's own HWND, after all external fixture windows have closed.
fn routed_icon_drag(bar: &mut Bar) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture};
    assert!(bar.safe && bar.review && bar.guard.is_none());
    assert!(crate::shell::tray().is_none());
    assert_eq!(bar.hwnd, bar.primary_hwnd);
    if !bar.page.is_empty() {
        bar.close(false);
    }
    bar.cancel_press();
    bar.leave();
    bar.apps = crate::apps::Apps::offline();
    bar.apps.demo_catalogue();
    bar.repaint();
    bar.reposition(0, true);
    settle(bar);
    let mut displays = Displays::default();
    let host = bar.hwnd;
    let order = bar.cfg.order.clone();
    let row = bar.shown;
    let ids = |bar: &Bar| -> Vec<String> {
        bar.layers[APPS]
            .as_ref()
            .unwrap()
            .ui
            .hits
            .iter()
            .filter(|h| h.id.starts_with("a:t:"))
            .map(|h| h.id.clone())
            .collect()
    };
    let original = ids(bar);
    assert_eq!(original.len(), 6);
    let start = coords(bar, APPS, &original[0]);
    let end = coords(bar, APPS, &original[3]);
    let mut moved = original.clone();
    moved[..=3].rotate_left(1);
    for mode in 0..4 {
        let (from, to) = if mode == 3 {
            (end, start)
        } else {
            (start, end)
        };
        route_point(&mut displays, bar, host, WM_MOUSEMOVE, from);
        route_point(&mut displays, bar, host, WM_LBUTTONDOWN, from);
        assert_eq!(unsafe { GetCapture() }, host);
        route_point(&mut displays, bar, host, WM_MOUSEMOVE, to);
        settle(bar);
        assert!(bar.apps.drag_active());
        assert_eq!(bar.cfg.order, order);
        assert!(bar.shown == row);
        match mode {
            0 => unsafe { ReleaseCapture().unwrap() },
            1 => assert!(bar.key_down(27, false, false)),
            _ => {}
        }
        route_point(&mut displays, bar, host, WM_LBUTTONUP, to);
        settle(bar);
        assert_ne!(unsafe { GetCapture() }, host);
        assert!(bar.press.is_none() && !bar.apps.drag_active());
        assert!(bar.page.is_empty() && bar.peek.is_none());
        assert_eq!(bar.cfg.order, order);
        assert!(bar.shown == row);
        assert_eq!(&ids(bar), if mode == 2 { &moved } else { &original });
    }
    log(
        "Dock mouse route on a real private HWND: capture, lost capture, Esc, reorder and reverse. All capsule bounds retained.",
    );
    route_point(&mut displays, bar, host, WM_LBUTTONDOWN, start);
    route_point(&mut displays, bar, host, WM_MOUSEMOVE, end);
    assert!(bar.apps.drag_active());
    bar.launcher_key(true);
    settle(bar);
    assert_eq!(bar.page, "launcher");
    assert_ne!(unsafe { GetCapture() }, host);
    assert!(bar.press.is_none() && !bar.apps.drag_active());
    assert!(bar.track_launcher_drop(true, false));
    route_point(&mut displays, bar, host, WM_LBUTTONUP, end);
    assert!(bar.track_launcher_drop(false, false));
    assert_eq!(bar.page, "launcher");
    bar.launcher_key(false);
    settle(bar);
    assert!(bar.page.is_empty() && !bar.apps.launcher_drop);
    assert_eq!(ids(bar), original);
    log(
        "Win during a Dock drag opens the launcher without launching an app or changing the order.",
    );
}
fn panel_color_gestures(bar: &mut Bar) {
    use crate::{config::Config, layout::N, panel_color::Palette};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture};
    assert!(bar.safe && bar.review && bar.guard.is_none() && bar.keys.is_none());
    assert!(crate::shell::tray().is_none());
    let saved = bar.cfg.clone();
    bar.cfg.panel_colors = Palette::default();
    bar.cfg.glass = false;
    bar.cfg.sizes.panel = 150;
    bar.cfg.sizes.icon = 32;
    bar.cfg.sizes.spacing = 6;
    bar.cfg.sizes.gap = 3;
    bar.cfg.sizes.menus = 95;
    bar.cfg.bottom = 1.;
    bar.sync_sizes();
    bar.switch("look");
    settle(bar);
    assert!(bar.click_id("s:colors"));
    settle(bar);
    assert_eq!(bar.page, "colors");
    assert!(bar.click_id("color:swatch:7"));
    settle(bar);
    let original = bar.cfg.panel_colors;
    assert_eq!(original.sections[CONTROL].unwrap().rgb, 0x4455cf);
    let (l, p) = bar.menu.as_ref().unwrap();
    let hit = l.ui.hits.iter().find(|h| h.id == "color:track:2").unwrap();
    let (x, y) = center(l, *p, bar.screen.dpi, hit);
    let outside = x + (p.w * bar.screen.dpi * 0.52).round() as i32;
    let send = |bar: &mut Bar, kind, x| {
        let m = MSG {
            hwnd: bar.hwnd,
            message: kind,
            lParam: LPARAM((x | (y << 16)) as isize),
            ..Default::default()
        };
        assert!(message(bar, &m));
        settle(bar);
    };
    send(bar, WM_LBUTTONDOWN, x);
    assert_eq!(bar.press.as_ref().unwrap().target.index, N);
    assert_eq!(unsafe { GetCapture() }, bar.hwnd);
    send(bar, WM_MOUSEMOVE, outside);
    assert_eq!(
        bar.cfg.panel_colors.sections[CONTROL].unwrap().transparency,
        100
    );
    unsafe {
        ReleaseCapture().unwrap();
    }
    send(bar, WM_LBUTTONUP, outside);
    assert_eq!(bar.cfg.panel_colors, original);
    send(bar, WM_LBUTTONDOWN, x);
    send(bar, WM_LBUTTONUP, x);
    let all = bar.cfg.panel_colors;
    assert!(all.sections.iter().all(|p| p.unwrap().transparency == 50));
    assert!(bar.click_id("color:scope:3"));
    settle(bar);
    assert!(bar.click_id("color:swatch:9"));
    settle(bar);
    assert_eq!(
        bar.cfg.panel_colors.sections[CONTROL].unwrap().rgb,
        0x42c7a6
    );
    assert_eq!(bar.cfg.panel_colors.sections[APPS], all.sections[APPS]);
    let profile = bar.data.join("color-test");
    bar.cfg.save(&profile).unwrap();
    let restored = Config::load(&profile);
    assert_eq!(restored.panel_colors, bar.cfg.panel_colors);
    assert_eq!(restored.sizes, bar.cfg.sizes);
    assert_eq!(restored.accent, bar.cfg.accent);
    assert!(bar.click_id("color:done"));
    settle(bar);
    assert!(bar.page.is_empty() && unsafe { GetCapture().is_invalid() });
    bar.cfg = saved;
    bar.sync_sizes();
    bar.leave();
    bar.repaint();
    bar.reposition(0, true);
    settle(bar);
    log(
        "Color editor: native drag, capture loss, independent tray color, save/load at 150% and close passed.",
    );
}
fn exercise(desktop: &str) {
    assert!(desktop.starts_with("OrbitaTestBar"));
    assert!(crate::shell::tray().is_none());
    let fixture = child(desktop, "fixture");
    let start = Instant::now();
    let (a, b) = loop {
        if let (Ok(a), Ok(b)) = (unsafe { FindWindowW(CLASS, A) }, unsafe {
            FindWindowW(CLASS, B)
        }) {
            break (a, b);
        }
        assert!(start.elapsed() < Duration::from_secs(3));
        dispatch_for(Duration::from_millis(20));
    };
    for h in [a, b] {
        assert_eq!(pid(h), fixture.dwProcessId);
    }
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
    }
    let screen = Screen::primary();
    let h = host(screen, true).unwrap();
    let data = std::env::current_dir().unwrap().join("test-scratch");
    fs::create_dir_all(&data).unwrap();
    let mut bar = Bar::new(h, screen, data, true, true).unwrap();
    bar.apps.set_interactive(true);
    unsafe {
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
    }
    settle(&mut bar);
    while point(&bar).is_none() {
        if bar.apps.poll() {
            bar.dirty(APPS);
            bar.reposition(0, true);
            settle(&mut bar);
        }
        assert!(start.elapsed() < Duration::from_secs(7), "missing fixture");
        dispatch_for(Duration::from_millis(40));
    }
    let activate = unsafe { SendMessageW(h, WM_MOUSEACTIVATE, None, None) };
    assert_eq!(activate.0, MA_NOACTIVATE as isize);
    log("Window class returns MA_NOACTIVATE on mouse clicks.");
    if unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayoutList(None) } >= 2 {
        let _ = bring(&mut bar, a);
        let fg = unsafe { GetForegroundWindow() };
        assert!(fg.is_invalid() || [a, b, h].contains(&fg));
        assert!(crate::system::switch_language(a));
        let sent = Instant::now();
        while fs::read("fixture-input-ok").unwrap_or_default() != b"received" {
            assert!(
                sent.elapsed() < Duration::from_secs(2),
                "missing keyboard layout message"
            );
            dispatch_for(Duration::from_millis(8));
        }
        log(
            "A separate fixture process received a valid request for a different installed keyboard layout.",
        );
    } else {
        log("Keyboard delivery skipped (single input layout).");
    }
    click(&mut bar, true);
    assert_eq!(bar.page, "appmenu");
    assert!(bar.menu.is_some());
    bar.close(false);
    settle(&mut bar);
    log("Right click opens the native group menu.");
    panel_color_gestures(&mut bar);
    let mut active = 0;
    let calm = bar.cfg.calm;
    for (i, (target, other)) in [(a, b), (b, a), (a, b), (b, a)].into_iter().enumerate() {
        bar.cfg.calm = i >= 2;
        let real = bring(&mut bar, target);
        fixture_dock_click(&mut bar);
        wait_iconic(target, true);
        wait_iconic(other, false);
        active += exercise_frames(&mut bar, i % 2 == 0);
        let other_active = bring(&mut bar, other);
        fixture_dock_click(&mut bar);
        wait_iconic(target, false);
        wait_iconic(other, false);
        active += exercise_frames(&mut bar, true);
        log(&format!(
            "Case {}: minimized selected, restored same HWND, neighbor unaffected. Foreground HWND available {} {}.",
            i + 1,
            real,
            other_active
        ));
    }
    bar.cfg.calm = calm;
    log(&format!(
        "Dock transition samples with DWM active {active}/40. All temporary surfaces released."
    ));
    multi_display(&mut bar, a, b);
    check_group(&mut bar, a, b);
    finish(fixture);
    routed_icon_drag(&mut bar);
    if std::env::var_os("LUNOKRAY_REVIEW_LOCAL_VIDEO").is_some() {
        let player = child(desktop, "video");
        local_video(&mut bar, player.dwProcessId);
        finish(player);
        log(
            "Bottom player / Media Foundation: play, pause, seek, PiP in/out and next/previous file passed.",
        );
    }
    drop(bar);
    crate::desktop_menu::check_private_popup();
    log(
        "Private desktop menu: 12 right clicks at a fixed point, then left, shadow and middle click checks released capture. No Shell actions invoked.",
    );
    if let Some(dir) = std::env::var_os("ORBITA_WALL_FIXTURE") {
        let setup = crate::wallpaper::check_private_layers(std::path::Path::new(&dir));
        log(&format!(
            "First winter frame submitted on two test screens in {} ms",
            setup.as_millis()
        ));
        log(
            "Private wallpaper layers: four scenes, GPU snow over picture and movie, independent suspension, manual pause, staged replacement, missing file, picture, video, teardown passed.",
        );
    }
    unsafe {
        let _ = DestroyWindow(h);
        CoUninitialize();
    }
    log("8 real window-state changes via the complete bar event path passed.");
}
fn dispatch_for(delay: Duration) {
    let end = Instant::now() + delay;
    unsafe {
        let mut msg = MSG::default();
        while Instant::now() < end {
            for _ in 0..50 {
                if !PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            thread::sleep(Duration::from_millis(2));
        }
    }
}
pub fn foreground() {
    // Exercise genuine foreground ownership only when it belongs to our two test frames.
    // No synthetic input, taskbar masking, hotkeys or changes to any desktop applications.
    fs::write("acceptance.txt", "Foreground test with own windows only\n").unwrap();
    std::panic::set_hook(Box::new(|panic| log(&format!("{panic}"))));
    if unsafe { FindWindowW(CLASS, None) }.is_ok() {
        log("Existing video, skipped");
        return;
    }
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--check-ui", "fixture", "active"])
        .spawn()
        .unwrap();
    let start = Instant::now();
    let (a, b) = loop {
        if let (Ok(a), Ok(b)) = (unsafe { FindWindowW(CLASS, A) }, unsafe {
            FindWindowW(CLASS, B)
        }) {
            break (a, b);
        }
        assert!(start.elapsed() < Duration::from_secs(3));
        dispatch_for(Duration::from_millis(20));
    };
    for h in [a, b] {
        assert_eq!(pid(h), child.id());
    }
    let result = (|| -> Option<()> {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok()?;
        }
        let mut screen = Screen::primary();
        screen.top += screen.height - 150;
        screen.height = 68;
        let h = host(screen, true).ok()?;
        let data = std::env::current_dir().unwrap().join("test-scratch");
        fs::create_dir_all(&data).ok()?;
        let mut bar = Bar::new(h, screen, data, true, true).ok()?;
        bar.apps.set_interactive(true);
        settle(&mut bar);
        unsafe {
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        }
        while point(&bar).is_none() {
            if bar.apps.poll() {
                bar.dirty(APPS);
                bar.reposition(0, true);
                settle(&mut bar);
            }
            if start.elapsed() > Duration::from_secs(4) {
                log("The test icon did not appear.");
                return None;
            }
            dispatch_for(Duration::from_millis(32));
        }
        let wait = Instant::now();
        while ![a, b].contains(&unsafe { GetForegroundWindow() })
            && wait.elapsed() < Duration::from_secs(10)
        {
            dispatch_for(Duration::from_millis(55));
        }
        let active = unsafe { GetForegroundWindow() };
        if ![a, b].contains(&active) {
            log("Foreground unavailable, skipped input.");
            return None;
        }
        let other = if active == a { b } else { a };
        assert_eq!(
            unsafe { SendMessageW(h, WM_MOUSEACTIVATE, None, None) }.0,
            MA_NOACTIVATE as isize
        );
        if unsafe { GetForegroundWindow() } != active {
            return None;
        }
        bar.external = HWND::default();
        click(&mut bar, false);
        wait_iconic(active, true);
        wait_iconic(other, false);
        log("Active window minimized from real GetForegroundWindow, neighbor untouched.");
        dispatch_for(Duration::from_millis(230));
        let next = unsafe { GetForegroundWindow() };
        log(&format!(
            "Focus transferred to the neighbor: {}.",
            next == other
        ));
        if ![a, b, h].contains(&next) && !next.is_invalid() {
            return None;
        }
        click(&mut bar, false);
        wait_iconic(active, false);
        wait_iconic(other, false);
        dispatch_for(Duration::from_millis(120));
        log(&format!(
            "Same window restored. Has foreground: {}.",
            unsafe { GetForegroundWindow() } == active
        ));
        if unsafe { GetForegroundWindow() } != active {
            return None;
        }
        bar.remember_window(active);
        // The helper and the strip are two different processes. Supply the
        // latest neighbor identity, then let the desktop select our UI.
        assert_eq!(pid(other), child.id());
        bar.remember_window(other);
        log("Waiting for the review window to receive focus.");
        let now = Instant::now();
        while unsafe { GetForegroundWindow() } != h && now.elapsed() < Duration::from_secs(8) {
            dispatch_for(Duration::from_millis(28));
        }
        if unsafe { GetForegroundWindow() } != h {
            return None;
        }
        bar.safe = false;
        unsafe {
            let _ = PostMessageW(Some(other), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        dispatch_for(Duration::from_millis(90));
        if unsafe { GetForegroundWindow() } != h {
            return None;
        }
        log("Dispatching focus release");
        bar.return_keyboard();
        log("Focus release delivered");
        dispatch_for(Duration::from_millis(80));
        assert_eq!(unsafe { GetForegroundWindow() }, active);
        log("Closed neighbor discarded. Idle panel released keyboard to earlier valid window.");
        bar.safe = true;
        drop(bar);
        unsafe {
            let _ = DestroyWindow(h);
            CoUninitialize();
        }
        Some(())
    })();
    for h in [a, b] {
        if pid(h) == child.id() {
            unsafe {
                let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    }
    let t = Instant::now();
    while child.try_wait().ok().flatten().is_none() && t.elapsed() < Duration::from_secs(3) {
        dispatch_for(Duration::from_millis(18));
    }
    if child.try_wait().ok().flatten().is_none() {
        let _ = child.kill();
    }
    let _ = child.wait();
    log(if result.is_some() {
        "Full foreground test passed."
    } else {
        "Incomplete."
    });
}
pub fn main() {
    let args: Vec<_> = std::env::args().collect();
    std::panic::set_hook(Box::new(|panic| log(&format!("{panic}"))));
    if args.len() == 4 {
        if args[2] == "exercise" {
            exercise(&args[3]);
        } else if args[2] == "fixture" {
            fixture();
        } else if args[2] == "video"
            && args[3].starts_with("OrbitaTestBar")
            && std::env::var_os("LUNOKRAY_REVIEW_LOCAL_VIDEO").is_some()
        {
            crate::video::private_video_fixture();
        }
        return;
    }
    fs::write(
        "acceptance.txt",
        "Only own windows on a private non-interactive Win32 desktop\n",
    )
    .unwrap();
    let name = format!("OrbitaTestBar{}", std::process::id());
    let desktop = unsafe {
        CreateDesktopW(
            PCWSTR(HSTRING::from(&name).as_ptr()),
            PCWSTR::null(),
            0,
            0,
            0x10000000,
            0,
        )
    };
    assert_ne!(desktop, 0);
    finish(child(&name, "exercise"));
    unsafe {
        let _ = CloseDesktop(desktop);
    }
}
