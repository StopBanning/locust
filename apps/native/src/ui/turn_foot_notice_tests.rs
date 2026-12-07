//! The window's half of the turn foot's notices (Thread.tsx:692-705, `lc-shellnotice`): a finished turn draws under
//! its foot line only the remarks Electron's `buildThread` keeps there (`activity_trace::notice_places`). A remark
//! Antigravity made after the work began is a row of the thread where it stands, never a second row under the foot.
//! Electron's events through `Transcript::apply`, drawn by `message_column`, as `turn_foot_tests` does.
use super::*;
use serde_json::{Value, json};

fn items(rows: &[(&str, Value)]) -> Vec<ledger::Item> {
    let mut t = locust_core::ledger::Transcript::default();
    t.apply(
        rows.iter()
            .enumerate()
            .map(|(i, (kind, payload))| json!({"recordType": "mission.event", "event": {"type": kind, "sequence": i + 1, "sourceAdapter": "antigravity", "occurredAt": format!("2026-12-03T05:00:{:02}.000Z", i), "payload": payload}}))
            .collect(),
    );
    t.items
}

/// The texts and keys drawn for a finished Antigravity turn.
fn drawn(items: Vec<ledger::Item>) -> (String, Vec<String>) {
    let mut s = State::default();
    s.teammates.push(crate::Teammate { id: "tm".into(), name: "Agy".into(), role: "Custom".into(), model: None, runtime: Some("antigravity".into()), folder: Some("C:/work".into()), runs_in: "ask".into(), account: None, busy: false });
    s.conversations.insert("tm".into(), Default::default());
    let mut rt = rune::Runtime::new((s, items), |(s, items), _| message_column(items, "Agy", &Palette::new(true), s), (800.0, 2000.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let all = rt.elements();
    (all.iter().filter_map(|e| e.text.clone()).collect::<Vec<_>>().join("\n"), all.iter().filter_map(|e| e.key.clone()).collect())
}

const AFTER: &str = "Google's service was unavailable for Antigravity's last call, after this answer (code 503). The answer and its changes are kept. If it was not finished, send \"continue\".";
const BEFORE: &str = "Third-party MCP servers are disabled by your organization's policy.";

fn turn(notice_first: bool, level: &str, code: &str, message: &str) -> Vec<ledger::Item> {
    let notice = ("adapter.diagnostic", json!({"level": level, "code": code, "message": message, "terminal": false}));
    let mut rows = vec![("run.started", json!({}))];
    if notice_first { rows.push(notice.clone()); }
    rows.push(("tool.started", json!({"itemId": "t1", "toolKind": "read", "name": "Read", "command": "a.txt", "phase": "started"})));
    rows.push(("tool.completed", json!({"itemId": "t1", "toolKind": "read", "name": "Read", "command": "a.txt", "phase": "completed"})));
    rows.push(("message.delta", json!({"itemId": "m1", "operation": "append", "text": "Read it.", "final": true})));
    if !notice_first { rows.push(notice); }
    rows.push(("run.completed", json!({"process": {"exitCode": 0}})));
    items(&rows)
}

// case: Colin's asks row 44 (Big Brother, a real Antigravity lane report): Electron draws nothing under the foot line of
// the same record. missionView.ts:3883 keeps a remark made once the work began out of `foldNotices`, and
// missionView.test.ts:1500 `shows a notice raised while the work was under way` draws it as a thread row instead.
#[test]
fn a_finished_turn_whose_remark_electron_keeps_off_the_foot_draws_nothing_under_its_foot_line() {
    for (level, code, message) in [
        ("warning", "antigravity.unavailable_after_answer", AFTER),
        ("info", "antigravity.unknown_step", "Unhandled Antigravity transcript line: CORTEX_STEP_TYPE_NEW"),
    ] {
        let (said, keys) = drawn(turn(false, level, code, message));
        // The foot line is drawn (its totals), and nothing under it.
        assert!(keys.iter().any(|k| k.contains("/trace/")), "{keys:?}");
        assert!(!keys.iter().any(|k| k.contains("/notice/")), "{level}: {keys:?}");
        assert!(!said.lines().any(|l| l == "Antigravity"), "{level}: {said}");
        // Said once, as the thread's row where it stands.
        assert_eq!(said.matches(message).count(), 1, "{level}: {said}");
    }
}

// case: missionView.test.ts:3297 `keeps it under the fold when there was work (control)`; Thread.tsx:696-704 draws
// it with its runtime's name before the words.
#[test]
fn a_remark_made_before_the_work_is_still_drawn_under_the_foot_with_its_runtimes_name() {
    let (said, keys) = drawn(turn(true, "warning", "copilot.session_warning", BEFORE));
    assert!(keys.iter().any(|k| k.contains("/notice/")), "{keys:?}");
    assert!(said.lines().any(|l| l == "Antigravity"), "{said}");
    assert_eq!(said.matches(BEFORE).count(), 1, "{said}");
}
