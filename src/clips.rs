//! The history is shared by the monitors. A new session starts at the current
//! clipboard sequence, with only the user's explicitly pinned text restored.
mod model;
#[cfg(test)]
mod tests;
mod view;
mod windows;

use self::model::{Action, Error, Filter, History};
use crate::{
    bar::Bar,
    edit,
    i18n::pick,
    layout::CONTROL,
    ui::{Event, Kind, Ui},
};
use ::windows::Win32::Foundation::HWND;
use std::path::{Path, PathBuf};

const SEARCH: &str = "clips:search";
const PAGE: usize = 5;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Confirm {
    Recent,
    Pins,
    Delete(u64),
}

pub struct Clips {
    dir: PathBuf,
    safe: bool,
    last: u32,
    listening: bool,
    storage_ok: bool,
    history: History,
    filter: Filter,
    query: String,
    ids: Vec<u64>,
    cursor: usize,
    confirm: Option<Confirm>,
}

impl Clips {
    pub fn new(dir: &Path, safe: bool) -> Self {
        let last = if safe { 0 } else { windows::sequence() };
        let mut history = History::default();
        let storage_ok = if safe {
            let _ = history.load_pins(vec![
                "https://github.com/z0ddix322/Lunokray".into(),
                "#4FE2FF".into(),
            ]);
            for text in [
                "1920 × 1080",
                "Night Drive",
                "Ctrl + Alt + V",
                "Lunokray 2.12",
            ] {
                history.capture(text.into());
            }
            true
        } else {
            windows::load(dir)
                .and_then(|pins| history.load_pins(pins))
                .is_ok()
        };
        let ids = history.results(Filter::All, "");
        Self {
            dir: dir.into(),
            safe,
            last,
            listening: true,
            storage_ok,
            history,
            filter: Filter::All,
            query: String::new(),
            ids,
            cursor: 0,
            confirm: None,
        }
    }

    fn baseline(&mut self) {
        if !self.safe {
            self.last = windows::sequence();
        }
    }

    fn listen(&mut self, enabled: bool) {
        if self.listening != enabled {
            self.listening = enabled;
            self.baseline();
        }
    }

    pub fn poll(&mut self, hwnd: HWND, enabled: bool) -> bool {
        self.listen(enabled);
        if !enabled || self.safe {
            return false;
        }
        let Some(text) = windows::read_new(hwnd, &mut self.last) else {
            return false;
        };
        self.receive(text)
    }

    fn receive(&mut self, text: String) -> bool {
        if !self.history.capture(text) {
            return false;
        }
        // A newly copied item was not part of a previous clear confirmation.
        if self.confirm == Some(Confirm::Recent) {
            self.confirm = None;
        }
        let selected = self.selected();
        self.refresh();
        if self.cursor > 0
            && let Some(id) = selected
            && let Some(index) = self.ids.iter().position(|v| *v == id)
        {
            self.cursor = index;
        }
        true
    }

    pub fn open(&mut self) {
        if !self.safe && !self.storage_ok {
            self.storage_ok = windows::load(&self.dir)
                .and_then(|pins| self.history.load_pins(pins))
                .is_ok();
        }
        self.close();
    }

    pub fn close(&mut self) {
        self.confirm = None;
        self.query.clear();
        self.filter = Filter::All;
        self.cursor = 0;
        self.refresh();
    }

    pub fn clear_session(&mut self) {
        self.baseline();
        self.history.clear_recent();
        self.close();
    }

    fn selected(&self) -> Option<u64> {
        self.ids.get(self.cursor).copied()
    }

    fn page(&self) -> usize {
        self.cursor / PAGE
    }

    fn refresh(&mut self) {
        self.ids = self.history.results(self.filter, &self.query);
        self.cursor = self.cursor.min(self.ids.len().saturating_sub(1));
    }

    fn step(&mut self, distance: isize) {
        self.cursor = self
            .cursor
            .saturating_add_signed(distance)
            .min(self.ids.len().saturating_sub(1));
    }

    fn page_by(&mut self, steps: isize) {
        let last = self.ids.len().saturating_sub(1) / PAGE;
        self.cursor = self.page().saturating_add_signed(steps).min(last) * PAGE;
    }

    fn filter(&mut self, filter: Filter) {
        self.filter = filter;
        self.cursor = 0;
        self.refresh();
    }

    fn search(&mut self, text: &str) {
        self.query = text.chars().filter(|c| !c.is_control()).take(256).collect();
        self.cursor = 0;
        self.refresh();
    }

    fn change(&mut self, action: Action) -> Result<(), Error> {
        let result = self.history.change(action, |pins| {
            if !self.storage_ok {
                return Err(());
            }
            if self.safe {
                return Ok(());
            }
            windows::save(&self.dir, pins)
        });
        self.refresh();
        result
    }

    fn clear_choice(&self) -> Option<Confirm> {
        if self.filter == Filter::Pins {
            (self.history.count(Filter::Pins) > 0).then_some(Confirm::Pins)
        } else {
            (self.history.count(Filter::Recent) > 0).then_some(Confirm::Recent)
        }
    }
}

impl Bar {
    pub fn draw_clips(&mut self, ui: &mut Ui) {
        view::draw(&self.clips, ui, self.cfg.clip_history);
    }

    fn clips_focus(&mut self) {
        self.editor.reset();
        self.editor.focus(SEARCH, &self.clips.query);
        self.dirty(CONTROL);
    }

    fn clips_change(&mut self, action: Action) {
        if let Err(error) = self.clips.change(action) {
            self.toast(match error {
                Error::Missing => pick(
                    "Запись уже удалена",
                    "This item is no longer available",
                    "此条目已被删除",
                ),
                Error::Full => pick(
                    "Уже закреплено 24 записи. Открепите одну",
                    "24 items pinned. Unpin one first",
                    "已固定 24 项，请先取消固定一项",
                ),
                Error::Storage => pick(
                    "Не удалось сохранить изменения. Записи остались на месте",
                    "Couldn’t save changes. Your items are unchanged",
                    "无法保存更改，原有条目已保留",
                ),
            });
        }
    }

    fn clips_confirm(&mut self) {
        let Some(action) = self.clips.confirm.take() else {
            return;
        };
        match action {
            Confirm::Recent => self.clips.clear_session(),
            Confirm::Pins => self.clips_change(Action::ClearPins),
            Confirm::Delete(id) => self.clips_change(Action::Delete(id)),
        }
        self.clips_focus();
    }

    fn clips_copy(&mut self, id: u64) {
        let Some(row) = self.clips.history.get(id) else {
            return;
        };
        if self.clips.safe || edit::copy(self.hwnd, &row.text) {
            self.close(true);
            self.toast(pick("Скопировано", "Copied", "已复制"));
        } else {
            self.toast("Буфер обмена занят");
        }
    }

    fn clips_row(&mut self, action: &str, id: u64) {
        if !self.clips.ids.contains(&id) || self.clips.confirm.is_some() {
            return;
        }
        match action {
            "copy" => self.clips_copy(id),
            "pin" => self.clips_change(Action::Toggle(id)),
            "delete" if self.clips.history.pinned(id) => {
                self.clips.confirm = Some(Confirm::Delete(id));
                self.editor.reset();
            }
            "delete" => self.clips_change(Action::Delete(id)),
            _ => {}
        }
    }

    fn clips_command(&mut self, id: &str) {
        if self.clips.confirm.is_some() {
            match id {
                "clips:confirm" => self.clips_confirm(),
                "clips:cancel" | "clips:back" => {
                    self.clips.confirm = None;
                    self.clips_focus();
                }
                _ => {}
            }
            return;
        }
        match id {
            "clips:back" => self.switch("hub"),
            "clips:pause" => {
                self.cfg.clip_history = !self.cfg.clip_history;
                self.clips.listen(self.cfg.clip_history);
                self.settings_changed();
            }
            "clips:reset" => {
                self.clips.search("");
                self.clips_focus();
            }
            "clips:tab:all" => self.clips.filter(Filter::All),
            "clips:tab:recent" => self.clips.filter(Filter::Recent),
            "clips:tab:pins" => self.clips.filter(Filter::Pins),
            "clips:prev" => self.clips.page_by(-1),
            "clips:next" => self.clips.page_by(1),
            "clips:clear" => {
                if let Some(action) = self.clips.clear_choice() {
                    self.clips.confirm = Some(action);
                    self.editor.reset();
                }
            }
            _ => {
                if let Some((action, value)) =
                    id.strip_prefix("clips:").and_then(|s| s.split_once(':'))
                    && let Ok(key) = value.parse()
                {
                    self.clips_row(action, key);
                }
            }
        }
    }

    pub fn clips_event(&mut self, e: &Event) -> bool {
        if self.page != "clips" || !(e.id.starts_with("clips:") || matches!(e.kind, Kind::Wheel(_)))
        {
            return false;
        }
        match &e.kind {
            Kind::Click => {
                self.clear_tip();
                self.hover.clear();
                self.clips_command(&e.id);
            }
            Kind::Wheel(delta) if self.clips.confirm.is_none() => {
                self.clips.page_by(-delta.signum() as isize);
            }
            Kind::Change(text) if e.id == SEARCH && self.clips.confirm.is_none() => {
                self.clips.search(text);
                self.editor.fix(&self.clips.query);
            }
            _ => return true,
        }
        self.dirty(CONTROL);
        true
    }

    pub fn clips_key(&mut self, k: u32, ctrl: bool, shift: bool) -> bool {
        if self.page != "clips" {
            return false;
        }
        // The shared field editor normally handles Ctrl+C, Ctrl+V and Ctrl+X.
        // The demo must never exchange text with the real Windows clipboard.
        if self.clips.safe && ctrl && matches!(k, 67 | 86 | 88) {
            return true;
        }
        if self.clips.confirm.is_some() {
            match (ctrl, k) {
                (false, 27) => self.clips_command("clips:cancel"),
                (true, 13) => self.clips_command("clips:confirm"),
                _ => return false,
            }
        } else {
            match (ctrl, k) {
                (true, 70) => {
                    self.clips_focus();
                    self.editor.base = 0;
                }
                (false, 27) if !self.clips.query.is_empty() => self.clips_command("clips:reset"),
                (false, 38 | 40) if !shift => self.clips.step(if k == 38 { -1 } else { 1 }),
                (false, 33 | 34) => self.clips.page_by(if k == 33 { -1 } else { 1 }),
                (false, 9) => {
                    let filters = [Filter::All, Filter::Recent, Filter::Pins];
                    let index = filters
                        .iter()
                        .position(|f| *f == self.clips.filter)
                        .unwrap_or(0);
                    self.clips
                        .filter(filters[(index + if shift { 2 } else { 1 }) % 3]);
                }
                (true, 46) if shift => self.clips_command("clips:clear"),
                (false, 13) | (true, 80 | 68) => {
                    if let Some(id) = self.clips.selected() {
                        let action = match k {
                            13 => "copy",
                            80 => "pin",
                            _ => "delete",
                        };
                        self.clips_row(action, id);
                        if k == 80
                            && let Some(index) = self.clips.ids.iter().position(|v| *v == id)
                        {
                            self.clips.cursor = index;
                        }
                    }
                }
                _ => return false,
            }
        }
        self.clear_tip();
        self.hover.clear();
        self.dirty(CONTROL);
        true
    }
}
