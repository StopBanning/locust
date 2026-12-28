//! The hello and what comes back, with no microphone, no speaker and no network.

use super::*;
use std::{collections::VecDeque, f32::consts::TAU};

const WAIT: Duration = Duration::from_secs(20);

fn tone(pitch: f32, samples: usize) -> Vec<f32> {
    (0..samples).map(|at| (TAU * pitch * at as f32 / RATE as f32).sin() * 0.4).collect()
}

/// How loud `pitch` is in `sound`, as the height of its wave.
fn level(sound: &[f32], pitch: f32) -> f32 {
    let (mut re, mut im) = (0.0, 0.0);
    for (at, sample) in sound.iter().enumerate() {
        let (sin, cos) = (TAU * pitch * at as f32 / RATE as f32).sin_cos();
        re += sample * cos;
        im += sample * sin;
    }
    2.0 * f32::hypot(re, im) / sound.len() as f32
}

#[derive(Default)]
struct Wire {
    sent: Vec<f32>,
    /// What the voice says next.
    voice: VecDeque<Vec<f32>>,
}

struct Line(Arc<Mutex<Wire>>);

impl Transport for Line {
    fn offer(&self) -> &str { "an offer" }
    fn accept(&mut self, _: &str) -> Result<(), String> { Ok(()) }
    fn send(&mut self, samples: &[f32]) -> Result<(), String> {
        lock(&self.0).sent.extend_from_slice(samples);
        Ok(())
    }
    fn receive(&mut self) -> Result<Option<Vec<f32>>, String> { Ok(lock(&self.0).voice.pop_front()) }
}

/// A speaker that takes all it is given, and a microphone nobody may open.
struct Room(Arc<Mutex<Vec<f32>>>);

struct Playing(Arc<AtomicBool>, Option<JoinHandle<()>>);

impl Drop for Playing {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
        let _ = self.1.take().unwrap().join();
    }
}

impl Devices for Room {
    fn microphone(&self, _: Input) -> Result<Box<dyn Send>, String> {
        panic!("a hello never opens the microphone")
    }
    fn speaker(&self, mut output: Output) -> Result<Box<dyn Send>, String> {
        let (stop, heard) = (Arc::<AtomicBool>::default(), self.0.clone());
        let shut = stop.clone();
        let worker = thread::spawn(move || {
            while !shut.load(Ordering::Acquire) {
                for _ in 0..FRAME {
                    let sample = output.next();
                    if sample != 0.0 { lock(&heard).push(sample); }
                }
                thread::sleep(Duration::from_millis(1));
            }
        });
        Ok(Box::new(Playing(stop, Some(worker))))
    }
}

fn until(why: &str, mut ready: impl FnMut() -> bool) {
    let end = Instant::now() + WAIT;
    while !ready() {
        assert!(Instant::now() < end, "{why}");
        thread::sleep(Duration::from_millis(1));
    }
}

/// A 24 kHz WAV, as the computer's own speech makes one.
fn wav(pitch: f32, samples: usize) -> Vec<u8> {
    let pcm: Vec<u8> = (0..samples)
        .flat_map(|at| (((TAU * pitch * at as f32 / 24_000.0).sin() * 13_000.0) as i16).to_le_bytes()).collect();
    let mut out = b"RIFF".to_vec();
    out.extend((36 + pcm.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16_u32.to_le_bytes());
    out.extend([1_u16, 1].map(u16::to_le_bytes).concat());
    out.extend([24_000_u32, 48_000].map(u32::to_le_bytes).concat());
    out.extend([2_u16, 16].map(u16::to_le_bytes).concat());
    out.extend(b"data");
    out.extend((pcm.len() as u32).to_le_bytes());
    out.extend(pcm);
    out
}

#[test]
fn a_hello_goes_into_the_call_only_and_what_comes_back_is_heard_and_kept() {
    let (wire, played) = (Arc::<Mutex<Wire>>::default(), Arc::<Mutex<Vec<f32>>>::default());
    // Half a second at 600 Hz.
    let hello = wav(600.0, 12_000);
    let mut peer = open(Box::new(Line(wire.clone())), &Room(played.clone()), &hello, &AtomicBool::new(false)).unwrap();
    peer.accept("an answer").unwrap();
    // Something the voice says before the hello is heard, and is not the greeting.
    lock(&wire).voice.extend(tone(900.0, 10 * FRAME).chunks(FRAME).map(<[f32]>::to_vec));
    until("the voice before the hello was never played", || lock(&played).len() > 9 * FRAME);
    assert!(lock(&wire).sent.is_empty(), "nothing is said before it is asked for");
    assert!(!peer.hello_said());

    peer.say_hello();
    until("the hello was never said", || peer.hello_said());
    until("the hello never reached the call", || lock(&wire).sent.len() >= 23_000);
    let sent = lock(&wire).sent.clone();
    assert!(level(&sent[..19_200], 600.0) > 0.3, "at its own pitch, as loud as it was made");

    lock(&wire).voice.extend(tone(440.0, 50 * FRAME).chunks(FRAME).map(<[f32]>::to_vec));
    until("the greeting was never played", || lock(&played).len() > 58 * FRAME);
    let kept = peer.finish().expect("a greeting to keep");
    assert!(locust_core::voice_preview::valid_greeting(&kept));
    let kept = crate::voice_hw_play::decode_audio(&kept).unwrap();
    assert_eq!((kept.sample_rate, kept.channels), (RATE, 1));
    assert!(kept.samples.len() >= 48 * FRAME, "{}", kept.samples.len());
    // A tenth of a second at a time: a machine that stalls puts a pause in what was heard.
    let most = |pitch| kept.samples.chunks_exact(5 * FRAME).map(|piece| level(piece, pitch)).fold(0.0, f32::max);
    assert!(most(440.0) > 0.3, "{}", most(440.0));
    assert!(most(900.0) < 0.1 && most(600.0) < 0.1, "neither the hello nor what came before it");
    assert!(lock(&played).len() <= 60 * FRAME, "the hello never reaches the speaker");
}

#[test]
fn a_hello_can_be_hung_up_before_and_while_it_is_said() {
    for asked in [false, true] {
        let wire = Arc::<Mutex<Wire>>::default();
        let mut peer = open(Box::new(Line(wire.clone())), &Room(Arc::default()), &wav(600.0, 24_000 * 30), &AtomicBool::new(false)).unwrap();
        peer.accept("an answer").unwrap();
        if asked {
            peer.say_hello();
            until("the hello never began", || !lock(&wire).sent.is_empty());
        }
        let began = Instant::now();
        assert_eq!(peer.finish(), None, "nothing came back");
        assert!(began.elapsed() < WAIT, "half a minute of hello is not waited for");
    }
}

#[test]
fn a_recording_keeps_the_voices_pauses_and_has_an_end() {
    let (began, frame) = (Instant::now(), vec![0.4; FRAME]);
    let mut heard = Heard::default();
    let at = |frames: u32| began + FRAME_TIME * frames;
    // The speaker is kept a little ahead: frames that come together are not a pause, and a slightly late one is not.
    for now in [0, 0, 0, 5] {
        heard.take(&frame, at(now));
    }
    assert_eq!(heard.pcm.len(), 4 * FRAME);
    heard.take(&frame, at(50));
    assert_eq!(heard.pcm.len(), 51 * FRAME);
    assert!(heard.pcm[4 * FRAME..50 * FRAME].iter().all(|sample| *sample == 0.0));
    heard.take(&frame, at(100_000));
    heard.take(&frame, at(100_001));
    assert_eq!(heard.pcm.len(), LONGEST);
}

#[test]
fn silence_is_not_a_greeting() {
    assert_eq!(webm(&[]), None);
    assert_eq!(webm(&vec![0.0; RATE as usize]), None);
    // The wait before the voice began is left out.
    let mut late = vec![0.0; RATE as usize];
    late.extend(tone(440.0, RATE as usize));
    let kept = crate::voice_hw_play::decode_audio(&webm(&late).unwrap()).unwrap();
    assert_eq!(kept.samples.len(), RATE as usize);
}
