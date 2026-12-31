//! `playVoicePreview` over a call that is a script: each pause is one step of it, so no test here waits for a clock.

use super::*;
use crate::invariants::lock;
use std::sync::{Arc, Mutex, mpsc};

#[derive(Clone, Copy, PartialEq)]
enum Line {
    Up,
    Never,
    Fails,
}

/// What the other end does, by how many pauses have gone by.
struct Script {
    line: Line,
    /// The voice sounds from and until these pauses after the hello.
    sounds: std::ops::Range<u32>,
    /// It is heard before the hello, too.
    early: bool,
    /// What Codex says, and at which pause.
    says: Vec<(u32, CallEvent)>,
    stop_at: Option<u32>,
}

#[derive(Default)]
struct Trace {
    pauses: u32,
    hello_at: Option<u32>,
    /// The pause the sound was last asked about at.
    levels_at: u32,
    trail: Vec<&'static str>,
}

struct Fake(Arc<Mutex<Trace>>, Arc<Script>);

impl Drop for Fake {
    fn drop(&mut self) {
        lock(&self.0).trail.push("hung up");
    }
}

impl AudioPeer for Fake {
    fn offer(&self) -> &str {
        "the offer"
    }
    fn accept(&mut self, answer: &str) -> Result<(), String> {
        lock(&self.0).trail.push("accepted");
        if answer == "the answer" { Ok(()) } else { Err("no".into()) }
    }
    fn link(&self) -> CallLink {
        match self.1.line {
            Line::Up => CallLink::Connected,
            Line::Never => CallLink::Connecting,
            Line::Fails => CallLink::Ended("gone"),
        }
    }
    fn set_muted(&mut self, _: bool) {}
    fn take_levels(&self) -> [f32; 2] {
        // The loudest since it was last asked, as the real one answers.
        let mut trace = lock(&self.0);
        let now = trace.pauses;
        let since = std::mem::replace(&mut trace.levels_at, now);
        let loud = (since + 1..=trace.pauses).any(|at| match trace.hello_at {
            Some(hello) if at > hello => self.1.sounds.contains(&(at - hello)),
            _ => self.1.early,
        });
        [0.0, if loud { 0.05 } else { 0.049 }]
    }
}

impl GreetingPeer for Fake {
    fn say_hello(&mut self) {
        let mut trace = lock(&self.0);
        trace.trail.push("hello");
        trace.hello_at = Some(trace.pauses);
    }
    fn hello_said(&self) -> bool {
        lock(&self.0).hello_at.is_some()
    }
    fn finish(self: Box<Self>) -> Option<Vec<u8>> {
        lock(&self.0).trail.push("kept");
        Some(b"the greeting".to_vec())
    }
}

struct FakeAudio(Arc<Mutex<Trace>>, Arc<Script>);

impl Audio for FakeAudio {
    fn record(&self, _: &AtomicBool) -> Result<Box<dyn crate::voice_audio::Recording>, String> {
        panic!("a hello never opens the microphone")
    }
    fn call(&self, _: &AtomicBool) -> Result<Box<dyn AudioPeer>, String> {
        panic!("a hello is not a person's call")
    }
    fn prepare_play(&self, _: &[u8], _: Arc<AtomicBool>) -> Result<Box<dyn crate::voice_audio::Playback>, String> {
        panic!("nothing is kept yet")
    }
    fn greeting(&self, hello: &[u8], _: &AtomicBool) -> Result<Box<dyn GreetingPeer>, String> {
        assert_eq!(hello, b"hello");
        lock(&self.0).trail.push("opened");
        Ok(Box::new(Fake(self.0.clone(), self.1.clone())))
    }
}

struct Outcome {
    result: Result<Option<Vec<u8>>, String>,
    trace: Trace,
    codex_told: bool,
    spoke: bool,
}

fn play(mut script: Script, answer: Result<&str, &str>) -> Outcome {
    let says = std::mem::take(&mut script.says);
    let script = Arc::new(script);
    let trace = Arc::<Mutex<Trace>>::default();
    let audio = FakeAudio(trace.clone(), script.clone());
    let (ended, cancel, speaking) = (Arc::<AtomicBool>::default(), AtomicBool::new(false), AtomicBool::new(false));
    let (started, events, says) = (Mutex::new(None), Mutex::new(None), Mutex::new(says));
    let place = |offer: String| {
        assert_eq!(offer, "the offer");
        let ((start, answered), (tell, told)) = (mpsc::channel(), mpsc::channel());
        start.send(answer.map(str::to_owned).map_err(str::to_owned)).unwrap();
        *lock(&started) = Some(start);
        *lock(&events) = Some(tell);
        Ok((CallWindow { started: answered, events: told }, CallLease::for_test(ended.clone())))
    };
    let pause = |_: Duration| {
        let now = {
            let mut trace = lock(&trace);
            trace.pauses += 1;
            assert!(trace.pauses < 1_000, "it never ends");
            trace.pauses
        };
        if script.stop_at == Some(now) {
            cancel.store(true, Ordering::Release);
        }
        let mut says = lock(&says);
        while says.first().is_some_and(|(at, _)| *at <= now) {
            lock(&events).as_ref().unwrap().send(says.remove(0).1).unwrap();
        }
    };
    let result = Greeter { name: "Sol", audio: &audio, place: &place, cancel: &cancel, speaking: &speaking, pause: &pause }
        .greet(b"hello");
    let trace = std::mem::take(&mut *lock(&trace));
    Outcome { result, trace, codex_told: ended.load(Ordering::Acquire), spoke: speaking.load(Ordering::Acquire) }
}

fn script(sounds: std::ops::Range<u32>) -> Script {
    Script { line: Line::Up, sounds, early: false, says: Vec::new(), stop_at: None }
}

fn over(mut greeting: Greeting, loud: impl Fn(u32) -> bool, said_from: u32) -> (Tick, u32) {
    for tick in 1.. {
        match greeting.tick(loud(tick), tick >= said_from) {
            Tick::Wait => {}
            done => return (done, tick),
        }
    }
    unreachable!()
}

// voicePreview.ts:138-187: the hello, then the voice, then nine tenths of a second of quiet, and it is kept.
#[test]
fn a_first_hello_is_said_heard_and_kept_and_both_ends_hang_up() {
    let out = play(script(3..20), Ok("the answer"));
    assert_eq!(out.result, Ok(Some(b"the greeting".to_vec())));
    assert_eq!(out.trace.trail, ["opened", "accepted", "hello", "kept", "hung up"]);
    assert!(out.spoke && out.codex_told);
    // The last sound is at 20. Codex saying the line is done makes the wait after it shorter.
    assert_eq!(out.trace.pauses, 29);
    let said = Script { says: vec![(10, CallEvent::Said("voice", "Hi.".into()))], ..script(3..20) };
    assert_eq!(play(said, Ok("the answer")).trace.pauses, 24);
}

#[test]
fn stopping_keeps_nothing_and_says_nothing_wherever_it_comes() {
    // Before the connection settles, while the voice is awaited, and while it speaks.
    for stop_at in [1, 3, 8] {
        let out = play(Script { stop_at: Some(stop_at), ..script(3..200) }, Ok("the answer"));
        assert_eq!(out.result, Ok(None), "at {stop_at}");
        assert_eq!(out.trace.pauses, stop_at, "at once");
        assert!(out.codex_told && !out.trace.trail.contains(&"kept"), "at {stop_at}");
        assert_eq!(out.trace.trail.last(), Some(&"hung up"));
    }
}

#[test]
fn a_hello_that_fails_says_why_and_hangs_up() {
    let up = || script(0..0);
    let cases = [
        (up(), Err("Codex is not signed in."), "Codex is not signed in."),
        (up(), Ok("not one"), "Sol did not connect. Try again."),
        (Script { line: Line::Fails, ..up() }, Ok("the answer"), "Sol did not connect. Try again."),
        (Script { line: Line::Never, ..up() }, Ok("the answer"), "Sol did not connect. Check your internet connection and try again."),
        (up(), Ok("the answer"), "Sol did not answer. Try again."),
        (Script { says: vec![(4, CallEvent::Error("The voice is busy.".into()))], ..up() }, Ok("the answer"), "The voice is busy."),
        (Script { says: vec![(4, CallEvent::Ended(None))], ..up() }, Ok("the answer"), "The call with Sol ended before it answered."),
        (Script { says: vec![(4, CallEvent::Ended(Some("Over.".into())))], ..up() }, Ok("the answer"), "Over."),
    ];
    for (script, answer, why) in cases {
        let out = play(script, answer);
        assert_eq!(out.result, Err(why.to_owned()));
        assert!(out.codex_told, "{why}");
        assert_eq!(out.trace.trail.last(), Some(&"hung up"), "{why}");
        assert!(!out.trace.trail.contains(&"kept"), "{why}");
    }
}

// voicePreview.ts:121: the voice's words can come before its sound does, and the button says it is playing.
#[test]
fn the_voices_first_words_count_as_speaking_and_the_persons_do_not() {
    for (who, spoke) in [("voice", true), ("you", false)] {
        let out = play(Script { says: vec![(3, CallEvent::Partial(who, "Hi".into()))], ..script(0..0) }, Ok("the answer"));
        assert_eq!(out.spoke, spoke, "{who}");
    }
}

#[test]
fn what_the_voice_says_over_the_hello_is_not_its_answer() {
    let out = play(Script { early: true, ..script(0..0) }, Ok("the answer"));
    assert_eq!(out.result, Err("Sol did not answer. Try again.".into()));
    assert!(!out.spoke);
}

#[test]
fn a_greeting_is_over_when_it_has_gone_quiet() {
    let never = u32::MAX;
    // Its line was said: four tenths of a second of quiet. Codex never sent it: nine.
    assert_eq!(over(Greeting::default(), |tick| (5..=10).contains(&tick), 6), (Tick::Over, 14));
    assert_eq!(over(Greeting::default(), |tick| (5..=10).contains(&tick), never), (Tick::Over, 19));
    // A breath is not the end.
    assert_eq!(over(Greeting::default(), |tick| (5..=10).contains(&tick) || (18..=20).contains(&tick), never), (Tick::Over, 29));
    // One that will not stop is kept as it stands, and silence is not waited for longer than 15 s.
    assert_eq!(over(Greeting::default(), |tick| tick >= 5, never), (Tick::Over, 106));
    assert_eq!(over(Greeting::default(), |_| false, 1), (Tick::NoAnswer, 151));
}

#[cfg(unix)]
#[test]
fn the_computers_speech_is_given_up_when_it_hangs_or_is_no_longer_wanted() {
    let run = |script: &str, limit, wanted: bool| {
        super::run(std::process::Command::new("/bin/sh").args(["-c", script]), limit, &AtomicBool::new(!wanted))
    };
    assert!(run("exit 0", SAY, true).is_ok());
    assert!(run("exit 3", SAY, true).is_err());
    let began = std::time::Instant::now();
    assert!(run("exec sleep 600", Duration::ZERO, true).is_err());
    assert!(run("exec sleep 600", SAY, false).is_err());
    assert!(began.elapsed() < Duration::from_secs(300), "both were ended, not waited for");
    assert!(began.elapsed() < SAY, "cancellation must stop before the {SAY:?} timeout");
}
