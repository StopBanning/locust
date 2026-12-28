//! Claude Code hook payloads to board changes. Pure logic: one payload in, the changes it means out.
use super::board::{Ask, AskKind, Change, Key, Source};
use serde_json::Value;
use std::path::PathBuf;

/// The changes one hook payload means: `Seen` first, then what the event itself says. Nothing at all when the payload
/// names no session. `pid` goes on the `Seen` change only.
pub fn changes_from_hook(body: &Value, pid: Option<i32>) -> Vec<Change> {
    let Some(id) = text(body, "session_id").filter(|id| !id.is_empty()) else { return Vec::new() };
    let key = Key { source: Source::ClaudeCode, id: id.to_owned() };
    let mut changes = vec![Change::Seen {
        key: key.clone(),
        folder: text(body, "cwd").map(PathBuf::from).unwrap_or_default(),
        pid,
        transcript: text(body, "transcript_path").map(PathBuf::from),
    }];
    // `Some(None)`: a known event that adds nothing. `None`: an event this does not know, which changes nothing at all.
    let then = match text(body, "hook_event_name").unwrap_or_default() {
        // The last four say something for the desk only (`desk`).
        "SessionStart" | "SubagentStart" | "SubagentStop" | "PreCompact" | "PostCompact" => Some(None),
        "Interrupt" => Some(Some(Change::Stopped { key })),
        "UserPromptSubmit" => Some(Some(Change::TurnBegan { key })),
        "PreToolUse" => Some(Some(Change::Active { key })),
        "PostToolUse" | "PostToolUseFailure" | "PermissionDenied" => Some(Some(Change::Answered { ask: answered(body), key })),
        "PermissionRequest" => Some(Some(Change::Asked { key, ask: permission_ask(body) })),
        // `idle_prompt` is never an ask: Claude Code sends it 60 s after every Stop, so an ask would nag after every turn.
        // It only lets a session stuck on Working (Esc mid-turn sends no Stop) fall back to Idle.
        // `permission_prompt` repeats the `PermissionRequest` that already asked.
        "Notification" => Some(match text(body, "notification_type") {
            Some("agent_needs_input" | "elicitation_dialog" | "elicitation_url_dialog") => {
                let what = text(body, "message").unwrap_or_default().to_owned();
                Some(Change::Asked { key, ask: Ask { kind: AskKind::Question, what } })
            }
            Some("idle_prompt") => Some(Change::WaitingForInput { key }),
            _ => None,
        }),
        "Stop" => Some(Some(Change::Finished { key, last_said: text(body, "last_assistant_message").map(str::to_owned) })),
        "StopFailure" => Some(Some(Change::Failed { key, error: failure_text(body) })),
        "SessionEnd" => Some(Some(Change::Ended { key })),
        _ => None,
    };
    let Some(then) = then else { return Vec::new() };
    changes.extend(then);
    changes
}

fn text<'a>(body: &'a Value, field: &str) -> Option<&'a str> {
    body.get(field)?.as_str()
}

fn permission_ask(body: &Value) -> Ask {
    let tool = text(body, "tool_name").unwrap_or_default();
    // Claude Code asks for its question tool with a PermissionRequest too; named as the question, its answer (the tool
    // finishing, `answered`) clears it. Named as a tool, it stayed "needs you" after the answer (Colin, 21 Dec).
    if let Some(question) = (tool == "AskUserQuestion").then(|| first_question(body)).flatten() {
        return Ask { kind: AskKind::Question, what: question };
    }
    let input = |field: &str| body.get("tool_input").and_then(|input| text(input, field)).unwrap_or_default().to_owned();
    match tool {
        "Bash" => Ask { kind: AskKind::Run, what: input("command") },
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => Ask { kind: AskKind::Change, what: Some(input("file_path")).filter(|file| !file.is_empty()).unwrap_or_else(|| input("notebook_path")) },
        other => Ask { kind: AskKind::Use, what: other.to_owned() },
    }
}

/// The ask a finished tool answers, as `Asked` would have named it; `None` when the payload does not say enough to tell.
fn answered(body: &Value) -> Option<Ask> {
    if text(body, "tool_name")? == "AskUserQuestion" {
        return Some(Ask { kind: AskKind::Question, what: first_question(body)? });
    }
    let ask = permission_ask(body);
    (ask.kind == AskKind::Use || !ask.what.is_empty()).then_some(ask)
}

/// The question tool's first question.
fn first_question(body: &Value) -> Option<String> {
    Some(body.get("tool_input")?.get("questions")?.get(0)?.get("question")?.as_str()?.to_owned())
}

/// What a failed run says: the person's words when Claude Code sent them, else its short error code.
fn failure_text(body: &Value) -> String {
    ["last_assistant_message", "error"]
        .iter()
        .filter_map(|field| text(body, field))
        .find(|said| !said.is_empty())
        .unwrap_or("The run did not finish.")
        .to_owned()
}

#[cfg(test)]
#[path = "a_claude_code_event_becomes_one_change_tests.rs"]
mod a_claude_code_event_becomes_one_change_tests;

#[cfg(test)]
#[path = "an_esc_mid_turn_falls_back_to_idle_without_a_bubble_tests.rs"]
mod an_esc_mid_turn_falls_back_to_idle_without_a_bubble_tests;
