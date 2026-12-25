//! Native hardware audio (`voice_audio::Audio`) built on `cpal` and `rubato`.
//! Microphone recording runs capture setup (`Graph::ready`) before opening the input stream (`Graph::open`),
//! downmixes and resamples to 16 kHz mono PCM capped at 60 seconds, and releases the device on finish or drop.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use locust_core::{
    voice_audio::{Audio, AudioPeer, Playback, Recording, talk_runs_on},
    voice_capture::{Capture, Graph, Level, pcm},
    voice_greeting::GreetingPeer,
    voice_typing::{MAX_PCM_SAMPLES, SAMPLE_RATE},
};
#[cfg(any(target_os = "macos", test))]
use locust_core::voice_capture::CANCELLED;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, SyncSender},
};
use std::thread::{self, JoinHandle};

#[path = "voice_peer.rs"]
mod peer;
#[path = "voice_devices.rs"]
mod devices;
#[path = "voice_echo.rs"]
mod echo;
#[path = "voice_keep.rs"]
mod keep;
#[path = "voice_rtc.rs"]
mod rtc;
#[path = "voice_hello.rs"]
mod hello;

/// This computer, in the words `talk_runs_on` takes.
const PLATFORM: &str = if cfg!(target_os = "macos") {
    "darwin"
} else if cfg!(windows) {
    "win32"
} else {
    "linux"
};

/// What a recording is flushed with at a time, in samples of silence.
const RESAMPLE_CHUNK: usize = 1024;
const INPUT_CHANNEL_BOUND: usize = 64;

/// Pure downmix + resample pipeline converting interleaved `f32` audio at `src_rate` Hz (`channels` channels)
/// into 16 kHz mono `f32` samples for voice typing.
pub struct MicPipeline {
    channels: usize,
    src_rate: u32,
    mono: Vec<f32>,
    rate: devices::Rate,
    /// What the filter still has to give before the first sound that was recorded.
    early: usize,
    heard: usize,
    given: usize,
}

impl MicPipeline {
    pub fn new(src_rate: u32, channels: usize) -> Result<Self, String> {
        if src_rate == 0 || channels == 0 {
            return Err("Invalid microphone audio format.".into());
        }
        let rate = devices::Rate::new(src_rate, SAMPLE_RATE as u32)
            .map_err(|_| "Could not prepare microphone resampler.".to_owned())?;
        let early = rate.delay();
        Ok(Self { channels, src_rate, mono: Vec::new(), rate, early, heard: 0, given: 0 })
    }

    /// Downmix interleaved input samples to mono and emit all available 16 kHz mono samples.
    pub fn push(&mut self, interleaved: &[f32]) -> Vec<f32> {
        let inv = 1.0 / self.channels as f32;
        self.mono.clear();
        self.mono.extend(interleaved.chunks_exact(self.channels).map(|frame| frame.iter().sum::<f32>() * inv));
        self.heard += self.mono.len();
        let out = self.resampled();
        self.given += out.len();
        out
    }

    /// Flush any remaining buffered samples at the end of a recording.
    pub fn finish(&mut self) -> Vec<f32> {
        let whole = (self.heard as f64 * SAMPLE_RATE as f64 / f64::from(self.src_rate)).round() as usize;
        let left = whole.saturating_sub(self.given);
        let mut out = Vec::new();
        self.mono.clear();
        self.mono.resize(RESAMPLE_CHUNK, 0.0);
        while out.len() < left {
            out.extend(self.resampled());
        }
        out.truncate(left);
        self.given += left;
        out
    }

    fn resampled(&mut self) -> Vec<f32> {
        let mut out = Vec::new();
        self.rate.push(&self.mono, &mut out);
        let early = self.early.min(out.len());
        self.early -= early;
        out.drain(..early);
        out
    }
}

/// Append 16 kHz mono samples into `out` while enforcing the 60-second `MAX_PCM_SAMPLES` cap.
/// Returns `true` once the cap is reached.
pub fn push_capped(out: &mut Vec<f32>, chunk: &[f32]) -> bool {
    let room = MAX_PCM_SAMPLES.saturating_sub(out.len());
    let take = chunk.len().min(room);
    out.extend_from_slice(&chunk[..take]);
    out.len() >= MAX_PCM_SAMPLES
}

/// Run interleaved chunks through a `MicPipeline` with the 60-second cap and convert to 16-bit PCM.
#[cfg(test)]
fn collect_pcm(pipeline: &mut MicPipeline, chunks: &[&[f32]]) -> Vec<i16> {
    let mut mono_16k = Vec::new();
    for chunk in chunks {
        let out = pipeline.push(chunk);
        if push_capped(&mut mono_16k, &out) {
            return pcm(&mono_16k);
        }
    }
    let tail = pipeline.finish();
    push_capped(&mut mono_16k, &tail);
    pcm(&mono_16k)
}

/// VoiceButton.tsx's words when the microphone could not be had (refused, missing or busy): Electron says the same
/// sentence for each, since the person's next step is the same.
pub const MIC_REFUSED: &str =
    "Voice typing could not finish. Your message is unchanged; check microphone access and try again.";

fn map_cpal_error(_err: &cpal::Error) -> String {
    MIC_REFUSED.into()
}

/// Whether the system lets Locust have the microphone, asked before any device opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Allowed,
    #[cfg(any(target_os = "macos", test))]
    Denied,
    /// The person pressed Escape while the system was still asking.
    #[cfg(any(target_os = "macos", test))]
    Cancelled,
}

/// macOS: AVCaptureDevice's authorization for audio. Not yet asked, it asks (the system prompt, with Info.plist's
/// NSMicrophoneUsageDescription) and waits for the answer or a cancel; denied or restricted is refused at once, so a
/// refused microphone is said instead of recording silence.
#[cfg(target_os = "macos")]
fn system_access(cancel: &AtomicBool) -> Access {
    use objc2::runtime::Bool;
    use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
    let Some(audio) = (unsafe { AVMediaTypeAudio }) else {
        return Access::Denied;
    };
    let status = unsafe { AVCaptureDevice::authorizationStatusForMediaType(audio) };
    if status == AVAuthorizationStatus::Authorized {
        return Access::Allowed;
    }
    if status != AVAuthorizationStatus::NotDetermined {
        return Access::Denied;
    }
    let (send, answer) = mpsc::channel::<bool>();
    let send = Mutex::new(send);
    let handler = block2::RcBlock::new(move |granted: Bool| {
        if let Ok(send) = send.lock() {
            let _ = send.send(granted.as_bool());
        }
    });
    unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(audio, &handler) };
    loop {
        if cancel.load(Ordering::Acquire) {
            return Access::Cancelled;
        }
        match answer.recv_timeout(std::time::Duration::from_millis(100)) {
            Ok(true) => return Access::Allowed,
            Ok(false) | Err(mpsc::RecvTimeoutError::Disconnected) => return Access::Denied,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

/// Elsewhere the device's own refusal (cpal's error) is what says the microphone was refused.
#[cfg(not(target_os = "macos"))]
fn system_access(_cancel: &AtomicBool) -> Access {
    Access::Allowed
}

/// The collector a device's graph hands its 16 kHz samples to, and the flag that stops it.
#[derive(Clone, Default)]
pub struct Collector {
    stop: Arc<AtomicBool>,
    samples: Arc<Mutex<Option<JoinHandle<Vec<i16>>>>>,
}

type AccessCheck = Box<dyn Fn(&AtomicBool) -> Access + Send + Sync>;
type Device = Box<dyn Fn(&Collector) -> Result<Box<dyn Graph>, String> + Send + Sync>;

/// The default input device through cpal, as a capture graph: nothing opens until `Graph::open`.
fn cpal_device(collector: &Collector) -> Result<Box<dyn Graph>, String> {
    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .ok_or_else(|| MIC_REFUSED.to_owned())?;
    let config = device
        .default_input_config()
        .map_err(|err| map_cpal_error(&err))?;
    Ok(Box::new(CpalGraph {
        device,
        config,
        stop: collector.stop.clone(),
        sender: None,
        collector: collector.samples.clone(),
        stream: None,
    }))
}

/// What the microphone's stream calls with each error: it ends the recording if no more sound will come. A late buffer
/// loses a moment and no more.
fn ends_recording(stop: Arc<AtomicBool>) -> impl Fn(cpal::Error) + Send + 'static {
    move |why| if devices::stops_the_sound(why.kind()) { stop.store(true, Ordering::Release) }
}

struct CpalGraph {
    device: cpal::Device,
    config: cpal::SupportedStreamConfig,
    stop: Arc<AtomicBool>,
    sender: Option<SyncSender<Vec<f32>>>,
    collector: Arc<Mutex<Option<JoinHandle<Vec<i16>>>>>,
    stream: Option<cpal::Stream>,
}

impl Graph for CpalGraph {
    fn ready(&mut self) -> Result<(), String> {
        let channels = usize::from(self.config.channels());
        let src_rate = self.config.sample_rate();
        let mut pipeline = MicPipeline::new(src_rate, channels)?;
        let (tx, rx): (SyncSender<Vec<f32>>, Receiver<Vec<f32>>) =
            mpsc::sync_channel(INPUT_CHANNEL_BOUND);
        let stop = self.stop.clone();
        let handle = thread::spawn(move || {
            let mut mono_16k = Vec::new();
            while let Ok(chunk) = rx.recv() {
                let resampled = pipeline.push(&chunk);
                if push_capped(&mut mono_16k, &resampled) {
                    stop.store(true, Ordering::Release);
                    break;
                }
                if stop.load(Ordering::Acquire) {
                    break;
                }
            }
            let tail = pipeline.finish();
            push_capped(&mut mono_16k, &tail);
            pcm(&mono_16k)
        });
        self.sender = Some(tx);
        if let Ok(mut slot) = self.collector.lock() {
            *slot = Some(handle);
        }
        Ok(())
    }

    fn open(&mut self) -> Result<(), String> {
        let tx = self
            .sender
            .clone()
            .ok_or_else(|| "Microphone capture was not prepared.".to_owned())?;
        let stop = self.stop.clone();
        let stream_config: cpal::StreamConfig = self.config.clone().into();
        let err_fn = ends_recording(stop.clone());
        let stream = match self.config.sample_format() {
            cpal::SampleFormat::F32 => self.device.build_input_stream(
                stream_config,
                move |data: &[f32], _| {
                    if !stop.load(Ordering::Acquire) {
                        let _ = tx.try_send(data.to_vec());
                    }
                },
                err_fn,
                None,
            ),
            cpal::SampleFormat::I16 => self.device.build_input_stream(
                stream_config,
                move |data: &[i16], _| {
                    if !stop.load(Ordering::Acquire) {
                        let samples: Vec<f32> =
                            data.iter().map(|&s| f32::from(s) / 32_768.0).collect();
                        let _ = tx.try_send(samples);
                    }
                },
                err_fn,
                None,
            ),
            cpal::SampleFormat::U16 => self.device.build_input_stream(
                stream_config,
                move |data: &[u16], _| {
                    if !stop.load(Ordering::Acquire) {
                        let samples: Vec<f32> = data
                            .iter()
                            .map(|&s| (f32::from(s) - 32_768.0) / 32_768.0)
                            .collect();
                        let _ = tx.try_send(samples);
                    }
                },
                err_fn,
                None,
            ),
            _ => return Err("Unsupported microphone sample format.".into()),
        }
        .map_err(|err| map_cpal_error(&err))?;
        stream.play().map_err(|err| map_cpal_error(&err))?;
        self.stream = Some(stream);
        Ok(())
    }

    fn close(&mut self) {
        self.stop.store(true, Ordering::Release);
        // Drop the cpal stream first so the OS releases the microphone immediately.
        self.stream.take();
        self.sender.take();
    }
}

struct NativeRecording {
    capture: Option<Capture>,
    collector: Collector,
}

impl Drop for NativeRecording {
    fn drop(&mut self) {
        // Tell the collector to stop; `capture`, the first field, is dropped right after this, which closes the stream.
        self.collector.stop.store(true, Ordering::Release);
    }
}

impl Recording for NativeRecording {
    fn finish(mut self: Box<Self>) -> Result<Vec<i16>, String> {
        self.collector.stop.store(true, Ordering::Release);
        // Dropping Capture closes the cpal stream and drops the channel sender so the collector exits.
        self.capture.take();
        let handle = self
            .collector
            .samples
            .lock()
            .ok()
            .and_then(|mut slot| slot.take());
        match handle {
            Some(join) => join
                .join()
                .map_err(|_| "Voice typing could not finish recording.".to_owned()),
            None => Ok(Vec::new()),
        }
    }
}

/// Platform audio implementation backed by `cpal` and `rubato`: the system's permission, then the default input.
pub struct NativeAudio {
    access: AccessCheck,
    device: Device,
    peer: Option<peer::Factory>,
    call_devices: Box<dyn peer::Devices>,
}

impl Default for NativeAudio {
    fn default() -> Self {
        Self::new()
    }
}

impl NativeAudio {
    pub fn new() -> Self {
        Self {
            access: Box::new(system_access),
            device: Box::new(cpal_device),
            peer: call_peer(PLATFORM),
            call_devices: Box::<devices::CpalDevices>::default(),
        }
    }

    /// The same recorder over a stand-in permission and device (tests: no microphone is needed).
    #[cfg(test)]
    fn with(access: AccessCheck, device: Device) -> Self {
        Self { access, device, ..Self::new() }
    }

    /// The app's own audio where no call can be placed (Linux): it records and plays, and has nothing to call with.
    #[cfg(test)]
    pub(crate) fn without_calls() -> Self {
        Self { peer: None, ..Self::new() }
    }
}

/// What a call is placed with, on the platforms Electron places one from (shared/voice-call.ts:73-78 `talkRunsOn`).
fn call_peer(platform: &str) -> Option<peer::Factory> {
    talk_runs_on(platform).then(|| Box::new(rtc::open) as peer::Factory)
}

impl Audio for NativeAudio {
    fn record(&self, cancel: &AtomicBool) -> Result<Box<dyn Recording>, String> {
        match (self.access)(cancel) {
            Access::Allowed => {}
            #[cfg(any(target_os = "macos", test))]
            Access::Denied => return Err(MIC_REFUSED.into()),
            #[cfg(any(target_os = "macos", test))]
            Access::Cancelled => return Err(CANCELLED.into()),
        }
        let collector = Collector::default();
        let graph = (self.device)(&collector)?;
        let level = Arc::new(Mutex::new(Level::default()));
        // Capture::start enforces Graph::ready() before Graph::open() and closes on cancel or error.
        let capture = Capture::start(graph, cancel, level)?;
        Ok(Box::new(NativeRecording {
            capture: Some(capture),
            collector,
        }))
    }

    fn call(&self, cancel: &AtomicBool) -> Result<Box<dyn AudioPeer>, String> {
        peer::check_cancel(cancel)?;
        let factory = self.peer.as_ref().ok_or(peer::UNAVAILABLE)?;
        match (self.access)(cancel) {
            Access::Allowed => {}
            #[cfg(any(target_os = "macos", test))]
            Access::Denied => return Err(peer::CANNOT_START.into()),
            #[cfg(any(target_os = "macos", test))]
            Access::Cancelled => return Err(peer::CANCELLED.into()),
        }
        peer::check_cancel(cancel)?;
        let transport = factory(cancel)?;
        peer::open(transport, self.call_devices.as_ref(), cancel)
    }

    fn can_call(&self) -> bool {
        self.peer.is_some()
    }

    fn greeting(&self, hello: &[u8], cancel: &AtomicBool) -> Result<Box<dyn GreetingPeer>, String> {
        peer::check_cancel(cancel)?;
        let factory = self.peer.as_ref().ok_or(peer::UNAVAILABLE)?;
        hello::open(factory(cancel)?, self.call_devices.as_ref(), hello, cancel)
    }

    fn prepare_play(&self, audio: &[u8], cancel: Arc<AtomicBool>) -> Result<Box<dyn Playback>, String> {
        crate::voice_hw_play::play_audio(audio, cancel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use locust_core::voice_typing::{valid_wav, wav};
    use std::f32::consts::TAU;

    // The 60-second cap stops the recording, not only trims it: push_capped says "full" exactly when the cap is
    // reached, which is what makes the collector stop the microphone (merge check, Voice 3).
    #[test]
    fn the_sixty_second_cap_says_full_once_reached_and_keeps_nothing_past_it() {
        let mut out = Vec::new();
        assert!(!push_capped(&mut out, &vec![0.0; MAX_PCM_SAMPLES - 1]), "a sample short of the cap is not full");
        assert!(push_capped(&mut out, &[0.0, 0.0, 0.0]), "reaching the cap is full");
        assert_eq!(out.len(), MAX_PCM_SAMPLES, "and nothing past the cap is kept");
        assert!(push_capped(&mut out, &[0.0]), "still full after");
        assert_eq!(out.len(), MAX_PCM_SAMPLES);
    }

    fn sine_interleaved(rate: u32, channels: usize, seconds: f32, freq: f32) -> Vec<f32> {
        let frames = (rate as f32 * seconds).round() as usize;
        let mut out = Vec::with_capacity(frames * channels);
        for i in 0..frames {
            let sample = (TAU * freq * (i as f32) / (rate as f32)).sin() * 0.5;
            for _ in 0..channels {
                out.push(sample);
            }
        }
        out
    }

    #[test]
    fn resamples_48khz_stereo_to_16khz_mono_valid_wav() {
        let stereo = sine_interleaved(48_000, 2, 1.0, 440.0);
        let mut pipeline = MicPipeline::new(48_000, 2).unwrap();
        let chunks: Vec<&[f32]> = stereo.chunks(4096).collect();
        let samples = collect_pcm(&mut pipeline, &chunks);
        // 1 second at 16 kHz = 16,000 samples (allow small filter delay/rounding tolerance).
        assert!(
            (samples.len() as isize - SAMPLE_RATE as isize).abs() <= 256,
            "expected ~{SAMPLE_RATE} samples, got {}",
            samples.len()
        );
        assert!(samples.iter().any(|&s| s.abs() > 1_000));
        let bytes = wav(&samples).unwrap();
        assert!(valid_wav(&bytes));
    }

    #[test]
    fn resamples_44100hz_mono_to_16khz_mono_valid_wav() {
        let mono = sine_interleaved(44_100, 1, 1.0, 440.0);
        let mut pipeline = MicPipeline::new(44_100, 1).unwrap();
        let chunks: Vec<&[f32]> = mono.chunks(2048).collect();
        let samples = collect_pcm(&mut pipeline, &chunks);
        assert!(
            (samples.len() as isize - SAMPLE_RATE as isize).abs() <= 256,
            "expected ~{SAMPLE_RATE} samples, got {}",
            samples.len()
        );
        assert!(samples.iter().any(|&s| s.abs() > 1_000));
        let bytes = wav(&samples).unwrap();
        assert!(valid_wav(&bytes));
    }

    // Sound above 8 kHz has no place in 16 kHz: kept, it comes back as a wrong note, or as hiss over the words.
    #[test]
    fn a_tone_too_high_for_voice_typing_is_not_heard_as_another() {
        let rms = |pcm: &[i16]| (pcm.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / pcm.len() as f64).sqrt();
        for rate in [24_000, 44_100, 48_000, 96_000] {
            let heard = |freq: f32| {
                let tone = sine_interleaved(rate, 1, 1.0, freq);
                let mut pipeline = MicPipeline::new(rate, 1).unwrap();
                rms(&collect_pcm(&mut pipeline, &tone.chunks(500).collect::<Vec<_>>())[1_000..15_000])
            };
            let voice = heard(440.0);
            assert!((voice - 0.5 * 32_767.0 / 2f64.sqrt()).abs() < 200.0, "{rate} Hz: 440 Hz at {voice:.0}");
            for freq in [9_500.0, 11_000.0, 15_000.0, 20_000.0] {
                if freq < rate as f32 / 2.0 {
                    let left = heard(freq);
                    assert!(left < voice / 300.0, "{rate} Hz: {freq} Hz came out at {left:.0} beside a voice at {voice:.0}");
                }
            }
            assert!((heard(6_000.0) - voice).abs() < 200.0, "{rate} Hz: 6 kHz is still the voice's");
        }
    }

    // The first word is not late and the last one not cut, however the device cuts its buffers.
    #[test]
    fn a_recording_is_as_long_as_it_was_and_starts_when_it_did() {
        for (rate, buffer) in [(48_000, 512), (48_000, 4_800), (44_100, 441), (44_100, 1_023), (8_000, 100), (24_000, 7)] {
            for frames in [rate as usize, rate as usize + 311, 50] {
                let click = (frames / 2).min(rate as usize / 4);
                let mut sound = vec![0.0f32; frames];
                sound[click] = 1.0;
                sound[frames - 1] = 1.0;
                let mut pipeline = MicPipeline::new(rate, 1).unwrap();
                let mut heard = Vec::new();
                sound.chunks(buffer).for_each(|chunk| heard.extend(pipeline.push(chunk)));
                heard.extend(pipeline.finish());
                let at = |frame: usize| (frame as f64 * SAMPLE_RATE as f64 / f64::from(rate)).round() as usize;
                assert_eq!(heard.len(), at(frames), "{rate} Hz by {buffer}, {frames} frames");
                if frames > 400 {
                    let first = &heard[..heard.len() - at(200)];
                    let loudest = (0..first.len()).max_by(|a, b| first[*a].abs().total_cmp(&first[*b].abs())).unwrap();
                    assert!(loudest.abs_diff(at(click)) <= 1, "{rate} Hz by {buffer}: at {loudest}, not {}", at(click));
                    assert!(heard[heard.len() - 2..].iter().any(|v| v.abs() > 0.1), "{rate} Hz by {buffer}: the end is cut");
                }
            }
        }
    }

    // `cpal` calls it an error too when a busy Mac hands a buffer over late, and the words said after it were lost.
    #[test]
    fn a_late_buffer_does_not_end_a_recording_and_a_lost_microphone_does() {
        use cpal::ErrorKind::{DeviceNotAvailable, RealtimeDenied, StreamInvalidated, Xrun};
        for (kind, ends) in [(Xrun, false), (RealtimeDenied, false), (DeviceNotAvailable, true), (StreamInvalidated, true)] {
            let stop = Arc::new(AtomicBool::new(false));
            ends_recording(stop.clone())(kind.into());
            assert_eq!(stop.load(Ordering::Acquire), ends, "{kind:?}");
        }
    }

    #[test]
    fn downmix_averages_stereo_channels() {
        let mut pipeline = MicPipeline::new(16_000, 2).unwrap();
        // Left = 1.0, Right = -1.0 -> average 0.0; Left = 0.8, Right = 0.2 -> average 0.5.
        let samples = collect_pcm(&mut pipeline, &[&[1.0, -1.0, 0.8, 0.2]]);
        assert_eq!(samples.len(), 2);
        assert_eq!(samples[0], 0);
        assert!((samples[1] - 16_384).abs() <= 2);
    }

    #[test]
    fn caps_recording_at_sixty_seconds_and_produces_valid_wav() {
        let mut pipeline = MicPipeline::new(16_000, 1).unwrap();
        // Use a chunk size that does not divide MAX_PCM_SAMPLES so the cap must truncate mid-chunk.
        let chunk = vec![0.25f32; SAMPLE_RATE + 137];
        let chunks: Vec<&[f32]> = (0..65).map(|_| chunk.as_slice()).collect();
        let samples = collect_pcm(&mut pipeline, &chunks);
        assert_eq!(samples.len(), MAX_PCM_SAMPLES);
        let bytes = wav(&samples).unwrap();
        assert!(valid_wav(&bytes));
    }

    #[test]
    fn rejects_zero_rate_or_channels() {
        assert!(MicPipeline::new(0, 1).is_err());
        assert!(MicPipeline::new(48_000, 0).is_err());
    }

    /// What the stand-in device was asked to do, in order.
    type Seen = Arc<Mutex<Vec<&'static str>>>;

    /// A stand-in microphone: its graph hands back `samples` once closed, and its open can refuse or be granted
    /// after an Escape.
    struct FakeGraph {
        seen: Seen,
        collector: Collector,
        samples: Vec<i16>,
        open: Result<(), String>,
        escape_on_open: Option<Arc<AtomicBool>>,
    }

    impl Graph for FakeGraph {
        fn ready(&mut self) -> Result<(), String> {
            self.seen.lock().unwrap().push("ready");
            let samples = self.samples.clone();
            let stop = self.collector.stop.clone();
            *self.collector.samples.lock().unwrap() = Some(thread::spawn(move || {
                while !stop.load(Ordering::Acquire) {
                    thread::yield_now();
                }
                samples
            }));
            Ok(())
        }
        fn open(&mut self) -> Result<(), String> {
            self.seen.lock().unwrap().push("open");
            if let Some(escape) = &self.escape_on_open {
                escape.store(true, Ordering::Release);
            }
            self.open.clone()
        }
        fn close(&mut self) {
            self.seen.lock().unwrap().push("close");
        }
    }

    fn stand_in(access: Access, open: Result<(), String>, escape_on_open: Option<Arc<AtomicBool>>) -> (NativeAudio, Seen) {
        let seen: Seen = Arc::default();
        let device_seen = seen.clone();
        let audio = NativeAudio::with(
            Box::new(move |_| access),
            Box::new(move |collector| {
                device_seen.lock().unwrap().push("device");
                Ok(Box::new(FakeGraph {
                    seen: device_seen.clone(),
                    collector: collector.clone(),
                    samples: vec![1, -1, 2],
                    open: open.clone(),
                    escape_on_open: escape_on_open.clone(),
                }) as Box<dyn Graph>)
            }),
        );
        (audio, seen)
    }

    // case: readies the graph before opening audio and stops tracks, context, and port
    #[test]
    fn the_recorder_readies_before_it_opens_and_closes_once_when_finished() {
        let (audio, seen) = stand_in(Access::Allowed, Ok(()), None);
        let cancel = AtomicBool::new(false);
        let recording = audio.record(&cancel).unwrap();
        assert_eq!(*seen.lock().unwrap(), ["device", "ready", "open"]);
        assert_eq!(recording.finish().unwrap(), [1, -1, 2]);
        assert_eq!(*seen.lock().unwrap(), ["device", "ready", "open", "close"]);
    }

    // case: closes the audio graph when microphone access is denied
    #[test]
    fn a_refused_microphone_is_said_in_electrons_words_and_opens_nothing() {
        let (audio, seen) = stand_in(Access::Denied, Ok(()), None);
        let refused = audio.record(&AtomicBool::new(false)).err().unwrap();
        assert_eq!(refused, "Voice typing could not finish. Your message is unchanged; check microphone access and try again.");
        assert!(seen.lock().unwrap().is_empty(), "the device was touched after the system refused it");
        // The device itself refusing (cpal's error) closes what was readied.
        let (audio, seen) = stand_in(Access::Allowed, Err(MIC_REFUSED.into()), None);
        assert_eq!(audio.record(&AtomicBool::new(false)).err().unwrap(), MIC_REFUSED);
        assert_eq!(*seen.lock().unwrap(), ["device", "ready", "open", "close"]);
    }

    // case: stops even a device granted after Escape while its prompt was pending
    #[test]
    fn a_microphone_granted_after_escape_is_closed_and_nothing_is_recorded() {
        let cancel = Arc::new(AtomicBool::new(false));
        let (audio, seen) = stand_in(Access::Allowed, Ok(()), Some(cancel.clone()));
        let refused = audio.record(&cancel).err().unwrap();
        assert_eq!(refused, CANCELLED);
        assert_eq!(*seen.lock().unwrap(), ["device", "ready", "open", "close"]);
        // Escape while the system was still asking opens no device at all.
        let (audio, seen) = stand_in(Access::Cancelled, Ok(()), None);
        assert_eq!(audio.record(&AtomicBool::new(true)).err().unwrap(), CANCELLED);
        assert!(seen.lock().unwrap().is_empty());
    }

    // case: cancel returns no WAV and clears RMS
    #[test]
    fn a_cancelled_recording_closes_the_microphone_once() {
        let (audio, seen) = stand_in(Access::Allowed, Ok(()), None);
        let recording = audio.record(&AtomicBool::new(false)).unwrap();
        drop(recording);
        assert_eq!(*seen.lock().unwrap(), ["device", "ready", "open", "close"]);
    }

    #[test]
    fn talk_call_returns_plain_not_here_yet_error() {
        let audio = NativeAudio::without_calls();
        let cancel = AtomicBool::new(false);
        let err = audio.call(&cancel).err().unwrap();
        assert_eq!(err, "Talk is not here yet.");
        assert!(!audio.can_call(), "so it does not say it can");
    }

    // case: runs on Windows and a Mac, and not yet on Linux
    // Asks only; no microphone, socket or call is opened.
    #[test]
    fn the_apps_own_audio_can_place_a_call_where_electrons_can() {
        for (platform, can) in [("darwin", true), ("win32", true), ("linux", false), ("", false)] {
            assert_eq!(call_peer(platform).is_some(), can, "{platform}");
        }
        assert_eq!(NativeAudio::new().can_call(), cfg!(any(target_os = "macos", windows)));
    }
}

#[cfg(test)]
#[path = "voice_peer_tests.rs"]
mod peer_tests;
