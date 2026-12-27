//! A voice's first hello: Electron's `playVoicePreview` (renderer/src/voicePreview.ts:83-199).
//!
//! It is a short call with no microphone. The computer says "Hello?" into it, which never reaches the speaker, and the
//! voice's answer plays out loud as it comes. What it said is kept, so the next play is that recording and is on
//! nobody's plan. Every way out hangs up and tells Codex to stop.

use crate::{
    runtime::codex_voice::{CallEvent, CallLease, CallWindow},
    voice_audio::{Audio, AudioPeer, CallLink},
};
use std::{
    io,
    path::Path,
    process::Stdio,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::TryRecvError,
    },
    time::Duration,
};

/// How often the call is looked at (voicePreview.ts:165).
const TICK: Duration = Duration::from_millis(100);
/// voicePreview.ts:141: from the connection to the hello.
const SETTLE: Duration = Duration::from_millis(600);
/// voicePreview.ts:28 `TIMINGS`, whose `gatherMs` has nothing to wait for here.
const CONNECT: Duration = Duration::from_secs(15);
const ANSWER: Duration = Duration::from_secs(15);
const SPEAK: Duration = Duration::from_secs(10);
/// The computer's own speech (main/index.ts: `execFile(command, …, { timeout: 20_000 })`).
const SAY: Duration = Duration::from_secs(20);
/// voicePreview.ts:161: an RMS of 0.01, which `take_levels` gives times five.
const LOUD: f32 = 0.05;

/// The call's own end: it says a recording in place of a microphone, and keeps what comes back.
pub trait GreetingPeer: AudioPeer {
    /// Say the hello, once.
    fn say_hello(&mut self);
    /// The hello has been said to its end. What is heard from here is the greeting.
    fn hello_said(&self) -> bool;
    /// Hang up. What was heard since the hello, as a short WebM.
    fn finish(self: Box<Self>) -> Option<Vec<u8>>;
}

/// What a first hello is made with. `pause` is the only clock.
pub struct Greeter<'a> {
    /// The voice as a person reads it: "Sol".
    pub name: &'a str,
    pub audio: &'a dyn Audio,
    /// Places the call with this offer.
    pub place: &'a dyn Fn(String) -> Result<(CallWindow, CallLease), String>,
    /// The person pressed Stop, or left.
    pub cancel: &'a AtomicBool,
    /// Set when the voice begins to answer (voicePreview.ts `onPlaying`).
    pub speaking: &'a AtomicBool,
    pub pause: &'a dyn Fn(Duration),
}

/// Hangs up on Codex on every way out.
struct HangUp(CallLease);
impl Drop for HangUp {
    fn drop(&mut self) {
        self.0.end();
    }
}

impl Greeter<'_> {
    /// Says `hello` (a WAV) to the voice and plays its answer. The greeting to keep; `None` when it was stopped or
    /// nothing was recorded. An error is in a person's words.
    pub fn greet(&self, hello: &[u8]) -> Result<Option<Vec<u8>>, String> {
        let name = self.name;
        if self.stopped() {
            return Ok(None);
        }
        let mut peer = match self.audio.greeting(hello, self.cancel) {
            Ok(peer) => peer,
            Err(_) if self.stopped() => return Ok(None),
            Err(_) => return Err(format!("{name} could not be called from this window.")),
        };
        if self.stopped() {
            return Ok(None);
        }
        let (window, lease) = (self.place)(peer.offer().to_owned())?;
        let _hang_up = HangUp(lease);

        // Codex bounds its own answer (codex_voice.rs `Times`).
        let answer = loop {
            match window.started.try_recv() {
                Ok(answer) => break answer?,
                Err(TryRecvError::Empty) => (self.pause)(TICK),
                Err(TryRecvError::Disconnected) => return Err(self.ended()),
            }
            if self.stopped() {
                return Ok(None);
            }
        };
        peer.accept(&answer).map_err(|_| format!("{name} did not connect. Try again."))?;
        let mut waited = Duration::ZERO;
        loop {
            match peer.link() {
                CallLink::Connected => break,
                // The line has a wait of its own, as long as this one, and can run out a moment sooner.
                CallLink::Ended(_) if waited + SETTLE < CONNECT => return Err(format!("{name} did not connect. Try again.")),
                CallLink::Connecting if waited < CONNECT => (self.pause)(TICK),
                _ => return Err(format!("{name} did not connect. Check your internet connection and try again.")),
            }
            waited += TICK;
            if self.stopped() {
                return Ok(None);
            }
        }
        (self.pause)(SETTLE);
        if self.stopped() {
            return Ok(None);
        }

        let mut news = News::default();
        peer.say_hello();
        while !peer.hello_said() {
            if self.stopped() {
                return Ok(None);
            }
            self.hear(&window, &mut news)?;
            if let CallLink::Ended(_) = peer.link() {
                return Err(self.ended());
            }
            (self.pause)(TICK);
        }
        // Whatever the voice said over the hello is not its answer.
        peer.take_levels();
        let mut greeting = Greeting::default();
        loop {
            (self.pause)(TICK);
            if self.stopped() {
                return Ok(None);
            }
            self.hear(&window, &mut news)?;
            if let CallLink::Ended(_) = peer.link() {
                return Err(self.ended());
            }
            let loud = peer.take_levels()[1] >= LOUD;
            if loud {
                self.speaking.store(true, Ordering::Release);
            }
            match greeting.tick(loud, news.said) {
                Tick::Wait => {}
                Tick::Over => break,
                Tick::NoAnswer => return Err(format!("{name} did not answer. Try again.")),
            }
        }
        Ok(peer.finish())
    }

    fn stopped(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }

    fn ended(&self) -> String {
        format!("The call with {} ended before it answered.", self.name)
    }

    /// What Codex says of this call. The voice's words can begin before its sound does.
    fn hear(&self, window: &CallWindow, news: &mut News) -> Result<(), String> {
        loop {
            match window.events.try_recv() {
                Ok(CallEvent::Partial("voice", _)) => self.speaking.store(true, Ordering::Release),
                Ok(CallEvent::Said("voice", _)) => news.said = true,
                Ok(CallEvent::Error(why)) => return Err(why),
                Ok(CallEvent::Ended(why)) => return Err(why.unwrap_or_else(|| self.ended())),
                Ok(_) => {}
                Err(TryRecvError::Empty) => return Ok(()),
                Err(TryRecvError::Disconnected) => return Err(self.ended()),
            }
        }
    }
}

#[derive(Default)]
struct News {
    /// The voice's finished line has come. Codex sends it late or not at all, so the sound says when it is over.
    said: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum Tick {
    Wait,
    Over,
    NoAnswer,
}

/// When a greeting has been said (voicePreview.ts:160-181).
#[derive(Default)]
struct Greeting {
    waited: Duration,
    /// How long ago the voice was first heard.
    heard: Option<Duration>,
    quiet: Duration,
}

impl Greeting {
    fn tick(&mut self, loud: bool, said: bool) -> Tick {
        self.waited += TICK;
        let since = match self.heard {
            Some(since) => since + TICK,
            None if loud => Duration::ZERO,
            None if self.waited > ANSWER => return Tick::NoAnswer,
            None => return Tick::Wait,
        };
        self.heard = Some(since);
        self.quiet = if loud { Duration::ZERO } else { self.quiet + TICK };
        // Quiet a moment after its line was said, quiet long enough after speaking, or too long for a hello.
        let quiet = self.quiet.as_millis();
        if said && quiet >= 400 || quiet >= 900 || since > SPEAK { Tick::Over } else { Tick::Wait }
    }
}

/// Speaks "Hello?" into a WAV at `path` with the computer's own speech.
pub fn say_hello_into(platform: &str, path: &Path, cancel: &AtomicBool) -> io::Result<()> {
    let mut command = crate::voice_preview::speak_command(platform, path)
        .ok_or_else(|| io::Error::other("This computer has no speech of its own."))?;
    run(command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()), SAY, cancel)
}

fn run(command: &mut std::process::Command, limit: Duration, cancel: &AtomicBool) -> io::Result<()> {
    let mut child = command.spawn()?;
    let until = std::time::Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(_)) => return Err(io::Error::other("The computer’s speech failed.")),
            Ok(None) if std::time::Instant::now() < until && !cancel.load(Ordering::Acquire) => {
                std::thread::sleep(Duration::from_millis(20));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(io::Error::other("The computer’s speech did not finish."));
            }
        }
    }
}

#[cfg(test)]
#[path = "voice_greeting_tests.rs"]
mod tests;
