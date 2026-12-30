//! The live drive of 3 Dec 2026 (build 0c73d98ed): in a fresh conversation the first send kept the welcome on screen
//! for about two seconds, and its line turned to "Connect a runtime to start a mission." before the sent message drew.
//!
//! Why: `send` (main.rs) sets the flight at the press, and the thread drew the welcome while it had no items and no
//! pane (`thread_view_with_layout`). The welcome's `can_start` is App.tsx:9966's `busyRun === undefined`, which a turn in
//! flight makes false, so IdleTeammate.tsx:187-190 said "Connect a runtime…". Once the send was accepted, `begin_ledger`
//! opened a pane with no items, which drew "Loading conversation…" until the turn's record was read.
//!
//! Electron at 3f8b2e0b2: `startMission` puts a `starting` run holding the prompt on screen in the press itself
//! (App.tsx:5871-5885, `withNewRun` and `setShownKey`), so `liveRun` is set and App.tsx:9952 draws the thread, never
//! IdleTeammate, for that turn. These tests are at the state after the press and before the first engine event: the
//! window's own poll never runs here, so the send's answer is never taken.
use super::*;
use rune::{Env, Runtime};
use std::path::PathBuf;

const APP_TSX: &str = include_str!("../../../desktop/src/renderer/src/App.tsx");
const IDLE_TSX: &str = include_str!("../../../desktop/src/renderer/src/components/IdleTeammate.tsx");
const WORDS: &str = "Make a list of what this folder holds.";

struct Dirs(PathBuf);
impl Drop for Dirs {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A window that can send for real, on the native engine with the fake app-server in place of any agent on this
/// computer (as stop_press_ui_tests does), with Codec's conversation fresh and nothing sent yet.
fn fresh_window() -> (Dirs, native::hooks::Guard, Runtime<State>) {
    let root = std::env::temp_dir().join(format!("locust-first-send-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()));
    let dirs = Dirs(root.clone());
    std::fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
    std::fs::create_dir_all(root.join("work")).unwrap();
    std::fs::write(root.join("work/notes.md"), "kept").unwrap();
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    store
        .save_json("teammates.json", &serde_json::json!({"schemaVersion": 1, "teammates": [{"teammateId": "tm_codec", "name": "Codec"}], "missionOwners": {}, "settings": {}}))
        .unwrap();
    let script = format!("{}/scripts/fixtures/m1-app-server.py", env!("CARGO_MANIFEST_DIR"));
    let hook = native::hooks::install(store.clone(), Some((PathBuf::from("python3"), vec![script, "interrupt".into()])));
    let mut s = State::default();
    s.engine = Some(Kind::Native);
    s.data = Some(store);
    apply_team(&mut s, vec![Teammate {
        id: "tm_codec".into(),
        name: "Codec".into(),
        role: "Code & Migrations".into(),
        runtime: Some("codex".into()),
        model: Some("synthetic-model".into()),
        account: None,
        busy: false,
        runs_in: "ask".into(),
        folder: Some(root.join("work").to_string_lossy().into()),
    }]);
    s.selected = 0;
    s.home.folder_path = Some(root.join("work").to_string_lossy().into());
    let mut rt = Runtime::new(s, |s, _| crate::thread_view::thread_view(s, &Palette::new(true)), (1200.0, 1400.0), Env::new(true, 1.0));
    for _ in 0..3 {
        rt.frame(0.016);
    }
    (dirs, hook, rt)
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

fn has_key(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().into_iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key} on screen"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

#[test]
fn a_model_the_agent_lists_no_more_is_said_beside_the_box_and_the_picker_opens_with_the_draft_intact() {
    let (_dirs, _hook, mut rt) = fresh_window();
    let _models = locust_core::model_lists::use_model_list_for_test(&locust_core::models::Listed {
        antigravity: locust_core::models::parse_agy_model_list("gemini-new\tGemini New"),
        ..Default::default()
    }, Duration::ZERO);
    rt.update(|s, _| {
        s.teammates[0].runtime = Some("antigravity".into());
        s.teammates[0].model = Some("gemini-4-argon".into());
        s.draft.replace_text(WORDS);
        s.attached = vec!["notes.md".into()];
    });
    rt.frame(0.05);
    let said = |rt: &Runtime<State>| texts(rt).iter().any(|text| text == "Antigravity no longer offers Gemini 4 Argon.");
    assert!(said(&rt));
    // The list is the signed-in account's: another account may have the model still.
    rt.update(|s, _| s.teammates[0].account = Some("work".into()));
    rt.frame(0.05);
    assert!(!said(&rt));
    rt.update(|s, _| s.teammates[0].account = None);
    rt.frame(0.05);
    press(&mut rt, "missing-model-picker");
    rt.frame(0.05);
    rt.frame(0.05);
    // A first look at the models takes a moment; the search has the cursor as soon as they are there.
    rt.update(|s, _| { s.models.insert("tm_codec".into(), crate::engine::parse_models(r#"[{"runtime":"antigravity","models":[{"id":"gemini-new","name":"Gemini New","efforts":[]}]}]"#).unwrap()); });
    rt.frame(0.05);
    rt.frame(0.05);
    assert!(rt.elements().into_iter().any(|e| !e.exiting && e.focused && e.key.as_deref() == Some("model-search")));
    assert_eq!(rt.state.model_menu.as_deref(), Some("tm_codec"));
    assert_eq!(rt.state.draft.text, WORDS);
    assert_eq!(rt.state.attached, ["notes.md"]);
    assert_eq!(rt.state.teammates[0].model.as_deref(), Some("gemini-4-argon"));
    // Only the agent itself refuses: Send still sends.
    rt.update(|s, _| s.model_menu = None);
    rt.update(|s, tx| crate::composer_wiring::submit_composer(s, tx, false));
    assert!(rt.state.flight.is_some());
    rt.frame(0.05);
    assert!(!said(&rt), "nothing to choose for a turn that is on its way");
}

/// What the window shows just after a press that sent `words`: the person's words, no welcome, no "Connect a runtime…",
/// and Electron's line for a turn that is starting.
fn shows_the_sent_turn(rt: &Runtime<State>, words: &str) {
    let drawn = texts(rt);
    assert!(drawn.iter().any(|t| t == words), "the sent words are drawn at once: {drawn:?}");
    assert!(!drawn.iter().any(|t| t == crate::starters::CONNECT_RUNTIME), "no \"Connect a runtime…\" once a send is accepted: {drawn:?}");
    assert!(!has_key(rt, "idle-hint") && !has_key(rt, "idle-starters"), "the welcome is gone for this turn");
    assert!(!drawn.iter().any(|t| t == "Loading conversation\u{2026}"), "{drawn:?}");
    let label = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("live-step-label"));
    // App.tsx:5871 `phase: 'starting'`, then the step the engine has reached (shared/start-phase.ts:12-25). The engine is
    // really running here, so which of its first steps this frame meets is its own pace;
    // send_away_tests `each_starting_row_draws_its_own_current_start_phase` holds each step still.
    let label = label.and_then(|e| e.text.or(e.label)).unwrap_or_default();
    let steps = ["Starting\u{2026}", "Looking for Codex\u{2026}", "Briefing\u{2026}", "Reading the folder\u{2026}", "Starting Codex\u{2026}"];
    assert!(steps.contains(&label.as_str()), "Electron's starting line: {label:?}");
}

// No Electron test names this; it is the live drive's fault (round 28), held to App.tsx:5871-5885 and App.tsx:9952.
#[test]
fn the_first_send_from_the_box_draws_the_message_at_once_and_never_says_connect_a_runtime() {
    assert!(APP_TSX.contains("setRuns((current) => withNewRun(current, key, starting))\n    setShownKey(key)"));
    assert!(APP_TSX.contains("selectedTeammateId !== undefined && selectedTeammate !== undefined && !noRuntimeReady ? (\n              <IdleTeammate"));
    assert!(IDLE_TSX.contains(": 'Connect a runtime to start a mission.'"));
    let (_dirs, _hook, mut rt) = fresh_window();
    assert!(has_key(&rt, "idle-hint"), "a fresh conversation opens on the welcome");
    rt.state.draft.replace_text(WORDS);
    for _ in 0..6 {
        rt.frame(0.016);
    }
    assert!(crate::can_send(&rt.state), "Send is offered");
    // What the box's Send runs (thread_view.rs `button.on_press_tx(... submit_composer(s, tx, false))`); the starter
    // test below presses a drawn control.
    rt.update(|s, tx| crate::composer_wiring::submit_composer(s, tx, false));
    rt.frame(0.016);
    // The state after the press, before the first engine event: the turn is in flight and nothing of it has been read
    // back (the window's poll, which would take the answer, never runs here).
    assert!(rt.state.flight.as_ref().is_some_and(|f| f.message.as_deref() == Some(WORDS)), "the press sent the words");
    assert!(rt.state.ledger.is_none(), "before the first engine event: no pane, nothing read back");
    rt.frame(0.016);
    shows_the_sent_turn(&rt, WORDS);
}

#[test]
fn a_starter_pressed_in_a_fresh_conversation_draws_its_words_at_once() {
    // IdleTeammate.tsx:181 `onClick={() => onStarter(prompt)}` → App.tsx `startMission(prompt)`: the same starting run.
    let (_dirs, _hook, mut rt) = fresh_window();
    let words = texts(&rt).into_iter().find(|t| t.starts_with("Make a small web page here") || t.starts_with("Read this project"))
        .expect("Codec's first starter");
    press(&mut rt, "idle-starter-0");
    rt.frame(0.016);
    assert!(rt.state.flight.as_ref().is_some_and(|f| f.message.as_deref() == Some(words.as_str())), "the starter was sent");
    assert!(rt.state.ledger.is_none(), "nothing read back");
    rt.frame(0.016);
    shows_the_sent_turn(&rt, &words);
}

#[test]
fn once_accepted_and_before_its_record_is_read_the_turn_stays_on_screen() {
    // main.rs accepts the send and opens a pane with no items, titled with the words (`begin_ledger`, `loading`): the
    // run is still `starting` in Electron, with its prompt drawn.
    let (_dirs, _hook, mut rt) = fresh_window();
    rt.update(|s, _| {
        let header = s.teammates[0].clone();
        if let Some(c) = s.conversations.get_mut("tm_codec") {
            c.conversation_id = Some("m_first".into());
            c.turns.push(("You".into(), WORDS.into()));
        }
        s.ledger = Some(LedgerPane {
            header: header.clone(),
            conversation: Conversation { conversation_id: Some("m_first".into()), turns: vec![("You".into(), WORDS.into())] },
            items: Vec::new(),
            dir: std::env::temp_dir(),
            worker: None,
            snapshot: ledger::Snapshot::default(),
            cold_tip: None,
            due: f64::MAX,
            loading: true,
            after_tip: None,
            after_tip_deadline: None,
            backoff: 0.0,
        });
        s.flight = Some(Flight { teammate_id: header.id.clone(), conversation_id: Some("m_first".into()), header: Some(header), after_tip: None, message: None });
    });
    rt.frame(0.016);
    shows_the_sent_turn(&rt, WORDS);
}

#[test]
fn a_conversation_opened_to_read_still_says_it_is_loading() {
    // Only this window's own send is drawn ahead of its record: a pane opened from the sidebar, with no turn of this
    // window in flight, still says "Loading conversation…" until it is read.
    let (_dirs, _hook, mut rt) = fresh_window();
    rt.update(|s, _| {
        let header = s.teammates[0].clone();
        s.ledger = Some(LedgerPane {
            header,
            conversation: Conversation { conversation_id: Some("m_old".into()), turns: vec![("You".into(), "An old question".into())] },
            items: Vec::new(),
            dir: std::env::temp_dir(),
            worker: None,
            snapshot: ledger::Snapshot::default(),
            cold_tip: None,
            due: f64::MAX,
            loading: true,
            after_tip: None,
            after_tip_deadline: None,
            backoff: 0.0,
        });
    });
    rt.frame(0.016);
    let drawn = texts(&rt);
    assert!(drawn.iter().any(|t| t == "Loading conversation\u{2026}"), "{drawn:?}");
    assert!(!drawn.iter().any(|t| t == "An old question"), "{drawn:?}");
}

#[test]
fn another_teammates_send_leaves_this_welcome_as_it_was() {
    // Nothing in flight for this conversation: another teammate's send does not take Codec's welcome away.
    let (_dirs, _hook, mut rt) = fresh_window();
    rt.update(|s, _| {
        s.flight = Some(Flight { teammate_id: "tm_someone_else".into(), conversation_id: None, header: None, after_tip: None, message: Some(WORDS.into()) });
    });
    rt.frame(0.016);
    assert!(has_key(&rt, "idle-starters"), "Codec's welcome stays");
    assert!(!texts(&rt).iter().any(|t| t == WORDS));
}

// My breaks on round 28 (4 Dec): the first-send words are this teammate's own, and never blank.
#[test]
fn a_loading_pane_of_another_teammate_is_not_drawn_as_this_teammates_first_send() {
    let (_dirs, _hook, mut rt) = fresh_window();
    rt.update(|s, _| {
        let mut other = s.teammates[0].clone();
        other.id = "tm_other".into();
        s.ledger = Some(LedgerPane {
            header: other,
            conversation: Conversation { conversation_id: Some("m_first".into()), turns: vec![("You".into(), WORDS.into())] },
            items: Vec::new(),
            dir: std::env::temp_dir(),
            worker: None,
            snapshot: ledger::Snapshot::default(),
            cold_tip: None,
            due: f64::MAX,
            loading: true,
            after_tip: None,
            after_tip_deadline: None,
            backoff: 0.0,
        });
        s.flight = Some(Flight { teammate_id: "tm_codec".into(), conversation_id: Some("m_first".into()), header: None, after_tip: None, message: None });
    });
    let s = &rt.state;
    let fresh = Conversation { conversation_id: None, turns: Vec::new() };
    let conversation = s.conversations.get("tm_codec").unwrap_or(&fresh);
    assert_eq!(first_send_on_screen(s, &s.teammates[0], conversation), None);
}

#[test]
fn a_blank_first_send_draws_no_turn() {
    let (_dirs, _hook, mut rt) = fresh_window();
    rt.update(|s, _| {
        s.flight = Some(Flight { teammate_id: "tm_codec".into(), conversation_id: None, header: None, after_tip: None, message: Some("  \n ".into()) });
    });
    let s = &rt.state;
    let fresh = Conversation { conversation_id: None, turns: Vec::new() };
    let conversation = s.conversations.get("tm_codec").unwrap_or(&fresh);
    assert_eq!(first_send_on_screen(s, &s.teammates[0], conversation), None);
}

// A follow-up in a conversation already on screen (Big Brother's walk, 18 Dec, exec 3cd29e85e): after Send the thread
// kept only the turns before it and said "Codec: Sending…" under it, with neither the sent words nor a starting line,
// until the record had the new turn. Electron's press makes the same `starting` run for a follow-up as for a first
// send (App.tsx:5871-5885 `withNewRun`, `setShownKey`), so the words and "Starting…" are drawn at once.
const FOLLOW_UP: &str = "Now say it in French.";

fn read_pane(header: Teammate, after_tip: Option<&str>, title: &str) -> LedgerPane {
    LedgerPane {
        header,
        conversation: Conversation { conversation_id: Some("m_old".into()), turns: vec![("You".into(), title.into())] },
        items: vec![
            ledger::Item::User("Reply with the single word ok.".into()),
            ledger::Item::Assistant { item_id: "a1".into(), text: "ok".into(), r#final: true },
        ],
        dir: std::env::temp_dir(),
        worker: None,
        snapshot: ledger::Snapshot { tip: "t1".into(), ..ledger::Snapshot::default() },
        cold_tip: None,
        due: f64::MAX,
        loading: false,
        after_tip: after_tip.map(str::to_owned),
        after_tip_deadline: None,
        backoff: 0.0,
    }
}

fn shows_the_follow_up_once(rt: &Runtime<State>, words: &str) {
    let drawn = texts(rt);
    assert!(drawn.iter().any(|t| t == "ok"), "the turns before it stay: {drawn:?}");
    assert_eq!(drawn.iter().filter(|t| *t == words).count(), 1, "the sent words are drawn once: {drawn:?}");
    let label = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("live-step-label"));
    assert_eq!(label.and_then(|e| e.text.or(e.label)).as_deref(), Some("Starting\u{2026}"), "App.tsx:5871 `phase: 'starting'`");
}

#[test]
fn a_follow_up_is_drawn_under_the_thread_at_the_press() {
    let (_dirs, _hook, mut rt) = fresh_window();
    rt.update(|s, _| {
        let header = s.teammates[0].clone();
        s.ledger = Some(read_pane(header.clone(), None, "Reply with the single word ok."));
        // main.rs `send`: the flight holds the words and the tip the record had at the press.
        s.flight = Some(Flight {
            teammate_id: header.id.clone(),
            conversation_id: Some("m_old".into()),
            header: Some(header),
            after_tip: Some("t1".into()),
            message: Some(FOLLOW_UP.into()),
        });
    });
    rt.frame(0.016);
    rt.frame(0.016);
    shows_the_follow_up_once(&rt, FOLLOW_UP);
}

#[test]
fn an_accepted_follow_up_stays_drawn_until_its_record_is_read() {
    // main.rs, the send's answer: `begin_ledger` reopens the same conversation titled with the words and waiting on the
    // tip it had (`after_tip`), and the flight goes on with no message.
    let (_dirs, _hook, mut rt) = fresh_window();
    rt.update(|s, _| {
        let header = s.teammates[0].clone();
        s.ledger = Some(read_pane(header.clone(), Some("t1"), FOLLOW_UP));
        s.flight = Some(Flight { teammate_id: header.id.clone(), conversation_id: Some("m_old".into()), header: Some(header), after_tip: None, message: None });
    });
    rt.frame(0.016);
    rt.frame(0.016);
    shows_the_follow_up_once(&rt, FOLLOW_UP);
}

#[test]
fn a_follow_up_read_back_is_drawn_from_its_record_alone() {
    let (_dirs, _hook, mut rt) = fresh_window();
    rt.update(|s, _| {
        let header = s.teammates[0].clone();
        let mut pane = read_pane(header.clone(), None, FOLLOW_UP);
        pane.items.push(ledger::Item::User(FOLLOW_UP.into()));
        pane.snapshot.tip = "t2".into();
        s.ledger = Some(pane);
        s.flight = Some(Flight { teammate_id: header.id.clone(), conversation_id: Some("m_old".into()), header: Some(header), after_tip: None, message: None });
    });
    rt.frame(0.016);
    let drawn = texts(&rt);
    assert_eq!(drawn.iter().filter(|t| *t == FOLLOW_UP).count(), 1, "{drawn:?}");
}

#[test]
fn a_conversation_read_with_nothing_sent_draws_only_its_record() {
    let (_dirs, _hook, mut rt) = fresh_window();
    rt.update(|s, _| {
        let header = s.teammates[0].clone();
        s.ledger = Some(read_pane(header, None, "Reply with the single word ok."));
    });
    rt.frame(0.016);
    let drawn = texts(&rt);
    assert!(drawn.iter().any(|t| t == "ok"), "{drawn:?}");
    assert_eq!(drawn.iter().filter(|t| *t == "Reply with the single word ok.").count(), 1, "{drawn:?}");
    assert!(!has_key(&rt, "live-step-label"), "no starting line with nothing sent");
}

#[test]
fn another_conversations_send_adds_nothing_to_this_one() {
    let (_dirs, _hook, mut rt) = fresh_window();
    rt.update(|s, _| {
        let header = s.teammates[0].clone();
        s.ledger = Some(read_pane(header.clone(), None, "Reply with the single word ok."));
        s.flight = Some(Flight {
            teammate_id: header.id.clone(),
            conversation_id: Some("m_other".into()),
            header: Some(header),
            // The same tip, so only the conversation tells them apart.
            after_tip: Some("t1".into()),
            message: Some(FOLLOW_UP.into()),
        });
    });
    rt.frame(0.016);
    let drawn = texts(&rt);
    assert!(!drawn.iter().any(|t| t == FOLLOW_UP), "{drawn:?}");
}

#[test]
fn a_follow_up_whose_record_already_runs_is_drawn_from_the_record() {
    // The record can show the turn before the send's answer comes back: then the record draws it, not the press.
    let (_dirs, _hook, mut rt) = fresh_window();
    rt.update(|s, _| {
        let header = s.teammates[0].clone();
        let mut pane = read_pane(header.clone(), None, "Reply with the single word ok.");
        pane.snapshot.running = true;
        s.ledger = Some(pane);
        s.flight = Some(Flight {
            teammate_id: header.id.clone(),
            conversation_id: Some("m_old".into()),
            header: Some(header),
            after_tip: Some("t1".into()),
            message: Some(FOLLOW_UP.into()),
        });
    });
    rt.frame(0.016);
    let drawn = texts(&rt);
    assert!(!drawn.iter().any(|t| t == FOLLOW_UP), "{drawn:?}");
}

#[test]
fn a_follow_up_the_record_has_moved_past_is_drawn_from_the_record_once() {
    // The send's answer has not come back, but the record already holds the turn and is quiet again: the press's copy goes.
    let (_dirs, _hook, mut rt) = fresh_window();
    rt.update(|s, _| {
        let header = s.teammates[0].clone();
        let mut pane = read_pane(header.clone(), None, "Reply with the single word ok.");
        pane.items.push(ledger::Item::User(FOLLOW_UP.into()));
        pane.snapshot.tip = "t2".into();
        s.ledger = Some(pane);
        s.flight = Some(Flight {
            teammate_id: header.id.clone(),
            conversation_id: Some("m_old".into()),
            header: Some(header),
            after_tip: Some("t1".into()),
            message: Some(FOLLOW_UP.into()),
        });
    });
    rt.frame(0.016);
    let drawn = texts(&rt);
    assert_eq!(drawn.iter().filter(|t| *t == FOLLOW_UP).count(), 1, "{drawn:?}");
}


// App.tsx:5827–5842: a new run has one startedAtIso at the press, not at each paint.
// ThreadItems.tsx:1095–1117 speaks for the run; the ordinary status is not repeated above Send.
#[test]
fn job232_pending_send_clock_advances_and_prefixed_progress_is_not_repeated() {
    let (_dirs,_hook,mut rt)=fresh_window();
    let at=1_800_000_000_000i64;
    rt.update(|s,_| { s.scene_live_now_ms=Some(at); s.draft.replace_text(WORDS); });
    rt.frame(0.016);
    rt.update(|s,tx|crate::composer_wiring::submit_composer(s,tx,false));
    rt.frame(0.016);
    assert!(rt.state.flight.is_some());
    rt.update(|s,_|{ s.scene_live_now_ms=Some(at+6000); s.status="Codec: Working…".into();s.status_tone=StatusTone::Green; });
    rt.frame(0.016);
    let els=rt.elements();
    let clock=els.iter().find(|e|!e.exiting&&e.key.as_deref()==Some("live-step-time")).expect("the starting clock");
    assert_eq!(clock.text.as_deref(),Some("6s"));
    assert!(!els.iter().any(|e|!e.exiting&&e.key.as_deref()==Some("composer-status")));
    rt.update(|s,_| { s.status="Codec: A real refusal".into(); s.status_tone=StatusTone::Red; });
    rt.frame(0.016);
    assert!(has_key(&rt,"composer-status"),"an error must still be seen");
}

#[test]
fn job253_a_refused_idle_starter_does_not_replace_the_draft() {
    let (_dirs, _hook, mut rt) = fresh_window();
    rt.update(|s, _| {
        s.draft.replace_text("A message I have not finished");
        s.route_can_run = false;
    });
    rt.frame(0.016);
    press(&mut rt, "idle-starter-0");
    rt.frame(0.016);
    assert!(rt.state.flight.is_none(), "the route refused this starter");
    assert_eq!(rt.state.draft.text, "A message I have not finished",
        "a starter that did not send must not replace the person's draft");
}
