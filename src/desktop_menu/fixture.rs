//! Private acceptance desktop only. No Shell items, input or user files.
use super::shell_view::test_list_hit;
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::ClientToScreen,
        UI::{Controls::*, WindowsAndMessaging::*},
    },
    core::{PCWSTR, PWSTR, w},
};

struct Host(HWND);
impl Drop for Host {
    fn drop(&mut self) {
        // DestroyWindow also destroys this host's child list and header.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

pub(super) fn check_list() {
    assert!(crate::shell::tray().is_none());
    // The acceptance thread already initialized its STA on the private desktop.
    let host = unsafe {
        assert!(
            InitCommonControlsEx(&INITCOMMONCONTROLSEX {
                dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_LISTVIEW_CLASSES,
            })
            .as_bool()
        );
        Host(
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                w!("STATIC"),
                PCWSTR::null(),
                WS_POPUP,
                32,
                32,
                320,
                220,
                None,
                None,
                None,
                None,
            )
            .expect("private list host"),
        )
    };
    let result = exercise(&host);
    drop(host);
    result.expect("private desktop list");
}

fn exercise(host: &Host) -> Result<(), String> {
    let list = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            WC_LISTVIEWW,
            PCWSTR::null(),
            WS_CHILD
                | WS_VISIBLE
                | WINDOW_STYLE(LVS_REPORT | LVS_NOCOLUMNHEADER | LVS_SHOWSELALWAYS),
            0,
            0,
            320,
            220,
            Some(host.0),
            None,
            None,
            None,
        )
        .map_err(|e| e.to_string())?
    };
    // Only send synchronous list messages to the child created above.
    let send = |msg, index, data| unsafe {
        SendMessageW(list, msg, Some(WPARAM(index)), Some(LPARAM(data))).0
    };
    let column = LVCOLUMNW {
        mask: LVCF_WIDTH,
        cx: 300,
        ..Default::default()
    };
    if send(LVM_INSERTCOLUMNW, 0, &raw const column as isize) != 0 {
        return Err("insert column".into());
    }
    for (index, label) in ["First test item", "Second test item"]
        .into_iter()
        .enumerate()
    {
        let mut text: Vec<u16> = label.encode_utf16().chain([0]).collect();
        let item = LVITEMW {
            mask: LVIF_TEXT,
            iItem: index as i32,
            pszText: PWSTR(text.as_mut_ptr()),
            ..Default::default()
        };
        if send(LVM_INSERTITEMW, 0, &raw const item as isize) != index as isize {
            return Err(format!("insert item {index}"));
        }
    }
    unsafe {
        let _ = ShowWindow(host.0, SW_SHOWNOACTIVATE);
    }
    let screen = |x, y| {
        let mut point = POINT { x, y };
        unsafe { ClientToScreen(list, &mut point) }
            .as_bool()
            .then_some(point)
            .ok_or("screen coordinates")
    };
    // Derive test points from the control itself, independently of MSAA.
    let label = |index| {
        let mut rect = RECT {
            left: LVIR_LABEL as i32,
            ..Default::default()
        };
        if send(LVM_GETITEMRECT, index, &raw mut rect as isize) == 0
            || rect.right <= rect.left
            || rect.bottom <= rect.top
        {
            return Err("item label bounds");
        }
        screen(
            rect.left + ((rect.right - rect.left) / 2).min(10),
            (rect.top + rect.bottom) / 2,
        )
    };
    let first = label(0)?;
    let second = label(1)?;
    let background = screen(32, 200)?;
    let check = |step: &str, point, select, item, expected: [bool; 2]| {
        let hit = test_list_hit(list, point, select);
        let count = send(LVM_GETSELECTEDCOUNT, 0, 0);
        let selected = [0, 1].map(|i| send(LVM_GETITEMSTATE, i, LVIS_SELECTED.0 as isize) != 0);
        if hit != Some(item)
            || selected != expected
            || count != expected.into_iter().filter(|&v| v).count() as isize
        {
            return Err(format!(
                "{step}: hit {hit:?}, selected {selected:?}, count {count}"
            ));
        }
        Ok(())
    };
    check("background", background, false, false, [false, false])?;
    check("probe first", first, false, true, [false, false])?;
    check("select first", first, true, true, [true, false])?;
    check("probe second", second, false, true, [true, false])?;
    check("replace selection", second, true, true, [false, true])?;

    // Add the first row to the second, just as a pre-existing group selection.
    let state = LVITEMW {
        state: LVIS_SELECTED,
        stateMask: LVIS_SELECTED,
        ..Default::default()
    };
    if send(LVM_SETITEMSTATE, 0, &raw const state as isize) == 0 {
        return Err("prepare group".into());
    }
    check(
        "probe group background",
        background,
        false,
        false,
        [true, true],
    )?;
    for _ in 0..3 {
        check("preserve group", first, true, true, [true, true])?;
    }
    check(
        "preserve group on second item",
        second,
        true,
        true,
        [true, true],
    )
}
