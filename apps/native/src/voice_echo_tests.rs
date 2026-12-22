//! A call held in a room that is only arithmetic: what the speaker plays comes back into the microphone late and
//! coloured, as from a wall, through the same `Speaker` and `Microphone` a real device feeds.

use super::super::{
    devices::{CpalDevices, Microphone, Rate, Speaker},
    peer::{Input, Output},
};
use super::*;
use std::f32::consts::TAU;

/// Someone talking, by arithmetic: a buzz through three moving formants, in syllables, over a little hiss.
fn speech(seconds: f32, pitch: f32, pace: f32) -> Vec<f32> {
    let rate = RATE as f32;
    let (mut phase, mut noise, mut state) = (0.0f32, 0x2545_f491u32, [[0.0f32; 2]; 3]);
    let mut pcm: Vec<f32> = (0..(seconds * rate) as usize)
        .map(|i| {
            let t = i as f32 / rate;
            phase += pitch * (1.0 + 0.12 * (TAU * 2.3 * t).sin()) / rate;
            let pulse = if phase >= 1.0 { 6.0 } else { 0.0 };
            phase %= 1.0;
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            let source = pulse + (noise as f32 / u32::MAX as f32 - 0.5) * 0.06;
            let sway = (TAU * 0.7 * pace * t).sin();
            let formants = [(520.0 + 180.0 * sway, 90.0, 1.0), (1_500.0 - 500.0 * sway, 120.0, 0.6), (2_700.0, 180.0, 0.35)];
            let mut voice = 0.0;
            for ((hz, width, gain), last) in formants.into_iter().zip(&mut state) {
                let r = (-std::f32::consts::PI * width / rate).exp();
                let y = source * (1.0 - r) * 4.0 + 2.0 * r * (TAU * hz / rate).cos() * last[0] - r * r * last[1];
                *last = [y, last[0]];
                voice += gain * y;
            }
            voice * (TAU * pace * t).sin().max(0.0).powf(0.6)
        })
        .collect();
    let top = pcm.iter().fold(0.0f32, |top, v| top.max(v.abs()));
    pcm.iter_mut().for_each(|v| *v *= 0.5 / top);
    pcm
}

fn loudness(pcm: &[f32]) -> f32 {
    (pcm.iter().map(|v| v * v).sum::<f32>() / pcm.len().max(1) as f32).sqrt()
}

fn db(ratio: f32) -> f32 {
    20.0 * ratio.max(1e-9).log10()
}

/// How alike the rise and fall of two voices is, 1 for the same: `heard` may be up to 60 ms late.
fn follows(heard: &[f32], voice: &[f32]) -> f32 {
    let steps = |pcm: &[f32]| pcm.chunks_exact(STEP).map(loudness).collect::<Vec<_>>();
    let (heard, voice) = (steps(heard), steps(voice));
    (0..6)
        .map(|late| {
            let pairs: Vec<_> = heard.iter().skip(late).zip(&voice).collect();
            let n = pairs.len() as f32;
            let (a, b) = (pairs.iter().map(|p| p.0).sum::<f32>() / n, pairs.iter().map(|p| p.1).sum::<f32>() / n);
            let both: f32 = pairs.iter().map(|p| (p.0 - a) * (p.1 - b)).sum();
            let each = |f: &dyn Fn(&(&f32, &f32)) -> f32| pairs.iter().map(f).sum::<f32>().sqrt();
            both / (each(&|p| (p.0 - a).powi(2)) * each(&|p| (p.1 - b).powi(2))).max(1e-9)
        })
        .fold(-1.0, f32::max)
}

struct Room {
    /// Each device's rate, and how much it takes or gives at once.
    speaker: (u32, usize),
    microphone: (u32, usize),
    cancels: bool,
    /// How long the sound takes from the speaker's buffer to the microphone's.
    late: f64,
    /// How much faster the speaker's clock runs than the microphone's: two devices never agree.
    drift: f64,
}

impl Room {
    /// What the call hears while `voice` is played to the room and `person` speaks in it.
    fn hears(&self, voice: &[f32], person: &[f32]) -> Vec<f32> {
        let (input, heard) = Input::connected();
        let output = Output::saying(voice);
        // As the app opens them: the microphone first.
        let app = CpalDevices::default();
        let (mut microphone, mut speaker) = if self.cancels {
            let microphone = app.microphone_at(input, self.microphone.0, 1).unwrap();
            (microphone, app.speaker_at(output, self.speaker.0, 1).unwrap())
        } else {
            let microphone = Microphone::new(input, self.microphone.0, 1, None).unwrap();
            (microphone, Speaker::new(output, self.speaker.0, 1, None).unwrap())
        };
        let mut to_air = Rate::new(self.speaker.0, RATE).unwrap();
        let mut to_mic = Rate::new(RATE, self.microphone.0).unwrap();
        let (mut air, mut arrived, mut taken, mut at) = (Vec::new(), Vec::new(), 0, 0);
        let (mut played, mut captured) = (0.0, 0.0);
        while at < person.len() {
            // Whichever device is behind runs next, as two devices do.
            if played <= captured + 0.02 {
                let mut buffer = vec![0.0f32; self.speaker.1];
                speaker.play(&mut buffer, &|v| v);
                to_air.push(&buffer, &mut air);
                played += self.speaker.1 as f64 / f64::from(self.speaker.0) / (1.0 + self.drift);
                continue;
            }
            let end = (at + RATE as usize / 100).min(person.len());
            let room: Vec<f32> = (at..end)
                .map(|t| {
                    let wall = |more: f64, gain: f32| {
                        let at = (t as f64 / f64::from(RATE) - self.late - more) * (1.0 + self.drift) * f64::from(RATE);
                        let (whole, part) = (at.floor(), at.fract() as f32);
                        if whole < 0.0 { return 0.0; }
                        let air = |i: usize| air.get(i).copied().unwrap_or(0.0);
                        (air(whole as usize) * (1.0 - part) + air(whole as usize + 1) * part) * gain
                    };
                    person[t] + wall(0.0, 0.4) + wall(0.000_8, -0.15) + wall(0.01, 0.1) + wall(0.035, 0.05)
                })
                .collect();
            at = end;
            to_mic.push(&room, &mut arrived);
            while arrived.len() - taken >= self.microphone.1 {
                microphone.heard(&arrived[taken..taken + self.microphone.1], &|v| v);
                taken += self.microphone.1;
            }
            captured += 0.01;
        }
        drop(microphone);
        heard.iter().flatten().collect()
    }
}

const HEADSET: Room =
    Room { speaker: (48_000, 512), microphone: (48_000, 512), cancels: true, late: 0.05, drift: 0.0 };

fn seconds(pcm: &[f32], from: usize, to: usize) -> &[f32] {
    &pcm[from * RATE as usize..to * RATE as usize]
}

/// How much quieter the played voice comes back with the canceller than without it, in dB.
fn quieter(room: &Room, voice: &[f32], from: usize, to: usize) -> f32 {
    let nobody = vec![0.0; voice.len()];
    let without = Room { cancels: false, ..*room }.hears(voice, &nobody);
    let with = room.hears(voice, &nobody);
    db(loudness(seconds(&without, from, to)) / loudness(seconds(&with, from, to)))
}

// The call would otherwise hear itself, take it for the person, and stop talking.
#[test]
fn what_the_speaker_plays_is_not_heard_back() {
    let voice = speech(5.1, 125.0, 3.1);
    for (speaker, microphone) in [
        ((48_000, 512), (48_000, 512)),
        ((44_100, 512), (48_000, 441)),
        ((48_000, 2_048), (16_000, 256)),
        ((24_000, 480), (24_000, 480)),
    ] {
        let room = Room { speaker, microphone, ..HEADSET };
        let (first, then) = (quieter(&room, &voice, 0, 1), quieter(&room, &voice, 3, 5));
        assert!(first > 20.0, "{speaker:?} to {microphone:?}: {first:.0} dB in the first second");
        assert!(then > 35.0, "{speaker:?} to {microphone:?}: {then:.0} dB after it");
    }
}

// A Bluetooth speaker with the Mac's own microphone: a quarter of a second late, and each on its own clock.
#[test]
fn a_late_speaker_on_a_clock_of_its_own_is_not_heard_back() {
    let voice = speech(12.1, 125.0, 3.1);
    for drift in [5e-5, -5e-5] {
        let room = Room { late: 0.25, drift, ..HEADSET };
        let quieter = quieter(&room, &voice, 2, 12);
        assert!(quieter > 25.0, "clocks {drift} apart: {quieter:.0} dB");
    }
}

#[test]
fn the_person_is_heard_at_their_own_level_while_the_voice_talks() {
    let (voice, person) = (speech(7.1, 125.0, 3.1), speech(7.1, 190.0, 1.9));
    for played in [vec![0.0; voice.len()], voice.clone()] {
        let heard = HEADSET.hears(&played, &person);
        let (heard, person) = (seconds(&heard, 3, 7), seconds(&person, 3, 7));
        let level = db(loudness(heard) / loudness(person));
        assert!(level.abs() < 4.0, "{level:.1} dB from their own level");
        let (theirs, voices) = (follows(heard, person), follows(heard, seconds(&voice, 3, 7)));
        assert!(theirs > 0.8, "follows the person {theirs:.2}");
        assert!(voices < 0.4, "follows the voice {voices:.2}");
    }
}

// The other two things Electron asks for with it (voiceCall.ts:74).
#[test]
fn a_fan_is_turned_down_and_a_quiet_person_up() {
    let nothing = vec![0.0; 6 * RATE as usize + 4_800];
    let mut noise = 0x9e37_79b9u32;
    let fan: Vec<f32> = nothing
        .iter()
        .map(|_| {
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            (noise as f32 / u32::MAX as f32 - 0.5) * 0.1
        })
        .collect();
    let heard = HEADSET.hears(&nothing, &fan);
    let less = db(loudness(seconds(&fan, 3, 6)) / loudness(seconds(&heard, 3, 6)));
    assert!(less > 10.0, "a fan is {less:.0} dB quieter");
    let quiet: Vec<f32> = speech(6.1, 190.0, 1.9).iter().map(|v| v * 0.05).collect();
    let heard = HEADSET.hears(&nothing, &quiet);
    let more = db(loudness(seconds(&heard, 3, 6)) / loudness(seconds(&quiet, 3, 6)));
    assert!(more > 6.0, "a quiet person is {more:.0} dB louder");
}

#[test]
fn a_buffer_waits_for_less_than_ten_milliseconds() {
    let (mut canceller, _played) = pair();
    let (mut given, mut out) = (0, Vec::new());
    for buffer in [512, 37, 441, 1, 1_024, 160] {
        canceller.clean(&vec![0.1; buffer], &mut out);
        given += buffer;
        assert_eq!(out.len(), given / STEP * STEP);
    }
}

#[test]
fn a_speaker_with_no_microphone_listening_never_waits() {
    let (canceller, mut played) = pair();
    played.tell(&vec![0.1; 2 * RATE as usize]);
    drop(canceller);
    played.tell(&vec![0.1; 2 * RATE as usize]);
}

// A busy Mac: the microphone skips 0.4 s while the speaker plays on. WebRTC finds the echo again within five seconds,
// but only if what was played meanwhile is caught up with: otherwise the echo comes before its cause from then on.
#[test]
fn a_microphone_that_missed_a_moment_catches_up() {
    let voice = speech(9.6, 125.0, 3.1);
    let (mut canceller, mut played) = pair();
    let (mut echo, mut heard) = (Vec::new(), Vec::new());
    for (i, step) in voice.chunks_exact(STEP).enumerate() {
        played.tell(step);
        if (100..140).contains(&i) {
            continue;
        }
        let late = (i * STEP).saturating_sub(2_400);
        let room: Vec<f32> = voice[late..late + STEP].iter().map(|v| v * 0.4).collect();
        canceller.clean(&room, &mut heard);
        echo.extend(room);
    }
    let quieter = db(loudness(seconds(&echo, 6, 9)) / loudness(seconds(&heard, 6, 9)));
    assert!(quieter > 25.0, "{quieter:.0} dB after a gap");
}
