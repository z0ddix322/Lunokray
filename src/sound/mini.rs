//! The small player's meter and PiP control share one fixed position.
//! Advance on the model tick, so painting another screen cannot restart a fade.
use crate::{
    bar::Bar,
    layout::MUSIC,
    ui::{Draw, Ui},
};
use std::time::{Duration, Instant};

pub(crate) fn video_target(id: &str) -> bool {
    id.starts_with("v:go:") || (id.starts_with("m:local:") && id.ends_with(":mini"))
}
pub(super) fn over(id: &str) -> bool {
    id.starts_with("m:") || id.starts_with("v:go:")
}

impl Bar {
    pub(crate) fn over_player_strip(&self) -> bool {
        self.visible
            && self.cfg.music
            && self.pause_until.is_none()
            && self.expanded() != Some(MUSIC)
            && (over(&self.hover)
                || self.press.as_ref().is_some_and(|p| {
                    !p.is_drag && !p.icon_drag && p.target.index == MUSIC && over(&p.target.id)
                })
                || self
                    .dock_focus
                    .as_ref()
                    .is_some_and(|f| video_target(&f.id)))
    }

    pub(crate) fn tick_player_strip(&mut self, now: Instant, over: bool) {
        let video = (over || self.sound.mini.phase > 0.)
            && self.visible
            && self.cfg.music
            && self.pause_until.is_none()
            && self.expanded() != Some(MUSIC)
            && (self.sound.showing_local() || self.pip.pill_video().is_some());
        let changed = self.sound.mini.advance(
            now,
            self.hwnd.0 as isize,
            video && over,
            video && self.cfg.motion,
            self.cfg.calm,
        );
        if changed {
            self.dirty(MUSIC);
            // The browser may confirm a video after the initial pointer animation.
            if video && self.cfg.motion {
                self.hover_fx = self.hover_fx.max(now + Duration::from_millis(12));
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Reveal {
    host: isize,
    target: bool,
    at: Option<Instant>,
    phase: f32,
}

impl Reveal {
    fn advance(&mut self, now: Instant, host: isize, show: bool, motion: bool, calm: bool) -> bool {
        if self.host != host {
            *self = Self {
                host,
                ..Self::default()
            };
        }
        let end = if show { 1. } else { 0. };
        let old = self.phase;
        if !motion {
            self.phase = end;
        } else if self.target == show && old != end {
            let dt = self
                .at
                .map_or(0., |at| now.saturating_duration_since(at).as_secs_f32());
            let step = dt / if calm { 0.148 } else { 0.116 };
            self.phase = if show {
                (old + step).min(1.)
            } else {
                (old - step).max(0.)
            };
        }
        self.target = show;
        self.at = Some(now);
        self.phase != old || self.phase != end
    }

    pub(super) fn opacity(&self, hovered: bool, motion: bool) -> f32 {
        // Passive strips use motion=false and no pointer state. They always
        // show the meter, even when PiP is fully revealed on the active host.
        if !motion || self.target != hovered {
            return if hovered { 1. } else { 0. };
        }
        let x = self.phase;
        x * x * (3. - 2. * x)
    }
}

fn opacity(ink: u32, amount: f32) -> u32 {
    let a = ((ink >> 24) as f32 * amount).round() as u32;
    (ink & 0x00ff_ffff) | (a << 24)
}

pub(super) fn equalizer(ui: &mut Ui, heights: [f32; 4], ink: u32, progress: f32) {
    // Retract each live bar around the same baseline as the button appears.
    let amount = (1. - progress * 1.55).max(0.);
    if amount == 0. {
        return;
    }
    for (i, height) in heights.into_iter().enumerate() {
        let h = 2.7 + (height - 2.7) * amount;
        ui.rect(
            222.35 + i as f32 * 5.2,
            22. - h * 0.5,
            2.7,
            h,
            1.35,
            opacity(ink, amount),
        );
    }
}

pub(super) fn button(ui: &mut Ui, progress: f32, draw: impl FnOnce(&mut Ui)) {
    let first = ui.ops.len();
    draw(ui);
    // Keep the original video id, bounds and translated tooltip available
    // for direct clicks and keyboard traversal throughout the transition.
    if progress <= 0. {
        ui.ops.truncate(first);
    } else if progress < 1. {
        for op in &mut ui.ops[first..] {
            if let Draw::Box(_, _, ink) | Draw::Line(_, _, _, _, _, ink) = op {
                *ink = opacity(*ink, progress);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{Rect, WHITE};

    #[test]
    fn reversible_fade_keeps_the_other_monitor_at_rest() {
        let start = Instant::now();
        let mut fade = Reveal::default();
        assert!(fade.advance(start, 1, true, true, false));
        let mid = start + Duration::from_millis(58);
        assert!(fade.advance(mid, 1, true, true, false));
        let half = fade.opacity(true, true);
        assert!((half - 0.5).abs() < 0.01);
        assert_eq!(fade.opacity(false, false), 0.);
        assert!(fade.advance(mid, 1, false, true, false));
        assert_eq!(fade.opacity(false, true), half);
        let done = mid + Duration::from_millis(150);
        assert!(fade.advance(done, 1, false, true, false));
        assert!(!fade.advance(done, 1, false, true, false));
        assert_eq!(fade.opacity(false, true), 0.);
        fade.advance(done, 1, true, false, false);
        assert_eq!(fade.opacity(true, false), 1.);
        fade.advance(done, 2, false, true, false);
        assert_eq!(fade.opacity(false, true), 0.);
    }

    #[test]
    fn fixed_target_and_four_bars_survive_hover_and_keyboard_focus() {
        assert!(video_target("v:go:a") && video_target("m:local:123:mini"));
        assert!(!video_target("m:local:123:toggle") && !video_target("m:pill"));
        assert!(over("m:pill") && over("m:next") && over("v:go:abc"));
        assert!(!over("") && !over("s:music") && !over("a:t:123"));
        for progress in [0., 0.5, 1.] {
            let mut ui = Ui::new(254., 44., WHITE);
            equalizer(&mut ui, [8., 14., 9., 5.], WHITE, progress);
            button(&mut ui, progress, |ui| {
                ui.rect(212., 4., 38., 36., 17., WHITE);
                ui.line(222.5, 16., 239.5, 16., 1.5, WHITE);
                ui.raw_hit("v:go:abc", 212., 3., 40., 38., "PiP");
            });
            assert_eq!(ui.hits.len(), 1);
            assert_eq!(ui.hits[0].rect, Rect::new(212., 3., 40., 38.));
            assert_eq!(ui.hits[0].id, "v:go:abc");
            if progress == 0. {
                assert_eq!(ui.ops.len(), 4);
                assert!(
                    ui.ops
                        .iter()
                        .all(|op| matches!(op, Draw::Box(r, _, _) if r.y + r.h / 2. == 22.))
                );
            } else if progress == 1. {
                assert_eq!(ui.ops.len(), 2);
            } else {
                assert!(matches!(ui.ops.last(), Some(Draw::Line(_,_,_,_,_,c)) if c >> 24 == 128));
            }
        }
    }
}
