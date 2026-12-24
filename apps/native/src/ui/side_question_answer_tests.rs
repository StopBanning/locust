use super::*;
use std::sync::{Mutex, mpsc};
use std::time::Duration;
use locust_core::{approval::{Kind, Question, QuestionOption}, approval_rules::RuleEffect, engine_api::EngineApi};

type Delivery = (String, Vec<(String, Vec<String>)>);

struct QuestionEngine {
    requests: Vec<Request>,
    answers: Mutex<Vec<Delivery>>,
    held: Option<HeldAnswer>,
}

struct HeldAnswer {
    window: std::thread::ThreadId,
    entered: mpsc::Sender<String>,
    release: Mutex<mpsc::Receiver<Result<(), String>>>,
}

impl EngineApi for QuestionEngine {
    fn presentation_snapshot(&self) -> Option<std::sync::Arc<locust_core::engine_api::PresentationReads>> {
        Some(locust_core::engine_api::PresentationReads::from_local(self))
    }
    fn send(&self, _: Send, _: Origin) -> Result<locust_core::engine::Started, String> { panic!("a question answer is not a new turn") }
    fn stop(&self, _: &str) -> Result<String, String> { panic!("a question answer is not Stop") }
    fn owns(&self, _: &str) -> bool { true }
    fn running(&self) -> Vec<String> { vec!["side".into(), "main".into()] }
    fn waiting(&self) -> Vec<Request> { self.requests.clone() }
    fn decide(&self, _: &str, _: Decision, _: Option<String>) -> Result<(), String> { panic!("a question answer is not a grant") }
    fn answer(&self, id: &str, words: Vec<(String, Vec<String>)>) -> Result<(), String> {
        self.answers.lock().unwrap().push((id.into(), words));
        if let Some(held) = &self.held {
            assert_ne!(std::thread::current().id(), held.window, "Answer must not wait on the window");
            held.entered.send(id.into()).unwrap();
            return held.release.lock().unwrap().recv_timeout(Duration::from_secs(30)).expect("release Answer");
        }
        Ok(())
    }
    fn save_rule_and_decide(&self, _: &Request, _: RuleEffect) -> Result<(), String> { panic!("a question cannot save a grant") }
    fn carry(&self, _: &str, _: &str, _: Option<&str>) -> Result<(String, Option<String>, String), String> { unreachable!() }
    fn shut_down(&self) {}
    fn wait_for_shutdown(&self) {}
    fn room_notices(&self) -> Vec<locust_core::room_tasks::RoomNotice> { vec![] }
}

fn question(id: &str, mission: &str, place: Option<&str>) -> Request {
    Request {
        approval_id: id.into(), mission_id: mission.into(), runtime: "codex".into(),
        kind: Kind::Question, summary: "Needs an answer".into(), detail: String::new(),
        cwd: None, requested_at: String::new(), always_covers: None, always_key: None,
        data_sent_says: None, reversible_says: None, patch: None, claude_input: None,
        skippable: false, answer_in: place.map(str::to_owned),
        questions: vec![Question {
            id: "database".into(), question: "Which database?".into(),
            options: vec![QuestionOption { label: "SQLite".into(), description: None }],
            ..Question::default()
        }],
    }
}

fn window(requests: Vec<Request>) -> rune::Runtime<State> {
    let mut s = State::default();
    s.browser.initialized = true;
    s.side_chat = Some(tests::sample_side("running", requests));
    s.side_chat.as_mut().unwrap().turns[0].mission_id = "side".into();
    let mut rt = rune::Runtime::new(s, |s, _| panel(s, &Palette::new(true)).unwrap_or_else(el), (500.0, 720.0), rune::Env::new(true, 1.0));
    rt.on_key = Some(crate::on_key);
    rt.frame(0.0);
    rt
}

fn press(rt: &mut rune::Runtime<State>, key: &str) {
    // Draw the real hit target at rest, including the scroll panel's bottom pin.
    rt.frame(0.3);
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key} in the side thread"));
    let hit = rt.element_at(x, y).unwrap_or_else(|| panic!("{key} at {x},{y} is outside the side panel"));
    assert!(hit.key() == Some(key) || hit.path().contains(&format!("/{key}")), "{key} is under {:?}", hit.path());
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.3);
}

fn landing(s: &State) -> mpsc::Receiver<()> {
    let (wake, landed) = mpsc::channel();
    s.sending.set_waker(Arc::new(move || { let _ = wake.send(()); }));
    landed
}
fn answer_press(rt: &mut rune::Runtime<State>, key: &str) {
    let landed = landing(&rt.state);
    press(rt, key);
    landed.recv_timeout(Duration::from_secs(30)).expect("answer wakes");
    rt.update(|s, _| { poll_replies(s); });
    rt.frame(0.0);
}

fn words(rt: &rune::Runtime<State>, word: &str) -> bool {
    rt.elements().iter().any(|elem| elem.text.as_deref().is_some_and(|text| text.contains(word)))
}

// Code-only: SideChat.tsx:115–128 passes the question handler into Thread.tsx:1917–1934.
#[test]
fn a_side_question_sends_its_answer_to_the_side_turn_not_the_main_turn() {
    let side_request = question("ask-side", "side", None);
    let main_request = question("ask-main", "main", None);
    let engine = Arc::new(QuestionEngine { requests: vec![main_request.clone(), side_request], held: None, answers: Mutex::default() });
    let mut rt = window(vec![]);
    rt.update(|s, _| {
        s.side_question_engine = Some(engine.clone());
        s.pending_approvals = vec![main_request];
        s.approval_forms.entry("ask-main".into()).or_default().answers.chosen.insert("database".into(), "Parent’s pick".into());
        assert!(poll(s), "the side panel reads its own outstanding requests");
    });
    rt.frame(0.0);
    assert!(words(&rt, "Which database?"));
    assert!(!words(&rt, "Allow once") && !words(&rt, "Deny"), "a question is not a grant");
    press(&mut rt, "send-answers");
    assert!(engine.answers.lock().unwrap().is_empty(), "the parent’s answer cannot ready the side question");
    press(&mut rt, "question-database-option-0");
    assert_eq!(
        rt.state.side_question_answers.get(&("side".into(), "ask-side".into())).and_then(|answers| answers.chosen.get("database")).map(String::as_str),
        Some("SQLite"),
        "pressing a choice remembers it on the side request",
    );
    answer_press(&mut rt, "send-answers");
    assert_eq!(*engine.answers.lock().unwrap(), vec![("ask-side".into(), vec![("database".into(), vec!["SQLite".into()])])]);
    assert!(rt.state.side_chat.as_ref().unwrap().approvals.is_empty(), "the answered card leaves the side panel");
    assert_eq!(rt.state.pending_approvals.first().unwrap().approval_id, "ask-main");
    assert_eq!(rt.state.approval_forms["ask-main"].answers.chosen.get("database").map(String::as_str), Some("Parent’s pick"));

    let mut secret = question("ask-secret", "side", None);
    secret.questions[0].is_other = true;
    secret.questions[0].is_secret = true;
    rt.update(|s, _| s.side_chat.as_mut().unwrap().approvals = vec![secret]);
    rt.frame(0.0);
    press(&mut rt, "question-database-free");
    rt.key(Key::Text("1".into()).into());
    rt.frame(0.016);
    assert_eq!(rt.state.approval_forms["ask-main"].answers.chosen.get("database").map(String::as_str), Some("Parent’s pick"), "a digit typed in the side field must not pick a parent option");
    rt.paste(" side-only answer  ");
    rt.frame(0.016);
    assert!(!words(&rt, "side-only answer"), "secret answers are not shown");
    answer_press(&mut rt, "send-answers");
    assert_eq!(engine.answers.lock().unwrap()[1], ("ask-secret".into(), vec![("database".into(), vec!["1 side-only answer".into()])]));
    assert!(rt.state.approval_forms["ask-main"].answers.typed.get("database").is_none());

    let mut can_skip = question("ask-skip", "side", None);
    can_skip.skippable = true;
    rt.update(|s, _| s.side_chat.as_mut().unwrap().approvals = vec![can_skip]);
    rt.frame(0.0);
    answer_press(&mut rt, "skip-answers");
    assert_eq!(engine.answers.lock().unwrap()[2], ("ask-skip".into(), vec![("database".into(), vec![])]));
}

// Code-only: App.tsx:11332 uses the side panel's run IDs to decide which card belongs here.
#[test]
fn a_side_question_needs_a_live_side_turn_even_if_a_stale_card_remains() {
    let mut rt = window(vec![question("wrong-thread", "main", None)]);
    assert!(!words(&rt, "Which database?"), "the side panel never paints a main-turn question");
    rt.update(|s, _| {
        let side = s.side_chat.as_mut().unwrap();
        side.approvals = vec![question("stale", "side", None)];
        side.turns[0].phase = "completed".into();
    });
    rt.frame(0.0);
    assert!(!words(&rt, "Which database?"), "a settled side turn cannot still be answered");
}

// case: shows the question and its options, says where to answer, and has no buttons
#[test]
fn a_question_the_side_panel_cannot_answer_stays_read_only() {
    let rt = window(vec![question("elsewhere", "side", Some("Antigravity"))]);
    assert!(words(&rt, "Which database?"));
    assert!(words(&rt, "SQLite"));
    assert!(words(&rt, "Answer it in Antigravity"));
    for key in ["send-answers", "skip-answers", "side-approve-elsewhere", "side-deny-elsewhere"] {
        assert!(rt.find(key).is_none(), "the card must not offer {key}");
    }
}

// case: offers no Skip where the runtime takes none
#[test]
fn a_side_question_only_shows_skip_when_the_runtime_accepts_it() {
    let mut rt = window(vec![question("only-answer", "side", None)]);
    assert!(rt.find("send-answers").is_some());
    assert!(rt.find("skip-answers").is_none());
    let mut can_skip = question("can-skip", "side", None);
    can_skip.skippable = true;
    rt.update(|s, _| s.side_chat.as_mut().unwrap().approvals = vec![can_skip]);
    rt.frame(0.0);
    assert!(rt.find("skip-answers").is_some());
}

// Code-only: App.tsx:11332 answers only a question still waiting on a live side turn. A card drawn while the turn
// ran can be pressed after it settled or after the question moved elsewhere: that press must not reach the engine.
#[test]
fn an_answer_pressed_after_the_side_turn_settled_or_the_question_moved_is_not_sent() {
    let engine = Arc::new(QuestionEngine { requests: vec![], held: None, answers: Mutex::default() });
    let answers = || vec![("database".to_string(), vec!["SQLite".to_string()])];
    let mut s = State::default();
    s.side_chat = Some(tests::sample_side("running", vec![question("late", "side", None)]));
    s.side_chat.as_mut().unwrap().turns[0].mission_id = "side".into();
    s.side_question_engine = Some(engine.clone());
    let card = question("late", "side", None);

    s.side_chat.as_mut().unwrap().turns[0].phase = "completed".into();
    answer_question(&mut s, &card, answers());
    assert!(engine.answers.lock().unwrap().is_empty(), "a settled side turn's question is not answered");

    s.side_chat.as_mut().unwrap().turns[0].phase = "running".into();
    s.side_chat.as_mut().unwrap().approvals = vec![question("late", "side", Some("Antigravity"))];
    answer_question(&mut s, &card, answers());
    assert!(engine.answers.lock().unwrap().is_empty(), "a question now answered in another app is not answered here");

    s.side_chat.as_mut().unwrap().approvals = vec![question("late", "side", None)];
    let landed = landing(&s);
    answer_question(&mut s, &card, answers());
    landed.recv_timeout(Duration::from_secs(30)).unwrap();
    poll_replies(&mut s);
    assert_eq!(engine.answers.lock().unwrap().len(), 1, "the same press on the live question is sent");
}

// case: apps/desktop/src/renderer/src/components/SideChat.tsx:123-125; components/Thread.tsx:1938-1958; components/ApprovalCard.tsx:123-168,479-482
#[test]
fn a_text_only_question_in_the_mounted_side_chat_goes_back_to_its_own_turn() {
    let mut ask = question("ask-side-text", "side", None);
    ask.questions[0].options.clear();
    ask.questions[0].question = "What branch should I use?".into();
    let engine = Arc::new(QuestionEngine {
        requests: vec![ask],
        held: None, answers: Mutex::default(),
    });
    let mut rt = window(vec![]);
    rt.update(|s, _| {
        s.side_question_engine = Some(engine.clone());
        assert!(poll(s), "the side-turn poll receives the question");
    });
    rt.frame(0.0);
    assert!(words(&rt, "What branch should I use?"));
    assert!(rt.find("question-database-free").is_some(), "a question with no choices still takes text");
    assert!(rt.find("question-database-option-0").is_none());
    assert!(rt.find("side-approve-ask-side-text").is_none());
    assert!(rt.find("side-deny-ask-side-text").is_none());

    press(&mut rt, "question-database-free");
    rt.paste("  release/next  ");
    rt.frame(0.016);
    answer_press(&mut rt, "send-answers");
    assert_eq!(
        *engine.answers.lock().unwrap(),
        vec![("ask-side-text".into(), vec![("database".into(), vec!["release/next".into()])])],
    );
    assert!(rt.find("question-database-free").is_none(), "an answered question is no longer offered");
}

// case: App.tsx:2097–2111 and :11443–11449: Terminal dismisses the side panel without calling its Stop-on-Close handler.
#[test]
fn terminal_puts_away_the_side_chat_without_sending_stop_to_its_live_turn() {
    let engine = Arc::new(QuestionEngine { requests: vec![], held: None, answers: Mutex::default() });
    let mut s = State::default();
    s.side_question_engine = Some(engine);
    s.terminal.preview = Some(terminal::parser(6, 40));
    s.side_chat = Some(tests::sample_side("running", vec![]));
    let mut rt = rune::Runtime::new(s, crate::view, (1600.0, 900.0), rune::Env::new(true, 1.0));
    rt.on_key = Some(crate::on_key);
    for _ in 0..4 { rt.frame(0.05); }
    assert!(rt.find("side-chat-panel").is_some(), "the live side conversation is displayed first");
    rt.key(KeyEvent { key: Key::Command('`'), mods: rune::Mods { ctrl: true, ..Default::default() } });
    for _ in 0..4 { rt.frame(0.05); }
    assert!(rt.state.side_chat.is_none());
    assert!(rt.find("side-chat-panel").is_none());
    assert!(rt.find("terminal-panel").is_some());
}


// App.tsx:4084–4105,4142: answer is busy until delivered. A failed
// delivery retains the choices without inserting or sending them again.
#[test]
fn job211_side_answer_waits_off_window_and_retains_choices_on_refusal() {
    let (entered, entering) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let engine = Arc::new(QuestionEngine {
        requests: vec![], answers: Mutex::default(), held: Some(HeldAnswer {
            window: std::thread::current().id(), entered, release: Mutex::new(released)
        }),
    });
    let mut rt = window(vec![question("ask-side", "side", None)]);
    rt.update(|s, _| s.side_question_engine = Some(engine.clone()));
    press(&mut rt, "question-database-option-0");
    let landed = landing(&rt.state);
    press(&mut rt, "send-answers");
    assert_eq!(entering.recv_timeout(Duration::from_secs(30)).unwrap(), "ask-side");
    assert!(!rt.elements().into_iter().find(|e| e.key.as_deref() == Some("send-answers")).unwrap().focusable);
    press(&mut rt, "send-answers");
    press(&mut rt, "side-chat-input");
    rt.paste("another thought");
    rt.frame(0.0);
    let input = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("side-chat-input")).expect("the mounted side textarea");
    assert!(input.focused, "the side textarea receives the real keyboard while the answer is held");
    assert_eq!(rt.state.side_chat.as_ref().unwrap().draft.text, "another thought");
    assert!(words(&rt, "Which database?"));
    assert_eq!(engine.answers.lock().unwrap().len(), 1);
    release.send(Err("refused".into())).unwrap();
    landed.recv_timeout(Duration::from_secs(30)).unwrap();
    rt.update(|s, _| { poll_replies(s); });
    rt.frame(0.0);
    assert!(rt.elements().into_iter().find(|e| e.key.as_deref() == Some("send-answers")).unwrap().focusable);
    let landed = landing(&rt.state);
    press(&mut rt, "send-answers");
    entering.recv_timeout(Duration::from_secs(30)).unwrap();
    release.send(Ok(())).unwrap();
    landed.recv_timeout(Duration::from_secs(30)).unwrap();
    rt.update(|s, _| { poll_replies(s); });
    // The card's receipt removes it immediately; let the real exit animation
    // finish before asserting the old words are no longer drawn at all.
    rt.frame(0.0);
    assert!(!rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("send-answers")), "the answered card cannot be used again");
    for _ in 0..10 { rt.frame(0.05); }
    assert!(!words(&rt, "Which database?"));
    let answers = engine.answers.lock().unwrap();
    assert_eq!(answers.len(), 2);
    assert_eq!(answers[0], answers[1], "retry keeps the choice");
}
