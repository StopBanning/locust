//! A Codex Plan turn in its own plan collaboration mode, as Codex 0.174.0 answered on the Mac (round 34 Track A piece 0,
//! the Locust chat's recording of #130): the plan comes as an item, not as an agent message and not as
//! `turn/plan/updated`: `item/started` (type `plan`), `item/plan/delta` `{threadId, turnId, itemId, delta}`, then
//! `item/completed` `{item: {type: "plan", id, text, startedAtMs, completedAtMs}}` with the whole plan as Markdown in
//! `text`. Then `thread/tokenUsage/updated`, `account/rateLimits/updated` and `thread/status/changed {status: {type:
//! "idle"}}`, and no `turn/completed`.
//!
//! Electron sends no collaboration mode: its Plan turn is told PLAN FIRST (codex-mission.ts:2991) and answers with the
//! plan as its agent message, the reply the person reads (app-server-events.ts drops a `plan` item, 402-404, since it
//! never gets one). So here the plan item is that reply, and a thread that goes idle after it ends the turn.
use super::codex_stand_in::*;
use super::*;

const PLAN: &str = "1. Read `hello.py` and find where it prints.\n2. Add a `--shout` flag with argparse.\n3. Print in capitals when it is set.";

fn notice(method: &str, params: Value) -> Value {
    json!({"send": {"jsonrpc": "2.0", "method": method, "params": params}})
}

fn plan_turn() -> Turn {
    let mut turn = turn_in(Mode::Plan);
    turn.model = Some("gpt-5.5".into());
    turn
}

/// The text the person reads: the message's deltas, the last whole one replacing what streamed before it.
fn reply(events: &[Event]) -> String {
    let mut said = String::new();
    for e in of(events, "message.delta") {
        let text = e.payload["text"].as_str().unwrap_or_default();
        if e.payload["operation"] == "replace" {
            said = text.to_owned();
        } else {
            said.push_str(text);
        }
    }
    said
}

#[test]
fn codexs_plan_item_is_the_reply_and_the_thread_going_idle_after_it_ends_the_turn() {
    let thread = "thread_9";
    let (codex, _told) = stand_in(json!({"turn/start": [
        {"result": {"turn": {"id": "turn_1"}}},
        notice("turn/started", json!({"threadId": thread, "turn": {"id": "turn_1", "status": "inProgress", "items": []}})),
        notice("item/started", json!({"threadId": thread, "turnId": "turn_1", "item": {"type": "plan", "id": "plan_1", "text": ""}})),
        notice("item/plan/delta", json!({"threadId": thread, "turnId": "turn_1", "itemId": "plan_1", "delta": "1. Read `hello.py` and find where it prints.\n"})),
        notice("item/plan/delta", json!({"threadId": thread, "turnId": "turn_1", "itemId": "plan_1", "delta": "2. Add a `--shout` flag with argparse.\n"})),
        notice("item/plan/delta", json!({"threadId": thread, "turnId": "turn_1", "itemId": "plan_1", "delta": "3. Print in capitals when it is set."})),
        notice("item/completed", json!({"threadId": thread, "turnId": "turn_1", "item": {"type": "plan", "id": "plan_1", "text": PLAN, "startedAtMs": 1, "completedAtMs": 2}})),
        notice("thread/tokenUsage/updated", json!({"threadId": thread, "turnId": "turn_1", "tokenUsage": {"total": {"inputTokens": 900, "outputTokens": 80, "totalTokens": 980}, "last": {"inputTokens": 900, "outputTokens": 80, "totalTokens": 980}, "modelContextWindow": 200000}})),
        notice("account/rateLimits/updated", json!({"rateLimits": {"primary": {"usedPercent": 3, "windowDurationMins": 300}}})),
        notice("thread/status/changed", json!({"threadId": thread, "status": {"type": "idle"}}))
    ]}));
    let mut codex = codex.with_plan_fallback(Some("count the files, told to plan".into()));
    codex.start(&plan_turn()).unwrap();
    let events = to_the_end(&mut codex);
    assert_eq!(events.last().map(|e| e.kind.as_str()), Some("run.completed"), "{:?}", kinds(&events));
    assert_eq!(reply(&events), PLAN, "the plan is what the person reads: {:?}", kinds(&events));
    let last_said = of(&events, "message.delta").into_iter().last().expect("a reply");
    assert_eq!((last_said.payload["operation"].as_str(), last_said.payload["final"].as_bool()), (Some("replace"), Some(true)));
    assert_eq!(of(&events, "run.completed").len(), 1);
}

#[test]
fn a_thread_that_goes_idle_with_no_plan_item_waits_for_its_turn_to_complete() {
    let thread = "thread_9";
    let (mut codex, _told) = turn_with(&[
        ("turn/started", json!({"threadId": thread, "turn": {"id": "turn_1"}})),
        ("thread/status/changed", json!({"threadId": thread, "status": {"type": "idle"}})),
        ("item/completed", json!({"threadId": thread, "turnId": "turn_1", "item": {"type": "agentMessage", "id": "msg_1", "text": "Done."}})),
        ("turn/completed", json!({"threadId": thread, "turn": {"id": "turn_1", "status": "completed"}})),
    ]);
    let events = to_the_end(&mut codex);
    assert_eq!(reply(&events), "Done.", "{:?}", kinds(&events));
    assert_eq!(of(&events, "run.completed").len(), 1, "{:?}", kinds(&events));
}
