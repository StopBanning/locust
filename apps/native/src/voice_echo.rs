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
/// Half a second of what was played: the longest a microphone may stop for and still be told all of it.
const HELD: usize = 50;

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
    let canceller = Canceller { work, played, waiting: Vec::with_capacity(2 * FRAME) };
    (canceller, Played { tx, step: [0.0; STEP], filled: 0 })
}

/// The speaker's end. It tells every sample the device takes, silence too: that keeps the two ends in step.
pub(super) struct Played {
    tx: SyncSender<[f32; STEP]>,
    step: [f32; STEP],
    filled: usize,
}

impl Played {
    pub(super) fn tell(&mut self, pcm: &[f32]) {
        for sample in pcm {
            self.step[self.filled] = *sample;
            self.filled += 1;
            if self.filled == STEP {
                self.filled = 0;
                // Never wait on the audio thread. With no microphone to listen, there is nothing to cancel either.
                let _ = self.tx.try_send(self.step);
            }
        }
    }
}

/// The microphone's end.
pub(super) struct Canceller {
    work: AudioProcessing,
    played: Receiver<[f32; STEP]>,
    waiting: Vec<f32>,
}

impl Canceller {
    /// Adds `pcm` without the echo to `out`, a whole step at a time; the rest waits for the next buffer.
    pub(super) fn clean(&mut self, pcm: &[f32], out: &mut Vec<f32>) {
        self.waiting.extend_from_slice(pcm);
        let mut unused = [0.0; STEP];
        let mut steps = self.waiting.chunks_exact(STEP);
        for step in &mut steps {
            // What was played comes first: its echo cannot be older than itself.
            while let Ok(played) = self.played.try_recv() {
                let _ = self.work.process_render_f32(&[&played], &mut [&mut unused]);
            }
            let from = out.len();
            out.extend_from_slice(step);
            // Refused only for a step of the wrong size: the sound goes on as it came.
            if self.work.process_capture_f32(&[step], &mut [&mut out[from..]]).is_err() {
                out[from..].copy_from_slice(step);
            }
        }
        let used = self.waiting.len() - steps.remainder().len();
        self.waiting.drain(..used);
    }
}

#[cfg(test)]
#[path = "voice_echo_tests.rs"]
mod tests;
