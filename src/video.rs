// Проигрыватель локального видео в отдельном процессе «Лунокрая».
// Media Foundation выводит кадры в собственный HWND, интерфейс рисует только полосы управления.
#[path = "video_episodes.rs"]
mod episodes;
#[path = "video_restore.rs"]
mod recovery;
#[path = "wall_video.rs"]
pub(crate) mod wall;
use crate::{
    edit::Editor,
    graphics::Renderer,
    layout::Place,
    localvideo::{self, Control, FRAME, Publisher},
    ui::{GREY, INK, Ui, WHITE},
};
use episodes::Episodes;
use std::{
    cell::RefCell,
    path::{Component, Path, PathBuf, Prefix},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    Media::MediaFoundation::*,
    Storage::FileSystem::{
        FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
        FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_ATTRIBUTE_REPARSE_POINT, GetDriveTypeW,
        GetFileAttributesW, INVALID_FILE_ATTRIBUTES,
    },
    System::{
        Com::{
            COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize,
            StructuredStorage::PROPVARIANT,
        },
        LibraryLoader::GetModuleHandleW,
    },
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
use windows::core::{BOOL, HRESULT, HSTRING, PCWSTR, w};
use windows_core::implement;

const VIEW: PCWSTR = w!("Orbita.Video.View");
const MEDIA: u32 = WM_APP + 121;
const VIDEO_CLICK: u32 = WM_APP + 122;
const TIMEOUT: u64 = 18;
const RATE: f64 = 10_000_000.;
const ACCENT: u32 = 0xffb79bff;
const BG: u32 = 0xff101015;
const VIDEO_BG: u32 = 0xff060609;

#[derive(Clone, Debug)]
struct Failure {
    summary: &'static str,
    details: String,
}
impl Failure {
    fn new(summary: &'static str, details: impl Into<String>) -> Self {
        Self {
            summary,
            details: details.into(),
        }
    }
    fn native(hr: i32) -> Self {
        let text = match hr as u32 {
            0x80070002 | 0x80070003 => "Файл перемещён или удалён.",
            0x80070005 | 0x80070020 => "Проверьте доступ к файлу.",
            0xc00d36c4 | 0xc00d36b4 | 0xc00d5212 => {
                "Файл повреждён или для него нет подходящего декодера."
            }
            _ => "Проверьте файл и поддержку его формата в Windows.",
        };
        Self::new(
            "Не удалось открыть видео",
            format!("{}  ·  0x{:08X}", crate::i18n::tr(text), hr as u32),
        )
    }
}
impl From<windows::core::Error> for Failure {
    fn from(e: windows::core::Error) -> Self {
        Self::native(e.code().0)
    }
}
type Outcome<T> = Result<T, Failure>;

// Принимаются только файлы на локальном носителе. Проверяем путь до открытия:
// не обращаемся к сетевым дискам, точкам повторной обработки и облачным заглушкам.
const UNAVAILABLE: u32 = FILE_ATTRIBUTE_REPARSE_POINT.0
    | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0
    | FILE_ATTRIBUTE_RECALL_ON_OPEN.0
    | FILE_ATTRIBUTE_OFFLINE.0;

fn supported_video(file: &Path) -> bool {
    let extension = file
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    matches!(
        extension.as_str(),
        "mp4"
            | "m4v"
            | "mov"
            | "mkv"
            | "avi"
            | "webm"
            | "wmv"
            | "mpg"
            | "mpeg"
            | "mts"
            | "m2ts"
            | "ts"
            | "3gp"
            | "3g2"
            | "asf"
    )
}
fn local_file(path: &Path) -> Outcome<PathBuf> {
    local_media(path, false)
}
pub(crate) fn wallpaper_source(path: &Path) -> Option<PathBuf> {
    local_media(path, true).ok()
}
fn local_media(path: &Path, wallpaper: bool) -> Outcome<PathBuf> {
    let local = || {
        Failure::new(
            "Нужен локальный файл",
            "Сохраните видео на этом компьютере и откройте его снова.",
        )
    };
    let mut parts = path.components();
    let drive = match parts.next() {
        Some(Component::Prefix(p)) => match p.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => letter,
            _ => return Err(local()),
        },
        _ => return Err(local()),
    };
    if !matches!(parts.next(), Some(Component::RootDir)) {
        return Err(local());
    }
    let mut file = PathBuf::from(format!("{}:\\", drive as char));
    // DRIVE_REMOVABLE, DRIVE_FIXED, DRIVE_CDROM, DRIVE_RAMDISK.
    if !matches!(
        unsafe { GetDriveTypeW(&HSTRING::from(file.as_os_str())) },
        2 | 3 | 5 | 6
    ) {
        return Err(local());
    }
    for component in parts {
        let Component::Normal(name) = component else {
            return Err(local());
        };
        if name.to_string_lossy().contains(['\0', ':']) {
            return Err(local());
        }
        file.push(name);
        let attributes = unsafe { GetFileAttributesW(&HSTRING::from(file.as_os_str())) };
        if attributes == INVALID_FILE_ATTRIBUTES {
            return Err(Failure::new(
                "Файл недоступен",
                "Проверьте, остался ли файл в выбранной папке.",
            ));
        }
        if attributes & UNAVAILABLE != 0 {
            return Err(local());
        }
    }
    let still = wallpaper
        && matches!(
            file.extension()
                .and_then(|v| v.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase()
                .as_str(),
            "png" | "bmp" | "jpeg" | "jpg" | "webp" | "tif" | "tiff"
        );
    if !(supported_video(&file) || still) {
        return Err(Failure::new(
            "Выберите видеофайл",
            "Подойдёт локальное видео, например MP4 с кодеком H.264.",
        ));
    }
    if !file.metadata().is_ok_and(|m| m.is_file() && m.len() > 0) {
        return Err(Failure::new(
            "Файл пуст или недоступен",
            "Выберите другое видео.",
        ));
    }
    Ok(file)
}

struct Runtime;
impl Runtime {
    fn init() -> Outcome<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_LITE) {
                CoUninitialize();
                return Err(e.into());
            }
        }
        Ok(Self)
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
            CoUninitialize();
        }
    }
}

// Доставляем уведомления в очередь окна. Не держим указатель на состояние окна в COM.
#[implement(IMFPMediaPlayerCallback)]
struct Listener {
    target: isize,
    generation: usize,
    live: Arc<AtomicBool>,
}
impl IMFPMediaPlayerCallback_Impl for Listener_Impl {
    fn OnMediaPlayerEvent(&self, header: *const MFP_EVENT_HEADER) {
        if header.is_null() || !self.live.load(Ordering::Acquire) {
            return;
        }
        unsafe {
            let ev = &*header;
            let mut ty = ev.eEventType;
            let mut status = ev.hrEvent;
            if ty == MFP_EVENT_TYPE_MEDIAITEM_CREATED && status.is_ok() {
                let created = &*header.cast::<MFP_MEDIAITEM_CREATED_EVENT>();
                status = HRESULT(0xc00d36c4u32 as i32);
                if let (Some(item), Some(player)) =
                    (created.pMediaItem.as_ref(), ev.pMediaPlayer.as_ref())
                {
                    let mut video = BOOL(0);
                    let mut selected = BOOL(0);
                    if item
                        .HasVideo(Some(&raw mut video), Some(&raw mut selected))
                        .is_ok()
                        && video.as_bool()
                        && selected.as_bool()
                    {
                        match player.SetMediaItem(item) {
                            Ok(()) => return,
                            Err(e) => status = e.code(),
                        }
                    }
                }
            }
            // Transport errors belong to one asynchronous command. The source
            // and decoder can still be healthy and capable of playing.
            if status.is_err() {
                #[cfg(feature = "review")]
                if std::env::var_os("LUNOKRAY_REVIEW_LOCAL_VIDEO").is_some() {
                    use std::io::Write;
                    if let Ok(mut f) = std::fs::OpenOptions::new()
                        .append(true)
                        .create(true)
                        .open("player-errors.txt")
                    {
                        let _ = writeln!(
                            f,
                            "event={} status={:08X} state={} generation={}",
                            ty.0, status.0, ev.eState.0, self.generation
                        );
                    }
                }
            }
            if status.is_err()
                && !matches!(
                    ty,
                    MFP_EVENT_TYPE_POSITION_SET | MFP_EVENT_TYPE_PAUSE | MFP_EVENT_TYPE_PLAY
                )
            {
                ty = MFP_EVENT_TYPE_ERROR;
            }
            if matches!(
                ty,
                MFP_EVENT_TYPE_ERROR
                    | MFP_EVENT_TYPE_MEDIAITEM_SET
                    | MFP_EVENT_TYPE_PLAY
                    | MFP_EVENT_TYPE_PAUSE
                    | MFP_EVENT_TYPE_PLAYBACK_ENDED
                    | MFP_EVENT_TYPE_POSITION_SET
            ) {
                let _ = PostMessageW(
                    Some(HWND(self.target as *mut _)),
                    MEDIA,
                    WPARAM(self.generation | (ty.0 as usize & 0xffff)),
                    LPARAM(status.0 as isize),
                );
            }
        }
    }
}

// У подготавливаемой серии свой скрытый дочерний HWND. Ошибка декодера
// не закрывает текущий ролик и не останавливает его воспроизведение.
struct Surface(HWND);
impl Surface {
    fn new(frame: HWND) -> Outcome<Self> {
        unsafe {
            let module = HINSTANCE(GetModuleHandleW(None)?.0);
            let child = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                VIEW,
                PCWSTR::null(),
                WS_CHILD | WS_CLIPSIBLINGS,
                0,
                0,
                320,
                180,
                Some(frame),
                None,
                Some(module),
                None,
            )?;
            Ok(Self(child))
        }
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            if IsWindow(Some(self.0)).as_bool() {
                let _ = DestroyWindow(self.0);
            }
        }
    }
}

struct Playback {
    source: PathBuf,
    player: IMFPMediaPlayer,
    generation: usize,
    surface: Surface,
    stream: IMFByteStream,
    live: Arc<AtomicBool>,
}
impl Playback {
    fn begin(path: &Path, frame: HWND) -> Outcome<Self> {
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        let file = local_file(path)?;
        let generation = NEXT.fetch_add(1, Ordering::Relaxed) << 16;
        let surface = Surface::new(frame)?;
        unsafe {
            let stream = MFCreateFile(
                MF_ACCESSMODE_READ,
                MF_OPENMODE_FAIL_IF_NOT_EXIST,
                MF_FILEFLAGS_NONE,
                &HSTRING::from(file.as_os_str()),
            )?;
            let live = Arc::new(AtomicBool::new(true));
            let callback: IMFPMediaPlayerCallback = Listener {
                target: frame.0 as isize,
                generation,
                live: live.clone(),
            }
            .into();
            let mut player = None;
            MFPCreateMediaPlayer(
                PCWSTR::null(),
                false,
                MFP_OPTION_NONE,
                &callback,
                Some(surface.0),
                Some(&raw mut player),
            )?;
            let player = player.ok_or_else(|| {
                Failure::new(
                    "Не удалось открыть проигрыватель",
                    "Проверьте компоненты мультимедиа Windows.",
                )
            })?;
            let playback = Self {
                source: file,
                player,
                generation,
                surface,
                stream,
                live,
            };
            let _ = playback.player.SetBorderColor(COLORREF(0x00090606));
            playback
                .player
                .CreateMediaItemFromObject(&playback.stream, false, 0, None)?;
            Ok(playback)
        }
    }
    fn configure(&self, volume: f32, muted: bool) -> Outcome<()> {
        unsafe {
            let _ = self.player.SetBorderColor(COLORREF(0x00090606));
            if self.audio() {
                let _ = self.player.SetVolume(volume);
                if muted {
                    self.player.SetMute(true)?;
                }
            }
        }
        Ok(())
    }
    fn start(&self, volume: f32, muted: bool, play: bool) -> Outcome<()> {
        self.configure(volume, muted)?;
        unsafe {
            if play {
                self.player.Play()?;
            } else if self.seekable() {
                let _ = self.seek(0.);
            }
        }
        Ok(())
    }
    fn duration(&self) -> f64 {
        let Ok(value) = (unsafe { self.player.GetDuration(&MFP_POSITIONTYPE_100NS) }) else {
            return 0.;
        };
        seconds(&value)
    }
    fn position(&self) -> Option<f64> {
        let value = unsafe { self.player.GetPosition(&MFP_POSITIONTYPE_100NS) }.ok()?;
        Some(seconds(&value))
    }
    fn size(&self) -> Option<SIZE> {
        let mut native = SIZE::default();
        unsafe { self.player.GetNativeVideoSize(Some(&raw mut native), None) }.ok()?;
        (native.cx > 0 && native.cy > 0).then_some(native)
    }
    fn aspect(&self) -> Option<f32> {
        let mut ratio = SIZE::default();
        unsafe { self.player.GetNativeVideoSize(None, Some(&raw mut ratio)) }.ok()?;
        if ratio.cx <= 0 || ratio.cy <= 0 {
            return None;
        }
        Some(ratio.cx as f32 / ratio.cy as f32)
    }
    fn audio(&self) -> bool {
        let Ok(item) = (unsafe { self.player.GetMediaItem() }) else {
            return false;
        };
        let mut present = BOOL(0);
        let mut enabled = BOOL(0);
        unsafe { item.HasAudio(Some(&raw mut present), Some(&raw mut enabled)) }.is_ok()
            && present.as_bool()
            && enabled.as_bool()
    }
    fn seekable(&self) -> bool {
        unsafe {
            self.player
                .GetMediaItem()
                .and_then(|item| item.GetCharacteristics())
        }
        .is_ok_and(|flags| flags & MFP_MEDIAITEM_CAN_SEEK.0 as u32 != 0)
    }
    fn seek(&self, t: f64) -> Outcome<()> {
        let value = PROPVARIANT::from((t.max(0.) * RATE).round() as i64);
        unsafe { self.player.SetPosition(&MFP_POSITIONTYPE_100NS, &value) }?;
        Ok(())
    }
    fn paint(&self) {
        unsafe {
            let _ = self.player.UpdateVideo();
        }
    }
}
impl Drop for Playback {
    fn drop(&mut self) {
        self.live.store(false, Ordering::Release);
        unsafe {
            let _ = self.player.Shutdown();
            let _ = self.stream.Close();
        }
    }
}
fn seconds(value: &PROPVARIANT) -> f64 {
    i64::try_from(value).ok().map_or_else(
        || u64::try_from(value).unwrap_or_default() as f64,
        |v| v.max(0) as f64,
    ) / RATE
}
fn display_time(time: f64) -> String {
    let t = time.max(0.).floor() as u64;
    if t < 3600 {
        format!("{:02}:{:02}", t / 60, t % 60)
    } else {
        format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Phase {
    Loading,
    Playing,
    Paused,
    Ended,
    Failed,
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    None,
    // This is a preview only. The decoder and the dock continue to use
    // the committed position until the mouse button is released.
    Seek(f64),
    Volume,
}

fn work_area(hwnd: HWND) -> RECT {
    unsafe {
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(mon, &raw mut info).as_bool() {
            info.rcWork
        } else {
            RECT {
                left: 0,
                top: 0,
                right: GetSystemMetrics(SM_CXSCREEN),
                bottom: GetSystemMetrics(SM_CYSCREEN),
            }
        }
    }
}
fn window_rect(hwnd: HWND) -> RECT {
    let mut rect = RECT::default();
    unsafe {
        let _ = GetWindowRect(hwnd, &raw mut rect);
    }
    rect
}
fn dimensions(rect: RECT) -> (i32, i32) {
    (rect.right - rect.left, rect.bottom - rect.top)
}
fn default_frame(area: RECT, pip: bool, dpi: f32, aspect: f32) -> RECT {
    let (aw, ah) = dimensions(area);
    let margin = (18. * dpi).round() as i32;
    let desired_w = if pip { 416.0 } else { 944.0 };
    let (wmax, hmax) = if pip {
        (aw as f32 * 0.52, ah as f32 * 0.63)
    } else {
        (aw as f32 * 0.86, ah as f32 * 0.83)
    };
    let w = (desired_w * dpi).min(wmax.max(320. * dpi)).round() as i32;
    let extra = if pip { 92.0 } else { 120.0 };
    let h = (w as f32 / aspect.clamp(0.45, 3.0) + extra * dpi)
        .min(hmax.max(196. * dpi))
        .round() as i32;
    let x = if pip {
        area.right - w - margin
    } else {
        area.left + (aw - w) / 2
    };
    let y = if pip {
        area.bottom - h - margin
    } else {
        area.top + (ah - h) / 2
    };
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
fn fit(rect: RECT, area: RECT) -> RECT {
    let (aw, ah) = dimensions(area);
    let (w, h) = dimensions(rect);
    let w = w.min(aw).max(1);
    let h = h.min(ah).max(1);
    let left = rect.left.clamp(area.left, area.right - w);
    let top = rect.top.clamp(area.top, area.bottom - h);
    RECT {
        left,
        top,
        right: left + w,
        bottom: top + h,
    }
}

fn verify_level(frame: HWND, pip: bool) {
    unsafe {
        let above = GetWindowLongW(frame, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
        if above == pip {
            return;
        }
        // Если окно уже первое в обычном порядке, один SetWindowPos иногда
        // оставляет прежнюю группу. Проверяем фактический стиль после перехода.
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        let _ = SetWindowPos(frame, Some(HWND_NOTOPMOST), 0, 0, 0, 0, flags);
        if pip {
            let _ = SetWindowPos(frame, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
        }
    }
}

#[derive(Default)]
struct Strip {
    renderer: Option<Renderer>,
}
impl Strip {
    fn draw(
        &mut self,
        dc: HDC,
        y: i32,
        width: i32,
        height: i32,
        dpi: f32,
        ui: Ui,
    ) -> windows::core::Result<()> {
        if width <= 0 || height <= 0 {
            return Ok(());
        }
        if self.renderer.as_ref().is_none_or(|r| {
            r.surface.size.cx != width
                || r.surface.size.cy != height
                || (r.surface.dpi - dpi).abs() > 0.001
        }) {
            self.renderer = Some(Renderer::new(width, height, 0, 0, dpi)?);
        }
        let Some(renderer) = self.renderer.as_mut() else {
            return Ok(());
        };
        let p = Place {
            x: 0.,
            bottom: ui.height,
            w: ui.width,
            h: ui.height,
            r: 0.,
            alpha: 1.,
        };
        let layer = renderer.texture(ui, 0., &mut Editor::default())?;
        renderer.begin();
        renderer.backdrop(p, BG);
        let result = renderer.composite(&layer.bmp, p, 1.);
        renderer.finish()?;
        result?;
        if !dc.is_invalid() {
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            unsafe {
                SetDIBitsToDevice(
                    dc,
                    0,
                    y,
                    width as u32,
                    height as u32,
                    0,
                    0,
                    0,
                    height as u32,
                    renderer.surface.pixels().as_ptr().cast(),
                    &info,
                    DIB_RGB_COLORS,
                );
            }
        }
        Ok(())
    }
}

// MFPlay completes SetPosition asynchronously. A resize of its video surface
// or a Play while paused can invalidate the frame it is still decoding.
#[derive(Clone, Copy, Debug)]
struct PendingSeek {
    sent: f64,
    fallback: f64,
    deadline: Instant,
    retried: bool,
    resume: bool,
    pip: bool,
}
impl PendingSeek {
    fn new(sent: f64, fallback: f64) -> Self {
        Self {
            sent,
            fallback,
            deadline: Instant::now() + Duration::from_secs(1),
            retried: false,
            resume: false,
            pip: false,
        }
    }
    fn following(self, target: f64, result: Option<i32>) -> Option<Self> {
        let changed = self.sent != target;
        if !changed && (self.retried || result != Some(MF_E_INVALIDMEDIATYPE.0)) {
            return None;
        }
        // Only the most recent seek matters. Never repeat a failing seek
        // indefinitely and never discard queued PiP or playback actions.
        Some(Self {
            retried: !changed,
            resume: self.resume,
            pip: self.pip,
            ..Self::new(
                target,
                if result.is_some_and(|hr| hr >= 0) {
                    self.sent
                } else {
                    self.fallback
                },
            )
        })
    }
}
struct PendingEpisode {
    index: usize,
    caption: String,
    playback: Playback,
    since: Instant,
}
struct Video {
    frame: HWND,
    episodes: Episodes,
    pending: Option<PendingEpisode>,
    notice: Option<Instant>,
    caption: String,
    player: Option<Playback>,
    fault: Option<Failure>,
    phase: Phase,
    pip: bool,
    repeat: bool,
    publisher: Publisher,
    can_seek: bool,
    has_audio: bool,
    muted: bool,
    volume: f32,
    duration: f64,
    position: f64,
    seeking: Option<PendingSeek>,
    restoring: Option<recovery::Restore>,
    reopened: bool,
    aspect: f32,
    size: Option<SIZE>,
    saved: [Option<RECT>; 2],
    dpi: f32,
    width: i32,
    height: i32,
    hover: String,
    pressed: String,
    drag: Drag,
    created: Instant,
    head: Strip,
    body: Strip,
    foot: Strip,
    head_hits: Vec<crate::ui::Hit>,
    foot_hits: Vec<crate::ui::Hit>,
}
impl Video {
    fn new(frame: HWND, caption: String, pip: bool) -> Self {
        Self {
            frame,
            episodes: Episodes::default(),
            pending: None,
            notice: None,
            caption,
            pip,
            repeat: false,
            publisher: Publisher::default(),
            player: None,
            fault: None,
            phase: Phase::Loading,
            can_seek: false,
            has_audio: false,
            muted: false,
            volume: 0.65,
            duration: 0.,
            position: 0.,
            seeking: None,
            restoring: None,
            reopened: false,
            aspect: 16. / 9.,
            size: None,
            saved: [None, None],
            dpi: 1.,
            width: 1,
            height: 1,
            hover: String::new(),
            pressed: String::new(),
            drag: Drag::None,
            created: Instant::now(),
            head: Strip::default(),
            body: Strip::default(),
            foot: Strip::default(),
            head_hits: Vec::new(),
            foot_hits: Vec::new(),
        }
    }
    fn ready(&self) -> bool {
        matches!(self.phase, Phase::Playing | Phase::Paused | Phase::Ended)
    }
    fn sync_card(&mut self) {
        if self.ready() && self.player.is_some() {
            self.publisher.publish(
                self.frame,
                self.duration,
                self.position,
                localvideo::Controls {
                    playing: self.phase == Phase::Playing,
                    can_seek: self.can_seek,
                    pip: self.pip,
                    repeat: self.repeat,
                    episodes: self.episode_controls(),
                },
            );
        } else {
            self.publisher.clear(self.frame);
        }
    }
    fn px(&self, n: f32) -> i32 {
        (n * self.dpi).round() as i32
    }
    fn top(&self) -> i32 {
        self.px(if self.pip { 34. } else { 44. })
    }
    fn bottom(&self) -> i32 {
        self.px(if self.pip { 58. } else { 76. })
    }
    fn visible_height(&self) -> i32 {
        (self.height - self.top() - self.bottom()).max(1)
    }
    fn header(&self) -> Ui {
        let w = self.width as f32 / self.dpi;
        let h = self.top() as f32 / self.dpi;
        let mut ui = Ui::new(w, h, ACCENT);
        ui.hover = self.hover.clone();
        ui.pressed = self.pressed.clone();
        ui.rect(0., 0., w, h, 0., INK);
        let side = if self.pip { 20. } else { 24. };
        let x = if self.pip { 9. } else { 14. };
        let y = (h - side) * 0.5;
        ui.gradient(x, y, side, side, side * 0.32, 0xffbb9fff, 0xff7357df);
        ui.icon(x + 1., y, side, side, "\u{e768}", side * 0.57, WHITE);
        let side = if self.pip { 27. } else { 32. };
        let r = w - side - 7.;
        let y = (h - side) * 0.5;
        let close = ui.button("close", r, y, side, side, 9., "Закрыть");
        if close {
            ui.rect(r, y, side, side, 9., 0xffa84854);
        }
        ui.icon(
            r,
            y,
            side,
            side,
            "\u{e711}",
            if self.pip { 12. } else { 14. },
            WHITE,
        );
        let edge = if self.pip {
            r - 4.
        } else {
            let left = r - side - 3.;
            ui.button("minimize", left, y, side, side, 9., "Свернуть");
            ui.icon(left, y, side, side, "\u{e921}", 13.0, WHITE);
            left - 5.
        };
        let span = if self.pip { 111. } else { 145. };
        let left = edge - span;
        let bh = if self.pip { 25. } else { 30. };
        let by = (h - bh) * 0.5;
        ui.rect(left, by, span, bh, bh * 0.48, 0xff23232b);
        ui.button(
            "pip",
            left,
            by,
            span,
            bh,
            bh * 0.48,
            "Картинка в картинке  ·  P",
        );
        ui.icon(
            left + 7.,
            by,
            19.,
            bh,
            if self.pip { "\u{e8a7}" } else { "\u{ee40}" },
            14.,
            ACCENT,
        );
        ui.text(
            left + 30.,
            by,
            span - 35.,
            bh,
            if self.pip {
                "Развернуть"
            } else {
                "Поверх окон  ·  P"
            },
            if self.pip { 11.2 } else { 12.7 },
            WHITE,
            500,
        );
        let tx = if self.pip { 36. } else { 48. };
        let neighbor = match self.hover.as_str() {
            "previous-series" => Some(false),
            "next-series" => Some(true),
            _ => None,
        }
        .and_then(|forward| {
            let (_, path) = self.episodes.target(forward)?;
            let name = path.file_name()?.to_string_lossy();
            Some(format!("{} {name}", if forward { "←" } else { "→" }))
        });
        let mut end = left - 8.;
        if let Some(size) = self.size
            && !self.pip
            && w > 630.
        {
            end -= 100.;
            ui.center(
                end,
                0.,
                96.,
                h,
                &format!("{} × {}", size.cx, size.cy),
                12.0,
                GREY,
                400,
            );
        }
        ui.raw_text(
            tx,
            0.,
            (end - tx).max(1.),
            h,
            if self.pending.is_some() {
                crate::i18n::tr("Загрузка серии…")
            } else if self.notice.is_some() {
                crate::i18n::tr("Серия недоступна")
            } else {
                neighbor.as_deref().unwrap_or(&self.caption)
            },
            if self.pip { 12. } else { 14. },
            WHITE,
            600,
        );
        ui
    }
    fn footer(&self) -> Ui {
        let w = self.width as f32 / self.dpi;
        let h = self.bottom() as f32 / self.dpi;
        let mut ui = Ui::new(w, h, ACCENT);
        ui.hover = self.hover.clone();
        ui.pressed = self.pressed.clone();
        ui.rect(0., 0., w, h, 0., INK);
        let compact = self.pip || w < 525.;
        let pad = if compact { 12. } else { 21. };
        let rail_y = if compact { 8. } else { 12. };
        let position = self.display_position();
        let frac = if self.duration > 0. {
            (position / self.duration).clamp(0., 1.) as f32
        } else {
            0.
        };
        let seek = self.can_seek && self.ready() && self.duration > 0.;
        let rail = w - 2. * pad;
        let track = if self.hover == "seek" || matches!(self.drag, Drag::Seek(_)) {
            5.
        } else {
            3.
        };
        ui.rect(
            pad,
            rail_y - track * 0.5,
            rail,
            track,
            track * 0.5,
            0xff393941,
        );
        if frac > 0. {
            ui.rect(
                pad,
                rail_y - track * 0.5,
                rail * frac,
                track,
                track * 0.5,
                ACCENT,
            );
        }
        if seek {
            ui.hit("seek", pad, 0., rail, rail_y * 2., "Перемотка");
            let r = if self.hover == "seek" || matches!(self.drag, Drag::Seek(_)) {
                5.5
            } else {
                3.75
            };
            ui.rect(pad + rail * frac - r, rail_y - r, r * 2., r * 2., r, WHITE);
        }
        let middle = if compact { 34. } else { 46. };
        let ink = if self.ready() { WHITE } else { 0xff676771 };
        let cx = w * 0.5;
        let side = if compact { 32. } else { 40. };
        let play = if self.phase == Phase::Playing {
            "\u{e769}"
        } else if self.phase == Phase::Ended {
            "\u{e72c}"
        } else {
            "\u{e768}"
        };
        let play_x = cx - side * 0.5;
        let play_y = middle - side * 0.5;
        let active = self.hover == "play" && self.ready();
        let fill = if !self.ready() {
            0xff47474e
        } else if active {
            0xffcbb6ff
        } else {
            ACCENT
        };
        ui.rect(play_x, play_y, side, side, side * 0.5, fill);
        if self.ready() {
            ui.hit(
                "play",
                play_x,
                play_y,
                side,
                side,
                "Пуск или пауза  ·  Пробел",
            );
        }
        ui.icon(
            play_x + if self.phase == Phase::Paused { 1. } else { 0. },
            play_y,
            side,
            side,
            play,
            side * 0.45,
            INK,
        );
        let series = self.episodes.has_neighbors();
        let narrow = compact && w < 360.;
        let (near, btn) = if narrow {
            (31., 24.)
        } else if compact {
            (35., 27.)
        } else {
            (46., 34.)
        };
        for (id, mult, label, tip) in [
            ("back", -1., "−10", "Назад на 10 секунд"),
            ("next", 1., "+10", "Вперёд на 10 секунд"),
        ] {
            let x = cx + mult * near - btn / 2.;
            let y = middle - btn / 2.;
            if seek {
                ui.button(id, x, y, btn, btn, 10., tip);
            }
            ui.center(
                x,
                y,
                btn,
                btn,
                label,
                if compact { 11.5 } else { 13. },
                if seek { ink } else { 0xff676771 },
                600,
            );
        }
        let outer = if series {
            let far = near + btn + if narrow { 3. } else { 6. };
            let [previous, next] = self.episode_controls();
            for (id, mult, glyph, tip, available) in [
                (
                    "previous-series",
                    -1.,
                    "\u{e892}",
                    "Предыдущая серия  ·  Page Up",
                    previous,
                ),
                (
                    "next-series",
                    1.,
                    "\u{e893}",
                    "Следующая серия  ·  Page Down",
                    next,
                ),
            ] {
                let x = cx + mult * far - btn / 2.;
                let y = middle - btn / 2.;
                if available {
                    ui.button(id, x, y, btn, btn, 9., tip);
                }
                ui.icon(
                    x,
                    y,
                    btn,
                    btn,
                    glyph,
                    if compact { 14.5 } else { 17. },
                    if available { WHITE } else { 0xff52525d },
                );
            }
            far
        } else {
            near
        };
        let repeat_size = if compact { 25. } else { 31. };
        let repeat_x = cx - outer - btn * 0.5 - repeat_size - 4.;
        let repeat_y = middle - repeat_size * 0.5;
        if self.repeat {
            ui.rect(repeat_x, repeat_y, repeat_size, repeat_size, 8., 0xff342a48);
        }
        if self.ready() {
            ui.button(
                "repeat",
                repeat_x,
                repeat_y,
                repeat_size,
                repeat_size,
                8.,
                "Повтор  ·  R",
            );
        }
        ui.icon(
            repeat_x,
            repeat_y,
            repeat_size,
            repeat_size,
            "\u{e8ee}",
            if compact { 14. } else { 17. },
            if self.repeat { ACCENT } else { ink },
        );
        let label_hint = match self.hover.as_str() {
            "previous-series" => Some("Предыдущая серия"),
            "next-series" => Some("Следующая серия"),
            "back" => Some("−10 сек"),
            "next" => Some("+10 сек"),
            "repeat" => Some("Повтор"),
            "volume" | "mute" => Some("Громкость"),
            _ => None,
        };
        let left_width = (repeat_x - pad - 3.).max(1.);
        let time = display_time(position);
        let total = display_time(self.duration);
        if compact || left_width < 132. {
            let label = match self.hover.as_str() {
                "previous-series" if left_width >= 69. => "Пред. серия".to_string(),
                "next-series" if left_width >= 69. => "След. серия".to_string(),
                "back" | "next" | "repeat" => label_hint.unwrap_or("").to_string(),
                "volume" | "mute" => {
                    if self.has_audio {
                        format!(
                            "{} %",
                            if self.muted {
                                0
                            } else {
                                (self.volume * 100.).round() as i32
                            }
                        )
                    } else {
                        "Без звука".into()
                    }
                }
                _ => time.clone(),
            };
            let small = left_width < 51.;
            ui.text(
                pad,
                middle - 15.,
                left_width,
                16.,
                &label,
                if small { 9.6 } else { 11.8 },
                WHITE,
                600,
            );
            ui.text(
                pad,
                middle + 1.,
                left_width,
                14.,
                &total,
                if small { 9.6 } else { 10.5 },
                GREY,
                400,
            );
        } else {
            let label = if self.ready() {
                format!("{time}  /  {total}")
            } else {
                "—:—".into()
            };
            ui.text(pad, middle - 12., left_width, 24., &label, 13.2, WHITE, 500);
            if let Some(hint) = label_hint
                && left_width >= 220.
            {
                ui.text(
                    pad + 132.,
                    middle - 12.,
                    left_width - 134.,
                    24.,
                    hint,
                    11.7,
                    GREY,
                    400,
                );
            }
        }
        let max_volume_width = (cx - outer - btn * 0.5 - pad - 36.).max(20.);
        let volume_width = if compact {
            67.0_f32.min(max_volume_width)
        } else {
            102.0_f32.min(max_volume_width)
        };
        let volume_x = w - pad - volume_width;
        let mute_x = volume_x - 31.;
        let volume = if self.has_audio && !self.muted {
            self.volume
        } else {
            0.
        };
        let glyph = if volume < 0.001 {
            "\u{e74f}"
        } else if volume < 0.33 {
            "\u{e993}"
        } else if volume < 0.67 {
            "\u{e994}"
        } else {
            "\u{e995}"
        };
        if self.has_audio {
            ui.button("mute", mute_x, middle - 13., 26., 26., 8., "Звук  ·  M");
            ui.hit(
                "volume",
                volume_x,
                middle - 12.,
                volume_width,
                24.,
                "Громкость",
            );
        }
        ui.icon(
            mute_x,
            middle - 13.,
            26.,
            26.,
            glyph,
            if compact { 15. } else { 17. },
            if self.has_audio { WHITE } else { 0xff777782 },
        );
        if self.has_audio {
            ui.rect(volume_x, middle - 1.6, volume_width, 3.2, 1.6, 0xff3f3f49);
            ui.rect(
                volume_x,
                middle - 1.6,
                volume_width * volume,
                3.2,
                1.6,
                WHITE,
            );
            let d = if self.hover == "volume" || self.drag == Drag::Volume {
                10.
            } else {
                7.
            };
            ui.rect(
                volume_x + volume_width * volume - d / 2.,
                middle - d / 2.,
                d,
                d,
                d / 2.,
                WHITE,
            );
        } else {
            ui.text(
                volume_x,
                middle - 12.,
                volume_width,
                24.,
                "Без звука",
                if compact { 9.8 } else { 12.0 },
                0xffaaaaaf,
                400,
            );
        }
        ui
    }
    fn placeholder(&self) -> Ui {
        let w = self.width as f32 / self.dpi;
        let h = self.visible_height() as f32 / self.dpi;
        let mut ui = Ui::new(w, h, ACCENT);
        ui.rect(0., 0., w, h, 0., VIDEO_BG);
        let compact = self.pip || w < 520.;
        let size = if compact { 32. } else { 48. };
        let y = ((h - size - 64.) * 0.5).max(4.);
        ui.rect((w - size) * 0.5, y, size, size, size * 0.3, 0xff25222f);
        let (glyph, title, text) = if let Some(err) = &self.fault {
            ("\u{e7ba}", err.summary, err.details.as_str())
        } else {
            ("\u{e714}", "Открываем видео…", "")
        };
        ui.icon((w - size) * 0.5, y, size, size, glyph, size * 0.53, ACCENT);
        ui.center(
            8.,
            y + size + 7.,
            w - 16.,
            25.,
            title,
            if compact { 14. } else { 18. },
            WHITE,
            600,
        );
        let text = crate::i18n::tr(text);
        if compact && text.chars().count() > 42 {
            let split = text
                .char_indices()
                .nth(40)
                .map(|p| p.0)
                .unwrap_or(text.len());
            let cut = text[..split].rfind(' ').unwrap_or(split);
            ui.center(
                7.,
                y + size + 33.,
                w - 14.,
                15.,
                &text[..cut],
                11.3,
                GREY,
                400,
            );
            ui.center(
                7.,
                y + size + 48.,
                w - 14.,
                15.,
                text[cut..].trim_start(),
                11.3,
                GREY,
                400,
            );
        } else {
            ui.center(
                10.,
                y + size + 34.,
                w - 20.,
                20.,
                text,
                if compact { 11.3 } else { 13.6 },
                GREY,
                400,
            );
        }
        ui
    }
    fn paint(&mut self, dc: HDC, dirty: RECT) {
        if self.width < 1 || self.height < 2 {
            return;
        }
        let (t, b) = (self.top(), self.bottom());
        if dirty.top <= t {
            let ui = self.header();
            self.head_hits = ui.hits.clone();
            if self.head.draw(dc, 0, self.width, t, self.dpi, ui).is_err() {
                self.head.renderer = None;
            }
        }
        if !self.ready() && dirty.top < self.height - b && dirty.bottom > t {
            let ui = self.placeholder();
            if self
                .body
                .draw(dc, t, self.width, self.visible_height(), self.dpi, ui)
                .is_err()
            {
                self.body.renderer = None;
            }
        }
        if dirty.bottom >= self.height - b {
            let ui = self.footer();
            self.foot_hits = ui.hits.clone();
            if self
                .foot
                .draw(dc, self.height - b, self.width, b, self.dpi, ui)
                .is_err()
            {
                self.foot.renderer = None;
            }
        }
    }
    fn redraw(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.frame), None, false);
        }
    }
    fn progress(&self) {
        let area = RECT {
            left: 0,
            top: self.height - self.bottom(),
            right: self.width,
            bottom: self.height,
        };
        unsafe {
            let _ = InvalidateRect(Some(self.frame), Some(&area), false);
        }
    }
    fn resize(&mut self) {
        unsafe {
            let mut r = RECT::default();
            if GetClientRect(self.frame, &raw mut r).is_err() {
                return;
            }
            let (w, h) = dimensions(r);
            if w <= 0 || h <= 0 {
                return;
            }
            self.width = w;
            self.height = h;
            self.dpi = (GetDpiForWindow(self.frame) as f32 / 96.).max(0.75);
            if let Some(playback) = &self.player {
                let _ = SetWindowPos(
                    playback.surface.0,
                    None,
                    0,
                    self.top(),
                    w,
                    self.visible_height(),
                    SWP_NOZORDER
                        | SWP_NOACTIVATE
                        | if self.ready() {
                            SWP_SHOWWINDOW
                        } else {
                            SWP_HIDEWINDOW
                        },
                );
                if self.ready() {
                    playback.paint();
                }
            }
            self.head_hits = self.header().hits;
            self.foot_hits = self.footer().hits;
            self.redraw();
        }
    }
    fn toggle_pip(&mut self) {
        if let Some(q) = &mut self.seeking {
            q.pip = !q.pip;
            return;
        }
        self.end_pointer();
        if unsafe { IsIconic(self.frame) }.as_bool() {
            unsafe {
                let _ = ShowWindow(self.frame, SW_SHOWNOACTIVATE);
            }
        }
        let area = work_area(self.frame);
        self.saved[self.pip as usize] = Some(window_rect(self.frame));
        self.pip = !self.pip;
        let target = self.saved[self.pip as usize]
            .unwrap_or_else(|| default_frame(area, self.pip, self.dpi, self.aspect));
        let target = fit(target, area);
        let (w, h) = dimensions(target);
        let order = if self.pip {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        unsafe {
            if SetWindowPos(
                self.frame,
                Some(order),
                target.left,
                target.top,
                w,
                h,
                SWP_NOACTIVATE | SWP_FRAMECHANGED,
            )
            .is_err()
            {
                self.pip = !self.pip;
            }
        }
        verify_level(self.frame, self.pip);
        self.hover.clear();
        self.resize();
    }

    fn episode_controls(&self) -> [bool; 2] {
        [false, true].map(|forward| {
            self.ready() && self.pending.is_none() && self.episodes.target(forward).is_some()
        })
    }
    fn series_error(&mut self) {
        self.pending.take();
        self.notice = Some(Instant::now());
        self.redraw();
    }
    fn episode(&mut self, forward: bool) {
        if self.pending.is_some() || !self.ready() || self.drag != Drag::None {
            return;
        }
        let Some((index, path)) = self.episodes.target(forward) else {
            return;
        };
        let Ok(playback) = Playback::begin(path, self.frame) else {
            self.series_error();
            return;
        };
        let caption = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        self.pending = Some(PendingEpisode {
            index,
            caption,
            playback,
            since: Instant::now(),
        });
        self.notice = None;
        self.redraw();
    }
    fn loaded(&mut self, playing: bool) {
        let Some(media) = &self.player else {
            return;
        };
        self.duration = media.duration();
        self.can_seek = media.seekable() && self.duration > 0.;
        self.has_audio = media.audio();
        self.size = media.size();
        self.aspect = media.aspect().unwrap_or(16. / 9.);
        self.position = 0.;
        self.seeking = None;
        self.phase = if playing {
            Phase::Playing
        } else {
            Phase::Paused
        };
        self.body.renderer = None;
        self.resize();
    }
    fn switch_episode(&mut self) {
        let Some(next) = self.pending.take() else {
            return;
        };
        let play = self.phase != Phase::Paused || self.seeking.is_some_and(|s| s.resume);
        let change_pip = self.seeking.is_some_and(|s| s.pip);
        let old_playing = self.phase == Phase::Playing;
        if old_playing && let Some(previous) = &self.player {
            unsafe {
                let _ = previous.player.Pause();
            }
        }
        if next.playback.start(self.volume, self.muted, play).is_err() {
            if old_playing && let Some(previous) = &self.player {
                unsafe {
                    let _ = previous.player.Play();
                }
            }
            self.series_error();
            return;
        }
        self.publisher.clear(self.frame);
        self.reopened = false;
        self.player = Some(next.playback);
        self.caption = next.caption;
        self.episodes.commit(next.index);
        self.hover.clear();
        self.end_pointer();
        self.publisher.touch();
        unsafe {
            let _ = SetWindowTextW(self.frame, &HSTRING::from(window_title(&self.caption)));
        }
        self.loaded(play);
        if change_pip {
            self.toggle_pip();
        }
    }
    fn fail(&mut self, reason: Failure) {
        self.restoring = None;
        self.seeking = None;
        self.pending.take();
        self.phase = Phase::Failed;
        self.fault = Some(reason);
        self.has_audio = false;
        self.can_seek = false;
        self.player.take();
        self.resize();
    }
    fn on_media(&mut self, generation: usize, kind: MFP_EVENT_TYPE, code: i32) {
        // Уведомления старого декодера могут уже находиться в очереди.
        if self
            .pending
            .as_ref()
            .is_some_and(|next| next.playback.generation == generation)
        {
            match kind {
                MFP_EVENT_TYPE_ERROR => self.series_error(),
                MFP_EVENT_TYPE_MEDIAITEM_SET => self.switch_episode(),
                _ => {}
            }
            return;
        }
        if self.phase == Phase::Failed
            || self
                .player
                .as_ref()
                .is_none_or(|p| p.generation != generation)
        {
            return;
        }
        if kind == MFP_EVENT_TYPE_ERROR {
            self.playback_error(code, None);
            return;
        }
        if code < 0 && matches!(kind, MFP_EVENT_TYPE_PLAY | MFP_EVENT_TYPE_PAUSE) {
            self.playback_error(code, Some(kind == MFP_EVENT_TYPE_PLAY));
            return;
        }
        if self.restoring.is_some() {
            if let Err(e) = self.restore_event(kind, code) {
                self.fail(e);
            }
            return;
        }
        let Some(media) = &self.player else { return };
        match kind {
            MFP_EVENT_TYPE_MEDIAITEM_SET => {
                if let Err(e) = media.start(self.volume, self.muted, true) {
                    self.fail(e);
                    return;
                }
                self.loaded(true);
            }
            MFP_EVENT_TYPE_PLAY => self.phase = Phase::Playing,
            MFP_EVENT_TYPE_PAUSE => self.phase = Phase::Paused,
            MFP_EVENT_TYPE_PLAYBACK_ENDED => {
                self.phase = Phase::Ended;
                self.position = self.duration;
                self.seeking = None;
                if self.repeat {
                    self.toggle();
                }
            }
            MFP_EVENT_TYPE_POSITION_SET => self.finish_seek(Some(code)),
            _ => {}
        }
        self.progress();
    }
    fn tick(&mut self) {
        if self.episodes.poll() {
            self.foot_hits = self.footer().hits;
            self.progress();
        }
        if self
            .pending
            .as_ref()
            .is_some_and(|p| p.since.elapsed() > Duration::from_secs(TIMEOUT))
        {
            self.series_error();
        }
        if self
            .notice
            .is_some_and(|at| at.elapsed() > Duration::from_secs(3))
        {
            self.notice = None;
            self.redraw();
        }
        if self.phase == Phase::Loading && self.created.elapsed() > Duration::from_secs(TIMEOUT) {
            self.fail(Failure::new(
                "Не удалось открыть видео",
                "Не получен ответ от декодера Windows.",
            ));
            return;
        }
        if !self.ready() {
            return;
        }
        if self.seeking.is_some_and(|s| Instant::now() >= s.deadline) {
            self.finish_seek(None);
        }
        let Some(media) = &self.player else { return };
        if self.duration <= 0. {
            self.duration = media.duration();
            self.can_seek = media.seekable() && self.duration > 0.;
        }
        if self.phase == Phase::Playing
            && self.seeking.is_none()
            && let Some(value) = media.position()
        {
            self.position = if self.duration > 0. {
                value.min(self.duration)
            } else {
                value
            };
            if !unsafe { IsIconic(self.frame) }.as_bool() {
                self.progress();
            }
        }
    }
    fn toggle(&mut self) {
        if !self.ready() {
            return;
        }
        if self.phase == Phase::Paused
            && let Some(s) = &mut self.seeking
        {
            s.resume = !s.resume;
            return;
        }
        let Some(media) = &self.player else { return };
        let result = if self.phase == Phase::Playing {
            unsafe { media.player.Pause() }.map(|_| Phase::Paused)
        } else {
            if self.phase == Phase::Ended {
                let _ = media.seek(0.);
                self.position = 0.;
            }
            unsafe { media.player.Play() }.map(|_| Phase::Playing)
        };
        match result {
            Ok(next) => {
                self.phase = next;
                self.progress();
            }
            Err(err) => self.playback_error(err.code().0, Some(self.phase != Phase::Playing)),
        }
    }
    fn finish_seek(&mut self, result: Option<i32>) {
        let Some(media) = &self.player else { return };
        let Some(action) = self.seeking.take() else {
            if result.is_some_and(|hr| hr >= 0) {
                media.paint();
            }
            return;
        };
        let mut ok = result.is_some_and(|hr| hr >= 0);
        if let Some(next) = action.following(self.position, result) {
            if media.seek(next.sent).is_ok() {
                self.seeking = Some(next);
                return;
            }
            ok = false;
        }
        if !ok {
            // A rejected seek is not an error opening the source. Keep
            // the decoder alive and publish its actual position.
            self.position = media
                .position()
                .unwrap_or(action.fallback)
                .clamp(0., self.duration);
        }
        media.paint();
        if action.pip {
            self.toggle_pip();
        }
        if action.resume && self.phase == Phase::Paused {
            self.toggle();
        }
        self.progress();
    }
    fn seek(&mut self, at: f64) {
        if !self.can_seek || !self.ready() {
            return;
        }
        let target = at.clamp(0., (self.duration - 0.01).max(0.));
        if self.seeking.is_some() {
            self.position = target;
            self.progress();
            return;
        }
        let Some(media) = &self.player else { return };
        if media.seek(target).is_ok() {
            self.seeking = Some(PendingSeek::new(target, self.position));
            self.position = target;
            if self.phase == Phase::Ended {
                self.phase = Phase::Paused;
            }
        } else {
            self.position = media.position().unwrap_or(self.position);
        }
        self.progress();
    }
    fn set_volume(&mut self, value: f32) {
        if !self.has_audio {
            return;
        }
        let Some(playback) = &self.player else { return };
        let v = value.clamp(0., 1.);
        unsafe {
            if playback.player.SetVolume(v).is_ok() {
                self.volume = v;
                if self.muted && playback.player.SetMute(false).is_ok() {
                    self.muted = false;
                }
            }
        }
        self.progress();
    }
    fn mute(&mut self) {
        if !self.has_audio {
            return;
        }
        let Some(playback) = &self.player else { return };
        if !self.muted && self.volume == 0. {
            self.set_volume(0.5);
            return;
        }
        if unsafe { playback.player.SetMute(!self.muted) }.is_ok() {
            self.muted = !self.muted;
            self.progress();
        }
    }
    fn command(&mut self, id: &str) {
        match id {
            "close" => unsafe {
                let _ = PostMessageW(Some(self.frame), WM_CLOSE, WPARAM(0), LPARAM(0));
            },
            "minimize" => unsafe {
                let _ = ShowWindowAsync(self.frame, SW_MINIMIZE);
            },
            "pip" => self.toggle_pip(),
            "play" => self.toggle(),
            "repeat" if self.ready() => {
                self.repeat = !self.repeat;
                self.progress();
            }
            "previous-series" => self.episode(false),
            "next-series" => self.episode(true),
            "back" => self.seek(self.position - 10.),
            "next" => self.seek(self.position + 10.),
            "mute" => self.mute(),
            _ => {}
        }
    }
    fn key(&mut self, key: u32, repeated: bool) {
        if repeated && !matches!(key, 0x25..=0x28) {
            return;
        }
        let shifted = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
        if matches!(key, 0x21 | 0x22) || shifted && matches!(key, 0x25 | 0x27) {
            if !repeated {
                self.episode(matches!(key, 0x22 | 0x27));
            }
            return;
        }
        let skip = if unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0 {
            15.
        } else {
            5.
        };
        match key {
            0x20 => self.toggle(),
            0x25 => self.seek(self.position - skip),
            0x27 => self.seek(self.position + skip),
            0x26 => self.set_volume(self.volume + 0.05),
            0x28 => self.set_volume(self.volume - 0.05),
            0x24 => self.seek(0.),
            0x4d => self.mute(),
            0x52 => self.command("repeat"),
            0x50 | 0x0d => self.toggle_pip(),
            0x1b if self.pip => self.toggle_pip(),
            0x1b => self.command("close"),
            _ => {}
        }
    }
    fn hit(&self, p: POINT) -> String {
        let x = p.x as f32 / self.dpi;
        let (hits, y) = if p.y < self.top() {
            (&self.head_hits, p.y as f32 / self.dpi)
        } else {
            (
                &self.foot_hits,
                (p.y - self.height + self.bottom()) as f32 / self.dpi,
            )
        };
        hits.iter()
            .rev()
            .find(|h| h.rect.contains(x, y))
            .map(|h| h.id.clone())
            .unwrap_or_default()
    }
    fn edge(&self, p: POINT) -> i32 {
        if !unsafe { IsZoomed(self.frame) }.as_bool() {
            let limit = self.px(5.);
            let left = p.x < limit;
            let right = p.x >= self.width - limit;
            let top = p.y < limit;
            let bottom = p.y >= self.height - limit;
            if top && left {
                return HTTOPLEFT as i32;
            }
            if top && right {
                return HTTOPRIGHT as i32;
            }
            if bottom && left {
                return HTBOTTOMLEFT as i32;
            }
            if bottom && right {
                return HTBOTTOMRIGHT as i32;
            }
            if left {
                return HTLEFT as i32;
            }
            if right {
                return HTRIGHT as i32;
            }
            if top {
                return HTTOP as i32;
            }
            if bottom {
                return HTBOTTOM as i32;
            }
        }
        if p.y < self.top() && self.hit(p).is_empty() {
            HTCAPTION as i32
        } else {
            HTCLIENT as i32
        }
    }
    fn display_position(&self) -> f64 {
        match self.drag {
            Drag::Seek(at) => at,
            _ => self.position,
        }
    }

    fn end_pointer(&mut self) -> (String, Drag) {
        let id = std::mem::take(&mut self.pressed);
        let drag = std::mem::replace(&mut self.drag, Drag::None);
        // A keyboard PiP toggle or an asynchronous episode switch can interrupt
        // a drag before button-up. Release only this window's capture.
        unsafe {
            if !self.frame.is_invalid() && GetCapture() == self.frame {
                let _ = ReleaseCapture();
            }
        }
        (id, drag)
    }

    fn slider(&mut self, p: POINT) {
        if self.drag == Drag::None {
            return;
        }
        let name = if matches!(self.drag, Drag::Seek(_)) {
            "seek"
        } else {
            "volume"
        };
        let Some(track) = self.foot_hits.iter().find(|h| h.id == name) else {
            return;
        };
        let fraction =
            ((p.x as f32 / self.dpi - track.rect.x) / track.rect.w.max(1.)).clamp(0., 1.);
        if self.drag == Drag::Volume {
            self.set_volume(fraction);
        } else {
            self.drag = Drag::Seek(fraction as f64 * self.duration);
            self.progress();
        }
    }
    fn mouse_down(&mut self, p: POINT) {
        self.pressed = self.hit(p);
        if self.pressed.is_empty() {
            return;
        }
        unsafe {
            let _ = SetCapture(self.frame);
        }
        self.drag = match self.pressed.as_str() {
            "seek" => Drag::Seek(self.position),
            "volume" => Drag::Volume,
            _ => Drag::None,
        };
        self.slider(p);
        self.redraw();
    }
    fn mouse_move(&mut self, p: POINT) {
        let now = self.hit(p);
        if now != self.hover {
            self.hover = now;
            self.redraw();
        }
        if !crate::pointers::hover(self.frame, &self.hover, false) && !self.hover.is_empty() {
            unsafe {
                if let Ok(cursor) = LoadCursorW(None, IDC_HAND) {
                    let _ = SetCursor(Some(cursor));
                }
            }
        }
        self.slider(p);
        unsafe {
            let mut leave = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.frame,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&raw mut leave);
        }
    }
    fn mouse_up(&mut self, p: POINT) {
        if self.pressed.is_empty() {
            return;
        }
        self.slider(p);
        let (id, drag) = self.end_pointer();
        if let Drag::Seek(at) = drag {
            self.seek(at);
        } else if drag == Drag::None && id == self.hit(p) {
            self.command(&id);
        }
        self.redraw();
    }
}

fn point_of(l: LPARAM) -> POINT {
    POINT {
        x: l.0 as i16 as i32,
        y: (l.0 >> 16) as i16 as i32,
    }
}
fn state<T>(frame: HWND, f: impl FnOnce(&mut Video) -> T) -> Option<T> {
    // Ячейка принадлежит циклу сообщений. При вложенных WM_SIZE/WM_PAINT не создаём
    // вторую изменяемую ссылку на состояние, а после явного изменения размера обновляем его.
    let p = unsafe { GetWindowLongPtrW(frame, GWLP_USERDATA) } as *const RefCell<Video>;
    if p.is_null() {
        return None;
    }
    let cell = unsafe { &*p };
    let mut video = cell.try_borrow_mut().ok()?;
    let result = f(&mut video);
    video.sync_card();
    Some(result)
}
unsafe extern "system" fn view_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if crate::pointers::message(h, msg, wp, lp) {
        return LRESULT(1);
    }
    unsafe {
        match msg {
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                let _ = BeginPaint(h, &raw mut paint);
                if let Ok(frame) = GetParent(h) {
                    state(frame, |v| {
                        if let Some(media) = &v.player {
                            media.paint();
                        }
                    });
                }
                let _ = EndPaint(h, &paint);
                return LRESULT(0);
            }
            WM_SIZE => {
                if let Ok(frame) = GetParent(h) {
                    state(frame, |v| {
                        if let Some(media) = &v.player {
                            media.paint();
                        }
                    });
                }
                return LRESULT(0);
            }
            WM_LBUTTONUP | WM_MOUSEWHEEL | WM_KEYDOWN => {
                if let Ok(frame) = GetParent(h) {
                    let m = if msg == WM_LBUTTONUP {
                        VIDEO_CLICK
                    } else {
                        msg
                    };
                    let _ = PostMessageW(Some(frame), m, wp, lp);
                }
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(h, msg, wp, lp)
    }
}
unsafe extern "system" fn frame_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if crate::pointers::message(h, msg, wp, lp) {
        return LRESULT(1);
    }
    unsafe {
        if matches!(
            msg,
            WM_KEYDOWN | WM_LBUTTONDOWN | WM_MOUSEWHEEL | VIDEO_CLICK | WM_NCLBUTTONDBLCLK
        ) || (msg == WM_ACTIVATE && wp.0 & 0xffff != 0)
        {
            state(h, |v| v.publisher.touch());
        }
        match msg {
            localvideo::CONTROL => {
                if let Some(action) = localvideo::decode(wp, lp) {
                    state(h, |v| {
                        if !v.ready() {
                            return;
                        }
                        v.publisher.touch();
                        match action {
                            Control::Toggle => v.toggle(),
                            Control::Seek(fraction) => v.seek(v.duration * fraction),
                            Control::Pip => v.toggle_pip(),
                            Control::Repeat => v.command("repeat"),
                            Control::Episode(forward) => v.episode(forward),
                        }
                    });
                }
                return LRESULT(0);
            }
            WM_NCCALCSIZE => return LRESULT(0),
            WM_NCHITTEST => {
                let mut p = point_of(lp);
                let _ = ScreenToClient(h, &raw mut p);
                if let Some(result) = state(h, |v| v.edge(p)) {
                    return LRESULT(result as isize);
                }
            }
            WM_GETMINMAXINFO if lp.0 != 0 => {
                if let Some((x, y)) = state(h, |v| {
                    if v.pip {
                        (v.px(300.), v.px(200.))
                    } else {
                        (v.px(520.), v.px(340.))
                    }
                }) {
                    let info = &mut *(lp.0 as *mut MINMAXINFO);
                    info.ptMinTrackSize = POINT { x, y };
                    return LRESULT(0);
                }
            }
            WM_DPICHANGED if lp.0 != 0 => {
                let r = *(lp.0 as *const RECT);
                let _ = SetWindowPos(
                    h,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                state(h, Video::resize);
                return LRESULT(0);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &raw mut paint);
                state(h, |v| v.paint(dc, paint.rcPaint));
                let _ = EndPaint(h, &paint);
                return LRESULT(0);
            }
            WM_SIZE => {
                if wp.0 as u32 != SIZE_MINIMIZED {
                    state(h, Video::resize);
                }
                return LRESULT(0);
            }
            MEDIA => {
                state(h, |v| {
                    v.on_media(
                        wp.0 & !0xffff,
                        MFP_EVENT_TYPE((wp.0 & 0xffff) as i32),
                        lp.0 as i32,
                    )
                });
                return LRESULT(0);
            }
            VIDEO_CLICK => {
                state(h, Video::toggle);
                return LRESULT(0);
            }
            WM_TIMER if wp.0 == 1 => {
                state(h, Video::tick);
                return LRESULT(0);
            }
            WM_KEYDOWN => {
                state(h, |v| v.key(wp.0 as u32, (lp.0 & 0x40000000) != 0));
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                state(h, |v| v.mouse_down(point_of(lp)));
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                state(h, |v| v.mouse_move(point_of(lp)));
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                state(h, |v| v.mouse_up(point_of(lp)));
                return LRESULT(0);
            }
            WM_CAPTURECHANGED => {
                state(h, |v| {
                    v.end_pointer();
                    v.redraw();
                });
                return LRESULT(0);
            }
            0x02A3 => {
                // WM_MOUSELEAVE
                state(h, |v| {
                    v.hover.clear();
                    v.redraw();
                });
                return LRESULT(0);
            }
            WM_MOUSEWHEEL => {
                let steps = (wp.0 >> 16) as i16 as f32 / 120.;
                state(h, |v| v.set_volume(v.volume + steps * 0.05));
                return LRESULT(0);
            }
            WM_NCLBUTTONDBLCLK if wp.0 == HTCAPTION as usize => {
                state(h, Video::toggle_pip);
                return LRESULT(0);
            }
            WM_CLOSE => {
                let _ = KillTimer(Some(h), 1);
                state(h, |v| {
                    v.pending.take();
                    v.player.take();
                });
                let _ = DestroyWindow(h);
                return LRESULT(0);
            }
            WM_DESTROY => {
                localvideo::remove(h);
                let _ = SetWindowLongPtrW(h, GWLP_USERDATA, 0);
                PostQuitMessage(0);
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(h, msg, wp, lp)
    }
}

fn create_frame(title: &str, pip: bool) -> Outcome<HWND> {
    unsafe {
        let module = HINSTANCE(GetModuleHandleW(None)?.0);
        let cursor = LoadCursorW(None, IDC_ARROW)?;
        let icon = LoadIconW(Some(module), PCWSTR(std::ptr::without_provenance(1)))
            .or_else(|_| LoadIconW(None, IDI_APPLICATION))
            .unwrap_or_default();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(frame_proc),
            hCursor: cursor,
            hInstance: module,
            lpszClassName: FRAME,
            hIcon: icon,
            ..Default::default()
        };
        let child = WNDCLASSW {
            lpfnWndProc: Some(view_proc),
            hCursor: cursor,
            hInstance: module,
            lpszClassName: VIEW,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);
        let _ = RegisterClassW(&child);
        let area = work_area(HWND::default());
        let dpi = GetDpiForSystem() as f32 / 96.;
        let rect = fit(default_frame(area, pip, dpi, 16. / 9.), area);
        let style = WS_POPUP | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let ext = WS_EX_APPWINDOW
            | if pip {
                WS_EX_TOPMOST
            } else {
                WINDOW_EX_STYLE(0)
            };
        let frame = CreateWindowExW(
            ext,
            FRAME,
            &HSTRING::from(title),
            style,
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
            None,
            None,
            Some(module),
            None,
        )?;
        let corner = DWMWCP_ROUND;
        let dark = BOOL(1);
        let _ = DwmSetWindowAttribute(
            frame,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const corner).cast(),
            size_of_val(&corner) as u32,
        );
        let _ = DwmSetWindowAttribute(
            frame,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const dark).cast(),
            size_of_val(&dark) as u32,
        );
        Ok(frame)
    }
}

fn window_title(caption: &str) -> String {
    format!(
        "{caption}  ·  {}",
        crate::i18n::pick("Лунокрай", "Lunokray", "Lunokray")
    )
}

fn run(path: &Path, pip: bool, mut after_tick: impl FnMut(&mut Video)) -> Outcome<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let _runtime = Runtime::init()?;
    let caption = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| crate::i18n::tr("Видео").into());
    let title = window_title(&caption);
    let frame = create_frame(&title, pip)?;
    let video = Box::new(RefCell::new(Video::new(frame, caption, pip)));
    unsafe {
        let _ = SetWindowLongPtrW(
            frame,
            GWLP_USERDATA,
            (&*video as *const RefCell<Video>) as isize,
        );
        video.borrow_mut().resize();
        #[cfg(not(test))]
        let _ = ShowWindow(frame, SW_SHOWNORMAL);
        verify_level(frame, pip);
        let _ = UpdateWindow(frame);
        match Playback::begin(path, frame) {
            Ok(media) => {
                let mut v = video.borrow_mut();
                v.player = Some(media);
                v.episodes = Episodes::scan(path);
            }
            Err(err) => video.borrow_mut().fail(err),
        }
        let _ = SetTimer(Some(frame), 1, 125, None);
        let mut msg = MSG::default();
        while GetMessageW(&raw mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
            if msg.message == WM_TIMER && msg.hwnd == frame && msg.wParam.0 == 1 {
                after_tick(&mut video.borrow_mut());
            }
        }
        if IsWindow(Some(frame)).as_bool() {
            let _ = SetWindowLongPtrW(frame, GWLP_USERDATA, 0);
            video.borrow_mut().pending.take();
            video.borrow_mut().player.take();
            let _ = DestroyWindow(frame);
        }
    }
    Ok(())
}

#[cfg(feature = "review")]
pub(crate) fn private_video_fixture() {
    assert!(crate::shell::tray().is_none());
    let path = std::env::current_dir()
        .unwrap()
        .join("test-video/Player 01.mp4");
    let deadline = Instant::now() + Duration::from_secs(18);
    let mut previous = None;
    let force = std::env::var_os("LUNOKRAY_REVIEW_FORCE_RECOVER").is_some();
    let mut forced = false;
    let mut restore_check = None;
    assert!(
        run(&path, false, |v| {
            if !forced && force && v.phase == Phase::Playing && v.pip && v.position >= 5.0 && v.pending.is_none() {
                let generation=v.player.as_ref().unwrap().generation;
                let state=(v.frame,v.pip,v.muted,v.volume,v.repeat,v.position);
                v.on_media(generation,MFP_EVENT_TYPE_ERROR,MF_E_INVALIDMEDIATYPE.0);
                assert!(v.restoring.is_some());
                restore_check=Some((generation,state));
                forced=true;
            }
            if v.ready() && let Some((generation,(frame,pip,muted,volume,repeat,at)))=restore_check.take() {
                assert_ne!(generation,v.player.as_ref().unwrap().generation);
                assert_eq!((v.frame,v.pip,v.muted,v.volume,v.repeat),(frame,pip,muted,volume,repeat));
                assert!(v.phase==Phase::Playing && (v.position-at).abs()<0.45);
                // Even an error arriving late from the old player must be ignored.
                v.on_media(generation,MFP_EVENT_TYPE_ERROR,MF_E_INVALIDMEDIATYPE.0);
                assert!(v.ready() && v.restoring.is_none());
                std::fs::write("resume-verified.txt",format!("Restored at {at:.2}s, reached {:.2}s. Same window, level, mute, repeat and PiP. Ignored stale error.",v.position)).unwrap();
            }
            let status = (v.phase, v.pip, v.reopened);
            if previous != Some(status) {
                use std::io::Write;
                if let Ok(mut f) = std::fs::OpenOptions::new()
                    .append(true)
                    .create(true)
                    .open("player-check.txt")
                {
                    let _ = writeln!(
                        f,
                        "phase={:?} pip={} position={:.2} duration={:.2} reopened={} fault={:?}",
                        v.phase,
                        v.pip,
                        v.position,
                        v.duration,
                        v.reopened,
                        v.fault.as_ref().map(|f| f.details.as_str())
                    );
                }
                previous = Some(status);
            }
            if Instant::now() > deadline || v.phase == Phase::Failed {
                unsafe {
                    let _ = PostMessageW(Some(v.frame), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
        })
        .is_ok()
    );
}

pub fn video_main(path: &Path, pip: bool) {
    if let Err(failure) = run(path, pip, |_| {}) {
        let message = format!(
            "{}\n{}",
            crate::i18n::tr(failure.summary),
            crate::i18n::tr(&failure.details)
        );
        unsafe {
            let _ = MessageBoxW(
                None,
                &HSTRING::from(message.as_str()),
                &HSTRING::from(crate::i18n::tr("Видео · Лунокрай")),
                MB_OK | MB_ICONWARNING,
            );
        }
    }
}

#[cfg(test)]
mod playback_input_tests {
    use super::*;
    #[test]
    fn pending_position_keeps_last_intent_and_retries_only_the_transient_failure_once() {
        let mut p = PendingSeek::new(5., 1.);
        p.pip = true;
        p.resume = true;
        assert!(p.following(5., Some(0)).is_none());
        assert!(p.following(5., None).is_none());
        assert!(p.following(5., Some(-1)).is_none());
        let next = p.following(5., Some(MF_E_INVALIDMEDIATYPE.0)).unwrap();
        assert!(next.pip && next.resume && next.retried);
        assert_eq!(next.fallback, 1.);
        assert!(next.following(5., Some(MF_E_INVALIDMEDIATYPE.0)).is_none());
        let moved = next.following(7., Some(0)).unwrap();
        assert!(moved.pip && moved.resume && !moved.retried);
        assert_eq!(moved.sent, 7.);
        assert_eq!(moved.fallback, 5.);
    }
    #[test]
    fn paused_seek_queues_only_one_resume_and_one_pip_and_can_reverse_both() {
        let mut video = Video::new(HWND::default(), String::new(), false);
        video.phase = Phase::Paused;
        video.duration = 100.;
        video.position = 5.;
        video.can_seek = true;
        video.seeking = Some(PendingSeek::new(5., 1.));
        video.toggle_pip();
        video.toggle();
        video.seek(10.);
        video.seek(16.);
        let p = video.seeking.unwrap();
        assert!(p.resume && p.pip);
        assert_eq!(p.sent, 5.);
        assert_eq!(video.position, 16.);
        assert_eq!(video.phase, Phase::Paused);
        assert!(!video.pip);
        video.toggle();
        video.toggle_pip();
        let p = video.seeking.unwrap();
        assert!(!p.resume && !p.pip);
    }
    #[test]
    fn cancelled_seek_never_changes_the_published_position() {
        let mut v = Video::new(HWND::default(), String::new(), false);
        v.phase = Phase::Paused;
        v.duration = 100.;
        v.position = 12.;
        v.pressed = "seek".into();
        v.drag = Drag::Seek(80.);
        assert_eq!(v.display_position(), 80.);
        assert_eq!(v.position, 12.);
        let (_, drag) = v.end_pointer();
        assert_eq!(drag, Drag::Seek(80.));
        assert_eq!(v.display_position(), 12.);
        assert_eq!(v.position + 10., 22.);
        assert!(v.pressed.is_empty());
        assert_eq!(v.end_pointer().1, Drag::None);
    }
}
