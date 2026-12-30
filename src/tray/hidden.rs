//! Visibility is a local view over the shell's icons, independent of their order.
//! Only unique numeric shell IDs are saved. A second, in-memory tier is tied
//! strictly to live UIA objects and discarded when their identity is uncertain.
use super::{Item, PER_PAGE, Tray, order};
use crate::i18n::pick;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub(super) struct Hidden {
    path: Option<PathBuf>,
    ids: BTreeSet<u64>,
    read_only: bool,
}

fn unavailable() -> &'static str {
    pick(
        "Не удалось прочитать список скрытых значков",
        "Couldn’t read the list of hidden icons",
        "无法读取隐藏图标列表",
    )
}

fn failed() -> &'static str {
    pick(
        "Не удалось сохранить видимость значков",
        "Couldn’t save icon visibility",
        "无法保存图标显示设置",
    )
}

pub(super) fn ambiguous() -> &'static str {
    pick(
        "Windows не различает этот значок",
        "Windows can’t identify this icon",
        "Windows 无法识别此图标",
    )
}

impl Hidden {
    pub(super) fn open(dir: &Path) -> Self {
        let path = dir.join("tray-hidden.json");
        let ids = path
            .is_absolute()
            .then(|| order::read(&path))
            .flatten()
            .and_then(|rows| rows.into_iter().collect::<Option<BTreeSet<_>>>());
        Self {
            path: Some(path),
            read_only: ids.is_none(),
            ids: ids.unwrap_or_default(),
        }
    }

    pub(super) fn contains(&self, row: &Item) -> bool {
        row.token.is_some_and(|id| self.ids.contains(&id))
    }

    fn save(&mut self, ids: BTreeSet<u64>) -> Result<(), &'static str> {
        if self.read_only {
            return Err(unavailable());
        }
        if ids.len() > order::LIMIT {
            return Err(pick(
                "Список заполнен. Сначала покажите все значки",
                "List full. Show all icons first",
                "列表已满，请先显示全部图标",
            ));
        }
        if let Some(path) = self.path.as_deref() {
            let rows = ids.iter().copied().map(Some).collect::<Vec<_>>();
            order::write(path, &rows).map_err(|_| failed())?;
        }
        self.ids = ids;
        Ok(())
    }
}

impl Tray {
    pub fn identity_counts(&self) -> (usize, usize) {
        (
            self.snapshot.len(),
            self.snapshot
                .iter()
                .filter(|row| row.token.is_some())
                .count(),
        )
    }

    /// Includes offline apps so that Show all can recover old shell records.
    pub fn hidden_count(&self) -> usize {
        self.hidden.ids.len() + self.temporary.len()
    }

    pub(super) fn is_hidden(&self, row: &Item) -> bool {
        self.hidden.contains(row) || self.temporary.contains(&row.key)
    }

    pub(super) fn project(&mut self) {
        let rows: Vec<_> = self
            .snapshot
            .iter()
            .filter(|row| self.managing || !self.is_hidden(row))
            .cloned()
            .collect();
        if let Some(selected) = self.selected {
            self.selected = match self.items.get(selected) {
                // Win+B can arrive before Explorer has replied.
                None => Some(0),
                Some(old) => rows.iter().position(|row| match old.token {
                    Some(id) => row.token == Some(id),
                    None => row.token.is_none() && row.key == old.key,
                }),
            };
        }
        self.items = rows;
        self.page = self
            .selected
            .map(|i| i / PER_PAGE)
            .unwrap_or(self.page)
            .min(self.items.len().saturating_sub(1) / PER_PAGE);
    }

    pub(super) fn manage(&mut self, keyboard: bool) -> Result<(), &'static str> {
        if self.hidden.read_only {
            return Err(unavailable());
        }
        if self.drag.is_some() {
            return Ok(());
        }
        self.tap = None;
        self.managing = !self.managing;
        self.project();
        if keyboard && self.selected.is_none() && !self.items.is_empty() {
            self.selected = Some(self.page * PER_PAGE);
        }
        Ok(())
    }

    pub(super) fn toggle_hidden(&mut self, key: u64) -> Result<(), &'static str> {
        if !self.managing || self.drag.is_some() {
            return Ok(());
        }
        let Some(row) = self.items.iter().find(|row| row.key == key) else {
            return Err(crate::i18n::tr("Значок изменился. Обновите список."));
        };
        let Some(id) = row.token else {
            if !row.live_unique || self.session.is_none() {
                return Err(ambiguous());
            }
            if !self.temporary.remove(&key) {
                self.temporary.insert(key);
            }
            return Ok(());
        };
        let mut next = self.hidden.ids.clone();
        if !next.remove(&id) {
            next.insert(id);
        }
        // Keep the entire grid stationary until Done. The same click can undo.
        self.hidden.save(next)
    }

    pub(super) fn restore_all(&mut self) -> Result<(), &'static str> {
        if self.managing {
            if !self.hidden.ids.is_empty() {
                self.hidden.save(BTreeSet::new())?;
            }
            self.temporary.clear();
        }
        Ok(())
    }

    pub(super) fn save_visible_order(&mut self) -> Result<(), &'static str> {
        // Never evict hidden or temporarily offline apps from their prior slots.
        let mut next = self.snapshot.clone();
        if next.iter().any(|row| self.is_hidden(row)) {
            let mut active = self.items.iter();
            for row in &mut next {
                if !self.is_hidden(row) {
                    *row = active.next().ok_or_else(failed)?.clone();
                }
            }
            if active.next().is_some() {
                return Err(failed());
            }
        } else {
            next.clone_from(&self.items);
        }
        self.order.save(&next)?;
        self.snapshot = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tray::{Connection, Request};
    use crate::{layout, ui::Ui};
    use std::{
        fs,
        sync::mpsc,
        time::{SystemTime, UNIX_EPOCH},
    };

    fn row(key: u64, token: Option<u64>) -> Item {
        Item {
            key,
            token,
            live_unique: false,
            name: format!("Тест · Статус {key}"),
            icon: None,
        }
    }

    fn temporary(key: u64) -> Item {
        Item {
            live_unique: true,
            name: "Same application label".into(),
            ..row(key, None)
        }
    }

    #[test]
    fn temporary_hides_survive_a_menu_reopen_only_for_the_same_live_object() {
        // Plain channels stand in for the worker. No shell calls or user icons.
        let (tx, requests) = mpsc::channel();
        let (updates, rx) = mpsc::channel();
        let mut tray = Tray {
            session: Some(Connection { tx, rx }),
            ..Tray::default()
        };
        tray.replace(vec![temporary(11), temporary(12), row(13, Some(99))]);
        assert_eq!(tray.identity_counts(), (3, 1));
        tray.manage(false).unwrap();
        tray.toggle_hidden(11).unwrap();
        tray.manage(false).unwrap();
        assert!(tray.hidden.ids.is_empty());
        assert_eq!(keys(&tray), [12, 13]);
        tray.close();
        assert!(tray.session.is_none());
        assert!(updates.send(Vec::new()).is_err());
        let Request::Suspend(kept) = requests.try_recv().unwrap() else {
            panic!("expected an idle worker");
        };
        assert_eq!(kept.len(), 1);
        assert!(kept.contains(&11));
        assert!(tray.resume());
        let Request::Resume(next) = requests.try_recv().unwrap() else {
            panic!("expected a new snapshot channel");
        };
        next.send(vec![temporary(14), temporary(11)]).unwrap();
        assert!(tray.poll());
        assert_eq!(keys(&tray), [14]);
        assert_eq!(tray.hidden_count(), 1);
        // An identical title on a replacement UIA object cannot inherit a hide.
        next.send(vec![temporary(14), temporary(15)]).unwrap();
        assert!(tray.poll());
        assert_eq!(keys(&tray), [14, 15]);
        assert_eq!(tray.hidden_count(), 0);
    }

    #[test]
    fn uncertain_identity_disconnection_and_show_all_release_temporary_hides() {
        let (tx, requests) = mpsc::channel();
        let (_updates, rx) = mpsc::channel();
        let mut tray = Tray {
            session: Some(Connection { tx, rx }),
            ..Tray::default()
        };
        tray.replace(vec![temporary(11), row(12, Some(91)), row(13, Some(91))]);
        assert_eq!(tray.identity_counts(), (3, 0));
        tray.manage(false).unwrap();
        tray.toggle_hidden(11).unwrap();
        tray.manage(false).unwrap();
        tray.replace(vec![row(11, None)]);
        assert_eq!(keys(&tray), [11]);
        assert_eq!(tray.hidden_count(), 0);
        tray.replace(vec![temporary(21), row(22, Some(91))]);
        tray.manage(false).unwrap();
        tray.toggle_hidden(21).unwrap();
        tray.toggle_hidden(22).unwrap();
        assert_eq!(tray.hidden_count(), 2);
        assert_eq!(tray.hidden.ids.len(), 1);
        tray.restore_all().unwrap();
        assert_eq!(tray.hidden_count(), 0);
        tray.toggle_hidden(21).unwrap();
        tray.close();
        drop(requests);
        assert!(!tray.resume());
        assert_eq!(tray.hidden_count(), 0);
        tray.replace(vec![temporary(21)]);
        assert_eq!(keys(&tray), [21]);
    }

    fn keys(tray: &Tray) -> Vec<u64> {
        tray.items.iter().map(|row| row.key).collect()
    }

    fn buttons(tray: &Tray) -> Vec<String> {
        let (w, h) = layout::body("tray");
        let mut ui = Ui::new(w, h, 0xffaa88ee);
        tray.draw(&mut ui);
        for (i, hit) in ui.hits.iter().enumerate() {
            let a = hit.rect;
            assert!(a.x >= 0. && a.y >= 0. && a.x + a.w <= w && a.y + a.h <= h);
            for other in &ui.hits[i + 1..] {
                let b = other.rect;
                assert_ne!(hit.id, other.id);
                assert!(
                    a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y
                );
            }
        }
        ui.hits.into_iter().map(|hit| hit.id).collect()
    }

    #[test]
    fn editing_preserves_grid_and_every_icon_can_be_restored() {
        let mut tray = Tray::default();
        tray.demo();
        let original = keys(&tray);
        tray.manage(true).unwrap();
        assert_eq!(tray.selected, Some(0));
        for &key in &original {
            tray.toggle_hidden(key).unwrap();
            assert_eq!(keys(&tray), original);
        }
        assert_eq!(tray.hidden_count(), original.len());
        assert!(buttons(&tray).iter().any(|id| id == "tray:restore"));
        tray.manage(true).unwrap();
        assert!(tray.items.is_empty() && tray.selected.is_none());
        assert!(buttons(&tray).iter().any(|id| id == "tray:show"));
        tray.manage(true).unwrap();
        tray.restore_all().unwrap();
        tray.manage(true).unwrap();
        assert_eq!(keys(&tray), original);
        assert_eq!(tray.hidden_count(), 0);
    }

    #[test]
    fn hidden_slots_survive_reordering_and_status_changes() {
        let mut tray = Tray::default();
        tray.demo();
        tray.manage(false).unwrap();
        tray.toggle_hidden(2).unwrap();
        tray.toggle_hidden(5).unwrap();
        tray.manage(false).unwrap();
        tray.move_to(5, 0).unwrap();
        assert_eq!(keys(&tray), [7, 0, 1, 3, 4, 6]);
        let rows = (0..8).rev().map(|id| row(id + 10, Some(id))).collect();
        tray.replace(rows);
        assert_eq!(keys(&tray), [17, 10, 11, 13, 14, 16]);
        tray.manage(false).unwrap();
        tray.toggle_hidden(12).unwrap();
        tray.manage(false).unwrap();
        assert_eq!(keys(&tray), [17, 10, 12, 11, 13, 14, 16]);
        tray.manage(false).unwrap();
        tray.restore_all().unwrap();
        tray.manage(false).unwrap();
        assert_eq!(keys(&tray), [17, 10, 12, 11, 13, 15, 14, 16]);
    }

    #[test]
    fn anonymous_and_ambiguous_entries_remain_visible() {
        let mut tray = Tray::default();
        tray.replace(vec![row(10, Some(14))]);
        tray.manage(true).unwrap();
        tray.toggle_hidden(10).unwrap();
        tray.manage(true).unwrap();
        tray.replace(vec![row(11, Some(14)), row(12, None), row(13, Some(14))]);
        assert_eq!(keys(&tray), [11, 12, 13]);
        tray.manage(true).unwrap();
        for key in [11, 12, 13, 99] {
            assert!(tray.toggle_hidden(key).is_err());
        }
        tray.replace(Vec::new());
        assert!(buttons(&tray).iter().any(|id| id == "tray:restore"));
        tray.restore_all().unwrap();
        tray.manage(true).unwrap();
        tray.replace(vec![row(14, Some(14))]);
        assert_eq!(keys(&tray), [14]);
    }

    #[test]
    fn last_page_focus_tracks_visible_items_and_editing_disables_drag() {
        let mut tray = Tray::default();
        tray.replace((0..13).map(|id| row(id, Some(id))).collect());
        tray.focus_first();
        tray.scroll(1);
        tray.manage(true).unwrap();
        for id in 10..13 {
            tray.toggle_hidden(id).unwrap();
        }
        tray.begin_drag("tray:item:10", super::super::grid::cell(354., 10));
        assert!(tray.drag.is_none());
        assert!(buttons(&tray).iter().any(|id| id == "tray:next"));
        tray.manage(true).unwrap();
        assert_eq!(tray.page, 0);
        assert_eq!(tray.selected, Some(0));
        assert!(!buttons(&tray).iter().any(|id| id == "tray:next"));
    }

    #[test]
    fn visibility_stores_only_numeric_ids_and_rejects_bad_files() {
        let dir = std::env::temp_dir().join(format!(
            "tray-visibility-test-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("tray-hidden.json");
        let mut tray = Tray {
            hidden: Hidden::open(&dir),
            ..Tray::default()
        };
        tray.replace(vec![row(71, Some(1)), row(72, Some(0)), row(73, Some(4))]);
        tray.manage(false).unwrap();
        tray.toggle_hidden(73).unwrap();
        tray.toggle_hidden(72).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "[0,4]");
        let mut next = Tray {
            hidden: Hidden::open(&dir),
            ..Tray::default()
        };
        next.replace(vec![row(91, Some(4)), row(92, Some(1))]);
        assert_eq!(keys(&next), [92]);
        next.manage(false).unwrap();
        next.restore_all().unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "[]");
        for invalid in ["[null]", "[1,1]", "{}", "[0,"] {
            fs::write(&file, invalid).unwrap();
            let mut hidden = Hidden::open(&dir);
            assert!(hidden.save(BTreeSet::new()).is_err());
            assert_eq!(fs::read_to_string(&file).unwrap(), invalid);
        }
        fs::remove_file(file).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
