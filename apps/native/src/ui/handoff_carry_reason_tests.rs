//! The renderer's stopped card and the real thread over reopened ledger files.
use super::*;
use locust_core::ledger_write::{LedgerWriter, append_checkpoint};
use serde_json::json;

fn words(s: State) -> String {
    let mut rt = rune::Runtime::new(s, crate::view, (1200.0, 1200.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.05);
    rt.elements().into_iter().filter(|el| !el.exiting).filter_map(|el| el.text).collect::<Vec<_>>().join("\n")
}

fn restored(dir: &std::path::Path, snapshot: ledger::Snapshot) -> State {
    let mut s = State::default();
    s.demo = true;
    let mut pane = {
        crate::scenes::carry_on_scene(&mut s);
        s.ledger.take().unwrap()
    };
    pane.conversation.conversation_id = Some("mission_process_crash".into());
    pane.dir = dir.to_owned();
    pane.worker = None;
    pane.items = snapshot.items.clone();
    pane.snapshot = snapshot;
    s.ledger = Some(pane);
    s
}

// case: names a process crash on the card and seam, and asks the next agent to reconcile unfinished actions
#[test]
fn names_a_process_crash_on_the_card_and_seam_after_reopening_the_conversation() {
    // As in Electron's render fixture, pass the stopped card its known process reason.
    let mut card = State::default();
    crate::scenes::carry_on_scene(&mut card);
    for item in &mut card.ledger.as_mut().unwrap().items {
        if let ledger::Item::CarryOn { why, .. } = item {
            *why = "process".into();
        }
    }
    let said = words(card);
    assert!(said.contains("stopped because its process failed."), "{said}");
    assert!(said.contains("reconcile unfinished actions"), "{said}");

    let dir = std::env::temp_dir().join(format!(
        "locust-carry-reopen-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()
    ));
    struct Scratch(std::path::PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }
    let _scratch = Scratch(dir.clone());
    let store = store::Store::new(dir.join("native"), dir.join("electron")).unwrap();
    let ledgers = store.ledger_dir().unwrap();
    let mut first = LedgerWriter::create_runtime_with(
        &store, "mission_process_crash", "Fix it", "gpt-6.1-sol", "codex", "codex", &[], None, &json!({}),
    ).unwrap();
    let action = first.append("tool.started", json!({
        "itemId": "c1", "toolKind": "command", "name": "shell", "command": "git status", "phase": "started"
    }), None).unwrap();
    let crash = first.append("run.failed", json!({
        "kind": "process-failed",
        "message": "The runtime ended without a step that reported it had stopped.",
        "runtimeTerminal": "failed",
        "process": {"exitCode":1,"signal":null,"stderr":"","stderrTruncated":false,"recordCount":1,
            "inputDeliveryFailed":false,"outputLimitExceeded":false,"oversizedRecordsDropped":0,
            "forcedTerminationAttempted":false,"terminationUnconfirmed":false,
            "startedAt":"2026-11-20T00:00:00Z","finishedAt":"2026-11-20T00:00:01Z"}
    }), None).unwrap();
    drop(first);
    let checkpoint = locust_core::carry_on::reconcile(
        &json!({"missionId":"mission_process_crash", "runId":"run_mission_process_crash"}),
        &[action, crash], false, "manual", 1, &locust_core::ledger_write::now(),
    );
    assert_eq!(checkpoint["unsettledActions"].as_array().unwrap().len(), 1);
    append_checkpoint(&ledgers.join("mission_process_crash.jsonl"), &checkpoint).unwrap();

    // The older file shape is Electron's: the child has no reason, and reads its parent's crash.
    // The native file shape pins the reason in the child's starter.
    for reason_written in [true, false] {
        let child = ledgers.join("mission_carried_process.jsonl");
        if child.exists() {
            std::fs::remove_file(&child).unwrap();
        }
        let mut starter = json!({"kind":"carry-on","from":"codex"});
        if reason_written {
            starter["for"] = json!("process");
        }
        let next = LedgerWriter::create_runtime_with(
            &store, "mission_carried_process", "Carry on", "sonnet", "claude", "claude", &[], None,
            &json!({"continuesFrom":{"missionId":"mission_process_crash","checkpointEpoch":1,"reason":"route-switch"},
                "startedBy":starter}),
        ).unwrap();
        drop(next);
        let snapshot = ledger::Session::new(ledgers.clone(), "mission_process_crash".into()).poll().unwrap();
        assert_eq!(snapshot.tip, "mission_carried_process");
        let seam = words(restored(&ledgers, snapshot));
        assert!(seam.contains("Codex’s process failed, so Locust carried the work on with Claude Code."), "{reason_written}: {seam}");
        assert!(seam.contains("1 action had started and never reported back. Claude Code was told to check it before building on it."), "{seam}");
        assert!(!seam.contains("ran out of its plan"), "{seam}");
        assert_eq!(seam.lines().filter(|line| *line == "Handed off").count(), 1, "{seam}");
    }
}
