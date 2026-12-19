//! The order of a finished turn's files card (Colin's ask 45, 6 Dec): Electron lists the rows as the turn recorded them,
//! the first edit call that named no file first when it came first, then the files. missionView.ts:364-560
//! `activityEntries` walks the details in order and `netFileEntries` (missionView.ts:599-639) only filters them; the
//! files card draws that list as it comes (ActivityCard.tsx:410, 566). Rust put every counted file above the rest.
use super::*;
use crate::ledger::Transcript;
use serde_json::{Value, json};

fn tool(events: &mut Vec<Value>, id: &str, name: &str, path: &str, patch: Option<Value>) {
    let mut p = json!({"itemId": id, "toolKind": "file_change", "name": name, "command": path, "phase": "started"});
    for phase in ["started", "completed"] {
        p["phase"] = json!(phase);
        if phase == "completed" && let Some(patch) = &patch {
            p["patch"] = patch.clone();
        }
        let n = events.len() + 1;
        let kind = if phase == "started" { "tool.started" } else { "tool.completed" };
        events.push(json!({"recordType": "mission.event", "event": {"type": kind, "sequence": n, "occurredAt": "2026-12-06T21:00:00.000Z", "payload": p.clone()}}));
    }
}

fn changed(path: &str) -> Value {
    json!({"text": format!("diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -1 +1 @@\n-before\n+after\n"), "truncated": false, "added": 1, "removed": 1})
}

fn items(events: Vec<Value>) -> Vec<Item> {
    let mut t = Transcript::default();
    t.apply(events);
    t.items
}

fn paths(foot: &Foot) -> Vec<String> {
    foot.rows.iter().map(|row| row.path().to_owned()).collect()
}

#[test]
fn the_first_unnamed_edit_keeps_its_place_separately_from_a_named_file() {
    let mut e = vec![];
    tool(&mut e, "t1", "edit_file", "", None);
    tool(&mut e, "t2", "write_file", "", None);
    tool(&mut e, "f1", "Edit", "src/receipt.ts", Some(changed("src/receipt.ts")));
    tool(&mut e, "f2", "Edit", "edit_file", Some(changed("edit_file")));
    let foot = turn_foot(&items(e), Some("/work")).expect("a foot");
    // missionView.ts:3441–3447,512–527,599–602,625–632: the two empty identities
    // collapse, but a real file named like the fallback remains a separate row.
    assert_eq!(paths(&foot), ["edit_file", "src/receipt.ts", "edit_file"]);
    assert!(matches!(foot.rows.as_slice(), [Row::Unreported { at: 0, .. }, Row::File { at: 2, .. }, Row::File { at: 3, .. }]));
    assert_eq!(foot.heading, "Edited 3 files");
}

#[test]
fn a_file_with_no_diff_keeps_its_place_between_two_counted_files() {
    let mut e = vec![];
    tool(&mut e, "f1", "Edit", "src/receipt.ts", Some(changed("src/receipt.ts")));
    tool(&mut e, "w1", "Write", "notes/plan.md", None);
    tool(&mut e, "f2", "Edit", "src/rows.ts", Some(changed("src/rows.ts")));
    let foot = turn_foot(&items(e), Some("/work")).expect("a foot");
    assert_eq!(paths(&foot), ["src/receipt.ts", "notes/plan.md", "src/rows.ts"]);
}
