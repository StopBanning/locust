//! The real SideChat pane, exercising its scoped engine boundary without a real run.
use super::*;
use locust_core::{approval_rules::RuleEffect, engine_api::EngineApi};
use rune::{Env, Runtime};
use std::sync::{Mutex, mpsc};
use std::time::Duration;

#[derive(Default)]
struct Recording {
    asks: Mutex<Vec<(Send, Origin)>>,
    stops: Mutex<Vec<String>>,
    decisions: Mutex<Vec<(String, Decision)>>,
    refuse: bool,
    unreachable: bool,
    hold: Option<HeldAsk>,
    stopped: Option<mpsc::Sender<String>>,
    hold_stop: Option<HeldStop>,
    hold_reply: Option<HeldStop>,
    waiting_cards: Mutex<Vec<Request>>,
}

struct HeldAsk {
    entered: mpsc::Sender<()>,
    release: Mutex<mpsc::Receiver<()>>,
}

struct HeldStop {
    window: std::thread::ThreadId,
    entered: mpsc::Sender<String>,
    release: Mutex<mpsc::Receiver<Result<(), String>>>,
}
impl EngineApi for Recording {
    fn presentation_snapshot(&self) -> Option<std::sync::Arc<locust_core::engine_api::PresentationReads>> {
        Some(locust_core::engine_api::PresentationReads::from_local(self))
    }
    fn send(&self, send: Send, origin: Origin) -> Result<locust_core::engine::Started, String> {
        self.asks.lock().unwrap().push((send, origin));
        if let Some(hold) = self.hold.as_ref() {
            hold.entered.send(()).unwrap();
            hold.release.lock().unwrap().recv_timeout(Duration::from_secs(5)).expect("test did not release side Ask");
        }
        assert!(!self.unreachable, "the ask endpoint did not answer");
        if self.refuse {
            return Err("That copy is unavailable.".into());
        }
        Ok(locust_core::engine::Started { conversation_id: "answer".into(), mode: "ask".into(), turn: None })
    }
    fn stop(&self, id: &str) -> Result<String, String> {
        if let Some(hold) = &self.hold_stop {
            assert_ne!(std::thread::current().id(), hold.window, "Stop must not wait on the window thread");
            self.stops.lock().unwrap().push(id.to_owned());
            hold.entered.send(id.to_owned()).unwrap();
            return hold.release.lock().unwrap().recv_timeout(Duration::from_secs(30))
                .expect("release Stop fixture").map(|()| id.to_owned());
        }
        self.stops.lock().unwrap().push(id.to_owned());
        if let Some(stopped) = &self.stopped { let _ = stopped.send(id.to_owned()); }
        Ok(id.to_owned())
    }
    fn decide(&self, id: &str, decision: Decision, _: Option<String>) -> Result<(), String> {
        self.decisions.lock().unwrap().push((id.to_owned(), decision));
        if let Some(held) = &self.hold_reply {
            assert_ne!(std::thread::current().id(), held.window, "reply must not run on the window");
            held.entered.send(id.to_owned()).unwrap();
            return held.release.lock().unwrap().recv_timeout(Duration::from_secs(30)).expect("release reply");
        }
        Ok(())
    }
    fn owns(&self, _: &str) -> bool { true }
    fn running(&self) -> Vec<String> { Vec::new() }
    fn waiting(&self) -> Vec<Request> { self.waiting_cards.lock().unwrap().clone() }
    fn answer(&self, _: &str, _: Vec<(String, Vec<String>)>) -> Result<(), String> { unreachable!() }
    fn save_rule_and_decide(&self, _: &Request, _: RuleEffect) -> Result<(), String> {
        panic!("side chat does not offer to save a rule")
    }
    fn carry(&self, _: &str, _: &str, _: Option<&str>) -> Result<(String, Option<String>, String), String> { unreachable!() }
    fn shut_down(&self) {}
    fn wait_for_shutdown(&self) {}
    fn room_notices(&self) -> Vec<locust_core::room_tasks::RoomNotice> { Vec::new() }
}

fn window(side: SideChatState, engine: Arc<Recording>) -> Runtime<State> {
    let mut s = State::default();
    s.browser.initialized = true;
    s.side_chat = Some(side);
    s.side_question_engine = Some(engine);
    let mut rt = Runtime::new(s, |s, _| {
        row().w_full().h_full().children(panel(s, &Palette::new(true)))
    }, (1100.0, 720.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.3);
    rt
}

fn hit(rt: &Runtime<State>, key: &str) -> (f32, f32) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    let found = rt.element_at(x, y).unwrap();
    assert!(found.path().split('/').any(|part| part == key), "{key} is under {:?}", found.path());
    (x, y)
}

fn queue(rt: &mut Runtime<State>, (x, y): (f32, f32)) {
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let xy = hit(rt, key);
    queue(rt, xy);
    rt.frame(0.3);
}

fn item(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|elem| !elem.exiting && elem.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn stop_landing(rt: &Runtime<State>) -> mpsc::Receiver<()> {
    let (wake, landed) = mpsc::channel();
    rt.state.sending.set_waker(Arc::new(move || { let _ = wake.send(()); }));
    landed
}

fn reply_landing(rt: &Runtime<State>) -> mpsc::Receiver<()> { stop_landing(rt) }
fn hear_reply(rt: &mut Runtime<State>, landed: mpsc::Receiver<()>) {
    landed.recv_timeout(Duration::from_secs(30)).expect("reply wakes the window");
    rt.update(|s, _| { poll_replies(s); });
    rt.frame(0.0);
}

fn ask_landing(rt: &Runtime<State>) -> mpsc::Receiver<()> {
    let (notify, landed) = mpsc::channel();
    rt.state.side_chat.as_ref().unwrap().ask_job.set_waker(Arc::new(move || { let _ = notify.send(()); }));
    landed
}

fn hear(rt: &mut Runtime<State>, landed: mpsc::Receiver<()>) {
    landed.recv_timeout(Duration::from_secs(5)).expect("side Ask did not wake the window");
    rt.update(|s, _| { assert!(poll(s), "the side Ask answer did not land in poll"); });
    rt.frame(0.3);
}

fn near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 0.08, "{actual} != {expected}");
}

// Code/CSS-only: SideChat.tsx:89–98,133–170; shell.css:20896–20930,21103–21190.
#[test]
fn the_drawn_side_chat_uses_electrons_head_foot_and_button_geometry() {
    let mut side = tests::sample_side("completed", Vec::new());
    side.turns.clear();
    let rt = window(side, Arc::new(Recording::default()));
    assert!(item(&rt, "side-chat-empty").text.as_deref().unwrap().contains("while you ask.Nothing asked here"));
    let pane = item(&rt, "side-chat-panel");
    assert_eq!(pane.label.as_deref(), Some("Ask on the side"));
    near(pane.rect[2], 484.0); // 44vw at 1100, within --lc-viewer-width's 420px–520px clamp.
    let head = item(&rt, "side-chat-head");
    near(head.rect[3], 8.0 + 13.5 * 1.55 + 1.0 + 11.5 * 1.55 + 8.0 + 1.0);
    let close = item(&rt, "side-chat-close");
    assert_eq!(close.label.as_deref(), Some("Close"));
    near(item(&rt, "side-chat-close-seat").rect[2], 19.0); // shell.css:21267–21271, preserved visual seat.
    let form = item(&rt, "side-chat-form");
    let input = item(&rt, "side-chat-input");
    let ask = item(&rt, "side-chat-send");
    assert_eq!(input.label.as_deref(), Some("Ask about this conversation"));
    near(input.rect[1] - form.rect[1], 9.0);
    near(input.rect[3], 59.2);
    near(ask.rect[2], 30.0);
    near(ask.rect[3], 30.0);
    near(ask.rect[0] - input.rect[0] - input.rect[2], 6.0);
    near(ask.rect[1] + ask.rect[3], input.rect[1] + input.rect[3]);
    // CSS opacity applies once to the arrow and border as a whole. Rune's inspector
    // opacity is for hit testing; the composited layer records the drawn opacity.
    assert!(rt.instances.iter().any(|instance| instance.params[1] == rune::render::KIND_LAYER
        && (instance.fill[3] - 0.45).abs() < 0.001));
}

// Code-only: SideChat.tsx:75–86,133–138,168–170; App.tsx:11320–11330.
#[test]
fn ask_sends_the_trimmed_question_once_against_the_side_answer() {
    let engine = Arc::new(Recording::default());
    let mut side = tests::sample_side("completed", Vec::new());
    side.draft = TextEdit::new("  What else?  ");
    let mut rt = window(side, engine.clone());
    let landed = ask_landing(&rt);
    let xy = hit(&rt, "side-chat-send");
    queue(&mut rt, xy);
    queue(&mut rt, xy);
    rt.frame(0.3);
    hear(&mut rt, landed);
    let requests = engine.asks.lock().unwrap();
    assert_eq!(requests.len(), 1);
    let (send, origin) = &requests[0];
    assert_eq!(send.prompt, "What else?");
    assert!(send.conversation.is_none());
    assert_eq!(origin.mode, Some(Mode::Ask));
    assert_eq!(origin.started_by, Some(json!({"kind":"side","of":"mission_side","question":2})));
    let side = rt.state.side_chat.as_ref().unwrap();
    assert_eq!(side.turns.last().unwrap().mission_id, "answer");
    assert!(side.draft.text.is_empty());
}

// Code-only: the rendered Ask must recheck the changed busy state and the visible alert must retain the draft.
#[test]
fn an_old_ask_button_cannot_send_after_the_run_starts_and_refusal_keeps_the_draft() {
    let engine = Arc::new(Recording { refuse: true, ..Default::default() });
    let mut side = tests::sample_side("completed", Vec::new());
    side.draft = TextEdit::new("What else?");
    let mut rt = window(side, engine.clone());
    let xy = hit(&rt, "side-chat-send");
    rt.update(|s, _| s.side_chat.as_mut().unwrap().turns[0].phase = "running".into());
    queue(&mut rt, xy);
    rt.frame(0.3);
    assert!(engine.asks.lock().unwrap().is_empty());

    rt.update(|s, _| s.side_chat.as_mut().unwrap().turns[0].phase = "completed".into());
    rt.frame(0.3);
    rt.frame(0.3);
    let landed = ask_landing(&rt);
    let xy = hit(&rt, "side-chat-send");
    queue(&mut rt, xy);
    queue(&mut rt, xy);
    rt.frame(0.3);
    hear(&mut rt, landed);
    assert_eq!(engine.asks.lock().unwrap().len(), 1, "a second press from the refused form does not send it again");
    assert_eq!(rt.state.side_chat.as_ref().unwrap().draft.text, "What else?");
    assert!(rt.elements().iter().any(|e| e.role == "alert" && e.text.as_deref() == Some("That copy is unavailable.")));
}

// Code-only: the active Stop button in SideChat.tsx:156–166 and the cancelling disabled state.
#[test]
fn stop_stops_the_answer_once_and_an_old_stop_cannot_stop_its_replacement() {
    let engine = Arc::new(Recording::default());
    let mut rt = window(tests::sample_side("running", Vec::new()), engine.clone());
    let stop = item(&rt, "side-chat-stop");
    assert_eq!(stop.label.as_deref(), Some("Stop this answer"));
    near(stop.rect[2], 30.0);
    near(item(&rt, "side-chat-stop-square").rect[2], 10.0);
    let xy = hit(&rt, "side-chat-stop");
    rt.update(|s, _| s.side_chat.as_mut().unwrap().turns[0].mission_id = "replacement".into());
    queue(&mut rt, xy);
    rt.frame(0.3);
    assert!(engine.stops.lock().unwrap().is_empty());

    let landed = stop_landing(&rt);
    let xy = hit(&rt, "side-chat-stop");
    queue(&mut rt, xy);
    queue(&mut rt, xy);
    rt.frame(0.3);
    landed.recv_timeout(Duration::from_secs(30)).expect("Stop reply");
    assert_eq!(*engine.stops.lock().unwrap(), ["replacement"]);
    assert_eq!(rt.state.side_chat.as_ref().unwrap().turns[0].phase, "cancelling");
}

// Code-only: SideChat.tsx:96–98 and App.tsx:11337–11344 close the live copy, not the main conversation.
#[test]
fn close_stops_the_running_side_copy_and_unmounts_the_pane() {
    let engine = Arc::new(Recording::default());
    let mut rt = window(tests::sample_side("running", Vec::new()), engine.clone());
    let landed = stop_landing(&rt);
    press(&mut rt, "side-chat-close");
    assert!(rt.state.side_chat.is_none());
    landed.recv_timeout(Duration::from_secs(30)).expect("Close Stop reply");
    assert_eq!(*engine.stops.lock().unwrap(), ["mission_side"]);
}

// Code-only rendered press coverage for Thread.tsx:1918–1936 and App.tsx:11332–11335.
#[test]
fn allow_once_decides_the_side_card_and_cannot_repeat_before_a_frame() {
    let engine = Arc::new(Recording::default());
    let mut rt = window(tests::sample_side("running", vec![tests::card_for("mission_side")]), engine.clone());
    let xy = hit(&rt, "side-approve-ap_mission_side");
    let landed = reply_landing(&rt);
    queue(&mut rt, xy);
    queue(&mut rt, xy);
    rt.frame(0.3);
    hear_reply(&mut rt, landed);
    let decisions = engine.decisions.lock().unwrap();
    assert_eq!(decisions.len(), 1);
    assert_eq!(decisions[0].0, "ap_mission_side");
    assert!(matches!(decisions[0].1, Decision::ApproveOnce));
    assert!(rt.state.side_chat.as_ref().unwrap().approvals.is_empty());
}

#[test]
fn deny_checks_a_queued_press_again_after_the_answer_finishes() {
    let engine = Arc::new(Recording::default());
    let side = || tests::sample_side("running", vec![tests::card_for("mission_side")]);
    let mut rt = window(side(), engine.clone());
    let xy = hit(&rt, "side-deny-ap_mission_side");
    rt.update(|s, _| s.side_chat.as_mut().unwrap().turns[0].phase = "completed".into());
    queue(&mut rt, xy);
    rt.frame(0.3);
    assert!(engine.decisions.lock().unwrap().is_empty());

    let mut rt = window(side(), engine.clone());
    let landed = reply_landing(&rt);
    press(&mut rt, "side-deny-ap_mission_side");
    hear_reply(&mut rt, landed);
    let decisions = engine.decisions.lock().unwrap();
    assert_eq!(decisions.len(), 1);
    assert_eq!(decisions[0].0, "ap_mission_side");
    assert!(matches!(decisions[0].1, Decision::Deny));
}

#[test]
fn allow_once_pressed_after_the_side_run_started_cancelling_decides_nothing() {
    // A run being stopped takes no more answers: an Allow drawn before the stop began may not reach the engine
    // (my break that dropped the `cancelling` check got past every other test, 1 Dec).
    let engine = Arc::new(Recording::default());
    let mut rt = window(tests::sample_side("running", vec![tests::card_for("mission_side")]), engine.clone());
    let xy = hit(&rt, "side-approve-ap_mission_side");
    rt.update(|s, _| s.side_chat.as_mut().unwrap().turns[0].phase = "cancelling".into());
    queue(&mut rt, xy);
    rt.frame(0.3);
    assert!(engine.decisions.lock().unwrap().is_empty(), "Allow reached a run that was being stopped");
}

// Code-only: App.tsx:8840–8844 takes the conversation's recorded route, even after the teammate changes picks.
#[test]
fn the_side_question_copies_the_recorded_route_and_names_its_model() {
    let mut s = State::default();
    let mut teammate = tests::sample_side("completed", Vec::new()).teammate;
    teammate.runtime = Some("cursor".into());
    teammate.model = Some("auto".into());
    s.ledger = Some(LedgerPane {
        header: teammate,
        conversation: Conversation { conversation_id: Some("root".into()), turns: Vec::new() },
        items: Vec::new(),
        dir: Default::default(),
        worker: None,
        snapshot: ledger::Snapshot {
            tip: "the-displayed-turn".into(),
            turn_metas: vec![ledger::Metadata {
                mission_id: "the-displayed-turn".into(),
                runtime: "claude".into(),
                model: "claude-opus-4-6".into(),
                ..Default::default()
            }],
            ..Default::default()
        },
        cold_tip: None,
        due: 0.0,
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    });
    assert!(can_open_for_state(&s));
    open_from_state(&mut s);
    let side = s.side_chat.as_ref().unwrap();
    assert_eq!((&*side.of, &*side.runtime, &*side.model), ("the-displayed-turn", "claude", "Opus 4.6"));
    assert_eq!(side.raw_model.as_deref(), Some("claude-opus-4-6"));
}


// Code-only: SideChat.tsx holds draft state in the mounted panel, not in the conversation ID.
#[test]
fn stale_ask_cannot_send_from_a_newly_mounted_panel_for_the_same_source() {
    let engine = Arc::new(Recording::default());
    let mut side = tests::sample_side("completed", Vec::new());
    side.draft = TextEdit::new("The first draft");
    let mut rt = window(side, engine.clone());
    let xy = hit(&rt, "side-chat-send");

    rt.update(|s, _| {
        close(s);
        let mut replacement = tests::sample_side("completed", Vec::new());
        replacement.draft = TextEdit::new("The reopened draft");
        s.side_chat = Some(replacement);
    });
    queue(&mut rt, xy);
    rt.frame(0.3);
    assert!(engine.asks.lock().unwrap().is_empty());
    assert_eq!(rt.state.side_chat.as_ref().unwrap().draft.text, "The reopened draft");

    let landed = ask_landing(&rt);
    press(&mut rt, "side-chat-send");
    hear(&mut rt, landed);
    assert_eq!(engine.asks.lock().unwrap()[0].0.prompt, "The reopened draft");
}


// Code-only: main.rs:3228–3236 gives the thread its 380-point minimum. The compact overlay in
// shell.css:9835–9842 belongs in that protected mount. Until then the action must stay inside the split.
#[test]
fn the_compact_inline_fallback_keeps_ask_inside_a_narrow_workroom() {
    let mut s = State::default();
    s.layout_compact.set(true);
    s.side_chat = Some(tests::sample_side("completed", Vec::new()));
    let mut rt = Runtime::new(s, |s, _| {
        row().w_full().h_full().child(col().grow(1.0).min_w(380.0))
            .children(panel(s, &Palette::new(true)))
    }, (700.0, 720.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.3);
    let pane = item(&rt, "side-chat-panel").rect;
    let ask = item(&rt, "side-chat-send").rect;
    assert!(pane[0] >= 380.0 && pane[0] + pane[2] <= 700.1);
    assert!(ask[0] >= pane[0] && ask[0] + ask[2] + 12.0 <= 700.1);
}

// case: SideChat.tsx:109–130 and Thread.tsx:323–339,1845–1870 use ordinary reply markup in all visible turns.
#[test]
fn the_side_thread_renders_markdown_from_both_questions() {
    let mut side = tests::sample_side("completed", Vec::new());
    side.turns[0].items.push(ledger::Item::Assistant { item_id: "first".into(), text: "**The first reason.**".into(), r#final: true });
    side.turns.push(SideTurn {
        mission_id: "second".into(), prompt: "Anything else?".into(),
        items: vec![
            ledger::Item::Assistant { item_id: "second".into(), text: "Read [the notes](https://example.com/notes).".into(), r#final: true },
        ],
        phase: "completed".into(), error: None, read_ledger: false, last_at: None,
    });
    let rt = window(side, Arc::new(Recording::default()));
    let words = rt.elements().into_iter().filter_map(|e| e.text).collect::<Vec<_>>();
    assert!(words.iter().any(|w| w == "The first reason."), "{words:?}");
    assert!(words.iter().any(|w| w.contains("the notes") && !w.contains("https://example.com/notes")), "{words:?}");
}

// case: a-side-question-can-be-approved-and-stopped.test.tsx; SideChat.tsx:127 and Thread.tsx:1950 use CancellationCard.
#[test]
fn the_latest_stopped_side_turn_draws_the_shared_cancellation_receipt() {
    let mut side = tests::sample_side("cancelled", Vec::new());
    side.turns[0].items.push(ledger::Item::Note { level: String::new(), text: "Stopped".into() });
    let rt = window(side, Arc::new(Recording::default()));
    assert_eq!(item(&rt, "stopped-title").text.as_deref(), Some("This run was stopped"));
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(locust_core::cancellation::BEFORE_ANY_TOOL)));
}

// case: SideChat.tsx:119–120 and Thread.tsx:1974,2052–2059 put a terminal failure in its named card.
#[test]
fn the_side_thread_names_a_failure_and_does_not_repeat_a_diagnostic() {
    let mut side = tests::sample_side("failed", Vec::new());
    let error = "The provider closed the copied session.";
    side.turns[0].error = Some(error.into());
    let mut rt = window(side, Arc::new(Recording::default()));
    let words = || rt.elements().into_iter().filter_map(|e| e.text).collect::<Vec<_>>();
    let said = words();
    assert!(said.contains(&"The run could not continue".into()) && said.contains(&error.into()), "{said:?}");
    rt.update(|s, _| s.side_chat.as_mut().unwrap().turns[0].items.push(ledger::Item::Note { level: "error".into(), text: error.into() }));
    rt.frame(0.3);
    assert!(rt.find("side-chat-failed").is_none(), "the error was already said in the thread");
    assert_eq!(rt.elements().iter().filter(|e| !e.exiting && e.text.as_deref() == Some(error)).count(), 1);
}

// case: SideChat.tsx:75–86,168 holds one pending Ask, and App.tsx:11318–11325 waits for the copied conversation.
#[test]
fn asking_waits_off_frame_and_the_pending_button_stays_disabled_until_poll() {
    let (entered_tx, entered) = mpsc::channel();
    let (release, release_rx) = mpsc::channel();
    let engine = Arc::new(Recording { hold: Some(HeldAsk { entered: entered_tx, release: Mutex::new(release_rx) }), ..Default::default() });
    let mut side = tests::sample_side("completed", Vec::new());
    side.draft = TextEdit::new("One pending question");
    let mut rt = window(side, engine.clone());
    let landed = ask_landing(&rt);
    press(&mut rt, "side-chat-send");
    entered.recv_timeout(Duration::from_secs(5)).expect("Ask never reached the host");
    let side = rt.state.side_chat.as_ref().unwrap();
    assert!(side.asking, "a first frame must still see the pending Ask");
    assert_eq!(side.draft.text, "One pending question");
    assert!(!item(&rt, "side-chat-send").focusable, "pending Ask still takes focus");
    let (x, y) = rt.find("side-chat-send").unwrap();
    queue(&mut rt, (x, y));
    rt.frame(0.0);
    assert_eq!(engine.asks.lock().unwrap().len(), 1);
    release.send(()).unwrap();
    hear(&mut rt, landed);
    let side = rt.state.side_chat.as_ref().unwrap();
    assert!(!side.asking);
    assert_eq!(side.turns.last().unwrap().prompt, "One pending question");
    assert!(side.draft.text.is_empty());
}

#[test]
fn c402_admitted_side_ask_keeps_the_next_edit() {
    let (entered_tx, entered) = mpsc::channel();
    let (release, release_rx) = mpsc::channel();
    let engine = Arc::new(Recording { hold: Some(HeldAsk { entered: entered_tx, release: Mutex::new(release_rx) }), ..Default::default() });
    let mut side = tests::sample_side("completed", Vec::new());
    side.draft = TextEdit::new("First question");
    let mut rt = window(side, engine.clone());
    let landed = ask_landing(&rt);
    press(&mut rt, "side-chat-send");
    entered.recv_timeout(Duration::from_secs(5)).expect("first Ask never reached the host");
    press(&mut rt, "side-chat-input");
    rt.key(Key::End.into());
    rt.paste(" and another thought");
    rt.frame(0.016);
    let next = rt.state.side_chat.as_ref().unwrap().draft.text.clone();
    assert_eq!(next, "First question and another thought");
    release.send(()).unwrap();
    hear(&mut rt, landed);
    let side = rt.state.side_chat.as_ref().unwrap();
    assert_eq!(side.turns.last().unwrap().prompt, "First question");
    assert_eq!(engine.asks.lock().unwrap().len(), 1);
    assert_eq!(side.draft.text, next, "the receipt cannot clear a later edit");
}

// case: App.tsx:11317 and :11322 distinguish a missing bridge and a request that did not return.
#[test]
fn the_side_ask_says_which_unavailable_boundary_kept_the_draft() {
    let side = || {
        let mut side = tests::sample_side("completed", Vec::new());
        side.draft = TextEdit::new("Keep this question");
        side
    };
    let mut rt = window(side(), Arc::new(Recording::default()));
    rt.state.side_question_engine = None;
    press(&mut rt, "side-chat-send");
    let says = |rt: &Runtime<State>, words| rt.elements().iter().any(|e| e.role == "alert" && e.text.as_deref() == Some(words));
    assert!(says(&rt, "Locust is not ready yet. Nothing was asked."));
    assert_eq!(rt.state.side_chat.as_ref().unwrap().draft.text, "Keep this question");

    let mut rt = window(side(), Arc::new(Recording { unreachable: true, ..Default::default() }));
    let landed = ask_landing(&rt);
    press(&mut rt, "side-chat-send");
    hear(&mut rt, landed);
    assert!(says(&rt, "The question could not be asked. The conversation is unchanged, and nothing was sent."));
    assert_eq!(rt.state.side_chat.as_ref().unwrap().draft.text, "Keep this question");
}

// case: SideChat.tsx:96 and App.tsx:11332–11338 do not leave an unattended answer when a panel closes.
#[test]
fn closing_while_ask_waits_stops_the_late_copy_without_remounting() {
    let (entered_tx, entered) = mpsc::channel();
    let (release, release_rx) = mpsc::channel();
    let (stopped, stopped_rx) = mpsc::channel();
    let engine = Arc::new(Recording { hold: Some(HeldAsk { entered: entered_tx, release: Mutex::new(release_rx) }), stopped: Some(stopped), ..Default::default() });
    let mut side = tests::sample_side("completed", Vec::new());
    side.draft = TextEdit::new("No reader after closing");
    let mut rt = window(side, engine);
    press(&mut rt, "side-chat-send");
    entered.recv_timeout(Duration::from_secs(5)).unwrap();
    press(&mut rt, "side-chat-close");
    assert!(rt.state.side_chat.is_none());
    release.send(()).unwrap();
    assert_eq!(stopped_rx.recv_timeout(Duration::from_secs(5)).unwrap(), "answer");
    rt.update(|s, _| { let _ = poll(s); });
    rt.frame(0.0);
    assert!(rt.state.side_chat.is_none());
}

// case: Thread.tsx:1925–1938 uses keyboard-operable ApprovalCard controls, with busy decisions held.
#[test]
fn tab_reaches_side_approval_and_return_decides_only_its_own_card() {
    let engine = Arc::new(Recording::default());
    let mut rt = window(tests::sample_side("running", vec![tests::card_for("mission_side")]), engine.clone());
    let id = "side-approve-ap_mission_side";
    assert!(item(&rt, id).focusable, "Allow must take keyboard focus");
    assert!(item(&rt, "side-deny-ap_mission_side").focusable, "Deny must take keyboard focus");
    for _ in 0..8 {
        if item(&rt, id).focused { break; }
        rt.key(Key::Tab.into());
        rt.frame(0.0);
    }
    assert!(item(&rt, id).focused, "Tab did not reach Allow");
    let landed = reply_landing(&rt);
    rt.key(Key::Enter.into());
    rt.frame(0.0);
    hear_reply(&mut rt, landed);
    assert_eq!(*engine.decisions.lock().unwrap(), [("ap_mission_side".into(), Decision::ApproveOnce)]);
    assert!(rt.state.side_chat.as_ref().unwrap().approvals.is_empty());
}

// Native rule (as sidebar.rs enter_on_conversation_button): only a fresh Enter answers a permission request. A held
// Enter's auto-repeats (the key still down from the send that raised the card) must not allow a tool; my break that
// dropped the `key_repeat` check got past every other test (8 Dec).
#[test]
fn a_held_enters_repeat_on_allow_decides_nothing_and_a_fresh_enter_decides_once() {
    let engine = Arc::new(Recording::default());
    let mut rt = window(tests::sample_side("running", vec![tests::card_for("mission_side")]), engine.clone());
    let id = "side-approve-ap_mission_side";
    for _ in 0..8 {
        if item(&rt, id).focused { break; }
        rt.key(Key::Tab.into());
        rt.frame(0.0);
    }
    assert!(item(&rt, id).focused, "Tab did not reach Allow");
    rt.repeat_key(rune::KeyEvent { key: Key::Enter, mods: Default::default() });
    rt.frame(0.0);
    assert!(engine.decisions.lock().unwrap().is_empty(), "a held Enter's repeat allowed the tool");
    assert_eq!(rt.state.side_chat.as_ref().unwrap().approvals.len(), 1, "the card must stay up");
    let landed = reply_landing(&rt);
    rt.key(Key::Enter.into());
    rt.frame(0.0);
    hear_reply(&mut rt, landed);
    assert_eq!(*engine.decisions.lock().unwrap(), [("ap_mission_side".into(), Decision::ApproveOnce)]);
}

// case: SideChat.tsx:96–98 supplies Close; Job 103’s below-24pt use exception grows its target, not its glyph.
#[test]
fn close_picks_up_a_press_outside_the_original_nineteen_point_seat() {
    let engine = Arc::new(Recording::default());
    let mut rt = window(tests::sample_side("running", Vec::new()), engine.clone());
    let close = item(&rt, "side-chat-close");
    near(close.rect[2], 24.0);
    near(close.rect[3], 24.0);
    let seat = item(&rt, "side-chat-close-seat");
    assert!(close.rect[0] + 1.0 < seat.rect[0]);
    let landed = stop_landing(&rt);
    queue(&mut rt, (close.rect[0] + 1.0, close.rect[1] + close.rect[3] / 2.0));
    rt.frame(0.0);
    assert!(rt.state.side_chat.is_none());
    landed.recv_timeout(Duration::from_secs(30)).expect("Close Stop reply");
    assert_eq!(*engine.stops.lock().unwrap(), ["mission_side"]);
}

// SideChat.tsx:75–86,133–170 — the refusal is beside the same textarea.
#[test]
fn a_side_ask_refusal_and_its_retry_keep_the_mounted_draft_and_caret() {
    let mut rt = window(tests::sample_side("completed", Vec::new()), Arc::new(Recording::default()));
    rt.state.side_question_engine = None;
    press(&mut rt, "side-chat-input");
    rt.paste("ab");
    rt.frame(0.016);
    rt.key(Key::Left.into());
    rt.frame(0.016);
    let before = item(&rt, "side-chat-input").path;
    let check = |rt: &Runtime<State>, words: &str, caret: usize| {
        let input = item(rt, "side-chat-input");
        assert_eq!(input.path, before, "the refusal must not replace the textarea's mounted identity");
        assert!(input.focused, "the retained draft still has the keyboard");
        let draft = &rt.state.side_chat.as_ref().unwrap().draft;
        assert_eq!((draft.text.as_str(), draft.focus), (words, caret));
    };
    check(&rt, "ab", 1);
    rt.key(Key::Enter.into());
    rt.frame(0.016);
    assert!(rt.elements().iter().any(|e| !e.exiting && e.role == "alert" && e.text.as_deref() == Some(SIDE_NOT_READY)));
    check(&rt, "ab", 1);
    rt.paste("!");
    rt.frame(0.016);
    check(&rt, "a!b", 2);
    // A real retry clears the first refusal before querying the fake host.
    let fake = Arc::new(Recording { refuse: true, ..Default::default() });
    rt.state.side_question_engine = Some(fake.clone());
    let landed = ask_landing(&rt);
    rt.key(Key::Enter.into());
    rt.frame(0.016);
    assert!(rt.state.side_chat.as_ref().unwrap().asking);
    assert!(rt.elements().iter().all(|e| e.exiting || e.role != "alert"));
    check(&rt, "a!b", 2);
    landed.recv_timeout(Duration::from_secs(30)).expect("side Ask did not wake the window");
    rt.update(|s, _| { assert!(poll(s)); });
    rt.frame(0.016);
    assert!(rt.elements().iter().any(|e| !e.exiting && e.role == "alert" && e.text.as_deref() == Some("That copy is unavailable.")));
    check(&rt, "a!b", 2);
    assert_eq!(fake.asks.lock().unwrap().len(), 1);
}

// App.tsx:6367–6374 and SideChat.tsx:156–166: the actual Stop control
// becomes disabled before the engine answers; the editor remains usable.
#[test]
fn job210_side_stop_does_not_hold_the_window_and_a_refusal_reopens_the_button() {
    let (entered, began) = mpsc::channel();
    let (release, held) = mpsc::channel();
    let engine = Arc::new(Recording { hold_stop: Some(HeldStop {
        window: std::thread::current().id(), entered, release: Mutex::new(held),
    }), ..Default::default() });
    let mut rt = window(tests::sample_side("running", Vec::new()), engine.clone());
    let landed = stop_landing(&rt);
    press(&mut rt, "side-chat-stop");
    assert_eq!(began.recv_timeout(Duration::from_secs(30)).unwrap(), "mission_side");
    assert!(!item(&rt, "side-chat-stop").focusable, "the real Stop button is unavailable while cancelling");
    let disabled = rt.accessibility_tree().nodes.into_iter().find(|(_, n)| n.author_id() == Some("side-chat-stop")).unwrap().1.is_disabled();
    assert!(disabled);
    press(&mut rt, "side-chat-input");
    rt.key(Key::Text("Keep this question".into()).into());
    rt.frame(0.0);
    assert_eq!(item(&rt, "side-chat-input").text.as_deref(), Some("Keep this question"));
    let xy = rt.find("side-chat-stop").unwrap();
    queue(&mut rt, xy);
    rt.frame(0.0);
    assert_eq!(*engine.stops.lock().unwrap(), ["mission_side"]);
    release.send(Err("The stop was refused.".into())).unwrap();
    landed.recv_timeout(Duration::from_secs(30)).expect("the worker wakes the window when the reply lands");
    rt.update(|s, _| { assert!(poll(s)); });
    rt.frame(0.3);
    assert!(item(&rt, "side-chat-stop").focusable, "a refusal restores Stop for this live answer");
    assert!(rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some("The stop was refused.")));
    assert_eq!(item(&rt, "side-chat-input").text.as_deref(), Some("Keep this question"));
}

// App.tsx:11337–11344: Close sends Stop to its live answers and unmounts,
// never awaiting their replies. A new panel is not their old reply's owner.
#[test]
fn job210_side_close_unmounts_while_stop_is_held_and_drops_the_old_refusal() {
    let (entered, began) = mpsc::channel();
    let (release, held) = mpsc::channel();
    let engine = Arc::new(Recording { hold_stop: Some(HeldStop {
        window: std::thread::current().id(), entered, release: Mutex::new(held),
    }), ..Default::default() });
    let mut side = tests::sample_side("running", Vec::new());
    side.turns.insert(0, SideTurn {
        mission_id: "finished-answer".into(), phase: "completed".into(),
        prompt: "Earlier question".into(), items: Vec::new(), read_ledger: false, error: None, last_at: None,
    });
    let mut rt = window(side, engine.clone());
    let landed = stop_landing(&rt);
    press(&mut rt, "side-chat-close");
    assert!(rt.state.side_chat.is_none());
    assert!(rt.find("side-chat-panel").is_none() || rt.elements().iter().all(|e| e.exiting || e.key.as_deref() != Some("side-chat-panel")));
    assert_eq!(began.recv_timeout(Duration::from_secs(30)).unwrap(), "mission_side");
    rt.update(|s, _| s.side_chat = Some(tests::sample_side("completed", Vec::new())));
    rt.frame(0.3);
    press(&mut rt, "side-chat-input");
    rt.key(Key::Text("New panel".into()).into());
    rt.frame(0.0);
    assert_eq!(item(&rt, "side-chat-input").text.as_deref(), Some("New panel"));
    release.send(Err("Old panel Stop was refused.".into())).unwrap();
    landed.recv_timeout(Duration::from_secs(30)).expect("the old Stop reply");
    rt.update(|s, _| { let _ = poll(s); });
    rt.frame(0.3);
    assert!(rt.find("side-chat-send").is_some());
    assert_eq!(item(&rt, "side-chat-input").text.as_deref(), Some("New panel"));
    assert!(rt.elements().iter().all(|e| e.text.as_deref() != Some("Old panel Stop was refused.")));
    assert_eq!(*engine.stops.lock().unwrap(), ["mission_side"], "no ended or replacement run is stopped");
}

// App.tsx:6373's liveRunIsActive check: the answer can finish while
// Stop is waiting; a late refusal must not give it a new running phase.
#[test]
fn job210_a_side_stop_refusal_cannot_bring_back_a_finished_answer() {
    let (entered, began) = mpsc::channel();
    let (release, held) = mpsc::channel();
    let engine = Arc::new(Recording { hold_stop: Some(HeldStop {
        window: std::thread::current().id(), entered, release: Mutex::new(held),
    }), ..Default::default() });
    let mut rt = window(tests::sample_side("running", Vec::new()), engine);
    let landed = stop_landing(&rt);
    press(&mut rt, "side-chat-stop");
    assert_eq!(began.recv_timeout(Duration::from_secs(30)).unwrap(), "mission_side");
    rt.update(|s, _| s.side_chat.as_mut().unwrap().turns[0].phase = "completed".into());
    rt.frame(0.3);
    release.send(Err("Late Stop refusal".into())).unwrap();
    landed.recv_timeout(Duration::from_secs(30)).expect("the old Stop reply");
    rt.update(|s, _| { let _ = poll(s); });
    rt.frame(0.3);
    assert!(rt.find("side-chat-send").is_some());
    assert!(rt.elements().iter().all(|e| e.exiting || e.key.as_deref() != Some("side-chat-stop")));
    assert!(rt.elements().iter().all(|e| e.text.as_deref() != Some("Late Stop refusal")));
}


// App.tsx:4084–4105,11332–11335: both answers to one card are held
// while the answer is delivered; a failed delivery leaves its choices.
#[test]
fn job211_side_decisions_hold_only_the_card_and_retry_a_refusal() {
    for key in ["side-approve-ap_mission_side", "side-deny-ap_mission_side"] {
        let (entered, entering) = mpsc::channel();
        let (release, released) = mpsc::channel();
        let engine = Arc::new(Recording { hold_reply: Some(HeldStop {
            window: std::thread::current().id(), entered, release: Mutex::new(released)
        }), ..Default::default() });
        let mut rt = window(tests::sample_side("running", vec![tests::card_for("mission_side")]), engine.clone());
        let landed = reply_landing(&rt);
        press(&mut rt, key);
        assert_eq!(entering.recv_timeout(Duration::from_secs(30)).unwrap(), "ap_mission_side");
        for button in ["side-approve-ap_mission_side", "side-deny-ap_mission_side"] {
            assert!(!item(&rt, button).focusable);
            press(&mut rt, button);
        }
        assert_eq!(engine.decisions.lock().unwrap().len(), 1);
        press(&mut rt, "side-chat-input");
        rt.paste("still typing");
        rt.frame(0.0);
        assert!(item(&rt, "side-chat-input").focused, "the side textarea receives the real keyboard while the answer is held");
        assert_eq!(rt.state.side_chat.as_ref().unwrap().draft.text, "still typing");
        release.send(Err("refused".into())).unwrap();
        hear_reply(&mut rt, landed);
        assert!(item(&rt, key).focusable, "refusal leaves the real card clickable");
        let landed = reply_landing(&rt);
        press(&mut rt, key);
        entering.recv_timeout(Duration::from_secs(30)).unwrap();
        release.send(Ok(())).unwrap();
        hear_reply(&mut rt, landed);
        assert!(rt.find(key).is_none());
        assert_eq!(engine.decisions.lock().unwrap().len(), 2);
        // The previous presentation may still contain the delivered card.
        // It cannot reappear until a known presentation has omitted it.
        *engine.waiting_cards.lock().unwrap() = vec![tests::card_for("mission_side")];
        rt.update(|s, _| { poll(s); });
        rt.frame(0.0);
        assert!(rt.find(key).is_none(), "a stale waiting snapshot cannot remount the delivered card");
        engine.waiting_cards.lock().unwrap().clear();
        rt.update(|s, _| { poll(s); });
        rt.frame(0.0);
        *engine.waiting_cards.lock().unwrap() = vec![tests::card_for("mission_side")];
        rt.update(|s, _| { poll(s); });
        rt.frame(0.0);
        assert!(rt.find(key).is_some(), "only a known absence releases suppression");
    }
}


// App.tsx:4084–4101 decidingIds belongs to the approval ID, not a pane.
#[test]
fn job211_reopened_side_card_cannot_answer_twice_during_delivery() {
    let (entered, entering) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let engine = Arc::new(Recording { hold_reply: Some(HeldStop {
        window: std::thread::current().id(), entered, release: Mutex::new(released)
    }), ..Default::default() });
    let side = || tests::sample_side("running", vec![tests::card_for("mission_side")]);
    let mut rt = window(side(), engine.clone());
    let landed = reply_landing(&rt);
    press(&mut rt, "side-approve-ap_mission_side");
    entering.recv_timeout(Duration::from_secs(30)).unwrap();
    rt.update(|s, _| { hide(s); s.side_chat = Some(side()); });
    rt.frame(0.3);
    assert!(!item(&rt, "side-deny-ap_mission_side").focusable);
    press(&mut rt, "side-deny-ap_mission_side");
    assert_eq!(engine.decisions.lock().unwrap().len(), 1);
    release.send(Ok(())).unwrap();
    hear_reply(&mut rt, landed);
    assert!(rt.find("side-approve-ap_mission_side").is_none());
    assert!(rt.find("side-deny-ap_mission_side").is_none());
}

// App.tsx:11304–11317 and SideChat.tsx:109–128 pass the side turn's own
// known items to the panel. Its read may wait without taking the input.
#[test]
fn job217_side_ledger_keeps_the_reply_and_input_while_held_and_unknown() {
    let root=std::env::temp_dir().join(format!("locust-side-reader-{}",locust_core::invariants::unique_nanos()));
    let store=crate::store::Store::new(root.join("native"),root.join("electron")).unwrap();
    let dir=store.ledger_dir().unwrap(); std::fs::create_dir_all(&dir).unwrap();
    let path=dir.join("mission_side.jsonl");
    let write=|answer:&str| {
        let rows=[
            json!({"schemaVersion":27,"recordType":"mission.created","metadata":{"missionId":"mission_side","runtime":"claude","model":"account-default","prompt":"Why?","createdAt":"2026-01-01T00:00:00Z"}}),
            json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":1,"occurredAt":"2026-01-01T00:00:01Z","type":"message.delta","payload":{"itemId":"answer","text":answer,"operation":"replace","final":true}}}),
            json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":2,"occurredAt":"2026-01-01T00:00:02Z","type":"run.completed","payload":{}}}),
        ]; std::fs::write(&path, rows.iter().map(|row|format!("{row}\n")).collect::<String>()).unwrap();
    };
    write("Previous side reply");
    let mut side=tests::sample_side("completed",Vec::new()); side.turns[0].read_ledger=true;
    let mut rt=Box::new(window(side,Arc::new(Recording::default()))); rt.state.data=Some(store.clone());
    let shows=|rt:&Runtime<State>,words:&str|rt.elements().into_iter().any(|e|!e.exiting&&e.text.as_deref().is_some_and(|text|text.contains(words)));
    rt.update(|s,_|{poll(s);}); rt.state.side_chat.as_ref().unwrap().ledger_reader.wait_for_answer(); rt.update(|s,_|{poll(s);});
    for _ in 0..5 {rt.frame(0.05);}
    assert!(shows(&rt,"Previous side reply"));
    let (entered,wait)=mpsc::channel(); let (release,held)=mpsc::channel(); let (wake,woken)=mpsc::channel();
    let window=std::thread::current().id();
    let reader=&mut rt.state.side_chat.as_mut().unwrap().ledger_reader;
    reader.gate=Some(Box::new(move ||{assert_ne!(std::thread::current().id(),window);entered.send(()).unwrap();held.recv_timeout(Duration::from_secs(30)).unwrap();}));
    reader.set_waker(Arc::new(move||{let _=wake.send(());}));
    write("Updated side reply"); rt.update(|s,_|{poll(s);}); wait.recv_timeout(Duration::from_secs(30)).unwrap();
    press(&mut rt,"side-chat-input");rt.paste("Another question remains typed");rt.frame(0.05);
    assert!(shows(&rt,"Previous side reply")); assert!(!shows(&rt,"Updated side reply"));
    assert!(rt.state.side_chat.as_ref().unwrap().draft.text.contains("Another question remains typed"));
    release.send(()).unwrap(); woken.recv_timeout(Duration::from_secs(30)).unwrap(); rt.update(|s,_|{poll(s);});for _ in 0..5{rt.frame(0.05);}
    assert!(shows(&rt,"Updated side reply")); assert!(rt.state.side_chat.as_ref().unwrap().draft.text.contains("Another question remains typed"));
    std::fs::remove_file(&path).unwrap();rt.update(|s,_|{poll(s);});rt.state.side_chat.as_ref().unwrap().ledger_reader.wait_for_answer();rt.update(|s,_|{poll(s);});for _ in 0..5{rt.frame(0.05);}
    assert!(shows(&rt,"Updated side reply")); assert!(woken.try_recv().is_err(),"an unknown read did not wake itself again");
    rt.state.side_chat.as_ref().unwrap().ledger_reader.wait_for_answer();
    let (entered,wait)=mpsc::channel();let(release,held)=mpsc::channel();
    rt.state.side_chat.as_mut().unwrap().ledger_reader.gate=Some(Box::new(move||{entered.send(()).unwrap();held.recv_timeout(Duration::from_secs(30)).unwrap();}));
    write("Late other profile's reply");rt.update(|s,_|{poll(s);});wait.recv_timeout(Duration::from_secs(30)).unwrap();
    let fresh=crate::store::Store::new(root.join("other-native"),root.join("other-electron")).unwrap();
    rt.update(|s,_|{s.data=Some(fresh);poll(s);});for _ in 0..5{rt.frame(0.05);}
    assert!(rt.state.side_chat.is_none());assert!(!shows(&rt,"Updated side reply"));
    release.send(()).unwrap();
    let _=std::fs::remove_dir_all(root);
}

// SideChat.tsx:115–128: the side answer's own record says when it finished or failed, and the panel follows it: a
// finished answer no longer offers Stop, and a failed one says why.
#[test]
fn a_side_answer_leaves_running_when_its_record_says_it_finished_or_failed() {
    let root=std::env::temp_dir().join(format!("locust-side-ends-{}",locust_core::invariants::unique_nanos()));
    let store=crate::store::Store::new(root.join("native"),root.join("electron")).unwrap();
    let dir=store.ledger_dir().unwrap(); std::fs::create_dir_all(&dir).unwrap();
    let path=dir.join("mission_side.jsonl");
    let write=|end:&str,payload:serde_json::Value| {
        let rows=[
            json!({"schemaVersion":27,"recordType":"mission.created","metadata":{"missionId":"mission_side","runtime":"claude","model":"account-default","prompt":"Why?","createdAt":"2026-01-01T00:00:00Z"}}),
            json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":1,"occurredAt":"2026-01-01T00:00:01Z","type":"message.delta","payload":{"itemId":"answer","text":"The side answer.","operation":"replace","final":true}}}),
            json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":2,"occurredAt":"2026-01-01T00:00:02Z","type":end,"payload":payload}}),
        ]; std::fs::write(&path, rows.iter().map(|row|format!("{row}\n")).collect::<String>()).unwrap();
    };
    let read=|rt:&mut Runtime<State>| {
        rt.update(|s,_|{poll(s);}); rt.state.side_chat.as_ref().unwrap().ledger_reader.wait_for_answer(); rt.update(|s,_|{poll(s);});
        for _ in 0..5 {rt.frame(0.05);}
    };
    let shows=|rt:&Runtime<State>,words:&str|rt.elements().into_iter().any(|e|!e.exiting&&e.text.as_deref()==Some(words));
    write("run.completed",json!({}));
    let mut side=tests::sample_side("running",Vec::new()); side.turns[0].read_ledger=true;
    let mut rt=Box::new(window(side,Arc::new(Recording::default()))); rt.state.data=Some(store.clone());
    assert!(rt.find("side-chat-stop").is_some(),"a running side answer offers Stop");
    read(&mut rt);
    assert!(shows(&rt,"The side answer."));
    assert_eq!(rt.state.side_chat.as_ref().unwrap().turns[0].phase,"completed","the record says the answer finished");
    assert!(rt.find("side-chat-stop").is_none(),"a finished side answer offers no Stop");
    let error="The provider closed the copied session.";
    write("run.failed",json!({"message":error}));
    rt.update(|s,_|s.side_chat.as_mut().unwrap().turns[0].phase="running".into());
    read(&mut rt);
    let turn=&rt.state.side_chat.as_ref().unwrap().turns[0];
    assert_eq!((turn.phase.as_str(),turn.error.as_deref()),("failed",Some(error)),"the record says the answer failed, and why");
    assert!(rt.elements().iter().any(|e|!e.exiting&&e.text.as_deref().is_some_and(|text|text.contains(error))),"the failure is said in the side thread");
    assert!(rt.find("side-chat-stop").is_none());
    let _=std::fs::remove_dir_all(root);
}
