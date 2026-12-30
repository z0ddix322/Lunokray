use super::*;
use std::ops::Range;

const HOLD: Duration = Duration::from_millis(480);
const OPENING: Duration = Duration::from_millis(180);

pub(super) struct Hover {
    pub(super) source: u64,
    pub(super) target: u64,
    pub(super) center: f32,
    pub(super) start: Instant,
    settled: bool,
}
impl Hover {
    pub(super) fn progress(&self, now: Instant) -> f32 {
        (now.saturating_duration_since(self.start).as_secs_f32() / HOLD.as_secs_f32()).min(1.)
    }
}

impl Folders {
    pub(in crate::apps) fn cancel_drag(&mut self) {
        self.hover = None;
    }
}

impl Apps {
    /// The bar can throttle rendering as soon as the ring is complete, even
    /// if the mouse stays captured for several more seconds.
    pub(crate) fn folder_drag_hint(&self) -> bool {
        self.folders.hover.as_ref().is_some_and(|h| !h.settled) || self.folders.opening.is_some()
    }
    pub(in crate::apps) fn folder_animation(&mut self) -> bool {
        let redraw = self.folder_drag_hint();
        if let Some(h) = &mut self.folders.hover {
            h.settled = h.start.elapsed() >= HOLD;
        }
        if self.folders.opening.is_some_and(|t| t.elapsed() >= OPENING) {
            self.folders.opening = None;
        }
        redraw
    }
    pub(in crate::apps) fn folder_candidate(
        &mut self,
        source: usize,
        target: Option<(usize, f32)>,
    ) {
        let pair = target.and_then(|(dest, x)| {
            let from = &self.groups.get(source)?.app;
            let to = &self.groups.get(dest)?.app;
            let owner = self.folders.owner(to);
            if source == dest
                || !stable(from)
                || !stable(to)
                || owner.is_some() && self.folders.owner(from) == owner
            {
                return None;
            }
            Some((app_token(from), app_token(to), x))
        });
        let Some((source, target, center)) = pair else {
            self.folders.cancel_drag();
            return;
        };
        if let Some(h) = &self.folders.hover
            && (h.source, h.target) == (source, target)
            && (h.center - center).abs() < 0.1
        {
            return;
        }
        self.folders.hover = Some(Hover {
            source,
            target,
            center,
            start: Instant::now(),
            settled: false,
        });
    }
    /// Returning true consumes the drag. A failed group write must never
    /// turn the user's long hold into a different persisted reorder.
    pub(in crate::apps) fn finish_folder_drag(&mut self, commit: bool) -> bool {
        let Some(h) = self.folders.hover.take() else {
            return false;
        };
        if !commit || !self.drag_active() || h.start.elapsed() < HOLD {
            return false;
        }
        let find = |token| {
            let mut list = self.groups.iter().filter(|g| app_token(&g.app) == token);
            let app = list.next()?.app.clone();
            list.next().is_none().then_some(app)
        };
        let pair = find(h.source).zip(find(h.target));
        self.arrangement.invalidate();
        self.split_drag = None;
        self.clear_zoom();
        self.press_front = None;
        if let Some((source, target)) = pair {
            let adding = self.folders.owner(&target).is_some();
            let result = if self.put_in_folder(&source, &target) {
                if adding {
                    pick("Добавлено в группу", "Added to group", "已添加到分组")
                } else {
                    pick(
                        "Группа создана · ПКМ для настройки",
                        "Group created · Right-click to edit",
                        "已创建分组 · 右键编辑",
                    )
                }
            } else {
                save_error()
            };
            self.pin_notice = Some(result.into());
        }
        true
    }

    /// The underlying list always has one entry per application. Move whole
    /// ranges when moving a folder, never just the member that provides its anchor.
    pub(in crate::apps) fn folder_blocks(&self) -> Vec<Range<usize>> {
        let mut blocks: Vec<Range<usize>> = vec![];
        let mut last = None;
        for (i, g) in self.groups.iter().enumerate() {
            let owner = self.folders.owner(&g.app);
            if owner.is_some()
                && owner == last
                && let Some(previous) = blocks.last_mut()
            {
                previous.end += 1;
            } else {
                blocks.push(i..i + 1);
            }
            last = owner;
        }
        blocks
    }
    fn move_member(&mut self, id: u64, source: usize, dest: usize, exchange: bool) -> bool {
        let mut next = self.folders.book.clone();
        let Some(f) = next.find_mut(id) else {
            return false;
        };
        let index = |i: usize| {
            let app = &self.groups.get(i)?.app;
            f.members.iter().position(|m| m.group_key() == app.key)
        };
        let Some((from, to)) = index(source).zip(index(dest)) else {
            return false;
        };
        let mut members = f.members.clone();
        if exchange {
            members.swap(from, to);
        } else {
            let item = members.remove(from);
            members.insert(to, item);
        }
        f.replace_members(members);
        let previous = self.folders.expanded;
        let saved = self.store_folders(next);
        self.folders.expanded = previous;
        saved
    }
    pub(in crate::apps) fn move_folder_block(
        &mut self,
        source: usize,
        dest: usize,
        exchange: bool,
        header: bool,
    ) -> bool {
        if source == dest {
            return true;
        }
        let mut blocks = self.folder_blocks();
        let index = |i| blocks.iter().position(|b| b.contains(&i));
        let Some((src, dst)) = index(source).zip(index(dest)) else {
            return false;
        };
        if src == dst {
            if !header && let Some(id) = self.folders.owner(&self.groups[source].app) {
                return self.move_member(id, source, dest, exchange);
            }
            return true;
        }
        if exchange {
            blocks.swap(src, dst);
        } else {
            let block = blocks.remove(src);
            blocks.insert(dst, block);
        }
        let ids: Vec<_> = blocks
            .into_iter()
            .flatten()
            .map(|i| app_token(&self.groups[i].app))
            .collect();
        let saved = self.position_pins(&ids);
        self.clear_zoom();
        saved
    }
    pub(in crate::apps) fn nudge_folder(&mut self, id: u64, step: i32) -> bool {
        let Some(pos) = self.members(id).next().map(|(i, _)| i) else {
            return false;
        };
        self.nudge_block(pos, step, true)
    }
    pub(in crate::apps) fn nudge_block(&mut self, pos: usize, step: i32, header: bool) -> bool {
        let blocks = self.folder_blocks();
        let Some(src) = blocks.iter().position(|r| r.contains(&pos)) else {
            return false;
        };
        let dest = if step.unsigned_abs() > 1 {
            (pos as i32 + step).clamp(0, self.groups.len() as i32 - 1) as usize
        } else if !header && blocks[src].len() > 1 {
            let current = &blocks[src];
            (pos as i32 + step).clamp(current.start as i32, current.end as i32 - 1) as usize
        } else {
            blocks[(src as i32 + step).clamp(0, blocks.len() as i32 - 1) as usize].start
        };
        self.move_folder_block(pos, dest, true, header)
    }
}
