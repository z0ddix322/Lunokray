//! Device information is kept in memory only. Neither rendering nor input waits
//! for WinRT, WMI or DDC/CI. A slow driver cannot create a queue of writes.
mod display;
mod headset;
mod panel;
mod status;

use crate::shell::Screen;
use std::{
    sync::mpsc::{self, Receiver, Sender, TryRecvError},
    thread,
    time::{Duration, Instant},
};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};

const STATUS_PERIOD: Duration = Duration::from_secs(5);
const READ_PERIOD: Duration = Duration::from_secs(12);
const RETRY_PERIOD: Duration = Duration::from_secs(24);
const CACHE_LIFETIME: Duration = Duration::from_secs(15);
const IO_TIMEOUT: Duration = Duration::from_secs(5);
const WRITE_INTERVAL: Duration = Duration::from_millis(140);

#[derive(Clone, Default, PartialEq, Eq)]
pub struct State {
    pub brightness: Option<u8>,
    pub reading: bool,
    pub brightness_error: Option<&'static str>,
    pub wifi: Option<bool>,
    pub ssid: Option<String>,
    pub band: Option<&'static str>,
    // Determined once at startup, independent of mains power and accessories.
    pub portable: bool,
    pub battery: Option<bool>,
    pub charge: Option<u8>,
    pub charging: Option<bool>,
    pub ac: Option<bool>,
    pub headset: Option<String>,
    pub headset_charge: Option<u8>,
}

impl State {
    fn preview() -> Self {
        Self {
            brightness: Some(72),
            wifi: Some(true),
            ssid: Some(crate::i18n::pick("Дом", "Studio", "工作室").into()),
            band: Some("5 ГГц"),
            portable: true,
            battery: Some(true),
            charge: Some(84),
            charging: Some(true),
            ac: Some(true),
            headset: Some(crate::i18n::pick("Наушники", "Headphones", "耳机").into()),
            headset_charge: Some(65),
            ..Self::default()
        }
    }

    fn replace_status(&mut self, mut status: Self) -> bool {
        status.portable = self.portable;
        status.brightness = self.brightness;
        status.reading = self.reading;
        status.brightness_error = self.brightness_error;
        if *self == status {
            return false;
        }
        *self = status;
        true
    }
}

// One outstanding request. All device handles and COM objects stay on the
// worker. Dropping the sender stops the idle thread without joining on the UI.
struct Worker<Q, R> {
    tx: Sender<Q>,
    rx: Receiver<R>,
    started: Option<Instant>,
}

impl<Q: Send + 'static, R: Send + 'static> Worker<Q, R> {
    fn new(name: &str, run: fn(Q) -> R) -> Self {
        let (tx, requests) = mpsc::channel();
        let (results, rx) = mpsc::channel();
        let _ = thread::Builder::new().name(name.into()).spawn(move || {
            let com = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok();
            for job in requests {
                if results.send(run(job)).is_err() {
                    break;
                }
            }
            if com {
                unsafe { RoUninitialize() };
            }
        });
        Self {
            tx,
            rx,
            started: None,
        }
    }

    fn start(&mut self, job: Q, now: Instant) -> bool {
        if self.started.is_some() || self.tx.send(job).is_err() {
            return false;
        }
        self.started = Some(now);
        true
    }

    fn poll(&mut self) -> Option<(Instant, R)> {
        let start = self.started?;
        let reply = match self.rx.try_recv() {
            Ok(reply) => reply,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => {
                self.started = None;
                return None;
            }
        };
        self.started = None;
        Some((start, reply))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Bounds {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl From<Screen> for Bounds {
    fn from(s: Screen) -> Self {
        Self {
            x: s.left,
            y: s.top,
            w: s.width,
            h: s.height,
        }
    }
}

struct Write {
    path: String,
    percent: u8,
    at: Instant,
}

struct Request {
    bounds: Bounds,
    write: Option<Write>,
}

type Brightness = Result<(String, u8), &'static str>;
type Reply = (Bounds, Brightness);

pub struct Devices {
    pub state: State,
    preview: bool,
    open: bool,
    status: Option<Worker<(), State>>,
    display: Option<Worker<Request, Reply>>,
    status_at: Option<Instant>,
    refresh_status: bool,
    display_at: Option<Instant>,
    screen: Option<Bounds>,
    path: Option<String>,
    pending: Option<Write>,
    last_write: Option<Instant>,
}

fn due(now: Instant, last: Option<Instant>, period: Duration) -> bool {
    last.is_none_or(|t| now.duration_since(t) >= period)
}

impl Devices {
    pub fn new(preview: bool) -> Self {
        Self {
            state: if preview {
                State::preview()
            } else {
                status::initial_state()
            },
            preview,
            open: false,
            status: None,
            display: None,
            status_at: None,
            refresh_status: false,
            display_at: None,
            screen: None,
            path: None,
            pending: None,
            last_write: None,
        }
    }

    /// Call on opening, on a screen change and from the regular UI tick.
    /// The closed state only drains outstanding work and expires cached data.
    pub fn tick(&mut self, screen: Screen, open: bool) -> bool {
        self.tick_with_strip(screen, open, false)
    }
    pub fn tick_with_strip(&mut self, screen: Screen, open: bool, strip: bool) -> bool {
        self.open = open;
        if self.preview {
            self.screen = Some(screen.into());
            return false;
        }
        if !open && !strip && self.screen.is_none() && self.status.is_none() {
            return false;
        }
        let now = Instant::now();
        let mut changed = self.update_status_for(now, strip);
        let bounds = screen.into();
        if open && self.screen != Some(bounds) {
            self.screen = Some(bounds);
            self.reset_display(true);
            changed = true;
        }

        if let Some((started, (source, result))) = self.display.as_mut().and_then(Worker::poll) {
            if self.screen != Some(source) {
                // A slow previous display must not postpone probing the new one.
                self.display_at = None;
            } else if now.duration_since(started) >= IO_TIMEOUT {
                changed |= self.accept(Err("Монитор не отвечает"), now);
            } else {
                changed |= self.accept(result, now);
            }
        }
        if let Some(started) = self.display.as_ref().and_then(|d| d.started) {
            if now.duration_since(started) >= IO_TIMEOUT && self.state.brightness_error.is_none() {
                changed |= self.accept(Err("Монитор не отвечает"), now);
            }
            return changed;
        }
        if self.pending.is_some() && due(now, self.last_write, WRITE_INTERVAL) {
            // Complete the last explicit gesture even if the popup just closed.
            if let Some(screen) = self.screen {
                let write = self.pending.take();
                self.last_write = Some(now);
                changed |= self.submit(
                    Request {
                        bounds: screen,
                        write,
                    },
                    now,
                );
            }
        } else if open && self.pending.is_none() {
            let delay = if self.state.brightness_error.is_some() {
                RETRY_PERIOD
            } else {
                READ_PERIOD
            };
            if due(now, self.display_at, delay) {
                if due(now, self.display_at, CACHE_LIFETIME) {
                    self.reset_display(true);
                    changed = true;
                }
                changed |= self.submit(
                    Request {
                        bounds,
                        write: None,
                    },
                    now,
                );
            }
        } else if !open
            && self.pending.is_none()
            && self.screen.is_some()
            && due(now, self.display_at, CACHE_LIFETIME)
        {
            self.screen = None;
            self.reset_display(false);
        }
        changed
    }

    /// Discard a sample that predates a confirmed radio change. The new
    /// connection (if any) must be reported by Windows on the next poll.
    pub fn radio_changed(&mut self, wifi: bool) {
        if self.preview {
            return;
        }
        self.refresh_status = true;
        if wifi {
            self.state.wifi = Some(false);
            self.state.band = None;
            self.state.ssid = None;
        } else {
            self.state.headset = None;
            self.state.headset_charge = None;
        }
    }

    fn update_status_for(&mut self, now: Instant, strip: bool) -> bool {
        let mut changed = false;
        if let Some((started, result)) = self.status.as_mut().and_then(Worker::poll)
            && !self.refresh_status
            && now.duration_since(started) < CACHE_LIFETIME
        {
            self.status_at = Some(started);
            changed = self.state.replace_status(result);
        }
        if self.status_at.is_some() && due(now, self.status_at, CACHE_LIFETIME) {
            self.status_at = None;
            changed |= self.state.replace_status(State::default());
        }
        if (self.open || strip)
            && (self.refresh_status
                || due(
                    now,
                    self.status_at,
                    if self.open {
                        STATUS_PERIOD
                    } else {
                        Duration::from_secs(10)
                    },
                ))
        {
            let worker = self
                .status
                .get_or_insert_with(|| Worker::new("devices", status::probe));
            if worker.started.is_none() {
                self.refresh_status = false;
                if !worker.start((), now) {
                    self.status_at = Some(now);
                    changed |= self.state.replace_status(State::default());
                }
            }
        }
        changed
    }

    fn reset_display(&mut self, reading: bool) {
        self.display_at = None;
        self.path = None;
        self.pending = None;
        self.state.brightness = None;
        self.state.brightness_error = None;
        self.state.reading = reading;
    }

    fn accept(&mut self, result: Brightness, now: Instant) -> bool {
        let before = (
            self.state.brightness,
            self.state.reading,
            self.state.brightness_error,
        );
        self.display_at = Some(now);
        self.state.reading = false;
        match result {
            Ok((path, value)) => {
                if self.pending.as_ref().is_some_and(|p| p.path != path) {
                    self.pending = None;
                }
                // During a drag, keep the newest requested value on screen.
                if self.pending.is_none() {
                    self.state.brightness = Some(value);
                }
                self.path = Some(path);
                self.state.brightness_error = None;
            }
            Err(error) => {
                self.pending = None;
                self.path = None;
                self.state.brightness = None;
                self.state.brightness_error = Some(error);
            }
        }
        before
            != (
                self.state.brightness,
                self.state.reading,
                self.state.brightness_error,
            )
    }

    fn submit(&mut self, job: Request, now: Instant) -> bool {
        let worker = self
            .display
            .get_or_insert_with(|| Worker::new("brightness", display::probe));
        if worker.start(job, now) {
            return false;
        }
        self.accept(Err("Яркость недоступна"), now)
    }

    /// Only call in response to a user gesture. A passive refresh never creates
    /// a Write, and intermediate drag positions replace each other in memory.
    pub fn set_brightness(&mut self, screen: Screen, percent: u8) -> bool {
        if !self.open
            || self.screen != Some(screen.into())
            || percent > 100
            || self.state.brightness.is_none_or(|level| level == percent)
        {
            return false;
        }
        if !self.preview {
            let Some(path) = self.path.clone() else {
                return false;
            };
            self.pending = Some(Write {
                path,
                percent,
                at: Instant::now(),
            });
        }
        self.state.brightness = Some(percent);
        true
    }
}

fn wide(text: &[u16]) -> String {
    let end = text.iter().position(|&c| c == 0).unwrap_or(text.len());
    String::from_utf16_lossy(&text[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(x: i32) -> Screen {
        Screen {
            left: x,
            width: 1920,
            height: 1080,
            dpi: 1.0,
            ..Default::default()
        }
    }

    fn stub<Q, R>() -> (Worker<Q, R>, Receiver<Q>, Sender<R>) {
        let (tx, requests) = mpsc::channel();
        let (results, rx) = mpsc::channel();
        (
            Worker {
                tx,
                rx,
                started: None,
            },
            requests,
            results,
        )
    }

    #[test]
    fn preview_and_closed_popup_do_not_start_device_workers() {
        let a = screen(0);
        let mut demo = Devices::new(true);
        demo.tick(a, true);
        assert!(demo.set_brightness(a, 50));
        assert_eq!(demo.state.brightness, Some(50));
        assert!(demo.status.is_none() && demo.display.is_none() && demo.pending.is_none());
        let mut real = Devices::new(false);
        assert!(!real.tick(a, false));
        assert!(!real.set_brightness(a, 50));
        assert!(real.status.is_none() && real.display.is_none());
    }

    #[test]
    fn changing_screens_ignores_late_reads_and_coalesces_only_explicit_writes() {
        let (a, b) = (screen(0), screen(-1920));
        let mut devices = Devices::new(false);
        let (status, _read_status, _reply_status) = stub();
        let (display, requests, replies) = stub();
        devices.status = Some(status);
        devices.display = Some(display);
        devices.tick(a, true);
        assert!(requests.try_recv().unwrap().write.is_none());
        assert!(!devices.set_brightness(a, 25));
        devices.tick(b, true);
        assert!(replies.send((a.into(), Ok(("old".into(), 80)))).is_ok());
        devices.tick(b, true);
        assert!(devices.state.reading && devices.state.brightness.is_none());
        assert!(requests.try_recv().unwrap().write.is_none());
        assert!(replies.send((b.into(), Ok(("new".into(), 60)))).is_ok());
        devices.tick(b, true);
        assert_eq!(devices.state.brightness, Some(60));
        assert!(requests.try_recv().is_err());
        assert!(!devices.set_brightness(a, 20));
        assert!(!devices.set_brightness(b, 255));
        assert!(devices.set_brightness(b, 40));
        assert!(devices.set_brightness(b, 32));
        devices.tick(b, true);
        let write = requests.try_recv().unwrap().write.unwrap();
        assert_eq!((write.path.as_str(), write.percent), ("new", 32));
        assert!(devices.set_brightness(b, 27));
        assert!(replies.send((b.into(), Ok(("new".into(), 32)))).is_ok());
        devices.last_write = Some(Instant::now());
        devices.tick(b, true);
        assert!(requests.try_recv().is_err());
        assert_eq!(devices.state.brightness, Some(27));
        devices.last_write = Some(Instant::now() - WRITE_INTERVAL);
        devices.tick(b, false);
        assert_eq!(requests.try_recv().unwrap().write.unwrap().percent, 27);
        assert!(!devices.set_brightness(b, 45));
    }

    #[test]
    fn a_radio_change_discards_an_in_flight_sample_without_affecting_the_other_radio() {
        let mut d = Devices::new(false);
        let (worker, requests, results) = stub();
        d.status = Some(worker);
        d.open = true;
        d.state = State::preview();
        d.update_status_for(Instant::now(), false);
        assert!(requests.try_recv().is_ok());
        d.radio_changed(true);
        assert!(results.send(State::preview()).is_ok());
        d.update_status_for(Instant::now(), false);
        assert!(requests.try_recv().is_ok());
        assert_eq!(d.state.ssid, None);
        assert_eq!(d.state.band, None);
        assert_eq!(d.state.headset_charge, Some(65));
        d.radio_changed(false);
        assert_eq!(d.state.headset, None);
        assert_eq!(d.state.headset_charge, None);
        assert_eq!(d.state.brightness, Some(72));
    }

    #[test]
    #[ignore = "Read-only hardware check on attached screens. No names or values logged."]
    fn read_current_displays_and_status() {
        let screens = Screen::all();
        assert!(!screens.is_empty());
        for (i, s) in screens.into_iter().enumerate() {
            let mut d = Devices::new(false);
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(8) {
                d.tick(s, true);
                if !d.state.reading && d.status_at.is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            let state = &d.state;
            assert!(state.brightness.is_none_or(|v| v <= 100));
            assert!(state.charge.is_none_or(|v| v <= 100));
            assert!(state.headset_charge.is_none_or(|v| v <= 100));
            assert!(d.pending.is_none() && d.last_write.is_none());
            println!(
                "screen={i} status={} brightness={} wifi={} band={} battery={} headset={} headset_charge={} waited_ms={} error={}",
                d.status_at.is_some(),
                state.brightness.is_some(),
                state.wifi.is_some_and(|on| on),
                state.band.is_some(),
                state.charge.is_some(),
                state.headset.is_some(),
                state.headset_charge.is_some(),
                start.elapsed().as_millis(),
                state.brightness_error.unwrap_or("none")
            );
            d.tick(s, false);
        }
    }

    #[test]
    fn a_failed_write_disables_the_slider_and_discards_the_next_sample() {
        let mut d = Devices::new(false);
        d.open = true;
        d.screen = Some(screen(0).into());
        d.accept(Ok(("A".into(), 20)), Instant::now());
        assert!(d.set_brightness(screen(0), 30));
        d.accept(Err("Нет связи"), Instant::now());
        assert!(d.pending.is_none() && d.path.is_none());
        assert_eq!(d.state.brightness, None);
        assert_eq!(d.state.brightness_error, Some("Нет связи"));
        assert!(!d.set_brightness(screen(0), 40));
    }
}
