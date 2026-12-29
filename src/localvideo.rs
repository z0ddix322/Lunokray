//! Узкий канал управления локальным видео. В свойствах окна только числа.
//! Заголовок читаем из самой рамки, команды не содержат путей, строк или указателей.
use std::sync::OnceLock;
use windows::{
    Win32::{
        Foundation::*,
        Globalization::{CSTR_EQUAL, CompareStringOrdinal},
        System::{
            SystemInformation::GetTickCount64,
            Threading::{
                GetCurrentProcess, OpenProcess, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
            },
        },
        UI::WindowsAndMessaging::*,
    },
    core::{PCWSTR, PWSTR, w},
};

#[derive(Clone, Debug)]
pub struct Local {
    pub handle: isize,
    pub title: String,
    pub duration: f64,
    pub position: f64,
    pub playing: bool,
    pub can_seek: bool,
    pub pip: bool,
    pub repeat: bool,
    pub can_previous: bool,
    pub can_next: bool,
}

pub(crate) const FRAME: PCWSTR = w!("Orbita.Video.Frame");
pub(crate) const CONTROL: u32 = WM_APP + 137;
const VERSION: PCWSTR = w!("Orbita.Video.State.v1");
const FLAGS: PCWSTR = w!("Orbita.Video.Flags.v1");
const DURATION: PCWSTR = w!("Orbita.Video.DurationMs.v1");
const POSITION: PCWSTR = w!("Orbita.Video.PositionMs.v1");
const ACTIVITY: PCWSTR = w!("Orbita.Video.Focus.v1");
const PLAYING: usize = 1;
const CAN_SEEK: usize = 2;
const PIP: usize = 4;
const REPEAT: usize = 8;
const CAN_PREVIOUS: usize = 16;
const CAN_NEXT: usize = 32;
const TOGGLE: u32 = 1;
const SEEK: u32 = 2;
const FLOAT: u32 = 3;
const LOOP: u32 = 4;
const PREVIOUS: u32 = 5;
const NEXT: u32 = 6;
const STEPS: u32 = 1_000_000;

fn image_path(process: HANDLE) -> Option<Vec<u16>> {
    let mut buffer = vec![0u16; 512];
    loop {
        let mut size = buffer.len() as u32;
        let result = unsafe {
            QueryFullProcessImageNameW(
                process,
                PROCESS_NAME_WIN32,
                PWSTR(buffer.as_mut_ptr()),
                &raw mut size,
            )
        };
        match result {
            Ok(()) if size > 0 => {
                buffer.truncate(size as usize);
                return Some(buffer);
            }
            Err(err)
                if buffer.len() < 32768 && err.code() == ERROR_INSUFFICIENT_BUFFER.to_hresult() =>
            {
                buffer.resize(buffer.len() * 2, 0);
            }
            _ => return None,
        }
    }
}

struct Process(HANDLE);
impl Drop for Process {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
fn same_program(pid: u32) -> Option<Process> {
    if pid == 0 {
        return None;
    }
    static HERE: OnceLock<Option<Vec<u16>>> = OnceLock::new();
    let ours = HERE
        .get_or_init(|| image_path(unsafe { GetCurrentProcess() }))
        .as_ref()?;
    let handle =
        Process(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?);
    let theirs = image_path(handle.0)?;
    (unsafe { CompareStringOrdinal(ours, &theirs, true) } == CSTR_EQUAL).then_some(handle)
}
fn owner(h: HWND) -> u32 {
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(h, Some(&raw mut pid));
    }
    pid
}
fn checked(h: HWND) -> Option<Process> {
    if h.is_invalid() || !unsafe { IsWindow(Some(h)) }.as_bool() {
        return None;
    }
    let mut class = [0u16; 64];
    let len = unsafe { GetClassNameW(h, &mut class) };
    if len <= 0 || class[..len as usize] != *unsafe { FRAME.as_wide() } {
        return None;
    }
    let pid = owner(h);
    let hold = same_program(pid)?;
    (owner(h) == pid).then_some(hold)
}
fn prop(h: HWND, name: PCWSTR) -> usize {
    unsafe { GetPropW(h, name).0 as usize }
}
fn put(h: HWND, name: PCWSTR, value: usize) -> bool {
    value != 0 && unsafe { SetPropW(h, name, Some(HANDLE(value as *mut _))) }.is_ok()
}
pub(crate) fn remove(h: HWND) {
    for name in [VERSION, FLAGS, DURATION, POSITION, ACTIVITY] {
        unsafe {
            let _ = RemovePropW(h, name);
        }
    }
}

pub(crate) struct Controls {
    pub playing: bool,
    pub can_seek: bool,
    pub pip: bool,
    pub repeat: bool,
    pub episodes: [bool; 2],
}

#[derive(Default)]
pub(crate) struct Publisher {
    activity: usize,
    version: usize,
    last: Option<[usize; 4]>,
}
impl Publisher {
    pub(crate) fn touch(&mut self) {
        self.activity = (unsafe { GetTickCount64() } as usize).max(1);
    }
    pub(crate) fn clear(&mut self, h: HWND) {
        if self.last.take().is_some() {
            remove(h);
        }
    }
    pub(crate) fn publish(&mut self, h: HWND, duration: f64, position: f64, controls: Controls) {
        if self.activity == 0 {
            self.touch();
        }
        let flags = (PLAYING * controls.playing as usize)
            | (CAN_SEEK * controls.can_seek as usize)
            | (PIP * controls.pip as usize)
            | (REPEAT * controls.repeat as usize)
            | (CAN_PREVIOUS * controls.episodes[0] as usize)
            | (CAN_NEXT * controls.episodes[1] as usize);
        let millis = |s: f64| ((s.max(0.) * 1000.).round() as usize).saturating_add(1);
        let next = [flags + 1, millis(duration), millis(position), self.activity];
        if self.last == Some(next) {
            return;
        }
        // Нечётная версия означает незавершённое обновление. Нулевое значение
        // Win32 считает отсутствующим свойством, поэтому данные хранятся со сдвигом.
        let generation = self.version.wrapping_add(2).max(2);
        if put(h, VERSION, generation - 1)
            && put(h, FLAGS, next[0])
            && put(h, DURATION, next[1])
            && put(h, POSITION, next[2])
            && put(h, ACTIVITY, next[3])
            && put(h, VERSION, generation)
        {
            self.version = generation;
            self.last = Some(next);
        } else {
            self.last = None;
            remove(h);
        }
    }
}

fn snapshot(h: HWND) -> Option<(Local, usize)> {
    let _hold = checked(h)?;
    for _ in 0..3 {
        let version = prop(h, VERSION);
        if version == 0 {
            return None;
        }
        if version & 1 != 0 {
            continue;
        }
        let flags = prop(h, FLAGS).checked_sub(1)?;
        let duration = prop(h, DURATION).checked_sub(1)? as f64 / 1000.;
        let position = prop(h, POSITION).checked_sub(1)? as f64 / 1000.;
        let active = prop(h, ACTIVITY);
        if prop(h, VERSION) != version {
            continue;
        }
        let mut title = [0u16; 512];
        let n = unsafe { GetWindowTextW(h, &mut title) }.max(0) as usize;
        if prop(h, VERSION) != version {
            continue;
        }
        let raw = String::from_utf16_lossy(&title[..n]);
        let name = raw
            .strip_suffix("  ·  Лунокрай")
            .or_else(|| raw.strip_suffix("  ·  Lunokray"))
            .unwrap_or(&raw)
            .trim();
        return Some((
            Local {
                handle: h.0 as isize,
                title: if name.is_empty() {
                    crate::i18n::tr("Видео").into()
                } else {
                    name.into()
                },
                duration,
                position,
                playing: flags & PLAYING != 0,
                can_seek: flags & CAN_SEEK != 0 && duration > 0.,
                pip: flags & PIP != 0,
                repeat: flags & REPEAT != 0,
                can_previous: flags & CAN_PREVIOUS != 0,
                can_next: flags & CAN_NEXT != 0,
            },
            active,
        ));
    }
    None
}

pub fn current() -> Option<Local> {
    let mut after = None;
    let mut best = None;
    let mut last = 0;
    let foreground = unsafe { GetForegroundWindow() };
    // Ищем лишь рамки «Лунокрая». Никаких синхронных сообщений чужим окнам.
    for _ in 0..128 {
        let Ok(h) = (unsafe { FindWindowExW(None, after, FRAME, PCWSTR::null()) }) else {
            break;
        };
        if Some(h) == after {
            break;
        }
        after = Some(h);
        if let Some((video, activity)) = snapshot(h) {
            if h == foreground {
                return Some(video);
            }
            if best.is_none() || activity > last {
                best = Some(video);
                last = activity;
            }
        }
    }
    best
}

fn post(handle: isize, action: u32, parameter: u32) -> bool {
    let h = HWND(handle as *mut _);
    // Дескриптор мог устареть после закрытия окна. Повторяем проверку при каждой команде.
    let Some(_hold) = checked(h) else {
        return false;
    };
    if prop(h, VERSION) == 0 {
        return false;
    }
    let required = match action {
        SEEK => CAN_SEEK,
        PREVIOUS => CAN_PREVIOUS,
        NEXT => CAN_NEXT,
        _ => 0,
    };
    if required != 0 && prop(h, FLAGS).saturating_sub(1) & required == 0 {
        return false;
    }
    let code = action | (parameter << 8);
    unsafe {
        PostMessageW(
            Some(h),
            CONTROL,
            WPARAM(std::process::id() as usize),
            LPARAM(code as isize),
        )
    }
    .is_ok()
}
pub fn toggle(handle: isize) -> bool {
    post(handle, TOGGLE, 0)
}
pub fn seek(handle: isize, fraction: f64) -> bool {
    if !fraction.is_finite() {
        return false;
    }
    post(
        handle,
        SEEK,
        (fraction.clamp(0., 1.) * STEPS as f64).round() as u32,
    )
}
pub fn pip(handle: isize) -> bool {
    post(handle, FLOAT, 0)
}
pub fn episode(handle: isize, forward: bool) -> bool {
    post(handle, if forward { NEXT } else { PREVIOUS }, 0)
}
pub fn repeat(handle: isize) -> bool {
    post(handle, LOOP, 0)
}

pub(crate) enum Control {
    Toggle,
    Seek(f64),
    Pip,
    Repeat,
    Episode(bool),
}
pub(crate) fn decode(wp: WPARAM, lp: LPARAM) -> Option<Control> {
    let code = u32::try_from(lp.0).ok()?;
    let command = match code {
        TOGGLE => Control::Toggle,
        FLOAT => Control::Pip,
        LOOP => Control::Repeat,
        PREVIOUS => Control::Episode(false),
        NEXT => Control::Episode(true),
        _ if code & 255 == SEEK && (code >> 8) <= STEPS => {
            Control::Seek((code >> 8) as f64 / STEPS as f64)
        }
        _ => return None,
    };
    let _sender = same_program(u32::try_from(wp.0).ok()?)?;
    Some(command)
}
