//! Live desktop lifecycle. The panel and the wallpaper have independent
//! message loops and GPU resources. Only the user's chosen local file is
//! passed over the private input pipe. Status never includes a file name.
use crate::{
    config::Config,
    scenery::Scene,
    shell::{self, Screen},
    wall_host::{self, Host},
};
use serde::{Deserialize, Serialize};
use std::{
    io::{BufRead, BufReader, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::*,
    System::{
        Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
        Threading::*,
    },
    UI::WindowsAndMessaging::*,
};
#[path = "wall_files.rs"]
mod files;
#[path = "wall_snow.rs"]
mod overlay;
#[path = "wall_thumbs.rs"]
mod thumbs;
const HEARTBEAT: Duration = Duration::from_secs(2);
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Request {
    serial: u64,
    palette: u8,
    snow: bool,
    speed: u8,
    paused: bool,
    file: Option<PathBuf>,
}
impl Request {
    fn new(cfg: &Config, serial: u64) -> Self {
        Self {
            serial,
            palette: cfg.wallpaper_palette.min(3),
            snow: cfg.snowfall(),
            speed: cfg.wallpaper_speed.min(2),
            paused: cfg.wallpaper_paused,
            file: cfg.wallpaper_file().map(Path::to_owned),
        }
    }
    fn matches(&self, cfg: &Config) -> bool {
        self.palette == cfg.wallpaper_palette
            && self.snow == cfg.snowfall()
            && self.speed == cfg.wallpaper_speed
            && self.paused == cfg.wallpaper_paused
            && self.file.as_deref() == cfg.wallpaper_file()
    }
    fn rate(&self) -> f64 {
        [0.52, 1., 1.72][self.speed.min(2) as usize]
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
enum Phase {
    #[default]
    Off,
    Loading,
    Running,
    Paused,
    Static,
    FileUnavailable,
    DesktopUnavailable,
    RendererUnavailable,
}
#[derive(Default, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Status {
    serial: u64,
    phase: Phase,
    screens: usize,
    moving: usize,
    frames: u64,
    cycles: u32,
    snow_screens: usize,
    under_icons: bool,
}
impl Status {
    fn changed(&self, other: &Self) -> bool {
        self.phase != other.phase
            || self.snow_screens != other.snow_screens
            || self.moving != other.moving
            || self.screens != other.screens
            || self.serial != other.serial
    }
}
struct Worker {
    child: Child,
    tx: Sender<Request>,
    rx: Receiver<Status>,
}
impl Worker {
    fn start(hwnd: HWND) -> Option<Self> {
        let mut child = Command::new(std::env::current_exe().ok()?)
            .arg("--wallpaper")
            .arg(std::process::id().to_string())
            .arg((hwnd.0 as usize).to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn()
            .ok()?;
        let mut output = child.stdin.take()?;
        let input = child.stdout.take()?;
        let (tx, requests) = mpsc::channel::<Request>();
        let (statuses, rx) = mpsc::channel();
        thread::spawn(move || {
            while let Ok(mut next) = requests.recv() {
                while let Ok(more) = requests.try_recv() {
                    next = more;
                }
                if serde_json::to_writer(&mut output, &next).is_err()
                    || output.write_all(b"\n").is_err()
                    || output.flush().is_err()
                {
                    break;
                }
            }
            // Closing the pipe terminates the renderer even if the panel
            // has not yet exited, e.g. when disabling live wallpaper.
        });
        thread::spawn(move || {
            for line in BufReader::new(input).lines().map_while(Result::ok) {
                if let Ok(status) = serde_json::from_str::<Status>(&line)
                    && statuses.send(status).is_err()
                {
                    break;
                }
            }
        });
        Some(Self { child, tx, rx })
    }
}
#[derive(Default)]
pub struct Controller {
    worker: Option<Worker>,
    requested: Option<Request>,
    serial: u64,
    status: Status,
    retry: Option<Instant>,
    failures: u8,
    pub page: usize,
    pub choosing: bool,
    pub from_library: bool,
    pub(crate) thumbnails: thumbs::Book,
    confirmed_file: Option<PathBuf>,
    pub failed_file: Option<PathBuf>,
}
impl Controller {
    pub fn sync(&mut self, hwnd: HWND, cfg: &Config, now: Instant) {
        if !cfg.live_desktop {
            self.worker = None;
            self.requested = None;
            self.status = Status::default();
            self.failed_file = None;
            self.confirmed_file = None;
            self.retry = None;
            self.failures = 0;
            return;
        }
        if self.worker.is_some() && self.requested.as_ref().is_some_and(|s| s.matches(cfg)) {
            return;
        }
        self.retry = None;
        self.serial = self.serial.wrapping_add(1);
        let request = Request::new(cfg, self.serial);
        self.status = Status {
            serial: self.serial,
            phase: Phase::Loading,
            ..Status::default()
        };
        if self.worker.is_none() {
            self.worker = Worker::start(hwnd);
        }
        if self
            .worker
            .as_ref()
            .is_some_and(|w| w.tx.send(request.clone()).is_ok())
        {
            self.requested = Some(request);
        } else {
            self.lost(now);
        }
    }
    fn lost(&mut self, now: Instant) {
        self.worker = None;
        self.requested = None;
        self.status = Status {
            phase: Phase::RendererUnavailable,
            ..Status::default()
        };
        self.failures = self.failures.saturating_add(1);
        self.retry =
            (self.failures <= 3).then_some(now + Duration::from_secs(4 * self.failures as u64));
    }
    pub fn poll(&mut self, hwnd: HWND, cfg: &Config, now: Instant) -> bool {
        if !cfg.live_desktop {
            return false;
        }
        if self.retry.is_some_and(|t| t <= now) {
            self.sync(hwnd, cfg, now);
            return true;
        }
        let Some(w) = &mut self.worker else {
            return false;
        };
        let mut changed = false;
        while let Ok(status) = w.rx.try_recv() {
            if status.serial != self.serial {
                continue;
            }
            if matches!(status.phase, Phase::Running | Phase::Static | Phase::Paused) {
                self.failures = 0;
            }
            changed |= self.status.changed(&status);
            self.status = status;
        }
        if w.child.try_wait().ok().flatten().is_some() {
            self.lost(now);
            return true;
        }
        changed
    }
    /// Called only on a fresh status for the current serial. A broken or
    /// moved file must not replace the last usable choice, even at sign-in.
    pub fn reconcile_file(&mut self, cfg: &mut Config) -> bool {
        if self.status.serial != self.serial
            || !cfg.live_desktop
            || !self.requested.as_ref().is_some_and(|r| r.matches(cfg))
        {
            return false;
        }
        let file = cfg.wallpaper_file();
        match self.status.phase {
            Phase::Running | Phase::Static | Phase::Paused => {
                if self.failed_file.as_deref() == file && file.is_some() {
                    self.failed_file = None;
                }
                self.confirmed_file = file.map(Path::to_owned);
                false
            }
            Phase::FileUnavailable if file.is_some() => {
                self.failed_file = file.map(Path::to_owned);
                cfg.wallpaper_choice = self
                    .confirmed_file
                    .take()
                    .filter(|f| Some(f) != self.failed_file.as_ref())
                    .and_then(|f| cfg.wallpaper_files.iter().position(|v| v == &f));
                cfg.wallpaper_paused = false;
                true
            }
            _ => false,
        }
    }
    pub fn summary(&self, cfg: &Config) -> (&'static str, bool) {
        if !cfg.live_desktop {
            return ("Используется фон Windows", false);
        }
        if self.failed_file.is_some()
            && matches!(
                self.status.phase,
                Phase::Static | Phase::Running | Phase::Paused
            )
        {
            return ("Файл недоступен. Выберите другой в «Мои обои»", true);
        }
        if cfg.snowfall()
            && self.status.snow_screens < self.status.screens
            && matches!(
                self.status.phase,
                Phase::Running | Phase::Static | Phase::Paused
            )
        {
            return ("На части экранов снег недоступен", true);
        }
        match self.status.phase {
            Phase::FileUnavailable => ("Не удалось открыть файл. Выберите другой", true),
            Phase::DesktopUnavailable => ("Ожидание рабочего стола Windows", true),
            Phase::RendererUnavailable => ("Не удалось запустить обои", true),
            Phase::Paused if cfg.wallpaper_paused => ("Анимация приостановлена", false),
            Phase::Paused => ("Рабочий стол закрыт окнами", false),
            Phase::Running if self.status.screens > 1 => {
                ("Анимация на подключённых экранах", false)
            }
            Phase::Static => ("Изображение на рабочем столе", false),
            Phase::Running => ("Анимация включена", false),
            Phase::Loading => ("Подготовка обоев…", false),
            Phase::Off => ("Настройка рабочего стола", false),
        }
    }
    pub fn report(&self, cfg: &Config) -> serde_json::Value {
        let mode = match cfg.wallpaper_file() {
            None => "Scene",
            Some(p) if crate::system::is_video(p) => "Video",
            Some(_) => "Image",
        };
        serde_json::json!({"Enabled":cfg.live_desktop,"Mode":mode,"Palette":cfg.wallpaper_palette,"Speed":cfg.wallpaper_speed,
            "Snow":cfg.snowfall(),"SnowScreens":self.status.snow_screens,
            "Paused":cfg.wallpaper_paused,"LibraryCount":cfg.wallpaper_files.len(),"Worker":self.worker.as_ref().map(|w|w.child.id()),
            "Phase":self.status.phase,"Screens":self.status.screens,"Animating":self.status.moving,
            "UnderIcons":self.status.under_icons,"Frames":self.status.frames,"Loops":self.status.cycles})
    }
}

// The child has no top-level visible window. Every display owns its own
// rendering resources and can be suspended independently of the others.
use crate::video::wall::{Media, Movie};
enum Content {
    Lights(Scene),
    Picture(Arc<files::Photo>),
    Film(Movie),
}
struct Plane {
    // Drop the optional composition tree before the underlying media view
    // and its owning window. Video never restarts when snowfall changes.
    overlay: Option<overlay::Snow>,
    overlay_failed: bool,
    content: Content, // released before the HWND
    host: Host,
    screen: Screen,
    hidden: bool,
    dirty: bool,
    running: bool,
}
impl Plane {
    fn draws_frames(&self) -> bool {
        matches!(&self.content, Content::Lights(_)) || self.overlay.is_some()
    }
    fn draw(&mut self, time: f32, request: &Request) -> bool {
        if !self.host.alive() {
            return false;
        }
        let dirty = std::mem::take(&mut self.dirty);
        if let Content::Lights(scene) = &mut self.content {
            return scene
                .paint_with_snow(time, request.palette, request.snow)
                .is_ok();
        }
        if !request.snow {
            self.overlay = None;
            self.overlay_failed = false;
        }
        // Photo/video frames and transparent particles have independent
        // clocks. In particular, never rescale a 4K photo at 30 Hz.
        if dirty {
            match &mut self.content {
                Content::Picture(photo) => {
                    if !photo.paint(self.host.hwnd(), self.screen) {
                        return false;
                    }
                }
                Content::Film(movie) => movie.paint(),
                Content::Lights(_) => unreachable!(),
            }
        }
        if request.snow {
            self.paint_snow(time);
        }
        true
    }
    fn paint_snow(&mut self, time: f32) {
        if self.overlay_failed {
            return;
        }
        if self.overlay.is_none() {
            self.overlay = overlay::Snow::new(
                self.host.hwnd(),
                self.screen.width as u32,
                self.screen.height as u32,
            )
            .ok();
        }
        if self.overlay.as_mut().is_none_or(|o| o.paint(time).is_err()) {
            self.overlay = None;
            self.overlay_failed = true;
        }
    }
    fn receive(&mut self, msg: &MSG) -> bool {
        if msg.hwnd == self.host.hwnd() && msg.message == WM_PAINT {
            self.dirty = true;
        }
        if let Content::Film(movie) = &mut self.content {
            movie.receive(msg)
        } else {
            false
        }
    }
}
fn covered(screen: Screen) -> bool {
    if screen.covered_fullscreen() || unsafe { GetForegroundWindow() }.is_invalid() {
        return true;
    }
    // Geometry only. This also stops motion under maximized or tiled apps.
    let shell = unsafe { GetShellWindow() };
    for yi in [1, 3, 5, 7, 9] {
        for xi in [1, 3, 5, 7, 9, 11, 13, 15] {
            let p = POINT {
                x: screen.left + screen.width * xi / 16,
                y: screen.top + screen.height * yi / 10,
            };
            let root = unsafe { GetAncestor(WindowFromPoint(p), GA_ROOT) };
            if !root.is_invalid()
                && (root == shell
                    || shell::class(root) == "WorkerW" && shell::pid(root) == shell::pid(shell))
            {
                return false;
            }
        }
    }
    true
}
struct Gallery {
    planes: Vec<Plane>,
    request: Request,
    // Even on an idle desktop the message pump wakes between video frames.
    // Accumulate in double precision so short ticks still count after days.
    clock: f64,
    last: Instant,
    frames: u64,
    shown: bool,
}
impl Gallery {
    fn build(req: &Request, screens: &[Screen], media: &mut Option<Media>) -> Result<Self, Phase> {
        Self::load(req, screens, media, wall_host::prepare, Host::new)
    }
    fn load(
        req: &Request,
        screens: &[Screen],
        media: &mut Option<Media>,
        prepare: impl FnOnce() -> bool,
        make: impl Fn(Screen) -> Option<Host>,
    ) -> Result<Self, Phase> {
        let file = req
            .file
            .as_deref()
            .map(|p| crate::video::wallpaper_source(p).ok_or(Phase::FileUnavailable))
            .transpose()?;
        let mut photo = None;
        if let Some(path) = file.as_deref() {
            if crate::system::is_video(path) {
                if media.is_none() {
                    *media = Media::init();
                }
                if media.is_none() {
                    return Err(Phase::FileUnavailable);
                }
            } else {
                photo = Some(files::Photo::read(path).ok_or(Phase::FileUnavailable)?);
            }
        }
        if screens.is_empty() || !prepare() {
            return Err(Phase::DesktopUnavailable);
        }
        let mut planes = Vec::with_capacity(screens.len());
        for &s in screens {
            let host = make(s).ok_or(Phase::DesktopUnavailable)?;
            let content = if let Some(image) = &photo {
                Content::Picture(image.clone())
            } else if let Some(path) = file.as_deref() {
                Content::Film(Movie::open(path, host.hwnd()).ok_or(Phase::FileUnavailable)?)
            } else {
                Content::Lights(
                    Scene::new(host.hwnd(), s.width as u32, s.height as u32)
                        .map_err(|_| Phase::RendererUnavailable)?,
                )
            };
            planes.push(Plane {
                overlay: None,
                overlay_failed: false,
                content,
                host,
                screen: s,
                dirty: true,
                hidden: covered(s),
                running: false,
            });
        }
        Ok(Self {
            planes,
            request: req.clone(),
            clock: 0.,
            last: Instant::now(),
            frames: 0,
            shown: false,
        })
    }
    fn receive(&mut self, msg: &MSG) -> bool {
        self.planes.iter_mut().any(|p| p.receive(msg))
    }
    fn valid(&self, screens: &[Screen]) -> bool {
        self.planes.len() == screens.len()
            && self
                .planes
                .iter()
                .zip(screens)
                .all(|(p, s)| p.host.valid() && p.screen == *s)
    }
    fn show(&mut self) -> Result<(), Phase> {
        if self.shown {
            return Ok(());
        }
        if self
            .planes
            .iter()
            .any(|p| matches!(&p.content,Content::Film(m) if !m.ready))
        {
            return Ok(());
        }
        for p in &mut self.planes {
            if let Content::Lights(scene) = &mut p.content {
                scene
                    .paint_with_snow(self.clock as f32, self.request.palette, self.request.snow)
                    .map_err(|_| Phase::RendererUnavailable)?;
            }
            if self.request.snow && self.request.file.is_some() {
                p.paint_snow(self.clock as f32);
            }
            if !p.host.show() {
                return Err(Phase::DesktopUnavailable);
            }
            if !p.draw(self.clock as f32, &self.request) {
                return Err(Phase::RendererUnavailable);
            }
        }
        self.shown = true;
        Ok(())
    }
    fn tick(&mut self, now: Instant, moving: bool) {
        let delta = now
            .saturating_duration_since(self.last)
            .as_secs_f64()
            .min(0.10);
        self.last = now;
        if moving && !self.request.paused {
            self.clock += delta * self.request.rate();
        }
    }
    fn step(&mut self, probe: bool, frame_due: bool) -> Result<(), Phase> {
        self.tick(Instant::now(), self.planes.iter().any(|p| p.running));
        for p in &mut self.planes {
            if !p.host.alive() {
                return Err(Phase::DesktopUnavailable);
            }
            if probe {
                p.hidden = covered(p.screen);
            }
            let visible = !self.request.paused && !p.hidden;
            p.running = visible
                && (!matches!(&p.content, Content::Picture(_))
                    || (self.request.snow && !p.overlay_failed));
            if let Content::Film(movie) = &mut p.content
                && !movie.advance(p.running)
            {
                return Err(Phase::FileUnavailable);
            }
            if self.shown && (p.dirty || frame_due && p.running && p.draws_frames()) {
                if !p.draw(self.clock as f32, &self.request) {
                    return Err(Phase::RendererUnavailable);
                }
                self.frames = self.frames.saturating_add(1);
            }
        }
        self.show()
    }
    fn status(&self) -> Status {
        let moving = self.planes.iter().filter(|p| p.running).count();
        let phase = if !self.shown {
            Phase::Loading
        } else if matches!(&self.planes[0].content, Content::Picture(_))
            && !self.planes.iter().any(Plane::draws_frames)
        {
            Phase::Static
        } else if moving > 0 {
            Phase::Running
        } else {
            Phase::Paused
        };
        let cycles = if let Content::Film(m) = &self.planes[0].content {
            m.cycles
        } else {
            0
        };
        Status {
            serial: self.request.serial,
            phase,
            screens: self.planes.len(),
            moving,
            frames: self.frames,
            cycles,
            snow_screens: if self.request.snow && self.shown {
                self.planes.iter().filter(|p| p.draws_frames()).count()
            } else {
                0
            },
            under_icons: self.shown && self.planes.iter().all(|p| p.host.valid()),
        }
    }
    fn running_gpu(&self) -> bool {
        self.planes.iter().any(|p| p.running && p.draws_frames())
    }
}

fn set_failure(
    error: Phase,
    pending: &mut Option<Gallery>,
    failure: &mut Option<Phase>,
    retry: &mut Option<Instant>,
) {
    *pending = None;
    *failure = Some(error);
    *retry = match error {
        Phase::DesktopUnavailable => Some(Instant::now() + Duration::from_secs(2)),
        Phase::RendererUnavailable => Some(Instant::now() + Duration::from_secs(15)),
        _ => None,
    };
}
struct Parent(HANDLE, HWND, u32);
impl Parent {
    fn connect(owner: u32, window: usize) -> Option<Self> {
        let h = HWND(window as _);
        if window == 0
            || owner == 0
            || shell::pid(h) != owner
            || shell::class(h) != "Orbita.Rust.Desktop.2"
        {
            return None;
        }
        let process = unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                false,
                owner,
            )
        }
        .ok()?;
        let parent = Self(process, h, owner);
        shell::is_peer(process).then_some(parent)
    }
    fn alive(&self) -> bool {
        unsafe { WaitForSingleObject(self.0, 0) == WAIT_TIMEOUT && shell::pid(self.1) == self.2 }
    }
}
impl Drop for Parent {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
fn inputs() -> Receiver<Request> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            let Ok(item) = serde_json::from_str::<Request>(&line) else {
                break;
            };
            if tx.send(item).is_err() {
                break;
            }
        }
    });
    rx
}
fn publish(status: &Status) -> bool {
    let mut out = std::io::stdout().lock();
    serde_json::to_writer(&mut out, status).is_ok()
        && out.write_all(b"\n").is_ok()
        && out.flush().is_ok()
}
pub fn run(owner: u32, window: usize) {
    let Some(parent) = Parent::connect(owner, window) else {
        return;
    };
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    if unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_err() {
        return;
    }
    worker(parent, inputs());
    unsafe {
        CoUninitialize();
    }
}
fn worker(parent: Parent, commands: Receiver<Request>) {
    let mut media = None;
    let mut active: Option<Gallery> = None;
    let mut pending: Option<Gallery> = None;
    let mut message = MSG::default();
    let mut probe_due = Instant::now();
    let mut heartbeat = probe_due;
    let mut next_frame = probe_due;
    let mut layout_due = probe_due;
    let mut layout = Screen::all();
    let mut failure = None;
    let mut retry = None;
    let mut announced = Status::default();
    let mut period = Duration::from_secs_f64(1. / 30.);
    let Ok(mut request) = commands.recv_timeout(Duration::from_secs(8)) else {
        return;
    };
    let mut apply = true;
    while parent.alive() {
        let start = Instant::now();
        for _ in 0..96 {
            if !unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
                break;
            }
            if message.message == WM_QUIT {
                return;
            }
            if pending.as_mut().is_some_and(|g| g.receive(&message))
                || active.as_mut().is_some_and(|g| g.receive(&message))
            {
                continue;
            }
            if message.message == WM_DISPLAYCHANGE {
                layout_due = start;
            }
            unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        loop {
            match commands.try_recv() {
                Ok(next) => {
                    request = next;
                    apply = true;
                }
                Err(TryRecvError::Disconnected) => return,
                Err(TryRecvError::Empty) => break,
            }
        }
        let probe = start >= probe_due;
        if probe {
            probe_due = start + Duration::from_millis(570);
        }
        if start >= layout_due {
            layout_due = start + Duration::from_secs(2);
            let mut power = SYSTEM_POWER_STATUS::default();
            let slow = unsafe { GetSystemPowerStatus(&mut power) }.is_ok()
                && (power.ACLineStatus == 0 || power.SystemStatusFlag == 1);
            period = Duration::from_secs_f64(if slow { 1. / 15. } else { 1. / 30. });
            let current = Screen::all();
            if current != layout
                || active.as_ref().is_some_and(|g| !g.valid(&current))
                || pending.as_ref().is_some_and(|g| !g.valid(&current))
            {
                layout = current;
                active = None;
                pending = None;
                apply = true;
            }
        }
        if apply || retry.is_some_and(|t| start >= t) {
            apply = false;
            retry = None;
            failure = None;
            if let Some(g) = active.as_mut().filter(|g| g.request.file == request.file) {
                pending = None;
                g.request = request.clone();
                for p in &mut g.planes {
                    p.dirty = true;
                }
            } else if let Some(g) = pending.as_mut().filter(|g| g.request.file == request.file) {
                g.request = request.clone();
            } else {
                pending = None;
                match Gallery::build(&request, &layout, &mut media) {
                    Ok(g) => pending = Some(g),
                    Err(e) => set_failure(e, &mut pending, &mut failure, &mut retry),
                }
            }
            heartbeat = start;
        }
        if let Some(g) = pending.as_mut() {
            if let Err(e) = g.step(probe, true) {
                set_failure(e, &mut pending, &mut failure, &mut retry);
                heartbeat = start;
            } else if g.shown {
                active = pending.take();
                heartbeat = start;
            }
        }
        if let Some(g) = active.as_mut()
            && let Err(e) = g.step(probe, start >= next_frame)
        {
            active = None;
            if pending.is_none() {
                set_failure(e, &mut pending, &mut failure, &mut retry);
            }
            heartbeat = start;
        }
        if start >= heartbeat || probe {
            let mut status = active.as_ref().map(Gallery::status).unwrap_or_default();
            status.serial = request.serial;
            if let Some(e) = failure {
                status.phase = e;
            } else if pending.is_some() {
                status.phase = Phase::Loading;
            }
            if start >= heartbeat || status.changed(&announced) {
                if !publish(&status) {
                    return;
                }
                announced = status;
                heartbeat = Instant::now() + HEARTBEAT;
            }
        }
        // Window messages can wake the thread well before a frame is due.
        // Never redraw continuously while Explorer or the movie posts events.
        let wake = if active.as_ref().is_some_and(Gallery::running_gpu) {
            if start >= next_frame {
                next_frame = if start.duration_since(next_frame) >= period {
                    start + period
                } else {
                    next_frame + period
                };
            }
            next_frame
        } else {
            next_frame = start;
            start + Duration::from_millis(if pending.is_some() { 35 } else { 175 })
        };
        let wait = wake
            .saturating_duration_since(Instant::now())
            .as_micros()
            .div_ceil(1000)
            .max(1) as u32;
        unsafe {
            let _ = MsgWaitForMultipleObjectsEx(
                Some(&[parent.0]),
                wait,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            );
        }
    }
}
#[cfg(feature = "review")]
#[path = "wall_checks.rs"]
mod checks;
#[cfg(feature = "review")]
pub(crate) use checks::exercise as check_private_layers;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_file_keeps_library_and_restores_last_good_choice() {
        let mut cfg = Config::default();
        cfg.live_desktop = true;
        cfg.wallpaper_files = vec!["ok.jpg".into(), "moved.mp4".into()];
        cfg.wallpaper_choice = Some(0);
        let mut w = Controller {
            serial: 3,
            requested: Some(Request::new(&cfg, 3)),
            status: Status {
                phase: Phase::Static,
                serial: 3,
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(!w.reconcile_file(&mut cfg));
        cfg.wallpaper_choice = Some(1);
        w.serial = 4;
        w.requested = Some(Request::new(&cfg, 4));
        w.status.phase = Phase::FileUnavailable;
        assert!(!w.reconcile_file(&mut cfg)); // late reply
        w.status.serial = 4;
        assert!(w.reconcile_file(&mut cfg));
        assert_eq!(cfg.wallpaper_choice, Some(0));
        assert_eq!(w.failed_file.as_ref(), Some(&cfg.wallpaper_files[1]));
        assert!(!w.reconcile_file(&mut cfg));
        w.requested = Some(Request::new(&cfg, 4));
        assert!(w.reconcile_file(&mut cfg)); // no files left that work
        assert_eq!(cfg.wallpaper_choice, None);
        assert!(cfg.live_desktop);
        assert_eq!(cfg.wallpaper_files.len(), 2);
    }
    #[test]
    fn snow_is_opt_in_for_old_profiles_and_follows_the_selected_background() {
        let mut cfg: Config =
            serde_json::from_str(r#"{"LiveDesktop":true,"WallpaperPalette":0}"#).unwrap();
        let old = Request::new(&cfg, 1);
        assert!(old.matches(&cfg) && !old.snow);
        cfg.wallpaper_palette = 3;
        let winter = Request::new(&cfg, 2);
        assert!(winter.snow && winter.palette == 3);
        cfg.wallpaper_palette = 0;
        assert!(old.matches(&cfg));
        cfg.wallpaper_files = vec!["demo.mp4".into()];
        cfg.wallpaper_choice = Some(0);
        cfg.wallpaper_paused = true;
        cfg.toggle_snowfall();
        let clip = Request::new(&cfg, 3);
        assert!(clip.paused && clip.snow);
        cfg.toggle_snowfall();
        assert!(cfg.wallpaper_paused && !clip.matches(&cfg));
        cfg.wallpaper_palette = 3;
        assert!(!cfg.snowfall());
        cfg.wallpaper_choice = None;
        assert!(cfg.snowfall());
        cfg.toggle_snowfall();
        let saved = serde_json::to_string(&cfg).unwrap();
        let read: Config = serde_json::from_str(&saved).unwrap();
        assert!(!read.snowfall() && read.wallpaper_palette == 3 && read.wallpaper_paused);
        assert!(Request::new(&cfg, 4).matches(&read));
    }
    #[test]
    fn short_ticks_still_advance_a_long_running_desktop() {
        let start = 2. * 24. * 60. * 60.;
        let mut gallery = Gallery {
            planes: vec![],
            request: Request::new(&Config::default(), 1),
            clock: start,
            last: Instant::now(),
            frames: 0,
            shown: false,
        };
        // At this magnitude adding 1ms directly to the f32 shader clock
        // would round back to the same value at every tick.
        for _ in 0..1000 {
            gallery.tick(gallery.last + Duration::from_millis(1), true);
        }
        assert!((gallery.clock - start - 1.).abs() < 0.00001);
        assert!(gallery.clock as f32 > start as f32);
        let before = gallery.clock;
        gallery.tick(gallery.last + Duration::from_millis(50), false);
        gallery.request.paused = true;
        gallery.tick(gallery.last + Duration::from_millis(50), true);
        assert_eq!(gallery.clock, before);
        gallery.request.paused = false;
        gallery.tick(gallery.last + Duration::from_secs(8), true);
        assert_eq!(gallery.clock, before + 0.1);
    }
    #[test]
    fn speed_has_three_distinct_levels() {
        let mut cfg = Config::default();
        for (i, speed) in [0.52, 1., 1.72].into_iter().enumerate() {
            cfg.wallpaper_speed = i as u8;
            let req = Request::new(&cfg, 8);
            assert_eq!(req.rate(), speed);
            assert!(req.matches(&cfg));
            cfg.wallpaper_paused = !cfg.wallpaper_paused;
            assert!(!req.matches(&cfg));
        }
    }
    #[test]
    fn health_does_not_log_custom_names() {
        let mut cfg = Config::default();
        cfg.live_desktop = true;
        cfg.wallpaper_files = vec![PathBuf::from(r"D:\Gallery\Example Clip.mp4")];
        cfg.wallpaper_choice = Some(0);
        let status = Controller::default().report(&cfg);
        assert_eq!(status["Mode"], "Video");
        assert!(!status.to_string().contains("Example"));
    }
}
