#![windows_subsystem = "windows"]
#[cfg(feature = "review")]
mod acceptance;
mod actions;
mod apps;
mod arrangement;
mod banner;
mod bar;
mod browser;
mod clips;
mod clusters;
mod config;
mod contextual;
mod control_styles;
mod desktop_edge;
mod desktop_menu;
mod devices;
mod displays;
mod dock;
mod draw;
mod drop_target;
mod edit;
mod file_preview;
mod graphics;
mod i18n;
mod icon_scale;
mod input;
mod islands;
mod keys;
mod layout;
mod localvideo;
mod mini_bar;
mod mirror;
mod navigation;
mod notices;
mod outputs;
mod panel_color;
mod peek;
mod personal;
mod pip;
mod planner;
#[cfg(feature = "review")]
mod player_checks;
mod players;
mod pointers;
mod quick;
mod routing;
mod scenery;
mod shelf;
mod shell;
mod sizing;
mod sound;
mod spectrum;
mod stats;
mod style;
mod system;
mod system_tools;
mod taskbar;
mod themes;
mod tick;
mod tray;
mod tray_art;
mod ui;
mod verify;
mod video;
mod views;
mod visibility;
mod wall_host;
mod wallpaper;
mod wave;
mod wave_pace;
mod window_fx;
mod workspaces;
use crate::bar::Bar;
use shell::Screen;
use std::{
    ffi::OsString,
    mem::size_of,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Dwm::DwmFlush,
        System::{Com::*, LibraryLoader::GetModuleHandleW},
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::{Error, PCWSTR, Result, w},
};
static END: AtomicBool = AtomicBool::new(false);
static RESIZE: AtomicBool = AtomicBool::new(false);
static CANCEL: AtomicBool = AtomicBool::new(false);
const REVIEW: PCWSTR = w!("Orbita.Rust.Review.2");
const OPEN_LOOK: u32 = WM_APP + 23;
const CLOSE_MENU: u32 = WM_APP + 22;
unsafe extern "system" fn wndproc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if pointers::message(h, msg, w, l) {
        return LRESULT(1);
    }
    if apps::attention::message(h, msg, w, l) {
        return LRESULT(0);
    }
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => return LRESULT(1),
        WM_CLOSE | WM_DESTROY => {
            END.store(true, Ordering::Relaxed);
            return LRESULT(0);
        }
        WM_ENDSESSION if w.0 != 0 => {
            END.store(true, Ordering::Relaxed);
            return LRESULT(0);
        }
        WM_QUERYENDSESSION => return LRESULT(1),
        WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => {
            RESIZE.store(true, Ordering::Relaxed);
            if msg == WM_DPICHANGED {
                return LRESULT(0);
            }
        }
        WM_CANCELMODE => CANCEL.store(true, Ordering::Relaxed),
        WM_SYSCOMMAND if w.0 & 0xfff0 == SC_CLOSE as usize => {
            // Alt+F4 belongs to the menu that owns focus. Queue the request
            // for that monitor, leaving WM_CLOSE and explicit exit intact.
            unsafe {
                let _ = PostMessageW(Some(h), CLOSE_MENU, WPARAM(0), LPARAM(0));
            }
            return LRESULT(0);
        }
        _ => (),
    }
    unsafe { DefWindowProcW(h, msg, w, l) }
}
unsafe extern "system" fn secondary_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // A monitor can disappear while the primary taskbar is still running.
    match msg {
        WM_DESTROY => {
            RESIZE.store(true, Ordering::Relaxed);
            LRESULT(0)
        }
        WM_CLOSE => LRESULT(0),
        _ => unsafe { wndproc(h, msg, wp, lp) },
    }
}
fn host(screen: Screen, review: bool) -> Result<HWND> {
    create_host(screen, review, false)
}
fn extra_host(screen: Screen) -> Result<HWND> {
    create_host(screen, false, true)
}
fn create_host(screen: Screen, review: bool, secondary: bool) -> Result<HWND> {
    unsafe {
        let handle = HINSTANCE(GetModuleHandleW(None)?.0);
        let icon =
            LoadIconW(Some(handle), PCWSTR(std::ptr::without_provenance(1))).unwrap_or_default();
        let class = if secondary {
            shell::SECONDARY
        } else if review {
            REVIEW
        } else {
            shell::CLASS
        };
        let spec = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            hInstance: handle,
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hIcon: icon,
            hIconSm: icon,
            lpfnWndProc: if secondary {
                Some(secondary_proc)
            } else {
                Some(wndproc)
            },
            ..Default::default()
        };
        if RegisterClassExW(&spec) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return Err(Error::from_thread());
        }
        let (w, h, x, y) = screen.canvas();
        let ex = WS_EX_LAYERED
            | if review {
                WS_EX_APPWINDOW
            } else {
                // Windows must not select the idle strip when another app closes.
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE
            };
        CreateWindowExW(
            ex,
            class,
            if review {
                i18n::pick(
                    w!("Лунокрай · Проверка панели"),
                    w!("Lunokray · Preview"),
                    w!("Lunokray · 预览"),
                )
            } else {
                i18n::pick(w!("Лунокрай"), w!("Lunokray"), w!("Lunokray"))
            },
            WS_POPUP,
            x,
            y,
            w,
            h,
            None,
            None,
            Some(handle),
            None,
        )
    }
}
fn message(bar: &mut Bar, m: &MSG) -> bool {
    let kind = m.message;
    let wp = m.wParam.0;
    let a = (m.lParam.0 as i16) as i32;
    let b = ((m.lParam.0 >> 16) as i16) as i32;
    let s = bar.screen.dpi;
    let (x, y) = (a as f32 / s, b as f32 / s);
    match kind {
        WM_MOUSEMOVE => {
            let mut t = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: bar.hwnd,
                dwHoverTime: 0,
            };
            unsafe {
                let _ = TrackMouseEvent(&mut t);
            }
            bar.mouse_move(x, y);
            pointers::hover(bar.hwnd, &bar.hover, bar.apps.drag_active());
        }
        windows::Win32::UI::Controls::WM_MOUSELEAVE => bar.leave(),
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            bar.mouse_down(
                x,
                y,
                match kind {
                    WM_RBUTTONDOWN => 1,
                    WM_MBUTTONDOWN => 2,
                    _ => 0,
                },
            );
        }
        WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => {
            bar.mouse_up(
                x,
                y,
                match kind {
                    WM_RBUTTONUP => 1,
                    WM_MBUTTONUP => 2,
                    _ => 0,
                },
            );
        }
        WM_MOUSEWHEEL => {
            let (_, _, left, top) = bar.screen.canvas();
            let delta = ((wp >> 16) as i16) as i32;
            bar.wheel(
                (a - left) as f32 / s,
                (b - top) as f32 / s,
                if delta.abs() >= 120 {
                    delta / 120
                } else {
                    delta.signum()
                },
            );
        }
        WM_SYSKEYDOWN if bar.dock_focus.is_some() || bar.page == "tray" => {
            let ctrl = unsafe { GetKeyState(17) < 0 };
            let shift = unsafe { GetKeyState(16) < 0 };
            let alt = (m.lParam.0 & (1 << 29)) != 0;
            return bar.dock_key(wp as u32, ctrl, shift, alt)
                || bar.tray_key(wp as u32, ctrl, shift, alt);
        }
        WM_KEYDOWN => {
            return bar.key_down(wp as u32, unsafe { GetKeyState(17) < 0 }, unsafe {
                GetKeyState(16) < 0
            });
        }
        WM_CHAR => bar.character(wp as u16),
        WM_HOTKEY if !bar.safe => bar.hotkey(wp),
        shell::OPEN_WIN if !bar.safe && bar.cfg.start_key => bar.launcher_key(wp == 1),
        OPEN_LOOK if !bar.safe => bar.switch("look"),
        CLOSE_MENU if bar.review && bar.page.is_empty() => bar.running = false,
        CLOSE_MENU if bar.page.is_empty() => {
            bar.end_dock_focus(true);
            bar.return_keyboard();
        }
        CLOSE_MENU => bar.close(true),
        shell::REQUEST => match wp {
            shell::EXIT => bar.running = false,
            shell::LAUNCH => bar.switch("launcher"),
            shell::LOOK => bar.switch("look"),
            shell::GALLERY => bar.switch("gallery"),
            shell::DOCK => bar.switch("dock"),
            shell::WAVE => bar.switch("wave"),
            shell::ARRANGE => bar.switch("arrange"),
            shell::CLIPS => bar.switch("clips"),
            shell::ALERTS => bar.switch("notices"),
            shell::SEARCH => bar.switch("search"),
            shell::FILE_SHELF => bar.toggle_shelf(),
            shell::SIZES => bar.switch("sizes"),
            shell::POINTERS => bar.switch("pointers"),
            shell::RETRY_POINTERS => bar.retry_pointers(),
            shell::COLORS => bar.switch("colors"),
            shell::STATUS => bar.health(),
            shell::PLAYER => bar.switch("music"),
            shell::SOURCES => bar.switch("pip"),
            shell::TRAY_MENU => bar.switch("tray"),
            shell::OUTPUTS => bar.switch("outputs"),
            shell::DISMISS => bar.close(true),
            _ => {}
        },
        _ => return false,
    }
    true
}
fn loop_ui(bar: &mut Bar) -> Result<()> {
    let _alerts = (!bar.safe).then(|| apps::attention::listen(bar.primary_hwnd));
    let mut m = MSG::default();
    let mut recovered = false;
    let mut displays = displays::Displays::default();
    let mut wave_pace = wave_pace::Pace::default();
    if !bar.safe {
        bar.wall.sync(bar.primary_hwnd, &bar.cfg, Instant::now());
        displays.topology(bar, Instant::now(), true)?;
    }
    while bar.running && !END.load(Ordering::Relaxed) {
        for _ in 0..96 {
            if !unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() } {
                break;
            }
            if m.message == WM_QUIT {
                bar.running = false;
                break;
            }
            if bar.mini_event(&m) {
                continue;
            }
            if displays.route(bar, &m)? {
                continue;
            }
            unsafe {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
        if !bar.running || END.load(Ordering::Relaxed) {
            break;
        }
        if CANCEL.swap(false, Ordering::Relaxed) {
            bar.cancel_press();
        }
        let now = Instant::now();
        if !bar.safe {
            displays.topology(bar, now, RESIZE.swap(false, Ordering::Relaxed))?;
            displays.poll_drops(bar, now)?;
        }
        bar.tick(now);
        bar.sync_monitor_apps(now);
        displays.refresh(bar, now)?;
        if bar.redraw
            && let Err(e) = bar.render(Instant::now())
        {
            if recovered {
                return Err(e);
            }
            recovered = true;
            let screen = bar.screen;
            bar.screen.dpi = -1.;
            bar.reset_screen(screen)?;
            continue;
        }
        let transition = bar.redraw
            || now < bar.hover_fx
            || bar.apps.folder_drag_hint()
            || displays.sliding()
            || bar.apps.window_fx.running();
        if transition {
            let a = Instant::now();
            let ok = unsafe { DwmFlush() }.is_ok();
            if ok && a.elapsed().as_millis() >= 1 {
                continue;
            }
        }
        let ms = if transition {
            8
        } else if bar.wave.moving() {
            wave_pace.wait(bar.wave.next_frame(now));
            continue;
        } else if bar.press.is_some() {
            12
        } else if bar.cfg.auto_hide
            || !bar.page.is_empty()
            || bar.mini_bar.visible()
            || bar.peek.is_some()
            || (bar.hover.starts_with("a:t:")
                && now.saturating_duration_since(bar.hover_at)
                    < std::time::Duration::from_millis(330))
            || bar.sound.pill_playing(bar.pip.quick())
                && (bar.visible || bar.secondary_visible)
                && bar.cfg.music
        {
            32
        } else {
            78
        };
        unsafe {
            let _ = MsgWaitForMultipleObjectsEx(None, ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
    }
    Ok(())
}
fn desktop(review: bool) -> Result<()> {
    let mut screen = Screen::primary();
    let mut data = config::Config::path();
    if review {
        data = std::env::temp_dir().join("Orbita-Review");
        screen.left += (screen.width - 1400).max(0) / 2;
        screen.width = screen.width.min(1400);
        screen.top += (screen.height - 680).max(0) / 2;
        screen.height = screen.height.min(600);
        screen.dpi = 1.;
        screen.reserved = 48.;
        screen.reserved_top = 0.;
    }
    std::fs::create_dir_all(&data).ok();
    let h = host(screen, review)?;
    let result = (|| -> Result<()> {
        let mut bar = Bar::new(h, screen, data, review, review)?;
        bar.render(Instant::now())?;
        if !bar
            .renderer
            .surface
            .pixels()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[3] > 238)
        {
            return Err(Error::from_hresult(E_FAIL));
        }
        // Validate the renderer first, then clear the still-invisible host
        // before showing it if a fullscreen game is already on this screen.
        bar.update_visibility(Instant::now());
        if !bar.visible {
            bar.render(Instant::now())?;
        }
        unsafe {
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        }
        if !unsafe { IsWindowVisible(h).as_bool() } {
            return Err(Error::from_hresult(E_FAIL));
        }
        bar.activate_guard()
            .map_err(|_| Error::from_hresult(E_FAIL))?;
        bar.apply_personal();
        let result = loop_ui(&mut bar);
        if !bar.safe {
            let _ = pointers::scheme::request(h, false, false);
        }
        bar.desktop_menu.take();
        bar.wave.stop();
        bar.file_preview.take();
        pointers::configure(None);
        bar.planner.close();
        bar.guard.take();
        bar.keys.take();
        result
    })();
    unsafe {
        let _ = DestroyWindow(h);
    }
    result
}
fn run(args: &[OsString]) -> Result<()> {
    let mode = args.get(1).and_then(|v| v.to_str()).unwrap_or_default();
    if matches!(mode, "--preview" | "--review") {
        i18n::preview_language();
    } else if !mode.starts_with("--check-")
        && !matches!(
            mode,
            "--guard" | "--restore" | "--exit" | "--status" | "--wallpaper" | "--retry-pointers"
        )
    {
        let prefs = config::Config::load(&config::Config::path());
        prefs.language.apply();
        if matches!(mode, "--video" | "--mirror") {
            pointers::configure(
                prefs
                    .custom_pointers
                    .then(|| pointers::Design::from_config(&prefs)),
            );
        }
    }
    let number = |i: usize| {
        args.get(i)
            .and_then(|v| v.to_str())
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(0)
    };
    match mode {
        #[cfg(feature = "review")]
        "--check-menu" => {
            if !desktop_menu::probe() {
                std::process::exit(2);
            }
            return Ok(());
        }
        #[cfg(feature = "review")]
        "--check-discovery" => {
            player_checks::discovery();
            return Ok(());
        }
        #[cfg(feature = "review")]
        "--check-players" => {
            let Some(token) = args.get(2).and_then(|a| a.to_str()) else {
                return Ok(());
            };
            let Some(mode) = args.get(3).and_then(|a| a.to_str()) else {
                return Ok(());
            };
            if !player_checks::run(token, mode) {
                std::process::exit(2);
            }
            return Ok(());
        }
        #[cfg(feature = "review")]
        "--check-foreground" => {
            acceptance::foreground();
            return Ok(());
        }
        #[cfg(feature = "review")]
        "--check-ui" => {
            acceptance::main();
            return Ok(());
        }
        "--wallpaper" => {
            crate::wallpaper::run(number(2) as u32, number(3));
            return Ok(());
        }
        "--media" => {
            sound::media_worker();
            return Ok(());
        }
        "--guard" => {
            shell::guard_main(number(2) as u32, number(3));
            return Ok(());
        }
        "--restore" | "--exit" => {
            shell::recover();
            return Ok(());
        }
        "--status" | "--player" | "--sources" | "--dismiss" | "--tray-menu" | "--outputs"
        | "--gallery" | "--sizes" | "--colors" | "--pointers" | "--retry-pointers" | "--dock"
        | "--wave" | "--shelf" | "--arrange" | "--clips" | "--notifications" | "--search" => {
            shell::existing(match mode {
                "--dock" => shell::DOCK,
                "--wave" => shell::WAVE,
                "--arrange" => shell::ARRANGE,
                "--clips" => shell::CLIPS,
                "--notifications" => shell::ALERTS,
                "--search" => shell::SEARCH,
                "--shelf" => shell::FILE_SHELF,
                "--gallery" => shell::GALLERY,
                "--sizes" => shell::SIZES,
                "--pointers" => shell::POINTERS,
                "--retry-pointers" => shell::RETRY_POINTERS,
                "--colors" => shell::COLORS,
                "--player" => shell::PLAYER,
                "--sources" => shell::SOURCES,
                "--tray-menu" => shell::TRAY_MENU,
                "--outputs" => shell::OUTPUTS,
                "--dismiss" => shell::DISMISS,
                _ => shell::STATUS,
            });
            return Ok(());
        }
        "--video" => {
            if let Some(file) = args.get(2) {
                video::video_main(&PathBuf::from(file), args.iter().any(|a| a == "--pip"));
            }
            return Ok(());
        }
        "--mirror" => {
            if number(2) != 0 {
                mirror::mirror_main(number(2) as isize);
            }
            return Ok(());
        }
        "--review-exit" | "--review-status" => {
            unsafe {
                if let Ok(h) = FindWindowW(REVIEW, None) {
                    let wp = if mode == "--review-exit" {
                        shell::EXIT
                    } else {
                        shell::STATUS
                    };
                    let _ = PostMessageW(Some(h), shell::REQUEST, WPARAM(wp), LPARAM(0));
                }
            }
            return Ok(());
        }
        _ => (),
    }
    let test = matches!(mode, "--preview" | "--review");
    let _instance = if test {
        None
    } else {
        let cmd = if matches!(mode, "--look" | "--settings") {
            shell::LOOK
        } else {
            shell::LAUNCH
        };
        if shell::existing(cmd) {
            return Ok(());
        }
        let Some(mutex) = shell::Instance::acquire() else {
            return Ok(());
        };
        Some(mutex)
    };
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
    }
    let result = if mode == "--preview" {
        args.get(2)
            .map(|p| verify::preview(PathBuf::from(p)))
            .unwrap_or(Ok(()))
    } else {
        desktop(test)
    };
    unsafe {
        CoUninitialize();
    }
    result
}
fn main() {
    let args: Vec<_> = std::env::args_os().collect();
    if let Err(e) = run(&args) {
        let dir = config::Config::path();
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(
            dir.join("startup-error.txt"),
            format!("{} {:?}\n", chrono::Local::now(), e.code()),
        );
        std::process::exit(1);
    }
}
