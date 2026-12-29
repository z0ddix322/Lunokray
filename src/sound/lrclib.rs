//! One explicit, song-specific LRCLIB search. The HTTP boundary receives only
//! the encoded names. Duration is kept locally to disambiguate recordings.
use super::{Track, lrc};
use serde::Deserialize;
use std::{
    ffi::c_void,
    fmt::Write,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows::{
    Win32::Networking::WinHttp::*,
    core::{HSTRING, PCWSTR, w},
};

const MAX_RESPONSE: usize = 2 * 1024 * 1024;
const UNAVAILABLE: &str = "LRCLIB сейчас недоступен";
const NO_MATCH: &str = "Нет текста с подходящим временем";

#[derive(PartialEq)]
pub(super) struct Song {
    artist: String,
    title: String,
    duration: f64,
}

impl Song {
    pub(super) fn for_track(track: &Track, browser: bool) -> Option<Self> {
        if browser
            || track.preview
            || !track.active
            || track.local_handle != 0
            || track.video != Some(false)
            || !track.artist_credit
            || track.source_app.is_empty()
            || !(1.0..=3600.).contains(&track.duration)
        {
            return None;
        }
        // Some browser providers report a video as Music before the PiP scan
        // has found its window. Never offer their tab metadata to LRCLIB.
        let source = track.source_app.to_ascii_lowercase();
        if source == "yandex"
            || [
                "chrome",
                "chromium",
                "msedge",
                "microsoftedge",
                "microsoft.edge",
                "firefox",
                "mozilla",
                "brave",
                "vivaldi",
                "opera",
                "yandexbrowser",
                "youtube",
            ]
            .into_iter()
            .any(|name| source.contains(name))
        {
            return None;
        }
        for field in [&track.title, &track.artist] {
            if field.trim().is_empty()
                || field.chars().count() > 140
                || field.contains("://")
                || field.contains('\\')
                || field.starts_with('/')
                || field.chars().any(|c| {
                    c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
                })
            {
                return None;
            }
        }
        Some(Self {
            artist: track.artist.clone(),
            title: track.title.clone(),
            duration: track.duration,
        })
    }

    fn path(&self) -> String {
        fn encoded(s: &str) -> String {
            let mut out = String::new();
            for byte in s.bytes() {
                if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
                    out.push(char::from(byte));
                } else {
                    let _ = write!(out, "%{byte:02X}");
                }
            }
            out
        }
        format!(
            "/api/search?artist_name={}&track_name={}",
            encoded(&self.artist),
            encoded(&self.title)
        )
    }

    fn select(&self, bytes: &[u8]) -> lrc::Result {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Record {
            artist_name: String,
            track_name: String,
            duration: f64,
            synced_lyrics: Option<String>,
        }
        fn key(value: &str) -> String {
            value
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
        }
        if bytes.len() > MAX_RESPONSE {
            return Err(UNAVAILABLE);
        }
        let mut records: Vec<Record> = serde_json::from_slice(bytes).map_err(|_| UNAVAILABLE)?;
        let artist = key(&self.artist);
        let title = key(&self.title);
        let difference = |r: &Record| (r.duration - self.duration).abs();
        records.retain(|r| {
            r.synced_lyrics.is_some()
                && difference(r) <= 2.
                && key(&r.track_name) == title
                && key(&r.artist_name) == artist
        });
        records.sort_by(|a, b| difference(a).total_cmp(&difference(b)));
        records
            .into_iter()
            .filter_map(|record| record.synced_lyrics)
            .find_map(|text| lrc::parse(&text).ok())
            .ok_or(NO_MATCH)
    }

    pub(super) fn search(self) -> lrc::Result {
        // Unit tests exercise consent and parsing without contacting a service.
        if cfg!(test) {
            return Err(UNAVAILABLE);
        }
        let response = get(&self.path()).ok_or(UNAVAILABLE)?;
        self.select(&response)
    }
}

struct Handle(*mut c_void);
impl Handle {
    fn new(raw: *mut c_void) -> Option<Self> {
        (!raw.is_null()).then_some(Self(raw))
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

fn get(path: &str) -> Option<Vec<u8>> {
    let name = HSTRING::from(concat!(
        "Lunokray/",
        env!("CARGO_PKG_VERSION"),
        " (Windows desktop player)"
    ));
    let path = HSTRING::from(path);
    let deadline = Instant::now() + Duration::from_secs(12);
    unsafe {
        // Synchronous WinHTTP runs solely on the one-shot lyrics worker.
        let session = Handle::new(WinHttpOpen(
            &name,
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 3000, 4000, 4000, 5000).ok()?;
        let site = Handle::new(WinHttpConnect(session.0, w!("lrclib.net"), 443, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            site.0,
            w!("GET"),
            &path,
            PCWSTR::null(),
            PCWSTR::null(),
            null(),
            WINHTTP_FLAG_SECURE | WINHTTP_FLAG_ESCAPE_DISABLE_QUERY,
        ))?;
        let disabled =
            WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION | WINHTTP_DISABLE_REDIRECTS;
        WinHttpSetOption(
            Some(request.0.cast_const()),
            WINHTTP_OPTION_DISABLE_FEATURE,
            Some(&disabled.to_ne_bytes()),
        )
        .ok()?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).ok()?;
        WinHttpReceiveResponse(request.0, null_mut()).ok()?;
        let mut status = 0u32;
        let mut size = size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut status).cast()),
            &mut size,
            null_mut(),
        )
        .ok()?;
        if status != 200 {
            return None;
        }
        let mut data = Vec::new();
        let mut chunk = [0u8; 8192];
        while Instant::now() < deadline {
            let mut n = 0;
            WinHttpReadData(
                request.0,
                chunk.as_mut_ptr().cast(),
                chunk.len() as u32,
                &mut n,
            )
            .ok()?;
            if n == 0 {
                return Some(data);
            }
            if data.len() + n as usize > MAX_RESPONSE {
                return None;
            }
            data.extend_from_slice(chunk.get(..n as usize)?);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn track() -> Track {
        Track {
            active: true,
            source_app: "Player".into(),
            artist: "Город & море".into(),
            title: "Ночь #1".into(),
            video: Some(false),
            artist_credit: true,
            duration: 123.,
            ..Default::default()
        }
    }

    #[test]
    fn search_url_contains_only_explicit_utf8_fields() {
        let song = Song::for_track(&track(), false).unwrap();
        assert_eq!(
            song.path(),
            "/api/search?artist_name=%D0%93%D0%BE%D1%80%D0%BE%D0%B4%20%26%20%D0%BC%D0%BE%D1%80%D0%B5&track_name=%D0%9D%D0%BE%D1%87%D1%8C%20%231"
        );
    }

    #[test]
    fn video_unknown_type_missing_credit_and_preview_are_never_sent() {
        assert!(Song::for_track(&track(), true).is_none());
        for track in [
            Track {
                video: Some(true),
                ..track()
            },
            Track {
                video: None,
                ..track()
            },
            Track {
                artist_credit: false,
                ..track()
            },
            Track {
                preview: true,
                ..track()
            },
            Track {
                local_handle: 1,
                ..track()
            },
            Track {
                source_app: "Chrome".into(),
                ..track()
            },
            Track {
                title: "https://example.invalid".into(),
                ..track()
            },
            Track {
                artist: String::new(),
                ..track()
            },
        ] {
            assert!(Song::for_track(&track, false).is_none());
        }
    }

    #[test]
    fn match_uses_names_and_nearest_duration_without_network() {
        let song = Song::for_track(&track(), false).unwrap();
        let rows = serde_json::json!([
            {"artistName":"Город & море","trackName":"Ночь #1","duration":123,"syncedLyrics":null},
            {"artistName":"Город & море","trackName":"Ночь #1","duration":121,"syncedLyrics":"[00:02]Другая запись"},
            {"artistName":"Город & море","trackName":"Ночь #1","duration":135,"syncedLyrics":"[00:01]Концерт"},
            {"artistName":"Город & море","trackName":"Ночь #2","duration":123,"syncedLyrics":"[00:00]Другая песня"},
            {"artistName":"город & море","trackName":"НОЧЬ #1","duration":123.5,"syncedLyrics":"[00:10]Проверка"}
        ]);
        assert_eq!(
            song.select(&serde_json::to_vec(&rows).unwrap()).unwrap()[0].text,
            "Проверка"
        );
        assert_eq!(song.select(b"[]"), Err(NO_MATCH));
        assert_eq!(song.select(b"{}"), Err(UNAVAILABLE));
    }
}
