//! Keep a late MFPlay operation failure local to the current file.
//! Recreate a failed decoder at most once per episode. The top-level window,
//! its PiP state, the playlist, sound controls and repeat setting stay alive.
use super::*;

#[derive(Clone, Copy, Debug)]
pub(super) struct Restore {
    at: f64,
    play: bool,
    flip_pip: bool,
}

impl Restore {
    fn plan(video: &Video, code: i32, requested: Option<bool>) -> Option<Self> {
        if video.reopened
            || video.restoring.is_some()
            || video.pending.is_some()
            || code != MF_E_INVALIDMEDIATYPE.0
            || !matches!(video.phase, Phase::Playing | Phase::Paused)
            || !video.can_seek
            || !video.position.is_finite()
            || video.duration <= 0.
        {
            return None;
        }
        let play = requested.unwrap_or(video.phase == Phase::Playing)
            || video.seeking.is_some_and(|s| s.resume);
        Some(Self {
            at: video.position.clamp(0., (video.duration - 0.01).max(0.)),
            play,
            flip_pip: video.seeking.is_some_and(|s| s.pip),
        })
    }
}

impl Video {
    pub(super) fn playback_error(&mut self, code: i32, request: Option<bool>) {
        if let Some(play) = request
            && let Some(media) = &self.player
            && let Ok(state) = unsafe { media.player.GetState() }
        {
            // The requested transition may already be complete. A failed
            // operation on its own does not invalidate a usable presentation.
            let expected = if play {
                MFP_MEDIAPLAYER_STATE_PLAYING
            } else {
                MFP_MEDIAPLAYER_STATE_PAUSED
            };
            if state == expected {
                self.phase = if play { Phase::Playing } else { Phase::Paused };
                self.progress();
                return;
            }
        }
        let Some(plan) = Restore::plan(self, code, request) else {
            self.fail(Failure::native(code));
            return;
        };
        let Some(media) = self.player.take() else {
            self.fail(Failure::native(code));
            return;
        };
        let path = media.source.clone();
        self.reopened = true;
        self.restoring = Some(plan);
        self.seeking = None;
        self.phase = Phase::Loading;
        self.created = Instant::now();
        self.end_pointer();
        self.publisher.clear(self.frame);
        drop(media);
        // The same local-only file checks apply again. Nothing is fetched or
        // persisted, and no new player process or top-level window is created.
        match Playback::begin(&path, self.frame) {
            Ok(p) => {
                self.player = Some(p);
                self.resize();
            }
            Err(e) => self.fail(e),
        }
    }

    pub(super) fn restore_event(&mut self, kind: MFP_EVENT_TYPE, code: i32) -> Outcome<()> {
        let (Some(restore), Some(media)) = (self.restoring, self.player.as_ref()) else {
            return Ok(());
        };
        match kind {
            MFP_EVENT_TYPE_MEDIAITEM_SET => {
                media.configure(self.volume, self.muted)?;
                // Seek before starting audio. A paused file remains paused.
                media.seek(restore.at)?;
            }
            MFP_EVENT_TYPE_POSITION_SET => {
                if code < 0 {
                    return Err(Failure::native(code));
                }
                if restore.play {
                    unsafe { media.player.Play() }?;
                }
                self.restoring = None;
                self.loaded(restore.play);
                self.position = restore.at;
                if restore.flip_pip {
                    self.toggle_pip();
                }
                self.progress();
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_known_playable_file_can_retry_once_and_a_real_open_error_stays_an_error() {
        let mut v = Video::new(HWND::default(), String::new(), true);
        let hr = MF_E_INVALIDMEDIATYPE.0;
        assert!(Restore::plan(&v, hr, None).is_none());
        v.phase = Phase::Paused;
        v.duration = 100.;
        v.position = 23.;
        v.can_seek = true;
        let s = Restore::plan(&v, hr, None).unwrap();
        assert_eq!(s.at, 23.);
        assert!(!s.play && !s.flip_pip && v.pip);
        assert!(Restore::plan(&v, hr, Some(true)).unwrap().play);
        assert!(Restore::plan(&v, -1, None).is_none());
        v.seeking = Some(PendingSeek {
            pip: true,
            resume: true,
            ..PendingSeek::new(23., 12.)
        });
        let s = Restore::plan(&v, hr, None).unwrap();
        assert!(s.play && s.flip_pip);
        v.restoring = Some(s);
        assert!(Restore::plan(&v, hr, None).is_none());
        v.restoring = None;
        v.reopened = true;
        assert!(Restore::plan(&v, hr, None).is_none());
    }
}
