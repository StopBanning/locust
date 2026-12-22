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
    /// How much faster than the computer's the speaker's clock runs, and the microphone's: two devices never agree.
    drift: f64,
    skew: f64,
    /// What the devices say the time is, given what it is and a number by chance from -1 to 1.
    clock: fn(f64, f64) -> Option<f64>,
    /// The device that skips, when, and for how long, in seconds.
    skips: &'static [(Skips, f64, f64)],
    /// How long before it plays a buffer the speaker asks for it, at the least.
    early: f64,
    /// The rate and buffer it has after that, where it was opened again as another one.
    turns: Option<(u32, usize)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Skips {
    Speaker,
    Microphone,
}

/// The computer's own clock, a tenth of a millisecond out by chance.
fn told(now: f64, chance: f64) -> Option<f64> {
    Some(now + chance * 1e-4)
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
        let (mut plays, mut hears, mut begun) = (self.speaker, self.microphone, 0.0);
        let mut to_air = Rate::new(plays.0, RATE).unwrap();
        let mut to_mic = Rate::new(RATE, hears.0).unwrap();
        let (mut air, mut arrived, mut taken, mut at) = (Vec::new(), Vec::new(), 0, 0);
        let (mut played, mut captured) = (0.0, 0.0);
        let mut noise = 0x1234_5678u32;
        // What a device says is late by the same each time (cpal counts a buffer too many, a Bluetooth speaker keeps
        // its delay to itself), and a little off by chance.
        let mut said = |at: f64, late: f64| {
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            (self.clock)(5_000.0 + at + late, f64::from(noise) / f64::from(u32::MAX) * 2.0 - 1.0)
        };
        let mut skips = self.skips.to_vec();
        let mut due = |device: Skips, now: f64| {
            let found = skips.iter().position(|(who, at, _)| *who == device && now >= *at)?;
            Some(skips.remove(found).2)
        };
        while at < person.len() {
            // Whichever device is behind runs next, as two devices do.
            if played <= captured + self.early {
                if let Some(long) = due(Skips::Speaker, played) {
                    air.resize(air.len() + (long * (1.0 + self.drift) * f64::from(RATE)).round() as usize, 0.0);
                    played += long;
                    if let Some(turned) = self.turns {
                        plays = turned;
                        speaker.runs_at(plays.0, 1).unwrap();
                        to_air = Rate::new(plays.0, RATE).unwrap();
                    }
                    continue;
                }
                let mut buffer = vec![0.0f32; plays.1];
                speaker.play(&mut buffer, said(played, 0.011), &|v| v);
                to_air.push(&buffer, &mut air);
                played += plays.1 as f64 / f64::from(plays.0) / (1.0 + self.drift);
                continue;
            }
            let end = (at + RATE as usize / 100).min(person.len());
            let room: Vec<f32> = (at..end)
                .map(|t| {
                    let wall = |more: f64, gain: f32| {
                        let now = t as f64 / f64::from(RATE) / (1.0 + self.skew);
                        let at = (now - self.late - more) * (1.0 + self.drift) * f64::from(RATE);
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
            let clock = f64::from(hears.0) * (1.0 + self.skew);
            while arrived.len() >= taken + hears.1 {
                let now = begun + taken as f64 / clock;
                if let Some(long) = due(Skips::Microphone, now) {
                    if let Some(turned) = self.turns {
                        hears = turned;
                        microphone.runs_at(hears.0, 1).unwrap();
                        to_mic = Rate::new(RATE, hears.0).unwrap();
                        at += (long * f64::from(RATE)) as usize;
                        begun = at as f64 / f64::from(RATE) / (1.0 + self.skew);
                        arrived.clear();
                        taken = 0;
                        break;
                    }
                    taken += (long * clock).round() as usize;
                    continue;
                }
                microphone.heard(&arrived[taken..taken + hears.1], said(now, -0.011), &|v| v);
                taken += hears.1;
            }
            captured = at as f64 / f64::from(RATE) / (1.0 + self.skew);
        }
        drop(microphone);
        heard.iter().flatten().collect()
    }
}

const HEADSET: Room = Room {
    speaker: (48_000, 512),
    microphone: (48_000, 512),
    cancels: true,
    late: 0.05,
    drift: 0.0,
    skew: 0.0,
    clock: |_, _| None,
    skips: &[],
    early: 0.02,
    turns: None,
};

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
        canceller.clean(&vec![0.1; buffer], None, &mut out);
        given += buffer;
        assert_eq!(out.len(), given / STEP * STEP);
    }
}

#[test]
fn a_speaker_with_no_microphone_listening_never_waits() {
    let (canceller, mut played) = pair();
    played.tell(&vec![0.1; 2 * RATE as usize], None);
    drop(canceller);
    played.tell(&vec![0.1; 2 * RATE as usize], None);
}

// A busy Mac: the microphone skips 0.4 s while the speaker plays on. WebRTC finds the echo again within five seconds,
// but only if what was played meanwhile is caught up with: otherwise the echo comes before its cause from then on.
#[test]
fn a_microphone_that_missed_a_moment_catches_up() {
    let voice = speech(9.6, 125.0, 3.1);
    let (mut canceller, mut played) = pair();
    let (mut echo, mut heard) = (Vec::new(), Vec::new());
    for (i, step) in voice.chunks_exact(STEP).enumerate() {
        played.tell(step, None);
        if (100..140).contains(&i) {
            continue;
        }
        let late = (i * STEP).saturating_sub(2_400);
        let room: Vec<f32> = voice[late..late + STEP].iter().map(|v| v * 0.4).collect();
        canceller.clean(&room, None, &mut heard);
        echo.extend(room);
    }
    let quieter = db(loudness(seconds(&echo, 6, 9)) / loudness(seconds(&heard, 6, 9)));
    assert!(quieter > 25.0, "{quieter:.0} dB after a gap");
}

/// The voice in a call, which begins with silence: the devices are open before the other end has answered.
fn answer(long: f32) -> Vec<f32> {
    let mut voice = speech(long, 125.0, 3.1);
    voice[..3 * RATE as usize / 2].fill(0.0);
    voice
}

/// How much quieter the voice comes back in each quarter of a second that has any of it, by the second it starts at.
fn each_quarter(room: &Room, voice: &[f32]) -> Vec<(f32, f32)> {
    let nobody = vec![0.0; voice.len()];
    let without = Room { cancels: false, ..*room }.hears(voice, &nobody);
    let with = room.hears(voice, &nobody);
    let quiet = loudness(&without) / 18.0;
    let long = RATE as usize / 4;
    (0..(with.len().min(without.len()) - long) / (long / 5))
        .map(|i| i * long / 5)
        .filter(|from| loudness(&without[*from..from + long]) > quiet)
        .map(|from| {
            let less = db(loudness(&without[from..from + long]) / loudness(&with[from..from + long]));
            (from as f32 / RATE as f32, less)
        })
        .collect()
}

/// The least of `each_quarter` from the second `from` on.
fn worst(quarters: &[(f32, f32)], from: f32) -> f32 {
    quarters.iter().filter(|(at, _)| *at >= from).map(|(_, less)| *less).fold(f32::MAX, f32::min)
}

// A busy Mac: a device skips a moment, and from then on the echo would come before its cause, or long after it. The
// devices' own clocks say how long it was.
#[test]
fn a_device_that_skips_a_moment_brings_no_echo_back() {
    let voice = answer(7.6);
    const UNEVEN: Room = Room { speaker: (44_100, 2_048), microphone: (16_000, 256), ..HEADSET };
    std::thread::scope(|tests| {
        for (long, skips) in [
            (0.01, [[(Skips::Microphone, 4.0, 0.01)], [(Skips::Speaker, 4.0, 0.01)]]),
            (0.1, [[(Skips::Microphone, 4.0, 0.1)], [(Skips::Speaker, 4.0, 0.1)]]),
            (1.0, [[(Skips::Microphone, 4.0, 1.0)], [(Skips::Speaker, 4.0, 1.0)]]),
        ] {
            let voice = &voice;
            tests.spawn(move || {
                for skip in skips {
                    let skips: &'static [_] = Vec::leak(skip.to_vec());
                    let back = if skip[0].0 == Skips::Speaker { 4.0 + long } else { 4.0 };
                    for (late, devices) in [(0.05, HEADSET), (0.25, HEADSET), (0.05, UNEVEN)] {
                        let quarters = each_quarter(&Room { late, clock: told, skips, ..devices }, voice);
                        let name = format!("{} skips {long} s, echo {late} s late", if back > 4.0 { "speaker" } else { "microphone" });
                        let (ever, then) = (worst(&quarters, 3.0), worst(&quarters, back + 1.0));
                        // The speaker with the long buffer is the hard one: it is only never louder than with no canceller.
                        let least = if devices.speaker.1 > 512 { 0.0 } else { 15.0 };
                        assert!(ever > least, "{name}: {ever:.0} dB at worst");
                        assert!(then > 30.0, "{name}: {then:.0} dB a second later");
                    }
                }
            });
        }
    });
}

// No two devices agree what a second is. In a minute at 300 millionths apart the echo moves by 18 ms.
#[test]
fn clocks_that_drift_apart_for_a_minute_bring_no_echo_back() {
    let voice = answer(60.1);
    std::thread::scope(|tests| {
        for apart in [5e-5, 1e-4, 3e-4, -3e-4] {
            let voice = &voice;
            tests.spawn(move || {
                let room = Room { drift: apart / 2.0, skew: -apart / 2.0, clock: told, ..HEADSET };
                let less = worst(&each_quarter(&room, voice), 2.0);
                assert!(less > 30.0, "{apart} apart: {less:.0} dB at worst");
            });
        }
    });
}

#[test]
fn the_person_is_heard_through_skips_and_drift() {
    let (voice, person) = (answer(9.1), speech(9.1, 190.0, 1.9));
    let room = Room { drift: 1.5e-4, skew: -1.5e-4, clock: told, ..HEADSET };
    for (skips, less) in [(&[] as &'static [_], 0), (&[(Skips::Microphone, 4.0, 0.1)], 1), (&[(Skips::Microphone, 4.0, 1.0)], 10)] {
        let heard = Room { skips, ..room }.hears(&voice, &person);
        let gap = less * RATE as usize / 10;
        let (heard, person) = (&heard[5 * RATE as usize - gap..8 * RATE as usize - gap], seconds(&person, 5, 8));
        let level = db(loudness(heard) / loudness(person));
        assert!(level.abs() < 3.0, "{level:.1} dB from their own level");
        assert!(follows(heard, person) > 0.8);
    }
}

// Only what was played is moved to fit, so there is nothing to click in what the person says.
#[test]
fn fitting_the_clocks_together_does_not_touch_what_the_person_says() {
    let (nothing, person) = (vec![0.0; 4 * RATE as usize], speech(4.0, 190.0, 1.9));
    let room = Room { drift: 1.5e-4, skew: -1.5e-4, ..HEADSET };
    let (counted, timed) = (room.hears(&nothing, &person), Room { clock: told, ..room }.hears(&nothing, &person));
    assert!(counted == timed);
}

// Without a clock to go by, what was played is counted instead, as it was before.
#[test]
fn a_clock_that_is_no_use_is_not_used() {
    let voice = answer(5.1);
    let clocks: [(&str, fn(f64, f64) -> Option<f64>); 4] = [
        ("stuck", |_, _| Some(5_000.0)),
        ("half as fast", |now, _| Some(now / 2.0)),
        ("backwards", |now, _| Some(10_000.0 - now)),
        ("at random", |now, chance| Some(now + chance)),
    ];
    for (name, clock) in clocks {
        let less = quieter(&Room { clock, ..HEADSET }, &voice, 3, 5);
        assert!(less > 35.0, "{name}: {less:.0} dB");
    }
}

// Headphones plugged in, or a headset that goes to its telephone rate: the device is closed, opened again a third of a
// second later at another rate, and what is known of the echo carries over.
#[test]
fn a_device_that_is_opened_again_brings_no_echo_back() {
    let voice = answer(10.1);
    for (skips, back) in [
        (&[(Skips::Microphone, 4.0, 0.3)] as &'static [_], 4.0),
        (&[(Skips::Speaker, 4.0, 0.3)], 4.3),
    ] {
        for clock in [told as fn(f64, f64) -> Option<f64>, |_, _| None] {
            let quarters = each_quarter(&Room { skips, turns: Some((24_000, 240)), clock, ..HEADSET }, &voice);
            // With no clock to go by it is found again as after any gap: within five seconds.
            let after = if clock(1.0, 0.0).is_some() { 1.0 } else { 5.0 };
            let less = worst(&quarters, back + after);
            assert!(less > 30.0, "{:?}: {less:.0} dB {after} s after it was opened again", skips[0].0);
        }
    }
}

// A computer's own speaker and microphone, a hand apart.
#[test]
fn an_echo_that_is_back_at_once_is_taken_out() {
    let voice = answer(5.1);
    for (speaker, microphone) in [((48_000, 512), (48_000, 512)), ((48_000, 128), (48_000, 128)), ((44_100, 2_048), (16_000, 256))] {
        for late in [0.005, 0.01, 0.02, 0.03] {
            for clock in [told as fn(f64, f64) -> Option<f64>, |_, _| None] {
                let quarters = each_quarter(&Room { speaker, microphone, late, clock, early: 0.01, ..HEADSET }, &voice);
                let (ever, then) = (worst(&quarters, 0.0), worst(&quarters, 3.0));
                let name = format!("{speaker:?}, {late} s, clocks {}", clock(1.0, 0.0).is_some());
                assert!(ever > 0.0 && then > 30.0, "{name}: {ever:.0} dB at worst, {then:.0} dB later");
            }
        }
    }
}

// A busy Mac asks for six buffers at once a little late, and none is lost: that is not a speaker that skipped.
#[test]
fn a_speaker_that_is_only_late_is_not_taken_to_have_skipped() {
    let voice = answer(9.1);
    let (mut canceller, mut played) = pair();
    let (mut echo, mut heard, mut late) = (Vec::new(), Vec::new(), Vec::new());
    for (i, step) in voice.chunks_exact(STEP).enumerate() {
        let now = 5_000.0 + i as f64 * 0.01;
        late.push((step, now + 0.02));
        if !(400..406).contains(&i) {
            for (step, at) in late.drain(..) {
                played.tell(step, Some(at));
            }
        }
        let from = (i * STEP).saturating_sub(2_400);
        let room: Vec<f32> = voice[from..from + STEP].iter().map(|v| v * 0.4).collect();
        canceller.clean(&room, Some(now), &mut heard);
        echo.extend(room);
    }
    let quieter = db(loudness(seconds(&echo, 5, 9)) / loudness(seconds(&heard, 5, 9)));
    assert!(quieter > 30.0, "{quieter:.0} dB after it");
}

// Longer than is made up for, and once with no clock when it is back: what was played is listened to again at once.
#[test]
fn a_speaker_that_was_away_for_long_is_cancelled_again() {
    let voice = answer(15.1);
    for clock in [told as fn(f64, f64) -> Option<f64>, |now, _| (now < 5_008.9).then_some(now)] {
        let room = Room { skips: &[(Skips::Speaker, 4.0, 5.0)], clock, ..HEADSET };
        let less = worst(&each_quarter(&room, &voice), 12.0);
        assert!(less > 30.0, "{less:.0} dB three seconds after it was back");
    }
}
