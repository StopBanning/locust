//! Keeps the voice out of the microphone when it is played by a speaker in the same room.
//!
//! Electron asks its browser for `echoCancellation`, `noiseSuppression` and `autoGainControl` (renderer/src/
//! voiceCall.ts:74), and on a Mac and a PC alike Chromium answers with WebRTC's own audio processing, not the system's.
//! `sonora` is that processing in Rust, and it is set up here as Chromium 152 does (Electron 44.7, media/webrtc/
//! helpers.cc `CreateWebRtcAudioProcessingModule`), less its hand on the system's microphone volume.

use super::peer::{FRAME, RATE};
use sonora::{
    AudioProcessing, Config, StreamConfig,
    config::{AdaptiveDigital, EchoCanceller, GainController2, NoiseSuppression, NoiseSuppressionLevel},
};
use std::sync::mpsc::{self, Receiver, SyncSender};

/// WebRTC works 10 ms at a time.
const STEP: usize = FRAME / 2;
const SECOND: f64 = RATE as f64;
/// How far behind the newest sound played the matching is kept: a speaker takes a buffer at once, and all of the next
/// 10 ms must be there each time.
const SPARE: f64 = 0.05;
/// The longest a device may skip and be made up for. After more than that the echo is looked for afresh.
const LONGEST: f64 = 2.0;
/// Steps of what was played that wait for the microphone: as long as it may skip for.
const HELD: usize = 200;
/// The most silence a moment the microphone skipped is filled with: no echo is later than this.
const FILL: f64 = 0.5;
/// A device this far off its clock has skipped a moment. Less is the clock's own unrest, evened out over the last `EVEN`
/// readings, or its pace, told from `ENOUGH` of them on.
const SKIPPED: f64 = 0.002;
const EVEN: f64 = 800.0;
const ENOUGH: f64 = 100.0;
/// No device's clock is further out than this, as a share of the time.
const OUT: f64 = 0.001;

/// The two ends of one call's cancelling: the speaker tells what it plays, the microphone is rid of it.
pub(super) fn pair() -> (Canceller, Played) {
    let (tx, played) = mpsc::sync_channel(HELD);
    let config = Config {
        echo_canceller: Some(EchoCanceller::default()),
        noise_suppression: Some(NoiseSuppression {
            level: NoiseSuppressionLevel::High,
            ..NoiseSuppression::default()
        }),
        gain_controller2: Some(GainController2 {
            adaptive_digital: Some(AdaptiveDigital::default()),
            ..GainController2::default()
        }),
        ..Config::default()
    };
    let format = StreamConfig::new(RATE, 1);
    let work = AudioProcessing::builder()
        .config(config)
        .capture_config(format)
        .render_config(format)
        .build();
    let canceller = Canceller {
        work,
        played,
        past: Past::default(),
        clock: Clock::default(),
        ahead: None,
        waiting: Vec::with_capacity(2 * FRAME),
    };
    (canceller, Played { tx, step: Step { pcm: [0.0; STEP], at: None }, filled: 0 })
}

/// 10 ms of what was played, and when its first sample was, by the speaker's clock in seconds.
#[derive(Clone, Copy)]
struct Step {
    pcm: [f32; STEP],
    at: Option<f64>,
}

/// The speaker's end. It tells every sample the device takes, silence too: that keeps the two ends in step.
pub(super) struct Played {
    tx: SyncSender<Step>,
    step: Step,
    filled: usize,
}

impl Played {
    /// `at` is when the device plays the first of `pcm`, if it says.
    pub(super) fn tell(&mut self, pcm: &[f32], at: Option<f64>) {
        for (i, sample) in pcm.iter().enumerate() {
            if self.filled == 0 {
                self.step.at = at.map(|at| at + i as f64 / SECOND);
            }
            self.step.pcm[self.filled] = *sample;
            self.filled += 1;
            if self.filled == STEP {
                self.filled = 0;
                // Never wait on the audio thread. With no microphone to listen, there is nothing to cancel either.
                let _ = self.tx.try_send(self.step);
            }
        }
    }
}

/// When a device's next sample is due by its own clock, with the clock's unrest evened out.
#[derive(Default)]
struct Clock {
    due: Option<f64>,
    /// How much slower the device runs than the computer, as a share of the time.
    pace: f64,
    readings: f64,
    /// How often it has jumped of late. A clock that always does counts something else, and is not used.
    jumps: u32,
}

impl Clock {
    /// Takes `samples` that began at `at`, and says how long the device had skipped before them: less than nothing if
    /// the clock went back. `None` is a device with no clock to go by.
    fn reads(&mut self, at: Option<f64>, samples: usize) -> Option<f64> {
        let Some(at) = at else {
            self.due = None;
            return None;
        };
        let long = samples as f64 / SECOND;
        let due = self.due.unwrap_or(at);
        let off = at - due;
        let skipped = off.abs() > SKIPPED;
        self.jumps = if skipped { (self.jumps + 20).min(200) } else { self.jumps.saturating_sub(1) };
        self.readings = if skipped { 1.0 } else { (self.readings + 1.0).min(EVEN) };
        // The straight line that fits the readings best, each one moving it less than the one before.
        let n = self.readings;
        let (level, slope) = if n < ENOUGH { (1.0 / n, 0.0) } else { (4.0 / n, 6.0 / (n * n)) };
        self.pace = (self.pace + off * slope / long).clamp(-OUT, OUT);
        self.due = Some(due + off * level + long * (1.0 + self.pace));
        (self.jumps < 100).then_some(if skipped { off } else { 0.0 })
    }
}

/// What was played and not yet matched with the microphone, on the speaker's clock: where it skipped is silence.
#[derive(Default)]
struct Past {
    pcm: Vec<f32>,
    clock: Clock,
    clocked: bool,
    /// Where the microphone has got to in `pcm`.
    read: f64,
}

impl Past {
    /// Says how many samples too late the step came: the microphone was past it already.
    fn add(&mut self, step: &Step) -> f64 {
        let skipped = self.clock.reads(step.at, STEP);
        self.clocked = skipped.is_some();
        let skipped = skipped.unwrap_or(0.0).max(0.0);
        if skipped > LONGEST {
            self.pcm.clear();
            self.read = 0.0;
        } else {
            self.pcm.resize(self.pcm.len() + (skipped * SECOND).round() as usize, 0.0);
        }
        let late = self.read - self.pcm.len() as f64;
        self.pcm.extend_from_slice(&step.pcm);
        late
    }

    /// The sample at `at`, between two of them too. What has not come is silence.
    fn sample(&self, at: f64) -> f32 {
        let (whole, t) = (at.floor(), at.fract() as f32);
        let near = |i: f64| if i < 0.0 { 0.0 } else { self.pcm.get(i as usize).copied().unwrap_or(0.0) };
        if t == 0.0 {
            return near(whole);
        }
        // Lagrange's cubic through the four around it: at 4 kHz it is off by less than a thousandth.
        let [a, b, c, d] = [-1.0, 0.0, 1.0, 2.0].map(|by| near(whole + by));
        let (before, after) = (t + 1.0, 1.0 - t);
        -a * t * after * (2.0 - t) / 6.0 + b * before * after * (2.0 - t) / 2.0 + c * before * t * (2.0 - t) / 2.0
            - d * before * t * after / 6.0
    }

    /// The next 10 ms from `from` on. A small way off from the last is taken up over the step, not at once.
    fn next(&mut self, from: f64) -> [f32; STEP] {
        let mut off = from - self.read;
        if off.abs() > SKIPPED * SECOND {
            self.read = from;
            off = 0.0;
        }
        let pace = 1.0 + off / STEP as f64;
        let step = std::array::from_fn(|i| self.sample(self.read + i as f64 * pace));
        self.read += STEP as f64 + off;
        step
    }

    fn forget(&mut self) {
        let used = ((self.read - 2.0).max(0.0) as usize).min(self.pcm.len());
        self.pcm.drain(..used);
        self.read -= used as f64;
    }
}

/// The microphone's end.
pub(super) struct Canceller {
    work: AudioProcessing,
    played: Receiver<Step>,
    past: Past,
    clock: Clock,
    /// How far the speaker's clock is ahead of the microphone's for the same sound. What the clocks say outright cannot
    /// be used: a system adds a buffer too many, and a Bluetooth speaker does not tell all of its delay. How it was when
    /// the two began can, and holds from then on.
    ahead: Option<f64>,
    /// `None` is a sample the microphone skipped: silence to WebRTC, and nothing to the call.
    waiting: Vec<Option<f32>>,
}

impl Canceller {
    /// Adds `pcm` without the echo to `out`, a whole step at a time; the rest waits for the next buffer. `at` is when
    /// the first of it reached the microphone, if the device says.
    pub(super) fn clean(&mut self, pcm: &[f32], at: Option<f64>, out: &mut Vec<f32>) {
        if pcm.is_empty() {
            return;
        }
        let skipped = self.clock.reads(at, pcm.len());
        if self.past.clocked {
            // An echo that comes after the gap may be of something played during it.
            let silence = skipped.unwrap_or(0.0).clamp(0.0, FILL) * SECOND;
            self.waiting.extend(std::iter::repeat_n(None, silence.round() as usize));
        }
        self.waiting.extend(pcm.iter().copied().map(Some));
        let due = skipped.and(self.clock.due);
        let waiting = std::mem::take(&mut self.waiting);
        let mut left = waiting.len();
        for step in waiting.chunks_exact(STEP) {
            left -= STEP;
            // What was played comes first: its echo cannot be older than itself.
            self.match_played(due.map(|due| due - left as f64 / SECOND));
            let heard: [f32; STEP] = std::array::from_fn(|i| step[i].unwrap_or(0.0));
            let mut clean = heard;
            // Refused only for a step of the wrong size: the sound goes on as it came.
            if self.work.process_capture_f32(&[&heard], &mut [&mut clean]).is_err() {
                clean = heard;
            }
            out.extend(step.iter().zip(clean).filter(|(heard, _)| heard.is_some()).map(|(_, clean)| clean));
        }
        self.waiting = waiting;
        self.waiting.drain(..self.waiting.len() - left);
    }

    /// Tells WebRTC what was played for the step of the microphone that ended at `heard`.
    fn match_played(&mut self, heard: Option<f64>) {
        while let Ok(step) = self.played.try_recv() {
            let late = self.past.add(&step);
            if late > 0.0 && self.past.clocked {
                self.ahead = self.ahead.map(|ahead| ahead - late / SECOND);
            }
        }
        let (Some(heard), Some(played), true) = (heard, self.past.clock.due, self.past.clocked) else {
            // With no clock on one side, everything played so far: a gap is caught up with, but only in time.
            self.ahead = None;
            while self.past.read + STEP as f64 <= self.past.pcm.len() as f64 {
                let step = self.past.next(self.past.read.floor());
                self.tell(&step);
            }
            return self.past.forget();
        };
        let ahead = *self.ahead.get_or_insert(played - heard - SPARE);
        let step = self.past.next(self.past.pcm.len() as f64 - (played - heard - ahead) * SECOND - STEP as f64);
        self.tell(&step);
        self.past.forget();
    }

    fn tell(&mut self, step: &[f32; STEP]) {
        let mut unused = [0.0; STEP];
        let _ = self.work.process_render_f32(&[step], &mut [&mut unused]);
    }
}

#[cfg(test)]
#[path = "voice_echo_tests.rs"]
mod tests;
