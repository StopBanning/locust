//! The steps list fills from each runtime's own plan events, so nobody needs telling to keep a todo list (round 32
//! piece 7, Colin's ask 50, 7 Dec 2026). Each runtime's own plan event, as it sends it, read the way the steps list
//! reads a turn (`ledger::last_plan_of`): Codex's `turn/plan/updated` (app-server, `{step, status}` with
//! `pending | inProgress | completed`), Cursor's `updateTodosToolCall` (`{content, status}` with `TODO_STATUS_*`), and
//! OpenCode's `todowrite` tool (`{content, status}` with `pending | in_progress | completed`).
use crate::ledger::{PlanStep, last_plan_of};
use serde_json::{Value, json};

fn steps(events: &[super::Event]) -> Vec<(String, String)> {
    let recorded: Vec<Value> = events.iter().map(|e| json!({"type": e.kind, "payload": e.payload})).collect();
    last_plan_of(recorded.iter()).into_iter().map(|PlanStep { text, state }| (text, state)).collect()
}

fn want(rows: &[(&str, &str)]) -> Vec<(String, String)> {
    rows.iter().map(|(t, s)| ((*t).to_owned(), (*s).to_owned())).collect()
}

#[test]
fn codexs_own_plan_fills_the_steps() {
    let mut codex = super::events::Normalizer::default();
    let events = codex.accept(
        "turn/plan/updated",
        &json!({"threadId": "thr_1", "turnId": "turn_1", "plan": [
            {"step": "Read the fetch helper", "status": "completed"},
            {"step": "Add the retry loop", "status": "inProgress"},
            {"step": "Run the tests", "status": "pending"}
        ]}),
    );
    assert_eq!(
        steps(&events),
        want(&[("Read the fetch helper", "done"), ("Add the retry loop", "running"), ("Run the tests", "pending")])
    );
}

#[test]
fn cursors_own_todos_fill_the_steps() {
    let mut cursor = super::cursor_events::CursorNormalizer::default();
    let mut events = cursor.accept(&json!({"type": "system", "subtype": "init", "session_id": "s1", "model": "Auto"}));
    events.extend(cursor.accept(&json!({"type": "tool_call", "subtype": "completed", "call_id": "c1",
        "tool_call": {"updateTodosToolCall": {"toolCallId": "c1", "args": {"todos": [
            {"id": "1", "content": "Read the fetch helper", "status": "TODO_STATUS_COMPLETED"},
            {"id": "2", "content": "Add the retry loop", "status": "TODO_STATUS_IN_PROGRESS"},
            {"id": "3", "content": "Run the tests", "status": "TODO_STATUS_PENDING"}
        ]}, "result": {"success": {}}}}})));
    assert_eq!(
        steps(&events),
        want(&[("Read the fetch helper", "done"), ("Add the retry loop", "running"), ("Run the tests", "pending")])
    );
}

#[test]
fn opencodes_own_todos_fill_the_steps() {
    let mut opencode = super::opencode_events::Normalizer::new(None);
    let events = opencode.accept(&json!({"type": "tool_use", "sessionID": "ses_1", "part": {"tool": "todowrite",
        "callID": "call_1", "state": {"status": "completed", "input": {"todos": [
            {"id": "1", "content": "Read the fetch helper", "status": "completed", "priority": "high"},
            {"id": "2", "content": "Add the retry loop", "status": "in_progress", "priority": "high"},
            {"id": "3", "content": "Run the tests", "status": "pending", "priority": "medium"}
        ]}}}}));
    assert_eq!(
        steps(&events),
        want(&[("Read the fetch helper", "done"), ("Add the retry loop", "running"), ("Run the tests", "pending")])
    );
}

#[test]
fn only_the_switch_tells_a_runtime_with_a_todo_tool_to_keep_a_todo_list() {
    // Round 34 row 50: Electron 3f8b2e0b2 still asks codex, cursor and opencode while the switch is on (workroom-briefing.ts:631, peer-exchange.ts:266).
    for runtime in ["codex", "cursor", "opencode", "claude"] {
        for keep in [true, false] {
            let told = crate::briefing::standing_formats(Some(runtime), keep).join("\n\n");
            let asked = keep && runtime != "claude";
            assert_eq!(told.contains("KEEP A TODO LIST"), asked, "{runtime} {keep}: {told}");
            assert_eq!(told.contains("using your own todo tool"), asked, "{runtime} {keep}");
        }
    }
}

#[test]
fn the_answer_paragraph_is_one_line() {
    let told = crate::briefing::standing_formats(Some("codex"), false);
    let answer = told.iter().find(|s| s.starts_with("Your last message is what the person reads")).expect("the answer paragraph");
    assert!(!answer.contains('\n'), "{answer}");
    // One sentence: the line the round keeps ("Your last message is what the person reads ..."), and no more.
    assert!(answer.ends_with('.'), "{answer}");
    assert!(!answer.trim_end_matches('.').contains(". "), "{answer}");
}
