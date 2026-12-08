//! Round 34 Track A piece 2 (row 50, the ExitPlanMode plan card): the plan Claude Code proposes with ExitPlanMode is
//! marked `"proposed": true` on its `plan.updated` payload (the field the round names), so the window can draw it as
//! the answer even when the turn read files. A to-do list TaskCreate / TaskUpdate keep is work with states, and is
//! never marked. Input shapes as claude_own_tools_events_tests.rs gives them (Claude Code 2.1.336).
use super::ClaudeNormalizer;
use serde_json::{Value, json};

fn called(n: &mut ClaudeNormalizer, id: &str, name: &str, input: Value) -> Vec<super::Event> {
    n.accept(&json!({"type":"assistant","message":{"id":format!("msg_{id}"),"content":[{"type":"tool_use","id":id,"name":name,"input":input}]}}))
}

fn plan_update(events: &[super::Event]) -> &super::Event {
    let plans: Vec<_> = events.iter().filter(|e| e.kind == "plan.updated").collect();
    assert_eq!(plans.len(), 1, "{:?}", events.iter().map(|e| (&e.kind, &e.payload)).collect::<Vec<_>>());
    plans[0]
}

#[test]
fn exit_plan_modes_plan_is_marked_proposed_and_a_todo_list_is_not() {
    let mut n = ClaudeNormalizer::default();
    n.accept(&json!({"type":"system","subtype":"init","session_id":"s"}));
    // The turn read a file first, as a plan-mode turn usually does.
    n.accept(&json!({"type":"assistant","message":{"id":"msg_r","content":[{"type":"tool_use","id":"toolu_read","name":"Read","input":{"file_path":"/work/fetch.ts"}}]}}));
    n.accept(&json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"toolu_read","content":"export {}","is_error":false}]}}));
    let proposed = called(&mut n, "toolu_plan", "ExitPlanMode", json!({"plan": "## Steps\n1. Read `fetch.ts`\n2. Add retries"}));
    assert_eq!(plan_update(&proposed).payload["proposed"], json!(true), "{:?}", plan_update(&proposed).payload);

    let todo = called(&mut n, "toolu_t1", "TaskCreate", json!({"subject": "Read fetch.ts", "description": "Find the call"}));
    assert_ne!(plan_update(&todo).payload["proposed"], json!(true), "{:?}", plan_update(&todo).payload);
    let updated = called(&mut n, "toolu_t2", "TaskUpdate", json!({"taskId": "1", "status": "in_progress"}));
    assert_ne!(plan_update(&updated).payload["proposed"], json!(true), "{:?}", plan_update(&updated).payload);
}
