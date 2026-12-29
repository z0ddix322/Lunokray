//! Локальный список роликов на время жизни одного окна. Никаких путей
//! в общей панели. Открытие файла требует отдельного действия пользователя.
use super::{UNAVAILABLE, local_file, supported_video};
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM};

#[derive(Ord, PartialOrd, Eq, PartialEq)]
enum Part {
    Digits(usize, String),
    Text(String),
}
fn natural(name: &str) -> Vec<Part> {
    let mut result = Vec::new();
    let mut rest = name;
    while let Some(first) = rest.as_bytes().first() {
        let digit = first.is_ascii_digit();
        let count = rest
            .as_bytes()
            .iter()
            .take_while(|b| b.is_ascii_digit() == digit)
            .count();
        let (part, tail) = rest.split_at(count);
        if digit {
            // Сравниваем без преобразования в число. Разрядность не ограничена.
            let n = part.trim_start_matches('0');
            result.push(Part::Digits(n.len(), n.to_string()));
        } else {
            result.push(Part::Text(part.to_lowercase()));
        }
        rest = tail;
    }
    result
}
#[derive(Default)]
struct List {
    files: Vec<PathBuf>,
    pos: usize,
}
fn collect(path: &Path) -> Option<List> {
    // Проверяем всю цепочку папок до чтения каталога. Внутри перечисляем
    // только непосредственных соседей. Кандидат ещё раз проверит Playback.
    let current = local_file(path).ok()?;
    let folder = current.parent()?;
    let mut files = Vec::new();
    for entry in fs::read_dir(folder).ok()?.flatten() {
        let file = entry.path();
        if !supported_video(&file) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let excluded = UNAVAILABLE | FILE_ATTRIBUTE_HIDDEN.0 | FILE_ATTRIBUTE_SYSTEM.0;
        if meta.is_file() && meta.len() != 0 && meta.file_attributes() & excluded == 0 {
            files.push(file);
        }
    }
    files.sort_unstable();
    files.sort_by_cached_key(|path| {
        natural(&path.file_name().unwrap_or_default().to_string_lossy())
    });
    let name = current.file_name()?.to_str()?.to_lowercase();
    let pos = files.iter().position(|f| f == &current).or_else(|| {
        let mut matched = files.iter().enumerate().filter(|(_, file)| {
            file.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.to_lowercase() == name)
        });
        let (i, _) = matched.next()?;
        matched.next().is_none().then_some(i)
    })?;
    Some(List { files, pos })
}

#[derive(Default)]
pub(super) struct Episodes {
    list: List,
    pending: Option<Receiver<List>>,
}
impl Episodes {
    pub fn scan(path: &Path) -> Self {
        let (tx, rx) = mpsc::sync_channel(1);
        let path = path.to_path_buf();
        let started = std::thread::Builder::new()
            .name("video-folder".into())
            .spawn(move || {
                let _ = tx.send(collect(&path).unwrap_or_default());
            });
        Self {
            list: List::default(),
            pending: started.ok().map(|_| rx),
        }
    }
    pub fn poll(&mut self) -> bool {
        let Some(rx) = &self.pending else {
            return false;
        };
        match rx.try_recv() {
            Ok(list) => self.list = list,
            Err(TryRecvError::Disconnected) => {}
            Err(TryRecvError::Empty) => return false,
        }
        self.pending = None;
        self.has_neighbors()
    }
    pub fn has_neighbors(&self) -> bool {
        self.list.files.len() > 1
    }
    pub fn target(&self, forward: bool) -> Option<(usize, &Path)> {
        let index = if forward {
            self.list.pos.checked_add(1)?
        } else {
            self.list.pos.checked_sub(1)?
        };
        self.list.files.get(index).map(|p| (index, p.as_path()))
    }
    pub fn commit(&mut self, index: usize) {
        self.list.pos = index;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_series_buttons_never_overlap_seek_or_audio() {
        use super::super::{HWND, Phase, Video};
        let mut v = Video::new(HWND::default(), "Серия 2.mp4".into(), false);
        v.phase = Phase::Playing;
        v.has_audio = true;
        v.duration = 3720.;
        v.can_seek = true;
        v.episodes.list.files = ["1.mp4", "2.mp4", "10.mp4"].map(PathBuf::from).to_vec();
        v.episodes.list.pos = 1;
        for (pip, widths) in [
            (true, &[300., 319., 359., 360., 416., 525., 700.][..]),
            (false, &[520., 525., 568., 680., 944.][..]),
        ] {
            for dpi in [1., 1.25, 1.5, 2.] {
                for &width in widths {
                    v.pip = pip;
                    v.dpi = dpi;
                    v.width = v.px(width);
                    let ui = v.footer();
                    for id in [
                        "seek",
                        "previous-series",
                        "next-series",
                        "back",
                        "play",
                        "next",
                        "mute",
                        "volume",
                        "repeat",
                    ] {
                        assert!(
                            ui.hits.iter().any(|b| b.id == id),
                            "{id} missing at {width}"
                        );
                    }
                    for (n, h) in ui.hits.iter().enumerate() {
                        let a = h.rect;
                        assert!(
                            a.x >= 0.
                                && a.y >= 0.
                                && a.x + a.w <= ui.width
                                && a.y + a.h <= ui.height
                        );
                        for neighbor in ui.hits.iter().skip(n + 1) {
                            let b = neighbor.rect;
                            assert!(
                                a.x + a.w <= b.x
                                    || b.x + b.w <= a.x
                                    || a.y + a.h <= b.y
                                    || b.y + b.h <= a.y,
                                "{} overlaps {} at {width} x {dpi}",
                                h.id,
                                neighbor.id
                            );
                        }
                    }
                }
            }
        }
        v.episodes.list.pos = 0;
        assert!(!v.footer().hits.iter().any(|h| h.id == "previous-series"));
        v.episodes.list.pos = 2;
        assert!(!v.footer().hits.iter().any(|h| h.id == "next-series"));
        v.episodes.list.files.clear();
        assert!(!v.footer().hits.iter().any(|h| h.id.ends_with("-series")));
    }

    // The same ten-second synthetic clip is used in the wallpaper test.
    #[cfg(feature = "review")]
    #[test]
    fn hidden_local_episode_round_trip() {
        use super::super::{HWND, IsWindowVisible, MFP_EVENT_TYPE_ERROR, Phase, localvideo, run};
        use std::time::{Duration, Instant, SystemTime};
        let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/motion.mp4");
        let clip = fs::read(&sample).unwrap();
        assert_eq!(clip.get(4..8), Some(b"ftyp".as_slice()));
        struct Temp(PathBuf);
        impl Drop for Temp {
            fn drop(&mut self) {
                for f in [
                    "Серия 2.mp4",
                    "Серия 10.MP4",
                    "Серия 5.mp4.lnk",
                    "Серия 7.mp4",
                    "nested/Серия 3.mp4",
                ] {
                    let _ = fs::remove_file(self.0.join(f));
                }
                let _ = fs::remove_dir(self.0.join("nested"));
                let _ = fs::remove_dir(&self.0);
            }
        }
        let stamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("Orbita-Series-{}-{stamp}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let temp = Temp(dir);
        let first = temp.0.join("Серия 2.mp4");
        let last = temp.0.join("Серия 10.MP4");
        fs::create_dir(temp.0.join("nested")).unwrap();
        fs::write(&first, &clip).unwrap();
        fs::write(&last, &clip).unwrap();
        fs::write(temp.0.join("nested/Серия 3.mp4"), &clip).unwrap();
        fs::write(temp.0.join("Серия 5.mp4.lnk"), b"not a link").unwrap();
        fs::write(temp.0.join("Серия 7.mp4"), []).unwrap();
        let list = collect(&first).unwrap();
        assert_eq!(list.files, [first.clone(), last.clone()]);
        let mut step = 0;
        let mut before = HWND::default();
        let mut old = 0;
        let start = Instant::now();
        run(&first, true, |v| {
            assert!(!unsafe { IsWindowVisible(v.frame) }.as_bool());
            if start.elapsed() > Duration::from_secs(12) || v.phase == Phase::Failed {
                eprintln!("Stopped at {step} {:?} {:?}", v.phase, v.fault);
                v.command("close");
                return;
            }
            if !v.ready() || !v.episodes.has_neighbors() || v.pending.is_some() {
                return;
            }
            let card = localvideo::current().expect("published video");
            assert!(card.pip && v.pip);
            assert_eq!(card.handle, v.frame.0 as isize);
            if step > 0 {
                assert_eq!(before, v.frame);
            }
            match step {
                0 => {
                    assert_eq!(card.title, "Серия 2.mp4");
                    assert!(!card.can_previous && card.can_next);
                    assert!(!localvideo::episode(card.handle, false));
                    before = v.frame;
                    old = v.player.as_ref().unwrap().generation;
                    assert!(localvideo::seek(card.handle, 0.4));
                    step = 1;
                }
                1 if card.position >= 3.8 => {
                    assert!(localvideo::episode(card.handle, true));
                    step = 2;
                }
                2 if card.title == "Серия 10.MP4" => {
                    assert!(card.can_previous && !card.can_next && card.playing);
                    assert!(!localvideo::episode(card.handle, true));
                    v.on_media(old, MFP_EVENT_TYPE_ERROR, -1);
                    assert!(v.ready());
                    v.key(0x21, false);
                    step = 3;
                }
                3 if card.title == "Серия 2.mp4" => {
                    assert!(localvideo::toggle(card.handle));
                    step = 4;
                }
                4 if !card.playing => {
                    v.key(0x22, false);
                    step = 5;
                }
                5 if card.title == "Серия 10.MP4" => {
                    assert!(!card.playing);
                    fs::write(&first, b"broken clip").unwrap();
                    assert!(localvideo::episode(card.handle, false));
                    step = 6;
                }
                6 if v.notice.is_some() => {
                    assert_eq!(card.title, "Серия 10.MP4");
                    assert!(!card.playing && v.phase == Phase::Paused);
                    fs::write(&first, &clip).unwrap();
                    assert!(localvideo::episode(card.handle, false));
                    step = 7;
                }
                7 if card.title == "Серия 2.mp4" => {
                    assert!(!card.playing);
                    v.command("next");
                    assert!(v.position > 9.);
                    v.command("back");
                    assert!(v.position < 0.1);
                    v.command("next-series");
                    let generation = v.pending.as_ref().unwrap().playback.generation;
                    assert_eq!(v.episode_controls(), [false, false]);
                    v.command("next-series");
                    assert_eq!(generation, v.pending.as_ref().unwrap().playback.generation);
                    step = 8;
                }
                8 if card.title == "Серия 10.MP4" => {
                    v.command("previous-series");
                    step = 9;
                }
                9 if card.title == "Серия 2.mp4" => {
                    v.seek(9.5);
                    v.toggle();
                    step = 10;
                }
                10 if v.phase == Phase::Ended => {
                    assert_eq!(card.title, "Серия 2.mp4");
                    assert!(card.can_next);
                    step = 11;
                    v.command("close");
                }
                _ => {}
            }
        })
        .unwrap();
        assert_eq!(step, 11);
    }

    #[test]
    fn natural_season_numbers_and_long_names() {
        let mut a = ["Сезон 10 серия 2", "сезон 2 серия 11", "Сезон 02 серия 4"];
        a.sort_by_cached_key(|s| natural(s));
        assert_eq!(
            a,
            ["Сезон 02 серия 4", "сезон 2 серия 11", "Сезон 10 серия 2"]
        );
        assert!(natural("S2E003") < natural("S2E10"));
        assert!(natural("9") < natural("99999999999999999999999999999999999999999999999999"));
        assert!(natural("0") < natural("1"));
        assert!(natural("12") == natural("012"));
    }
    #[test]
    fn no_wrap_and_no_network() {
        let mut queue = Episodes::default();
        assert!(queue.target(false).is_none());
        assert!(queue.target(true).is_none());
        queue.list.files = vec![PathBuf::from("a.mp4"), PathBuf::from("b.mp4")];
        assert!(queue.target(false).is_none());
        assert_eq!(queue.target(true).unwrap().1, Path::new("b.mp4"));
        queue.commit(1);
        assert!(queue.target(true).is_none());
        assert_eq!(queue.target(false).unwrap().1, Path::new("a.mp4"));
        assert!(collect(Path::new(r"\\example.invalid\test\a.mp4")).is_none());
        assert!(collect(Path::new(r"..\a.mp4")).is_none());
        assert!(supported_video(Path::new("a.MKV")));
        assert!(!supported_video(Path::new("a.mp4.lnk")));
    }
}
