//! Claude Code hook payloads to board changes, one test per row of the event table.
use super::*;
use crate::buddy::board::{Ask, AskKind, Board, BuddyState, Change, Key, Source};
use serde_json::{json, Value};
use std::path::PathBuf;

fn fixture(name: &str) -> Value {
    let text = match name {
        "SessionStart" => include_str!("fixtures/SessionStart.json"),
        "UserPromptSubmit" => include_str!("fixtures/UserPromptSubmit.json"),
        "PreToolUse" => include_str!("fixtures/PreToolUse.json"),
        "PermissionRequest" => include_str!("fixtures/PermissionRequest.json"),
        "PostToolUse" => include_str!("fixtures/PostToolUse.json"),
        "PostToolUseFailure" => include_str!("fixtures/PostToolUseFailure.json"),
        "Stop" => include_str!("fixtures/Stop.json"),
        "StopFailure" => include_str!("fixtures/StopFailure.json"),
        "SessionEnd" => include_str!("fixtures/SessionEnd.json"),
        "Notification-permission_prompt" => include_str!("fixtures/Notification-permission_prompt.json"),
        "Notification-idle_prompt" => include_str!("fixtures/Notification-idle_prompt.json"),
        other => panic!("no fixture {other}"),
    };
    serde_json::from_str(text).expect("fixture is JSON")
}

/// A hand-written payload in the recorded shape: the common fields of a recorded event, with the given extras.
fn written(event: &str, extra: Value) -> Value {
    let mut body = json!({
        "session_id": "76ce2cf0-9b2b-40cb-9fb1-0f03f3f75242",
        "transcript_path": "/Users/someone/.claude/projects/-Users-someone-now-coding/76ce2cf0-9b2b-40cb-9fb1-0f03f3f75242.jsonl",
        "cwd": "/Users/someone/now-coding",
        "hook_event_name": event,
    });
    for (k, v) in extra.as_object().expect("extra is an object") {
        body[k] = v.clone();
    }
    body
}

fn key_of(body: &Value) -> Key {
    Key { source: Source::ClaudeCode, id: body["session_id"].as_str().unwrap().to_owned() }
}

fn assert_seen(change: &Change, body: &Value, pid: Option<i32>) {
    let Change::Seen { key, folder, pid: got_pid, transcript } = change else { panic!("first change is not Seen: {change:?}") };
    assert_eq!(key, &key_of(body));
    assert_eq!(folder, &PathBuf::from(body["cwd"].as_str().unwrap()));
    assert_eq!(*got_pid, pid);
    assert_eq!(transcript, &Some(PathBuf::from(body["transcript_path"].as_str().unwrap())));
}

fn only_seen(body: &Value) {
    let changes = changes_from_hook(body, Some(7));
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert_seen(&changes[0], body, Some(7));
}

fn asked(body: &Value) -> Ask {
    let changes = changes_from_hook(body, None);
    assert_eq!(changes.len(), 2, "{changes:?}");
    assert_seen(&changes[0], body, None);
    let Change::Asked { key, ask } = &changes[1] else { panic!("second change is not Asked: {:?}", changes[1]) };
    assert_eq!(key, &key_of(body));
    ask.clone()
}

fn second(body: &Value) -> Change {
    let changes = changes_from_hook(body, None);
    assert_eq!(changes.len(), 2, "{changes:?}");
    assert_seen(&changes[0], body, None);
    changes[1].clone()
}

#[test]
fn a_session_start_only_shows_the_session() {
    only_seen(&fixture("SessionStart"));
}

#[test]
fn a_prompt_begins_a_turn() {
    let body = fixture("UserPromptSubmit");
    assert_eq!(second(&body), Change::TurnBegan { key: key_of(&body) });
}

#[test]
fn a_tool_about_to_run_marks_the_session_active() {
    let body = fixture("PreToolUse");
    assert_eq!(second(&body), Change::Active { key: key_of(&body) });
}

#[test]
fn a_finished_tool_answers_the_ask() {
    let body = fixture("PostToolUse");
    let ask = Some(Ask { kind: AskKind::Run, what: "touch made-allow.txt".into() });
    assert_eq!(second(&body), Change::Answered { key: key_of(&body), ask });
}

#[test]
fn a_failed_tool_answers_the_ask() {
    let body = fixture("PostToolUseFailure");
    let ask = Some(Ask { kind: AskKind::Run, what: "ls /definitely-not-here-buddy".into() });
    assert_eq!(second(&body), Change::Answered { key: key_of(&body), ask });
}

#[test]
fn a_denied_permission_answers_the_ask() {
    let body = written("PermissionDenied", json!({"tool_name": "Bash", "tool_input": {"command": "rm x"}}));
    assert_eq!(second(&body), Change::Answered { key: key_of(&body), ask: Some(Ask { kind: AskKind::Run, what: "rm x".into() }) });
    // A question's tool names its first question; a payload that says too little answers whatever waits.
    let q = written("PostToolUse", json!({"tool_name": "AskUserQuestion", "tool_input": {"questions": [{"question": "Which?"}]}}));
    assert_eq!(second(&q), Change::Answered { key: key_of(&q), ask: Some(Ask { kind: AskKind::Question, what: "Which?".into() }) });
    let bare = written("PostToolUse", json!({"tool_name": "Bash"}));
    assert_eq!(second(&bare), Change::Answered { key: key_of(&bare), ask: None });
}

#[test]
fn a_permission_request_for_a_command_asks_to_run_it() {
    let body = fixture("PermissionRequest");
    let changes = changes_from_hook(&body, Some(4242));
    assert!(matches!(&changes[0], Change::Seen { pid: Some(4242), .. }));
    assert!(matches!(&changes[1], Change::Asked { ask: Ask { kind: AskKind::Run, .. }, .. }));
    assert_eq!(asked(&body), Ask { kind: AskKind::Run, what: "touch made-allow.txt".into() });
}

#[test]
fn a_permission_request_for_a_file_edit_asks_to_change_it() {
    for tool in ["Edit", "Write", "MultiEdit", "NotebookEdit"] {
        let body = written("PermissionRequest", json!({"tool_name": tool, "tool_input": {"file_path": "/Users/someone/now-coding/a.rs"}}));
        assert_eq!(asked(&body), Ask { kind: AskKind::Change, what: "/Users/someone/now-coding/a.rs".into() }, "{tool}");
    }
}

#[test]
fn a_permission_request_for_any_other_tool_asks_to_use_it() {
    let body = written("PermissionRequest", json!({"tool_name": "WebFetch", "tool_input": {"url": "https://example.com"}}));
    assert_eq!(asked(&body), Ask { kind: AskKind::Use, what: "WebFetch".into() });
}

#[test]
fn a_permission_request_missing_its_detail_asks_with_empty_words() {
    let body = written("PermissionRequest", json!({"tool_name": "Bash", "tool_input": {}}));
    assert_eq!(asked(&body), Ask { kind: AskKind::Run, what: String::new() });
    let body = written("PermissionRequest", json!({"tool_name": "Edit"}));
    assert_eq!(asked(&body), Ask { kind: AskKind::Change, what: String::new() });
}

#[test]
fn the_permission_notification_does_not_ask_twice() {
    only_seen(&fixture("Notification-permission_prompt"));
    // Control: the request it repeats does ask.
    assert_eq!(changes_from_hook(&fixture("PermissionRequest"), None).len(), 2);
}

#[test]
fn the_idle_notification_is_never_an_ask() {
    // Claude Code sends it 60 s after every Stop, so an ask would nag after every turn.
    let body = fixture("Notification-idle_prompt");
    let changes = changes_from_hook(&body, Some(7));
    assert_eq!(changes.len(), 2, "{changes:?}");
    assert_seen(&changes[0], &body, Some(7));
    assert_eq!(changes[1], Change::WaitingForInput { key: key_of(&body) });
    // Control: a notification that is an ask does ask.
    let body = written("Notification", json!({"notification_type": "agent_needs_input", "message": "Pick one"}));
    assert!(matches!(changes_from_hook(&body, None)[1], Change::Asked { .. }));
}

#[test]
fn a_notification_that_needs_input_asks_the_question() {
    for kind in ["agent_needs_input", "elicitation_dialog", "elicitation_url_dialog"] {
        let body = written("Notification", json!({"notification_type": kind, "message": "Which branch?"}));
        assert_eq!(asked(&body), Ask { kind: AskKind::Question, what: "Which branch?".into() }, "{kind}");
    }
    let body = written("Notification", json!({"notification_type": "agent_needs_input"}));
    assert_eq!(asked(&body), Ask { kind: AskKind::Question, what: String::new() });
}

#[test]
fn an_unknown_notification_type_gives_nothing_beyond_seen() {
    only_seen(&written("Notification", json!({"notification_type": "something_new", "message": "x"})));
    only_seen(&written("Notification", json!({"message": "x"})));
}

#[test]
fn a_stop_finishes_with_what_claude_said() {
    let body = fixture("Stop");
    let said = body["last_assistant_message"].as_str().map(str::to_owned);
    assert!(said.is_some(), "fixture carries last_assistant_message");
    assert_eq!(second(&body), Change::Finished { key: key_of(&body), last_said: said });
    // Control: without the message there is nothing said.
    let bare = written("Stop", json!({}));
    assert_eq!(second(&bare), Change::Finished { key: key_of(&bare), last_said: None });
    let not_text = written("Stop", json!({"last_assistant_message": 5}));
    assert_eq!(second(&not_text), Change::Finished { key: key_of(&not_text), last_said: None });
}

#[test]
fn a_stop_failure_fails_with_the_persons_words() {
    let body = fixture("StopFailure");
    assert_eq!(second(&body), Change::Failed { key: key_of(&body), error: "You've hit your 5-hour limit · resets 4am".into() });
}

#[test]
fn a_stop_failure_falls_back_to_the_code_then_to_a_plain_sentence() {
    let code_only = written("StopFailure", json!({"error": "rate_limit"}));
    assert_eq!(second(&code_only), Change::Failed { key: key_of(&code_only), error: "rate_limit".into() });
    let empty_message = written("StopFailure", json!({"error": "rate_limit", "last_assistant_message": ""}));
    assert_eq!(second(&empty_message), Change::Failed { key: key_of(&empty_message), error: "rate_limit".into() });
    let neither = written("StopFailure", json!({}));
    assert_eq!(second(&neither), Change::Failed { key: key_of(&neither), error: "The run did not finish.".into() });
}

#[test]
fn a_session_end_ends_the_session() {
    let body = fixture("SessionEnd");
    assert_eq!(second(&body), Change::Ended { key: key_of(&body) });
}

#[test]
fn an_event_with_no_session_changes_nothing() {
    assert!(changes_from_hook(&json!({"hook_event_name": "Stop"}), None).is_empty());
    assert!(changes_from_hook(&json!({"hook_event_name": "Stop", "session_id": ""}), None).is_empty());
    assert!(changes_from_hook(&json!({"hook_event_name": "Stop", "session_id": 3}), None).is_empty());
    // Control: the same event with a session id gives two changes.
    assert_eq!(changes_from_hook(&json!({"hook_event_name": "Stop", "session_id": "s"}), None).len(), 2);
}

#[test]
fn a_missing_folder_and_transcript_are_empty_and_none() {
    let changes = changes_from_hook(&json!({"hook_event_name": "SessionStart", "session_id": "s"}), Some(1));
    assert_eq!(
        changes,
        vec![Change::Seen { key: Key { source: Source::ClaudeCode, id: "s".into() }, folder: PathBuf::new(), pid: Some(1), transcript: None }]
    );
}

#[test]
fn the_pid_goes_only_on_the_seen_change() {
    let changes = changes_from_hook(&fixture("PermissionRequest"), Some(9));
    assert!(matches!(&changes[0], Change::Seen { pid: Some(9), .. }));
    assert_eq!(changes.len(), 2);
    assert!(matches!(&changes[1], Change::Asked { .. }));
}

#[test]
fn an_event_for_a_session_never_seen_still_shows_it() {
    let mut board = Board::new();
    for c in changes_from_hook(&fixture("PermissionRequest"), None) {
        board.apply(c, 0);
    }
    assert_eq!(board.top(), BuddyState::NeedsYou);
    // Control: a bare session start alone does not need the person.
    let mut quiet = Board::new();
    for c in changes_from_hook(&fixture("SessionStart"), None) {
        quiet.apply(c, 0);
    }
    assert_ne!(quiet.top(), BuddyState::NeedsYou);
}

#[test]
fn an_unknown_event_changes_nothing() {
    let unknown = json!({"hook_event_name": "SomethingNew", "session_id": "s"});
    assert!(changes_from_hook(&unknown, None).is_empty());
    assert!(changes_from_hook(&json!({"session_id": "s"}), None).is_empty());
    // Control: a known event for the same session does change.
    assert!(!changes_from_hook(&json!({"hook_event_name": "SessionStart", "session_id": "s"}), None).is_empty());
}

#[test]
fn a_question_asked_by_permission_request_is_cleared_when_answered_in_the_chat() {
    // Colin, 21 Dec: the list kept "needs you · AskUserQuestion" after he answered it in the chat. Claude Code asks for
    // the question tool with a PermissionRequest; the answer comes back as the question tool finishing.
    let questions = json!({"questions": [{"question": "Which engine?", "options": [{"label": "Unity"}, {"label": "Godot"}]}]});
    let ask = written("PermissionRequest", json!({"tool_name": "AskUserQuestion", "tool_input": questions}));
    assert_eq!(asked(&ask), Ask { kind: AskKind::Question, what: "Which engine?".into() });
    let mut board = Board::new();
    for body in [ask, written("PostToolUse", json!({"tool_name": "AskUserQuestion", "tool_input": questions}))] {
        for c in changes_from_hook(&body, None) {
            board.apply(c, 0);
        }
    }
    assert_ne!(board.top(), BuddyState::NeedsYou);
    // Control: another tool finishing meanwhile leaves the question waiting.
    let mut waiting = Board::new();
    let ask = written("PermissionRequest", json!({"tool_name": "AskUserQuestion", "tool_input": questions}));
    for body in [ask, written("PostToolUse", json!({"tool_name": "Read", "tool_input": {"file_path": "/a"}}))] {
        for c in changes_from_hook(&body, None) {
            waiting.apply(c, 0);
        }
    }
    assert_eq!(waiting.top(), BuddyState::NeedsYou);
}
