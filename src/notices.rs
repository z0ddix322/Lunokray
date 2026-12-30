//! Only explicit opt-in can request or enumerate Windows notifications.
//! No notification content in logs, settings, clipboard or files. Dismissal is local.
mod appearance;
mod banner_settings;
pub(crate) mod lease;
mod link;
use crate::i18n::{
    pick,
    planner::{columns, date_pattern},
    tr,
};
use crate::{bar::Bar, config::Config, layout::CONTROL, ui::*, views::header};
use chrono::{DateTime, Local};
use std::{
    collections::BTreeSet,
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant},
};
use windows::{
    UI::Notifications::{
        KnownNotificationBindings,
        Management::{
            UserNotificationListener as Listener, UserNotificationListenerAccessStatus as Access,
        },
        NotificationKinds, UserNotification,
    },
    Win32::System::WinRT::*,
};

const LIMIT: usize = 32;
const PAGE: usize = 4;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum State {
    #[default]
    Off,
    Asking,
    Ready,
    Denied,
    Unavailable,
    Retry,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Local(u64),
    Win(u32, i64),
}
#[derive(Clone, PartialEq, Eq)]
struct Item {
    key: Key,
    token: u64,
    at: i64,
    source: String,
    title: String,
    detail: String,
    action: Option<Alarm>,
    model: String,
    system_banner_off: bool,
    seen: bool,
}
impl Item {
    fn win(&self) -> bool {
        matches!(self.key, Key::Win(..))
    }
    fn source_label(&self) -> &str {
        if self.win() {
            &self.source
        } else {
            tr(&self.source)
        }
    }
    fn title_label(&self) -> &str {
        if self.title.is_empty() {
            tr("Новое уведомление")
        } else {
            &self.title
        }
    }
    fn time(&self) -> String {
        let Some(t) = DateTime::from_timestamp_millis(self.at) else {
            return String::new();
        };
        let t = t.with_timezone(&Local);
        t.format(if t.date_naive() == Local::now().date_naive() {
            "%H:%M"
        } else {
            date_pattern()
        })
        .to_string()
    }
}
enum Reply {
    Permission(State),
    List(Result<Vec<Item>, State>),
}
#[derive(Default)]
pub struct Center {
    rows: Vec<Item>,
    hidden: BTreeSet<Key>,
    serial: u64,
    banner_serial: u64,
    appearance: bool,
    request: Option<Receiver<Reply>>,
    next: Option<Instant>,
    state: State,
    initial: bool,
    page: usize,
    detail: Option<u64>,
    confirm: bool,
    banner_confirm: bool,
    last_read: Option<Instant>,
    active_senders: Option<usize>,
    demo: bool,
}
fn short(s: &str, n: usize) -> String {
    let mut chars = s
        .chars()
        .filter(|c| !matches!(*c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        .map(|c| if c.is_control() { ' ' } else { c });
    let mut result = chars.by_ref().take(n).collect::<String>().trim().to_owned();
    if chars.next().is_some() {
        result.push('…')
    }
    result
}
fn decode(n: UserNotification) -> Option<Item> {
    let id = n.Id().ok()?;
    let time = n.CreationTime().ok()?.UniversalTime;
    let at = time.checked_div(10_000)?.checked_sub(11_644_473_600_000)?;
    let model = n
        .AppInfo()
        .and_then(|a| a.AppUserModelId())
        .ok()
        .map(|s| s.to_string())
        .unwrap_or_default();
    let source = n
        .AppInfo()
        .and_then(|a| a.DisplayInfo())
        .and_then(|d| d.DisplayName())
        .ok()
        .map(|s| short(&s.to_string(), 68))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Windows".into());
    let binding = n
        .Notification()
        .ok()?
        .Visual()
        .ok()?
        .GetBinding(&KnownNotificationBindings::ToastGeneric().ok()?)
        .ok()?;
    let mut lines = binding
        .GetTextElements()
        .ok()?
        .into_iter()
        .take(6)
        .filter_map(|line| line.Text().ok())
        .map(|s| short(&s.to_string(), 260))
        .filter(|s| !s.is_empty());
    let title = lines.next().unwrap_or_default();
    let detail = short(&lines.collect::<Vec<_>>().join("  ·  "), 440);
    Some(Item {
        key: Key::Win(id, time),
        token: 0,
        at,
        source,
        title,
        detail,
        action: None,
        system_banner_off: false,
        model,
        seen: false,
    })
}
fn fetch(replace: bool) -> Result<Vec<Item>, State> {
    let api = Listener::Current().map_err(|_| State::Unavailable)?;
    if api.GetAccessStatus().map_err(|_| State::Unavailable)? != Access::Allowed {
        return Err(State::Denied);
    }
    let list = api
        .GetNotificationsAsync(NotificationKinds::Toast)
        .and_then(|op| op.join())
        .map_err(|_| State::Retry)?;
    let mut recent: Vec<_> = list
        .into_iter()
        .filter_map(|n| Some((n.CreationTime().ok()?.UniversalTime, n)))
        .collect();
    recent.sort_by_key(|r| std::cmp::Reverse(r.0));
    // Decode at most the visible history, even if Windows retains many more.
    let mut items: Vec<_> = recent
        .into_iter()
        .take(LIMIT)
        .filter_map(|(_, n)| decode(n))
        .collect();
    // History-only users never need a registry read. When taking over
    // banners check only fresh sources, once per app in this batch.
    if replace {
        let now = Local::now().timestamp_millis();
        let mut muted = std::collections::BTreeMap::new();
        for item in &mut items {
            if now.abs_diff(item.at) < 15000 && !item.model.is_empty() {
                item.system_banner_off = *muted
                    .entry(item.model.as_str())
                    .or_insert_with(|| banner_settings::muted(&item.model));
            }
        }
    }
    if api.GetAccessStatus().ok() != Some(Access::Allowed) {
        return Err(State::Denied);
    }
    Ok(items)
}
impl Center {
    pub fn new(demo: bool) -> Self {
        let mut c = Self {
            demo,
            ..Default::default()
        };
        if demo {
            c.local(
                Alarm::Calendar(Local::now().date_naive()),
                tr("Прогулка в парке в 18:30").into(),
            );
            c.local(Alarm::Timer, format!("{}  ·  25:00", tr("Таймер завершён")));
        }
        c
    }
    fn id(&mut self) -> u64 {
        self.serial = self.serial.wrapping_add(1);
        self.serial
    }
    fn local(&mut self, alarm: Alarm, msg: String) -> u64 {
        let token = self.id();
        self.rows.insert(
            0,
            Item {
                key: Key::Local(token),
                token,
                at: Local::now().timestamp_millis(),
                source: alarm.source().into(),
                title: short(&msg, 180),
                detail: String::new(),
                seen: false,
                action: Some(alarm),
                model: String::new(),
                system_banner_off: false,
            },
        );
        let mut n = 0;
        self.rows.retain(|row| {
            row.win() || {
                n += 1;
                n <= LIMIT
            }
        });
        token
    }
    pub(crate) fn banner_id(&mut self) -> u64 {
        self.banner_serial = self.banner_serial.wrapping_add(1);
        self.banner_serial
    }
    pub fn unread(&self) -> usize {
        self.rows.iter().filter(|i| !i.seen).count()
    }
    pub(crate) fn ready(&self, now: Instant) -> bool {
        !self.demo
            && self.state == State::Ready
            && self
                .last_read
                .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_secs(12))
    }
    pub(crate) fn reset_confirmation(&mut self) {
        self.banner_confirm = false;
        self.appearance = false;
    }
    pub fn open(&mut self) {
        self.detail = None;
        self.page = 0;
        self.confirm = false;
        self.read_page();
        self.next = None;
    }
    fn read_page(&mut self) {
        self.page = self.page.min(self.rows.len().saturating_sub(1) / PAGE);
        if self
            .detail
            .is_some_and(|t| !self.rows.iter().any(|r| r.token == t))
        {
            self.detail = None;
        }
        if self.detail.is_none() {
            for row in self.rows.iter_mut().skip(self.page * PAGE).take(PAGE) {
                row.seen = true
            }
        }
    }
    fn step(&mut self, delta: i32) {
        self.confirm = false;
        self.page = (self.page as i32 + delta)
            .rem_euclid(self.rows.len().div_ceil(PAGE).max(1) as i32) as usize;
        self.read_page();
    }
    fn dismiss(&mut self, token: Option<u64>) {
        self.confirm = false;
        self.rows.retain(|row| {
            if token.is_some_and(|t| t != row.token) {
                return true;
            }
            if row.win() {
                self.hidden.insert(row.key);
            }
            false
        });
        self.read_page();
    }
    fn disable(&mut self, state: State) {
        self.request = None;
        self.last_read = None;
        self.banner_confirm = false;
        self.active_senders = None;
        self.state = state;
        self.next = None;
        self.rows.retain(|row| !row.win());
        self.hidden.clear();
        self.initial = false;
        self.detail = None;
        self.confirm = false;
        self.page = self.page.min(self.rows.len().saturating_sub(1) / PAGE);
    }
    fn ask(&mut self) {
        if self.demo || self.request.is_some() {
            return;
        }
        let Ok(api) = Listener::Current() else {
            self.state = State::Unavailable;
            return;
        };
        if api.GetAccessStatus().ok() == Some(Access::Allowed) {
            self.state = State::Ready;
            self.next = None;
            return;
        }
        // The system dialog must be requested on the foreground UI thread.
        // Completion waits in a worker while the desktop keeps painting.
        let Ok(op) = api.RequestAccessAsync() else {
            self.state = State::Unavailable;
            return;
        };
        let (tx, rx) = mpsc::channel();
        self.request = Some(rx);
        self.state = State::Asking;
        let _ = std::thread::Builder::new()
            .name("notify-permission".into())
            .spawn(move || {
                if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
                    return;
                }
                let status = match op.join() {
                    Ok(Access::Allowed) => State::Ready,
                    Ok(_) => State::Denied,
                    Err(_) => State::Unavailable,
                };
                unsafe { RoUninitialize() };
                let _ = tx.send(Reply::Permission(status));
            });
    }
    fn merge(&mut self, items: Vec<Item>) -> Option<(u64, String)> {
        self.hidden
            .retain(|k| items.iter().any(|row| &row.key == k));
        let mut previous = std::mem::take(&mut self.rows);
        let mut banner = None;
        let mut seen = BTreeSet::new();
        for mut item in items {
            if self.hidden.contains(&item.key) || !seen.insert(item.key) {
                continue;
            }
            if let Some(old) = previous
                .iter()
                .find(|r| r.key == item.key && r.model == item.model)
            {
                item.token = old.token;
                item.seen = old.seen;
            } else {
                item.token = self.id();
                // Older items discovered on first sync must not trigger banners.
                if self.initial
                    && item.system_banner_off
                    && banner.is_none()
                    && Local::now().timestamp_millis().abs_diff(item.at) < 15000
                {
                    banner = Some((
                        item.token,
                        format!(
                            "{}  ·  {}",
                            short(&item.source, 40),
                            tr("Новое уведомление")
                        ),
                    ))
                }
            }
            self.rows.push(item);
        }
        previous.retain(|r| !r.win());
        self.rows.extend(previous);
        self.rows
            .sort_by_key(|r| (std::cmp::Reverse(r.at), std::cmp::Reverse(r.token)));
        self.page = self.page.min(self.rows.len().saturating_sub(1) / PAGE);
        if self
            .detail
            .is_some_and(|id| !self.rows.iter().any(|r| r.token == id))
        {
            self.detail = None;
        }
        self.initial = true;
        banner
    }
    fn poll(
        &mut self,
        now: Instant,
        enabled: bool,
        open: bool,
    ) -> (bool, Option<bool>, Option<(u64, String)>) {
        if self.demo {
            return (false, None, None);
        }
        if let Some(rx) = &self.request {
            let reply = match rx.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => return (false, None, None),
                Err(TryRecvError::Disconnected) => Reply::Permission(State::Unavailable),
            };
            self.request = None;
            match reply {
                Reply::Permission(State::Ready) => {
                    self.state = State::Ready;
                    self.next = None;
                    return (true, Some(true), None);
                }
                Reply::List(Ok(items)) if enabled => {
                    self.last_read = Some(now);
                    let before = self.rows.clone();
                    let state = self.state;
                    let banner = self.merge(items);
                    self.state = State::Ready;
                    if open {
                        self.read_page()
                    }
                    return (self.rows != before || state != self.state, None, banner);
                }
                Reply::List(Err(State::Retry)) => {
                    self.disable(State::Retry);
                    self.next = Some(now + Duration::from_secs(30));
                    return (true, None, None);
                }
                Reply::Permission(failure) | Reply::List(Err(failure)) => {
                    self.disable(failure);
                    return (true, Some(false), None);
                }
                Reply::List(Ok(_)) => return (false, None, None),
            }
        }
        if enabled && self.next.is_none_or(|t| now >= t) {
            let replace = self.active_senders.is_some_and(|count| count > 0);
            let interval = if replace {
                1050
            } else if open {
                1800
            } else {
                3200
            };
            self.next = Some(now + Duration::from_millis(interval));
            let (tx, rx) = mpsc::channel();
            self.request = Some(rx);
            let _ = std::thread::Builder::new()
                .name("notify-read".into())
                .spawn(move || {
                    if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
                        return;
                    }
                    let rows = fetch(replace);
                    unsafe { RoUninitialize() };
                    let _ = tx.send(Reply::List(rows));
                });
        }
        (false, None, None)
    }
    pub fn draw(&self, ui: &mut Ui, cfg: &Config, page: &str) {
        if page == "notices_access" {
            if self.appearance {
                appearance::draw(ui, cfg);
            } else {
                self.access(ui, cfg);
            }
            return;
        }
        if let Some(item) = self
            .detail
            .and_then(|id| self.rows.iter().find(|r| r.token == id))
        {
            header(ui, "Уведомление", "notice:list");
            ui.rect(0., 47., 390., 373., 19., CARD);
            ui.raw_text(
                16.,
                61.,
                292.,
                28.,
                item.source_label(),
                16.,
                ui.accent,
                600,
            );
            ui.center(313., 61., 65., 28., &item.time(), 12.5, GREY, 500);
            let site = item.website();
            let limit = if site.is_some() { 354. } else { 404. };
            let mut y = 101.;
            for (text, height, size, color) in [
                (item.title_label(), 23., 15., WHITE),
                (&item.detail, 21., 13.5, GREY),
            ] {
                for line in wrapped(text, 34, ((limit - y) / height) as usize) {
                    ui.raw_text(16., y, 358., height, &line, size, color, 500);
                    y += height
                }
                y += 7.;
            }
            if let Some(site) = site {
                ui.rect(12., 362., 366., 45., 14., 0x18ffffff);
                ui.raw_button(&site.id, 12., 362., 366., 45., 14., site.url);
                ui.icon(17., 362., 38., 45., "\u{e8a7}", 15., ui.accent);
                ui.raw_text(57., 362., 312., 45., site.host, 14., WHITE, 600);
            }
            button(
                ui,
                &format!("notice:hide:{}", item.token),
                0.,
                431.,
                390.,
                "Убрать из «Лунокрая»",
                false,
            );
            return;
        }
        ui.text(1., 0., 250., 36., "Уведомления", 20., WHITE, 600);
        appearance::shortcut(ui);
        for (x, id, g, tip) in [
            (311., "notice:access", "\u{e713}", "Источники и баннеры"),
            (355., "s:close", "\u{e8bb}", "Закрыть"),
        ] {
            ui.button(id, x, 0., 34., 35., 12., tip);
            ui.icon(x, 0., 34., 35., g, 16., WHITE)
        }
        let status = if self.demo {
            "Пример уведомлений"
        } else if cfg.windows_notices && self.state == State::Ready {
            "Лунокрай и Windows"
        } else if cfg.windows_notices {
            "Проверка доступа Windows…"
        } else {
            "Лунокрай  ·  Подключить Windows"
        };
        ui.button(
            "notice:access",
            0.,
            40.,
            244.,
            34.,
            12.,
            "Управление источниками",
        );
        ui.text(6., 40., 230., 34., status, 12.7, ui.accent, 500);
        let pages = self.rows.len().div_ceil(PAGE);
        if pages > 1 {
            for (x, id, g) in [
                (263., "notice:prev", "\u{e76b}"),
                (356., "notice:next", "\u{e76c}"),
            ] {
                ui.button(id, x, 40., 34., 34., 12., "Перелистнуть");
                ui.icon(x, 40., 34., 34., g, 13., WHITE)
            }
            ui.center(
                299.,
                40.,
                55.,
                34.,
                &format!("{} / {}", self.page + 1, pages),
                12.5,
                GREY,
                500,
            );
        }
        if self.rows.is_empty() {
            ui.rect(0., 83., 390., 331., 20., CARD);
            ui.icon(0., 148., 390., 74., "\u{ea8f}", 40., ui.accent);
            ui.center(5., 222., 380., 34., "Здесь пока пусто", 18., WHITE, 600);
            ui.center(
                5.,
                262.,
                380.,
                24.,
                "Здесь появятся сигналы таймера",
                13.,
                GREY,
                400,
            );
            ui.center(
                5.,
                284.,
                380.,
                24.,
                "и напоминания календаря.",
                13.,
                GREY,
                400,
            );
        }
        for (i, item) in self
            .rows
            .iter()
            .skip(self.page * PAGE)
            .take(PAGE)
            .enumerate()
        {
            let y = 81. + i as f32 * 86.;
            let info = if item.detail.is_empty() {
                item.title_label().to_owned()
            } else {
                format!("{} · {}", item.title_label(), item.detail)
            };
            ui.rect(0., y, 390., 79., 17., CARD);
            let id = format!("notice:view:{}", item.token);
            ui.raw_button(
                &id,
                0.,
                y,
                346.,
                79.,
                17.,
                if item.win() && !item.model.is_empty() {
                    pick("Открыть приложение", "Open app", "打开应用")
                } else if item.win() {
                    tr("Показать сообщение")
                } else {
                    tr("Открыть в «Лунокрае»")
                },
            );
            ui.button(
                &format!("notice:hide:{}", item.token),
                347.,
                y + 5.,
                37.,
                34.,
                10.,
                "Убрать только из «Лунокрая»",
            );
            ui.icon(347., y + 5., 37., 34., "\u{e8bb}", 12., GREY);
            if item.win() {
                ui.button(
                    &format!("notice:detail:{}", item.token),
                    347.,
                    y + 40.,
                    37.,
                    34.,
                    10.,
                    "Показать сообщение",
                );
                ui.icon(347., y + 40., 37., 34., "\u{e946}", 14., GREY);
            }
            ui.raw_text(
                15.,
                y + 7.,
                247.,
                26.,
                item.source_label(),
                13.,
                ui.accent,
                600,
            );
            ui.center(276., y + 7., 65., 26., &item.time(), 12., GREY, 500);
            ui.raw_text(
                15.,
                y + 37.,
                if item.win() { 326. } else { 355. },
                30.,
                &info,
                14.2,
                WHITE,
                500,
            );
        }
        if self.rows.is_empty() {
            button(
                ui,
                "notice:manage",
                0.,
                431.,
                390.,
                "Источники и баннеры",
                false,
            )
        } else {
            button(ui, "notice:manage", 0., 431., 181., "Источники", false);
            button(
                ui,
                "notice:clear",
                189.,
                431.,
                201.,
                if self.confirm {
                    "Убрать из ленты?"
                } else {
                    "Очистить ленту"
                },
                self.confirm,
            )
        }
    }
    fn access(&self, ui: &mut Ui, cfg: &Config) {
        header(ui, "Источники и баннеры", "s:notices");
        appearance::access(ui, cfg);
        ui.rect(0., 122., 390., 214., 18., CARD);
        ui.text(15., 134., 360., 28., "Уведомления Windows", 16., WHITE, 600);
        for (i, line) in [
            "Windows может открыть доступ к тексту",
            "уведомлений всех приложений. До 32 записей",
            "хранятся в памяти. На диск ничего не пишется.",
            "В баннере будет только название приложения.",
        ]
        .iter()
        .enumerate()
        {
            ui.text(15., 167. + i as f32 * 20., 364., 20., line, 13., GREY, 400)
        }
        let status = if self.demo {
            "В режиме проверки доступ не запрашивается"
        } else {
            match self.state {
                State::Off => "Сейчас отображаются события «Лунокрая»",
                State::Asking => "Ожидаем ответ Windows…",
                State::Denied => "Нет разрешения. Проверьте конфиденциальность",
                State::Unavailable => "Windows не предоставила доступ этой установке",
                State::Ready => "Подключено  ·  Отключение удалит местные копии",
                State::Retry => "Windows временно недоступна. Повторим позже",
            }
        };
        ui.text(15., 249., 365., 23., status, 12.4, ui.accent, 500);
        if self.state != State::Asking {
            let enabled = cfg.windows_notices;
            button(
                ui,
                if enabled {
                    "notice:disable"
                } else {
                    "notice:enable"
                },
                11.,
                280.,
                368.,
                if enabled {
                    "Отключить и убрать из ленты"
                } else {
                    "Запросить доступ у Windows"
                },
                !enabled,
            )
        }
        let can_enable = cfg.windows_notices && cfg.notice_banners && self.state == State::Ready;
        let enabled = cfg.exclusive_banners;
        let label = if self.banner_confirm {
            pick(
                "Подтвердить замену баннеров",
                "Confirm banner replacement",
                "确认替换横幅",
            )
        } else {
            pick(
                "Только баннеры Лунокрая",
                "Only Lunokray banners",
                "仅显示 Lunokray 横幅",
            )
        };
        let detail = if enabled && self.active_senders.is_some() {
            format!(
                "{} · {}",
                pick("Приложений", "Apps", "应用"),
                self.active_senders.unwrap_or_default()
            )
        } else if !can_enable {
            pick(
                "Включите баннеры и доступ к уведомлениям",
                "Enable banners and notification access",
                "请启用横幅并允许读取通知",
            )
            .to_owned()
        } else if enabled {
            pick(
                "Ожидание подключения…",
                "Waiting for connection…",
                "正在等待连接…",
            )
            .to_owned()
        } else {
            pick(
                "Скрывать баннеры приложений до выхода",
                "Hide Windows app banners until exit",
                "退出前隐藏 Windows 应用横幅",
            )
            .to_owned()
        };
        ui.rect(0., 345., 390., 74., 17., CARD);
        if can_enable || enabled {
            ui.raw_button(
                "notice:exclusive",
                0.,
                345.,
                390.,
                74.,
                17.,
                pick(
                    "При выходе настройки Windows восстановятся",
                    "Windows settings are restored on exit",
                    "退出时恢复 Windows 设置",
                ),
            );
        }
        ui.raw_text(
            15.,
            352.,
            310.,
            26.,
            label,
            15.,
            if self.banner_confirm {
                ui.accent
            } else if can_enable || enabled {
                WHITE
            } else {
                GREY
            },
            600,
        );
        ui.raw_text(15., 379., 315., 26., &detail, 12.4, GREY, 400);
        ui.rect(
            335.,
            372.,
            38.,
            20.,
            10.,
            if enabled { ui.accent } else { 0xff474857 },
        );
        ui.rect(
            if enabled { 354. } else { 338. },
            375.,
            14.,
            14.,
            7.,
            if enabled { INK } else { WHITE },
        );
        button(ui, "notice:privacy", 0., 431., 190., "Разрешения", false);
        button(
            ui,
            "notice:settings",
            198.,
            431.,
            192.,
            "Баннеры Windows",
            false,
        );
        ui.center(
            0.,
            483.,
            390.,
            25.,
            "Системная история и настройки сохраняются",
            12.,
            GREY,
            400,
        );
    }
}
fn button(ui: &mut Ui, id: &str, x: f32, y: f32, w: f32, title: &str, active: bool) {
    ui.rect(
        x,
        y,
        w,
        44.,
        15.,
        if active { ui.accent } else { 0x26ffffff },
    );
    ui.button(id, x, y, w, 44., 15., title);
    ui.center(
        x,
        y,
        w,
        44.,
        title,
        13.7,
        if active { INK } else { WHITE },
        600,
    );
}
fn wrapped(text: &str, width: usize, lines: usize) -> Vec<String> {
    if lines == 0 {
        return vec![];
    }
    let mut list = vec![];
    let mut line = String::new();
    let mut count = 0;
    for word in text.split_whitespace() {
        let size = word.chars().map(columns).sum::<usize>();
        if count > 0 && count + size + 1 > width {
            list.push(std::mem::take(&mut line));
            count = 0
        }
        if count > 0 {
            line.push(' ');
            count += 1;
        }
        for c in word.chars() {
            let used = columns(c);
            if count > 0 && count + used > width {
                list.push(std::mem::take(&mut line));
                count = 0
            }
            line.push(c);
            count += used;
        }
    }
    if !line.is_empty() {
        list.push(line)
    }
    if list.len() > lines {
        list.truncate(lines);
        let last = &mut list[lines - 1];
        last.pop();
        last.push('…');
    }
    list
}
impl Bar {
    pub fn planner_notice(&mut self, alarm: Alarm, message: String) {
        let source = alarm.source();
        let token = self.notices.local(alarm, message.clone());
        if self.page == "notices" {
            self.notices.read_page()
        } else {
            self.push_banner(token, source, &message)
        }
        self.dirty(CONTROL)
    }
    pub fn tick_notices(&mut self, now: Instant) {
        // Keep a real banner under the pointer long enough to act on it.
        // Match the serial as a second notification may have replaced it.
        if self.hover.starts_with("banner:")
            && let Some(n) = self.toast.as_mut()
            && let Some(banner) = &n.banner
            && !banner.preview
            && now < n.until
            && n.layer.ui.hits.iter().any(|hit| hit.id == self.hover)
        {
            n.until = n.until.max(
                (now + Duration::from_millis(1300)).min(banner.born + Duration::from_secs(60)),
            );
        }
        let open = self.page == "notices";
        let (changed, allowed, banner) = self.notices.poll(now, self.cfg.windows_notices, open);
        if let Some(enable) = allowed
            && self.cfg.windows_notices != enable
        {
            self.cfg.windows_notices = enable;
            if !enable {
                self.cfg.exclusive_banners = false;
            }
            self.settings_changed()
        }
        let requested = !self.safe
            && self.guard.is_some()
            && self.pause_until.is_none()
            && self.cfg.windows_notices
            && self.cfg.notice_banners
            && self.cfg.exclusive_banners
            && self.notices.ready(now);
        if !self.safe {
            lease::request(self.primary_hwnd, requested);
        }
        let senders = if requested {
            lease::count(self.primary_hwnd)
        } else {
            None
        };
        let changed = changed || self.notices.active_senders != senders;
        self.notices.active_senders = senders;
        if let Some((token, text)) = banner
            && senders.is_some_and(|count| count > 0)
        {
            self.push_banner(token, "Windows", &text)
        }
        if changed {
            self.dirty(CONTROL)
        }
    }
    pub(crate) fn notice_details(&mut self, token: u64) {
        if !self.cfg.windows_notices || self.notices.state != State::Ready {
            return;
        }
        let Some(item) = self
            .notices
            .rows
            .iter_mut()
            .find(|r| r.token == token && r.win())
        else {
            return;
        };
        item.seen = true;
        if self.page != "notices" {
            self.switch("notices");
        }
        self.notices.detail = Some(token);
        self.dirty(CONTROL);
    }

    pub(crate) fn open_notice(&mut self, token: u64) {
        let Some(item) = self
            .notices
            .rows
            .iter_mut()
            .find(|item| item.token == token)
        else {
            return;
        };
        item.seen = true;
        let action = item.action;
        let model = item.model.clone();
        self.dirty(CONTROL);
        match action {
            Some(Alarm::Calendar(day)) => {
                self.planner.show_day(day);
                self.switch("calendar")
            }
            Some(Alarm::Timer) => self.switch("clock"),
            None => {
                if !self.safe
                    && self.cfg.windows_notices
                    && self.notices.state == State::Ready
                    && self.apps.notification_source(&model)
                {
                    self.close(false);
                    return;
                }
                // No exact destination was advertised. Show that particular
                // item, never a different window guessed from its title.
                self.notice_details(token);
            }
        }
    }
    pub fn notice_event(&mut self, e: &Event) -> bool {
        if !matches!(self.page, "notices" | "notices_access") {
            return false;
        }
        if let Kind::Wheel(steps) = e.kind
            && self.page == "notices"
        {
            self.notices.step(-steps.signum());
            self.dirty(CONTROL);
            return true;
        }
        if e.kind != Kind::Click {
            return false;
        }
        let id = e.id.as_str();
        if id != "notice:clear" {
            self.notices.confirm = false;
        }
        if id != "notice:exclusive" {
            self.notices.banner_confirm = false;
        }
        if self.page == "notices_access" && self.notices.appearance {
            return appearance::event(self, id);
        }
        match id {
            "notice:appearance" => {
                self.switch("notices_access");
                self.notices.appearance = true;
            }
            "notice:manage" | "notice:access" => self.switch("notices_access"),
            "notice:enable" if !self.safe && self.page == "notices_access" => {
                self.notices.ask();
                if self.notices.state == State::Ready {
                    self.cfg.windows_notices = true;
                    self.settings_changed();
                }
            }
            "notice:disable" => {
                self.cfg.windows_notices = false;
                self.cfg.exclusive_banners = false;
                self.notices.disable(State::Off);
                self.settings_changed();
            }
            "notice:banners" => {
                self.cfg.notice_banners ^= true;
                if !self.cfg.notice_banners {
                    self.cfg.exclusive_banners = false;
                }
                self.settings_changed()
            }
            "notice:exclusive" if !self.safe && self.page == "notices_access" => {
                if self.cfg.exclusive_banners {
                    self.cfg.exclusive_banners = false;
                    self.notices.reset_confirmation();
                    self.settings_changed();
                } else if self.cfg.notice_banners
                    && self.cfg.windows_notices
                    && self.notices.ready(Instant::now())
                {
                    if self.notices.banner_confirm {
                        self.cfg.exclusive_banners = true;
                        self.notices.reset_confirmation();
                        self.settings_changed();
                    } else {
                        self.notices.banner_confirm = true;
                    }
                }
            }
            "notice:prev" => self.notices.step(-1),
            "notice:next" => self.notices.step(1),
            "notice:list" => {
                self.notices.detail = None;
                self.notices.read_page();
            }
            "notice:clear" => {
                if self.notices.confirm {
                    self.notices.dismiss(None)
                } else {
                    self.notices.confirm = true
                }
            }
            k if k.starts_with("notice:hide:") => {
                if let Ok(t) = k[12..].parse() {
                    self.notices.dismiss(Some(t))
                }
            }
            k if k.starts_with("notice:detail:") => {
                if let Ok(t) = k[14..].parse::<u64>() {
                    self.notice_details(t);
                }
            }
            k if k.starts_with("notice:web:") => {
                if !self.safe
                    && self.cfg.windows_notices
                    && self.page == "notices"
                    && self.notices.ready(Instant::now())
                    && let Some(token) = self.notices.detail
                    && let Some(site) = self
                        .notices
                        .rows
                        .iter()
                        .find(|r| r.token == token)
                        .and_then(Item::website)
                        .filter(|site| site.id == k)
                {
                    let url = site.url.to_owned();
                    self.launch(&url, "");
                }
            }
            k if k.starts_with("notice:view:") => {
                if let Ok(t) = k[12..].parse::<u64>() {
                    self.open_notice(t);
                }
            }
            _ => return false,
        }
        self.dirty(CONTROL);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(id: u32) -> Item {
        Item {
            key: Key::Win(id, i64::from(id)),
            token: 0,
            at: Local::now().timestamp_millis(),
            source: "Демо".into(),
            title: "Событие".into(),
            detail: "Встреча в пятницу".into(),
            model: "Example_abcd!App".into(),
            system_banner_off: true,
            action: None,
            seen: false,
        }
    }
    #[test]
    fn message_preview_has_separate_actions_and_exposes_only_the_current_site() {
        let mut center = Center::default();
        let mut item = sample(10);
        item.detail = "https://example.org/events/10".into();
        center.merge(vec![item]);
        let token = center.rows[0].token;
        let cfg = Config::default();
        let mut list = Ui::new(390., 478., cfg.color());
        center.draw(&mut list, &cfg, "notices");
        for key in ["view", "detail", "hide"] {
            assert!(
                list.hits
                    .iter()
                    .any(|h| h.id == format!("notice:{key}:{token}"))
            );
        }
        assert!(list.hits.iter().all(|h| !h.id.starts_with("notice:web:")));
        center.detail = Some(token);
        let mut view = Ui::new(390., 478., cfg.color());
        center.draw(&mut view, &cfg, "notices");
        let link = view
            .hits
            .iter()
            .find(|h| h.id.starts_with("notice:web:"))
            .unwrap();
        assert_eq!(link.tip, "https://example.org/events/10");
        center.merge(vec![]);
        assert!(center.detail.is_none());
    }
    #[test]
    fn preview_and_placement_do_not_poll_or_change_the_inbox() {
        let mut center = Center::new(true);
        assert_eq!(center.unread(), 2);
        let cfg = Config::default();
        let mut controls = Ui::new(390., 513., cfg.color());
        center.draw(&mut controls, &cfg, "notices_access");
        assert!(controls.hits.iter().any(|h| h.id == "notice:appearance"));
        center.appearance = true;
        let mut view = Ui::new(390., 513., cfg.color());
        center.draw(&mut view, &cfg, "notices_access");
        assert!(view.hits.iter().any(|h| h.id == "notice:preview"));
        assert_ne!(center.banner_id(), center.banner_id());
        assert_eq!(center.unread(), 2);
        assert_eq!(center.local(Alarm::Timer, "0:00".into()), 3);
        center.reset_confirmation();
        assert!(!center.appearance);
        assert!(center.request.is_none());
        assert!(!cfg.windows_notices);
    }

    #[test]
    fn disabled_never_requests_windows_data() {
        let mut c = Center::new(false);
        assert_eq!(c.poll(Instant::now(), false, true), (false, None, None));
        assert!(c.request.is_none());
        let mut demo = Center::new(true);
        demo.ask();
        assert_eq!(demo.poll(Instant::now(), true, true), (false, None, None));
        assert!(demo.request.is_none());
    }
    #[test]
    fn only_a_new_event_after_the_initial_sync_banners_without_body() {
        let mut c = Center::default();
        assert!(c.merge(vec![sample(1)]).is_none());
        let old = c.rows[0].token;
        c.open();
        assert_eq!(c.unread(), 0);
        let (token, note) = c.merge(vec![sample(2), sample(1), sample(2)]).unwrap();
        assert!(
            c.rows
                .iter()
                .any(|r| r.key == Key::Win(2, 2) && r.token == token)
        );
        assert!(note.contains("Демо") && !note.contains("Событие") && !note.contains("Встреча"));
        assert_eq!(c.rows.len(), 2);
        assert_eq!(c.unread(), 1);
        c.dismiss(Some(old));
        c.merge(vec![sample(2), sample(1)]);
        assert_eq!(c.rows.len(), 1);
        assert_eq!(c.rows[0].key, Key::Win(2, 2));
        c.dismiss(None);
        c.merge(vec![sample(1), sample(2)]);
        assert!(c.rows.is_empty());
        c.merge(vec![]);
        assert!(c.hidden.is_empty());
    }
    #[test]
    fn system_banners_are_not_duplicated_and_an_id_cannot_be_reused_by_another_app() {
        let mut c = Center::default();
        c.merge(vec![]);
        let mut first = sample(10);
        first.system_banner_off = false;
        assert!(c.merge(vec![first.clone()]).is_none());
        let previous = c.rows[0].token;
        first.system_banner_off = true;
        assert!(c.merge(vec![first.clone()]).is_none());
        first.model = "Other.App".into();
        let (current, _) = c.merge(vec![first]).unwrap();
        assert_ne!(previous, current);
        assert!(c.rows.iter().all(|r| r.token != previous));
    }
    #[test]
    fn listening_requires_recent_success_and_is_cleared_on_revocation() {
        let now = Instant::now();
        let mut c = Center {
            state: State::Ready,
            ..Default::default()
        };
        assert!(!c.ready(now));
        c.last_read = Some(now);
        assert!(c.ready(now));
        assert!(!c.ready(now + Duration::from_secs(13)));
        c.disable(State::Denied);
        assert!(!c.ready(now));
        assert!(c.last_read.is_none());
        assert!(!Config::default().exclusive_banners);
    }
    #[test]
    fn disconnect_discards_pending_replies_and_windows_text_only() {
        let mut c = Center::default();
        c.merge(vec![sample(1)]);
        c.local(Alarm::Timer, "25 минут".into());
        let (tx, rx) = mpsc::channel();
        c.request = Some(rx);
        c.disable(State::Off);
        assert!(tx.send(Reply::List(Ok(vec![sample(2)]))).is_err());
        assert_eq!(c.rows.len(), 1);
        assert!(!c.rows[0].win());
        assert_eq!(c.rows[0].action, Some(Alarm::Timer));
    }
    #[test]
    fn history_stays_bounded_and_pagination_marks_only_visible_items() {
        let mut c = Center::default();
        for n in 0..50 {
            c.local(Alarm::Calendar(Local::now().date_naive()), n.to_string());
        }
        assert_eq!(c.rows.len(), LIMIT);
        c.open();
        assert_eq!(c.unread(), LIMIT - PAGE);
        c.step(1);
        assert_eq!(c.unread(), LIMIT - 2 * PAGE);
        c.step(-1);
        c.step(-1);
        assert_eq!(c.page, LIMIT / PAGE - 1);
        c.dismiss(None);
        assert_eq!(c.page, 0);
    }
    #[test]
    fn truncation_and_wrap_are_unicode_safe() {
        assert_eq!(short("Кофе🌅\nдома", 5), "Кофе🌅…");
        let parts = wrapped("Привет мир оченьдлинноеслово", 6, 3);
        assert_eq!(parts.len(), 3);
        assert!(parts.iter().all(|l| l.chars().count() <= 6));
        assert!(parts[2].ends_with('…'));
        assert_eq!(wrapped("明天开会", 4, 2), vec!["明天", "开会"]);
        assert_eq!(wrapped("AB你好C", 4, 2), vec!["AB你", "好C"]);
        assert_eq!(wrapped("ABC天气", 4, 2), vec!["ABC", "天气"]);
    }
    #[test]
    #[ignore = "read-only capability status, no content and no request"]
    fn check_access_status_only() {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.unwrap();
        let state = Listener::Current().and_then(|l| l.GetAccessStatus());
        println!(
            "Notification permission API {:?}",
            state.map(|s| s.0).map_err(|e| e.code())
        );
        unsafe { RoUninitialize() };
    }
}
