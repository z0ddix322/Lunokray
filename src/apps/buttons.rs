//! Optional labelled window buttons. The underlying application order is
//! shared with the grouped view and never contains a transient window handle.
use super::*;
use crate::{taskbar::Buttons, ui::Rect};
const MAX_WIDTH: f32 = 570.;
const LABEL_SPACE: f32 = 91.;
#[derive(Clone, Copy, Debug, PartialEq)]
struct Button {
    group: usize,
    end: usize,
    folder: Option<u64>,
    window: Option<usize>,
    x: f32,
    width: f32,
}
impl Button {
    fn id(self, groups: &[Group]) -> String {
        if let Some(id) = self.folder {
            return format!("a:t:f{id}");
        }
        let g = &groups[self.group];
        let mut id = format!("a:t:{}", app_token(&g.app));
        if let Some(i) = self.window {
            let w = &g.windows[i];
            id.push_str(&format!(":{}:{}", w.handle, w.pid));
        }
        id
    }
}
struct Line {
    items: Vec<Button>,
    count: usize,
    width: f32,
}
impl Line {
    fn position(&self, x: f32) -> usize {
        self.items
            .iter()
            .take(self.count)
            .find(|b| x < b.x + b.width * 0.5)
            .map_or_else(
                || {
                    self.items
                        .get(self.count)
                        .map_or_else(|| self.items.last().map_or(0, |b| b.end), |b| b.group)
                },
                |b| b.group,
            )
    }
    fn marker(&self, index: usize) -> f32 {
        self.items
            .iter()
            .take(self.count)
            .find(|b| b.group >= index)
            .map_or_else(
                || self.items.get(self.count).map_or(self.width, |b| b.x),
                |b| b.x,
            )
    }
}
pub(super) fn token(id: &str) -> Option<(u64, Option<(isize, u32)>)> {
    let mut parts = id.strip_prefix("a:t:")?.split(':');
    let t = parts.next()?.parse().ok()?;
    let key = if let Some(h) = parts.next() {
        Some((h.parse().ok()?, parts.next()?.parse().ok()?))
    } else {
        None
    };
    if parts.next().is_some() {
        None
    } else {
        Some((t, key))
    }
}
pub(super) struct SplitDrag {
    source: usize,
    held: usize,
    target: Option<usize>,
    slides: Vec<super::reorder::Slide>,
    header: bool,
    over_header: bool,
    cursor: f32,
    dest: Option<usize>,
    line: Line,
    bounds: Rect,
    scale: f32,
    exchange: bool,
    ids: Vec<u64>,
}
impl SplitDrag {
    /// Keep a folder and its visible children together when dragged across
    /// another block. A drag inside a folder still reorders individual members.
    fn retarget(&mut self, now: Instant) {
        if self.slides.is_empty() {
            return;
        }
        let visible = &self.line.items[..self.line.count];
        let target = self.target.unwrap_or(self.held);
        let within =
            visible[self.held].end == visible[target].end && !self.header && !self.over_header;
        let mut blocks: Vec<Vec<usize>> = vec![];
        for (i, b) in visible.iter().enumerate() {
            if !within
                && i > 0
                && visible[i - 1].end == b.end
                && let Some(last) = blocks.last_mut()
            {
                last.push(i);
            } else {
                blocks.push(vec![i]);
            }
        }
        let at = |i| blocks.iter().position(|v| v.contains(&i));
        if let Some((source, dest)) = at(self.held).zip(at(target)) {
            if self.exchange {
                blocks.swap(source, dest);
            } else {
                let item = blocks.remove(source);
                blocks.insert(dest, item);
            }
        }
        for (dest, i) in blocks.into_iter().flatten().enumerate() {
            self.slides[i].set(now, dest, true);
        }
    }
}
impl Apps {
    fn line(&self) -> Option<Line> {
        self.line_for(&self.groups)
    }
    fn line_for(&self, groups: &[Group]) -> Option<Line> {
        let folders = self.folders.any();
        if self.buttons == Buttons::Grouped && !folders {
            return None;
        }
        let step = self.dock_size.step;
        let label = step + LABEL_SPACE;
        // Project headers first. Hidden members consume neither a labelled
        // window button nor an overflow slot. Window identities stay intact.
        let mut cells = Vec::with_capacity(groups.len());
        let mut windows = 0;
        let mut previous = None;
        let mut end = 0;
        for (i, group) in groups.iter().enumerate() {
            if let Some(id) = self.folders.owner(&group.app) {
                if previous != Some(id) {
                    end = i + groups[i..]
                        .iter()
                        .take_while(|g| self.folders.owner(&g.app) == Some(id))
                        .count();
                    cells.push(Button {
                        group: i,
                        end,
                        folder: Some(id),
                        window: None,
                        x: 0.,
                        width: step,
                    });
                }
                previous = Some(id);
                if !self.folders.open(id) {
                    continue;
                }
            } else {
                previous = None;
                end = i + 1;
            }
            windows += group.windows.len();
            cells.push(Button {
                group: i,
                end,
                folder: None,
                window: None,
                x: 0.,
                width: step,
            });
        }
        let icons = cells
            .iter()
            .filter(|b| b.folder.is_some() || groups[b.group].windows.is_empty())
            .count();
        let labels = windows > 0
            && (self.buttons == Buttons::Separate
                || self.buttons == Buttons::Adaptive
                    && icons as f32 * step + windows as f32 * label <= MAX_WIDTH);
        if !labels && !folders {
            return None;
        }
        let mut items = if labels {
            let mut list = Vec::with_capacity(windows + icons);
            for b in cells {
                let windows = &groups[b.group].windows;
                if b.folder.is_some() || windows.is_empty() {
                    list.push(b);
                } else {
                    list.extend((0..windows.len()).map(|i| Button {
                        window: Some(i),
                        width: label,
                        ..b
                    }));
                }
            }
            list
        } else {
            cells
        };
        let total = items.len();
        let capacity = if labels {
            MAX_VISIBLE.min((MAX_WIDTH / step) as usize)
        } else {
            MAX_VISIBLE
        };
        let count = if total > capacity {
            capacity - 1
        } else {
            total
        };
        let shown = items
            .iter()
            .take(count)
            .filter(|b| b.window.is_some())
            .count();
        let more = usize::from(total > count);
        let width = (MAX_WIDTH - (count - shown + more) as f32 * step) / shown.max(1) as f32;
        let mut x = 0.;
        for b in items.iter_mut().take(count) {
            if b.window.is_some() {
                b.width = width.clamp(step, label);
            }
            b.x = x;
            x += b.width;
        }
        if let Some(button) = items.get_mut(count) {
            button.x = x;
        }
        Some(Line {
            items,
            count,
            width: x + more as f32 * step,
        })
    }
    pub(super) fn all_members_visible(&self, id: u64) -> bool {
        self.line().is_some_and(|line| {
            line.items[..line.count]
                .iter()
                .any(|b| b.folder == Some(id))
                && !line.items[line.count..]
                    .iter()
                    .any(|b| self.folders.owner(&self.groups[b.group].app) == Some(id))
        })
    }
    pub(super) fn width_for(&self, groups: &[Group]) -> f32 {
        self.line_for(groups).map_or_else(
            || groups.len().min(MAX_VISIBLE) as f32 * self.dock_size.step,
            |line| line.width,
        )
    }
    /// A single app may use several button slots when grouping is off.
    pub(super) fn visible_groups(&self) -> usize {
        self.line().map_or_else(
            || strip_count(&self.groups),
            |line| line.items[..line.count].last().map_or(0, |b| b.end),
        )
    }

    pub(super) fn last_insert(&self, moved: &[u64]) -> usize {
        let Some(line) = self.line() else {
            return strip_count(&self.groups).saturating_sub(moved.len());
        };
        let reserved = line
            .items
            .iter()
            .filter(|b| moved.contains(&app_token(&self.groups[b.group].app)))
            .count();
        let mut available = line.count.saturating_sub(reserved);
        if self.folders.any() {
            let mut slot = 0;
            for block in self.folder_blocks() {
                let remaining = self.groups[block.clone()]
                    .iter()
                    .filter(|g| !moved.contains(&app_token(&g.app)))
                    .count();
                if remaining == 0 {
                    continue;
                }
                let buttons = line
                    .items
                    .iter()
                    .filter(|b| block.contains(&b.group))
                    .count();
                if buttons > available {
                    break;
                }
                available -= buttons;
                slot += remaining;
            }
            return slot;
        }
        self.groups
            .iter()
            .filter(|g| !moved.contains(&app_token(&g.app)))
            .take_while(|g| {
                let needed = g.windows.len().max(1);
                if needed > available {
                    return false;
                }
                available -= needed;
                true
            })
            .count()
    }
    pub(super) fn separate_slot(&self, x: f32) -> Option<usize> {
        self.line().map(|l| l.position(x))
    }
    pub(super) fn separate_more(&self, menu: &mut Menu) -> bool {
        let Some(line) = self.line() else {
            return false;
        };
        for b in line.items.iter().skip(line.count) {
            let g = &self.groups[b.group];
            let entry = if let Some(id) = b.folder {
                Entry::new(
                    self.folders.title(id),
                    "",
                    "\u{e8b7}",
                    None,
                    Action::DockFolder(super::folders::Command::Show(id)),
                )
            } else if let Some(i) = b.window {
                let w = &g.windows[i];
                Entry::new(
                    &w.title,
                    "",
                    "\u{e737}",
                    Some(&g.app),
                    Action::Activate(w.clone()),
                )
            } else {
                Entry::new(&g.app.name, "", "", Some(&g.app), Action::Group)
            };
            menu.items.push(entry);
        }
        true
    }
    pub(super) fn split_begin(&mut self, id: &str, r: Rect, motion: bool) -> bool {
        let Some(line) = self.line() else {
            return false;
        };
        let Some((held, b)) = line
            .items
            .iter()
            .take(line.count)
            .enumerate()
            .find(|(_, b)| b.id(&self.groups) == id)
        else {
            return true;
        };
        if r.w <= 0. || r.h <= 0. {
            return true;
        }
        let scale = r.w / b.width;
        let bounds = Rect::new(r.x - b.x * scale, r.y, line.width * scale, r.h);
        let slides = if motion && line.items[..line.count].iter().all(|b| b.window.is_none()) {
            self.arrangement.begin_projected(line.count, Instant::now())
        } else {
            self.arrangement.invalidate();
            vec![]
        };
        self.split_drag = Some(SplitDrag {
            source: b.group,
            held,
            target: Some(held),
            slides,
            header: b.folder.is_some(),
            over_header: b.folder.is_some(),
            cursor: b.x + self.dock_size.step * 0.5,
            dest: Some(b.group),
            line,
            bounds,
            scale,
            exchange: false,
            ids: self.groups.iter().map(|g| app_token(&g.app)).collect(),
        });
        true
    }
    pub(super) fn split_exchange(&mut self, exchange: bool) -> bool {
        let Some(d) = &mut self.split_drag else {
            return false;
        };
        let changed = d.exchange != exchange;
        d.exchange = exchange;
        if changed {
            let now = Instant::now();
            d.retarget(now);
            self.arrangement.moving_slots(now);
        }
        changed
    }
    pub(super) fn split_follow(&mut self, x: f32, y: f32, exchange: bool) -> bool {
        let Some(d) = &mut self.split_drag else {
            return false;
        };
        let previous = (d.target, d.exchange);
        d.exchange = exchange;
        let step = self.dock_size.step;
        let local = (x - d.bounds.x) / d.scale;
        d.cursor = local.clamp(step * 0.5, (d.line.width - step * 0.5).max(step * 0.5));
        d.target = if d.bounds.contains(x, y) {
            d.line
                .items
                .iter()
                .take(d.line.count)
                .position(|b| local < b.x + b.width)
        } else {
            None
        };
        let target = d.target.map(|i| d.line.items[i]);
        d.dest = target.map(|b| b.group);
        d.over_header = target.is_some_and(|b| b.folder.is_some());
        if previous != (d.target, d.exchange) {
            let now = Instant::now();
            d.retarget(now);
            self.arrangement.moving_slots(now);
        }
        let source = d.source;
        let candidate = target.and_then(|b| {
            let py = (y - d.bounds.y) / d.bounds.h;
            let center = b.x + step * 0.5;
            (!d.header
                && !exchange
                && (0.18..=0.82).contains(&py)
                && ((center - local).abs() <= step * 0.265
                    || (b.x + b.width * 0.5 - local).abs() <= step * 0.265))
                .then_some((b.group, center))
        });
        self.folder_candidate(source, candidate);
        true
    }
    pub(super) fn split_finish(&mut self, commit: bool) -> Option<bool> {
        let d = self.split_drag.take()?;
        if !self
            .groups
            .iter()
            .map(|g| app_token(&g.app))
            .eq(d.ids.iter().copied())
        {
            self.arrangement.invalidate();
            return Some(true);
        }
        // Snapshot by stable hit identity. The old indices refer to the
        // pre-drop strip and must never be reused after a block has moved.
        let now = Instant::now();
        let starts: HashMap<_, _> = d
            .slides
            .iter()
            .enumerate()
            .map(|(i, slide)| {
                let from = if i == d.held {
                    d.cursor / self.dock_size.step - 0.5
                } else {
                    slide.at(now)
                };
                (d.line.items[i].id(&self.groups), from)
            })
            .collect();
        let mut saved = true;
        if commit
            && let Some(dst) = d.dest
            && dst != d.source
        {
            if self.folders.any() {
                saved =
                    self.move_folder_block(d.source, dst, d.exchange, d.header || d.over_header);
            } else {
                let mut ids = d.ids;
                if d.exchange {
                    ids.swap(d.source, dst)
                } else {
                    let key = ids.remove(d.source);
                    ids.insert(dst, key);
                }
                saved = self.position_pins(&ids);
            }
        }
        if !starts.is_empty()
            && let Some(line) = self.line()
            && let Some(from) = line.items[..line.count]
                .iter()
                .map(|b| starts.get(&b.id(&self.groups)).copied())
                .collect::<Option<Vec<_>>>()
        {
            self.arrangement.settle_projected(&from, Instant::now());
        }
        Some(saved)
    }
    pub(super) fn draw_separate(&mut self, ui: &mut Ui, frame: Option<Instant>) -> bool {
        let primary = frame.is_some();
        let now = frame.unwrap_or_else(Instant::now);
        let Some(line) = self.line() else {
            return false;
        };
        let size = self.dock_size;
        let visible = &line.items[..line.count];
        let hovered = ui
            .hover
            .starts_with("a:t:")
            .then(|| {
                visible.iter().enumerate().find_map(|(i, b)| {
                    (b.id(&self.groups) == ui.hover).then_some((i, b.x, b.width))
                })
            })
            .flatten();
        self.update_dock_motion(ui, primary, hovered, line.count < line.items.len());
        let zoom = size.zoom(self.dock_lens.is_some());
        for (i, b) in visible.iter().enumerate() {
            let g = &self.groups[b.group];
            let w = b.window.map(|i| &g.windows[i]);
            let width = b.width;
            let x = if primary && ui.motion {
                self.split_drag
                    .as_ref()
                    .and_then(|d| d.slides.get(i))
                    .map(|s| s.at(now))
                    .or_else(|| self.arrangement.after_drop(i, now))
                    .map_or(b.x, |value| value * size.step)
            } else {
                b.x
            };
            let name = w.map_or(&g.app.name, |w| &w.title);
            let active = w.map_or_else(
                || g.windows.iter().any(|w| w.handle == self.front),
                |w| w.handle == self.front,
            );
            let id = b.id(&self.groups);
            let t = self.dock_progress(ui, primary, i, &id);
            if primary
                && self
                    .split_drag
                    .as_ref()
                    .is_some_and(|d| d.held == i && !d.slides.is_empty())
            {
                ui.raw_hit(&id, b.x, 0., width, 44., name);
                continue;
            }
            if let Some(group) = b.folder {
                self.paint_folder(ui, group, (b.x, x), t);
                continue;
            }
            let dragging = primary
                && self
                    .split_drag
                    .as_ref()
                    .is_some_and(|d| d.dest == Some(b.group) && d.slides.is_empty());
            let (flash, badge) = self.attention.indicators(g);
            // The underline and stronger title identify the front window.
            // Keep the floating highlight as the only neutral button fill.
            if dragging || self.flash && flash {
                ui.rect(
                    x + 1.,
                    3.,
                    width - 2.,
                    38.,
                    10.,
                    if self.flash && flash {
                        0x52ff9860
                    } else {
                        0x23ffffff
                    },
                );
            }
            ui.raw_hit(&id, b.x, 0., width, 44., name);
            let center = x + size.step * 0.5;
            if self.folders.owner(&g.app).is_some() {
                self.paint_member(ui, g, (x, width), t, now);
            } else {
                self.zoom_photo(ui, &g.app, (center, 21.), zoom, t);
            }
            // Reserve enough room for the largest hover frame, keeping the
            // title still when the pointer enters a tightly spaced cell.
            let mut title = (size.step - 1.).max((size.step + size.zoom(false).peak) * 0.5 + 3.);
            if self.badges && badge.is_some() {
                title = title.max(size.badge_right() + 2.);
            }
            if width > title + 21. {
                ui.raw_text(
                    x + title,
                    0.,
                    width - title - 6.,
                    42.,
                    name,
                    12.,
                    WHITE,
                    if active { 600 } else { 400 },
                );
            }
            if self.badges
                && let Some(n) = badge
            {
                let text = if n > 99 { "99+".into() } else { n.to_string() };
                let left = x + size.badge_right() - 19.;
                ui.rect(left, 1., 19., 14., 7., 0xfffb5268);
                ui.center(left, 1., 19., 14., &text, 9., WHITE, 700);
            }
            if !g.windows.is_empty() {
                let size = if active {
                    14.
                } else if w.is_none() && g.windows.len() > 1 {
                    8.
                } else {
                    5.
                };
                ui.rect(
                    center - size * 0.5,
                    38.5,
                    size,
                    3.,
                    1.5,
                    if active { ui.accent } else { 0xff91919b },
                );
            }
        }
        if primary && let Some(d) = &self.split_drag {
            // Labelled window buttons keep their titles and icons stationary;
            // only the insertion marker and the hold ring move in that mode.
            if !d.slides.is_empty()
                && let Some(g) = self.groups.get(d.source)
            {
                let side = (size.icon + 4.).min(size.step - 3.).min(34.);
                ui.rect(
                    d.cursor - side / 2. - 1.,
                    20. - side / 2.,
                    side + 2.,
                    side + 2.,
                    10.,
                    0xed353643,
                );
                if d.header
                    && let Some(folder) = self.folders.owner(&g.app)
                {
                    self.folder_tile(ui, folder, d.cursor, 21., side);
                } else {
                    self.photo(ui, &g.app, d.cursor - side / 2., 21. - side / 2., side);
                }
            }
            self.paint_folder_drag(ui, now);
        }
        if line.count < line.items.len() {
            size.more(ui, line.width - size.step);
        }
        if primary && let Some(at) = self.pin_cursor {
            Self::draw_marker(ui, line.marker(at), 0.);
        }
        true
    }
    /// Resolve a preview against actual hit cells. A collapsed folder may
    /// bring a later app into view or hide a running app near the very front.
    pub(super) fn preview_group(&self, id: &str) -> Option<&Group> {
        let (key, window) = token(id)?;
        let Some(line) = self.line() else {
            return peek_group(&self.groups, id);
        };
        let mut matches = line.items[..line.count].iter().filter_map(|b| {
            let group = &self.groups[b.group];
            if b.folder.is_some() || group.windows.is_empty() || app_token(&group.app) != key {
                return None;
            }
            let target = b.window.map(|i| {
                let w = &group.windows[i];
                (w.handle, w.pid)
            });
            (target == window).then_some(group)
        });
        let group = matches.next()?;
        matches.next().is_none().then_some(group)
    }
    pub(super) fn one_window(&self, id: &str) -> Option<Window> {
        let (token, Some((h, pid))) = token(id)? else {
            return None;
        };
        self.groups
            .iter()
            .find(|g| app_token(&g.app) == token)?
            .peek_target(h, pid)
            .cloned()
    }
    pub(super) fn window_click(&mut self, w: Window) -> Vec<Cmd> {
        if !self.interactive {
            return vec![];
        }
        let before = self
            .press_front
            .take()
            .filter(|(_, t)| t.elapsed() < Duration::from_secs(3))
            .map(|(h, _)| h)
            .unwrap_or_else(os::foreground);
        let minimize = (w.handle == before || w.handle == os::root(before)) && !os::iconic(&w);
        self.window_fx.begin(w.handle, w.pid, minimize);
        self.minimized = None;
        let result = os::focus(&w, minimize, false);
        let _ = self.workers.scan.send(());
        if let Err(message) = result {
            self.window_fx.cancel();
            return vec![Cmd::Toast(message.into())];
        }
        vec![Cmd::Close]
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(total: usize) -> Apps {
        let mut a = Apps::offline();
        a.demo_catalogue();
        a.buttons = Buttons::Separate;
        for i in 0..total {
            a.groups[1].windows.push(Window {
                handle: 77 + i as isize,
                pid: 8,
                title: format!("Окно {i}"),
                exe: String::new(),
                model: String::new(),
            });
        }
        a
    }
    #[test]
    fn labelled_buttons_keep_window_identity_and_fit() {
        for n in 1..40 {
            let mut a = fixture(n);
            let l = a.line().unwrap();
            assert!(l.width <= MAX_WIDTH + 0.01);
            let mut ui = Ui::new(a.width(), 44., WHITE);
            assert!(a.draw_separate(&mut ui, Some(Instant::now())));
            for h in &ui.hits {
                assert!(h.rect.x + h.rect.w <= ui.width + 0.01);
            }
            assert_eq!(l.items.len(), n + 5);
            let id = l.items[1].id(&a.groups);
            assert_eq!(a.one_window(&id).unwrap().pid, 8);
            assert!(a.one_window(&format!("{id}:5")).is_none());
            assert!(a.one_window(&id.replace(":77:8", ":77:9")).is_none());
            let mut m = Menu::default();
            a.separate_more(&mut m);
            assert_eq!(m.items.len() + l.count, l.items.len());
        }
    }
    #[test]
    fn custom_cells_reserve_overflow_and_keep_labelled_targets_in_bounds() {
        use crate::ui::Draw;
        for (icon, gap, step) in [(18, 5, 28.), (23, 5, 28.), (26, 11, 37.), (32, 20, 52.)] {
            for n in [1, 2, 5, 6, 8, 24] {
                let mut a = fixture(n);
                a.set_dock_sizes(icon, gap);
                let l = a.line().unwrap();
                let mut ui = Ui::new(a.width(), 44., WHITE);
                a.strip(&mut ui, Some(Instant::now()));
                assert!(ui.width <= MAX_WIDTH + 0.01);
                let has_more = l.count < l.items.len();
                assert_eq!(ui.hits.len(), l.count + usize::from(has_more));
                let mut x = 0.;
                for (i, h) in ui.hits.iter().enumerate() {
                    assert!((h.rect.x - x).abs() <= 0.01);
                    assert!(h.rect.w >= step - 0.01);
                    if i < l.count {
                        assert_eq!(a.pin_slot(x + 1.), l.items[i].group);
                        assert_eq!(h.id, l.items[i].id(&a.groups));
                    } else {
                        assert_eq!(h.id, "a:more");
                        assert_eq!(h.rect.w, step);
                    }
                    x += h.rect.w;
                }
                assert!((x - ui.width).abs() < 0.01);
                let images: Vec<_> = ui
                    .ops
                    .iter()
                    .filter_map(|op| match op {
                        Draw::Gradient(r, ..) => Some(*r),
                        _ => None,
                    })
                    .collect();
                assert_eq!(images.len(), l.count);
                for (icon_box, hit) in images.iter().zip(&ui.hits) {
                    assert_eq!(icon_box.w, f32::from(icon));
                    assert!((icon_box.x + icon_box.w * 0.5 - hit.rect.x - step * 0.5).abs() < 0.01);
                }
                let mut m = Menu::default();
                assert!(a.separate_more(&mut m));
                assert_eq!(m.items.len() + l.count, l.items.len());
            }
        }
    }

    #[test]
    fn previews_follow_visible_folder_cells_and_labelled_overflow() {
        let mut a = fixture(17);
        let id = format!("a:t:{}", app_token(&a.groups[1].app));
        assert!(a.preview_group(&format!("{id}:77:8")).is_some());
        assert!(a.preview_group(&format!("{id}:93:8")).is_none());
        assert!(a.preview_group(&id).is_none());
        a.buttons = Buttons::Grouped;
        a.preview_pins(MAX_VISIBLE + 1);
        let front = a.pins[0].clone();
        let hidden = a.pins[1].clone();
        let last = a.pins[MAX_VISIBLE].clone();
        for app in [&hidden, &last] {
            for n in 0..2 {
                a.windows.push(Window {
                    handle: 10 + a.windows.len() as isize,
                    pid: 7,
                    title: format!("Window {n}"),
                    exe: String::new(),
                    model: app.model.clone(),
                });
            }
        }
        a.rebuild(false);
        let hidden_id = format!("a:t:{}", app_token(&hidden));
        let last_id = format!("a:t:{}", app_token(&last));
        assert!(a.multiple_windows(&hidden_id));
        assert!(!a.multiple_windows(&last_id));
        assert!(a.put_in_folder(&hidden, &front));
        assert!(!a.multiple_windows(&hidden_id));
        assert!(a.multiple_windows(&last_id));
    }

    #[test]
    fn adaptive_buttons_fit_again_after_reducing_spacing() {
        let mut a = fixture(3);
        a.buttons = Buttons::Adaptive;
        a.set_dock_sizes(32, 20);
        assert!(a.line().is_none());
        a.set_dock_sizes(32, 5);
        assert_eq!(a.width(), 5. * STEP + 3. * 128.);
        let line = a.line().unwrap();
        let b = line.items[1];
        let id = b.id(&a.groups);
        assert!(a.split_begin(&id, Rect::new(b.x, 0., b.width, 44.), true));
        assert!(a.drag_active());
        a.set_dock_sizes(18, 5);
        assert!(!a.drag_active());
        assert_eq!(a.one_window(&id).unwrap().handle, 77);
    }

    #[test]
    fn a_single_large_group_cannot_displace_a_new_shortcut_into_overflow() {
        let a = fixture(17);
        assert_eq!(a.visible_groups(), 2);
        let last = app_token(&a.groups[5].app);
        assert_eq!(a.last_insert(&[last]), 1);
        let a = fixture(8);
        assert_eq!(a.visible_groups(), 4);
        let last = app_token(&a.groups[5].app);
        assert_eq!(a.last_insert(&[last]), 3);
    }

    #[test]
    fn only_adaptive_mode_collapses_on_overflow() {
        let mut a = fixture(2);
        a.buttons = Buttons::Adaptive;
        assert!(a.line().is_some());
        a = fixture(8);
        a.buttons = Buttons::Adaptive;
        assert!(a.line().is_none());
        a.buttons = Buttons::Separate;
        assert!(a.line().is_some());
        a.buttons = Buttons::Grouped;
        assert!(a.line().is_none());
    }
}
