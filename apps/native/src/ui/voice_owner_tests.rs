//! Voice typing asks its owner (round 43 B): one `VoiceHost` in the window's voice state, the generation taken on the
//! window's thread, consent written by a worker, the settings read and saved on workers and answered in order, Stop
//! and quit that wait on nothing. Every disk, keychain and network step here is a stand-in the test can hold.
use super::*;
use locust_core::{own_models::SecretBox, voice_audio::Playback, voice_typing::TranscriptionRequest};
use rune::{Env, Runtime};
use serde_json::json;
use std::sync::{Condvar, Mutex, atomic::AtomicUsize};
use std::{path::PathBuf, time::Instant};

const WAIT: Duration = Duration::from_secs(30);
/// Longer than any press or poll may take, and far shorter than a held stand-in is held.
const QUICK: Duration = Duration::from_secs(2);

/// A gate a stand-in waits at until the test opens it.
#[derive(Default)]
struct Gate {
    open: Mutex<bool>,
    opened: Condvar,
    waiting: AtomicUsize,
}
impl Gate {
    fn shut() -> Arc<Self> {
        Arc::new(Self::default())
    }
    fn opened() -> Arc<Self> {
        let gate = Self::default();
        *gate.open.lock().unwrap() = true;
        Arc::new(gate)
    }
    fn pass(&self) {
        self.waiting.fetch_add(1, Ordering::SeqCst);
        let open = self.open.lock().unwrap();
        let _ = self.opened.wait_timeout_while(open, WAIT, |open| !*open).unwrap();
    }
    fn open(&self) {
        *self.open.lock().unwrap() = true;
        self.opened.notify_all();
    }
    /// Until something is held here.
    fn held(&self) {
        let until = Instant::now() + WAIT;
        while self.waiting.load(Ordering::SeqCst) == 0 {
            assert!(Instant::now() < until, "nothing reached the gate");
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

struct Profile(PathBuf);
impl Drop for Profile {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The keychain: sealing a key waits at its gate.
struct Keychain(Arc<Gate>);
impl SecretBox for Keychain {
    fn available(&self) -> bool {
        true
    }
    fn seal(&self, _: &str) -> Result<String, String> {
        self.0.pass();
        Ok("stand-in-sealed".into())
    }
    fn open(&self, _: &str) -> Result<String, String> {
        Ok("synthetic-only".into())
    }
}

/// The microphone: finishing a recording waits at its gate.
struct Mic(Arc<Gate>);
impl Recording for Mic {
    fn finish(self: Box<Self>) -> Result<Vec<i16>, String> {
        self.0.pass();
        Ok(vec![1, 2, -3])
    }
}
struct Microphone {
    opened: Arc<AtomicUsize>,
    finish: Arc<Gate>,
}
impl Audio for Microphone {
    fn record(&self, _: &AtomicBool) -> Result<Box<dyn Recording>, String> {
        self.opened.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(Mic(self.finish.clone())))
    }
    fn call(&self, _: &AtomicBool) -> Result<Box<dyn AudioPeer>, String> {
        Err("No peer in this fixture.".into())
    }
    fn prepare_play(&self, _: &[u8], _: std::sync::Arc<std::sync::atomic::AtomicBool>) -> Result<Box<dyn Playback>, String> {
        Err("No speaker in this fixture.".into())
    }
}

/// The transcription service: each request waits at its gate, then answers words.
struct Service {
    called: AtomicUsize,
    gate: Arc<Gate>,
}
impl TranscriptionTransport for Service {
    fn send(&self, _: TranscriptionRequest<'_>) -> Result<(u16, Vec<u8>), ()> {
        self.called.fetch_add(1, Ordering::SeqCst);
        self.gate.pass();
        Ok((200, br#"{"text":"Words from the owner."}"#.to_vec()))
    }
}

struct Fixture {
    rt: Runtime<State>,
    opened: Arc<AtomicUsize>,
    finish: Arc<Gate>,
    service: Arc<Service>,
    seal: Arc<Gate>,
    _profile: Profile,
}

/// A Mac window with Your OpenAI account and a key saved, consent as given, and every stand-in open unless said.
fn fixture(consent: bool) -> Fixture {
    let root = std::env::temp_dir().join(format!("locust-voice-owner-{}", locust_core::invariants::unique_nanos()));
    let store = store::Store::with_codex(root.join("native"), root.join("electron"), vec![]).unwrap();
    std::fs::create_dir_all(store.root()).unwrap();
    let setup = Keychain(Gate::opened());
    let settings = voice_typing::VoiceSettings::new(&store, &setup, "darwin");
    settings.save(&json!({"mode": "openai", "key": "synthetic-only"})).unwrap();
    if consent {
        settings.consent().unwrap();
    }
    let opened = Arc::new(AtomicUsize::new(0));
    let finish = Gate::opened();
    let service = Arc::new(Service { called: AtomicUsize::new(0), gate: Gate::opened() });
    let seal = Gate::opened();
    let mut s = State::default();
    s.data = Some(store);
    s.voice.audio = Some(Arc::new(Microphone { opened: opened.clone(), finish: finish.clone() }));
    s.voice.transcriber = Some(service.clone());
    use_for_test(&mut s, Arc::new(Keychain(seal.clone())), "darwin");
    s.home.folder_path = Some(root.to_string_lossy().into_owned());
    codex_answered(&mut s, true);
    let mut rt = Runtime::new(s, view, (750.0, 500.0), Env::new(true, 1.0));
    rt.on_key = Some(on_key);
    rt.poll = Some(tick);
    rt.frame(0.0);
    Fixture { rt, opened, finish, service, seal, _profile: Profile(root) }
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let palette = Palette::new(true);
    col().gap(10.0).padding(10.0)
        .child(row().gap(12.0).center_y().children(controls(s, &palette)))
        .children(notices(s, &palette))
}

/// A press, timed: it must come back at once, whatever is held.
fn click(rt: &mut Runtime<State>, key: &str) {
    rt.frame(0.05);
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    let started = Instant::now();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.05);
    assert!(started.elapsed() < QUICK, "the press on {key} waited");
}

fn pump(rt: &mut Runtime<State>, what: &str, mut done: impl FnMut(&State) -> bool) {
    let until = Instant::now() + WAIT;
    let mut time = 0.0;
    loop {
        time += 0.05;
        let started = Instant::now();
        rt.frame(time);
        assert!(started.elapsed() < QUICK, "a poll waited");
        if done(&rt.state) {
            return;
        }
        assert!(Instant::now() < until, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn recording(s: &State) -> bool {
    s.voice.capture.as_ref().is_some_and(|c| matches!(c.state, CaptureState::Recording(..)))
}

/// What the owner writes when it changes the settings: a save, which invalidates every older capture.
fn save_now(rt: &mut Runtime<State>) {
    let host = host(&mut rt.state).expect("the window's owner");
    let answer = host.save_async(json!({"mode": "openai"}));
    answer.recv_timeout(WAIT).unwrap().unwrap();
}

#[test]
// one owner, made once, with this window's store, keychain, platform and transport; none, and the refusal stays
fn the_window_makes_one_owner_and_with_none_refuses_as_it_did() {
    let mut f = fixture(true);
    let one = host(&mut f.rt.state).unwrap();
    let two = host(&mut f.rt.state).unwrap();
    assert!(Arc::ptr_eq(&one, &two), "one owner");
    // No transcription service: no owner, and the microphone says so, as it did.
    let mut s = State::default();
    s.data = f.rt.state.data.clone();
    s.voice.audio = f.rt.state.voice.audio.clone();
    s.voice.transcriber = None;
    use_for_test(&mut s, Arc::new(Keychain(Gate::opened())), "darwin");
    assert!(host(&mut s).is_none());
    crate::voice_settings::read(&mut s);
    assert!(!crate::voice_settings::waiting(&s), "nothing reads the settings without the owner");
    assert!(s.settings_panel.voice.settings.is_none());
}

#[test]
// the generation is taken on the window's thread at Stop, before the audio leaves it
fn a_save_after_stop_cancels_the_capture_whose_audio_was_still_on_its_way() {
    let mut f = fixture(true);
    click(&mut f.rt, "voice-typing");
    pump(&mut f.rt, "recording", recording);
    let finish = Gate::shut();
    // The recording now finishes only when the test says.
    if let Some(Capture { state: CaptureState::Recording(_, recording, _), .. }) = f.rt.state.voice.capture.as_mut() {
        *recording = Box::new(Mic(finish.clone()));
    }
    click(&mut f.rt, "voice-typing");
    finish.held();
    save_now(&mut f.rt);
    finish.open();
    pump(&mut f.rt, "the answer", |s| s.voice.capture.is_none());
    assert_eq!(f.service.called.load(Ordering::SeqCst), 0, "nothing was sent for a capture a save made stale");
    assert!(f.rt.state.draft.text.is_empty());
    let _ = &f.finish;
}

#[test]
// an answer from an older generation is dropped before it can put words in the box
fn a_stale_answer_puts_nothing_in_the_box() {
    let mut f = fixture(true);
    click(&mut f.rt, "voice-typing");
    pump(&mut f.rt, "recording", recording);
    // The window does not poll while the answer comes back, so it lands after the save below.
    f.rt.poll = None;
    click(&mut f.rt, "voice-typing");
    let until = Instant::now() + WAIT;
    while f.service.called.load(Ordering::SeqCst) == 0 {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(2));
    }
    std::thread::sleep(Duration::from_millis(300));
    save_now(&mut f.rt);
    f.rt.poll = Some(tick);
    pump(&mut f.rt, "the answer", |s| s.voice.capture.is_none());
    assert!(f.rt.state.draft.text.is_empty(), "the stale words reached the box: {:?}", f.rt.state.draft.text);
    // The same capture with no save in between does put its words in.
    click(&mut f.rt, "voice-typing");
    pump(&mut f.rt, "recording", recording);
    click(&mut f.rt, "voice-typing");
    pump(&mut f.rt, "the words", |s| !s.draft.text.is_empty());
    assert_eq!(f.rt.state.draft.text, "Words from the owner.");
}

/// The window on one teammate's conversation, so the box can change under a press.
fn in_a_conversation(f: &mut Fixture) -> &'static str {
    let teammate = "tm_voice_owner";
    f.rt.update(move |s, _| {
        s.teammates.push(Teammate {
            id: teammate.into(), name: "Wren".into(), role: "Team".into(),
            runtime: Some("codex".into()), model: None, account: None,
            busy: false, runs_in: "ask".into(), folder: None,
        });
        s.conversations.insert(teammate.into(), Conversation { conversation_id: Some("m_first".into()), ..Conversation::default() });
        crate::pages::show(s, crate::pages::Page::Conversation);
    });
    f.rt.frame(0.05);
    teammate
}

#[test]
// consent is written by a worker; the microphone opens only for the same box and generation
fn allow_opens_the_microphone_only_if_the_same_box_is_still_there() {
    let mut f = fixture(false);
    let teammate = in_a_conversation(&mut f);
    click(&mut f.rt, "voice-typing");
    pump(&mut f.rt, "the ask", |s| s.voice.consent_for.is_some());
    f.rt.frame(0.3);
    f.rt.poll = None;
    click(&mut f.rt, "voice-consent-allow");
    // Before the window hears the answer, the person goes to another conversation.
    f.rt.state.conversations.get_mut(teammate).unwrap().conversation_id = Some("m_other".into());
    std::thread::sleep(Duration::from_millis(300));
    f.rt.poll = Some(tick);
    pump(&mut f.rt, "the consent", |s| s.voice.consenting.is_none());
    for _ in 0..5 {
        f.rt.frame(0.05);
    }
    assert_eq!(f.opened.load(Ordering::SeqCst), 0, "the microphone opened for another box");
    assert!(f.rt.state.voice.capture.is_none());
    // Consent was still written: the next press records without asking.
    click(&mut f.rt, "voice-typing");
    pump(&mut f.rt, "recording", recording);
    assert_eq!(f.opened.load(Ordering::SeqCst), 1);
}

#[test]
// the same box, but Stop was pressed while Allow was being written: that press is over
fn allow_does_not_open_the_microphone_after_a_stop() {
    let mut f = fixture(false);
    in_a_conversation(&mut f);
    click(&mut f.rt, "voice-typing");
    pump(&mut f.rt, "the ask", |s| s.voice.consent_for.is_some());
    f.rt.frame(0.3);
    f.rt.poll = None;
    click(&mut f.rt, "voice-consent-allow");
    assert!(f.rt.state.voice.consenting.is_some());
    host(&mut f.rt.state).unwrap().cancel_now();
    f.rt.poll = Some(tick);
    pump(&mut f.rt, "the consent", |s| s.voice.consenting.is_none());
    for _ in 0..5 {
        f.rt.frame(0.05);
    }
    assert_eq!(f.opened.load(Ordering::SeqCst), 0, "the microphone opened after Stop");
    assert!(f.rt.state.voice.capture.is_none());
}

#[test]
// Allow, with the settings held by a save in the keychain: the press waits on nothing, and the microphone opens after
fn allow_waits_on_nothing_while_the_settings_are_held() {
    let mut f = fixture(false);
    click(&mut f.rt, "voice-typing");
    pump(&mut f.rt, "the ask", |s| s.voice.consent_for.is_some());
    f.rt.frame(0.3);
    // A key save holds the owner's settings in the keychain.
    let held = Gate::shut();
    f.rt.state.voice.host = None;
    use_for_test(&mut f.rt.state, Arc::new(Keychain(held.clone())), "darwin");
    let host = host(&mut f.rt.state).unwrap();
    let pending = host.save_async(json!({"key": "synthetic-only"}));
    held.held();
    click(&mut f.rt, "voice-consent-allow");
    assert_eq!(f.opened.load(Ordering::SeqCst), 0);
    held.open();
    pending.recv_timeout(WAIT).unwrap().unwrap();
    let _ = &f.seal;
}

#[test]
// Stop and quit come back at once while the service is held; quit closes the owner
fn stop_and_quit_wait_on_nothing_and_quit_closes_the_owner() {
    let mut f = fixture(true);
    let gate = Gate::shut();
    let service = Arc::new(Service { called: AtomicUsize::new(0), gate: gate.clone() });
    f.rt.state.voice.transcriber = Some(service.clone());
    f.rt.state.voice.host = None;
    click(&mut f.rt, "voice-typing");
    pump(&mut f.rt, "recording", recording);
    click(&mut f.rt, "voice-typing");
    gate.held();
    // Stop (Escape): back at once, the service still held.
    let started = Instant::now();
    f.rt.key(rune::KeyEvent::from(rune::Key::Escape));
    f.rt.frame(0.05);
    assert!(started.elapsed() < QUICK);
    assert!(f.rt.state.voice.capture.is_none());
    // Quit: back at once; the owner takes no more work.
    let started = Instant::now();
    f.rt.update(|s, tx| crate::on_quit(s, tx));
    assert!(started.elapsed() < QUICK);
    let host = f.rt.state.voice.host.clone().expect("the owner");
    assert!(host.settings().is_err(), "dispose_now at quit");
    gate.open();
}

#[test]
// Settings: read on a worker, saves answered in order, a save drops an older read, and no press waits on the keychain
fn settings_read_and_save_through_the_owner_in_order() {
    let mut f = fixture(true);
    // A key save held in the keychain: the press comes back at once.
    let held = Gate::shut();
    f.rt.state.voice.host = None;
    use_for_test(&mut f.rt.state, Arc::new(Keychain(held.clone())), "darwin");
    crate::voice_settings::read(&mut f.rt.state);
    pump(&mut f.rt, "the read", |s| s.settings_panel.voice.settings.is_some());
    let host = host(&mut f.rt.state).unwrap();
    // Opening Settings again while a save is held: the read waits behind it, on its worker.
    let first = host.save_async(json!({"key": "synthetic-only"}));
    held.held();
    let started = Instant::now();
    crate::voice_settings::read(&mut f.rt.state);
    assert!(started.elapsed() < QUICK, "the read waited on the keychain");
    let _ = first;
    held.open();
    pump(&mut f.rt, "the read after the save", |s| !crate::voice_settings::waiting(s));
    assert!(f.rt.state.settings_panel.voice.settings.as_ref().is_some_and(|v| v.has_key));
}

#[test]
// Stop is the owner's cancel_now: a capture taken before the press is never admitted after it, even one whose own
// latch was not shared with the press (voice_host.rs `cancel_now`, voice-host.ts:139-151)
fn stop_tells_the_owner_so_a_capture_from_before_it_is_never_sent() {
    let mut f = fixture(true);
    click(&mut f.rt, "voice-typing");
    pump(&mut f.rt, "recording", recording);
    let host = host(&mut f.rt.state).unwrap();
    let before = host.capture_generation();
    let started = Instant::now();
    f.rt.key(rune::KeyEvent::from(rune::Key::Escape));
    f.rt.frame(0.05);
    assert!(started.elapsed() < QUICK);
    assert!(f.rt.state.voice.capture.is_none());
    let wav = voice_typing::wav(&[1, 2, -3]).unwrap();
    let answer = host.transcribe_at_generation(&wav, Some(Mode::OpenAi), Arc::new(AtomicBool::new(false)), before);
    assert!(answer.is_err(), "a capture from before Stop was admitted: {answer:?}");
    assert_eq!(f.service.called.load(Ordering::SeqCst), 0, "nothing was sent");
}
