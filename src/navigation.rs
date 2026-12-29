//! Prefer the track addressed by the user. An unavailable transport can
//! fall back to controls exposed by that same tab, never to global media keys.
use crate::{
    bar::{Async, Bar},
    layout::MUSIC,
    players::Player,
    sound::EpisodeReply,
};
use std::time::{Duration, Instant};
use windows::Win32::System::Com::*;
pub struct Pending {
    pub number: u64,
    pub player: Player,
    forward: bool,
    started: Instant,
    web: bool,
}
impl Bar {
    pub fn episode(&mut self, player: Player, forward: bool) {
        if self.safe || self.episode_pending.is_some() || self.browser_pending {
            return;
        }
        if player.ambiguous || !player.window.valid(false) {
            self.toast("Источник изменился. Выберите плеер ещё раз");
            return;
        }
        self.episode_serial = self.episode_serial.wrapping_add(1);
        let number = self.episode_serial;
        let sent = player
            .media
            .as_ref()
            .is_some_and(|m| self.sound.request_episode(m, forward, number));
        self.episode_pending = Some(Pending {
            number,
            player,
            forward,
            started: Instant::now(),
            web: false,
        });
        if !sent {
            self.episode_reply(number, EpisodeReply::NoCommand);
        }
        self.dirty(MUSIC);
    }
    pub fn expire_episode(&mut self) {
        if let Some(p) = &self.episode_pending
            && p.started.elapsed() > Duration::from_secs(6)
        {
            self.episode_reply(p.number, EpisodeReply::Unknown);
        }
    }
    pub fn episode_reply(&mut self, number: u64, outcome: EpisodeReply) {
        if self
            .episode_pending
            .as_ref()
            .is_none_or(|p| p.number != number)
        {
            return;
        }
        let Some(mut pending) = self.episode_pending.take() else {
            return;
        };
        self.pip.refresh();
        self.dirty(MUSIC);
        match outcome {
            EpisodeReply::Played | EpisodeReply::Dispatched => (),
            EpisodeReply::Unknown => self.toast("Плеер не подтвердил переключение"),
            EpisodeReply::Changed => self.toast("Видео изменилось. Нажмите ещё раз"),
            EpisodeReply::NoCommand if pending.web => {
                self.toast(if pending.forward {
                    "Плеер не предлагает следующую серию"
                } else {
                    "Плеер не предлагает предыдущую серию"
                });
            }
            EpisodeReply::NoCommand => {
                let player = &pending.player;
                if !player.matched || player.ambiguous || !player.window.valid(true) {
                    self.toast("Откройте вкладку с сериалом для переключения серий");
                    return;
                }
                let host = player.window.clone();
                let forward = pending.forward;
                pending.web = true;
                pending.started = Instant::now();
                self.episode_pending = Some(pending);
                let tx = self.tx.clone();
                std::thread::spawn(move || unsafe {
                    let init = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
                    // Never restore a minimized host to search for episode controls.
                    let outcome = if init && host.valid(true) {
                        crate::browser::episodes::switch(host.hwnd, host.tab(), forward)
                    } else {
                        EpisodeReply::Changed
                    };
                    if init {
                        CoUninitialize();
                    }
                    let _ = tx.send(Async::Episode(number, outcome));
                });
            }
        }
    }
}
