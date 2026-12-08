// Round 34 Track A piece 2 (row 50): a plan Claude Code proposed (ExitPlanMode, `"proposed": true` on its
// `plan.updated`) is carried on its Item::Plan, through Transcript::apply and through the window's Session::poll, which
// rebuilds each turn's plan. The latest update decides: a to-do list that replaces it is not proposed.
use super::*;

const STEPS: &str = "Read `fetch.ts` and its tests";

fn plan(proposed: Option<bool>) -> Value {
    let mut payload = json!({"itemId": "toolu_plan", "plan": [{"step": STEPS, "status": "pending"}, {"step": "Add retries", "status": "pending"}], "final": false});
    if let Some(proposed) = proposed {
        payload["proposed"] = json!(proposed);
    }
    payload
}

/// A turn that read a file and then sent each of `plans`.
fn turn(id: &str, after: Option<&str>, plans: &[Value]) -> Vec<Value> {
    let mut created = created(id, "Plan the retries");
    created["metadata"]["runtime"] = json!("claude");
    if let Some(parent) = after {
        created["metadata"]["continuesFrom"] = json!({"missionId": parent});
    }
    let mut records = vec![
        created,
        event(1, "run.started", json!({})),
        event(2, "tool.started", json!({"itemId": "toolu_read", "name": "Read", "command": "fetch.ts", "phase": "started"})),
        event(3, "tool.completed", json!({"itemId": "toolu_read", "name": "Read", "command": "fetch.ts", "phase": "completed"})),
    ];
    for (n, plan) in plans.iter().enumerate() {
        records.push(event(4 + n as u64, "plan.updated", plan.clone()));
    }
    records.push(event(20, "run.completed", json!({})));
    records
}

fn proposed_of(items: &[Item]) -> Vec<bool> {
    items.iter().filter_map(|item| match item {
        Item::Plan { proposed, .. } => Some(*proposed),
        _ => None,
    }).collect()
}

fn applied(records: Vec<Value>) -> Vec<bool> {
    let mut transcript = Transcript::default();
    transcript.apply(records);
    proposed_of(&transcript.items)
}

#[test]
fn a_proposed_plan_is_carried_on_its_item_and_a_todo_list_that_replaces_it_is_not() {
    assert_eq!(applied(turn("m", None, &[plan(Some(true))])), [true], "ExitPlanMode's plan");
    assert_eq!(applied(turn("m", None, &[plan(None)])), [false], "a plan with no mark");
    assert_eq!(applied(turn("m", None, &[plan(Some(false))])), [false]);
    assert_eq!(applied(turn("m", None, &[plan(Some(true)), plan(None)])), [false], "the latest update decides");
}

#[test]
fn the_windows_poll_keeps_each_turns_proposed_plan_proposed() {
    let temp = Temp::new();
    write(&temp.path("turn_1"), &turn("turn_1", None, &[plan(None)]));
    let second = json!({"itemId": "toolu_plan2", "plan": [{"step": "Rename the flag", "status": "pending"}], "final": false, "proposed": true});
    write(&temp.path("turn_2"), &turn("turn_2", Some("turn_1"), &[second]));
    let snapshot = Session::new(temp.0.clone(), "turn_2".to_owned()).poll().unwrap();
    assert_eq!(proposed_of(&snapshot.items), [false, true], "{:?}", snapshot.items);
}
