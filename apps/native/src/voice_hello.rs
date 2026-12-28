//! The call behind a voice's first hello (core `voice_greeting.rs`): the live call's own connection and speaker, with
//! a recording where its microphone would be, and what the voice answers kept as a short WebM.

use std::{
    io::Cursor,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use locust_core::{
    invariants::lock,
    voice_audio::{AudioPeer, CallLink},
    voice_greeting::GreetingPeer,
};
use opus_pure::{Application, OpusEncoder};
use webm_iterable::{WebmWriter, matroska_spec::{Master, MatroskaSpec, SimpleBlock}};

use super::peer::{self, CANNOT_START, Devices, FRAME, Input, Output, RATE, Transport};

const FRAME_TIME: Duration = Duration::from_millis(20);
/// The longest greeting (voicePreview.ts:28 `speakMs`) and the quiet after it, with a second to spare.
const LONGEST: usize = 12 * RATE as usize;
const BITRATE: i32 = 48_000;

#[derive(Default)]
struct Said {
    asked: AtomicBool,
    over: AtomicBool,
    shut: AtomicBool,
}

struct HelloPeer {
    call: Box<dyn AudioPeer>,
    said: Arc<Said>,
    mic: thread::Thread,
    heard: Arc<Mutex<Heard>>,
}

pub(super) fn open(
    transport: Box<dyn Transport>, devices: &dyn Devices, hello: &[u8], cancel: &AtomicBool,
) -> Result<Box<dyn GreetingPeer>, String> {
    let hello = crate::voice_hw_play::decode_audio(hello)?;
    let hello = crate::voice_hw_play::prepare_output(&hello, RATE, 1)?;
    if hello.is_empty() {
        return Err(CANNOT_START.into());
    }
    let (said, heard) = (Arc::<Said>::default(), Arc::<Mutex<Heard>>::default());
    let transport = Box::new(Listening { line: transport, said: said.clone(), heard: heard.clone() });
    let desk = Desk { hello: Mutex::new(Some(hello)), said: said.clone(), mic: Mutex::new(None), speaker: devices };
    let call = peer::open(transport, &desk, cancel)?;
    let mic = lock(&desk.mic).take().ok_or(CANNOT_START)?;
    Ok(Box::new(HelloPeer { call, said, mic, heard }))
}

impl AudioPeer for HelloPeer {
    fn offer(&self) -> &str { self.call.offer() }
    fn accept(&mut self, answer: &str) -> Result<(), String> { self.call.accept(answer) }
    fn link(&self) -> CallLink { self.call.link() }
    fn set_muted(&mut self, muted: bool) { self.call.set_muted(muted); }
    fn take_levels(&self) -> [f32; 2] { self.call.take_levels() }
}

impl GreetingPeer for HelloPeer {
    fn say_hello(&mut self) {
        self.said.asked.store(true, Ordering::Release);
        self.mic.unpark();
    }

    fn hello_said(&self) -> bool {
        self.said.over.load(Ordering::Acquire)
    }

    fn finish(self: Box<Self>) -> Option<Vec<u8>> {
        let Self { call, heard, .. } = *self;
        // Hangs up, and waits for the thread that hears.
        drop(call);
        let pcm = std::mem::take(&mut lock(&heard).pcm);
        webm(&pcm)
    }
}

/// The person's own speaker, and no microphone.
struct Desk<'a> {
    hello: Mutex<Option<Vec<f32>>>,
    said: Arc<Said>,
    mic: Mutex<Option<thread::Thread>>,
    speaker: &'a dyn Devices,
}

impl Devices for Desk<'_> {
    fn microphone(&self, input: Input) -> Result<Box<dyn Send>, String> {
        let hello = lock(&self.hello).take().ok_or(CANNOT_START)?;
        let said = self.said.clone();
        let worker = thread::Builder::new()
            .name("talk-hello".into())
            .spawn(move || {
                locust_core::live_sound::thread_comes_first();
                say(&hello, &input, &said)
            })
            .map_err(|_| CANNOT_START)?;
        *lock(&self.mic) = Some(worker.thread().clone());
        Ok(Box::new(Saying { said: self.said.clone(), worker: Some(worker) }))
    }

    fn speaker(&self, output: Output) -> Result<Box<dyn Send>, String> {
        self.speaker.speaker(output)
    }
}

struct Saying {
    said: Arc<Said>,
    worker: Option<JoinHandle<()>>,
}

impl Drop for Saying {
    fn drop(&mut self) {
        self.said.shut.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            worker.thread().unpark();
            let _ = worker.join();
        }
    }
}

/// Waits to be asked, then says the hello as fast as a person would. Between and after, the line sends silence.
fn say(hello: &[f32], input: &Input, said: &Said) {
    while !said.asked.load(Ordering::Acquire) {
        if said.shut.load(Ordering::Acquire) {
            return;
        }
        thread::park();
    }
    let began = Instant::now();
    for (n, frame) in hello.chunks(FRAME).enumerate() {
        let due = began + FRAME_TIME * n as u32;
        while let Some(wait) = due.checked_duration_since(Instant::now()).filter(|wait| !wait.is_zero()) {
            if said.shut.load(Ordering::Acquire) {
                return;
            }
            thread::park_timeout(wait);
        }
        input.samples(frame);
    }
    said.over.store(true, Ordering::Release);
    // A microphone that goes away ends the call, and the answer is still to come.
    while !said.shut.load(Ordering::Acquire) {
        thread::park();
    }
}

/// The line, and a copy of what the voice says on it once the hello is over.
struct Listening {
    line: Box<dyn Transport>,
    said: Arc<Said>,
    heard: Arc<Mutex<Heard>>,
}

impl Transport for Listening {
    fn offer(&self) -> &str { self.line.offer() }
    fn accept(&mut self, answer: &str) -> Result<(), String> { self.line.accept(answer) }
    fn send(&mut self, samples: &[f32]) -> Result<(), String> { self.line.send(samples) }
    fn link(&self) -> CallLink { self.line.link() }

    fn receive(&mut self) -> Result<Option<Vec<f32>>, String> {
        let got = self.line.receive()?;
        if let Some(pcm) = &got && self.said.over.load(Ordering::Acquire) {
            lock(&self.heard).take(pcm, Instant::now());
        }
        Ok(got)
    }
}

#[derive(Default)]
struct Heard {
    pcm: Vec<f32>,
    began: Option<Instant>,
}

impl Heard {
    /// Nothing comes while the voice is silent, and a recording keeps its pauses: `now` says how long they were.
    fn take(&mut self, pcm: &[f32], now: Instant) {
        let began = *self.began.get_or_insert(now);
        let due = (now.saturating_duration_since(began).as_secs_f64() * f64::from(RATE)) as usize;
        // The speaker is kept a few frames ahead, so only a real gap counts.
        if due > self.pcm.len() + 5 * FRAME {
            self.pcm.resize(due.min(LONGEST), 0.0);
        }
        let room = LONGEST.saturating_sub(self.pcm.len());
        self.pcm.extend_from_slice(&pcm[..pcm.len().min(room)]);
    }
}

/// `pcm` (48 kHz mono) as WebM/Opus, as Electron's recorder keeps it (voicePreview.ts:150, 183-187).
fn webm(pcm: &[f32]) -> Option<Vec<u8>> {
    let first = pcm.iter().position(|sample| sample.abs() > 0.001)?;
    let pcm = &pcm[first / FRAME * FRAME..];
    let mut encoder = OpusEncoder::new(RATE as i32, 1, Application::Audio).ok()?;
    encoder.bitrate_bps = BITRATE;
    let mut packets = Vec::with_capacity(pcm.len() / FRAME + 1);
    let mut packet = [0; opus_pure::MAX_PACKET_BYTES];
    for frame in pcm.chunks(FRAME) {
        let mut whole = [0.0; FRAME];
        whole[..frame.len()].copy_from_slice(frame);
        let length = encoder.encode(&whole, FRAME, &mut packet).ok()?;
        packets.push(packet[..length].to_vec());
    }
    let mut head = b"OpusHead\x01\x01".to_vec();
    head.extend(312_u16.to_le_bytes());
    head.extend(RATE.to_le_bytes());
    head.extend([0, 0, 0]);

    use MatroskaSpec as M;
    let mut out = Cursor::new(Vec::new());
    let mut writer = WebmWriter::new(&mut out);
    let mut put = |tag: M| writer.write(&tag).ok();
    put(M::Ebml(Master::Start))?;
    put(M::DocType("webm".into()))?;
    put(M::Ebml(Master::End))?;
    put(M::Segment(Master::Start))?;
    put(M::Info(Master::Start))?;
    put(M::TimestampScale(1_000_000))?;
    put(M::MuxingApp("Locust".into()))?;
    put(M::WritingApp("Locust".into()))?;
    put(M::Info(Master::End))?;
    put(M::Tracks(Master::Start))?;
    put(M::TrackEntry(Master::Start))?;
    put(M::TrackNumber(1))?;
    put(M::TrackUID(1))?;
    put(M::TrackType(2))?;
    put(M::CodecID("A_OPUS".into()))?;
    put(M::CodecPrivate(head))?;
    put(M::Audio(Master::Start))?;
    put(M::SamplingFrequency(f64::from(RATE)))?;
    put(M::Channels(1))?;
    put(M::Audio(Master::End))?;
    put(M::TrackEntry(Master::End))?;
    put(M::Tracks(Master::End))?;
    // A second to a cluster.
    for (second, packets) in packets.chunks(50).enumerate() {
        put(M::Cluster(Master::Start))?;
        put(M::Timestamp(second as u64 * 1_000))?;
        for (n, packet) in packets.iter().enumerate() {
            put(SimpleBlock::new_uncheked(packet, 1, n as i16 * 20, false, None, false, true).into())?;
        }
        put(M::Cluster(Master::End))?;
    }
    put(M::Segment(Master::End))?;
    drop(writer);
    let bytes = out.into_inner();
    locust_core::voice_preview::valid_greeting(&bytes).then_some(bytes)
}

#[cfg(test)]
#[path = "voice_hello_tests.rs"]
mod tests;
