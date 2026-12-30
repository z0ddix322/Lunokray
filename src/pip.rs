//! The browser list follows media sessions. Visible windows without a session
//! are retained only for the explicit manual source chooser.
mod compact;

use crate::{
    browser,
    layout::Place,
    mirror,
    players::{self, BrowserWindow, Player},
    sound::{BrowserMedia, Sound},
    ui::*,
};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::time::{Duration, Instant};
use windows::Win32::{Foundation::*, System::Com::*};

struct Request {
    generation: u64,
    preferred: Option<u64>,
    front: isize,
    audible: Option<(u32, isize)>,
    media: Vec<BrowserMedia>,
    open: bool,
    pill_hover: bool,
    with_video: bool,
    #[cfg(feature = "review")]
    token: Option<String>,
}
struct Snapshot {
    generation: u64,
    windows: Vec<BrowserWindow>,
    list: Vec<Player>,
    video: Option<(u64, RECT, Instant)>,
    confirmed: Option<compact::Source>,
}
#[derive(Default)]
struct Recent(Vec<(u32, String, Image, Instant)>);
impl Recent {
    fn fill(&mut self, rows: &mut [Player], now: Instant) {
        self.0
            .retain(|entry| now.saturating_duration_since(entry.3) < Duration::from_secs(90));
        for row in rows {
            let Some(m) = row.media.as_mut() else {
                continue;
            };
            let pid = row.window.owner;
            if row.ambiguous || !m.playing {
                continue;
            }
            if m.source == "browser-tab" {
                if let Some(item) = self.0.iter().find(|it| it.0 == pid && it.1 == m.title) {
                    m.art = Some(item.2.clone());
                }
            } else if let Some(ref art) = m.art {
                self.0.retain(|it| it.0 != pid || it.1 != m.title);
                self.0.insert(0, (pid, m.title.clone(), art.clone(), now));
                self.0.truncate(6);
            }
        }
    }
}
struct Worker {
    jobs: SyncSender<Request>,
    done: Receiver<Snapshot>,
}
impl Worker {
    fn new() -> Option<Self> {
        let (jobs, rx) = mpsc::sync_channel::<Request>(1);
        let (tx, done) = mpsc::sync_channel::<Snapshot>(2);
        std::thread::Builder::new()
            .name("browser-sources".into())
            .spawn(move || {
                let init = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
                // Keep only the most recent, bounded set of media artwork in RAM.
                // A second tab may lose the global session while still playing.
                let mut recent = Recent::default();
                let mut known_mini: Option<(u64, BrowserWindow, Instant)> = None;
                let mut prepared = Vec::<(u32, isize)>::new();
                let mut probe = compact::Probe::default();
                while let Ok(mut job) = rx.recv() {
                    if let Ok(newer) = rx.try_recv() {
                        job = newer;
                    }
                    let mut windows = players::windows();
                    #[cfg(feature = "review")]
                    if let Some(token) = job.token.as_ref() {
                        windows.retain(|w| w.title.contains(token));
                    }
                    windows.sort_by_key(|w| w.hwnd != job.front);
                    let mut list = players::match_sessions(&windows, &job.media, job.front);
                    let mut video = None;
                    if init && !job.open {
                        // Do not wait until the user opens a panel. A minimized
                        // Chromium window can detach an uninitialized document.
                        prepared.retain(|&(pid, h)| {
                            list.iter()
                                .any(|p| p.window.owner == pid && p.window.hwnd == h)
                        });
                        // Match an existing floating player without restoring
                        // its parent window, including on an immediate second click.
                        let mut match_found = false;
                        if let Some((key, small, since)) = &known_mini
                            && since.elapsed() < Duration::from_secs(8)
                            && small.valid(true)
                            && let Some(p) = list.iter_mut().find(|p| p.key == *key && !p.ambiguous)
                            && browser::active_mini(p.window.hwnd)
                                .is_some_and(|(h, _)| h == small.hwnd)
                        {
                            p.mini = Some(small.clone());
                            match_found = true;
                        }
                        if !match_found {
                            for w in windows.iter().take(5) {
                                let key = (w.owner, w.hwnd);
                                let matched = list.iter().any(|p| {
                                    p.window.hwnd == w.hwnd
                                        && p.matched
                                        && !p.ambiguous
                                        && p.playing()
                                });
                                // Read only Chromium's public audio indicators for the
                                // foreground browser or the last confirmed audible host.
                                // A system session already identifies its track, so one
                                // check is enough while the same host remains matched.
                                let listen = job.audible == Some(key)
                                    || w.hwnd == job.front
                                        && (!matched || !prepared.contains(&key));
                                let floating = list.iter().any(|p| p.window.owner == w.owner)
                                    && browser::active_mini(w.hwnd).is_some();
                                if !listen && !floating || !w.valid(true) {
                                    continue;
                                }
                                let tabs = browser::audible_tabs(w.hwnd)
                                    .into_iter()
                                    .filter(|(_, mini)| listen || *mini)
                                    .collect::<Vec<_>>();
                                if listen
                                    && matched
                                    && !prepared.contains(&key)
                                    && !unsafe {
                                        windows::Win32::UI::WindowsAndMessaging::IsIconic(HWND(
                                            w.hwnd as _,
                                        ))
                                    }
                                    .as_bool()
                                {
                                    prepared.push(key);
                                }
                                if !tabs.is_empty() && w.valid(true) {
                                    players::add_playing_tabs(&mut list, w, tabs);
                                }
                            }
                        }
                    }
                    if init && job.open {
                        if job.with_video {
                            for w in windows.iter().take(5) {
                                if !w.valid(true) {
                                    continue;
                                }
                                let tabs = browser::audible_tabs(w.hwnd);
                                if !tabs.is_empty() && w.valid(true) {
                                    players::add_playing_tabs(&mut list, w, tabs);
                                }
                            }
                        }
                        let pick = job
                            .preferred
                            .and_then(|key| list.iter().find(|p| p.key == key))
                            .or_else(|| list.first());
                        if let Some(p) = pick {
                            if let Some(mini) = &p.mini {
                                if job.with_video
                                    && mini.valid(true)
                                    && let Some(bounds) = mirror::mini_bounds(mini.hwnd)
                                {
                                    video = Some((p.key, bounds, Instant::now()));
                                }
                            } else if job.with_video
                                && p.matched
                                && !p.ambiguous
                                && p.window.valid(true)
                                && let Some(bounds) = browser::visible_video(p.window.hwnd)
                                    .filter(|_| p.window.valid(true))
                            {
                                video = Some((p.key, bounds, Instant::now()));
                            }
                        } else if job.with_video {
                            // Some pages do not publish a system media session. Only
                            // promote an actual video element, never a generic tab.
                            for w in windows.iter().take(3) {
                                if !w.valid(true) {
                                    continue;
                                }
                                let Some(r) =
                                    browser::visible_video(w.hwnd).filter(|_| w.valid(true))
                                else {
                                    continue;
                                };
                                let item = w.manual();
                                if job.preferred == Some(item.key) || video.is_none() {
                                    video = Some((item.key, r, Instant::now()));
                                }
                                list.push(item);
                            }
                        }
                    }
                    if let Some((k, mini)) = list
                        .iter()
                        .find_map(|p| p.mini.as_ref().map(|m| (p.key, m)))
                    {
                        if !known_mini.as_ref().is_some_and(|(key, m, at)| {
                            *key == k && m == mini && at.elapsed() < Duration::from_secs(8)
                        }) {
                            known_mini = Some((k, mini.clone(), Instant::now()));
                        }
                    } else {
                        known_mini = None;
                    }
                    recent.fill(&mut list, Instant::now());
                    let confirmed = if init {
                        probe.inspect(&job, &list, video.as_ref().map(|v| v.0))
                    } else {
                        None
                    };
                    if !job.open {
                        windows.clear();
                    }
                    if tx
                        .send(Snapshot {
                            generation: job.generation,
                            windows,
                            list,
                            video,
                            confirmed,
                        })
                        .is_err()
                    {
                        break;
                    }
                }
                if init {
                    unsafe { CoUninitialize() };
                }
            })
            .ok()?;
        Some(Self { jobs, done })
    }
}
#[derive(Default)]
pub struct Choice {
    list: Vec<Player>,
    manual: Vec<Player>,
    window_mode: bool,
    pinned: Option<u64>,
    index: usize,
    failed: bool,
    worker: Option<Worker>,
    next: Option<Instant>,
    generation: u64,
    video: Option<(u64, RECT, Instant)>,
    confirmed: Option<compact::Source>,
    pill_hover: bool,
    live: Option<mirror::Preview>,
    areas: Vec<mirror::Area>,
    snapshot_at: Option<Instant>,
    settled: bool,
    local: bool,
    current_title: String,
    current_source: String,
    media_count: usize,
    #[cfg(feature = "review")]
    pub test_token: Option<String>,
}
fn card_key(
    p: &Player,
) -> (
    u64,
    bool,
    bool,
    bool,
    bool,
    Option<bool>,
    usize,
    u64,
    Option<isize>,
) {
    (
        p.key,
        p.playing(),
        p.current(),
        p.matched,
        p.ambiguous,
        p.media.as_ref().and_then(|m| m.video),
        p.media
            .as_ref()
            .and_then(|m| m.art.as_ref())
            .map_or(0, |i| i.bgra.as_ptr() as usize),
        p.media.as_ref().map_or(0, |m| m.elapsed.max(0.) as u64),
        p.mini.as_ref().map(|w| w.hwnd),
    )
}
impl Choice {
    pub fn preview_demo(&mut self, sound: &mut Sound) {
        let w = BrowserWindow {
            hwnd: 0,
            owner: 0,
            name: "Google Chrome",
            title: format!("{} - Google Chrome", crate::i18n::tr("Солнце над дюнами")),
        };
        let mut m = BrowserMedia {
            source: "Chrome".into(),
            title: crate::i18n::tr("Солнце над дюнами").into(),
            artist: crate::i18n::tr("Тестовое видео").into(),
            playing: true,
            video: Some(true),
            art: Some(sound.preview_art()),
            current: true,
            elapsed: 101.,
            duration: 315.,
        };
        self.current_title = m.title.clone();
        self.current_source = m.source.clone();
        sound.preview_item(&m);
        let mut queue = vec![m.clone()];
        m.playing = false;
        m.title = crate::i18n::tr("Море и звёздное небо").into();
        m.current = false;
        queue.push(m);
        self.list = players::match_sessions(std::slice::from_ref(&w), &queue, 0);
        self.manual = vec![w.manual()];
        self.settled = true;
    }
    #[cfg(feature = "review")]
    pub fn preview_target(&mut self, sound: &mut Sound) -> Option<String> {
        let target = self.selected()?.clone();
        let m = target.media?;
        self.current_title = m.title.clone();
        self.current_source = m.source.clone();
        sound.preview_item(&m);
        self.quick().map(Player::label)
    }
    pub fn count(&self) -> usize {
        self.list.len()
    }
    pub fn has_art(&self) -> bool {
        self.selected()
            .and_then(|p| p.media.as_ref())
            .is_some_and(|m| m.art.is_some())
    }
    pub fn reset(&mut self) {
        self.live.take();
        self.generation = self.generation.wrapping_add(1);
        self.video = None;
        // Switching between player, picker and strip changes the UI generation,
        // not the media. Keep only the identity proof, never the old rectangle.
        // Old worker messages are still rejected by poll's generation check.
        self.pill_hover = false;
        self.manual.clear();
        self.window_mode = false;
        self.index = 0;
        self.pinned = None;
        self.failed = false;
        self.next = None;
        self.settled = false;
    }
    pub fn refresh(&mut self) {
        self.next = None;
        self.failed = false;
    }
    fn items(&self) -> &[Player] {
        if self.window_mode {
            &self.manual
        } else {
            &self.list
        }
    }
    pub fn can_step(&self) -> bool {
        !self.window_mode && self.selected().is_some_and(|p| !p.ambiguous)
    }
    pub fn selected(&self) -> Option<&Player> {
        self.items().get(self.index)
    }
    fn primary(&self) -> Option<&Player> {
        if self.local {
            return None;
        }
        // The global transport and browser scan are asynchronous. Identical
        // titles alone must never redirect controls to another application.
        let mut matches = self.list.iter().filter(|p| {
            !p.ambiguous
                && (self.current_source.is_empty()
                    || p.media
                        .as_ref()
                        .is_some_and(|m| m.source == self.current_source))
        });
        if self.current_title.is_empty() {
            if self.current_source.is_empty() {
                return self.list.first().filter(|p| !p.ambiguous);
            }
            return matches.find(|p| p.current());
        }
        matches
            .filter(|p| p.title() == self.current_title)
            .min_by_key(|p| !p.current())
    }
    fn area(&self, p: &Player) -> Option<mirror::Area> {
        if !p.matched || p.ambiguous {
            return None;
        }
        self.areas
            .iter()
            .copied()
            .find(|a| a.matches(p.window.hwnd, p.window.owner))
    }
    pub fn area_on_click(&self, p: &Player, id: &str) -> Option<mirror::Area> {
        if id != "v:mirror" && (p.mini.is_some() || !p.matched || p.ambiguous) {
            return None;
        }
        // A click can arrive before the first poll after selecting a crop.
        self.area(p).or_else(|| {
            mirror::areas()
                .into_iter()
                .find(|a| a.matches(p.window.hwnd, p.window.owner))
        })
    }
    pub fn showing(&self, p: &Player) -> bool {
        p.mini.is_some() || self.area(p).is_some()
    }
    pub fn floating(&self) -> Option<&Player> {
        self.list.iter().find(|p| p.mini.is_some() && !p.ambiguous)
    }
    pub fn quick(&self) -> Option<&Player> {
        self.primary()
            .filter(|p| p.media.is_some() || self.video.is_some_and(|(k, _, _)| k == p.key))
    }
    pub fn manual_mode(&mut self) {
        self.live.take();
        self.failed = false;
        self.window_mode = !self.window_mode;
        self.index = 0;
        self.pinned = None;
        self.next = None;
    }
    pub fn next(&mut self, delta: i32) {
        self.live.take();
        self.failed = false;
        if !self.items().is_empty() {
            self.index = (self.index as i32 + delta).rem_euclid(self.items().len() as i32) as usize;
            self.pinned = self.selected().map(|p| p.key);
        }
        self.video = None;
        self.next = None;
    }
    pub fn remember(&mut self, source: isize) {
        if let Some(i) = self.items().iter().position(|v| v.window.hwnd == source) {
            self.index = i;
            self.pinned = self.selected().map(|p| p.key);
        }
        self.failed = true;
    }
    pub fn poll(&mut self, sound: &Sound, page: &str, previous: HWND, now: Instant) -> bool {
        let local = sound.showing_local();
        let title = sound.title();
        let source = sound.source_app();
        let mut changed =
            self.local != local || self.current_title != title || self.current_source != source;
        if changed {
            self.next = None;
            self.local = local;
            self.current_title = title.to_owned();
            self.current_source = source.to_owned();
        }
        let open = matches!(page, "music" | "pip");
        let media = sound.browser_media();
        let audible = self
            .list
            .iter()
            .find(|p| {
                !p.ambiguous
                    && p.media
                        .as_ref()
                        .is_some_and(|m| m.source == "browser-tab" && m.playing)
            })
            .map(|p| (p.window.owner, p.window.hwnd));
        if !open
            && media.is_empty()
            && audible.is_none()
            && (previous.is_invalid() || crate::shell::class(previous) != "Chrome_WidgetWin_1")
        {
            self.media_count = 0;
            self.worker.take();
            self.confirmed = None;
            if !self.list.is_empty() {
                self.list.clear();
                changed = true;
            }
            self.live.take();
            self.next = None;
            return changed;
        }
        if self.media_count != media.len() {
            self.media_count = media.len();
            self.next = None;
        }
        if self.worker.is_none() {
            self.worker = Worker::new();
        }
        if let Some(worker) = &self.worker {
            let latest = worker
                .done
                .try_iter()
                .filter(|s| s.generation == self.generation)
                .last();
            if let Some(s) = latest {
                let manual = if page == "pip" {
                    s.windows.iter().map(|w| w.manual()).collect::<Vec<_>>()
                } else {
                    vec![]
                };
                changed |= !self.settled
                    || !self
                        .list
                        .iter()
                        .map(card_key)
                        .eq(s.list.iter().map(card_key))
                    || self.video.map(|v| (v.0, v.1)) != s.video.map(|v| (v.0, v.1))
                    || self.confirmed != s.confirmed
                    || !self
                        .manual
                        .iter()
                        .map(card_key)
                        .eq(manual.iter().map(card_key));
                self.snapshot_at = Some(now);
                self.manual = manual;
                self.list = s.list;
                self.settled = true;
                if self.manual.is_empty() {
                    self.window_mode = false;
                }
                let index = self
                    .pinned
                    .and_then(|k| self.items().iter().position(|p| p.key == k));
                if index.is_none() {
                    self.pinned = None;
                }
                self.index = index.unwrap_or(0);
                self.video = s.video;
                self.confirmed = s.confirmed;
            } else if self
                .snapshot_at
                .is_some_and(|at| now.saturating_duration_since(at) > Duration::from_secs(8))
            {
                self.live.take();
                self.list.clear();
                self.manual.clear();
                self.video = None;
                self.confirmed = None;
                self.snapshot_at = None;
                changed = true;
            }
        }
        if self.next.is_none_or(|t| t <= now) {
            let areas = mirror::areas();
            if self.areas != areas {
                self.areas = areas;
                changed = true;
            }
            let candidates = media.to_vec();
            #[cfg(feature = "review")]
            let candidates = if let Some(token) = &self.test_token {
                candidates
                    .into_iter()
                    .filter(|m| m.title.contains(token))
                    .collect()
            } else {
                candidates
            };
            let job = Request {
                generation: self.generation,
                front: previous.0 as isize,
                audible,
                preferred: if page == "pip" {
                    self.pinned
                } else {
                    self.quick().map(|p| p.key)
                },
                media: candidates,
                open,
                pill_hover: self.pill_hover && !local && !open,
                with_video: open && !self.window_mode,
                #[cfg(feature = "review")]
                token: self.test_token.clone(),
            };
            let sent = self
                .worker
                .as_ref()
                .is_some_and(|w| w.jobs.try_send(job).is_ok());
            self.next = Some(
                now + Duration::from_millis(if !sent {
                    280
                } else if open {
                    920
                } else {
                    1300
                }),
            );
        }
        changed
    }
    pub fn click(&self, id: &str) -> Option<&Player> {
        if id == "v:mirror" {
            return self.selected().filter(|p| p.window.valid(true));
        }
        let p = if id == "v:native" {
            self.selected()?
        } else {
            self.items().iter().find(|p| p.label() == id)?
        };
        if p.ambiguous
            || !p
                .window
                .valid(p.media.is_none() || p.window.name == "Mozilla Firefox")
        {
            return None;
        }
        Some(p)
    }
    fn region(&self, page: &str) -> Option<(&Player, RECT, Rect)> {
        let (k, r, at) = self.video?;
        if at.elapsed() > Duration::from_millis(1850) {
            return None;
        }
        let (p, to) = match page {
            "music" => (self.quick()?, music_frame()),
            "pip" if !self.window_mode => (self.selected()?, picker_frame()),
            _ => return None,
        };
        (p.key == k
            && (p.matched || p.mini.is_some())
            && !p.ambiguous
            && p.mini.as_ref().unwrap_or(&p.window).valid(true))
        .then_some((p, r, to))
    }
    pub fn present(&mut self, hwnd: HWND, page: &str, place: Place, scale: f32) {
        let Some((p, region, box_)) = self.region(page) else {
            self.live.take();
            return;
        };
        let (w, h) = crate::layout::body(page);
        let x = |n: f32| ((place.x + (n + 16.) * place.w / (w + 32.)) * scale).round() as i32;
        let y =
            |n: f32| ((place.rect().y + (n + 16.) * place.h / (h + 32.)) * scale).round() as i32;
        let dest = RECT {
            left: x(box_.x),
            top: y(box_.y),
            right: x(box_.x + box_.w),
            bottom: y(box_.y + box_.h),
        };
        let source = p.mini.as_ref().unwrap_or(&p.window);
        if self
            .live
            .as_ref()
            .is_some_and(|l| l.current(source.hwnd, source.owner, region, dest))
        {
            return;
        }
        self.live =
            mirror::Preview::bind(hwnd, source.hwnd, source.owner, &source.title, region, dest);
    }
    pub fn hide(&mut self) {
        self.live.take();
    }
    pub fn live(&self) -> bool {
        self.live.is_some()
    }
}
fn episode_buttons(ui: &mut Ui, y: f32, wide: bool, enabled: bool) {
    let gap = 8.;
    let side = (ui.width - gap) / 2.;
    let h = if wide { 40. } else { 32. };
    for (x, id, icon, text, short) in [
        (
            0.,
            "v:earlier",
            "\u{e892}",
            "Предыдущая серия",
            "Предыдущая",
        ),
        (
            side + gap,
            "v:later",
            "\u{e893}",
            "Следующая серия",
            "Следующая",
        ),
    ] {
        let col = if enabled { WHITE } else { GREY };
        ui.rect(x, y, side, h, 13., CARD);
        if enabled {
            ui.button(
                if wide {
                    id
                } else if x == 0. {
                    "m:prev"
                } else {
                    "m:next"
                },
                x,
                y,
                side,
                h,
                13.,
                text,
            );
        }
        ui.icon(
            x + 9.,
            y,
            22.,
            h,
            icon,
            15.,
            if enabled { ui.accent } else { GREY },
        );
        ui.text(
            x + 38.,
            y,
            side - 42.,
            h,
            if wide { text } else { short },
            13.,
            col,
            500,
        );
    }
}
fn music_frame() -> Rect {
    Rect::new(4., 38., 340., 191.)
}
fn picker_frame() -> Rect {
    Rect::new(9., 52., 368., 207.)
}
fn pip_icon(ui: &mut Ui, x: f32, y: f32, c: u32) {
    let u = 1.5;
    ui.line(x, y, x + 17., y, u, c);
    ui.line(x, y + 12., x + 17., y + 12., u, c);
    ui.line(x, y, x, y + 12., u, c);
    ui.line(x + 17., y, x + 17., y + 12., u, c);
    ui.rect(x + 7.6, y + 5., 6.8, 4.5, 0.8, c);
}
#[allow(clippy::too_many_arguments)]
fn button(
    ui: &mut Ui,
    id: &str,
    r: Rect,
    icon: &str,
    label: &str,
    tip: &str,
    primary: bool,
    enabled: bool,
) {
    let ink = if !enabled {
        0xff92929e
    } else if primary {
        INK
    } else {
        WHITE
    };
    let color = if primary && enabled { ui.accent } else { CARD };
    ui.rect(r.x, r.y, r.w, r.h, 14., color);
    if enabled {
        ui.button(id, r.x, r.y, r.w, r.h, 14., tip);
    }
    if icon.is_empty() {
        pip_icon(ui, r.x + 17., r.y + r.h / 2. - 6., ink);
    } else if icon == "\u{e8a6}" {
        let (x, y) = (r.x + 17., r.y + r.h / 2. - 7.);
        for (dx, dy) in [(0., 0.), (14., 0.), (0., 14.), (14., 14.)] {
            let sx = if dx == 0. { 5. } else { -5. };
            let sy = if dy == 0. { 5. } else { -5. };
            ui.line(x + dx, y + dy, x + dx + sx, y + dy, 1.5, ink);
            ui.line(x + dx, y + dy, x + dx, y + dy + sy, 1.5, ink);
        }
    } else {
        ui.icon(r.x + 10., r.y, 29., r.h, icon, 16., ink);
    }
    ui.text(r.x + 44., r.y, r.w - 49., r.h, label, 13.4, ink, 600);
}
fn preview(ui: &mut Ui, p: &Player, r: Rect, manual: bool, showing: bool) {
    ui.gradient(
        r.x - 5.,
        r.y - 5.,
        r.w + 10.,
        r.h + 10.,
        16.,
        0xff242231,
        0xff121217,
    );
    if let Some(art) = p.media.as_ref().and_then(|b| b.art.as_ref()) {
        let scale = (r.w / art.w.max(1) as f32).min(r.h / art.h.max(1) as f32);
        let (w, h) = (scale * art.w as f32, scale * art.h as f32);
        ui.image(r.x + (r.w - w) / 2., r.y + (r.h - h) / 2., w, h, 10., art);
    } else {
        let cx = r.x + r.w / 2.;
        ui.rect(cx - 26., r.y + 51., 52., 52., 17., 0xff383246);
        if manual {
            ui.icon(cx - 26., r.y + 51., 52., 52., "\u{e7f4}", 24., ui.accent);
        } else {
            ui.icon(cx - 26., r.y + 51., 52., 52., "\u{e714}", 24., ui.accent);
        }
        ui.center(
            r.x + 8.,
            r.y + 110.,
            r.w - 16.,
            28.,
            if manual {
                "Укажите область с видео"
            } else {
                "Превью недоступно"
            },
            14.,
            WHITE,
            600,
        );
        ui.center(
            r.x + 8.,
            r.y + 136.,
            r.w - 16.,
            23.,
            if manual {
                "Оставьте вкладку открытой"
            } else if p.matched {
                "Браузер не передал изображение"
            } else {
                "Откройте вкладку с роликом для предпросмотра"
            },
            12.4,
            GREY,
            400,
        );
    }
    if !p.ambiguous && !manual {
        ui.hit(
            &p.label(),
            r.x,
            r.y,
            r.w,
            r.h,
            if showing {
                "Выключить режим «Картинка в картинке»"
            } else {
                "Открыть в режиме «Картинка в картинке»"
            },
        );
    }
}
pub(crate) fn mini_toggle(ui: &mut Ui, id: &str, active: bool, tip: &str) {
    let hovered = ui.hover == id || ui.pressed == id || active;
    ui.rect(212., 4., 38., 36., 17., 0xff0c0c10);
    ui.rect(
        214.,
        6.,
        34.,
        32.,
        15.,
        if hovered { ui.accent } else { 0xff2b2639 },
    );
    pip_icon(ui, 222.5, 16., if hovered { INK } else { ui.accent });
    ui.hit(id, 212., 3., 40., 38., tip);
}

impl Choice {
    pub fn pill(&self, ui: &mut Ui) {
        let Some(p) = self.pill_video() else { return };
        let active = self.showing(p);
        mini_toggle(
            ui,
            &p.label(),
            active,
            if active {
                "Вернуть во вкладку"
            } else {
                "Картинка в картинке"
            },
        );
    }
    pub fn music(&self, ui: &mut Ui) {
        let Some(p) = self.quick() else { return };
        if self.current_title.is_empty() {
            ui.rect(0., 238., 348., 61., 10., 0xff121217);
            ui.raw_text(14., 240., 320., 32., p.title(), 18., WHITE, 600);
            ui.raw_text(
                14.,
                272.,
                320.,
                23.,
                crate::i18n::tr(p.window.name),
                13.,
                GREY,
                500,
            );
            episode_buttons(ui, 366., false, true);
        }
        // Preserve the transport controls, file picker and source menu.
        ui.rect(-6., 34., 360., 201., 12., 0xff121217);
        preview(ui, p, music_frame(), false, self.showing(p));
        let id = p.label();
        button(
            ui,
            &id,
            Rect::new(65., -2., 218., 32.),
            "",
            if self.showing(p) {
                "Вернуть во вкладку"
            } else {
                "Картинка в картинке"
            },
            if self.showing(p) {
                "Вернуть видео во вкладку"
            } else {
                "Открыть текущий ролик поверх окон"
            },
            true,
            true,
        );
    }
    pub fn draw(&self, ui: &mut Ui) {
        ui.button("s:music", 0., 0., 34., 36., 11., "Назад");
        ui.icon(0., 0., 34., 36., "\u{e76b}", 16., WHITE);
        ui.text(41., 0., 273., 36., "Картинка в картинке", 19., WHITE, 600);
        ui.button("v:update", 314., 0., 34., 36., 11., "Проверить источники");
        ui.icon(314., 0., 34., 36., "\u{e72c}", 15., GREY);
        ui.button("s:close", 352., 0., 34., 36., 11., "Закрыть");
        ui.icon(352., 0., 34., 36., "\u{e8bb}", 16., WHITE);
        let len = self.items().len();
        let selected = self.selected();
        if let Some(p) = selected {
            preview(ui, p, picker_frame(), self.window_mode, self.showing(p));
            let dot = if p.playing() { 0xff80e1ae } else { ui.accent };
            let kind = if self.showing(p) {
                "Мини-плеер"
            } else if self.window_mode {
                "Выбор окна"
            } else if p.media.is_none() {
                "Найдено видео"
            } else if p.playing() {
                "Сейчас играет"
            } else {
                "На паузе"
            };
            ui.rect(7., 280., 7., 7., 3.5, dot);
            ui.raw_text(
                21.,
                269.,
                if len > 1 { 244. } else { 350. },
                27.,
                &format!(
                    "{}  ·  {}",
                    crate::i18n::tr(kind),
                    crate::i18n::tr(p.window.name)
                ),
                12.5,
                GREY,
                500,
            );
            if len > 1 {
                for (id, icon, x) in [("v:prev", "\u{e76b}", 268.), ("v:next", "\u{e76c}", 349.)] {
                    ui.button(id, x, 267., 32., 32., 10., "Переключить источник");
                    ui.icon(x, 267., 32., 32., icon, 13., WHITE);
                }
                ui.center(
                    300.,
                    267.,
                    49.,
                    32.,
                    &format!("{} / {}", self.index + 1, len),
                    12.,
                    GREY,
                    500,
                );
            }
            ui.raw_text(6., 295., 375., 30., p.title(), 17., WHITE, 600);
            let alert = if p.ambiguous {
                Some("Несколько совпадений. Выберите окно вручную.")
            } else if self.failed {
                Some("Браузер не открыл видео. Выберите область вручную.")
            } else {
                None
            };
            if let Some(msg) = alert {
                ui.text(6., 321., 376., 20., msg, 12., 0xffffbc96, 400);
            } else if let Some(m) = p
                .media
                .as_ref()
                .filter(|m| m.duration > 0. && m.duration.is_finite())
            {
                let ratio = (m.elapsed / m.duration).clamp(0., 1.) as f32;
                ui.rect(6., 331., 374., 3., 1.5, 0xff35323f);
                if ratio > 0. {
                    ui.rect(6., 331., (374. * ratio).max(3.), 3., 1.5, ui.accent);
                }
            } else if let Some(m) = p.media.as_ref() {
                ui.raw_text(6., 320., 376., 19., &m.artist, 12.5, GREY, 400);
            }
            if !self.window_mode {
                episode_buttons(ui, 347., true, self.can_step());
            } else {
                ui.text(
                    4.,
                    345.,
                    378.,
                    41.,
                    "Для выбора области оставьте вкладку открытой",
                    12.5,
                    GREY,
                    400,
                );
            }
            if self.window_mode {
                button(
                    ui,
                    "v:mirror",
                    Rect::new(0., 397., 244., 44.),
                    "\u{e8a6}",
                    if self.area(p).is_some() {
                        "Отключить область"
                    } else {
                        "Выделить область"
                    },
                    if self.area(p).is_some() {
                        "Закрыть плавающее окно"
                    } else {
                        "Выделить область окна вручную"
                    },
                    true,
                    true,
                );
                button(
                    ui,
                    "v:windows",
                    Rect::new(252., 397., 134., 44.),
                    "\u{e714}",
                    "Плееры",
                    "Вернуться к автоматическому списку",
                    false,
                    true,
                );
            } else {
                button(
                    ui,
                    &p.label(),
                    Rect::new(0., 397., 244., 44.),
                    "",
                    if self.showing(p) {
                        "Вернуть во вкладку"
                    } else {
                        "Открыть поверх окон"
                    },
                    if self.showing(p) {
                        "Вернуть видео во вкладку"
                    } else {
                        "Картинка в картинке в браузере"
                    },
                    true,
                    !p.ambiguous,
                );
                button(
                    ui,
                    "v:mirror",
                    Rect::new(252., 397., 134., 44.),
                    "\u{e8a6}",
                    if self.area(p).is_some() {
                        "Отключить"
                    } else {
                        "Область"
                    },
                    if self.area(p).is_some() {
                        "Закрыть плавающее окно"
                    } else {
                        "Выделить область вручную"
                    },
                    false,
                    p.matched,
                );
            }
        } else {
            ui.gradient(0., 49., 386., 325., 19., 0xff211e2c, 0xff131318);
            ui.rect(159., 95., 68., 68., 24., 0xff353045);
            ui.icon(159., 95., 68., 68., "\u{e714}", 27., ui.accent);
            ui.center(
                12.,
                176.,
                362.,
                31.,
                if !self.settled {
                    "Поиск плееров…"
                } else {
                    "Нет активного видео"
                },
                18.,
                WHITE,
                600,
            );
            ui.center(
                12.,
                210.,
                362.,
                23.,
                "Включите ролик в браузере.",
                13.,
                GREY,
                400,
            );
            ui.center(
                12.,
                232.,
                362.,
                23.,
                "Плеер появится здесь автоматически.",
                13.,
                GREY,
                400,
            );
            button(
                ui,
                "v:windows",
                Rect::new(0., 397., 386., 44.),
                "\u{e8a6}",
                "Выбрать окно браузера вручную",
                "Открыть список окон для показа области",
                false,
                !self.manual.is_empty(),
            );
        }
        button(
            ui,
            "v:local",
            Rect::new(0., 450., if selected.is_some() { 225. } else { 386. }, 44.),
            "\u{e8e5}",
            "Открыть видеофайл",
            "Открыть файл в мини-плеере",
            false,
            true,
        );
        if selected.is_some() {
            if self.window_mode {
                button(
                    ui,
                    "v:native",
                    Rect::new(233., 450., 153., 44.),
                    "",
                    if selected.is_some_and(|p| self.showing(p)) {
                        "Выключить"
                    } else {
                        "В браузере"
                    },
                    "Переключить режим «Картинка в картинке»",
                    false,
                    true,
                );
            } else {
                button(
                    ui,
                    "v:windows",
                    Rect::new(233., 450., 153., 44.),
                    "\u{e7f4}",
                    "Все окна",
                    "Выбрать окно браузера вручную",
                    false,
                    !self.manual.is_empty(),
                );
            }
        }
    }
}
#[cfg(test)]
pub(crate) fn check_manual_toggle(w: BrowserWindow, expected: mirror::Area) {
    let mut choice = Choice {
        window_mode: true,
        manual: vec![w.manual()],
        list: vec![w.manual()],
        ..Default::default()
    };
    let p = choice.click("v:mirror").expect("own test source");
    assert_eq!(choice.area_on_click(p, "v:mirror"), Some(expected));
    choice.areas = mirror::areas();
    let mut ui = Ui::new(386., 496., 0xffb397f9);
    choice.draw(&mut ui);
    assert!(
        ui.hits
            .iter()
            .any(|h| h.id == "v:mirror" && h.tip == "Закрыть плавающее окно")
    );
    choice.window_mode = false;
    let id = choice.list[0].label();
    let p = choice.click(&id).unwrap();
    assert!(choice.showing(p));
    assert_eq!(choice.area_on_click(p, &id), Some(expected));
    let mut other = p.clone();
    other.window.owner = 0;
    assert_eq!(choice.area_on_click(&other, &id), None);
    other = p.clone();
    other.matched = false;
    assert_eq!(choice.area_on_click(&other, &id), None);
}

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) fn row(pid: u32, producer: &str, art: bool) -> Player {
        let w = BrowserWindow {
            hwnd: 10,
            owner: pid,
            title: "Эфир".into(),
            name: "Google Chrome",
        };
        let mut p = w.manual();
        p.media = Some(BrowserMedia {
            source: producer.into(),
            title: "Эфир".into(),
            artist: String::new(),
            playing: true,
            video: Some(true),
            art: art.then(|| Image::new(1, 1, vec![1, 2, 3, 255])),
            current: false,
            duration: 12.,
            elapsed: 5.,
        });
        p
    }
    #[test]
    fn keep_art_only_for_the_same_browser_and_recent_title() {
        let mut store = Recent::default();
        let now = Instant::now();
        store.fill(&mut [row(3, "Chrome", true)], now);
        let mut extra = [row(3, "browser-tab", false), row(10, "browser-tab", false)];
        store.fill(&mut extra, now + Duration::from_secs(8));
        assert!(extra[0].media.as_ref().unwrap().art.is_some());
        assert!(extra[1].media.as_ref().unwrap().art.is_none());
        let mut expired = [row(3, "browser-tab", false)];
        store.fill(&mut expired, now + Duration::from_secs(91));
        assert!(expired[0].media.as_ref().unwrap().art.is_none());
    }
    #[test]
    fn quick_action_requires_the_current_media_source() {
        let mut choice = Choice {
            list: vec![row(10, "Chrome", false)],
            current_title: "Эфир".into(),
            current_source: "LocalPlayer".into(),
            ..Default::default()
        };
        assert!(choice.quick().is_none());
        choice.current_source = "Edge".into();
        choice.list[0].media.as_mut().unwrap().current = true;
        choice.list.push(row(11, "Edge", false));
        assert_eq!(choice.quick().unwrap().window.owner, 11);
        choice.current_source.clear();
        choice.current_title.clear();
        assert_eq!(choice.quick().unwrap().window.owner, 10);
    }

    #[test]
    fn navigation_is_reversible_and_never_uses_an_old_source() {
        let mut choice = Choice {
            list: vec![row(10, "Chrome", false), row(11, "Chrome", true)],
            current_title: "Эфир".into(),
            ..Default::default()
        };
        let first = choice.selected().unwrap().label();
        choice.next(-1);
        assert_eq!(choice.selected().unwrap().window.owner, 11);
        choice.next(1);
        assert_eq!(choice.selected().unwrap().label(), first);
        choice.list.remove(0);
        assert!(choice.click(&first).is_none());
        choice.local = true;
        assert!(choice.quick().is_none());
        choice.reset();
        assert_eq!(choice.index, 0);
        assert!(choice.pinned.is_none());
    }
}
