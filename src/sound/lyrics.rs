//! Lyrics live only for the current song, in memory. Rendering never starts a
//! lookup, touches a file, activates a window or changes keyboard focus.
use super::{Track, lrc, lrclib::Song};
use crate::ui::{GREY, INK, Ui, WHITE};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

const DEMO: &str = "[01:22.0]Светофоры гаснут вдали
[01:27.6]За рекой просыпается город
[01:32.0]Мы едем навстречу рассвету
[01:36.4]В окнах дрожат огоньки
[01:41.2]И становится ближе утро";

#[derive(Default)]
pub(super) struct Panel {
    generation: u64,
    allowed: bool,
    visible: bool,
    choosing: bool,
    offer: Option<Song>,
    pending: Option<Receiver<Option<lrc::Result>>>,
    loading_online: bool,
    error: Option<&'static str>,
    source: &'static str,
    lines: Vec<lrc::Cue>,
}

impl Panel {
    pub(super) fn reset(&mut self) {
        // Dropping the receiver invalidates a delayed reply, even for A → B → A.
        *self = Self {
            generation: self.generation.wrapping_add(1),
            ..Self::default()
        };
    }

    pub(super) fn demo(&mut self, visible: bool) {
        self.visible = visible;
        self.source = "Демо";
        let demo = crate::i18n::pick(
            DEMO,
            "[01:22.0]Traffic lights fade in the distance\n[01:27.6]The city wakes across the river\n[01:32.0]We drive toward the dawn\n[01:36.4]Lights flicker in the windows\n[01:41.2]Morning draws near",
            "[01:22.0]远处的红绿灯渐渐熄灭\n[01:27.6]河对岸的城市醒来\n[01:32.0]我们驶向黎明\n[01:36.4]窗前的灯火轻轻摇曳\n[01:41.2]清晨渐渐临近",
        );
        self.lines = lrc::parse(demo).unwrap_or_default();
    }

    pub(super) fn choosing_file(&self) -> bool {
        self.pending.is_some() && !self.loading_online
    }

    fn visible(&self) -> bool {
        self.visible && self.allowed
    }

    pub(super) fn button(&self, ui: &mut Ui) {
        let ink = if !self.allowed {
            0x59ffffff
        } else if self.visible() {
            ui.accent
        } else {
            WHITE
        };
        if self.allowed {
            ui.button(
                "m:lyrics",
                103.,
                444.,
                46.,
                44.,
                11.,
                if self.visible() {
                    "Скрыть текст"
                } else {
                    "Текст песни"
                },
            );
        }
        // Quote bubble, independent of the installed symbol font.
        ui.arc(126., 465.5, 7.5, 147., 316., 1.55, ink);
        ui.line(119.7, 469.6, 118.8, 473.5, 1.55, ink);
        ui.line(118.8, 473.5, 124.3, 472.8, 1.55, ink);
        for x in [122.9, 127.] {
            ui.rect(x, 463.3, 2.5, 2.6, 1., ink);
            ui.line(x + 1.8, 465., x + 0.9, 467.1, 1.35, ink);
        }
    }

    fn id(&self, action: &str) -> String {
        format!("m:lyrics:{}:{action}", self.generation)
    }

    fn start(&mut self, song: Option<Song>) {
        self.offer = None;
        self.error = None;
        self.loading_online = song.is_some();
        let (tx, rx) = mpsc::channel();
        if thread::Builder::new()
            .name("lyrics".into())
            .spawn(move || {
                let result = match song {
                    Some(song) => Some(song.search()),
                    None => lrc::pick(),
                };
                let _ = tx.send(result);
            })
            .is_ok()
        {
            self.pending = Some(rx);
        } else {
            self.error = Some("Не удалось загрузить текст");
        }
    }

    pub(super) fn poll(&mut self, message: &mut Option<String>) -> bool {
        let Some(rx) = &self.pending else {
            return false;
        };
        let result = match rx.try_recv() {
            Ok(data) => data,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Some(Err("Не удалось загрузить текст")),
        };
        self.pending = None;
        self.generation = self.generation.wrapping_add(1);
        match result {
            Some(Ok(lines)) => {
                self.lines = lines;
                self.choosing = false;
                self.source = if self.loading_online {
                    "LRCLIB"
                } else {
                    "Файл LRC"
                };
                // The native file dialog may have dismissed the player. Leave
                // foreground ownership alone instead of forcing the card open.
                if !self.loading_online {
                    *message = Some("Текст загружен в плеер".into());
                }
            }
            Some(Err(error)) => {
                self.error = Some(error);
                if !self.loading_online {
                    *message = Some(error.into());
                }
            }
            None => self.choosing = self.lines.is_empty(),
        }
        true
    }

    pub(super) fn click(&mut self, id: &str, track: &Track) -> Option<f64> {
        if !self.allowed {
            return None;
        }
        if id == "m:lyrics" {
            self.visible = !self.visible;
            self.choosing = self.lines.is_empty();
            self.offer = None;
            self.generation = self.generation.wrapping_add(1);
            return None;
        }
        if !self.visible || self.pending.is_some() || track.preview {
            return None;
        }
        let action = id.strip_prefix(&self.id(""))?;
        match action {
            "choose" if !self.choosing => {
                self.choosing = true;
                self.error = None;
            }
            "back" if !self.lines.is_empty() => {
                self.choosing = false;
                self.offer = None;
            }
            "file" if self.choosing => self.start(None),
            "lrclib" if self.choosing => {
                // An offer exists only after the disclosure was rendered.
                // Recheck identity at click time before releasing any metadata.
                let offered = self.offer.take()?;
                if Song::for_track(track, false).as_ref() == Some(&offered) {
                    self.start(Some(offered));
                }
            }
            _ if !self.choosing && track.can_seek && track.duration > 0. => {
                let index = action.strip_prefix("line:")?.parse::<usize>().ok()?;
                return Some(
                    (self.lines.get(index)?.at as f64 / (1000. * track.duration)).clamp(0., 1.),
                );
            }
            _ => {}
        }
        None
    }

    pub(super) fn draw(&mut self, ui: &mut Ui, track: &Track, browser: bool, elapsed: f64) {
        self.allowed = track.active
            && !browser
            && track.local_handle == 0
            && track.video != Some(true)
            && track.duration > 0.;
        self.offer = None;
        if !self.visible() {
            return;
        }
        ui.rect(0., 38., 348., 195., 20., 0xdd101016);
        if self.pending.is_some() {
            let text = if self.loading_online {
                "Ищем текст в LRCLIB…"
            } else {
                "Выберите файл .lrc"
            };
            ui.center(10., 111., 328., 48., text, 16., WHITE, 600);
        } else if self.choosing || self.lines.is_empty() {
            self.offer = Song::for_track(track, browser);
            self.draw_choices(ui);
        } else {
            self.draw_lines(ui, track, elapsed);
        }
    }

    fn draw_choices(&self, ui: &mut Ui) {
        ui.center(55., 44., 238., 28., "Текст песни", 16., WHITE, 600);
        if !self.lines.is_empty() {
            ui.button(&self.id("back"), 8., 43., 35., 30., 12., "Назад к тексту");
            ui.icon(8., 43., 35., 30., "\u{e76b}", 13., WHITE);
        }
        let online = self.offer.is_some();
        let top = if online { 78. } else { 103. };
        ui.rect(
            51.,
            top,
            246.,
            34.,
            12.,
            if online { 0x20ffffff } else { ui.accent },
        );
        ui.button(
            &self.id("file"),
            51.,
            top,
            246.,
            34.,
            12.,
            "Выбрать локальный файл с отметками времени",
        );
        ui.center(
            51.,
            top,
            246.,
            34.,
            "Открыть файл .lrc",
            13.5,
            if online { WHITE } else { INK },
            600,
        );
        if online {
            ui.center(
                8.,
                119.,
                332.,
                18.,
                "На lrclib.net будут отправлены",
                12.5,
                0xffe6e5ec,
                400,
            );
            ui.center(
                8.,
                137.,
                332.,
                18.,
                "исполнитель и название этой песни.",
                12.5,
                0xffe6e5ec,
                400,
            );
            ui.rect(51., 163., 246., 34., 12., ui.accent);
            ui.button(
                &self.id("lrclib"),
                51.,
                163.,
                246.,
                34.,
                12.,
                "Найти текст только для этой песни",
            );
            ui.center(51., 163., 246., 34., "Найти в LRCLIB", 13.5, INK, 600);
        } else {
            ui.center(
                8.,
                148.,
                332.,
                21.,
                "Нужны строки с отметками времени.",
                13.,
                GREY,
                400,
            );
            ui.center(
                8.,
                169.,
                332.,
                21.,
                "Файл останется на компьютере.",
                13.,
                GREY,
                400,
            );
        }
        if let Some(message) = self.error {
            ui.center(8., 201., 332., 23., message, 12.5, ui.accent, 500);
        }
    }

    fn draw_lines(&self, ui: &mut Ui, track: &Track, elapsed: f64) {
        let next = lrc::next_line(&self.lines, elapsed);
        ui.text(17., 44., 202., 27., self.source, 12.5, GREY, 500);
        if !track.preview {
            ui.button(
                &self.id("choose"),
                239.,
                43.,
                97.,
                29.,
                11.,
                "Выбрать другой текст",
            );
            ui.center(239., 43., 97., 29., "Заменить", 12.5, ui.accent, 600);
        }
        for (offset, y, h, opacity) in [
            (-2, 73., 28., 0xbaffffff),
            (-1, 103., 52., WHITE),
            (0, 157., 30., 0xbaffffff),
            (1, 188., 30., 0x85ffffff),
        ] {
            let index = next as isize + offset;
            let active = offset == -1;
            let cue = usize::try_from(index).ok().and_then(|i| self.lines.get(i));
            let text = match cue {
                Some(cue) if !cue.text.is_empty() => cue.text.as_str(),
                _ if active => "♪",
                _ => continue,
            };
            if let Some(cue) = cue
                && track.can_seek
                && !track.preview
                && cue.at as f64 <= track.duration * 1000.
            {
                ui.button(
                    &self.id(&format!("line:{index}")),
                    8.,
                    y,
                    332.,
                    h,
                    9.,
                    "Перейти к этой строке",
                );
            }
            if active {
                let (first, rest) = split_line(text);
                let top = if rest.is_empty() { y + 13. } else { y + 1. };
                ui.raw_text(17., top, 314., 25., first, 17.5, ui.accent, 600);
                if !rest.is_empty() {
                    ui.raw_text(17., top + 24., 314., 25., rest, 17.5, ui.accent, 600);
                }
            } else {
                ui.raw_text(17., y, 314., h, text, 14., opacity, 400);
            }
        }
    }
}

fn split_line(text: &str) -> (&str, &str) {
    // Double-width CJK characters use almost twice as much space as Latin text.
    let mut width = 0;
    let Some((mid, _)) = text.char_indices().find(|&(_, c)| {
        width += if matches!(c as u32, 0x2e80..=0x9fff | 0xac00..=0xd7af | 0xf900..=0xfaff | 0xff01..=0xff60 | 0x20000..=0x3ffff) { 2 } else { 1 };
        width > 31
    }) else {
        return (text, "");
    };
    let pos = text[..mid]
        .rfind(char::is_whitespace)
        .filter(|n| *n > mid / 2)
        .unwrap_or(mid);
    (text[..pos].trim_end(), text[pos..].trim_start())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::Draw;

    fn song() -> Track {
        Track {
            active: true,
            title: "Песня".into(),
            artist: "Группа".into(),
            artist_credit: true,
            video: Some(false),
            source_app: "Player".into(),
            duration: 200.,
            can_seek: true,
            ..Default::default()
        }
    }

    fn scene(panel: &mut Panel, track: &Track, now: f64) -> Ui {
        let mut ui = Ui::new(348., 494., 0xffeeaabb);
        panel.draw(&mut ui, track, false, now);
        ui
    }

    #[test]
    fn chinese_lines_split_at_a_complete_character_and_keep_both_halves() {
        let line = "河对岸的城市醒来窗前的灯火轻轻摇曳清晨渐渐临近";
        let (first, rest) = split_line(line);
        assert!(first.chars().count() <= 15 && !rest.is_empty());
        assert_eq!(format!("{first}{rest}"), line);
        assert_eq!(split_line("听见清晨"), ("听见清晨", ""));
    }

    #[test]
    fn disclosure_is_one_song_only_and_stale_clicks_do_nothing() {
        let mut panel = Panel::default();
        let mut track = song();
        scene(&mut panel, &track, 0.);
        panel.click("m:lyrics", &track);
        let first = panel.id("lrclib");
        panel.click(&first, &track);
        assert!(panel.pending.is_none());
        scene(&mut panel, &track, 0.);
        assert!(panel.offer.is_some() && panel.pending.is_none());
        track.title = "Другая запись".into();
        panel.click(&first, &track);
        assert!(panel.pending.is_none());
        panel.reset();
        scene(&mut panel, &track, 0.);
        panel.click("m:lyrics", &track);
        scene(&mut panel, &track, 0.);
        panel.click(&first, &track);
        assert!(panel.pending.is_none());
        let (tx, rx) = mpsc::channel();
        panel.pending = Some(rx);
        panel.reset();
        assert!(tx.send(Some(lrc::parse(DEMO))).is_err());
        assert!(panel.lines.is_empty() && !panel.visible());
    }

    #[test]
    fn local_picker_cancel_and_success_keep_the_right_song() {
        let mut panel = Panel::default();
        let track = song();
        scene(&mut panel, &track, 0.);
        panel.click("m:lyrics", &track);
        for answer in [None, Some(lrc::parse(DEMO))] {
            let (tx, rx) = mpsc::channel();
            panel.pending = Some(rx);
            panel.loading_online = false;
            assert!(panel.choosing_file());
            tx.send(answer).unwrap();
            assert!(panel.poll(&mut None));
            assert!(!panel.choosing_file());
            assert!(panel.visible());
        }
        assert!(!panel.choosing);
        assert_eq!(panel.lines.len(), 5);
        let (_tx, rx) = mpsc::channel();
        panel.pending = Some(rx);
        panel.loading_online = true;
        assert!(!panel.choosing_file());
    }

    #[test]
    fn active_line_follows_position_in_both_directions_and_click_returns_a_seek() {
        let mut panel = Panel::default();
        let track = song();
        panel.demo(true);
        for (now, label) in [
            (0., "♪"),
            (94., "Мы едем навстречу рассвету"),
            (89., "За рекой просыпается город"),
        ] {
            let ui = scene(&mut panel, &track, now);
            assert!(
                ui.ops
                    .iter()
                    .any(|op| matches!(op, Draw::Text(_, text, _, color, ..)
                if *color == ui.accent && text == label))
            );
        }
        let next = panel.id("line:2");
        assert_eq!(panel.click(&next, &track), Some(92. / 200.));
        let preview = Track {
            preview: true,
            ..track
        };
        let ui = scene(&mut panel, &preview, 94.);
        assert!(ui.hits.is_empty());
        assert_eq!(panel.click(&next, &preview), None);
        assert!(panel.offer.is_none() && panel.pending.is_none());
    }
}
