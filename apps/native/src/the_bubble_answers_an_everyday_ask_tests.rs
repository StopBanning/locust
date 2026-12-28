//! Allow once, Deny and a question's options, answered from the bubble (spec 6.3), and every way a held ask is let go of
//! so Claude Code asks as it always does.
use super::*;
use serde_json::json;
use std::sync::mpsc::{Receiver, RecvTimeoutError};

const T0: u64 = 1_800_000_000_000;
const SESSION: &str = "s-held";
const HERE: &str = "/Users/you/now-coding";

fn at(now_ms: u64) -> Moment {
    Moment { now_ms, minute_of_day: 12 * 60, front_app: None, owner_app: None }
}

fn key() -> Key {
    Key { source: locust_core::buddy::Source::ClaudeCode, id: SESSION.into() }
}

fn ask(command: &str) -> Value {
    json!({ "hook_event_name": "PermissionRequest", "session_id": SESSION, "cwd": HERE, "tool_name": "Bash", "tool_input": { "command": command } })
}

fn question() -> Value {
    json!({ "hook_event_name": "PreToolUse", "session_id": SESSION, "cwd": HERE, "tool_name": "AskUserQuestion", "tool_input": { "questions": [
        { "question": "Which framework?", "header": "Framework", "multiSelect": false, "options": [{ "label": "React", "description": "" }, { "label": "Vue", "description": "" }] }
    ] } })
}

fn event(name: &str) -> Value {
    json!({ "hook_event_name": name, "session_id": SESSION, "cwd": HERE, "tool_name": "Bash", "notification_type": "permission_prompt" })
}

/// A held hook, as the listener hands it over: the state, and the end the hook's reply arrives on.
fn holding(body: Value) -> (State, Receiver<String>) {
    let mut s = State::new(BuddySettings::default());
    let (answer, rx) = Answer::channel();
    on_event_held(&mut s, body, None, &at(T0), Some(answer));
    (s, rx)
}

/// Whether the hook was let go of: nothing will ever be sent, so Claude Code goes on asking as usual.
fn let_go(rx: &Receiver<String>) -> bool {
    matches!(rx.recv_timeout(Duration::from_millis(50)), Err(RecvTimeoutError::Disconnected))
}

#[test]
fn allow_once_answers_the_waiting_hook_and_the_bubble_goes() {
    let (mut s, rx) = holding(ask("npm test"));
    assert_eq!(s.board.top(), BuddyState::NeedsYou);
    assert!(s.bubble.is_some(), "the ask pops a bubble");
    let shown = held_of(&s);
    assert_eq!((shown.buttons.clone(), shown.what()), (Buttons::Approve, "npm test".to_owned()), "the exact command, with Allow once and Deny");
    answer_pressed(&mut s, &key(), Choice::Allow);
    let reply: Value = serde_json::from_str(&rx.try_recv().unwrap()).unwrap();
    assert_eq!(reply["hookSpecificOutput"]["decision"]["behavior"], "allow");
    assert!(s.holds.is_empty() && s.bubble.is_none());
    assert_ne!(s.board.top(), BuddyState::NeedsYou, "answered, the session no longer needs the person");
    // Sent once: a second press finds nothing to answer.
    answer_pressed(&mut s, &key(), Choice::Allow);
    assert!(let_go(&rx));
}

fn held_of(s: &State) -> &Held {
    super::held(s, &key()).expect("a held ask")
}

#[test]
fn deny_tells_claude_no_and_lets_it_carry_on() {
    let (mut s, rx) = holding(ask("npm test"));
    answer_pressed(&mut s, &key(), Choice::Deny);
    let reply: Value = serde_json::from_str(&rx.try_recv().unwrap()).unwrap();
    assert_eq!(reply["hookSpecificOutput"]["decision"]["behavior"], "deny");
    assert_eq!(reply["hookSpecificOutput"]["decision"]["interrupt"], false);
}

#[test]
fn a_risky_ask_is_let_go_of_at_once_and_keeps_only_open() {
    for command in ["git push origin main", "rm -rf build", "npm install left-pad"] {
        let (s, rx) = holding(ask(command));
        assert!(s.holds.is_empty(), "{command}: no buttons");
        assert!(let_go(&rx), "{command}: Claude Code asks as usual, at once");
        assert!(s.bubble.is_some(), "{command}: the bubble still says it needs the person, with Open");
    }
    // Control: an everyday one is held.
    let (s, rx) = holding(ask("cargo build"));
    assert_eq!(s.holds.len(), 1);
    assert!(!let_go(&rx));
}

#[test]
fn a_newer_event_from_the_session_lets_go_but_its_own_prompt_notice_does_not() {
    let (mut s, rx) = holding(ask("npm test"));
    // Claude Code's permission_prompt notice comes about six seconds into any ask: it repeats this one.
    on_event(&mut s, event("Notification"), None, &at(T0 + 6_000));
    assert_eq!(s.holds.len(), 1, "the prompt's own notice keeps the hold");
    assert!(!let_go(&rx));
    // The person answered in Claude Code: the tool ran.
    on_event(&mut s, event("PostToolUse"), None, &at(T0 + 9_000));
    assert!(s.holds.is_empty());
    assert!(let_go(&rx));
    // Another session's events touch nothing.
    let (mut s, rx) = holding(ask("npm test"));
    let mut other = event("PostToolUse");
    other["session_id"] = json!("someone-else");
    on_event(&mut s, other, None, &at(T0 + 1_000));
    assert_eq!(s.holds.len(), 1);
    assert!(!let_go(&rx));
}

#[test]
fn open_hands_the_ask_back_to_claude_code() {
    let (mut s, rx) = holding(ask("npm test"));
    open_pressed(&mut s, &key());
    assert!(s.holds.is_empty());
    assert!(let_go(&rx));
}

#[test]
fn a_hold_never_outlives_its_bubble() {
    // Pressed away.
    let (mut s, rx) = holding(ask("npm test"));
    bubble_pressed(&mut s);
    assert!(s.holds.is_empty() && let_go(&rx));
    // Quiet hours: no bubble pops, so nothing is held.
    let mut s = State::new(BuddySettings { quiet: Some(locust_core::buddy::Quiet { from_min: 0, to_min: 23 * 60 + 59 }), ..BuddySettings::default() });
    let (answer, rx) = Answer::channel();
    on_event_held(&mut s, ask("npm test"), None, &at(T0), Some(answer));
    assert!(s.bubble.is_none() && s.holds.is_empty());
    assert!(let_go(&rx));
}

#[test]
fn a_held_question_pops_its_options_and_a_pick_answers_it() {
    let (mut s, rx) = holding(question());
    assert_eq!(s.board.top(), BuddyState::NeedsYou, "Claude Code sends a question as a tool starting; it is still an ask");
    assert!(s.bubble.as_ref().is_some_and(|shown| shown.bubble.body.contains("Which framework?")));
    assert_eq!(held_of(&s).buttons, Buttons::Choose { question: "Which framework?".into(), options: vec!["React".into(), "Vue".into()] });
    answer_pressed(&mut s, &key(), Choice::Option("Vue".into()));
    let reply: Value = serde_json::from_str(&rx.try_recv().unwrap()).unwrap();
    assert_eq!(reply["hookSpecificOutput"]["updatedInput"]["answers"], json!({ "Which framework?": "Vue" }));
    // Control: a question that is not held (no waiting hook) is no ask: the tool starting is all it is.
    let mut s = State::new(BuddySettings::default());
    on_event(&mut s, question(), None, &at(T0));
    assert_ne!(s.board.top(), BuddyState::NeedsYou);
}

#[test]
fn the_window_grows_for_the_card_and_back() {
    let (mut s, _rx) = holding(ask("npm test"));
    s.settings.desk = false;
    assert_eq!(overlay_size(&s).1, APPROVE_CARD_H + PET_HEADROOM);
    let (mut q, _qrx) = holding(question());
    q.settings.desk = false;
    assert_eq!(overlay_size(&q).1, choose_card_h(2) + PET_HEADROOM);
    open_pressed(&mut s, &key());
    assert!(overlay_size(&s).1 < APPROVE_CARD_H + PET_HEADROOM);
}

/// 27 Dec: another session's bubble took the place of a held ask's, and the ask went on waiting with its buttons nowhere.
#[test]
fn an_ask_whose_bubble_gives_way_to_another_sessions_is_let_go() {
    let (mut s, rx) = holding(ask("npm test"));
    let mut other = ask("cargo build");
    other["session_id"] = json!("s-other");
    let (answer, other_rx) = Answer::channel();
    on_event_held(&mut s, other, None, &at(T0 + 100), Some(answer));
    assert_eq!(s.bubble.as_ref().map(|shown| shown.key.id.as_str()), Some("s-other"));
    assert!(let_go(&rx), "Claude Code asks in its own window");
    // Control: the one on show keeps its buttons.
    assert_eq!(s.holds.len(), 1);
    assert!(!let_go(&other_rx));
}

#[test]
fn a_parallel_tools_events_leave_a_waiting_ask_and_its_buttons() {
    // /buggin F2 (14 Dec): Claude runs other tools while an ask waits; their events are not an answer to it.
    let (mut s, rx) = holding(ask("npm test"));
    let read = |name: &str| json!({ "hook_event_name": name, "session_id": SESSION, "cwd": HERE, "tool_name": "Read", "tool_input": { "file_path": "/Users/you/now-coding/a.rs" } });
    on_event(&mut s, read("PreToolUse"), None, &at(T0 + 100));
    on_event(&mut s, read("PostToolUse"), None, &at(T0 + 200));
    assert_eq!(s.board.top(), BuddyState::NeedsYou, "still waiting on the person");
    assert!(s.bubble.is_some() && s.holds.len() == 1, "the bubble and its buttons stay");
    assert!(!let_go(&rx));
    // Control: the asked tool finishing is the answer given in Claude Code.
    let mut done = ask("npm test");
    done["hook_event_name"] = json!("PostToolUse");
    on_event(&mut s, done, None, &at(T0 + 9_000));
    assert!(s.holds.is_empty() && let_go(&rx));
    assert_eq!(s.board.top(), BuddyState::Working);
}

#[test]
fn a_questions_second_hook_keeps_its_buttons() {
    // /buggin F1 (14 Dec): Claude Code sends a question to both PreToolUse groups at once; the plain one may land last.
    let (mut s, rx) = holding(question());
    on_event(&mut s, question(), None, &at(T0 + 5));
    assert!(s.holds.len() == 1 && !let_go(&rx), "the card keeps its options");
    assert_eq!(s.board.top(), BuddyState::NeedsYou);
    // Control: the question answered in Claude Code lets go.
    let mut done = question();
    done["hook_event_name"] = json!("PostToolUse");
    on_event(&mut s, done, None, &at(T0 + 9_000));
    assert!(s.holds.is_empty() && let_go(&rx));
}
