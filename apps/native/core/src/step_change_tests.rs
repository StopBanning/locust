//! a-step-change-stands-in-for-an-unread-file.test.ts (3 cases): a file the host saw change but could not read is
//! shown as the one step that changed it (its diff and counts), after edits that failed too; when two steps changed it,
//! neither is the whole change, so the host's own word stands.
use super::*;
use crate::ledger::Transcript;
use serde_json::{Value, json};

const FOLDER: &str = "C:\\work\\shop";
const NOTES: &str = "C:\\work\\shop\\notes.txt";

struct Turn(Vec<Value>);
impl Turn {
    fn new() -> Self {
        let mut t = Turn(vec![]);
        t.push("run.started", json!({}));
        t
    }
    fn push(&mut self, kind: &str, mut payload: Value) -> &mut Self {
        payload["evidence"] = json!({"redacted": true});
        let n = self.0.len() + 1;
        self.0.push(json!({"recordType": "mission.event", "event": {"id": format!("e{n}"), "runId": "r", "missionId": "m", "sequence": n,
            "occurredAt": "2026-10-06T07:13:00.000Z", "sourceAdapter": "claude", "type": kind, "payload": payload}}));
        self
    }
    fn edit(&mut self, id: &str, to: &str) -> &mut Self {
        let patch = json!({"text": format!("--- {NOTES}\n+++ {NOTES}\n@@ -1,3 +1,3 @@\n line one\n-line two\n+{to}\n line three\n"), "truncated": false, "added": 1, "removed": 1});
        self.push("tool.started", json!({"itemId": id, "toolKind": "tool_use", "name": "Edit", "phase": "started"}));
        self.push("tool.started", json!({"itemId": id, "toolKind": "tool_use", "name": "Edit", "command": NOTES, "phase": "started"}));
        self.push("tool.completed", json!({"itemId": id, "toolKind": "tool_use", "name": "Edit", "command": NOTES, "phase": "completed", "patch": patch}))
    }
    fn failed_edit(&mut self, id: &str) -> &mut Self {
        self.push("tool.started", json!({"itemId": id, "toolKind": "tool_use", "name": "Edit", "command": NOTES, "phase": "started"}));
        self.push("tool.failed", json!({"itemId": id, "toolKind": "tool_use", "name": "Edit", "command": NOTES, "phase": "completed", "status": "error"}))
    }
    fn ended_then_unread(&mut self) -> &mut Self {
        self.push("run.completed", json!({}));
        let status = "reported by the runtime, changed on disk";
        self.push("tool.started", json!({"itemId": "o1", "toolKind": "observed_edit", "name": "edit", "command": NOTES, "status": status, "phase": "started"}));
        self.push("tool.completed", json!({"itemId": "o1", "toolKind": "observed_edit", "name": "edit", "command": NOTES, "status": status, "phase": "completed"}))
    }
    fn items(&self) -> Vec<Item> {
        let mut t = Transcript::default();
        t.apply(self.0.clone());
        t.items
    }
}

/// The foot's rows as Electron's test prints them: a file with its counts, or a file with no diff and the host's word.
fn files(items: &[Item]) -> Vec<String> {
    turn_foot(items, Some(FOLDER)).map(|f| f.rows).unwrap_or_default().iter().map(|row| match row {
        Row::File { entry, .. } => format!("{} +{}/-{}", entry.file.path, entry.counts.0, entry.counts.1),
        Row::Unreported { path, observed, .. } => format!("{path} {}", if *observed { "seen on disk" } else { "unreported" }),
    }).collect()
}

fn is_notes(row: &str, tail: &str) -> bool {
    row.replace('\\', "/").ends_with(&format!("notes.txt {tail}"))
}

// case: reads as the one step that changed it
#[test]
fn reads_as_the_one_step_that_changed_it() {
    let rows = files(Turn::new().edit("t1", "line 2").ended_then_unread().items().as_slice());
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert!(is_notes(&rows[0], "+1/-1"), "{rows:?}");
}

// case: reads as the step that landed, after edits that failed (Haiku, 2026-10-06: two Edits before reading)
#[test]
fn reads_as_the_step_that_landed_after_edits_that_failed() {
    let items = Turn::new().failed_edit("f1").failed_edit("f2").edit("t1", "line 2").ended_then_unread().items();
    let rows = files(&items);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert!(is_notes(&rows[0], "+1/-1"), "{rows:?}");
    let edits: Vec<bool> = items.iter().filter_map(|i| match i {
        Item::Tool { name, status, .. } if name == "Edit" => Some(*status == Status::Failed),
        _ => None,
    }).collect();
    let seen: Vec<String> = items.iter().filter_map(|i| match i { Item::Tool { name, status, detail, .. } => Some(format!("{name} {} {status:?} {}", detail.id, detail.runtime_status)), _ => None }).collect();
    assert_eq!(edits, [true, true, false], "{seen:?}");
}

// case: keeps the host's word when two steps changed it: neither is the whole change
#[test]
fn keeps_the_hosts_word_when_two_steps_changed_it() {
    let rows = files(Turn::new().edit("t1", "line 2").edit("t2", "line II").ended_then_unread().items().as_slice());
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert!(is_notes(&rows[0], "seen on disk"), "{rows:?}");
}

/// netFileEntries' last pass, beyond the three cases: two steps that changed a file the host never looked at are still
/// one row on the card, with what both changed. (Electron's row keeps the first step's lines alone and says +1/-1.)
#[test]
fn two_steps_on_one_file_the_host_never_read_are_one_row() {
    let mut turn = Turn::new();
    turn.edit("t1", "line 2").edit("t2", "line II").push("run.completed", json!({}));
    let rows = files(&turn.items());
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert!(is_notes(&rows[0], "+2/-2"), "{rows:?}");
}

/// One finished step on NOTES with this patch.
fn step(turn: &mut Turn, id: &str, text: &str, truncated: bool, added: usize, removed: usize) {
    let patch = json!({"text": text, "truncated": truncated, "added": added, "removed": removed});
    turn.push("tool.completed", json!({"itemId": id, "toolKind": "file_change", "name": "file_change", "command": NOTES, "phase": "completed", "patch": patch}));
}
fn made(lines: &[&str]) -> String {
    format!("--- /dev/null\n+++ {NOTES}\n@@ -0,0 +1,{} @@\n{}", lines.len(), lines.iter().map(|l| format!("+{l}\n")).collect::<String>())
}
fn edited(hunk: &str) -> String {
    format!("--- {NOTES}\n+++ {NOTES}\n{hunk}")
}
fn only_file(turn: &mut Turn) -> crate::activity_entries::FileEntry {
    turn.push("run.completed", json!({}));
    let foot = turn_foot(&turn.items(), Some(FOLDER)).expect("a foot");
    assert_eq!((foot.rows.len(), foot.edited), (1, 1), "{:?}", foot.rows);
    let Row::File { entry, .. } = foot.rows[0].clone() else { panic!("{:?}", foot.rows) };
    entry
}

#[test]
fn a_new_file_edited_afterwards_is_a_new_file_as_it_ended() {
    let mut turn = Turn::new();
    step(&mut turn, "t1", &made(&["one", "two", "three"]), false, 3, 0);
    step(&mut turn, "t2", &edited("@@ -1,3 +1,4 @@\n one\n-two\n+2\n+2.5\n three\n"), false, 2, 1);
    step(&mut turn, "t3", &edited("@@ -4,0 +5,1 @@\n+four\n"), false, 1, 0);
    let entry = only_file(&mut turn);
    assert_eq!((entry.file.status.as_str(), entry.row_counts()), ("ADDED", Some((5, 0))));
    assert_eq!(crate::changes::document_text_of(&entry.file), "one\n2\n2.5\nthree\nfour");
    assert_eq!(entry.file.hunks[0].rows.iter().map(|r| r.new.unwrap()).collect::<Vec<_>>(), [1, 2, 3, 4, 5]);
    let page = crate::changes::File { path: "notes.md".into(), ..entry.file };
    assert_eq!(crate::changes::new_document(&page), Some(crate::changes::NewDocument::Markdown));
}

#[test]
fn an_edit_that_cannot_be_placed_in_a_new_file_is_still_counted_and_never_read_as_its_text() {
    let mut turn = Turn::new();
    step(&mut turn, "t1", &made(&["one", "two"]), false, 2, 0);
    step(&mut turn, "t2", &edited("@@ -2 +2 @@\n-something else\n+2\n"), false, 1, 1);
    let entry = only_file(&mut turn);
    assert_eq!((entry.file.status.as_str(), entry.row_counts()), ("ADDED", Some((3, 1))));
    let page = crate::changes::File { path: "notes.md".into(), ..entry.file };
    assert_eq!(crate::changes::new_document(&page), None, "its added lines are not the file");
}

#[test]
fn a_file_written_whole_again_or_deleted_reads_as_the_last_step_left_it() {
    let mut turn = Turn::new();
    step(&mut turn, "t1", &made(&["one", "two"]), false, 2, 0);
    step(&mut turn, "t2", &made(&["1", "2", "3"]), false, 3, 0);
    assert_eq!(only_file(&mut turn).row_counts(), Some((3, 0)));
    let mut turn = Turn::new();
    step(&mut turn, "t1", &edited("@@ -1 +1 @@\n-one\n+1\n"), false, 1, 1);
    step(&mut turn, "t2", &format!("--- {NOTES}\n+++ /dev/null\n@@ -1,2 +0,0 @@\n-1\n-two\n"), false, 0, 2);
    let entry = only_file(&mut turn);
    assert_eq!((entry.file.status.as_str(), entry.row_counts()), ("DELETED", Some((0, 2))));
}

#[test]
fn a_step_whose_lines_were_cut_adds_the_numbers_it_reported() {
    let mut turn = Turn::new();
    step(&mut turn, "t1", &edited("@@ -1 +1 @@\n-one\n+1\n"), false, 1, 1);
    step(&mut turn, "t2", &edited("@@ -9 +9 @@\n-nine\n+9\n"), true, 40, 7);
    let entry = only_file(&mut turn);
    assert_eq!(entry.row_counts(), Some((41, 8)));
    assert!(entry.truncated && entry.large);
    assert_eq!(entry.file.hunks.len(), 2, "the lines that did arrive are still shown");
}

#[test]
fn a_file_removed_and_made_again_was_changed_also_when_lines_were_left_out() {
    let gone = format!("--- {NOTES}\n+++ /dev/null\n@@ -1,2 +0,0 @@\n-one\n-two\n");
    for cut in [false, true] {
        let mut turn = Turn::new();
        step(&mut turn, "t1", &gone, cut, 0, 2);
        step(&mut turn, "t2", &made(&["one", "2"]), false, 2, 0);
        let entry = only_file(&mut turn);
        assert_eq!((entry.file.status.as_str(), entry.row_counts()), ("MODIFIED", Some((2, 2))), "cut: {cut}");
    }
}
