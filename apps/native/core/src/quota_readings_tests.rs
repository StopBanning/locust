//! Quota readings under one reply (live drive of 3 Dec 2026, build 0c73d98ed): a long Claude Code thread had one reply
//! with 13 near-identical lines, "Claude Code 7-day window 43% used …", one for each minute the quota was read. Claude
//! Code sends a `rate_limit_event` whenever it reads its windows, and the adapter keeps each as a `claude.usage_window`
//! reading (claude-events.ts, `rate_limit_event`). The fold's foot (`activity_trace`) took every one as a notice.
//!
//! Electron at 3f8b2e0b2 draws none of them: a reading is `keptForTheRecord` (missionView.ts:1457), left out of the
//! fold's notices (:3857) and of its counts (:1942). What a person should know is said as a limit, not a reading: a
//! warning ("You've used 80% of your 7-day window", `route.limit_detected` `temporary-rate-limit`) once a run, the newest
//! figure in place (:3801-3830), and a limit reached every time (a-notice-is-said-once.test.ts:89).
use crate::ledger::{Item, Transcript};
use serde_json::{Value, json};

fn event(minute: u32, kind: &str, payload: Value) -> Value {
    json!({
        "schemaVersion": 27,
        "recordType": "mission.event",
        "event": {
            "id": format!("run:{minute}"),
            "runId": "run",
            "sequence": minute,
            "occurredAt": format!("2026-12-03T21:{minute:02}:00.000Z"),
            "sourceAdapter": "claude",
            "type": kind,
            "payload": payload
        }
    })
}

/// Claude Code's reading at `minute`: the same window and figure, read again (claude-events.ts `usageWindowText`).
fn reading(minute: u32, said: &str) -> Value {
    event(minute, "adapter.diagnostic", json!({"code": "claude.usage_window", "level": "info", "terminal": false, "message": said}))
}

const WEEK_43: &str = "7-day window 43% used · resets 2026-12-07T03:00:00.000Z";

/// One reply of a long turn: work, the answer, and `between` while it ran, ended.
fn turn(between: Vec<Value>) -> Transcript {
    let mut events = vec![
        event(1, "run.started", json!({})),
        event(2, "tool.started", json!({"itemId": "a", "toolKind": "read", "name": "Read", "command": "README.md"})),
        event(3, "tool.completed", json!({"itemId": "a", "toolKind": "read", "name": "Read", "command": "README.md", "output": "kept"})),
    ];
    events.extend(between);
    events.push(event(58, "message.delta", json!({"itemId": "m", "operation": "replace", "text": "The README says hi.", "final": true})));
    events.push(event(59, "run.completed", json!({})));
    let mut t = Transcript::default();
    t.apply(events);
    t
}

fn notices(t: &Transcript) -> Vec<String> {
    t.items.iter().filter_map(|i| match i { Item::Trace(trace) => Some(trace), _ => None })
        .flat_map(|trace| trace.notices.iter().map(|n| n.message.clone())).collect()
}

fn limits(t: &Transcript) -> Vec<(String, String)> {
    t.items.iter().filter_map(|i| match i { Item::Limit { kind, text } => Some((kind.clone(), text.clone())), _ => None }).collect()
}

fn drawn(t: &Transcript) -> String {
    format!("{:?}", t.items)
}

#[test]
fn thirteen_readings_that_differ_only_in_time_draw_nothing_under_the_reply() {
    let t = turn((10..23).map(|minute| reading(minute, WEEK_43)).collect());
    assert!(matches!(t.items.iter().find(|i| matches!(i, Item::Trace(_))), Some(_)), "the reply's fold is there");
    assert_eq!(notices(&t), Vec::<String>::new(), "missionView.ts:3857 `if (keptForTheRecord(event.payload.code)) break`");
    assert!(!drawn(&t).contains("window"), "{}", drawn(&t));
    assert!(drawn(&t).contains("The README says hi."), "the answer stays");
    // Nor counted: the fold's line says nothing of them (missionView.ts:1942 filters them from `diagnostics`).
    let Some(Item::Trace(trace)) = t.items.iter().find(|i| matches!(i, Item::Trace(_))) else { unreachable!() };
    assert!(!trace.text().contains("notice"), "{}", trace.text());
}

#[test]
fn a_reading_that_crosses_a_threshold_still_shows_as_its_warning() {
    // Claude Code says a crossed threshold as a `rate_limit_event` whose status is a warning: the adapter writes the
    // limit first, then the reading (claude-events.ts, "EMITTED IN THE ORDER RETURNED"). The warning is said; the readings
    // around it are not.
    let mut between: Vec<Value> = (10..20).map(|minute| reading(minute, WEEK_43)).collect();
    between.push(event(20, "route.limit_detected", json!({"kind": "temporary-rate-limit", "message": "You've used 80% of your 7-day window · resets 2026-12-07T03:00:00.000Z"})));
    between.push(reading(21, "7-day window 80% used · resets 2026-12-07T03:00:00.000Z"));
    between.extend((22..25).map(|minute| reading(minute, "7-day window 80% used · resets 2026-12-07T03:00:00.000Z")));
    let t = turn(between);
    let said = limits(&t);
    assert_eq!(said.len(), 1, "{said:?}");
    assert_eq!(said[0].0, "temporary-rate-limit");
    assert!(said[0].1.contains("80% of your 7-day window"), "{said:?}");
    assert_eq!(notices(&t), Vec::<String>::new());
}

#[test]
fn a_second_threshold_in_the_same_run_replaces_the_first_where_it_stood() {
    // missionView.ts:3818-3826: one usage warning a run, the newest figure, in the first one's place.
    let t = turn(vec![
        reading(10, WEEK_43),
        event(11, "route.limit_detected", json!({"kind": "temporary-rate-limit", "message": "You've used 80% of your 7-day window"})),
        reading(12, "7-day window 80% used"),
        event(13, "route.limit_detected", json!({"kind": "temporary-rate-limit", "message": "You've used 90% of your 7-day window"})),
        reading(14, "7-day window 90% used"),
    ]);
    let said = limits(&t);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].1.contains("90%"), "{said:?}");

    let t_in_place = turn(vec![
        event(11, "route.limit_detected", json!({"kind": "temporary-rate-limit", "message": "You've used 80% of your 7-day window"})),
        event(12, "message.delta", json!({"itemId": "m1", "text": "Working on it.", "final": true})),
        event(13, "route.limit_detected", json!({"kind": "temporary-rate-limit", "message": "You've used 90% of your 7-day window"})),
    ]);
    let limit_pos = t_in_place
        .items
        .iter()
        .position(|i| matches!(i, Item::Limit { text, .. } if text.contains("90%")))
        .expect("90% limit");
    let msg_pos = t_in_place
        .items
        .iter()
        .position(|i| matches!(i, Item::Assistant { text, .. } if text == "Working on it."))
        .expect("intervening message");
    assert!(
        limit_pos < msg_pos,
        "second threshold must replace the first in place, before the message: {:?}",
        t_in_place.items
    );
}

#[test]
fn a_limit_reached_among_the_readings_is_said() {
    // a-notice-is-said-once.test.ts:89 "never hides a limit actually reached".
    let t = turn(vec![
        reading(10, "5-hour window 98% used · resets 2026-12-03T23:00:00.000Z"),
        reading(11, "5-hour window 98% used · resets 2026-12-03T23:00:00.000Z"),
        event(12, "route.limit_detected", json!({"kind": "quota-exhausted", "message": "5-hour window 100% used · resets 2026-12-03T23:00:00.000Z"})),
        reading(13, "5-hour window 100% used · resets 2026-12-03T23:00:00.000Z"),
    ]);
    let said = limits(&t);
    assert_eq!(said.len(), 1, "{said:?}");
    assert_eq!(said[0].0, "quota-exhausted");
    assert_eq!(notices(&t), Vec::<String>::new());
}

// The case "takes nothing else with it" is thread_view_tests.rs:515's; this holds it for a reading in a turn with work.
#[test]
fn leaving_the_readings_out_takes_no_other_remark_with_them() {
    // missionView.ts:3857 breaks for a reading only: the runtime's other remarks still reach the fold's foot.
    let remark = "The model is answering from a fallback region.";
    let t = turn(vec![
        reading(10, WEEK_43),
        event(11, "adapter.diagnostic", json!({"code": "claude.notification", "level": "info", "terminal": false, "message": remark})),
        reading(12, WEEK_43),
    ]);
    // Said once, where Electron says it: a remark made once the work began is a row of the thread where it stands
    // (missionView.ts:3883, 3909), not the foot's; the readings around it still nowhere.
    assert_eq!(notices(&t), Vec::<String>::new());
    let rows = t.items.iter().filter(|i| matches!(i, Item::Note { text, .. } if text == remark)).count();
    assert_eq!(rows, 1, "{}", drawn(&t));
    assert!(!drawn(&t).contains("window"), "{}", drawn(&t));
    // And made before the work, it reaches the foot, the readings still left out.
    let mut t = Transcript::default();
    t.apply(vec![
        event(1, "run.started", json!({})),
        reading(2, WEEK_43),
        event(3, "adapter.diagnostic", json!({"code": "claude.session_warning", "level": "info", "terminal": false, "message": remark})),
        reading(4, WEEK_43),
        event(5, "tool.started", json!({"itemId": "a", "toolKind": "read", "name": "Read", "command": "README.md"})),
        event(6, "tool.completed", json!({"itemId": "a", "toolKind": "read", "name": "Read", "command": "README.md", "output": "kept"})),
        event(7, "run.completed", json!({})),
    ]);
    assert_eq!(notices(&t), vec![remark.to_owned()]);
}

#[test]
fn kept_for_the_record_is_electrons_rule() {
    const MISSION_VIEW: &str = include_str!("../../../desktop/src/renderer/src/missionView.ts");
    assert!(MISSION_VIEW.contains("return /\\.usage_window$/.test(code) || code === 'host.start-timing'"));
    assert!(crate::activity_trace::kept_for_the_record("claude.usage_window"));
    assert!(crate::activity_trace::kept_for_the_record("codex.usage_window"));
    assert!(crate::activity_trace::kept_for_the_record("host.start-timing"));
    assert!(!crate::activity_trace::kept_for_the_record("host.turn_checkpoint"));
    assert!(!crate::activity_trace::kept_for_the_record("claude.notification"));
}
