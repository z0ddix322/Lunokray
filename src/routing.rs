//! Event-driven playback and recording device picker. Device ids stay in process, only
//! opaque row ids are used in hit targets.
use crate::{
    outputs::{self, Device, Flow},
    sound::{self, Sound},
    ui::*,
};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::{Duration, Instant},
};
use windows::Win32::System::Com::*;

const PER_PAGE: usize = 3;
fn tag(id: &str) -> String {
    let mut hash = DefaultHasher::new();
    id.hash(&mut hash);
    format!("out:pick:{:016x}", hash.finish())
}
type Reply = Result<Vec<Device>, &'static str>;
#[derive(Default)]
pub struct Routing {
    pub devices: Vec<Device>,
    pub flow: Flow,
    pending: Option<Receiver<Reply>>,
    writing: Option<String>,
    due: Option<Instant>,
    pub page: usize,
    settled: bool,
    locate: bool,
    error: Option<&'static str>,
}
impl Routing {
    pub fn demo(&mut self) {
        self.settled = true;
        let names = match self.flow {
            Flow::Playback => ["Динамики монитора", "Наушники", "Колонки"],
            Flow::Input => [
                "Микрофон гарнитуры",
                "Студийный микрофон",
                "Встроенный микрофон",
            ],
        };
        self.devices = names
            .into_iter()
            .enumerate()
            .map(|(i, name)| Device {
                id: i.to_string(),
                name: crate::i18n::tr(name).into(),
                current: i == 1,
                headphones: i == 1,
            })
            .collect();
    }
    pub fn change_flow(&mut self, next: Flow, preview: bool) {
        if self.flow == next || self.busy() {
            return;
        }
        // Drop the reply channel of any obsolete enumeration. A selection in
        // progress cannot be interrupted or routed to a different endpoint type.
        *self = Self {
            flow: next,
            locate: true,
            ..Default::default()
        };
        if preview {
            self.demo()
        }
    }
    pub fn open(&mut self) {
        self.change_flow(Flow::Playback, false);
        self.locate = true;
        self.due = None;
        self.error = None;
    }
    fn request(&mut self, id: Option<String>) {
        let (tx, rx) = mpsc::channel();
        let flow = self.flow;
        self.writing = id.clone();
        self.pending = Some(rx);
        let _ = thread::Builder::new()
            .name("audio-outputs".into())
            .spawn(move || unsafe {
                if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
                    return;
                }
                let result = if let Some(id) = id {
                    outputs::select(&id, flow).and_then(|_| outputs::list(flow))
                } else {
                    outputs::list(flow)
                };
                CoUninitialize();
                let _ = tx.send(result);
            });
    }
    pub fn step(&mut self, delta: i32) {
        self.locate = false;
        self.page = (self.page as i32 + delta)
            .rem_euclid(self.devices.len().div_ceil(PER_PAGE).max(1) as i32)
            as usize;
    }
    pub fn choose(&mut self, key: &str) {
        if self.writing.is_some() {
            return;
        }
        let Some(id) = self.resolve(key) else { return };
        self.error = None;
        self.locate = true;
        self.request(Some(id));
    }
    fn resolve(&self, key: &str) -> Option<String> {
        // The default multimedia device can still differ from the console default.
        // outputs::select reconciles just those roles that need a change.
        let mut choices = self.devices.iter().filter(|d| tag(&d.id) == key);
        let found = choices.next()?;
        choices.next().is_none().then(|| found.id.clone())
    }
    pub fn busy(&self) -> bool {
        self.writing.is_some()
    }
    pub fn poll(
        &mut self,
        visible: bool,
        now: Instant,
        sound: &mut Sound,
    ) -> (bool, Option<&'static str>) {
        let mut repaint = false;
        let mut message = None;
        if let Some(rx) = &self.pending {
            let reply = match rx.try_recv() {
                Ok(value) => value,
                Err(TryRecvError::Disconnected) => Err("Windows не ответила на запрос звука"),
                Err(TryRecvError::Empty) => return (false, None),
            };
            let write = self.writing.take().is_some();
            self.pending = None;
            self.due = Some(now + Duration::from_millis(if write { 650 } else { 1800 }));
            if write && self.flow == Flow::Playback {
                sound.refresh_output();
            }
            repaint = write || !self.settled;
            self.settled = true;
            match reply {
                Ok(rows) => {
                    repaint |= rows != self.devices || self.error.is_some();
                    self.devices = rows;
                    self.error = None;
                    if self.locate {
                        self.page =
                            self.devices.iter().position(|d| d.current).unwrap_or(0) / PER_PAGE;
                        self.locate = false;
                        repaint = true;
                    }
                    self.page = self
                        .page
                        .min(self.devices.len().saturating_sub(1) / PER_PAGE);
                }
                Err(e) => {
                    if write {
                        message = Some(e);
                    }
                    self.error = Some(e);
                    repaint = true;
                }
            }
        }
        if visible && self.pending.is_none() && self.due.is_none_or(|t| t <= now) {
            self.request(None);
        }
        (repaint, message)
    }
    pub fn draw(&self, ui: &mut Ui, sound: &Sound, review: bool, back: bool) {
        let w = ui.width;
        if back {
            ui.button("out:back", 0., 0., 32., 32., 10., "Назад");
            ui.icon(0., 0., 32., 32., "\u{e76b}", 14., WHITE);
        }
        ui.text(
            if back { 39. } else { 2. },
            0.,
            w - 82.,
            34.,
            "Звук",
            19.,
            WHITE,
            600,
        );
        ui.button("s:close", w - 34., 0., 34., 34., 10., "Закрыть");
        ui.icon(w - 34., 0., 34., 34., "\u{e8bb}", 15., GREY);
        ui.rect(0., 43., w, 44., 15., CARD);
        let vol = if review { 67 } else { sound.volume() };
        let enabled = review || sound.available();
        let muted = !review && sound.muted();
        if enabled && !self.busy() {
            ui.button(
                "s:mute",
                7.,
                48.,
                34.,
                34.,
                10.,
                if muted {
                    "Включить звук"
                } else {
                    "Выключить звук"
                },
            );
        }
        ui.icon(
            7.,
            48.,
            34.,
            34.,
            if muted || vol == 0 {
                "\u{e74f}"
            } else {
                "\u{e767}"
            },
            16.,
            if enabled { WHITE } else { GREY },
        );
        sound::rail(
            ui,
            "m:volume",
            46.,
            54.,
            230.,
            vol as f32 / 100.,
            enabled && !self.busy(),
            muted || !enabled,
            "Громкость",
        );
        let text = if enabled {
            format!("{vol} %")
        } else {
            "—".into()
        };
        ui.center(w - 59., 45., 55., 40., &text, 12., WHITE, 600);
        ui.rect(0., 94., w, 39., 13., 0x66050a14);
        for (i, (flow, id, label, glyph)) in [
            (Flow::Playback, "out:playback", "Вывод звука", "\u{e7f5}"),
            (Flow::Input, "out:input", "Микрофон", "\u{e720}"),
        ]
        .into_iter()
        .enumerate()
        {
            let item_w = (w - 8.) * 0.5;
            let x = 4. + i as f32 * item_w;
            let active = self.flow == flow;
            let color = if active { INK } else { GREY };
            if active {
                ui.rect(x, 98., item_w, 31., 10., ui.accent);
            }
            if !self.busy() {
                ui.button(id, x, 98., item_w, 31., 10., label);
            }
            ui.icon(x + 17., 98., 28., 31., glyph, 15., color);
            ui.text(x + 48., 98., item_w - 51., 31., label, 13., color, 600);
        }
        let pages = self.devices.len().div_ceil(PER_PAGE);
        if pages > 1 {
            for (id, g, x) in [
                ("out:prev", "\u{e76b}", w - 86.),
                ("out:next", "\u{e76c}", w - 26.),
            ] {
                ui.button(id, x, 138., 26., 28., 9., "");
                ui.icon(x, 138., 26., 28., g, 12., WHITE);
            }
            ui.center(
                w - 60.,
                138.,
                34.,
                28.,
                &format!("{}/{}", self.page + 1, pages),
                11.5,
                GREY,
                500,
            );
        }
        let title = if self.busy() {
            "Переключаем устройство…"
        } else if let Some(error) = self.error {
            error
        } else if self.devices.is_empty() && !self.settled {
            "Ищем устройства…"
        } else {
            if self.flow == Flow::Input {
                "Устройство ввода"
            } else {
                "Устройство воспроизведения"
            }
        };
        ui.text(
            4.,
            138.,
            if pages > 1 { w - 95. } else { w - 8. },
            28.,
            title,
            12.4,
            GREY,
            500,
        );
        if self.settled && self.devices.is_empty() {
            ui.center(
                0.,
                193.,
                w,
                30.,
                "Устройства не подключены",
                14.,
                WHITE,
                500,
            );
            ui.center(
                0.,
                221.,
                w,
                30.,
                if self.flow == Flow::Input {
                    "Подключите микрофон"
                } else {
                    "Подключите наушники или колонки"
                },
                12.,
                GREY,
                400,
            );
        }
        for (i, d) in self
            .devices
            .iter()
            .skip(self.page * PER_PAGE)
            .take(PER_PAGE)
            .enumerate()
        {
            let y = 168. + i as f32 * 46.;
            let current = d.current;
            let col = if current { ui.accent } else { GREY };
            ui.rect(0., y, w, 41., 13., if current { 0xff2b273b } else { CARD });
            if !self.busy() {
                ui.raw_button(&tag(&d.id), 0., y, w, 41., 13., &d.name);
            }
            ui.icon(
                8.,
                y,
                30.,
                41.,
                if self.flow == Flow::Input {
                    "\u{e720}"
                } else if d.headphones {
                    "\u{e7f6}"
                } else {
                    "\u{e7f5}"
                },
                16.,
                col,
            );
            ui.raw_text(
                44.,
                y,
                w - 82.,
                41.,
                &d.name,
                13.,
                WHITE,
                if current { 600 } else { 500 },
            );
            if self.writing.as_ref() == Some(&d.id) {
                ui.icon(w - 38., y, 32., 41., "\u{e712}", 16., col);
            } else if current {
                ui.icon(w - 38., y, 32., 41., "\u{e73e}", 15., col);
            }
        }
        for (i, (id, g, t)) in [
            ("m:mixer", "\u{e9d9}", "Микшер"),
            ("out:settings", "\u{e713}", "Параметры"),
        ]
        .into_iter()
        .enumerate()
        {
            let width = (w - 8.) / 2.;
            let x = i as f32 * (width + 8.);
            ui.rect(x, 315., width, 39., 13., CARD);
            ui.button(id, x, 315., width, 39., 13., t);
            ui.icon(x + 9., 315., 30., 39., g, 15., GREY);
            ui.text(x + 45., 315., width - 50., 39., t, 13., WHITE, 500);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn switching_tabs_discards_enumeration_but_not_an_active_write() {
        let mut r = Routing::default();
        r.demo();
        let (tx, rx) = mpsc::channel();
        r.pending = Some(rx);
        r.change_flow(Flow::Input, true);
        assert!(tx.send(Ok(vec![])).is_err());
        assert_eq!(r.flow, Flow::Input);
        assert!(r.devices[0].name.contains("Микрофон"));
        r.writing = Some("test".into());
        r.change_flow(Flow::Playback, true);
        assert_eq!(r.flow, Flow::Input);
        r.writing = None;
        r.open();
        assert_eq!(r.flow, Flow::Playback);
        assert!(r.devices.is_empty());
    }
    #[test]
    fn current_output_can_reconcile_roles_but_ambiguous_picks_are_ignored() {
        let mut r = Routing::default();
        r.demo();
        assert!(r.devices[1].current);
        assert_eq!(r.resolve(&tag("1")).as_deref(), Some("1"));
        assert_eq!(r.resolve(&tag("missing")), None);
        r.devices.push(r.devices[1].clone());
        assert_eq!(r.resolve(&tag("1")), None);
    }
}
