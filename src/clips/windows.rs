//! Windows clipboard adapter. Only explicitly pinned text reaches storage.
//! We never import the system's history or read the clipboard at launch.
use super::model::{MAX_BYTES as TEXT_LIMIT, MAX_PINS as PIN_LIMIT};
use ::windows::{
    Win32::{
        Foundation::{HGLOBAL, HLOCAL, HWND, LocalFree},
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
        System::{
            DataExchange::*,
            Memory::{GlobalLock, GlobalSize, GlobalUnlock},
        },
    },
    core::w,
};
use std::{
    cell::RefCell,
    fs::{self, File},
    io::{Read, Write},
    path::Path,
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
    time::Duration,
};
const MAX_FILE: usize = 3 * 1024 * 1024;
const FILE: &str = "clipboard-pins.dat";
const HEADER: &[u8] = b"Lunokray.clips\x01";
fn valid(items: &[String]) -> bool {
    items.len() <= PIN_LIMIT
        && items
            .iter()
            .all(|t| !t.trim().is_empty() && t.len() <= TEXT_LIMIT && !t.contains('\0'))
}
/// DPAPI in current-user scope. No machine-wide flag and no interactive prompt.
fn protect(input: &[u8], encrypt: bool) -> Result<Vec<u8>, ()> {
    if input.is_empty() || input.len() > MAX_FILE {
        return Err(());
    }
    let src = CRYPT_INTEGER_BLOB {
        cbData: input.len() as u32,
        pbData: input.as_ptr().cast_mut(),
    };
    let mut dst = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if encrypt {
            CryptProtectData(
                &src,
                w!("Lunokray"),
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut dst,
            )
        } else {
            CryptUnprotectData(
                &src,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut dst,
            )
        }
        .map_err(|_| ())?;
        if dst.pbData.is_null() {
            return Err(());
        }
        let result = if dst.cbData == 0 || dst.cbData as usize > MAX_FILE {
            Err(())
        } else {
            let bytes = std::slice::from_raw_parts_mut(dst.pbData, dst.cbData as usize);
            let copy = bytes.to_vec();
            if !encrypt {
                bytes.fill(0)
            }
            Ok(copy)
        };
        let _ = LocalFree(Some(HLOCAL(dst.pbData.cast())));
        result
    }
}
pub(super) fn load(dir: &Path) -> Result<Vec<String>, ()> {
    let path = dir.join(FILE);
    let file = match File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(_) => return Err(()),
    };
    let mut data = Vec::new();
    file.take((MAX_FILE + 1) as u64)
        .read_to_end(&mut data)
        .map_err(|_| ())?;
    if data.len() > MAX_FILE {
        return Err(());
    }
    let mut raw = protect(data.strip_prefix(HEADER).ok_or(())?, false)?;
    let result = serde_json::from_slice::<Vec<String>>(&raw)
        .ok()
        .filter(|v| valid(v))
        .ok_or(());
    raw.fill(0);
    result
}
pub(super) fn save(dir: &Path, pins: &[String]) -> Result<(), ()> {
    if !valid(pins) {
        return Err(());
    }
    let path = dir.join(FILE);
    if pins.is_empty() {
        return match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            _ => Err(()),
        };
    }
    let mut raw = serde_json::to_vec(pins).map_err(|_| ())?;
    let result = protect(&raw, true);
    raw.fill(0);
    let encrypted = result?;
    fs::create_dir_all(dir).map_err(|_| ())?;
    let tmp = dir.join(format!("clipboard-pins-{}.new", std::process::id()));
    let mut f = File::create_new(&tmp).map_err(|_| ())?;
    let wrote = f
        .write_all(HEADER)
        .and_then(|_| f.write_all(&encrypted))
        .and_then(|_| f.sync_all());
    drop(f);
    if wrote.and_then(|_| fs::rename(&tmp, path)).is_err() {
        let _ = fs::remove_file(tmp);
        return Err(());
    }
    Ok(())
}

struct Open;
impl Drop for Open {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}
struct Locked(HGLOBAL);
impl Drop for Locked {
    fn drop(&mut self) {
        unsafe {
            let _ = GlobalUnlock(self.0);
        }
    }
}
fn with_data<T>(fmt: u32, limit: usize, read: impl FnOnce(&[u8]) -> Option<T>) -> Option<T> {
    unsafe {
        let mem = HGLOBAL(GetClipboardData(fmt).ok()?.0);
        let len = GlobalSize(mem);
        if len == 0 || len > limit {
            return None;
        }
        let p = GlobalLock(mem).cast::<u8>();
        if p.is_null() {
            return None;
        }
        let _locked = Locked(mem);
        read(std::slice::from_raw_parts(p, len))
    }
}
fn decode_text(raw: &[u8]) -> Option<String> {
    let mut words = raw
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(u16::from_le_bytes);
    let units: Vec<_> = words.by_ref().take_while(|&w| w != 0).collect();
    if units.len() == raw.len() / 2 || units.len() > TEXT_LIMIT * 2 {
        return None;
    }
    let value = String::from_utf16(&units)
        .ok()?
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    (!value.trim().is_empty() && value.len() <= TEXT_LIMIT).then_some(value)
}
struct Formats {
    skip: [u32; 3],
    history: u32,
}
impl Formats {
    fn register() -> Self {
        unsafe {
            Self {
                skip: [
                    RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")),
                    RegisterClipboardFormatW(w!("Clipboard Viewer Ignore")),
                    RegisterClipboardFormatW(w!("org.nspasteboard.ConcealedType")),
                ],
                history: RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")),
            }
        }
    }
    fn text(&self) -> Option<String> {
        const TEXT: u32 = 13;
        const FILES: u32 = 15;
        let has = |id| unsafe { IsClipboardFormatAvailable(id) }.is_ok();
        if self.history == 0
            || self.skip.iter().any(|&v| v == 0 || has(v))
            || has(FILES)
            || !has(TEXT)
        {
            return None;
        }
        if has(self.history)
            && !with_data(self.history, 256, |p| {
                Some(p.get(..4)? == 1u32.to_le_bytes())
            })
            .unwrap_or(false)
        {
            return None;
        }
        with_data(TEXT, 4 * TEXT_LIMIT + 32, decode_text)
    }
}
fn current() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}
fn capture(formats: &Formats, expected: u32) -> Option<String> {
    for _ in 0..5 {
        if current() != expected {
            return None;
        }
        // No HWND ownership is necessary for a read-only OpenClipboard.
        if unsafe { OpenClipboard(None) }.is_ok() {
            let _guard = Open;
            if current() != expected {
                return None;
            }
            return formats.text();
        }
        thread::sleep(Duration::from_millis(8));
    }
    None
}
// An application is allowed to supply text by delayed rendering. Such a
// provider may be slow. Never wait for it on the panel's input thread.
struct Reader {
    request: SyncSender<u32>,
    done: Receiver<String>,
}
impl Reader {
    fn new() -> Option<Self> {
        let (request, rx) = mpsc::sync_channel(2);
        let (tx, done) = mpsc::sync_channel(4);
        thread::Builder::new()
            .name("clipboard".into())
            .spawn(move || {
                let fmt = Formats::register();
                while let Ok(seq) = rx.recv() {
                    if let Some(value) = capture(&fmt, seq)
                        && tx.send(value).is_err()
                    {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self { request, done })
    }
}
thread_local! {static READER:RefCell<Option<Reader>>=const{RefCell::new(None)};}
pub(super) fn sequence() -> u32 {
    // A pause, resume or clear must discard all pending results.
    READER.with(|r| *r.borrow_mut() = None);
    current()
}
pub(super) fn read_new(_hwnd: HWND, last: &mut u32) -> Option<String> {
    let seq = current();
    READER.with(|r| {
        let mut reader = r.borrow_mut();
        if seq != 0 && seq != *last {
            if reader.is_none() {
                *reader = Reader::new();
            }
            if reader.as_ref()?.request.try_send(seq).is_ok() {
                *last = seq
            }
        }
        reader.as_ref()?.done.try_recv().ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn bytes(text: &str) -> Vec<u8> {
        text.encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect()
    }
    #[test]
    fn unicode_is_not_truncated_and_missing_terminator_is_rejected() {
        assert_eq!(
            decode_text(&bytes("夜\r\nЛуна 🌕")).as_deref(),
            Some("夜\nЛуна 🌕")
        );
        assert_eq!(decode_text(&[65, 0, 66, 0]), None);
        assert!(decode_text(&bytes(&"a".repeat(TEXT_LIMIT + 1))).is_none());
        assert!(decode_text(&bytes(" \t")).is_none());
        assert!(decode_text(&[0x01, 0xd8, 0, 0]).is_none());
    }
    #[test]
    fn only_explicit_pins_roundtrip_and_clear_without_plaintext_files() {
        let dir = std::env::temp_dir().join(format!(
            "lunokray-pin-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let data = vec!["A Lunokray example".to_string(), "Море\n星空".to_string()];
        assert!(load(&dir).unwrap().is_empty());
        save(&dir, &data).unwrap();
        let file = fs::read(dir.join(FILE)).unwrap();
        assert!(!file.windows(data[0].len()).any(|x| x == data[0].as_bytes()));
        assert_eq!(load(&dir).unwrap(), data);
        assert!(save(&dir, &vec!["test".into(); 25]).is_err());
        assert_eq!(load(&dir).unwrap(), data);
        save(&dir, &data[1..]).unwrap();
        assert_eq!(load(&dir).unwrap(), data[1..]);
        save(&dir, &[]).unwrap();
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        fs::remove_dir(&dir).unwrap();
    }
}
