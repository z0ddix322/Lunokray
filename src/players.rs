//! Match public media-session snapshots to browser hosts. Do not equate every
//! open window with a playing video. A background title belongs to a media
//! card, never to the page visible in front of it.
use crate::{shell, sound::BrowserMedia};
use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    path::Path,
};
use windows::{
    Win32::{Foundation::*, System::Threading::*, UI::WindowsAndMessaging::*},
    core::PWSTR,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserWindow {
    pub hwnd: isize,
    pub owner: u32,
    pub title: String,
    pub name: &'static str,
}
impl BrowserWindow {
    pub fn valid(&self, same_tab: bool) -> bool {
        let h = HWND(self.hwnd as _);
        if self.owner == 0
            || shell::pid(h) != self.owner
            || !unsafe { IsWindowVisible(h).as_bool() }
        {
            return false;
        }
        if !same_tab {
            return true;
        }
        let mut buf = [0u16; 520];
        let n = unsafe { GetWindowTextW(h, &mut buf) }.max(0) as usize;
        n > 0 && self.title.encode_utf16().eq(buf[..n].iter().copied())
    }
    pub fn tab(&self) -> &str {
        let mut tab = self.title.trim();
        for suffix in [
            " - Google Chrome",
            " - Microsoft Edge",
            " — Mozilla Firefox",
            " - Mozilla Firefox",
            " — Firefox",
            " - Firefox",
            " — Яндекс Браузер",
            " - Яндекс Браузер",
            " - Yandex Browser",
            " — Yandex Browser",
            " - Yandex 浏览器",
            " - 谷歌浏览器",
            " - Brave",
            " - Opera",
            " - Vivaldi",
            " - Chromium",
        ] {
            if let Some(title) = tab.strip_suffix(suffix) {
                tab = title;
                break;
            }
        }
        tab.strip_suffix(" - YouTube").unwrap_or(tab).trim()
    }
    pub fn manual(&self) -> Player {
        Player {
            window: self.clone(),
            key: identity(&(self.owner, self.hwnd, &self.title)),
            media: None,
            matched: true,
            ambiguous: false,
            mini: None,
            audible_seen: false,
        }
    }
}
pub fn windows() -> Vec<BrowserWindow> {
    let mut list = Vec::<BrowserWindow>::new();
    unsafe {
        let _ = EnumWindows(Some(enumerate), LPARAM(&mut list as *mut _ as isize));
    }
    list
}
fn identity<T: Hash>(key: &T) -> u64 {
    let mut h = DefaultHasher::new();
    key.hash(&mut h);
    h.finish()
}
#[derive(Clone, Debug)]
pub struct Player {
    pub window: BrowserWindow,
    pub media: Option<BrowserMedia>,
    pub key: u64,
    pub matched: bool,
    pub ambiguous: bool,
    pub mini: Option<BrowserWindow>,
    // Set by the first matching audible tab in a discovery pass. The list is
    // rebuilt from media sessions before scanning each window of a process.
    audible_seen: bool,
}
impl Player {
    pub fn title(&self) -> &str {
        self.media
            .as_ref()
            .map(|m| m.title.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.window.tab())
    }
    pub fn playing(&self) -> bool {
        self.media.as_ref().is_some_and(|s| s.playing)
    }
    pub fn current(&self) -> bool {
        self.media.as_ref().is_some_and(|s| s.current)
    }
    pub fn label(&self) -> String {
        format!("v:go:{:016x}", self.key)
    }
}
fn browser_hint(source: &str) -> Option<&'static str> {
    let name = source.to_ascii_lowercase();
    if name.contains("msedge") || name.contains("microsoftedge") || name.contains("microsoft.edge")
    {
        Some("Microsoft Edge")
    } else if name.contains("firefox") || name.contains("mozilla") {
        Some("Mozilla Firefox")
    } else if name.contains("yandex") {
        Some("Яндекс Браузер")
    } else if name.contains("brave") {
        Some("Brave")
    } else if name.contains("vivaldi") {
        Some("Vivaldi")
    } else if name.contains("opera") {
        Some("Opera")
    } else if name.contains("chrome") || name.contains("chromium") {
        Some("Google Chrome")
    } else {
        None
    }
}
fn normalized(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
fn title_score(window: &BrowserWindow, title: &str) -> u8 {
    if title.is_empty() {
        return 0;
    }
    let page = normalized(window.tab());
    if page == title {
        3
    } else if title.chars().count() >= 5 && page.contains(title) {
        2
    } else if page.chars().count() >= 10 && title.contains(&page) {
        1
    } else {
        0
    }
}
pub fn match_sessions(
    windows: &[BrowserWindow],
    media: &[BrowserMedia],
    front: isize,
) -> Vec<Player> {
    let mut out: Vec<Player> = Vec::new();
    for m in media {
        let title = normalized(&m.title);
        if title.is_empty() {
            continue;
        }
        let family = browser_hint(&m.source);
        let mut hosts: Vec<_> = windows
            .iter()
            .filter(|w| family.is_none_or(|n| n == w.name))
            .map(|w| (w, title_score(w, &title)))
            .collect();
        hosts.sort_by_key(|(w, s)| (std::cmp::Reverse(*s), w.hwnd != front));
        let Some(&(w, score)) = hosts.first() else {
            continue;
        };
        if score == 0 && (family.is_none() || w.name == "Mozilla Firefox") {
            continue;
        }
        if family.is_none() && score < 2 {
            continue;
        }
        // The global media menu is shared by windows in the same Chromium process.
        // Never attach a live crop to an unverified tab, even for one window.
        let ambiguous = hosts
            .iter()
            .skip(1)
            .any(|(b, s)| *s == score && b.owner != w.owner);
        let matched = score > 0 && !hosts.iter().skip(1).any(|(_, s)| *s == score);
        let key = identity(&(w.owner, &m.source, &m.title));
        if let Some(prev) = out.iter_mut().find(|p| p.key == key) {
            prev.ambiguous = true;
            prev.matched = false;
            continue;
        }
        out.push(Player {
            window: w.clone(),
            media: Some(m.clone()),
            key,
            matched,
            ambiguous,
            mini: None,
            audible_seen: false,
        });
    }
    out.sort_by_key(|v| {
        (
            !v.playing(),
            !v.current(),
            v.media.as_ref().and_then(|m| m.video) == Some(false),
            !v.matched,
            v.window.hwnd != front,
        )
    });
    out
}
/// Chrome may expose only one system session even with several active tabs.
/// Only include additional native browser tabs marked as currently audible.
pub fn add_playing_tabs(
    list: &mut Vec<Player>,
    window: &BrowserWindow,
    labels: Vec<(String, bool)>,
) {
    let mut by_title: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, p) in list
        .iter()
        .enumerate()
        .filter(|(_, p)| p.window.owner == window.owner)
    {
        let title = p.title();
        let key = normalized(title.strip_suffix(" - YouTube").unwrap_or(title));
        by_title.entry(key).or_default().push(i);
    }
    let mut mini_title = None;
    for (label, is_mini) in labels {
        let title = label
            .strip_suffix(" - YouTube")
            .unwrap_or(&label)
            .trim()
            .to_owned();
        if title.is_empty() {
            continue;
        }
        if is_mini {
            mini_title = Some(title.clone());
        }
        let canonical = normalized(&title);
        if let Some(records) = by_title.get(&canonical) {
            for &i in records {
                let player = &mut list[i];
                if player.audible_seen {
                    player.ambiguous = true;
                    player.matched = false;
                    player.mini = None;
                }
                player.audible_seen = true;
            }
            continue;
        }
        let key = identity(&(window.owner, "browser-tab", &title));
        let matched = title_score(window, &canonical) >= 2;
        by_title.insert(canonical, vec![list.len()]);
        let media = BrowserMedia {
            source: String::from("browser-tab"),
            title,
            artist: String::new(),
            playing: true,
            video: None,
            art: None,
            current: false,
            elapsed: 0.,
            duration: 0.,
        };
        list.push(Player {
            window: window.clone(),
            media: Some(media),
            key,
            matched,
            ambiguous: false,
            mini: None,
            audible_seen: true,
        });
    }
    if let Some(title) = mini_title
        && let Some([i]) = by_title.get(&normalized(&title)).map(Vec::as_slice)
        && let Some(p) = list.get_mut(*i)
        && !p.ambiguous
        && let Some((hwnd, caption)) = crate::browser::active_mini(window.hwnd)
    {
        // The foreground window may be a different window of the same
        // browser. Keep actions tied to the tab reporting the PiP marker.
        p.window = window.clone();
        p.matched = title_score(window, &normalized(&title)) >= 2;
        p.mini = Some(BrowserWindow {
            hwnd,
            owner: window.owner,
            name: window.name,
            title: caption,
        });
    }
}
unsafe extern "system" fn enumerate(h: HWND, p: LPARAM) -> windows_core::BOOL {
    unsafe {
        if !IsWindowVisible(h).as_bool()
            || GetWindowLongPtrW(h, GWL_EXSTYLE) & WS_EX_TOOLWINDOW.0 as isize != 0
        {
            return true.into();
        }
        if !matches!(
            shell::class(h).as_str(),
            "Chrome_WidgetWin_1"
                | "MozillaWindowClass"
                | "YandexBrowser_WidgetWin_1"
                | "Chrome_WidgetWin_0"
        ) {
            return true.into();
        }
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, shell::pid(h))
        else {
            return true.into();
        };
        let mut buf = [0u16; 2048];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if !ok {
            return true.into();
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]).to_lowercase();
        let name = match Path::new(&path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
        {
            "chrome.exe" | "chromium.exe" => "Google Chrome",
            "msedge.exe" => "Microsoft Edge",
            "browser.exe" if path.contains("\\yandexbrowser\\") => "Яндекс Браузер",
            "yandex.exe" => "Яндекс Браузер",
            "firefox.exe" => "Mozilla Firefox",
            "brave.exe" => "Brave",
            "opera.exe" | "opera_gx.exe" => "Opera",
            "vivaldi.exe" => "Vivaldi",
            _ => return true.into(),
        };
        let mut title = [0u16; 520];
        let n = GetWindowTextW(h, &mut title).max(0) as usize;
        if n == 0 {
            return true.into();
        }
        let title = String::from_utf16_lossy(&title[..n]);
        if matches!(
            title.to_lowercase().as_str(),
            "picture in picture"
                | "picture-in-picture"
                | "картинка в картинке"
                | "画中画"
                | "画中画模式"
        ) || GetWindowLongPtrW(h, GWL_EXSTYLE) & WS_EX_TOPMOST.0 as isize != 0
            && !title.to_lowercase().contains(&name.to_lowercase())
        {
            return true.into();
        }
        let windows = &mut *(p.0 as *mut Vec<BrowserWindow>);
        if windows.len() >= 48 {
            return false.into();
        }
        windows.push(BrowserWindow {
            hwnd: h.0 as isize,
            owner: shell::pid(h),
            title,
            name,
        });
        true.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn host(hwnd: isize, pid: u32, title: &str) -> BrowserWindow {
        BrowserWindow {
            hwnd,
            owner: pid,
            title: format!("{title} - Google Chrome"),
            name: "Google Chrome",
        }
    }
    #[test]
    fn multilingual_browser_suffixes_leave_user_caption_intact() {
        let mut window = host(4, 12, "");
        for suffix in [
            " - Yandex Browser",
            " — Яндекс Браузер",
            " - Yandex 浏览器",
            " - 谷歌浏览器",
        ] {
            window.title = format!("Звук / 音乐{suffix}");
            assert_eq!(window.tab(), "Звук / 音乐");
        }
    }

    fn session(title: &str, source: &str) -> BrowserMedia {
        BrowserMedia {
            source: source.into(),
            title: title.into(),
            artist: String::new(),
            playing: true,
            video: Some(true),
            art: None,
            current: true,
            duration: 50.,
            elapsed: 5.,
        }
    }
    #[test]
    fn background_session_uses_exact_media_title_without_previewing_foreground_page() {
        let w = host(5, 2, "Пустая вкладка");
        assert!(match_sessions(std::slice::from_ref(&w), &[], 5).is_empty());
        let media = session("Пример", "Chrome");
        let p = match_sessions(&[w], &[media], 0);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].title(), "Пример");
        assert!(!p[0].matched && !p[0].ambiguous);
    }
    #[test]
    fn title_and_family_beat_foreground_status() {
        let mut other = host(3, 4, "Тестовая запись");
        other.name = "Brave";
        let windows = [
            other,
            host(4, 5, "Почта"),
            host(1, 5, "Тестовая запись - YouTube"),
        ];
        let m = session("Тестовая запись", "Chrome.EXE");
        let p = match_sessions(&windows, std::slice::from_ref(&m), 4);
        assert_eq!(p[0].window.hwnd, 1);
        assert!(p[0].matched && !p[0].ambiguous);
        assert!(match_sessions(&windows, &[session("Трек", "audio-app")], 1).is_empty());
        assert!(match_sessions(&windows, &[m.clone(), m], 1)[0].ambiguous);
    }
    #[test]
    fn merge_audible_tabs_without_repeating_active_title() {
        let w = host(8, 3, "Премьерный показ - YouTube");
        let mut rows = match_sessions(
            std::slice::from_ref(&w),
            &[session("Премьерный показ", "Chrome")],
            8,
        );
        add_playing_tabs(
            &mut rows,
            &w,
            vec![
                ("Премьерный показ - YouTube".to_owned(), false),
                ("Другой ролик - YouTube".to_owned(), false),
            ],
        );
        assert_eq!(rows.len(), 2);
        assert!(rows[0].matched && rows[0].current());
        assert_eq!(rows[1].title(), "Другой ролик");
        assert!(rows[1].playing() && !rows[1].matched);
        assert_ne!(rows[0].label(), rows[1].label());
    }
    #[test]
    fn duplicates_and_stale_sources_are_not_directly_actionable() {
        let w = host(0, 0, "Показ");
        assert!(!w.valid(true));
        let mut rows = vec![];
        add_playing_tabs(
            &mut rows,
            &w,
            vec![("Показ".into(), false), ("Показ".into(), false)],
        );
        assert!(rows[0].ambiguous && !rows[0].matched);
    }
    #[test]
    fn repeated_tab_in_same_process_blocks_automatic_actions() {
        let w = host(1, 3, "Эфир");
        let labels = || vec![("Эфир - YouTube".to_owned(), false)];
        let mut rows = match_sessions(std::slice::from_ref(&w), &[session("Эфир", "Chrome")], 1);
        add_playing_tabs(&mut rows, &w, [labels(), labels()].concat());
        assert_eq!(rows.len(), 1);
        assert!(rows[0].ambiguous && !rows[0].matched);

        let mut rows = vec![];
        add_playing_tabs(&mut rows, &w, labels());
        add_playing_tabs(&mut rows, &host(2, 3, "Эфир"), labels());
        assert_eq!(rows.len(), 1);
        assert!(rows[0].ambiguous && !rows[0].matched);

        add_playing_tabs(&mut rows, &host(3, 5, "Эфир"), labels());
        assert_eq!(rows.len(), 2);
        assert!(!rows[1].ambiguous && rows[1].matched);
    }
    #[test]
    fn distinguish_active_paused_unknown_and_unrelated_players() {
        let mut paused = session("Текст", "Chrome");
        paused.playing = false;
        let mut playing = session("Другая запись", "ID_17");
        playing.current = false;
        let both = match_sessions(&[host(1, 3, "Другая запись")], &[paused, playing], 0);
        assert_eq!(both[0].title(), "Другая запись");
        assert_ne!(both[0].key, both[1].key);
        let same = match_sessions(
            &[host(1, 5, "Текст"), host(2, 7, "Текст")],
            &[session("Текст", "Chrome")],
            1,
        );
        assert!(same[0].ambiguous && !same[0].matched);
    }
}
