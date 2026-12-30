//! Exercises only fixtures owned by the private desktop.
use super::*;
use crate::{layout::MUSIC, shell};
fn wait_until(predicate: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !predicate() {
        assert!(Instant::now() < deadline, "private popup timed out");
        thread::sleep(Duration::from_millis(10));
    }
}
fn rect(hwnd: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut r) }.unwrap();
    r
}
pub(super) fn dock_shelf(bar: &mut Bar, displays: &mut Displays) {
    assert!(bar.safe && bar.review && bar.guard.is_none() && bar.keys.is_none());
    assert!(shell::tray().is_none() && bar.page.is_empty());
    assert!(unsafe { FindWindowW(w!("Lunokray.Island.1"), None) }.is_err());
    let bounds = rect(bar.hwnd);
    let at = coords(bar, APPS, "s:shelf");
    let shelf = bar.shelf.clone();
    assert!(shelf.add(vec![bar.data.join("fixture-note.txt")]));
    bar.safe = false;
    let anchor = bar.shelf_anchor().unwrap();
    route_click(displays, bar, at);
    wait_until(|| shelf.is_visible());
    let popup = unsafe { FindWindowW(w!("Lunokray.FileShelf.1"), None) }.unwrap();
    assert_eq!(shell::pid(popup), std::process::id());
    assert!(unsafe { IsWindowVisible(popup) }.as_bool());
    assert!(rect(popup).bottom <= anchor.top);
    assert_eq!(bounds, rect(bar.hwnd));
    unsafe { PostMessageW(Some(popup), WM_KEYDOWN, WPARAM(0x1b), LPARAM(0)) }.unwrap();
    wait_until(|| !shelf.is_visible() && !unsafe { IsWindowVisible(popup) }.as_bool());
    route_click(displays, bar, at);
    wait_until(|| shelf.is_visible());
    shelf.hide();
    wait_until(|| !shelf.is_visible());
    assert_eq!(shelf.len(), 1);
    bar.safe = true;
    bar.close(false);
    settle(bar);
    log(
        "Dock shelf opened twice above the button, dismissed with Escape, no top window or panel displacement.",
    );
}
pub(super) fn local_video(bar: &mut Bar, pid: u32) {
    assert!(bar.safe && bar.review && bar.guard.is_none() && bar.keys.is_none());
    assert!(
        shell::tray().is_none()
            && crate::localvideo::current().is_none_or(|v| shell::pid(HWND(v.handle as _)) == pid)
    );
    let frame = |v: &crate::localvideo::Local| {
        let h = HWND(v.handle as _);
        assert_eq!(shell::pid(h), pid);
        assert!(matches!(
            v.title.as_str(),
            "Player 01.mp4" | "Player 02.mp4"
        ));
        h
    };
    let wait = |bar: &mut Bar, step: &str, check: fn(&crate::localvideo::Local) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(4);
        let mut last = None;
        loop {
            bar.sound.poll();
            if let Some(v) = crate::localvideo::current() {
                frame(&v);
                // The file window can advance before the bar's next poll.
                // Wait for the controls that actually belong to this episode.
                last = Some((
                    v.playing,
                    v.pip,
                    v.position,
                    v.can_next,
                    bar.sound.matches_private_player(&v),
                ));
                if check(&v) && bar.sound.matches_private_player(&v) {
                    return v;
                }
            }
            assert!(
                Instant::now() < deadline,
                "video step timed out: {step}, last (play, pip, s, next, in_sync) = {last:?}, page={}",
                bar.page
            );
            thread::sleep(Duration::from_millis(15));
        }
    };
    let v = wait(bar, "start", |v| v.playing && v.can_next && !v.pip);
    let h = frame(&v);
    bar.safe = false;
    let press = |bar: &mut Bar, id: &str| {
        assert_eq!(frame(&crate::localvideo::current().unwrap()), h);
        let compact = id == "compact-pip";
        if compact {
            bar.close(false);
        } else {
            bar.switch("music");
        }
        bar.dirty(MUSIC);
        settle(bar);
        let id = match id {
            "m:seek" => "m:seek".to_owned(),
            "pip" | "compact-pip" => format!("m:local:{}:mini", h.0 as isize),
            _ => format!("m:local:{}:{}", h.0 as isize, id.trim_start_matches("m:")),
        };
        let (x, y) = coords(bar, MUSIC, &id);
        let click = |bar: &mut Bar, message_type| {
            let msg = MSG {
                hwnd: bar.hwnd,
                message: message_type,
                lParam: LPARAM((x | (y << 16)) as isize),
                ..Default::default()
            };
            assert!(message(bar, &msg));
        };
        click(bar, WM_MOUSEMOVE);
        if compact {
            settle(bar);
            assert!(bar.page.is_empty() && bar.hover == id);
            assert_eq!(coords(bar, MUSIC, &id), (x, y));
        }
        click(bar, WM_LBUTTONDOWN);
        assert!(
            bar.press.as_ref().is_some_and(|p| p.target.id == id),
            "lost press: {id}"
        );
        click(bar, WM_LBUTTONUP);
        settle(bar);
    };
    let rounds = std::env::var("LUNOKRAY_REVIEW_LOCAL_VIDEO")
        .ok()
        .and_then(|n| n.parse::<u32>().ok())
        .unwrap_or(1)
        .clamp(1, 6);
    for pass in 1..=rounds {
        press(bar, "m:toggle");
        wait(bar, "pause", |v| !v.playing && v.can_seek);
        press(bar, "m:seek");
        wait(bar, "seek", |v| {
            !v.playing && (v.position / v.duration - 0.5).abs() < 0.04
        });
        press(bar, "pip");
        wait(bar, "mini", |v| v.pip && !v.playing);
        press(bar, "m:toggle");
        wait(bar, "resume", |v| {
            let min = if std::env::var_os("LUNOKRAY_REVIEW_FORCE_RECOVER").is_some() {
                0.58
            } else {
                0.51
            };
            v.pip && v.playing && v.position >= v.duration * min && v.position < v.duration * 0.75
        });
        press(bar, "m:next");
        wait(bar, "next", |v| {
            v.pip && v.title == "Player 02.mp4" && v.can_previous
        });
        press(bar, "m:prev");
        wait(bar, "prev", |v| {
            v.pip && v.title == "Player 01.mp4" && v.can_next
        });
        press(bar, "pip");
        wait(bar, "restore", |v| !v.pip && v.playing);
        press(bar, "compact-pip");
        wait(bar, "mini strip", |v| v.pip && v.playing);
        press(bar, "compact-pip");
        let last = wait(bar, "return via strip", |v| !v.pip && v.playing);
        assert!(bar.page.is_empty());
        log(
            "Local strip: direct PiP toggle and return while playing, no large player overlay or button movement.",
        );
        assert_eq!(frame(&last), h);
        log(&format!("Local pass {pass}/{rounds} complete."));
    }
    bar.safe = true;
    unsafe { PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)) }.unwrap();
}
