//! Which runtime remarks reach a finished turn's foot (missionView.ts `buildThread`, its `adapter.diagnostic` case
//! 3838-3917, `foldNotices` 3374 and 4162): only a remark made before the work began, or a record the adapter does
//! not know, and each sentence once. Anything said once the work is under way is a row of the thread where it stands,
//! never the foot. Electron's events through `Transcript::apply`, as the window reads a turn.
use super::*;
use crate::ledger::Transcript;
use serde_json::json;

fn event(seq: u64, kind: &str, payload: Value) -> Value {
    json!({"id": format!("e{seq}"), "sequence": seq, "runId": "run_1", "missionId": "mission_1", "sourceAdapter": "antigravity",
        "occurredAt": chrono::DateTime::from_timestamp_millis(1_700_000_000_000 + seq as i64 * 1000).unwrap().to_rfc3339(),
        "type": kind, "payload": payload})
}

fn notice(seq: u64, level: &str, code: &str, message: &str) -> Value {
    event(seq, "adapter.diagnostic", json!({"level": level, "code": code, "message": message, "terminal": false}))
}

fn read_tool(seq: u64, id: &str) -> Vec<Value> {
    vec![
        event(seq, "tool.started", json!({"itemId": id, "toolKind": "read", "name": "Read", "command": "a.txt", "phase": "started"})),
        event(seq + 1, "tool.completed", json!({"itemId": id, "toolKind": "read", "name": "Read", "command": "a.txt", "phase": "completed"})),
    ]
}

/// A finished turn: run.started, then `body`, then run.completed.
fn turn(body: Vec<Value>) -> Transcript {
    let mut all = vec![event(1, "run.started", json!({}))];
    all.extend(body);
    let last = all.iter().filter_map(|e| e["sequence"].as_u64()).max().unwrap_or(1);
    all.push(event(last + 1, "run.completed", json!({})));
    let mut t = Transcript::default();
    t.apply(all.into_iter().map(|e| json!({"recordType": "mission.event", "event": e})).collect());
    t
}

fn foot(t: &Transcript) -> Vec<String> {
    t.items.iter().filter_map(|i| match i { Item::Trace(trace) => Some(trace.notices.iter().map(|n| n.message.clone())), _ => None }).flatten().collect()
}

fn rows(t: &Transcript, words: &str) -> usize {
    t.items.iter().filter(|i| matches!(i, Item::Note { text, .. } if text.contains(words))).count()
}

const SKILLS_LIKE: &str = "The model is answering from a fallback region.";
const AFTER: &str = "Google's service was unavailable for Antigravity's last call, after this answer (code 503). The answer and its changes are kept. If it was not finished, send \"continue\".";

// case: missionView.test.ts:1500 `shows a notice raised while the work was under way` (and missionView.ts:3883: once
// the work began, only an unknown record goes under the foot)
#[test]
fn a_remark_made_once_the_work_began_is_a_row_of_the_thread_never_the_foot() {
    let mut body = read_tool(2, "t1");
    body.push(notice(4, "warning", "antigravity.unavailable_after_answer", AFTER));
    let t = turn(body);
    assert!(foot(&t).is_empty(), "{:?}", t.items);
    assert_eq!(rows(&t, "unavailable for Antigravity's last call"), 1, "{:?}", t.items);
}

// case: missionView.ts:3909 (`items.push({type: 'diagnostic', level})` at any level) and ThreadItems.tsx:1456 (an
// info line is `lc-tone-muted`): a note made once the work began is a row too, not lost with the foot
#[test]
fn a_note_made_once_the_work_began_is_a_quiet_row_of_the_thread_not_the_foot() {
    let unknown_step = "Unhandled Antigravity transcript line: CORTEX_STEP_TYPE_NEW";
    let mut body = read_tool(2, "t1");
    body.push(notice(4, "info", "antigravity.unknown_step", unknown_step));
    let t = turn(body);
    assert!(foot(&t).is_empty(), "{:?}", t.items);
    assert!(t.items.iter().any(|i| matches!(i, Item::Note { level, text } if level == "info" && text == unknown_step)), "{:?}", t.items);
}

// case: missionView.test.ts:3297 `keeps it under the fold when there was work (control)`
#[test]
fn a_remark_made_before_the_work_is_still_under_the_foot() {
    let mut body = vec![notice(2, "warning", "copilot.session_warning", SKILLS_LIKE)];
    body.extend(read_tool(3, "t1"));
    let t = turn(body);
    assert_eq!(foot(&t), [SKILLS_LIKE]);
    assert_eq!(rows(&t, SKILLS_LIKE), 0);
}

// case: missionView.ts:3618-3621 `A turn opening is not work yet`, missionView.test.ts:1442 (Codex's real shape: the
// turn opens, THEN the setup notice arrives)
#[test]
fn a_turn_opening_is_not_work_yet() {
    let mut body = vec![event(2, "step.started", json!({"stepKind": "turn"})), notice(3, "warning", "codex.item_notice", SKILLS_LIKE)];
    body.extend(read_tool(4, "t1"));
    assert_eq!(foot(&turn(body)), [SKILLS_LIKE]);
    // Any other step is: what is said after it is the thread's.
    let mut body = vec![event(2, "step.started", json!({"stepKind": "tool", "itemId": "s1"})), notice(3, "warning", "codex.item_notice", SKILLS_LIKE)];
    body.extend(read_tool(4, "t1"));
    let t = turn(body);
    assert!(foot(&t).is_empty(), "{:?}", t.items);
    assert_eq!(rows(&t, SKILLS_LIKE), 1);
}

// case: missionView.ts:3700-3726 (a thought with words, or of a second or more, begins the work; Antigravity CLI
// reports a step only once it ends, 0.542) and 3795 (`plan.updated` begins it)
#[test]
fn a_thought_or_a_plan_begins_the_work() {
    for opened in [
        event(2, "step.completed", json!({"stepKind": "reasoning", "itemId": "r1", "durationMs": 4000})),
        event(2, "step.completed", json!({"stepKind": "reasoning", "itemId": "r1", "message": "Read the file first."})),
        event(2, "plan.updated", json!({"plan": [{"step": "Read a.txt", "status": "in_progress"}]})),
    ] {
        let mut body = vec![opened, notice(3, "warning", "antigravity.denied_actions", SKILLS_LIKE)];
        body.extend(read_tool(4, "t1"));
        let t = turn(body);
        assert!(foot(&t).is_empty(), "{:?}", t.items);
    }
    // A wordless thought under a second is not work (0.571): its remark stays under the foot.
    let mut body = vec![event(2, "step.completed", json!({"stepKind": "reasoning", "itemId": "r1", "durationMs": 200})), notice(3, "warning", "codex.item_notice", SKILLS_LIKE)];
    body.extend(read_tool(4, "t1"));
    assert_eq!(foot(&turn(body)), [SKILLS_LIKE]);
}

// case: missionView.ts:3386-3404 (`byHelper`: a helper's call goes under the helper's row and does not start the
// thread's work)
#[test]
fn a_helpers_call_does_not_begin_the_work() {
    let places = notice_places(&[
        event(1, "run.started", json!({})),
        event(2, "tool.started", json!({"itemId": "c1", "parentItemId": "h1", "name": "Read", "command": "a.txt"})),
        notice(3, "warning", "codex.item_notice", SKILLS_LIKE),
        event(4, "tool.started", json!({"itemId": "t1", "name": "Read", "command": "a.txt"})),
        notice(5, "warning", "codex.item_notice", "The sandbox was reset."),
    ]);
    assert_eq!(places[2], NoticePlace::Foot);
    assert_eq!(places[4], NoticePlace::Thread);
}

// case: missionView.ts:3877-3879 `SAID ONCE A TURN (0.571): the same sentence again adds nothing`
#[test]
fn a_sentence_is_said_once_a_turn_however_its_spacing_and_case_came_out() {
    let mut body = vec![notice(2, "warning", "codex.item_notice", SKILLS_LIKE), notice(3, "warning", "codex.item_notice", "the model is  answering from a FALLBACK region.")];
    body.extend(read_tool(4, "t1"));
    assert_eq!(foot(&turn(body)), [SKILLS_LIKE]);
    // An unknown record said again after the work began is the same sentence: still once.
    let rec = "Unhandled Antigravity CLI record: heartbeat";
    let mut body = vec![notice(2, "info", "antigravity.unknown_event", rec)];
    body.extend(read_tool(3, "t1"));
    body.push(notice(5, "info", "antigravity.unknown_event", rec));
    assert_eq!(foot(&turn(body)), [rec]);
}

// case: missionView.ts:3879 (`items.some(held => held.type === 'diagnostic' && noticeKey(held.message) === sentence)`):
// a sentence the thread already said as a row is not said again under the foot
#[test]
fn a_sentence_the_thread_already_said_is_not_said_under_the_foot() {
    let rec = "Unhandled Antigravity CLI record: heartbeat";
    let mut body = read_tool(2, "t1");
    body.push(notice(4, "warning", "antigravity.rereading", rec));
    body.push(notice(5, "info", "antigravity.unknown_event", rec));
    let t = turn(body);
    assert!(foot(&t).is_empty(), "{:?}", t.items);
    assert_eq!(rows(&t, rec), 1);
}

// case: missionView.ts:3883 (`.runtime_error|.notification|.context_compacted` get through before any work, as rows)
// with missionView.test.ts:1449 `shows a run in trouble even before any tool has run`
#[test]
fn the_run_in_trouble_before_any_work_is_a_row_not_the_foot() {
    let mut body = vec![notice(2, "error", "codex.runtime_error", "Reconnecting... 2/5")];
    body.extend(read_tool(3, "t1"));
    let t = turn(body);
    assert!(foot(&t).is_empty(), "{:?}", t.items);
    assert_eq!(rows(&t, "Reconnecting"), 1);
}

// case: missionView.ts:3904-3908 (a quota failure's line, said by its limit card): never the thread's row, and as it
// came after the work, never the foot's either
#[test]
fn a_sentence_a_limit_card_says_is_neither_a_row_nor_under_the_foot() {
    let words = "You've hit your usage limit. Try again at 5pm.";
    let mut body = read_tool(2, "t1");
    body.push(event(4, "route.limit_detected", json!({"kind": "quota-exhausted", "message": words})));
    body.push(notice(5, "error", "antigravity.provider_error", words));
    let t = turn(body);
    assert!(foot(&t).is_empty(), "{:?}", t.items);
    assert_eq!(rows(&t, "usage limit"), 0, "{:?}", t.items);
}

// case: missionView.ts:3863-3866 (the host's receipts are said after the turn, never as remarks) and 3856
// (`keptForTheRecord`)
#[test]
fn the_hosts_receipts_and_records_kept_are_never_remarks() {
    let places = notice_places(&[
        notice(1, "info", "host.turn_checkpoint", "Saved this turn on the teammate's branch."),
        notice(2, "info", "host.start-timing", "Started in 6.1 s."),
        notice(3, "info", "claude.usage_window", "7-day window 43% used"),
    ]);
    assert_eq!(places, [NoticePlace::Nowhere; 3]);
}

// case: missionView.ts:695, 736 and Thread.tsx:1289 (`buildThread(turn.events, ...)`: one walk per turn, so
// `workBegan` (3373) and the said-once keys start over with each turn): a remark made before the second turn's work is
// that turn's foot notice, not a thread row because the first turn worked
#[test]
fn a_remark_made_before_a_later_turns_work_is_under_that_turns_foot() {
    let mut all = vec![event(1, "run.started", json!({}))];
    all.extend(read_tool(2, "t1"));
    all.push(event(4, "run.completed", json!({})));
    all.push(event(5, "run.started", json!({})));
    all.push(notice(6, "warning", "copilot.session_warning", SKILLS_LIKE));
    all.extend(read_tool(7, "t2"));
    all.push(event(9, "run.completed", json!({})));
    let mut t = Transcript::default();
    t.apply(all.into_iter().map(|e| json!({"recordType": "mission.event", "event": e})).collect());
    assert_eq!(rows(&t, SKILLS_LIKE), 0, "{:?}", t.items);
    assert_eq!(foot(&t), [SKILLS_LIKE], "{:?}", t.items);
}

// case: missionView.ts:3877-3879 (`noticeKey` against the thread's rows): the walk itself places a sentence the thread
// already said nowhere, so no later reader of the places draws it twice
#[test]
fn the_walk_places_a_sentence_the_thread_already_said_nowhere() {
    let mut events = vec![event(1, "run.started", json!({}))];
    events.extend(read_tool(2, "t1"));
    events.push(notice(4, "info", "antigravity.unknown_step", "Unhandled Antigravity transcript line: X"));
    events.push(notice(5, "info", "antigravity.unknown_step", "Unhandled Antigravity transcript line: X"));
    let places = notice_places(&events);
    assert_eq!(&places[3..], [NoticePlace::Thread, NoticePlace::Nowhere]);
}

// case: missionView.ts:3904-3908 (`limitSaid`): the walk places a sentence its limit card already says nowhere
#[test]
fn the_walk_places_a_sentence_its_limit_card_says_nowhere() {
    let words = "You've hit your usage limit. Try again at 5pm.";
    let mut events = vec![event(1, "run.started", json!({}))];
    events.extend(read_tool(2, "t1"));
    events.push(event(4, "route.limit_detected", json!({"kind": "quota-exhausted", "message": words})));
    events.push(notice(5, "warning", "claude.notification", words));
    assert_eq!(notice_places(&events)[4], NoticePlace::Nowhere);
}
