//! A PERSON'S DECISIONS ON A ROUTINE: a held attempt continued, kept or abandoned (main/routine-recovery-ipc.ts,
//! shared/routine-recovery.ts), and a copy run's changes kept or discarded (main/index.ts, `ROUTINE_SETTLE_CHANNEL`).
//!
//! Electron validates these in main because the renderer is not trusted. Native has no renderer process, so there is
//! no sender to check; the request's own shape is still checked, and a failure to record is said in Electron's words.
use crate::routine_copy::{BringIn, RoutineCopies};
use crate::routine_runner::{Decision, RecoveryRequest, RoutineRunner};
use crate::store::Store;
use serde_json::Value;

fn id_ok(v: &Value) -> bool {
    v.as_str().is_some_and(|s| (1..=100).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
}

/// `isRoutineRecoveryRequest`.
pub fn request_of(v: &Value) -> Option<RecoveryRequest> {
    if !id_ok(&v["routineId"]) || !id_ok(&v["attemptId"]) {
        return None;
    }
    let step = v["step"].as_u64().filter(|s| (1..=12).contains(s))?;
    let decision = match v["decision"].as_str()? {
        "continue" => Decision::Continue,
        "abandon" => Decision::Abandon,
        "keep" => Decision::Keep,
        _ => return None,
    };
    Some(RecoveryRequest { routine_id: v["routineId"].as_str()?.into(), attempt_id: v["attemptId"].as_str()?.into(), step, decision })
}

/// `decideRoutineRecovery`, without the sender check native has no use for.
pub fn decide(input: &Value, workspace_chosen: bool, runner: Option<&RoutineRunner>) -> Result<(), String> {
    let Some(request) = request_of(input) else {
        return Err("Invalid routine recovery request.".into());
    };
    let Some(runner) = runner.filter(|_| workspace_chosen) else {
        return Err("Open the original project folder before reviewing this routine.".into());
    };
    match runner.recover(&request) {
        Ok(answer) => answer,
        Err(_) => Err("Recovery could not be recorded or started. Check disk access and the saved mission, then reload routines. No automatic replay will occur.".into()),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Settle {
    Keep,
    Discard,
}

/// A copy run's changes, settled by the person. Keep writes them into the folder the copy was made from -- and
/// nothing at all when the person has since changed any of those same files; Discard throws the copy away. Ok is
/// what to say; Err is the refusal, said.
pub fn settle(store: &Store, copies: &RoutineCopies, routine_id: &str, decision: Settle) -> Result<String, String> {
    settle_current(store, copies, routine_id, None, decision)
}

/// The card's own press: only the changes it showed (`expected`), never a later run's.
pub fn settle_exact(store: &Store, copies: &RoutineCopies, routine_id: &str, expected: &Value, decision: Settle) -> Result<String, String> {
    settle_current(store, copies, routine_id, Some(expected), decision)
}

fn settle_current(store: &Store, copies: &RoutineCopies, routine_id: &str, expected: Option<&Value>, decision: Settle) -> Result<String, String> {
    use crate::routines::progress;

    let read = || progress::get(store, routine_id)
        .map_err(|_| "Your routines could not be read, so nothing was kept or discarded. Reload routines, then try again.");
    // The older phone request names only the routine. Snapshot its receipt
    // before taking the gate, then verify it just like a desktop card.
    let snapshot;
    let expected = match expected {
        Some(shown) => Some(shown),
        None => {
            snapshot = read()?.and_then(|mut routine| routine.as_object_mut()?.remove("staged"));
            snapshot.as_ref()
        }
    };
    let _gate = progress::try_run_gate(store, routine_id)?;
    let routine = read()?.unwrap_or(Value::Null);
    let Some(staged) = routine.get("staged").filter(|staged| Some(*staged) == expected) else {
        return Err("Those changes were already kept or discarded.".into());
    };
    let name = routine["name"].as_str().unwrap_or("");
    let said = match decision {
        // A copy that is gone, or is another run's, is no reason to hold the routine up: only the note goes, and
        // `discard_settled_copy` leaves such a copy alone.
        Settle::Discard => {
            format!("Discarded. Nothing from that run of \"{name}\" reached the folder.")
        }
        Settle::Keep => match copies.keep_staged(routine_id, staged)? {
            BringIn::Brought(files) => format!("Kept: {} file{} written into the folder.", files.len(), if files.len() == 1 { "" } else { "s" }),
            BringIn::YourChanges(files) => {
                let named = if files.len() <= 3 { files.join(", ") } else { format!("{} and {} more", files[..3].join(", "), files.len() - 3) };
                return Err(format!("Not kept: you have changed {named} since it ran, so nothing was written. Discard its changes, or put those files back and Keep again."));
            }
            BringIn::Nothing => "Nothing to write: the folder already matches.".into(),
        },
    };
    if let Err(why) = progress::settle_staged_exact(store, routine_id, staged) {
        // The routine went while its files were written: there is no card left to press Keep on.
        if matches!(decision, Settle::Keep) && matches!(read(), Ok(None)) {
            discard_settled_copy(copies, routine_id, staged);
            return Ok(said);
        }
        return Err(match decision {
            Settle::Keep => format!("{said} That could not be saved: {why} Press Keep once more."),
            Settle::Discard => why,
        });
    }
    discard_settled_copy(copies, routine_id, staged);
    Ok(said)
}

#[cfg(test)]
thread_local! {
    static AFTER_SETTLE_SAVE: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(crate) fn after_settle_save_for_test(f: impl FnOnce() + 'static) {
    AFTER_SETTLE_SAVE.with(|hook| *hook.borrow_mut() = Some(Box::new(f)));
}

fn discard_settled_copy(copies: &RoutineCopies, routine_id: &str, staged: &Value) {
    #[cfg(test)]
    AFTER_SETTLE_SAVE.with(|hook| {
        if let Some(f) = hook.borrow_mut().take() {
            f();
        }
    });
    if copies.source_for(routine_id, staged).is_ok() {
        let _ = copies.discard(routine_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn routines_that_cannot_be_read_are_not_said_to_be_settled_already() {
        let root = std::env::temp_dir().join(format!("locust-settle-{}", crate::invariants::unique_nanos()));
        std::fs::create_dir_all(root.join("electron")).unwrap();
        let store = Store::new(root.join("native"), root.join("electron")).unwrap();
        store.save_json("routines.json", &json!({"schemaVersion": 1, "routines": []})).unwrap();
        let copies = RoutineCopies::in_store(&store);
        assert_eq!(settle(&store, &copies, "rt_x", Settle::Keep).unwrap_err(), "Those changes were already kept or discarded.");
        std::fs::write(store.root().join("routines.json"), "damaged").unwrap();
        assert!(settle(&store, &copies, "rt_x", Settle::Keep).unwrap_err().starts_with("Your routines could not be read"));
        let _ = std::fs::remove_dir_all(&root);
    }

    // routine-recovery.test.ts, "main IPC validates the sender, workspace, request and reports persistence failures":
    // the request and the workspace; native has no sender to validate.
    #[test]
    fn validates_the_workspace_and_the_request_and_reports_persistence_failures() {
        let request = json!({"routineId": "rt_x", "attemptId": "attempt_1", "step": 1, "decision": "abandon"});
        assert_eq!(request_of(&request), Some(RecoveryRequest { routine_id: "rt_x".into(), attempt_id: "attempt_1".into(), step: 1, decision: Decision::Abandon }));
        assert_eq!(decide(&request, false, None).unwrap_err(), "Open the original project folder before reviewing this routine.");
        for bad in [json!({"routineId": "rt_x", "attemptId": "attempt_1", "step": 1, "decision": "replay"}), Value::Null, json!({"routineId": "../x", "attemptId": "a", "step": 1, "decision": "keep"}), json!({"routineId": "rt_x", "attemptId": "a", "step": 13, "decision": "keep"})] {
            assert_eq!(decide(&bad, true, None).unwrap_err(), "Invalid routine recovery request.");
        }
        // A store that cannot be read: the decision is not recorded, and said so.
        struct Broken;
        impl crate::routine_runner::Routines for Broken {
            fn get(&self, _: &str) -> Result<Option<Value>, String> { Err("disk full".into()) }
            fn list(&self) -> Result<Vec<Value>, String> { Err("disk full".into()) }
            fn record_run(&self, _: &str, _: &str, _: Option<Value>, _: Option<String>) -> Result<(), String> { Err("disk full".into()) }
            fn save_progress(&self, _: &str, _: &Value, _: Option<&str>) -> Result<(), String> { Err("disk full".into()) }
            fn clear_progress(&self, _: &str, _: &str) -> Result<(), String> { Err("disk full".into()) }
            fn abandon(&self, _: &str, _: &str) -> Result<(), String> { Err("disk full".into()) }
            fn keep_schedule(&self, _: &str, _: &str, _: &str) -> Result<(), String> { Err("disk full".into()) }
        }
        let host = std::sync::Arc::new(crate::routine_runner::tests::Fake::default());
        let runner = RoutineRunner::new(std::sync::Arc::new(Broken), host);
        assert!(decide(&request, true, Some(&runner)).unwrap_err().contains("Check disk access"));
    }
}
