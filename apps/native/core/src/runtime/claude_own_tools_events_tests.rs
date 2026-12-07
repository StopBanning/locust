//! Claude Code's own plan and to-do tools in its event stream (round 32 piece 2, Colin's ask 50, 7 Dec 2026).
//! ExitPlanMode's `plan` input IS the plan: it becomes the turn's `plan.updated` steps, the way Codex's
//! `turn/plan/updated` does, with no tool row of its own, and Locust's denial of it (nothing runs) is not said as a
//! refusal. TaskCreate / TaskUpdate (which replaced TodoWrite in Claude Code 2.1.x) keep the same steps current.
//! Input shapes: ExitPlanMode `{plan}` as the round states it; TaskCreate `{subject, description}`, TaskUpdate
//! `{taskId, status}` with `pending | in_progress | completed | deleted`, and TaskCreate's result "Task #N created
//! successfully", as Claude Code 2.1.336's tool schemas give them.
use super::ClaudeNormalizer;
use serde_json::{Value, json};

fn kinds(events: &[super::Event]) -> Vec<&str> {
    events.iter().map(|e| e.kind.as_str()).collect()
}

fn started(n: &mut ClaudeNormalizer, id: &str, name: &str) -> Vec<super::Event> {
    n.accept(&json!({"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":id,"name":name}}}))
}

fn called(n: &mut ClaudeNormalizer, id: &str, name: &str, input: Value) -> Vec<super::Event> {
    n.accept(&json!({"type":"assistant","message":{"id":"msg_1","content":[{"type":"tool_use","id":id,"name":name,"input":input}]}}))
}

fn answered(n: &mut ClaudeNormalizer, id: &str, said: &str, is_error: bool) -> Vec<super::Event> {
    n.accept(&json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":id,"content":said,"is_error":is_error}]}}))
}

fn steps(event: &super::Event) -> Vec<(String, String)> {
    assert_eq!(event.kind, "plan.updated", "{:?}", event.payload);
    event.payload["plan"].as_array().unwrap().iter().map(|s| (s["step"].as_str().unwrap().to_owned(), s["status"].as_str().unwrap().to_owned())).collect()
}

const PLAN: &str = "# Add retries to the fetch helper\n\nThe helper gives up on the first failure.\n\n## Steps\n1. Read `fetch.ts` and its tests\n2. Wrap the call in three tries with backoff\n3. Add a test that fails twice, then passes\n\n## Risks\n- Callers that expect one try";

#[test]
fn exit_plan_modes_plan_is_the_turns_numbered_steps_and_never_a_tool_row() {
    let mut n = ClaudeNormalizer::default();
    n.accept(&json!({"type":"system","subtype":"init","session_id":"s"}));
    assert!(started(&mut n, "toolu_plan", "ExitPlanMode").is_empty(), "no tool row opens for the plan");
    let shown = called(&mut n, "toolu_plan", "ExitPlanMode", json!({"plan": PLAN}));
    assert_eq!(kinds(&shown), vec!["plan.updated"], "{:?}", shown.iter().map(|e| &e.payload).collect::<Vec<_>>());
    assert_eq!(
        steps(&shown[0]),
        vec![
            ("Read `fetch.ts` and its tests".to_owned(), "pending".to_owned()),
            ("Wrap the call in three tries with backoff".to_owned(), "pending".to_owned()),
            ("Add a test that fails twice, then passes".to_owned(), "pending".to_owned()),
        ]
    );
    // Locust denied it through the bridge so nothing runs: no row closes, and the turn's end does not call it refused.
    assert!(answered(&mut n, "toolu_plan", "The person reads this and decides.", true).is_empty());
    let end = n.accept(&json!({"type":"result","subtype":"success","is_error":false,"result":"",
        "permission_denials":[{"tool_name":"ExitPlanMode","tool_use_id":"toolu_plan","tool_input":{"plan": PLAN}}]}));
    assert!(!end.iter().any(|e| e.payload.to_string().contains("ExitPlanMode")), "{:?}", end.iter().map(|e| &e.payload).collect::<Vec<_>>());
}

#[test]
fn a_plan_with_no_numbered_steps_reads_its_bullets_then_its_lines() {
    let mut n = ClaudeNormalizer::default();
    let bullets = called(&mut n, "toolu_a", "ExitPlanMode", json!({"plan": "## Plan\n- Read the config\n- Rename the flag\n  - in the docs too"}));
    assert_eq!(steps(&bullets[0]).into_iter().map(|(s, _)| s).collect::<Vec<_>>(), vec!["Read the config", "Rename the flag"]);
    let lines = called(&mut n, "toolu_b", "ExitPlanMode", json!({"plan": "# Plan\nRead the config.\n\nRename the flag."}));
    assert_eq!(steps(&lines[0]).into_iter().map(|(s, _)| s).collect::<Vec<_>>(), vec!["Read the config.", "Rename the flag."]);
}

#[test]
fn task_create_and_task_update_keep_the_steps_current_as_a_todo_list() {
    let mut n = ClaudeNormalizer::default();
    n.accept(&json!({"type":"system","subtype":"init","session_id":"s"}));
    assert!(started(&mut n, "toolu_t1", "TaskCreate").is_empty());
    let one = called(&mut n, "toolu_t1", "TaskCreate", json!({"subject": "Read fetch.ts", "description": "Find the call"}));
    assert_eq!(steps(&one[0]), vec![("Read fetch.ts".to_owned(), "pending".to_owned())]);
    assert!(answered(&mut n, "toolu_t1", "Task #1 created successfully: Read fetch.ts", false).is_empty(), "no row closes");
    let two = called(&mut n, "toolu_t2", "TaskCreate", json!({"subject": "Add the retry", "description": "Three tries"}));
    assert_eq!(steps(&two[0]).len(), 2);
    answered(&mut n, "toolu_t2", "Task #2 created successfully: Add the retry", false);
    let working = called(&mut n, "toolu_t3", "TaskUpdate", json!({"taskId": "1", "status": "completed"}));
    let working = steps(&working[0]);
    assert_eq!(working[0], ("Read fetch.ts".to_owned(), "completed".to_owned()));
    let on = called(&mut n, "toolu_t4", "TaskUpdate", json!({"taskId": "2", "status": "in_progress"}));
    assert_eq!(steps(&on[0])[1], ("Add the retry".to_owned(), "in_progress".to_owned()));
    let gone = called(&mut n, "toolu_t5", "TaskUpdate", json!({"taskId": "1", "status": "deleted"}));
    assert_eq!(steps(&gone[0]), vec![("Add the retry".to_owned(), "in_progress".to_owned())]);
    // The ledger reads these as Codex's: done, running, pending.
    let read = crate::ledger::read_plan(&json!([{"step":"a","status":"completed"},{"step":"b","status":"in_progress"},{"step":"c","status":"pending"}]));
    assert_eq!(read.iter().map(|s| s.state.as_str()).collect::<Vec<_>>(), vec!["done", "running", "pending"]);
}

#[test]
fn a_task_is_known_by_the_number_claude_code_gave_it() {
    let mut n = ClaudeNormalizer::default();
    called(&mut n, "toolu_t1", "TaskCreate", json!({"subject": "First", "description": "a"}));
    // Claude Code numbered it 7 (a list it kept from earlier in the session): the update names 7.
    answered(&mut n, "toolu_t1", "Task #7 created successfully: First", false);
    let done = called(&mut n, "toolu_t2", "TaskUpdate", json!({"taskId": "7", "status": "completed"}));
    assert_eq!(steps(&done[0]), vec![("First".to_owned(), "completed".to_owned())]);
}
