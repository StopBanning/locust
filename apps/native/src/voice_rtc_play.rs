//! The voice as it is heard: RTP packets put back in order, waited for just long enough, decoded, and made up where
//! the network lost them. In Electron the browser does this part; `voiceCall.ts` only plays the stream it is given.
//!
//! The speaker sets the pace. It asks for 20 ms whenever it runs low, so there is one clock to keep up with, and a
//! voice service whose clock runs a little fast or slow shows up here as a queue that grows or runs dry.

use std::{collections::BTreeMap, sync::Arc, time::{Duration, Instant}};

use super::super::peer::{FRAME, RATE};

/// 20 ms, the length Opus is sent in here and by every browser.
const STEP: u64 = FRAME as u64;
/// Longest Opus packet: 120 ms at 48 kHz.
const LONGEST: usize = 5_760;
/// A hole longer than this is not filled in: Opus has faded to nothing by then, and what follows is worth more.
const MOST_MADE_UP: u64 = 5;
/// The wait before a packet is played, in seconds: the lateness seen lately and one packet, within these.
const SHORTEST_WAIT: f64 = 0.040;
const LONGEST_WAIT: f64 = 0.240;
/// Packets kept at most: two seconds. A speaker that stopped asking resumes at what is being said now.
const MOST_WAITING: usize = 100;
/// Fading a voice in after silence, and joining two pieces of it: 5 ms and 10 ms.
const FADE_IN: usize = 240;
const JOIN: usize = 480;

pub(super) struct Packet {
    pub ssrc: u32,
    /// Counted on past 65,535, as is `time` (in 48 kHz samples) past its 32 bits.
    pub seq: u64,
    pub time: u64,
    pub opus: Arc<[u8]>,
    pub at: Instant,
}

/// How late packets have been coming, and so how long to hold them.
struct Lateness {
    since: Instant,
    /// The quickest trip lately, in seconds on a clock that means nothing by itself.
    quickest: Option<f64>,
    worst: f64,
}

impl Lateness {
    fn heard(&mut self, packet: &Packet) {
        let trip = packet.at.saturating_duration_since(self.since).as_secs_f64() - packet.time as f64 / f64::from(RATE);
        // A sender that stops its clock while nobody speaks comes back seconds "late": that is a new beginning.
        let quickest = self.quickest.map_or(trip, |quickest| if trip - quickest > 0.5 { trip } else { quickest.min(trip) });
        // Let the quickest trip go slowly up, so two clocks that drift apart are not taken for a slower network.
        self.quickest = Some(quickest + 2e-6);
        // One bad spell is half forgotten after three seconds.
        self.worst = (self.worst * 0.995).max(trip - quickest).min(LONGEST_WAIT);
    }

    fn wait(&self) -> u64 {
        ((self.worst + 0.020).clamp(SHORTEST_WAIT, LONGEST_WAIT) * f64::from(RATE)) as u64
    }
}

pub(super) struct Playout {
    decoder: opus_pure::OpusDecoder,
    ssrc: Option<u32>,
    waiting: BTreeMap<u64, Packet>,
    /// The next packet to play, by number and by its sender's clock. Anything older is too late.
    seq: u64,
    time: u64,
    playing: bool,
    /// Decoded and not yet asked for.
    ready: Vec<f32>,
    /// Steps filled in a row while nothing at all was here.
    made_up: u64,
    fade_in: bool,
    /// Steps in a row with more waiting than needed.
    behind: u32,
    late: Lateness,
}

impl Playout {
    pub fn new() -> Result<Self, String> {
        // One channel: the decoder folds a stereo voice down itself, and the call's speaker path is mono.
        let decoder = opus_pure::OpusDecoder::new(RATE as i32, 1).map_err(|_| super::super::peer::CANNOT_START)?;
        Ok(Self {
            decoder,
            ssrc: None,
            waiting: BTreeMap::new(),
            seq: 0,
            time: 0,
            playing: false,
            ready: Vec::new(),
            made_up: 0,
            fade_in: false,
            behind: 0,
            late: Lateness { since: Instant::now(), quickest: None, worst: 0.040 },
        })
    }

    pub fn push(&mut self, packet: Packet) {
        if self.ssrc != Some(packet.ssrc) {
            // Another source numbers its packets its own way.
            self.ssrc = Some(packet.ssrc);
            self.waiting.clear();
            self.playing = false;
            self.seq = 0;
            self.late.quickest = None;
        }
        if packet.seq < self.seq {
            return;
        }
        if packet.opus.is_empty() {
            // Padding: a browser tries the line's speed with a few of these every five seconds. It takes a number,
            // and says nothing about when sound comes.
            if !self.playing && self.waiting.is_empty() {
                return;
            }
        } else {
            self.late.heard(&packet);
        }
        self.waiting.insert(packet.seq, packet);
        while self.waiting.len() > MOST_WAITING {
            self.waiting.pop_first();
        }
    }

    /// The next 20 ms, or `None` while there is nothing to say.
    pub fn pull(&mut self, now: Instant) -> Option<Vec<f32>> {
        while self.ready.len() < FRAME {
            if !self.playing {
                if !self.ready.is_empty() {
                    self.ready.resize(FRAME, 0.0);
                    break;
                }
                let first = self.waiting.first_key_value()?.1;
                let wait = self.late.wait();
                let held = now.saturating_duration_since(first.at);
                if self.held() < wait && held < Duration::from_secs_f64(wait as f64 / f64::from(RATE)) {
                    return None;
                }
                (self.seq, self.time) = (first.seq, first.time);
                (self.playing, self.fade_in, self.made_up, self.behind) = (true, true, 0, 0);
            }
            self.step();
        }
        self.catch_up();
        // A damaged or hostile packet can decode to a million times full scale, and there may be headphones on.
        let mut out: Vec<f32> = self.ready.drain(..FRAME).map(|sample| sample.clamp(-1.0, 1.0)).collect();
        if std::mem::take(&mut self.fade_in) {
            for (i, sample) in out.iter_mut().take(FADE_IN).enumerate() {
                *sample *= i as f32 / FADE_IN as f32;
            }
        }
        Some(out)
    }

    /// How much is here to be played, in samples.
    pub fn held(&self) -> u64 {
        let queued = match (self.waiting.first_key_value(), self.waiting.last_key_value()) {
            (Some((_, first)), Some((_, last))) => last.time.saturating_sub(first.time) + STEP,
            _ => 0,
        };
        queued + self.ready.len() as u64
    }

    fn step(&mut self) {
        let Some((&first, packet)) = self.waiting.first_key_value() else {
            // Nothing came. Carry the sound on, falling, without counting it as lost: it may only be late.
            self.made_up += 1;
            let last = self.made_up >= MOST_MADE_UP;
            self.make_up(STEP as usize, last);
            self.playing = !last;
            return;
        };
        if first == self.seq && packet.opus.is_empty() {
            self.waiting.pop_first();
            self.seq += 1;
            return;
        }
        if first == self.seq {
            // The sender's clock can move on with no packet missing: it was silent. Keep a short pause, up to 100 ms.
            let pause = packet.time.saturating_sub(self.time + self.made_up * STEP);
            if pause > 0 && self.made_up == 0 {
                self.make_up(pause.min(MOST_MADE_UP * STEP) as usize, false);
            }
            if let Some((_, packet)) = self.waiting.pop_first() {
                self.play(&packet);
            }
            return;
        }
        let missing = first - self.seq;
        if packet.time <= self.time && self.made_up == 0 {
            // Numbers are missing and no time is: what was lost was padding.
            self.seq = first;
            return;
        }
        if self.made_up > 0 {
            // Already carried over while nothing was here.
            let skip = missing.min(self.made_up);
            self.made_up -= skip;
            self.seq += skip;
            self.time += skip * STEP;
            if skip == missing {
                self.made_up = 0;
            }
            return;
        }
        if missing > MOST_MADE_UP {
            (self.seq, self.time, self.fade_in) = (first, packet.time, true);
            return;
        }
        // Lost. The packet after the hole can carry a rougher copy of the one before it.
        let copy = (missing == 1).then(|| packet.opus.clone());
        let from = self.ready.len();
        self.ready.resize(from + FRAME, 0.0);
        let recovered = copy.is_some_and(|opus| matches!(self.decoder.decode_fec(&opus, FRAME, &mut self.ready[from..]), Ok(n) if n == FRAME));
        if !recovered {
            self.ready.truncate(from);
            self.make_up(FRAME, false);
        }
        self.seq += 1;
        self.time += STEP;
    }

    fn play(&mut self, packet: &Packet) {
        let from = self.ready.len();
        self.ready.resize(from + LONGEST, 0.0);
        let samples = match self.decoder.decode(&packet.opus, LONGEST, &mut self.ready[from..]) {
            Ok(samples) => samples.min(LONGEST),
            Err(_) => {
                self.ready.truncate(from);
                self.make_up(FRAME, false);
                FRAME
            }
        };
        self.ready.truncate(from + samples);
        self.seq = packet.seq + 1;
        self.time = packet.time + samples as u64;
        self.made_up = 0;
    }

    fn make_up(&mut self, samples: usize, and_stop: bool) {
        let from = self.ready.len();
        self.ready.resize(from + samples, 0.0);
        let filled = &mut self.ready[from..];
        for piece in filled.chunks_mut(FRAME) {
            // Opus fills whole 2.5 ms pieces only; anything else stays silent.
            if self.decoder.decode(&[], piece.len(), piece).is_err() {
                piece.fill(0.0);
            }
        }
        if and_stop {
            let count = filled.len() as f32;
            for (i, sample) in filled.iter_mut().enumerate() {
                *sample *= 1.0 - i as f32 / count;
            }
        }
    }

    /// Too much is waiting, after a slow spell or because the voice service's clock is the faster one: say a little
    /// of it quicker. Straight away in a pause, after a second in speech, at once when it is 200 ms.
    fn catch_up(&mut self) {
        let extra = self.held().saturating_sub(self.late.wait() + STEP);
        if !self.playing || extra < 2 * STEP {
            self.behind = 0;
            return;
        }
        self.behind += 1;
        let quiet = self.ready.iter().all(|sample| sample.abs() < 0.01);
        if !(quiet && self.behind >= 5 || self.behind >= 50 || extra >= 10 * STEP) {
            return;
        }
        while self.ready.len() < 2 * FRAME && self.waiting.first_key_value().is_some_and(|(&seq, _)| seq == self.seq) {
            self.step();
        }
        if self.ready.len() >= 2 * FRAME {
            shorten(&mut self.ready);
        }
    }
}

/// Take 5 to 20 ms out of the front of `voice`, where it best matches what follows, and blend over the join.
fn shorten(voice: &mut Vec<f32>) {
    let most = (voice.len() - JOIN).min(FRAME);
    let alike = |lag: usize| {
        let (mut both, mut far) = (0.0_f32, 1e-9_f32);
        for i in (0..JOIN).step_by(4) {
            both += voice[i] * voice[lag + i];
            far += voice[lag + i] * voice[lag + i];
        }
        both / far.sqrt()
    };
    let lag = (240..=most).rev().step_by(4).fold((most, f32::MIN), |best, lag| {
        let score = alike(lag);
        if score > best.1 { (lag, score) } else { best }
    }).0;
    for i in 0..JOIN {
        let across = i as f32 / JOIN as f32;
        voice[lag + i] = voice[i] * (1.0 - across) + voice[lag + i] * across;
    }
    voice.drain(..lag);
}
