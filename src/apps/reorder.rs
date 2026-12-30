//! User-arranged icons. Dock order is separate from pins and launchpad order.
//! Persist only stable application tokens. Never store window titles or HWNDs.
use super::{
    App, Apps, CHIP, GRID_PAGE, Group, MAX_VISIBLE, STEP, app_token, split_label, strip_count,
};
use crate::ui::{IconZoom, Rect, Ui, WHITE};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::{
    fs,
    io::{Read, Write},
};

// Colourful, local-only stand-ins for the renderer's off-screen UI tests.
// The desktop catalogue never includes these entries.
const DEMOS: [(&str, &str); 35] = [
    ("Фото", "\u{eb9f}"),
    ("Почта", "\u{e715}"),
    ("Музыка", "\u{e8d6}"),
    ("Карты", "\u{e707}"),
    ("Книги", "\u{e8f1}"),
    ("Облако", "\u{e753}"),
    ("Видео", "\u{e714}"),
    ("Блокнот", "\u{e70b}"),
    ("Календарь", "\u{e787}"),
    ("Таймер", "\u{e823}"),
    ("Калькулятор", "\u{e8ef}"),
    ("Погода", "\u{e706}"),
    ("Терминал", "\u{e756}"),
    ("Файлы", "\u{e8b7}"),
    ("Рисование", "\u{e790}"),
    ("Камера", "\u{e722}"),
    ("Часы", "\u{e917}"),
    ("Радио", "\u{e7f6}"),
    ("Загрузки", "\u{e896}"),
    ("Избранное", "\u{e734}"),
    ("Звонки", "\u{e717}"),
    ("Параметры", "\u{e713}"),
    ("Поиск", "\u{e721}"),
    ("Контакты", "\u{e716}"),
    ("Архив", "\u{e7b8}"),
    ("Текст", "\u{e8a5}"),
    ("Студия", "\u{e7f4}"),
    ("Напоминания", "\u{ea8f}"),
    ("Чат", "\u{e8bd}"),
    ("Связь", "\u{e701}"),
    ("Новости", "\u{e8a1}"),
    ("Магазин", "\u{e719}"),
    ("Помощь", "\u{e897}"),
    ("Путешествия", "\u{e709}"),
    ("Галерея", "\u{e91b}"),
];
const DEMO_COLORS: [(u32, u32); 8] = [
    (0xfff89e80, 0xffd43569),
    (0xff59cbff, 0xff1751cc),
    (0xffbc8bfa, 0xff5933c7),
    (0xff5fe0b0, 0xff098a78),
    (0xffffc461, 0xffd26220),
    (0xff9ddcff, 0xff367ce1),
    (0xffed86b4, 0xffac286c),
    (0xff8598b5, 0xff334869),
];
pub(super) fn demo_app(i: usize) -> App {
    App::new(
        crate::i18n::tr(DEMOS[i].0).into(),
        format!("offline-{}.exe", i + 1),
        String::new(),
        format!("Lunokray.Demo!App{}", i + 1),
    )
}
impl Apps {
    pub(crate) fn set_dock_sizes(&mut self, icon: u8, spacing: u8) {
        let next = super::DockSize::new(icon, spacing);
        if self.dock_size == next {
            return;
        }
        // A captured Dock drag carries its original hit rectangles. Never
        // commit it against a different grid, even on a second display.
        if self
            .arrangement
            .grab
            .as_ref()
            .is_none_or(|g| g.lane == Lane::Dock)
        {
            self.arrangement.invalidate();
        }
        self.split_drag = None;
        self.folders.cancel_drag();
        self.clear_dock_motion();
        self.dock_size = next;
    }
    pub(super) fn arrangement_is_empty(&self) -> bool {
        self.arrangement.saved.dock.is_empty()
    }
    pub(super) fn position_pins(&mut self, ids: &[u64]) -> bool {
        if self.groups.len() != ids.len() || !self.persist_positions(Lane::Dock, ids) {
            return false;
        }
        apply(ids, &mut self.groups, |g| app_token(&g.app));
        self.folders.pack(&mut self.groups);
        self.arrangement.invalidate();
        true
    }
    pub(crate) fn pin_slot(&self, x: f32) -> usize {
        if let Some(slot) = self.separate_slot(x) {
            return slot;
        }
        ((x / self.dock_size.step).round().max(0.) as usize).min(strip_count(&self.groups))
    }
    pub(crate) fn row_slot(&self, x: f32) -> usize {
        let index = (x / STEP).round().max(0.) as usize;
        if !self.folders.any() {
            return index.min(strip_count(&self.groups));
        }
        let blocks = self.folder_blocks();
        let count = if blocks.len() > MAX_VISIBLE {
            MAX_VISIBLE - 1
        } else {
            blocks.len()
        };
        blocks
            .get(index.min(count))
            .map_or(self.groups.len(), |b| b.start)
    }
    pub(crate) fn pin_dragging(&self) -> bool {
        self.drag_pin.is_some()
    }
    pub(crate) fn pin_drop(&mut self, slot: usize) -> Option<String> {
        let app = self.drag_pin.take()?;
        self.finish_icons(false);
        Some(self.pin_from_launcher(app, slot))
    }
    pub(super) fn draw_marker(ui: &mut Ui, x: f32, y: f32) {
        ui.rect(x - 4., y + 4., 8., 36., 4., 0x44000000);
        ui.rect(x - 1.6, y + 5., 3.2, 34., 1.6, ui.accent);
        ui.rect(x - 3., y + 2., 6., 6., 3., ui.accent);
    }
    pub(super) fn draw_pin_row(&self, ui: &mut Ui) {
        let y = ui.height - 44.;
        let hot = self.pin_cursor.is_some();
        ui.rect(
            0.,
            y,
            ui.width,
            44.,
            14.,
            if hot { 0xff383343 } else { 0xff24242e },
        );
        ui.icon(6., y, 34., 44., "\u{e718}", 16., ui.accent);
        let label = if self
            .drag_pin
            .as_ref()
            .and_then(|a| self.folders.owner(a))
            .is_some()
        {
            crate::i18n::pick("Переместить группу", "Move group", "移动分组")
        } else if self.drag_pin.as_ref().is_some_and(|a| self.pinned(a)) {
            "Переместить значок"
        } else {
            "Закрепить на панели"
        };
        ui.text(41., y, 167., 44., label, 13.3, WHITE, 600);
        ui.rect(201., y + 10., 1., 24., 0., 0x33ffffff);
        // One launcher slot per folder, even when its Dock view is expanded.
        // Slot IDs still refer to the uncompressed list used by drop handlers.
        let blocks = self.folder_blocks();
        let cursor = self
            .pin_cursor
            .map(|slot| blocks.iter().take_while(|b| b.start < slot).count());
        let moving = cursor.zip(self.drag_pin.as_ref());
        let old = moving.and_then(|(_, app)| {
            blocks
                .iter()
                .position(|b| self.groups[b.clone()].iter().any(|g| g.app.key == app.key))
        });
        let length = blocks.len() + usize::from(moving.is_some() && old.is_none());
        let visible = if length > MAX_VISIBLE {
            MAX_VISIBLE - 1
        } else {
            length
        };
        let moving = moving.map(|(i, app)| {
            let at = i
                .saturating_sub(usize::from(old.is_some_and(|j| j < i)))
                .min(visible.saturating_sub(1));
            (at, app)
        });
        let tile = |ui: &mut Ui, app: &App, slot: usize, side: f32| {
            let cx = super::GRID_PIN_X + STEP * (slot as f32 + 0.5);
            let cy = y + 22.;
            if let Some(id) = self.folders.owner(app) {
                self.folder_tile(ui, id, cx, cy, side);
            } else {
                self.photo(ui, app, cx - side * 0.5, cy - side * 0.5, side);
            }
        };
        for (i, (_, b)) in blocks
            .iter()
            .enumerate()
            .filter(|(index, _)| Some(*index) != old)
            .take(visible.saturating_sub(usize::from(moving.is_some())))
            .enumerate()
        {
            let offset = usize::from(moving.is_some_and(|(slot, _)| i >= slot));
            tile(ui, &self.groups[b.start].app, i + offset, 25.);
        }
        if let Some((at, app)) = moving {
            let x = super::GRID_PIN_X + STEP * at as f32;
            ui.rect(x + 2., y + 4., 34., 36., 10., 0x33ffffff);
            tile(ui, app, at, 28.);
            Self::draw_marker(ui, x, y);
        } else if let Some(at) = cursor {
            Self::draw_marker(ui, super::GRID_PIN_X + STEP * at.min(visible) as f32, y);
        }
    }
    pub fn demo_catalogue(&mut self) {
        if self.interactive || !self.profile.as_os_str().is_empty() {
            return;
        }
        self.catalog = (0..DEMOS.len()).map(demo_app).collect();
        self.preview_pins(6);
    }
    pub(super) fn demo_icon(&self, ui: &mut Ui, a: &App, x: f32, y: f32, size: f32) -> bool {
        if !self.profile.as_os_str().is_empty() {
            return false;
        }
        let Some(i) = a
            .launch
            .strip_prefix("offline-")
            .and_then(|s| s.strip_suffix(".exe"))
            .and_then(|s| s.parse::<usize>().ok())
            .and_then(|n| n.checked_sub(1))
            .filter(|&i| i < DEMOS.len())
        else {
            return false;
        };
        let (top, bottom) = DEMO_COLORS[i % DEMO_COLORS.len()];
        ui.gradient(x, y, size, size, size * 0.26, top, bottom);
        ui.icon(x, y, size, size, DEMOS[i].1, size * 0.55, WHITE);
        true
    }
}
#[cfg(test)]
mod tests;

const MAX_KEYS: usize = 8192;
const GRID_W: f32 = 692. / 7.;
const GRID_H: f32 = 81.5;
const SNAP: Duration = Duration::from_millis(115);

#[derive(Default, Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct Saved {
    dock: Vec<u64>,
    launcher: Vec<u64>,
}
impl Saved {
    fn read(path: &Path) -> Option<Self> {
        let file = match fs::File::open(path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(Self::default()),
            _ => return None,
        };
        let mut bytes = Vec::new();
        file.take(512 * 1024 + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() > 512 * 1024 {
            return None;
        }
        let mut saved: Self = serde_json::from_slice(&bytes).ok()?;
        for entries in [&mut saved.dock, &mut saved.launcher] {
            if entries.len() > MAX_KEYS {
                return None;
            }
            let mut seen = HashSet::new();
            entries.retain(|v| seen.insert(*v));
        }
        Some(saved)
    }
    fn save(&self, path: &Path, omitted: &HashSet<u64>) -> std::io::Result<()> {
        let mut persist = self.clone();
        persist.dock.retain(|id| !omitted.contains(id));
        persist.launcher.retain(|id| !omitted.contains(id));
        let bytes = serde_json::to_vec(&persist)?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?
        }
        let tmp = path.with_extension(format!("json.{}.new", std::process::id()));
        let mut file = fs::File::create_new(&tmp)?;
        let result = file.write_all(&bytes);
        drop(file);
        let done = result.and_then(|_| fs::rename(&tmp, path));
        if done.is_err() {
            let _ = fs::remove_file(tmp);
        }
        done
    }
    /// Refill only slots belonging to currently present apps. A closed
    /// application can therefore come back between its former neighbours.
    fn arrange(&mut self, which: Lane, items: &[u64]) -> bool {
        let set: HashSet<_> = items.iter().copied().collect();
        if set.len() != items.len() || items.len() > MAX_KEYS {
            return false;
        }
        let order = match which {
            Lane::Dock => &mut self.dock,
            Lane::Grid => &mut self.launcher,
        };
        let mut iter = items.iter().copied();
        let mut spare = MAX_KEYS - items.len();
        order.retain(|id| {
            if set.contains(id) {
                true
            } else if spare != 0 {
                spare -= 1;
                true
            } else {
                false
            }
        });
        for slot in order.iter_mut() {
            if set.contains(slot)
                && let Some(key) = iter.next()
            {
                *slot = key
            }
        }
        order.extend(iter);
        true
    }
}
fn apply<T>(ranks: &[u64], list: &mut [T], key: impl Fn(&T) -> u64) {
    if ranks.is_empty() {
        return;
    }
    let by_key: HashMap<_, _> = ranks.iter().enumerate().map(|(i, k)| (*k, i)).collect();
    list.sort_by_cached_key(|a| by_key.get(&key(a)).copied().unwrap_or(usize::MAX));
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lane {
    Dock,
    Grid,
}
#[derive(Clone, Copy)]
pub(super) struct Slide {
    from: f32,
    to: f32,
    since: Instant,
}
impl Slide {
    fn still(i: usize, now: Instant) -> Self {
        Self {
            from: i as f32,
            to: i as f32,
            since: now,
        }
    }
    pub(super) fn at(&self, now: Instant) -> f32 {
        let t = now.saturating_duration_since(self.since).as_secs_f32() / SNAP.as_secs_f32();
        if t >= 1. {
            return self.to;
        }
        self.to + (self.from - self.to) * (1. - t).powi(3)
    }
    pub(super) fn set(&mut self, now: Instant, dest: usize, motion: bool) {
        if !motion {
            *self = Self::still(dest, now);
            return;
        }
        if self.to != dest as f32 {
            self.from = self.at(now);
            self.to = dest as f32;
            self.since = now;
        }
    }
}
/// Project the stored hit rectangle, rather than assuming a scale or a monitor origin.
struct Grab {
    lane: Lane,
    ids: Vec<u64>,
    src: usize,
    n: usize,
    origin: (f32, f32),
    pitch: (f32, f32),
    start: (f32, f32),
    cursor: (f32, f32),
    target: Option<usize>,
    exchange: bool,
    motion: bool,
    original_page: usize,
    prior_selection: usize,
}
impl Grab {
    fn update(&mut self, x: f32, y: f32, page: usize, exchange: bool) {
        let ox = (x - self.origin.0) / self.pitch.0;
        let oy = (y - self.origin.1) / self.pitch.1;
        let dx = (x - self.start.0) / self.pitch.0;
        let dy = (y - self.start.1) / self.pitch.1;
        self.exchange = self.lane == Lane::Grid || exchange;
        self.target = match self.lane {
            Lane::Dock => {
                let pos = (self.src as f32 + dx).clamp(0., self.n as f32 - 1.);
                self.cursor = (pos, dy.clamp(-0.06, 0.06));
                ((-0.42..=self.n as f32 + 0.42).contains(&ox) && (-0.55..=1.55).contains(&oy))
                    .then_some(pos.round() as usize)
            }
            Lane::Grid => {
                self.cursor = (
                    ((self.src % 7) as f32 + dx).clamp(0., 6.),
                    ((self.src % GRID_PAGE / 7) as f32 + dy).clamp(0., 3.),
                );
                let at = page * GRID_PAGE
                    + (oy.floor().clamp(0., 3.) as usize) * 7
                    + ox.floor().clamp(0., 6.) as usize;
                ((0.0..7.).contains(&ox) && (0.0..4.).contains(&oy) && at < self.n).then_some(at)
            }
        }
    }
    fn position(&self, i: usize) -> usize {
        let Some(dst) = self.target else { return i };
        if self.src == i {
            return dst;
        }
        if self.exchange {
            if i == dst {
                return self.src;
            }
        } else if self.src < i && i <= dst {
            return i - 1;
        } else if dst <= i && i < self.src {
            return i + 1;
        }
        i
    }
}

#[derive(Default)]
pub(super) struct Arrangement {
    saved: Saved,
    path: Option<PathBuf>,
    invalid: bool,
    // Preserve the launcher's automatic order even after rearranging the Dock.
    original: Vec<u64>,
    grab: Option<Grab>,
    slides: Vec<Slide>,
    until: Option<Instant>,
}
impl Arrangement {
    pub(super) fn load(profile: &Path) -> Self {
        if profile.as_os_str().is_empty() {
            return Self::default();
        }
        let path = profile.with_file_name("icon-order.json");
        let data = Saved::read(&path);
        Self {
            path: Some(path),
            invalid: data.is_none(),
            saved: data.unwrap_or_default(),
            ..Default::default()
        }
    }
    pub(super) fn dock(&mut self, groups: &mut [Group], pins: usize) {
        apply(&self.original, &mut groups[pins..], |g| app_token(&g.app));
        self.original = groups.iter().map(|g| app_token(&g.app)).collect();
        apply(&self.saved.dock, groups, |g| app_token(&g.app));
    }
    pub(super) fn native(&self, groups: &mut [&App]) {
        apply(&self.original, groups, |a| app_token(a));
    }
    pub(super) fn grid(&self, apps: &mut [App]) {
        apply(&self.saved.launcher, apps, app_token);
    }
    pub(super) fn invalidate(&mut self) {
        self.grab = None;
        self.slides.clear();
        self.until = None;
    }
    pub(super) fn begin_projected(&mut self, count: usize, now: Instant) -> Vec<Slide> {
        let slides = std::mem::take(&mut self.slides);
        self.invalidate();
        if slides.len() == count {
            slides
        } else {
            (0..count).map(|i| Slide::still(i, now)).collect()
        }
    }
    pub(super) fn moving_slots(&mut self, now: Instant) {
        self.until = Some(now + SNAP);
    }
    pub(super) fn settle_projected(&mut self, starts: &[f32], now: Instant) {
        self.slides = starts
            .iter()
            .enumerate()
            .map(|(i, &from)| Slide {
                from,
                to: i as f32,
                since: now,
            })
            .collect();
        self.moving_slots(now);
    }
    pub(super) fn after_drop(&self, i: usize, now: Instant) -> Option<f32> {
        self.slides.get(i).map(|s| s.at(now))
    }
    pub(super) fn animating(&mut self, now: Instant) -> bool {
        if self.until.is_some_and(|end| end <= now) {
            self.until = None;
            if self.grab.is_none() {
                self.slides.clear()
            }
            return true;
        }
        self.until.is_some()
    }
    fn retarget(&mut self, now: Instant) {
        let Some(grab) = &self.grab else { return };
        if grab.lane != Lane::Dock {
            return;
        }
        for (i, slide) in self.slides.iter_mut().enumerate() {
            slide.set(now, grab.position(i), grab.motion);
        }
        if grab.motion {
            self.until = Some(now + SNAP)
        }
    }
}
fn shift<T>(list: &mut [T], src: usize, dst: usize, exchange: bool) {
    if exchange {
        list.swap(src, dst)
    } else if src < dst {
        list[src..=dst].rotate_left(1)
    } else if src > dst {
        list[dst..=src].rotate_right(1)
    }
}
impl Apps {
    fn icon_ids(&self, lane: Lane) -> Vec<u64> {
        match lane {
            Lane::Dock => self.groups.iter().map(|g| app_token(&g.app)).collect(),
            Lane::Grid => self.library.iter().map(app_token).collect(),
        }
    }
    fn persist_positions(&mut self, lane: Lane, items: &[u64]) -> bool {
        let mut next = self.arrangement.saved.clone();
        if !next.arrange(lane, items) {
            return false;
        }
        if self.interactive
            && let Some(path) = &self.arrangement.path
        {
            if self.arrangement.invalid {
                return false;
            }
            // Items that only have a PID have no stable identity after restart.
            let temporary = self
                .screens
                .all_or(&self.groups)
                .iter()
                .filter(|g| g.app.launch.is_empty() && g.app.model.starts_with("pid-"))
                .map(|g| app_token(&g.app))
                .collect();
            if next.save(path, &temporary).is_err() {
                return false;
            }
        }
        if lane == Lane::Dock {
            self.screens.each_layer(|list| {
                apply(&next.dock, list, |g| app_token(&g.app));
                self.folders.pack(list);
            });
        }
        self.arrangement.saved = next;
        true
    }
    pub(super) fn nudge_icon(&mut self, a: &App, step: i32) -> bool {
        let Some(i) = self.groups.iter().position(|g| g.app.key == a.key) else {
            return false;
        };
        if self.folders.any() {
            return self.nudge_block(i, step, false);
        }
        let j = (i as i32 + step).clamp(0, self.groups.len() as i32 - 1) as usize;
        if i == j {
            return true;
        }
        let mut ids = self.icon_ids(Lane::Dock);
        ids.swap(i, j);
        if !self.persist_positions(Lane::Dock, &ids) {
            return false;
        }
        self.arrangement.invalidate();
        self.groups.swap(i, j);
        self.clear_zoom();
        true
    }
    pub fn begin_icons(&mut self, id: &str, bounds: Rect, start: (f32, f32), motion: bool) {
        self.drag_pin = None;
        self.pin_cursor = None;
        self.split_drag = None;
        self.folders.cancel_drag();
        // The dragged icon has its own rendering. Let the neighbours fade
        // down from their current sizes instead of snapping on first motion.
        if self.dock_lens.is_some() && id.starts_with("a:t:") {
            self.dock_pointer(None);
            self.grid_motion = Default::default();
        } else {
            self.clear_zoom();
        }
        if id.starts_with("a:t:") && self.split_begin(id, bounds, motion) {
            return;
        }
        self.press_front = None;
        self.window_fx.cancel();
        if let Some(token) = super::suffix(id, "a:r:") {
            self.drag_pin = self
                .results
                .iter()
                .find(|e| e.result_token() == token as u64)
                .and_then(|e| e.app.as_ref())
                .filter(|a| a.can_launch())
                .cloned();
            return;
        }
        if let Some(handle) = super::suffix(id, "a:w:") {
            self.drag_pin = self
                .tasks
                .iter()
                .find(|w| w.handle as usize == handle)
                .map(|w| self.identify(w))
                .filter(|a| a.can_launch());
            return;
        }
        let lane = if id.starts_with("a:t:") {
            Lane::Dock
        } else if id.starts_with("a:g:") && self.panel == "launcher" && !self.searching() {
            Lane::Grid
        } else {
            return;
        };
        let Ok(token) = id[4..].parse::<u64>() else {
            return;
        };
        let ids = self.icon_ids(lane);
        let mut matching = ids.iter().enumerate().filter(|(_, key)| **key == token);
        let Some((src, _)) = matching.next() else {
            return;
        };
        if matching.next().is_some() || bounds.w < 1. || bounds.h < 1. {
            return;
        }
        let n = if lane == Lane::Dock {
            strip_count(&self.groups)
        } else {
            ids.len()
        };
        if src >= n || (lane == Lane::Grid && src / GRID_PAGE != self.page) {
            return;
        }
        let (pitch, origin) = if lane == Lane::Dock {
            (
                (bounds.w, bounds.h),
                (bounds.x - src as f32 * bounds.w, bounds.y),
            )
        } else {
            let (sx, sy) = (bounds.w / (GRID_W - 4.), bounds.h / 78.);
            let pitch = (GRID_W * sx, GRID_H * sy);
            (
                pitch,
                (
                    bounds.x - 2. * sx - (src % 7) as f32 * pitch.0,
                    bounds.y - 2. * sy - (src % GRID_PAGE / 7) as f32 * pitch.1,
                ),
            )
        };
        let now = Instant::now();
        if lane == Lane::Dock {
            if self.arrangement.slides.len() != n {
                self.arrangement.slides = (0..n).map(|i| Slide::still(i, now)).collect();
            }
        } else {
            self.drag_pin = Some(self.library[src].clone());
            self.grid_keys = false
        }
        self.arrangement.grab = Some(Grab {
            lane,
            ids,
            src,
            n,
            origin,
            pitch,
            start,
            cursor: (0., 0.),
            target: Some(src),
            exchange: lane == Lane::Grid,
            motion,
            original_page: self.page,
            prior_selection: self.selected,
        });
    }
    pub fn follow_icons(&mut self, x: f32, y: f32, exchange: bool) {
        if self.split_follow(x, y, exchange) {
            return;
        }
        if let Some(g) = self.arrangement.grab.as_mut() {
            let prev = (g.target, g.exchange);
            g.update(x, y, self.page, exchange);
            let changed = prev != (g.target, g.exchange);
            let source = g.src;
            let candidate = g.target.and_then(|dest| {
                let px = (x - g.origin.0) / g.pitch.0;
                let py = (y - g.origin.1) / g.pitch.1;
                (g.lane == Lane::Dock
                    && !g.exchange
                    && (0.18..=0.82).contains(&py)
                    && (px - (dest as f32 + 0.5)).abs() <= 0.265)
                    .then_some((dest, (dest as f32 + 0.5) * self.dock_size.step))
            });
            self.folder_candidate(source, candidate);
            if changed {
                self.arrangement.retarget(Instant::now());
            }
        }
    }
    // A held icon can stay still while Ctrl changes. Keep the neighbours
    // consistent with the final drop even if there is no WM_MOUSEMOVE.
    pub fn exchange_icons(&mut self, ctrl: bool) -> bool {
        if ctrl {
            self.folders.cancel_drag();
        }
        if self.split_exchange(ctrl) {
            return true;
        }
        let Some(g) = self.arrangement.grab.as_mut() else {
            return false;
        };
        if g.lane != Lane::Dock || g.exchange == ctrl {
            return false;
        }
        g.exchange = ctrl;
        self.arrangement.retarget(Instant::now());
        true
    }
    pub fn wheel_icons(&mut self, x: f32, y: f32, steps: i32) {
        if self
            .arrangement
            .grab
            .as_ref()
            .is_some_and(|g| g.lane == Lane::Grid)
        {
            self.turn(-steps.signum());
            self.follow_icons(x, y, true)
        }
    }
    /// An ordinary reorder never launches, closes or pins a program. If the
    /// source list changed or capture was lost, discard the preview.
    pub fn finish_icons(&mut self, commit: bool) -> bool {
        self.drag_pin = None;
        self.pin_cursor = None;
        if self.finish_folder_drag(commit) {
            return true;
        }
        if let Some(result) = self.split_finish(commit) {
            return result;
        }
        let Some(g) = self.arrangement.grab.take() else {
            return true;
        };
        if self.icon_ids(g.lane) != g.ids {
            self.arrangement.invalidate();
            return true;
        }
        let mut dst = g.target.filter(|_| commit).unwrap_or(g.src);
        let mut ok = true;
        if dst != g.src {
            let mut ids = g.ids.clone();
            shift(&mut ids, g.src, dst, g.exchange);
            if !self.persist_positions(g.lane, &ids) {
                ok = false;
                dst = g.src;
            }
        }
        if g.lane == Lane::Dock {
            shift(&mut self.groups, g.src, dst, g.exchange);
            let slides = &mut self.arrangement.slides;
            if g.motion && slides.len() == g.n {
                let now = Instant::now();
                // The lifted icon is actually under the pointer. Settle from
                // there, even when the last pointer move crossed several cells.
                slides[g.src] = Slide {
                    from: g.cursor.0,
                    to: g.cursor.0,
                    since: now,
                };
                shift(slides, g.src, dst, g.exchange);
                for (i, s) in slides.iter_mut().enumerate() {
                    s.set(now, i, true)
                }
                self.arrangement.until = Some(now + SNAP);
            } else {
                self.arrangement.invalidate();
            }
        } else {
            shift(&mut self.library, g.src, dst, true);
            if dst == g.src {
                self.page = g.original_page;
                self.selected = g.prior_selection;
            } else {
                self.page = dst / GRID_PAGE;
                self.selected = dst;
            }
            self.grid_keys = false;
            self.request_page();
        }
        self.clear_zoom();
        self.press_front = None;
        ok
    }
    pub fn drag_active(&self) -> bool {
        self.arrangement.grab.is_some() || self.drag_pin.is_some() || self.split_drag.is_some()
    }

    pub fn strip(&mut self, ui: &mut Ui, frame: Option<Instant>) {
        let primary = frame.is_some();
        let size = self.dock_size;
        let step = size.step;
        if self.draw_separate(ui, frame) {
            return;
        }
        let n = strip_count(&self.groups);
        let hovered = super::buttons::token(&ui.hover).and_then(|(key, _)| {
            self.groups
                .iter()
                .take(n)
                .position(|g| app_token(&g.app) == key)
                .map(|i| (i, i as f32 * step, step))
        });
        self.update_dock_motion(ui, primary, hovered, self.groups.len() > MAX_VISIBLE);
        let zoom = size.zoom(self.dock_lens.is_some());
        let now = frame.unwrap_or_else(Instant::now);
        let grab = self
            .arrangement
            .grab
            .as_ref()
            .filter(|g| primary && g.lane == Lane::Dock);
        if let Some(g) = grab
            && let Some(dst) = g.target
        {
            let x = dst as f32 * step;
            ui.rect(x + 2., 4., step - 4., 36., 10., 0x22ffffff);
            ui.rect(x + 9., 39., step - 18., 2.5, 1.25, ui.accent);
        }
        for (i, g) in self.groups.iter().take(n).enumerate() {
            let id = format!("a:t:{}", app_token(&g.app));
            let x = i as f32 * step;
            // Keep the drop targets on the stationary grid even while the
            // artwork is moving. The original pressed target owns the drag.
            ui.raw_hit(&id, x, 0., step, 44., &g.app.name);
            if grab.is_some_and(|m| m.src == i) {
                continue;
            }
            let x = if primary && ui.motion {
                self.arrangement
                    .slides
                    .get(i)
                    .map_or(x, |s| s.at(now) * step)
            } else {
                x
            };
            let t = self.dock_progress(ui, primary, i, &id);
            let (attention, unread) = self.attention.indicators(g);
            if self.flash && attention {
                ui.rect(x + 1.5, 3.5, step - 3., 37., 10., 0x52ff9860);
                ui.rect(x + 9., 38., step - 18., 3., 1.5, 0xffffae71);
            }
            self.zoom_photo(ui, &g.app, (x + step / 2., 21.5), zoom, t);
            if self.badges
                && let Some(n) = unread
            {
                let count = if n > 99 { "99+".into() } else { n.to_string() };
                let w = if n > 99 {
                    21.
                } else if n > 9 {
                    17.
                } else {
                    14.
                };
                let left = x + size.badge_right() - w;
                ui.rect(left - 1., 1., w + 2., 16., 8., 0xff25222e);
                ui.rect(left, 2., w, 14., 7., 0xfffb5268);
                ui.center(left, 1.5, w, 14., &count, 9.3, WHITE, 700);
            }
            if !g.windows.is_empty() {
                let active = g.windows.iter().any(|w| w.handle == self.front);
                let width = if active {
                    13.
                } else if g.windows.len() > 1 {
                    8.
                } else {
                    5.
                };
                ui.rect(
                    x + (step - width) * 0.5,
                    38.5,
                    width,
                    3.,
                    1.5,
                    if active { WHITE } else { 0xff91919b },
                );
            }
        }
        if let Some(g) = grab {
            let cx = (g.cursor.0 + 0.5) * step;
            let cy = 20.5 + g.cursor.1 * 44.;
            let tile = (size.icon + 9.).min(step - 2.).min(35.);
            let lifted = (size.icon + 4.).min(tile - 2.);
            ui.rect(
                cx - tile / 2.,
                cy - tile / 2. + 0.5,
                tile,
                tile,
                11.,
                0xe5373b4c,
            );
            self.photo(
                ui,
                &self.groups[g.src].app,
                cx - lifted / 2.,
                cy - lifted / 2.,
                lifted,
            );
        }
        if primary {
            self.paint_folder_drag(ui, now);
        }
        if self.groups.len() > MAX_VISIBLE {
            size.more(ui, n as f32 * step);
        }
        if primary && let Some(at) = self.pin_cursor {
            Self::draw_marker(ui, at.min(n) as f32 * step, 0.);
        }
    }
    pub(super) fn draw_grid(&mut self, ui: &mut Ui) {
        let grab = self
            .arrangement
            .grab
            .as_ref()
            .filter(|g| g.lane == Lane::Grid);
        if grab.is_none() {
            self.grid_motion.update(ui, "a:g:");
        }
        let stride = 692.0 / 7.0;
        for (i, a) in self
            .library
            .iter()
            .skip(self.page * GRID_PAGE)
            .take(GRID_PAGE)
            .enumerate()
        {
            let x = (i % 7) as f32 * stride;
            let y = 87.0 + (i / 7) as f32 * 81.5;
            let slot = self.page * GRID_PAGE + i;
            if grab.is_some_and(|g| g.target == Some(slot)) {
                ui.rect(x + 3., y + 2., stride - 6., 78., 15., 0x28ffffff);
                ui.rect(x + stride * 0.5 - 15., y + 75., 30., 2.8, 1.4, ui.accent);
                continue;
            }
            let a = if let Some(g) = grab
                && g.src == slot
            {
                if let Some(other) = g.target {
                    &self.library[other]
                } else {
                    continue;
                }
            } else {
                a
            };
            let id = format!("a:g:{}", app_token(a));
            let name = self.label(a);
            if self.grid_keys && self.selected == self.page * GRID_PAGE + i {
                ui.rect(x + 2.0, y + 2.0, stride - 4.0, 78.0, 12.0, CHIP);
            }
            if grab.is_none() {
                ui.raw_button(&id, x + 2., y + 2., stride - 4., 78., 12., &name);
            }
            let t = self.grid_motion.progress(ui, &id);
            self.zoom_photo(
                ui,
                a,
                (x + stride / 2., y + 25.),
                IconZoom {
                    rest: 36.,
                    peak: 39.75,
                    lift: 0.,
                },
                t,
            );
            if self.pinned(a) {
                ui.rect(x + stride * 0.5 + 27.0, y + 11.0, 5.0, 5.0, 2.5, ui.accent);
            }
            let (line1, line2) = split_label(&name);
            let first_size = if line1.chars().count() > 13 {
                11.0
            } else {
                11.8
            };
            ui.raw_center(
                x + 2.0,
                y + 48.0,
                stride - 4.0,
                14.0,
                line1,
                first_size,
                WHITE,
                400,
            );
            if !line2.is_empty() {
                ui.raw_center(
                    x + 2.0,
                    y + 62.0,
                    stride - 4.0,
                    14.0,
                    line2,
                    11.8,
                    WHITE,
                    400,
                );
            }
        }
        if let Some(g) = grab
            && self.pin_cursor.is_none()
        {
            let cx = (g.cursor.0 + 0.5) * GRID_W;
            let cy = 87. + g.cursor.1 * GRID_H + 34.;
            ui.rect(cx - 30., cy - 30., 60., 60., 18., 0xe5373b4c);
            self.photo(ui, &self.library[g.src], cx - 22., cy - 22., 44.);
        }
    }
}
