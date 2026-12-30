use std::{
    mem::size_of,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};
use windows::{
    Devices::Radios::*,
    Networking::Connectivity::*,
    Win32::{
        Foundation::*,
        Globalization::LCIDToLocaleName,
        Storage::FileSystem::GetDiskFreeSpaceExW,
        System::{Com::*, SystemInformation::*, WinRT::*},
        UI::{
            Input::KeyboardAndMouse::*,
            Shell::{Common::COMDLG_FILTERSPEC, *},
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, PCWSTR, w},
};
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub wifi: bool,
    pub wifi_radio: Option<bool>,
    pub connected: bool,
    pub bluetooth: Option<bool>,
    pub free: u64,
}
impl Status {
    fn fetch() -> Self {
        let mut st = Self::default();
        if let Ok(p) = NetworkInformation::GetInternetConnectionProfile() {
            st.connected = p.GetNetworkConnectivityLevel().ok()
                == Some(NetworkConnectivityLevel::InternetAccess);
            st.wifi = p.IsWlanConnectionProfile().unwrap_or(false)
        }
        if let Ok(list) = Radio::GetRadiosAsync().and_then(|op| op.join()) {
            for radio in list {
                let state = match radio.State().ok() {
                    Some(RadioState::On) => Some(true),
                    Some(RadioState::Off) => Some(false),
                    _ => None,
                };
                match radio.Kind().ok() {
                    Some(RadioKind::Bluetooth) => st.bluetooth = state,
                    Some(RadioKind::WiFi) => st.wifi_radio = state,
                    _ => {}
                }
            }
        }
        let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string()) + "\\";
        unsafe {
            let _ = GetDiskFreeSpaceExW(&HSTRING::from(drive), Some(&mut st.free), None, None);
        }
        st
    }
    pub fn spawn() -> Receiver<Self> {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || unsafe {
            if RoInitialize(RO_INIT_MULTITHREADED).is_err() {
                return;
            }
            loop {
                if tx.send(Self::fetch()).is_err() {
                    break;
                }
                thread::sleep(Duration::from_secs(8));
            }
            RoUninitialize();
        });
        rx
    }
    pub fn ram() -> (u32, f32) {
        unsafe {
            let mut m = MEMORYSTATUSEX {
                dwLength: size_of::<MEMORYSTATUSEX>() as u32,
                ..Default::default()
            };
            let _ = GlobalMemoryStatusEx(&mut m);
            (
                m.dwMemoryLoad,
                m.ullTotalPhys.saturating_sub(m.ullAvailPhys) as f32 / 1073741824.,
            )
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct InputTarget {
    window: HWND,
    thread: u32,
    process: u32,
}

impl InputTarget {
    fn for_window(window: HWND) -> Option<Self> {
        if window.is_invalid() || !unsafe { IsWindow(Some(window)) }.as_bool() {
            return None;
        }
        let mut process = 0;
        let thread = unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
        (thread != 0 && process != 0 && process != std::process::id()).then_some(Self {
            window,
            thread,
            process,
        })
    }

    fn active(previous: HWND) -> Option<Self> {
        // A popup can own the foreground while the user is changing layouts.
        // Follow a real editor's focus when possible, never a stale HWND or a
        // keyboard window belonging to another application.
        let foreground = unsafe { GetForegroundWindow() };
        let root = Self::for_window(foreground).or_else(|| Self::for_window(previous))?;
        if unsafe { IsIconic(root.window).as_bool() || !IsWindowVisible(root.window).as_bool() } {
            return None;
        }
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        if unsafe { GetGUIThreadInfo(root.thread, &mut info) }.is_ok()
            && let Some(focus) = Self::for_window(info.hwndFocus)
            && focus.process == root.process
            && unsafe { GetAncestor(focus.window, GA_ROOT) } == root.window
        {
            return Some(focus);
        }
        Some(root)
    }
}

fn input_label(locale: &str) -> String {
    let tag = locale.split(['-', '_']).next().unwrap_or_default();
    if (2..=3).contains(&tag.len())
        && tag.bytes().all(|c| c.is_ascii_alphabetic())
        && !tag.eq_ignore_ascii_case("und")
    {
        tag.to_ascii_uppercase()
    } else {
        "—".into()
    }
}

pub fn locale(h: HWND) -> String {
    unsafe {
        // Thread zero is only the read-only fallback for an empty desktop.
        let t = InputTarget::active(h).map_or(0, |target| target.thread);
        let lang = GetKeyboardLayout(t).0 as u32 & 0xffff;
        let mut buffer = [0; 90];
        let n = LCIDToLocaleName(lang, Some(&mut buffer), 0);
        if lang == 0 || n < 3 {
            "—".to_owned()
        } else {
            input_label(&String::from_utf16_lossy(&buffer[..n as usize - 1]))
        }
    }
}

fn next_layout(layouts: &[HKL], current: HKL) -> Option<HKL> {
    let start = layouts
        .iter()
        .position(|k| *k == current)
        .map_or(0, |i| i + 1);
    layouts[start..]
        .iter()
        .chain(&layouts[..start])
        .copied()
        .find(|key| *key != current && *key != HKL::default())
}

pub fn switch_language(h: HWND) -> bool {
    let Some(target) = InputTarget::active(h) else {
        return false;
    };
    unsafe {
        let current = GetKeyboardLayout(target.thread);
        let count = GetKeyboardLayoutList(None);
        if count <= 0 || current == HKL::default() {
            return false;
        }
        if count == 1 {
            return launch("ms-settings:regionlanguage", "");
        }
        let mut all = vec![HKL::default(); count as usize];
        let actual = GetKeyboardLayoutList(Some(&mut all));
        if actual <= 0 || actual > count {
            return false;
        }
        let Some(next) = next_layout(&all[..actual as usize], current) else {
            return false;
        };
        if InputTarget::active(h) != Some(target) || GetKeyboardLayout(target.thread) != current {
            return false;
        }
        PostMessageW(
            Some(target.window),
            WM_INPUTLANGCHANGEREQUEST,
            WPARAM(0),
            LPARAM(next.0 as _),
        )
        .is_ok()
    }
}
pub fn launch(target: &str, args: &str) -> bool {
    if target.is_empty() || target.contains('\0') {
        return false;
    }
    let (path, params) = if target.starts_with("shell:") {
        ("explorer.exe", target)
    } else {
        (target, args)
    };
    let p = HSTRING::from(path);
    let args = HSTRING::from(params);
    unsafe {
        ShellExecuteW(None, w!("open"), &p, &args, PCWSTR::null(), SW_SHOWNORMAL).0 as isize > 32
    }
}
pub fn file_picker(video_only: bool) -> Option<PathBuf> {
    pick(video_only, false)?.into_iter().next()
}
pub fn wallpaper_picker() -> Vec<PathBuf> {
    pick(false, true).unwrap_or_default()
}
fn pick(video_only: bool, wallpaper: bool) -> Option<Vec<PathBuf>> {
    unsafe {
        let dlg: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let video = COMDLG_FILTERSPEC {
            pszName: crate::i18n::pick(w!("Видео"), w!("Video"), w!("视频")),
            pszSpec: w!(
                "*.mp4;*.m4v;*.wmv;*.mkv;*.webm;*.mov;*.avi;*.mpg;*.mpeg;*.ts;*.mts;*.m2ts;*.3gp;*.3g2;*.asf"
            ),
        };
        let all = COMDLG_FILTERSPEC {
            pszName: crate::i18n::pick(
                w!("Музыка и видео"),
                w!("Music and video"),
                w!("音乐和视频"),
            ),
            pszSpec: w!(
                "*.mp3;*.wav;*.m4a;*.ogg;*.flac;*.aac;*.wma;*.opus;*.mp4;*.m4v;*.wmv;*.mkv;*.webm;*.mov;*.avi;*.mpg;*.mpeg;*.ts;*.mts;*.m2ts;*.3gp;*.3g2;*.asf"
            ),
        };
        if wallpaper {
            dlg.SetTitle(crate::i18n::pick(
                w!("Добавить свои обои"),
                w!("Add wallpaper"),
                w!("添加壁纸"),
            ))
            .ok()?;
            let images = COMDLG_FILTERSPEC {
                pszName: crate::i18n::pick(w!("Изображения"), w!("Images"), w!("图片")),
                pszSpec: w!("*.png;*.jpg;*.jpeg;*.bmp;*.webp;*.tif;*.tiff"),
            };
            let both = COMDLG_FILTERSPEC {
                pszName: crate::i18n::pick(
                    w!("Видео и изображения"),
                    w!("Videos and images"),
                    w!("视频和图片"),
                ),
                pszSpec: w!(
                    "*.png;*.jpg;*.jpeg;*.bmp;*.webp;*.tif;*.tiff;*.mp4;*.m4v;*.wmv;*.mkv;*.webm;*.mov;*.avi;*.mpg;*.mpeg;*.ts;*.mts;*.m2ts;*.3gp;*.3g2;*.asf"
                ),
            };
            dlg.SetFileTypes(&[both, video, images]).ok()?;
        } else if video_only {
            dlg.SetTitle(crate::i18n::pick(
                w!("Выберите видео"),
                w!("Choose a video"),
                w!("选择视频"),
            ))
            .ok()?;
            dlg.SetFileTypes(&[video]).ok()?;
        } else {
            dlg.SetTitle(crate::i18n::pick(
                w!("Открыть музыку или видео"),
                w!("Open music or video"),
                w!("打开音乐或视频"),
            ))
            .ok()?;
            dlg.SetFileTypes(&[all, video]).ok()?;
        }
        let mut flags =
            FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST | FOS_FORCEFILESYSTEM | FOS_DONTADDTORECENT;
        if wallpaper {
            flags |= FOS_ALLOWMULTISELECT;
        }
        dlg.SetOptions(flags).ok()?;
        dlg.Show(None).ok()?;
        let items = dlg.GetResults().ok()?;
        let mut paths = Vec::new();
        for index in 0..items.GetCount().ok()? {
            let Ok(path) = items
                .GetItemAt(index)
                .and_then(|item| item.GetDisplayName(SIGDN_FILESYSPATH))
            else {
                continue;
            };
            if let Ok(value) = path.to_string() {
                paths.push(PathBuf::from(value));
            }
            CoTaskMemFree(Some(path.0.cast()));
        }
        Some(paths)
    }
}
pub fn is_video(file: &Path) -> bool {
    let ext = file
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "mp4"
            | "m4v"
            | "wmv"
            | "mkv"
            | "webm"
            | "mov"
            | "avi"
            | "mpg"
            | "mpeg"
            | "ts"
            | "mts"
            | "m2ts"
            | "3gp"
            | "3g2"
            | "asf"
    )
}
pub fn spawn_mode(args: &[&str]) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    std::process::Command::new(exe).args(args).spawn().is_ok()
}
pub fn choose_async(pip: bool) {
    thread::spawn(move || unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            return;
        }
        if let Some(path) = file_picker(pip) {
            if is_video(&path) {
                if let Ok(exe) = std::env::current_exe() {
                    let mut proc = std::process::Command::new(exe);
                    proc.arg("--video").arg(path);
                    if pip {
                        proc.arg("--pip");
                    }
                    let _ = proc.spawn();
                }
            } else if !pip
                && matches!(
                    path.extension()
                        .and_then(|v| v.to_str())
                        .unwrap_or_default()
                        .to_ascii_lowercase()
                        .as_str(),
                    "mp3" | "wav" | "m4a" | "ogg" | "flac" | "aac" | "wma" | "opus"
                )
            {
                launch(&path.to_string_lossy(), "");
            }
        }
        CoUninitialize();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_codes_keep_three_letter_tags_and_do_not_show_a_false_layout() {
        for (locale, expected) in [
            ("ru-RU", "RU"),
            ("en_US", "EN"),
            ("zh-Hans-CN", "ZH"),
            ("sr-Latn-RS", "SR"),
            ("fil-PH", "FIL"),
            ("haw-US", "HAW"),
            ("kok-IN", "KOK"),
            ("", "—"),
            ("und", "—"),
            ("x-custom", "—"),
            ("471", "—"),
        ] {
            assert_eq!(input_label(locale), expected);
        }
    }

    #[test]
    fn cycle_wraps_skips_duplicates_and_uses_first_layout_when_current_disappears() {
        // Synthetic handles stay entirely in the pure selection helper.
        let ru = HKL(0x0419usize as _);
        let en = HKL(0x0409usize as _);
        let zh = HKL(0x0804usize as _);
        let none = HKL::default();
        assert_eq!(next_layout(&[ru, en, zh], ru), Some(en));
        assert_eq!(next_layout(&[ru, en, zh], zh), Some(ru));
        assert_eq!(next_layout(&[ru, en], zh), Some(ru));
        assert_eq!(next_layout(&[ru, ru, none, zh], ru), Some(zh));
        assert_eq!(next_layout(&[ru, none], ru), None);
        assert_eq!(next_layout(&[], zh), None);
    }
}
