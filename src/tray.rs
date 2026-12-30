//! The visible and overflow notification buttons belong to Explorer. Build an
//! independent menu. Never unhide the system taskbar to handle a click.
mod grid;
mod hidden;
mod input;
mod order;
mod view;
use crate::{bar::Async, i18n::pick, shell, tray_art, ui::*};
use std::{
    collections::HashSet,
    hash::{DefaultHasher, Hash, Hasher},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::Duration,
};
use windows::{
    Win32::{
        System::{Com::*, Variant::*},
        UI::{Accessibility::*, WindowsAndMessaging::*},
    },
    core::{Interface, w},
};

#[derive(Clone)]
pub struct Item {
    pub key: u64,
    pub name: String,
    pub icon: Option<Image>,
    token: Option<u64>,
    live_unique: bool,
}
struct Element {
    node: IUIAutomationElement,
    key: u64,
    name: String,
    host: (isize, u32),
}
impl Element {
    fn alive(&self) -> bool {
        unsafe {
            self.node.CurrentIsEnabled().is_ok_and(|v| v.as_bool())
                && self
                    .node
                    .CurrentName()
                    .is_ok_and(|s| compatible(&self.name, &label(&s.to_string())))
        }
    }
}
fn label(text: &str) -> String {
    // Keep an app's first line separate from changing status text. The tile
    // has room for the name and the footer can display the rest on one line.
    text.lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
        .chars()
        .take(240)
        .collect()
}
fn item_key(id: &str) -> Option<u64> {
    id.strip_prefix("tray:item:")?.parse().ok()
}
fn enumerate(api: &IUIAutomation) -> Option<Vec<Element>> {
    unsafe {
        let taskbar = shell::tray()?;
        let owner = shell::pid(taskbar);
        if owner == 0 {
            return None;
        }
        let overflow = FindWindowW(w!("TopLevelWindowForOverflowXamlIsland"), None)
            .ok()
            .filter(|w| shell::pid(*w) == owner);
        let filter = api
            .CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from("NotifyItemIcon"))
            .ok()?;
        let mut entries = Vec::new();
        for host in overflow.into_iter().chain([taskbar]) {
            let bridge = FindWindowExW(
                Some(host),
                None,
                w!("Windows.UI.Composition.DesktopWindowContentBridge"),
                None,
            )
            .ok()
            .unwrap_or(host);
            if shell::pid(bridge) != owner {
                continue;
            }
            let Ok(nodes) = api
                .ElementFromHandle(bridge)
                .and_then(|root| root.FindAll(TreeScope_Descendants, &filter))
            else {
                continue;
            };
            for i in 0..nodes.Length().unwrap_or(0).min(256) {
                let Ok(node) = nodes.GetElement(i) else {
                    continue;
                };
                if node.CurrentClassName().unwrap_or_default() != "SystemTray.NormalButton"
                    || !node.CurrentIsEnabled().unwrap_or_default().as_bool()
                {
                    continue;
                }
                let name = label(&node.CurrentName().unwrap_or_default().to_string());
                if name.is_empty() {
                    continue;
                }
                let mut hash = DefaultHasher::new();
                (host.0 as isize, owner, i, &name).hash(&mut hash);
                entries.push(Element {
                    node,
                    key: hash.finish(),
                    name,
                    host: (host.0 as isize, owner),
                });
            }
        }
        Some(entries)
    }
}
fn title(text: &str) -> &str {
    text.split(['·', '|']).next().unwrap_or_default().trim()
}

// A progress suffix can change between pressing and releasing the button.
// Only drop a final, separate 0…100% number. Instance names stay distinct.
fn progress_head(text: &str) -> Option<&str> {
    let (head, value) = text.strip_suffix('%')?.trim_end().rsplit_once(' ')?;
    (!head.is_empty()
        && value.bytes().all(|c| c.is_ascii_digit())
        && value.parse::<u8>().is_ok_and(|n| n <= 100))
    .then_some(head)
}

fn compatible(a: &str, b: &str) -> bool {
    let (first, second) = (title(a), title(b));
    a == b
        || (!first.is_empty() && first == second)
        || progress_head(first).is_some_and(|head| progress_head(second) == Some(head))
}

fn same_object(api: &IUIAutomation, a: &Element, b: &Element) -> Option<bool> {
    if a.host != b.host {
        return Some(false);
    }
    unsafe {
        api.CompareElements(&a.node, &b.node)
            .ok()
            .map(|value| value.as_bool())
    }
}

// A changing status line or a move between slots must not retarget a click.
// The name only narrows the search. UI Automation confirms the exact object.
fn same_node<'a>(
    api: &IUIAutomation,
    known: &Element,
    entries: &'a [Element],
) -> Option<&'a Element> {
    let mut found = None;
    for row in entries {
        if compatible(&known.name, &row.name) && same_object(api, known, row)? {
            if found.is_some() {
                return None;
            }
            found = Some(row);
        }
    }
    found
}

fn bind_keys(api: &IUIAutomation, old: &[Element], rows: &mut [Element], serial: &mut u64) {
    // The UI can still be displaying an earlier snapshot while a refresh is
    // queued. Never recycle its hit target for another button in the same slot.
    let mut used = HashSet::new();
    for row in rows {
        row.key = match same_node(api, row, old) {
            Some(previous) if used.insert(previous.key) => previous.key,
            _ => {
                *serial += 1;
                *serial
            }
        };
    }
}

fn apply(
    api: &IUIAutomation,
    active: &[Element],
    key: u64,
    menu: bool,
) -> Result<(), &'static str> {
    let changed = crate::i18n::tr("Значок изменился. Обновите список.");
    let known = active
        .iter()
        .find(|e| e.key == key && e.alive())
        .ok_or(changed)?;
    let fresh = enumerate(api).ok_or(changed)?;
    let target = same_node(api, known, &fresh).ok_or(changed)?;
    unsafe {
        if menu {
            target
                .node
                .cast::<IUIAutomationElement3>()
                .and_then(|e| e.ShowContextMenu())
                .map_err(|_| {
                    pick(
                        "Меню приложения недоступно",
                        "This app’s menu is unavailable",
                        "此应用的菜单不可用",
                    )
                })
        } else if let Ok(invoke) = target
            .node
            .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
        {
            invoke
                .Invoke()
                .map_err(|_| crate::i18n::tr("Значок трея больше недоступен"))
        } else {
            // Choose one available action. A failed Invoke may already have
            // reached the owner, so never follow it with another attempt.
            target
                .node
                .GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(
                    UIA_LegacyIAccessiblePatternId,
                )
                .and_then(|p| p.DoDefaultAction())
                .map_err(|_| crate::i18n::tr("Значок трея больше недоступен"))
        }
    }
}
enum Request {
    Action {
        key: u64,
        menu: bool,
        keep_open: bool,
    },
    Refresh,
    Suspend(HashSet<u64>),
    Resume(Sender<Vec<Item>>),
}
struct Connection {
    tx: Sender<Request>,
    rx: Receiver<Vec<Item>>,
}
fn collect_items(api: &IUIAutomation, entries: &[Element]) -> Vec<Item> {
    let names = entries.iter().map(|e| e.name.clone()).collect::<Vec<_>>();
    entries
        .iter()
        .zip(tray_art::icons(&names))
        .map(|(row, art)| Item {
            key: row.key,
            name: row.name.clone(),
            icon: art.icon,
            token: art.token,
            live_unique: same_node(api, row, entries).is_some(),
        })
        .collect()
}
fn run(
    api: &IUIAutomation,
    clicks: Receiver<Request>,
    mut updates: Sender<Vec<Item>>,
    done: Sender<Async>,
) {
    let mut existing = Vec::<Element>::new();
    let mut fingerprint = Vec::new();
    let mut serial = 0;
    let mut first = true;
    loop {
        let mut entries = enumerate(api).unwrap_or_default();
        if first
            || !entries
                .iter()
                .map(|row| row.key)
                .eq(fingerprint.iter().copied())
            || entries
                .iter()
                .zip(&existing)
                .any(|(a, b)| same_object(api, a, b) != Some(true))
        {
            fingerprint = entries.iter().map(|row| row.key).collect();
            if first {
                existing.retain(Element::alive);
            }
            bind_keys(api, &existing, &mut entries, &mut serial);
            let rows = collect_items(api, &entries);
            // The caller can close the menu immediately after queueing an
            // action. Always collect a queued click, even during a refresh.
            let _ = updates.send(rows);
            existing = std::mem::take(&mut entries);
            first = false;
        }
        match clicks.recv_timeout(Duration::from_millis(2200)) {
            Ok(Request::Action {
                key,
                menu,
                keep_open,
            }) => {
                let ok = apply(api, &existing, key, menu);
                let _ = done.send(Async::Tray(ok));
                if !keep_open {
                    break;
                }
            }
            Ok(Request::Refresh) => first = true,
            Ok(Request::Suspend(keys)) => {
                // Keep only the live UIA objects for session-only hides, on
                // their owning COM thread. No polling while the tray is closed.
                drop(entries);
                existing.retain(|row| keys.contains(&row.key));
                let Ok(Request::Resume(next)) = clicks.recv() else {
                    break;
                };
                updates = next;
                first = true;
            }
            Ok(Request::Resume(_)) => break,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}
#[derive(Default)]
pub struct Tray {
    session: Option<Connection>,
    suspended: Option<Sender<Request>>,
    temporary: HashSet<u64>,
    pub items: Vec<Item>,
    pub page: usize,
    ready: bool,
    order: order::Order,
    snapshot: Vec<Item>,
    hidden: hidden::Hidden,
    managing: bool,
    selected: Option<usize>,
    drag: Option<grid::Drag>,
    tap: Option<input::Tap>,
    deferred: Option<Vec<Item>>,
}
impl Tray {
    pub fn close(&mut self) {
        let suspended = match self.session.take() {
            Some(c)
                if !self.temporary.is_empty()
                    && c.tx.send(Request::Suspend(self.temporary.clone())).is_ok() =>
            {
                Some(c.tx)
            }
            Some(_) => None,
            None => self.suspended.take(),
        };
        let temporary = if suspended.is_some() {
            std::mem::take(&mut self.temporary)
        } else {
            HashSet::new()
        };
        *self = Self {
            suspended,
            temporary,
            hidden: std::mem::take(&mut self.hidden),
            ..Default::default()
        };
    }
    pub fn refresh(&self) {
        if let Some(c) = &self.session {
            let _ = c.tx.send(Request::Refresh);
        }
    }
    pub fn open(&mut self, done: Sender<Async>) {
        self.close();
        let dir = crate::config::Config::path();
        self.order = order::Order::open(&dir);
        self.hidden = hidden::Hidden::open(&dir);
        if self.resume() {
            return;
        }
        let (tx, clicks) = mpsc::channel();
        let (updates, rx) = mpsc::channel();
        self.session = Some(Connection { tx, rx });
        let _ = thread::Builder::new()
            .name("tray-items".into())
            .spawn(move || unsafe {
                if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
                    return;
                }
                if let Ok(api) = CoCreateInstance::<_, IUIAutomation2>(
                    &CUIAutomation8,
                    None,
                    CLSCTX_INPROC_SERVER,
                ) {
                    let _ = api.SetConnectionTimeout(600);
                    let _ = api.SetTransactionTimeout(600);
                    run(&api, clicks, updates, done);
                }
                CoUninitialize();
            });
    }
    fn resume(&mut self) -> bool {
        if let Some(tx) = self.suspended.take() {
            let (updates, rx) = mpsc::channel();
            if tx.send(Request::Resume(updates)).is_ok() {
                self.session = Some(Connection { tx, rx });
                return true;
            }
        }
        // A new worker starts its hit IDs from scratch.
        self.temporary.clear();
        false
    }
    fn replace(&mut self, mut rows: Vec<Item>) {
        self.order.apply(&mut rows);
        self.temporary.retain(|key| {
            rows.iter()
                .any(|row| row.key == *key && row.live_unique && row.token.is_none())
        });
        self.snapshot = rows;
        self.project();
        self.ready = true;
    }
    pub fn focus_first(&mut self) {
        self.tap = None;
        self.page = 0;
        self.selected = Some(0);
    }
    pub fn poll(&mut self) -> bool {
        let Some(c) = &self.session else { return false };
        match c.rx.try_recv() {
            Ok(rows) => {
                self.deferred = Some(c.rx.try_iter().last().unwrap_or(rows));
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.close();
                self.ready = true;
                return true;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
        // Never replace a target between taps or during a drag. Retain at
        // most one snapshot even if a status icon changes continuously.
        if self.drag.is_none()
            && self.tap.is_none()
            && let Some(rows) = self.deferred.take()
        {
            self.replace(rows);
            return true;
        }
        false
    }
    fn activate(&self, key: u64, menu: bool, keep_open: bool) -> bool {
        self.items.iter().any(|e| e.key == key)
            && self.ready
            && self.session.as_ref().is_some_and(|c| {
                c.tx.send(Request::Action {
                    key,
                    menu,
                    keep_open: keep_open || !self.temporary.is_empty(),
                })
                .is_ok()
            })
    }
    pub fn scroll(&mut self, delta: i32) {
        self.tap = None;
        self.page = (self.page as i32 + delta)
            .rem_euclid(self.items.len().div_ceil(PER_PAGE).max(1) as i32)
            as usize;
        if let Some(i) = self.selected {
            self.selected =
                Some((self.page * PER_PAGE + i % PER_PAGE).min(self.items.len().saturating_sub(1)));
        }
    }
    pub fn demo(&mut self) {
        *self = Self::default();
        let rows = [
            "Облако",
            "Заметки",
            "Мышь",
            "Камера",
            "Дисплей",
            "Графика",
            "Обновления",
            "Наушники",
        ]
        .into_iter()
        .enumerate()
        .map(|(i, s)| Item {
            key: i as _,
            name: crate::i18n::tr(s).into(),
            icon: None,
            token: Some(i as u64),
            live_unique: false,
        })
        .collect();
        self.replace(rows);
    }
    fn glyph(ui: &mut Ui, item: &Item, x: f32, y: f32) {
        if let Some(icon) = &item.icon {
            ui.app_icon(x, y, 24., icon);
        } else {
            ui.rect(x, y, 24., 24., 8., 0xff413955);
            ui.raw_center(
                x,
                y,
                24.,
                24.,
                &item.name.chars().take(1).collect::<String>().to_uppercase(),
                14.,
                ui.accent,
                600,
            );
        }
    }

    pub fn draw(&self, ui: &mut Ui) {
        let w = ui.width;
        view::header(self, ui);
        if self.items.is_empty() {
            view::empty(self, ui);
            if self.managing && self.hidden_count() > 0 {
                view::management_footer(self, ui, w - 4., None);
            }
        } else {
            let mut active = self.selected.and_then(|i| self.items.get(i));
            for (i, physical) in self
                .items
                .iter()
                .skip(self.page * PER_PAGE)
                .take(PER_PAGE)
                .enumerate()
            {
                let slot = i + self.page * PER_PAGE;
                let tile = grid::cell(w, slot);
                let Rect { x, y, w: side, h } = tile;
                let id = format!("tray:item:{}", physical.key);
                let hovered = ui.hover == id && self.drag.is_none();
                let selected = self.selected == Some(slot);
                let hidden = self.managing && self.is_hidden(physical);
                if hovered {
                    active = Some(physical)
                }
                ui.rect(
                    x,
                    y,
                    side,
                    h,
                    14.,
                    if hovered || selected {
                        (ui.accent & 0x00ff_ffff) | 0x3000_0000
                    } else if hidden {
                        0x55000000
                    } else {
                        CARD
                    },
                );
                if self.drag.is_some() {
                    ui.hit(&id, x, y, side, h, "");
                } else if self.managing {
                    ui.button(&id, x, y, side, h, 14., view::tip(physical, hidden));
                } else {
                    ui.button(&id, x, y, side, h, 14., "");
                }
                if selected {
                    ui.rect(x + side * 0.5 - 11., y + h - 4., 22., 2.5, 1.25, ui.accent);
                }
                let Some(item) = self.preview(slot) else {
                    ui.rect(x, y, side, h, 14., (ui.accent & 0x00ff_ffff) | 0x4400_0000);
                    continue;
                };
                Self::glyph(ui, item, x + side * 0.5 - 12., y + 9.);
                if self.managing {
                    view::mark(ui, tile, item, hidden);
                }
                let s = title(&item.name);
                let short = if s.chars().count() > 10 {
                    format!("{}…", s.chars().take(8).collect::<String>())
                } else {
                    s.to_owned()
                };
                let ink = if hidden { GREY } else { WHITE };
                ui.raw_center(x + 3., y + 36., side - 6., 21., &short, 10.8, ink, 500);
            }
            if let Some(drag) = &self.drag
                && drag.movable
                && drag.dst.is_some()
                && let Some(item) = self.items.get(drag.src)
            {
                let x = drag.pointer.0.clamp(22., w - 22.);
                let y = drag.pointer.1.clamp(58., 160.);
                ui.rect(x - 21., y - 19., 42., 42., 14., 0x55000000);
                ui.rect(x - 20., y - 20., 40., 40., 13., 0xff3d394c);
                Self::glyph(ui, item, x - 12., y - 12.);
            }
            let pages = self.items.len().div_ceil(PER_PAGE);
            let mut right = w - 4.;
            if pages > 1 {
                for (id, g, x) in [
                    ("tray:prev", "\u{e76b}", w - 86.),
                    ("tray:next", "\u{e76c}", w - 26.),
                ] {
                    ui.button(id, x, 186., 26., 28., 9., "");
                    ui.icon(x, 186., 26., 28., g, 12., WHITE);
                }
                ui.center(
                    w - 60.,
                    186.,
                    34.,
                    28.,
                    &format!("{}/{}", self.page + 1, pages),
                    11.5,
                    GREY,
                    500,
                );
                right = w - 90.;
            }
            if self.managing {
                view::management_footer(self, ui, right, active);
                return;
            }
            ui.raw_text(
                3.,
                184.,
                right - 4.,
                30.,
                self.drag
                    .as_ref()
                    .map(grid::Drag::hint)
                    .map(crate::i18n::tr)
                    .or_else(|| active.map(|e| e.name.as_str()))
                    .unwrap_or_else(|| crate::i18n::tr("Перетащите значок · ПКМ открывает меню")),
                12.,
                GREY,
                400,
            );
        }
    }
}
const PER_PAGE: usize = 10;
#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::{Foundation::*, System::LibraryLoader::GetModuleHandleW, UI::Shell::*};
    const CALLBACK: u32 = WM_APP + 112;
    static EVENTS: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());
    struct TestIcon(NOTIFYICONDATAW);
    impl Drop for TestIcon {
        fn drop(&mut self) {
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &self.0);
                let _ = DestroyWindow(self.0.hWnd);
            }
        }
    }
    unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if msg == CALLBACK {
            EVENTS.lock().unwrap().push((l.0 & 65535) as u32);
        }
        unsafe { DefWindowProcW(h, msg, w, l) }
    }
    fn receive(ms: u64) -> Vec<u32> {
        let start = std::time::Instant::now();

        while start.elapsed() < Duration::from_millis(ms) {
            unsafe {
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
            thread::sleep(Duration::from_millis(6));
        }
        std::mem::take(&mut *EVENTS.lock().unwrap())
    }
    #[test]
    fn status_updates_do_not_collapse_unrelated_instance_names() {
        assert!(compatible("Aurora · paused", "Aurora · active"));
        assert!(compatible("Cloud — 7%", "Cloud — 84 %"));
        assert!(compatible("云盘 12%", "云盘 100%"));
        assert!(!compatible("Cloud A — 7%", "Cloud B — 8%"));
        assert!(!compatible("Account 1", "Account 2"));
        assert!(!compatible("Cloud 7%", "Cloud 377%"));
        assert!(!compatible("Cloud", "My Cloud"));
        assert!(!compatible("Cloud 12%", "Cloud status"));
    }

    #[test]
    fn focus_waits_for_the_first_snapshot_and_tracks_the_same_icon_only() {
        assert_eq!(
            label("  Север \t Про \r\n\r\nГотово   25%  "),
            "Север Про · Готово 25%"
        );
        let mut tray = Tray::default();
        let entry = |key, token| Item {
            key,
            token: Some(token),
            live_unique: false,
            name: "Тест".into(),
            icon: None,
        };
        tray.focus_first();
        tray.replace(vec![entry(71, 1), entry(72, 2)]);
        assert_eq!(tray.selected, Some(0));
        tray.replace(vec![entry(73, 2), entry(74, 1)]);
        assert_eq!(tray.selected, Some(1));
        tray.replace(vec![entry(75, 2)]);
        assert!(tray.selected.is_none());
        assert!(!tray.activate(75, false, false));
        tray.close();
        assert!(tray.items.is_empty() && tray.session.is_none());
    }

    #[test]
    fn demo_has_no_worker_and_drag_keeps_original_hit_targets() {
        let mut tray = Tray::default();
        tray.demo();
        let draw = |tray: &Tray| {
            let (w, h) = crate::layout::body("tray");
            let mut ui = Ui::new(w, h, 0xffaa88ee);
            tray.draw(&mut ui);
            ui.hits
                .into_iter()
                .filter(|hit| hit.id.starts_with("tray:item:"))
                .map(|hit| (hit.id, hit.rect))
                .collect::<Vec<_>>()
        };
        let before = draw(&tray);
        assert_eq!(before.len(), 8);
        tray.begin_drag(&before[4].0, before[4].1);
        tray.follow_drag(before[5].1.x + 10., before[5].1.y + 10.);
        assert_eq!(draw(&tray), before);
        tray.finish_drag(true).unwrap();
        assert_eq!(draw(&tray)[5].0, before[4].0);
        assert!(!tray.activate(4, false, true));
        assert!(!tray.activate(4, true, false));
        assert!(tray.session.is_none());
    }
    #[test]
    fn dragging_defers_status_updates_until_the_destination_is_committed() {
        let mut tray = Tray::default();
        tray.demo();
        let (updates, rx) = mpsc::channel();
        let (tx, _requests) = mpsc::channel();
        tray.session = Some(Connection { tx, rx });
        tray.begin_drag("tray:item:0", grid::cell(354., 0));
        tray.follow_drag(105., 75.);
        for i in 1..=4 {
            let mut rows = tray.items.clone();
            rows[0].name = format!("Обновление {i}");
            updates.send(rows).unwrap();
        }
        assert!(!tray.poll());
        assert_eq!(tray.items[0].name, "Облако");
        tray.finish_drag(true).unwrap();
        assert!(tray.poll());
        assert_eq!(tray.items[1].name, "Обновление 4");
        assert!(!tray.poll());
    }
    #[test]
    #[ignore = "Registers only one temporary notification icon for the integration test"]
    fn own_notification_actions() {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
            let start = std::time::Instant::now();
            let instance = HINSTANCE(GetModuleHandleW(None).unwrap().0);
            let cls = w!("Taskbar.NotificationTest.3");
            let spec = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: instance,
                lpszClassName: cls,
                ..Default::default()
            };
            assert_ne!(RegisterClassW(&spec), 0);
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                cls,
                cls,
                WS_POPUP,
                0,
                0,
                16,
                16,
                None,
                None,
                Some(instance),
                None,
            )
            .unwrap();
            let serial = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let memo = format!("Проверка трея {serial}");
            let mut item = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: 4451,
                hIcon: LoadIconW(None, IDI_APPLICATION).unwrap(),
                uCallbackMessage: CALLBACK,
                uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
                ..Default::default()
            };
            for (p, c) in item.szTip.iter_mut().zip(memo.encode_utf16()) {
                *p = c;
            }
            assert!(Shell_NotifyIconW(NIM_ADD, &item).as_bool());
            let _guard = TestIcon(item);
            let api: IUIAutomation =
                CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).unwrap();
            let (rows, key) = loop {
                receive(125);
                let rows = enumerate(&api).unwrap_or_default();
                if let Some(key) = rows.iter().find(|e| e.name == memo).map(|e| e.key) {
                    break (rows, key);
                }
                if start.elapsed() > Duration::from_secs(5) {
                    panic!("Temporary tray icon not present")
                }
            };
            let mut items = collect_items(&api, &rows);
            order::Order::default().apply(&mut items);
            println!(
                "tray capacity={} stable={}",
                rows.len(),
                items.iter().filter(|row| row.token.is_some()).count()
            );
            let mut ok = true;
            for menu in [false, true] {
                let result = apply(&api, &rows, key, menu).is_ok();
                let messages = receive(680);
                let delivered = messages.iter().any(|m| {
                    if menu {
                        *m == WM_CONTEXTMENU || *m == WM_RBUTTONUP
                    } else {
                        *m == WM_LBUTTONUP || *m == NIN_SELECT
                    }
                });
                println!(
                    "context={menu} invoked={result} delivered={delivered} events={messages:?}"
                );
                ok &= result && delivered;
            }
            // Probe the *test* icon only. UIA exposes an Invoke operation,
            // not a distinct double-click method. Never infer equivalence
            // from two successful COM calls: inspect the owner's callback.
            if ok {
                let _ = receive(390);
                let node = &rows
                    .iter()
                    .find(|row| row.key == key && row.name == memo)
                    .unwrap()
                    .node;
                if let Ok(invoke) =
                    node.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                    && node.CurrentName().is_ok_and(|s| s == memo.as_str())
                {
                    let sent = invoke.Invoke().is_ok() && invoke.Invoke().is_ok();
                    let pair = receive(1100);
                    println!(
                        "test icon pair sent={sent} double={} events={pair:?}",
                        pair.contains(&WM_LBUTTONDBLCLK)
                    );
                }
                if let Ok(legacy) = node
                    .GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(
                        UIA_LegacyIAccessiblePatternId,
                    )
                    && node.CurrentName().is_ok_and(|s| s == memo.as_str())
                {
                    let sent = legacy.DoDefaultAction().is_ok();
                    let events = receive(750);
                    println!(
                        "test icon default sent={sent} double={} events={events:?}",
                        events.contains(&WM_LBUTTONDBLCLK)
                    );
                }
            }
            drop(_guard);
            drop(rows);
            drop(api);
            CoUninitialize();
            assert!(ok);
        }
    }
}
