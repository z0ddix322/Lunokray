use super::*;

fn screen(dpi: f32) -> Screen {
    Screen {
        width: 1920,
        height: 1080,
        left: -1920,
        top: -160,
        dpi,
        reserved: 48.,
        reserved_top: 0.,
    }
}

#[test]
fn the_last_pixel_is_reachable_without_widening_the_hit_target() {
    for dpi in [0.75, 1., 1.25, 1.5, 1.75, 2., 2.25, 3., 5.] {
        for bottom in [0., 2., 4., 8., 12., 14., 24.] {
            for reserved in [0., 36., 48., 70., 120.] {
                let s = Screen {
                    reserved,
                    ..screen(dpi)
                };
                let b = Bounds::new(s, bottom, 44., false).unwrap();
                assert_eq!(b.left + b.width, 0);
                assert_eq!(b.top + b.height, 920);
                let top = Bounds::new(s, bottom, 44., true).unwrap();
                assert_eq!(top.top, s.top);
                assert_eq!(
                    (top.width, top.height, top.left),
                    (b.width, b.height, b.left)
                );
                assert!(top.top + top.height < b.top || top.height * 2 >= s.height);
                assert!(b.width as f32 <= 6. * dpi);
                assert!((b.width + 1) as f32 > 6. * dpi);
                assert!(b.height > b.gap + (20. * dpi) as i32);
            }
        }
    }
}

#[test]
fn no_edge_for_invalid_geometry_or_disabled_panels() {
    assert!(Bounds::new(screen(0.), 4., 44., false).is_none());
    assert!(Bounds::new(screen(f32::NAN), 4., 44., false).is_none());
    assert!(Bounds::new(screen(1.), f32::NAN, 44., false).is_none());
    assert!(
        Bounds::new(
            Screen {
                left: i32::MAX,
                ..screen(1.)
            },
            4.,
            44.,
            false
        )
        .is_none()
    );
    let mut edges = Edges::default();
    edges.sync([(HWND::default(), screen(1.), false, 44.)], 4., false);
    assert!(edges.0.is_empty());
    assert_eq!(
        edges.event(&MSG {
            message: CLICK,
            ..MSG::default()
        }),
        None
    );
}

#[test]
fn the_visible_line_brightens_without_a_hole_at_the_corner() {
    for dpi in [1., 1.25, 1.5, 1.75, 2., 3.] {
        let b = Bounds::new(screen(dpi), 12., 44., false).unwrap();
        let renderer = Renderer::new(b.width, b.height, 0, 0, 1.).unwrap();
        let peak = |state| {
            b.draw(&renderer, state).unwrap();
            let pixels = renderer.surface.pixels().as_chunks::<4>().0;
            assert!(pixels.iter().all(|p| p[3] != 0));
            assert!(pixels.last().unwrap()[3] <= 0x30);
            pixels.iter().map(|p| p[3]).max().unwrap()
        };
        let idle = peak(0);
        let hot = peak(HOT);
        assert!(idle < 64 && hot > 176 && peak(HOT | LEFT) >= hot);
        assert_eq!(peak(0), idle);
    }
}

struct Host(HWND);
impl Drop for Host {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

#[test]
#[ignore = "uses a separate offscreen window, does not invoke ToggleDesktop"]
fn offscreen_desktop_edge_lifecycle() {
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromWindow};

    unsafe {
        let foreground = GetForegroundWindow();
        let s = Screen {
            left: GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN) + 600,
            top: GetSystemMetrics(SM_YVIRTUALSCREEN) + 30,
            width: 660,
            height: 312,
            ..screen(1.25)
        };
        let host = Host(
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("Desktop button test"),
                WS_POPUP,
                s.left,
                s.top,
                s.width,
                s.height,
                None,
                None,
                None,
                None,
            )
            .unwrap(),
        );
        SetWindowPos(
            host.0,
            Some(HWND_BOTTOM),
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
        )
        .unwrap();
        let mut edges = Edges::default();
        edges.sync([(host.0, s, true, 44.)], 12., false);
        assert_eq!(edges.0.len(), 1);
        let h = edges.0[0].hwnd;
        let b = edges.0[0].bounds;
        let mut r = RECT::default();
        GetWindowRect(h, &mut r).unwrap();
        assert_eq!(
            (r.left, r.top, r.right, r.bottom),
            (b.left, b.top, s.left + s.width, s.top + s.height)
        );
        assert!(MonitorFromWindow(h, MONITOR_DEFAULTTONULL).is_invalid());
        assert_eq!(GetWindow(h, GW_OWNER).unwrap(), host.0);
        assert_eq!(
            SendMessageW(h, WM_MOUSEACTIVATE, None, None).0,
            MA_NOACTIVATE as isize
        );
        assert_eq!(
            SendMessageW(h, WM_POINTERACTIVATE, None, None).0,
            PA_NOACTIVATE as isize
        );
        let corner = LPARAM((((b.height - 1) << 16) | (b.width - 1)) as isize);
        let send = |kind, point| {
            SendMessageW(h, kind, None, Some(point));
        };
        let take = || {
            let mut msg = MSG::default();
            PeekMessageW(&mut msg, Some(host.0), CLICK, CLICK, PM_REMOVE)
                .as_bool()
                .then_some(msg)
        };
        send(WM_MOUSEMOVE, corner);
        edges.sync([(host.0, s, true, 44.)], 12., false);
        assert_eq!(edges.0[0].last, HOT);
        send(WM_MOUSELEAVE, LPARAM(0));
        edges.sync([(host.0, s, true, 44.)], 12., false);
        assert_eq!(edges.0[0].last, 0);
        for (down, up, event) in [
            (WM_LBUTTONDOWN, WM_LBUTTONUP, Event::Desktop),
            (WM_RBUTTONDOWN, WM_RBUTTONUP, Event::Menu),
        ] {
            send(down, corner);
            assert_eq!(GetCapture(), h);
            send(up, corner);
            assert_ne!(GetCapture(), h);
            let msg = take().unwrap();
            assert_eq!(edges.event(&msg), Some(event));
            send(up, corner);
            assert!(take().is_none());
            send(down, corner);
            send(up, LPARAM(0xffff));
            assert!(take().is_none());
            send(down, corner);
            send(WM_CANCELMODE, LPARAM(0));
            send(up, corner);
            assert!(take().is_none());
        }
        send(WM_LBUTTONDOWN, corner);
        send(WM_LBUTTONUP, corner);
        let old = take().unwrap();
        edges.sync([(host.0, s, false, 44.)], 12., false);
        assert!(edges.0.is_empty());
        assert!(!IsWindow(Some(h)).as_bool());
        assert_eq!(edges.event(&old), None);
        edges.sync([(host.0, Screen { dpi: 3., ..s }, true, 44.)], 2., false);
        let second = edges.0[0].hwnd;
        assert_eq!(edges.0[0].bounds.width, 18);
        edges.sync([], 2., false);
        assert!(!IsWindow(Some(second)).as_bool());
        assert_eq!(GetForegroundWindow(), foreground);
    }
}

#[test]
fn desktop_button_follows_the_chosen_height_and_bottom_inset() {
    for dpi in [1., 1.25, 1.75, 2., 3.] {
        for height in [27., 36., 44., 55., 66.] {
            for gap in [0., 4., 16., 24.] {
                let b = Bounds::new(screen(dpi), gap, height, false).unwrap();
                assert_eq!(b.gap, (gap * dpi).round() as i32);
                assert_eq!(b.height, ((height + gap) * dpi).round() as i32);
            }
        }
    }
}
