//! Two Electron rows on the routines store:
//! - `a-routine-awaiting-review-is-not-removed.test.ts` (H2, second half): a routine whose last attempt is unsettled --
//!   held for the person's review, or still dispatching or running -- is not removed out from under it. Remove used to
//!   delete it and its uncertain-attempt record in one press, skipping the checkbox the review card puts before Abandon.
//! - `a-routine-step-too-long-is-refused-before-it-starts.test.ts` (A5.1), saving: the store took steps up to 20,000
//!   characters while a run's message carries 8,000.
use super::*;
use crate::hand_off::STEP_BUDGET;

fn one(store: &Store) -> Value {
    list(store).unwrap()["routines"][0].clone()
}

/// A routine saved, and its last attempt left at `status` (None: never run). "abandoned" is held, then abandoned.
fn with_attempt(status: Option<&str>) -> (std::path::PathBuf, Store, String) {
    let (root, store) = super::tests::fixture();
    save(&store, json!({"name": "Nightly report", "teammateId": "codec", "steps": ["Summarise the day."]})).unwrap();
    let routine = one(&store);
    let id = routine["routineId"].as_str().unwrap().to_owned();
    if let Some(status) = status {
        let at = routine["createdAt"].clone();
        let progress = json!({"attemptId": "attempt_1", "step": 1, "of": 1,
            "status": if status == "abandoned" { "held" } else { status }, "workspaceId": "ws_test",
            "startedAt": at, "updatedAt": at, "steps": routine["steps"], "route": routine["route"]});
        progress::save_progress(&store, &id, &progress, None).unwrap();
        if status == "abandoned" {
            progress::abandon(&store, &id, "attempt_1").unwrap();
        }
    }
    (root, store, id)
}

// case: is refused while its last attempt is ${status}, and the routine stays
#[test]
fn is_refused_while_its_last_attempt_is_unsettled_and_the_routine_stays() {
    for status in ["dispatching", "running", "held"] {
        let (root, store, id) = with_attempt(Some(status));
        assert_eq!(one(&store)["execution"]["status"], status);
        assert!(awaits_review(&one(&store)), "{status}");
        let refused = remove(&store, &id).unwrap_err();
        assert!(refused.contains("waiting for your review"), "{status}: {refused}");
        assert_eq!(one(&store)["routineId"], id.as_str(), "{status}: the routine stays");
        std::fs::remove_dir_all(root).unwrap();
    }
}

// case: goes once the attempt is abandoned, or when there never was one
#[test]
fn goes_once_the_attempt_is_abandoned_or_when_there_never_was_one() {
    let (root, store, id) = with_attempt(Some("abandoned"));
    assert_eq!(one(&store)["execution"]["status"], "abandoned");
    assert!(!awaits_review(&one(&store)));
    remove(&store, &id).unwrap();
    assert_eq!(list(&store).unwrap()["routines"], json!([]));
    std::fs::remove_dir_all(root).unwrap();

    let (root, store, id) = with_attempt(None);
    assert!(!awaits_review(&one(&store)));
    remove(&store, &id).unwrap();
    assert_eq!(list(&store).unwrap()["routines"], json!([]));
    std::fs::remove_dir_all(root).unwrap();
}

// case: refuses a step longer than a run can send, naming the step and the room
#[test]
fn refuses_a_step_longer_than_a_run_can_send_naming_the_step_and_the_room() {
    let (root, store) = super::tests::fixture();
    let long = "x".repeat(STEP_BUDGET + 1);
    let refused = save(&store, json!({"name": "Nightly tidy", "teammateId": "codec", "steps": ["Fine.", long]})).unwrap_err();
    assert!(refused.starts_with("Step 2 is 8,001 characters; a step can be at most 8,000."), "{refused}");
    assert_eq!(list(&store).unwrap()["routines"], json!([]), "nothing saved");
    save(&store, json!({"name": "Nightly tidy", "teammateId": "codec", "steps": ["Fine."]})).unwrap();
    let id = one(&store)["routineId"].clone();
    let refused = save(&store, json!({"routineId": id, "name": "Nightly tidy", "steps": [long]})).unwrap_err();
    assert!(refused.starts_with("Step 1 is"), "{refused}");
    assert_eq!(one(&store)["steps"], json!(["Fine."]), "the edit is not kept");
    // At the room exactly, it saves.
    save(&store, json!({"routineId": id, "name": "Nightly tidy", "steps": ["x".repeat(STEP_BUDGET)]})).unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

// case: still reads a routine saved before, with a step up to 20,000
#[test]
fn still_reads_a_routine_saved_before_with_a_step_up_to_20000() {
    let (root, store) = super::tests::fixture();
    let old = json!({"routineId": "rt_old", "name": "Old", "teammateId": "codec",
        "route": {"runtime": "cursor", "model": "composer-2.5", "mode": "ask"}, "steps": ["x".repeat(12_000)],
        "learnedFrom": [], "createdAt": "2026-09-05T00:00:00.000Z", "runs": 0});
    store.save_json("routines.json", &json!({"schemaVersion": 1, "routines": [old]})).unwrap();
    let ids: Vec<_> = list(&store).unwrap()["routines"].as_array().unwrap().iter().map(|r| r["routineId"].clone()).collect();
    assert_eq!(ids, vec![json!("rt_old")]);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn job200_completed_copy_can_be_removed_without_abandoning_an_attempt() {
    // routine-recovery.ts:9–12 and routine-store.ts:508–518 gate removal on the unsettled
    // execution, not the copy staged by its completed run (index.ts:9084 discards the copy).
    let (root, store, id) = with_attempt(Some("running"));
    let mut execution = one(&store)["execution"].clone();
    execution["missionId"] = json!("mission_done");
    progress::save_progress(&store, &id, &execution, Some("attempt_1")).unwrap();
    let original = root.join("work");
    std::fs::create_dir_all(&original).unwrap();
    std::fs::write(original.join("file.txt"), "original").unwrap();
    let copies = crate::routine_copy::RoutineCopies::in_store(&store);
    let copy = copies.make(&id, &original).unwrap();
    std::fs::write(copy.join("file.txt"), "changed").unwrap();
    progress::record_run(&store, &id, "attempt_1", Some(json!({
        "attemptId":"attempt_1","finishedAt":"2026-09-05T00:00:00Z",
        "folder":root.to_string_lossy(), "changed":["file.txt"],"deleted":[]
    })), None).unwrap();
    assert!(one(&store).get("execution").is_none());
    assert!(progress::valid_staged(&one(&store)["staged"]));
    remove(&store, &id).unwrap();
    assert_eq!(list(&store).unwrap()["routines"], json!([]));
    assert!(!copy.exists(), "the removed routine's copy goes too");
    assert_eq!(std::fs::read_to_string(original.join("file.txt")).unwrap(), "original");
    std::fs::remove_dir_all(root).unwrap();
}

/// A Keep reads the copy that removing a routine deletes, so the two wait for each other.
#[test]
fn a_routine_is_not_removed_while_its_changes_are_being_kept() {
    let (root, store, id) = with_attempt(None);
    let copies = crate::routine_copy::RoutineCopies::in_store(&store);
    let original = root.join("work");
    std::fs::create_dir_all(&original).unwrap();
    let copy = copies.make(&id, &original).unwrap();
    let keeping = progress::try_run_gate(&store, &id).unwrap();
    assert!(remove(&store, &id).is_err());
    assert_eq!(list(&store).unwrap()["routines"].as_array().unwrap().len(), 1);
    remove_for_teammate(&store, "codec").unwrap();
    assert_eq!(list(&store).unwrap()["routines"], json!([]), "a teammate who goes takes their routines along");
    assert!(copy.exists(), "what a Keep is reading stays");
    drop(keeping);
    std::fs::remove_dir_all(root).unwrap();
}

/// A Keep under way finishes while its routine is still there, and the copy goes with the routine then.
#[test]
fn removing_a_teammate_waits_for_a_keep_of_theirs() {
    let (root, store, id) = with_attempt(None);
    let copies = crate::routine_copy::RoutineCopies::in_store(&store);
    let original = root.join("work");
    std::fs::create_dir_all(&original).unwrap();
    let copy = copies.make(&id, &original).unwrap();
    let keeping = progress::try_run_gate(&store, &id).unwrap();
    let (removing, theirs) = (std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)), store.clone());
    let started = removing.clone();
    let worker = std::thread::spawn(move || {
        started.store(true, std::sync::atomic::Ordering::SeqCst);
        remove_for_teammate(&theirs, "codec").unwrap();
    });
    while !removing.load(std::sync::atomic::Ordering::SeqCst) { std::thread::yield_now(); }
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert_eq!(one(&store)["routineId"], id.as_str(), "its row is there for the Keep to settle");
    drop(keeping);
    worker.join().unwrap();
    assert_eq!(list(&store).unwrap()["routines"], json!([]));
    assert!(!copy.exists());
    std::fs::remove_dir_all(root).unwrap();
}
