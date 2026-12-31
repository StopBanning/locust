use super::*;
use locust_core::{
    own_models::SecretBox, voice_audio::Playback, voice_typing::TranscriptionRequest,
};
use rune::{Env, Runtime};
use serde_json::json;
use std::{path::PathBuf, sync::atomic::AtomicUsize};

const WAIT: Duration = Duration::from_secs(60);

struct Profile(PathBuf);
impl Drop for Profile {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Keychain;
impl SecretBox for Keychain {
    fn available(&self) -> bool {
        true
    }
    fn seal(&self, _: &str) -> Result<String, String> {
        Ok("fake-sealed-token".into())
    }
    fn open(&self, _: &str) -> Result<String, String> {
        Ok("synthetic-only".into())
    }
}

#[derive(Default)]
struct Activity {
    opened: AtomicUsize,
    finished: AtomicUsize,
    released: AtomicUsize,
}

struct Mic(Arc<Activity>);
impl Drop for Mic {
    fn drop(&mut self) {
        self.0.released.fetch_add(1, Ordering::Relaxed);
    }
}
impl Recording for Mic {
    fn finish(self: Box<Self>) -> Result<Vec<i16>, String> {
        self.0.finished.fetch_add(1, Ordering::Relaxed);
        Ok(vec![1, 2, -3])
    }
}

struct AudioFixture(Arc<Activity>);
impl Audio for AudioFixture {
    fn record(&self, _: &AtomicBool) -> Result<Box<dyn Recording>, String> {
        self.0.opened.fetch_add(1, Ordering::Relaxed);
        Ok(Box::new(Mic(self.0.clone())))
    }
    fn call(&self, _: &AtomicBool) -> Result<Box<dyn AudioPeer>, String> {
        Err("No peer in this fixture.".into())
    }
    fn can_call(&self) -> bool { true }
    fn prepare_play(&self, _: &[u8], _: std::sync::Arc<std::sync::atomic::AtomicBool>) -> Result<Box<dyn Playback>, String> {
        Err("No speaker in this fixture.".into())
    }
}

struct Words {
    status: u16,
    called: AtomicUsize,
    wait: Option<std::sync::Mutex<Receiver<()>>>,
}

impl TranscriptionTransport for Words {
    fn send(&self, _: TranscriptionRequest<'_>) -> Result<(u16, Vec<u8>), ()> {
        self.called.fetch_add(1, Ordering::Release);
        if let Some(wait) = &self.wait {
            wait.lock().unwrap().recv_timeout(WAIT).unwrap();
        }
        Ok((self.status, br#"{"text":"Local words."}"#.to_vec()))
    }
}

fn state(platform: &'static str, with_key: bool, consent: bool) -> (State, Profile, Arc<Activity>) {
    let root = std::env::temp_dir().join(format!(
        "locust-native-voice-window-{}",
        locust_core::invariants::unique_nanos()
    ));
    let store =
        store::Store::with_codex(root.join("native"), root.join("electron"), vec![]).unwrap();
    std::fs::create_dir_all(store.root()).unwrap();
    let settings = voice_typing::VoiceSettings::new(&store, &Keychain, platform);
    let mut change = json!({"mode":"openai"});
    if with_key {
        change["key"] = json!("synthetic-only");
    }
    settings.save(&change).unwrap();
    if consent {
        settings.consent().unwrap();
    }
    let activity = Arc::new(Activity::default());
    let mut s = State::default();
    s.data = Some(store);
    s.voice.platform = Some(platform);
    s.voice.audio = Some(Arc::new(AudioFixture(activity.clone())));
    s.voice.secrets = Some(Arc::new(Keychain));
    s.home.folder_path = Some(root.to_string_lossy().into_owned());
    codex_answered(&mut s, true);
    (s, Profile(root), activity)
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let palette = Palette::new(true);
    col()
        .gap(10.0)
        .padding(10.0)
        .child(row().gap(12.0).center_y().children(controls(s, &palette)))
        .children(notices(s, &palette))
        .child(
            text_input(&s.draft, type_::BODY)
                .key("draft")
                .on_edit(|s: &mut State| &mut s.draft),
        )
}

fn window(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, view, (750.0, 500.0), Env::new(true, 1.0));
    rt.on_key = Some(on_key);
    rt.poll = Some(tick);
    rt.frame(0.0);
    rt
}

fn click(rt: &mut Runtime<State>, key: &str) {
    rt.frame(0.05);
    let (x, y) = rt.find(key).unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.05);
}

fn pump(rt: &mut Runtime<State>, what: &str, mut condition: impl FnMut(&State) -> bool) {
    let mut time = 0.0;
    let until = std::time::Instant::now() + WAIT;
    loop {
        time += 0.05;
        rt.frame(time);
        if condition(&rt.state) {
            return;
        }
        assert!(
            std::time::Instant::now() < until,
            "timed out waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn open(rt: &mut Runtime<State>) {
    click(rt, "voice-typing");
    pump(rt, "the microphone to record", |s| {
        s.voice
            .capture
            .as_ref()
            .is_some_and(|capture| matches!(capture.state, CaptureState::Recording(..)))
    });
}

fn words(status: u16) -> Arc<Words> {
    Arc::new(Words {
        status,
        called: AtomicUsize::new(0),
        wait: None,
    })
}

// case: does not draw a microphone on %s
#[test]
fn unsupported_systems_do_not_offer_audio() {
    for platform in ["linux", "unknown"] {
        let (s, _profile, _) = state(platform, false, false);
        assert!(window(s).find("voice-typing").is_none());
    }
}

// case: draws it on a Mac too
#[test]
fn mac_draws_voice_typing_and_talk_together() {
    let (s, _profile, _) = state("darwin", false, false);
    let rt = window(s);
    let mic = rt.find("voice-typing").unwrap();
    let talk = rt.find("talk").unwrap();
    assert!(mic.0 < talk.0);
    assert!((mic.1 - talk.1).abs() < 1.0);
}

// case: draws it on a Mac too
// The live app's own microphone and transcription, not a fixture: without them the button is not drawn.
#[test]
fn the_live_app_offers_voice_typing_with_its_own_microphone() {
    let (mut s, _profile, _) = state("darwin", false, false);
    let live = State::default();
    s.voice.audio = live.voice.audio.clone();
    s.voice.transcriber = live.voice.transcriber.clone();
    assert!(window(s).find("voice-typing").is_some());
}

// case: draws it on Windows and loads nothing on mount
#[test]
fn drawing_audio_controls_does_not_open_the_microphone() {
    let (mut s, _profile, activity) = state("win32", true, true);
    let http = words(200);
    s.voice.transcriber = Some(http.clone());
    assert!(window(s).find("voice-typing").is_some());
    assert_eq!(activity.opened.load(Ordering::Relaxed), 0);
    assert_eq!(http.called.load(Ordering::Relaxed), 0);
}

// case: Esc cancels recording and inserts nothing
#[test]
fn escape_releases_the_recording() {
    let (mut s, _profile, activity) = state("darwin", true, true);
    let http = words(200);
    s.voice.transcriber = Some(http.clone());
    let mut rt = window(s);
    open(&mut rt);
    rt.key(Key::Escape.into());
    rt.frame(0.10);
    assert!(rt.state.voice.capture.is_none());
    assert_eq!(activity.released.load(Ordering::Relaxed), 1);
    assert_eq!(http.called.load(Ordering::Relaxed), 0);
    assert!(rt.state.draft.text.is_empty());
}

// case: Esc while transcription is pending discards even a late success
#[test]
fn escape_during_transcription_discards_a_late_result() {
    let (mut s, _profile, _) = state("darwin", true, true);
    let (resume, waiting) = mpsc::channel();
    let http = Arc::new(Words {
        status: 200,
        called: AtomicUsize::new(0),
        wait: Some(std::sync::Mutex::new(waiting)),
    });
    s.voice.transcriber = Some(http.clone());
    let mut rt = window(s);
    open(&mut rt);
    click(&mut rt, "voice-typing");
    pump(&mut rt, "fake transcription", |_| {
        http.called.load(Ordering::Acquire) == 1
    });
    rt.key(Key::Escape.into());
    // VoiceButton.tsx:35–47 dispatches Escape (and invalidates the generation) before
    // a late promise resolves. Dispatch the queued key at this instant: a headless
    // clock catch-up can otherwise run media polls before that future input frame.
    rt.frame(0.0);
    resume.send(()).unwrap();
    rt.frame(0.15);
    assert!(rt.state.voice.capture.is_none());
    assert!(rt.state.draft.text.is_empty());
}

// case: a second press inserts returned words once, not a send
#[test]
fn the_second_press_inserts_only_in_the_draft() {
    let (mut s, _profile, activity) = state("darwin", true, true);
    let http = words(200);
    s.voice.transcriber = Some(http.clone());
    s.draft = rune::TextEdit::new("before old after");
    s.draft.anchor = 7;
    s.draft.focus = 10;
    let mut rt = window(s);
    open(&mut rt);
    click(&mut rt, "voice-typing");
    pump(&mut rt, "words inserted into the draft", |s| {
        s.voice.capture.is_none()
    });
    assert_eq!(rt.state.draft.text, "before Local words. after");
    assert_eq!(activity.finished.load(Ordering::Relaxed), 1);
    assert_eq!(http.called.load(Ordering::Relaxed), 1);
    assert!(!rt.state.sending.is_pending());
}

// case: a refused OpenAI key leaves the existing draft alone
#[test]
fn a_refusal_preserves_the_existing_draft() {
    let (mut s, _profile, _) = state("darwin", true, true);
    s.voice.transcriber = Some(words(401));
    s.draft = rune::TextEdit::new("leave me");
    let mut rt = window(s);
    open(&mut rt);
    click(&mut rt, "voice-typing");
    pump(&mut rt, "refusal", |s| s.voice.capture.is_none());
    assert_eq!(rt.state.draft.text, "leave me");
    assert!(
        rt.state
            .voice
            .note
            .as_deref()
            .unwrap()
            .contains("refused your API key")
    );
}

// case: unconsented cloud and a missing key never open the microphone
#[test]
fn cloud_capture_waits_for_key_and_consent() {
    for has_key in [false, true] {
        let (mut s, _profile, activity) = state("darwin", has_key, false);
        s.voice.transcriber = Some(words(200));
        let mut rt = window(s);
        click(&mut rt, "voice-typing");
        pump(&mut rt, "a setup message", |s| s.voice.note.is_some());
        assert_eq!(activity.opened.load(Ordering::Relaxed), 0);
    }
}

// case: inserts at the cursor, replaces a selection, and preserves surrounding edits
#[test]
fn spoken_words_go_in_at_the_cursor_within_the_prompt_limit() {
    let (mut s, _profile, _) = state("darwin", true, true);
    s.voice.transcriber = Some(words(200));
    s.draft = rune::TextEdit::new("before  after");
    s.draft.set_caret(7);
    let mut rt = window(s);
    open(&mut rt);
    click(&mut rt, "voice-typing");
    pump(&mut rt, "words at the cursor", |s| s.voice.capture.is_none());
    assert_eq!(rt.state.draft.text, "before Local words. after");
    assert_eq!(rt.state.draft.range(), (19, 19));

    // 8,000 is Electron's MAX_PROMPT_LENGTH: a box five short of it takes five characters of what was said.
    let (mut s, _profile, _) = state("darwin", true, true);
    s.voice.transcriber = Some(words(200));
    s.draft = rune::TextEdit::new("x".repeat(7_995));
    s.draft.set_caret(0);
    let mut rt = window(s);
    open(&mut rt);
    click(&mut rt, "voice-typing");
    pump(&mut rt, "words cut to the limit", |s| s.voice.capture.is_none());
    assert_eq!(rt.state.draft.text, format!("Local{}", "x".repeat(7_995)));
}

fn a11y<'a>(tree: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
    if tree["key"] == key {
        return Some(tree);
    }
    tree["children"].as_array()?.iter().find_map(|child| a11y(child, key))
}

// case: is a button named Talk, saying what the call can and cannot do
#[test]
fn talk_is_a_button_saying_what_a_call_can_and_cannot_do() {
    let (s, _profile, _) = state("win32", false, false);
    let rt = window(s);
    let talk = rt
        .elements()
        .into_iter()
        .find(|item| item.key.as_deref() == Some("talk"))
        .unwrap();
    assert_eq!(talk.role, "button");
    // Named Talk for a screen reader, drawn as the waveform (VoiceCall.tsx `<Icon name="waveform" size={17} />`).
    assert_eq!(talk.label.as_deref(), Some("Talk"));
    assert_eq!(talk.text, None, "the waveform glyph, never the word");
    let tree = rt.accessibility_json();
    let node = a11y(&tree, "talk").unwrap();
    assert_eq!(
        node["description"],
        "Talk with ChatGPT’s voice. It can read this folder and change nothing."
    );
    assert!(node["states"].as_array().unwrap().iter().any(|state| state == "unchecked"));
    // No strip until a call starts.
    assert!(!rt.elements().into_iter().any(|item| {
        item.text.as_deref() == Some("Voice call") || item.label.as_deref() == Some("Voice call")
    }));
}

// case: is not there where no call can be placed
#[test]
fn talk_is_not_drawn_where_no_call_can_be_placed() {
    let (s, _profile, _) = state("linux", false, false);
    assert!(window(s).find("talk").is_none());

    // No folder picked: Electron's `available: false, why: 'Pick a folder first.'`.
    let (mut s, _profile, _) = state("win32", false, false);
    s.home.folder_path = None;
    assert!(window(s).find("talk").is_none());

    // Nothing to place a call with: Electron's missing `api`.
    let (mut s, _profile, _) = state("win32", false, false);
    s.voice.audio = None;
    assert!(window(s).find("talk").is_none());
}

// case: is not there where no call can be placed
// The live app's own audio as it is on Linux, which records and plays but has nothing to place a call with.
#[test]
fn the_live_app_does_not_draw_talk_until_its_audio_can_carry_a_call() {
    let (mut s, _profile, _) = state("darwin", false, false);
    let live = State::default();
    s.voice.audio = Some(Arc::new(crate::voice_hw::NativeAudio::without_calls()));
    s.voice.transcriber = live.voice.transcriber.clone();
    assert!(!s.voice.audio.as_ref().unwrap().can_call(), "the live audio says so itself");
    let mut rt = window(s);
    assert!(rt.find("talk").is_none());
    let mic = rt.elements().into_iter().find(|el| el.key.as_deref() == Some("voice-typing")).unwrap();
    assert!(mic.focusable, "voice typing needs no call");

    // However it is asked for, nothing starts.
    rt.update(|s, tx| talk(s, tx));
    assert!(rt.state.voice.call.is_none());
    assert_eq!(rt.state.voice.call_note.as_deref(), Some("Talk needs native microphone, playback and WebRTC support."));
}

// case: is not there where no call can be placed
// voice-call.ts:235-238: Codex places the call, so Talk waits until Codex is known to be ready.
#[test]
fn talk_is_drawn_only_while_codex_is_ready() {
    let (mut s, _profile, _) = state("darwin", false, false);
    s.settings_panel.agents = None;
    let mut rt = window(s);
    assert!(rt.find("talk").is_none(), "not asked yet");
    assert!(rt.find("voice-typing").is_some());
    rt.update(|s, _| codex_answered(s, true));
    rt.frame(0.05);
    assert!(rt.find("talk").is_some());

    // Pressed as drawn, but Codex signed out before the press landed.
    let (x, y) = rt.find("talk").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    codex_answered(&mut rt.state, false);
    rt.frame(0.05);
    assert!(rt.state.voice.call.is_none());
    assert_eq!(rt.state.voice.call_note.as_deref(), Some(codex_voice::MISSING_CODEX));
    rt.settle_all();
    rt.frame(0.05);
    assert!(rt.find("talk").is_none());

    // One that is on keeps the button that ends it.
    let _held = on_call(&mut rt.state, "m_typed", true);
    rt.poll = None;
    rt.update(|_, _| {});
    rt.frame(0.05);
    let talk = rt.elements().into_iter().find(|el| !el.exiting && el.key.as_deref() == Some("talk")).unwrap();
    assert_eq!(talk.label.as_deref(), Some("End the voice call"));
}

// case: is not there where no call can be placed
// voice-call.ts:232-233: the organization's policy is asked first.
#[test]
fn talk_is_not_drawn_where_the_organization_does_not_allow_codex() {
    use locust_core::org_policy::{PolicyState, use_policy_on_this_thread};
    let (s, _profile, _) = state("darwin", false, false);
    assert!(call_refusal(&s).is_none());
    use_policy_on_this_thread(Some(PolicyState {
        path: "/test/policy.json".into(), present: true, error: None,
        policy: json!({"allowedAgents": ["claude"]}).as_object().unwrap().clone(),
    }));
    let drawn = window(s).find("talk").is_some();
    use_policy_on_this_thread(None);
    assert!(!drawn);
}

struct Peer;
impl AudioPeer for Peer {
    fn set_muted(&mut self, _: bool) {}
    fn offer(&self) -> &str {
        "v=0"
    }
    fn accept(&mut self, _: &str) -> Result<(), String> {
        Ok(())
    }
}

/// A call in `conversation`, connected or still ringing, with its channels kept open by the returned senders.
fn on_call(
    s: &mut State,
    conversation: &str,
    connected: bool,
) -> (mpsc::Sender<Result<String, String>>, mpsc::Sender<CallEvent>) {
    let (started_tx, started) = mpsc::channel();
    let (events_tx, events) = mpsc::channel();
    s.voice.call = Some(Talk {
        cancel: Arc::default(),
        target: None,
        conversation: Some(conversation.into()),
        state: TalkState::Connected(Box::new(Peer), CallWindow { started, events }, connected),
    });
    (started_tx, events_tx)
}

fn sidebar_with(ids: &[&str]) -> State {
    let mut s = State::default();
    s.demo = true;
    for id in ids {
        s.recent.push(ConversationRow {
            id: (*id).into(),
            title: format!("Conversation {id}"),
            teammate: "Wren".into(),
            started_by: "native".into(),
            state: "completed".into(),
            updated: "2026-10-11T05:00:00.000Z".into(),
        });
    }
    s
}

fn on_call_words(s: State) -> Vec<(String, String)> {
    let mut rt = Runtime::new(
        s,
        |s, _| crate::sidebar::sidebar(s, &Palette::new(true)),
        (280.0, 800.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt.frame(16.0);
    rt.elements()
        .into_iter()
        .filter(|item| !item.exiting)
        .filter_map(|item| Some((item.key?, item.text?)))
        .filter(|(key, _)| key.starts_with("conversation-on-call-"))
        .collect()
}

// From a-call-shows-on-its-conversation-row.test.tsx: "on a call" on the row the call is in and no other, and never
// while the call is only ringing.
#[test]
fn the_sidebar_says_on_a_call_on_the_calls_row_only() {
    let mut s = sidebar_with(&["m_asked", "m_other"]);
    let _held = on_call(&mut s, "m_asked", true);
    assert_eq!(
        on_call_words(s),
        [("conversation-on-call-m_asked".to_owned(), "on a call".to_owned())]
    );

    let mut s = sidebar_with(&["m_asked", "m_other"]);
    let _held = on_call(&mut s, "m_asked", false);
    assert!(on_call_words(s).is_empty());

    assert!(on_call_words(sidebar_with(&["m_asked", "m_other"])).is_empty());

    // The call is keyed by where it is: held in the first turn of a row whose newest turn is another, it still marks
    // that one row (Electron's `memberIds: ['m_typed', 'm_asked']`).
    let mut s = sidebar_with(&["m_typed", "m_asked", "m_other"]);
    for (id, parent, at) in [("m_typed", None, "2026-10-11T04:00:00.000Z"), ("m_asked", Some("m_typed"), "2026-10-11T05:00:00.000Z")] {
        s.ledger_summaries.insert(
            id.into(),
            ledger::Summary {
                mission_id: id.into(),
                parent: parent.map(Into::into),
                created_at: at.into(),
                ..Default::default()
            },
        );
    }
    let _held = on_call(&mut s, "m_typed", true);
    assert_eq!(
        on_call_words(s),
        [("conversation-on-call-m_asked".to_owned(), "on a call".to_owned())]
    );
}

// Same case as Talk's hover, while a call is on: Talk is pressed and says it ends the call.
#[test]
fn talk_is_pressed_and_ends_the_call_while_one_is_on() {
    let (mut s, _profile, _) = state("win32", false, false);
    let _call = on_call(&mut s, "m_typed", true);
    let rt = window(s);
    let talk = rt.elements().into_iter().find(|item| item.key.as_deref() == Some("talk")).unwrap();
    // VoiceCall.tsx `aria-label={on ? 'End the voice call' : ...}` on the waveform glyph.
    assert_eq!(talk.label.as_deref(), Some("End the voice call"));
    assert_eq!(talk.text, None, "the waveform glyph, never the words");
    // `.lc-call__button.is-on`: lime on a lime tint while the call is on.
    assert_eq!(talk.fill, crate::look::controls::Look::new(true).c("lime-tint"));
    let tree = rt.accessibility_json();
    let node = a11y(&tree, "talk").unwrap();
    assert_eq!(node["description"], "End the call");
    assert!(node["states"].as_array().unwrap().iter().any(|state| state == "checked"));
}

#[test]
fn live_state_wires_real_transcription_transport() {
    let s = State::default();
    assert!(s.voice.transcriber.is_some());
    assert!(s.voice.audio.is_some());
}

#[path = "composer_voice_controls_tests.rs"]
mod composer_voice_controls_tests;

// case: VoiceButton.tsx:118–120 refuses a missing OpenAI key without changing the message
#[test]
fn missing_voice_key_says_where_to_add_it_and_leaves_the_draft_alone() {
    let (mut s, _profile, activity) = state("darwin", false, false);
    s.draft = rune::TextEdit::new("My draft");
    s.voice.transcriber = Some(words(200));
    let mut rt = window(s);
    click(&mut rt, "voice-typing");
    pump(&mut rt, "the missing-key refusal", |s| s.voice.note.is_some());
    let note = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("voice-note")).unwrap();
    assert_eq!(note.text.as_deref(), Some("Add your OpenAI API key in Settings > General. Your message is unchanged."));
    assert_eq!(rt.state.draft.text, "My draft");
    assert_eq!(activity.opened.load(Ordering::Relaxed), 0);
}

// case: VoiceButton.tsx:157–159 announces the refusal in a status region
#[test]
fn voice_refusal_is_a_polite_status_in_the_drawn_composer() {
    let mut s = State::default();
    s.voice.platform = Some("darwin");
    s.voice.note = Some("Your message is unchanged.".into());
    let rt = window(s);
    let note = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("voice-note")).unwrap();
    assert_eq!(note.role, "status");
    let tree = rt.accessibility_json();
    let node = a11y(&tree, "voice-note").expect("the refusal is in the accessibility tree");
    assert!(node["states"].as_array().is_some_and(|states| states.iter().any(|state| state == "live-polite")));
}

fn panel_status(rt: &mut Runtime<State>) -> Option<String> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("voice-call-status"))?.text
}

// case: VoiceCall.tsx:293–302,322–337 announces the call phase and elapsed time
#[test]
fn the_call_region_announces_calling_listening_and_working_with_the_clock() {
    let mut s = State::default();
    let (started, events) = on_call(&mut s, "m_call", false);
    let mut rt = window(s);
    rt.poll = None;
    assert!(rt.elements().into_iter().any(|e| e.role == "region" && e.label.as_deref() == Some("Voice call")));
    assert_eq!(panel_status(&mut rt).as_deref(), Some("Calling…"));
    started.send(Ok("answer".into())).unwrap();
    rt.update(|s, tx| { poll_call(s, 2.0, tx); });
    rt.frame(0.05);
    assert_eq!(panel_status(&mut rt).as_deref(), Some("Listening · 0:00"));
    events.send(CallEvent::Working(true)).unwrap();
    rt.update(|s, tx| { poll_call(s, 3.25, tx); });
    rt.frame(0.05);
    assert_eq!(panel_status(&mut rt).as_deref(), Some("Working on it… · 0:01"));
    events.send(CallEvent::Asks {
        id: "test".into(),
        question: locust_core::runtime::codex_voice::ConnectorQuestion {
            what: "Do a test".into(), detail: String::new(), fields: vec![],
        },
    }).unwrap();
    rt.update(|s, tx| { poll_call(s, 4.25, tx); });
    rt.frame(0.05);
    assert_eq!(panel_status(&mut rt).as_deref(), Some("Waiting for you to allow it · 0:02"));
}

// case: VoiceCall.tsx:344,346 ends the current lease and leaves a closable receipt
#[test]
fn end_and_close_presses_act_on_the_current_call_only() {
    let mut s = State::default();
    let (_started, events) = on_call(&mut s, "m_call", true);
    let lease = s.voice.call.as_ref().unwrap().cancel.clone();
    let mut rt = window(s);
    click(&mut rt, "voice-call-end");
    assert!(lease.load(Ordering::Acquire), "End did not cancel the displayed lease");
    assert_eq!(panel_status(&mut rt).as_deref(), Some("Call ended"));
    events.send(CallEvent::Ended(None)).unwrap();
    rt.frame(0.1);
    click(&mut rt, "voice-call-close");
    assert_eq!(panel_status(&mut rt), None, "Close must remove the retained receipt");
    assert!(rt.state.voice.call.is_none());
    for _ in 0..8 { rt.frame(0.05); }
    assert_eq!(rt.wake_deadline(), None, "a closed call no longer asks for timer wakes");
}

// case: Composer.tsx:2317 scopes the call actions to the displayed draft owner
#[test]
fn stale_end_press_does_not_cancel_a_replacement_call() {
    let mut s = State::default();
    let (_started, _events) = on_call(&mut s, "m_old", true);
    let mut rt = window(s);
    let (x, y) = rt.find("voice-call-end").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    let (_new_started, _new_events) = on_call(&mut rt.state, "m_new", true);
    let replacement = rt.state.voice.call.as_ref().unwrap().cancel.clone();
    rt.frame(0.1);
    assert!(!replacement.load(Ordering::Acquire), "stale End cancelled the replacement lease");
    assert!(matches!(rt.state.voice.call.as_ref().unwrap().state, TalkState::Connected(_, _, true)));
}

// case: Composer.tsx:2317 and VoiceCall.tsx:251–252,310–317 — Talk acts on the rendered draft and call, not a replacement.
#[test]
fn stale_talk_button_press_does_not_end_a_replacement_lease_or_other_conversations_call() {
    for switch_draft in [false, true] {
        let (mut s, _profile, _) = state("darwin", false, false);
        let teammate = "tm_voice_press";
        s.teammates.push(Teammate {
            id: teammate.into(), name: "Wren".into(), role: "Team".into(),
            runtime: Some("codex".into()), model: None, account: None,
            busy: false, runs_in: "ask".into(), folder: None,
        });
        s.conversations.insert(teammate.into(), Conversation {
            conversation_id: Some("m_first".into()), ..Conversation::default()
        });
        crate::pages::show(&mut s, crate::pages::Page::Conversation);
        let target = conversation_draft_key(&s).expect("the drawn conversation owns Talk");
        let (_old_started, _old_events) = on_call(&mut s, "m_first", true);
        s.voice.call.as_mut().unwrap().target = Some(target.clone());
        let old = s.voice.call.as_ref().unwrap().cancel.clone();
        let mut rt = window(s);
        // Leave the previous drawn control in place until the queued release dispatches.
        // Poll would independently end a call once it notices a conversation switch.
        rt.poll = None;
        let (x, y) = rt.find("talk").expect("the actual Talk control is drawn");
        assert_eq!(
            rt.elements().into_iter().find(|e| e.key.as_deref() == Some("talk")).unwrap().label.as_deref(),
            Some("End the voice call"),
        );
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        let _replacement_events;
        if switch_draft {
            rt.state.conversations.get_mut(teammate).unwrap().conversation_id = Some("m_other".into());
            assert_ne!(conversation_draft_key(&rt.state).as_deref(), Some(target.as_str()));
        } else {
            _replacement_events = on_call(&mut rt.state, "m_first", true);
            rt.state.voice.call.as_mut().unwrap().target = Some(target.clone());
            assert!(!Arc::ptr_eq(&old, &rt.state.voice.call.as_ref().unwrap().cancel));
        }
        let current = rt.state.voice.call.as_ref().unwrap().cancel.clone();
        rt.frame(0.05);
        assert!(!current.load(Ordering::Acquire), "a stale Talk release ended a call (switch_draft={switch_draft})");
        assert!(matches!(rt.state.voice.call.as_ref().unwrap().state, TalkState::Connected(_, _, true)));

        rt.update(|s, _| {
            s.conversations.get_mut(teammate).unwrap().conversation_id = Some("m_first".into());
        });
        click(&mut rt, "talk");
        assert!(current.load(Ordering::Acquire), "a newly drawn Talk press must end that same lease");
        assert_eq!(panel_status(&mut rt).as_deref(), Some("Call ended"));
    }
}

// case: Composer.tsx:2317 and VoiceCall.tsx:322–325,346 — the ended receipt leaves with its conversation.
#[test]
fn an_ended_voice_receipt_does_not_return_after_visiting_another_conversation() {
    let mut s = State::default();
    let teammate = "tm_voice_receipt";
    s.teammates.push(Teammate {
        id: teammate.into(), name: "Wren".into(), role: "Team".into(),
        runtime: Some("codex".into()), model: None, account: None,
        busy: false, runs_in: "ask".into(), folder: None,
    });
    s.conversations.insert(teammate.into(), Conversation {
        conversation_id: Some("m_first".into()), ..Conversation::default()
    });
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    let old_target = conversation_draft_key(&s).expect("fixture opens a conversation");
    let (_started, events) = on_call(&mut s, "m_first", true);
    s.voice.call.as_mut().unwrap().target = Some(old_target.clone());
    s.voice.call_name = Some("Wren".into());
    let mut rt = window(s);
    assert_eq!(panel_status(&mut rt).as_deref(), Some("Listening · 0:00"));
    events.send(CallEvent::Ended(None)).unwrap();
    rt.update(|s, tx| assert!(poll_call(s, 1.0, tx)));
    rt.frame(0.05);
    assert_eq!(panel_status(&mut rt).as_deref(), Some("Call with Wren ended"));
    assert!(rt.find("voice-call-close").is_some());

    rt.update(|s, tx| {
        s.conversations.get_mut(teammate).unwrap().conversation_id = Some("m_other".into());
        assert_ne!(conversation_draft_key(s).as_deref(), Some(old_target.as_str()));
        poll_call(s, 2.0, tx);
    });
    rt.frame(0.05);
    assert_eq!(panel_status(&mut rt), None, "the other conversation must not draw Wren's receipt");

    // The view alone filters the wrong draft out while away. Revisit the original one:
    // only the poll's retirement of the old receipt prevents it from reappearing.
    rt.update(|s, _| {
        s.conversations.get_mut(teammate).unwrap().conversation_id = Some("m_first".into());
        assert_eq!(conversation_draft_key(s).as_deref(), Some(old_target.as_str()));
    });
    rt.frame(0.05);
    assert_eq!(panel_status(&mut rt), None, "switching back must not resurrect the ended strip");
    assert!(rt.state.voice.ended_call.is_none());
}

// case: apps/desktop/src/renderer/src/components/VoiceButton.tsx:83–91 — empty recognition reports no words
#[test]
fn empty_transcription_reports_no_words_and_keeps_the_selection() {
    let (mut s, _profile, _) = state("darwin", true, true);
    s.draft = rune::TextEdit::new("Keep these words");
    s.draft.anchor = 5;
    s.draft.focus = 10;
    let (send, receive) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    s.voice.capture = Some(Capture { cancel, target: conversation_draft_key(&s), generation: 0, state: CaptureState::Transcribing(receive) });
    let mut rt = window(s);
    send.send(Ok(" \n ".into())).unwrap();
    pump(&mut rt, "empty recognition", |s| s.voice.capture.is_none());
    assert_eq!(rt.state.draft.text, "Keep these words");
    assert_eq!(rt.state.draft.range(), (5, 10));
    assert_eq!(rt.state.voice.note.as_deref(), Some("No words were heard. Your message is unchanged; try again."));
}

// case: apps/desktop/src/renderer/src/components/Composer.tsx:2298–2303 — return focus at the end of inserted words
#[test]
fn transcription_restores_focus_to_the_box_after_the_inserted_words() {
    let (mut s, _profile, _) = state("darwin", true, true);
    s.draft = rune::TextEdit::new("before old after");
    s.draft.anchor = 7;
    s.draft.focus = 10;
    s.voice.transcriber = Some(words(200));
    let mut rt = window(s);
    open(&mut rt);
    click(&mut rt, "voice-typing");
    pump(&mut rt, "the transcription to finish", |s| s.voice.capture.is_none());
    assert_eq!(rt.state.draft.text, "before Local words. after");
    assert_eq!(rt.state.draft.range(), (19, 19));
    assert!(rt.state.draft.focused);
}

fn voice_element(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}"))
}

fn popover_window(mut s: State, dark: bool) -> Runtime<State> {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    s.home.folder_path = None;
    s.appearance = Some(dark);
    let mut rt = Runtime::new(s, |s, _| {
        let p = Palette::new(s.appearance.unwrap_or(true));
        col().pt(200.0).pl(300.0)
            .child(row().children(controls(s, &p)))
            .children(notices(s, &p))
    }, (1000.0, 750.0), Env::new(dark, 1.0));
    rt.frame(0.0);
    rt
}

fn voice_css_rule() -> &'static str {
    include_str!("../../../desktop/src/renderer/src/shell.css")
        .lines().find(|line| line.starts_with(".lc-voice__ask, .lc-voice__message {")).unwrap()
}

fn css_px(rule: &str, property: &str) -> f32 {
    rule.split(';').find_map(|part| part.trim().strip_prefix(property))
        .and_then(|raw| raw.trim().strip_suffix("px"))
        .and_then(|raw| raw.trim().parse().ok()).unwrap_or_else(|| panic!("{property} in {rule}"))
}

fn assert_mic_popover(rt: &Runtime<State>, key: &str, dark: bool) {
    let note = voice_element(rt, key);
    let mic = voice_element(rt, "voice-typing");
    let l = crate::look::controls::Look::new(dark);
    let css = voice_css_rule();
    let offset: f32 = css.split_once("bottom: calc(100% + ").unwrap().1
        .split_once("px)").unwrap().0.parse().unwrap();
    assert!(css.contains("right: 0"));
    assert!((note.rect[0] + note.rect[2] - (mic.rect[0] + mic.rect[2])).abs() <= 1.);
    assert!((mic.rect[1] - (note.rect[1] + note.rect[3]) - offset).abs() <= 1.);
    assert_eq!(note.rect[2], css_px(css, "width:"));
    assert_eq!(note.radius, css_px(css, "border-radius:"));
    assert_eq!(note.fill, l.c("bg-control"));
    assert_eq!(note.border, l.c("border-control"));
    assert_eq!(note.border_width, 1.);
}

// case: apps/desktop/src/renderer/src/shell.css:23661–23663 — frame and anchor for both microphone overlays
#[test]
fn consent_and_failure_each_float_over_the_microphone() {
    for dark in [true, false] {
        let (mut s, _profile, _) = state("darwin", true, false);
        s.voice.consent_for = Some(None);
        let mut rt = popover_window(s, dark);
        assert_mic_popover(&rt, "voice-consent", dark);
        let l = crate::look::controls::Look::new(dark);
        let allow = voice_element(&rt, "voice-consent-allow");
        let cancel = voice_element(&rt, "voice-consent-not-now");
        let css = include_str!("../../../desktop/src/renderer/src/shell.css");
        let chip = css.split_once(".lc-composer__controls .lc-control--boxed,").unwrap().1
            .split_once('{').unwrap().1.split_once('}').unwrap().0;
        assert!(chip.contains("background: var(--lc-chip-bg);"));
        assert_eq!(allow.rect[3], css_px(chip, "height:"));
        assert_eq!(allow.radius, css_px(chip, "border-radius:"));
        assert_eq!(allow.fill, l.c("chip-bg"));
        assert_eq!(allow.border_width, 0.);
        let pose = rt.presented_pose("voice-consent-allow").unwrap();
        let [ring, highlight] = pose.shadows() else { panic!("chip ring and highlight") };
        assert!(ring.inset && highlight.inset);
        assert_eq!((ring.spread, ring.color), (1., l.c("chip-ring")));
        assert_eq!((highlight.y, highlight.color), (1., l.c("chip-highlight")));
        assert_eq!(cancel.border_width, 0.);
        assert_eq!(cancel.fill, rune::Color::TRANSPARENT);
        let hover = css.split_once(".lc-composer__controls .lc-control--boxed:hover:not(:disabled),")
            .unwrap().1.split_once('}').unwrap().0;
        assert!(hover.contains("background: var(--lc-chip-bg-hover);"));
        for (key, want) in [("voice-consent-allow", l.c("chip-bg-hover")), ("voice-consent-not-now", l.c("hover-surface"))] {
            let (x, y) = rt.find(key).unwrap();
            rt.pointer_move(x, y);
            rt.frame(0.3);
            rt.settle_all();
            rt.frame(0.05);
            let got = rt.painted_fill(key).unwrap().premul(1.0);
            let want = want.premul(1.0);
            assert!((0..4).all(|i| (got[i] - want[i]).abs() < 0.002), "{key}: {got:?} != {want:?}");
        }
        let (mut s, _profile, _) = state("darwin", false, false);
        s.voice.note = Some("Your message is unchanged.".into());
        let rt = popover_window(s, dark);
        assert_mic_popover(&rt, "voice-note", dark);
        assert_eq!(voice_element(&rt, "voice-note").text_color, Some(l.c("text-primary")));
    }
}

// case: apps/desktop/src/renderer/src/components/VoiceCall.tsx:322–331 and VoiceOrb.tsx:62–77 — native halftone discs
#[test]
fn home_orb_is_a_real_halftone_while_calling_and_absent_in_the_receipt() {
    let mut s = State::default();
    let (_started, events) = on_call(&mut s, "m_home_orb", false);
    let mut rt = window(s);
    let orb = voice_element(&rt, "voice-chatgpt-orb");
    let status = voice_element(&rt, "voice-call-status");
    assert_eq!(orb.rect[2], 28.);
    assert_eq!(orb.rect[3], 28.);
    assert!(orb.rect[0] + orb.rect[2] <= status.rect[0]);
    let dots: Vec<_> = rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|key| key.starts_with("voice-orb-dot-"))).collect();
    assert!(dots.len() > 40);
    assert!(dots.iter().all(|dot| dot.radius > 0. && (dot.rect[2] - 2. * dot.radius).abs() <= 1.));
    events.send(CallEvent::Ended(None)).unwrap();
    rt.update(|s, tx| { poll_call(s, 5.0, tx); });
    rt.frame(0.05);
    assert!(rt.find("voice-chatgpt-orb").is_none());
}

// case: apps/desktop/src/renderer/src/components/VoiceOrb.tsx:25–27,48–67 — idle live breath, reduced motion still
#[test]
fn the_live_halftone_breathes_but_reduced_motion_does_not() {
    for reduced in [false, true] {
        let mut s = State::default();
        s.reduced_motion.set(reduced);
        let (started, _events) = on_call(&mut s, "m_home_orb", false);
        let mut rt = window(s);
        rt.poll = None;
        started.send(Ok("answer".into())).unwrap();
        let mut radius_at = |now: f64| {
            rt.update(|s, tx| { poll_call(s, now, tx); });
            rt.frame(0.05);
            voice_element(&rt, "voice-orb-dot-3-3").radius
        };
        let first = radius_at(0.0);
        let second = radius_at(0.98);
        if reduced {
            assert_eq!(first, second);
        } else {
            assert_ne!(first, second);
        }
    }
}

struct MeteredPeer([f32; 2]);
impl AudioPeer for MeteredPeer {
    fn set_muted(&mut self, _: bool) {}
    fn offer(&self) -> &str { "v=0" }
    fn accept(&mut self, _: &str) -> Result<(), String> { Ok(()) }
    fn take_levels(&self) -> [f32; 2] { self.0 }
}

// case: apps/desktop/src/renderer/src/components/VoiceCall.tsx:294,328–331 and VoiceOrb.tsx:37–40,58–59
#[test]
fn the_speaking_halftone_uses_lime_and_the_listening_orb_does_not() {
    for dark in [true, false] {
        let l = crate::look::controls::Look::new(dark);
        let mut s = State::default();
        s.reduced_motion.set(true);
        s.voice.platform = Some("darwin");
        let (started, _events) = on_call(&mut s, "m_voice_orb", false);
        let mut rt = popover_window(s, dark);
        let key = "voice-orb-dot-3-3";
        let before = voice_element(&rt, key);
        rt.update(|s, _| {
            if let Some(Talk { state: TalkState::Connected(peer, ..), .. }) = &mut s.voice.call {
                *peer = Box::new(MeteredPeer([0.1, 0.65]));
            }
        });
        started.send(Ok("answer".into())).unwrap();
        rt.update(|s, tx| { poll_call(s, 1.0, tx); });
        rt.frame(0.05);
        let speaking = voice_element(&rt, key);
        assert_eq!((speaking.fill.r, speaking.fill.g, speaking.fill.b), (l.c("lime").r, l.c("lime").g, l.c("lime").b));
        assert!(speaking.radius > before.radius, "output level swells the circle");
        rt.update(|s, tx| {
            if let Some(Talk { state: TalkState::Connected(peer, ..), .. }) = &mut s.voice.call {
                *peer = Box::new(MeteredPeer([0.4, 0.0]));
            }
            poll_call(s, 2.0, tx);
        });
        rt.frame(0.05);
        let listening = voice_element(&rt, key);
        assert_eq!((listening.fill.r, listening.fill.g, listening.fill.b),
            (l.c("text-secondary").r, l.c("text-secondary").g, l.c("text-secondary").b));
        assert!(listening.radius > before.radius && listening.radius < speaking.radius);
    }
}

thread_local! {
    static PICTURE_CHANNELS: std::cell::RefCell<Vec<Box<dyn std::any::Any>>> = const {
        std::cell::RefCell::new(Vec::new())
    };
}

fn picture_voice(s: &mut State) {
    crate::scenes::empty_scene(s);
    s.browser.initialized = true;
    s.appearance = None;
    let state = std::env::var("LOCUST_JOB155_VOICE_LOOK").unwrap_or_else(|_| "rest".into());
    s.voice.platform = Some("darwin");
    // Demo keeps the run from touching a person’s workspace or loading a real audio bridge.
    // State constructors below feed only inert mic and peer leases.
    s.demo = false;
    if state != "disabled" {
        s.voice.audio = Some(Arc::new(AudioFixture(Arc::default())));
        s.voice.transcriber = Some(words(200));
    }
    if matches!(state.as_str(), "opening" | "transcribing" | "recording") {
        let capture_state = match state.as_str() {
            "opening" => {
                let (send, recv) = mpsc::channel();
                PICTURE_CHANNELS.with(|slots| slots.borrow_mut().push(Box::new(send)));
                CaptureState::Opening(recv)
            }
            "transcribing" => {
                let (send, recv) = mpsc::channel();
                PICTURE_CHANNELS.with(|slots| slots.borrow_mut().push(Box::new(send)));
                CaptureState::Transcribing(recv)
            }
            _ => CaptureState::Recording(Mode::OpenAi, Box::new(Mic(Arc::default())),
                RecordingClock { started: 0.0, seconds: 0 }),
        };
        s.voice.capture = Some(Capture {
            cancel: Arc::default(), target: conversation_draft_key(s), generation: 0, state: capture_state
        });
    }
    match state.as_str() {
        "consent" => s.voice.consent_for = Some(conversation_draft_key(s)),
        "missing-key" => s.voice.note = Some("Add your OpenAI API key in Settings > General. Your message is unchanged.".into()),
        "empty" => s.voice.note = Some(NO_WORDS.into()),
        "orb-calling" | "orb-listening" | "orb-speaking" | "orb-reduced" | "orb-ended" => {
            crate::pages::show(s, crate::pages::Page::Home);
            s.home.folder_path = Some("/tmp/voice-example".into());
            let target = conversation_draft_key(s);
            if state == "orb-ended" {
                s.voice.ended_call = Some(EndedCall {
                    lease: Arc::default(), target, name: None, seconds: 0, home: HomeCallWords::default()
                });
            } else {
                let (started_tx, started) = mpsc::channel();
                let (_events_tx, events) = mpsc::channel();
                let levels = if state == "orb-speaking" { [0.0, 0.65] } else { [0.65, 0.0] };
                s.voice.call = Some(Talk {
                    cancel: Arc::default(), target, conversation: None,
                    state: TalkState::Connected(Box::new(MeteredPeer(levels)), CallWindow { started, events }, state != "orb-calling"),
                });
                if state == "orb-calling" { PICTURE_CHANNELS.with(|slots| slots.borrow_mut().push(Box::new(started_tx))); }
                else { s.voice.call_clock = Some(RecordingClock { started: 0.0, seconds: 0 }); }
            }
        }
        _ => {}
    }
}

// Optional paired reference, with the app's actual workroom and its actual composer ground.
#[test]
#[ignore = "Job 155 capture: LOCUST_JOB155_VOICE_PNG, LOCUST_JOB155_VOICE_LOOK and LOCUST_JOB155_THEME"]
fn render_job155_voice_surface() {
    let Ok(path) = std::env::var("LOCUST_JOB155_VOICE_PNG") else { return };
    let theme = std::env::var("LOCUST_JOB155_THEME").unwrap_or_else(|_| "dark".into());
    let mut args: Vec<String> = ["--scene", "voice", "--snap", &path, "--at", "0.40", "--scale", "1", "--theme", &theme]
        .into_iter().map(str::to_owned).collect();
    if let Ok(script) = std::env::var("LOCUST_JOB155_VOICE_SCRIPT") {
        args.extend(["--script".into(), script]);
    }
    if let Ok(tree) = std::env::var("LOCUST_JOB155_VOICE_TREE") {
        args.extend(["--tree".into(), tree]);
    }
    // Keep the real main-window drawing and its ground. Only the host callbacks
    // are replaced: this fixture installs inert PCM leases, not a profile reader
    // or a conversation feed (which would overwrite the seeded workspace).
    crate::HEADLESS.store(true, Ordering::Relaxed);
    let app = crate::main_window_look(rune::App::new(rune::tooling::AppSpec {
        scenes: &[("voice", picture_voice)],
        poll: Some(tick), on_key: Some(crate::on_key),
        fonts: crate::look::FONTS, families: crate::look::FAMILIES,
        ..rune::tooling::AppSpec::new("Locust", (1215.0, 800.0), State::default, |s, cx| {
            if std::env::var("LOCUST_JOB155_VOICE_LOOK").as_deref() == Ok("orb-reduced") {
                cx.reduced_motion(true);
            }
            crate::view(s, cx)
        })
    })).tab_visits_controls(true); // capture the host's keyboard-navigation enabled case
    rune::tooling::headless(app, rune::tooling::Args::parse_from(args));
    PICTURE_CHANNELS.with(|slots| slots.borrow_mut().clear());
}

// case: apps/desktop/src/renderer/src/components/VoiceOrb.tsx:25–27,49–54,81 — reduce steps the redraw, not the amplitude
#[test]
fn the_still_halftone_holds_the_raw_level_until_it_enters_the_next_bucket() {
    let prior = OrbFrame::sample(OrbFrame::default(), [0., 0.31], 0., true);
    assert!((prior.shown - 0.31).abs() < 0.0001);
    let same = OrbFrame::sample(prior, [0., 0.34], 10., true);
    assert_eq!(same.shown, prior.shown);
    let next = OrbFrame::sample(same, [0., 0.36], 20., true);
    assert!((next.shown - 0.36).abs() < 0.0001);
    assert!(next.speaking);
    assert!(!next.moving);
}

// case: apps/desktop/src/renderer/src/tokens.css:1006–1021 — the VoiceButton's keyboard-only outline
#[test]
fn the_voice_microphone_focus_ring_reads_the_global_keyboard_rule() {
    let tokens = include_str!("../../../desktop/src/renderer/src/tokens.css");
    let rule = tokens.split_once("button:focus-visible,").unwrap().1.split_once('}').unwrap().0;
    let width: f32 = rule.split_once("outline: ").unwrap().1.split_once("px").unwrap().0.parse().unwrap();
    let offset: f32 = rule.split_once("outline-offset: ").unwrap().1.split_once("px").unwrap().0.parse().unwrap();
    for dark in [true, false] {
        let (s, _profile, _) = state("darwin", false, false);
        let l = crate::look::controls::Look::new(dark);
        let mut rt = popover_window(s, dark);
        rt.set_tab_visits_controls(true);
        let color = l.c("focus-ring").premul(1.0);
        let ring = |rt: &Runtime<State>| {
            let mic = voice_element(rt, "voice-typing").rect;
            rt.instances.iter().any(|i| {
                (i.params[0] - width).abs() < 0.01 &&
                (0..4).all(|k| (color[k] - i.border[k]).abs() < 0.003) &&
                (mic[0] - i.rect[0] - width - offset).abs() <= 0.5
            })
        };
        assert!(!ring(&rt), "unfocused");
        rt.key(Key::Tab.into());
        rt.frame(0.05);
        assert!(voice_element(&rt, "voice-typing").focus_visible);
        assert!(ring(&rt), "keyboard gets a {width}px ring {offset}px out");
        let (x, y) = rt.find("voice-typing").unwrap();
        rt.pointer_down(x, y);
        rt.frame(0.05);
        assert!(!ring(&rt), "pointer does not get the outline");
        rt.pointer_up(x, y);
    }
}

// Electron VoiceCall.tsx:301,322–331: the face in the named call is Full; Home has its orb and no teammate face.
#[test]
fn a_named_call_mounts_its_teammates_full_face_and_home_does_not() {
    use crate::look::faces::{drawn_presence, take_drawn_motion};
    use crate::look::bot_stage::PresenceDot;
    use locust_core::bot_rig::BotMotionLevel;

    let mut s = State::default();
    crate::scenes::team_scene(&mut s);
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    s.selected = 0;
    s.voice.platform = Some("darwin");
    let (started, events) = on_call(&mut s, "m_call", false);
    let target = conversation_draft_key(&s);
    s.voice.call.as_mut().unwrap().target = target;
    s.voice.call_name = Some("Codec".into());
    let _ = take_drawn_motion("voice-call-teammate");
    let mut rt = window(s);
    rt.poll = None;
    assert_eq!(take_drawn_motion("voice-call-teammate"), Some(BotMotionLevel::Full));
    assert!(rt.find("voice-chatgpt-orb").is_none(), "a named call is not the Home call");
    started.send(Ok("answer".into())).unwrap();
    events.send(CallEvent::Working(true)).unwrap();
    rt.update(|s, tx| { poll_call(s, 2.0, tx); });
    rt.frame(0.05);
    assert_eq!(drawn_presence("voice-call-teammate"), Some(Some(PresenceDot::Working)));
    events.send(CallEvent::Asks {
        id: "call-decision".into(),
        question: locust_core::runtime::codex_voice::ConnectorQuestion {
            what: "Check status".into(), detail: String::new(), fields: vec![],
        },
    }).unwrap();
    rt.update(|s, tx| { poll_call(s, 3.0, tx); });
    rt.frame(0.05);
    assert_eq!(drawn_presence("voice-call-teammate"), Some(Some(PresenceDot::Waiting)));
    click(&mut rt, "voice-call-end");
    let _ = take_drawn_motion("voice-call-teammate");
    rt.update(|s, _| { s.voice.call = None; });
    rt.frame(0.05);
    assert_eq!(take_drawn_motion("voice-call-teammate"), None, "ended receipt has no face");

    let mut home = State::default();
    home.voice.platform = Some("darwin");
    let (_started, _events) = on_call(&mut home, "m_home", false);
    let rt = window(home);
    assert_eq!(take_drawn_motion("voice-call-teammate"), None);
    assert!(rt.find("voice-chatgpt-orb").is_some());
}

// Electron VoiceCall.tsx:294 reads the peer output level, :301 chooses responding/idle,
// and :327–328 mounts the named teammate with that activity (neither state has a presence dot).
#[test]
fn job185_a_named_call_face_responds_only_to_the_peers_output() {
    use crate::look::faces::take_drawn_activity;
    use locust_core::bot_rig::FaceActivity;

    let mut s = State::default();
    crate::scenes::team_scene(&mut s);
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    s.selected = 0;
    s.voice.platform = Some("darwin");
    let (started, _events) = on_call(&mut s, "m_named_call", false);
    let target = conversation_draft_key(&s);
    s.voice.call.as_mut().unwrap().target = target;
    s.voice.call_name = Some("Codec".into());
    let mut rt = window(s);
    rt.poll = None;
    started.send(Ok("answer".into())).unwrap();

    let slot = "voice-call-teammate";
    for (now, levels, want) in [
        (1.0, [0.0, CALL_SPEAKING_LEVEL * 2.0], FaceActivity::Responding),
        (2.0, [CALL_SPEAKING_LEVEL * 2.0, CALL_SPEAKING_LEVEL * 0.5], FaceActivity::Idle),
    ] {
        let _ = take_drawn_activity(slot);
        rt.update(|s, tx| {
            let Some(Talk { state: TalkState::Connected(peer, ..), .. }) = &mut s.voice.call else {
                panic!("the fake peer is mounted in the named call");
            };
            *peer = Box::new(MeteredPeer(levels));
            poll_call(s, now, tx);
        });
        rt.frame(0.05);
        assert_eq!(take_drawn_activity(slot), Some(want), "input/output {levels:?}");
    }
}

// Electron a-call-sums-up-what-it-handed-out.test.tsx:46–49; VoiceCall.tsx:349–355.
// case: open nothing while the call is on: opening a conversation would leave the one the call lives in
#[test]
fn open_nothing_while_the_call_is_on_opening_a_conversation_would_leave_the_one_the_call_lives_in() {
    let mut s = sidebar_with(&["m_note"]);
    s.recent[0].state = "running".into();
    s.voice.platform = Some("darwin");
    let (_started, events) = on_call(&mut s, "m_call", true);
    let mut rt = window(s);
    rt.poll = None;
    events.send(CallEvent::HandedStarted {
        mission_id: "m_note".into(), name: "Wren".into(), task: "Draft the release note".into(),
    }).unwrap();
    rt.update(|s, tx| { poll_call(s, 2.0, tx); });
    rt.frame(0.05);
    let rows = rt.elements();
    assert!(rows.iter().any(|e| e.key.as_deref() == Some("voice-home-handoff-m_note")));
    assert!(rows.iter().any(|e| e.text.as_deref() == Some("Working")));
    assert!(rt.find("voice-home-handoff-open-m_note").is_none());
    click(&mut rt, "voice-call-end");
    assert!(rt.find("voice-home-handoff-open-m_note").is_some(), "the saved summary can leave the call");
}

// A call the voice host ends with a reason leaves that reason with the person, said where the call was.
#[test]
fn a_call_the_host_ends_with_a_reason_says_the_reason() {
    let mut s = State::default();
    let (_started, events) = on_call(&mut s, "m_call", true);
    let mut rt = window(s);
    let why = "The voice service closed the call.";
    events.send(CallEvent::Ended(Some(why.into()))).unwrap();
    rt.update(|s, tx| { poll_call(s, 1.0, tx); });
    rt.frame(0.05);
    assert_eq!(rt.state.voice.call_note.as_deref(), Some(why));
    assert!(rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("voice-call-note") && e.text.as_deref() == Some(why)),
        "the reason is drawn");
}
