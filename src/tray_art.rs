//! Read Explorer's cache for artwork and durable identities of visible tray items.
//! Never launch or open an executable named by a registry value.
use crate::ui::Image;
use windows::{
    Win32::{
        Graphics::Imaging::{
            CLSID_WICImagingFactory, CLSID_WICPngDecoder, GUID_WICPixelFormat32bppPBGRA,
            IWICBitmapDecoder, IWICBitmapSource, IWICImagingFactory, WICConvertBitmapSource,
            WICDecodeMetadataCacheOnLoad,
        },
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            Registry::{
                HKEY, HKEY_CURRENT_USER, KEY_READ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegCloseKey,
                RegEnumKeyExW, RegGetValueW, RegOpenKeyExW,
            },
            SystemInformation::GetSystemDirectoryW,
        },
        UI::{
            Shell::ExtractIconExW,
            WindowsAndMessaging::{DestroyIcon, HICON},
        },
    },
    core::{PCWSTR, PWSTR, w},
};

struct Cache(HKEY);
impl Drop for Cache {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

impl Cache {
    fn open() -> Option<Self> {
        let mut key = HKEY::default();
        unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                w!("Control Panel\\NotifyIconSettings"),
                None,
                KEY_READ,
                &mut key,
            )
        }
        .ok()
        .ok()?;
        Some(Self(key))
    }

    fn text(&self, sub: &[u16], field: PCWSTR) -> Option<String> {
        let mut data = [0u16; 2048];
        let mut bytes = size_of_val(&data) as u32;
        unsafe {
            RegGetValueW(
                self.0,
                PCWSTR(sub.as_ptr()),
                field,
                RRF_RT_REG_SZ,
                None,
                Some(data.as_mut_ptr().cast()),
                Some(&mut bytes),
            )
        }
        .ok()
        .ok()?;
        let text = data.get(..bytes as usize / 2)?.split(|n| *n == 0).next()?;
        String::from_utf16(text).ok()
    }

    fn entries(&self) -> Vec<Entry> {
        let mut entries = Vec::new();
        for index in 0..2048 {
            let mut sub = [0u16; 256];
            let mut n = sub.len() as u32;
            if unsafe {
                RegEnumKeyExW(
                    self.0,
                    index,
                    Some(PWSTR(sub.as_mut_ptr())),
                    &mut n,
                    None,
                    None,
                    None,
                    None,
                )
            }
            .is_err()
            {
                break;
            }
            let n = n as usize;
            if !(1..=64).contains(&n) || !sub[..n].iter().all(|c| (48..=57).contains(c)) {
                continue;
            }
            sub[n] = 0;
            let key = &sub[..=n];
            let tip = self.text(key, w!("InitialTooltip")).unwrap_or_default();
            let exe = self.text(key, w!("ExecutablePath")).unwrap_or_default();
            entries.push(Entry::new(key.to_vec(), &tip, &exe));
        }
        entries
    }

    fn png(&self, entry: &Entry) -> Option<Vec<u8>> {
        let sub = PCWSTR(entry.key.as_ptr());
        let mut n = 0;
        unsafe {
            RegGetValueW(
                self.0,
                sub,
                w!("IconSnapshot"),
                RRF_RT_REG_BINARY,
                None,
                None,
                Some(&mut n),
            )
        }
        .ok()
        .ok()?;
        if !(33..=512 * 1024).contains(&n) {
            return None;
        }
        let mut data = vec![0u8; n as usize];
        unsafe {
            RegGetValueW(
                self.0,
                sub,
                w!("IconSnapshot"),
                RRF_RT_REG_BINARY,
                None,
                Some(data.as_mut_ptr().cast()),
                Some(&mut n),
            )
        }
        .ok()
        .ok()?;
        data.truncate(n as usize);
        Some(data)
    }
}

fn normalize(value: &str) -> String {
    value
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

fn compact(value: &str) -> String {
    value.replace(' ', "")
}

fn namepart(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|s| !s.is_empty())
        .unwrap_or_default();
    let mut name = line;
    for separator in [": ", " · ", " — ", " – ", " - ", " ("] {
        name = name.split(separator).next().unwrap_or_default();
    }
    normalize(name)
}

fn distinctive(text: &str) -> bool {
    text.chars().count() >= 4
        && text.chars().any(char::is_alphabetic)
        && !matches!(
            text,
            "icon"
                | "app"
                | "tray"
                | "trayicon"
                | "launcher"
                | "agent"
                | "helper"
                | "server"
                | "update"
                | "updater"
                | "service"
                | "client"
                | "host"
                | "explorer"
                | "application"
                | "windows"
                | "microsoft"
        )
}

fn short_stem(stem: &str) -> &str {
    let mut value = stem;
    for suffix in [
        "x64", "x86", "64", "32", "trayicon", "systray", "tray", "launcher", "helper", "agent",
        "client", "ui",
    ] {
        if let Some(shorter) = value.strip_suffix(suffix)
            && distinctive(shorter)
        {
            value = shorter;
        }
    }
    value
}

fn bounded_prefix(text: &str, prefix: &str) -> bool {
    distinctive(prefix)
        && text
            .strip_prefix(prefix)
            .is_some_and(|s| s.starts_with(' '))
}

fn abbreviation(name: &str) -> Option<String> {
    let mut tokens = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| (3..=6).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_uppercase()));
    let first = tokens.next()?;
    (tokens.next().is_none()
        && !matches!(
            first,
            "CPU"
                | "GPU"
                | "USB"
                | "RAM"
                | "HDD"
                | "SSD"
                | "LAN"
                | "WIFI"
                | "VPN"
                | "FPS"
                | "DNS"
                | "HTTP"
                | "SYSTEM"
        ))
    .then(|| first.to_ascii_lowercase())
}

struct Entry {
    key: Vec<u16>,
    tip: String,
    base: String,
    stem: String,
}
impl Entry {
    fn token(&self) -> Option<u64> {
        let digits = self.key.strip_suffix(&[0])?;
        // Explorer's decimal cache identifier, never the tooltip, PID or path.
        // Reserve zero for the shell's built-in Bluetooth button.
        String::from_utf16(digits)
            .ok()?
            .parse::<u64>()
            .ok()
            .filter(|&id| id != 0)
    }

    fn new(key: Vec<u16>, tip: &str, exe: &str) -> Self {
        let file = exe
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or_default()
            .trim_matches('"')
            .to_lowercase();
        let stem = file.strip_suffix(".exe").unwrap_or_default();
        Self {
            key,
            tip: normalize(tip),
            base: namepart(tip),
            stem: compact(&normalize(stem)),
        }
    }

    fn score(&self, full: &str, base: &str, joined: &str, acronym: Option<&str>) -> u8 {
        if full.is_empty() {
            return 0;
        }
        if full == self.tip {
            return 100;
        }
        if base == self.base && distinctive(&self.base) {
            return 90;
        }
        if bounded_prefix(full, &self.tip) || bounded_prefix(&self.tip, full) {
            return 85;
        }
        if !self.stem.is_empty() && joined == self.stem {
            return 80;
        }
        if !distinctive(&self.stem) {
            return 0;
        }
        if compact(base) == self.stem {
            return 70;
        }
        if full
            .strip_prefix(&self.stem)
            .is_some_and(|s| s.starts_with(' '))
        {
            return 65;
        }
        let short = short_stem(&self.stem);
        if short != self.stem && (joined == short || compact(base) == short) {
            return 60;
        }
        if acronym.is_some_and(|a| self.stem.starts_with(a)) {
            return 40;
        }
        0
    }
}

#[derive(Clone, Default)]
pub(crate) struct Artwork {
    pub icon: Option<Image>,
    pub token: Option<u64>,
}

// Older versions of one app may leave multiple entries. Identical pixels are
// enough to show their artwork, but cannot distinguish two cache identities.
fn matched(
    entries: &[Entry],
    name: &str,
    mut load: impl FnMut(&Entry) -> Option<Image>,
) -> Artwork {
    let full = normalize(name);
    let joined = compact(&full);
    let base = namepart(name);
    let acronym = abbreviation(name);
    let scores = entries
        .iter()
        .map(|entry| entry.score(&full, &base, &joined, acronym.as_deref()))
        .collect::<Vec<_>>();
    let best = scores.iter().copied().max().unwrap_or_default();
    let candidates = scores.iter().filter(|s| **s == best).count();
    if best == 0 || candidates > 24 {
        return Artwork::default();
    }
    let mut result: Option<Image> = None;
    let mut token = None;
    let mut stem = None;
    for (entry, _) in entries.iter().zip(scores).filter(|(_, s)| *s == best) {
        // An abbreviation or a shortened executable stem is only a cosmetic
        // hint. Never use either to persist the identity of an application.
        if candidates == 1 && best >= 65 {
            token = entry.token();
        }
        if best == 40 && stem.is_some_and(|s| s != entry.stem.as_str()) {
            return Artwork::default();
        }
        stem = Some(entry.stem.as_str());
        // Ignore missing or empty snapshots. Different compressed images can
        // represent exactly the same displayed pixels.
        let Some(img) = load(entry) else { continue };
        if let Some(other) = &result
            && (other.w != img.w || other.h != img.h || other.bgra != img.bgra)
        {
            return Artwork::default();
        }
        result = Some(img);
    }
    Artwork {
        icon: result,
        token,
    }
}

fn png_size(png: &[u8]) -> Option<(u32, u32)> {
    if png.get(..16)? != b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR" {
        return None;
    }
    let w = u32::from_be_bytes(png.get(16..20)?.try_into().ok()?);
    let h = u32::from_be_bytes(png.get(20..24)?.try_into().ok()?);
    ((1..=512).contains(&w) && (1..=512).contains(&h)).then_some((w, h))
}

fn decode(factory: &IWICImagingFactory, png: &[u8]) -> Option<Image> {
    let size = png_size(png)?;
    // The local stream, decoder and frame all drop before the PNG buffer.
    // Use the built-in PNG decoder only, without format autodetection.
    unsafe {
        let stream = factory.CreateStream().ok()?;
        stream.InitializeFromMemory(png).ok()?;
        let decoder: IWICBitmapDecoder =
            CoCreateInstance(&CLSID_WICPngDecoder, None, CLSCTX_INPROC_SERVER).ok()?;
        decoder
            .Initialize(&stream, WICDecodeMetadataCacheOnLoad)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height).ok()?;
        if size != (width, height) {
            return None;
        }
        let converted = WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, &frame).ok()?;
        image(&converted, width, height)
    }
}

fn image(source: &IWICBitmapSource, width: u32, height: u32) -> Option<Image> {
    if !(1..=512).contains(&width) || !(1..=512).contains(&height) {
        return None;
    }
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    unsafe {
        source
            .CopyPixels(std::ptr::null(), width * 4, &mut pixels)
            .ok()?
    };
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .any(|p| p[3] > 0)
        .then(|| Image::new(width, height, pixels))
}

fn bluetooth(factory: &IWICImagingFactory) -> Option<Image> {
    // The shell's own Bluetooth button has no app-specific executable. Use only
    // this fixed local Windows icon resource, never the path from the cache.
    unsafe {
        let mut path = [0u16; 512];
        let n = GetSystemDirectoryW(Some(&mut path)) as usize;
        if n == 0 || n >= path.len() {
            return None;
        }
        let file: Vec<u16> = path[..n]
            .iter()
            .copied()
            .chain("\\bthprops.cpl\0".encode_utf16())
            .collect();
        let mut handle = HICON::default();
        let count = ExtractIconExW(PCWSTR(file.as_ptr()), 2, Some(&mut handle), None, 1);
        if handle.is_invalid() {
            return None;
        }
        let bitmap = factory.CreateBitmapFromHICON(handle);
        let _ = DestroyIcon(handle);
        if count != 1 {
            return None;
        }
        let source = WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, &bitmap.ok()?).ok()?;
        let (mut width, mut height) = (0, 0);
        source.GetSize(&mut width, &mut height).ok()?;
        image(&source, width, height)
    }
}

pub(crate) fn icons(names: &[String]) -> Vec<Artwork> {
    if names.is_empty() {
        return vec![];
    }
    let cache = Cache::open();
    let factory: Option<IWICImagingFactory> =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.ok();
    let entries = cache.as_ref().map(Cache::entries).unwrap_or_default();
    names
        .iter()
        .map(|name| {
            if matches!(
                normalize(name).as_str(),
                "устройства bluetooth"
                    | "bluetooth devices"
                    | "bluetooth"
                    | "беспроводные устройства bluetooth"
                    | "устройство bluetooth"
                    | "蓝牙设备"
                    | "藍牙裝置"
            ) {
                let icon = factory.as_ref().and_then(bluetooth).or_else(|| {
                    matched(&entries, name, |entry| {
                        decode(factory.as_ref()?, &cache.as_ref()?.png(entry)?)
                    })
                    .icon
                });
                return Artwork {
                    icon,
                    token: Some(0),
                };
            }
            matched(&entries, name, |entry| {
                decode(factory.as_ref()?, &cache.as_ref()?.png(entry)?)
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(tag: u16, tip: &str, exe: &str) -> Entry {
        Entry::new(vec![tag, 0], tip, exe)
    }
    fn pixel(tag: u8) -> Option<Image> {
        (tag != 0).then(|| Image::new(1, 1, vec![tag, 0, 0, 255]))
    }
    fn chosen(entries: &[Entry], title: &str) -> Option<u8> {
        matched(entries, title, |e| pixel(e.key[0] as u8))
            .icon
            .map(|image| image.bgra[0])
    }
    #[test]
    fn token_requires_one_reliable_cache_record_even_when_pixels_match() {
        let row = |id: u64| {
            Entry::new(
                format!("{id}\0").encode_utf16().collect(),
                "Aurora — синхронизация",
                "aurora.exe",
            )
        };
        let identified = matched(&[row(17)], "Aurora — готово", |_| None);
        assert_eq!(identified.token, Some(17));
        assert_eq!(
            matched(&[row(17)], "Aurora · загрузка 73%", |_| None).token,
            Some(17)
        );
        let ambiguous = matched(&[row(17), row(23)], "Aurora — готово", |_| pixel(9));
        assert!(ambiguous.icon.is_some());
        assert_eq!(ambiguous.token, None);
        let abbreviated = Entry::new("125\0".encode_utf16().collect(), "", "XYZPanel.exe");
        assert_eq!(
            matched(&[abbreviated], "Инструменты XYZ", |_| pixel(1)).token,
            None
        );
    }
    #[test]
    fn exact_tip_has_priority_and_status_can_change() {
        let entries = [
            row(1, "", r"{folder}\Aurora.EXE"),
            row(2, "Aurora — синхронизация", "app.exe"),
            row(3, "Другой инструмент", "next.exe"),
        ];
        assert_eq!(chosen(&entries, "AURORA — синхронизация"), Some(2));
        assert_eq!(chosen(&entries, "Aurora\nвсё готово"), Some(2));
        assert_eq!(chosen(&entries, "Другой инструмент: готов"), Some(3));
        assert_eq!(chosen(&entries, "Unknown"), None);
        assert_eq!(chosen(&entries, ""), None);
    }
    #[test]
    fn duplicates_need_the_same_visible_pixels() {
        let mut entries = vec![
            row(0, "Tool", "tool.exe"),
            row(1, "Tool", "tool.exe"),
            row(1, "Tool", "tool.exe"),
        ];
        assert_eq!(chosen(&entries, "Tool"), Some(1));
        entries.push(row(2, "Tool", "tool.exe"));
        assert_eq!(chosen(&entries, "Tool"), None);
    }
    #[test]
    fn executable_matching_does_not_guess_from_arbitrary_substrings() {
        let mut entries = vec![
            row(1, "", "NorthCloudTray64.exe"),
            row(2, "", "XYZPanel.exe"),
            row(3, "", "USBTools.exe"),
        ];
        assert_eq!(chosen(&entries, "North Cloud"), Some(1));
        assert_eq!(chosen(&entries, "Cloud"), None);
        assert_eq!(chosen(&entries, "USB"), None);
        assert_eq!(chosen(&entries, "Инструменты XYZ"), Some(2));
        entries.push(row(2, "", "XYZService.exe"));
        assert_eq!(chosen(&entries, "Инструменты XYZ"), None);
    }
    #[test]
    fn rejects_invalid_and_oversized_png_before_decoding() {
        let mut data = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x20\0\0\0\x20".to_vec();
        assert_eq!(png_size(&data), Some((32, 32)));
        assert_eq!(png_size(&data[..23]), None);
        data[16] = 1;
        assert_eq!(png_size(&data), None);
        data[16] = 0;
        data[23] = 0;
        assert_eq!(png_size(&data), None);
        data[0] = 0;
        data[23] = 32;
        assert_eq!(png_size(&data), None);
    }
}
