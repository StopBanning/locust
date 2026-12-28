//! The window's half of the turn foot (Thread.tsx `TurnFoot`): the files card drawn above the totals with Electron's
//! heading, open, its rows the folder's; and no foot while the turn is still going. Electron's events through
//! `Transcript::apply`, drawn by `message_column`.
use super::*;
use serde_json::{Value, json};

fn events(rows: &[(&str, Value)]) -> Vec<ledger::Item> {
    let mut t = locust_core::ledger::Transcript::default();
    t.apply(
        rows.iter()
            .enumerate()
            .map(|(i, (kind, payload))| json!({"recordType": "mission.event", "event": {"type": kind, "sequence": i + 1, "occurredAt": "2026-09-30T05:00:00.000Z", "payload": payload}}))
            .collect(),
    );
    t.items
}

fn tool(id: &str, kind: &str, name: &str, path: &str, status: Option<&str>, patch: Option<Value>) -> Vec<(&'static str, Value)> {
    let mut p = json!({"itemId": id, "toolKind": kind, "name": name, "command": path, "phase": "started"});
    if let Some(status) = status { p["status"] = json!(status); }
    let mut done = p.clone();
    done["phase"] = json!("completed");
    if let Some(patch) = patch { done["patch"] = patch; }
    vec![("tool.started", p), ("tool.completed", done)]
}

fn new_file(path: &str) -> Value {
    json!({"text": format!("diff --git a/{path} b/{path}\nnew file mode 100644\n--- /dev/null\n+++ b/{path}\n@@ -0,0 +1 @@\n+x\n"), "truncated": false, "added": 1, "removed": 0})
}

fn report_turn(finished: bool) -> Vec<ledger::Item> {
    let mut rows: Vec<(&str, Value)> = vec![
        ("run.started", json!({})),
        ("message.delta", json!({"itemId": "m1", "operation": "append", "text": "Writing the report.", "final": true})),
    ];
    rows.extend(tool("w1", "file_change", "Write", "report.md", None, Some(new_file("report.md"))));
    if finished {
        rows.push(("message.delta", json!({"itemId": "m2", "operation": "append", "text": "Done.", "final": true})));
        rows.push(("run.completed", json!({"process": {"exitCode": 0}})));
        for (i, path) in ["file-history/abc@v2", "backups/.claude.json.backup.1"].iter().enumerate() {
            let id: &'static str = if i == 0 { "obs0" } else { "obs1" };
            rows.extend(tool(id, "observed_edit", "edit", path, Some("observed on disk"), Some(new_file(path))));
        }
    }
    events(&rows)
}

/// The thread drawn for a conversation in `folder`, its texts and keys.
fn drawn(items: Vec<ledger::Item>, folder: &str, running: bool) -> (String, Vec<String>) {
    let mut s = State::default();
    s.teammates.push(crate::Teammate { id: "tm".into(), name: "Codec".into(), role: "Custom".into(), model: None, runtime: Some("claude".into()), folder: Some(folder.into()), runs_in: "ask".into(), account: None, busy: running });
    s.conversations.insert("tm".into(), Default::default());
    if running {
        // turn_running: a teammate being opened counts as the turn going.
        s.opening_teammate = Some("tm".into());
    }
    let mut rt = rune::Runtime::new((s, items), |(s, items), _| message_column(items, "Codec", &Palette::new(true), s), (800.0, 2000.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let all = rt.elements();
    (all.iter().filter_map(|e| e.text.clone()).collect::<Vec<_>>().join("\n"), all.iter().filter_map(|e| e.key.clone()).collect())
}

#[test]
fn draws_the_files_card_above_the_totals_with_electrons_heading() {
    let (said, keys) = drawn(report_turn(true), "C:/work", false);
    assert!(said.contains("Edited 1 file \u{b7} 2 more changed in the folder"), "{said}");
    assert!(!said.contains("Edited 3 files"), "{said}");
    assert!(keys.iter().any(|k| k.ends_with("/turn-foot")), "{keys:?}");
    // Open by default: its rows are drawn.
    assert!(said.contains("report.md"), "{said}");
    // ActivityCard.tsx:572: the row shows the file's name; its whole path is the tooltip, not visible text.
    assert!(said.lines().any(|l| l == ".claude.json.backup.1"), "{said}");
    assert!(!said.contains("backups/.claude.json.backup.1"), "{said}");
    // The totals under it do not say how many files again (TurnFoot drops the trace's files segment).
    assert!(!said.lines().any(|l| l == "3 files" || l == "1 file"), "{said}");
}

#[test]
fn draws_no_foot_while_the_turn_is_still_going() {
    let (said, keys) = drawn(report_turn(false), "C:/work", true);
    assert!(!keys.iter().any(|k| k.ends_with("/turn-foot")), "{said}");
    assert!(!said.contains("Edited 1 file"), "{said}");
    // The control: the same turn, over, wears it.
    let (_, keys) = drawn(report_turn(false), "C:/work", false);
    assert!(keys.iter().any(|k| k.ends_with("/turn-foot")), "{keys:?}");
}

#[test]
fn counts_the_folders_change_in_a_resumed_compare_column_not_the_writes_outside_it() {
    let scratch = "C:/Users/me/scratch/ember";
    let mut rows: Vec<(&str, Value)> = vec![("run.started", json!({}))];
    for (i, name) in ["cdp.mjs", "play.mjs"].iter().enumerate() {
        let id: &'static str = if i == 0 { "w0" } else { "w1" };
        rows.extend(tool(id, "tool_use", "Write", &format!("{scratch}/{name}"), None, None));
    }
    rows.push(("run.completed", json!({"process": {"exitCode": 0}})));
    rows.extend(tool("obs", "observed_edit", "edit", "index.html", Some("observed on disk"), Some(new_file("index.html"))));
    let (said, _) = drawn(events(&rows), "C:/Users/me/.locust/compare/cmp_demo-a", false);
    assert!(said.contains("1 file changed in the folder while it ran"), "{said}");
    assert!(!said.contains("did not report"), "{said}");
    assert!(!said.contains("cdp.mjs \u{b7} change not reported"), "the scratch writes are not this turn's files: {said}");
}

#[test]
fn keeps_a_normal_finished_turns_card_one_write_with_a_diff_is_still_one_edited_file() {
    let mut rows: Vec<(&str, Value)> = vec![("run.started", json!({}))];
    rows.extend(tool("w", "file_change", "Write", "report.md", None, Some(new_file("report.md"))));
    rows.push(("run.completed", json!({"process": {"exitCode": 0}})));
    let (said, _) = drawn(events(&rows), "C:/work", false);
    assert!(said.contains("Edited 1 file"), "{said}");
    assert!(said.contains("report.md"), "{said}");
    assert!(!said.contains("did not report"), "{said}");
    assert!(!said.contains("not confirmed"), "{said}");
}

#[test]
fn says_a_write_the_turn_stopped_before_settling_was_stopped_not_that_claude_code_failed_to_report() {
    let rows: Vec<(&str, Value)> = vec![
        ("run.started", json!({})),
        ("tool.started", json!({"itemId": "w", "toolKind": "tool_use", "name": "Write", "command": "notes.md", "phase": "started"})),
        ("run.cancelled", json!({})),
    ];
    let (said, _) = drawn(events(&rows), "C:/work", false);
    assert!(said.contains("not confirmed"), "{said}");
    assert!(!said.contains("Claude Code did not report"), "{said}");
    assert!(!said.lines().any(|l| l.trim() == "did not report"), "{said}");
}

// case: Thread.tsx:642–665,680–692 and missionView.ts:4032–4055
#[test]
fn the_mounted_failed_turn_keeps_its_own_edit_but_not_a_tool_born_after_failure() {
    let own = "src/own.md";
    let outside = "COLIN-ASKS.md";
    let seen = "src/seen.md";
    let mut rows = vec![("run.started", json!({}))];
    rows.extend(tool("inside", "file_change", "Write", own, None, Some(new_file(own))));
    rows.push(("run.failed", json!({"kind":"process-failed","message":"The runtime stopped."})));
    rows.extend(tool("outside","file_change","Write",outside,None,Some(new_file(outside))));
    rows.extend(tool("host-look","observed_edit","Write",seen,Some("observed on disk"),Some(new_file(seen))));
    let (said, keys) = drawn(events(&rows), "/project", false);
    assert!(keys.iter().any(|k| k.ends_with("/turn-foot")), "the real files-card caller shows the confirmed in-turn write: {said}");
    assert!(said.lines().any(|line| line == "Edited 1 file · 1 more changed in the folder"), "own change and observed change remain separate: {said}");
    assert!(said.lines().any(|line| line == "own.md"));
    assert!(said.lines().any(|line| line == "seen.md"));
    assert!(!said.contains(outside), "the finished turn cannot show another program's late edit: {said}");
}

/// An automatic check fix is a distinct turn, not another step of the
/// user's preceding mission. Its separate trace must not hide that
/// finished mission while the fix is running (Thread.tsx:513–525).
#[test]
fn job253_a_finished_turn_keeps_its_footer_while_its_check_fix_runs() {
    let mut items = vec![ledger::Item::User("Write the report.".into())];
    items.extend(report_turn(true));
    let (_, control) = drawn(items.clone(), "C:/work", false);
    assert!(control.iter().any(|key| key.ends_with("/turn-foot")), "the first turn has a finished files card");
    items.push(ledger::Item::CheckFix {
        command: "npm test".into(), fix: 1, of: 2, prompt: "Repair the check.".into(),
    });
    let (said, keys) = drawn(items, "C:/work", true);
    assert!(keys.iter().any(|key| key.ends_with("/turn-foot")),
        "a later running automatic fix must not suppress the earlier finished files card: {said}");
}

/// Each completed activity item has only that run's own edits (Thread.tsx
/// 624–632). A check fix does not put the user's previous files in its card.
#[test]
fn job253_a_finished_check_fix_does_not_repeat_the_parent_turns_files() {
    let finished = |id: &str, path: &str| {
        let mut records = vec![("run.started", json!({}))];
        records.extend(tool(id, "file_change", "Write", path, None, Some(new_file(path))));
        records.push(("run.completed", json!({"process": {"exitCode": 0}})));
        events(&records)
    };
    let mut items = vec![ledger::Item::User("Write the report.".into())];
    items.extend(finished("write-parent", "parent.md"));
    items.push(ledger::Item::CheckFix {
        command: "npm test".into(), fix: 1, of: 2, prompt: "Repair the check.".into(),
    });
    items.extend(finished("write-fix", "fix.md"));
    let (said, keys) = drawn(items, "C:/work", false);
    assert_eq!(keys.iter().filter(|key| key.ends_with("/turn-foot")).count(), 2, "{said}");
    assert_eq!(said.lines().filter(|line| *line == "Edited 1 file").count(), 2, "{said}");
    assert_eq!(said.lines().filter(|line| *line == "parent.md").count(), 1, "{said}");
    assert_eq!(said.lines().filter(|line| *line == "fix.md").count(), 1, "{said}");
}

#[inline(never)]
fn job254_check_fix_foot_history() -> Box<rune::Runtime<State>> {
    let finished = |id: &str, path: &str| {
        let mut records = vec![("run.started", json!({}))];
        records.extend(tool(id, "file_change", "Write", path, None, Some(new_file(path))));
        records.push(("run.completed", json!({"process": {"exitCode": 0}})));
        events(&records)
    };
    let mut items=vec![ledger::Item::User("Write the report.".into())];
    items.extend(finished("write-parent", "parent.md"));
    items.push(ledger::Item::CheckFix {
        command: "npm test".into(), fix: 1, of: 2, prompt: "Repair the check.".into(),
    });
    items.extend(finished("write-fix", "fix.md"));
    let header=Teammate { id:"tm".into(), name:"Codec".into(), role:"Custom".into(), model:None,
        runtime:Some("claude".into()), folder:None, runs_in:"ask".into(), account:None, busy:false };
    let mut s=State::default();
    s.ledger=Some(LedgerPane {
        header, conversation:Conversation {conversation_id:Some("m_parent".into()),turns:Vec::new()},
        items,dir:Default::default(),worker:None,cold_tip:None, due:0.0,loading:false,after_tip:None,
        after_tip_deadline:None,backoff:0.0,
        snapshot:ledger::Snapshot {tip:"m_fix".into(),turn_metas:vec![
            ledger::Metadata {mission_id:"m_parent".into(),..Default::default()},
            ledger::Metadata {mission_id:"m_fix".into(),check_fix:Some(locust_core::edit_check::CheckFixStarter {
                command:"npm test".into(),fix:1,of:2,
            }),..Default::default()},
        ],..Default::default()},
    });
    s.turn_undo.states.insert("m_fix".into(),locust_core::checkpoints::UndoState::Undone {
        restored:vec!["fix.md".into()],left_alone:vec![],
    });
    Box::new(rune::Runtime::new(s,|s,_|message_column(&s.ledger.as_ref().unwrap().items,"Codec",&Palette::new(true),s),
        (800.0,2000.0),rune::Env::new(true,1.0)))
}

#[test]
fn job254_a_check_fix_foot_reads_its_own_finished_receipt() {
    let mut rt=job254_check_fix_foot_history();
    rt.frame(0.0);
    let said=rt.elements().into_iter().filter_map(|e|e.text).collect::<Vec<_>>().join("\n");
    assert_eq!(said.lines().filter(|line|*line=="Edited 1 file").count(),1,"{said}");
    assert_eq!(said.lines().filter(|line|*line=="Edited 1 file · undone").count(),1,"{said}");
    assert_eq!(said.lines().filter(|line|*line=="Undone: 1 file put back as it was before this turn.").count(),1,"{said}");
}
