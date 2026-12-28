//! Talk's live connection: Electron's `RTCPeerConnection` (`renderer/src/voiceCall.ts`), made with str0m.
//!
//! The offer has what that window's has: one audio track each way, then the `oai-events` data channel, whole and at
//! once, since nothing trickles on this route (voiceCall.ts:6-8, 120-134). There is no STUN or TURN server, only this
//! computer's own addresses, because voiceCall.ts:115 makes its connection with no `iceServers`.
//!
//! str0m opens no socket and starts no thread. The thread here does both, and sleeps until a packet, 20 ms of
//! microphone or its next deadline is there. The window never waits for it.

use std::{
    io::ErrorKind,
    net::{IpAddr, SocketAddr, UdpSocket as StdSocket},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

use locust_core::voice_audio::CallLink;
use mio::{Events, Interest, Poll, Token, Waker, net::UdpSocket};
use str0m::{
    Candidate, Event, IceConnectionState, Input, Output, Rtc, RtcError,
    change::{SdpAnswer, SdpPendingOffer},
    format::Codec,
    media::{Direction, MediaKind, Mid, Pt},
    net::{Protocol, Receive},
    rtp::{ExtensionValues, RtpWrite},
};

use super::peer::{CANNOT_START, FRAME, RATE, Transport, check_cancel};

#[path = "voice_rtc_crypto.rs"]
mod crypto;
#[path = "voice_rtc_play.rs"]
mod play;
#[cfg(test)]
#[path = "voice_rtc_tests.rs"]
mod tests;

/// voiceCall.ts:154, 162.
const NOT_CONNECTED: &str = "The call did not connect. Check your internet connection and try again.";
/// voiceCall.ts:182.
pub(super) const DROPPED: &str = "The connection to the voice service dropped.";

const FRAME_TIME: Duration = Duration::from_millis(20);
/// Room for a quarter of a second of microphone and a second of voice, past which the newest is dropped.
const MIC_QUEUE: usize = 12;
const HEARD_QUEUE: usize = 50;
/// What a browser sends speech at.
const BITRATE: i32 = 32_000;

/// voiceCall.ts:41-50 `TIMINGS`. Its third, `gatherMs`, has nothing to wait for here: every address is this
/// computer's own and known at once.
#[derive(Clone, Copy)]
struct Timings {
    connect: Duration,
    reconnect: Duration,
    /// How long without one packet before the connection counts as `disconnected`: Chromium's own time, measured on
    /// 156 at 6.8 and 7.5 s.
    silent: Duration,
}

const TIMINGS: Timings =
    Timings { connect: Duration::from_secs(15), reconnect: Duration::from_secs(8), silent: Duration::from_secs(7) };

/// What the wire is doing, as `RTCPeerConnection.connectionState` would say it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wire {
    Connecting,
    Connected,
    Disconnected,
    Failed,
}

/// The two waits of voiceCall.ts:147-187: one for the call to come up, one for it to come back.
struct Patience {
    timings: Timings,
    began: Instant,
    up: bool,
    gone: Option<Instant>,
}

impl Patience {
    fn new(timings: Timings, began: Instant) -> Self {
        Self { timings, began, up: false, gone: None }
    }

    fn judge(&mut self, wire: Wire, now: Instant) -> CallLink {
        match wire {
            Wire::Connected => {
                self.up = true;
                self.gone = None;
            }
            Wire::Failed => return CallLink::Ended(if self.up { DROPPED } else { NOT_CONNECTED }),
            Wire::Connecting | Wire::Disconnected if self.up => _ = self.gone.get_or_insert(now),
            Wire::Connecting | Wire::Disconnected => {}
        }
        match self.deadline() {
            Some(end) if now >= end => CallLink::Ended(if self.up { DROPPED } else { NOT_CONNECTED }),
            _ if self.up => CallLink::Connected,
            _ => CallLink::Connecting,
        }
    }

    fn deadline(&self) -> Option<Instant> {
        if self.up {
            self.gone.map(|gone| gone + self.timings.reconnect)
        } else {
            Some(self.began + self.timings.connect)
        }
    }
}

/// What the call's thread tells the rest, and the one thing it is told.
#[derive(Default)]
struct Shared {
    link: AtomicU8,
    hang_up: AtomicBool,
}

impl Shared {
    fn say(&self, link: CallLink) {
        self.link.store(
            match link {
                CallLink::Connecting => 0,
                CallLink::Connected => 1,
                CallLink::Ended(NOT_CONNECTED) => 2,
                CallLink::Ended(DROPPED) => 3,
                CallLink::Ended(_) => 4,
            },
            Ordering::Release,
        );
    }

    fn link(&self) -> CallLink {
        match self.link.load(Ordering::Acquire) {
            0 => CallLink::Connecting,
            1 => CallLink::Connected,
            2 => CallLink::Ended(NOT_CONNECTED),
            3 => CallLink::Ended(DROPPED),
            _ => CallLink::Ended(CANNOT_START),
        }
    }
}

/// Says the call is over if its thread stops in any way that has not said so itself.
struct LastWord(Arc<Shared>);

impl Drop for LastWord {
    fn drop(&mut self) {
        match self.0.link() {
            CallLink::Connecting => self.0.say(CallLink::Ended(CANNOT_START)),
            CallLink::Connected => self.0.say(CallLink::Ended(DROPPED)),
            CallLink::Ended(_) => {}
        }
    }
}

/// The peer's side of the connection: made with its offer, started by the answer, closed when dropped.
pub(super) struct RtcTransport {
    offer: String,
    line: Option<(Line, SdpPendingOffer)>,
    shared: Arc<Shared>,
    waker: Arc<Waker>,
    /// Microphone samples short of a whole frame.
    spoken: Vec<f32>,
    mic: SyncSender<Vec<f32>>,
    heard: Receiver<play::Packet>,
    playout: play::Playout,
}

/// `NativeAudio`'s factory: a connection from this computer's own addresses.
pub(super) fn open(cancel: &AtomicBool) -> Result<Box<dyn Transport>, String> {
    check_cancel(cancel)?;
    Ok(Box::new(RtcTransport::offering(&own_addresses(), TIMINGS)?))
}

/// The addresses a packet can leave from. The first two are the ones the system would choose for the internet; asking
/// sends nothing, and the addresses asked about belong to no one (RFC 5737, RFC 3849). `interfaces` lists none on
/// Windows, where those two are all there is.
fn own_addresses() -> Vec<IpAddr> {
    let chosen = [("0.0.0.0:0", "192.0.2.1:9"), ("[::]:0", "[2001:db8::1]:9")].into_iter().filter_map(|(from, to)| {
        let socket = StdSocket::bind(from).ok()?;
        socket.connect(to).ok()?;
        Some(socket.local_addr().ok()?.ip())
    });
    let listed = locust_core::phone_server::interfaces().into_iter().filter(|one| !one.internal)
        .filter_map(|one| one.address.parse().ok());
    let mut own: Vec<IpAddr> = Vec::new();
    for ip in chosen.chain(listed) {
        if !ip.is_loopback() && !ip.is_unspecified() && !own.contains(&ip) {
            own.push(ip);
        }
    }
    own
}

impl RtcTransport {
    fn offering(addresses: &[IpAddr], timings: Timings) -> Result<Self, String> {
        let (mut line, mut end) = Self::unconnected(addresses, timings)?;
        let mut change = line.rtc.sdp_api();
        line.audio = change.add_media(MediaKind::Audio, Direction::SendRecv, None, None, None);
        change.add_channel("oai-events".into());
        let (offer, pending) = change.apply().ok_or(CANNOT_START)?;
        // The name before the session number is the maker's; a browser gives none.
        end.offer = offer.to_sdp_string().lines().fold(String::new(), |sdp, line| {
            let line = match line.strip_prefix("o=").and_then(|origin| origin.split_once(' ')) {
                Some((_, session)) => format!("o=- {session}"),
                None => line.to_owned(),
            };
            sdp + &line + "\r\n"
        });
        end.line = Some((line, pending));
        Ok(end)
    }

    /// A line with its sockets open and nothing agreed yet, and this end of it.
    fn unconnected(addresses: &[IpAddr], timings: Timings) -> Result<(Line, Self), String> {
        let failed = |_| CANNOT_START.to_owned();
        let poll = Poll::new().map_err(failed)?;
        let waker = Arc::new(Waker::new(poll.registry(), Token(usize::MAX)).map_err(failed)?);
        let mut config = Rtc::builder()
            .set_crypto_provider(Arc::new(crypto::provider()))
            .clear_codecs()
            .enable_opus(true, false)
            // Packets as they come. The wait for a late one is `play`'s, which knows what has been played.
            .set_rtp_mode(true);
        // As often as the browser looks whether the other end is still there.
        config.set_max_stun_rto(Duration::from_millis(2_500));
        let mut rtc = config.build(Instant::now());

        let mut sockets = Vec::new();
        for (at, address) in addresses.iter().enumerate() {
            // An address that has just gone, or cannot be bound, leaves the others.
            let Ok(mut socket) = UdpSocket::bind(SocketAddr::new(*address, 0)) else { continue };
            let Ok(local) = socket.local_addr() else { continue };
            let Ok(candidate) = Candidate::host(local, Protocol::Udp) else { continue };
            poll.registry().register(&mut socket, Token(at), Interest::READABLE).map_err(failed)?;
            if rtc.add_local_candidate(candidate).is_some() {
                sockets.push((local, socket));
            }
        }
        if sockets.is_empty() {
            return Err(CANNOT_START.into());
        }

        let mut voice = opus_pure::OpusEncoder::new(RATE as i32, 1, opus_pure::Application::Voip)
            .map_err(|_| CANNOT_START)?;
        // Half the work of the usual 9 for speech nobody can tell apart; and a rough copy of each frame in the next.
        voice.bitrate_bps = BITRATE;
        voice.complexity = 5;
        voice.use_inband_fec = true;
        voice.packet_loss_perc = 10;

        let shared = Arc::new(Shared::default());
        let (mic, spoken) = mpsc::sync_channel(MIC_QUEUE);
        let (said, heard) = mpsc::sync_channel(HEARD_QUEUE);
        let now = Instant::now();
        let line = Line {
            rtc,
            poll,
            sockets,
            audio: Mid::from("0"),
            opus: None,
            voice,
            seq: u64::from(first_number()),
            time: 0,
            spoke: now,
            quiet: false,
            begun: false,
            spoken,
            said,
            ice: true,
            connected: false,
            failed: false,
            leaving: None,
            heard: now,
            timings,
            shared: shared.clone(),
        };
        let end = Self {
            offer: String::new(),
            line: None,
            shared,
            waker,
            spoken: Vec::with_capacity(FRAME),
            mic,
            heard,
            playout: play::Playout::new()?,
        };
        Ok((line, end))
    }
}

/// Where packet numbers start: anywhere in the lower half, so the first ones cannot wrap (RFC 3711 §3.3.1).
fn first_number() -> u16 {
    use std::hash::{BuildHasher, Hasher};
    std::collections::hash_map::RandomState::new().build_hasher().finish() as u16 & 0x7fff
}

impl Transport for RtcTransport {
    fn offer(&self) -> &str {
        &self.offer
    }

    /// Take the answer and start connecting. This returns at once; `link` says how it goes.
    fn accept(&mut self, answer: &str) -> Result<(), String> {
        let (mut line, pending) = self.line.take().ok_or(CANNOT_START)?;
        let answer = SdpAnswer::from_sdp_string(answer).map_err(|_| CANNOT_START)?;
        line.rtc.sdp_api().accept_answer(pending, answer).map_err(|_| CANNOT_START)?;
        thread::Builder::new().name("talk-line".into()).spawn(move || line.run()).map_err(|_| CANNOT_START)?;
        Ok(())
    }

    fn send(&mut self, samples: &[f32]) -> Result<(), String> {
        self.spoken.extend_from_slice(samples);
        while self.spoken.len() >= FRAME {
            let frame = self.spoken.drain(..FRAME).collect();
            // A line that is busy loses a frame rather than fall behind; one that has gone says so through `link`.
            if self.mic.try_send(frame).is_ok() {
                let _ = self.waker.wake();
            }
        }
        Ok(())
    }

    fn receive(&mut self) -> Result<Option<Vec<f32>>, String> {
        while let Ok(packet) = self.heard.try_recv() {
            self.playout.push(packet);
        }
        Ok(self.playout.pull(Instant::now()))
    }

    fn link(&self) -> CallLink {
        self.shared.link()
    }
}

impl Drop for RtcTransport {
    fn drop(&mut self) {
        // The line says goodbye and closes its sockets by itself; whoever hangs up does not wait for that.
        self.shared.hang_up.store(true, Ordering::Release);
        let _ = self.waker.wake();
    }
}

/// The call's own thread and everything it owns.
struct Line {
    rtc: Rtc,
    poll: Poll,
    sockets: Vec<(SocketAddr, UdpSocket)>,
    audio: Mid,
    /// The number the answer gave Opus.
    opus: Option<Pt>,
    voice: opus_pure::OpusEncoder,
    seq: u64,
    /// This side's sound so far, in samples.
    time: u32,
    /// When the last frame was sent, whether it was only silence, and whether any has been.
    spoke: Instant,
    quiet: bool,
    begun: bool,
    spoken: Receiver<Vec<f32>>,
    said: SyncSender<play::Packet>,
    ice: bool,
    connected: bool,
    failed: bool,
    /// When the other end said goodbye. No sound comes or goes after that, whatever else may.
    leaving: Option<Instant>,
    /// When anything last came from the other end.
    heard: Instant,
    timings: Timings,
    shared: Arc<Shared>,
}

impl Line {
    fn run(mut self) {
        locust_core::live_sound::thread_comes_first();
        let _last_word = LastWord(self.shared.clone());
        let mut patience = Patience::new(self.timings, Instant::now());
        let mut events = Events::with_capacity(16);
        let mut packet = vec![0_u8; 2_048];
        while !self.shared.hang_up.load(Ordering::Acquire) {
            self.read(&mut packet);
            self.speak();
            self.step(Input::Timeout(Instant::now()));
            let next = self.drain();

            let now = Instant::now();
            let link = patience.judge(self.wire(now), now);
            self.shared.say(link);
            if matches!(link, CallLink::Ended(_)) {
                break;
            }
            let mut until = next;
            if self.connected {
                until = until.min(self.quiet_from());
                let silent = self.silent_from();
                if silent > now {
                    until = until.min(silent);
                }
            }
            if let Some(deadline) = patience.deadline() {
                until = until.min(deadline);
            }
            // At least a millisecond, so that nothing already due can turn this into a spin.
            let wait = until.saturating_duration_since(now).max(Duration::from_millis(1));
            if self.poll.poll(&mut events, Some(wait)).is_err_and(|why| why.kind() != ErrorKind::Interrupted) {
                return;
            }
        }
        // What a browser's `close()` sends, so the other end need not wait to find out.
        if self.rtc.close().is_ok() {
            self.drain();
        }
    }

    fn wire(&self, now: Instant) -> Wire {
        if self.failed {
            Wire::Failed
        } else if !self.connected {
            Wire::Connecting
        } else if !self.ice || now >= self.silent_from() {
            // Asked of the packets, not of str0m: by the time it gives up on a path (18 s) it has let go of it, and
            // nothing could come back.
            Wire::Disconnected
        } else {
            Wire::Connected
        }
    }

    /// When the other end will have been silent for too long. After its goodbye, packets that say only that its
    /// computer is there do not count, or a call with no sound in it would stay on the screen.
    fn silent_from(&self) -> Instant {
        self.leaving.map_or(self.heard, |left| left.min(self.heard)) + self.timings.silent
    }

    /// Everything the sockets have. An error is a network that is away for now, which `heard` will show.
    fn read(&mut self, packet: &mut [u8]) {
        for at in 0..self.sockets.len() {
            let mut errors = 0;
            loop {
                let (local, socket) = &self.sockets[at];
                let (local, came) = (*local, socket.recv_from(packet));
                match came {
                    Ok((length, from)) => {
                        let Ok(contents) = packet[..length].try_into() else { continue };
                        let now = Instant::now();
                        let input = Input::Receive(now, Receive { proto: Protocol::Udp, source: from, destination: local, contents });
                        if self.rtc.accepts(&input) {
                            self.heard = now;
                            self.step(input);
                            self.drain();
                        }
                    }
                    Err(why) if why.kind() == ErrorKind::WouldBlock => break,
                    Err(_) if errors < 8 => errors += 1,
                    Err(_) => break,
                }
            }
        }
    }

    fn step(&mut self, input: Input) {
        if let Err(why) = self.rtc.handle_input(input) {
            self.trouble(&why);
        }
    }

    /// A connection that breaks has failed. One whose other end is saying goodbye has not (see `hear`), though str0m
    /// can report that as an error: the data channel closes first, and then has nothing left to close.
    fn trouble(&mut self, why: &RtcError) {
        if matches!(why, RtcError::Sctp(_)) {
            self.leaving.get_or_insert_with(Instant::now);
        }
        self.failed |= self.leaving.is_none();
    }

    /// Everything str0m has to say or send, until it names the time it next wants to be asked.
    fn drain(&mut self) -> Instant {
        loop {
            match self.rtc.poll_output() {
                Ok(Output::Timeout(next)) => return next,
                Ok(Output::Transmit(out)) => {
                    if let Some((_, socket)) = self.sockets.iter().find(|(local, _)| *local == out.source) {
                        let _ = socket.send_to(&out.contents, out.destination);
                    }
                }
                Ok(Output::Event(event)) => self.hear(event),
                Err(why) => {
                    self.trouble(&why);
                    return Instant::now() + FRAME_TIME;
                }
            }
        }
    }

    fn hear(&mut self, event: Event) {
        match event {
            Event::Connected => {
                self.connected = true;
                self.heard = Instant::now();
                self.spoke = self.heard;
                let answered = self.rtc.media(self.audio).map(|media| media.remote_pts().to_vec()).unwrap_or_default();
                self.opus = self.rtc.codec_config().params().iter()
                    .find(|params| params.spec().codec == Codec::Opus && answered.contains(&params.pt()))
                    .map(|params| params.pt());
                // An answer without Opus has no voice in it.
                self.failed |= self.opus.is_none();
            }
            Event::IceConnectionStateChange(state) => self.ice = state != IceConnectionState::Disconnected,
            Event::RtpPacket(packet) if Some(packet.header.payload_type) == self.opus => {
                let _ = self.said.try_send(play::Packet {
                    ssrc: *packet.header.ssrc,
                    seq: *packet.seq_no,
                    time: packet.time.numer(),
                    opus: packet.payload,
                    at: packet.timestamp,
                });
            }
            // The other end's goodbye. Chromium says nothing at it either: Codex says that a call ended, and if it does
            // not, the silence that follows ends it here. Saying "dropped" at once would beat Codex to it.
            Event::Closed => _ = self.leaving.get_or_insert_with(Instant::now),
            // `oai-events` is opened and not listened to, as in voiceCall.ts:121. Codex tells the call's story.
            _ => {}
        }
    }

    /// When silence is due: three frames after the microphone went quiet, then every frame.
    fn quiet_from(&self) -> Instant {
        self.spoke + if self.quiet { FRAME_TIME } else { FRAME_TIME * 3 }
    }

    /// Send what the microphone has. A muted one still sends, as a browser's disabled track does (voiceCall.ts:192):
    /// the voice service hears a turn end by the silence after it.
    fn speak(&mut self) {
        while let Ok(frame) = self.spoken.try_recv() {
            if self.connected {
                self.quiet = false;
                self.utter(&frame, 1);
            }
        }
        let now = Instant::now();
        if self.connected && now >= self.quiet_from() {
            let frames = now.saturating_duration_since(self.spoke).as_millis() / FRAME_TIME.as_millis();
            self.quiet = true;
            self.utter(&[0.0; FRAME], (frames as u32).max(1));
        }
    }

    /// One frame, `after` frames on from the last one.
    fn utter(&mut self, frame: &[f32], after: u32) {
        let now = Instant::now();
        self.time = self.time.wrapping_add(after * FRAME as u32);
        self.spoke = if after == 1 && self.quiet { self.spoke + FRAME_TIME } else { now };
        let Some(opus) = self.opus else { return };
        let mut packet = [0; opus_pure::MAX_PACKET_BYTES];
        let Ok(length) = self.voice.encode(frame, FRAME, &mut packet) else { return };
        let loud = (frame.iter().map(|sample| sample * sample).sum::<f32>() / FRAME as f32).sqrt();
        let level = (20.0 * loud.max(1e-7).log10()).clamp(-127.0, 0.0) as i8;
        let first = !std::mem::replace(&mut self.begun, true);
        self.seq += 1;
        let (seq, time) = (self.seq, self.time);
        if let Some(stream) = self.rtc.direct_api().stream_tx_by_mid(self.audio, None) {
            let said = ExtensionValues { audio_level: Some(level), voice_activity: Some(level > -50), ..Default::default() };
            stream.write_rtp(RtpWrite::new(opus, seq.into(), time, now, packet[..length].to_vec()).marker(first).ext_vals(said));
        }
        self.drain();
    }
}
