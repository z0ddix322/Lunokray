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
pub fn locale(h: HWND) -> String {
    unsafe {
        let t = GetWindowThreadProcessId(h, None);
        let lang = GetKeyboardLayout(t).0 as u32 & 0xffff;
        let mut buffer = [0; 90];
        let n = LCIDToLocaleName(lang, Some(&mut buffer), 0);
        if n < 3 {
            "АБ".to_string()
        } else {
            String::from_utf16_lossy(&buffer[..2]).to_uppercase()
        }
    }
}
pub fn switch_language(h: HWND) {
    unsafe {
        let t = GetWindowThreadProcessId(h, None);
        let current = GetKeyboardLayout(t);
        let count = GetKeyboardLayoutList(None);
        if count < 2 {
            launch("ms-settings:regionlanguage", "");
            return;
        }
        let mut all = vec![HKL::default(); count as usize];
        let actual = GetKeyboardLayoutList(Some(&mut all));
        if actual <= 0 {
            return;
        }
        let next =
            all[(all.iter().position(|k| k == &current).unwrap_or_default() + 1) % actual as usize];
        if PostMessageW(
            Some(h),
            WM_INPUTLANGCHANGEREQUEST,
            WPARAM(0),
            LPARAM(next.0 as _),
        )
        .is_err()
        {
            launch("ms-settings:typing", "");
        }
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
