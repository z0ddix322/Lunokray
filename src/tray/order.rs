//! Persist only unambiguous shell record numbers. A null slot is an anonymous
//! icon kept in Explorer's relative order. No HWNDs, PIDs, tooltips or paths.
use super::Item;
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub(super) const LIMIT: usize = 1024;
const MAX_BYTES: u64 = 32 * 1024;
const INVALID: &str = "Файл порядка значков трея недоступен";
const FAILED: &str = "Не удалось сохранить порядок значков трея";

#[derive(Default)]
pub(super) struct Order {
    // None is an in-memory demo. Only the interactive menu opens a file.
    path: Option<PathBuf>,
    slots: Vec<Option<u64>>,
    read_only: bool,
}

pub(super) fn read(path: &Path) -> Option<Vec<Option<u64>>> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => return Some(vec![]),
        Err(_) => return None,
    };
    let mut bytes = vec![];
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    let ids: Vec<Option<u64>> = serde_json::from_slice(&bytes).ok()?;
    let mut seen = HashSet::new();
    (ids.len() <= LIMIT && ids.iter().flatten().all(|id| seen.insert(*id))).then_some(ids)
}

pub(super) fn write(path: &Path, ids: &[Option<u64>]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temp = path.with_extension(format!("{stamp}.new"));
    let data = serde_json::to_vec(ids)?;
    let mut file = fs::File::create_new(&temp)?;
    let written = file.write_all(&data);
    drop(file);
    let result = written.and_then(|_| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

impl Order {
    pub(super) fn open(dir: &Path) -> Self {
        let path = dir.join("tray-order.json");
        let slots = path.is_absolute().then(|| read(&path)).flatten();
        Self {
            path: Some(path),
            read_only: slots.is_none(),
            slots: slots.unwrap_or_default(),
        }
    }

    pub(super) fn apply(&self, rows: &mut [Item]) {
        let mut count = HashMap::new();
        for id in rows.iter().filter_map(|row| row.token) {
            *count.entry(id).or_insert(0usize) += 1;
        }
        for row in rows.iter_mut() {
            row.token = row.token.filter(|id| count.get(id) == Some(&1));
        }
        if self.slots.is_empty() {
            return;
        }
        let ranks: HashMap<_, _> = self
            .slots
            .iter()
            .enumerate()
            .filter_map(|(i, slot)| slot.map(|id| (id, i)))
            .collect();
        let mut anonymous = self
            .slots
            .iter()
            .enumerate()
            .filter_map(|(i, slot)| slot.is_none().then_some(i));
        // Compute anonymous positions before sorting to keep Explorer's own
        // ordering, irrespective of how a sorting algorithm visits the keys.
        let positions: HashMap<_, _> = rows
            .iter()
            .map(|row| {
                let rank = match row.token {
                    Some(id) => ranks.get(&id).copied(),
                    None => anonymous.next(),
                };
                (row.key, rank.unwrap_or(usize::MAX))
            })
            .collect();
        rows.sort_by_key(|row| positions[&row.key]);
    }

    pub(super) fn save(&mut self, rows: &[Item]) -> Result<(), &'static str> {
        if self.read_only || rows.len() > LIMIT {
            return Err(INVALID);
        }
        let mut live = HashSet::new();
        if !rows
            .iter()
            .filter_map(|row| row.token)
            .all(|id| live.insert(id))
        {
            return Err(FAILED);
        }
        // A temporarily closed app retains its former position. Refill the
        // remaining slots with the visible order, including anonymous gaps.
        let mut spare = LIMIT - rows.len();
        let mut current = rows.iter().map(|row| row.token);
        let mut next = Vec::new();
        for &slot in &self.slots {
            if slot.is_some_and(|id| !live.contains(&id)) {
                if spare > 0 {
                    next.push(slot);
                    spare -= 1;
                }
            } else if let Some(id) = current.next() {
                next.push(id);
            }
        }
        next.extend(current);
        if let Some(path) = self.path.as_deref() {
            write(path, &next).map_err(|_| FAILED)?;
        }
        self.slots = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(key: u64, token: Option<u64>) -> Item {
        Item {
            key,
            token,
            live_unique: false,
            name: "Заголовок из трея".into(),
            icon: None,
        }
    }

    #[test]
    fn collisions_are_anonymous_and_never_serialize_transient_fields() {
        let mut order = Order::default();
        let mut rows = vec![row(53, Some(99)), row(57, Some(101)), row(54, Some(99))];
        order.apply(&mut rows);
        order.save(&rows).unwrap();
        assert_eq!(
            serde_json::to_string(&order.slots).unwrap(),
            "[null,101,null]"
        );
        let mut next = vec![row(30, Some(101)), row(31, None), row(32, None)];
        order.apply(&mut next);
        assert_eq!(next.iter().map(|r| r.key).collect::<Vec<_>>(), [31, 30, 32]);
    }

    #[test]
    fn a_closed_tray_item_keeps_its_slot_across_reorders() {
        let mut order = Order::default();
        order
            .save(&[row(1, Some(10)), row(2, Some(11)), row(3, Some(12))])
            .unwrap();
        order.save(&[row(4, Some(12)), row(5, Some(10))]).unwrap();
        let mut rows = [row(3, Some(10)), row(1, Some(12)), row(2, Some(11))];
        order.apply(&mut rows);
        assert_eq!(rows.map(|r| r.token), [Some(12), Some(11), Some(10)]);
    }

    #[test]
    fn persistent_order_survives_reload_and_protects_unknown_formats() {
        let dir = std::env::temp_dir().join(format!(
            "tray-order-test-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("tray-order.json");
        let mut order = Order::open(&dir);
        order
            .save(&[row(71, Some(5)), row(72, None), row(73, Some(2))])
            .unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "[5,null,2]");
        assert_eq!(Order::open(&dir).slots, order.slots);
        fs::write(&file, "[2,2]").unwrap();
        assert!(Order::open(&dir).save(&[row(70, Some(1))]).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "[2,2]");
        fs::remove_file(file).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
