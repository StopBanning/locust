//! Round 34 Track A piece 2 (row 50, the ExitPlanMode plan card): a plan Claude Code proposed with ExitPlanMode is the
//! turn's answer, drawn as the plain numbered list beside the face (ThreadItems.tsx:767 at 3f8b2e0b2, `<ol
//! className="lc-plan is-answer">` with no PLAN head and no markers), even when the turn read files first. Electron
//! decides the answer by `planMode && item.touchedNothing` (Thread.tsx:408, :424); Claude Code's own plan mode reads
//! files before it proposes, so the proposal itself says the plan is the answer. A plan that was not proposed, in a
//! turn that read files, keeps its card (`.lc-plancard`, ThreadItems.tsx:791) as before.
use super::*;
use serde_json::{Value, json};
use std::path::PathBuf;

const FIRST: &str = "Read fetch.ts and its tests";
const SECOND: &str = "Wrap the call in three tries with backoff";

/// A finished Claude Code turn that read a file and then sent its plan, through the ledger's events.
fn turn(proposed: bool) -> Vec<ledger::Item> {
    let mut plan = json!({"itemId": "toolu_plan", "plan": [{"step": FIRST, "status": "pending"}, {"step": SECOND, "status": "pending"}], "final": false});
    if proposed {
        plan["proposed"] = json!(true);
    }
    let rows: Vec<(&str, Value)> = vec![
        ("run.started", json!({})),
        ("tool.started", json!({"itemId": "toolu_read", "name": "Read", "command": "fetch.ts", "phase": "started"})),
        ("tool.completed", json!({"itemId": "toolu_read", "name": "Read", "command": "fetch.ts", "phase": "completed"})),
        ("plan.updated", plan),
        ("run.completed", json!({"process": {"exitCode": 0}})),
    ];
    let mut t = locust_core::ledger::Transcript::default();
    t.apply(
        rows.iter()
            .enumerate()
            .map(|(i, (kind, payload))| json!({"recordType": "mission.event", "event": {"type": kind, "sequence": i + 1, "occurredAt": "2026-12-08T04:00:00.000Z", "payload": payload}}))
            .collect(),
    );
    t.items
}

fn keys(items: Vec<ledger::Item>) -> Vec<String> {
    let mut s = State::default();
    s.teammates.push(crate::Teammate { id: "tm".into(), name: "Ada".into(), role: "Custom".into(), model: None, runtime: Some("claude".into()), folder: None, runs_in: "plan".into(), account: None, busy: false });
    s.conversations.insert("tm".into(), Default::default());
    let header = s.teammates[0].clone();
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header,
        conversation: Conversation { conversation_id: Some("mission_plan".into()), turns: Vec::new() },
        items,
        dir: PathBuf::new(),
        worker: None,
        snapshot: ledger::Snapshot { turn_metas: vec![ledger::Metadata { mission_id: "mission_plan".into(), ..Default::default() }], ..Default::default() },
        due: 0.0,
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    });
    let mut rt = rune::Runtime::new(s, |s, _| message_column(&s.ledger.as_ref().unwrap().items, "Ada", &Palette::new(true), s), (800.0, 1600.0), rune::Env::new(true, 1.0));
    for _ in 0..3 {
        rt.frame(0.05);
    }
    rt.elements().into_iter().filter_map(|e| e.key).collect()
}

fn answer(keys: &[String]) -> bool {
    keys.iter().any(|k| k.contains("/plan-answer"))
}

fn card(keys: &[String]) -> bool {
    keys.iter().any(|k| k.ends_with("/plan-head-word"))
}

#[test]
fn a_proposed_plan_is_the_numbered_answer_even_when_the_turn_read_files() {
    let drawn = keys(turn(true));
    assert!(answer(&drawn), "the plain numbered list: {drawn:?}");
    assert!(!card(&drawn), "no PLAN card: {drawn:?}");
    assert!(!drawn.iter().any(|k| k.contains("/plan-marker/")), "no step markers: {drawn:?}");
    assert!(drawn.iter().any(|k| k.ends_with("/plan-ordinal/1")), "numbered: {drawn:?}");
}

#[test]
fn a_plan_not_proposed_in_a_turn_that_read_files_keeps_its_card() {
    let drawn = keys(turn(false));
    assert!(card(&drawn), "the PLAN card: {drawn:?}");
    assert!(!answer(&drawn), "{drawn:?}");
}

/// While the turn is still running, the live line's "step N of M" is the plan's control unless the whole plan is on screen
/// as a card (ThreadItems.tsx:1139, :933-949). A plan that is the answer is not that card, so the live line keeps its
/// control (the pick at messages.rs's `full_plan` skips the answer).
#[test]
fn a_proposed_plan_in_a_running_turn_is_the_answer_not_the_live_whole_plan() {
    let mut s = tests_live_state();
    let live = s.ledger.as_mut().unwrap().snapshot.live.as_mut().unwrap();
    live.detail = Some("step 1 of 1".into());
    live.plan = Some(vec![locust_core::thread_view::PlanStepView { text: FIRST.into(), state: "pending" }]);
    let mut items = vec![ledger::Item::User("Plan the retry".into())];
    items.extend(turn(true).into_iter().filter(|item| matches!(item, ledger::Item::Plan { .. })));
    s.ledger.as_mut().unwrap().items = items;
    let mut rt = rune::Runtime::new(s, |s, _| message_column(&s.ledger.as_ref().unwrap().items, "Ada", &Palette::new(true), s), (800.0, 1600.0), rune::Env::new(true, 1.0));
    for _ in 0..8 {
        rt.frame(0.05);
    }
    let drawn: Vec<String> = rt.elements().into_iter().filter_map(|e| e.key).collect();
    assert!(answer(&drawn), "the proposed plan is the numbered answer: {drawn:?}");
    assert!(!drawn.iter().any(|k| k == "live-whole-plan"), "not also the live whole-plan card: {drawn:?}");
    // The plain step and the control share the key `live-step-peek`; only the control has its chevron.
    assert!(drawn.iter().any(|k| k == "live-step-peek-chevron"), "the live line keeps the plan's control: {drawn:?}");
}
