//! Optional labelled window buttons. The underlying application order is
//! shared with the grouped view and never contains a transient window handle.
use super::*;
use crate::{taskbar::Buttons, ui::Rect};
const MAX_WIDTH: f32 = 570.;
const LABEL: f32 = 128.;
#[derive(Clone, Copy, Debug, PartialEq)]
struct Button {
    group: usize,
    window: Option<usize>,
    x: f32,
    width: f32,
}
impl Button {
    fn id(self, groups: &[Group]) -> String {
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
                        .map_or_else(|| self.items.last().map_or(0, |b| b.group + 1), |b| b.group)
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
    dest: Option<usize>,
    line: Line,
    bounds: Rect,
    scale: f32,
    exchange: bool,
    ids: Vec<u64>,
}
impl Apps {
    fn line(&self) -> Option<Line> {
        if self.buttons == Buttons::Grouped {
            return None;
        }
        let icons = self.groups.iter().filter(|g| g.windows.is_empty()).count();
        let windows = self.groups.iter().map(|g| g.windows.len()).sum::<usize>();
        if windows == 0
            || (self.buttons == Buttons::Adaptive
                && icons as f32 * STEP + windows as f32 * LABEL > MAX_WIDTH)
        {
            return None;
        }
        let total = icons + windows;
        let count = if total > MAX_VISIBLE {
            MAX_VISIBLE - 1
        } else {
            total
        };
        let mut items = Vec::with_capacity(total);
        for (index, g) in self.groups.iter().enumerate() {
            if g.windows.is_empty() {
                items.push(Button {
                    group: index,
                    window: None,
                    x: 0.,
                    width: STEP,
                });
            } else {
                items.extend((0..g.windows.len()).map(|i| Button {
                    group: index,
                    window: Some(i),
                    x: 0.,
                    width: LABEL,
                }));
            }
        }
        let shown = items
            .iter()
            .take(count)
            .filter(|b| b.window.is_some())
            .count();
        let more = usize::from(total > count);
        let width = (MAX_WIDTH - (count - shown + more) as f32 * STEP) / shown.max(1) as f32;
        let mut x = 0.;
        for b in items.iter_mut().take(count) {
            if b.window.is_some() {
                b.width = width.clamp(STEP, LABEL);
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
            width: x + more as f32 * STEP,
        })
    }
    pub(super) fn separate_width(&self) -> Option<f32> {
        self.line().map(|l| l.width)
    }
    /// A single app may use several button slots when grouping is off.
    pub(super) fn visible_groups(&self) -> usize {
        self.line().map_or_else(
            || strip_count(&self.groups),
            |line| line.items[..line.count].last().map_or(0, |b| b.group + 1),
        )
    }

    pub(super) fn last_insert(&self, moved: &[u64]) -> usize {
        let Some(line) = self.line() else {
            return strip_count(&self.groups).saturating_sub(moved.len());
        };
        let mut available = line.count.saturating_sub(moved.len());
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
            let entry = if let Some(i) = b.window {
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
    pub(super) fn split_begin(&mut self, id: &str, r: Rect) -> bool {
        let Some(line) = self.line() else {
            return false;
        };
        let Some(b) = line
            .items
            .iter()
            .take(line.count)
            .find(|b| b.id(&self.groups) == id)
        else {
            return true;
        };
        if r.w <= 0. || r.h <= 0. {
            return true;
        }
        let scale = r.w / b.width;
        let bounds = Rect::new(r.x - b.x * scale, r.y, line.width * scale, r.h);
        self.split_drag = Some(SplitDrag {
            source: b.group,
            dest: Some(b.group),
            line,
            bounds,
            scale,
            exchange: false,
            ids: self.groups.iter().map(|g| app_token(&g.app)).collect(),
        });
        true
    }
    pub(super) fn split_follow(&mut self, x: f32, y: f32, exchange: bool) -> bool {
        let Some(d) = &mut self.split_drag else {
            return false;
        };
        d.exchange = exchange;
        let local = (x - d.bounds.x) / d.scale;
        d.dest = if d.bounds.contains(x, y) {
            d.line
                .items
                .iter()
                .take(d.line.count)
                .find(|b| local < b.x + b.width)
                .map(|b| b.group)
        } else {
            None
        };
        true
    }
    pub(super) fn split_finish(&mut self, commit: bool) -> Option<bool> {
        let d = self.split_drag.take()?;
        if commit
            && let Some(dst) = d.dest
            && dst != d.source
            && self
                .groups
                .iter()
                .map(|g| app_token(&g.app))
                .eq(d.ids.iter().copied())
        {
            let mut ids = d.ids;
            if d.exchange {
                ids.swap(d.source, dst)
            } else {
                let key = ids.remove(d.source);
                ids.insert(dst, key);
            }
            return Some(self.position_pins(&ids));
        }
        Some(true)
    }
    pub(super) fn draw_separate(&self, ui: &mut Ui, primary: bool) -> bool {
        let Some(line) = self.line() else {
            return false;
        };
        for b in line.items.iter().take(line.count) {
            let g = &self.groups[b.group];
            let w = b.window.map(|i| &g.windows[i]);
            let (x, width) = (b.x, b.width);
            let name = w.map_or(&g.app.name, |w| &w.title);
            let active = w.is_some_and(|w| w.handle == self.front);
            let dragging = primary
                && self
                    .split_drag
                    .as_ref()
                    .is_some_and(|d| d.dest == Some(b.group));
            let (flash, badge) = self.attention.indicators(g);
            if active || dragging || self.flash && flash {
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
            ui.raw_button(&b.id(&self.groups), x, 0., width, 44., 10., name);
            self.photo(ui, &g.app, x + 5.5, 8., 26.);
            if width > 57. {
                ui.raw_text(
                    x + 36.,
                    0.,
                    width - 42.,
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
                ui.rect(x + 18., 1., 19., 14., 7., 0xfffb5268);
                ui.center(x + 18., 1., 19., 14., &text, 9., WHITE, 700);
            }
            if w.is_some() {
                let size = if active { 14. } else { 5. };
                ui.rect(
                    x + 18.5 - size * 0.5,
                    38.5,
                    size,
                    3.,
                    1.5,
                    if active { ui.accent } else { 0xff91919b },
                );
            }
        }
        if line.count < line.items.len() {
            let x = line.width - STEP;
            ui.button("a:more", x, 0., STEP, 44., 10., "Ещё приложения");
            ui.icon(x, 0., STEP, 44., "\u{e712}", 19., WHITE);
        }
        if primary && let Some(at) = self.pin_cursor {
            Self::draw_marker(ui, line.marker(at), 0.);
        }
        true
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
            let a = fixture(n);
            let l = a.line().unwrap();
            assert!(l.width <= MAX_WIDTH + 0.01);
            let mut ui = Ui::new(a.width(), 44., WHITE);
            assert!(a.draw_separate(&mut ui, true));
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
