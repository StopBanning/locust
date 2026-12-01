//! The real SideChat pane, exercising its scoped engine boundary without a real run.
use super::*;
use locust_core::{approval_rules::RuleEffect, engine_api::EngineApi};
use rune::{Env, Runtime};
use std::sync::Mutex;

#[derive(Default)]
struct Recording {
    asks: Mutex<Vec<(Send, Origin)>>,
    stops: Mutex<Vec<String>>,
    decisions: Mutex<Vec<(String, Decision)>>,
    refuse: bool,
}

impl EngineApi for Recording {
    fn send(&self, send: Send, origin: Origin) -> Result<locust_core::engine::Started, String> {
        self.asks.lock().unwrap().push((send, origin));
        if self.refuse {
            return Err("That copy is unavailable.".into());
        }
        Ok(locust_core::engine::Started { conversation_id: "answer".into(), mode: "ask".into() })
    }
    fn stop(&self, id: &str) -> Result<String, String> {
        self.stops.lock().unwrap().push(id.to_owned());
        Ok(id.to_owned())
    }
    fn decide(&self, id: &str, decision: Decision, _: Option<String>) -> Result<(), String> {
        self.decisions.lock().unwrap().push((id.to_owned(), decision));
        Ok(())
    }
    fn owns(&self, _: &str) -> bool { true }
    fn running(&self) -> Vec<String> { Vec::new() }
    fn waiting(&self) -> Vec<Request> { Vec::new() }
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
    near(close.rect[2], 19.0);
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
    let xy = hit(&rt, "side-chat-send");
    queue(&mut rt, xy);
    queue(&mut rt, xy);
    rt.frame(0.3);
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
    let xy = hit(&rt, "side-chat-send");
    queue(&mut rt, xy);
    queue(&mut rt, xy);
    rt.frame(0.3);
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

    let xy = hit(&rt, "side-chat-stop");
    queue(&mut rt, xy);
    queue(&mut rt, xy);
    rt.frame(0.3);
    assert_eq!(*engine.stops.lock().unwrap(), ["replacement"]);
    assert_eq!(rt.state.side_chat.as_ref().unwrap().turns[0].phase, "cancelling");
}

// Code-only: SideChat.tsx:96–98 and App.tsx:11337–11344 close the live copy, not the main conversation.
#[test]
fn close_stops_the_running_side_copy_and_unmounts_the_pane() {
    let engine = Arc::new(Recording::default());
    let mut rt = window(tests::sample_side("running", Vec::new()), engine.clone());
    press(&mut rt, "side-chat-close");
    assert!(rt.state.side_chat.is_none());
    assert_eq!(*engine.stops.lock().unwrap(), ["mission_side"]);
}

// Code-only rendered press coverage for Thread.tsx:1918–1936 and App.tsx:11332–11335.
#[test]
fn allow_once_decides_the_side_card_and_cannot_repeat_before_a_frame() {
    let engine = Arc::new(Recording::default());
    let mut rt = window(tests::sample_side("running", vec![tests::card_for("mission_side")]), engine.clone());
    let xy = hit(&rt, "side-approve-ap_mission_side");
    queue(&mut rt, xy);
    queue(&mut rt, xy);
    rt.frame(0.3);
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
    press(&mut rt, "side-deny-ap_mission_side");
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

    press(&mut rt, "side-chat-send");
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
