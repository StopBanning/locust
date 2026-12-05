//! a-routine-step-on-a-held-session-never-started.test.ts (2 Dec 2026, session-lock.ts): the lock is taken before the
//! mission is created, so a SESSION_HELD refusal proves nothing started. It must never read as "Dispatch not confirmed
//! ... Review external work", the irreversible-uncertainty path, for something that is certain. Built as
//! a_routine_at_the_monthly_limit_tests.rs is: the runner on the native store, the runner tests' host.
use super::*;
use crate::routine_runner::tests::Fake;
use crate::routine_runner::{Begun, Phase, RoutineRunner, StartError};
use std::sync::Arc;

const HELD: &str = "the Rust app is running this conversation right now.";

#[derive(Clone, Copy)]
enum Says {
    Ok,
    Held,
}

fn harness(store: &Store, answers: &[Says]) -> (String, RoutineRunner, Arc<Fake>) {
    save(store, json!({"name": "Nightly check", "teammateId": "codec", "steps": ["Check the build.", "Say done."], "learnedFrom": []})).unwrap();
    let id = list(store).unwrap()["routines"][0]["routineId"].as_str().unwrap().to_owned();
    let host = Arc::new(Fake::default());
    for (n, answer) in answers.iter().copied().enumerate() {
        host.once.lock().unwrap().push_back(Box::new(move |_| match answer {
            Says::Held => Err(StartError::Refused { code: "SESSION_HELD".into(), message: HELD.into() }),
            Says::Ok => Ok(Begun { mission_id: format!("mission_{}", n + 1), run_id: format!("run_{}", n + 1) }),
        }));
    }
    (id, RoutineRunner::new(Arc::new(progress::StoreRoutines(store.clone())), host.clone()), host)
}

fn execution(store: &Store, id: &str) -> Value {
    list(store).unwrap()["routines"].as_array().unwrap().iter().find(|r| r["routineId"] == id).map_or(Value::Null, |r| r["execution"].clone())
}

// case: step 1: its progress clears, nothing is held, the refusal is the answer
#[test]
fn step_1_its_progress_clears_nothing_is_held_the_refusal_is_the_answer() {
    let (root, store) = fixture();
    let (id, runner, _) = harness(&store, &[Says::Held]);
    match runner.run(&id, None) {
        Ok(Err(refused)) => assert!(refused.contains(HELD), "{refused}"),
        other => panic!("not a refusal: {other:?}"),
    }
    assert!(execution(&store, &id).is_null(), "{}", execution(&store, &id));
    std::fs::remove_dir_all(root).unwrap();
}

// case: a follow-up step: held as NOT STARTED in its own words, never uncertain, and able to go on
#[test]
fn a_follow_up_step_held_as_not_started_in_its_own_words_never_uncertain_and_able_to_go_on() {
    let (root, store) = fixture();
    let (id, runner, host) = harness(&store, &[Says::Ok, Says::Held]);
    assert!(matches!(runner.run(&id, None), Ok(Ok(_))));
    host.phase("mission_1", Phase::Completed);
    runner.on_run_ended("mission_1").unwrap();
    let held = execution(&store, &id);
    assert_eq!(held["status"], "held", "{held}");
    assert_eq!(held["reason"], json!(format!("Step 2 was not started: {HELD}")));
    assert!(!held["reason"].as_str().unwrap_or("").contains("Dispatch not confirmed"));
    assert_eq!(held["canContinue"], true);
    std::fs::remove_dir_all(root).unwrap();
}
