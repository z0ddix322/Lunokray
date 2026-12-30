//! Text and its on-screen identity never share a representation. Pending
//! commands use transient numbers, so a new copy cannot redirect a click.
pub(super) const MAX_BYTES: usize = 16 * 1024;
pub(super) const MAX_PINS: usize = 24;
const MAX_RECENT: usize = 30;

pub(super) struct Entry {
    pub id: u64,
    pub text: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Filter {
    #[default]
    All,
    Recent,
    Pins,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Toggle(u64),
    Delete(u64),
    ClearPins,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Error {
    Missing,
    Full,
    Storage,
}

#[derive(Default)]
pub(super) struct History {
    recent: Vec<Entry>,
    pins: Vec<Entry>,
    serial: u64,
}

fn acceptable(text: &str) -> bool {
    text.len() <= MAX_BYTES && !text.contains('\0') && !text.trim().is_empty()
}

impl History {
    fn new_entry(&mut self, text: String) -> Entry {
        self.serial += 1;
        Entry {
            id: self.serial,
            text,
        }
    }

    pub fn load_pins(&mut self, pins: Vec<String>) -> Result<(), ()> {
        // An unsupported or damaged file must never be silently truncated on
        // the next edit. Validate the entire list before touching either tier.
        if pins.len() > MAX_PINS
            || pins
                .iter()
                .enumerate()
                .any(|(i, text)| !acceptable(text) || pins[..i].contains(text))
        {
            return Err(());
        }
        self.recent.retain(|row| !pins.contains(&row.text));
        self.pins.clear();
        for text in pins {
            let row = self.new_entry(text);
            self.pins.push(row);
        }
        Ok(())
    }

    pub fn capture(&mut self, text: String) -> bool {
        if !acceptable(&text) || self.pins.iter().any(|entry| entry.text == text) {
            return false;
        }
        let row = match self.recent.iter().position(|row| row.text == text) {
            Some(0) => return false,
            Some(index) => self.recent.remove(index),
            None => self.new_entry(text),
        };
        self.push_recent(row);
        true
    }

    fn push_recent(&mut self, row: Entry) {
        self.recent.insert(0, row);
        self.recent.truncate(MAX_RECENT);
    }

    pub fn clear_recent(&mut self) {
        self.recent.clear();
    }

    pub fn count(&self, filter: Filter) -> usize {
        match filter {
            Filter::All => self.pins.len() + self.recent.len(),
            Filter::Recent => self.recent.len(),
            Filter::Pins => self.pins.len(),
        }
    }

    pub fn pinned(&self, id: u64) -> bool {
        self.pins.iter().any(|row| row.id == id)
    }

    pub fn get(&self, id: u64) -> Option<&Entry> {
        self.recent
            .iter()
            .chain(&self.pins)
            .find(|row| row.id == id)
    }

    pub fn results(&self, filter: Filter, query: &str) -> Vec<u64> {
        let query = query.trim().to_lowercase();
        let mut ids = Vec::new();
        let mut visit = |rows: &[Entry]| {
            for entry in rows {
                if query.is_empty() || entry.text.to_lowercase().contains(&query) {
                    ids.push(entry.id);
                }
            }
        };
        if filter != Filter::Pins {
            visit(&self.recent);
        }
        if filter != Filter::Recent {
            visit(&self.pins);
        }
        ids
    }

    /// Only the proposed list of pins reaches storage. Commit UI changes after
    /// saving so a full disk or unavailable key cannot silently lose an item.
    pub fn change(
        &mut self,
        action: Action,
        save: impl FnOnce(&[String]) -> Result<(), ()>,
    ) -> Result<(), Error> {
        let id = match action {
            Action::ClearPins => {
                save(&[]).map_err(|_| Error::Storage)?;
                self.pins.clear();
                return Ok(());
            }
            Action::Toggle(id) | Action::Delete(id) => id,
        };
        if let Some(i) = self.pins.iter().position(|row| row.id == id) {
            let next: Vec<_> = self
                .pins
                .iter()
                .filter(|row| row.id != id)
                .map(|row| row.text.clone())
                .collect();
            save(&next).map_err(|_| Error::Storage)?;
            let row = self.pins.remove(i);
            if matches!(action, Action::Toggle(_)) {
                self.push_recent(row);
            }
        } else {
            let i = self
                .recent
                .iter()
                .position(|row| row.id == id)
                .ok_or(Error::Missing)?;
            if matches!(action, Action::Delete(_)) {
                self.recent.remove(i);
                return Ok(());
            }
            if self.pins.len() >= MAX_PINS {
                return Err(Error::Full);
            }
            let next: Vec<_> = std::iter::once(&self.recent[i])
                .chain(&self.pins)
                .map(|row| row.text.clone())
                .collect();
            save(&next).map_err(|_| Error::Storage)?;
            self.pins.insert(0, self.recent.remove(i));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(history: &History) -> Vec<u64> {
        history.results(Filter::All, "")
    }

    #[test]
    fn text_limit_uses_bytes_and_capture_preserves_formatting() {
        let mut history = History::default();
        for invalid in ["", "  \t\n", "\u{3000}", "before\0after"] {
            assert!(!history.capture(invalid.into()));
        }
        let large = "🌘".repeat(MAX_BYTES / 4);
        assert!(history.capture(large.clone()));
        assert!(!history.capture(format!("{large}a")));
        let text = "  ПРИБРЕЖНЫЙ\t  город\n\n 夜空   ";
        assert!(history.capture(text.to_owned()));
        assert_eq!(history.get(2).unwrap().text, text);
        assert_eq!(history.results(Filter::All, " приБр "), [2]);
        assert_eq!(history.results(Filter::Recent, "夜空"), [2]);
        assert!(history.results(Filter::Pins, "夜空").is_empty());
        assert_eq!(history.count(Filter::All), 2);
    }

    #[test]
    fn duplicate_copies_reuse_ids_and_never_fill_the_list() {
        let mut history = History::default();
        history.load_pins(vec!["pin".into()]).unwrap();
        assert!(!history.capture("pin".into()));
        assert!(history.capture("a".into()));
        assert!(!history.capture("a".into()));
        assert!(history.capture("b".into()));
        assert!(history.capture("a".into()));
        assert_eq!(ids(&history), [2, 3, 1]);
        for n in 0..MAX_RECENT + 4 {
            history.capture(format!("recent {n}"));
        }
        assert_eq!(history.count(Filter::Recent), 30);
        assert_eq!(history.count(Filter::Pins), 1);
        assert!(history.get(2).is_none());
        assert_eq!(history.recent.last().unwrap().text, "recent 4");
        assert_eq!(history.pins[0].text, "pin");
    }

    #[test]
    fn only_explicit_pins_are_saved_and_unpin_moves_back_into_memory() {
        let mut history = History::default();
        history.load_pins(vec!["old".into()]).unwrap();
        history.capture("other".into());
        history.capture("new".into());
        history
            .change(Action::Toggle(3), |pins| {
                assert_eq!(pins, ["new", "old"]);
                Ok(())
            })
            .unwrap();
        assert_eq!(history.results(Filter::Pins, ""), [3, 1]);
        assert_eq!(history.results(Filter::Recent, ""), [2]);
        history
            .change(Action::Toggle(1), |pins| {
                assert_eq!(pins, ["new"]);
                Ok(())
            })
            .unwrap();
        assert_eq!(history.results(Filter::Recent, ""), [1, 2]);
        history
            .change(Action::Delete(2), |_| unreachable!())
            .unwrap();
        assert_eq!(ids(&history), [1, 3]);
        history
            .change(Action::ClearPins, |pins| {
                assert!(pins.is_empty());
                Ok(())
            })
            .unwrap();
        assert_eq!(ids(&history), [1]);
    }

    #[test]
    fn capacity_and_failed_writes_do_not_lose_any_text() {
        let mut history = History::default();
        history.load_pins(vec!["pin".to_owned()]).unwrap();
        history.capture("temporary".to_owned());
        for action in [
            Action::Toggle(1),
            Action::Toggle(2),
            Action::Delete(1),
            Action::ClearPins,
        ] {
            assert_eq!(history.change(action, |_| Err(())), Err(Error::Storage));
            assert_eq!(history.results(Filter::Pins, ""), [1]);
            assert_eq!(history.results(Filter::Recent, ""), [2]);
        }
        assert_eq!(
            history.change(Action::Delete(123), |_| unreachable!()),
            Err(Error::Missing)
        );
        history
            .load_pins((0..MAX_PINS).map(|id| id.to_string()).collect())
            .unwrap();
        assert_eq!(
            history.change(Action::Toggle(2), |_| unreachable!()),
            Err(Error::Full)
        );
        assert_eq!(history.count(Filter::Pins), 24);
        assert_eq!(history.results(Filter::Recent, ""), [2]);
    }

    #[test]
    fn malformed_load_is_atomic_and_recovery_deduplicates_new_copies() {
        let mut history = History::default();
        history.load_pins(vec!["first".into()]).unwrap();
        history.capture("new copy".into());
        for invalid in [
            vec!["a".into(), " ".into()],
            vec!["a".into(), "a".into()],
            vec!["x".repeat(MAX_BYTES + 1)],
            (0..=MAX_PINS).map(|n| n.to_string()).collect(),
        ] {
            assert!(history.load_pins(invalid).is_err());
            assert_eq!(ids(&history), [2, 1]);
        }
        history.load_pins(vec!["new copy".into()]).unwrap();
        assert_eq!(history.results(Filter::Recent, ""), Vec::<u64>::new());
        assert_eq!(history.results(Filter::Pins, ""), [3]);
    }
}
