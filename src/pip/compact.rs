//! A browser media session supplies artwork and transport buttons for both
//! music and video. Only the latter should get a PiP action on the strip.
use super::{Choice, Player, Request, browser};
use std::time::{Duration, Instant};
use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::IsIconic};

/// Player keys include title and producer but may follow a Chromium process
/// across windows. Never transfer an HTML video observation to a peer window.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Source {
    key: u64,
    owner: u32,
    hwnd: isize,
}
impl Source {
    fn new(p: &Player) -> Self {
        Self {
            key: p.key,
            owner: p.window.owner,
            hwnd: p.window.hwnd,
        }
    }
}

/// Only used by the existing discovery worker. No timer, input, window
/// restoration or synchronous accessibility query on the rendering thread.
#[derive(Default)]
pub(super) struct Probe {
    last: Option<(Source, Instant, bool)>,
}

fn visible_tag(p: &Player) -> Option<bool> {
    let visible =
        || p.window.valid(true) && !unsafe { IsIconic(HWND(p.window.hwnd as _)) }.as_bool();
    if !visible() {
        return None;
    }
    let found = browser::visible_video(p.window.hwnd).is_some();
    // The browser may have been minimized while the read was outstanding.
    visible().then_some(found)
}

impl Probe {
    pub(super) fn inspect(
        &mut self,
        job: &Request,
        list: &[Player],
        video: Option<u64>,
    ) -> Option<Source> {
        self.sample(job, list, video, Instant::now(), visible_tag)
    }

    fn sample(
        &mut self,
        job: &Request,
        list: &[Player],
        video: Option<u64>,
        now: Instant,
        read: impl FnOnce(&Player) -> Option<bool>,
    ) -> Option<Source> {
        let selected = video
            .or(job.preferred)
            .and_then(|key| list.iter().find(|p| p.key == key))
            .or_else(|| list.first());
        let Some(p) = selected.filter(|p| p.matched && !p.ambiguous) else {
            self.last = None;
            return None;
        };
        let source = Source::new(p);
        self.last = self.last.filter(|(prior, ..)| *prior == source);
        if video == Some(p.key) || p.mini.is_some() {
            // Reuse the full player's tag check or an explicitly marked PiP tab.
            self.last = Some((source, now, true));
        } else if !job.open
            && p.media.as_ref().is_some_and(|m| m.video != Some(true))
            && (job.pill_hover || p.playing() && (p.current() || p.window.hwnd == job.front))
        {
            // Chromium can label a real video as Music. Check just this
            // matched host once before it is minimized. Throttle misses too,
            // including the case where the pointer stays over the player.
            let due = self.last.is_none_or(|(_, at, found)| {
                let seconds = if found {
                    45
                } else if job.pill_hover {
                    4
                } else {
                    30
                };
                now.saturating_duration_since(at) >= Duration::from_secs(seconds)
            });
            if due && let Some(found) = read(p) {
                self.last = Some((source, now, found));
            }
        }
        self.last.and_then(|(key, _, found)| found.then_some(key))
    }
}

impl Choice {
    pub fn pill_hover(&mut self, hovered: bool) {
        if hovered
            && !self.pill_hover
            && self.quick().is_some()
            && self.pill_video().is_none()
            && self
                .snapshot_at
                .is_some_and(|at| at.elapsed() >= Duration::from_millis(450))
        {
            self.next = None;
        }
        self.pill_hover = hovered;
    }

    /// Keep quick() available to the transport and cover art. Audio, an
    /// ordinary audible tab and a different player's preview are insufficient.
    pub fn pill_video(&self) -> Option<&Player> {
        self.quick().filter(|p| {
            self.showing(p)
                || p.media.as_ref().is_some_and(|m| m.video == Some(true))
                || p.matched && self.confirmed == Some(Source::new(p))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::{card_key, tests::row};
    use super::*;
    use crate::ui::Ui;

    fn fixture() -> (Choice, Request) {
        let mut p = row(10, "Chrome", true);
        p.media.as_mut().unwrap().video = Some(false);
        let job = Request {
            generation: 0,
            preferred: Some(p.key),
            front: p.window.hwnd,
            audible: None,
            media: vec![],
            open: false,
            pill_hover: false,
            with_video: false,
            #[cfg(feature = "review")]
            token: None,
        };
        (
            Choice {
                list: vec![p],
                ..Default::default()
            },
            job,
        )
    }

    #[test]
    fn audio_keeps_transport_and_art_without_an_invisible_pip_target() {
        let (mut choice, _) = fixture();
        let mut ui = Ui::new(254., 44., 0xffb397f9);
        ui.hover = "m:pill".into();
        for kind in [Some(false), None] {
            choice.list[0].media.as_mut().unwrap().video = kind;
            assert!(choice.quick().is_some() && choice.has_art());
            assert!(choice.pill_video().is_none());
            choice.pill(&mut ui);
            assert!(ui.hits.is_empty() && ui.ops.is_empty());
        }
        let old = card_key(&choice.list[0]);
        choice.list[0].media.as_mut().unwrap().video = Some(true);
        assert_ne!(card_key(&choice.list[0]), old);
        choice.pill(&mut ui);
        assert_eq!(ui.hits.len(), 1);
        assert_eq!(ui.hits[0].id, choice.list[0].label());
        choice.local = true;
        assert!(choice.pill_video().is_none());
    }

    #[test]
    fn chromium_music_hint_needs_positive_evidence_and_keeps_it_while_minimized() {
        let (mut choice, job) = fixture();
        let mut probe = Probe::default();
        let now = Instant::now();
        choice.confirmed = probe.sample(&job, &choice.list, None, now, |_| Some(true));
        assert!(choice.pill_video().is_some());
        let later = now + Duration::from_secs(60);
        // An unavailable provider while minimized is not a negative result.
        choice.confirmed = probe.sample(&job, &choice.list, None, later, |_| None);
        assert!(choice.pill_video().is_some());
        let original = choice.list[0].clone();
        choice.list[0].window.hwnd += 1;
        assert!(choice.pill_video().is_none());
        choice.list[0] = original.clone();
        choice.list[0].key += 1;
        assert!(choice.pill_video().is_none());
        choice.list[0] = original;
        choice.confirmed = probe.sample(&job, &choice.list, None, later, |_| Some(false));
        assert!(choice.pill_video().is_none());
        let key = choice.list[0].key;
        choice.confirmed = probe.sample(&job, &choice.list, Some(key), later, |_| unreachable!());
        assert!(choice.pill_video().is_some());
        // Resetting a popup invalidates its geometry, not the current track.
        choice.reset();
        assert!(choice.pill_video().is_some());
        choice.list[0].window.owner += 1;
        assert!(choice.pill_video().is_none());
    }

    #[test]
    fn hover_limits_negative_probes_and_does_not_scan_unrelated_tabs() {
        let (mut choice, mut job) = fixture();
        let mut probe = Probe::default();
        let now = Instant::now();
        job.front = 0;
        assert!(
            probe
                .sample(&job, &choice.list, None, now, |_| unreachable!())
                .is_none()
        );
        job.pill_hover = true;
        assert!(
            probe
                .sample(&job, &choice.list, None, now, |_| Some(false))
                .is_none()
        );
        for ms in [50, 180, 400, 900, 1300, 2900, 3900] {
            let at = now + Duration::from_millis(ms);
            assert!(
                probe
                    .sample(&job, &choice.list, None, at, |_| unreachable!())
                    .is_none()
            );
        }
        let retry = now + Duration::from_secs(5);
        assert!(
            probe
                .sample(&job, &choice.list, None, retry, |_| Some(true))
                .is_some()
        );
        choice.list[0].matched = false;
        assert!(
            probe
                .sample(&job, &choice.list, None, retry, |_| unreachable!())
                .is_none()
        );
        // A confirmed floating player is still actionable from a different tab.
        choice.list[0].mini = Some(choice.list[0].window.clone());
        assert!(choice.pill_video().is_some());
        choice.list[0].ambiguous = true;
        assert!(choice.pill_video().is_none());
    }
}
