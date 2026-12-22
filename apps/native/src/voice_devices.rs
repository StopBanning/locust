//! The Mac's or PC's own microphone and speaker for a call, through `cpal`, at whatever rate they already run.
//! A call's sound is 48 kHz mono; `Microphone` and `Speaker` stand between that and the device, and hold no device,
//! so the tests run them as they are.

use super::peer::{CANNOT_START, Devices, FRAME, Input, Output, RATE};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rubato::{Fft, FixedSync, Resampler, audioadapter_buffers::direct::InterleavedSlice};

/// A device is left at the rate it has: setting another one would change it for every app that uses it.
pub(super) struct CpalDevices;

impl Devices for CpalDevices {
    fn microphone(&self, input: Input) -> Result<Box<dyn Send>, String> {
        let mic = cpal::default_host()
            .default_input_device()
            .ok_or(CANNOT_START)?;
        let cfg = mic.default_input_config().map_err(|_| CANNOT_START)?;
        let input = Microphone::new(input, cfg.sample_rate(), cfg.channels())?;
        let stream = match cfg.sample_format() {
            cpal::SampleFormat::F32 => input_stream(&mic, cfg, input, |v: f32| v),
            cpal::SampleFormat::I16 => {
                input_stream(&mic, cfg, input, |v: i16| f32::from(v) / 32_768.0)
            }
            cpal::SampleFormat::U16 => input_stream(&mic, cfg, input, |v: u16| {
                (f32::from(v) - 32_768.0) / 32_768.0
            }),
            _ => return Err(CANNOT_START.into()),
        }
        .map_err(|_| CANNOT_START)?;
        stream.play().map_err(|_| CANNOT_START)?;
        Ok(Box::new(stream))
    }

    fn speaker(&self, output: Output) -> Result<Box<dyn Send>, String> {
        let speaker = cpal::default_host()
            .default_output_device()
            .ok_or(CANNOT_START)?;
        let cfg = speaker.default_output_config().map_err(|_| CANNOT_START)?;
        let output = Speaker::new(output, cfg.sample_rate(), cfg.channels())?;
        let stream = match cfg.sample_format() {
            cpal::SampleFormat::F32 => output_stream(&speaker, cfg, output, |v| v),
            cpal::SampleFormat::I16 => {
                output_stream(&speaker, cfg, output, |v| (v * 32_767.0) as i16)
            }
            cpal::SampleFormat::U16 => {
                output_stream(&speaker, cfg, output, |v| (v * 32_767.0 + 32_768.0) as u16)
            }
            _ => return Err(CANNOT_START.into()),
        }
        .map_err(|_| CANNOT_START)?;
        stream.play().map_err(|_| CANNOT_START)?;
        Ok(Box::new(stream))
    }
}

fn input_stream<T: cpal::SizedSample>(
    device: &cpal::Device,
    cfg: cpal::SupportedStreamConfig,
    mut input: Microphone,
    sample: impl Fn(T) -> f32 + Send + 'static,
) -> Result<cpal::Stream, cpal::Error> {
    let fault = input.input.fault();
    device.build_input_stream(
        cfg.into(),
        move |data: &[T], _| input.heard(data, &sample),
        move |why| if stops_the_sound(why.kind()) { fault() },
        None,
    )
}

fn output_stream<T: cpal::SizedSample>(
    device: &cpal::Device,
    cfg: cpal::SupportedStreamConfig,
    mut output: Speaker,
    sample: impl Fn(f32) -> T + Send + 'static,
) -> Result<cpal::Stream, cpal::Error> {
    let fault = output.output.fault();
    device.build_output_stream(
        cfg.into(),
        move |data: &mut [T], _| output.play(data, &sample),
        move |why| if stops_the_sound(why.kind()) { fault() },
        None,
    )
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
    mono: Vec<f32>,
    pcm: Vec<f32>,
}

impl Microphone {
    pub(super) fn new(input: Input, rate: u32, channels: u16) -> Result<Self, String> {
        Ok(Self {
            input,
            channels: usize::from(channels.max(1)),
            rate: Rate::new(rate, RATE)?,
            mono: Vec::new(),
            pcm: Vec::new(),
        })
    }

    pub(super) fn heard<T: Copy>(&mut self, data: &[T], sample: &impl Fn(T) -> f32) {
        let channels = self.channels as f32;
        self.mono.clear();
        self.mono.extend(
            data.chunks_exact(self.channels)
                .map(|frame| sound(frame.iter().map(|v| sample(*v)).sum::<f32>() / channels)),
        );
        self.pcm.clear();
        self.rate.push(&self.mono, &mut self.pcm);
        self.input.samples(&self.pcm);
    }
}

/// From the call's 48 kHz mono to a device's own frames.
pub(super) struct Speaker {
    output: Output,
    channels: usize,
    rate: Rate,
    pcm: Vec<f32>,
    /// At the device's rate, from `played` on.
    ready: Vec<f32>,
    played: usize,
}

impl Speaker {
    pub(super) fn new(output: Output, rate: u32, channels: u16) -> Result<Self, String> {
        Ok(Self {
            output,
            channels: usize::from(channels.max(1)),
            rate: Rate::new(RATE, rate)?,
            pcm: Vec::new(),
            ready: Vec::new(),
            played: 0,
        })
    }

    pub(super) fn play<T: Copy>(&mut self, data: &mut [T], sample: &impl Fn(f32) -> T) {
        let frames = data.len() / self.channels;
        self.output.asked(self.rate.takes(frames));
        self.ready.drain(..self.played);
        self.played = 0;
        while self.ready.len() < frames {
            let wanted = self.rate.next_block(frames - self.ready.len());
            self.pcm.clear();
            self.pcm.extend((0..wanted).map(|_| sound(self.output.next())));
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
struct Rate {
    fft: Option<Fft<f32>>,
    waiting: Vec<f32>,
    block: Vec<f32>,
}

impl Rate {
    fn new(from: u32, to: u32) -> Result<Self, String> {
        // About 10 ms at a time: half of that is the filter's delay.
        let fft = (from != to)
            .then(|| Fft::new(from as usize, to as usize, from.div_ceil(100) as usize, 1, FixedSync::Both))
            .transpose()
            .map_err(|_| CANNOT_START)?;
        let block = vec![0.0; fft.as_ref().map_or(0, Resampler::output_frames_max)];
        Ok(Self { fft, waiting: Vec::with_capacity(2 * FRAME), block })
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

    fn push(&mut self, pcm: &[f32], out: &mut Vec<f32>) {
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
