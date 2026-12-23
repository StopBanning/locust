use super::*;
use rune::{Env, Runtime};

struct Peer;
impl AudioPeer for Peer {
    fn set_muted(&mut self, _: bool) {}
    fn offer(&self) -> &str { "v=0" }
    fn accept(&mut self, _: &str) -> Result<(), String> { Ok(()) }
}

fn fixture() -> (State, mpsc::Sender<CallEvent>) {
    let mut s = State::default();
    s.ledger = Some(LedgerPane {
        header: Teammate { id: "tm_ada".into(), name: "Ada".into(), role: "Engineer".into(), runtime: Some("codex".into()), model: None, account: None, busy: false, runs_in: "ask".into(), folder: Some("/test".into()) },
        conversation: Conversation { conversation_id: Some("m_typed".into()), ..Default::default() },
        items: vec![ledger::Item::User("Before the call".into())],
        dir: Default::default(), worker: None,
        snapshot: ledger::Snapshot { tip: "m_typed".into(), turn_metas: vec![ledger::Metadata { mission_id: "m_typed".into(), ..Default::default() }], ..Default::default() },
        cold_tip: None, due: 0., loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.,
    });
    let (_, started) = mpsc::channel();
    let (tx, events) = mpsc::channel();
    s.voice.call = Some(Talk { cancel: Arc::default(), target: conversation_draft_key(&s),
        conversation: Some("m_typed".into()), state: TalkState::Connected(Box::new(Peer), CallWindow { started, events }, true) });
    s.voice.words = Some(LiveWords::new("tm_ada".into(), "Ada".into(), Some("m_typed".into()), 1_000));
    (s, tx)
}

fn thread(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, |s, _| crate::messages::message_column(
        &s.ledger.as_ref().unwrap().items, "Ada", &Palette::new(true), s), (1000., 1700.), Env::new(true, 1.));
    settle(&mut rt);
    rt
}
fn settle(rt: &mut Runtime<State>) { for _ in 0..10 { rt.frame(0.05); } }
fn poll(rt: &mut Runtime<State>) {
    rt.update(|s, tx| { poll_call(s, 1., tx); });
    settle(rt);
}
fn words(rt: &Runtime<State>) -> String {
    let mut all = rt.elements();
    all.sort_by(|a,b| a.rect[1].total_cmp(&b.rect[1]));
    all.into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect::<Vec<_>>().join("\n")
}

// case: live: opens with its divider and your words and theirs, each marked as said
#[test]
fn b09_call_words_live_divider_and_spoken_lines() {
    let (s, tx) = fixture();
    let mut rt = thread(s);
    tx.send(CallEvent::Said("you", "Ada, check the readme for the secret ingredient.".into())).unwrap();
    tx.send(CallEvent::Said("voice", "Let me check.".into())).unwrap();
    tx.send(CallEvent::Partial("voice", "Still looking".into())).unwrap();
    poll(&mut rt);
    let said = words(&rt);
    assert!(said.to_ascii_lowercase().contains("call with ada"), "{said}");
    assert!(said.contains("Ada, check the readme for the secret ingredient.") && said.contains("Let me check."), "{said}");
    // Electron CallWords.tsx:32-49 uses a standalone Said mark under each finished line.
    assert_eq!(said.lines().filter(|line| *line == "Said").count(), 2, "{said}");
    assert!(said.contains("Still looking") && !said.contains("Call ended") && !said.contains("Show what was said"), "{said}");
    rt.update(|s, _| s.ledger.as_mut().unwrap().conversation.conversation_id = Some("m_else".into()));
    settle(&mut rt);
    assert!(!words(&rt).contains("Let me check."), "another thread cannot show this call");
}

#[path = "b09_call_wire_tests.rs"]
mod b09_call_wire_tests;

fn ask_question(fields: Vec<(String, String)>) -> CallEvent {
    CallEvent::Asks { id: "ask_1".into(), question: locust_core::runtime::codex_voice::ConnectorQuestion {
        what: "locust probe: send note".into(), detail: "text: hello".into(), fields,
    }}
}

// case: is an approval card under what was said: the action, each value, what leaves, and Allow once or Deny
#[test]
fn b09_call_words_connector_is_under_its_spoken_line() {
    let (s, tx) = fixture();
    let mut rt = thread(s);
    tx.send(CallEvent::Said("you", "Yes, send it.".into())).unwrap();
    tx.send(ask_question(vec![("text".into(), "hello".into())])).unwrap();
    poll(&mut rt);
    let said = words(&rt);
    assert!(said.find("Yes, send it.").unwrap() < said.find("Approval required").unwrap(), "{said}");
    for expected in ["On the call with Ada", "locust probe: send note", "Text", "hello", "The input above, to the service the connector reaches. It acts there, not on this machine.", "Unknown — a connector acts on the service it reaches, and Locust cannot undo what happens there.", "Allow once", "Deny", "Saying yes on the call does not allow it"] {
        assert!(said.contains(expected), "{expected}: {said}");
    }
}

// case: says what it would do when Codex named no values, and asks nothing once the call has ended
#[test]
fn b09_call_words_connector_keeps_detail_and_leaves_when_the_call_ends() {
    let (s, tx) = fixture();
    let mut rt = thread(s);
    tx.send(ask_question(Vec::new())).unwrap();
    poll(&mut rt);
    assert!(words(&rt).contains("text: hello"));
    tx.send(CallEvent::Ended(None)).unwrap();
    poll(&mut rt);
    assert!(!words(&rt).contains("Approval required"));
}

// case: answers through the call that is on, and only through it
#[test]
fn b09_call_words_connector_routes_only_the_current_pending_answer() {
    let (s, tx) = fixture();
    let mut rt = thread(s);
    tx.send(ask_question(Vec::new())).unwrap();
    poll(&mut rt);
    // The card's own stamp is this test's clock: every answer below is that instant plus a set time, so however long
    // the machine takes between the poll and the answers, the card is as fresh as the test says. Electron:
    // CallWords.tsx:66-68 refuses a press under FRESH_CARD_MS (ApprovalCard.tsx:22, 500 ms) after the card is shown.
    let now = rt.state.voice.questions.iter().find(|ask| ask.id == "ask_1").expect("the card is up").at;
    let mut answers = Vec::new();
    rt.update(|s, _| {
        assert!(!forward_answer(s, "ask_1", true, now, |id, a| answers.push((id,a))), "fresh card does not allow");
        assert!(!forward_answer(s, "ask_1", true, now + Duration::from_millis(499), |id, a| answers.push((id,a))), "still fresh at 499 ms");
        assert!(!forward_answer(s, "not_asked", true, now + Duration::from_secs(1), |id, a| answers.push((id,a))));
    });
    rt.update(|s, _| {
        s.ledger.as_mut().unwrap().conversation.conversation_id = Some("m_else".into());
        assert!(!forward_answer(s, "ask_1", true, now + Duration::from_secs(1), |id, a| answers.push((id,a))), "other thread cannot answer");
        s.ledger.as_mut().unwrap().conversation.conversation_id = Some("m_typed".into());
        assert!(forward_answer(s, "ask_1", false, now + Duration::from_secs(1), |id, a| answers.push((id,a))));
        assert!(!forward_answer(s, "ask_1", true, now + Duration::from_secs(1), |id, a| answers.push((id,a))), "already sent once");
    });
    tx.send(CallEvent::Ended(None)).unwrap();
    poll(&mut rt);
    rt.update(|s, _| { assert!(!forward_answer(s, "ask_1", true, now + Duration::from_secs(1), |id,a| answers.push((id,a)))); });
    assert_eq!(answers, [("ask_1".to_owned(), false)]);
}

// case: is never kept with the call
#[test]
fn b09_call_words_connector_is_not_in_the_saved_transcript() {
    let (s, tx) = fixture();
    let mut rt = thread(s);
    tx.send(CallEvent::Said("you", "Yes, send it.".into())).unwrap();
    tx.send(ask_question(Vec::new())).unwrap();
    poll(&mut rt);
    let live = rt.state.voice.words.take().unwrap();
    let kept = live.transcript.finish(9_000);
    assert!(kept.get("asks").is_none());
    assert!(!kept.to_string().contains("text: hello"));
    assert_eq!(kept["lines"][0]["text"], "Yes, send it.");
}

fn sidebar_fixture() -> (Runtime<State>, mpsc::Sender<CallEvent>) {
    let (mut s, events) = fixture();
    s.demo = true;
    for (id, parent, at) in [
        ("m_typed", None, "2026-10-11T04:00:00.000Z"),
        ("m_asked", Some("m_typed"), "2026-10-11T05:00:00.000Z"),
        ("m_other", None, "2026-10-11T05:00:00.000Z")
    ] {
        s.recent.push(ConversationRow { id:id.into(), title:format!("Conversation {id}"), teammate:"Wren".into(),
            started_by:"native".into(), state:"completed".into(), updated:at.into() });
        s.ledger_summaries.insert(id.into(), ledger::Summary { mission_id:id.into(), parent:parent.map(Into::into),
            created_at:at.into(), ..Default::default() });
    }
    let mut rt = Runtime::new(s, |s, _| crate::sidebar::sidebar(s, &Palette::new(true)), (320., 900.), Env::new(true, 1.));
    settle(&mut rt);
    (rt, events)
}
fn sidebar_marks(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting && e.text.as_deref() == Some("on a call"))
        .filter_map(|e| e.key).collect()
}

// case: says "on a call" on the row whose turns the call is among, and on no other
#[test]
fn b09_call_words_sidebar_marks_only_the_calls_conversation() {
    let (rt, _events) = sidebar_fixture();
    assert_eq!(sidebar_marks(&rt), ["conversation-on-call-m_asked"]);
}

// case: is gone once the call has ended, and was never there without one
#[test]
fn b09_call_words_sidebar_drops_the_mark_at_call_end() {
    let (mut rt, events) = sidebar_fixture();
    assert_eq!(sidebar_marks(&rt), ["conversation-on-call-m_asked"]);
    events.send(CallEvent::Ended(None)).unwrap();
    poll(&mut rt);
    assert!(sidebar_marks(&rt).is_empty(), "ended call must no longer mark the row");
    let (mut never, _events) = sidebar_fixture();
    never.update(|s, _| s.voice.call = None);
    settle(&mut never);
    assert!(sidebar_marks(&never).is_empty());
}

// case: keys the call by where it is, not by what is being said
#[test]
fn b09_call_words_sidebar_identity_does_not_follow_spoken_text() {
    let (mut rt, events) = sidebar_fixture();
    let before = sidebar_marks(&rt);
    events.send(CallEvent::Partial("you", "and one more thing".into())).unwrap();
    events.send(CallEvent::Said("you", "Hi".into())).unwrap();
    poll(&mut rt);
    assert_eq!(sidebar_marks(&rt), before);
    assert_eq!(before, ["conversation-on-call-m_asked"]);
}

// case: is a canvas the size of a face, and hidden from screen readers
#[test]
fn b09_voice_home_orb_has_face_size_and_no_accessibility_node() {
    let (mut s, tx) = fixture();
    s.voice.words = None; // this is the call without a teammate, as on Home
    let mut rt = Runtime::new(s, |s, _| col().children(notices(s, &Palette::new(true))), (400., 400.), Env::new(true, 1.));
    settle(&mut rt);
    let orb = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("voice-chatgpt-orb")).expect("the connected Home call has a canvas");
    assert_eq!(&orb.rect[2..], &[28., 28.]);
    assert!(!rt.accessibility_json().to_string().contains("voice-chatgpt-orb"), "decorative voice canvas must not speak");
    tx.send(CallEvent::Ended(None)).unwrap();
    poll(&mut rt);
    assert!(rt.find("voice-chatgpt-orb").is_none());
}

struct MutePeer(mpsc::Sender<bool>);
impl AudioPeer for MutePeer {
    fn offer(&self) -> &str { "v=0" }
    fn accept(&mut self, _: &str) -> Result<(), String> { Ok(()) }
    fn set_muted(&mut self, muted: bool) { self.0.send(muted).unwrap(); }
}

fn home_strip() -> (Runtime<State>, mpsc::Sender<CallEvent>, mpsc::Receiver<bool>) {
    let (mut s, events) = fixture();
    let (heard, mute) = mpsc::channel();
    s.ledger = None;
    let target = conversation_draft_key(&s);
    let call = s.voice.call.as_mut().unwrap();
    call.target = target;
    call.conversation = None;
    if let TalkState::Connected(peer, _, _) = &mut call.state {
        *peer = Box::new(MutePeer(heard));
    }
    s.voice.words = None;
    s.voice.call_clock = Some(RecordingClock { started: 10., seconds: 0 });
    let mut rt = Runtime::new(s, |s, _| col().w_full().children(notices(s, &Palette::new(true))),
        (600., 500.), Env::new(true, 1.));
    settle(&mut rt);
    (rt, events, mute)
}

fn press_strip(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key} on the call strip"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

// case: apps/desktop/src/renderer/src/components/VoiceCall.tsx:302,322-325,337-346
#[test]
fn home_voice_strip_counts_elapsed_and_mute_reaches_the_call() {
    let (mut rt, events, mute) = home_strip();
    assert!(words(&rt).contains("Listening · 0:00"));
    // Measure the mounted strip against the shared renderer's own CSS.
    const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
    let strip_css = CSS.split_once(".lc-call__strip {").unwrap().1.split_once('}').unwrap().0;
    let max_width: f32 = strip_css.split_once("width: min(").unwrap().1.split_once("px").unwrap().0.parse().unwrap();
    let radius: f32 = strip_css.split_once("border-radius: ").unwrap().1.split_once("px").unwrap().0.parse().unwrap();
    let border: f32 = strip_css.split_once("border: ").unwrap().1.split_once("px").unwrap().0.parse().unwrap();
    let theme = crate::look::controls::Look::new(true);
    let elements = rt.elements();
    let element = |key: &str| elements.iter().find(|e| e.key.as_deref() == Some(key)).unwrap();
    let strip = element("voice-call-strip");
    assert_eq!((strip.rect[2], strip.radius, strip.border_width), (max_width, radius, border));
    assert_eq!(strip.rect[0] + strip.rect[2], 600.0, "the strip ends at the right edge of its container");
    assert!(strip_css.contains("background: var(--lc-bg-control)") && strip_css.contains("solid var(--lc-border-control)"));
    assert_eq!((strip.fill, strip.border), (theme.c("bg-control"), theme.c("border-control")));
    assert!(CSS.contains(".lc-call__end { color: var(--lc-red-text); }"));
    let end_label = elements.iter().find(|e| e.text.as_deref() == Some("End")).unwrap();
    assert_eq!(end_label.text_color, Some(theme.c("red-text")));
    rt.update(|s, tx| { tick(s, 75., tx); });
    settle(&mut rt);
    assert!(words(&rt).contains("Listening · 1:05"), "{}", words(&rt));
    press_strip(&mut rt, "voice-call-mute");
    assert_eq!(mute.try_recv().unwrap(), true);
    assert!(words(&rt).contains("Muted · 1:05"));
    assert!(words(&rt).lines().any(|line| line == "Unmute"));
    press_strip(&mut rt, "voice-call-mute");
    assert_eq!(mute.try_recv().unwrap(), false);
    assert!(words(&rt).contains("Listening · 1:05"));

    events.send(CallEvent::Ended(None)).unwrap();
    rt.update(|s, tx| { tick(s, 75., tx); });
    settle(&mut rt);
    assert!(rt.find("voice-call-mute").is_none() && rt.find("voice-call-end").is_none());
    assert!(words(&rt).contains("Call ended · 1:05"));
    press_strip(&mut rt, "voice-call-close");
    assert!(rt.find("voice-call-strip").is_none());
}

// case: apps/desktop/src/renderer/src/components/VoiceCall.tsx:303,345,349-359; Composer.tsx:2346-2350
#[test]
fn home_voice_strip_shows_recent_words_then_puts_the_whole_call_in_its_box() {
    let (mut rt, events, _) = home_strip();
    for (role, line) in [("you", "First question"), ("voice", "First answer"),
        ("you", "Second question"), ("voice", "Second answer")]
    {
        events.send(CallEvent::Said(role, line.into())).unwrap();
    }
    events.send(CallEvent::Partial("voice", "Not done yet".into())).unwrap();
    events.send(CallEvent::Handed { to: "Ada".into(), task: "Check the readme".into() }).unwrap();
    events.send(CallEvent::HandedStarted {
        mission_id: "m_handed".into(), name: "Ada".into(), task: "Check the readme".into(),
    }).unwrap();
    poll(&mut rt);
    let live = words(&rt);
    assert!(!live.contains("First question"));
    for line in ["You", "ChatGPT", "First answer", "Second question", "Second answer", "Not done yet",
        "Handed out on this call", "Ada", "Check the readme"] {
        assert!(live.lines().any(|word| word == line), "Missing {line}: {live}");
    }
    assert!(rt.find("voice-call-put-in-box").is_none());
    assert!(rt.find("voice-home-handoff-open-m_handed").is_none());
    assert!(live.lines().any(|word| word == "Starting"));
    rt.update(|s, _| { s.ledger_summaries.insert("m_handed".into(), ledger::Summary {
        mission_id: "m_handed".into(), running: true, ..Default::default()
    }); });
    settle(&mut rt);
    assert!(words(&rt).lines().any(|line| line == "Working"));
    events.send(CallEvent::Ended(None)).unwrap();
    poll(&mut rt);
    let ended = words(&rt);
    assert!(ended.contains("Call ended · 1 to-do"), "{ended}");
    assert!(ended.contains("First question") && !ended.contains("Not done yet"));
    assert!(ended.contains("What the call handed out"));
    assert!(rt.find("voice-home-handoff-open-m_handed").is_some());
    assert!(rt.state.draft.text.is_empty());
    press_strip(&mut rt, "voice-call-put-in-box");
    assert_eq!(rt.state.draft.text, "From a voice call:\n\nYou: First question\nChatGPT: First answer\nYou: Second question\nChatGPT: Second answer\n\nHanded over:\n- Ada: Check the readme");
    assert!(rt.find("voice-call-strip").is_none());
}

#[path = "job185_call_lifecycle_tests.rs"]
mod job185_call_lifecycle_tests;

// VoiceCall.tsx:339–344: Show points to the first question in the thread;
// it does not open a different conversation or answer that question.
#[test]
fn job205_call_show_scrolls_the_first_waiting_card_into_the_thread() {
    let (mut s, events) = fixture();
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    let target = conversation_draft_key(&s);
    s.voice.call.as_mut().unwrap().target = target;
    s.voice.call_name = Some("Ada".into());
    // A long, real thread of consecutive turns. The live call anchors after
    // the newest mission, just as the call starts after an existing conversation.
    // Distinct mission metadata matters: a call anchored to the original single
    // mission would land after the first bubble, not below the long thread.
    let pane = s.ledger.as_mut().unwrap();
    pane.items = (0..30).map(|i| ledger::Item::User(format!("Earlier message {i}"))).collect();
    pane.snapshot.turn_metas = (0..30).map(|i| ledger::Metadata {
        mission_id: if i == 0 { "m_typed".into() } else { format!("m_followup_{i}") },
        ..Default::default()
    }).collect();
    pane.snapshot.tip = pane.snapshot.turn_metas.last().unwrap().mission_id.clone();
    s.voice.words = Some(LiveWords::new("tm_ada".into(), "Ada".into(), Some(pane.snapshot.tip.clone()), 1_000));
    let mut rt = Runtime::new(s, |s, _| {
        let p = Palette::new(true);
        col().w_full().h_full()
            .child(col().key("messages").w_full().grow(1.).min_h(0.)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(crate::messages::message_column(&s.ledger.as_ref().unwrap().items, "Ada", &p, s)))
            .children(call_notices(s, &p))
    }, (1000., 800.), Env::new(true, 1.));
    settle(&mut rt);
    assert!(rt.find("voice-call-show").is_none(), "without a question, there is no Show");
    events.send(ask_question(Vec::new())).unwrap();
    events.send(CallEvent::Asks { id: "ask_2".into(), question: locust_core::runtime::codex_voice::ConnectorQuestion {
        what: "Another action".into(),
        // Space beneath the first card must permit centring it, rather than
        // clamping to the bottom of the scroll content.
        detail: "Second action
".repeat(12), fields: vec![],
    }}).unwrap();
    poll(&mut rt);
    rt.update(|_, tx| tx.scroll_to_instant("messages", 0., 0.));
    settle(&mut rt);
    let rect = |rt: &Runtime<State>, key: &str| rt.elements().into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("missing {key}")).rect;
    let viewport = rect(&rt, "messages");
    let before = rect(&rt, "voice-question-ask_1");
    assert!(before[1] > viewport[1] + viewport[3], "fixture starts above its waiting cards: {before:?}");
    let (x, y) = rt.find("voice-call-show").expect("Show beside Mute and End");
    rt.pointer_down(x, y); rt.pointer_up(x, y);
    for _ in 0..120 { rt.frame(0.016); }
    let card = rect(&rt, "voice-question-ask_1");
    assert!(card[1] < viewport[1] + viewport[3] && card[1] + card[3] > viewport[1],
        "Show brought the first card on screen: {card:?} / {viewport:?}");
    assert!((card[1] + card[3]/2. - viewport[1] - viewport[3]/2.).abs() < 4.,
        "Show centered the first card: {card:?}");
    assert_eq!(rt.state.voice.questions.len(), 2, "Show answers neither question");
    events.send(CallEvent::Asked { id: "ask_1".into(), allowed: true }).unwrap();
    events.send(CallEvent::Asked { id: "ask_2".into(), allowed: false }).unwrap();
    poll(&mut rt);
    assert!(rt.find("voice-call-show").is_none(), "after both questions are answered there is no Show");
    events.send(ask_question(Vec::new())).unwrap();
    poll(&mut rt);
    assert!(rt.find("voice-call-show").is_some(), "another question offers Show again");
    events.send(CallEvent::Ended(None)).unwrap();
    poll(&mut rt);
    assert!(rt.find("voice-call-show").is_none(), "after the call ends there is no Show");
}

// The question is already in the strip on Home / without a thread column.
#[test]
fn job205_call_show_is_absent_when_the_question_is_already_beside_the_composer() {
    let (mut s, events) = fixture();
    s.ledger.as_mut().unwrap().items.clear();
    let mut rt = Runtime::new(s, |s, _| col().w_full().children(call_notices(s, &Palette::new(true))),
        (1000., 800.), Env::new(true, 1.));
    events.send(ask_question(Vec::new())).unwrap();
    poll(&mut rt);
    assert!(rt.find("voice-question-ask_1").is_some(), "the actual card is beside the composer");
    assert!(rt.find("voice-call-show").is_none(), "already visible; no Show");
}
