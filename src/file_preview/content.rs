//! Reading is bounded and confined to the reader thread. Previewing a
//! shortcut, archive or executable never resolves it or invokes an action.
use super::picture;
use crate::ui::Image;
use std::{
    fs::{self, File, Metadata, OpenOptions},
    io::Read,
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, Prefix},
};
use windows::{
    Win32::{
        Globalization::{CP_ACP, MB_ERR_INVALID_CHARS, MultiByteToWideChar},
        Storage::FileSystem::{
            FILE_ATTRIBUTE_DEVICE, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_OFFLINE,
            FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN,
            FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SYSTEM, FILE_FLAG_OPEN_NO_RECALL,
            FILE_FLAG_OPEN_REPARSE_POINT, GetDriveTypeW, GetFileAttributesW,
            INVALID_FILE_ATTRIBUTES,
        },
        UI::Shell::IShellItem,
    },
    core::HSTRING,
};

pub(super) struct Card {
    pub name: String,
    pub ext: String,
    pub bytes: Option<u64>,
    pub changed: Option<String>,
    pub body: Body,
}

pub(super) struct Entry {
    pub name: String,
    pub folder: bool,
    pub size: u64,
}

pub(super) enum Body {
    Folder(Vec<Entry>, bool),
    Text(Vec<String>, bool),
    Image(Image, u32, u32),
    Thumbnail(Image),
    Details,
    Unavailable,
    NonLocal,
}

const BAD_ATTRIBUTES: u32 = FILE_ATTRIBUTE_REPARSE_POINT.0
    | FILE_ATTRIBUTE_DEVICE.0
    | FILE_ATTRIBUTE_OFFLINE.0
    | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0
    | FILE_ATTRIBUTE_RECALL_ON_OPEN.0;
const FOLDER_LIMIT: usize = 512;
const TEXT_LIMIT: usize = 128 * 1024;
const LINE_LIMIT: usize = 2048;
const IMAGE_LIMIT: u64 = 24 * 1024 * 1024;

fn plain(name: &str) -> bool {
    if name.is_empty() || name.ends_with(['.', ' ']) || name.contains([':', '\0']) {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    !(matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ((stem.starts_with("COM") || stem.starts_with("LPT"))
        && stem.chars().count() == 4
        && stem.ends_with([
            '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', '¹', '²', '³',
        ])))
}

fn drive(path: &Path) -> Option<char> {
    let mut parts = path.components();
    let Component::Prefix(prefix) = parts.next()? else {
        return None;
    };
    let letter = match prefix.kind() {
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) if letter.is_ascii_alphabetic() => {
            letter
        }
        _ => return None,
    };
    if !matches!(parts.next(), Some(Component::RootDir)) {
        return None;
    }
    parts
        .all(|part| matches!(part,Component::Normal(name) if plain(&name.to_string_lossy())))
        .then_some(letter as char)
}

fn inspect(path: &Path) -> Result<Metadata, Body> {
    let disk = drive(path).ok_or(Body::NonLocal)?;
    let root = HSTRING::from(format!("{disk}:\\"));
    if !matches!(unsafe { GetDriveTypeW(&root) }, 2 | 3 | 6) {
        return Err(Body::NonLocal);
    }
    // Check parents from the root down before touching any child, so a
    // junction can't silently turn a normal-looking path into a network read.
    let parents = path.ancestors().take(129).collect::<Vec<_>>();
    if parents.len() > 128 {
        return Err(Body::NonLocal);
    }
    for component in parents.into_iter().rev() {
        let flags = unsafe { GetFileAttributesW(&HSTRING::from(component.as_os_str())) };
        if flags == INVALID_FILE_ATTRIBUTES {
            return Err(Body::Unavailable);
        }
        if flags & BAD_ATTRIBUTES != 0 {
            return Err(Body::NonLocal);
        }
    }
    let metadata = fs::symlink_metadata(path).map_err(|_| Body::Unavailable)?;
    if metadata.file_attributes() & BAD_ATTRIBUTES != 0 {
        return Err(Body::NonLocal);
    }
    Ok(metadata)
}

fn file(path: &Path) -> Option<File> {
    let source = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_NO_RECALL.0 | FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)
        .ok()?;
    let info = source.metadata().ok()?;
    (info.is_file() && info.file_attributes() & BAD_ATTRIBUTES == 0).then_some(source)
}

pub(super) fn clean_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(*c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
        .take(260)
        .collect()
}

fn directory(path: &Path) -> Body {
    let Ok(items) = fs::read_dir(path) else {
        return Body::Unavailable;
    };
    let mut rows = Vec::new();
    let mut clipped = false;
    for (index, entry) in items.enumerate() {
        if index >= FOLDER_LIMIT {
            clipped = true;
            break;
        }
        let Ok(item) = entry else {
            clipped = true;
            continue;
        };
        // Windows provides these attributes with the directory listing.
        let Ok(meta) = item.metadata() else {
            continue;
        };
        if meta.file_attributes() & (FILE_ATTRIBUTE_HIDDEN.0 | FILE_ATTRIBUTE_SYSTEM.0) != 0 {
            continue;
        }
        rows.push(Entry {
            name: clean_name(&item.path()),
            folder: meta.is_dir(),
            size: meta.len(),
        });
    }
    rows.sort_by_cached_key(|e| (!e.folder, e.name.to_lowercase()));
    Body::Folder(rows, clipped)
}

fn text_content(ext: &str, name: &str) -> bool {
    matches!(
        ext,
        "txt"
            | "md"
            | "markdown"
            | "rst"
            | "log"
            | "csv"
            | "tsv"
            | "toml"
            | "json"
            | "jsonl"
            | "yaml"
            | "yml"
            | "xml"
            | "svg"
            | "html"
            | "htm"
            | "css"
            | "js"
            | "ts"
            | "jsx"
            | "tsx"
            | "vue"
            | "rs"
            | "sql"
            | "go"
            | "c"
            | "cc"
            | "cpp"
            | "h"
            | "hpp"
            | "cs"
            | "java"
            | "ini"
            | "cfg"
            | "conf"
            | "py"
            | "sh"
            | "ps1"
            | "bat"
            | "lua"
            | "php"
            | "rb"
            | "srt"
            | "vtt"
            | "lrc"
            | "tex"
    ) || matches!(
        name.to_ascii_lowercase().as_str(),
        "readme" | "license" | "makefile" | "dockerfile" | ".gitignore"
    )
}

fn decode(data: &[u8], truncated: bool) -> Option<String> {
    let s = if data.starts_with(&[0xff, 0xfe]) || data.starts_with(&[0xfe, 0xff]) {
        let is_le = data[0] == 0xff;
        let mut words = data[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| {
                if is_le {
                    u16::from_le_bytes([p[0], p[1]])
                } else {
                    u16::from_be_bytes([p[0], p[1]])
                }
            })
            .collect::<Vec<_>>();
        if truncated && words.last().is_some_and(|c| (0xd800..=0xdbff).contains(c)) {
            words.pop();
        }
        String::from_utf16(&words).ok()?
    } else {
        let raw = data.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(data);
        if raw.contains(&0) {
            return None;
        }
        match std::str::from_utf8(raw) {
            Ok(text) => text.to_owned(),
            Err(err) if truncated && err.error_len().is_none() => {
                std::str::from_utf8(&raw[..err.valid_up_to()])
                    .ok()?
                    .to_owned()
            }
            Err(_) => {
                let mut out = vec![0u16; raw.len()];
                let len = unsafe {
                    MultiByteToWideChar(CP_ACP, MB_ERR_INVALID_CHARS, raw, Some(&mut out))
                };
                if len <= 0 {
                    return None;
                }
                String::from_utf16(&out[..len as usize]).ok()?
            }
        }
    };
    (!s.chars()
        .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t')))
    .then_some(s)
}

// Soft-wrap very long lines before they reach DirectWrite. Limit line count
// as well as bytes: a file containing only line breaks remains inexpensive.
fn text_rows(data: &str, mut clipped: bool) -> Body {
    let mut rows = Vec::new();
    let mut line = String::new();
    let mut width = 0;
    for ch in data.chars() {
        if rows.len() == LINE_LIMIT {
            clipped = true;
            break;
        }
        if ch == '\r' {
            continue;
        }
        let cell = if ch == '\t' {
            4
        } else if ch as u32 >= 0x2e80 {
            2
        } else {
            1
        };
        if ch == '\n' || width + cell > 72 {
            rows.push(std::mem::take(&mut line));
            width = 0;
            if ch == '\n' {
                continue;
            }
            if rows.len() == LINE_LIMIT {
                clipped = true;
                break;
            }
        }
        if ch == '\t' {
            line.push_str("    ");
        } else {
            line.push(ch);
        }
        width += cell;
    }
    if !line.is_empty() {
        rows.push(line);
    }
    Body::Text(rows, clipped)
}

fn contents(path: &Path, ext: &str, name: &str, len: u64, item: &IShellItem) -> Option<Body> {
    if text_content(ext, name) {
        let mut data = Vec::new();
        file(path)?
            .take((TEXT_LIMIT + 1) as u64)
            .read_to_end(&mut data)
            .ok()?;
        let clipped = data.len() > TEXT_LIMIT;
        data.truncate(TEXT_LIMIT);
        let text = decode(&data, clipped)?;
        return Some(text_rows(&text, clipped));
    }
    if len <= IMAGE_LIMIT && picture::supported(ext) {
        let mut bytes = Vec::new();
        file(path)?
            .take(IMAGE_LIMIT + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() as u64 <= IMAGE_LIMIT
            && let Some(image) = picture::decode(ext, &bytes)
        {
            return Some(image);
        }
    }
    if picture::supported(ext)
        || matches!(
            ext,
            "pdf"
                | "doc"
                | "docx"
                | "ppt"
                | "pptx"
                | "xls"
                | "xlsx"
                | "odt"
                | "ods"
                | "odp"
                | "mp4"
                | "avi"
                | "mov"
                | "mkv"
        )
    {
        return picture::cached(item).map(Body::Thumbnail);
    }
    None
}

pub(super) fn read(path: &Path, item: &IShellItem) -> Card {
    let name = clean_name(path);
    let ext = path
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or_default()
        .chars()
        .take(16)
        .collect::<String>()
        .to_ascii_lowercase();
    let mut card = Card {
        name,
        ext,
        bytes: None,
        changed: None,
        body: Body::Unavailable,
    };
    match inspect(path) {
        Err(reason) => card.body = reason,
        Ok(info) => {
            card.changed = info.modified().ok().map(|time| {
                let date: chrono::DateTime<chrono::Local> = time.into();
                date.format("%d.%m.%Y   %H:%M").to_string()
            });
            if info.is_dir() {
                card.body = directory(path);
            } else if info.is_file() {
                card.bytes = Some(info.len());
                card.body = contents(path, &card.ext, &card.name, info.len(), item)
                    .unwrap_or(Body::Details);
            }
        }
    }
    card
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_drive_paths_and_ordinary_names() {
        for value in [
            r"\\server\share\x.txt",
            r"\\?\UNC\server\share\a.txt",
            r"\\.\pipe\demo",
            r"C:relative",
            r"C:\a\..\b",
            r"C:\a.txt:stream",
            r"C:\NUL.txt",
            r"C:\COM1",
            r"C:\a. ",
        ] {
            assert_eq!(drive(Path::new(value)), None, "{value}");
        }
        assert_eq!(drive(Path::new(r"D:\文档\Файл.txt")), Some('D'));
        assert!(drive(Path::new(r"\\?\C:\folder\notes.txt")).is_some());
        assert_ne!(BAD_ATTRIBUTES & FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0, 0);
        assert_ne!(BAD_ATTRIBUTES & FILE_ATTRIBUTE_REPARSE_POINT.0, 0);
    }
    #[test]
    fn unicode_native_text_and_binary_rejection() {
        assert_eq!(
            decode(b"\xef\xbb\xbfHello", false).as_deref(),
            Some("Hello")
        );
        assert_eq!(
            decode(&[0xff, 0xfe, 0x2f, 0x04], false).as_deref(),
            Some("Я")
        );
        assert_eq!(
            decode(&[0xfe, 0xff, 0x4e, 0x2d], false).as_deref(),
            Some("中")
        );
        assert_eq!(decode(&[b'a', 0xe8, 0xaf], true).as_deref(), Some("a"));
        assert!(decode(b"MZ\0\0", false).is_none());
        assert!(!text_content("lnk", "go.lnk"));
    }
    #[test]
    fn wraps_without_splitting_unicode_and_caps_line_count() {
        let text = "中".repeat(90);
        let Body::Text(rows, false) = text_rows(&text, false) else {
            panic!()
        };
        assert_eq!(rows.concat(), text);
        let Body::Text(rows, true) = text_rows(&"\n".repeat(100_000), false) else {
            panic!()
        };
        assert_eq!(rows.len(), LINE_LIMIT);
    }
}
