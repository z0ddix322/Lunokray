//! Native menu regression on the isolated acceptance desktop only. Test a
//! real modal loop and its owner, without input injection or Shell commands.
use super::*;
use windows::core::{PCWSTR, w};

unsafe extern "system" fn timeout(hwnd: HWND, _: u32, id: usize, _: u32) {
    unsafe {
        let _ = KillTimer(Some(hwnd), id);
        let _ = EndMenu();
    }
}

pub(in crate::desktop_menu::input) fn check_popup() {
    assert!(crate::desktop_menu::folder_fixture::isolated());
    unsafe {
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("STATIC"),
            PCWSTR::null(),
            WS_POPUP | WS_VISIBLE,
            30,
            30,
            300,
            120,
            None,
            None,
            None,
            None,
        )
        .expect("private owner");
        let popup = CreatePopupMenu().unwrap();
        AppendMenuW(popup, MF_STRING, 71, w!("Selection")).unwrap();
        let tid = thread_of(window);
        let source = Site {
            point: POINT { x: 48, y: 48 },
            list: window.0 as isize,
            view: 0,
            root: 0,
            pid: std::process::id(),
            explorer: false,
        };
        let watch = thread::spawn(move || {
            let since = Instant::now();
            while since.elapsed() < Duration::from_secs(1) {
                if let Some(info) = thread_info(tid)
                    && info.flags.0 & GUI_POPUPMENUMODE.0 != 0
                    && owns_popup(source, info.hwndMenuOwner, tid)
                {
                    if owns_popup(Site { list: 0, ..source }, info.hwndMenuOwner, tid) {
                        return false;
                    }
                    return cancel_popup(info.hwndMenuOwner);
                }
                thread::sleep(Duration::from_millis(3));
            }
            false
        });
        let timer = SetTimer(Some(window), 0x6a11, 1800, Some(timeout));
        assert_ne!(timer, 0);
        let start = Instant::now();
        let picked = TrackPopupMenuEx(
            popup,
            TPM_RETURNCMD.0 | TPM_NONOTIFY.0,
            48,
            48,
            window,
            None,
        );
        let elapsed = start.elapsed();
        let _ = KillTimer(Some(window), timer);
        let cancelled = watch.join().unwrap();
        let _ = DestroyMenu(popup);
        let _ = DestroyWindow(window);
        let report = format!(
            "owner verified and cancelled={cancelled}, returned={}, elapsed={}ms",
            picked.0,
            elapsed.as_millis()
        );
        let _ = std::fs::write("drag-popup.txt", &report);
        assert!(
            cancelled && picked.0 == 0 && elapsed < Duration::from_millis(1700),
            "{report}"
        );
    }
}
