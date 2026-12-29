use std::collections::VecDeque;
use std::time::Instant;
use windows::Win32::{
    Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND},
    Graphics::DirectWrite::*,
    System::{DataExchange::*, Memory::*},
};
use windows::core::BOOL;

struct Clipboard;
impl Drop for Clipboard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}
pub fn copy(hwnd: HWND, s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() {
            return false;
        }
        let _guard = Clipboard;
        let data: Vec<_> = s
            .replace("\r\n", "\n")
            .replace('\n', "\r\n")
            .encode_utf16()
            .chain([0])
            .collect();
        let Ok(mem) = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2) else {
            return false;
        };
        let p = GlobalLock(mem).cast::<u16>();
        if p.is_null() {
            let _ = GlobalFree(Some(mem));
            return false;
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
        let _ = GlobalUnlock(mem);
        if EmptyClipboard().is_err() || SetClipboardData(13, Some(HANDLE(mem.0))).is_err() {
            let _ = GlobalFree(Some(mem));
            return false;
        }
        true
    }
}
pub fn paste(hwnd: HWND) -> Option<String> {
    unsafe {
        OpenClipboard(Some(hwnd)).ok()?;
        let _guard = Clipboard;
        let mem = HGLOBAL(GetClipboardData(13).ok()?.0);
        let len = (GlobalSize(mem) / 2).min(1_048_576);
        let p = GlobalLock(mem).cast::<u16>();
        if p.is_null() {
            return None;
        }
        let data = std::slice::from_raw_parts(p, len);
        let end = data.iter().position(|&n| n == 0).unwrap_or(len);
        let s = String::from_utf16_lossy(&data[..end])
            .replace("\r\n", "\n")
            .replace('\r', "\n");
        let _ = GlobalUnlock(mem);
        Some(s)
    }
}
pub fn safe(s: &str, n: usize) -> usize {
    s.floor_char_boundary(n.min(s.len()))
}
fn before(s: &str, n: usize) -> usize {
    safe(s, n.saturating_sub(1))
}
fn after(s: &str, n: usize) -> usize {
    s.ceil_char_boundary((n + 1).min(s.len()))
}
pub fn toggle_check(s: &str, caret: usize) -> (String, usize) {
    let line = s[..safe(s, caret)].rfind('\n').map_or(0, |i| i + 1);
    let tail = &s[line..];
    let (prefix, rest) = if let Some(rest) = tail.strip_prefix("☐ ") {
        ("☑ ", rest)
    } else {
        ("☐ ", tail.strip_prefix("☑ ").unwrap_or(tail))
    };
    (format!("{}{prefix}{rest}", &s[..line]), line + prefix.len())
}
pub fn to_utf16(s: &str, n: usize) -> u32 {
    s[..safe(s, n)].encode_utf16().count() as u32
}
fn to_bytes(s: &str, pos: u32) -> usize {
    let mut n = 0;
    for (i, c) in s.char_indices() {
        if n >= pos {
            return i;
        }
        n += c.len_utf16() as u32;
    }
    s.len()
}
#[derive(Clone)]
pub struct FieldMap {
    pub layout: IDWriteTextLayout,
    pub dx: f32,
    pub dy: f32,
    pub multi: bool,
}
impl FieldMap {
    pub fn hit(&self, s: &str, x: f32, y: f32) -> usize {
        let (mut trailing, mut inside, mut m) =
            (BOOL(0), BOOL(0), DWRITE_HIT_TEST_METRICS::default());
        unsafe {
            let _ = self.layout.HitTestPoint(
                x + self.dx,
                y + self.dy,
                &mut trailing,
                &mut inside,
                &mut m,
            );
        }
        to_bytes(
            s,
            m.textPosition + if trailing.as_bool() { m.length } else { 0 },
        )
    }
}
pub fn position(layout: &IDWriteTextLayout, pos: u32) -> (f32, f32, f32) {
    let (mut x, mut y, mut m) = (0., 0., DWRITE_HIT_TEST_METRICS::default());
    unsafe {
        let _ = layout.HitTestTextPosition(pos, false, &mut x, &mut y, &mut m);
    }
    (x, y, m.height.max(15.))
}
#[derive(Clone, Default)]
struct Undo {
    text: String,
    head: usize,
    base: usize,
}
#[derive(Default)]
pub struct Editor {
    pub focus: String,
    pub head: usize,
    pub base: usize,
    pub sx: f32,
    pub sy: f32,
    // Preserve a manual viewport across caret blinks without stealing search focus.
    pub note_scroll: Option<f32>,
    pub caret: bool,
    pub surrogate: u16,
    history: VecDeque<Undo>,
    redo: VecDeque<Undo>,
    last: Option<Instant>,
}
impl Editor {
    pub fn focus(&mut self, id: &str, value: &str) {
        if self.focus != id {
            *self = Default::default();
        }
        self.focus = id.to_string();
        self.select(value.len(), false);
    }
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    pub fn scroll_note(&mut self, steps: i32) {
        let start = if self.focus == "p:edit" { self.sy } else { 0. };
        self.note_scroll = Some((self.note_scroll.unwrap_or(start) - steps as f32 * 54.).max(0.));
    }
    pub fn select(&mut self, where_: usize, extend: bool) {
        self.note_scroll = None;
        self.head = where_;
        if !extend {
            self.base = where_
        }
        self.caret = true;
        self.last = None;
    }
    pub fn fix(&mut self, s: &str) {
        self.head = safe(s, self.head);
        self.base = safe(s, self.base);
    }
    pub fn ordered(&self) -> (usize, usize) {
        (self.head.min(self.base), self.head.max(self.base))
    }
    fn snapshot(&self, s: &str) -> Undo {
        Undo {
            text: s.to_string(),
            head: self.head,
            base: self.base,
        }
    }
    fn remember(&mut self, s: &str) {
        self.history.push_back(self.snapshot(s));
        if self.history.len() > 32 {
            self.history.pop_front();
        }
    }
    pub fn insert(&mut self, s: &str, part: &str, multi: bool) -> String {
        self.fix(s);
        let (lo, hi) = self.ordered();
        let now = Instant::now();
        if self
            .last
            .is_none_or(|t| now.saturating_duration_since(t).as_millis() > 660)
            || lo != hi
            || part.len() > 4
        {
            self.remember(s);
        }
        self.redo.clear();
        let mut v = part.replace('\0', "");
        if !multi {
            v = v.replace(['\r', '\n', '\t'], " ");
        }
        let max: usize = if multi { 1_048_576 } else { 4096 };
        let n = safe(&v, max.saturating_sub(s.len() - (hi - lo)));
        v.truncate(n);
        let mut result = s.to_string();
        result.replace_range(lo..hi, &v);
        self.select(lo + v.len(), false);
        self.last = Some(now);
        result
    }
    pub fn key(
        &mut self,
        k: u32,
        ctrl: bool,
        shift: bool,
        s: &str,
        field: &FieldMap,
        hwnd: HWND,
    ) -> (bool, Option<String>) {
        self.fix(s);
        let (lo, hi) = self.ordered();
        let p = self.head;
        let mut move_to = None;
        match (ctrl, k) {
            (true, 65) => {
                self.base = 0;
                self.select(s.len(), true);
            }
            (true, 67 | 88) => {
                if lo != hi && copy(hwnd, &s[lo..hi]) && k == 88 {
                    return (true, Some(self.insert(s, "", field.multi)));
                }
            }
            (true, 86) => return (true, paste(hwnd).map(|p| self.insert(s, &p, field.multi))),
            (true, 0x4c) if field.multi && self.focus == "p:edit" => {
                let (new, caret) = toggle_check(s, p);
                self.remember(s);
                self.redo.clear();
                self.select(caret, false);
                return (true, Some(new));
            }
            (true, 90 | 89) => {
                let rev = k == 89 || shift;
                let next = if rev {
                    self.redo.pop_back()
                } else {
                    self.history.pop_back()
                };
                if let Some(record) = next {
                    let cur = self.snapshot(s);
                    if rev {
                        self.history.push_back(cur)
                    } else {
                        self.redo.push_back(cur)
                    }
                    self.select(record.head, true);
                    self.base = record.base;
                    return (true, Some(record.text));
                }
            }
            (_, 8 | 46) => {
                if lo == hi {
                    self.base = if k == 8 { before(s, p) } else { after(s, p) };
                }
                if self.head != self.base {
                    return (true, Some(self.insert(s, "", field.multi)));
                }
            }
            (_, 37) => {
                move_to = Some(if !shift && lo != hi {
                    lo
                } else if ctrl {
                    let trimmed = s[..p].trim_end();
                    trimmed
                        .rfind(char::is_whitespace)
                        .map(|n| after(trimmed, n))
                        .unwrap_or(0)
                } else {
                    before(s, p)
                })
            }
            (_, 39) => {
                move_to = Some(if !shift && lo != hi {
                    hi
                } else if ctrl {
                    let end = s[p..]
                        .find(char::is_whitespace)
                        .map(|n| n + p)
                        .unwrap_or(s.len());
                    s.len() - s[end..].trim_start().len()
                } else {
                    after(s, p)
                })
            }
            (_, 36) => {
                move_to = Some(if ctrl {
                    0
                } else {
                    s[..p].rfind('\n').map(|v| v + 1).unwrap_or(0)
                })
            }
            (_, 35) => {
                move_to = Some(if ctrl {
                    s.len()
                } else {
                    s[p..].find('\n').map(|v| v + p).unwrap_or(s.len())
                })
            }
            (false, 38 | 40) if field.multi => {
                let (x, y, h) = position(&field.layout, to_utf16(s, p));
                move_to = Some(field.hit(
                    s,
                    x - field.dx,
                    y - field.dy + if k == 38 { -0.45 * h } else { 1.5 * h },
                ));
            }
            (false, 13) if field.multi => return (true, Some(self.insert(s, "\n", true))),
            _ => return (false, None),
        }
        if let Some(v) = move_to {
            self.select(v, shift);
        }
        (true, None)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn russian_and_surrogates() {
        let s = "Проверка 🚀 шрифта";
        for (i, _) in s.char_indices() {
            assert_eq!(i, to_bytes(s, to_utf16(s, i)));
        }
        let mut ed = Editor::default();
        ed.select(s.find('🚀').unwrap(), false);
        ed.select(after(s, ed.head), true);
        assert_eq!(ed.insert(s, "текста", false), "Проверка текста шрифта");
    }
}
