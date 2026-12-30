//! The bottom player's audio reaction. Sample once per UI frame, then draw
//! the same instant of the wave at the native scale of every display.
mod colors;
#[cfg(feature = "review")]
pub(crate) mod review;
mod settings;
mod tide;
use crate::{
    bar::Bar,
    layout::{CONTROL, MARGIN, MUSIC, Place, body},
    spectrum::{Levels, Spectrum},
};
pub(crate) use colors::Colors;
pub(crate) use settings::{Picker, indicator};
use std::time::{Duration, Instant};
pub(crate) use tide::Tide;
use windows::core::Result;

pub(crate) const PERIOD: Duration = Duration::from_micros(16_667);
#[derive(Default)]
pub(crate) struct Water {
    spectrum: Spectrum,
    tide: Tide,
    demo: Tide,
    last: Option<Instant>,
    last_demo: bool,
    source: &'static str,
    pub drag: Option<u8>,
    pub mask: crate::layout::Mask,
}

impl Water {
    pub fn meter(&self) -> Option<[f32; 4]> {
        (self.source == "spectrum").then(|| self.tide.meter())
    }
    pub fn moving(&self) -> bool {
        self.tide.visible() || self.last_demo
    }
    pub fn stop(&mut self) {
        *self = Self::default();
    }
    pub fn next_frame(&self, now: Instant) -> Instant {
        self.last.map_or(now, |at| at + PERIOD)
    }
    pub fn status(&self) -> serde_json::Value {
        serde_json::json!({
            "Source": if self.source.is_empty() {"idle"} else {self.source},
            "Visible":self.tide.visible(),
            "Preview":self.last_demo
        })
    }

    fn step(&mut self, now: Instant, input: Levels, demo: bool, strength: f32, calm: bool) {
        let dt = self
            .last
            .map_or(PERIOD, |t| now.saturating_duration_since(t))
            .as_secs_f32()
            .min(0.1);
        let visible = self.tide.visible();
        self.tide.advance(dt, input, strength, calm);
        self.mask = if visible || self.tide.visible() {
            1 << MUSIC
        } else {
            0
        };
        if demo {
            if !self.last_demo {
                self.demo = Tide::example();
            }
            let signal = self.demo.demonstration();
            self.demo.advance(dt, signal, strength, calm);
        }
        if demo || self.last_demo {
            self.mask |= 1 << CONTROL;
        }
        self.last_demo = demo;
        self.last = Some(now);
    }
}

impl Bar {
    pub(crate) fn tick_wave(&mut self, now: Instant) {
        let options = self.cfg.dock;
        let present = (self.visible || self.secondary_visible) && self.pause_until.is_none();
        let enabled = present && self.cfg.motion && (options.wave || self.wave.drag.is_some());
        let demo = enabled && self.visible && matches!(self.page, "dock" | "wave");
        let live = enabled
            && self.cfg.music
            && !self.safe
            && (self.secondary_visible || self.expanded() != Some(MUSIC) || self.page == "music")
            && self.sound.pill_playing(self.pip.quick())
            && self.sound.available()
            && !self.sound.muted()
            && self.sound.volume() > 0;
        self.wave.mask = 0;
        if !enabled || !live && !demo && !self.wave.moving() {
            if self.wave.moving() || !self.wave.source.is_empty() {
                let clear = (crate::layout::Mask::from(self.wave.tide.visible()) << MUSIC)
                    | (crate::layout::Mask::from(self.wave.last_demo) << CONTROL);
                self.wave.stop();
                self.wave.mask = clear;
                self.redraw |= clear != 0 && self.visible;
            }
            return;
        }
        // Avoid sampling twice on pointer motion and on faster refresh rates.
        if self
            .wave
            .last
            .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(15))
            && demo == self.wave.last_demo
            && live != self.wave.source.is_empty()
        {
            return;
        }
        let sample = self.wave.spectrum.sample(now, live);
        let input = if !live {
            self.wave.source = "";
            Levels::default()
        } else if let Some(frame) = sample {
            self.wave.source = "spectrum";
            frame
        } else {
            // Unsupported loopback formats still have the shared endpoint
            // peak. No fabricated frequency bands in the fallback.
            self.wave.source = "output peak";
            Levels {
                volume: self.sound.output_peak(now),
                ..Levels::default()
            }
        };
        let strength = self.wave.drag.unwrap_or(options.strength) as f32 / 100.;
        self.wave.step(now, input, demo, strength, self.cfg.calm);
        self.redraw |= self.visible && self.wave.mask != 0;
    }

    pub(crate) fn player_wave(
        &self,
        renderer: &crate::graphics::Renderer,
        p: Place,
        primary: bool,
    ) -> Result<()> {
        let tide = &self.wave.tide;
        if !tide.visible() || !self.cfg.music || p.alpha < 0.005 {
            return Ok(());
        }
        if primary && self.expanded() == Some(MUSIC) && self.page != "music" {
            return Ok(());
        }
        let accent = self.theme_choice(MUSIC, "").color(self.cfg.accent);
        let light = self.cfg.panel_colors.sections[MUSIC].is_some_and(|paint| paint.ink_style().0);
        renderer.liquid(p, tide, self.wave_colors().resolve(accent, light), light)
    }

    pub(crate) fn wave_preview(&self, p: Place, progress: f32) -> Result<()> {
        if !matches!(self.page, "dock" | "wave")
            || !self.cfg.dock.wave && self.wave.drag.is_none()
            || progress < 0.84
        {
            return Ok(());
        }
        let (w, h) = body(self.page);
        let s = p.w / (w + 2. * MARGIN);
        let sy = p.h / (h + 2. * MARGIN);
        let r = crate::dock::DEMO;
        let frame = Place {
            x: p.x + (MARGIN + r.x) * s,
            bottom: p.rect().y + (MARGIN + r.y + r.h) * sy,
            w: r.w * s,
            h: r.h * sy,
            r: r.h * sy * 0.5,
            alpha: p.alpha * ((progress - 0.84) / 0.16).clamp(0., 1.),
        };
        let example;
        let tide = if self.wave.tide.visible() {
            &self.wave.tide
        } else if self.wave.last_demo {
            &self.wave.demo
        } else {
            example = Tide::still(self.cfg.dock.strength as f32 / 100.);
            &example
        };
        self.renderer.liquid(
            frame,
            tide,
            self.wave_colors().resolve(
                self.theme_choice(MUSIC, "").color(self.cfg.accent),
                self.light_player(),
            ),
            self.light_player(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_signal_never_appears_in_music_and_last_frame_is_cleared() {
        let mut water = Water::default();
        let start = Instant::now();
        for n in 0..50 {
            water.step(start + PERIOD * n, Levels::default(), true, 0.8, false);
            assert_eq!(water.mask, 1 << CONTROL);
            assert!(!water.tide.visible());
            assert!(water.demo.visible());
        }
        water.step(start + PERIOD * 50, Levels::default(), false, 0.8, false);
        assert_eq!(water.mask, 1 << CONTROL);
        water.step(start + PERIOD * 51, Levels::default(), false, 0.8, false);
        assert_eq!(water.mask, 0);
        assert!(!water.moving());
    }
    #[test]
    fn paused_player_releases_the_frame_pump() {
        let mut water = Water::default();
        let start = Instant::now();
        water.step(
            start,
            Levels {
                bass: 0.72,
                volume: 0.65,
                ..Default::default()
            },
            false,
            0.9,
            false,
        );
        assert_eq!(water.mask, 1 << MUSIC);
        assert!(water.moving());
        let mut clears = 0;
        for i in 1..=42 {
            water.step(start + PERIOD * i, Levels::default(), false, 0.9, false);
            if water.mask != 0 && !water.tide.visible() {
                clears += 1;
            }
        }
        assert_eq!(clears, 1);
        assert_eq!(water.mask, 0);
        assert!(!water.moving());
    }
}
