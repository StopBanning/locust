//! routine-recovery.test.ts: durable routine recovery, policy (c), on the native store itself.
use super::*;
use crate::routines::progress::{self, StoreRoutines};
use crate::store::Store;
use std::sync::atomic::AtomicBool;

type SaveFault = Box<dyn FnMut(&Value) -> Option<String> + Send>;

/// The store, with the faults `vi.spyOn(...).mockRejectedValueOnce` gave it.
struct Flaky {
    inner: StoreRoutines,
    fail_save: Mutex<Option<SaveFault>>,
    fail_record_once: AtomicBool,
}

impl Routines for Flaky {
    fn get(&self, id: &str) -> Result<Option<Value>, String> {
        self.inner.get(id)
    }
    fn list(&self) -> Result<Vec<Value>, String> {
        self.inner.list()
    }
    fn record_run(&self, id: &str, attempt: &str, staged: Option<Value>, failed: Option<String>) -> Result<(), String> {
        if self.fail_record_once.swap(false, std::sync::atomic::Ordering::SeqCst) {
            return Err("disk full".into());
        }
        self.inner.record_run(id, attempt, staged, failed)
    }
    fn save_progress(&self, id: &str, execution: &Value, expected: Option<&str>) -> Result<(), String> {
        if let Some(fault) = self.fail_save.lock().unwrap().as_mut()
            && let Some(error) = fault(execution)
        {
            return Err(error);
        }
        self.inner.save_progress(id, execution, expected)
    }
    fn clear_progress(&self, id: &str, attempt: &str) -> Result<(), String> {
        self.inner.clear_progress(id, attempt)
    }
    fn abandon(&self, id: &str, attempt: &str) -> Result<(), String> {
        self.inner.abandon(id, attempt)
    }
    fn keep_schedule(&self, id: &str, attempt: &str, kept_at: &str) -> Result<(), String> {
        self.inner.keep_schedule(id, attempt, kept_at)
    }
    fn record_miss(&self, id: &str, due: &str, recorded: &str) -> Result<(), String> {
        self.inner.record_miss(id, due, recorded)
    }
}

struct F {
    root: PathBuf,
    store: Store,
    id: String,
    created: DateTime<Utc>,
    host: Arc<Fake>,
}

impl Drop for F {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl F {
    fn restart(&self) -> RoutineRunner {
        RoutineRunner::new(Arc::new(StoreRoutines(self.store.clone())), self.host.clone())
    }
    fn flaky(&self) -> (Arc<Flaky>, RoutineRunner) {
        let flaky = Arc::new(Flaky { inner: StoreRoutines(self.store.clone()), fail_save: Mutex::new(None), fail_record_once: AtomicBool::new(false) });
        (flaky.clone(), RoutineRunner::new(flaky, self.host.clone()))
    }
    fn read(&self) -> Value {
        progress::get(&self.store, &self.id).unwrap().unwrap()
    }
    fn execution(&self) -> Value {
        self.read()["execution"].clone()
    }
    fn at(&self, after_ms: i64) -> DateTime<Utc> {
        self.created + chrono::Duration::milliseconds(after_ms)
    }
    fn steps(&self, steps: Value) {
        crate::routines::save(&self.store, json!({"routineId": self.id, "name": "Release", "steps": steps})).unwrap();
    }
    fn complete(&self, mission: &str) {
        self.host.phase(mission, Phase::Completed);
    }
    fn started(&self) -> usize {
        self.host.starts().len()
    }
    fn request(&self, decision: Decision) -> RecoveryRequest {
        let e = self.execution();
        decide(&self.id, &e["attemptId"], &e["step"], decision)
    }
    fn write(&self, f: impl FnOnce(&mut Value)) {
        let mut file = crate::routines::list(&self.store).unwrap();
        f(&mut file["routines"][0]);
        self.store.save_json("routines.json", &file).unwrap();
    }
}

fn fixture() -> F {
    let root = std::env::temp_dir().join(format!("locust-recovery-{}", crate::native::uuid_v4().unwrap()));
    let electron = root.join("electron");
    std::fs::create_dir_all(&electron).unwrap();
    std::fs::write(electron.join("routines.json"), json!({"schemaVersion": 1, "routines": []}).to_string()).unwrap();
    std::fs::write(
        electron.join("teammates.json"),
        json!({"schemaVersion": 1, "teammates": [{"teammateId": "tm_one", "name": "One", "hue": "blue", "role": "Custom",
            "createdAt": "2026-11-01T00:00:00Z", "folder": root.to_string_lossy(), "route": {"runtime": "codex", "model": "account-default", "mode": "ask"}}]})
        .to_string(),
    )
    .unwrap();
    let store = Store::new(root.join("native"), electron).unwrap();
    crate::routines::save(
        &store,
        json!({"name": "Release", "teammateId": "tm_one", "steps": ["Open the PR.", "Summarise the changes.", "Report the result."], "schedule": {"kind": "every", "hours": 6}}),
    )
    .unwrap();
    let saved = progress::all(&store).unwrap()[0].clone();
    let host = Arc::new(Fake {
        workspace: Mutex::new(text(&saved["workspaceId"]).to_owned()),
        peers: Box::new(|_| Some(peer("tm_one", "One"))),
        ..Fake::default()
    });
    F {
        root,
        store,
        id: text(&saved["routineId"]).to_owned(),
        created: at(text(&saved["createdAt"])),
        host,
    }
}

#[test]
fn restart_proof_step_2_survives_a_fresh_store_and_runner_without_replaying_step_1() {
    let f = fixture();
    let first = f.restart();
    ok(first.run(&f.id, None));
    f.complete("mission_1");
    first.on_run_ended("mission_1").unwrap();
    let e = f.execution();
    assert_eq!((&e["step"], &e["missionId"], &e["status"]), (&json!(2), &json!("mission_2"), &json!("running")));
    let next = f.restart();
    next.tick(f.at(0)).unwrap();
    let e = f.execution();
    assert_eq!((&e["step"], &e["status"], &e["canContinue"]), (&json!(2), &json!("held"), &json!(false)));
    assert_eq!(f.started(), 2);
    assert!(next.run(&f.id, None).unwrap().is_err());
    assert_eq!(f.started(), 2);
}

#[test]
fn completion_accounting_proof_step_1_start_does_not_stamp_last_run_at_or_consume_the_interval() {
    let f = fixture();
    let runner = f.restart();
    ok(runner.run(&f.id, None));
    assert!(f.read().get("lastRunAt").is_none());
    assert_eq!(f.read()["runs"], 0);
    f.complete("mission_1");
    runner.on_run_ended("mission_1").unwrap();
    let next = f.restart();
    next.tick(f.at(0)).unwrap(); // Not due yet: reconciliation must still run.
    assert_eq!(f.execution()["status"], "held");
    f.complete("mission_2"); // The runtime finished while the app was gone.
    next.tick(f.at(60_000)).unwrap();
    assert_eq!(f.execution()["canContinue"], true);
    assert_eq!(f.started(), 2); // Only reconciliation retried, never effects.
    assert!(f.host.updates.lock().unwrap().contains(&Update::RecoveryChanged));
    ok(next.recover(&f.request(Decision::Continue)));
    assert_eq!(f.started(), 3);
    assert!(f.read().get("lastRunAt").is_none());
    f.complete("mission_3");
    next.on_run_ended("mission_3").unwrap();
    let file = crate::routines::list(&f.store).unwrap();
    assert_eq!(file["routines"][0]["runs"], 1);
    assert!(file["routines"][0]["lastRunAt"].is_string());
    assert!(file["routines"][0].get("execution").is_none());
    next.on_run_ended("mission_3").unwrap();
    f.restart().tick(f.at(0)).unwrap();
    assert_eq!(f.read()["runs"], 1);
}

#[test]
fn records_dispatch_intent_before_spawn_and_a_thrown_start_is_uncertain_after_restart() {
    let f = fixture();
    let (store, id) = (f.store.clone(), f.id.clone());
    f.host.once.lock().unwrap().push_back(Box::new(move |_| {
        let e = progress::get(&store, &id).unwrap().unwrap()["execution"].clone();
        assert_eq!((&e["status"], &e["step"]), (&json!("dispatching"), &json!(1)));
        assert!(e.get("missionId").is_none());
        Err(StartError::Threw("crash after spawn".into()))
    }));
    assert_eq!(f.restart().run(&f.id, None).unwrap_err(), "crash after spawn");
    f.restart().tick(f.at(4 * 86_400_000)).unwrap();
    let e = f.execution();
    assert_eq!((&e["status"], &e["canContinue"]), (&json!("held"), &json!(false)));
    assert!(text(&e["reason"]).contains("uncertain"));
    assert_eq!(f.started(), 1);
}

#[test]
fn failure_to_save_intent_prevents_dispatch_and_failure_to_save_the_returned_id_never_permits_replay() {
    let f = fixture();
    let (flaky, runner) = f.flaky();
    let mut once = true;
    *flaky.fail_save.lock().unwrap() = Some(Box::new(move |_| std::mem::take(&mut once).then(|| "disk full".into())));
    assert_eq!(runner.run(&f.id, None).unwrap_err(), "disk full");
    assert_eq!(f.started(), 0);
    *flaky.fail_save.lock().unwrap() = Some(Box::new(|e| (e["status"] == "running").then(|| "receipt write failed".into())));
    let (_, again) = (0, RoutineRunner::new(flaky.clone(), f.host.clone()));
    assert_eq!(again.run(&f.id, None).unwrap_err(), "receipt write failed");
    assert_eq!(f.execution()["status"], "dispatching");
    f.restart().tick(f.at(0)).unwrap();
    assert_eq!(f.execution()["status"], "held");
    assert_eq!(f.started(), 1);
}

#[test]
fn reconciles_final_completion_after_a_crash_exactly_once_without_dispatching_anything() {
    let f = fixture();
    f.steps(json!(["Only step."]));
    ok(f.restart().run(&f.id, None));
    f.complete("mission_1");
    f.restart().tick(f.at(0)).unwrap();
    f.restart().tick(f.at(0)).unwrap();
    assert_eq!(f.read()["runs"], 1);
    assert!(f.read().get("execution").is_none());
    assert_eq!(f.started(), 1);
}

#[test]
fn f1310_a_recovered_final_step_with_an_unconfirmed_goal_check_is_held_not_counted() {
    for fixing in [false, true] {
        let mut f = fixture();
        let folder = f.root.join("project");
        std::fs::create_dir(&folder).unwrap();
        f.write(|r| {
            r["untilCheck"] = json!({"tries": 3});
            if fixing {
                r["steps"] = json!(["Prepare the work.", "Check the work."]);
                r["handOffs"] = json!([{}, {"check": true}]);
            } else {
                r["steps"] = json!(["Prepare the work."]);
            }
        });
        let host = Arc::get_mut(&mut f.host).unwrap();
        host.folder = Some(folder);
        host.goal = Some(Mutex::new((vec![GoalCheck { command: "fixture-check".into(), passed: false, tail: vec!["fixture failure".into()] }], 0)));
        let first = f.restart();
        ok(first.run(&f.id, None));
        f.complete("mission_1");
        let mission = if fixing {
            first.on_run_ended("mission_1").unwrap();
            f.complete("mission_2");
            f.host.reply("mission_2", "VERDICT: APPROVED");
            first.on_run_ended("mission_2").unwrap();
            assert_eq!(f.execution()["goalTry"], 1);
            f.complete("mission_3");
            f.host.reply("mission_3", "The test is fixed.");
            "mission_3"
        } else {
            "mission_1"
        };
        let before = f.execution();
        let checks = if fixing { 1 } else { 0 };
        assert_eq!(f.host.goal.as_ref().unwrap().lock().unwrap().1, checks);
        drop(first);
        let second = f.restart();
        second.reconcile().unwrap();
        let held = f.execution();
        assert_eq!(f.read()["runs"], 0);
        assert_eq!(held["attemptId"], before["attemptId"]);
        assert_eq!(held["missionId"], mission);
        assert_eq!(held["status"], "held");
        assert_eq!(held["canContinue"], false);
        assert_eq!(held["reason"], "The saved step completed, but the folder check is not confirmed. Review the work before clearing this attempt. Nothing will be replayed.");
        second.reconcile().unwrap();
        assert_eq!(f.execution(), held);
        assert_eq!(f.host.goal.as_ref().unwrap().lock().unwrap().1, checks, "recovery does not run an unknown check again");
        assert_eq!(f.started(), if fixing { 3 } else { 1 });
    }
}

// The real Stored routine, its real copy, and a stand-in turn. Only a
// durable receipt is damaged; no permission assumption, sleep or race.
fn copy_fixture() -> F {
    let mut f = fixture();
    let folder = f.root.join("project");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("original.txt"), b"original").unwrap();
    f.write(|r| {
        r["steps"] = json!(["Write a receipt."]);
        r["inCopy"] = json!(true);
    });
    let host = Arc::get_mut(&mut f.host).unwrap();
    host.copies = Some(RoutineCopies::in_store(&f.store));
    host.folder = Some(folder);
    f
}

fn settlement_cannot_delete_the_next_run(decision: crate::routine_recovery::Settle) {
    use crate::routine_recovery::{Settle, after_settle_save_for_test, settle_exact};
    use std::{cell::Cell, rc::Rc};

    let f = copy_fixture();
    let runner = f.restart();
    ok(runner.run(&f.id, None));
    let copies = f.host.copies.as_ref().unwrap();
    let copy = copies.path(&f.id).unwrap();
    std::fs::write(copy.join("first.txt"), "First run").unwrap();
    f.complete("mission_1");
    runner.on_run_ended("mission_1").unwrap();
    let staged = f.read()["staged"].clone();

    let next = Rc::new(f.restart());
    let started_during_settlement = Rc::new(Cell::new(false));
    let (run, started) = (next.clone(), started_during_settlement.clone());
    let (id, store, next_file) = (f.id.clone(), f.store.clone(), copy.join("second.txt"));
    after_settle_save_for_test(move || {
        assert!(progress::get(&store, &id).unwrap().unwrap().get("staged").is_none());
        if matches!(run.run(&id, None), Ok(Ok(_))) {
            std::fs::write(&next_file, "Second run").unwrap();
            started.set(true);
        }
    });
    settle_exact(&f.store, copies, &f.id, &staged, decision).unwrap();
    assert!(!started_during_settlement.get() || copy.join("second.txt").exists(),
        "settlement deleted the second run's work after clearing the first receipt");
    assert!(!started_during_settlement.get(), "starting and settling must take the same gate");
    assert!(!copy.exists());
    assert_eq!(f.root.join("project/first.txt").exists(), decision == Settle::Keep);
    ok(next.run(&f.id, None));
    std::fs::write(copy.join("second.txt"), "Second run").unwrap();
    assert_eq!(std::fs::read_to_string(copy.join("second.txt")).unwrap(), "Second run");
}

#[test]
fn keep_cannot_delete_the_next_routine_run() {
    settlement_cannot_delete_the_next_run(crate::routine_recovery::Settle::Keep);
}

#[test]
fn discard_cannot_delete_the_next_routine_run() {
    settlement_cannot_delete_the_next_run(crate::routine_recovery::Settle::Discard);
}

#[test]
fn a_staged_decision_leaves_a_copy_with_a_different_generation_alone() {
    use crate::routine_recovery::{Settle, settle_exact};

    let f = copy_fixture();
    let runner = f.restart();
    ok(runner.run(&f.id, None));
    let copies = f.host.copies.as_ref().unwrap();
    let copy = copies.path(&f.id).unwrap();
    std::fs::write(copy.join("first.txt"), "First run").unwrap();
    f.complete("mission_1");
    runner.on_run_ended("mission_1").unwrap();
    let staged = f.read()["staged"].clone();
    assert!(staged["copyId"].is_string());

    let folder = f.root.join("project");
    copies.make_for_run(&f.id, &folder).unwrap();
    std::fs::write(copy.join("second.txt"), "Second run").unwrap();
    let untouched = || {
        assert!(!folder.join("second.txt").exists());
        assert_eq!(std::fs::read_to_string(copy.join("second.txt")).unwrap(), "Second run");
    };
    assert_eq!(settle_exact(&f.store, copies, &f.id, &staged, Settle::Keep).unwrap_err(), "That copy no longer matches the saved run. Nothing was kept.");
    assert_eq!(f.read()["staged"], staged);
    untouched();
    // Discard lets the routine go; the other run's copy is not its to remove.
    settle_exact(&f.store, copies, &f.id, &staged, Settle::Discard).unwrap();
    assert!(f.read().get("staged").is_none());
    untouched();
}

/// A restored backup brings the note back without the copy: Keep has nothing to write, and Discard frees the routine.
#[test]
fn waiting_changes_whose_copy_is_gone_can_still_be_let_go() {
    use crate::routine_recovery::{Settle, settle_exact};

    let f = copy_fixture();
    let runner = f.restart();
    ok(runner.run(&f.id, None));
    let copies = f.host.copies.as_ref().unwrap();
    std::fs::write(copies.path(&f.id).unwrap().join("first.txt"), "First run").unwrap();
    f.complete("mission_1");
    runner.on_run_ended("mission_1").unwrap();
    let staged = f.read()["staged"].clone();
    copies.discard(&f.id).unwrap();
    let refused = settle_exact(&f.store, copies, &f.id, &staged, Settle::Keep).unwrap_err();
    assert_eq!(refused, "The copy with these changes is not on this computer, or a later run took its place. Nothing was kept. Discard lets the routine run again.");
    assert_eq!(f.read()["staged"], staged);
    assert!(settle_exact(&f.store, copies, &f.id, &staged, Settle::Discard).unwrap().starts_with("Discarded."));
    assert!(f.read().get("staged").is_none());
    assert!(!f.root.join("project/first.txt").exists());
    ok(runner.run(&f.id, None));
}

/// A routine brought over from Electron with changes waiting: they are in Electron's own copy, which Keep reads and
/// nothing here touches.
#[test]
fn changes_left_waiting_in_electron_can_be_kept_from_its_copy() {
    use crate::routine_recovery::{Settle, settle_exact};

    // Another run in Electron since: one that changed one file more, and one that changed the very same file again.
    let cases = [("", Settle::Keep), ("", Settle::Discard), ("another file", Settle::Keep), ("the same file", Settle::Keep)];
    for (later_run, decision) in cases {
        let another_run = !later_run.is_empty();
        let f = copy_fixture();
        let copies = crate::routine_copy::RoutineCopies::in_store(&f.store);
        let folder = f.root.join("project");
        let electrons = crate::routine_copy::RoutineCopies::new(f.store.electron().join("routine-copies"));
        let copy = electrons.make(&f.id, &folder).unwrap();
        std::fs::write(copy.join("first.txt"), "From Electron").unwrap();
        let finished = chrono::Utc::now() + chrono::Duration::seconds(if later_run == "the same file" { -60 } else { 1 });
        let finished = finished.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let staged = json!({"attemptId": "attempt_e", "finishedAt": finished, "folder": folder, "changed": ["first.txt"], "deleted": []});
        let mut file = crate::routines::list(&f.store).unwrap();
        file["routines"][0]["staged"] = staged.clone();
        f.store.save_json("routines.json", &file).unwrap();
        assert_eq!(f.read()["staged"], staged, "the fixture's note is a sound one");
        assert_eq!(copies.staged_path(&f.id, &staged).unwrap() == copy, later_run != "the same file");
        // What the project had is set aside in Locust's own folder while a Keep writes, never beside Electron's copy.
        let theirs = copy.with_extension("before");
        std::fs::create_dir_all(&theirs).unwrap();
        if later_run == "another file" {
            std::fs::write(copy.join("second.txt"), "A later run there").unwrap();
        }
        let answer = settle_exact(&f.store, &copies, &f.id, &staged, decision);
        assert_eq!(answer.is_err(), another_run, "{answer:?}");
        assert_eq!(f.read().get("staged").is_some(), another_run);
        assert_eq!(folder.join("first.txt").exists(), decision == Settle::Keep && !another_run);
        assert_eq!(std::fs::read_to_string(copy.join("first.txt")).unwrap(), "From Electron", "Electron's copy stays");
        let beside: Vec<_> = std::fs::read_dir(copy.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert!(theirs.is_dir() && beside.len() == 4, "nothing beside Electron's copy is touched: {beside:?}");
    }
}

/// One copy Electron left waiting, and its note in Locust's own list.
fn left_waiting_in_electron(f: &F) -> (crate::routine_copy::RoutineCopies, std::path::PathBuf, Value) {
    let electrons = crate::routine_copy::RoutineCopies::new(f.store.electron().join("routine-copies"));
    let folder = f.root.join("project");
    let copy = electrons.make(&f.id, &folder).unwrap();
    std::fs::write(copy.join("first.txt"), "From Electron").unwrap();
    let finished = (chrono::Utc::now() + chrono::Duration::seconds(1)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let staged = json!({"attemptId": "attempt_e", "finishedAt": finished, "folder": folder, "changed": ["first.txt"], "deleted": []});
    let mut file = crate::routines::list(&f.store).unwrap();
    file["routines"][0]["staged"] = staged.clone();
    f.store.save_json("routines.json", &file).unwrap();
    (electrons, copy, staged)
}

/// Electron takes no lock of ours: a run that replaces its copy while Keep is looking at it is seen before anything is
/// written.
#[test]
fn a_run_in_electron_during_a_keep_is_not_kept_in_place_of_what_was_shown() {
    use crate::routine_recovery::{Settle, settle_exact};

    let f = copy_fixture();
    let (_, copy, staged) = left_waiting_in_electron(&f);
    let later = copy.clone();
    crate::routine_copy::BEFORE_WRITING.with(|hook| *hook.borrow_mut() = Some(Box::new(move || {
        std::fs::write(later.join("second.txt"), "A later run there").unwrap();
    })));
    let copies = crate::routine_copy::RoutineCopies::in_store(&f.store);
    let refused = settle_exact(&f.store, &copies, &f.id, &staged, Settle::Keep).unwrap_err();
    assert!(refused.contains("A later run took this copy"), "{refused}");
    assert!(!f.root.join("project/first.txt").exists());
    assert_eq!(f.read()["staged"], staged);
}

/// The routine can go while its files are being written: they are kept, and nobody is sent back to a card that is gone.
#[test]
fn a_keep_whose_routine_goes_meanwhile_says_what_was_kept() {
    use crate::routine_recovery::{Settle, settle_exact};

    let f = copy_fixture();
    let (_, _, staged) = left_waiting_in_electron(&f);
    let store = f.store.clone();
    crate::routine_copy::BEFORE_WRITING.with(|hook| *hook.borrow_mut() = Some(Box::new(move || {
        store.save_json("routines.json", &json!({"schemaVersion": 1, "routines": []})).unwrap();
    })));
    let copies = crate::routine_copy::RoutineCopies::in_store(&f.store);
    let said = settle_exact(&f.store, &copies, &f.id, &staged, Settle::Keep).unwrap();
    assert_eq!(said, "Kept: 1 file written into the folder.");
    assert_eq!(std::fs::read_to_string(f.root.join("project/first.txt")).unwrap(), "From Electron");
}

#[test]
fn f1303_unread_copy_work_is_held_and_never_counted_as_unchanged() {
    for restarted in [false, true] {
        for damaged_receipt in ["manifest", "source"] {
            let f = copy_fixture();
            let r = f.restart();
            ok(r.run(&f.id, None));
            let copy = f.host.copies.as_ref().unwrap().path(&f.id).unwrap();
            let output = copy.join("receipt.txt");
            std::fs::write(&output, b"finished work").unwrap();
            let bad = copy.parent().unwrap().join(format!("{}.{damaged_receipt}.json", f.id));
            std::fs::write(&bad, b"not JSON").unwrap();
            let copies = f.host.copies.as_ref().unwrap();
            if damaged_receipt == "manifest" {
                assert!(copies.changes(&f.id).is_err(), "fixture: changes are unreadable");
            } else {
                assert!(copies.source(&f.id).is_none(), "fixture: the source receipt is unreadable");
                assert_eq!(copies.changes(&f.id).unwrap().changed, vec!["receipt.txt"]);
            }
            f.complete("mission_1");
            if restarted {
                drop(r);
                f.restart().reconcile().unwrap();
            } else {
                r.on_run_ended("mission_1").unwrap();
            }
            assert_eq!(std::fs::read(&output).expect("the finished work was kept"), b"finished work");
            if !restarted {
                assert!(f.host.last_notice().contains("in its copy could not be read"));
                assert!(!f.host.last_notice().contains("Nothing changed"));
            }
            assert_eq!(std::fs::read(&bad).unwrap(), b"not JSON");
            assert_eq!(f.read()["runs"], 0);
            assert!(f.read().get("staged").is_none());
            let held = f.execution();
            assert_eq!((&held["status"], &held["canContinue"]), (&json!("held"), &json!(false)));
            assert!(text(&held["reason"]).contains("in its copy could not be read"));
            assert_eq!(held["missionId"], "mission_1");
            // A later look and a fresh attempt must not discard that work.
            let next = f.restart();
            next.reconcile().unwrap();
            assert!(next.run(&f.id, None).unwrap().is_err());
            assert_eq!(f.started(), 1);
            assert_eq!(std::fs::read(&output).unwrap(), b"finished work");
        }
    }
}

#[test]
fn f1303_a_readable_copy_with_no_changes_is_counted_and_removed() {
    let f = copy_fixture();
    let r = f.restart();
    ok(r.run(&f.id, None));
    let copy = f.host.copies.as_ref().unwrap().path(&f.id).unwrap();
    assert_eq!(f.host.copies.as_ref().unwrap().changes(&f.id).unwrap(), crate::routine_copy::CopyChanges::default());
    f.complete("mission_1");
    r.on_run_ended("mission_1").unwrap();
    assert_eq!(f.read()["runs"], 1);
    assert!(f.read().get("execution").is_none());
    assert!(!copy.exists());
    assert!(f.host.last_notice().contains("Nothing changed in its copy"));
}

#[test]
fn a_failed_completion_write_leaves_progress_and_retries_accounting_on_next_reconciliation() {
    let f = fixture();
    f.steps(json!(["Only step."]));
    ok(f.restart().run(&f.id, None));
    f.complete("mission_1");
    let (flaky, runner) = f.flaky();
    flaky.fail_record_once.store(true, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(runner.reconcile().unwrap_err(), "disk full");
    assert!(f.read().get("execution").is_some());
    assert_eq!(f.read()["runs"], 0);
    f.restart().reconcile().unwrap();
    assert_eq!(f.read()["runs"], 1);
    assert!(f.read().get("execution").is_none());
}

#[test]
fn refuses_stale_and_duplicate_decisions_and_continuation_uses_the_saved_route_and_steps() {
    let f = fixture();
    ok(f.restart().run(&f.id, None));
    f.complete("mission_1");
    let next = f.restart();
    next.reconcile().unwrap();
    let e = f.execution();
    crate::routines::save(&f.store, json!({"routineId": f.id, "name": "Edited", "steps": ["Different", "Publish everything"]})).unwrap();
    assert!(next.recover(&decide(&f.id, &json!("old_attempt"), &e["step"], Decision::Continue)).unwrap().is_err());
    let request = decide(&f.id, &e["attemptId"], &e["step"], Decision::Continue);
    let answers = [next.recover(&request).unwrap().is_ok(), next.recover(&request).unwrap().is_ok()];
    assert_eq!(answers, [true, false]);
    assert_eq!(f.started(), 2);
    let last = f.host.starts().last().cloned().unwrap();
    assert_eq!((last.prompt.as_str(), last.follow_up_of.as_deref()), ("Summarise the changes.", Some("mission_1")));
    f.complete("mission_2");
    next.on_run_ended("mission_2").unwrap();
    assert_eq!(f.host.starts().last().unwrap().prompt, "Report the result.");
    assert!(next.recover(&RecoveryRequest { decision: Decision::Abandon, ..request }).unwrap().is_err());
}

#[test]
fn keep_an_interrupted_last_step_is_put_down_with_the_schedule_kept_and_the_next_run_comes_when_due_from_step_1() {
    let f = fixture();
    f.steps(json!(["Open the PR.", "Report the result."]));
    let first = f.restart();
    ok(first.run(&f.id, None));
    f.complete("mission_1");
    first.on_run_ended("mission_1").unwrap();
    let next = f.restart();
    next.reconcile().unwrap();
    let e = f.execution();
    assert_eq!((&e["step"], &e["of"], &e["status"], &e["canContinue"]), (&json!(2), &json!(2), &json!("held"), &json!(false)));
    let deciding = Utc::now();
    let request = f.request(Decision::Keep);
    ok(next.recover(&request));
    let kept = f.read();
    assert!(kept.get("execution").is_none());
    assert_eq!(kept["schedule"], json!({"kind": "every", "hours": 6}));
    assert_eq!(kept["runs"], 0);
    // Six hours from the DECISION, not from when the attempt started (0.404).
    let kept_at = at(text(&kept["lastRunAt"]));
    assert!(kept_at >= deciding - chrono::Duration::milliseconds(1) && kept_at <= Utc::now());
    next.tick(kept_at + chrono::Duration::milliseconds(60_000)).unwrap();
    assert_eq!(f.started(), 2);
    next.tick(kept_at + chrono::Duration::milliseconds(6 * 3_600_000 + 60_000)).unwrap();
    assert_eq!(f.started(), 3);
    assert_eq!(f.host.starts().last().unwrap().prompt, "Open the PR.");
    // A decision about an attempt that is gone is stale.
    assert!(next.recover(&request).unwrap().is_err());
}

#[test]
fn keep_a_routine_held_past_its_interval_does_not_start_again_the_moment_it_is_kept() {
    let f = fixture();
    ok(f.restart().run(&f.id, None));
    let next = f.restart();
    next.reconcile().unwrap();
    // Held for seven hours before anyone decided: past its six-hour interval.
    let long_ago = iso(Utc::now() - chrono::Duration::hours(7));
    f.write(|r| r["execution"]["startedAt"] = json!(long_ago));
    assert_eq!(f.execution()["startedAt"], json!(long_ago));
    let calls = f.started();
    ok(next.recover(&f.request(Decision::Keep)));
    let decided = Utc::now();
    next.tick(decided + chrono::Duration::milliseconds(60_000)).unwrap();
    assert_eq!(f.started(), calls);
    next.tick(decided + chrono::Duration::milliseconds(6 * 3_600_000 + 60_000)).unwrap();
    assert_eq!(f.started(), calls + 1);
}

#[test]
fn abandon_is_durable_acknowledgement_removes_the_schedule_and_never_claims_completion() {
    let f = fixture();
    ok(f.restart().run(&f.id, None));
    let next = f.restart();
    next.reconcile().unwrap();
    assert!(next.recover(&f.request(Decision::Continue)).unwrap().is_err());
    ok(next.recover(&f.request(Decision::Abandon)));
    f.restart().tick(f.at(4 * 86_400_000)).unwrap();
    let r = f.read();
    assert_eq!(r["execution"]["status"], "abandoned");
    assert!(r.get("schedule").is_none());
    assert_eq!(r["runs"], 0);
    assert!(r.get("lastRunAt").is_none());
    assert_eq!(f.started(), 1);
}

#[test]
fn question_and_unreadable_question_receipts_hold_even_the_final_step_without_counting() {
    for throws in [false, true] {
        let f = fixture();
        f.steps(json!(["Only step."]));
        ok(f.restart().run(&f.id, None));
        f.complete("mission_1");
        if throws {
            f.host.asked_throws.store(true, std::sync::atomic::Ordering::SeqCst);
        } else {
            f.host.asked.lock().unwrap().as_mut().unwrap().insert("mission_1".into());
        }
        f.restart().reconcile().unwrap();
        let e = f.execution();
        assert_eq!((&e["status"], &e["canContinue"]), (&json!("held"), &json!(false)));
        assert_eq!(f.read()["runs"], 0);
    }
}

#[test]
fn a_different_workspace_cannot_continue_an_otherwise_complete_step() {
    let f = fixture();
    ok(f.restart().run(&f.id, None));
    f.complete("mission_1");
    *f.host.workspace.lock().unwrap() = "ws_other".into();
    let next = f.restart();
    next.reconcile().unwrap();
    assert!(text(&f.execution()["reason"]).contains("original workspace"));
    assert!(next.recover(&f.request(Decision::Continue)).unwrap().is_err());
    assert_eq!(f.started(), 1);
}

#[test]
fn a_malformed_progress_receipt_is_held_instead_of_dropped_and_replayed() {
    let f = fixture();
    f.write(|r| r["execution"] = json!({"nonsense": true}));
    f.restart().tick(f.at(4 * 86_400_000)).unwrap();
    assert_eq!(f.execution()["status"], "held");
    assert_eq!(f.started(), 0);
}

#[test]
fn store_refuses_overwriting_an_active_attempt_and_duplicate_completion() {
    let f = fixture();
    ok(f.restart().run(&f.id, None));
    let e = f.execution();
    let attempt = text(&e["attemptId"]).to_owned();
    assert!(progress::save_progress(&f.store, &f.id, &e, None).unwrap_err().contains("changed"));
    assert!(progress::record_run(&f.store, &f.id, &attempt, None, None).unwrap_err().contains("completion"));
    let mut last = e.clone();
    last["step"] = json!(3);
    progress::save_progress(&f.store, &f.id, &last, Some(&attempt)).unwrap();
    progress::record_run(&f.store, &f.id, &attempt, None, None).unwrap();
    assert!(progress::record_run(&f.store, &f.id, &attempt, None, None).unwrap_err().contains("completion"));
    assert_eq!(f.read()["runs"], 1);
}

#[test]
fn a_returned_spawn_boundary_failure_remains_uncertain_and_does_not_use_routine_blocked_retry_wording() {
    let f = fixture();
    *f.host.refuse.lock().unwrap() = Some(StartError::Refused { code: "RUNTIME_START_FAILED".into(), message: "spawn result unavailable".into() });
    // Seven hours past the routine's own creation, so it is due.
    let later = f.at(7 * 3_600_000);
    let runner = f.restart();
    runner.tick(later).unwrap();
    runner.tick(later + chrono::Duration::milliseconds(60_000)).unwrap();
    assert_eq!(f.started(), 1);
    assert_eq!(f.execution()["status"], "held");
    assert!(f.host.blocked().is_empty());
}

#[test]
fn same_session_completion_persistence_failures_are_reconciled_on_the_next_tick() {
    let f = fixture();
    f.steps(json!(["Only step."]));
    let (flaky, runner) = f.flaky();
    ok(runner.run(&f.id, None));
    f.complete("mission_1");
    flaky.fail_record_once.store(true, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(runner.on_run_ended("mission_1").unwrap_err(), "disk full");
    runner.tick(f.at(0)).unwrap();
    assert_eq!(f.read()["runs"], 1);
    assert!(f.read().get("execution").is_none());
    assert_eq!(f.started(), 1);
}

#[test]
fn an_old_step_acknowledgement_cannot_abandon_a_later_held_step_of_the_same_attempt() {
    let f = fixture();
    ok(f.restart().run(&f.id, None));
    f.complete("mission_1");
    let second = f.restart();
    second.reconcile().unwrap();
    let old = f.execution();
    ok(second.recover(&decide(&f.id, &old["attemptId"], &old["step"], Decision::Continue)));
    let third = f.restart();
    third.reconcile().unwrap();
    assert!(third.recover(&decide(&f.id, &old["attemptId"], &old["step"], Decision::Abandon)).unwrap().is_err());
    let e = f.execution();
    assert_eq!((&e["status"], &e["step"]), (&json!("held"), &json!(2)));
    assert!(f.read().get("schedule").is_some());
}

#[test]
fn repeated_reconciliation_does_not_create_an_event_reload_feedback_loop() {
    let f = fixture();
    ok(f.restart().run(&f.id, None));
    let runner = f.restart();
    runner.reconcile().unwrap();
    let count = f.host.updates.lock().unwrap().len();
    runner.reconcile().unwrap();
    runner.reconcile().unwrap();
    assert_eq!(f.host.updates.lock().unwrap().len(), count);
    assert_eq!(f.execution()["status"], "held");
}

// apps/desktop/src/main/a-routine-works-in-a-copy.test.ts:183
// case: keeps what waits when the routine is read back, and drops it if it does not read
#[test]
fn a_staged_copy_reads_back_and_only_its_bad_receipt_is_dropped() {
    let f = fixture();
    let staged = json!({"attemptId": "a1", "finishedAt": "2026-10-01T10:00:00.000Z", "folder": "C:/work", "changed": ["receipt.md"], "deleted": []});
    f.write(|r| {
        r["inCopy"] = json!(true);
        r["staged"] = staged.clone();
    });
    let read = f.read();
    assert_eq!((&read["inCopy"], &read["staged"]), (&json!(true), &staged));
    f.write(|r| r["staged"]["changed"] = json!([42]));
    let read = f.read();
    assert_eq!((&read["name"], &read["inCopy"]), (&json!("Release"), &json!(true)));
    assert!(read.get("staged").is_none(), "a malformed path drops only the staged receipt");
}

// apps/desktop/src/main/a-routine-keeps-going-until-its-check-passes.test.ts:109
// case: a last failure reads back from the file, and one that does not read is dropped (0.536)
#[test]
fn a_last_failure_reads_back_and_invalid_failures_are_dropped() {
    let f = fixture();
    f.write(|r| r["lastFailed"] = json!("The check still fails."));
    assert_eq!(f.read()["lastFailed"], "The check still fails.");
    for malformed in [json!("x".repeat(601)), json!(42)] {
        f.write(|r| r["lastFailed"] = malformed);
        let read = f.read();
        assert_eq!(read["name"], "Release");
        assert!(read.get("lastFailed").is_none(), "a bad failure never survives as a field");
    }
}

// apps/desktop/src/main/a-routine-keeps-going-until-its-check-passes.test.ts:125
// case: keeps 1 to 5 fixes, and drops a goal that does not read rather than the routine
#[test]
fn one_through_five_integer_fixes_read_and_a_bad_goal_drops_only_the_goal() {
    let f = fixture();
    let tries: Vec<bool> = [json!(0), json!(1), json!(5), json!(6), json!(2.5)].iter().map(|t| progress::valid_goal(&json!({"tries": t}))).collect();
    assert_eq!(tries, [false, true, true, false, false]);
    f.write(|r| r["untilCheck"] = json!({"tries": 3}));
    assert_eq!(f.read()["untilCheck"], json!({"tries": 3}));
    f.write(|r| r["untilCheck"] = json!({"tries": 99}));
    let read = f.read();
    assert_eq!(read["name"], "Release");
    assert!(read.get("untilCheck").is_none(), "a bad goal never survives as a field");
}

#[test]
fn settling_a_copy_runs_changes_is_one_decision() {
    let f = fixture();
    f.write(|r| r["staged"] = json!({"attemptId": "a1", "finishedAt": "2026-10-01T10:00:00.000Z", "folder": "/w", "changed": ["a"], "deleted": []}));
    assert_eq!(progress::settle_staged(&f.store, &f.id, "a0").unwrap_err(), "Those changes were already kept or discarded; reload Routines.");
    progress::settle_staged(&f.store, &f.id, "a1").unwrap();
    assert!(f.read().get("staged").is_none());
    assert!(progress::settle_staged(&f.store, &f.id, "a1").is_err());
}

// case: routine-runner.ts:594 — a recovery decision is refused unless the execution is held, even when its attempt and step match
#[test]
fn a_decision_about_a_running_step_is_stale_even_when_its_attempt_and_step_match() {
    let f = fixture();
    let runner = f.restart();
    ok(runner.run(&f.id, None));
    let e = f.execution();
    assert_ne!(e["status"], json!("held"), "the step must still be running for this case");
    for decision in [Decision::Keep, Decision::Abandon, Decision::Continue] {
        let refused = runner.recover(&decide(&f.id, &e["attemptId"], &e["step"], decision)).unwrap();
        assert_eq!(refused.unwrap_err(), "This recovery decision is stale. Reload routines and review the current attempt.");
    }
    assert_eq!(f.execution(), e);
    assert!(f.read().get("schedule").is_some());
    assert_eq!(f.started(), 1);
}

/// A second routine beside the fixture's, due an hour after it was made. The fixture's own is due after six.
fn hourly(f: &F) -> String {
    crate::routines::save_with_receipt(
        &f.store,
        json!({"name": "Hourly", "teammateId": "tm_one", "steps": ["Look."], "schedule": {"kind": "every", "hours": 1}}),
    )
    .unwrap()["routineId"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn a_checkers_very_long_answer_holds_its_own_routine_and_the_next_one_still_starts() {
    let f = fixture();
    crate::routines::save(&f.store, json!({"routineId": f.id, "name": "Release", "steps": ["Check it."], "handOffs": [{"check": true}]})).unwrap();
    let other = hourly(&f);
    let runner = f.restart();
    ok(runner.run(&f.id, None));
    f.complete("mission_1");
    f.host.reply("mission_1", &format!("VERDICT: CHANGES NEEDED: {}", "a".repeat(5_000)));
    assert_eq!(runner.tick(f.at(2 * 3_600_000)).unwrap(), vec![other]);
    let e = f.execution();
    assert_eq!(e["status"], "held");
    let reason = text(&e["reason"]);
    assert!(reason.contains("the checker, asked for changes: aaa") && reason.ends_with("then run the routine again."), "{reason}");
    assert_eq!(f.read()["runs"], 0);
}

#[test]
fn a_routine_whose_end_cannot_be_written_is_said_and_stops_no_other() {
    let f = fixture();
    f.steps(json!(["Only step."]));
    let other = hourly(&f);
    ok(f.restart().run(&f.id, None));
    f.complete("mission_1");
    let (flaky, runner) = f.flaky();
    flaky.fail_record_once.store(true, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(runner.tick(f.at(2 * 3_600_000)).unwrap_err(), "disk full");
    assert_eq!(f.started(), 2, "the other routine was due and had nothing wrong with it");
    assert_eq!(progress::get(&f.store, &other).unwrap().unwrap()["execution"]["status"], "running");
}

#[test]
fn a_copy_run_may_change_as_many_files_as_a_copy_may_hold() {
    let left = |count: usize| {
        let names: Vec<String> = (0..count).map(|n| format!("src/{n}.ts")).collect();
        json!({"attemptId": "a1", "finishedAt": "2026-10-01T10:00:00.000Z", "folder": "/w", "changed": names, "deleted": []})
    };
    assert!(progress::valid_staged(&left(3_000)));
    assert!(progress::valid_staged(&left(20_000)));
    assert!(!progress::valid_staged(&left(20_001)));
}

#[test]
fn one_routine_whose_end_cannot_be_written_does_not_keep_another_from_being_recorded() {
    let f = fixture();
    f.steps(json!(["Only step."]));
    // A second teammate, so that both routines can run at once.
    let mut team = crate::people::team(&f.store).unwrap();
    let mut two = team["teammates"][0].clone();
    two["teammateId"] = json!("tm_two");
    two["name"] = json!("Two");
    team["teammates"].as_array_mut().unwrap().push(two);
    f.store.save_json("teammates.json", &team).unwrap();
    let other = crate::routines::save_with_receipt(
        &f.store,
        json!({"name": "Other", "teammateId": "tm_two", "steps": ["Look."], "schedule": {"kind": "every", "hours": 1}}),
    )
    .unwrap()["routineId"]
        .as_str()
        .unwrap()
        .to_owned();
    let runner = f.restart();
    ok(runner.run(&f.id, None));
    ok(runner.run(&other, None));
    f.complete("mission_1");
    f.complete("mission_2");
    let (flaky, runner) = f.flaky();
    flaky.fail_record_once.store(true, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(runner.reconcile().unwrap_err(), "disk full");
    let runs = |id: &str| progress::get(&f.store, id).unwrap().unwrap()["runs"].clone();
    let recorded = [runs(&f.id), runs(&other)];
    assert!(recorded.contains(&json!(1)) && recorded.contains(&json!(0)), "{recorded:?}");
}

/// The room kept for a starting step holds a short reason. One held for a long one is held all the same.
#[test]
fn a_step_held_for_more_than_there_is_room_for_is_still_held() {
    let f = fixture();
    let (flaky, runner) = f.flaky();
    f.host.once.lock().unwrap().push_back(Box::new(|_| Err(StartError::Refused { code: "UNSURE".into(), message: "\u{1}".repeat(3_000) })));
    *flaky.fail_save.lock().unwrap() = Some(Box::new(|e| e["reason"].as_str().is_some_and(|why| why.chars().count() > 400).then(|| crate::store::ROUTINES_FULL.to_owned())));
    assert!(runner.run(&f.id, None).unwrap().is_err());
    let held = f.execution();
    assert_eq!(held["status"], "held", "{held}");
    assert!(held["reason"].as_str().unwrap().starts_with("Dispatch not confirmed for step 1: "), "{held}");
    assert!(held["reason"].to_string().len() < 2_000);
}

/// Putting down a run that stopped part way takes its own copy with it, never a copy made since for another run.
#[test]
fn putting_down_a_held_run_leaves_a_copy_of_another_generation_alone() {
    for replaced in [false, true] {
        let f = copy_fixture();
        ok(f.restart().run(&f.id, None));
        let copies = f.host.copies.as_ref().unwrap();
        let copy = copies.path(&f.id).unwrap();
        let next = f.restart();
        next.reconcile().unwrap();
        assert_eq!(f.execution()["status"], "held");
        if replaced {
            copies.make_for_run(&f.id, &f.root.join("project")).unwrap();
            std::fs::write(copy.join("second.txt"), "Second run").unwrap();
        }
        ok(next.recover(&f.request(Decision::Abandon)));
        assert_eq!(f.read()["execution"]["status"], "abandoned");
        if replaced {
            assert_eq!(std::fs::read_to_string(copy.join("second.txt")).unwrap(), "Second run");
        } else {
            assert!(!copy.exists(), "its own copy goes with it");
        }
    }
}

/// Keep or Discard settles the changes its card showed. Once those are settled and a later run has left changes of its
/// own, the old card is refused, and the later run's files stay out of the folder and in its copy.
#[test]
fn an_old_card_cannot_settle_a_later_runs_changes() {
    use crate::routine_recovery::{Settle, settle_exact};

    for decision in [Settle::Keep, Settle::Discard] {
        let f = copy_fixture();
        let runner = f.restart();
        ok(runner.run(&f.id, None));
        let copies = f.host.copies.as_ref().unwrap();
        let copy = copies.path(&f.id).unwrap();
        std::fs::write(copy.join("first.txt"), "First run").unwrap();
        f.complete("mission_1");
        runner.on_run_ended("mission_1").unwrap();
        let shown = f.read()["staged"].clone();
        settle_exact(&f.store, copies, &f.id, &shown, Settle::Discard).unwrap();

        ok(runner.run(&f.id, None));
        std::fs::write(copy.join("second.txt"), "Second run").unwrap();
        f.complete("mission_2");
        runner.on_run_ended("mission_2").unwrap();
        let later = f.read()["staged"].clone();
        assert!(later.is_object() && later != shown, "{later}");

        let said = settle_exact(&f.store, copies, &f.id, &shown, decision).unwrap_err();
        assert!(said.contains("already kept or discarded"), "{said}");
        assert_eq!(f.read()["staged"], later);
        assert!(!f.root.join("project/second.txt").exists());
        assert_eq!(std::fs::read_to_string(copy.join("second.txt")).unwrap(), "Second run");
    }
}
