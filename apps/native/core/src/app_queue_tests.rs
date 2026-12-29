//! The app queue's file: one row per message id, held on uncertain dispatch, never overwritten damaged.
use super::*;

fn queue(tag: &str) -> (AppQueue, PathBuf) {
    let root = std::env::temp_dir().join(format!(
        "locust-aq-{tag}-{}-{}",
        std::process::id(),
        crate::invariants::unique_nanos()
    ));
    (AppQueue::at(&root), root)
}

// case: one message id is one row, in its conversation's order
#[test]
fn one_message_id_is_one_row() {
    let (q, root) = queue("ids");
    assert_eq!(q.add("c1", "One", "m1", "t").unwrap(), (1, true));
    assert_eq!(q.add("c1", "Two", "m2", "t").unwrap(), (2, true));
    assert_eq!(q.add("c2", "Other", "m1", "t").unwrap(), (1, true));
    assert_eq!(q.add("c1", "One", "m1", "t").unwrap(), (1, false));
    assert_eq!(q.list().unwrap().len(), 3);
    let _ = std::fs::remove_dir_all(root);
}

// case: a claimed row is out of the waiting list, and releasing it held keeps it from being claimed again
#[test]
fn a_taken_row_put_back_held_is_not_taken_again() {
    let (q, root) = queue("take");
    q.add("c1", "One", "m1", "t").unwrap();
    q.add("c1", "Two", "m2", "t").unwrap();
    let row = q.take("c1").unwrap().unwrap();
    assert_eq!(row.text, "One");
    assert_eq!(q.list().unwrap().len(), 1);
    q.put_back(row, Some("held — no".into())).unwrap();
    assert_eq!(q.list().unwrap()[0].held.as_deref(), Some("held — no"));
    assert_eq!(q.take("c1").unwrap().unwrap().text, "Two");
    assert!(q.take("c1").unwrap().is_none());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_claim_stays_in_the_version_one_queue_and_reopens_held() {
    let (q, root) = queue("reopen-claim");
    q.add("c1", "Keep this message.", "m1", "t").unwrap();
    let claim = q.take("c1").unwrap().unwrap();
    let saved: Value = serde_json::from_slice(
        &std::fs::read(root.join("app-queued-messages.json")).unwrap(),
    ).unwrap();
    assert_eq!(saved["schemaVersion"], 1);
    let row = &saved["rows"][0];
    assert_eq!(row["id"], claim.id);
    assert_eq!(row["text"], "Keep this message.");
    assert_eq!(row["messageId"], "m1");
    assert!(row["held"].is_string(), "a version-one reader sees a held message");

    drop(claim);
    let reopened = AppQueue::at(&root);
    let rows = reopened.list().unwrap();
    assert_eq!(rows.len(), 1);
    assert!(rows[0].held.as_deref().unwrap().contains("could not tell"));
    assert!(reopened.take("c1").unwrap().is_none(), "an interrupted claim never replays");
    std::fs::remove_dir_all(root).unwrap();
}

/// The engine is one process and the window another: the window reads the file while the engine is still sending.
#[test]
fn a_message_another_locust_is_sending_is_neither_waiting_nor_in_doubt_until_that_one_is_gone() {
    let (q, root) = queue("other-process");
    q.add("c1", "On its way.", "m1", "t").unwrap();
    drop(q.take("c1").unwrap().unwrap());
    assert_eq!(q.look().unwrap().0.len(), 1, "this process dropped it: in doubt");
    let mut engine = crate::process_identity::tests::HeldPeer::new();
    let file = root.join("app-queued-messages.json");
    let mut saved: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    saved["rows"][0]["claimId"] = json!(engine.mission());
    std::fs::write(&file, saved.to_string()).unwrap();
    assert_eq!(q.look().unwrap(), (vec![], true), "the engine is sending it");
    assert!(q.take("c1").unwrap().is_none());
    engine.release();
    let (rows, sending) = q.look().unwrap();
    assert_eq!((rows.len(), sending), (1, false));
    assert!(rows[0].held.as_deref().unwrap().contains("could not tell"));
    let _ = std::fs::remove_dir_all(root);
}

// case: a damaged file is kept and refused, never overwritten
#[test]
fn a_damaged_file_is_kept() {
    let (q, root) = queue("damaged");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("app-queued-messages.json"), "{not json").unwrap();
    assert!(q.add("c1", "One", "m1", "t").is_err());
    assert_eq!(
        std::fs::read_to_string(root.join("app-queued-messages.json")).unwrap(),
        "{not json"
    );
    let _ = std::fs::remove_dir_all(root);
}

// case: Electron's file reads here, and this one's there: the same shape
#[test]
fn electrons_file_reads_here() {
    let (q, root) = queue("shape");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("app-queued-messages.json"),
        r#"{"schemaVersion":1,"rows":[{"id":"a","conversationId":"c1","text":"Hi","messageId":"m1","queuedAt":"2026-12-01T00:00:00.000Z","held":"held — x"}]}"#,
    )
    .unwrap();
    let rows = q.list().unwrap();
    assert_eq!(rows[0].held.as_deref(), Some("held — x"));
    q.hold_all("c1", "y").unwrap();
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_queued_message_still_saves_after_a_panic_under_writing_gate() {
    let (q, root) = queue("panic-gate");
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = q.change::<()>(|_| panic!("boom under writing gate"));
        }))
        .is_err()
    );
    assert_eq!(q.add("c1", "After panic", "m1", "t").unwrap(), (1, true));
    let rows = q.list().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].text, "After panic");
    let _ = std::fs::remove_dir_all(root);
}
