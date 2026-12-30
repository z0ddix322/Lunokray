//! Streaming crossovers. Only the filter integrators and four envelopes survive a packet.
use super::Levels;
use std::f32::consts::{PI, SQRT_2};

const MAX_CHANNELS: usize = 8;

#[derive(Clone, Copy)]
pub(super) enum Encoding {
    Float,
    Pcm16,
    Pcm24,
    Pcm32,
}

impl Encoding {
    fn width(self) -> usize {
        match self {
            Self::Float | Self::Pcm32 => 4,
            Self::Pcm16 => 2,
            Self::Pcm24 => 3,
        }
    }

    fn value(self, bytes: &[u8]) -> f32 {
        match self {
            Self::Float => {
                let x = f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                if x.is_finite() { x.clamp(-1., 1.) } else { 0. }
            }
            Self::Pcm16 => i16::from_le_bytes([bytes[0], bytes[1]]) as f32 / 32768.,
            Self::Pcm24 => {
                i32::from_le_bytes([0, bytes[0], bytes[1], bytes[2]]) as f32 / 2147483648.
            }
            Self::Pcm32 => {
                i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f32 / 2147483648.
            }
        }
    }
}

// A pair of second-order Butterworth outputs from one state-variable filter.
struct Crossover {
    g: f32,
    damping: f32,
    gain: f32,
}

impl Crossover {
    fn new(hz: f32, rate: f32) -> Self {
        let g = (PI * hz / rate).tan();
        let damping = SQRT_2 + g;
        Self {
            g,
            damping,
            gain: 1. / (1. + g * damping),
        }
    }

    fn split(&self, x: f32, state: &mut [f32; 2]) -> (f32, f32) {
        let high = self.gain * (x - self.damping * state[0] - state[1]);
        let band = state[0] + self.g * high;
        let low = state[1] + self.g * band;
        *state = [band + self.g * high, low + self.g * band];
        (low, high)
    }
}

#[derive(Default, Clone, Copy)]
struct Channel {
    dc: f32,
    low: [f32; 2],
    high: [f32; 2],
}

pub(super) struct Bands {
    rate: f32,
    channels: usize,
    encoding: Encoding,
    dc_gain: f32,
    low: Crossover,
    high: Crossover,
    state: [Channel; MAX_CHANNELS],
    pub levels: Levels,
}

impl Bands {
    pub fn new(rate: u32, channels: usize, encoding: Encoding, stride: usize) -> Option<Self> {
        if !(8000..=384000).contains(&rate)
            || !(1..=MAX_CHANNELS).contains(&channels)
            || stride != channels * encoding.width()
        {
            return None;
        }
        let rate = rate as f32;
        Some(Self {
            rate,
            channels,
            encoding,
            dc_gain: 1. - (-2. * PI * 16. / rate).exp(),
            low: Crossover::new(200., rate),
            high: Crossover::new(2600., rate),
            state: [Channel::default(); MAX_CHANNELS],
            levels: Levels::default(),
        })
    }

    pub fn stride(&self) -> usize {
        self.channels * self.encoding.width()
    }

    pub fn reset(&mut self) {
        self.state.fill(Channel::default());
        self.levels = Levels::default();
    }

    pub fn silent_frames(&mut self, frames: u32) {
        self.silence(frames as f32 / self.rate);
    }

    pub fn silence(&mut self, seconds: f32) {
        self.state.fill(Channel::default());
        self.follow(Levels::default(), seconds);
    }

    pub fn packet(&mut self, data: &[u8]) {
        let width = self.encoding.width();
        let stride = self.stride();
        let frames = data.len() / stride;
        if frames == 0 {
            return;
        }
        let mut energy = Levels::default();
        for frame in data.chunks_exact(stride) {
            // Sum energy after filtering each channel. Opposite phases in a stereo
            // mix must not cancel a real drum hit.
            for (s, bytes) in self.state.iter_mut().zip(frame.chunks_exact(width)) {
                let input = self.encoding.value(bytes);
                s.dc += self.dc_gain * (input - s.dc);
                let x = input - s.dc;
                let (bass, rest) = self.low.split(x, &mut s.low);
                let (mid, treble) = self.high.split(rest, &mut s.high);
                energy.bass += bass * bass;
                energy.mid += mid * mid;
                energy.treble += treble * treble;
                energy.volume += x * x;
            }
        }
        let scale = 1. / (frames * self.channels) as f32;
        let compress = |energy: f32, knee: f32| {
            let rms = ((energy * scale).sqrt() - 0.0004).max(0.);
            rms / (rms + knee)
        };
        let target = Levels {
            bass: compress(energy.bass, 0.085),
            mid: compress(energy.mid, 0.075),
            treble: compress(energy.treble, 0.036),
            volume: compress(energy.volume, 0.105),
        };
        self.follow(target, frames as f32 / self.rate);
        // Keep a long run of digital zeroes from pulling filters into subnormal arithmetic.
        for s in &mut self.state[..self.channels] {
            if s.dc.abs() < 1e-20 {
                s.dc = 0.;
            }
            for v in s.low.iter_mut().chain(&mut s.high) {
                if v.abs() < 1e-20 {
                    *v = 0.;
                }
            }
        }
    }

    fn follow(&mut self, target: Levels, seconds: f32) {
        let step = |current: &mut f32, next: f32, release: f32| {
            let tau = if next > *current { 0.012 } else { release };
            *current += (next - *current) * (1. - (-seconds / tau).exp());
            if *current < 0.001 {
                *current = 0.;
            }
        };
        let level = &mut self.levels;
        step(&mut level.bass, target.bass, 0.145);
        step(&mut level.mid, target.mid, 0.105);
        step(&mut level.treble, target.treble, 0.075);
        step(&mut level.volume, target.volume, 0.115);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    // Mathematical inputs only. No audio devices or files are used by these tests.
    fn tone(rate: u32, hz: f32, level: f32) -> Bands {
        let mut bands = Bands::new(rate, 2, Encoding::Float, 8).unwrap();
        let frames = rate / 100;
        let mut packet = Vec::with_capacity(frames as usize * 8);
        for n in 0..70 {
            packet.clear();
            for frame in 0..frames {
                let angle = TAU * hz * (frames * n + frame) as f32 / rate as f32;
                let x = angle.sin() * level;
                packet.extend_from_slice(&x.to_le_bytes());
                packet.extend_from_slice(&(-x).to_le_bytes());
            }
            bands.packet(&packet);
        }
        bands
    }

    #[test]
    fn separates_bass_mid_and_treble_even_in_antiphase() {
        for rate in [44100, 48000, 96000] {
            let low = tone(rate, 55., 0.12).levels;
            let mid = tone(rate, 790., 0.12).levels;
            let high = tone(rate, 9500., 0.12).levels;
            assert!(
                low.bass > 0.4 && low.bass > 2. * low.mid.max(low.treble),
                "{low:?}"
            );
            assert!(
                mid.mid > 0.4 && mid.mid > 2. * mid.bass.max(mid.treble),
                "{mid:?}"
            );
            assert!(
                high.treble > 0.5 && high.treble > 2. * high.mid.max(high.bass),
                "{high:?}"
            );
        }
    }

    #[test]
    fn follows_volume_and_fades_to_a_complete_stop() {
        let soft = tone(48000, 70., 0.01).levels;
        let mut hit = tone(48000, 70., 0.7);
        let loud = hit.levels;
        assert!(soft.volume > 0. && soft.volume < loud.volume && loud.volume <= 1.);
        hit.silence(0.05);
        assert!(hit.levels.bass > 0. && hit.levels.bass < loud.bass);
        hit.silence(1.5);
        assert_eq!(hit.levels, Levels::default());
        hit.packet(&[0; 128]);
        assert_eq!(hit.levels, Levels::default());
    }

    #[test]
    fn validates_sample_layout_and_decodes_signed_pcm() {
        assert!(Bands::new(0, 2, Encoding::Float, 8).is_none());
        assert!(Bands::new(48000, 0, Encoding::Float, 0).is_none());
        assert!(Bands::new(48000, 2, Encoding::Pcm24, 8).is_none());
        assert_eq!(Encoding::Float.value(&f32::NAN.to_le_bytes()), 0.);
        assert_eq!(Encoding::Float.value(&f32::INFINITY.to_le_bytes()), 0.);
        assert_eq!(Encoding::Pcm16.value(&[0, 128]), -1.);
        assert_eq!(Encoding::Pcm24.value(&[0, 0, 192]), -0.5);
        assert_eq!(Encoding::Pcm32.value(&[0, 0, 0, 64]), 0.5);
    }
}
