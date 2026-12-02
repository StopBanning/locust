//! Bare-list `plan.updated` payloads in `thread_view::live_line` (Electron `missionView.ts:1397-1425` `readPlan`
//! and `:4233-4239` `planAside`/`planAction` at `3f8b2e0b2`): `payload.plan` may be a bare array (as `thread_rich_scene`
//! and OpenCode send) or the nested `{ plan: [...] }` object.
use super::*;
use serde_json::json;

fn ev(kind: &str, payload: Value) -> Value {
    json!({"type": kind, "occurredAt": "2026-11-08T21:24:00.000Z", "payload": payload})
}

#[test]
fn bare_array_plan_sets_live_action_detail_and_plan_steps() {
    let events = [
        ev("run.started", json!({})),
        ev("plan.updated", json!({
            "itemId": "plan",
            "plan": [
                {"step": "Read the fixture", "status": "completed"},
                {"step": "Check the result", "status": "in_progress"},
                {"step": "Write the report", "status": "pending"}
            ]
        })),
        ev("tool.started", json!({"itemId": "c1", "name": "Bash", "command": "printf ok"})),
        ev("tool.completed", json!({"itemId": "c1", "name": "Bash", "output": "ok", "exitCode": 0})),
    ];
    let line = live_line(&events, true, "2026-11-08T21:24:00.000Z", false).expect("live line");
    assert_eq!(line.action.as_deref(), Some("Check the result"));
    assert_eq!(line.detail.as_deref(), Some("step 2 of 3"));
    assert_eq!(line.orb, "composing");
    let steps = line.plan.expect("plan attached for PlanPeek");
    assert_eq!(
        steps.iter().map(|s| (s.text.as_str(), s.state)).collect::<Vec<_>>(),
        [("Read the fixture", "done"), ("Check the result", "running"), ("Write the report", "pending")]
    );
}

#[test]
fn bare_array_plan_reads_alternate_keys_statuses_and_collapses_whitespace() {
    let events = [
        ev("run.started", json!({})),
        ev("plan.updated", json!({
            "plan": [
                {"content": "Gather files", "status": "done"},
                {"content": "Verify   the\noutput.", "status": "active"},
                {"title": "Finish up", "status": "pending"}
            ]
        })),
    ];
    let line = live_line(&events, true, "2026-11-08T21:24:00.000Z", false).expect("live line");
    assert_eq!(line.action.as_deref(), Some("Verify the output"));
    assert_eq!(line.detail.as_deref(), Some("step 2 of 3"));
    let steps = line.plan.expect("plan attached");
    assert_eq!(steps.len(), 3);
    assert_eq!(steps[0].state, "done");
    assert_eq!(steps[1].state, "running");
    assert_eq!(steps[2].state, "pending");
}

#[test]
fn nested_plan_object_continues_to_work_alongside_bare_array() {
    let events = [
        ev("run.started", json!({})),
        ev("plan.updated", json!({
            "plan": {"plan": [
                {"step": "First", "status": "completed"},
                {"step": "Second...", "status": "running"}
            ]}
        })),
    ];
    let line = live_line(&events, true, "2026-11-08T21:24:00.000Z", false).expect("live line");
    assert_eq!(line.action.as_deref(), Some("Second..."));
    assert_eq!(line.detail.as_deref(), Some("step 2 of 2"));
    assert_eq!(line.plan.expect("plan").len(), 2);
}

#[test]
fn bare_array_plan_with_no_running_step_leaves_action_detail_and_plan_empty() {
    let events = [
        ev("run.started", json!({})),
        ev("plan.updated", json!({
            "plan": [
                {"step": "Read the fixture", "status": "completed"},
                {"step": "Write the report", "status": "pending"}
            ]
        })),
    ];
    let line = live_line(&events, true, "2026-11-08T21:24:00.000Z", false).expect("live line");
    assert_eq!(line.action, None);
    assert_eq!(line.detail, None);
    assert_eq!(line.plan, None);
}
