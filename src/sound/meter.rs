//! Peak-only metering of the same eRender/eMultimedia endpoint as the mixer.
//! No audio buffers, capture clients, device enumeration or timers on the UI.
use super::{AudioRequest, Levels};
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
    mpsc::Sender,
};
use std::time::{Duration, Instant};
use windows::Win32::{
    Media::Audio::{Endpoints::IAudioMeterInformation, IMMDevice},
    System::Com::CLSCTX_ALL,
};

pub(super) struct Request {
    endpoint: Arc<str>,
    reply: Arc<AtomicU32>,
}

#[derive(Default)]
pub(super) struct Probe {
    output: Option<IMMDevice>,
    meter: Option<IAudioMeterInformation>,
    retry: Option<Instant>,
}

impl Probe {
    pub(super) fn new(output: &IMMDevice) -> Self {
        Self {
            output: Some(output.clone()),
            ..Self::default()
        }
    }

    pub(super) fn read(&mut self, request: Request, state: &Levels) {
        if state.endpoint.as_ref() != Some(&request.endpoint)
            || state.muted
            || state.volume == 0
            || self.retry.is_some_and(|at| Instant::now() < at)
        {
            return;
        }
        let Some(output) = &self.output else { return };
        // This is the existing audio worker's MTA. Peak data is optional,
        // failure must not disconnect the volume controls.
        if self.meter.is_none() {
            self.meter = unsafe { output.Activate(CLSCTX_ALL, None) }.ok();
        }
        match self
            .meter
            .as_ref()
            .and_then(|meter| unsafe { meter.GetPeakValue() }.ok())
        {
            Some(peak) if peak.is_finite() => {
                request
                    .reply
                    .store(peak.clamp(0., 1.).to_bits(), Ordering::Release);
                self.retry = None;
            }
            _ => {
                self.meter = None;
                self.retry = Some(Instant::now() + Duration::from_secs(3));
            }
        }
    }
}

const FRAME: Duration = Duration::from_millis(32);
const EXPIRE: Duration = Duration::from_millis(260);
const REST: f32 = 2.8;

#[derive(Default)]
pub(super) struct Display {
    reply: Arc<AtomicU32>,
    last: Option<Instant>,
    history: [f32; 4],
    bars: [f32; 4],
}

impl Display {
    // Sample on the model tick, then reuse the same four bars on every
    // output. A passive display can neither request nor cancel a sample.
    pub(super) fn values(&self, playing: bool, preview: bool) -> [f32; 4] {
        if !playing {
            [REST; 4]
        } else if preview {
            [8., 16., 11., 6.]
        } else {
            Self::scaled(self.bars)
        }
    }

    pub(super) fn scaled(levels: [f32; 4]) -> [f32; 4] {
        levels.map(|v| REST + 15. * v.clamp(0., 1.))
    }
    pub(super) fn current_peak(&self) -> f32 {
        self.history[3]
    }
    pub(super) fn reset(&mut self) {
        if self.last.is_some() {
            *self = Self::default();
        }
    }

    pub(super) fn heights(
        &mut self,
        tx: &Sender<AudioRequest>,
        state: &Levels,
        enabled: bool,
        now: Instant,
    ) -> [f32; 4] {
        let Some(endpoint) = state
            .endpoint
            .as_ref()
            .filter(|_| enabled && !state.muted && state.volume > 0)
        else {
            self.reset();
            return [REST; 4];
        };
        let age = self
            .last
            .map_or(FRAME, |t| now.saturating_duration_since(t));
        if age >= FRAME {
            if age > EXPIRE {
                self.reset();
            }
            self.last = Some(now);
            // At most one outstanding read, also when the worker is busy.
            // A dropped request (e.g. device replacement) releases the slot.
            if Arc::strong_count(&self.reply) == 1 {
                let peak = f32::from_bits(self.reply.swap(0, Ordering::Acquire));
                self.history.rotate_left(1);
                self.history[3] = peak.sqrt();
                let _ = tx.send(AudioRequest::Peak(Request {
                    endpoint: endpoint.clone(),
                    reply: self.reply.clone(),
                }));
            } else {
                self.history.fill(0.);
            }
            // Four successive output peaks, with a fast attack and a softer
            // release. Silence converges to a motionless baseline.
            for (bar, target) in self.bars.iter_mut().zip(self.history) {
                let tau = if target > *bar { 0.027 } else { 0.103 };
                *bar += (target - *bar) * (1. - (-age.as_secs_f32() / tau).exp());
                if *bar < 0.008 {
                    *bar = 0.;
                }
            }
        }
        self.values(true, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    #[ignore = "read-only check against the current Windows multimedia output"]
    fn read_current_output_peak() -> windows::core::Result<()> {
        use crate::sound::Apartment;
        use windows::Win32::{
            Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eMultimedia, eRender},
            System::Com::CoCreateInstance,
        };
        let _apartment = Apartment::new()?;
        let output = unsafe {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?
        };
        let mut probe = Probe::new(&output);
        let reply = Arc::new(AtomicU32::new(f32::NAN.to_bits()));
        // Stand-in ID and volume allow a read even on a muted endpoint.
        // No endpoint property is changed or printed by this test.
        let state = Levels {
            endpoint: Some("output".into()),
            muted: false,
            volume: 1,
        };
        probe.read(
            Request {
                endpoint: "output".into(),
                reply: reply.clone(),
            },
            &state,
        );
        assert!((0.0..=1.0).contains(&f32::from_bits(reply.load(Ordering::Acquire))));
        Ok(())
    }

    #[test]
    fn output_history_is_bounded_and_silent_without_peaks() {
        let (tx, rx) = mpsc::channel();
        let mut meter = Display::default();
        let mut state = Levels {
            endpoint: Some("A".into()),
            muted: false,
            volume: 60,
        };
        let now = Instant::now();
        assert_eq!(meter.heights(&tx, &state, false, now), [REST; 4]);
        assert!(rx.try_recv().is_err());
        assert_eq!(meter.heights(&tx, &state, true, now), [REST; 4]);
        let AudioRequest::Peak(request) = rx.try_recv().unwrap() else {
            panic!()
        };
        for i in 1..=4 {
            meter.heights(&tx, &state, true, now + FRAME * i);
        }
        assert!(rx.try_recv().is_err());
        request.reply.store(0.64_f32.to_bits(), Ordering::Release);
        drop(request);
        let hit = meter.heights(&tx, &state, true, now + FRAME * 5);
        assert!(hit[3] > 9. && hit[3] < 18. && hit[..3] == [REST; 3]);
        assert_eq!(meter.values(true, false), hit);
        assert_eq!(meter.values(false, false), [REST; 4]);
        assert_eq!(meter.values(true, false), hit);
        drop(rx.try_recv().unwrap());
        let next = meter.heights(&tx, &state, true, now + FRAME * 6);
        assert!(next[2] > 9. && next[3] < hit[3]);
        for i in 7..=30 {
            drop(rx.try_recv().unwrap());
            meter.heights(&tx, &state, true, now + FRAME * i);
        }
        assert_eq!(meter.bars, [0.; 4]);
        state.muted = true;
        assert_eq!(
            meter.heights(&tx, &state, true, now + FRAME * 31),
            [REST; 4]
        );
        assert!(meter.last.is_none());
    }

    #[test]
    fn old_device_or_expired_frame_cannot_light_up_new_bars() {
        let (tx, rx) = mpsc::channel();
        let mut meter = Display::default();
        let mut state = Levels {
            endpoint: Some("A".into()),
            muted: false,
            volume: 10,
        };
        let now = Instant::now();
        meter.heights(&tx, &state, true, now);
        let AudioRequest::Peak(stale) = rx.try_recv().unwrap() else {
            panic!()
        };
        meter.reset();
        state.endpoint = Some("B".into());
        stale.reply.store(1_f32.to_bits(), Ordering::Release);
        drop(stale);
        assert_eq!(meter.heights(&tx, &state, true, now + FRAME), [REST; 4]);
        let AudioRequest::Peak(second) = rx.try_recv().unwrap() else {
            panic!()
        };
        assert_eq!(&*second.endpoint, "B");
        second.reply.store(1_f32.to_bits(), Ordering::Release);
        drop(second);
        assert_eq!(
            meter.heights(&tx, &state, true, now + FRAME * 12),
            [REST; 4]
        );
    }
}
