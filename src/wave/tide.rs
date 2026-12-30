//! Continuous displacement along a closed curve. Every spatial frequency
//! has an integer period, so the water also flows through the first point.
use crate::spectrum::Levels;
use std::f32::consts::TAU;

#[derive(Default, Clone, Copy)]
pub(crate) struct Tide {
    phase: [f32; 3],
    levels: Levels,
    slow: f32,
    kick: f32,
    strength: f32,
    pub opacity: f32,
    clock: f32,
}

impl Tide {
    pub fn visible(&self) -> bool {
        self.opacity > 0.004
    }
    // Keep broad colour changes slower than the ripples. Use only wrapped
    // integer periods to keep the travelling reflections free of seams.
    pub fn reflections(&self) -> [f32; 3] {
        let [a, b, c] = self.phase;
        [
            0.085 * a.sin(),
            0.095 * (b - a).sin(),
            0.081 * (a - c).cos(),
        ]
    }
    pub fn meter(&self) -> [f32; 4] {
        let l = self.levels;
        if !self.visible() {
            return [0.; 4];
        }
        [l.bass, l.volume, l.mid, l.treble].map(|v| (v * 1.27).min(1.))
    }
    pub fn example() -> Self {
        Self::still(0.78)
    }
    pub fn still(strength: f32) -> Self {
        let mut sample = Self {
            phase: [0.7, 1.9, 0.3],
            ..Default::default()
        };
        sample.advance(
            0.1,
            Levels {
                bass: 0.72,
                mid: 0.53,
                treble: 0.46,
                volume: 0.64,
            },
            strength,
            false,
        );
        sample
    }

    /// The example lives only inside the labelled settings swatch and in
    /// offline visual checks. It is never a substitute for missing audio.
    pub fn demonstration(&self) -> Levels {
        let beat = self.clock * TAU;
        let bass = 0.17 + 0.60 * (0.5 + 0.5 * (beat * 2.).cos()).powi(5);
        let mid = 0.41 + 0.22 * (beat * 0.75).sin();
        let treble = 0.21 + 0.36 * (0.5 - 0.5 * (beat * 4.).cos()).powi(3);
        Levels {
            bass,
            mid,
            treble,
            volume: 0.22 + 0.44 * bass + 0.32 * mid,
        }
    }

    pub fn advance(&mut self, dt: f32, input: Levels, strength: f32, calm: bool) {
        let tau = |time: f32| 1. - (-dt / time).exp();
        let follow = |x: &mut f32, y: f32, release: f32| {
            *x += (y - *x) * tau(if *x < y { 0.029 } else { release });
        };
        let l = &mut self.levels;
        follow(&mut l.volume, input.volume, 0.090);
        follow(&mut l.bass, input.bass, 0.117);
        follow(&mut l.mid, input.mid, 0.083);
        follow(&mut l.treble, input.treble, 0.065);
        // Accentuate a new bass attack rather than pinning the border at
        // maximum thickness for the duration of a sustained bass note.
        self.slow += (input.bass - self.slow) * tau(0.32);
        follow(
            &mut self.kick,
            ((input.bass - self.slow) * 2.4).clamp(0., 1.),
            0.152,
        );
        self.strength = strength.clamp(0., 1.) * if calm { 0.72 } else { 1. };
        let energy = l
            .volume
            .max(l.bass * 0.71)
            .max(l.mid * 0.58)
            .max(l.treble * 0.43);
        self.opacity = (1. - (-energy * 6.8).exp()) * (0.36 + 0.64 * self.strength.sqrt());
        if energy < 0.006 {
            self.opacity = 0.;
            return;
        }
        let speed = if calm { 0.55 } else { 1. };
        self.clock = (self.clock + dt) % 4.;
        let flow = [
            1.36 + 1.9 * l.volume + 1.25 * self.kick,
            2.1 + 2.55 * l.mid,
            3.8 + 3.4 * l.treble,
        ];
        for (p, rate) in self.phase.iter_mut().zip(flow) {
            *p = (*p + rate * dt * speed) % TAU;
        }
    }

    /// Depth of the inner surface and the counter-current in design pixels.
    /// Two uncommon wavelengths beat together rather than repeating tiles.
    pub fn depth(&self, angle: f32) -> [f32; 2] {
        let [a, b, c] = self.phase;
        let l = self.levels;
        let swell = (angle * 3. - a).sin();
        let surge = (angle * 2. + b).sin();
        let bend = 0.59 * swell + 0.28 * surge;
        let roll = (angle * 5. - b * 2. + bend).sin();
        let wash = (angle * 7. + c + bend).sin();
        let glint = (angle * 13. - c * 2. + wash * 0.7).sin();
        let tiny = (angle * 21. + a * 3. + roll).sin();
        let heave = 0.5 + 0.5 * (0.72 * swell + 0.28 * surge);
        let middle = 0.5 + 0.5 * (0.65 * roll + 0.35 * wash);
        let little = 0.5 + 0.5 * (0.69 * glint + 0.31 * tiny);
        let crest = (0.45 + 1.55 * l.volume) * heave
            + (3.8 * l.bass + 1.94 * self.kick) * heave * heave
            + (0.32 + 2.1 * l.mid) * middle
            + 1.75 * l.treble * little;
        let back = 0.3
            + (0.55 + 1.85 * l.volume) * (1. - middle)
            + (2.3 * l.mid + 0.7 * l.bass) * (0.5 + 0.5 * surge)
            + (1. - little) * l.treble * 1.6;
        let depth = |v: f32| 0.54 + self.strength * (0.31 + v * 1.16).min(7.7);
        [depth(crest), depth(back)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seamless_even_at_full_volume() {
        let mut t = Tide::default();
        for n in 0..420 {
            t.advance(
                1. / 60.,
                Levels {
                    bass: 1.,
                    mid: 1.,
                    treble: 1.,
                    volume: 1.,
                },
                1.,
                false,
            );
            for (a, b) in t.depth(0.).into_iter().zip(t.depth(TAU)) {
                assert!((a - b).abs() < 0.0001);
            }
            for d in t.depth((n as f32) * 0.07) {
                assert!((0.5..=8.25).contains(&d));
            }
        }
    }
    #[test]
    fn bass_changes_the_swell_and_treble_adds_shorter_waves() {
        let profile = |bass, mid, treble| {
            let mut t = Tide::default();
            t.advance(
                0.1,
                Levels {
                    bass,
                    mid,
                    treble,
                    volume: 0.5,
                },
                0.8,
                false,
            );
            let d: Vec<_> = (0..257)
                .map(|i| t.depth(i as f32 * TAU / 256.)[0])
                .collect();
            let span = d.iter().copied().reduce(f32::max).unwrap()
                - d.iter().copied().reduce(f32::min).unwrap();
            let ripple: f32 = d.windows(3).map(|v| (v[0] - 2. * v[1] + v[2]).abs()).sum();
            (span, ripple)
        };
        let base = profile(0., 0., 0.);
        let bass = profile(0.85, 0., 0.);
        let mids = profile(0., 0.85, 0.);
        let high = profile(0., 0., 0.85);
        assert!(bass.0 > base.0 * 2. && mids.1 > base.1 && high.1 > mids.1 && high.1 > bass.1);
    }
    #[test]
    fn a_quiet_device_never_gets_a_fake_animation() {
        let mut s = Tide::default();
        for _ in 0..240 {
            s.advance(1. / 60., Levels::default(), 1., false);
            assert!(!s.visible());
        }
    }
}
