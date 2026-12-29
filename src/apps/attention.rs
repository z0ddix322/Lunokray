//! Shell attention requests and conservative counters from the existing task snapshot.
//! No notification access, cross-process callbacks, title cache or disk state.
use super::{Apps, Group, Window, os};
use std::{
    cell::RefCell,
    collections::HashMap,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        System::Threading::GetCurrentThreadId,
        UI::WindowsAndMessaging::{
            DeregisterShellHookWindow, GetWindowThreadProcessId, HSHELL_HIGHBIT, HSHELL_REDRAW,
            HSHELL_WINDOWACTIVATED, HSHELL_WINDOWDESTROYED, HSHELL_WINDOWREPLACED,
            RegisterShellHookWindow, RegisterWindowMessageW,
        },
    },
    core::w,
};

// These two combined flags are defined by winuser.h.
const FLASH: u32 = HSHELL_HIGHBIT | HSHELL_REDRAW;
const FULLSCREEN_ACTIVE: u32 = HSHELL_HIGHBIT | HSHELL_WINDOWACTIVATED;
// A lost stop event must not leave the dock highlighted forever.
const EXPIRY: Duration = Duration::from_secs(90);

type Key = (isize, u32);
fn key(w: &Window) -> Key {
    (w.handle, w.pid)
}

struct Watch {
    key: Key,
    pending: Option<bool>,
}

struct Feed {
    host: HWND,
    message: u32,
    watches: Vec<Watch>,
}

thread_local! {
    static FEED: RefCell<Option<Feed>> = const { RefCell::new(None) };
}

/// Only the main window on this UI thread registers with the shell.
pub(crate) struct Listener(HWND);

fn owner(hwnd: HWND) -> (u32, u32) {
    let mut pid = 0;
    let tid = unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
    (pid, tid)
}

pub(crate) fn listen(hwnd: HWND) -> Option<Listener> {
    if hwnd.is_invalid()
        || owner(hwnd) != (std::process::id(), unsafe { GetCurrentThreadId() })
        || FEED.with(|f| f.borrow().is_some())
    {
        return None;
    }
    let message = unsafe { RegisterWindowMessageW(w!("SHELLHOOK")) };
    if message == 0 || !unsafe { RegisterShellHookWindow(hwnd) }.as_bool() {
        return None;
    }
    FEED.set(Some(Feed {
        host: hwnd,
        message,
        watches: Vec::new(),
    }));
    Some(Listener(hwnd))
}

impl Drop for Listener {
    fn drop(&mut self) {
        FEED.set(None);
        unsafe {
            let _ = DeregisterShellHookWindow(self.0);
        }
    }
}

/// Called by the host window procedure. No references to the application, and
/// unrelated shell messages (some of which carry pointers) are never inspected.
pub(crate) fn message(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> bool {
    if !(0xc000..=0xffff).contains(&msg) {
        return false;
    }
    FEED.try_with(|cell| {
        let Ok(mut feed) = cell.try_borrow_mut() else {
            return false;
        };
        let Some(feed) = feed.as_mut() else {
            return false;
        };
        if feed.host != hwnd || feed.message != msg {
            return false;
        }
        let Ok(kind) = u32::try_from(wp.0) else {
            return false;
        };
        feed.record(kind, lp.0, |h| owner(HWND(h as *mut _)).0)
    })
    .unwrap_or(false)
}

impl Feed {
    fn record(&mut self, kind: u32, handle: isize, live_pid: impl FnOnce(isize) -> u32) -> bool {
        let flash = match kind {
            FLASH => true,
            HSHELL_REDRAW
            | HSHELL_WINDOWACTIVATED
            | FULLSCREEN_ACTIVE
            | HSHELL_WINDOWDESTROYED
            | HSHELL_WINDOWREPLACED => false,
            _ => return false,
        };
        // One slot per known task. Incoming messages cannot grow the list.
        let Some(watch) = self.watches.iter_mut().find(|w| w.key.0 == handle) else {
            return false;
        };
        if flash && live_pid(handle) != watch.key.1 {
            return false;
        }
        watch.pending = Some(flash);
        true
    }

    fn sync(&mut self, windows: &[Window]) {
        if self
            .watches
            .iter()
            .map(|w| w.key)
            .eq(windows.iter().map(key))
        {
            return;
        }
        self.watches.clear();
        self.watches.extend(windows.iter().map(|w| Watch {
            key: key(w),
            pending: None,
        }));
    }
}

#[derive(Default)]
pub(super) struct Attention {
    requests: HashMap<Key, Instant>,
}

impl Attention {
    fn update(&mut self, feed: &mut Feed, windows: &[Window], front: isize, now: Instant) -> bool {
        let mut changed = false;
        for watch in &mut feed.watches {
            if let Some(on) = watch.pending.take() {
                if on && watch.key.0 != front && windows.iter().any(|w| key(w) == watch.key) {
                    changed |= self.requests.insert(watch.key, now).is_none();
                } else {
                    changed |= self.requests.remove(&watch.key).is_some();
                }
            }
        }
        feed.sync(windows);
        let before = self.requests.len();
        self.requests.retain(|id, since| {
            id.0 != front
                && now.saturating_duration_since(*since) < EXPIRY
                && windows.iter().any(|w| key(w) == *id)
        });
        changed || before != self.requests.len()
    }

    pub(super) fn indicators(&self, group: &Group) -> (bool, Option<u32>) {
        let highlighted = group
            .windows
            .iter()
            .any(|w| self.requests.contains_key(&key(w)));
        // A messenger often repeats the account total in every open window.
        let counter = group.windows.iter().filter_map(unread).max();
        (highlighted, counter)
    }
}

impl Apps {
    pub(super) fn poll_attention(&mut self) -> bool {
        if !self.interactive {
            return false;
        }
        FEED.with(|cell| {
            let mut slot = cell.borrow_mut();
            if let Some(feed) = slot.as_mut() {
                let front = if feed.watches.iter().any(|w| w.pending == Some(true)) {
                    // The worker snapshot can be one poll behind a focus change.
                    let h = os::foreground();
                    if h == 0 { self.front } else { os::root(h) }
                } else {
                    self.front
                };
                self.attention
                    .update(feed, &self.windows, front, Instant::now())
            } else {
                let changed = !self.attention.requests.is_empty();
                self.attention.requests.clear();
                changed
            }
        })
    }
}

#[derive(Clone, Copy)]
enum Client {
    Telegram,
    Chat(&'static str),
    Mail(&'static str),
}

fn client(w: &Window) -> Option<Client> {
    use Client::*;
    // Never infer identity from a caption, PWA name, tab title or shortcut.
    let binary = w.exe.rsplit('\\').next()?.to_ascii_lowercase();
    Some(match binary.as_str() {
        "telegram.exe" => Telegram,
        "whatsapp.exe" => Chat("WhatsApp"),
        "signal.exe" => Chat("Signal"),
        "discord.exe" | "discordptb.exe" | "discordcanary.exe" => Chat("Discord"),
        "slack.exe" => Chat("Slack"),
        "teams.exe" | "ms-teams.exe" => Chat("Teams"),
        "viber.exe" => Chat("Viber"),
        "outlook.exe" | "olk.exe" => Mail("Outlook"),
        "thunderbird.exe" => Mail("Thunderbird"),
        "hxoutlook.exe" => Mail("Mail"),
        // ApplicationFrameHost is shared by many unrelated packaged apps.
        "applicationframehost.exe" | "" => {
            let (package, _) = w.model.split_once('!')?;
            let (name, _) = package.rsplit_once('_')?;
            match name.to_ascii_lowercase().as_str() {
                "telegrammessengerllp.telegramdesktop" => Telegram,
                "5319275a.whatsappdesktop" => Chat("WhatsApp"),
                "msteams" => Chat("Teams"),
                "microsoft.outlookforwindows" => Mail("Outlook"),
                _ => return None,
            }
        }
        _ => return None,
    })
}

fn count(text: &str) -> Option<u32> {
    if text == "99+" {
        return Some(100);
    }
    if text.starts_with('0') || text.len() > 7 || !text.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

fn suffix(title: &str) -> Option<(&str, u32)> {
    let (label, digits) = title.strip_suffix(')')?.rsplit_once(" (")?;
    Some((label.trim(), count(digits)?))
}

fn unread(window: &Window) -> Option<u32> {
    let title = window.title.trim();
    if !title.contains('(') {
        return None;
    }
    let client = client(window)?;
    let named = |s: &str| match client {
        Client::Telegram => {
            s.eq_ignore_ascii_case("Telegram") || s.eq_ignore_ascii_case("Telegram Desktop")
        }
        Client::Chat(name) | Client::Mail(name) => {
            s.eq_ignore_ascii_case(name)
                || s.strip_prefix("Microsoft ")
                    .is_some_and(|s| s.eq_ignore_ascii_case(name))
                || (name == "Thunderbird" && s.eq_ignore_ascii_case("Mozilla Thunderbird"))
        }
    };
    let inbox = |s: &str| {
        matches!(client, Client::Mail(_))
            && (s.eq_ignore_ascii_case("Inbox")
                || matches!(s, "Входящие" | "входящие" | "ВХОДЯЩИЕ"))
    };
    const SEPARATORS: [&str; 5] = [" - ", " – ", " — ", " | ", " · "];

    if let Some((label, total)) = suffix(title) {
        // Telegram Desktop distinguishes a leading per-chat count from the
        // trailing account total, e.g. "(2) Чат – (12)" or "Чат @ Имя (12)".
        if named(label)
            || inbox(label)
            || matches!(client, Client::Telegram)
                && (label.ends_with(" –") || label.contains(" @ "))
        {
            return Some(total);
        }
    }
    if let Some((digits, label)) = title.strip_prefix('(').and_then(|s| s.split_once(") "))
        && (named(label)
            || inbox(label)
            || SEPARATORS.iter().any(|sep| {
                label.rsplit_once(sep).is_some_and(|(_, last)| named(last))
                    || label
                        .split_once(sep)
                        .is_some_and(|(first, _)| named(first) || inbox(first))
            }))
    {
        return count(digits);
    }
    if matches!(client, Client::Mail(_)) {
        for sep in SEPARATORS {
            if let Some((head, _)) = title.split_once(sep)
                && let Some((label, n)) = suffix(head)
                && inbox(label)
            {
                return Some(n);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::App;

    fn task(handle: isize, pid: u32, binary: &str, title: &str) -> Window {
        Window {
            handle,
            pid,
            title: title.to_owned(),
            exe: format!("C:\\Apps\\{binary}"),
            model: String::new(),
        }
    }

    fn feed(windows: &[Window]) -> Feed {
        let mut feed = Feed {
            host: HWND::default(),
            message: 0xc018,
            watches: Vec::new(),
        };
        feed.sync(windows);
        feed
    }

    #[test]
    fn only_explicit_counters_in_supported_clients() {
        for (exe, title, expected) in [
            ("Telegram.exe", "Telegram (43)", 43),
            ("Telegram.exe", "(2) Чат – (23)", 23),
            ("Telegram.exe", "Чат @ Имя (1125)", 1125),
            ("WhatsApp.exe", "(8) WhatsApp", 8),
            ("Signal.exe", "Signal (99+)", 100),
            ("Discord.exe", "(3) Discord | Канал", 3),
            ("ms-teams.exe", "(5) Microsoft Teams", 5),
            ("outlook.exe", "Входящие (9) — Профиль — Outlook", 9),
            ("thunderbird.exe", "Inbox (15) - Почта", 15),
        ] {
            assert_eq!(unread(&task(1, 2, exe, title)), Some(expected));
        }
        let mut packaged = task(1, 2, "ApplicationFrameHost.exe", "(17) WhatsApp");
        packaged.model = "5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App".into();
        assert_eq!(unread(&packaged), Some(17));
        packaged.model = "Other.App_fake!App".into();
        assert_eq!(unread(&packaged), None);
    }

    #[test]
    fn no_counts_from_websites_films_files_and_ordinary_captions() {
        for (exe, title) in [
            ("chrome.exe", "(3) Telegram"),
            ("msedge.exe", "Telegram (20)"),
            ("firefox.exe", "(8) Плейлист — Discord"),
            ("vlc.exe", "(3) WhatsApp"),
            ("Telegram.exe", "Документ (4)"),
            ("Telegram.exe", "Серия 3 (2026)"),
            ("Signal.exe", "(5) Видео"),
            ("Telegram.exe", "Telegram (0)"),
            ("Telegram.exe", "Telegram (007)"),
            ("Telegram.exe", "Telegram (+3)"),
            ("Telegram.exe", "Telegram (444444444444444)"),
            ("outlook.exe", "Встреча (7) — Outlook"),
            ("Telegram.exe", "Telegram (1:02)"),
        ] {
            let mut w = task(1, 2, exe, title);
            w.model = "TelegramMessengerLLP.TelegramDesktop_fake!App".into();
            assert_eq!(unread(&w), None);
        }
    }

    #[test]
    fn attention_is_bound_to_known_pairs_and_mirrored_totals_are_not_summed() {
        let mut g = Group {
            app: App::executable(r"C:\Apps\Telegram.exe"),
            windows: vec![
                task(1, 2, "Telegram.exe", "Telegram (3)"),
                task(3, 4, "Telegram.exe", "Чат – (3)"),
            ],
        };
        let mut f = feed(&g.windows);
        let mut a = Attention::default();
        let now = Instant::now();
        assert!(!f.record(FLASH, 99, |_| panic!("unknown handle")));
        assert!(!f.record(FLASH, 3, |_| 55));
        assert!(!f.record(5, 3, |_| panic!("unrelated message")));
        assert!(!a.update(&mut f, &g.windows, 0, now));
        assert_eq!(a.indicators(&g), (false, Some(3)));
        for _ in 0..500 {
            assert!(f.record(FLASH, 3, |_| 4));
        }
        assert_eq!(f.watches.len(), 2);
        assert!(a.update(&mut f, &g.windows, 0, now));
        assert_eq!(a.indicators(&g), (true, Some(3)));
        g.windows[1].pid = 20;
        assert!(a.update(&mut f, &g.windows, 0, now));
        assert_eq!(a.indicators(&g), (false, Some(3)));
        assert!(f.record(FLASH, 3, |_| 20));
        g.windows.clear();
        assert!(!a.update(&mut f, &g.windows, 0, now));
        assert_eq!(a.indicators(&g), (false, None));
    }

    #[test]
    fn activation_redraw_destruction_and_expiry_clear_the_request() {
        let tasks = [task(7, 9, "App.exe", "Окно")];
        let mut f = feed(&tasks);
        let mut a = Attention::default();
        let now = Instant::now();
        for kind in [
            HSHELL_REDRAW,
            HSHELL_WINDOWACTIVATED,
            FULLSCREEN_ACTIVE,
            HSHELL_WINDOWDESTROYED,
        ] {
            f.record(FLASH, 7, |_| 9);
            assert!(a.update(&mut f, &tasks, 0, now));
            f.record(kind, 7, |_| 0);
            assert!(a.update(&mut f, &tasks, 0, now));
            assert!(a.requests.is_empty());
        }
        f.record(FLASH, 7, |_| 9);
        assert!(!a.update(&mut f, &tasks, 7, now));
        f.record(FLASH, 7, |_| 9);
        assert!(a.update(&mut f, &tasks, 0, now));
        assert!(a.update(&mut f, &tasks, 7, now));
        f.record(FLASH, 7, |_| 9);
        assert!(a.update(&mut f, &tasks, 0, now));
        assert!(a.update(&mut f, &tasks, 0, now + EXPIRY));
        assert!(a.requests.is_empty());
    }
}
