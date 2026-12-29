//! Native picture-in-picture on an explicit request for one selected browser window.
//! No browser configuration or global hooks. The PiP action only visits browser chrome.
//! A separate read-only query asks for visible, explicitly labelled video bounds.
//! The caller supplies an initialized MTA and owns the manual fallback.
#![allow(non_upper_case_globals)]
#[path = "episodes.rs"]
pub mod episodes;
#[cfg(feature = "review")]
#[path = "quiet_checks.rs"]
pub(crate) mod quiet_checks;
#[path = "silent_pip.rs"]
mod silent;
use std::{
    mem::size_of,
    thread,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{CloseHandle, HWND, LPARAM, RECT},
    System::{
        Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        Threading::{
            GetCurrentProcessId, OpenProcess, PROCESS_NAME_FORMAT,
            PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
        },
    },
    UI::{Accessibility::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
use windows::core::{BOOL, PWSTR};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Browser {
    Chromium,
    Firefox,
}

fn browser_for(path: &str, class: &str) -> Option<Browser> {
    let path = path.replace('/', "\\").to_lowercase();
    let exe = path.rsplit('\\').next()?;
    match (class, exe) {
        ("MozillaWindowClass", "firefox.exe") => Some(Browser::Firefox),
        (
            "Chrome_WidgetWin_1",
            "chrome.exe" | "chromium.exe" | "msedge.exe" | "brave.exe" | "opera.exe"
            | "opera_gx.exe" | "vivaldi.exe" | "yandex.exe",
        ) => Some(Browser::Chromium),
        ("Chrome_WidgetWin_1", "browser.exe") if path.contains("\\yandexbrowser\\") => {
            Some(Browser::Chromium)
        }
        _ => None,
    }
}
fn class_name(hwnd: HWND) -> String {
    let mut buffer = [0; 128];
    let len = unsafe { GetClassNameW(hwnd, &mut buffer) };
    String::from_utf16_lossy(&buffer[..len.max(0) as usize])
}
fn process(hwnd: HWND) -> (u32, u32) {
    let mut pid = 0;
    let thread = unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    (pid, thread)
}
fn image_name(pid: u32) -> Option<String> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut path = vec![0u16; 32768];
        let mut size = path.len() as u32;
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_FORMAT(0),
            PWSTR(path.as_mut_ptr()),
            &mut size,
        );
        let _ = CloseHandle(process);
        result.ok()?;
        String::from_utf16(path.get(..size as usize)?).ok()
    }
}
fn valid_caption(title: &str) -> bool {
    let s = title.trim();
    !s.is_empty()
        && s.chars().count() < 300
        && !s.ends_with('…')
        && !s.ends_with("...")
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}
fn exact_title(a: &str, b: &str) -> bool {
    valid_caption(a) && valid_caption(b) && a.trim() == b.trim()
}
fn firefox_match(caption: &str, title: &str) -> bool {
    [
        " — Mozilla Firefox",
        " - Mozilla Firefox",
        " — Firefox",
        " - Firefox",
    ]
    .iter()
    .any(|suffix| {
        caption
            .strip_suffix(suffix)
            .is_some_and(|s| exact_title(s, title))
    })
}
fn ff_caption_matches(hwnd: HWND, title: &str) -> bool {
    // Read only the caption of the expressly selected top-level window.
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if !(1..=512).contains(&len) {
            return false;
        }
        let mut buf = [0u16; 514];
        if GetWindowTextW(hwnd, &mut buf) != len {
            return false;
        }
        String::from_utf16(&buf[..len as usize]).is_ok_and(|s| firefox_match(&s, title))
    }
}

struct Target {
    hwnd: HWND,
    pid: u32,
    thread: u32,
    browser: Browser,
}
impl Target {
    fn new(source: isize) -> Option<Self> {
        Self::passive(source).filter(|target| target.valid())
    }
    // A minimized browser can expose its native toolbar and own a PiP
    // frame. Never send a coordinate click to its collapsed client.
    fn passive(source: isize) -> Option<Self> {
        if source <= 0 {
            return None;
        }
        let hwnd = HWND(source as *mut _);
        let (pid, thread) = process(hwnd);
        if pid == 0 || thread == 0 || pid == unsafe { GetCurrentProcessId() } {
            return None;
        }
        let browser = browser_for(&image_name(pid)?, &class_name(hwnd))?;
        let found = Self {
            hwnd,
            pid,
            thread,
            browser,
        };
        found.alive().then_some(found)
    }
    fn valid(&self) -> bool {
        self.alive() && !unsafe { IsIconic(self.hwnd).as_bool() }
    }
    fn alive(&self) -> bool {
        unsafe {
            IsWindow(Some(self.hwnd)).as_bool()
                && IsWindowVisible(self.hwnd).as_bool()
                && GetAncestor(self.hwnd, GA_ROOT) == self.hwnd
                && process(self.hwnd) == (self.pid, self.thread)
        }
    }
    fn focused(&self) -> bool {
        self.valid() && unsafe { GetForegroundWindow() == self.hwnd }
    }
    fn owns(&self, popup: HWND) -> bool {
        popup != self.hwnd
            && process(popup) == (self.pid, self.thread)
            && unsafe {
                GetWindow(popup, GW_OWNER).ok() == Some(self.hwnd)
                    || GetAncestor(popup, GA_ROOTOWNER) == self.hwnd
            }
    }
    fn windows(&self) -> Option<Vec<HWND>> {
        let mut result = self.all_windows()?;
        result.retain(|&w| unsafe { IsWindowVisible(w) }.as_bool());
        Some(result)
    }
    fn all_windows(&self) -> Option<Vec<HWND>> {
        unsafe extern "system" fn collect(hwnd: HWND, param: LPARAM) -> BOOL {
            let found = unsafe { &mut *(param.0 as *mut Vec<HWND>) };
            if found.len() >= 256 {
                return BOOL(0);
            }
            found.push(hwnd);
            BOOL(1)
        }
        let mut result = Vec::new();
        let ok = unsafe {
            EnumThreadWindows(
                self.thread,
                Some(collect),
                LPARAM((&mut result as *mut Vec<HWND>) as isize),
            )
        };
        if !ok.as_bool() || result.len() >= 256 || !result.contains(&self.hwnd) {
            return None;
        }
        result.retain(|&w| w != self.hwnd && process(w).0 == self.pid);
        Some(result)
    }
    fn floating(&self, window: HWND) -> bool {
        if !matches!(
            (self.browser, class_name(window).as_str()),
            (
                Browser::Chromium,
                "Chrome_WidgetWin_1" | "Chrome_WidgetWin_0" | "Chrome_WidgetWin_2"
            ) | (
                Browser::Firefox,
                "MozillaWindowClass" | "MozillaDialogClass"
            )
        ) {
            return false;
        }
        let mut bounds = RECT::default();
        unsafe {
            (GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0) != 0
                && GetWindowRect(window, &mut bounds).is_ok()
                && bounds.right - bounds.left >= 120
                && bounds.bottom - bounds.top >= 68
        }
    }
    fn verify_new_window(&self, earlier: &[HWND], action: Option<&IUIAutomationElement>) -> bool {
        for _ in 0..18 {
            thread::sleep(Duration::from_millis(50));
            if !self.valid() {
                return false;
            }
            if self.windows().is_some_and(|windows| {
                windows
                    .into_iter()
                    .any(|w| !earlier.contains(&w) && self.floating(w))
            }) {
                return true;
            }
            if action.is_some_and(|a| matches!(pip_label(&name(a)), Some(Pip::Exit))) {
                return true;
            }
        }
        false
    }
}

fn modifier_free() -> bool {
    [
        VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN, VK_OEM_6, VK_LBUTTON, VK_RBUTTON,
    ]
    .iter()
    .all(|vk| unsafe { GetAsyncKeyState(vk.0 as i32) >= 0 })
}
fn firefox(target: &Target, title: &str) -> bool {
    if !ff_caption_matches(target.hwnd, title) || !target.focused() {
        return false;
    }
    let Some(windows) = target.windows() else {
        return false;
    };
    if windows.iter().any(|&w| target.floating(w)) {
        return false;
    }
    // Firefox's built-in Ctrl+Shift+] is a toggle. Reject ambiguous layouts or
    // an already open floating window instead of closing something inadvertently.
    let layout = unsafe { GetKeyboardLayout(target.thread) };
    if unsafe { VkKeyScanExW(']' as u16, layout) } != VK_OEM_6.0 as i16 {
        return false;
    }
    let key = |vk: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    KEYBD_EVENT_FLAGS(0)
                },
                ..Default::default()
            },
        },
    };
    let keys = [
        key(VK_CONTROL, false),
        key(VK_SHIFT, false),
        key(VK_OEM_6, false),
        key(VK_OEM_6, true),
        key(VK_SHIFT, true),
        key(VK_CONTROL, true),
    ];
    if !modifier_free() || !ff_caption_matches(target.hwnd, title) || !target.focused() {
        return false;
    }
    let sent = unsafe { SendInput(&keys, size_of::<INPUT>() as i32) };
    if sent != keys.len() as u32 {
        // Release only modifiers that the short write actually put down.
        let releases = match sent {
            1 => &keys[5..],
            2 | 4 => &keys[4..],
            3 => &keys[3..],
            5 => &keys[5..],
            _ => &[][..],
        };
        if !releases.is_empty() {
            unsafe { SendInput(releases, size_of::<INPUT>() as i32) };
        }
        return false;
    }
    target.verify_new_window(&windows, None)
}

fn normalized(label: &str) -> String {
    label
        .to_lowercase()
        .chars()
        .filter(|c| !matches!(c, '"' | '“' | '”' | '«' | '»' | '\u{200e}' | '\u{200f}'))
        .map(|c| {
            if matches!(c, '-' | '‑' | '–' | '—') {
                ' '
            } else {
                c
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
fn toolbar_label(label: &str) -> bool {
    matches!(
        normalized(label).as_str(),
        "control your music, videos, and more"
            | "control your music, videos and more"
            | "media control"
            | "media controls"
            | "global media controls"
            | "control media"
            | "控制您的音乐、视频等内容"
            | "控制音乐、视频等内容"
            | "控制您的音乐、视频等"
            | "控制音乐、视频等"
            | "媒体控件"
            | "媒体控制"
            | "全局媒体控件"
            | "управляйте воспроизведением музыки, видео и других медиафайлов"
            | "управление медиаконтентом"
            | "управление воспроизведением"
            | "управление мультимедиа"
            | "управление музыкой, видео и другими медиафайлами"
    )
}
fn dialog_label(label: &str) -> bool {
    matches!(
        normalized(label).as_str(),
        "media controls"
            | "media control"
            | "global media controls"
            | "媒体控件"
            | "媒体控制"
            | "全局媒体控件"
            | "управление медиаконтентом"
            | "управление воспроизведением"
            | "управление мультимедиа"
    )
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pip {
    Enter,
    Exit,
    Toggle,
}
fn pip_label(label: &str) -> Option<Pip> {
    match normalized(label).as_str() {
        "enter picture in picture"
        | "enter picture in picture mode"
        | "open in picture in picture"
        | "进入画中画模式"
        | "开启画中画模式"
        | "打开画中画"
        | "进入画中画"
        | "以画中画模式打开"
        | "включить режим картинка в картинке"
        | "перейти в режим картинка в картинке"
        | "открыть в режиме картинка в картинке"
        | "включить картинку в картинке" => Some(Pip::Enter),
        "exit picture in picture"
        | "exit picture in picture mode"
        | "退出画中画模式"
        | "退出画中画"
        | "关闭画中画"
        | "关闭画中画模式"
        | "выйти из режима картинка в картинке"
        | "выключить режим картинка в картинке" => Some(Pip::Exit),
        "picture in picture" | "картинка в картинке" | "画中画" | "画中画模式" => {
            Some(Pip::Toggle)
        }
        _ => None,
    }
}
fn name(el: &IUIAutomationElement) -> String {
    unsafe { el.CurrentName() }
        .map(|s| s.to_string())
        .unwrap_or_default()
}
fn class(el: &IUIAutomationElement) -> String {
    unsafe { el.CurrentClassName() }
        .map(|s| s.to_string())
        .unwrap_or_default()
}
fn enabled(el: &IUIAutomationElement) -> bool {
    unsafe {
        el.CurrentIsEnabled().is_ok_and(|v| v.as_bool())
            && el.CurrentIsOffscreen().is_ok_and(|v| !v.as_bool())
    }
}
fn can_enter(el: &IUIAutomationElement) -> bool {
    if !enabled(el) {
        return false;
    }
    match pip_label(&name(el)) {
        Some(Pip::Enter) => true,
        Some(Pip::Toggle) => unsafe {
            el.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                .and_then(|p| p.CurrentToggleState())
                .ok()
                == Some(ToggleState_Off)
        },
        _ => false,
    }
}

fn safe_container(role: UIA_CONTROLTYPE_ID, media: bool) -> bool {
    matches!(
        role,
        UIA_PaneControlTypeId
            | UIA_GroupControlTypeId
            | UIA_CustomControlTypeId
            | UIA_WindowControlTypeId
            | UIA_ToolBarControlTypeId
            | UIA_TitleBarControlTypeId
    ) || (media
        && matches!(
            role,
            UIA_ListControlTypeId | UIA_ListItemControlTypeId | UIA_DataItemControlTypeId
        ))
}
fn excluded(class: &str) -> bool {
    let c = class.to_ascii_lowercase();
    // Recent Chromium builds also use the window class for the child
    // wrapping the web area. Never walk that nested host.
    if c == "chrome_widgetwin_1" {
        return true;
    }
    [
        "document",
        "webview",
        "webcontents",
        "renderwidget",
        "omnibox",
        "locationbar",
        "bookmark",
        "extension",
        "tabstrip",
        "tablist",
        "tabview",
        "browsercontents",
        "contentscontainerview",
        "nativeviewhost",
        "webui",
        "webpage",
        "webarea",
    ]
    .iter()
    .any(|key| c.contains(key))
}
fn media_anchor(class: &str, id: &str) -> bool {
    matches!(
        class,
        "MediaToolbarButtonView"
            | "GlobalMediaControlsButton"
            | "MediaToolbarButton"
            | "MediaControlsToolbarButton"
    ) || matches!(
        id,
        "kToolbarMediaButtonElementId"
            | "ToolbarMediaButtonElementId"
            | "kActionShowGlobalMediaControls"
            | "GlobalMediaControlsButton"
    )
}
fn media_dialog(class: &str) -> bool {
    matches!(
        class,
        "MediaDialogView" | "GlobalMediaControlsDialogView" | "MediaControlsDialogView"
    )
}
fn media_card(class: &str, role: UIA_CONTROLTYPE_ID) -> bool {
    matches!(role, UIA_ListItemControlTypeId | UIA_DataItemControlTypeId)
        || matches!(
            class,
            "MediaItemUIView"
                | "MediaItemUI"
                | "MediaNotificationView"
                | "MediaNotificationViewImpl"
                | "MediaNotificationViewModernImpl"
                | "MediaNotificationViewUpdatedImpl"
                | "MediaItemUIUpdatedView"
        )
}

struct Node {
    el: IUIAutomationElement,
    role: UIA_CONTROLTYPE_ID,
    class: String,
    up: Option<usize>,
}
impl Node {
    fn card(&self, nodes: &[Self]) -> Option<usize> {
        let mut parent = self.up;
        let mut card = None;
        while let Some(i) = parent {
            if media_card(&nodes[i].class, nodes[i].role) {
                card = Some(i);
            }
            parent = nodes[i].up;
        }
        card
    }
}
fn optional_element(
    res: windows::core::Result<IUIAutomationElement>,
) -> Option<Option<IUIAutomationElement>> {
    match res {
        Ok(element) => Some(Some(element)),
        Err(err) if err.code() == windows::core::Error::empty().code() => Some(None),
        Err(_) => None,
    }
}
struct Chrome<'a> {
    target: &'a Target,
    api: IUIAutomation2,
    walker: IUIAutomationTreeWalker,
    until: Instant,
}
impl<'a> Chrome<'a> {
    fn new(target: &'a Target) -> Option<Self> {
        unsafe {
            let api: IUIAutomation2 =
                CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
            api.SetConnectionTimeout(350).ok()?;
            api.SetTransactionTimeout(350).ok()?;
            let walker = api.RawViewWalker().ok()?;
            Some(Self {
                target,
                api,
                walker,
                until: Instant::now() + Duration::from_millis(2500),
            })
        }
    }
    fn root(&self, hwnd: HWND) -> Option<IUIAutomationElement> {
        let root = unsafe { self.api.ElementFromHandle(hwnd) }.ok()?;
        (unsafe { root.CurrentProcessId() }.ok()? as u32 == self.target.pid).then_some(root)
    }
    fn tree(&self, root: &IUIAutomationElement, media: bool) -> Option<Vec<Node>> {
        let mut result = Vec::new();
        let mut stack = vec![(root.clone(), None, 0u8)];
        let mut visited = 0usize;
        while let Some((parent, up, depth)) = stack.pop() {
            if depth > 16 || Instant::now() >= self.until {
                return None;
            }
            let mut child = optional_element(unsafe { self.walker.GetFirstChildElement(&parent) })?;
            while let Some(el) = child {
                visited += 1;
                if visited > 340 || Instant::now() >= self.until {
                    return None;
                }
                child = optional_element(unsafe { self.walker.GetNextSiblingElement(&el) })?;
                let role = unsafe { el.CurrentControlType() }.ok()?;
                // This allowlist is checked before name lookup or descending:
                // documents, tabs, edit boxes, hyperlinks and menu branches terminate here.
                if !safe_container(role, media)
                    && role != UIA_ButtonControlTypeId
                    && !(media && role == UIA_TextControlTypeId)
                {
                    continue;
                }
                if unsafe { el.CurrentProcessId() }.ok()? as u32 != self.target.pid {
                    continue;
                }
                let class = class(&el);
                if excluded(&class) {
                    continue;
                }
                if safe_container(role, media) || (media && media_card(&class, role)) {
                    stack.push((el.clone(), Some(result.len()), depth + 1));
                }
                result.push(Node {
                    el,
                    role,
                    class,
                    up,
                });
            }
        }
        Some(result)
    }
    fn overlay_button(&self, mini: HWND) -> Option<IUIAutomationElement> {
        let root = self.root(mini)?;
        let nodes = self.tree(&root, false)?;
        // This is a native browser view, not a document button. Its class
        // distinguishes exit-without-pausing from close and return-to-tab.
        let mut buttons = nodes.iter().filter(|n| {
            n.role == UIA_ButtonControlTypeId && n.class == "OverlayWindowMinimizeButton"
        });
        let button = &buttons.next()?.el;
        (buttons.next().is_none() && enabled(button)).then(|| button.clone())
    }
    fn anchor(&self) -> Option<IUIAutomationElement> {
        let root = self.root(self.target.hwnd)?;
        let nodes = self.tree(&root, false)?;
        let mut found = None;
        for node in &nodes {
            if node.role != UIA_ButtonControlTypeId {
                continue;
            }
            let id = unsafe { node.el.CurrentAutomationId() }
                .map(|s| s.to_string())
                .unwrap_or_default();
            if !media_anchor(&node.class, &id) || !enabled(&node.el) {
                continue;
            }
            let label = name(&node.el);
            if !label.trim().is_empty() && !toolbar_label(&label) {
                continue;
            }
            if found.is_some() {
                return None;
            }
            found = Some(node.el.clone());
        }
        found
    }
    fn dialog(&self, popup: HWND) -> Option<IUIAutomationElement> {
        let root = self.root(popup)?;
        if media_dialog(&class(&root)) || dialog_label(&name(&root)) {
            return Some(root);
        }
        let nodes = self.tree(&root, false)?;
        nodes
            .into_iter()
            .find(|node| media_dialog(&node.class))
            .map(|node| node.el)
    }
    fn action(&self, root: &IUIAutomationElement, title: &str) -> Option<IUIAutomationElement> {
        let nodes = self.tree(root, true)?;
        let mut cards = vec![Card::default(); nodes.len()];
        for node in &nodes {
            if node.role != UIA_TextControlTypeId {
                continue;
            }
            let Some(card) = node.card(&nodes) else {
                continue;
            };
            if exact_title(&name(&node.el), title) {
                cards[card].matches += 1;
            }
        }
        for (index, node) in nodes.iter().enumerate() {
            if node.role != UIA_ButtonControlTypeId {
                continue;
            }
            let Some(card) = node.card(&nodes) else {
                continue;
            };
            if cards[card].matches == 1 && pip_label(&name(&node.el)).is_some() {
                cards[card].actions.push(index);
            }
        }
        let button = &nodes[select_action(&cards)?].el;
        can_enter(button).then(|| button.clone())
    }
}
#[derive(Clone, Default)]
struct Card {
    matches: usize,
    actions: Vec<usize>,
}
fn select_action(cards: &[Card]) -> Option<usize> {
    let mut matched = cards.iter().filter(|c| c.matches != 0);
    let first = matched.next()?;
    if matched.next().is_some() || first.matches != 1 || first.actions.len() != 1 {
        return None;
    }
    first.actions.first().copied()
}

fn sole_active_tab(names: &[(String, bool)], media_title: &str) -> bool {
    let mut marked = names.iter().filter(|(_, mini)| *mini);
    let Some((tab, _)) = marked.next() else {
        return false;
    };
    if marked.next().is_some() || !valid_caption(media_title) || !valid_caption(tab) {
        return false;
    }
    // Match the exact session normalization in players::add_playing_tabs.
    // In particular a series prefix is insufficient to identify an episode.
    let key = |s: &str| {
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    let title = key(media_title);
    key(tab) == title
        || tab
            .strip_suffix(" - YouTube")
            .is_some_and(|s| key(s) == title)
}

/// Exit the unique player confirmed by both the browser's PiP tab and its
/// own floating frame. Chromium's minimize button closes the PiP session
/// without pausing playback or bringing the browser tab to the foreground.
pub fn exit_pip(source: isize, media_title: &str, expected_mini: isize) -> bool {
    if !valid_caption(media_title) || expected_mini <= 0 || expected_mini == source {
        return false;
    }
    let Some(target) = Target::passive(source) else {
        return false;
    };
    let mini = HWND(expected_mini as _);
    let same = || {
        target.alive()
            && process(mini) == (target.pid, target.thread)
            && active_mini(source).is_some_and(|(m, _)| m == expected_mini)
    };
    if target.browser != Browser::Chromium || !same() {
        return false;
    }
    // Very quick second click: the frame can precede its tab indicator.
    // Retry an absent marker briefly, never override a conflicting marker.
    let start = Instant::now();
    loop {
        let rows = audible_tabs(source);
        if sole_active_tab(&rows, media_title) {
            break;
        }
        if rows.iter().any(|(_, mini)| *mini)
            || start.elapsed() >= Duration::from_millis(330)
            || !same()
        {
            return false;
        }
        thread::sleep(Duration::from_millis(35));
    }
    let Some(chrome) = Chrome::new(&target) else {
        return false;
    };
    let mut button = chrome.overlay_button(mini);
    if button.is_none() && same() {
        // Chromium can hide the entire controls subtree after a few
        // seconds. Reveal the controls on this verified frame only. This
        // does not move the cursor or activate the main browser window.
        let mut r = RECT::default();
        if unsafe { GetClientRect(mini, &mut r) }.is_err()
            || !(100..=32766).contains(&r.right)
            || !(50..=32766).contains(&r.bottom)
        {
            return false;
        }
        let xy = LPARAM(((r.right / 2) | ((r.bottom / 2) << 16)) as isize);
        if unsafe {
            PostMessageW(
                Some(mini),
                WM_MOUSEMOVE,
                windows::Win32::Foundation::WPARAM(0),
                xy,
            )
        }
        .is_err()
        {
            return false;
        }
        for _ in 0..4 {
            thread::sleep(Duration::from_millis(45));
            if !same() {
                return false;
            }
            button = chrome.overlay_button(mini);
            if button.is_some() {
                break;
            }
        }
    }
    let Some(button) = button else {
        return false;
    };
    if !sole_active_tab(&audible_tabs(source), media_title) || !same() {
        return false;
    }
    silent::dismiss(&chrome, mini, source, media_title, &button)
}

/// Toggle the single player explicitly chosen by the user. Recheck the
/// native frame here as well: the taskbar snapshot may be one poll behind.
pub fn native_pip(source: isize, media_title: &str) -> bool {
    if !valid_caption(media_title) {
        return false;
    }
    if let Some((mini, _)) = active_mini(source) {
        return exit_pip(source, media_title, mini);
    }
    let Some(target) = Target::passive(source) else {
        return false;
    };
    match target.browser {
        Browser::Firefox => firefox(&target, media_title),
        Browser::Chromium => silent::open(&target, media_title),
    }
}

/// Read only audio-state labels belonging to Chromium's own tab controls.
/// This is separate from the action path; page widgets are never clicked.
pub fn audible_tabs(source: isize) -> Vec<(String, bool)> {
    let Some(t) = Target::passive(source) else {
        return vec![];
    };
    if t.browser != Browser::Chromium {
        return vec![];
    }
    let Some(c) = Chrome::new(&t) else {
        return vec![];
    };
    let Some(root) = c.root(t.hwnd) else {
        return vec![];
    };
    let mut titles = vec![];
    unsafe {
        let api = &c.api;
        let result = (|| -> Option<()> {
            let kind = api
                .CreatePropertyCondition(
                    UIA_ControlTypePropertyId,
                    &UIA_TabItemControlTypeId.0.into(),
                )
                .ok()?;
            let class = api
                .CreatePropertyCondition(UIA_ClassNamePropertyId, &"Tab".into())
                .ok()?;
            let tabs_only = api.CreateAndCondition(&kind, &class).ok()?;
            let label = |suffix: &str| {
                api.CreatePropertyConditionEx(
                    UIA_NamePropertyId,
                    &suffix.into(),
                    PropertyConditionFlags_MatchSubstring,
                )
                .ok()
            };
            let playing = api
                .CreateOrCondition(
                    &label(": воспроизводится аудио")?,
                    &label(" - Audio playing")?,
                )
                .ok()?;
            let pip = api
                .CreateOrCondition(
                    &label(": видео воспроизводится в режиме")?,
                    &label(" - Video playing in picture-in-picture mode")?,
                )
                .ok()?;
            let alert = api.CreateOrCondition(&playing, &pip).ok()?;
            // Chrome can use a UI language unrelated to the panel language.
            // Filter in the provider and still require an exact suffix below.
            let alert = ["播放音频", "音频正在播放", "画中画"]
                .into_iter()
                .try_fold(alert, |conditions, phrase| {
                    api.CreateOrCondition(&conditions, &label(phrase)?).ok()
                })?;
            let for_tabs = api.CreateAndCondition(&tabs_only, &alert).ok()?;
            let cache = api.CreateCacheRequest().ok()?;
            cache.AddProperty(UIA_NamePropertyId).ok()?;
            cache.AddProperty(UIA_ProcessIdPropertyId).ok()?;
            let tabs = root
                .FindAllBuildCache(TreeScope_Descendants, &for_tabs, &cache)
                .ok()?;
            for i in 0..tabs.Length().ok()?.min(160) {
                let item = tabs.GetElement(i).ok()?;
                if item.CachedProcessId().ok()? as u32 != t.pid {
                    continue;
                }
                let caption = item.CachedName().ok()?.to_string();
                if let Some(title) = audible_title(&caption) {
                    titles.push(title);
                }
            }
            Some(())
        })();
        if result.is_none() {
            return vec![];
        }
    }
    titles
}
fn audible_title(caption: &str) -> Option<(String, bool)> {
    // Chromium can append a memory-use hint around the entire tab name.
    let caption = caption.trim();
    let core = caption
        .strip_prefix("Вкладка \"")
        .and_then(|s| s.rsplit_once("\" использует ").map(|v| v.0))
        .or_else(|| {
            caption
                .strip_prefix("Tab \"")
                .and_then(|s| s.rsplit_once("\" is using ").map(|v| v.0))
        })
        .or_else(|| {
            let tab = caption.strip_prefix("标签页“")?;
            ["”正在使用", "”使用了", "”占用"]
                .into_iter()
                .find_map(|sep| tab.rsplit_once(sep).map(|v| v.0))
        })
        .unwrap_or(caption);
    for marker in [" - ", "：", ": ", "，"] {
        if let Some((title, tail)) = core.rsplit_once(marker)
            && valid_caption(title.trim())
        {
            let mini = match tail {
                "正在播放音频" | "音频正在播放" => false,
                "正在以画中画模式播放视频"
                | "正在以“画中画”模式播放视频"
                | "正在使用画中画模式播放视频"
                | "视频正在以画中画模式播放"
                | "正在画中画模式下播放视频" => true,
                _ => continue,
            };
            return Some((title.trim().to_owned(), mini));
        }
    }
    for (ending, mini) in [
        (": воспроизводится аудио", false),
        (" - Audio playing", false),
        (
            ": видео воспроизводится в режиме \"Картинка в картинке\"",
            true,
        ),
        (
            ": видео воспроизводится в режиме «Картинка в картинке»",
            true,
        ),
        (" - Video playing in picture-in-picture mode", true),
    ] {
        if let Some(title) = core
            .strip_suffix(ending)
            .map(str::trim)
            .filter(|s| valid_caption(s))
        {
            return Some((title.to_owned(), mini));
        }
    }
    None
}

pub fn active_mini(source: isize) -> Option<(isize, String)> {
    let t = Target::passive(source)?;
    let mut matched = None;
    for w in t.windows()? {
        if !t.floating(w) {
            continue;
        }
        let mut buf = [0u16; 80];
        let n = unsafe { GetWindowTextW(w, &mut buf) }.max(0) as usize;
        let s = String::from_utf16(&buf[..n]).ok()?;
        if matches!(
            normalized(&s).as_str(),
            "картинка в картинке" | "picture in picture" | "画中画" | "画中画模式"
        ) {
            if matched.is_some() {
                return None;
            }
            matched = Some((w.0 as isize, s));
        }
    }
    matched
}
// IAccessible2_2 exposes a single attribute using its name. Querying the
// HTML tag prevents ordinary unnamed groups from being mistaken for video.
// ABI from LinuxA11y/IAccessible2 api/Accessible2.idl and Accessible2_2.idl.
mod media_tag {
    use super::*;
    use windows::Win32::System::{Com::IServiceProvider, Variant::VARIANT};
    use windows::core::{BSTR, HRESULT, Interface};
    windows_core::imp::define_interface!(
        IAccessible22,
        IAccessible22Vtable,
        0x6c9430e9_299d_4e6f_bd01_a82a1e88d3ff
    );
    #[repr(C)]
    pub struct IAccessible22Vtable {
        base__: IAccessible_Vtbl,
        // nRelations through attributes, immediately followed by get_attribute.
        inherited: [usize; 18],
        attribute:
            unsafe extern "system" fn(*mut core::ffi::c_void, *const u16, *mut VARIANT) -> HRESULT,
    }
    pub(super) fn check(acc: &IAccessible) -> Option<bool> {
        Some(tag(acc)?.eq_ignore_ascii_case("video"))
    }
    pub(super) fn tag(acc: &IAccessible) -> Option<String> {
        attr(acc, "tag")
    }
    pub(super) fn attr(acc: &IAccessible, key: &str) -> Option<String> {
        unsafe {
            let extended = acc
                .cast::<IAccessible22>()
                .or_else(|_| {
                    acc.cast::<IServiceProvider>()?
                        .QueryService::<IAccessible22>(&IAccessible::IID)
                })
                .ok()?;
            let requested = BSTR::from(key);
            let mut value = VARIANT::default();
            // The IID was verified by COM, both arguments live through the call.
            (extended.vtable().attribute)(extended.as_raw(), requested.as_ptr(), &mut value)
                .ok()
                .ok()?;
            let tag = BSTR::try_from(&value).ok()?;
            Some(tag.to_string())
        }
    }
    pub(super) fn from_window(hwnd: HWND) -> Option<IAccessible> {
        unsafe {
            let mut raw = std::ptr::null_mut();
            AccessibleObjectFromWindow(hwnd, OBJID_CLIENT.0 as u32, &IAccessible::IID, &mut raw)
                .ok()?;
            if raw.is_null() {
                return None;
            }
            Some(IAccessible::from_raw(raw))
        }
    }
    pub(super) fn at(root: &IAccessible, x: i32, y: i32, bounds: RECT) -> Option<RECT> {
        use windows::Win32::System::Com::IDispatch;
        unsafe {
            let mut item = root.clone();
            for _ in 0..4 {
                let hit = item.accHitTest(x, y).ok()?;
                if i32::try_from(&hit).ok() == Some(0) {
                    break;
                }
                let child = IDispatch::try_from(&hit)
                    .or_else(|_| item.get_accChild(&hit))
                    .ok()?
                    .cast::<IAccessible>()
                    .ok()?;
                if child == item {
                    break;
                }
                item = child;
                if check(&item) == Some(true) {
                    let (mut left, mut top, mut width, mut height) = (0, 0, 0, 0);
                    item.accLocation(
                        &mut left,
                        &mut top,
                        &mut width,
                        &mut height,
                        &VARIANT::from(0i32),
                    )
                    .ok()?;
                    let area = RECT {
                        left,
                        top,
                        right: left.checked_add(width)?,
                        bottom: top.checked_add(height)?,
                    };
                    if !usable_video(area, bounds)
                        || x < left
                        || y < top
                        || x >= area.right
                        || y >= area.bottom
                    {
                        return None;
                    }
                    return Some(area);
                }
            }
        }
        None
    }
}
/// Probe only a few points of the chosen browser for an actual video tag.
/// No image pixels, document text or URLs are requested. MSAA hit testing
/// uses screen coordinates relative to the selected browser's own provider.
pub fn visible_video(source: isize) -> Option<RECT> {
    let target = Target::new(source)?;
    let mut bounds = RECT::default();
    unsafe {
        GetWindowRect(target.hwnd, &mut bounds).ok()?;
    }
    let root = media_tag::from_window(target.hwnd)?;
    let start = Instant::now();
    let mut result: Option<RECT> = None;
    for (px, py) in [(50, 53), (33, 46), (66, 48), (50, 68), (39, 34)] {
        if start.elapsed() > Duration::from_millis(380) || !target.valid() {
            break;
        }
        let x = bounds.left + (bounds.right - bounds.left) * px / 100;
        let y = bounds.top + (bounds.bottom - bounds.top) * py / 100;
        if result.is_some_and(|r| x >= r.left && x < r.right && y >= r.top && y < r.bottom) {
            continue;
        }
        if let Some(video) = media_tag::at(&root, x, y, bounds) {
            if result.is_some_and(|r| r != video) {
                return None;
            }
            result = Some(video);
        }
    }
    let mut after = RECT::default();
    unsafe {
        GetWindowRect(target.hwnd, &mut after).ok()?;
    }
    if !target.valid() || bounds != after {
        return None;
    }
    result
}
fn usable_video(r: RECT, bounds: RECT) -> bool {
    let w = r.right.saturating_sub(r.left);
    let h = r.bottom.saturating_sub(r.top);
    w >= 128
        && h >= 72
        && w <= 16384
        && h <= 16384
        && w * 4 >= h
        && h * 4 >= w
        && r.left >= bounds.left
        && r.top >= bounds.top
        && r.right <= bounds.right
        && r.bottom <= bounds.bottom
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tab_alerts_survive_localization_but_plain_titles_are_ignored() {
        assert_eq!(
            audible_title("电影 - 正在播放音频"),
            Some(("电影".into(), false))
        );
        assert_eq!(
            audible_title("标签页“视频：音频正在播放”正在使用 48 MB 内存"),
            Some(("视频".into(), false))
        );
        assert_eq!(
            audible_title("剧集 - 正在以画中画模式播放视频"),
            Some(("剧集".into(), true))
        );
        assert_eq!(audible_title("视频：已静音"), None);
        assert_eq!(audible_title("正在播放音频"), None);
        assert_eq!(
            audible_title("Поток: воспроизводится аудио"),
            Some(("Поток".into(), false))
        );
        assert_eq!(
            audible_title("Вкладка \"Поток: воспроизводится аудио\" использует 45 МБ памяти"),
            Some(("Поток".into(), false))
        );
        assert_eq!(
            audible_title("Live - Audio playing"),
            Some(("Live".into(), false))
        );
        assert_eq!(
            audible_title("Clip - Video playing in picture-in-picture mode"),
            Some(("Clip".into(), true))
        );
        assert_eq!(
            audible_title("Поток: видео воспроизводится в режиме \"Картинка в картинке\""),
            Some(("Поток".into(), true))
        );
        for s in [
            "Silent",
            "Mail - Audio muted",
            "Новая вкладка",
            "Плеер: воспроизводится аудио сейчас",
            " - Audio playing",
        ] {
            assert_eq!(audible_title(s), None);
        }
    }
    #[test]
    fn allow_only_bounded_video_rectangles() {
        let w = RECT {
            left: 10,
            top: 25,
            right: 1100,
            bottom: 690,
        };
        let r = RECT {
            left: 30,
            top: 145,
            right: 990,
            bottom: 685,
        };
        assert!(usable_video(r, w));
        assert!(!usable_video(RECT { top: 0, ..r }, w));
        assert!(!usable_video(RECT { right: 1101, ..r }, w));
        assert!(!usable_video(RECT { bottom: 165, ..r }, w));
        assert!(!usable_video(
            RECT {
                left: i32::MIN,
                right: i32::MAX,
                ..r
            },
            w
        ));
    }
    #[test]
    fn browser_selection_checks_class_and_executable() {
        assert_eq!(
            browser_for(r"C:\Program Files\Chrome\chrome.EXE", "Chrome_WidgetWin_1"),
            Some(Browser::Chromium)
        );
        assert_eq!(
            browser_for(
                r"C:\Yandex\YandexBrowser\Application\browser.exe",
                "Chrome_WidgetWin_1"
            ),
            Some(Browser::Chromium)
        );
        assert_eq!(
            browser_for("firefox.exe", "MozillaWindowClass"),
            Some(Browser::Firefox)
        );
        assert_eq!(browser_for("firefox.exe", "Chrome_WidgetWin_1"), None);
        assert_eq!(browser_for("browser.exe", "Chrome_WidgetWin_1"), None);
        assert_eq!(browser_for("other.exe", "Chrome_WidgetWin_1"), None);
    }
    #[test]
    fn firefox_requires_exact_active_title() {
        assert!(firefox_match("Север — Mozilla Firefox", "Север"));
        assert!(!firefox_match("Север 2 — Mozilla Firefox", "Север"));
        assert!(!firefox_match("Север — Mozilla Firefox", ""));
        assert!(!firefox_match(
            "Север — Mozilla Firefox (Private Browsing)",
            "Север"
        ));
        assert!(!firefox_match("Север — Firefox", "Сев…"));
    }
    #[test]
    fn allowed_branches_exclude_sites_and_tab_lists() {
        for role in [
            UIA_DocumentControlTypeId,
            UIA_TabControlTypeId,
            UIA_TabItemControlTypeId,
            UIA_EditControlTypeId,
            UIA_HyperlinkControlTypeId,
            UIA_MenuControlTypeId,
        ] {
            assert!(!safe_container(role, false));
            assert!(!safe_container(role, true));
        }
        for class in [
            "BookmarkBarView",
            "WebView",
            "ExtensionsToolbarContainer",
            "TabStrip",
            "OmniboxView",
        ] {
            assert!(excluded(class));
        }
        assert!(media_anchor("MediaToolbarButtonView", ""));
        assert!(!media_anchor("Button", ""));
    }
    #[test]
    fn controls_require_exact_names_and_directions() {
        assert!(excluded("Chrome_WidgetWin_1"));
        assert!(excluded("ContentsContainerView"));
        assert!(!excluded("MediaItemUIView"));
        assert!(toolbar_label(
            "Управляйте воспроизведением музыки, видео и других медиафайлов"
        ));
        assert!(dialog_label("Управление медиаконтентом"));
        assert!(toolbar_label("控制您的音乐、视频等内容"));
        assert!(dialog_label("媒体控件"));
        assert_eq!(pip_label("进入“画中画”模式"), Some(Pip::Enter));
        assert_eq!(pip_label("退出画中画"), Some(Pip::Exit));
        assert_eq!(pip_label("画中画"), Some(Pip::Toggle));
        assert_eq!(pip_label("允许自动进入画中画模式"), None);
        assert_eq!(pip_label("Enter Picture-in-Picture"), Some(Pip::Enter));
        assert_eq!(
            pip_label("Включить режим «Картинка в картинке»"),
            Some(Pip::Enter)
        );
        assert_eq!(pip_label("Картинка в картинке"), Some(Pip::Toggle));
        assert_eq!(
            pip_label("Выйти из режима \"Картинка в картинке\""),
            Some(Pip::Exit)
        );
        assert_eq!(pip_label("Exit Picture-in-Picture"), Some(Pip::Exit));
        assert_eq!(pip_label("Enable automatic picture-in-picture"), None);
        assert_eq!(pip_label("Enter picture-in-picture and allow"), None);
    }
    #[test]
    fn exit_requires_one_exact_matching_mini_marker() {
        let active = ("Серия 12 - YouTube".to_owned(), true);
        let audio = ("Серия 1".to_owned(), false);
        assert!(sole_active_tab(
            &[audio.clone(), active.clone()],
            "серия  12"
        ));
        assert!(sole_active_tab(
            std::slice::from_ref(&active),
            "Серия 12 - YouTube"
        ));
        assert!(!sole_active_tab(std::slice::from_ref(&active), "Серия 1"));
        assert!(!sole_active_tab(std::slice::from_ref(&active), "Серия 12…"));
        assert!(!sole_active_tab(&[audio], "Серия 1"));
        assert!(!sole_active_tab(&[active.clone(), active], "Серия 12"));
        assert!(!sole_active_tab(&[], "Серия 12"));
        assert!(!exit_pip(0, "Серия 12", 0));
        assert!(!exit_pip(1, "Серия 12", 1));
    }
    #[test]
    fn ambiguous_cards_never_trigger_actions() {
        let one = Card {
            matches: 1,
            actions: vec![7],
        };
        assert_eq!(select_action(&[Card::default(), one.clone()]), Some(7));
        assert_eq!(select_action(&[one.clone(), one]), None);
        assert_eq!(
            select_action(&[Card {
                matches: 0,
                actions: vec![1]
            }]),
            None
        );
        assert_eq!(
            select_action(&[Card {
                matches: 1,
                actions: vec![1, 2]
            }]),
            None
        );
        assert_eq!(
            select_action(&[Card {
                matches: 2,
                actions: vec![1]
            }]),
            None
        );
        assert_eq!(
            select_action(&[
                Card {
                    matches: 1,
                    actions: vec![]
                },
                Card {
                    matches: 0,
                    actions: vec![1]
                }
            ]),
            None
        );
    }
}
