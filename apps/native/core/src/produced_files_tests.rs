//! The Artifacts tab for a turn the Rust app ran: its record as the runtimes and the host's look at the disk write it
//! (`disk_observation::observed_edit_events`), read back through the ledger. None of them writes `payload.changes`,
//! which the tab read before, so it stayed empty.
use super::*;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

const AT: &str = "2026-12-21T10:00:00.000Z";
const FOLDER: &str = "/work/notes";

struct Temp(std::path::PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn event(sequence: u64, kind: &str, payload: Value) -> Value {
    json!({"id": format!("event_{sequence}"), "runId": "run_1", "missionId": "mission_1", "sequence": sequence,
        "type": kind, "occurredAt": AT, "sourceAdapter": "claude", "payload": payload})
}

fn rows(events: Vec<Value>) -> Vec<(String, Option<String>)> {
    let root = Temp(std::env::temp_dir().join(format!("locust-produced-files-{}", crate::invariants::unique_nanos())));
    std::fs::create_dir_all(&root.0).unwrap();
    let mut records = vec![json!({"schemaVersion": 27, "recordType": "mission.created", "metadata": {
        "missionId": "mission_1", "runId": "run_1", "prompt": "Make the budget.", "runtime": "claude",
        "model": "account-default", "requestedRouteId": "claude", "resolvedRouteId": "claude-account:default",
        "workspaceId": "ws_test", "sandbox": "workspace-write", "executionPolicyVersion": 1, "createdAt": AT}})];
    records.extend(events.into_iter().map(|e| json!({"schemaVersion": 27, "recordType": "mission.event", "event": e})));
    std::fs::write(root.0.join("mission_1.jsonl"), records.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
    let mut session = crate::ledger::Session::new(root.0.clone(), "mission_1".into());
    session.poll().expect("the record is read");
    build_conversation_reports(&session.inspector_inputs(), Some(FOLDER)).remove(0)
        .artifacts.into_iter().map(|row| (row.shown, row.status)).collect()
}

// missionView.ts:6181-6206: the same entries the files card draws, each file once, a failed edit left out.
#[test]
fn the_artifacts_tab_lists_the_files_the_turns_own_entries_list() {
    let patch = |head: &str| json!({"text": format!("diff --git a/plan.md b/plan.md\n{head}+++ b/plan.md\n@@ -0,0 +1 @@\n+Ship\n"),
        "added": 1, "removed": 0, "truncated": false});
    let step = |sequence: u64, id: &str, name: &str, end: &str, said: Value| {
        let mut done = json!({"itemId": id, "toolKind": name, "name": name, "phase": "completed"});
        done.as_object_mut().unwrap().extend(said.as_object().unwrap().clone());
        [event(sequence, "tool.started", json!({"itemId": id, "toolKind": name, "name": name, "phase": "started"})),
            event(sequence + 1, end, done)]
    };
    let mut events = vec![event(1, "run.started", json!({}))];
    // A step that sent its diff, one that named two files with none, a read, and an edit that failed.
    events.extend(step(2, "write", "Write", "tool.completed",
        json!({"command": "/work/notes/plan.md", "patch": patch("--- /dev/null\n")})));
    events.extend(step(4, "change", "file_change", "tool.completed", json!({"command": "/work/notes/a.md\n/work/notes/deep/b.md"})));
    events.extend(step(6, "read", "Read", "tool.completed", json!({"command": "/work/notes/README.md"})));
    events.extend(step(8, "gone", "Edit", "tool.failed", json!({"command": "/work/notes/gone.md"})));
    events.push(event(10, "run.completed", json!({})));
    // What the host saw afterwards: a workbook a command made, and the net change of the file the step wrote.
    events.extend(crate::disk_observation::observed_edit_events("run_1", "mission_1", "claude", 11,
        &["monthly_budget.xlsx".into(), "plan.md".into()], AT,
        &BTreeMap::from([("plan.md".to_owned(), patch("new file mode 100644\n--- /dev/null\n"))]),
        &BTreeSet::from(["plan.md".to_owned()])));
    let named = |shown: &str, status: Option<&str>| (shown.to_owned(), status.map(str::to_owned));
    assert_eq!(rows(events), [
        named("plan.md", Some("ADDED")),
        named("a.md", None),
        named("deep/b.md", None),
        named("monthly_budget.xlsx", None),
    ]);
}

// case: does not claim a file was produced based on a display-only argument
#[test]
fn an_edit_that_only_displayed_a_path_produced_no_file() {
    let call = json!({"itemId": "e", "name": "edit_file", "toolKind": "edit_file"});
    let mut began = call.clone();
    began["displayTarget"] = json!("/work/notes/guess.md");
    let listed = rows(vec![event(1, "tool.started", began), event(2, "tool.completed", call)]);
    assert!(listed.is_empty(), "{listed:?}");
}
