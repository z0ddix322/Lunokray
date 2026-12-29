//! Local calendar, notes, timer and calculator for the desktop bar.
#[cfg(test)]
#[path = "planner_tests.rs"]
mod tests;

use crate::i18n::{
    pick,
    planner::{DateStyle, columns, date_pattern, date_text, full_date, weekdays},
    tr,
};
use crate::ui::{Alarm, CARD, Cmd, Event, GREY, INK, Kind, Rect, Ui, WHITE};
use chrono::{
    DateTime, Datelike, Local, Months, NaiveDate as Date, NaiveTime, SecondsFormat, Timelike, Utc,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const RAISED: u32 = 0xff303036;
const DIM: u32 = 0xff8b8b97;
const YELLOW: u32 = 0xffffda62;
const AMBER: u32 = 0xffffaa30;
const BLUE: u32 = 0xff57c4ff;
const GREEN: u32 = 0xff45d684;
const COLORS: [u32; 5] = [BLUE, 0xfff8b84d, 0xfff482a5, GREEN, 0xffb699ff];
const TIME_LIMIT: u32 = 359999;
const G_CAL: &str = "\u{e787}";
const G_EDIT: &str = "\u{e70f}";
const G_TIMER: &str = "\u{e917}";
const G_CALC: &str = "\u{e8ef}";
const G_FOLD: &str = "\u{e70d}";
const G_DELETE: &str = "\u{e74d}";
const G_COPY: &str = "\u{e8c8}";
const G_FOLDER: &str = "\u{e8b7}";
const G_BELL: &str = "\u{ea8f}";
const G_PLUS: &str = "\u{e710}";
const G_CHECK: &str = "\u{e73e}";
const G_X: &str = "\u{e711}";
const G_FIND: &str = "\u{e721}";
const G_STAR: &str = "\u{e734}";
const G_STAR_FILL: &str = "\u{e735}";

type Extra = BTreeMap<String, serde_json::Value>;

// Keep the PascalCase schema and unknown fields of the previous release.
// DateOnly and TimeOnly retain their ISO representations in the same file.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Todo {
    day: Date,
    title: String,
    time: Option<NaiveTime>,
    color: usize,
    done: bool,
    remind: bool,
    announced: bool,
    #[serde(flatten)]
    extra: Extra,
}
#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "PascalCase")]
struct Memo {
    updated: String,
    body: String,
    folder: String,
    star: bool,
    deleted: bool,
    #[serde(flatten)]
    extra: Extra,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct State {
    todos: Vec<Todo>,
    notes: Vec<Memo>,
    folders: Vec<String>,
    duration: u32,
    remaining: u32,
    until_utc: Option<DateTime<Utc>>,
    chime: bool,
    #[serde(flatten)]
    extra: Extra,
}
impl Default for State {
    fn default() -> Self {
        Self {
            todos: vec![],
            notes: vec![],
            folders: vec![],
            duration: 1500,
            remaining: 1500,
            until_utc: None,
            chime: true,
            extra: Extra::new(),
        }
    }
}
impl State {
    fn read(path: &Path) -> Option<Self> {
        let bytes = fs::read(path).ok()?;
        let mut v: Self =
            serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes))
                .ok()?;
        v.duration = v.duration.clamp(1, TIME_LIMIT);
        v.remaining = v.remaining.min(v.duration);
        Some(v)
    }
    fn save(&self, path: &Path, backup: bool) -> std::io::Result<()> {
        fs::create_dir_all(path)?;
        let file = path.join("planner.json");
        let temp = path.join("planner.json.tmp");
        let out = serde_json::to_vec(self)?;
        fs::write(&temp, &out)?;
        if backup && file.exists() {
            let tmp_bak = path.join("planner.json.tmp.bak");
            fs::copy(&file, &tmp_bak)?;
            fs::rename(tmp_bak, path.join("planner.json.bak"))?;
        }
        fs::rename(temp, file)
    }
}
struct Storage {
    dir: PathBuf,
    pending: Option<Instant>,
    job: Option<JoinHandle<bool>>,
    valid: bool,
    readonly: bool,
    failed: bool,
    warn: bool,
}
impl Storage {
    fn load(dir: &Path) -> (Self, State) {
        let path = dir.join("planner.json");
        let bak = dir.join("planner.json.bak");
        let mut storage = Self {
            dir: dir.to_owned(),
            pending: None,
            job: None,
            valid: true,
            readonly: false,
            failed: false,
            warn: false,
        };
        if let Some(s) = State::read(&path) {
            return (storage, s);
        }
        if !path.exists() && !bak.exists() {
            return (storage, State::default());
        }
        storage.valid = false;
        storage.warn = true;
        if let Some(s) = State::read(&bak) {
            if path.exists() {
                let original = dir.join(format!(
                    "planner.json.{}.unreadable",
                    Utc::now().timestamp_millis()
                ));
                if fs::copy(&path, original).is_err() {
                    storage.readonly = true;
                }
            }
            return (storage, s);
        }
        storage.readonly = true;
        (storage, State::default())
    }
    fn dirty(&mut self) {
        if self.readonly {
            self.warn = true;
        } else {
            self.pending = Some(Instant::now() + Duration::from_millis(380));
        }
    }
    fn finish(&mut self, ok: bool) {
        if ok {
            self.valid = true;
            self.failed = false;
        } else {
            if !self.failed {
                self.warn = true;
            }
            self.failed = true;
            self.pending = Some(Instant::now() + Duration::from_secs(8));
        }
    }
    fn poll(&mut self, state: &State, cmd: &mut Vec<Cmd>) -> bool {
        let mut changed = false;
        if self.job.as_ref().is_some_and(JoinHandle::is_finished)
            && let Some(j) = self.job.take()
        {
            self.finish(j.join().unwrap_or(false));
            changed = true;
        }
        if self.job.is_none()
            && self.pending.is_some_and(|at| Instant::now() >= at)
            && !self.readonly
        {
            self.pending = None;
            let data = state.clone();
            let dir = self.dir.clone();
            let valid = self.valid;
            match std::thread::Builder::new()
                .name("planner-save".into())
                .spawn(move || data.save(&dir, valid).is_ok())
            {
                Ok(job) => self.job = Some(job),
                Err(_) => self.finish(state.save(&self.dir, self.valid).is_ok()),
            }
        }
        if self.warn {
            self.warn = false;
            cmd.push(Cmd::Toast(
                if self.readonly {
                    "Ошибка чтения ежедневника. Сохранение отключено."
                } else if self.failed {
                    "Не удалось сохранить данные ежедневника"
                } else {
                    "Планировщик восстановлен из резервной копии"
                }
                .into(),
            ));
        }
        changed
    }
    fn flush(&mut self, state: &State) {
        if let Some(job) = self.job.take() {
            self.finish(job.join().unwrap_or(false));
        }
        if self.pending.take().is_some() && !self.readonly {
            self.finish(state.save(&self.dir, self.valid).is_ok());
        }
    }
    fn status(&self) -> &'static str {
        if self.readonly {
            "Ошибка чтения"
        } else if self.failed {
            "Ошибка записи"
        } else if self.pending.is_some() || self.job.is_some() {
            "Сохранение…"
        } else {
            "Сохранено"
        }
    }
}

struct Calendar {
    day: Date,
    target: Option<Date>,
    draft: String,
    color: usize,
    alarm: bool,
    editing: Option<usize>,
    undo: Option<Todo>,
    scroll: usize,
}
impl Default for Calendar {
    fn default() -> Self {
        Self {
            day: today(),
            target: None,
            draft: String::new(),
            color: 0,
            alarm: true,
            editing: None,
            undo: None,
            scroll: 0,
        }
    }
}
#[derive(Default, Clone, PartialEq)]
enum Group {
    #[default]
    All,
    Star,
    Trash,
    Folder(String),
}
#[derive(Default)]
struct Notes {
    group: Group,
    active: Option<usize>,
    query: String,
    folder: Option<String>,
    popup: bool,
    scroll: usize,
    groups_scroll: usize,
    popup_scroll: usize,
    caret: usize,
    confirm: bool,
}
#[derive(Default)]
struct Clock {
    watch: bool,
    edit: Option<String>,
    elapsed: Duration,
    start: Option<Instant>,
    last: Duration,
    lap: Duration,
    count: usize,
}
impl Clock {
    fn elapsed(&self) -> Duration {
        self.elapsed + self.start.map(|s| s.elapsed()).unwrap_or_default()
    }
}
#[derive(Default)]
struct Calc {
    entry: String,
    last: String,
    result: String,
    finished: bool,
    error: bool,
    history: Vec<(String, String)>,
    show: bool,
    scroll: usize,
}
pub struct Planner {
    state: State,
    storage: Storage,
    calendar: Calendar,
    notes: Notes,
    clock: Clock,
    calc: Calc,
    active: String,
    last_minute: i64,
    last_sec: i64,
    last_date: Date,
    pub(crate) workspace_muted: bool,
}

impl Planner {
    pub fn new(data: &Path) -> Self {
        let (storage, state) = Storage::load(data);
        Self {
            storage,
            state,
            calendar: Calendar::default(),
            notes: Notes::default(),
            clock: Clock::default(),
            calc: Calc::default(),
            active: String::new(),
            last_minute: -1,
            last_sec: -1,
            last_date: today(),
            workspace_muted: false,
        }
    }
    pub fn open(&mut self, id: &str) -> Vec<Cmd> {
        self.active = id.into();
        let mut commands = vec![];
        match id {
            "calendar" => {
                let target = self.calendar.target.take().unwrap_or_else(today);
                let undo = self.calendar.undo.take();
                self.calendar = Calendar {
                    day: target,
                    undo,
                    color: self.state.todos.len() % COLORS.len(),
                    ..Calendar::default()
                };
                commands.push(focus("p:task"));
            }
            "notes" => {
                self.notes.popup = false;
                self.notes.confirm = false;
                self.notes.folder = None;
                self.notes.query.clear();
                let ids = self.matches();
                if !self.notes.active.is_some_and(|n| ids.contains(&n)) {
                    self.notes.active = ids.first().copied();
                }
                self.notes.scroll = ids
                    .iter()
                    .position(|&n| Some(n) == self.notes.active)
                    .unwrap_or(0)
                    .saturating_sub(4);
                if self.notes.group != Group::Trash {
                    self.notes.caret = self.memo().map_or(0, |m| m.body.len());
                    commands.extend([focus("p:edit"), Cmd::Caret(self.notes.caret)]);
                }
            }
            "clock" => {
                self.clock.edit = None;
            }
            "calc" => {
                let history = std::mem::take(&mut self.calc.history);
                self.calc = Calc {
                    result: "0".into(),
                    history,
                    ..Calc::default()
                };
            }
            _ => {}
        }
        commands
    }
    pub fn close(&mut self) {
        self.active.clear();
        self.storage.flush(&self.state);
    }
    pub fn today(&mut self) {
        self.show_day(today());
    }
    pub fn show_day(&mut self, day: Date) {
        self.calendar.target = Some(day);
    }
    pub fn tasks_today(&self) -> usize {
        let now = today();
        self.state
            .todos
            .iter()
            .filter(|t| !t.done && t.day == now)
            .count()
    }
    pub fn next_task(&self) -> String {
        let now = Local::now();
        self.state
            .todos
            .iter()
            .filter(|t| !t.done && t.day == now.date_naive())
            .min_by_key(|t| match t.time {
                Some(h) if h >= now.time() => (0, h.num_seconds_from_midnight()),
                Some(h) => (1, 86400 - h.num_seconds_from_midnight()),
                None => (2, 0),
            })
            .map_or_else(String::new, |t| t.title.clone())
    }
    fn remaining(&self) -> u32 {
        self.state.until_utc.map_or(self.state.remaining, |end| {
            let millis = (end - Utc::now()).num_milliseconds();
            ((millis + 999) / 1000).clamp(0, self.state.duration as i64) as u32
        })
    }
    pub fn timer_label(&self) -> String {
        if self.state.until_utc.is_some() {
            duration(self.remaining())
        } else {
            String::new()
        }
    }
    fn notify(&self, source: Alarm, msg: String, out: &mut Vec<Cmd>) {
        out.push(Cmd::Alarm(source, short(&msg, 140)));
        #[cfg(all(windows, not(test)))]
        if self.state.chime
            && !self.workspace_muted
            && out
                .iter()
                .filter(|cmd| matches!(cmd, Cmd::Alarm(..)))
                .take(2)
                .count()
                == 1
        {
            use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT};
            unsafe {
                let _ = PlaySoundW(
                    windows::core::w!("SystemAsterisk"),
                    None,
                    SND_ALIAS | SND_ASYNC | SND_NODEFAULT,
                );
            }
        }
    }
    pub fn poll(&mut self) -> Vec<Cmd> {
        let mut out = vec![];
        let mut refresh = self.storage.poll(&self.state, &mut out) && self.active == "notes";
        let time = Local::now();
        let sec = time.timestamp();
        if self
            .state
            .until_utc
            .is_some_and(|end| end <= time.with_timezone(&Utc))
        {
            self.state.until_utc = None;
            self.state.remaining = 0;
            self.storage.dirty();
            self.notify(
                Alarm::Timer,
                format!(
                    "{}  ·  {}",
                    tr("Таймер завершён"),
                    duration(self.state.duration)
                ),
                &mut out,
            );
            refresh = true;
        }
        if self.last_sec != sec {
            self.last_sec = sec;
            if self.state.until_utc.is_some() {
                refresh = true;
            }
        }
        if self.last_minute != sec / 60 {
            self.last_minute = sec / 60;
            let local = time.naive_local();
            let mut due = Vec::new();
            for t in &mut self.state.todos {
                if let Some(at) = t
                    .time
                    .filter(|&h| t.remind && !t.done && !t.announced && t.day.and_time(h) <= local)
                {
                    t.announced = true;
                    due.push((t.day, at, short(&t.title, 100)));
                }
            }
            if !due.is_empty() {
                self.storage.dirty();
                due.sort_by_key(|(day, at, _)| (*day, *at));
                let start = due.len().saturating_sub(32);
                for (day, at, title) in due.into_iter().skip(start) {
                    let prefix = if day == time.date_naive() {
                        String::new()
                    } else {
                        format!("{}  ", day.format(date_pattern()))
                    };
                    self.notify(
                        Alarm::Calendar(day),
                        format!("{prefix}{}  ·  {}", at.format("%H:%M"), title),
                        &mut out,
                    );
                }
            }
            let day = time.date_naive();
            if self.last_date != day {
                if self.calendar.day == self.last_date
                    && self.calendar.editing.is_none()
                    && self.calendar.draft.is_empty()
                {
                    self.calendar.day = day;
                }
                self.last_date = day;
            }
            refresh |= matches!(self.active.as_str(), "calendar" | "clock" | "notes");
        }
        if self.active == "clock" && self.clock.watch && self.clock.start.is_some() {
            refresh = true;
        }
        if refresh {
            out.push(Cmd::Refresh);
        }
        out
    }
    pub fn draw(&mut self, ui: &mut Ui, id: &str) {
        match id {
            "calendar" => self.draw_calendar(ui),
            "notes" => self.draw_notes(ui),
            "clock" => self.draw_clock(ui),
            "calc" => self.draw_calc(ui),
            _ => {}
        }
    }
    pub fn event(&mut self, e: &Event) -> Vec<Cmd> {
        let id = e.id.as_str();
        let mut out = Vec::new();
        if !matches!(e.kind, Kind::Key(..)) && !id.starts_with("p:") {
            return out;
        }
        if e.kind == Kind::Click {
            match id {
                "p:close" => return vec![Cmd::Close],
                "p:calendar" | "p:back-calendar" => return vec![Cmd::Open("calendar")],
                "p:clock" => return vec![Cmd::Open("clock")],
                "p:calc" => return vec![Cmd::Open("calc")],
                "p:notes" => return vec![Cmd::Open("notes")],
                _ => {}
            }
        }
        match self.active.as_str() {
            "calendar" => self.calendar_event(e, &mut out),
            "notes" => self.notes_event(e, &mut out),
            "clock" => self.clock_event(e, &mut out),
            "calc" => self.calc_event(e, &mut out),
            _ => return out,
        }
        if matches!(
            e.kind,
            Kind::Click | Kind::Change(_) | Kind::Wheel(_) | Kind::Key(..)
        ) {
            out.push(Cmd::Refresh);
        }
        out
    }
}
impl Drop for Planner {
    fn drop(&mut self) {
        self.close();
    }
}

fn today() -> Date {
    Local::now().date_naive()
}
fn duration(s: u32) -> String {
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}
fn elapsed(t: Duration) -> String {
    format!(
        "{}{}{:02}",
        duration(t.as_secs() as u32),
        pick(',', '.', '.'),
        t.subsec_millis() / 10
    )
}
fn lap_label(count: usize) -> String {
    format!(
        "{}{}{}",
        pick("Круг ", "Lap ", "第 "),
        count,
        pick("", "", " 次")
    )
}

fn line_end(s: &str, width: usize) -> usize {
    let mut used = 0;
    for (i, c) in s.char_indices() {
        used += columns(c);
        if used > width && i != 0 {
            return i;
        }
    }
    s.len()
}

fn focus(id: &str) -> Cmd {
    Cmd::Focus(id.into())
}
fn short(s: &str, n: usize) -> String {
    let mut it = s.chars();
    let mut v = it.by_ref().take(n).collect::<String>();
    if it.next().is_some() {
        v.pop();
        v.push('…');
    }
    v
}
fn number(s: &str, prefix: &str) -> Option<usize> {
    s.strip_prefix(prefix)?.parse().ok()
}
fn clip_scroll(pos: usize, wheel: i32, len: usize, rows: usize) -> usize {
    pos.saturating_add_signed(-(wheel as isize))
        .min(len.saturating_sub(rows))
}
fn icon(ui: &mut Ui, id: &str, x: f32, y: f32, glyph: &str, c: u32, tip: &str) {
    ui.button(id, x, y, 32., 32., 10., tip);
    ui.icon(x, y, 32., 32., glyph, 15., c);
}
fn chip(ui: &mut Ui, id: &str, Rect { x, y, w, h }: Rect, s: &str, bg: u32, ink: u32) {
    if bg != 0 {
        ui.rect(x, y, w, h, h / 2., bg);
    }
    ui.button(id, x, y, w, h, h / 2., s);
    ui.center(x, y, w, h, s, if h < 32. { 12. } else { 13. }, ink, 600);
}
fn empty(ui: &mut Ui, Rect { x, y, w, h }: Rect, glyph: &str, title: &str, sub: &str) {
    ui.rect(x, y, w, h, 18., CARD);
    let mid = y + h / 2.;
    ui.icon(x, mid - 57., w, 31., glyph, 25., BLUE);
    ui.center(x, mid - 16., w, 24., title, 15., WHITE, 600);
    for (i, s) in tr(sub).lines().enumerate() {
        ui.center(
            x + 12.,
            mid + 13. + 18. * i as f32,
            w - 24.,
            18.,
            s,
            13.,
            GREY,
            400,
        );
    }
}
fn adjust_day(day: Date, offset: i64) -> Date {
    day.checked_add_signed(chrono::Duration::days(offset.clamp(-366, 366)))
        .unwrap_or(day)
}
fn month_start(day: Date) -> Date {
    day.with_day(1).unwrap_or(day)
}
fn shift_month(day: Date, step: i32) -> Date {
    let amount = Months::new(step.unsigned_abs().min(120));
    let next = if step >= 0 {
        day.checked_add_months(amount)
    } else {
        day.checked_sub_months(amount)
    };
    next.filter(|d| (2..=9998).contains(&d.year()))
        .unwrap_or(day)
}

fn time_token(token: &str) -> Option<(&str, &str)> {
    let (hh, mm) = token.split_once(':')?;
    ((1..=2).contains(&hh.len())
        && mm.len() == 2
        && hh.bytes().chain(mm.bytes()).all(|b| b.is_ascii_digit()))
    .then_some((hh, mm))
}
fn split_task(s: &str) -> Result<(String, Option<NaiveTime>), &'static str> {
    let s = s.trim();
    let mut time = None;
    let mut title = s.to_owned();
    let mut rest = s;
    while !rest.is_empty() {
        let start = s.len() - rest.len();
        let (token, tail) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        rest = tail.trim_start();
        let Some((hh, mm)) = time_token(token) else {
            continue;
        };
        let err = "Укажите время от 00:00 до 23:59";
        time = Some(
            NaiveTime::from_hms_opt(
                hh.parse().map_err(|_| err)?,
                mm.parse().map_err(|_| err)?,
                0,
            )
            .ok_or(err)?,
        );
        title = format!("{} {rest}", s[..start].trim_end())
            .trim()
            .to_owned();
        break;
    }
    if title.is_empty() {
        return Err("Введите название дела");
    }
    Ok((title, time))
}

// Isolate a 24-hour time even when it touches Han characters, for example
// “明天15:00看牙”. Only rewrite the time token, never full-width text in a title.
fn separated_clock(s: &str) -> Option<String> {
    fn digit(c: char) -> bool {
        c.is_ascii_digit() || matches!(c, '０'..='９')
    }
    fn boundary(c: char) -> bool {
        c.is_whitespace() || matches!(c, '\u{3400}'..='\u{9fff}' | '，' | '。' | '、')
    }
    for (i, colon) in s.match_indices([':', '：']) {
        let left = &s[..i];
        let right = &s[i + colon.len()..];
        let before = left.trim_end_matches(digit);
        let after = right.trim_start_matches(digit);
        let hh = &left[before.len()..];
        let mm = &right[..right.len() - after.len()];
        if !(1..=2).contains(&hh.chars().count())
            || mm.chars().count() != 2
            || before.ends_with(|c| !boundary(c))
            || after.starts_with(|c| !boundary(c))
        {
            continue;
        }
        let ascii = |part: &str| {
            part.chars()
                .map(|c| match c {
                    '０'..='９' => (b'0' + (c as u32 - '０' as u32) as u8) as char,
                    _ => c,
                })
                .collect::<String>()
        };
        let before = before.trim_end_matches(['，', '。', '、']).trim_end();
        let after = after.trim_start_matches(['，', '。', '、']).trim_start();
        return Some(format!("{before} {}:{} {after}", ascii(hh), ascii(mm)));
    }
    None
}

fn relative_word<'a>(word: &'a str, words: &mut Vec<&'a str>) -> Option<i64> {
    let token = word.trim_matches([',', '.', '，', '。', '、']);
    match token.to_lowercase().as_str() {
        "сегодня" | "today" => return Some(0),
        "завтра" => return Some(1),
        "послезавтра" => return Some(2),
        "tomorrow" => {
            if let [.., day, after] = words.as_slice()
                && day.eq_ignore_ascii_case("day")
                && after.eq_ignore_ascii_case("after")
            {
                words.truncate(words.len() - 2);
                if words.last().is_some_and(|s| s.eq_ignore_ascii_case("the")) {
                    words.pop();
                }
                return Some(2);
            }
            return Some(1);
        }
        _ => {}
    }
    for (name, offset) in [("今天", 0), ("明天", 1), ("后天", 2)] {
        if let Some(rest) = token
            .strip_prefix(name)
            .or_else(|| token.strip_suffix(name))
        {
            let rest = rest.trim_matches(['，', '。', '、']);
            if !rest.is_empty() {
                words.push(rest);
            }
            return Some(offset);
        }
    }
    words.push(word);
    None
}

// Only interpret a relative date in a new, timed reminder. Existing titles
// (including a literal "завтра") must round-trip on the next edit.
fn timed_task(
    s: &str,
    selected: Date,
    base: Date,
    editing: bool,
) -> Result<(String, Option<NaiveTime>, Date), &'static str> {
    let prepared = if !editing && s.contains([':', '：']) && !s.is_ascii() {
        separated_clock(s)
    } else {
        None
    };
    let s = prepared.as_deref().unwrap_or(s);
    let (title, time) = split_task(s)?;
    if editing || time.is_none() {
        return Ok((title, time, selected));
    }
    let mut relative = None;
    let mut at_seen = false;
    let mut words: Vec<&str> = Vec::new();
    for word in s.split_whitespace() {
        if !at_seen && time_token(word).is_some() {
            if words
                .last()
                .is_some_and(|w| matches!(*w, "в" | "В" | "在") || w.eq_ignore_ascii_case("at"))
            {
                words.pop();
            }
            at_seen = true;
            continue;
        }
        if let Some(offset) = relative_word(word, &mut words)
            && relative.replace(offset).is_some()
        {
            return Err("Укажите один день для напоминания");
        }
    }
    let Some(offset) = relative else {
        return Ok((title, time, selected));
    };
    if words.is_empty() {
        return Err("Введите название дела");
    }
    Ok((words.join(" "), time, adjust_day(base, offset)))
}
impl Planner {
    fn day_items(&self) -> Vec<usize> {
        let mut v = self
            .state
            .todos
            .iter()
            .enumerate()
            .filter(|(_, t)| t.day == self.calendar.day)
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        v.sort_by_key(|&i| {
            let t = &self.state.todos[i];
            (t.done, t.time.is_none(), t.time)
        });
        v
    }
    fn first_cell(&self) -> Date {
        let first = month_start(self.calendar.day);
        adjust_day(first, -(first.weekday().num_days_from_monday() as i64))
    }
    fn draw_calendar(&self, ui: &mut Ui) {
        let now = Local::now();
        let today = now.date_naive();
        let cal = &self.calendar;
        let day = cal.day;
        let start = self.first_cell();
        let end = shift_month(month_start(day), 1);
        let rows = if (end - start).num_days() > 35 || end <= day {
            6
        } else {
            5
        };
        ui.rect(0., 0., 414., 442., 20., CARD);
        ui.hit("p:month", 0., 0., 414., 382., "");
        ui.text(
            17.,
            12.,
            205.,
            36.,
            &date_text(day, DateStyle::Month),
            18.,
            WHITE,
            600,
        );
        chip(
            ui,
            "p:today",
            Rect::new(257., 16., 75., 28.),
            "Сегодня",
            RAISED,
            WHITE,
        );
        icon(
            ui,
            "p:prev",
            334.,
            14.,
            "\u{e76b}",
            WHITE,
            "Предыдущий месяц",
        );
        icon(
            ui,
            "p:next",
            369.,
            14.,
            "\u{e76c}",
            WHITE,
            "Следующий месяц",
        );
        let cw = 390. / 7.;
        for (i, d) in weekdays().iter().enumerate() {
            ui.center(12. + i as f32 * cw, 48., cw, 27., d, 12., GREY, 600);
        }
        let rh = 306. / rows as f32;
        let mut marks = [([0u32; 4], 0usize); 42];
        for t in &self.state.todos {
            let idx = (t.day - start).num_days();
            if (0..42).contains(&idx) {
                let (colors, count) = &mut marks[idx as usize];
                if *count < 4 {
                    colors[*count] = if t.done {
                        DIM
                    } else {
                        COLORS[t.color % COLORS.len()]
                    };
                    *count += 1;
                }
            }
        }
        for (i, &(colors, n)) in marks.iter().take(rows * 7).enumerate() {
            let d = adjust_day(start, i as i64);
            let x = 12. + (i % 7) as f32 * cw;
            let y = 75. + (i / 7) as f32 * rh;
            let cx = x + cw / 2.;
            let cy = y + rh / 2. - 3.;
            let chosen = d == day;
            if d == today && !chosen {
                ui.rect(cx - 17., cy - 17., 34., 34., 11., ui.accent);
                ui.rect(cx - 15.5, cy - 15.5, 31., 31., 10., CARD);
            }
            ui.button(&format!("p:day:{i}"), cx - 18., cy - 18., 36., 36., 11., "");
            if chosen {
                ui.rect(cx - 17., cy - 17., 34., 34., 11., WHITE);
            }
            let fg = if chosen {
                INK
            } else if d.month() != day.month() {
                0xff696975
            } else if i % 7 >= 5 {
                0xffb8b8c2
            } else {
                WHITE
            };
            ui.center(
                x,
                cy - 17.,
                cw,
                34.,
                &d.day().to_string(),
                15.5,
                fg,
                if chosen || d == today { 600 } else { 400 },
            );
            for (j, &color) in colors.iter().take(n).enumerate() {
                ui.rect(
                    cx - (n as f32) * 3. + j as f32 * 6. + 1.,
                    cy + 19.,
                    4.,
                    4.,
                    2.,
                    color,
                );
            }
        }
        let color = COLORS[cal.color % COLORS.len()];
        ui.rect(12., 389., 390., 41., 14., RAISED);
        ui.button("p:color", 14., 393., 32., 32., 13., "Цвет дела");
        ui.rect(24., 404., 11., 11., 6., color);
        ui.field(
            "p:task",
            48.,
            391.,
            281.,
            37.,
            &cal.draft,
            "Стоматолог завтра 15:00",
            false,
        );
        icon(
            ui,
            "p:alarm",
            331.,
            393.,
            G_BELL,
            if cal.alarm { WHITE } else { DIM },
            if cal.alarm {
                "Напоминать в указанное время"
            } else {
                "Включить напоминание"
            },
        );
        ui.rect(365., 395., 29., 29., 15., color);
        ui.button("p:add", 363., 393., 33., 33., 16., "Сохранить · Enter");
        ui.icon(
            365.,
            395.,
            29.,
            29.,
            if cal.editing.is_some() {
                G_CHECK
            } else {
                G_PLUS
            },
            15.,
            INK,
        );

        let ids = self.day_items();
        let left = ids.iter().filter(|&&i| !self.state.todos[i].done).count();
        let header = date_text(day, DateStyle::Heading);
        let summary = if cal.editing.is_some() {
            "Редактирование дела".into()
        } else if let Ok((_, Some(at), when)) = timed_task(&cal.draft, day, today, false) {
            format!(
                "{}{} · {}",
                pick("Добавить на ", "Add for ", "添加至 "),
                when.format(date_pattern()),
                at.format("%H:%M")
            )
        } else if ids.is_empty() {
            if day == today {
                "Сегодня".into()
            } else {
                full_date(day)
            }
        } else if left == 0 {
            "Всё выполнено".into()
        } else {
            let total = ids.len();
            pick(
                format!("Осталось {left} из {total}"),
                format!("{left} of {total} remaining"),
                format!("剩余 {left} 项，共 {total} 项"),
            )
        };
        ui.text(
            430.,
            2.,
            224.,
            29.,
            &header,
            if header.chars().count() > 23 {
                16.
            } else {
                18.
            },
            WHITE,
            600,
        );
        ui.text(430., 31., 220., 22., &summary, 12.5, GREY, 400);
        if cal.editing.is_some() {
            icon(ui, "p:cancel", 652., 3., G_X, WHITE, "Отменить правку");
        } else if cal.undo.is_some() {
            icon(
                ui,
                "p:undo",
                652.,
                3.,
                "\u{e7a7}",
                WHITE,
                "Вернуть удалённое дело",
            );
        }
        icon(ui, "p:close", 686., 3., G_FOLD, WHITE, "Свернуть");
        if ids.is_empty() {
            empty(
                ui,
                Rect::new(426., 60., 294., 333.),
                G_CAL,
                "День свободен",
                "Добавьте дело и укажите время,\nчтобы получить напоминание.",
            );
            ui.hit("p:newtask", 426., 60., 294., 333., "Добавить дело");
        } else {
            let h = (ids.len().min(6) as f32) * 52. + 16.;
            ui.rect(426., 60., 294., h, 18., CARD);
            ui.hit("p:todos", 426., 60., 294., h, "");
            for (k, &i) in ids.iter().skip(cal.scroll).take(6).enumerate() {
                let t = &self.state.todos[i];
                let y = 68. + k as f32 * 52.;
                let c = if t.done {
                    GREEN
                } else {
                    COLORS[t.color % COLORS.len()]
                };
                let fg = if t.done { DIM } else { WHITE };
                if k != 0 {
                    ui.line(439., y, 708., y, 1., 0xff2e2e37);
                }
                ui.button(
                    &format!("p:done:{i}"),
                    434.,
                    y + 7.,
                    34.,
                    38.,
                    12.,
                    if t.done {
                        "Вернуть в работу"
                    } else {
                        "Завершить дело"
                    },
                );
                ui.rect(441.5, y + 16.5, 19., 19., 9.5, c);
                if t.done {
                    ui.icon(441.5, y + 16.5, 19., 19., G_CHECK, 11., INK);
                } else {
                    ui.rect(443.3, y + 18.3, 15.4, 15.4, 8., CARD);
                }
                let w = if t.time.is_some() { 162. } else { 209. };
                ui.raw_button(
                    &format!("p:edit-task:{i}"),
                    468.,
                    y + 3.,
                    w,
                    46.,
                    9.,
                    &t.title,
                );
                let body = t.title.trim();
                let limit = if t.time.is_some() { 21 } else { 28 };
                let mut at = line_end(body, limit);
                if at < body.len() {
                    if let Some(space) = body[..at].rfind(' ').filter(|&p| p > at / 4) {
                        at = space;
                    }
                    ui.raw_text(472., y + 5., w - 5., 21., &body[..at], 13., fg, 600);
                    ui.raw_text(
                        472.,
                        y + 25.,
                        w - 5.,
                        21.,
                        body[at..].trim_start(),
                        13.,
                        fg,
                        600,
                    );
                } else {
                    ui.raw_text(472., y, w - 5., 52., body, 13.7, fg, 600);
                }
                if t.done {
                    ui.line(
                        472.,
                        y + 26.,
                        472. + (body.chars().map(columns).sum::<usize>() as f32 * 7.).min(w - 5.),
                        y + 26.,
                        1.,
                        DIM,
                    );
                }
                if let Some(at) = t.time {
                    let bell = t.remind && !t.done && day.and_time(at) > now.naive_local();
                    ui.button(
                        &format!("p:time-task:{i}"),
                        632.,
                        y + 3.,
                        46.,
                        46.,
                        9.,
                        if bell {
                            "Отменить напоминание"
                        } else {
                            "Изменить напоминание"
                        },
                    );
                    ui.center(
                        632.,
                        y + if bell { 5. } else { 14. },
                        46.,
                        23.,
                        &at.format("%H:%M").to_string(),
                        12.,
                        fg,
                        600,
                    );
                    if bell {
                        ui.icon(632., y + 26., 46., 17., G_BELL, 12., AMBER);
                    }
                }
                icon(
                    ui,
                    &format!("p:delete-task:{i}"),
                    680.,
                    y + 10.,
                    G_DELETE,
                    GREY,
                    "Удалить дело",
                );
            }
            if ids.len() > 6 {
                scrollbar(ui, 716., 76., 294., cal.scroll, ids.len(), 6);
            }
        }
        icon(ui, "p:clock", 429., 407., G_TIMER, AMBER, "Часы и таймер");
        let label = if ids.is_empty() {
            "Таймер".into()
        } else {
            format!(
                "{} · {}",
                pick("Дел на день", "Tasks", "当天任务"),
                ids.len()
            )
        };
        ui.text(468., 403., 133., 39., &label, 13., GREY, 600);
        ui.hit("p:clock", 462., 403., 135., 39., "Часы и таймер");
        icon(ui, "p:notes", 609., 407., G_EDIT, YELLOW, "Заметки");
        icon(ui, "p:calc", 647., 407., G_CALC, WHITE, "Калькулятор");
        icon(ui, "p:newtask", 685., 407., G_PLUS, WHITE, "Добавить дело");
    }
    fn reset_task(&mut self) {
        self.calendar.editing = None;
        self.calendar.draft.clear();
        self.calendar.color = self.state.todos.len() % COLORS.len();
        self.calendar.alarm = true;
    }
    fn edit_task(&mut self, i: usize, out: &mut Vec<Cmd>) {
        if let Some(t) = self.state.todos.get(i) {
            self.calendar.editing = Some(i);
            self.calendar.draft = match t.time {
                // The first complete time token is the alarm. Do not let a
                // second time in a range silently replace it on the next save.
                Some(tm) if t.title.split_whitespace().any(|s| time_token(s).is_some()) => {
                    format!("{} {}", tm.format("%H:%M"), t.title)
                }
                Some(tm) => format!("{} {}", t.title, tm.format("%H:%M")),
                None => t.title.clone(),
            };
            self.calendar.color = t.color % COLORS.len();
            self.calendar.alarm = t.time.is_none() || t.remind;
            out.extend([focus("p:task"), Cmd::Caret(self.calendar.draft.len())]);
        }
    }
    fn submit_task(&mut self, out: &mut Vec<Cmd>) {
        out.push(focus("p:task"));
        let now = Local::now();
        let cal = &self.calendar;
        let (title, time, day) =
            match timed_task(&cal.draft, cal.day, now.date_naive(), cal.editing.is_some()) {
                Ok(t) => t,
                Err(e) => {
                    out.push(Cmd::Toast(e.into()));
                    return;
                }
            };
        let remind = cal.alarm && time.is_some_and(|at| day.and_time(at) > now.naive_local());
        let index = cal.editing.unwrap_or(self.state.todos.len());
        let prev = self.state.todos.get(index);
        let task = Todo {
            day,
            title,
            time,
            color: cal.color,
            done: prev.is_some_and(|t| t.done),
            remind,
            announced: false,
            extra: prev.map(|t| t.extra.clone()).unwrap_or_default(),
        };
        if let Some(t) = self.state.todos.get_mut(index) {
            *t = task;
        } else {
            self.state.todos.push(task);
        }
        self.calendar.day = day;
        self.reset_task();
        self.calendar.scroll = self
            .day_items()
            .iter()
            .position(|&i| i == index)
            .unwrap_or(0)
            .saturating_sub(5);
        self.storage.dirty();
    }
    fn calendar_event(&mut self, e: &Event, out: &mut Vec<Cmd>) {
        let id = e.id.as_str();
        let mut selected = None;
        match &e.kind {
            Kind::Change(s) if id == "p:task" => self.calendar.draft = s.clone(),
            Kind::Key(13, _, _) if id == "p:task" => self.submit_task(out),
            Kind::Key(27, _, _) => self.reset_task(),
            Kind::Wheel(n) => {
                if id == "p:month"
                    || id.starts_with("p:day:")
                    || matches!(id, "p:today" | "p:prev" | "p:next")
                {
                    selected = Some(shift_month(self.calendar.day, -n.signum()));
                } else {
                    self.calendar.scroll =
                        clip_scroll(self.calendar.scroll, *n, self.day_items().len(), 6);
                }
            }
            Kind::Click => match id {
                "p:prev" => selected = Some(shift_month(self.calendar.day, -1)),
                "p:next" => selected = Some(shift_month(self.calendar.day, 1)),
                "p:today" => selected = Some(today()),
                "p:newtask" => {
                    if self.calendar.editing.is_some() {
                        self.reset_task();
                    }
                    out.extend([focus("p:task"), Cmd::Caret(self.calendar.draft.len())]);
                }
                "p:cancel" => {
                    self.reset_task();
                    out.push(focus("p:task"));
                }
                "p:color" => {
                    self.calendar.color = (self.calendar.color + 1) % COLORS.len();
                    out.push(focus("p:task"));
                }
                "p:alarm" => {
                    self.calendar.alarm = !self.calendar.alarm;
                    out.push(focus("p:task"));
                }
                "p:add" => self.submit_task(out),
                "p:undo" => {
                    if let Some(item) = self.calendar.undo.take() {
                        selected = Some(item.day);
                        self.state.todos.push(item);
                        self.storage.dirty();
                    }
                }
                _ => {
                    if let Some(i) = number(id, "p:day:").filter(|&i| i < 42) {
                        selected = Some(adjust_day(self.first_cell(), i as i64));
                    }
                    if let Some(i) = number(id, "p:done:")
                        && let Some(t) = self.state.todos.get_mut(i)
                    {
                        t.done = !t.done;
                        self.storage.dirty();
                    }
                    if let Some(i) = number(id, "p:edit-task:") {
                        self.edit_task(i, out);
                    }
                    if let Some(i) = number(id, "p:time-task:")
                        && let Some(t) = self.state.todos.get_mut(i)
                    {
                        if !t.done
                            && t.time
                                .is_some_and(|at| t.day.and_time(at) > Local::now().naive_local())
                        {
                            t.remind = !t.remind;
                            if self.calendar.editing == Some(i) {
                                self.calendar.alarm = t.remind;
                            }
                            t.announced = false;
                            self.storage.dirty();
                        } else {
                            self.edit_task(i, out);
                        }
                    }
                    if let Some(i) =
                        number(id, "p:delete-task:").filter(|&i| i < self.state.todos.len())
                    {
                        if self.calendar.editing == Some(i) {
                            self.reset_task();
                            out.push(focus("p:task"));
                        } else if let Some(j) = self.calendar.editing.filter(|&j| j > i) {
                            self.calendar.editing = Some(j - 1);
                        }
                        self.calendar.undo = Some(self.state.todos.remove(i));
                        self.calendar.scroll = self
                            .calendar
                            .scroll
                            .min(self.day_items().len().saturating_sub(6));
                        self.storage.dirty();
                    }
                }
            },
            _ => {}
        }
        if let Some(day) = selected.filter(|d| (2..=9998).contains(&d.year())) {
            self.calendar.day = day;
            self.calendar.scroll = 0;
            out.push(focus("p:task"));
        }
    }
}
fn scrollbar(ui: &mut Ui, x: f32, y: f32, h: f32, offset: usize, len: usize, visible: usize) {
    if len <= visible {
        return;
    }
    let thumb = (h * visible as f32 / len as f32).max(15.);
    let top = y + (h - thumb) * offset.min(len - visible) as f32 / (len - visible) as f32;
    ui.rect(x, top, 2.4, thumb, 1.2, 0x679999aa);
}

fn memotime(updated: &str) -> String {
    if let Ok(then) = DateTime::parse_from_rfc3339(updated) {
        let t = then.with_timezone(&Local);
        t.format(if t.date_naive() == today() {
            "%H:%M"
        } else {
            date_pattern()
        })
        .to_string()
    } else {
        updated.get(11..16).unwrap_or("").into()
    }
}
fn byte_floor(s: &str, n: usize) -> usize {
    let mut i = n.min(s.len());
    while i != 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}
impl Planner {
    fn memo(&self) -> Option<&Memo> {
        self.notes.active.and_then(|i| self.state.notes.get(i))
    }
    fn matches(&self) -> Vec<usize> {
        let q = self.notes.query.trim().to_lowercase();
        let mut ids = self
            .state
            .notes
            .iter()
            .enumerate()
            .filter(|(_, n)| {
                let keep = match &self.notes.group {
                    Group::All => !n.deleted,
                    Group::Trash => n.deleted,
                    Group::Star => !n.deleted && n.star,
                    Group::Folder(f) => !n.deleted && n.folder == *f,
                };
                keep && (q.is_empty() || n.body.to_lowercase().contains(&q))
            })
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        ids.sort_by(|&a, &b| {
            self.state.notes[b]
                .updated
                .cmp(&self.state.notes[a].updated)
                .then(b.cmp(&a))
        });
        ids
    }
    fn note_editable(&self) -> bool {
        !self.storage.readonly
            && self.notes.group != Group::Trash
            && (self.notes.active.is_some() || self.notes.query.trim().is_empty())
    }
    fn grouped_name(&self) -> &str {
        self.memo()
            .map(|n| n.folder.as_str())
            .unwrap_or_else(|| match &self.notes.group {
                Group::Folder(f) => f,
                _ => "",
            })
    }
    fn draw_notes(&self, ui: &mut Ui) {
        let n = &self.notes;
        let active = self.memo();
        let trash = n.group == Group::Trash;
        icon(
            ui,
            "p:back-calendar",
            0.,
            5.,
            "\u{e76b}",
            WHITE,
            "Календарь",
        );
        ui.text(33., 0., 114., 42., "Заметки", 17., WHITE, 600);
        ui.hit("p:groups", 0., 42., 148., 330., "");
        let all = self.state.notes.iter().filter(|m| !m.deleted).count();
        let starred = self
            .state
            .notes
            .iter()
            .filter(|m| !m.deleted && m.star)
            .count();
        for (i, (id, name, glyph, color, count, selected)) in [
            (
                "p:all",
                "Все заметки",
                G_EDIT,
                YELLOW,
                all,
                n.group == Group::All,
            ),
            (
                "p:starred",
                "Избранное",
                G_STAR,
                0xffff9d71,
                starred,
                n.group == Group::Star,
            ),
            (
                "p:trash",
                "Корзина",
                G_DELETE,
                GREY,
                self.state.notes.len() - all,
                trash,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 44. + 40. * i as f32;
            if selected {
                ui.rect(0., y, 148., 36., 12., RAISED);
            }
            ui.button(id, 0., y, 148., 36., 12., name);
            ui.icon(0., y, 31., 36., glyph, 15., color);
            ui.text(
                31.,
                y,
                91.,
                36.,
                name,
                13.,
                WHITE,
                if selected { 600 } else { 400 },
            );
            ui.center(122., y, 26., 36., &count.to_string(), 12., GREY, 400);
        }
        let folders = &self.state.folders;
        if !folders.is_empty() {
            ui.text(9., 169., 136., 24., "Папки", 12., DIM, 600);
        }
        for (r, (i, name)) in folders
            .iter()
            .enumerate()
            .skip(n.groups_scroll)
            .take(4)
            .enumerate()
        {
            let y = 198. + 40. * r as f32;
            let selected = matches!(&n.group,Group::Folder(f) if f==name);
            let count = self
                .state
                .notes
                .iter()
                .filter(|m| !m.deleted && m.folder == *name)
                .count();
            if selected {
                ui.rect(0., y, 148., 36., 12., RAISED);
            }
            ui.raw_button(&format!("p:folder:{i}"), 0., y, 148., 36., 12., name);
            ui.icon(0., y, 31., 36., G_FOLDER, 15., COLORS[i % COLORS.len()]);
            ui.raw_text(
                31.,
                y,
                91.,
                36.,
                name,
                13.,
                WHITE,
                if selected { 600 } else { 400 },
            );
            if count != 0 {
                ui.center(122., y, 24., 36., &count.to_string(), 12., GREY, 400);
            } else {
                ui.button(
                    &format!("p:rm-folder:{i}"),
                    121.,
                    y + 5.,
                    24.,
                    26.,
                    9.,
                    "Убрать пустую папку",
                );
                ui.icon(121., y + 5., 24., 26., G_X, 11., GREY);
            }
        }
        scrollbar(ui, 146., 198., 156., n.groups_scroll, folders.len(), 4);
        if let Some(value) = &n.folder {
            ui.rect(0., 379., 148., 36., 12., RAISED);
            ui.field("p:add-folder", 7., 381., 85., 32., value, "Папка", false);
            ui.button("p:make-folder", 94., 382., 26., 30., 9., "Создать папку");
            ui.icon(94., 382., 26., 30., G_CHECK, 12., YELLOW);
            ui.button("p:stop-folder", 121., 382., 25., 30., 9., "Отмена");
            ui.icon(121., 382., 25., 30., G_X, 11., GREY);
        } else {
            ui.button("p:new-folder", 0., 379., 148., 36., 12., "Создать папку");
            ui.icon(0., 379., 30., 36., G_PLUS, 13., GREY);
            ui.text(30., 379., 113., 36., "Новая папка", 13., GREY, 400);
        }
        for (j, (id, g, t)) in [
            ("p:calendar", G_CAL, "Календарь"),
            ("p:clock", G_TIMER, "Таймер"),
            ("p:calc", G_CALC, "Калькулятор"),
            ("p:find", G_FIND, "Поиск · Ctrl+F"),
        ]
        .into_iter()
        .enumerate()
        {
            icon(ui, id, 1. + 34. * j as f32, 421., g, GREY, t);
        }
        ui.rect(158., 3., 166., 36., 16., CARD);
        ui.icon(158., 3., 34., 36., G_FIND, 13., GREY);
        ui.field(
            "p:search",
            191.,
            5.,
            125.,
            32.,
            &n.query,
            "Найти заметку",
            false,
        );
        ui.rect(333., 3., 36., 36., 18., YELLOW);
        ui.button("p:new", 332., 3., 37., 36., 18., "Новая заметка · Ctrl+N");
        ui.icon(333., 3., 36., 36., G_PLUS, 15., INK);
        ui.hit("p:note-list", 158., 50., 211., 406., "");
        let ids = self.matches();
        if ids.is_empty() {
            let empty = if !n.query.trim().is_empty() {
                "Ничего не найдено"
            } else {
                match n.group {
                    Group::All => "Пока нет заметок",
                    Group::Star => "Нет избранных",
                    Group::Trash => "Корзина пуста",
                    Group::Folder(_) => "Папка пуста",
                }
            };
            ui.text(168., 58., 194., 24., empty, 13., GREY, 400);
        }
        for (r, &i) in ids.iter().skip(n.scroll).take(6).enumerate() {
            let memo = &self.state.notes[i];
            let y = 50. + 68. * r as f32;
            let selected = Some(i) == n.active;
            if selected {
                ui.rect(158., y, 211., 65., 13., RAISED);
            }
            let mut lines = memo.body.lines().map(str::trim).filter(|s| !s.is_empty());
            let title = lines.next().unwrap_or_else(|| tr("Без названия"));
            let body = lines.next().unwrap_or(if memo.folder.is_empty() {
                tr("Заметка")
            } else {
                &memo.folder
            });
            ui.raw_button(
                &format!("p:note:{i}"),
                158.,
                y,
                211.,
                65.,
                13.,
                &short(title, 80),
            );
            ui.raw_text(
                168.,
                y + 10.,
                140.,
                24.,
                &short(title, 44),
                13.5,
                WHITE,
                600,
            );
            ui.center(
                316.,
                y + 10.,
                45.,
                24.,
                &memotime(&memo.updated),
                11.5,
                GREY,
                400,
            );
            ui.raw_text(168., y + 34., 191., 21., &short(body, 72), 12., GREY, 400);
        }
        scrollbar(ui, 366., 53., 398., n.scroll, ids.len(), 6);
        ui.rect(379., 0., 373., 456., 19., CARD);
        let book = self.grouped_name();
        let menu_name = if book.is_empty() {
            tr("Без папки")
        } else {
            book
        };
        if !trash {
            ui.button("p:move", 393., 14., 249., 33., 10., "Переместить в папку");
        }
        ui.icon(393., 14., 23., 33., G_FOLDER, 14., YELLOW);
        ui.raw_text(416., 14., 219., 33., menu_name, 13., GREY, 400);
        if let Some(m) = active {
            if !trash {
                icon(
                    ui,
                    "p:star",
                    642.,
                    14.,
                    if m.star { G_STAR_FILL } else { G_STAR },
                    if m.star { YELLOW } else { GREY },
                    if m.star {
                        "Убрать из избранного"
                    } else {
                        "В избранное"
                    },
                );
            }
            icon(ui, "p:copy", 674., 14., G_COPY, GREY, "Скопировать заметку");
        }
        icon(ui, "p:close", 706., 14., G_FOLD, GREY, "Свернуть");
        let body = active.map_or("", |m| m.body.as_str());
        if self.note_editable() && !n.popup {
            ui.field(
                "p:edit",
                395.,
                59.,
                341.,
                336.,
                body,
                "Начните писать…",
                true,
            );
        } else if body.is_empty() {
            let hint = if trash {
                "Выберите удалённую заметку"
            } else if self.storage.readonly {
                "Ошибка чтения ежедневника"
            } else {
                "Измените запрос или создайте заметку"
            };
            ui.text(395., 59., 341., 27., hint, 14., GREY, 400);
        } else {
            let mut y = 59.;
            for text in body.lines() {
                if y >= 378. {
                    break;
                }
                let mut tail = text;
                loop {
                    let end = line_end(tail, 36);
                    ui.raw_text(395., y, 341., 23., &tail[..end], 15., WHITE, 400);
                    y += 23.;
                    if y >= 378. || end == tail.len() {
                        break;
                    }
                    tail = &tail[end..];
                }
            }
        }
        if self.note_editable() {
            icon(
                ui,
                "p:check",
                394.,
                408.,
                "\u{e8fd}",
                WHITE,
                "Вставить или отметить пункт · Ctrl+L",
            );
        }
        ui.text(
            433.,
            407.,
            175.,
            35.,
            if n.confirm {
                "Удалить навсегда?"
            } else {
                self.storage.status()
            },
            12.,
            GREY,
            400,
        );
        if active.is_some() {
            if trash {
                chip(
                    ui,
                    "p:restore",
                    Rect::new(610., 409., 94., 31.),
                    "Вернуть",
                    RAISED,
                    WHITE,
                );
            }
            icon(
                ui,
                "p:remove",
                705.,
                408.,
                if n.confirm { G_CHECK } else { G_DELETE },
                if trash { 0xffff8787 } else { GREY },
                if trash {
                    "Удалить навсегда"
                } else {
                    "Переместить в корзину"
                },
            );
        }
        if n.popup {
            ui.hit("p:dismiss", 379., 0., 373., 456., "");
            let h = ((folders.len() + 1).min(8) as f32) * 33. + 20.;
            ui.rect(389., 48., 208., h, 14., 0xff393942);
            ui.hit("p:move-list", 389., 48., 208., h, "");
            for (r, i) in (0..=folders.len()).skip(n.popup_scroll).take(8).enumerate() {
                let name = if i == 0 {
                    tr("Без папки")
                } else {
                    &folders[i - 1]
                };
                let y = 58. + r as f32 * 33.;
                ui.raw_button(&format!("p:to:{i}"), 394., y, 195., 33., 9., name);
                ui.raw_text(400., y, 183., 33., name, 13., WHITE, 600);
            }
            scrollbar(ui, 592., 59., h - 22., n.popup_scroll, folders.len() + 1, 8);
        }
    }

    fn set_note(&mut self, active: Option<usize>) {
        self.notes.active = active;
        self.notes.popup = false;
        self.notes.confirm = false;
        self.notes.caret = self.memo().map_or(0, |m| m.body.len());
    }
    fn first_note(&mut self) {
        self.notes.scroll = 0;
        self.set_note(self.matches().first().copied());
    }
    fn group(&mut self, group: Group) {
        self.notes.group = group;
        self.notes.query.clear();
        self.notes.folder = None;
        self.first_note();
    }
    fn new_note(&mut self, out: &mut Vec<Cmd>) {
        if self.notes.group == Group::Trash {
            self.notes.group = Group::All;
        }
        self.notes.query.clear();
        self.notes.folder = None;
        self.notes.scroll = 0;
        self.set_note(None);
        out.extend([focus("p:edit"), Cmd::Caret(0)]);
    }
    fn set_body(&mut self, text: &str) {
        if !self.note_editable() {
            return;
        }
        if self.notes.active.is_none() {
            if text.is_empty() {
                return;
            }
            let n = Memo {
                folder: self.grouped_name().into(),
                star: self.notes.group == Group::Star,
                ..Memo::default()
            };
            self.notes.active = Some(self.state.notes.len());
            self.state.notes.push(n);
        }
        if let Some(n) = self.notes.active.and_then(|i| self.state.notes.get_mut(i)) {
            if text == n.body {
                return;
            }
            let suffix = n
                .body
                .bytes()
                .rev()
                .zip(text.bytes().rev())
                .take_while(|(a, b)| a == b)
                .count();
            self.notes.caret = byte_floor(text, text.len().saturating_sub(suffix));
            n.body = text.into();
            n.updated = Local::now().to_rfc3339_opts(SecondsFormat::Millis, false);
            self.notes.scroll = 0;
            self.storage.dirty();
        }
    }
    fn check(&mut self, out: &mut Vec<Cmd>) {
        if !self.note_editable() {
            return;
        }
        let old = self.memo().map_or("", |m| m.body.as_str());
        let (updated, caret) = crate::edit::toggle_check(old, self.notes.caret);
        self.set_body(&updated);
        self.notes.caret = caret;
        out.extend([focus("p:edit"), Cmd::Caret(self.notes.caret)]);
    }
    fn make_folder(&mut self, out: &mut Vec<Cmd>) {
        let name = self.notes.folder.as_deref().unwrap_or("").trim().to_owned();
        if name.is_empty() {
            return;
        }
        let current = self
            .state
            .folders
            .iter()
            .position(|f| f.to_lowercase() == name.to_lowercase());
        let n = if let Some(i) = current {
            i
        } else {
            self.state.folders.push(name);
            self.storage.dirty();
            self.state.folders.len() - 1
        };
        self.notes.groups_scroll = n.saturating_sub(3);
        self.group(Group::Folder(self.state.folders[n].clone()));
        out.extend([focus("p:edit"), Cmd::Caret(self.notes.caret)]);
    }
    fn notes_event(&mut self, e: &Event, out: &mut Vec<Cmd>) {
        let id = e.id.as_str();
        match &e.kind {
            Kind::Key(key, ctrl, _) => {
                if id == "p:edit" {
                    self.notes.caret = e.x.max(0.) as usize;
                }
                match (*key, *ctrl) {
                    (0x4e, true) => self.new_note(out),
                    (0x46, true) => out.push(focus("p:search")),
                    (0x4c, true) => self.check(out),
                    (0x53, true) => self.storage.flush(&self.state),
                    (13, false) if id == "p:add-folder" => self.make_folder(out),
                    (27, false) => {
                        self.notes.folder = None;
                        self.notes.confirm = false;
                        self.notes.popup = false;
                    }
                    _ => {}
                }
            }
            Kind::Change(value) => match id {
                "p:edit" => self.set_body(value),
                "p:search" => {
                    self.notes.query = value.clone();
                    self.first_note();
                }
                "p:add-folder" => self.notes.folder = Some(value.clone()),
                _ => {}
            },
            Kind::Wheel(delta) => {
                if self.notes.popup {
                    self.notes.popup_scroll = clip_scroll(
                        self.notes.popup_scroll,
                        *delta,
                        self.state.folders.len() + 1,
                        8,
                    );
                } else if id == "p:groups"
                    || id.starts_with("p:folder:")
                    || id.starts_with("p:rm-folder:")
                {
                    self.notes.groups_scroll = clip_scroll(
                        self.notes.groups_scroll,
                        *delta,
                        self.state.folders.len(),
                        4,
                    );
                } else if id != "p:edit" {
                    self.notes.scroll =
                        clip_scroll(self.notes.scroll, *delta, self.matches().len(), 6);
                }
            }
            Kind::Click => {
                let previous = self.notes.active;
                let previous_group = self.notes.group.clone();
                let previous_len = self.state.notes.len();
                if id != "p:remove" {
                    self.notes.confirm = false;
                }
                match id {
                    "p:all" => self.group(Group::All),
                    "p:starred" => self.group(Group::Star),
                    "p:trash" => self.group(Group::Trash),
                    "p:new" => self.new_note(out),
                    "p:check" => self.check(out),
                    "p:find" => out.push(focus("p:search")),
                    "p:new-folder" => {
                        self.notes.folder = Some(String::new());
                        out.push(focus("p:add-folder"));
                    }
                    "p:make-folder" => self.make_folder(out),
                    "p:stop-folder" => self.notes.folder = None,
                    "p:move" => {
                        if self.notes.active.is_none() {
                            self.notes.folder = Some(String::new());
                            out.push(focus("p:add-folder"));
                        } else {
                            self.notes.popup = true;
                            self.notes.popup_scroll = 0;
                        }
                    }
                    "p:dismiss" => self.notes.popup = false,
                    "p:copy" => {
                        if let Some(m) = self.memo() {
                            out.push(Cmd::Copy(m.body.clone()));
                        }
                    }
                    "p:remove" => {
                        if let Some(i) = self.notes.active.filter(|&i| i < self.state.notes.len()) {
                            if self.state.notes[i].deleted && !self.notes.confirm {
                                self.notes.confirm = true;
                            } else {
                                if self.state.notes[i].deleted {
                                    self.state.notes.remove(i);
                                } else {
                                    self.state.notes[i].deleted = true;
                                }
                                self.storage.dirty();
                                self.first_note();
                            }
                        }
                    }
                    "p:restore" | "p:star" => {
                        if let Some(m) = self.notes.active.and_then(|i| self.state.notes.get_mut(i))
                        {
                            if id == "p:restore" {
                                m.deleted = false;
                            } else {
                                m.star = !m.star;
                            }
                            self.storage.dirty();
                            if id == "p:restore" || (!m.star && self.notes.group == Group::Star) {
                                self.first_note();
                            }
                        }
                    }
                    _ => {
                        if let Some(i) =
                            number(id, "p:note:").filter(|&i| i < self.state.notes.len())
                        {
                            self.set_note(Some(i));
                            if self.note_editable() {
                                out.extend([focus("p:edit"), Cmd::Caret(self.notes.caret)]);
                            }
                        }
                        if let Some(name) =
                            number(id, "p:folder:").and_then(|i| self.state.folders.get(i))
                        {
                            self.group(Group::Folder(name.clone()));
                        }
                        if let Some(i) =
                            number(id, "p:rm-folder:").filter(|&i| i < self.state.folders.len())
                        {
                            let name = &self.state.folders[i];
                            if !self
                                .state
                                .notes
                                .iter()
                                .any(|m| !m.deleted && m.folder == *name)
                            {
                                let name = self.state.folders.remove(i);
                                for m in &mut self.state.notes {
                                    if m.folder == name {
                                        m.folder.clear();
                                    }
                                }
                                if matches!(&self.notes.group,Group::Folder(f) if *f==name) {
                                    self.group(Group::All);
                                }
                                self.notes.groups_scroll = self
                                    .notes
                                    .groups_scroll
                                    .min(self.state.folders.len().saturating_sub(4));
                                self.storage.dirty();
                            }
                        }
                        if let Some(i) =
                            number(id, "p:to:").filter(|&i| i <= self.state.folders.len())
                        {
                            let folder = if i == 0 {
                                String::new()
                            } else {
                                self.state.folders[i - 1].clone()
                            };
                            if let Some(n) = self
                                .notes
                                .active
                                .and_then(|idx| self.state.notes.get_mut(idx))
                            {
                                n.folder = folder.clone();
                                self.notes.popup = false;
                                self.storage.dirty();
                                if matches!(self.notes.group, Group::Folder(_)) {
                                    self.notes.group = if i == 0 {
                                        Group::All
                                    } else {
                                        Group::Folder(folder)
                                    };
                                    self.notes.scroll = 0;
                                }
                            }
                        }
                    }
                }
                // The editor field is shared by all notes. A group change, removal
                // or restore can replace its document without a direct note click.
                // Reset the editor before Ctrl+Z can replay a different note's undo.
                let changed = self.notes.active != previous
                    || self.notes.group != previous_group
                    || self.state.notes.len() != previous_len
                    || id == "p:stop-folder";
                if changed && !out.iter().any(|cmd| matches!(cmd, Cmd::Focus(_))) {
                    if self.note_editable() {
                        out.extend([focus("p:edit"), Cmd::Caret(self.notes.caret)]);
                    } else {
                        out.push(focus(""));
                    }
                }
            }
            _ => {}
        }
    }
}

fn parse_duration(input: &str) -> Option<u32> {
    let s = input.trim();
    if s.len() > 10 {
        return None;
    }
    let v = s
        .split(':')
        .map(|part| {
            if part.len() > 3 || part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
                None
            } else {
                part.parse::<u32>().ok()
            }
        })
        .collect::<Option<Vec<_>>>()?;
    let t = match v.as_slice() {
        [m] => m * 60,
        [m, s] if *s < 60 => m * 60 + s,
        [h, m, s] if *m < 60 && *s < 60 => h * 3600 + m * 60 + s,
        _ => return None,
    };
    (1..=TIME_LIMIT).contains(&t).then_some(t)
}
impl Planner {
    fn draw_clock(&self, ui: &mut Ui) {
        let now = Local::now();
        let today = now.date_naive();
        let hello = match now.hour() {
            0..5 => "Доброй ночи",
            5..12 => "Доброе утро",
            12..18 => "Добрый день",
            _ => "Добрый вечер",
        };
        let shortdate = date_text(today, DateStyle::Clock);
        ui.text(
            0.,
            0.,
            102.,
            55.,
            &now.format("%H:%M").to_string(),
            33.,
            WHITE,
            600,
        );
        ui.text(103., 5., 142., 23., hello, 13., WHITE, 600);
        ui.text(103., 28., 142., 21., &shortdate, 12., GREY, 400);
        for (i, (id, g, t)) in [
            ("p:calendar", G_CAL, "Календарь"),
            ("p:notes", G_EDIT, "Заметки"),
            ("p:calc", G_CALC, "Калькулятор"),
            ("p:close", G_FOLD, "Свернуть"),
        ]
        .into_iter()
        .enumerate()
        {
            icon(ui, id, 247. + i as f32 * 34., 11., g, WHITE, t);
        }
        let watch = self.clock.watch;
        let running = if watch {
            self.clock.start.is_some()
        } else {
            self.state.until_utc.is_some()
        };
        let color = if watch { BLUE } else { AMBER };
        ui.rect(0., 66., 382., 345., 21., CARD);
        chip(
            ui,
            "p:timer",
            Rect::new(14., 81., 123., 34.),
            "Таймер",
            if watch { 0 } else { RAISED },
            if watch { GREY } else { AMBER },
        );
        chip(
            ui,
            "p:watch",
            Rect::new(143., 81., 123., 34.),
            "Секундомер",
            if watch { RAISED } else { 0 },
            if watch { BLUE } else { GREY },
        );
        icon(
            ui,
            "p:chime",
            335.,
            82.,
            G_BELL,
            if self.state.chime { AMBER } else { DIM },
            if self.state.chime {
                "Выключить звук таймера и напоминаний"
            } else {
                "Включить звук таймера и напоминаний"
            },
        );
        if !self.state.chime {
            ui.line(344., 91., 358., 105., 1.4, DIM);
        }
        let time = self.clock.elapsed();
        let seconds = self.remaining();
        let progress = if watch {
            (time.as_secs_f64() % 60. / 60.) as f32
        } else {
            seconds as f32 / self.state.duration as f32
        };
        ui.arc(191., 212.5, 82.5, -90., 359.99, 9., 0xff37373f);
        if progress > 0. {
            ui.arc(191., 212.5, 82.5, -90., progress * 359.99, 9., color);
        }
        let state = if self.clock.edit.is_some() {
            "Длительность"
        } else if watch {
            if running {
                pick("Идёт отсчёт", "Running", "正在计时")
            } else if time.is_zero() {
                "Секундомер"
            } else {
                pick("Пауза", "Paused", "已暂停")
            }
        } else if running {
            "Осталось"
        } else if seconds == 0 {
            "Время вышло"
        } else if seconds != self.state.duration {
            pick("Пауза", "Paused", "已暂停")
        } else {
            "Таймер"
        };
        ui.center(116., 166., 150., 23., state, 12.5, GREY, 600);
        let detail = if let Some(value) = &self.clock.edit {
            ui.rect(123., 190., 136., 44., 12., RAISED);
            ui.field("p:time", 132., 192., 119., 40., value, "мм:сс", false);
            "чч:мм:сс или мм:сс".into()
        } else if watch {
            ui.center(
                115.,
                189.,
                152.,
                45.,
                &elapsed(time),
                if time.as_secs() >= 3600 { 21. } else { 27. },
                WHITE,
                600,
            );
            if self.clock.count == 0 {
                "мин : сек, сотые".into()
            } else {
                lap_label(self.clock.count + 1)
            }
        } else {
            if !running {
                ui.button("p:duration", 120., 189., 142., 66., 15., "Задать время");
            }
            ui.center(
                115.,
                189.,
                152.,
                45.,
                &duration(seconds),
                if seconds >= 3600 { 26. } else { 35. },
                WHITE,
                600,
            );
            if running {
                format!(
                    "{} {}",
                    pick("из", "of", "总计"),
                    duration(self.state.duration)
                )
            } else {
                "Изменить время".into()
            }
        };
        ui.center(116., 234., 150., 24., &detail, 12., GREY, 400);
        let paused = if watch {
            !time.is_zero()
        } else {
            seconds != 0 && seconds < self.state.duration
        };
        let label = if running {
            "Пауза"
        } else if paused {
            "Продолжить"
        } else {
            "Старт"
        };
        chip(
            ui,
            "p:reset",
            Rect::new(14., 308., 100., 38.),
            "Сброс",
            RAISED,
            WHITE,
        );
        chip(
            ui,
            "p:start",
            Rect::new(122., 308., 138., 38.),
            label,
            color,
            INK,
        );
        chip(
            ui,
            "p:extra",
            Rect::new(268., 308., 100., 38.),
            if watch { "Круг" } else { "+1 мин" },
            RAISED,
            if watch && !running { DIM } else { WHITE },
        );
        if watch {
            if self.clock.count == 0 {
                ui.center(
                    14.,
                    356.,
                    354.,
                    40.,
                    "Для отсечки нажмите «Круг»",
                    13.,
                    GREY,
                    400,
                );
            } else {
                ui.text(
                    14.,
                    356.,
                    117.,
                    40.,
                    &lap_label(self.clock.count),
                    13.,
                    GREY,
                    600,
                );
                ui.center(
                    132.,
                    356.,
                    118.,
                    40.,
                    &elapsed(self.clock.lap),
                    14.,
                    BLUE,
                    600,
                );
                ui.center(
                    250.,
                    356.,
                    118.,
                    40.,
                    &elapsed(self.clock.last),
                    13.,
                    GREY,
                    400,
                );
            }
        } else if let Some(end) = self.state.until_utc {
            let end = end.with_timezone(&Local);
            let d = end.date_naive();
            let date = if d == today {
                tr("Сегодня").into()
            } else if d == adjust_day(today, 1) {
                tr("Завтра").into()
            } else {
                date_text(d, DateStyle::MonthDay)
            };
            let text = format!(
                "{date}{}{}  ·  {}",
                pick(" в ", " at ", " "),
                end.format("%H:%M:%S"),
                tr(if self.state.chime && !self.workspace_muted {
                    "Со звуком"
                } else {
                    "Без звука"
                })
            );
            ui.center(14., 356., 354., 40., &text, 13., GREY, 400);
        } else {
            for (i, mins) in [1, 5, 15, 25, 45].into_iter().enumerate() {
                let selected = self.state.duration == mins * 60;
                chip(
                    ui,
                    &format!("p:set:{mins}"),
                    Rect::new(16. + i as f32 * 70.8, 360., 66.8, 31.),
                    &format!("{mins} {}", pick("мин", "min", "分钟")),
                    if selected { 0xff3a3025 } else { 0 },
                    if selected { AMBER } else { GREY },
                );
            }
        }
        ui.rect(0., 421., 382., 61., 17., CARD);
        let monday = adjust_day(today, -(today.weekday().num_days_from_monday() as i64));
        for (i, label) in weekdays().iter().enumerate() {
            let day = adjust_day(monday, i as i64);
            let selected = day == today;
            let x = 10. + i as f32 * (372. / 7.);
            if selected {
                ui.rect(x, 427., 43., 48., 12., WHITE);
            }
            ui.button(
                &format!("p:week:{i}"),
                x,
                427.,
                43.,
                48.,
                12.,
                "Открыть календарь",
            );
            ui.center(
                x,
                429.,
                43.,
                17.,
                label,
                11.,
                if selected { INK } else { GREY },
                400,
            );
            ui.center(
                x,
                446.,
                43.,
                21.,
                &day.day().to_string(),
                14.,
                if selected { INK } else { WHITE },
                600,
            );
            if self.state.todos.iter().any(|t| t.day == day && !t.done) {
                ui.rect(
                    x + 19.5,
                    468.,
                    4.,
                    4.,
                    2.,
                    if selected { INK } else { ui.accent },
                );
            }
        }
    }
    fn commit_time(&mut self, out: &mut Vec<Cmd>) -> bool {
        if let Some(value) = &self.clock.edit {
            if let Some(sec) = parse_duration(value) {
                self.state.duration = sec;
                self.state.remaining = sec;
                self.storage.dirty();
                self.clock.edit = None;
            } else {
                out.extend([
                    Cmd::Toast("Задайте время от 00:01 до 99:59:59".into()),
                    focus("p:time"),
                ]);
                return false;
            }
        }
        true
    }
    fn start_pause(&mut self, out: &mut Vec<Cmd>) {
        if !self.commit_time(out) {
            return;
        }
        if self.clock.watch {
            if let Some(start) = self.clock.start.take() {
                self.clock.elapsed += start.elapsed();
            } else {
                self.clock.start = Some(Instant::now());
            }
        } else {
            if self.state.until_utc.is_some() {
                self.state.remaining = self.remaining();
                self.state.until_utc = None;
            } else {
                if self.state.remaining == 0 {
                    self.state.remaining = self.state.duration;
                }
                self.state.until_utc =
                    Some(Utc::now() + chrono::Duration::seconds(self.state.remaining.into()));
            }
            self.storage.dirty();
        }
    }
    fn clock_event(&mut self, e: &Event, out: &mut Vec<Cmd>) {
        let editing = self.clock.edit.is_some();
        let id = e.id.as_str();
        match &e.kind {
            Kind::Key(32, false, _) if self.clock.edit.is_none() => self.start_pause(out),
            Kind::Key(13, false, _) if self.clock.edit.is_some() => {
                self.commit_time(out);
            }
            Kind::Key(27, false, _) => self.clock.edit = None,
            Kind::Change(text) if id == "p:time" => self.clock.edit = Some(text.clone()),
            Kind::Click => match id {
                "p:timer" | "p:watch" => {
                    self.clock.watch = id == "p:watch";
                    self.clock.edit = None;
                }
                "p:chime" => {
                    self.state.chime = !self.state.chime;
                    self.storage.dirty();
                }
                "p:duration" if self.state.until_utc.is_none() && !self.clock.watch => {
                    let value = duration(if self.state.remaining == 0 {
                        self.state.duration
                    } else {
                        self.state.remaining
                    });
                    out.extend([focus("p:time"), Cmd::Caret(value.len())]);
                    self.clock.edit = Some(value);
                }
                "p:start" => self.start_pause(out),
                "p:reset" => {
                    self.clock.edit = None;
                    if self.clock.watch {
                        self.clock = Clock {
                            watch: true,
                            ..Clock::default()
                        };
                    } else {
                        self.state.until_utc = None;
                        self.state.remaining = self.state.duration;
                        self.storage.dirty();
                    }
                }
                "p:extra" => {
                    if self.clock.watch {
                        if self.clock.start.is_some() {
                            let now = self.clock.elapsed();
                            self.clock.count += 1;
                            self.clock.lap = now - self.clock.last;
                            self.clock.last = now;
                        }
                    } else if self.commit_time(out) && self.state.duration <= TIME_LIMIT - 60 {
                        self.state.duration += 60;
                        if let Some(end) = self.state.until_utc {
                            self.state.until_utc =
                                end.checked_add_signed(chrono::Duration::minutes(1));
                        } else {
                            self.state.remaining += 60;
                        }
                        self.storage.dirty();
                    }
                }
                _ => {
                    if let Some(n) = number(id, "p:set:").filter(|n| [1, 5, 15, 25, 45].contains(n))
                        && self.state.until_utc.is_none()
                    {
                        self.clock.edit = None;
                        self.state.duration = n as u32 * 60;
                        self.state.remaining = self.state.duration;
                        self.storage.dirty();
                    }
                    if let Some(n) = number(id, "p:week:").filter(|&n| n < 7) {
                        let d = today();
                        self.calendar.target = Some(adjust_day(
                            d,
                            n as i64 - d.weekday().num_days_from_monday() as i64,
                        ));
                        out.push(Cmd::Open("calendar"));
                    }
                }
            },
            _ => {}
        }
        if editing && self.clock.edit.is_none() {
            out.push(focus(""));
        }
    }
}

// Exact rational operations keep decimal inputs independent of binary floating point.
// All intermediates are bounded and checked, including the launcher search path.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Fraction {
    n: i128,
    d: i128,
}
fn gcd(mut a: i128, mut b: i128) -> i128 {
    a = a.abs();
    b = b.abs();
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a.max(1)
}
impl Fraction {
    fn new(n: i128, d: i128) -> Option<Self> {
        if d == 0 || n == i128::MIN || d == i128::MIN {
            return None;
        }
        let g = gcd(n, d);
        Some(Self {
            n: n / g * d.signum(),
            d: d.abs() / g,
        })
    }
    fn mul(self, b: Self) -> Option<Self> {
        let g = gcd(self.n, b.d);
        let h = gcd(b.n, self.d);
        Self::new(
            (self.n / g).checked_mul(b.n / h)?,
            (self.d / h).checked_mul(b.d / g)?,
        )
    }
    fn add(self, b: Self) -> Option<Self> {
        let g = gcd(self.d, b.d);
        let n = self
            .n
            .checked_mul(b.d / g)?
            .checked_add(b.n.checked_mul(self.d / g)?)?;
        Self::new(n, self.d.checked_mul(b.d / g)?)
    }
    fn format(self) -> Option<String> {
        let value = self.n.abs();
        let whole = value / self.d;
        let mut rem = value % self.d;
        let mut rendered = whole.to_string();
        if rendered.len() > 29 {
            return None;
        }
        let digits = (29 - rendered.len()).min(28);
        let mut decimal = 0u128;
        let mut scale = 0usize;
        while rem > 0 && scale < digits {
            rem = rem.checked_mul(10)?;
            decimal = decimal * 10 + (rem / self.d) as u128;
            rem %= self.d;
            scale += 1;
        }
        let round = rem > self.d - rem
            || (rem == self.d - rem
                && if scale == 0 {
                    whole % 2 != 0
                } else {
                    decimal % 2 != 0
                });
        if round {
            decimal += 1;
        }
        if decimal >= 10u128.pow(scale as u32) {
            rendered = (whole + 1).to_string();
            decimal = 0;
        }
        if decimal != 0 {
            rendered.push(pick(',', '.', '.'));
            rendered.push_str(format!("{decimal:0scale$}").trim_end_matches('0'));
        }
        if self.n < 0 && rendered != "0" {
            rendered.insert(0, '-');
        }
        Some(rendered)
    }
}
fn normalize(input: &str) -> Option<String> {
    if input.len() > 650 || input.chars().count() > 180 {
        return None;
    }
    let lowered = input.trim().to_lowercase();
    let mut it = lowered
        .chars()
        .map(|c| match c {
            '！'..='～' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
            _ => c,
        })
        .peekable();
    let mut s = String::new();
    while let Some(c) = it.next() {
        match c {
            '0'..='9' | '+' | '-' | '/' | '*' | '(' | ')' | '%' | '.' => s.push(c),
            ',' => s.push('.'),
            '−' => s.push('-'),
            '×' => s.push('*'),
            '÷' => s.push('/'),
            'о' if s.ends_with('%') && it.next() == Some('т') => s.push('*'),
            'o' if s.ends_with('%') && it.next() == Some('f') => s.push('*'),
            '的' if s.ends_with('%') || s.ends_with(|c: char| c.is_ascii_digit()) => s.push('*'),
            c if c.is_whitespace() => {
                while it.peek().is_some_and(|c| c.is_whitespace()) {
                    it.next();
                }
                if s.as_bytes().last().is_some_and(u8::is_ascii_digit)
                    && it.peek().is_some_and(char::is_ascii_digit)
                    && it.clone().take_while(char::is_ascii_digit).count() != 3
                {
                    return None;
                }
            }
            _ => return None,
        }
    }
    (!s.is_empty()).then_some(s)
}
struct Arithmetic<'a> {
    bytes: &'a [u8],
    pos: usize,
}
impl Arithmetic<'_> {
    fn take(&mut self, c: u8) -> bool {
        if self.bytes.get(self.pos) == Some(&c) {
            self.pos += 1;
            true
        } else {
            false
        }
    }
    fn atom(&mut self, depth: u32) -> Option<(Fraction, bool)> {
        if depth > 24 {
            return None;
        }
        let negative = self.take(b'-');
        if !negative {
            self.take(b'+');
        }
        let mut value = if self.take(b'(') {
            let v = self.sum(depth + 1)?;
            if !self.take(b')') {
                return None;
            }
            v
        } else {
            let (mut n, mut d, mut decimal, mut count) = (0i128, 1i128, false, 0);
            while let Some(&c) = self.bytes.get(self.pos) {
                if c == b'.' && !decimal {
                    decimal = true;
                } else if c.is_ascii_digit() {
                    count += 1;
                    if count > 29 {
                        return None;
                    }
                    n = n * 10 + (c - b'0') as i128;
                    if decimal {
                        d *= 10;
                    }
                } else {
                    break;
                }
                self.pos += 1;
            }
            if count == 0 {
                return None;
            }
            Fraction::new(n, d)?
        };
        if negative {
            value.n = -value.n;
        }
        let percent = self.take(b'%');
        if percent {
            value = value.mul(Fraction { n: 1, d: 100 })?;
        }
        Some((value, percent))
    }
    fn product(&mut self, depth: u32) -> Option<(Fraction, bool)> {
        let (mut value, mut percent) = self.atom(depth)?;
        loop {
            if self.take(b'*') {
                value = value.mul(self.atom(depth)?.0)?;
            } else if self.take(b'/') {
                let rhs = self.atom(depth)?.0;
                value = value.mul(Fraction::new(rhs.d, rhs.n)?)?;
            } else {
                break;
            }
            percent = false;
        }
        Some((value, percent))
    }
    fn sum(&mut self, depth: u32) -> Option<Fraction> {
        let mut value = self.product(depth)?.0;
        loop {
            let subtract = self.take(b'-');
            if !subtract && !self.take(b'+') {
                return Some(value);
            }
            let (mut rhs, percent) = self.product(depth)?;
            if percent {
                rhs = rhs.mul(value)?;
            }
            if subtract {
                rhs.n = -rhs.n;
            }
            value = value.add(rhs)?;
        }
    }
}
fn evaluate(s: &str) -> Option<Fraction> {
    let normalized = normalize(s)?;
    let mut expr = Arithmetic {
        bytes: normalized.as_bytes(),
        pos: 0,
    };
    let answer = expr.sum(0)?;
    if expr.pos != expr.bytes.len() {
        return None;
    }
    Some(answer)
}
pub fn calculate(s: &str) -> Option<String> {
    evaluate(s)?.format()
}
fn pretty(s: &str) -> String {
    s.replace('*', "×")
        .replace('/', "÷")
        .replace('-', "−")
        .replace(['.', ','], pick(",", ".", "."))
}
impl Calc {
    fn compute(&mut self, equal: bool) {
        if self.entry.is_empty() {
            self.error = false;
            self.result = "0".into();
            return;
        }
        self.error = false;
        self.result = if let Some(value) = calculate(&self.entry) {
            value
        } else {
            self.error = true;
            if equal {
                "Проверьте выражение".into()
            } else {
                "…".into()
            }
        };
        if self.error || !equal || self.finished {
            return;
        }
        self.last = pretty(&self.entry);
        self.history
            .insert(0, (self.last.clone(), self.result.clone()));
        self.history.truncate(30);
        self.finished = true;
        self.entry = self.result.clone();
        self.scroll = 0;
    }
    fn key(&mut self, k: &str) {
        self.show = false;
        if k == "=" {
            self.compute(true);
            return;
        }
        if k == "²" {
            if !self.error {
                // Squaring a rounded 1/3 as a 28-place decimal overflows i128.
                // Keep the exact, reduced fraction in the history expression.
                let source = if self.finished {
                    &self.last
                } else {
                    &self.entry
                };
                let operand = match evaluate(source) {
                    Some(v) if Some(v) != evaluate(&self.result) => format!("({}÷{})", v.n, v.d),
                    _ => self.result.clone(),
                };
                self.entry = format!("{operand}×{operand}");
                self.finished = false;
                self.compute(true);
            }
            return;
        }
        if self.entry.chars().count() > 175 && !matches!(k, "AC" | "back") {
            return;
        }
        if self.finished && (k.starts_with(|c: char| c.is_ascii_digit()) || matches!(k, "," | "("))
        {
            self.entry.clear();
        }
        self.finished = false;
        let text = &mut self.entry;
        match k {
            "AC" => text.clear(),
            "back" => {
                text.pop();
            }
            "±" => {
                let inner = text
                    .strip_prefix("-(")
                    .and_then(|v| v.strip_suffix(')'))
                    .filter(|v| calculate(v).is_some());
                if let Some(inner) = inner {
                    *text = inner.to_owned();
                } else if text
                    .strip_prefix('-')
                    .is_some_and(|s| !s.contains(['+', '-', '×', '÷', '*', '/']))
                {
                    text.remove(0);
                } else if !text.is_empty() && !self.error {
                    *text = format!("-({text})");
                } else {
                    text.push('-');
                }
            }
            _ => {
                if k == ","
                    && (text.is_empty() || text.ends_with(['+', '-', '×', '÷', '*', '/', '(']))
                {
                    text.push('0');
                }
                if k == "("
                    && text
                        .chars()
                        .next_back()
                        .is_some_and(|c| c == ')' || c.is_ascii_digit())
                {
                    text.push('×');
                }
                if matches!(k, "+" | "×" | "÷" | "*" | "/")
                    && text.ends_with(['+', '×', '÷', '*', '/'])
                {
                    text.pop();
                }
                text.push_str(k);
            }
        }
        self.compute(false);
    }
}
fn calc_token(vk: u32, shift: bool) -> Option<String> {
    if shift {
        let value = match vk {
            0x35 => "%",
            0x38 => "×",
            0x39 => "(",
            0x30 => ")",
            0xbb => "+",
            _ => return None,
        };
        return Some(value.into());
    }
    if (0x30..=0x39).contains(&vk) {
        return Some((vk - 0x30).to_string());
    }
    if (0x60..=0x69).contains(&vk) {
        return Some((vk - 0x60).to_string());
    }
    Some(
        match vk {
            8 => "back",
            13 | 0xbb => "=",
            46 => "AC",
            0x6a => "×",
            0x6b => "+",
            0x6d | 0xbd => "-",
            0x6f | 0xbf => "÷",
            0x6c | 0x6e | 0xbc | 0xbe => ",",
            _ => return None,
        }
        .into(),
    )
}
impl Planner {
    fn draw_calc(&self, ui: &mut Ui) {
        let calc = &self.calc;
        ui.text(0., 0., 176., 36., "Калькулятор", 18., WHITE, 600);
        for (i, (id, g, t)) in [
            ("p:calendar", G_CAL, "Календарь"),
            ("p:notes", G_EDIT, "Заметки"),
            ("p:clock", G_TIMER, "Таймер"),
            ("p:close", G_FOLD, "Свернуть"),
        ]
        .into_iter()
        .enumerate()
        {
            icon(ui, id, 177. + i as f32 * 34., 2., g, WHITE, t);
        }
        ui.rect(0., 48., 312., 88., 17., CARD);
        let mut expr = if calc.finished {
            format!("{} =", calc.last)
        } else {
            pretty(&calc.entry)
        };
        let count = expr.chars().count();
        if count > 32 {
            expr = format!("…{}", expr.chars().skip(count - 31).collect::<String>());
        }
        let result = if calc.result.is_empty() {
            "0"
        } else {
            &calc.result
        };
        let size = match result.chars().count() {
            0..14 => 31.,
            14..17 => 24.,
            17..24 => 19.,
            _ => 14.,
        };
        // The text backend centres the value so long results retain both ends.
        ui.raw_center(10., 58., 292., 23., &expr, 14., GREY, 400);
        ui.center(
            10.,
            81.,
            292.,
            45.,
            result,
            size,
            if calc.error && result != "…" {
                0xffff9699
            } else {
                WHITE
            },
            600,
        );
        chip(ui, "p:key:(", Rect::new(0., 146., 42., 32.), "(", 0, WHITE);
        chip(ui, "p:key:)", Rect::new(42., 146., 42., 32.), ")", 0, WHITE);
        chip(
            ui,
            "p:history",
            Rect::new(84., 146., 152., 33.),
            "История",
            if calc.show { RAISED } else { 0 },
            GREY,
        );
        icon(
            ui,
            "p:copy-calc",
            239.,
            146.,
            G_COPY,
            WHITE,
            "Скопировать результат · Ctrl+C",
        );
        chip(
            ui,
            "p:key:²",
            Rect::new(274., 146., 38., 32.),
            "x²",
            0,
            WHITE,
        );
        if calc.show {
            if calc.history.is_empty() {
                empty(
                    ui,
                    Rect::new(0., 187., 312., 273.),
                    G_TIMER,
                    "История пуста",
                    "Результаты появятся после нажатия «=».",
                );
            } else {
                ui.hit("p:history-list", 0., 187., 312., 273., "");
                for (j, (i, (s, a))) in calc
                    .history
                    .iter()
                    .enumerate()
                    .skip(calc.scroll)
                    .take(4)
                    .enumerate()
                {
                    let y = 187. + j as f32 * 68.;
                    ui.rect(0., y, 312., 62., 14., CARD);
                    ui.raw_button(&format!("p:answer:{i}"), 0., y, 312., 62., 14., s);
                    ui.raw_text(10., y + 8., 292., 22., s, 13., GREY, 400);
                    ui.raw_text(10., y + 30., 292., 24., a, 16., WHITE, 600);
                }
                scrollbar(ui, 309., 193., 252., calc.scroll, calc.history.len(), 4);
            }
            return;
        }
        let labels = [
            "AC", "±", "%", "÷", "7", "8", "9", "×", "4", "5", "6", "-", "1", "2", "3", "+", "0",
            ",", "back", "=",
        ];
        for (i, k) in labels.into_iter().enumerate() {
            let x = (i % 4) as f32 * 79.5;
            let y = 187. + (i / 4) as f32 * 55.8;
            let op = i % 4 == 3;
            let bg = if k == "=" {
                ui.accent
            } else if i < 4 || op {
                RAISED
            } else {
                CARD
            };
            let color = if k == "=" {
                INK
            } else if op {
                ui.accent
            } else {
                WHITE
            };
            ui.rect(x, y, 73.5, 49.8, 14., bg);
            ui.button(
                &format!("p:key:{k}"),
                x,
                y,
                73.5,
                49.8,
                14.,
                match k {
                    "back" => "Стереть · Backspace",
                    "AC" => "Очистить · Delete",
                    _ => "",
                },
            );
            if k == "back" {
                ui.icon(x, y, 73.5, 49.8, "\u{e750}", 18., WHITE);
            } else {
                ui.center(
                    x,
                    y,
                    73.5,
                    49.8,
                    &pretty(k),
                    if op { 23. } else { 18. },
                    color,
                    600,
                );
            }
        }
    }
    fn calc_event(&mut self, e: &Event, out: &mut Vec<Cmd>) {
        let id = e.id.as_str();
        let calc = &mut self.calc;
        match &e.kind {
            Kind::Click if id == "p:history" => {
                calc.show = !calc.show;
                calc.scroll = 0;
            }
            Kind::Click if id == "p:copy-calc" => {
                if !calc.error {
                    out.push(Cmd::Copy(calc.result.clone()));
                }
            }
            Kind::Click => {
                if let Some(k) = id.strip_prefix("p:key:") {
                    calc.key(k);
                } else if let Some((s, a)) = number(id, "p:answer:")
                    .and_then(|i| calc.history.get(i))
                    .cloned()
                {
                    calc.entry = a.clone();
                    calc.last = s;
                    calc.result = a;
                    calc.finished = true;
                    calc.error = false;
                    calc.show = false;
                }
            }
            Kind::Wheel(delta) if calc.show => {
                calc.scroll = clip_scroll(calc.scroll, *delta, calc.history.len(), 4)
            }
            Kind::Key(0x43, true, _) if !calc.error => out.push(Cmd::Copy(calc.result.clone())),
            Kind::Key(key, false, shift) => {
                if let Some(k) = calc_token(*key, *shift) {
                    calc.key(&k);
                }
            }
            Kind::Change(text) if id == "p:expr" => {
                if calculate(text).is_some() {
                    calc.entry = normalize(text).unwrap_or_default();
                    calc.finished = false;
                    calc.show = false;
                    calc.compute(false);
                } else {
                    out.push(Cmd::Toast("Вставьте числовое выражение".into()));
                }
            }
            _ => {}
        }
    }
}
