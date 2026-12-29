//! Synchronized LRC lines. Keep timestamps in integer milliseconds so seeking
//! or pausing at a boundary always selects the same line.
use std::{fs::File, io::Read, path::Path};
use windows::{
    Win32::{
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree, CoUninitialize,
        },
        UI::Shell::{
            Common::COMDLG_FILTERSPEC, FOS_DONTADDTORECENT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM,
            FOS_PATHMUSTEXIST, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH,
        },
    },
    core::w,
};

const MAX_BYTES: usize = 256 * 1024;
const MAX_CUES: usize = 4096;
const MAX_LINE: usize = 240;

#[derive(Debug, PartialEq)]
pub(super) struct Cue {
    pub at: i64,
    pub text: String,
}
pub(super) type Result = std::result::Result<Vec<Cue>, &'static str>;

fn stamp(s: &str) -> Option<i64> {
    let (minutes, seconds) = s.split_once(':')?;
    let (seconds, fraction) = match seconds.split_once('.') {
        Some((_, "")) => return None,
        Some(pair) => pair,
        None => (seconds, ""),
    };
    let digits = |v: &str| v.bytes().all(|b| b.is_ascii_digit());
    if !(1..=4).contains(&minutes.len())
        || seconds.len() != 2
        || fraction.len() > 3
        || !digits(minutes)
        || !digits(seconds)
        || !digits(fraction)
    {
        return None;
    }
    let seconds: i64 = seconds.parse().ok()?;
    if seconds >= 60 {
        return None;
    }
    let ms = fraction.parse::<i64>().unwrap_or_default() * [0, 100, 10, 1][fraction.len()];
    Some(minutes.parse::<i64>().ok()? * 60_000 + seconds * 1000 + ms)
}

fn line_text(s: &str) -> String {
    // Drop enhanced-LRC word markers but preserve literal angle brackets.
    let mut chars = s.chars();
    let mut text = String::new();
    let mut count = 0;
    while let Some(c) = chars.next() {
        if c == '<' {
            let tail = chars.as_str();
            if let Some(end) = tail.bytes().take(13).position(|b| b == b'>')
                && stamp(&tail[..end]).is_some()
            {
                chars = tail[end + 1..].chars();
                continue;
            }
        }
        if !c.is_control() && !matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}') {
            text.push(c);
            count += 1;
            if count == MAX_LINE {
                break;
            }
        }
    }
    text.trim().to_owned()
}

pub(super) fn parse(text: &str) -> Result {
    if text.len() > MAX_BYTES {
        return Err("Слишком большой текст");
    }
    let mut offset = 0;
    let mut cues = Vec::new();
    let mut times = Vec::new();
    for row in text.trim_start_matches('\u{feff}').lines() {
        let mut rest = row.trim();
        times.clear();
        while let Some((tag, tail)) = rest.strip_prefix('[').and_then(|v| v.split_once(']')) {
            if let Some(time) = stamp(tag) {
                if cues.len() + times.len() >= MAX_CUES {
                    return Err("Слишком много строк");
                }
                times.push(time);
            } else if let Some((name, value)) = tag.split_once(':')
                && name.eq_ignore_ascii_case("offset")
            {
                if let Ok(value) = value.trim().parse::<i64>()
                    && (-600_000..=600_000).contains(&value)
                {
                    offset = value;
                }
            } else {
                break;
            }
            rest = tail.trim_start();
        }
        if times.is_empty() {
            continue;
        }
        let text = line_text(rest);
        for &at in &times {
            cues.push(Cue {
                at,
                text: text.clone(),
            });
        }
    }
    if !cues.iter().any(|cue| !cue.text.is_empty()) {
        return Err("Нет строк с отметками времени");
    }
    // A positive LRC offset advances the displayed lyrics.
    for cue in &mut cues {
        cue.at -= offset;
    }
    cues.sort_by_key(|cue| cue.at);
    cues.dedup_by(|later, first| {
        if later.at != first.at {
            return false;
        }
        if first.text.is_empty() {
            first.text = std::mem::take(&mut later.text);
        }
        true
    });
    Ok(cues)
}

pub(super) fn next_line(cues: &[Cue], seconds: f64) -> usize {
    let at = (seconds * 1000.).round() as i64;
    cues.partition_point(|cue| cue.at <= at)
}

fn decode(data: &[u8]) -> Result {
    if data.len() > MAX_BYTES {
        return Err("Файл больше 256 КБ");
    }
    let invalid = "Сохраните файл в UTF-8";
    if data.starts_with(&[0xff, 0xfe]) || data.starts_with(&[0xfe, 0xff]) {
        let (pairs, extra) = data[2..].as_chunks::<2>();
        if !extra.is_empty() {
            return Err(invalid);
        }
        let read = if data[0] == 0xff {
            u16::from_le_bytes
        } else {
            u16::from_be_bytes
        };
        let units: Vec<_> = pairs.iter().copied().map(read).collect();
        return parse(&String::from_utf16(&units).map_err(|_| invalid)?);
    }
    parse(std::str::from_utf8(data).map_err(|_| invalid)?)
}

fn read_file(path: &Path) -> Result {
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("lrc"))
    {
        return Err("Выберите файл .lrc");
    }
    let mut data = Vec::new();
    File::open(path)
        .and_then(|file| file.take(MAX_BYTES as u64 + 1).read_to_end(&mut data))
        .map_err(|_| "Не удалось открыть файл")?;
    decode(&data)
}

fn choose() -> Option<String> {
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        dialog
            .SetTitle(crate::i18n::pick(
                w!("Открыть текст песни"),
                w!("Open lyrics"),
                w!("打开歌词"),
            ))
            .ok()?;
        dialog
            .SetFileTypes(&[COMDLG_FILTERSPEC {
                pszName: crate::i18n::pick(
                    w!("Текст с отметками времени"),
                    w!("Synced lyrics"),
                    w!("同步歌词"),
                ),
                pszSpec: w!("*.lrc"),
            }])
            .ok()?;
        dialog
            .SetOptions(
                FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST | FOS_FORCEFILESYSTEM | FOS_DONTADDTORECENT,
            )
            .ok()?;
        dialog.Show(None).ok()?;
        let path = dialog
            .GetResults()
            .ok()?
            .GetItemAt(0)
            .ok()?
            .GetDisplayName(SIGDN_FILESYSPATH)
            .ok()?;
        let value = path.to_string().ok();
        CoTaskMemFree(Some(path.0.cast()));
        value
    }
}

pub(super) fn pick() -> Option<Result> {
    if cfg!(test) {
        return None;
    }
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            return Some(Err("Не удалось открыть диалог"));
        }
    }
    let path = choose();
    unsafe {
        CoUninitialize();
    }
    path.map(|path| read_file(Path::new(&path)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_repeated_choruses_seeks_and_silent_gaps() {
        let cues = parse("\u{feff}[ar:Тест]\r\n[00:04][00:09.2]Припев\n[00:00.010]Старт\n[00:05.25]\n[00:04]\n[offset:+250]").unwrap();
        assert_eq!(cues.len(), 4);
        assert_eq!(cues[0].at, -240);
        assert_eq!(cues[1].text, "Припев");
        assert_eq!(cues[2].text, "");
        assert_eq!(next_line(&cues, 8.95), 4);
        assert_eq!(next_line(&cues, 3.749), 1);
        assert_eq!(next_line(&cues, 3.75), 2);
        assert_eq!(next_line(&cues, 5.), 3);
    }

    #[test]
    fn enhanced_tags_and_encodings() {
        let utf8 = "[offset:-1000]\n[0:01.20]<00:01.200>За <00:01.560>окном <3";
        let expected = vec![Cue {
            at: 2200,
            text: "За окном <3".into(),
        }];
        assert_eq!(decode(utf8.as_bytes()).unwrap(), expected);
        let le: Vec<_> = "\u{feff}"
            .encode_utf16()
            .chain(utf8.encode_utf16())
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(decode(&le).unwrap(), expected);
        let be: Vec<_> = "\u{feff}"
            .encode_utf16()
            .chain(utf8.encode_utf16())
            .flat_map(u16::to_be_bytes)
            .collect();
        assert_eq!(decode(&be).unwrap(), expected);
        assert!(decode(&be[..be.len() - 1]).is_err());
    }

    #[test]
    fn malformed_or_oversized_input_is_bounded() {
        assert!(parse("[00:60]Текст\n[00:02.1234]Текст\n[00:00]\n[al:Текст]").is_err());
        assert!(parse(&("[00:01]".repeat(MAX_CUES + 1) + "Текст")).is_err());
        assert!(parse(&"X".repeat(MAX_BYTES + 1)).is_err());
        assert!(decode(&[0xff, 0x11]).is_err());
        assert_eq!(next_line(&parse("[00:02]Тест").unwrap(), 1.), 0);
    }
}
