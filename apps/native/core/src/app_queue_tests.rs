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

/// One row nobody here can read is still somebody's message: the others go on, and it stays in the file as it was
/// through every kind of change.
#[test]
fn a_row_that_cannot_be_read_stays_in_the_file() {
    let (q, root) = queue("one-bad-row");
    std::fs::create_dir_all(&root).unwrap();
    let bad = json!({"id": "b", "conversationId": "c1", "text": "Do not lose me.", "messageId": 7, "queuedAt": "t"});
    let file = json!({"schemaVersion": 1, "rows": [
        {"id": "a", "conversationId": "c1", "text": "One", "messageId": "m1", "queuedAt": "t"}, bad.clone(), "not a row",
    ]});
    std::fs::write(q.file_for_test(), file.to_string()).unwrap();
    let kept = |when: &str| {
        let now: Value = serde_json::from_str(&std::fs::read_to_string(q.file_for_test()).unwrap()).unwrap();
        let rows = now["rows"].as_array().unwrap();
        assert_eq!(rows.iter().filter(|row| **row == bad).count(), 1, "{when}: {now}");
        assert_eq!(rows.iter().filter(|row| **row == json!("not a row")).count(), 1, "{when}: {now}");
        rows.len()
    };
    assert_eq!(q.list().unwrap().len(), 1, "only the row that reads is shown");
    assert_eq!(q.add("c1", "Two", "m2", "t").unwrap(), (2, true));
    assert_eq!(kept("added"), 4);
    let claim = q.take("c1").unwrap().expect("the first message goes on");
    assert_eq!(claim.text, "One");
    assert_eq!(kept("taken"), 4);
    q.put_back(claim, Some("held".into())).unwrap();
    q.hold_all("c1", "y").unwrap();
    assert_eq!(kept("held"), 4);
    assert!(q.remove("a").unwrap());
    assert_eq!(kept("discarded"), 3);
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
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "a");
    assert_eq!(rows[0].conversation_id, "c1");
    assert_eq!(rows[0].text, "Hi");
    assert_eq!(rows[0].message_id, "m1");
    assert_eq!(rows[0].queued_at, "2026-12-01T00:00:00.000Z");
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

/// Discard pressed just as the engine takes the message: it is on its way, so it is not said to be discarded, and its
/// row stays for what becomes of it.
#[test]
fn a_message_being_sent_cannot_be_discarded() {
    let (q, root) = queue("discard-claimed");
    q.add("c1", "On its way.", "m1", "t").unwrap();
    let id = q.list().unwrap()[0].id.clone();
    let claim = q.take("c1").unwrap().unwrap();
    assert!(!q.remove(&id).unwrap());
    q.put_back(claim, None).unwrap();
    assert_eq!(q.list().unwrap()[0].held, None, "the row was still there to put back");
    assert!(q.remove(&id).unwrap());
    // Nobody is sending one held in doubt.
    q.add("c1", "Was it sent?", "m2", "t").unwrap();
    drop(q.take("c1").unwrap().unwrap());
    assert!(q.remove(&q.list().unwrap()[0].id).unwrap());
    let _ = std::fs::remove_dir_all(root);
}

/// The disk is full as the answer comes: the message is neither shown as waiting nor lost, and what became of it is
/// written once it can be.
#[cfg(unix)]
#[test]
fn what_became_of_a_message_is_written_later_when_it_could_not_be_at_once() {
    use std::os::unix::fs::PermissionsExt;
    let (q, root) = queue("settle-later");
    q.add("c1", "Sent.", "m1", "t").unwrap();
    q.add("c2", "Busy.", "m2", "t").unwrap();
    let (sent, busy) = (q.take("c1").unwrap().unwrap(), q.take("c2").unwrap().unwrap());
    let mode = |mode| std::fs::set_permissions(&root, std::fs::Permissions::from_mode(mode)).unwrap();
    mode(0o500);
    assert!(q.accepted(sent).is_err() && q.put_back(busy, None).is_err());
    assert_eq!(q.look().unwrap(), (vec![], true), "still this Locust's to settle");
    mode(0o700);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while q.look().unwrap().1 && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let rows = q.list().unwrap();
    assert_eq!(rows.iter().map(|r| (r.text.as_str(), r.held.as_deref())).collect::<Vec<_>>(), [("Busy.", None)]);
    let _ = std::fs::remove_dir_all(root);
}

/// A file from before claims were kept in it, full to its last byte: its messages still go, and no more are added.
#[test]
fn a_full_queue_from_before_can_still_be_sent() {
    let (q, root) = queue("full");
    std::fs::create_dir_all(&root).unwrap();
    let row = |i: usize, text: String| json!({"id": format!("a{i}"), "conversationId": "c1", "text": text, "messageId": format!("m{i}"), "queuedAt": "t"});
    let mut rows: Vec<Value> = (0..150).map(|i| row(i, "\u{1}".repeat(1_100))).collect();
    let mut i = 150;
    let text = loop {
        let text = json!({"schemaVersion": 1, "rows": rows}).to_string();
        let left = MAX_BYTES as usize - text.len();
        if left == 0 {
            break text;
        }
        let empty = row(i, String::new()).to_string().len() + 1;
        // Leave room for one more whole row, or fill up exactly.
        let words = (left - empty).min(7_000);
        rows.push(row(i, "x".repeat(if left - empty - words > 0 && left - empty - words < 200 { words - 200 } else { words })));
        i += 1;
    };
    assert_eq!(text.len() as u64, MAX_BYTES);
    std::fs::write(root.join("app-queued-messages.json"), text).unwrap();
    let claim = q.take("c1").unwrap().expect("the first one");
    assert!(q.add("c1", "One more", "new", "t").is_err());
    q.accepted(claim).unwrap();
    assert_eq!(q.list().unwrap().len(), i - 1);
    let _ = std::fs::remove_dir_all(root);
}

/// Each message added keeps room for what sending it writes back beside it (a claim, or the reason it is held), so a
/// queue filled by adding stays within the size the version-one readers take, however each send turns out.
#[test]
fn a_queue_filled_by_adding_stays_within_the_old_size_whatever_becomes_of_each_send() {
    let (q, root) = queue("room-for-answers");
    let mut added = 0;
    while q.add("c1", &"x".repeat(7_000), &format!("m{added}"), "t").is_ok() {
        added += 1;
        assert!(added < MAX_ROWS, "the size, not the count, ends this queue");
    }
    assert!(added > 10);
    let size = || std::fs::metadata(q.file_for_test()).unwrap().len();
    // The longest reason a row can be held with: 300 UTF-16 units, each written as six bytes of JSON.
    let reason = "\u{1}".repeat(400);
    for _ in 0..added {
        let claim = q.take("c1").unwrap().expect("a waiting message");
        assert!(size() <= MAX_BYTES, "{} bytes under a claim", size());
        q.put_back(claim, Some(reason.clone())).unwrap();
        assert!(size() <= MAX_BYTES, "{} bytes once held", size());
    }
    assert!(q.take("c1").unwrap().is_none());
    assert_eq!(q.list().unwrap().len(), added);
    let _ = std::fs::remove_dir_all(root);
}

/// A row that names a claim is in doubt even when the file gives it no hold (a writer that keeps fields it does not
/// know may drop the hold and keep the claim): it is shown held and never sent again on its own.
#[test]
fn a_row_with_a_claim_and_no_hold_is_read_as_held() {
    let (q, root) = queue("claim-without-hold");
    std::fs::create_dir_all(&root).unwrap();
    let file = json!({"schemaVersion": 1, "rows": [
        {"id": "a1", "conversationId": "c1", "text": "Sent once, maybe.", "messageId": "m1", "queuedAt": "t", "claimId": "mission_gone"},
    ]});
    std::fs::write(root.join("app-queued-messages.json"), file.to_string()).unwrap();
    let rows = q.list().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].held.as_deref(), Some(UNCONFIRMED));
    assert!(q.take("c1").unwrap().is_none(), "a message that may have gone is never sent again on its own");
    let _ = std::fs::remove_dir_all(root);
}

/// A row this Locust cannot read takes its place in the file too. Not counted, a message was said to be queued that then
/// could not be sent: its claim did not fit.
#[test]
fn a_message_is_only_queued_when_it_can_also_be_sent_beside_rows_that_cannot_be_read() {
    let (q, root) = queue("beside-unread");
    std::fs::create_dir_all(&root).unwrap();
    let newer = |len: usize| json!({"schemaVersion": 1, "rows": [{"from": "a newer Locust", "words": "x".repeat(len)}]}).to_string();
    for spare in [DISPATCH_SPACE, 3 * DISPATCH_SPACE] {
        let text = newer(MAX_BYTES as usize - newer(0).len() - spare);
        std::fs::write(root.join("app-queued-messages.json"), text).unwrap();
        let queued = q.add("c1", "Hello", "m1", "t").is_ok();
        assert_eq!(queued, spare > 2 * DISPATCH_SPACE, "{spare} bytes left");
        let sent = q.take("c1");
        assert!(sent.as_ref().is_ok_and(|claim| claim.is_some() == queued), "{:?}", sent.err());
    }
    let _ = std::fs::remove_dir_all(root);
}
