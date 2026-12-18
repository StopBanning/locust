//! A turn's limit card stands above the turn's work, as Electron draws it. missionView.ts `buildThread` pushes the
//! `limit` item while it reads the turn's events (:3805-3836, at 3f8b2e0b2 :3803-3836), and only after that loop the
//! plan (:3972, 3f8b2e0b2 :3958), the steps lines (:4084, 3f8b2e0b2 :4071) and the messages (:4130, 3f8b2e0b2 :4115);
//! Thread.tsx:332 draws `items` in that order. The order is read from Electron's own source here, not restated.
use crate::ledger::{Item, Transcript};
use crate::steps_fold::{thread_pieces, Piece};
use serde_json::{json, Value};

const MISSION_VIEW: &str = include_str!("../../../desktop/src/renderer/src/missionView.ts");
const THREAD: &str = include_str!("../../../desktop/src/renderer/src/components/Thread.tsx");

/// The kinds of a turn's items in the order Electron pushes them: each push's place in `buildThread`.
fn electron_order() -> Vec<&'static str> {
    let build = MISSION_VIEW.find("export function buildThread(").expect("buildThread");
    let body = &MISSION_VIEW[build..];
    let at = |needle: &str| body.find(needle).unwrap_or_else(|| panic!("missionView.ts no longer has {needle:?}"));
    // The limit item is pushed inside the event loop's `route.limit_detected` case.
    let limit_case = at("case 'route.limit_detected': {");
    let limit = limit_case + body[limit_case..].find("type: 'limit',").expect("the limit push");
    let mut kinds = vec![
        ("limit", limit),
        ("plan", at("key: 'plan',")),
        ("steps", at("type: 'steps', details: shown")),
        ("message", at("type: 'agent-message',")),
    ];
    // The steps lines and messages come out of the pieces loop, which starts after the event loop has ended.
    assert!(limit < at("const pieces: Piece[] = ["), "the limit push left the event loop");
    // Thread.tsx draws the items as they come: no sort between buildThread and the screen.
    assert!(THREAD.contains("{items.map((item, index) => {"), "Thread.tsx no longer draws items in order");
    kinds.sort_by_key(|&(_, place)| place);
    kinds.into_iter().map(|(kind, _)| kind).collect()
}

fn event(list: &mut Vec<Value>, kind: &str, payload: Value) {
    let sequence = list.len() as u64 + 1;
    let mut payload = payload;
    payload["evidence"] = json!({ "redacted": false });
    list.push(json!({ "event": {
        "id": format!("evt_{sequence}"), "runId": "run_1", "missionId": "mission_1", "sequence": sequence,
        "occurredAt": "2026-12-17T10:00:00.000Z", "sourceAdapter": "antigravity", "type": kind, "payload": payload,
    } }));
}

/// A turn that (optionally) says something, edits twice, and stops at its quota, as the ledger reads it.
fn stopped_turn(said_first: bool) -> Vec<Item> {
    let mut list = Vec::new();
    event(&mut list, "run.started", json!({ "runtimeThreadId": "thread-1" }));
    if said_first {
        event(&mut list, "message.delta", json!({ "itemId": "m1", "operation": "append", "text": "Tidying the rows now.", "final": true }));
    }
    for id in ["tool_1", "tool_2"] {
        event(&mut list, "tool.started", json!({ "itemId": id, "toolKind": "file_change", "name": "edit_file", "phase": "started" }));
        event(&mut list, "tool.completed", json!({ "itemId": id, "toolKind": "file_change", "name": "edit_file", "phase": "completed" }));
    }
    event(&mut list, "route.limit_detected", json!({ "kind": "quota-exhausted", "message": "Individual quota reached." }));
    event(&mut list, "run.failed", json!({ "message": "Individual quota reached." }));
    let mut transcript = Transcript::default();
    transcript.apply(list);
    transcript.items
}

/// The pieces' kinds, in the order the thread draws them, for the kinds Electron orders.
fn drawn_kinds(items: &[Item]) -> Vec<&'static str> {
    let mut kinds: Vec<&'static str> = thread_pieces(items, false).into_iter().filter_map(|piece| match piece {
        Piece::Steps { .. } => Some("steps"),
        Piece::Item(i) => match &items[i] {
            Item::Limit { .. } => Some("limit"),
            Item::Plan { .. } => Some("plan"),
            Item::Assistant { .. } => Some("message"),
            Item::User(_) => Some("user"),
            _ => None,
        },
    }).collect();
    kinds.dedup();
    kinds
}

/// Each turn's drawn kinds put in Electron's order: the limit at its push's place against the turn's work. The work
/// itself (steps lines and words) keeps the order it happened in, as missionView.ts sorts its pieces by `at`.
fn in_electron_order(kinds: &[&str]) -> Vec<String> {
    let order = electron_order();
    let rank = |kind: &str| order.iter().position(|o| *o == kind).unwrap();
    let work = rank("steps").min(rank("message"));
    kinds.split(|k| *k == "user").map(|turn| {
        let mut sorted = turn.to_vec();
        sorted.sort_by_key(|kind| if *kind == "limit" { rank("limit") } else { work });
        sorted.join(" ")
    }).collect()
}

#[test]
fn electron_pushes_a_turns_limit_card_before_its_steps_and_words() {
    let order = electron_order();
    let limit = order.iter().position(|k| *k == "limit").unwrap();
    for later in ["plan", "steps", "message"] {
        assert!(limit < order.iter().position(|k| *k == later).unwrap(), "{order:?}");
    }
}

#[test]
fn a_turn_stopped_at_its_limit_draws_the_limit_card_above_its_steps() {
    let items = stopped_turn(false);
    let kinds = drawn_kinds(&items);
    assert!(kinds.contains(&"limit") && kinds.contains(&"steps"), "{kinds:?} {items:?}");
    assert_eq!(kinds.split(|k| *k == "user").map(|t| t.join(" ")).collect::<Vec<_>>(), in_electron_order(&kinds));
    assert_eq!(kinds, ["limit", "steps"]);
}

#[test]
fn the_limit_card_stands_above_what_the_turn_said_before_its_steps_too() {
    let items = stopped_turn(true);
    let kinds = drawn_kinds(&items);
    assert_eq!(kinds.split(|k| *k == "user").map(|t| t.join(" ")).collect::<Vec<_>>(), in_electron_order(&kinds));
    assert_eq!(kinds, ["limit", "message", "steps"]);
}

#[test]
fn a_later_turns_limit_card_stays_in_its_own_turn() {
    let mut items = vec![Item::User("Tidy the receipt rows.".into())];
    items.extend(stopped_turn(false).into_iter().filter(|item| !matches!(item, Item::Limit { .. } | Item::Note { .. })));
    items.push(Item::User("Carry on.".into()));
    items.extend(stopped_turn(false));
    let kinds = drawn_kinds(&items);
    assert_eq!(kinds, ["user", "steps", "user", "limit", "steps"], "{items:?}");
}
