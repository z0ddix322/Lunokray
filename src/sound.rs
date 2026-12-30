//! Native audio controls. System media, audio and lyrics I/O are isolated
//! from rendering. Only the explicit LRC picker needs its own STA thread.
mod lrc;
mod lrclib;
mod lyrics;
mod meter;
mod mini;
pub(crate) use mini::video_target;

use crate::localvideo;
use crate::ui::{Cmd, Event, GREY, Image, Kind, Ui, WHITE};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::{BTreeMap, VecDeque};
use std::hash::{DefaultHasher, Hasher};
use std::io::{self, Read, Write};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::ptr::null;
use std::sync::{
    Arc, Mutex,
    mpsc::{self, Receiver, RecvTimeoutError, Sender},
};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::{Error, Interface, PWSTR, Result as WinResult, w};

use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform,
    ColorManagementMode, ExifOrientationMode,
};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Media::{MediaPlaybackAutoRepeatMode as Repeat, MediaPlaybackType};
use windows::Storage::Streams::IRandomAccessStreamReference;
use windows::Win32::Foundation::{CloseHandle, E_ABORT};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_METRICS, DWriteCreateFactory, IDWriteFactory,
};
use windows::Win32::Media::Audio::{
    Endpoints::IAudioEndpointVolume, IAudioSessionControl2, IAudioSessionManager2, IMMDevice,
    IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, eMultimedia, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};

struct Apartment;
impl Apartment {
    fn new() -> WinResult<Self> {
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED)?;
        }
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() }
    }
}

#[derive(Clone, Default, PartialEq)]
struct Levels {
    endpoint: Option<Arc<str>>,
    volume: i32,
    muted: bool,
}
enum AudioRequest {
    Refresh(u64),
    Peak(meter::Request),
    Volume(Arc<str>, i32, u64),
    Mute(Arc<str>, bool, u64),
    App(Arc<str>, u32, i32),
    Quit,
}

// Keep the endpoint ID in process. A level from the previous output must never
// be applied to newly connected headphones, even when requests are coalesced.
#[derive(Default)]
struct AudioBatch {
    peak: Option<meter::Request>,
    endpoint: Option<Arc<str>>,
    volume: Option<i32>,
    mute: Option<bool>,
    apps: BTreeMap<u32, i32>,
}
impl AudioBatch {
    fn target(&mut self, endpoint: Arc<str>) {
        if self.endpoint.as_ref() != Some(&endpoint) {
            *self = Self {
                endpoint: Some(endpoint),
                ..Self::default()
            };
        }
    }
    fn for_device(&self, id: &str) -> Option<&Self> {
        (self.endpoint.as_deref() == Some(id)).then_some(self)
    }
    fn push(&mut self, request: AudioRequest, revision: &mut u64) -> bool {
        match request {
            AudioRequest::Peak(request) => self.peak = Some(request),
            AudioRequest::Volume(id, v, seq) => {
                self.target(id);
                self.volume = Some(v);
                *revision = seq;
            }
            AudioRequest::Mute(id, m, seq) => {
                self.target(id);
                self.mute = Some(m);
                *revision = seq;
            }
            AudioRequest::App(id, pid, delta) => {
                self.target(id);
                let entry = self.apps.entry(pid).or_default();
                *entry = (*entry + delta).clamp(-100, 100);
            }
            AudioRequest::Refresh(seq) => {
                *self = Self::default();
                *revision = seq;
            }
            AudioRequest::Quit => return false,
        }
        true
    }
}

#[derive(Default)]
struct VolumeDrag(Option<Arc<str>>);
impl VolumeDrag {
    fn accepts(&mut self, kind: &Kind, endpoint: Option<&Arc<str>>) -> bool {
        match kind {
            Kind::Down => self.0 = endpoint.cloned(),
            Kind::Drag => return endpoint.is_some() && self.0.as_ref() == endpoint,
            Kind::Up => return self.0.take().as_ref() == endpoint && endpoint.is_some(),
            _ => {}
        }
        endpoint.is_some()
    }
}
enum Update {
    Audio(Levels, u64),
    Media(Track),
    Toast(String),
    Episode(u64, EpisodeReply),
    Backdrop(Arc<Cover>),
}
fn note(tx: &Sender<Update>, message: impl Into<String>) {
    let _ = tx.send(Update::Toast(message.into()));
}

fn process_image(pid: u32) -> Option<String> {
    // Limit this lookup to the requested PID and processes owning a render session.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut path = vec![0u16; 32768];
        let mut len = path.len() as u32;
        let result = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_FORMAT(0),
            PWSTR(path.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(handle);
        result.ok()?;
        if len == 0 || len as usize > path.len() {
            return None;
        }
        Some(String::from_utf16_lossy(&path[..len as usize]).to_lowercase())
    }
}
fn percent(value: f32) -> i32 {
    (value * 100.).round().clamp(0., 100.) as i32
}

fn session_volumes(device: &IMMDevice) -> WinResult<Vec<(u32, ISimpleAudioVolume)>> {
    unsafe {
        let mgr: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
        let sessions = mgr.GetSessionEnumerator()?;
        let mut entries = Vec::new();
        for index in 0..sessions.GetCount()? {
            let Ok(s) = sessions.GetSession(index) else {
                continue;
            };
            let Ok(pid) = s
                .cast::<IAudioSessionControl2>()
                .and_then(|c| c.GetProcessId())
            else {
                continue;
            };
            if pid > 0
                && let Ok(v) = s.cast::<ISimpleAudioVolume>()
            {
                entries.push((pid, v));
            }
        }
        Ok(entries)
    }
}
fn adjust_session(device: &IMMDevice, pid: u32, delta: i32, tx: &Sender<Update>) -> WinResult<()> {
    let sessions = session_volumes(device)?;
    let exact = sessions.iter().any(|(id, _)| *id == pid);
    let executable = if exact { None } else { process_image(pid) };
    let mut result = None;
    for (id, mixer) in sessions {
        // Chromium-based apps render in helper processes. Exact PID always wins.
        if id != pid && (executable.is_none() || process_image(id) != executable) {
            continue;
        }
        unsafe {
            let Ok(value) = mixer.GetMasterVolume() else {
                continue;
            };
            let target = (percent(value) + delta).clamp(0, 100);
            if mixer.SetMasterVolume(target as f32 / 100., null()).is_ok() {
                result = Some(target);
            }
        }
    }
    match result {
        Some(n) => note(
            tx,
            format!(
                "{}  {n} %",
                crate::i18n::pick("Громкость приложения", "App volume", "应用音量")
            ),
        ),
        None => note(tx, "У приложения нет звукового сеанса"),
    }
    Ok(())
}

#[derive(Default)]
struct Endpoint {
    devices: Option<IMMDeviceEnumerator>,
    current: Option<(Arc<str>, IAudioEndpointVolume)>,
    meter: meter::Probe,
}
impl Endpoint {
    fn update(&mut self, batch: &AudioBatch, tx: &Sender<Update>) -> WinResult<Levels> {
        unsafe {
            if self.devices.is_none() {
                self.devices = Some(CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?);
            }
            // Resolve the default on every write. Cache only the interface bound
            // to this device, never an assumption about the default output.
            let device = self
                .devices
                .as_ref()
                .ok_or_else(|| Error::from_hresult(E_ABORT))?
                .GetDefaultAudioEndpoint(eRender, eMultimedia)?;
            let id =
                crate::outputs::device_id(&device).ok_or_else(|| Error::from_hresult(E_ABORT))?;
            if self
                .current
                .as_ref()
                .is_none_or(|(key, _)| key.as_ref() != id)
            {
                let mixer: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
                self.meter = meter::Probe::new(&device);
                self.current = Some((id.into(), mixer));
            }
            let (endpoint, mixer) = self
                .current
                .as_ref()
                .ok_or_else(|| Error::from_hresult(E_ABORT))?;
            if let Some(changes) = batch.for_device(endpoint) {
                if let Some(v) = changes.volume {
                    mixer.SetMasterVolumeLevelScalar(v as f32 / 100., null())?;
                }
                if let Some(m) = changes.mute {
                    mixer.SetMute(m, null())?;
                }
                for (&pid, &delta) in &changes.apps {
                    if delta != 0 && adjust_session(&device, pid, delta, tx).is_err() {
                        note(tx, "Не удалось изменить громкость приложения");
                    }
                }
            }
            Ok(Levels {
                endpoint: Some(endpoint.clone()),
                volume: percent(mixer.GetMasterVolumeLevelScalar()?),
                muted: mixer.GetMute()?.as_bool(),
            })
        }
    }
}
fn audio_thread(rx: Receiver<AudioRequest>, tx: Sender<Update>) {
    let Ok(_apartment) = Apartment::new() else {
        return;
    };
    let mut device = Endpoint::default();
    let mut last = None;
    let mut revision = 0;
    let mut next_check = Instant::now();
    loop {
        let first = match rx.recv_timeout(next_check.saturating_duration_since(Instant::now())) {
            Ok(msg) => Some(msg),
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => None,
        };
        let mut batch = AudioBatch::default();
        let mut refresh = false;
        for request in first.into_iter().chain(rx.try_iter()) {
            refresh |= !matches!(request, AudioRequest::Peak(_));
            if !batch.push(request, &mut revision) {
                return;
            }
        }
        // A peak request uses the cached render endpoint only. It must neither
        // re-enumerate outputs at frame rate nor postpone the next device check.
        if refresh || Instant::now() >= next_check {
            let state = device.update(&batch, &tx).unwrap_or_else(|_| {
                device = Endpoint::default();
                if batch.endpoint.is_some() {
                    note(&tx, "Устройство вывода недоступно");
                }
                Levels::default()
            });
            next_check = Instant::now()
                + Duration::from_millis(if state.endpoint.is_some() { 850 } else { 3000 });
            if last
                .as_ref()
                .is_none_or(|(levels, seq)| levels != &state || *seq != revision)
            {
                if tx.send(Update::Audio(state.clone(), revision)).is_err() {
                    break;
                }
                last = Some((state, revision));
            }
        }
        if let Some(request) = batch.peak
            && let Some((state, _)) = &last
        {
            device.meter.read(request, state);
        }
    }
}

// Bounded waits on the media worker only. A non-responsive player must never block input.
macro_rules! complete {
    ($operation:expr) => {
        complete!($operation, Instant::now() + Duration::from_secs(3))
    };
    ($operation:expr,$limit:expr) => {{
        let until = $limit;
        let op = $operation?;
        while op.Status()?.0 == 0 {
            if Instant::now() >= until {
                let _ = op.Cancel();
                return Err(Error::from_hresult(E_ABORT));
            }
            thread::sleep(Duration::from_millis(6));
        }
        op.GetResults()?
    }};
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Track {
    #[serde(skip)]
    preview: bool,
    #[serde(default)]
    video: Option<bool>,
    #[serde(default)]
    artist_credit: bool,
    #[serde(skip)]
    local_handle: isize,
    #[serde(skip)]
    in_mini: bool,
    active: bool,
    #[serde(default)]
    source_app: String,
    title: String,
    artist: String,
    cover_key: u64,
    #[serde(skip)]
    cover: Option<Arc<Cover>>,
    playing: bool,
    can_play: bool,
    toggle: bool,
    previous: bool,
    next: bool,
    can_shuffle: bool,
    shuffled: bool,
    can_repeat: bool,
    repeat: i32,
    can_seek: bool,
    start: f64,
    duration: f64,
    position: f64,
    minimum: f64,
    maximum: f64,
    rate: f64,
    #[serde(skip)]
    sampled: Option<Instant>,
}
const SEEK_FEEDBACK: Duration = Duration::from_millis(850);

#[derive(Clone, Copy)]
enum Seek {
    Preview(f64),
    Sent(f64, Instant),
}
impl Seek {
    fn fraction(self) -> f64 {
        match self {
            Self::Preview(f) | Self::Sent(f, _) => f,
        }
    }
    fn expired(self) -> bool {
        matches!(self, Self::Sent(_, at) if at.elapsed() > SEEK_FEEDBACK)
    }
}
impl Track {
    fn relative_seek(&self, pending: Option<Seek>, delta: f64) -> f64 {
        // Repeated clicks may all precede the next media snapshot.
        let elapsed = match pending {
            Some(Seek::Sent(f, at)) if at.elapsed() <= SEEK_FEEDBACK => f * self.duration,
            _ => self.elapsed(),
        };
        let target = elapsed + delta;
        let target = if self.maximum > self.minimum {
            target.clamp(self.minimum - self.start, self.maximum - self.start)
        } else {
            target
        };
        (target / self.duration.max(0.001)).clamp(0., 1.)
    }
    fn from_video(v: localvideo::Local) -> Option<Self> {
        if v.handle == 0 {
            return None;
        }
        let duration = if v.duration.is_finite() {
            v.duration.max(0.)
        } else {
            0.
        };
        let position = if v.position.is_finite() {
            v.position.clamp(0., duration)
        } else {
            0.
        };
        let title = v
            .title
            .trim()
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or("")
            .trim()
            .to_owned();
        Some(Self {
            active: true,
            local_handle: v.handle,
            video: Some(true),
            in_mini: v.pip,
            previous: v.can_previous,
            next: v.can_next,
            title: if title.is_empty() {
                crate::i18n::tr("Видеофайл").into()
            } else {
                title
            },
            artist: match (v.playing, v.pip) {
                (false, _) => crate::i18n::tr("На паузе"),
                (true, true) => crate::i18n::tr("Мини-плеер"),
                _ => crate::i18n::tr("Видео"),
            }
            .into(),
            playing: v.playing,
            can_play: true,
            can_repeat: true,
            repeat: if v.repeat {
                Repeat::Track.0
            } else {
                Repeat::None.0
            },
            can_seek: v.can_seek && duration > 0.,
            duration,
            position,
            maximum: duration,
            rate: if v.playing { 1. } else { 0. },
            sampled: Some(Instant::now()),
            ..Default::default()
        })
    }
    fn local_id(&self, action: &str) -> String {
        format!("m:local:{}:{action}", self.local_handle)
    }
    fn mini_tip(&self) -> &'static str {
        if self.in_mini {
            "Вернуть в окно"
        } else {
            "Открыть мини-плеер"
        }
    }
    fn same_source(&self, other: &Self) -> bool {
        self.active == other.active
            && self.local_handle == other.local_handle
            && self.source_app == other.source_app
            && self.title == other.title
    }
    fn needs_repaint(&self, last: &Self) -> bool {
        self.playing
            || self.local_handle != last.local_handle
            || self.in_mini != last.in_mini
            || self.playing != last.playing
            || self.active != last.active
            || self.source_app != last.source_app
            || self.title != last.title
            || self.artist != last.artist
            || self.video != last.video
            || self.artist_credit != last.artist_credit
            || self.cover_key != last.cover_key
            || self.can_play != last.can_play
            || self.previous != last.previous
            || self.next != last.next
            || self.can_seek != last.can_seek
            || self.can_repeat != last.can_repeat
            || self.repeat != last.repeat
            || self.can_shuffle != last.can_shuffle
            || self.shuffled != last.shuffled
            || self.duration != last.duration
            || (self.position - last.position).abs() > 0.02
    }
    fn caption(&self) -> &str {
        if !self.active {
            crate::i18n::tr("Медиа")
        } else if self.title.is_empty() {
            crate::i18n::tr("Медиаплеер")
        } else {
            &self.title
        }
    }
    fn elapsed(&self) -> f64 {
        let age = self.sampled.map_or(0., |t| t.elapsed().as_secs_f64());
        (self.position + age * self.rate).clamp(0., self.duration)
    }
    fn sync(&mut self, source: &Session) -> WinResult<MediaPlaybackType> {
        let info = source.GetPlaybackInfo()?;
        let controls = info.Controls()?;
        self.active = true;
        self.playing = info.PlaybackStatus()? == Status::Playing;
        self.toggle = controls.IsPlayPauseToggleEnabled().unwrap_or(false);
        self.can_play = self.toggle
            || (if self.playing {
                controls.IsPauseEnabled()
            } else {
                controls.IsPlayEnabled()
            })
            .unwrap_or(false);
        self.previous = controls.IsPreviousEnabled().unwrap_or(false);
        self.next = controls.IsNextEnabled().unwrap_or(false);
        self.can_shuffle = controls.IsShuffleEnabled().unwrap_or(false);
        self.shuffled = info
            .IsShuffleActive()
            .and_then(|v| v.Value())
            .unwrap_or(false);
        self.can_repeat = controls.IsRepeatEnabled().unwrap_or(false);
        self.repeat = info
            .AutoRepeatMode()
            .and_then(|v| v.Value())
            .unwrap_or(Repeat::None)
            .0;
        self.duration = 0.;
        self.can_seek = false;
        if let Ok(t) = source.GetTimelineProperties() {
            let seconds = |ticks: i64| ticks as f64 / 10_000_000.;
            self.start = t.StartTime().map_or(0., |v| seconds(v.Duration));
            let end = t.EndTime().map_or(0., |v| seconds(v.Duration));
            let duration = end - self.start;
            if duration > 0. && duration <= 86400. * 31. {
                self.duration = duration;
                let min = t.MinSeekTime().map_or(0., |v| seconds(v.Duration));
                let max = t.MaxSeekTime().map_or(0., |v| seconds(v.Duration));
                self.minimum = if max > min {
                    min.max(self.start)
                } else {
                    self.start
                };
                self.maximum = if max > min { max.min(end) } else { end };
                self.can_seek = self.maximum > self.minimum
                    && controls.IsPlaybackPositionEnabled().unwrap_or(false);
                let rate = info.PlaybackRate().and_then(|v| v.Value()).unwrap_or(1.);
                self.rate = if self.playing && rate.is_finite() && rate.abs() <= 16. {
                    rate
                } else {
                    0.
                };
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs_f64()
                    + 11_644_473_600.;
                let age = t
                    .LastUpdatedTime()
                    .map_or(0., |v| now - seconds(v.UniversalTime));
                let correction = if (0.0..86400.0).contains(&age) {
                    age * self.rate
                } else {
                    0.
                };
                self.position = t.Position().map_or(self.start, |v| seconds(v.Duration))
                    - self.start
                    + correction;
                self.sampled = Some(Instant::now());
            }
        }
        Ok(info
            .PlaybackType()
            .and_then(|v| v.Value())
            .unwrap_or_default())
    }
}
fn clean(value: WinResult<windows::core::HSTRING>) -> String {
    value
        .unwrap_or_default()
        .to_string_lossy()
        .trim()
        .chars()
        .take(300)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}
#[derive(Clone, Copy, Serialize, Deserialize)]
enum Transport {
    Toggle,
    Previous,
    Next,
    Shuffle,
    Repeat,
    Seek(f64),
}
fn control(session: &Session, t: &Track, command: Transport) -> WinResult<bool> {
    let action = match command {
        Transport::Toggle if t.toggle => session.TryTogglePlayPauseAsync(),
        Transport::Toggle if t.can_play && t.playing => session.TryPauseAsync(),
        Transport::Toggle if t.can_play => session.TryPlayAsync(),
        Transport::Previous if t.previous => session.TrySkipPreviousAsync(),
        Transport::Next if t.next => session.TrySkipNextAsync(),
        Transport::Shuffle if t.can_shuffle => session.TryChangeShuffleActiveAsync(!t.shuffled),
        Transport::Repeat if t.can_repeat => {
            session.TryChangeAutoRepeatModeAsync(match Repeat(t.repeat) {
                Repeat::None => Repeat::List,
                Repeat::List => Repeat::Track,
                _ => Repeat::None,
            })
        }
        Transport::Seek(fraction) if t.can_seek => {
            let at = (t.start + fraction * t.duration).clamp(t.minimum, t.maximum);
            session.TryChangePlaybackPositionAsync((at * 10_000_000.).round() as i64)
        }
        _ => return Ok(false),
    };
    Ok(complete!(action))
}

// The Windows media provider is deliberately isolated from both the UI and the
// endpoint mixer. Only bounded snapshots and explicit user commands cross pipes.
// No shared names, files, network sockets or media URLs are involved.
#[derive(Serialize, Deserialize)]
enum Frame {
    State(Track, u32),
    PrimaryPreview(Track, PreviewId),
    Browsers(u16),
    Message(String),
    Episode(u64, EpisodeReply),
    Pulse,
}
// The source can change between the user's click and the worker receiving it.
#[derive(Serialize, Deserialize)]
struct Addressed {
    #[serde(default)]
    episode: Option<u64>,
    source: String,
    title: String,
    action: Transport,
}
impl Addressed {
    fn matches(&self, s: &Session, cached: &Track) -> bool {
        if !cached.active || self.source != cached.source_app || self.title != cached.title {
            return false;
        }
        if self.source.is_empty() && self.title.is_empty() {
            return false;
        }
        if s.SourceAppUserModelId()
            .map(|id| id.to_string_lossy())
            .unwrap_or_default()
            != self.source
        {
            return false;
        }
        get_details(s).is_ok_and(|props| clean(props.Title()) == self.title)
    }
}
// An explicit media step can belong to a secondary browser session. Never
// redirect it to whichever application took over the global transport.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum EpisodeReply {
    Played,
    // Win32 accepted a targeted action but a minimized renderer has not
    // exposed its new selection yet. Don't retry or claim playback.
    Dispatched,
    NoCommand,
    Changed,
    Unknown,
}
fn media_episode(manager: &Manager, cmd: &Addressed) -> WinResult<EpisodeReply> {
    let forward = matches!(cmd.action, Transport::Next);
    if !matches!(cmd.action, Transport::Previous | Transport::Next)
        || cmd.source.is_empty()
        || cmd.title.trim().is_empty()
    {
        return Ok(EpisodeReply::Changed);
    }
    let all = manager.GetSessions()?;
    if all.Size()? as usize > MAX_BROWSER_SESSIONS {
        return Ok(EpisodeReply::Changed);
    }
    let mut matched = None;
    let limit = Instant::now() + Duration::from_millis(1150);
    for i in 0..all.Size()? {
        let session = all.GetAt(i)?;
        if session.SourceAppUserModelId()?.to_string_lossy() != cmd.source {
            continue;
        }
        if Instant::now() >= limit {
            return Ok(EpisodeReply::Unknown);
        }
        let props = complete!(session.TryGetMediaPropertiesAsync(), limit);
        if clean(props.Title()) == cmd.title && matched.replace(session).is_some() {
            return Ok(EpisodeReply::Changed);
        }
    }
    let Some(s) = matched else {
        return Ok(EpisodeReply::Changed);
    };
    let ctrl = s.GetPlaybackInfo()?.Controls()?;
    let supported = if forward {
        ctrl.IsNextEnabled()?
    } else {
        ctrl.IsPreviousEnabled()?
    };
    if !supported {
        return Ok(EpisodeReply::NoCommand);
    }
    if clean(get_details(&s)?.Title()) != cmd.title {
        return Ok(EpisodeReply::Changed);
    }
    let ok = if forward {
        complete!(s.TrySkipNextAsync())
    } else {
        complete!(s.TrySkipPreviousAsync())
    };
    Ok(if ok {
        EpisodeReply::Played
    } else {
        EpisodeReply::NoCommand
    })
}
enum MediaRequest {
    Act(Addressed),
    Quit,
}

fn invalid() -> io::Error {
    io::Error::from(io::ErrorKind::InvalidData)
}
fn put<T: Serialize>(writer: &mut impl Write, data: &T) -> io::Result<()> {
    let buf = serde_json::to_vec(data).map_err(|_| invalid())?;
    if buf.len() > 65536 {
        return Err(invalid());
    }
    writer.write_all(&(buf.len() as u32).to_le_bytes())?;
    writer.write_all(&buf)
}
fn get<T: DeserializeOwned>(reader: &mut impl Read, limit: usize) -> io::Result<T> {
    let mut size = [0; 4];
    reader.read_exact(&mut size)?;
    let len = u32::from_le_bytes(size) as usize;
    if len == 0 || len > limit {
        return Err(invalid());
    }
    let mut bytes = vec![0; len];
    reader.read_exact(&mut bytes)?;
    serde_json::from_slice(&bytes).map_err(|_| invalid())
}

fn request_manager() -> WinResult<Manager> {
    Ok(complete!(Manager::RequestAsync()))
}
fn get_details(
    s: &Session,
) -> WinResult<windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties> {
    Ok(complete!(s.TryGetMediaPropertiesAsync()))
}

/// A Windows media session that can be correlated with a browser window. Some
/// Chromium profiles use opaque AppUserModelIDs. The window picker validates
/// candidates against a real browser, not just a substring in the source id.
#[derive(Clone, Debug)]
pub struct BrowserMedia {
    pub source: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub video: Option<bool>,
    pub art: Option<Image>,
    pub current: bool,
    pub elapsed: f64,
    pub duration: f64,
}

// Full-aspect previews are distinct from the square cover in the music player.
// All media state stays in-process or crosses the private anonymous pipes.
const MAX_BROWSER_SESSIONS: usize = 96;
const PREVIEW_W: u32 = 480;
const PREVIEW_H: u32 = 300;
const PREVIEW_BUDGET: usize = 8 * 1024 * 1024;
const PREVIEW_LIMIT: usize = 128;
const SCAN_PERIOD: Duration = Duration::from_millis(1050);
const ART_TTL: Duration = Duration::from_secs(45);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct PreviewId {
    hash: u64,
    w: u32,
    h: u32,
}
impl PreviewId {
    fn of(art: &Image) -> Self {
        Self {
            hash: pixel_hash(&art.bgra),
            w: art.w,
            h: art.h,
        }
    }
    fn bytes(self) -> Option<usize> {
        if self.hash == 0 || self.w == 0 || self.h == 0 || self.w > PREVIEW_W || self.h > PREVIEW_H
        {
            return None;
        }
        Some(self.w as usize * self.h as usize * 4)
    }
}
fn pixel_hash(bytes: &[u8]) -> u64 {
    let mut checksum = DefaultHasher::new();
    checksum.write(bytes);
    checksum.finish().max(1)
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
struct BrowserMeta {
    source: String,
    title: String,
    artist: String,
    playing: bool,
    video: Option<bool>,
    current: bool,
    elapsed: f64,
    duration: f64,
    art: Option<PreviewId>,
}
impl BrowserMeta {
    fn into_public(self, art: Option<Image>) -> BrowserMedia {
        BrowserMedia {
            source: self.source,
            title: self.title,
            artist: self.artist,
            playing: self.playing,
            video: self.video,
            current: self.current,
            elapsed: self.elapsed,
            duration: self.duration,
            art,
        }
    }
    fn same_item(&self, other: &Self) -> bool {
        self.source == other.source && self.title == other.title && self.artist == other.artist
    }
}
#[derive(Clone)]
struct Candidate {
    meta: BrowserMeta,
    image: Option<Image>,
    refresh: Instant,
}

fn browser_kind(info: MediaPlaybackType, metadata: MediaPlaybackType) -> Option<bool> {
    if info == MediaPlaybackType::Video || metadata == MediaPlaybackType::Video {
        Some(true)
    } else if info == MediaPlaybackType::Music || metadata == MediaPlaybackType::Music {
        Some(false)
    } else {
        None
    }
}
fn aspect_size(w: u32, h: u32, mw: u32, mh: u32) -> Option<(u32, u32)> {
    if w == 0 || h == 0 || mw == 0 || mh == 0 || w > 12000 || h > 12000 || w * h > 36_000_000 {
        return None;
    }
    let s = (mw as f64 / w as f64).min(mh as f64 / h as f64).min(1.);
    Some((
        ((w as f64 * s).round() as u32).max(1).min(mw),
        ((h as f64 * s).round() as u32).max(1).min(mh),
    ))
}
fn preview_bounds(items: usize) -> (u32, u32) {
    // When many players are active, distribute the memory budget across them.
    let available = PREVIEW_BUDGET / items.max(1);
    let scale = (available as f64 / (PREVIEW_W * PREVIEW_H * 4) as f64)
        .sqrt()
        .min(1.);
    (
        ((PREVIEW_W as f64 * scale).floor() as u32).max(1),
        ((PREVIEW_H as f64 * scale).floor() as u32).max(1),
    )
}
fn full_image(
    thumb: &IRandomAccessStreamReference,
    bounds: (u32, u32),
    limit: Instant,
) -> WinResult<Image> {
    let stream = complete!(thumb.OpenReadAsync(), limit);
    if !(1..=8 * 1024 * 1024).contains(&stream.Size()?) {
        return Err(Error::from_hresult(E_ABORT));
    }
    let decoder = complete!(BitmapDecoder::CreateAsync(&stream), limit);
    let (w, h) = aspect_size(
        decoder.PixelWidth()?,
        decoder.PixelHeight()?,
        bounds.0,
        bounds.1,
    )
    .ok_or_else(|| Error::from_hresult(E_ABORT))?;
    let transform = BitmapTransform::new()?;
    transform.SetScaledWidth(w)?;
    transform.SetScaledHeight(h)?;
    transform.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
    let provider = complete!(
        decoder.GetPixelDataTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Premultiplied,
            &transform,
            ExifOrientationMode::IgnoreExifOrientation,
            ColorManagementMode::DoNotColorManage
        ),
        limit
    );
    let bytes = provider.DetachPixelData()?;
    if bytes.len() != w as usize * h as usize * 4 {
        return Err(Error::from_hresult(E_ABORT));
    }
    Ok(Image::new(w, h, bytes.to_vec()))
}
fn cover_pixels(thumb: &IRandomAccessStreamReference) -> WinResult<Vec<u8>> {
    let image = full_image(thumb, (800, 800), Instant::now() + Duration::from_secs(4))?;
    let (w, h) = (image.w, image.h);
    let edge = w.min(h);
    let mut pixels = Vec::with_capacity((edge * edge * 4) as usize);
    for y in 0..edge {
        let start = (((h - edge) / 2 + y) * w + (w - edge) / 2) as usize * 4;
        pixels.extend_from_slice(&image.bgra[start..start + edge as usize * 4]);
    }
    Ok(pixels)
}
fn browser_progress(session: &Session, speed: f64) -> (f64, f64) {
    let Ok(t) = session.GetTimelineProperties() else {
        return (0., 0.);
    };
    let seconds = |n: i64| n as f64 / 10_000_000.;
    let start = t.StartTime().map_or(0., |s| seconds(s.Duration));
    let duration = t.EndTime().map_or(0., |s| seconds(s.Duration) - start);
    if duration <= 0. || duration > 86400. * 31. {
        return (0., 0.);
    }
    let Ok(position) = t.Position() else {
        return (0., duration);
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
        + 11_644_473_600.;
    let age = t
        .LastUpdatedTime()
        .map_or(0., |v| now - seconds(v.UniversalTime));
    let update = if (0.0..86400.0).contains(&age) && speed.is_finite() && speed.abs() <= 16. {
        age * speed
    } else {
        0.
    };
    let elapsed = (seconds(position.Duration) - start + update).clamp(0., duration);
    (elapsed.floor(), duration)
}
fn current_index(rows: &[Candidate], source: &str, title: Option<&str>) -> Option<usize> {
    let mut matches = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r.meta.source == source && title.is_none_or(|t| t == r.meta.title));
    let index = matches.next()?.0;
    matches.next().is_none().then_some(index)
}
fn media_credit(
    props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
) -> (String, bool) {
    // Subtitles and album names may identify a video or private document.
    // They are suitable for display only, never for a lyrics request.
    let artist = clean(props.Artist());
    if !artist.is_empty() {
        return (artist, true);
    }
    let fallback = [
        clean(props.AlbumArtist()),
        clean(props.Subtitle()),
        clean(props.AlbumTitle()),
    ]
    .into_iter()
    .find(|s| !s.is_empty())
    .unwrap_or_default();
    (fallback, false)
}

fn scan_candidate(
    s: &Session,
    current: bool,
    bounds: (u32, u32),
    previous: &mut Vec<Candidate>,
) -> WinResult<Option<Candidate>> {
    let source = s
        .SourceAppUserModelId()
        .map(|id| id.to_string_lossy())
        .unwrap_or_default();
    if source.len() > 2048 {
        return Ok(None);
    }
    let info = s.GetPlaybackInfo()?;
    let status = info.PlaybackStatus()?;
    if status == Status::Closed || status == Status::Stopped {
        return Ok(None);
    }
    let playing = status == Status::Playing;
    let speed = if playing {
        info.PlaybackRate().and_then(|r| r.Value()).unwrap_or(1.)
    } else {
        0.
    };
    let (elapsed, duration) = browser_progress(s, speed);
    let props = complete!(
        s.TryGetMediaPropertiesAsync(),
        Instant::now() + Duration::from_millis(450)
    );
    let title = clean(props.Title());
    if source.is_empty() && title.is_empty() {
        return Ok(None);
    }
    let video = browser_kind(
        info.PlaybackType()
            .and_then(|v| v.Value())
            .unwrap_or_default(),
        props
            .PlaybackType()
            .and_then(|v| v.Value())
            .unwrap_or_default(),
    );
    let mut meta = BrowserMeta {
        source,
        title,
        artist: media_credit(&props).0,
        playing,
        video,
        current,
        elapsed,
        duration,
        art: None,
    };
    let cached = previous
        .iter()
        .position(|old| old.meta.same_item(&meta))
        .map(|index| previous.swap_remove(index))
        .filter(|old| {
            old.image
                .as_ref()
                .is_none_or(|art| art.w <= bounds.0 && art.h <= bounds.1)
        });
    let now = Instant::now();
    if let Some(old) = cached.as_ref().filter(|old| old.refresh > now) {
        meta.art = old.meta.art;
        return Ok(Some(Candidate {
            meta,
            image: old.image.clone(),
            refresh: old.refresh,
        }));
    }
    let decoded = props
        .Thumbnail()
        .and_then(|thumbnail| {
            full_image(
                &thumbnail,
                bounds,
                Instant::now() + Duration::from_millis(750),
            )
        })
        .ok();
    let refresh = now
        + if decoded.is_some() {
            ART_TTL
        } else {
            Duration::from_secs(if playing { 5 } else { 12 })
        };
    let image = decoded.or_else(|| cached.and_then(|old| old.image));
    meta.art = image.as_ref().map(PreviewId::of);
    Ok(Some(Candidate {
        meta,
        image,
        refresh,
    }))
}
fn scan_browser(manager: &Manager, previous: &mut Vec<Candidate>) -> WinResult<Vec<Candidate>> {
    let all = manager.GetSessions()?;
    let count = (all.Size()? as usize).min(MAX_BROWSER_SESSIONS);
    let current = manager.GetCurrentSession().ok();
    let bounds = preview_bounds(count);
    let mut rows = Vec::with_capacity(count);
    for index in 0..count {
        let Ok(session) = all.GetAt(index as u32) else {
            continue;
        };
        let selected = current.as_ref() == Some(&session);
        if let Ok(Some(row)) = scan_candidate(&session, selected, bounds, previous) {
            rows.push(row);
        }
    }
    // A provider can return distinct wrappers for the same current session.
    // Infer a match only when the AUMID (and title, when necessary) is unique.
    if !rows.iter().any(|r| r.meta.current)
        && !rows.is_empty()
        && let Some(s) = current
        && let Ok(id) = s.SourceAppUserModelId()
    {
        let source = id.to_string_lossy();
        let found = current_index(&rows, &source, None).or_else(|| {
            let props = get_details(&s).ok()?;
            let title = clean(props.Title());
            if title.is_empty() {
                return None;
            }
            current_index(&rows, &source, Some(&title))
        });
        if let Some(i) = found {
            rows[i].meta.current = true;
        }
    }
    rows.sort_by_key(|r| (!r.meta.current, !r.meta.playing));
    Ok(rows)
}
fn scan_thread(sender: mpsc::SyncSender<Vec<Candidate>>, quit: Receiver<()>) {
    // A separate apartment inside --media prevents an unresponsive background
    // tab from delaying play, seek, or the main player's watchdog heartbeat.
    let Ok(_mta) = Apartment::new() else { return };
    let mut manager = None;
    let mut previous = Vec::new();
    let mut failures = 0;
    loop {
        let start = Instant::now();
        if manager.is_none() {
            manager = request_manager().ok();
        }
        let result = manager
            .as_ref()
            .and_then(|m| scan_browser(m, &mut previous).ok());
        if let Some(rows) = result {
            previous = rows;
            failures = 0;
        } else {
            failures += 1;
            manager = None;
            if failures >= 3 {
                previous.clear();
            }
        }
        if let Err(mpsc::TrySendError::Disconnected(_)) = sender.try_send(previous.clone()) {
            break;
        }
        if !matches!(
            quit.recv_timeout(SCAN_PERIOD.saturating_sub(start.elapsed())),
            Err(RecvTimeoutError::Timeout)
        ) {
            break;
        }
    }
}

// Identical eviction on the sender and reader keeps image references valid.
// The sender remembers only keys, while the reader holds immutable BGRA data.
struct PreviewCache<T> {
    entries: VecDeque<(PreviewId, T)>,
    bytes: usize,
}
impl<T> Default for PreviewCache<T> {
    fn default() -> Self {
        Self {
            entries: VecDeque::new(),
            bytes: 0,
        }
    }
}
impl<T: Clone> PreviewCache<T> {
    fn get(&mut self, id: PreviewId) -> Option<T> {
        let index = self.entries.iter().position(|(key, _)| *key == id)?;
        let item = self.entries.remove(index)?;
        let value = item.1.clone();
        self.entries.push_back(item);
        Some(value)
    }
    fn put(&mut self, id: PreviewId, value: T) -> io::Result<()> {
        let bytes = id.bytes().ok_or_else(invalid)?;
        if self.get(id).is_some() {
            return Ok(());
        }
        while self.bytes + bytes > PREVIEW_BUDGET || self.entries.len() >= PREVIEW_LIMIT {
            let (old, _) = self.entries.pop_front().ok_or_else(invalid)?;
            self.bytes -= old.bytes().ok_or_else(invalid)?;
        }
        self.entries.push_back((id, value));
        self.bytes += bytes;
        Ok(())
    }
}
#[derive(Default)]
struct BrowserOut {
    sent: Vec<BrowserMeta>,
    previews: PreviewCache<()>,
}
impl BrowserOut {
    fn send(&mut self, w: &mut impl Write, rows: &[Candidate]) -> io::Result<bool> {
        if self.sent.len() == rows.len() && self.sent.iter().zip(rows).all(|(m, r)| m == &r.meta) {
            return Ok(false);
        }
        if rows.len() > MAX_BROWSER_SESSIONS {
            return Err(invalid());
        }
        put(w, &Frame::Browsers(rows.len() as u16))?;
        let mut budget = PREVIEW_BUDGET;
        for row in rows {
            let mut include = false;
            if let Some(id) = row.meta.art {
                let bytes = id.bytes().ok_or_else(invalid)?;
                budget = budget.checked_sub(bytes).ok_or_else(invalid)?;
                if self.previews.get(id).is_none() {
                    self.previews.put(id, ())?;
                    include = true;
                }
            }
            put(w, &(&row.meta, include))?;
            if include {
                let image = row.image.as_ref().ok_or_else(invalid)?;
                if row.meta.art.and_then(PreviewId::bytes) != Some(image.bgra.len()) {
                    return Err(invalid());
                }
                w.write_all(&image.bgra)?;
            }
        }
        self.sent = rows.iter().map(|r| r.meta.clone()).collect();
        Ok(true)
    }
    fn send_primary(
        &mut self,
        w: &mut impl Write,
        track: Track,
        art: Option<Vec<u8>>,
    ) -> io::Result<()> {
        let len = art.as_ref().map_or(0, Vec::len);
        if len > 0 && len <= PREVIEW_H as usize * PREVIEW_H as usize * 4 {
            let side = ((len / 4) as f64).sqrt() as u32;
            let id = PreviewId {
                hash: track.cover_key,
                w: side,
                h: side,
            };
            if self.previews.get(id).is_some() {
                return put(w, &Frame::PrimaryPreview(track, id));
            }
            self.previews.put(id, ())?;
        }
        put(w, &Frame::State(track, len as u32))?;
        if let Some(bytes) = art {
            w.write_all(&bytes)?;
        }
        Ok(())
    }
}
fn read_browsers(
    r: &mut impl Read,
    count: usize,
    cache: &mut PreviewCache<Image>,
) -> io::Result<Vec<BrowserMedia>> {
    if count > MAX_BROWSER_SESSIONS {
        return Err(invalid());
    }
    let mut list = Vec::with_capacity(count);
    let mut budget = PREVIEW_BUDGET;
    for _ in 0..count {
        let (meta, include) = get::<(BrowserMeta, bool)>(r, 16384)?;
        let image = match meta.art {
            Some(id) => {
                let size = id.bytes().ok_or_else(invalid)?;
                budget = budget.checked_sub(size).ok_or_else(invalid)?;
                if include {
                    let mut pixels = vec![0; size];
                    r.read_exact(&mut pixels)?;
                    if pixel_hash(&pixels) != id.hash {
                        return Err(invalid());
                    }
                    let image = Image::new(id.w, id.h, pixels);
                    cache.put(id, image.clone())?;
                    Some(image)
                } else {
                    Some(cache.get(id).ok_or_else(invalid)?)
                }
            }
            None if include => return Err(invalid()),
            None => None,
        };
        list.push(meta.into_public(image));
    }
    Ok(list)
}

type BrowserSlot = Arc<Mutex<Option<Vec<BrowserMedia>>>>;
fn publish_browsers(slot: &BrowserSlot, list: Vec<BrowserMedia>) {
    // Coalesce updates while menus or file dialogs keep the UI busy.
    if let Ok(mut pending) = slot.lock() {
        *pending = Some(list)
    }
}

struct Scanner {
    rx: Receiver<Vec<Candidate>>,
    _stop: Sender<()>,
    output: BrowserOut,
    pending: Option<Vec<Candidate>>,
    last_seen: Instant,
    next: Instant,
}
impl Scanner {
    fn new() -> Self {
        let (tx, rx) = mpsc::sync_channel(1);
        let (stop, quit) = mpsc::channel();
        let _ = thread::Builder::new()
            .name("browser-sessions".into())
            .spawn(move || scan_thread(tx, quit));
        Self {
            rx,
            _stop: stop,
            output: BrowserOut::default(),
            pending: None,
            last_seen: Instant::now(),
            next: Instant::now(),
        }
    }
    fn flush(&mut self, w: &mut impl Write) -> io::Result<()> {
        if let Ok(rows) = self.rx.try_recv() {
            self.last_seen = Instant::now();
            self.pending = Some(rows);
        } else if self.last_seen.elapsed() > Duration::from_secs(12) && !self.output.sent.is_empty()
        {
            self.pending = Some(Vec::new());
        }
        if Instant::now() >= self.next
            && let Some(rows) = self.pending.take()
            && self.output.send(w, &rows)?
        {
            self.next = Instant::now() + Duration::from_secs(1);
        }
        Ok(())
    }
}

#[derive(Default)]
struct SourceCache {
    source: String,
    track: Track,
    reported: MediaPlaybackType,
    next_info: Option<Instant>,
    next_cover: Option<Instant>,
}
impl SourceCache {
    fn read(&mut self, session: &Session) -> WinResult<Option<Vec<u8>>> {
        let source = session
            .SourceAppUserModelId()
            .map(|s| s.to_string_lossy())
            .unwrap_or_default();
        let same = self.track.active && self.source == source;
        if !same {
            self.source = source;
            self.track = Track {
                source_app: self.source.clone(),
                ..Default::default()
            };
            self.next_info = None;
            self.next_cover = None;
        }
        let t = &mut self.track;
        let old_pos = t.elapsed();
        let old_length = t.duration;
        let reported = t.sync(session)?;
        let restarted = old_pos > 3.0 && t.elapsed() < 1.0;
        let changed =
            (old_length - t.duration).abs() > 1.0 || restarted || self.reported != reported;
        self.reported = reported;
        if !changed && self.next_info.is_some_and(|at| Instant::now() < at) {
            return Ok(None);
        }
        self.next_info =
            Some(Instant::now() + Duration::from_millis(if t.playing { 1100 } else { 2200 }));
        let Ok(props) = get_details(session) else {
            t.video = (reported == MediaPlaybackType::Video).then_some(true);
            t.artist_credit = false;
            return Ok(None);
        };
        let title = clean(props.Title());
        let (artist, credit) = media_credit(&props);
        t.artist_credit = credit;
        t.video = browser_kind(
            reported,
            props
                .PlaybackType()
                .and_then(|v| v.Value())
                .unwrap_or_default(),
        );
        if t.title != title || t.artist != artist || restarted {
            t.title = title;
            t.artist = artist;
            self.next_cover = None;
            t.cover_key = 0;
        }
        if self.next_cover.is_some_and(|at| Instant::now() < at) {
            return Ok(None);
        }
        let art = props
            .Thumbnail()
            .and_then(|thumb| cover_pixels(&thumb))
            .ok();
        self.next_cover =
            Some(Instant::now() + Duration::from_secs(if art.is_some() { 45 } else { 6 }));
        if let Some(pixels) = &art {
            let key = pixel_hash(pixels);
            if t.cover_key == key {
                return Ok(None);
            }
            t.cover_key = key;
        }
        Ok(art)
    }
}
fn run_media_worker() -> io::Result<()> {
    let (input, commands) = mpsc::channel::<Addressed>();
    // This thread is independent of every Windows.Media call, including a stalled COM server.
    thread::Builder::new()
        .name("media-parent".into())
        .spawn(move || {
            let mut reader = io::stdin().lock();
            while let Ok(command) = get::<Addressed>(&mut reader, 8192) {
                if input.send(command).is_err() {
                    break;
                }
            }
            // A closed channel wakes the MTA loop and lets its COM references unwind.
            // If a Windows call is blocked, still exit promptly after loss of the owner.
            drop(input);
            thread::sleep(Duration::from_millis(1200));
            std::process::exit(0);
        })?;
    let _apartment = Apartment::new().map_err(|_| io::Error::from(io::ErrorKind::Unsupported))?;
    let mut manager = None;
    let mut cache = SourceCache::default();
    let mut scanner = Scanner::new();
    let mut output = io::BufWriter::new(io::stdout().lock());
    let mut command: Option<Addressed> = None;
    let mut misses = 0u32;
    loop {
        if manager.is_none() {
            manager = request_manager().ok();
        }
        if let Some(serial) = command.as_ref().and_then(|c| c.episode)
            && let Some(step) = command.take()
        {
            let outcome = manager
                .as_ref()
                .and_then(|m| media_episode(m, &step).ok())
                .unwrap_or(EpisodeReply::Unknown);
            put(&mut output, &Frame::Episode(serial, outcome))?;
            output.flush()?;
            cache.next_info = None;
        }
        let session = manager.as_ref().and_then(|m| m.GetCurrentSession().ok());
        let mut art = None;
        let mut present = false;
        if let Some(session) = session.as_ref() {
            if let Some(cmd) = command.take() {
                let message = if !cmd.matches(session, &cache.track) {
                    Some("Источник воспроизведения изменился")
                } else {
                    match control(session, &cache.track, cmd.action) {
                        Ok(true) => None,
                        Ok(false) => Some("Плеер не поддерживает эту команду"),
                        Err(_) => Some("Плеер не отвечает"),
                    }
                };
                if let Some(text) = message {
                    put(&mut output, &Frame::Message(text.into()))?;
                }
                cache.next_info = None;
            }
            if let Ok(pixels) = cache.read(session) {
                art = pixels;
                present = true;
                misses = 0;
            }
        }
        drop(session);
        if present {
            let mut state = cache.track.clone();
            state.position = state.elapsed();
            scanner.output.send_primary(&mut output, state, art)?;
        } else {
            command = None;
            misses = misses.saturating_add(1);
            if cache.track.active {
                cache.track = Track::default();
                put(&mut output, &Frame::State(Track::default(), 0))?;
            } else {
                put(&mut output, &Frame::Pulse)?;
            }
            // Refresh a disconnected manager periodically, never subscribe to source callbacks.
            if misses >= 35 {
                manager = None;
                misses = 0;
            }
        }
        scanner.flush(&mut output)?;
        output.flush()?;
        let delay = if manager.is_none() {
            3500
        } else if cache.track.playing {
            450
        } else if present {
            650
        } else {
            1050
        };
        match commands.recv_timeout(Duration::from_millis(delay)) {
            Ok(request) => command = Some(request),
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
    Ok(())
}

pub fn media_worker() {
    let _ = run_media_worker();
}

fn media_frames(
    mut source: impl Read,
    tx: Sender<Update>,
    alive: mpsc::SyncSender<()>,
    browser_slot: BrowserSlot,
) -> io::Result<()> {
    let mut previews = PreviewCache::<Image>::default();
    let mut last_key = 0;
    let mut previous: Option<Arc<Cover>> = None;
    loop {
        let message = get::<Frame>(&mut source, 65536)?;
        match message {
            Frame::Pulse => {}
            Frame::Message(s) => note(&tx, s),
            Frame::Episode(id, r) => {
                let _ = tx.send(Update::Episode(id, r));
            }
            Frame::Browsers(n) => publish_browsers(
                &browser_slot,
                read_browsers(&mut source, n as usize, &mut previews)?,
            ),
            Frame::PrimaryPreview(mut t, id) => {
                if id.w != id.h || t.cover_key != id.hash {
                    return Err(invalid());
                }
                let image = previews.get(id).ok_or_else(invalid)?;
                previous = Some(Arc::new(Cover::new(id.w, image.bgra.to_vec(), None)));
                last_key = t.cover_key;
                t.sampled = Some(Instant::now());
                t.cover = previous.clone();
                if tx.send(Update::Media(t)).is_err() {
                    return Ok(());
                }
            }
            Frame::State(mut t, len) => {
                t.sampled = Some(Instant::now());
                if len > 0 {
                    if len > 800 * 800 * 4 {
                        return Err(invalid());
                    }
                    let side = ((len / 4) as f64).sqrt() as u32;
                    if side == 0 || side * side * 4 != len {
                        return Err(invalid());
                    }
                    let mut pixels = vec![0; len as usize];
                    source.read_exact(&mut pixels)?;
                    if side <= PREVIEW_H && t.cover_key != 0 {
                        let id = PreviewId {
                            hash: t.cover_key,
                            w: side,
                            h: side,
                        };
                        previews.put(id, Image::new(side, side, pixels.clone()))?;
                    }
                    previous = Some(Arc::new(Cover::new(side, pixels, None)));
                } else if t.cover_key == 0 || t.cover_key != last_key {
                    previous = None;
                }
                t.cover = previous.clone();
                last_key = t.cover_key;
                if tx.send(Update::Media(t)).is_err() {
                    return Ok(());
                }
            }
        }
        let _ = alive.try_send(());
    }
}

fn supervise_once(
    commands: &Receiver<MediaRequest>,
    tx: &Sender<Update>,
    slot: BrowserSlot,
) -> io::Result<bool> {
    let mut child = Command::new(std::env::current_exe()?)
        .arg("--media")
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut stop = false;
    let mut input = child.stdin.take().ok_or_else(invalid)?;
    let output = child.stdout.take().ok_or_else(invalid)?;
    let (ack, heartbeat) = mpsc::sync_channel(1);
    let updates = tx.clone();
    let reader = thread::Builder::new()
        .name("media-reader".into())
        .spawn(move || {
            let _ = media_frames(io::BufReader::new(output), updates, ack, slot);
        })?;
    let mut last = Instant::now();
    loop {
        if !matches!(child.try_wait(), Ok(None)) {
            break;
        }
        match heartbeat.try_recv() {
            Ok(()) => last = Instant::now(),
            Err(mpsc::TryRecvError::Disconnected) => break,
            Err(mpsc::TryRecvError::Empty) => {}
        }
        if last.elapsed() > Duration::from_secs(12) {
            break;
        }
        match commands.recv_timeout(Duration::from_millis(100)) {
            Ok(MediaRequest::Quit) | Err(RecvTimeoutError::Disconnected) => {
                stop = true;
                break;
            }
            Ok(MediaRequest::Act(cmd)) => {
                if put(&mut input, &cmd).and_then(|_| input.flush()).is_err() {
                    break;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
    drop(input);
    // Allow normal EOF shutdown. A hung worker is the only process we may terminate.
    for _ in 0..10 {
        if !matches!(child.try_wait(), Ok(None)) {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    if matches!(child.try_wait(), Ok(None)) {
        let _ = child.kill();
    }
    let _ = child.wait();
    let _ = reader.join();
    Ok(stop)
}
fn supervise(commands: Receiver<MediaRequest>, tx: Sender<Update>, browsers: BrowserSlot) {
    let mut failures = 0usize;
    loop {
        let started = Instant::now();
        if matches!(supervise_once(&commands, &tx, browsers.clone()), Ok(true)) {
            break;
        }
        publish_browsers(&browsers, Vec::new());
        if tx.send(Update::Media(Track::default())).is_err() {
            break;
        }
        if started.elapsed() > Duration::from_secs(90) {
            failures = 0;
        }
        if failures == 2 {
            note(
                &tx,
                "Плеер Windows недоступен. Повторим подключение автоматически",
            );
        }
        let delay = [700, 2000, 5000, 15000, 60000][failures.min(4)];
        failures = failures.saturating_add(1);
        let until = Instant::now() + Duration::from_millis(delay);
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            match commands.recv_timeout(left) {
                Ok(MediaRequest::Quit) | Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => break,
                Ok(MediaRequest::Act(_)) => {}
            }
        }
    }
}

// The full-size surface is composited once per cover. The small art has a
// separate upload so an animated equalizer never reuploads an 800px texture.
struct Cover {
    small: Image,
    large: Image,
    tone: u32,
}
fn shade(bytes: &[u8]) -> u32 {
    let n = bytes.len() / 4;
    let mut total = [0u32; 3];
    let mut count = 0u32;
    for i in (0..n).step_by((n / 144).max(1)) {
        let p = &bytes[i * 4..];
        if p[3] < 128 {
            continue;
        }
        for k in 0..3 {
            total[k] += p[k] as u32;
        }
        count += 1;
    }
    if count == 0 {
        return 0xff211625;
    }
    let [b, g, r] = total.map(|c| c / count / 5);
    0xff000000 | ((14 + r) << 16) | ((13 + g) << 8) | (17 + b)
}
impl Cover {
    fn new(side: u32, mut pixels: Vec<u8>, fixed_tone: Option<u32>) -> Self {
        let tone = fixed_tone.unwrap_or_else(|| shade(&pixels));
        let base = tone.to_le_bytes();
        let small = crate::icon_scale::media_master(side, &pixels);
        let edge = side as usize;
        for (row, line) in pixels.chunks_exact_mut(edge * 4).enumerate() {
            let frac = (row as f32 + 0.5) / side as f32;
            if frac < 0.42 {
                continue;
            }
            let opacity = if frac < 0.67 {
                255. - (frac - 0.42) * 181. / 0.25
            } else {
                74. * (0.85 - frac).max(0.) / 0.18
            };
            let a = opacity.round().clamp(0., 255.) as u32;
            // Fade the bottom of the square artwork into the full-height
            // player. This also keeps Glass from exposing a hard image edge.
            let fade = ((0.97 - frac) / 0.26).clamp(0., 1.);
            let alpha = (255. * fade * fade * (3. - 2. * fade)).round() as u32;
            for p in line.as_chunks_mut::<4>().0 {
                let back = 65025 - a * p[3] as u32;
                for k in 0..3 {
                    let value =
                        ((p[k] as u32 * a * 255 + base[k] as u32 * back + 32512) / 65025).min(255);
                    p[k] = ((value * alpha + 127) / 255) as u8;
                }
                p[3] = alpha as u8;
            }
        }
        Self {
            small,
            large: Image::new(side, side, pixels),
            tone,
        }
    }
}

// The seven-layer illustration is generated directly in BGRA with analytic
// gradients and cubic ridge profiles. No asset, font or decoder is needed.
fn colour(c: u32) -> [f32; 3] {
    [
        (c & 255) as f32,
        ((c >> 8) & 255) as f32,
        ((c >> 16) & 255) as f32,
    ]
}
fn mix(a: [f32; 3], b: [f32; 3], f: f32) -> [f32; 3] {
    let v = f.clamp(0., 1.);
    std::array::from_fn(|k| a[k] + v * (b[k] - a[k]))
}
fn tint(accent: u32, amount: f32) -> u32 {
    let [b, g, r] = mix(colour(0x121217), colour(accent), amount).map(|v| v.round() as u8);
    u32::from_le_bytes([b, g, r, 255])
}
fn bezier(v: [f32; 4], t: f32) -> f32 {
    let u = 1. - t;
    u * u * u * v[0] + 3. * u * t * (u * v[1] + t * v[2]) + t * t * t * v[3]
}
fn ridge(x: f32, path: &[f32; 11]) -> f32 {
    let [start, x1, y1, x2, y2, x3, y3, x4, y4, x5, y5] = *path;
    let (xs, ys) = if x <= x3 {
        ([0., x1, x2, x3], [start, y1, y2, y3])
    } else {
        ([x3, 2. * x3 - x2, x4, x5], [y3, 2. * y3 - y2, y4, y5])
    };
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..15 {
        let t = (lo + hi) * 0.5;
        if bezier(xs, t) < x {
            lo = t;
        } else {
            hi = t;
        }
    }
    bezier(ys, (lo + hi) * 0.5)
}
fn sky(x: f32, y: f32, px: f32) -> [f32; 3] {
    let t = 0.5 + ((x - 256.) * 0.12187 + (y - 256.) * 0.99255) / 512.;
    let base = if t < 0.32 {
        mix(colour(0x100f26), colour(0x472756), t / 0.32)
    } else if t < 0.51 {
        mix(colour(0x472756), colour(0xad5673), (t - 0.32) / 0.19)
    } else {
        mix(colour(0xad5673), colour(0xff9c64), (t - 0.51) / 0.49)
    };
    let (a, b) = (x - 344., y - 157.);
    let halo = (a * a / (188. * 188.) + b * b / (160. * 160.)).sqrt();
    let haze = mix(base, colour(0xff9a75), (1. - halo) * 0.675);
    let sunlight = mix(
        colour(0xfff6d6),
        colour(0xffad7a),
        0.5 + (a * 0.208 + b * 0.978) / 96.,
    );
    mix(haze, sunlight, (48. - (a * a + b * b).sqrt()) / px + 0.5)
}
fn dunes(side: u32) -> Cover {
    const PATHS: [[f32; 11]; 6] = [
        [
            271., 152., 170., 225., 238., 358., 183., 490., 120., 512., 125.,
        ],
        [
            227., 110., 124., 228., 195., 357., 220., 482., 204., 512., 176.,
        ],
        [
            295., 122., 321., 265., 217., 362., 207., 463., 200., 512., 212.,
        ],
        [
            273., 119., 213., 225., 253., 344., 309., 462., 354., 512., 324.,
        ],
        [
            366., 110., 417., 256., 350., 343., 331., 463., 287., 512., 292.,
        ],
        [
            335., 159., 297., 293., 445., 512., 402., 512., 402., 512., 402.,
        ],
    ];
    const SHADES: [(f32, f32, u32, u32, u32, f32); 6] = [
        (122., 171., 0xffbe90, 0xf18060, 0x55284c, 0.34),
        (166., 142., 0xffbe84, 0xe77756, 0x4d2246, 0.39),
        (179., 175., 0xffd8ab, 0xf48758, 0x431d3c, 0.30),
        (234., 133., 0xffc692, 0xa74c49, 0x311934, 0.31),
        (276., 149., 0xd28580, 0x663556, 0x24172f, 0.29),
        (319., 179., 0xa96f8a, 0x402341, 0x170f23, 0.29),
    ];
    let px = 512. / side as f32;
    let point = |i: u32| (i as f32 + 0.5) * px;
    let heights: Vec<_> = (0..side)
        .map(|i| PATHS.map(|path| ridge(point(i), &path)))
        .collect();
    let mut data = Vec::with_capacity((side * side * 4) as usize);
    for j in 0..side {
        let y = point(j);
        for (i, column) in heights.iter().enumerate() {
            let x = point(i as u32);
            let mut c = [0.; 3];
            let mut left = 1.;
            for k in (0..6).rev() {
                let fraction = ((y - column[k]) / px + 0.5).clamp(0., 1.);
                if fraction <= 0. {
                    continue;
                }
                let (top, h, a, b, d, edge) = SHADES[k];
                let t = ((y - top) * h - 28. * (x - 280.)) / (784. + h * h);
                let shade = if t <= edge {
                    mix(colour(a), colour(b), t / edge)
                } else {
                    mix(colour(b), colour(d), (t - edge) / (1. - edge))
                };
                for n in 0..3 {
                    c[n] += left * fraction * shade[n];
                }
                left *= 1. - fraction;
                if left <= 0. {
                    break;
                }
            }
            if left > 0. {
                let color = sky(x, y, px);
                for k in 0..3 {
                    c[k] += color[k] * left;
                }
            }
            data.extend(c.map(|v| v.round() as u8));
            data.push(255);
        }
    }
    for (x, y, r) in [
        (75., 91., 1.3),
        (106., 68., 1.5),
        (146., 112., 1.),
        (228., 37., 1.),
        (262., 90., 1.45),
        (314., 69., 1.),
        (406., 29., 1.3),
        (485., 106., 1.6),
        (50., 154., 1.6),
        (161., 33., 1.),
        (112., 153., 1.2),
    ] {
        let range = |val: f32| {
            ((val - r) / px).floor().max(0.) as u32
                ..=((val + r) / px).ceil().min((side - 1) as f32) as u32
        };
        for j in range(y) {
            for i in range(x) {
                let d = ((point(i) - x).powi(2) + (point(j) - y).powi(2)).sqrt();
                let alpha = ((r - d) / px + 0.5).clamp(0., 1.) * 0.659;
                let start = (4 * (j * side + i)) as usize;
                for (k, v) in colour(0xfff3e8).iter().enumerate() {
                    let p = &mut data[start + k];
                    *p = (*p as f32 * (1. - alpha) + v * alpha).round() as u8;
                }
            }
        }
    }
    Cover::new(side, data, Some(0xff211625))
}

fn transport_icon(pair: bool, back: bool) -> Image {
    let width = 96u32;
    let height = if pair { 72u32 } else { 96u32 };
    let mut data = Vec::with_capacity((4 * width * height) as usize);
    for iy in 0..height {
        let y = ((iy as f32 + 0.5) - height as f32 / 2.).abs();
        for ix in 0..width {
            let x = (if back { width - ix - 1 } else { ix }) as f32 + 0.5;
            let arrow = |x: f32, w: f32| {
                let slope = (height as f32 / 2.) / w;
                let d = ((w - x) * slope - y) / (1. + slope * slope).sqrt();
                (d.min(x) + 0.5).clamp(0., 1.)
            };
            let mask = if pair {
                arrow(x, 52.).max(arrow(x - 44., 52.))
            } else {
                arrow(x, 96.)
            };
            for channel in [244., 249., 255., 255.] {
                data.push((channel * mask).round() as u8);
            }
        }
    }
    Image::new(width, height, data)
}

fn title_width(text: &str) -> f32 {
    fn measure(s: &str) -> WinResult<f32> {
        unsafe {
            let f: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let font = f.CreateTextFormat(
                w!("Segoe UI Variable Text"),
                None,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                13.1,
                crate::i18n::pick(w!("ru-RU"), w!("en-US"), w!("zh-CN")),
            )?;
            let layout =
                f.CreateTextLayout(&s.encode_utf16().collect::<Vec<_>>(), &font, 8192., 36.)?;
            let mut metrics = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut metrics)?;
            Ok(metrics.width.ceil() + 1.)
        }
    }
    measure(text)
        .unwrap_or_else(|_| text.chars().count() as f32 * 7.5 + 3.)
        .min(167.)
}

pub struct Sound {
    audio: Sender<AudioRequest>,
    media: Sender<MediaRequest>,
    updates: Receiver<Update>,
    state: Levels,
    meter: meter::Display,
    mini: mini::Reveal,
    lyrics: lyrics::Panel,
    volume_drag: VolumeDrag,
    revision: u64,
    browser_slot: BrowserSlot,
    browsers: Vec<BrowserMedia>,
    track: Track,
    external: Track,
    local: Option<Track>,
    probe_local_at: Instant,
    hills: Arc<Cover>,
    message: Option<String>,
    episode_reply: Option<(u64, EpisodeReply)>,
    previous: Image,
    next: Image,
    play: Image,
    title_width: f32,
    seek: Option<Seek>,
}
/// Some Windows media sessions publish the browser icon as a small bitmap
/// centred inside a larger transparent tile. Only replace it when its colour
/// pattern agrees closely with the Dock icon at one of the tested scales.
fn is_icon_art(art: &Image, icon: &Image) -> bool {
    let square = |im: &Image| {
        im.w == im.h && (16..=512).contains(&im.w) && im.bgra.len() == (im.w * im.h * 4) as usize
    };
    if !square(art) || !square(icon) {
        return false;
    }
    if Arc::ptr_eq(&art.bgra, &icon.bgra) {
        return true;
    }
    let sample = |im: &Image, x: i32, y: i32, scale: i32| {
        let at = |v: i32| ((320 + v * scale) * im.w as i32 / 640) as usize;
        let off = 4 * (at(y) * im.w as usize + at(x));
        <[u8; 4]>::try_from(&im.bgra[off..off + 4]).unwrap()
    };
    // A real poster can contain a browser logo surrounded by unrelated
    // artwork. Only accept a plain or transparent surrounding background.
    let corner = sample(art, -7, -7, 40);
    for (x, y) in [(7, -7), (-7, 7), (7, 7)] {
        let p = sample(art, x, y, 40);
        if (0..4).any(|c| p[c].abs_diff(corner[c]) > 24) {
            return false;
        }
    }
    // Opaque points only. A plain or near-monochrome thumbnail is not
    // sufficient evidence that the site provided an application icon.
    'sizes: for scale in (4..=40).rev() {
        let mut compared = 0;
        let mut similar = 0;
        let mut low = [255u8; 3];
        let mut high = [0u8; 3];
        for y in (-7..=7).step_by(2) {
            for x in (-7..=7).step_by(2) {
                let a = sample(icon, x, y, 40);
                if a[3] < 245 {
                    continue;
                }
                let b = sample(art, x, y, scale);
                compared += 1;
                // With 64 samples, 13 misses can never reach 80%.
                if compared - similar > 13 {
                    continue 'sizes;
                }
                if b[3] >= 225 && (0..3).all(|c| a[c].abs_diff(b[c]) <= 30) {
                    similar += 1;
                    for c in 0..3 {
                        low[c] = low[c].min(a[c]);
                        high[c] = high[c].max(a[c]);
                    }
                }
            }
        }
        if compared >= 18
            && similar * 5 >= compared * 4
            && (0..3)
                .filter(|&c| high[c].saturating_sub(low[c]) >= 90)
                .count()
                >= 2
        {
            return true;
        }
    }
    false
}

pub(crate) fn media_tile(ui: &mut Ui, art: Option<&Image>, icon: Option<&Image>, fallback: &Image) {
    if let Some(icon) = icon
        && art.is_none_or(|a| is_icon_art(a, icon))
    {
        ui.app_icon(8.5, 7., 30., icon);
    } else {
        ui.thumbnail(8.5, 7., 30., 8., art.unwrap_or(fallback));
    }
}

impl Sound {
    pub fn new() -> Self {
        Self::create(false)
    }
    pub fn offline() -> Self {
        Self::create(true)
    }
    fn create(offline: bool) -> Self {
        let (tx, updates) = mpsc::channel();
        let (audio, audio_rx) = mpsc::channel();
        let (media, media_rx) = mpsc::channel();
        let browser_slot = BrowserSlot::default();
        if !offline {
            let mixer = tx.clone();
            let _ = thread::Builder::new()
                .name("audio-endpoint".into())
                .spawn(move || audio_thread(audio_rx, mixer));
            let player = tx.clone();
            let pending = browser_slot.clone();
            let _ = thread::Builder::new()
                .name("media-supervisor".into())
                .spawn(move || supervise(media_rx, player, pending));
            let _ = thread::Builder::new().name("dunes".into()).spawn(move || {
                let _ = tx.send(Update::Backdrop(Arc::new(dunes(760))));
            });
        }
        Self {
            audio,
            media,
            updates,
            state: Levels::default(),
            meter: meter::Display::default(),
            mini: mini::Reveal::default(),
            lyrics: lyrics::Panel::default(),
            volume_drag: VolumeDrag::default(),
            revision: 0,
            browser_slot,
            browsers: Vec::new(),
            track: Track::default(),
            external: Track::default(),
            local: None,
            probe_local_at: Instant::now(),
            hills: Arc::new(dunes(90)),
            message: None,
            episode_reply: None,
            previous: transport_icon(true, true),
            next: transport_icon(true, false),
            play: transport_icon(false, false),
            title_width: title_width(crate::i18n::tr("Медиа")),
            seek: None,
        }
    }

    pub fn preview_item(&mut self, media: &BrowserMedia) {
        self.lyrics.reset();
        self.meter.reset();
        self.seek = None;
        self.track = Track {
            preview: true,
            video: media.video,
            active: true,
            source_app: media.source.clone(),
            title: media.title.clone(),
            artist: media.artist.clone(),
            playing: media.playing,
            can_play: true,
            toggle: true,
            can_seek: true,
            previous: true,
            next: true,
            duration: media.duration,
            position: media.elapsed,
            ..Default::default()
        };
        self.title_width = title_width(self.track.caption());
    }
    pub fn preview_music(&mut self, lyrics: bool) {
        self.lyrics.reset();
        self.meter.reset();
        self.seek = None;
        if self.hills.large.w < 760 {
            self.hills = Arc::new(dunes(760));
        }
        self.track = Track {
            preview: true,
            video: Some(false),
            active: true,
            title: crate::i18n::tr("Ночная дорога").into(),
            artist: crate::i18n::tr("Демо Лунокрая").into(),
            playing: true,
            can_play: true,
            toggle: true,
            can_seek: true,
            can_repeat: true,
            can_shuffle: true,
            previous: true,
            next: true,
            duration: 213.,
            position: 94.,
            ..Default::default()
        };
        self.title_width = title_width(self.track.caption());
        self.lyrics.demo(lyrics);
    }
    #[cfg(feature = "review")]
    pub(crate) fn wave_fixture(&mut self) {
        self.preview_music(false);
        self.track.title = crate::i18n::pick("Прилив", "High Tide", "潮汐").to_owned();
        self.track.artist = crate::i18n::pick("Лунокрай", "Lunokray", "Lunokray").to_owned();
        self.title_width = title_width(self.track.caption());
    }
    pub fn preview_art(&self) -> Image {
        self.hills.large.clone()
    }
    pub fn browser_media(&self) -> &[BrowserMedia] {
        &self.browsers
    }
    #[cfg(feature = "review")]
    pub(crate) fn matches_private_player(&self, v: &localvideo::Local) -> bool {
        let t = &self.track;
        t.local_handle == v.handle
            && t.title == v.title
            && t.playing == v.playing
            && t.in_mini == v.pip
            && t.previous == v.can_previous
            && t.next == v.can_next
            && t.can_seek == v.can_seek
    }
    pub fn showing_local(&self) -> bool {
        self.track.local_handle != 0
    }
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        if let Ok(mut pending) = self.browser_slot.try_lock()
            && let Some(latest) = pending.take()
        {
            self.browsers = latest;
            changed = true;
        }
        let mut select = false;
        for update in self.updates.try_iter() {
            match update {
                Update::Audio(levels, seq) => {
                    if seq == self.revision && self.state != levels {
                        if self.state.endpoint != levels.endpoint {
                            self.volume_drag = VolumeDrag::default();
                            self.meter.reset();
                        }
                        self.state = levels;
                        changed = true;
                    }
                }
                Update::Backdrop(cover) => {
                    self.hills = cover;
                    changed = true;
                }
                Update::Media(t) => {
                    self.external = t;
                    select = true;
                }
                Update::Episode(key, result) => {
                    self.episode_reply = Some((key, result));
                    changed = true;
                }
                Update::Toast(message) => {
                    self.message = Some(message);
                    changed = true;
                }
            }
        }
        let now = Instant::now();
        if now >= self.probe_local_at {
            self.probe_local_at = now + Duration::from_millis(220);
            self.local = localvideo::current().and_then(Track::from_video);
            select = true;
        }
        if select {
            // A paused file remains resumable until another source starts playing.
            let shown = self
                .local
                .as_ref()
                .filter(|v| v.playing || !self.external.playing)
                .unwrap_or(&self.external);
            if !self.track.same_source(shown)
                || self.track.artist != shown.artist
                || shown.video == Some(true) && self.track.video != shown.video
                || (self.track.duration - shown.duration).abs() > 2.
            {
                self.lyrics.reset();
                self.meter.reset();
            }
            if !self.track.same_source(shown) {
                self.title_width = title_width(shown.caption());
                self.seek = None;
            } else if !shown.can_seek {
                self.seek = None;
            }
            changed |= shown.needs_repaint(&self.track);
            self.track = shown.clone();
        }
        if self.seek.is_some_and(Seek::expired) {
            self.seek = None;
            changed = true;
        }
        changed |= self.lyrics.poll(&mut self.message);
        changed
    }
    pub fn choosing_lyrics(&self) -> bool {
        self.lyrics.choosing_file()
    }
    pub fn take_toast(&mut self) -> Option<String> {
        self.message.take()
    }
    pub fn volume(&self) -> i32 {
        self.state.volume
    }
    pub fn muted(&self) -> bool {
        self.state.muted
    }
    pub fn available(&self) -> bool {
        self.state.endpoint.is_some()
    }
    pub fn volume_input(&mut self, kind: &Kind) -> bool {
        self.volume_drag.accepts(kind, self.state.endpoint.as_ref())
    }
    pub fn playing(&self) -> bool {
        self.track.playing
    }
    pub(crate) fn pill_playing(&self, player: Option<&crate::players::Player>) -> bool {
        // A tab can be audible before Windows publishes its transport session.
        // Once it exists, the transport's pause takes precedence over an old scan.
        self.track.playing || !self.track.active && player.is_some_and(|p| p.playing())
    }
    pub(crate) fn output_peak(&mut self, now: Instant) -> f32 {
        self.meter.heights(&self.audio, &self.state, true, now);
        self.meter.current_peak()
    }
    pub fn sample_meter(&mut self, now: Instant, enabled: bool) {
        self.meter.heights(
            &self.audio,
            &self.state,
            enabled && !self.track.preview,
            now,
        );
    }
    // The browser PiP picker always refers to the external Windows session.
    pub fn source_app(&self) -> &str {
        &self.external.source_app
    }
    pub fn title(&self) -> &str {
        &self.external.title
    }
    pub fn refresh_output(&mut self) {
        // Disable input until the worker returns the new endpoint's own level,
        // even when both devices happened to have identical levels.
        self.state = Levels::default();
        self.meter.reset();
        self.volume_drag = VolumeDrag::default();
        self.revision = self.revision.wrapping_add(1);
        let _ = self.audio.send(AudioRequest::Refresh(self.revision));
    }
    pub fn set_volume(&mut self, v: i32) {
        let Some(id) = self.state.endpoint.clone() else {
            return;
        };
        let value = v.clamp(0, 100);
        if self.state.volume == value {
            return;
        }
        self.revision = self.revision.wrapping_add(1);
        self.state.volume = value;
        let _ = self
            .audio
            .send(AudioRequest::Volume(id, value, self.revision));
    }
    pub fn set_muted(&mut self, m: bool) {
        let Some(id) = self.state.endpoint.clone() else {
            return;
        };
        if self.state.muted == m {
            return;
        }
        self.revision = self.revision.wrapping_add(1);
        self.state.muted = m;
        let _ = self.audio.send(AudioRequest::Mute(id, m, self.revision));
    }
    pub fn adjust_app(&mut self, pid: u32, delta: i32) {
        if pid != 0
            && delta != 0
            && let Some(id) = self.state.endpoint.clone()
        {
            let _ = self
                .audio
                .send(AudioRequest::App(id, pid, delta.clamp(-100, 100)));
        }
    }

    pub fn pill(
        &mut self,
        ui: &mut Ui,
        pip: Option<&crate::pip::Choice>,
        apps: &crate::apps::Apps,
        spectrum: Option<[f32; 4]>,
    ) {
        let t = &self.track;
        let pip = pip.filter(|_| t.local_handle == 0);
        let player = pip.and_then(|choice| choice.quick());
        let video = pip.filter(|choice| choice.pill_video().is_some());
        let browser = video.is_some();
        let local = t.local_handle != 0;
        ui.hit("m:pill", 0., 0., 254., 44., "");
        if t.local_handle != 0 {
            ui.gradient(
                8.5,
                7.,
                30.,
                30.,
                8.,
                tint(ui.accent, 0.59),
                tint(ui.accent, 0.29),
            );
            ui.icon(8.5, 7., 30., 30., "\u{e714}", 16., WHITE);
        } else {
            // Composite exactly one tile. A translucent browser logo must
            // never reveal a different or slightly offset bitmap underneath.
            let art = player
                .and_then(|p| p.media.as_ref()?.art.as_ref())
                .or_else(|| t.cover.as_deref().map(|cover| &cover.small));
            let icon = player.and_then(|p| apps.window_icon(p.window.hwnd, p.window.owner));
            media_tile(ui, art, icon, &self.hills.small);
        }
        let hover = mini::over(&ui.hover) || mini::over(&ui.pressed);
        let shift = if browser { 35. } else { 0. };
        let transport_width = if browser { 25. } else { 33. };
        let title = t.caption();
        let artist = if t.active {
            &t.artist
        } else {
            crate::i18n::tr("В ожидании")
        };
        let max = if !hover {
            167.
        } else if t.active {
            if browser { 84. } else { 95. }
        } else {
            124. - shift
        };
        ui.raw_text(46., 0., max, 44., title, 13.1, 0xffffffff, 600);
        if hover {
            if t.local_handle != 0 {
                glyph(
                    ui,
                    &t.local_id("repeat"),
                    146.,
                    6.,
                    33.,
                    32.,
                    "\u{e8ed}",
                    15.,
                    if t.repeat != 0 {
                        "Отключить повтор"
                    } else {
                        "Повторять видео"
                    },
                    true,
                    if t.repeat != 0 { ui.accent } else { WHITE },
                );
                glyph(
                    ui,
                    &t.local_id("toggle"),
                    179.,
                    6.,
                    33.,
                    32.,
                    if t.playing { "\u{e769}" } else { "\u{e768}" },
                    16.,
                    if t.playing {
                        "Пауза"
                    } else {
                        "Продолжить"
                    },
                    true,
                    WHITE,
                );
            } else if t.active {
                glyph(
                    ui,
                    "m:prev",
                    if browser { 136. } else { 148. },
                    6.,
                    transport_width,
                    32.,
                    "\u{e892}",
                    14.,
                    if browser {
                        "Предыдущая серия"
                    } else {
                        "Предыдущий трек"
                    },
                    browser || t.previous,
                    WHITE,
                );
                glyph(
                    ui,
                    "m:toggle",
                    if browser { 161. } else { 181. },
                    6.,
                    transport_width,
                    32.,
                    if t.playing { "\u{e769}" } else { "\u{e768}" },
                    16.,
                    if t.playing {
                        "Пауза"
                    } else {
                        "Продолжить"
                    },
                    t.can_play,
                    WHITE,
                );
                glyph(
                    ui,
                    "m:next",
                    if browser { 186. } else { 214. },
                    6.,
                    transport_width,
                    32.,
                    "\u{e893}",
                    14.,
                    if browser {
                        "Следующая серия"
                    } else {
                        "Следующий трек"
                    },
                    browser || t.next,
                    WHITE,
                );
            } else {
                glyph(
                    ui,
                    "m:file",
                    179. - shift,
                    6.,
                    34.,
                    32.,
                    "\u{e8e5}",
                    16.,
                    "Открыть аудио или видео",
                    true,
                    WHITE,
                );
                glyph(
                    ui,
                    "m:mixer",
                    213. - shift,
                    6.,
                    34.,
                    32.,
                    "\u{e767}",
                    16.,
                    "Микшер громкости",
                    true,
                    WHITE,
                );
            }
        } else {
            let rest = 159. - self.title_width;
            if rest >= 32. && !artist.is_empty() {
                ui.raw_text(
                    53. + self.title_width,
                    0.,
                    rest,
                    44.,
                    artist,
                    12.6,
                    0xffc6c3cc,
                    400,
                );
            }
        }
        if !hover || browser || local {
            let playing = self.pill_playing(player);
            let heights = spectrum
                .filter(|_| playing)
                .map(meter::Display::scaled)
                .unwrap_or_else(|| self.meter.values(playing, t.preview));
            let ink = if playing && spectrum.is_none() && t.cover.is_none() && t.local_handle == 0 {
                0xffff9055
            } else {
                ui.accent
            };
            let progress = if browser || local {
                self.mini.opacity(hover, ui.motion)
            } else {
                0.
            };
            mini::equalizer(ui, heights, ink, progress);
            if local {
                mini::button(ui, progress, |ui| {
                    crate::pip::mini_toggle(ui, &t.local_id("mini"), t.in_mini, t.mini_tip())
                });
            } else if let Some(choice) = video {
                mini::button(ui, progress, |ui| choice.pill(ui));
            }
        }
    }

    pub fn player(&mut self, ui: &mut Ui, browser: bool) {
        let t = &self.track;
        let music = t.active && t.local_handle == 0 && !browser && t.video != Some(true);
        let cover = t.cover.as_deref().unwrap_or(&self.hills);
        if t.local_handle != 0 {
            local_header(ui, t);
        } else if browser {
            ui.gradient(
                -16.,
                -16.,
                380.,
                526.,
                26.,
                tint(ui.accent, 0.17),
                0xff121217,
            );
        } else {
            ui.rect(-16., -16., 380., 526., 26., cover.tone);
            ui.image(-16., -16., 380., 380., 26., &cover.large);
        }
        cover_button(ui, "m:close", -2., "\u{e76b}", 15., "Закрыть");
        let elapsed = self
            .seek
            .map_or_else(|| t.elapsed(), |s| s.fraction() * t.duration);
        self.lyrics.draw(ui, t, browser, elapsed);
        if music {
            for (id, x, icon, tip) in [
                ("m:file", 275., "\u{e8e5}", "Открыть музыку или видео"),
                ("m:pip", 316., "\u{e8a7}", "Картинка в картинке"),
            ] {
                cover_button(ui, id, x, icon, 15., tip);
            }
        }
        ui.raw_text(
            20.,
            239.,
            308.,
            33.,
            if t.active {
                t.caption()
            } else {
                crate::i18n::tr("Музыка и видео")
            },
            if music { 23. } else { 22. },
            0xffffffff,
            600,
        );
        let artist = if !t.active {
            crate::i18n::tr("Выберите файл или видео из браузера")
        } else if t.local_handle != 0 {
            crate::i18n::tr(match (t.playing, t.in_mini) {
                (true, true) => "Видео с компьютера  ·  Мини-плеер",
                (true, false) => "Видео с компьютера  ·  Воспроизведение",
                (false, true) => "Мини-плеер  ·  Пауза",
                (false, false) => "Видео с компьютера  ·  Пауза",
            })
        } else if t.artist.is_empty() {
            crate::i18n::tr(if t.playing {
                "Воспроизведение"
            } else {
                "На паузе"
            })
        } else {
            &t.artist
        };
        ui.raw_text(20., 272., 308., 24., artist, 14.5, 0xcfffffff, 400);
        if t.active {
            let pos = if t.duration > 0. {
                elapsed / t.duration
            } else {
                0.
            };
            rail(
                ui,
                "m:seek",
                16.,
                300.,
                316.,
                pos as f32,
                t.can_seek,
                t.duration <= 0.,
                "Позиция воспроизведения",
            );
            if t.duration > 0. {
                let elapsed = elapsed.floor();
                let remaining = format!("−{}", stamp(t.duration - elapsed));
                ui.text(20., 322., 145., 19., &stamp(elapsed), 11.5, 0xffddcfd9, 400);
                let width = remaining.chars().count() as f32 * 6.4 + 3.;
                ui.center(
                    329. - width,
                    322.,
                    width,
                    19.,
                    &remaining,
                    11.5,
                    0xffddcfd9,
                    400,
                );
            } else {
                ui.text(20., 322., 140., 19., "—:—", 11.5, 0xffddcfd9, 400);
            }
            if t.local_handle != 0 {
                local_controls(ui, t, &self.play);
            } else {
                if browser || t.previous {
                    ui.button(
                        "m:prev",
                        68.,
                        346.,
                        48.,
                        48.,
                        12.,
                        if browser {
                            "Предыдущая серия"
                        } else {
                            "Предыдущий трек"
                        },
                    );
                }
                if t.can_play {
                    ui.button(
                        "m:toggle",
                        147.,
                        343.,
                        54.,
                        54.,
                        13.,
                        if t.playing {
                            "Пауза"
                        } else {
                            "Продолжить"
                        },
                    );
                }
                if browser || t.next {
                    ui.button(
                        "m:next",
                        232.,
                        346.,
                        48.,
                        48.,
                        12.,
                        if browser {
                            "Следующая серия"
                        } else {
                            "Следующий трек"
                        },
                    );
                }
                ui.image(80., 361., 24., 18., 0., &self.previous);
                ui.image(244., 361., 24., 18., 0., &self.next);
                if t.playing {
                    for left in [164., 177.] {
                        ui.rect(left, 357., 7., 26., 2.7, 0xfffff9f4);
                    }
                } else {
                    ui.image(162., 357., 26., 26., 0., &self.play);
                }
                for (enabled, x) in [
                    (browser || t.previous, 92.),
                    (t.can_play, 174.),
                    (browser || t.next, 256.),
                ] {
                    if !enabled {
                        ui.rect(
                            x - 15.,
                            355.,
                            30.,
                            30.,
                            0.,
                            0xa8000000 | (cover.tone & 0xffffff),
                        );
                    }
                }
                if browser {
                    for (id, label, tip, x) in [
                        ("m:back", "−10 с", "Назад на 10 секунд", 3.),
                        ("m:forward", "+10 с", "Вперёд на 10 секунд", 286.),
                    ] {
                        if t.can_seek {
                            ui.button(id, x, 350., 59., 40., 12., tip);
                        }
                        ui.center(
                            x,
                            350.,
                            59.,
                            40.,
                            label,
                            13.3,
                            if t.can_seek { WHITE } else { GREY },
                            600,
                        );
                    }
                }
                if music {
                    self.lyrics.button(ui);
                    glyph(
                        ui,
                        "m:output",
                        199.,
                        444.,
                        46.,
                        44.,
                        "\u{e7f6}",
                        19.,
                        "Вывод звука",
                        true,
                        WHITE,
                    );
                } else {
                    cover_button(ui, "m:output", 316., "\u{e7f6}", 17., "Вывод звука");
                }
                if !browser {
                    let y = if music { 444. } else { 348. };
                    glyph(
                        ui,
                        "m:shuffle",
                        7.,
                        y,
                        46.,
                        44.,
                        "\u{e8b1}",
                        19.,
                        if t.shuffled {
                            "По порядку"
                        } else {
                            "Перемешать"
                        },
                        t.can_shuffle,
                        if t.shuffled { ui.accent } else { WHITE },
                    );
                    let mode = Repeat(t.repeat);
                    glyph(
                        ui,
                        "m:repeat",
                        295.,
                        y,
                        46.,
                        44.,
                        if mode == Repeat::Track {
                            "\u{e8ed}"
                        } else {
                            "\u{e8ee}"
                        },
                        19.,
                        match mode {
                            Repeat::Track => "Отключить повтор",
                            Repeat::List => "Повторять трек",
                            _ => "Повторять всё",
                        },
                        t.can_repeat,
                        if mode != Repeat::None {
                            ui.accent
                        } else {
                            WHITE
                        },
                    );
                }
            }
        } else {
            labelled(
                ui,
                "m:mixer",
                20.,
                444.,
                149.,
                37.,
                "\u{e9d9}",
                "Микшер",
                false,
                77.,
            );
            labelled(
                ui,
                "m:output",
                179.,
                444.,
                149.,
                37.,
                "\u{e7f6}",
                "Вывод звука",
                false,
                103.,
            );
        }
        if !music {
            video_buttons(
                ui,
                if t.active { 442. } else { 322. },
                t.local_handle != 0,
                browser,
            );
        }
        let demo = t.preview && music;
        let volume = if demo { 62 } else { self.volume() };
        let muted = !demo && self.muted();
        let available = demo || self.available();
        glyph(
            ui,
            "m:mute",
            12.,
            399.,
            32.,
            32.,
            if muted { "\u{e74f}" } else { "\u{e767}" },
            17.,
            if muted {
                "Включить звук"
            } else {
                "Выключить звук"
            },
            available,
            WHITE,
        );
        rail(
            ui,
            "m:volume",
            47.,
            404.,
            230.,
            volume as f32 / 100.,
            available,
            muted || !available,
            "Громкость",
        );
        ui.button(
            "m:mixer-level",
            280.,
            399.,
            57.,
            32.,
            10.,
            "Микшер громкости",
        );
        let text = if available {
            format!("{volume} %")
        } else {
            "—".to_string()
        };
        ui.center(280., 399., 57., 32., &text, 12.5, 0xffe4dee6, 500);
    }

    pub fn episode_reply(&mut self) -> Option<(u64, EpisodeReply)> {
        self.episode_reply.take()
    }
    pub fn request_episode(&self, m: &BrowserMedia, forward: bool, serial: u64) -> bool {
        if m.source.is_empty() || m.source == "browser-tab" || m.title.is_empty() {
            return false;
        }
        let action = if forward {
            Transport::Next
        } else {
            Transport::Previous
        };
        self.media
            .send(MediaRequest::Act(Addressed {
                episode: Some(serial),
                source: m.source.clone(),
                title: m.title.clone(),
                action,
            }))
            .is_ok()
    }
    fn send_external(&self, action: Transport) {
        if self.track.active && self.track.local_handle == 0 {
            let _ = self.media.send(MediaRequest::Act(Addressed {
                episode: None,
                source: self.track.source_app.clone(),
                title: self.track.title.clone(),
                action,
            }));
        }
    }

    fn send_local(&mut self, action: &str, position: f64) -> Vec<Cmd> {
        if self.track.local_handle == 0 {
            return vec![];
        }
        let current = localvideo::current().and_then(Track::from_video);
        let Some(now) = current.filter(|t| t.same_source(&self.track)) else {
            self.seek = None;
            self.probe_local_at = Instant::now();
            return vec![Cmd::Refresh];
        };
        let handle = now.local_handle;
        let ok = match action {
            "toggle" if now.playing == self.track.playing => localvideo::toggle(handle),
            "repeat" if now.repeat == self.track.repeat => localvideo::repeat(handle),
            "mini" if now.in_mini == self.track.in_mini => localvideo::pip(handle),
            "prev" if now.previous => localvideo::episode(handle, false),
            "next" if now.next => localvideo::episode(handle, true),
            "prev" | "next" => {
                return vec![Cmd::Toast(
                    "В этой папке больше нет серий в эту сторону".into(),
                )];
            }
            "seek" if now.can_seek && position.is_finite() => {
                localvideo::seek(handle, position.clamp(0., 1.))
            }
            "start" if now.can_seek => localvideo::seek(handle, 0.),
            "back" | "forward" if now.can_seek => {
                let delta = if action == "back" { -10. } else { 10. };
                let fraction = now.relative_seek(self.seek, delta);
                self.seek = Some(Seek::Sent(fraction, Instant::now()));
                localvideo::seek(handle, fraction)
            }
            _ => return vec![],
        };
        self.probe_local_at = Instant::now() + Duration::from_millis(45);
        if !ok {
            self.seek = None;
            return vec![Cmd::Toast("Окно видео недоступно".into()), Cmd::Refresh];
        }
        if action == "start" {
            self.seek = None;
        }
        if action == "mini" {
            vec![Cmd::Close, Cmd::Refresh]
        } else {
            vec![Cmd::Refresh]
        }
    }

    pub fn cancel_seek(&mut self) {
        if matches!(self.seek, Some(Seek::Preview(_))) {
            self.seek = None;
        }
    }

    pub fn event(&mut self, e: &Event) -> Vec<Cmd> {
        let id = e.id.as_str();
        if id == "m:volume" || id == "m:seek" {
            let volume = id == "m:volume";
            if volume && !self.volume_input(&e.kind) || !volume && !self.track.can_seek {
                return vec![];
            }
            if !volume
                && matches!(e.kind, Kind::Drag | Kind::Up)
                && !matches!(self.seek, Some(Seek::Preview(_)))
            {
                return vec![];
            }
            let current = if volume {
                self.volume() as f64 / 100.
            } else {
                self.seek.map_or_else(
                    || self.track.elapsed() / self.track.duration.max(0.001),
                    Seek::fraction,
                )
            };
            let fraction = match e.kind {
                Kind::Click | Kind::Down | Kind::Drag | Kind::Up => {
                    (e.x as f64 - 4.) / (if volume { 222. } else { 308. })
                }
                Kind::Wheel(delta) if volume => current + 0.02 * delta.signum() as f64,
                Kind::Key(key, _, _) => match key {
                    0x25 | 0x28 => current - 0.02,
                    0x26 | 0x27 => current + 0.02,
                    0x24 => 0.,
                    0x23 => 1.,
                    _ => return vec![],
                },
                _ => return vec![],
            }
            .clamp(0., 1.);
            if volume {
                let value = (fraction * 100.).round() as i32;
                self.set_volume(value);
                if value > 0 && self.muted() && !matches!(e.kind, Kind::Wheel(_)) {
                    self.set_muted(false);
                }
            } else {
                let preview = matches!(e.kind, Kind::Down | Kind::Drag);
                let duplicate = matches!(self.seek, Some(Seek::Sent(v, at))
                    if at.elapsed() < Duration::from_millis(100) && (v - fraction).abs() < 0.0001);
                self.seek = Some(if preview {
                    Seek::Preview(fraction)
                } else {
                    Seek::Sent(fraction, Instant::now())
                });
                if !preview && !duplicate {
                    if self.track.local_handle != 0 {
                        return self.send_local("seek", fraction);
                    }
                    self.send_external(Transport::Seek(fraction));
                }
            }
            return vec![Cmd::Refresh];
        }
        if e.kind != Kind::Click {
            return vec![];
        }
        if id == "m:lyrics" || id.starts_with("m:lyrics:") {
            if let Some(position) = self.lyrics.click(id, &self.track) {
                self.seek = Some(Seek::Sent(position, Instant::now()));
                self.send_external(Transport::Seek(position));
            }
            return vec![Cmd::Refresh];
        }
        if let Some((handle, op)) = id.strip_prefix("m:local:").and_then(|s| s.split_once(':')) {
            if handle.parse::<isize>().ok() == Some(self.track.local_handle)
                && self.track.local_handle != 0
            {
                return self.send_local(op, 0.);
            }
            return vec![];
        }
        if self.track.local_handle != 0 && matches!(id, "m:prev" | "m:next") {
            return self.send_local(&id[2..], 0.);
        }
        if self.track.local_handle != 0 && matches!(id, "m:back" | "m:forward") {
            return self.send_local(&id[2..], 0.);
        }
        if matches!(id, "m:back" | "m:forward") && self.track.can_seek && self.track.duration > 0. {
            let delta = if id == "m:back" { -10. } else { 10. };
            let pos = self.track.relative_seek(self.seek, delta);
            self.seek = Some(Seek::Sent(pos, Instant::now()));
            self.send_external(Transport::Seek(pos));
            return vec![Cmd::Refresh];
        }
        // Space in the player is dispatched as m:toggle by the host.
        if id == "m:toggle" && self.track.local_handle != 0 {
            return self.send_local("toggle", 0.);
        }
        let action = match id {
            "m:pill" => return vec![Cmd::Open("music")],
            "m:close" => return vec![Cmd::Close],
            "m:mute" => {
                self.set_muted(!self.muted());
                return vec![Cmd::Refresh];
            }
            "m:file" => return vec![Cmd::Close, Cmd::FilePicker],
            "m:pip" => return vec![Cmd::Open("pip")],
            "m:mixer" | "m:mixer-level" => {
                return vec![
                    Cmd::Close,
                    Cmd::Launch("ms-settings:apps-volume".into(), String::new()),
                ];
            }
            "m:output" => return vec![Cmd::Open("outputs")],
            "m:toggle" => Transport::Toggle,
            "m:prev" => Transport::Previous,
            "m:next" => Transport::Next,
            "m:repeat" => Transport::Repeat,
            "m:shuffle" => Transport::Shuffle,
            _ => return vec![],
        };
        self.send_external(action);
        vec![]
    }
}
impl Drop for Sound {
    fn drop(&mut self) {
        let _ = self.audio.send(AudioRequest::Quit);
        let _ = self.media.send(MediaRequest::Quit);
    }
}
fn local_header(ui: &mut Ui, t: &Track) {
    // A native video symbol communicates the source without fabricating a
    // thumbnail or reusing the cover from an unrelated browser session.
    ui.rect(-16., -16., 380., 526., 26., 0xff181822);
    ui.gradient(
        -16.,
        -16.,
        380.,
        258.,
        26.,
        tint(ui.accent, 0.26),
        0xff181822,
    );
    ui.rect(125., 40., 98., 82., 24., 0x16ffffff);
    ui.icon(125., 40., 98., 82., "\u{e714}", 46., ui.accent);
    ui.rect(76., 153., 196., 40., 14., ui.accent);
    if ui.button(&t.local_id("mini"), 76., 153., 196., 40., 14., t.mini_tip()) {
        ui.rect(76., 153., 196., 40., 14., 0x1d382052);
    }
    let left = if t.in_mini { 109. } else { 92. };
    ui.icon(left, 153., 20., 40., "\u{e8a7}", 15., 0xff29203f);
    ui.text(
        left + 26.,
        153.,
        270. - left - 29.,
        40.,
        t.mini_tip(),
        13.5,
        0xff29203f,
        600,
    );
    cover_button(ui, "m:output", 316., "\u{e7f6}", 17., "Вывод звука");
}
fn local_controls(ui: &mut Ui, t: &Track, play: &Image) {
    glyph(
        ui,
        &t.local_id("repeat"),
        267.,
        -3.,
        38.,
        36.,
        "\u{e8ed}",
        17.,
        if t.repeat != 0 {
            "Отключить повтор"
        } else {
            "Повторять видео"
        },
        true,
        if t.repeat != 0 { ui.accent } else { WHITE },
    );
    for (x, id, text, tip) in [
        (64., "back", "−10 с", "Назад на 10 секунд"),
        (228., "forward", "+10 с", "Вперёд на 10 секунд"),
    ] {
        if t.can_seek {
            ui.button(&t.local_id(id), x, 349., 56., 42., 12., tip);
        }
        ui.center(
            x,
            349.,
            56.,
            42.,
            text,
            15.,
            if t.can_seek { WHITE } else { 0x59ffffff },
            600,
        );
    }
    ui.button(
        &t.local_id("toggle"),
        147.,
        343.,
        54.,
        54.,
        13.,
        if t.playing {
            "Пауза"
        } else {
            "Продолжить"
        },
    );
    if t.playing {
        for left in [165., 177.] {
            ui.rect(left, 358.5, 6., 23., 2.4, 0xfffff9f4);
        }
    } else {
        ui.image(163., 358.5, 23., 23., 0., play);
    }
    glyph(
        ui,
        &t.local_id("start"),
        43.,
        -3.,
        38.,
        36.,
        "\u{e72c}",
        16.,
        "С начала",
        t.can_seek,
        WHITE,
    );
    for (id, x, g, tip, on) in [
        ("prev", 8., "\u{e892}", "Предыдущая серия", t.previous),
        ("next", 294., "\u{e893}", "Следующая серия", t.next),
    ] {
        glyph(
            ui,
            &t.local_id(id),
            x,
            348.,
            46.,
            44.,
            g,
            18.,
            tip,
            on,
            WHITE,
        );
    }
}
fn video_buttons(ui: &mut Ui, y: f32, local: bool, browser: bool) {
    let ink = 0xff262032;
    ui.rect(8., y, 137., 42., 14., ui.accent);
    if ui.button(
        "m:file",
        8.,
        y,
        137.,
        42.,
        14.,
        "Открыть аудио или видео на компьютере",
    ) {
        ui.rect(8., y, 137., 42., 14., 0x172b1c42);
    }
    ui.icon(18., y, 18., 42., "\u{e8e5}", 15., ink);
    ui.text(42., y, 100., 42., "Открыть файл", 13., ink, 600);
    ui.rect(153., y, 187., 42., 14., 0x26ffffff);
    ui.button(
        "m:pip",
        153.,
        y,
        187.,
        42.,
        14.,
        if browser {
            "Показать все источники и выбрать плеер"
        } else if local {
            "Выбрать видео из браузера для режима «Картинка в картинке»"
        } else {
            "Открыть видео из браузера или плеера поверх других окон"
        },
    );
    let x = 165.;
    let top = y + 15.;
    ui.line(x, top, x + 15., top, 1.3, WHITE);
    ui.line(x, top + 11., x + 15., top + 11., 1.3, WHITE);
    ui.line(x, top, x, top + 11., 1.3, WHITE);
    ui.line(x + 15., top, x + 15., top + 11., 1.3, WHITE);
    ui.rect(x + 6.8, top + 4.5, 6.2, 4.6, 0.7, WHITE);
    ui.text(
        188.,
        y,
        147.,
        42.,
        if browser {
            "Выбрать плеер"
        } else if local {
            "Видео из браузера"
        } else {
            "Картинка в картинке"
        },
        13.,
        WHITE,
        600,
    );
}
fn stamp(value: f64) -> String {
    let sec = value.max(0.) as u64;
    if sec >= 3600 {
        format!("{}:{:02}:{:02}", sec / 3600, (sec / 60) % 60, sec % 60)
    } else {
        format!("{}:{:02}", sec / 60, sec % 60)
    }
}
fn cover_button(ui: &mut Ui, id: &str, x: f32, icon: &str, size: f32, tip: &str) {
    // Change the single disk's tint without layering another hover shape
    // over the artwork. Keep the entire hit target at every scale.
    let side = 34.;
    let y = -2.;
    let hover = ui.hit(id, x, y, side, side, tip);
    let fill = if ui.pressed == id {
        0x9a24232d
    } else if hover {
        0x78403e48
    } else {
        0x65090812
    };
    ui.rect(x, y, side, side, side / 2., fill);
    ui.icon(x, y, side, side, icon, size, WHITE);
}
#[allow(clippy::too_many_arguments)]
fn glyph(
    ui: &mut Ui,
    id: &str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    glyph: &str,
    size: f32,
    tip: &str,
    on: bool,
    c: u32,
) {
    if on {
        ui.button(id, x, y, w, h, 10., tip);
    }
    ui.icon(x, y, w, h, glyph, size, if on { c } else { 0x59ffffff });
}
#[allow(clippy::too_many_arguments)]
fn labelled(
    ui: &mut Ui,
    id: &str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    glyph: &str,
    label: &str,
    primary: bool,
    group: f32,
) {
    let (radius, tone, foreground, size) = if primary {
        (16., ui.accent, 0xff262032, 14.5)
    } else {
        (13., 0x14ffffff, 0xfffaf4fe, 13.)
    };
    ui.rect(x, y, w, h, radius, tone);
    if ui.button(id, x, y, w, h, radius, label) && primary {
        ui.rect(x, y, w, h, radius, 0x172b1c42);
    }
    let left = x + (w - group) / 2.;
    ui.icon(
        left,
        y + 0.5,
        18.,
        h,
        glyph,
        if primary { 17. } else { 15. },
        foreground,
    );
    ui.text(
        left + 25.,
        y,
        x + w - left - 28.,
        h,
        label,
        size,
        foreground,
        600,
    );
}
#[allow(clippy::too_many_arguments)]
pub fn rail(
    ui: &mut Ui,
    id: &str,
    x: f32,
    y: f32,
    w: f32,
    value: f32,
    enabled: bool,
    dim: bool,
    tip: &str,
) {
    let hover = enabled && ui.hit(id, x, y, w, 22., tip);
    let extent = (w - 8.) * value.clamp(0., 1.);
    ui.rect(
        x + 4.,
        y + 9.,
        w - 8.,
        4.,
        2.,
        if dim { 0x22ffffff } else { 0x47ffffff },
    );
    if extent > 0. {
        ui.rect(
            x + 4.,
            y + 9.,
            extent,
            4.,
            2.,
            if dim { 0x8cffffff } else { 0xffffffff },
        );
    }
    if hover || ui.pressed == id || ui.focus == id {
        ui.rect(x - 1. + extent, y + 6., 10., 10., 5., 0xffffffff);
    }
}

#[cfg(test)]
mod transport_tests {
    use super::*;

    // Do not open a real audio endpoint, window, or external media session.
    fn isolated() -> (
        Sound,
        Receiver<AudioRequest>,
        Receiver<MediaRequest>,
        Sender<Update>,
    ) {
        let (tx, updates) = mpsc::channel();
        let (audio, audio_rx) = mpsc::channel();
        let (media, media_rx) = mpsc::channel();
        let image = Image::new(1, 1, vec![0; 4]);
        let track = Track {
            active: true,
            title: "Тест".into(),
            source_app: "Chrome".into(),
            can_seek: true,
            duration: 100.,
            position: 20.,
            ..Default::default()
        };
        let sound = Sound {
            audio,
            media,
            updates,
            state: Levels {
                endpoint: Some("speakers".into()),
                volume: 90,
                muted: false,
            },
            meter: meter::Display::default(),
            mini: mini::Reveal::default(),
            lyrics: lyrics::Panel::default(),
            volume_drag: VolumeDrag::default(),
            revision: 0,
            browser_slot: BrowserSlot::default(),
            browsers: vec![],
            external: track.clone(),
            track,
            local: None,
            probe_local_at: Instant::now() + Duration::from_secs(60),
            hills: Arc::new(Cover {
                small: image.clone(),
                large: image.clone(),
                tone: 0,
            }),
            message: None,
            episode_reply: None,
            previous: image.clone(),
            next: image.clone(),
            play: image,
            title_width: 0.,
            seek: None,
        };
        (sound, audio_rx, media_rx, tx)
    }

    fn input(id: &str, kind: Kind) -> Event {
        Event {
            id: id.into(),
            kind,
            x: 158.,
            y: 0.,
        }
    }

    #[test]
    fn mini_video_keeps_its_target_but_only_draws_the_button_on_hover() {
        use crate::ui::Draw;
        let (mut sound, _, _, _) = isolated();
        let mut pip = crate::pip::Choice::default();
        pip.preview_demo(&mut sound);
        let id = pip.pill_video().unwrap().label();
        let apps = crate::apps::Apps::offline();
        for hover in ["", "m:pill", "m:next", id.as_str(), ""] {
            let mut ui = Ui::new(254., 44., WHITE);
            ui.hover = hover.into();
            sound.pill(&mut ui, Some(&pip), &apps, Some([0.3, 0.6, 0.8, 0.1]));
            assert!(ui.hits.iter().any(|hit| hit.id == id));
            let bars = ui
                .ops
                .iter()
                .filter(|op| matches!(op, Draw::Box(r, _, _) if r.x > 220. && r.w == 2.7))
                .count();
            assert_eq!(bars, if hover.is_empty() { 4 } else { 0 });
            let icon = ui.ops.iter().any(|op| matches!(op, Draw::Line(..)));
            assert_eq!(icon, !hover.is_empty());
        }
    }

    #[test]
    fn local_video_uses_the_same_reversible_pip_slot_and_never_targets_a_browser() {
        use crate::ui::{Draw, Rect};
        let (mut sound, _, _, _) = isolated();
        let mut pip = crate::pip::Choice::default();
        pip.preview_demo(&mut sound);
        let apps = crate::apps::Apps::offline();
        sound.track.local_handle = 321;
        let id = sound.track.local_id("mini");
        for mini in [false, true] {
            sound.track.in_mini = mini;
            for hover in ["", "m:pill", id.as_str(), ""] {
                let mut ui = Ui::new(254., 44., WHITE);
                ui.hover = hover.into();
                sound.pill(&mut ui, Some(&pip), &apps, Some([0.3, 0.6, 0.8, 0.1]));
                let hit = ui.hits.iter().find(|h| h.id == id).unwrap();
                assert_eq!(hit.rect, Rect::new(212., 3., 40., 38.));
                assert!(!ui.hits.iter().any(|h| h.id.starts_with("v:go:")));
                assert_eq!(
                    ui.ops.iter().any(|op| matches!(op, Draw::Line(..))),
                    !hover.is_empty()
                );
                assert_eq!(
                    ui.ops
                        .iter()
                        .filter(|op| matches!(op, Draw::Box(r, _, _) if r.x > 220. && r.w == 2.7))
                        .count(),
                    if hover.is_empty() { 4 } else { 0 }
                );
                if !hover.is_empty() {
                    for action in ["toggle", "repeat"] {
                        let t = ui
                            .hits
                            .iter()
                            .find(|h| h.id == sound.track.local_id(action))
                            .unwrap();
                        assert!(t.rect.x + t.rect.w <= hit.rect.x);
                    }
                }
            }
        }
        sound.track.local_handle = 654;
        assert!(sound.event(&input(&id, Kind::Click)).is_empty());
    }
    #[test]
    fn mini_meter_handles_a_tab_before_transport_and_respects_pause() {
        let (mut sound, audio, _, _) = isolated();
        let mut tab = crate::players::BrowserWindow {
            hwnd: 0,
            owner: 0,
            name: "Browser",
            title: "Video".into(),
        }
        .manual();
        tab.media = Some(
            BrowserMeta {
                playing: true,
                video: Some(true),
                ..Default::default()
            }
            .into_public(None),
        );
        sound.track.active = false;
        let now = Instant::now();
        let playing = sound.pill_playing(Some(&tab));
        assert!(playing && !sound.pill_playing(None));
        sound.sample_meter(now, playing);
        assert!(matches!(audio.try_recv(), Ok(AudioRequest::Peak(_))));
        // The last browser scan can still say "playing" just after pausing.
        sound.track.active = true;
        assert!(!sound.pill_playing(Some(&tab)));
        sound.track.playing = true;
        assert!(sound.pill_playing(Some(&tab)));
    }

    #[test]
    fn cover_buttons_keep_one_circle_for_hover_and_press() {
        use crate::ui::Draw;
        for id in ["m:file", "m:pip", "m:close", "m:output"] {
            let mut colors = Vec::new();
            for state in 0..3 {
                let mut ui = Ui::new(348., 494., 0xff7799ff);
                if state > 0 {
                    ui.hover = id.into();
                }
                if state == 2 {
                    ui.pressed = id.into();
                }
                cover_button(&mut ui, id, 275., "\u{e8e5}", 15., "Открыть файл");
                assert_eq!(ui.hits.len(), 1);
                let [Draw::Box(bg, r, color), Draw::Text(icon, ..)] = &ui.ops[..] else {
                    panic!("expected one disk and one glyph");
                };
                assert_eq!(*bg, ui.hits[0].rect);
                assert_eq!(*icon, *bg);
                assert_eq!(bg.w, bg.h);
                assert_eq!(*r, bg.w / 2.);
                colors.push(*color);
            }
            colors.sort_unstable();
            colors.dedup();
            assert_eq!(colors.len(), 3);
        }
    }

    #[test]
    fn lyrics_toggle_keeps_transport_and_focus_and_does_not_send_commands() {
        let (mut sound, audio, media, _) = isolated();
        sound.track = Track {
            active: true,
            source_app: "Player".into(),
            title: "Зимний свет".into(),
            artist: "Тест".into(),
            artist_credit: true,
            video: Some(false),
            can_play: true,
            can_seek: true,
            can_shuffle: true,
            can_repeat: true,
            previous: true,
            next: true,
            duration: 123.,
            ..Default::default()
        };
        let scene = |sound: &mut Sound| {
            let mut ui = Ui::new(348., 494., 0xff77c8ff);
            ui.focus = "m:seek".into();
            sound.player(&mut ui, false);
            assert_eq!(ui.focus, "m:seek");
            for name in [
                "m:close",
                "m:file",
                "m:pip",
                "m:prev",
                "m:toggle",
                "m:next",
                "m:seek",
                "m:mute",
                "m:volume",
                "m:mixer-level",
                "m:shuffle",
                "m:lyrics",
                "m:output",
                "m:repeat",
            ] {
                let hit = ui.hits.iter().find(|h| h.id == name).unwrap();
                let rect = hit.rect;
                let top = ui
                    .hits
                    .iter()
                    .rev()
                    .find(|h| h.rect.contains(rect.x + rect.w / 2., rect.y + rect.h / 2.))
                    .unwrap();
                assert_eq!(top.id, name);
            }
            ui
        };
        let closed = scene(&mut sound);
        assert!(!closed.hits.iter().any(|h| h.id.starts_with("m:lyrics:")));
        assert!(matches!(
            sound.event(&input("m:lyrics", Kind::Click)).as_slice(),
            [Cmd::Refresh]
        ));
        let open = scene(&mut sound);
        let web = open
            .hits
            .iter()
            .find(|h| h.id.ends_with(":lrclib"))
            .unwrap();
        assert!(open.ops.iter().any(|op| matches!(op, crate::ui::Draw::Text(_, text, ..) if text.contains("исполнитель и название"))));
        assert!(sound.event(&input(&web.id, Kind::Down)).is_empty());
        assert!(matches!(
            sound.event(&input("m:lyrics", Kind::Click)).as_slice(),
            [Cmd::Refresh]
        ));
        let closed_again = scene(&mut sound);
        assert!(closed.ops == closed_again.ops);
        assert!(media.try_recv().is_err() && audio.try_recv().is_err());
    }

    #[test]
    fn browser_and_local_video_keep_their_controls_and_never_offer_lyrics() {
        let (mut sound, _, _, _) = isolated();
        sound.track.can_play = true;
        sound.track.video = Some(true);
        let mut browser = Ui::new(348., 494., 0xff77c8ff);
        sound.player(&mut browser, true);
        for id in [
            "m:file",
            "m:pip",
            "m:prev",
            "m:next",
            "m:toggle",
            "m:back",
            "m:forward",
            "m:output",
        ] {
            assert!(browser.hits.iter().any(|h| h.id == id));
        }
        assert!(!browser.hits.iter().any(|h| h.id.starts_with("m:lyrics")));
        sound.track.local_handle = 123;
        sound.track.previous = true;
        sound.track.next = true;
        let mut local = Ui::new(348., 494., 0xff77c8ff);
        sound.player(&mut local, false);
        for action in [
            "mini", "toggle", "prev", "next", "start", "back", "forward", "repeat",
        ] {
            assert!(
                local
                    .hits
                    .iter()
                    .any(|h| h.id == sound.track.local_id(action))
            );
        }
        assert!(!local.hits.iter().any(|h| h.id.starts_with("m:lyrics")));
    }

    #[test]
    fn refresh_excludes_commands_for_the_previous_output() {
        let (mut sound, requests, _, tx) = isolated();
        let old = sound.state.clone();
        let new = Levels {
            endpoint: Some("headphones".into()),
            volume: 8,
            muted: false,
        };
        sound.set_volume(94);
        sound.set_muted(true);
        sound.adjust_app(1, 10);
        let mut batch = AudioBatch::default();
        let mut revision = 0;
        for request in requests.try_iter() {
            assert!(batch.push(request, &mut revision));
        }
        let changes = batch.for_device("speakers").unwrap();
        assert_eq!(changes.volume, Some(94));
        assert_eq!(changes.mute, Some(true));
        assert_eq!(changes.apps.get(&1), Some(&10));
        assert!(batch.for_device("headphones").is_none());
        sound.refresh_output();
        tx.send(Update::Audio(old, revision)).unwrap();
        sound.poll();
        assert!(!sound.available());
        sound.event(&input("m:volume", Kind::Wheel(1)));
        assert!(batch.push(requests.try_recv().unwrap(), &mut revision));
        assert!(batch.endpoint.is_none());
        assert!(requests.try_recv().is_err());
        tx.send(Update::Audio(new, revision)).unwrap();
        sound.poll();
        sound.event(&input("m:volume", Kind::Wheel(1)));
        assert!(batch.push(requests.try_recv().unwrap(), &mut revision));
        let changes = batch.for_device("headphones").unwrap();
        assert_eq!(changes.volume, Some(10));
        assert!(changes.mute.is_none() && changes.apps.is_empty());
    }

    #[test]
    fn changing_outputs_cancels_the_previous_slider_drag() {
        let (mut sound, requests, _, tx) = isolated();
        assert!(sound.volume_input(&Kind::Down));
        let new = Levels {
            endpoint: Some("headphones".into()),
            volume: 8,
            muted: false,
        };
        tx.send(Update::Audio(new, 0)).unwrap();
        sound.poll();
        sound.event(&input("m:volume", Kind::Drag));
        sound.event(&input("m:volume", Kind::Up));
        assert_eq!(sound.volume(), 8);
        assert!(requests.try_recv().is_err());
    }

    #[test]
    fn repeated_skips_build_on_the_last_command() {
        let (mut sound, _, commands, _) = isolated();
        for (id, seconds) in [("m:forward", 30.), ("m:forward", 40.), ("m:back", 30.)] {
            sound.event(&input(id, Kind::Click));
            let MediaRequest::Act(Addressed {
                action: Transport::Seek(f),
                ..
            }) = commands.try_recv().unwrap()
            else {
                panic!("expected a seek")
            };
            assert!((f * 100. - seconds).abs() < 0.0001);
        }
        sound.seek = Some(Seek::Sent(0.7, Instant::now() - Duration::from_secs(1)));
        sound.poll();
        assert!(sound.seek.is_none());
    }

    #[test]
    fn seek_commits_only_on_release_and_cancels_on_capture_loss() {
        let (mut sound, _, commands, _) = isolated();
        sound.event(&input("m:seek", Kind::Down));
        assert!(!sound.seek.unwrap().expired());
        sound.poll();
        sound.cancel_seek();
        sound.event(&input("m:seek", Kind::Up));
        assert!(sound.seek.is_none() && commands.try_recv().is_err());
        for kind in [Kind::Down, Kind::Drag, Kind::Up] {
            sound.event(&input("m:seek", kind));
        }
        assert!(matches!(
            commands.try_recv().unwrap(),
            MediaRequest::Act(Addressed {
                action: Transport::Seek(0.5),
                ..
            })
        ));
        assert!(commands.try_recv().is_err());
    }
}

#[cfg(test)]
mod browser_tests {
    use super::*;
    use std::io::Cursor;
    #[test]
    fn music_tile_uses_only_one_image_and_preserves_a_real_cover() {
        use crate::ui::Draw;
        let mut pixels = [0u8, 0, 0, 0].repeat(128 * 128);
        for (i, p) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (i % 128, i / 128);
            if (16..112).contains(&x) && (16..112).contains(&y) {
                *p = [
                    if x < 64 { 230 } else { 20 },
                    if y < 64 { 25 } else { 190 },
                    45,
                    255,
                ];
            }
        }
        let icon = Image::new(128, 128, pixels.clone());
        let shell_tile = crate::icon_scale::resize(&icon, 64);
        let mut poster = pixels;
        for y in 0..15 {
            for x in 0..15 {
                let off = (y * 128 + x) * 4;
                poster[off..off + 4].copy_from_slice(&[80, 100, 215, 255]);
            }
        }
        let art = Image::new(128, 128, poster);
        assert!(is_icon_art(&shell_tile, &icon));
        assert!(!is_icon_art(&art, &icon));
        let mut ui = Ui::new(254., 44., 0xffb49aff);
        media_tile(&mut ui, Some(&art), Some(&icon), &shell_tile);
        assert!(
            matches!(ui.ops.as_slice(),[Draw::Art(_,_,i,true)] if Arc::ptr_eq(&i.bgra,&art.bgra))
        );
        ui.ops.clear();
        media_tile(&mut ui, None, Some(&icon), &shell_tile);
        assert!(
            matches!(ui.ops.as_slice(),[Draw::AppIcon(_,i,None)] if Arc::ptr_eq(&i.bgra,&icon.bgra))
        );
        ui.ops.clear();
        media_tile(&mut ui, Some(&art), None, &shell_tile);
        assert!(
            matches!(ui.ops.as_slice(),[Draw::Art(_,_,i,true)] if Arc::ptr_eq(&i.bgra,&art.bgra))
        );
    }
    fn sample(name: &str, w: u32, h: u32) -> Candidate {
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        for (i, p) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *p = [(i % 241) as u8, 17, 173, 255];
        }
        let art = Image::new(w, h, pixels);
        let meta = BrowserMeta {
            source: "Opaque.Test.AUMID.2093".into(),
            title: name.into(),
            video: Some(true),
            duration: 180.,
            art: Some(PreviewId::of(&art)),
            ..Default::default()
        };
        Candidate {
            meta,
            image: Some(art),
            refresh: Instant::now(),
        }
    }
    fn receive(buf: &[u8], cache: &mut PreviewCache<Image>) -> Vec<BrowserMedia> {
        let mut input = Cursor::new(buf);
        let Frame::Browsers(n) = get::<Frame>(&mut input, 65536).unwrap() else {
            panic!("browser header")
        };
        let result = read_browsers(&mut input, n as usize, cache).unwrap();
        assert_eq!(input.position() as usize, buf.len());
        result
    }
    #[test]
    fn exact_browser_kind_and_current_candidate() {
        use windows::Media::MediaPlaybackType as Type;
        assert_eq!(browser_kind(Type::Video, Type::Unknown), Some(true));
        assert_eq!(browser_kind(Type::Unknown, Type::Video), Some(true));
        assert_eq!(browser_kind(Type::Music, Type::Unknown), Some(false));
        assert_eq!(browser_kind(Type::Unknown, Type::Unknown), None);
        let mut rows = vec![sample("Эфир", 40, 24), sample("Ролик", 40, 24)];
        let app = "Opaque.Test.AUMID.2093";
        assert_eq!(current_index(&rows, app, None), None);
        assert_eq!(current_index(&rows, app, Some("Ролик")), Some(1));
        rows.push(sample("Ролик", 40, 24));
        assert_eq!(current_index(&rows, app, Some("Ролик")), None);
    }
    #[test]
    fn original_aspect_and_allocation_bounds() {
        assert_eq!(aspect_size(1920, 1080, 480, 300), Some((480, 270)));
        assert_eq!(aspect_size(640, 480, 480, 300), Some((400, 300)));
        assert_eq!(aspect_size(900, 1600, 480, 300), Some((169, 300)));
        assert_eq!(aspect_size(117, 83, 480, 300), Some((117, 83)));
        assert_eq!(aspect_size(0, 200, 480, 300), None);
        assert_eq!(aspect_size(12000, 12000, 480, 300), None);
        for n in 1..=MAX_BROWSER_SESSIONS {
            let (w, h) = preview_bounds(n);
            assert!(n * w as usize * h as usize * 4 <= PREVIEW_BUDGET);
        }
    }
    #[test]
    fn ipc_sends_pixels_once_and_skips_identical_snapshots() {
        let mut output = BrowserOut::default();
        let mut cache = PreviewCache::default();
        let mut rows = vec![sample("Плеер 1", 320, 180), sample("Плеер 2", 320, 180)];
        rows[0].meta.playing = true;
        rows[1].meta.current = true;
        let mut data = Vec::new();
        assert!(output.send(&mut data, &rows).unwrap());
        assert!(data.len() < 320 * 180 * 4 + 1600);
        let first = receive(&data, &mut cache);
        assert_eq!(first.len(), 2);
        let a = first[0].art.as_ref().unwrap();
        assert!(Arc::ptr_eq(&a.bgra, &first[1].art.as_ref().unwrap().bgra));
        assert_eq!((a.w, a.h), (320, 180));
        assert!(first[0].playing && first[1].current);
        data.clear();
        assert!(!output.send(&mut data, &rows).unwrap());
        assert!(data.is_empty());
        rows[0].meta.elapsed = 1.;
        assert!(output.send(&mut data, &rows).unwrap());
        assert!(data.len() < 1600);
        let next = receive(&data, &mut cache);
        assert_eq!(next[0].elapsed, 1.);
        assert!(Arc::ptr_eq(&a.bgra, &next[0].art.as_ref().unwrap().bgra));
        data.clear();
        assert!(output.send(&mut data, &[]).unwrap());
        assert!(receive(&data, &mut cache).is_empty());
        data.clear();
        assert!(output.send(&mut data, &rows).unwrap());
        assert!(data.len() < 1600);
        assert_eq!(receive(&data, &mut cache).len(), 2);
    }
    #[test]
    fn small_square_preview_can_be_shared_with_primary_in_both_directions() {
        for first_primary in [false, true] {
            let row = sample("Один", 124, 124);
            let pixels = row.image.as_ref().unwrap().bgra.to_vec();
            let t = Track {
                active: true,
                cover_key: row.meta.art.unwrap().hash,
                ..Track::default()
            };
            let mut out = BrowserOut::default();
            let mut wire = Vec::new();
            if first_primary {
                out.send_primary(&mut wire, t, Some(pixels)).unwrap();
                out.send(&mut wire, &[row]).unwrap();
            } else {
                out.send(&mut wire, &[row]).unwrap();
                out.send_primary(&mut wire, t, Some(pixels)).unwrap();
            }
            assert!(wire.len() < 124 * 124 * 4 + 1500);
            let (tx, rx) = mpsc::channel();
            let (notify, _ack) = mpsc::sync_channel(1);
            let list = BrowserSlot::default();
            let done = media_frames(Cursor::new(wire), tx, notify, list.clone()).unwrap_err();
            assert_eq!(done.kind(), io::ErrorKind::UnexpectedEof);
            assert!(matches!(
                rx.try_recv(),
                Ok(Update::Media(Track { cover: Some(_), .. }))
            ));
            assert_eq!(
                list.lock().unwrap().as_ref().unwrap()[0]
                    .art
                    .as_ref()
                    .unwrap()
                    .w,
                124
            );
        }
    }
    #[test]
    fn malformed_or_oversized_previews_do_not_allocate() {
        let mut cache = PreviewCache::<()>::default();
        for hash in 1..=512 {
            cache
                .put(
                    PreviewId {
                        hash,
                        w: 480,
                        h: 300,
                    },
                    (),
                )
                .unwrap();
            assert!(cache.bytes <= PREVIEW_BUDGET);
            assert!(cache.entries.len() <= PREVIEW_LIMIT);
        }
        assert!(
            cache
                .get(PreviewId {
                    hash: 1,
                    w: 480,
                    h: 300
                })
                .is_none()
        );
        assert!(
            cache
                .put(
                    PreviewId {
                        hash: 1,
                        w: 481,
                        h: 300
                    },
                    ()
                )
                .is_err()
        );
        let meta = BrowserMeta {
            art: Some(PreviewId {
                hash: 42,
                w: u32::MAX,
                h: u32::MAX,
            }),
            ..Default::default()
        };
        let mut data = vec![];
        put(&mut data, &(meta, true)).unwrap();
        assert!(read_browsers(&mut Cursor::new(data), 1, &mut PreviewCache::default()).is_err());
        assert!(
            read_browsers(
                &mut Cursor::new(vec![]),
                MAX_BROWSER_SESSIONS + 1,
                &mut PreviewCache::default()
            )
            .is_err()
        );
    }
    #[test]
    fn winrt_decodes_wide_image_without_removing_edges() -> WinResult<()> {
        use windows::Graphics::Imaging::BitmapEncoder;
        use windows::Storage::Streams::{InMemoryRandomAccessStream, RandomAccessStreamReference};
        let _apartment = Apartment::new()?;
        let stream = InMemoryRandomAccessStream::new()?;
        let encoder = complete!(BitmapEncoder::CreateAsync(
            BitmapEncoder::PngEncoderId()?,
            &stream
        ));
        let mut data = vec![0; 960 * 540 * 4];
        for (i, pixel) in data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *pixel = if i % 960 < 100 {
                [0, 0, 255, 255]
            } else if i % 960 > 860 {
                [255, 0, 0, 255]
            } else {
                [0, 255, 0, 255]
            };
        }
        encoder.SetPixelData(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Premultiplied,
            960,
            540,
            96.,
            96.,
            &data,
        )?;
        complete!(encoder.FlushAsync());
        stream.Seek(0)?;
        let thumb: IRandomAccessStreamReference =
            RandomAccessStreamReference::CreateFromStream(&stream)?.cast()?;
        let image = full_image(&thumb, (480, 300), Instant::now() + Duration::from_secs(3))?;
        assert_eq!((image.w, image.h), (480, 270));
        assert_eq!(&image.bgra[..4], &[0, 0, 255, 255]);
        assert_eq!(&image.bgra[image.bgra.len() - 4..], &[255, 0, 0, 255]);
        Ok(())
    }
}
