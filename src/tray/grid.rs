use super::{Item, PER_PAGE, Tray};
use crate::{layout, ui::Rect};

const COLS: usize = 5;
const GAP: f32 = 6.;
const ROW_H: f32 = 62.;
const TOP: f32 = 45.;
const UNKNOWN: &str = "Windows не различает этот значок. Переместите соседний";

pub(super) fn cell(width: f32, index: usize) -> Rect {
    let pitch = (width + GAP) / COLS as f32;
    let i = index % PER_PAGE;
    Rect::new(
        (i % COLS) as f32 * pitch,
        TOP + (i / COLS) as f32 * (ROW_H + GAP),
        pitch - GAP,
        ROW_H,
    )
}

pub(super) struct Drag {
    pub src: usize,
    pub dst: Option<usize>,
    pub pointer: (f32, f32),
    pub movable: bool,
    origin: (f32, f32),
    scale: (f32, f32),
    first_page: usize,
}

impl Drag {
    fn new(index: usize, bounds: Rect, movable: bool) -> Self {
        let tile = cell(layout::body("tray").0, index);
        let scale = (bounds.w / tile.w, bounds.h / tile.h);
        Self {
            src: index,
            dst: None,
            pointer: (tile.x + tile.w * 0.5, tile.y + tile.h * 0.5),
            movable,
            origin: (bounds.x - tile.x * scale.0, bounds.y - tile.y * scale.1),
            scale,
            first_page: index / PER_PAGE,
        }
    }

    fn track(&mut self, pos: (f32, f32), page: usize, count: usize) {
        let x = (pos.0 - self.origin.0) / self.scale.0;
        let y = (pos.1 - self.origin.1) / self.scale.1;
        self.pointer = (x, y);
        let width = layout::body("tray").0;
        let last = cell(width, PER_PAGE - 1);
        self.dst = (count > 0 && (0.0..width).contains(&x) && (TOP..last.y + last.h).contains(&y))
            .then(|| {
                let col = ((x + GAP * 0.5) / (last.w + GAP)) as usize;
                let row = ((y - TOP + GAP * 0.5) / (ROW_H + GAP)) as usize;
                (page * PER_PAGE + row * COLS + col).min(count - 1)
            });
    }

    pub(super) fn hint(&self) -> &str {
        if !self.movable {
            "У значка нет уникального номера"
        } else if self.dst.is_some() {
            "Отпустите для переноса · Esc — отмена"
        } else {
            "За пределами сетки перенос отменится"
        }
    }
}

impl Tray {
    pub fn begin_drag(&mut self, id: &str, bounds: Rect) {
        self.tap = None;
        self.selected = None;
        self.drag = None;
        if self.managing || !(self.ready && bounds.w > 0. && bounds.h > 0.) {
            return;
        }
        let Some(key) = super::item_key(id) else {
            return;
        };
        let Some(src) = self.items.iter().position(|row| row.key == key) else {
            return;
        };
        if src / PER_PAGE == self.page {
            self.drag = Some(Drag::new(src, bounds, self.items[src].token.is_some()));
        }
    }

    pub fn follow_drag(&mut self, x: f32, y: f32) {
        if let Some(drag) = &mut self.drag {
            drag.track((x, y), self.page, self.items.len());
        }
    }

    pub fn finish_drag(&mut self, commit: bool) -> Result<(), &'static str> {
        let Some(drag) = self.drag.take() else {
            return Ok(());
        };
        let Some(dst) = drag.dst.filter(|_| commit) else {
            self.page = drag.first_page;
            return Ok(());
        };
        if let Err(error) = self.move_to(drag.src, dst) {
            self.page = drag.first_page;
            return Err(error);
        }
        Ok(())
    }

    pub(super) fn move_to(&mut self, src: usize, dst: usize) -> Result<(), &'static str> {
        if self.managing || src == dst || src >= self.items.len() || dst >= self.items.len() {
            return Ok(());
        }
        if self.items[src].token.is_none() {
            return Err(UNKNOWN);
        }
        let row = self.items.remove(src);
        self.items.insert(dst, row);
        if let Err(message) = self.save_visible_order() {
            let row = self.items.remove(dst);
            self.items.insert(src, row);
            return Err(message);
        }
        self.page = dst / PER_PAGE;
        Ok(())
    }

    /// Hit targets stay at their physical slots while the displayed cards
    /// move around the insertion point. The model changes only on button-up.
    pub(super) fn preview(&self, slot: usize) -> Option<&Item> {
        let mut index = slot;
        if let Some(drag) = &self.drag
            && drag.movable
            && let Some(dst) = drag.dst
        {
            if slot == dst {
                return None;
            }
            if (drag.src..dst).contains(&slot) {
                index += 1;
            } else if slot > dst && slot <= drag.src {
                index -= 1;
            }
        }
        self.items.get(index)
    }

    pub(super) fn arrow(&self, vk: u32) -> usize {
        let len = self.items.len();
        let Some(i) = self.selected.filter(|i| *i < len) else {
            return self.page * PER_PAGE;
        };
        if matches!(vk, 37 | 39) {
            return (i + if vk == 37 { len - 1 } else { 1 }) % len;
        }
        let rows = len.div_ceil(COLS);
        let row = (i / COLS + if vk == 38 { rows - 1 } else { 1 }) % rows;
        (row * COLS + i % COLS).min(len - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn keys(tray: &Tray) -> Vec<u64> {
        tray.items.iter().map(|row| row.key).collect()
    }
    fn tile(index: usize) -> Rect {
        let rect = cell(layout::body("tray").0, index);
        Rect::new(
            179. + rect.x * 1.75,
            50. + rect.y * 1.25,
            rect.w * 1.75,
            rect.h * 1.25,
        )
    }
    fn point(tray: &mut Tray, index: usize) {
        let r = tile(index);
        tray.follow_drag(r.x + 0.5 * r.w, r.y + r.h * 0.5);
    }
    #[test]
    fn drag_grid_keeps_targets_while_moving_between_rows_in_both_directions() {
        let mut tray = Tray::default();
        tray.demo();
        let original = keys(&tray);
        for (src, dst) in [(0, 7), (7, 0)] {
            let mut expected = keys(&tray);
            let first = expected.remove(src);
            expected.insert(dst, first);
            tray.begin_drag("tray:item:0", tile(src));
            point(&mut tray, dst);
            for (i, &key) in expected.iter().enumerate() {
                assert_eq!(
                    tray.preview(i).map(|row| row.key),
                    (i != dst).then_some(key)
                );
            }
            tray.finish_drag(true).unwrap();
            assert_eq!(keys(&tray), expected);
        }
        assert_eq!(keys(&tray), original);
    }
    #[test]
    fn outside_escape_and_unidentified_items_cannot_mutate_the_order() {
        let mut tray = Tray::default();
        tray.demo();
        let original = keys(&tray);
        tray.begin_drag("tray:item:2", tile(2));
        point(&mut tray, 7);
        tray.finish_drag(false).unwrap();
        tray.begin_drag("tray:item:2", tile(2));
        tray.follow_drag(0., 0.);
        tray.finish_drag(true).unwrap();
        tray.items[2].token = None;
        tray.begin_drag("tray:item:2", tile(2));
        point(&mut tray, 6);
        assert!(tray.finish_drag(true).is_err());
        assert_eq!(keys(&tray), original);
    }
    #[test]
    fn drag_scroll_and_keyboard_navigation_cover_a_partial_last_page() {
        let mut tray = Tray::default();
        tray.demo();
        for key in 8..13 {
            tray.items.push(Item {
                key,
                token: Some(key),
                live_unique: false,
                name: "Тест".into(),
                icon: None,
            });
        }
        tray.begin_drag("tray:item:3", tile(3));
        tray.scroll(1);
        point(&mut tray, 9);
        tray.finish_drag(true).unwrap();
        assert_eq!(tray.items[12].key, 3);
        tray.focus_first();
        assert_eq!(tray.arrow(37), 12);
        assert_eq!(tray.arrow(38), 10);
        tray.selected = Some(9);
        assert_eq!(tray.arrow(40), 12);
        tray.scroll(1);
        assert_eq!(tray.selected, Some(12));
        assert_eq!(tray.arrow(39), 0);
    }

    #[test]
    fn every_destination_across_three_pages_matches_preview_and_reopen() {
        let rows: Vec<_> = (0..23u64)
            .map(|id| Item {
                key: id,
                token: Some(id),
                live_unique: false,
                name: "Тест".into(),
                icon: None,
            })
            .collect();
        for src in 0..rows.len() {
            for dst in 0..rows.len() {
                let mut tray = Tray::default();
                tray.replace(rows.clone());
                tray.scroll((src / PER_PAGE) as i32);
                tray.begin_drag(&format!("tray:item:{src}"), tile(src));
                tray.scroll((dst / PER_PAGE) as i32 - (src / PER_PAGE) as i32);
                point(&mut tray, dst);
                let mut expected = keys(&tray);
                let moved = expected.remove(src);
                expected.insert(dst, moved);
                for (i, &id) in expected.iter().enumerate() {
                    assert_eq!(tray.preview(i).map(|e| e.key), (i != dst).then_some(id));
                }
                tray.finish_drag(true).unwrap();
                assert_eq!(keys(&tray), expected);
                tray.replace(rows.clone());
                assert_eq!(keys(&tray), expected);
            }
        }
    }
}
