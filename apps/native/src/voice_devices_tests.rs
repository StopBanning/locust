//! What a device's own rate does to a call's sound, with tones and no device.

use super::*;
use std::f64::consts::TAU;

/// Bluetooth headsets in a call (16 and 24 kHz), music players (44.1), sound cards (96) and the call's own rate.
const RATES: [u32; 5] = [16_000, 24_000, 44_100, 48_000, 96_000];
/// Buffers as uneven as any device's, so an edge falls everywhere in the wave.
const BUFFERS: [usize; 7] = [512, 37, 441, 1, 1024, 160, 480];

fn tone(hz: f64, rate: u32, level: f64, seconds: f64) -> Vec<f32> {
    (0..(f64::from(rate) * seconds) as usize)
        .map(|i| ((TAU * hz * i as f64 / f64::from(rate)).sin() * level) as f32)
        .collect()
}

/// The loudness of the tone of `hz` in `pcm`, and how far all else is below it in dB. Another pitch, a gap or a click
/// is "all else". The first 50 ms, where a filter fills, is left out.
fn hear(pcm: &[f32], hz: f64, rate: u32) -> (f64, f64) {
    let pcm = &pcm[rate as usize / 20..];
    let (mut sin, mut cos) = (0.0, 0.0);
    // Whole waves only, so the two sums below are the tone and nothing of its edges.
    let wave = f64::from(rate) / hz;
    let whole = ((pcm.len() as f64 / wave / 10.0).floor() * 10.0 * wave).round() as usize;
    let pcm = &pcm[..whole];
    for (i, sample) in pcm.iter().enumerate() {
        let at = TAU * hz * i as f64 / f64::from(rate);
        sin += f64::from(*sample) * at.sin();
        cos += f64::from(*sample) * at.cos();
    }
    let (sin, cos) = (sin * 2.0 / whole as f64, cos * 2.0 / whole as f64);
    let rest: f64 = pcm
        .iter()
        .enumerate()
        .map(|(i, sample)| {
            let at = TAU * hz * i as f64 / f64::from(rate);
            (f64::from(*sample) - sin * at.sin() - cos * at.cos()).powi(2)
        })
        .sum();
    let level = sin.hypot(cos);
    (level, 10.0 * (level * level / 2.0 / (rest / whole as f64).max(1e-14)).log10())
}

fn loudness(pcm: &[f32]) -> f32 {
    (pcm.iter().map(|v| v * v).sum::<f32>() / pcm.len().max(1) as f32).sqrt()
}

/// What the call hears of `mono` played into a stereo microphone, in the buffers given.
fn through_microphone(mono: &[f32], rate: u32, buffers: &[usize]) -> Vec<f32> {
    let (input, heard) = Input::connected();
    let mut microphone = Microphone::new(input, rate, 2, None).unwrap();
    let (mut at, mut turn) = (0, buffers.iter().cycle());
    while at < mono.len() {
        let end = (at + turn.next().unwrap()).min(mono.len());
        let stereo: Vec<f32> = mono[at..end].iter().flat_map(|v| [v * 1.5, v * 0.5]).collect();
        microphone.heard(&stereo, None, &|v| v);
        at = end;
    }
    drop(microphone);
    heard.iter().flatten().collect()
}

/// What the left of a stereo speaker plays of `pcm`, asked for in the buffers given.
fn through_speaker(pcm: &[f32], rate: u32, buffers: &[usize]) -> Vec<f32> {
    let mut speaker = Speaker::new(Output::saying(pcm), rate, 2, None).unwrap();
    let wanted = pcm.len() * rate as usize / RATE as usize;
    let (mut played, mut turn) = (Vec::new(), buffers.iter().cycle());
    while played.len() < wanted {
        let mut stereo = vec![9.0f32; 2 * turn.next().unwrap()];
        speaker.play(&mut stereo, None, &|v| v);
        for frame in stereo.chunks_exact(2) {
            assert_eq!(frame[0], frame[1], "both sides play the voice");
            played.push(frame[0]);
        }
    }
    played.truncate(wanted);
    played
}

#[test]
fn a_microphone_of_any_rate_is_heard_at_its_own_pitch_and_level() {
    for rate in RATES {
        for hz in [200.0, 1_000.0, 5_000.0] {
            let heard = through_microphone(&tone(hz, rate, 0.5, 0.5), rate, &BUFFERS);
            let long = heard.len() as f64 / f64::from(RATE);
            assert!((0.48..=0.5).contains(&long), "{rate} Hz: {long} s of 0.5");
            let (level, clean) = hear(&heard, hz, RATE);
            assert!((level - 0.5).abs() < 0.01, "{hz} Hz at {rate}: level {level:.3}");
            assert!(clean > 50.0, "{hz} Hz at {rate}: all else is only {clean:.0} dB below");
        }
    }
}

#[test]
fn a_speaker_of_any_rate_plays_the_voice_at_its_own_pitch_and_level() {
    for rate in RATES {
        for hz in [200.0, 1_000.0, 5_000.0] {
            let played = through_speaker(&tone(hz, RATE, 0.5, 0.5), rate, &BUFFERS);
            let (level, clean) = hear(&played, hz, rate);
            assert!((level - 0.5).abs() < 0.01, "{hz} Hz at {rate}: level {level:.3}");
            assert!(clean > 50.0, "{hz} Hz at {rate}: all else is only {clean:.0} dB below");
        }
    }
}

// Without a filter, a pitch the other side cannot carry comes back as another one, in the middle of speech.
#[test]
fn a_pitch_the_other_side_cannot_carry_is_silence_and_not_another_pitch() {
    let heard = through_microphone(&tone(30_000.0, 96_000, 0.5, 0.3), 96_000, &BUFFERS);
    assert!(loudness(&heard[2_400..]) < 0.001, "30 kHz into 48: {}", loudness(&heard[2_400..]));
    let played = through_speaker(&tone(10_000.0, RATE, 0.5, 0.3), 16_000, &BUFFERS);
    assert!(loudness(&played[800..]) < 0.001, "10 kHz out of 16: {}", loudness(&played[800..]));
}

#[test]
fn where_a_device_cuts_its_buffers_is_not_heard() {
    for rate in RATES {
        let voice = tone(700.0, rate, 0.5, 0.3);
        let (cut, whole) = (through_microphone(&voice, rate, &BUFFERS), through_microphone(&voice, rate, &[480]));
        assert_eq!(cut, whole, "microphone at {rate}");
        let voice = tone(700.0, RATE, 0.5, 0.3);
        let (cut, whole) = (through_speaker(&voice, rate, &BUFFERS), through_speaker(&voice, rate, &[480]));
        assert_eq!(cut, whole, "speaker at {rate}");
    }
}

#[test]
fn a_device_at_the_calls_own_rate_adds_no_delay_and_changes_no_sample() {
    let voice = tone(700.0, RATE, 0.5, 0.1);
    assert_eq!(through_microphone(&voice, RATE, &BUFFERS), voice);
    assert_eq!(through_speaker(&voice, RATE, &BUFFERS), voice);
}

// The relay keeps as much of the voice ready as the speaker takes at once, counted at the call's rate.
#[test]
fn a_slow_speakers_buffer_is_counted_in_the_calls_own_samples() {
    for (rate, frames, least) in [(16_000, 512, 1_536), (44_100, 512, 558), (48_000, 512, 512), (96_000, 512, 256)] {
        let mut speaker = Speaker::new(Output::saying(&vec![0.1; 9_600]), rate, 1, None).unwrap();
        speaker.play(&mut vec![0.0f32; frames], None, &|v| v);
        let (gulp, waiting) = speaker.output.counts();
        assert!(gulp >= least, "{rate}: {gulp} of {least}");
        // Whole frames leave the queue, so one may be partly played.
        assert!(9_600 - waiting <= gulp + FRAME, "{rate}: took {} and said {gulp}", 9_600 - waiting);
    }
}

#[test]
fn one_broken_sample_is_silence_and_does_not_stay_in_the_sound() {
    let mut voice = tone(1_000.0, 44_100, 0.5, 0.5);
    voice[100] = f32::NAN;
    voice[200] = f32::INFINITY;
    let (level, clean) = hear(&through_microphone(&voice, 44_100, &BUFFERS), 1_000.0, RATE);
    assert!((level - 0.5).abs() < 0.01 && clean > 50.0, "microphone: {level:.3}, {clean:.0} dB");
    let mut voice = tone(1_000.0, RATE, 0.5, 0.5);
    voice[100] = f32::NAN;
    let (level, clean) = hear(&through_speaker(&voice, 44_100, &BUFFERS), 1_000.0, 44_100);
    assert!((level - 0.5).abs() < 0.01 && clean > 50.0, "speaker: {level:.3}, {clean:.0} dB");
}

#[test]
fn a_late_buffer_or_a_speaker_followed_to_another_device_does_not_end_the_call() {
    use cpal::ErrorKind;
    for kind in [ErrorKind::Xrun, ErrorKind::DeviceChanged, ErrorKind::RealtimeDenied] {
        assert!(!stops_the_sound(kind), "{kind:?}");
    }
    for kind in [
        ErrorKind::DeviceNotAvailable,
        ErrorKind::StreamInvalidated,
        ErrorKind::PermissionDenied,
        ErrorKind::BackendError,
        ErrorKind::Other,
    ] {
        assert!(stops_the_sound(kind), "{kind:?}");
    }
}
