//! Reactive rim for the player. A private worker reads only the default multimedia
//! output. The UI shares a single replaceable set of levels, never sample data.
mod bands;

use bands::{Bands, Encoding};
use std::sync::{Arc, Mutex, Weak};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::Win32::{
    Media::{
        Audio::{
            AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY, AUDCLNT_BUFFERFLAGS_SILENT,
            AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, IAudioCaptureClient,
            IAudioClient, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, WAVE_FORMAT_PCM,
            WAVEFORMATEX, WAVEFORMATEXTENSIBLE, eMultimedia, eRender,
        },
        KernelStreaming::{KSDATAFORMAT_SUBTYPE_PCM, WAVE_FORMAT_EXTENSIBLE},
        Multimedia::{KSDATAFORMAT_SUBTYPE_IEEE_FLOAT, WAVE_FORMAT_IEEE_FLOAT},
    },
    System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoTaskMemFree, CoUninitialize,
    },
};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Levels {
    pub bass: f32,
    pub mid: f32,
    pub treble: f32,
    pub volume: f32,
}

const EXPIRE: Duration = Duration::from_millis(220);
const LEASE: Duration = Duration::from_millis(450);
const CHECK_DEVICE: Duration = Duration::from_millis(400);
const POLL: Duration = Duration::from_millis(10);

struct Slot {
    requested: Instant,
    frame: Option<(Instant, Levels)>,
}

impl Slot {
    fn read(&mut self, now: Instant) -> Option<Levels> {
        if now.saturating_duration_since(self.requested) >= LEASE {
            self.frame = None;
        }
        self.requested = now;
        let (at, levels) = self.frame?;
        (now.saturating_duration_since(at) < EXPIRE).then_some(levels)
    }
}

struct Listener {
    slot: Arc<Mutex<Slot>>,
    handle: JoinHandle<()>,
}

#[derive(Default)]
pub(crate) struct Spectrum {
    listener: Option<Listener>,
    retry: Option<Instant>,
}

impl Spectrum {
    pub fn sample(&mut self, now: Instant, enabled: bool) -> Option<Levels> {
        if !enabled {
            // The worker has only a weak reference. Dropping the last owner
            // cancels it without waiting for any pending COM calls.
            self.listener = None;
            self.retry = None;
            return None;
        }
        if self
            .listener
            .as_ref()
            .is_some_and(|l| l.handle.is_finished())
        {
            self.listener = None;
        }
        if self.listener.is_none() {
            if self.retry.is_some_and(|at| now < at) {
                return None;
            }
            self.retry = Some(now + Duration::from_secs(3));
            let slot = Arc::new(Mutex::new(Slot {
                requested: now,
                frame: None,
            }));
            let sink = Arc::downgrade(&slot);
            let handle = thread::Builder::new()
                .name("lunokray-spectrum".into())
                .spawn(move || {
                    let _ = listen(&sink);
                })
                .ok()?;
            self.listener = Some(Listener { slot, handle });
        }
        self.listener.as_ref()?.slot.try_lock().ok()?.read(now)
    }
}

type Sink = Weak<Mutex<Slot>>;

fn wanted(sink: &Sink) -> bool {
    sink.upgrade()
        .is_some_and(|slot| slot.lock().is_ok_and(|s| s.requested.elapsed() < LEASE))
}

struct Apartment;

impl Apartment {
    fn enter() -> Option<Self> {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .ok()?;
        Some(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

fn output(devices: &IMMDeviceEnumerator) -> Option<IMMDevice> {
    unsafe { devices.GetDefaultAudioEndpoint(eRender, eMultimedia) }.ok()
}

fn listen(sink: &Sink) -> Option<()> {
    let _apartment = Apartment::enter()?;
    let devices: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER) }.ok()?;
    while wanted(sink) {
        let endpoint = output(&devices)?;
        let id = crate::outputs::device_id(&endpoint)?;
        let mut stream = Stream::prepare(&endpoint)?;
        if !wanted(sink) {
            break;
        }
        unsafe { stream.client.Start() }.ok()?;
        let mut checked = Instant::now();
        let mut received = None;
        let mut tick = checked;
        while wanted(sink) {
            if checked.elapsed() >= CHECK_DEVICE {
                if crate::outputs::device_id(&output(&devices)?)? != id {
                    sink.upgrade()?.lock().ok()?.frame = None;
                    break; // Drop the previous client and all of its filter state.
                }
                checked = Instant::now();
                if !wanted(sink) {
                    break;
                }
            }
            let packet = stream.drain()?;
            let now = Instant::now();
            if packet {
                received = Some(now);
            } else if received.is_some_and(|at| now.duration_since(at) > POLL * 3) {
                // Some drivers simply stop submitting packets during silence.
                stream.bands.silence(now.duration_since(tick).as_secs_f32());
            }
            tick = now;
            // No packets at startup or a stalled client should leave the endpoint
            // peak fallback available. A real SILENT packet is a valid zero.
            let fresh = received.is_some_and(|at| now.duration_since(at) < LEASE);
            sink.upgrade()?.lock().ok()?.frame = fresh.then_some((now, stream.bands.levels));
            thread::park_timeout(POLL);
        }
    }
    Some(())
}

struct Stream {
    // Drop the service before its client, on the same thread that obtained it.
    reader: IAudioCaptureClient,
    client: IAudioClient,
    capacity: u32,
    bands: Bands,
}

impl Drop for Stream {
    fn drop(&mut self) {
        let _ = unsafe { self.client.Stop() };
    }
}

impl Stream {
    fn prepare(endpoint: &IMMDevice) -> Option<Self> {
        let client: IAudioClient = unsafe { endpoint.Activate(CLSCTX_INPROC_SERVER, None) }.ok()?;
        let mix = unsafe { client.GetMixFormat() }.ok()?;
        // Use the device's exact mix format. No resampling or device settings.
        let bands = unsafe { parse_format(mix) }.and_then(|bands| {
            unsafe {
                client.Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    AUDCLNT_STREAMFLAGS_LOOPBACK,
                    800_000, // 80 ms of server-side capacity for scheduler jitter
                    0,
                    mix,
                    None,
                )
            }
            .ok()?;
            Some(bands)
        });
        unsafe { CoTaskMemFree(Some(mix.cast())) };
        let bands = bands?;
        let capacity = unsafe { client.GetBufferSize() }.ok()?;
        if capacity == 0 || capacity as usize > isize::MAX as usize / bands.stride() {
            return None;
        }
        let reader = unsafe { client.GetService() }.ok()?;
        Some(Self {
            reader,
            client,
            capacity,
            bands,
        })
    }

    fn drain(&mut self) -> Option<bool> {
        let mut received = false;
        // Bound each pass even if the driver supplies many short packets.
        for _ in 0..24 {
            if unsafe { self.reader.GetNextPacketSize() }.ok()? == 0 {
                break;
            }
            let mut data = std::ptr::null_mut();
            let (mut frames, mut flags) = (0, 0);
            unsafe {
                self.reader
                    .GetBuffer(&mut data, &mut frames, &mut flags, None, None)
            }
            .ok()?;
            if frames == 0 {
                break;
            } // AUDCLNT_S_BUFFER_EMPTY
            if flags & AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY.0 as u32 != 0 {
                self.bands.reset();
            }
            let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
            let valid = frames <= self.capacity && (silent || !data.is_null());
            if valid {
                if silent {
                    self.bands.silent_frames(frames);
                } else {
                    // WASAPI owns exactly these frames until ReleaseBuffer. The
                    // slice is borrowed in place and never escapes this block.
                    let len = frames as usize * self.bands.stride();
                    let bytes = unsafe { std::slice::from_raw_parts(data, len) };
                    self.bands.packet(bytes);
                }
            }
            unsafe { self.reader.ReleaseBuffer(frames) }.ok()?;
            if !valid {
                return None;
            }
            received = true;
        }
        Some(received)
    }
}

// SAFETY: mix is from GetMixFormat, including its cbSize extension bytes.
unsafe fn parse_format(mix: *const WAVEFORMATEX) -> Option<Bands> {
    let f = unsafe { mix.as_ref() }?;
    let mut tag = u32::from(f.wFormatTag);
    if tag == WAVE_FORMAT_EXTENSIBLE {
        if usize::from(f.cbSize) < size_of::<WAVEFORMATEXTENSIBLE>() - size_of::<WAVEFORMATEX>() {
            return None;
        }
        let sub = unsafe { (*mix.cast::<WAVEFORMATEXTENSIBLE>()).SubFormat };
        tag = if sub == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT {
            WAVE_FORMAT_IEEE_FLOAT
        } else if sub == KSDATAFORMAT_SUBTYPE_PCM {
            WAVE_FORMAT_PCM
        } else {
            return None;
        };
    }
    let kind = match (tag, f.wBitsPerSample) {
        (WAVE_FORMAT_IEEE_FLOAT, 32) => Encoding::Float,
        (WAVE_FORMAT_PCM, 16) => Encoding::Pcm16,
        (WAVE_FORMAT_PCM, 24) => Encoding::Pcm24,
        (WAVE_FORMAT_PCM, 32) => Encoding::Pcm32,
        _ => return None,
    };
    Bands::new(
        f.nSamplesPerSec,
        f.nChannels.into(),
        kind,
        f.nBlockAlign.into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // Start the Windows mixer without playing a sound, touching volume
    // controls or requiring a media session. Only count fresh updates.
    #[test]
    #[ignore = "requires a shared Windows audio output"]
    fn silent_loopback_start_and_stop() {
        use windows::Win32::Media::Audio::IAudioRenderClient;
        let _apartment = Apartment::enter().unwrap();
        let devices: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER) }.unwrap();
        let endpoint = output(&devices).unwrap();
        let client: IAudioClient =
            unsafe { endpoint.Activate(CLSCTX_INPROC_SERVER, None) }.unwrap();
        let render: IAudioRenderClient = unsafe {
            let mix = client.GetMixFormat().unwrap();
            let init = client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 800_000, 0, mix, None);
            CoTaskMemFree(Some(mix.cast()));
            init.unwrap();
            client.GetService().unwrap()
        };
        let capacity = unsafe { client.GetBufferSize() }.unwrap();
        let fill = || unsafe {
            let frames = capacity.saturating_sub(client.GetCurrentPadding().unwrap());
            if frames > 0 {
                render.GetBuffer(frames).unwrap();
                render
                    .ReleaseBuffer(frames, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)
                    .unwrap();
            }
        };
        fill();
        unsafe { client.Start() }.unwrap();
        let mut spectrum = Spectrum::default();
        let mut updates = 0;
        let start = Instant::now();
        let mut last = None;
        while updates < 12 && start.elapsed() < Duration::from_secs(3) {
            fill();
            let frame = spectrum.sample(Instant::now(), true);
            if let Some(frame) = frame {
                assert!(
                    [frame.volume, frame.bass, frame.mid, frame.treble]
                        .into_iter()
                        .all(|v| (0.0..=1.0).contains(&v))
                );
                let time = spectrum
                    .listener
                    .as_ref()
                    .unwrap()
                    .slot
                    .lock()
                    .unwrap()
                    .frame
                    .map(|p| p.0);
                if time.is_some() && time != last {
                    updates += 1;
                    last = time;
                }
            }
            thread::sleep(POLL);
        }
        let lease = Arc::downgrade(&spectrum.listener.as_ref().unwrap().slot);
        assert!(spectrum.sample(Instant::now(), false).is_none());
        unsafe { client.Stop() }.unwrap();
        let finish = Instant::now();
        while lease.strong_count() > 0 && finish.elapsed() < Duration::from_secs(1) {
            thread::sleep(POLL);
        }
        assert!(lease.upgrade().is_none());
        assert_eq!(updates, 12);
    }

    #[test]
    fn disabled_never_opens_audio_and_stale_frames_expire() {
        let now = Instant::now();
        let mut spectrum = Spectrum::default();
        assert!(spectrum.sample(now, false).is_none());
        assert!(spectrum.listener.is_none());
        let levels = Levels {
            bass: 0.8,
            ..Levels::default()
        };
        let mut slot = Slot {
            requested: now,
            frame: Some((now, levels)),
        };
        assert_eq!(slot.read(now + POLL), Some(levels));
        assert_eq!(slot.read(now + EXPIRE), None);
        let owner = Arc::new(Mutex::new(slot));
        let sink = Arc::downgrade(&owner);
        assert!(wanted(&sink));
        drop(owner);
        assert!(!wanted(&sink));
    }

    #[test]
    fn accepts_valid_extensible_mix_only() {
        let mut mix = WAVEFORMATEXTENSIBLE {
            Format: WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_EXTENSIBLE as u16,
                nChannels: 2,
                nSamplesPerSec: 48000,
                nBlockAlign: 8,
                wBitsPerSample: 32,
                cbSize: 22,
                ..Default::default()
            },
            SubFormat: KSDATAFORMAT_SUBTYPE_IEEE_FLOAT,
            ..Default::default()
        };
        let check = |m: &WAVEFORMATEXTENSIBLE| {
            unsafe { parse_format(std::ptr::from_ref(m).cast()) }.is_some()
        };
        assert!(check(&mix));
        mix.SubFormat = Default::default();
        assert!(!check(&mix));
        mix.SubFormat = KSDATAFORMAT_SUBTYPE_PCM;
        assert!(check(&mix));
        mix.Format.cbSize = 0;
        assert!(!check(&mix));
    }

    #[test]
    #[ignore = "optional check of the default render endpoint without playback or reading packets"]
    fn prepare_default_output() {
        let _apartment = Apartment::enter().unwrap();
        let devices: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER) }.unwrap();
        let stream = Stream::prepare(&output(&devices).unwrap()).unwrap();
        assert!(stream.capacity > 0);
    }
}
