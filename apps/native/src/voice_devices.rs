//! The Mac's or PC's own microphone and speaker for a call, through `cpal`, at whatever rate they already run.
//! A call's sound is 48 kHz mono; `Microphone` and `Speaker` stand between that and the device, and hold no device,
//! so the tests run them as they are.

use super::echo::{self, Canceller, Played};
use super::keep::{self, Stopped, TRIES};
use super::peer::{CANNOT_START, Devices, FRAME, Input, Output, RATE};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use locust_core::invariants::lock;
use rubato::{Fft, FixedSync, Resampler, audioadapter_buffers::direct::InterleavedSlice};
use std::sync::{Arc, Mutex};

/// A device is left at the rate it has: setting another one would change it for every app that uses it.
#[derive(Default)]
pub(super) struct CpalDevices {
    /// The call's microphone opens first, and leaves this for its speaker.
    played: Mutex<Option<Played>>,
}

impl Devices for CpalDevices {
    fn microphone(&self, input: Input) -> Result<Box<dyn Send>, String> {
        let give_up = input.fault();
        let side = Arc::new(Mutex::new(self.microphone_at(input, RATE, 1)?));
        let mut own = None;
        let open = move |tried, stopped: Stopped| {
            let host = cpal::default_host();
            let default = || host.default_input_device().and_then(|mic| mic.id().ok());
            let id = keep::microphone(own.clone(), default, tried).ok_or(())?;
            // By its name, the default one too: on a PC, `cpal` ends a stream of "the default microphone" when another
            // one becomes that.
            let mic = host.device_by_id(&id).ok_or(())?;
            // Read again each time: a headset that has just been asked for its microphone goes to another rate.
            let cfg = mic.default_input_config().map_err(|_| ())?;
            lock(&side).runs_at(cfg.sample_rate(), cfg.channels()).map_err(|_| ())?;
            let side = side.clone();
            let stream = match cfg.sample_format() {
                cpal::SampleFormat::F32 => input_stream(&mic, cfg, side, stopped, |v: f32| v),
                cpal::SampleFormat::I16 => {
                    input_stream(&mic, cfg, side, stopped, |v: i16| f32::from(v) / 32_768.0)
                }
                cpal::SampleFormat::U16 => input_stream(&mic, cfg, side, stopped, |v: u16| {
                    (f32::from(v) - 32_768.0) / 32_768.0
                }),
                _ => return Err(()),
            }
            .map_err(|_| ())?;
            stream.play().map_err(|_| ())?;
            own = Some(id);
            Ok(Box::new(stream) as Box<dyn Send>)
        };
        keep::keep(open, give_up, TRIES)
    }

    fn speaker(&self, output: Output) -> Result<Box<dyn Send>, String> {
        let give_up = output.fault();
        let side = Arc::new(Mutex::new(self.speaker_at(output, RATE, 1)?));
        let open = move |_tried, stopped: Stopped| {
            // Whichever is the default now. With none at all, one may be on its way.
            let speaker = cpal::default_host().default_output_device().ok_or(())?;
            let cfg = speaker.default_output_config().map_err(|_| ())?;
            lock(&side).runs_at(cfg.sample_rate(), cfg.channels()).map_err(|_| ())?;
            let side = side.clone();
            let stream = match cfg.sample_format() {
                cpal::SampleFormat::F32 => output_stream(&speaker, cfg, side, stopped, |v| v),
                cpal::SampleFormat::I16 => {
                    output_stream(&speaker, cfg, side, stopped, |v| (v * 32_767.0) as i16)
                }
                cpal::SampleFormat::U16 => {
                    output_stream(&speaker, cfg, side, stopped, |v| (v * 32_767.0 + 32_768.0) as u16)
                }
                _ => return Err(()),
            }
            .map_err(|_| ())?;
            stream.play().map_err(|_| ())?;
            Ok(Box::new(stream) as Box<dyn Send>)
        };
        keep::keep(open, give_up, TRIES)
    }
}

impl CpalDevices {
    pub(super) fn microphone_at(&self, input: Input, rate: u32, channels: u16) -> Result<Microphone, String> {
        let (canceller, played) = echo::pair();
        *lock(&self.played) = Some(played);
        Microphone::new(input, rate, channels, Some(canceller))
    }

    pub(super) fn speaker_at(&self, output: Output, rate: u32, channels: u16) -> Result<Speaker, String> {
        Speaker::new(output, rate, channels, lock(&self.played).take())
    }
}

// The two sides outlive their devices, so what is known of the room's echo does too. One stream feeds a side at a time;
// a buffer that still meets the one before it is let go rather than waited for.
fn input_stream<T: cpal::SizedSample>(
    device: &cpal::Device,
    cfg: cpal::SupportedStreamConfig,
    side: Arc<Mutex<Microphone>>,
    stopped: Stopped,
    sample: impl Fn(T) -> f32 + Send + 'static,
) -> Result<cpal::Stream, cpal::Error> {
    device.build_input_stream(
        cfg.into(),
        move |data: &[T], info| {
            if let Ok(mut side) = side.try_lock() {
                side.heard(data, seconds(info.timestamp().capture), &sample);
            }
        },
        move |why| if stops_the_sound(why.kind()) { stopped.tell() },
        None,
    )
}

fn output_stream<T: cpal::SizedSample>(
    device: &cpal::Device,
    cfg: cpal::SupportedStreamConfig,
    side: Arc<Mutex<Speaker>>,
    stopped: Stopped,
    sample: impl Fn(f32) -> T + Send + 'static,
) -> Result<cpal::Stream, cpal::Error> {
    device.build_output_stream(
        cfg.into(),
        // `cpal` hands the buffer over silent.
        move |data: &mut [T], info| {
            if let Ok(mut side) = side.try_lock() {
                side.play(data, seconds(info.timestamp().playback), &sample);
            }
        },
        move |why| if stops_the_sound(why.kind()) { stopped.tell() },
        None,
    )
}

/// A time on the clock every device of this computer is timed by; none where the system gave none.
fn seconds(at: cpal::StreamInstant) -> Option<f64> {
    (at != cpal::StreamInstant::ZERO).then(|| at.as_nanos() as f64 / 1e9)
}

/// `cpal` also tells of a late buffer, of a speaker it has already followed to another device (headphones plugged in),
/// and of a thread the system would not hurry. The sound goes on after each, and so does the call.
pub(super) fn stops_the_sound(kind: cpal::ErrorKind) -> bool {
    use cpal::ErrorKind::{DeviceChanged, RealtimeDenied, Xrun};
    !matches!(kind, Xrun | DeviceChanged | RealtimeDenied)
}

/// From a device's own frames to the call's 48 kHz mono.
pub(super) struct Microphone {
    input: Input,
    channels: usize,
    rate: Rate,
    canceller: Option<Canceller>,
    mono: Vec<f32>,
    pcm: Vec<f32>,
    clean: Vec<f32>,
}

impl Microphone {
    pub(super) fn new(
        input: Input,
        rate: u32,
        channels: u16,
        canceller: Option<Canceller>,
    ) -> Result<Self, String> {
        Ok(Self {
            input,
            channels: usize::from(channels.max(1)),
            rate: Rate::new(rate, RATE)?,
            canceller,
            mono: Vec::new(),
            pcm: Vec::new(),
            clean: Vec::new(),
        })
    }

    /// Its device is another one now, or has another rate.
    pub(super) fn runs_at(&mut self, rate: u32, channels: u16) -> Result<(), String> {
        self.rate = Rate::new(rate, RATE)?;
        self.channels = usize::from(channels.max(1));
        Ok(())
    }

    /// `at` is when the first of `data` reached the microphone, if the device says.
    pub(super) fn heard<T: Copy>(&mut self, data: &[T], at: Option<f64>, sample: &impl Fn(T) -> f32) {
        let at = at.map(|at| at - self.rate.waits());
        let channels = self.channels as f32;
        self.mono.clear();
        self.mono.extend(
            data.chunks_exact(self.channels)
                .map(|frame| sound(frame.iter().map(|v| sample(*v)).sum::<f32>() / channels)),
        );
        self.pcm.clear();
        self.rate.push(&self.mono, &mut self.pcm);
        let Some(canceller) = self.canceller.as_mut() else {
            return self.input.samples(&self.pcm);
        };
        // While muted too, so it still knows the room when the person speaks again; `samples` lets nothing out.
        self.clean.clear();
        canceller.clean(&self.pcm, at, &mut self.clean);
        self.input.samples(&self.clean);
    }
}

/// From the call's 48 kHz mono to a device's own frames.
pub(super) struct Speaker {
    output: Output,
    channels: usize,
    rate: Rate,
    /// The device's own rate.
    device: f64,
    told: Option<Played>,
    pcm: Vec<f32>,
    /// At the device's rate, from `played` on.
    ready: Vec<f32>,
    played: usize,
}

impl Speaker {
    pub(super) fn new(
        output: Output,
        rate: u32,
        channels: u16,
        told: Option<Played>,
    ) -> Result<Self, String> {
        Ok(Self {
            output,
            channels: usize::from(channels.max(1)),
            rate: Rate::new(RATE, rate)?,
            device: f64::from(rate),
            told,
            pcm: Vec::new(),
            ready: Vec::new(),
            played: 0,
        })
    }

    /// Its device is another one now, or has another rate.
    pub(super) fn runs_at(&mut self, rate: u32, channels: u16) -> Result<(), String> {
        self.rate = Rate::new(RATE, rate)?;
        self.device = f64::from(rate);
        self.channels = usize::from(channels.max(1));
        self.ready.clear();
        self.played = 0;
        Ok(())
    }

    /// `at` is when the first of `data` will be played, if the device says.
    pub(super) fn play<T: Copy>(&mut self, data: &mut [T], at: Option<f64>, sample: &impl Fn(f32) -> T) {
        let frames = data.len() / self.channels;
        self.output.asked(self.rate.takes(frames));
        self.ready.drain(..self.played);
        self.played = 0;
        while self.ready.len() < frames {
            let wanted = self.rate.next_block(frames - self.ready.len());
            self.pcm.clear();
            self.pcm.extend((0..wanted).map(|_| sound(self.output.next())));
            if let Some(told) = self.told.as_mut() {
                told.tell(&self.pcm, at.map(|at| at + self.ready.len() as f64 / self.device));
            }
            self.rate.push(&self.pcm, &mut self.ready);
        }
        for frame in data.chunks_mut(self.channels) {
            let pcm = self.ready.get(self.played).copied().unwrap_or(0.0);
            self.played = (self.played + 1).min(self.ready.len());
            frame.fill(sample(sound(pcm)));
        }
    }
}

/// A sample a filter may keep: one that is not a number would stay in it for the rest of the call.
fn sound(sample: f32) -> f32 {
    if sample.is_finite() { sample.clamp(-1.0, 1.0) } else { 0.0 }
}

/// One channel from one rate to another. It keeps what a buffer leaves over, and the filter's own memory, so where the
/// device cuts its buffers is not heard. The same rate passes through untouched.
pub(super) struct Rate {
    from: f64,
    fft: Option<Fft<f32>>,
    waiting: Vec<f32>,
    block: Vec<f32>,
}

impl Rate {
    pub(super) fn new(from: u32, to: u32) -> Result<Self, String> {
        // About 10 ms at a time: half of that is the filter's delay.
        let fft = (from != to)
            .then(|| Fft::new(from as usize, to as usize, from.div_ceil(100) as usize, 1, FixedSync::Both))
            .transpose()
            .map_err(|_| CANNOT_START)?;
        let block = vec![0.0; fft.as_ref().map_or(0, Resampler::output_frames_max)];
        Ok(Self { from: f64::from(from), fft, waiting: Vec::with_capacity(2 * FRAME), block })
    }

    /// How many samples come out before the first one that went in.
    pub(super) fn delay(&self) -> usize {
        self.fft.as_ref().map_or(0, Resampler::output_delay)
    }

    /// How long before the next sample that goes in the next one to come out was heard, less the filter's own delay.
    fn waits(&self) -> f64 {
        self.waiting.len() as f64 / self.from
    }

    /// The input to give next when `wanted` samples are still missing from the output.
    fn next_block(&self, wanted: usize) -> usize {
        self.fft.as_ref().map_or(wanted, Resampler::input_frames_next)
    }

    /// The most input that `wanted` samples of output take.
    fn takes(&self, wanted: usize) -> usize {
        self.fft.as_ref().map_or(wanted, |fft| {
            wanted.div_ceil(fft.output_frames_next().max(1)) * fft.input_frames_next()
        })
    }

    pub(super) fn push(&mut self, pcm: &[f32], out: &mut Vec<f32>) {
        let Some(fft) = self.fft.as_mut() else {
            out.extend_from_slice(pcm);
            return;
        };
        self.waiting.extend_from_slice(pcm);
        let mut used = 0;
        while self.waiting.len() - used >= fft.input_frames_next() {
            let (take, room) = (fft.input_frames_next(), self.block.len());
            let (Ok(from), Ok(mut to)) = (
                InterleavedSlice::new(&self.waiting[used..used + take], 1, take),
                InterleavedSlice::new_mut(&mut self.block, 1, room),
            ) else {
                break;
            };
            let Ok((_, made)) = fft.process_into_buffer(&from, &mut to, None) else {
                break;
            };
            out.extend_from_slice(&self.block[..made]);
            used += take;
        }
        self.waiting.drain(..used);
    }
}

#[cfg(test)]
#[path = "voice_devices_tests.rs"]
mod tests;
