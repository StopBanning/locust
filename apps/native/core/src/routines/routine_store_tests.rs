//! Parity tests for `apps/desktop/src/main/routine-store.test.ts`.
use super::*;
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;

struct Temp {
    root: PathBuf,
    store: Store,
}
impl Temp {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "locust-rt-store-{}",
            crate::native::uuid_v4().unwrap()
        ));
        let native = root.join("native");
        let electron = root.join("electron");
        fs::create_dir_all(&native).unwrap();
        fs::create_dir_all(&electron).unwrap();
        let folder = root.to_string_lossy().into_owned();
        fs::write(
            electron.join("teammates.json"),
            json!({
                "schemaVersion": 1,
                "teammates": [
                    {
                        "teammateId": "tm_wren",
                        "name": "Wren",
                        "hue": "lime",
                        "role": "Code & Migrations",
                        "createdAt": "2026-09-01T00:00:00.000Z",
                        "folder": folder,
                        "route": {"runtime": "cursor", "model": "composer-2.5", "mode": "ask"}
                    },
                    {
                        "teammateId": "tm_booty",
                        "name": "Booty",
                        "hue": "blue",
                        "role": "Docs & QA",
                        "createdAt": "2026-09-01T00:00:00.000Z",
                        "folder": folder,
                        "route": {"runtime": "cursor", "model": "composer-2.5", "mode": "ask"}
                    }
                ],
                "missionOwners": {},
                "settings": {}
            })
            .to_string(),
        )
        .unwrap();
        let store = Store::new(native, electron).unwrap();
        Self { root, store }
    }
    fn routines_path(&self) -> PathBuf {
        self.store.root().join("routines.json")
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn route() -> Value {
    json!({"runtime": "cursor", "model": "composer-2.5", "mode": "ask"})
}

fn fresh(overrides: Value) -> Value {
    let mut base = json!({
        "name": "Nightly tidy",
        "teammateId": "tm_wren",
        "route": route(),
        "steps": ["Read status.ts and summarise it.", "List every file, one per line."],
        "learnedFrom": ["mission_1", "mission_2"]
    });
    if let (Some(dst), Some(src)) = (base.as_object_mut(), overrides.as_object()) {
        for (k, v) in src {
            dst.insert(k.clone(), v.clone());
        }
    }
    base
}

fn latest(store: &Store) -> Value {
    progress::all(store).unwrap().pop().unwrap()
}

// Fill through the ordinary checked writer, not by planting an oversized
// file. Seven sets of 12 valid 8,000-character steps take about 2,016,000
// UTF-8 bytes; an eighth set crosses the native reader's two-MiB limit.
fn seven_large_routines(t: &Temp) -> Vec<Value> {
    let steps = vec!["界".repeat(8000); 12];
    let mut rows = Vec::new();
    for n in 0..7 {
        rows.push(save_with_receipt(&t.store, fresh(json!({
            "name": format!("Large routine {n}"), "steps": steps, "workspaceId": "ws_fixture"
        }))).unwrap());
    }
    assert_eq!(list(&t.store).unwrap()["routines"], json!(rows));
    rows
}

#[test]
fn routine_store_refuses_a_valid_definition_that_would_make_the_saved_store_unreadable() {
    let t = Temp::new();
    let rows = seven_large_routines(&t);
    let path = t.routines_path();
    let before = fs::read(&path).unwrap();
    let limit = crate::store::most_bytes("routines.json") as usize;
    let next = fresh(json!({
        "name": "One more routine", "steps": vec!["界".repeat(8000); 12],
        "workspaceId": "ws_fixture"
    }));
    assert!(before.len() <= limit);
    assert!(before.len() + 12 * 8000 * "界".len() > limit);

    let result = save_with_receipt(&t.store, next.clone());
    assert_eq!(result.unwrap_err(), "Routine store is full; reduce saved routines before starting more work.");
    assert_eq!(fs::read(&path).unwrap(), before, "the checked save must preserve the old bytes");
    let fresh_store = Store::new(t.store.root().to_path_buf(), t.store.electron().to_path_buf()).unwrap();
    assert_eq!(list(&fresh_store).unwrap()["routines"], json!(rows));
    // The person can reduce the saved routines and try the same valid save.
    remove(&fresh_store, rows[0]["routineId"].as_str().unwrap()).unwrap();
    let saved = save_with_receipt(&fresh_store, next).unwrap();
    assert_eq!(progress::get(&fresh_store, saved["routineId"].as_str().unwrap()).unwrap(), Some(saved));
}

#[test]
fn routine_store_refuses_progress_growth_before_it_makes_the_saved_store_unreadable() {
    let t = Temp::new();
    let rows = seven_large_routines(&t);
    let path = t.routines_path();
    let before = fs::read(&path).unwrap();
    let id = rows[0]["routineId"].as_str().unwrap();
    let at = "2026-09-05T00:00:00.000Z";
    let dispatch = json!({
        "attemptId": "attempt_large", "status": "dispatching", "step": 1,
        "of": 12, "steps": rows[0]["steps"], "route": rows[0]["route"],
        "workspaceId": "ws_fixture", "startedAt": at, "updatedAt": at
    });
    assert_eq!(progress::save_progress(&t.store, id, &dispatch, None).unwrap_err(),
        "Routine store is full; reduce saved routines before starting more work.");
    assert_eq!(fs::read(&path).unwrap(), before, "no progress displaced the readable file");
    let fresh_store = Store::new(t.store.root().to_path_buf(), t.store.electron().to_path_buf()).unwrap();
    assert_eq!(list(&fresh_store).unwrap()["routines"], json!(rows));
    // Prove the progress itself was admissible, once enough room is available.
    remove(&fresh_store, rows[1]["routineId"].as_str().unwrap()).unwrap();
    progress::save_progress(&fresh_store, id, &dispatch, None).unwrap();
    let saved = progress::get(&fresh_store, id).unwrap().unwrap();
    assert_eq!(saved["execution"]["attemptId"], "attempt_large");
    assert_eq!(saved["execution"]["status"], "dispatching");
}

/// The receipt of a step about to start fits, and the next one, which names its turn, would not: the agent would work
/// while its routine says it never began. So nothing starts.
#[test]
fn a_step_does_not_start_without_room_to_say_that_it_did() {
    let t = Temp::new();
    let rows = seven_large_routines(&t);
    let id = rows[0]["routineId"].as_str().unwrap();
    let at = "2026-09-05T00:00:00.000Z";
    let mut progress = json!({
        "attemptId": "attempt_large", "status": "dispatching", "step": 1,
        "of": 12, "steps": rows[0]["steps"], "route": rows[0]["route"],
        "workspaceId": "ws_fixture", "startedAt": at, "updatedAt": at
    });
    let limit = crate::store::most_bytes("routines.json") as usize;
    let whole = list(&t.store).unwrap();
    // The second routine shrinks until about `free` bytes are left beside the dispatch receipt.
    let leave = |free: usize| {
        let mut file = whole.clone();
        let at = |file: &Value, n: usize| file["routines"].as_array().unwrap().iter().position(|r| r["routineId"] == rows[n]["routineId"]).unwrap();
        let (first, second) = (at(&file, 0), at(&file, 1));
        file["routines"][second]["steps"] = json!(["a"]);
        let mut with = file.clone();
        with["routines"][first]["execution"] = progress.clone();
        let mut fill = limit - with.to_string().len() - free;
        let mut steps = vec!["a".to_owned()];
        while fill > 3 {
            let step = (fill - 3).min(7900);
            steps.push("a".repeat(step));
            fill = fill.saturating_sub(step + 3);
        }
        file["routines"][second]["steps"] = json!(steps);
        t.store.save_json("routines.json", &file).unwrap();
    };
    leave(200);
    let before = fs::read(t.routines_path()).unwrap();
    assert_eq!(progress::save_progress(&t.store, id, &progress, None).unwrap_err(), crate::store::ROUTINES_FULL);
    assert_eq!(fs::read(t.routines_path()).unwrap(), before);
    leave(5000);
    progress::save_progress(&t.store, id, &progress, None).unwrap();
    // Nor does another routine take that room while the step starts.
    let before = fs::read(t.routines_path()).unwrap();
    let other = |words: usize| save_with_receipt(&t.store, fresh(json!({"name": "Another", "steps": ["a".repeat(words)], "workspaceId": "ws_fixture"})));
    assert_eq!(other(2000).unwrap_err(), crate::store::ROUTINES_FULL);
    assert_eq!(fs::read(t.routines_path()).unwrap(), before);
    progress["status"] = json!("running");
    progress["missionId"] = json!("m".repeat(64));
    progress["runId"] = json!("r".repeat(64));
    progress::save_progress(&t.store, id, &progress, Some("attempt_large")).unwrap();
    assert_eq!(progress::get(&t.store, id).unwrap().unwrap()["lastStepMissionId"], progress["missionId"]);
    other(2000).expect("the step has said how it went");
}

/// The receipt of a step that starts leaves out the turn and run of the one before it, so it can be the shorter one: a
/// save that takes less room is no proof that there is room for what the step still has to write.
#[test]
fn a_later_step_does_not_start_without_room_either() {
    let t = Temp::new();
    let rows = seven_large_routines(&t);
    let id = rows[0]["routineId"].as_str().unwrap();
    let at = "2026-09-05T00:00:00.000Z";
    let receipt = |step: u64, status: &str| json!({
        "attemptId": "attempt_large", "status": status, "step": step,
        "of": 12, "steps": rows[0]["steps"], "route": rows[0]["route"],
        "workspaceId": "ws_fixture", "startedAt": at, "updatedAt": at
    });
    let mut running = receipt(1, "running");
    running["missionId"] = json!("m".repeat(64));
    running["runId"] = json!("r".repeat(64));
    let mut file = list(&t.store).unwrap();
    let place = |file: &Value, n: usize| file["routines"].as_array().unwrap().iter().position(|r| r["routineId"] == rows[n]["routineId"]).unwrap();
    let (first, second) = (place(&file, 0), place(&file, 1));
    file["routines"][first]["execution"] = running.clone();
    file["routines"][second]["steps"] = json!(["a"]);
    // The second routine is filled until 200 bytes are left.
    let mut fill = crate::store::most_bytes("routines.json") as usize - file.to_string().len() - 200;
    let mut steps = vec!["a".to_owned()];
    while fill > 3 {
        let step = (fill - 3).min(7900);
        steps.push("a".repeat(step));
        fill = fill.saturating_sub(step + 3);
    }
    file["routines"][second]["steps"] = json!(steps);
    t.store.save_json("routines.json", &file).unwrap();
    let before = fs::read(t.routines_path()).unwrap();
    let next = receipt(2, "dispatching");
    assert!(next.to_string().len() < running.to_string().len());
    assert_eq!(progress::save_progress(&t.store, id, &next, Some("attempt_large")).unwrap_err(), crate::store::ROUTINES_FULL);
    assert_eq!(fs::read(t.routines_path()).unwrap(), before);
}

#[test]
// case: a name is one line of printable text, bounded
fn a_name_is_one_line_of_printable_text_bounded() {
    assert!(valid_name(&json!("Nightly tidy")));
    assert!(valid_name(&json!("  spaced  ")));
    assert!(!valid_name(&json!("")));
    assert!(!valid_name(&json!("a".repeat(81))));
    assert!(!valid_name(&json!("two\nlines")));
    assert!(!valid_name(&json!(42)));
}

#[test]
// case: steps are the person's words: newlines allowed, empties and control bytes refused, count bounded
fn steps_are_the_persons_words_newlines_allowed_empties_and_control_bytes_refused_count_bounded() {
    assert!(valid_steps(&json!(["one", "two\nlines\tindented"])));
    assert!(!valid_steps(&json!([])));
    assert!(!valid_steps(&json!(["ok", "   "])));
    assert!(!valid_steps(&json!(["bell\x07"])));
    let too_many: Vec<&str> = vec!["step"; MAX_STEPS + 1];
    assert!(!valid_steps(&json!(too_many)));
    assert!(!valid_steps(&json!("not a list")));
}

#[test]
// case: keeps the folder a routine was made in, and drops one that is not a workspace id (M15)
fn keeps_the_folder_a_routine_was_made_in_and_drops_one_that_is_not_a_workspace_id() {
    let t = Temp::new();
    save(
        &t.store,
        fresh(json!({"workspaceId": "ws_0123456789abcdef0123456789abcdef"})),
    )
    .unwrap();
    let here_id = latest(&t.store)["routineId"].as_str().unwrap().to_owned();
    save(
        &t.store,
        fresh(json!({"teammateId": "tm_booty", "workspaceId": "../elsewhere"})),
    )
    .unwrap();
    let junk_id = latest(&t.store)["routineId"].as_str().unwrap().to_owned();

    assert_eq!(
        progress::get(&t.store, &here_id).unwrap().unwrap()["workspaceId"],
        "ws_0123456789abcdef0123456789abcdef"
    );
    assert!(
        progress::get(&t.store, &junk_id)
            .unwrap()
            .unwrap()
            .get("workspaceId")
            .is_none()
    );
}

#[test]
fn progress_drops_invalid_workspace_id_from_disk() {
    let t = Temp::new();
    save(&t.store, fresh(json!({}))).unwrap();
    let rid = latest(&t.store)["routineId"].as_str().unwrap().to_owned();
    let mut raw: Value = serde_json::from_str(&fs::read_to_string(t.routines_path()).unwrap()).unwrap();
    raw["routines"][0]["workspaceId"] = json!("../elsewhere");
    fs::write(t.routines_path(), raw.to_string()).unwrap();
    assert!(
        progress::get(&t.store, &rid)
            .unwrap()
            .unwrap()
            .get("workspaceId")
            .is_none()
    );
}

#[test]
// case: creates, lists, gets, corrects, counts runs and removes
fn creates_lists_gets_corrects_counts_runs_and_removes() {
    let t = Temp::new();
    save(&t.store, fresh(json!({}))).unwrap();
    let listed = progress::all(&t.store).unwrap();
    assert_eq!(listed.len(), 1);
    let routine = listed[0].clone();
    let rid = routine["routineId"].as_str().unwrap().to_owned();
    assert!(rid.starts_with("rt_"));
    assert_eq!(rid.len(), 27);
    assert!(rid[3..].bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
    assert_eq!(routine["runs"], 0);
    assert!(routine.get("lastRunAt").is_none());
    assert_eq!(progress::get(&t.store, &rid).unwrap().unwrap(), routine);

    save(
        &t.store,
        json!({"routineId": rid, "name": "Nightly tidy (v2)", "steps": ["Only this now."]}),
    )
    .unwrap();
    let corrected = progress::get(&t.store, &rid).unwrap().unwrap();
    let mut expected = routine.clone();
    expected["name"] = json!("Nightly tidy (v2)");
    expected["steps"] = json!(["Only this now."]);
    assert_eq!(corrected, expected);

    progress::save_progress(
        &t.store,
        &rid,
        &json!({
            "attemptId": "attempt_1",
            "step": 1,
            "of": 1,
            "status": "running",
            "missionId": "mission_final",
            "runId": "run_final",
            "workspaceId": "ws_test",
            "startedAt": routine["createdAt"],
            "updatedAt": routine["createdAt"],
            "steps": corrected["steps"],
            "route": corrected["route"]
        }),
        None,
    )
    .unwrap();
    progress::record_run(&t.store, &rid, "attempt_1", None, None).unwrap();
    let ran = progress::get(&t.store, &rid).unwrap().unwrap();
    assert_eq!(ran["runs"], 1);
    assert!(ran["lastRunAt"].is_string());

    remove(&t.store, &rid).unwrap();
    assert!(progress::all(&t.store).unwrap().is_empty());
}

#[test]
// case: refuses what would not round-trip, by name
fn refuses_what_would_not_round_trip_by_name() {
    let t = Temp::new();
    assert!(save(&t.store, fresh(json!({"name": ""}))).unwrap_err().contains("name"));
    assert!(save(&t.store, fresh(json!({"steps": []}))).unwrap_err().contains("steps"));
    assert!(
        save(&t.store, fresh(json!({"route": {"runtime": "cursor", "model": "x", "mode": "yolo"}})))
            .unwrap_err()
            .contains("route")
    );
    assert!(
        save(&t.store, fresh(json!({"teammateId": "../etc"})))
            .unwrap_err()
            .contains("Teammate id")
    );
    assert!(
        save(&t.store, fresh(json!({"learnedFrom": ["fine", "not fine/../"]})))
            .unwrap_err()
            .contains("provenance")
    );
    assert!(
        save(&t.store, json!({"routineId": "rt_missing", "name": "x", "steps": ["y"]}))
            .unwrap_err()
            .contains("not found")
    );
}

#[test]
// case: is bounded
fn is_bounded() {
    let t = Temp::new();
    let seeded: Vec<Value> = (0..MAX_ROUTINES)
        .map(|i| {
            json!({
                "routineId": format!("rt_seed{i}"),
                "name": format!("r{i}"),
                "teammateId": "tm_wren",
                "route": route(),
                "steps": ["Read status.ts and summarise it."],
                "learnedFrom": ["mission_1"],
                "createdAt": "2026-09-05T00:00:00.000Z",
                "runs": 0
            })
        })
        .collect();
    fs::write(
        t.routines_path(),
        json!({"schemaVersion": 1, "routines": seeded}).to_string(),
    )
    .unwrap();
    assert_eq!(progress::all(&t.store).unwrap().len(), MAX_ROUTINES);
    assert!(save(&t.store, fresh(json!({}))).unwrap_err().contains("Too many"));
}

#[test]
// case: drops every routine of a teammate who is gone, and only theirs
fn drops_every_routine_of_a_teammate_who_is_gone_and_only_theirs() {
    let t = Temp::new();
    save(&t.store, fresh(json!({"teammateId": "tm_wren"}))).unwrap();
    save(&t.store, fresh(json!({"teammateId": "tm_booty", "name": "Booty routine"}))).unwrap();
    let kept = progress::all(&t.store)
        .unwrap()
        .into_iter()
        .find(|r| r["teammateId"] == "tm_booty")
        .unwrap();
    let gone = progress::all(&t.store)
        .unwrap()
        .into_iter()
        .find(|r| r["teammateId"] == "tm_wren")
        .unwrap();
    // Each has worked in a copy of its folder.
    let copies = crate::routine_copy::RoutineCopies::in_store(&t.store);
    let folder = crate::routine_copy::tests::temp("locust-routine-store-folder-");
    let of_gone = copies.make(gone["routineId"].as_str().unwrap(), &folder.0).unwrap();
    let of_kept = copies.make(kept["routineId"].as_str().unwrap(), &folder.0).unwrap();

    // Removing the teammate through people::remove_teammate invokes routines::remove_for_teammate.
    crate::people::remove_teammate(&t.store, "tm_wren").unwrap();
    assert_eq!(progress::all(&t.store).unwrap(), vec![kept]);
    assert!(!of_gone.exists() && of_kept.is_dir(), "the copy goes with its routine, and only that one");
}

#[test]
// case: writes a file a fresh store reads back identically
fn writes_a_file_a_fresh_store_reads_back_identically() {
    let t = Temp::new();
    save(&t.store, fresh(json!({}))).unwrap();
    let routine = latest(&t.store);
    let again = Store::new(t.store.root().to_path_buf(), t.store.electron().to_path_buf()).unwrap();
    assert_eq!(progress::all(&again).unwrap(), vec![routine]);
    let raw: Value = serde_json::from_str(&fs::read_to_string(t.routines_path()).unwrap()).unwrap();
    assert_eq!(raw["schemaVersion"], 1);
}

#[test]
// case: treats a damaged or foreign file as unreadable, and a damaged routine as absent
fn treats_a_damaged_or_foreign_file_as_unreadable_and_a_damaged_routine_as_absent() {
    assert_eq!(parsed_file("not json").unwrap_err(), UNREADABLE);
    assert_eq!(
        parsed_file(&json!({"schemaVersion": 2, "routines": []}).to_string()).unwrap_err(),
        UNREADABLE
    );
    let t = Temp::new();
    let torn = r#"{"schemaVersion":1,"routines":["#;
    fs::write(t.routines_path(), torn).unwrap();
    assert_eq!(list(&t.store).unwrap_err(), UNREADABLE);
    assert_eq!(save(&t.store, fresh(json!({}))).unwrap_err(), UNREADABLE);
    assert_eq!(fs::read_to_string(t.routines_path()).unwrap(), torn);

    let bad = json!({
        "schemaVersion": 1,
        "routines": [
            fresh(json!({"routineId": "rt_ok", "createdAt": "2026-09-05T00:00:00.000Z", "runs": 0})),
            fresh(json!({"routineId": "rt_ok", "createdAt": "2026-09-05T00:00:00.000Z", "runs": 0})),
            fresh(json!({"routineId": "rt_bad", "steps": [], "createdAt": "2026-09-05T00:00:00.000Z", "runs": 0})),
            fresh(json!({"routineId": "rt_neg", "createdAt": "2026-09-05T00:00:00.000Z", "runs": -1}))
        ]
    })
    .to_string();
    let ids: Vec<String> = parsed_file(&bad).unwrap()["routines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["routineId"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(ids, vec!["rt_ok"]);

    let t2 = Temp::new();
    fs::write(t2.routines_path(), "{{{").unwrap();
    assert_eq!(list(&t2.store).unwrap_err(), UNREADABLE);
}

#[test]
// case: keeps a schedule, corrects it, clears it with null, and leaves it alone when unmentioned
fn keeps_a_schedule_corrects_it_clears_it_with_null_and_leaves_it_alone_when_unmentioned() {
    let t = Temp::new();
    save(&t.store, fresh(json!({"schedule": {"kind": "every", "hours": 4}}))).unwrap();
    let made = latest(&t.store);
    let rid = made["routineId"].as_str().unwrap().to_owned();
    assert_eq!(made["schedule"], json!({"kind": "every", "hours": 4}));

    save(
        &t.store,
        json!({"routineId": rid, "name": made["name"], "steps": made["steps"], "schedule": {"kind": "daily", "at": "07:30"}}),
    )
    .unwrap();
    assert_eq!(
        progress::get(&t.store, &rid).unwrap().unwrap()["schedule"],
        json!({"kind": "daily", "at": "07:30"})
    );

    save(
        &t.store,
        json!({"routineId": rid, "name": "Renamed", "steps": made["steps"]}),
    )
    .unwrap();
    assert_eq!(
        progress::get(&t.store, &rid).unwrap().unwrap()["schedule"],
        json!({"kind": "daily", "at": "07:30"})
    );

    save(
        &t.store,
        json!({"routineId": rid, "name": "Renamed", "steps": made["steps"], "schedule": null}),
    )
    .unwrap();
    assert!(progress::get(&t.store, &rid).unwrap().unwrap().get("schedule").is_none());
}

#[test]
// case: refuses a schedule it cannot keep, and drops a malformed one from disk without dropping the routine
fn refuses_a_schedule_it_cannot_keep_and_drops_a_malformed_one_from_disk_without_dropping_the_routine() {
    let t = Temp::new();
    assert!(
        save(&t.store, fresh(json!({"schedule": {"kind": "every", "hours": 0}})))
            .unwrap_err()
            .contains("schedule")
    );
    save(&t.store, fresh(json!({}))).unwrap();
    let made = latest(&t.store);
    let rid = made["routineId"].as_str().unwrap().to_owned();
    assert!(
        save(
            &t.store,
            json!({"routineId": rid, "name": made["name"], "steps": made["steps"], "schedule": {"kind": "daily", "at": "25:00"}})
        )
        .unwrap_err()
        .contains("schedule")
    );

    let mut raw: Value = serde_json::from_str(&fs::read_to_string(t.routines_path()).unwrap()).unwrap();
    raw["routines"][0]["schedule"] = json!({"kind": "weekly"});
    fs::write(t.routines_path(), raw.to_string()).unwrap();

    let back = progress::get(&t.store, &rid).unwrap().unwrap();
    assert_eq!(back["name"], "Nightly tidy");
    assert!(back.get("schedule").is_none());
}

#[test]
// case: round-trips it through the store
fn round_trips_it_through_the_store() {
    let t = Temp::new();
    save(
        &t.store,
        json!({
            "name": "Nightly sweep",
            "teammateId": "tm_wren",
            "route": {"runtime": "codex", "model": "gpt-5.6-sol", "mode": "ask", "effort": "high"},
            "steps": ["Summarise what changed"],
            "learnedFrom": ["mission_taught"]
        }),
    )
    .unwrap();
    let saved = latest(&t.store);
    assert_eq!(saved["route"]["effort"], "high");
    let listed = progress::all(&t.store).unwrap();
    let found = listed.iter().find(|r| r["routineId"] == saved["routineId"]).unwrap();
    assert_eq!(found["route"]["effort"], "high");
}

#[test]
// case: leaves a route without one alone
fn leaves_a_route_without_one_alone() {
    let t = Temp::new();
    save(
        &t.store,
        json!({
            "name": "Nightly sweep",
            "teammateId": "tm_wren",
            "route": {"runtime": "opencode", "model": "big-pickle", "mode": "ask"},
            "steps": ["Summarise what changed"],
            "learnedFrom": ["mission_taught"]
        }),
    )
    .unwrap();
    let saved = latest(&t.store);
    assert!(saved["route"].get("effort").is_none());
}

// Same case as reading from disk: a routines.json that names one routine twice lists it once, the first copy.
#[test]
fn a_routine_written_twice_on_disk_is_listed_once() {
    let t = Temp::new();
    save(&t.store, fresh(json!({}))).unwrap();
    let mut raw: Value = serde_json::from_str(&fs::read_to_string(t.routines_path()).unwrap()).unwrap();
    let mut copy = raw["routines"][0].clone();
    copy["name"] = json!("A second copy");
    raw["routines"].as_array_mut().unwrap().push(copy);
    fs::write(t.routines_path(), raw.to_string()).unwrap();
    let listed = progress::all(&t.store).unwrap();
    assert_eq!(listed.len(), 1, "{listed:?}");
    assert_ne!(listed[0]["name"], "A second copy");
}

#[test]
fn saved_routines_keep_only_recent_valid_history_and_valid_schedule_instants() {
    let t = Temp::new();
    let at = "2026-09-05T00:00:00.000Z";
    let mut history: Vec<Value> = (0..35).map(|i| json!({
        "kind":"missed", "dueAt":at, "recordedAt":at, "hookCalls":i+1,
        "unknown": "not part of a history entry"
    })).collect();
    history.push(json!({"kind":"other", "dueAt":at, "recordedAt":at}));
    history.push(json!({"kind":"missed", "dueAt":"not a date", "recordedAt":at}));
    history.push(json!({"kind":"missed", "dueAt":at, "recordedAt":at, "hookCalls":0}));
    let raw = json!({"schemaVersion":1,"routines":[fresh(json!({
        "routineId":"rt_history", "createdAt":at, "runs":0,
        "history":history, "missedAt":"not a date", "resumedAt":42
    }))]});
    fs::write(t.routines_path(), raw.to_string()).unwrap();
    // Electron routine-store.ts:194–209 slices the last 30, filters valid
    // missed entries, and rebuilds them; :227–229 drops invalid instants.
    let public = progress::all(&t.store).unwrap();
    let seen = &public[0];
    let kept = seen["history"].as_array().unwrap();
    assert_eq!(kept.len(), 28);
    assert_eq!(kept[0]["hookCalls"], 9);
    assert_eq!(kept.last().unwrap(), &json!({"kind":"missed", "dueAt":at,"recordedAt":at}));
    assert!(kept.iter().all(|e| e.get("unknown").is_none()));
    assert!(seen.get("missedAt").is_none());
    assert!(seen.get("resumedAt").is_none());
    assert_eq!(list(&t.store).unwrap()["routines"][0], *seen, "the shelf and runner show the same parsed row");
    assert_eq!(serde_json::from_slice::<Value>(&fs::read(t.routines_path()).unwrap()).unwrap(), raw, "reads must not rewrite the receipt");
}

#[test]
fn a_declared_input_list_that_no_longer_matches_steps_cannot_be_run() {
    let t = Temp::new();
    let at = "2026-09-05T00:00:00.000Z";
    let base = |id: &str| fresh(json!({"routineId":id, "createdAt":at, "runs":0, "steps":["Read {{note}}."]}));
    let mut invalid = base("rt_invalid");
    invalid["inputs"] = json!([{"key":"other","label":"Other","kind":"text","required":true}]);
    let mut empty = base("rt_empty");
    empty["inputs"] = json!([]);
    let mut valid = base("rt_valid");
    valid["inputs"] = json!([{"key":"note","label":" Note ","kind":"text","required":true}]);
    let mut no_inputs = base("rt_no_inputs");
    no_inputs["steps"] = json!(["Just read this."]);
    no_inputs["inputs"] = json!([]);
    // Legacy routines without an input declaration remain readable (the
    // guard in Electron routine-store.ts:218 intentionally checks presence).
    let raw = json!({"schemaVersion":1, "routines":[invalid, empty, base("rt_legacy"), valid, no_inputs]});
    fs::write(t.routines_path(), raw.to_string()).unwrap();
    let all = progress::all(&t.store).unwrap();
    assert_eq!(all.iter().map(|r|r["routineId"].as_str().unwrap()).collect::<Vec<_>>(), ["rt_legacy","rt_valid","rt_no_inputs"]);
    assert!(progress::get(&t.store, "rt_invalid").unwrap().is_none());
    assert_eq!(all[1]["inputs"][0]["label"],"Note");
    assert!(all[2].get("inputs").is_none());
    assert_eq!(list(&t.store).unwrap()["routines"], json!(all));
}

#[test]
fn routine_cap_counts_good_unique_rows_not_the_first_raw_entries() {
    let t = Temp::new();
    let at = "2026-09-05T00:00:00.000Z";
    let first = fresh(json!({"routineId":"rt_first","createdAt":at,"runs":0}));
    let mut rows = vec![json!(null)];
    rows.extend(std::iter::repeat_n(first, MAX_ROUTINES + 3));
    rows.extend((0..MAX_ROUTINES).map(|i| fresh(json!({"routineId":format!("rt_{i}"),"createdAt":at,"runs":0}))));
    let raw = json!({"schemaVersion":1, "routines":rows});
    fs::write(t.routines_path(), raw.to_string()).unwrap();
    // Electron routine-store.ts:323–331 admits MAX_ROUTINES only after
    // parsing and deduplication. This is the store the real runner reads.
    let all = progress::all(&t.store).unwrap();
    assert_eq!(all.len(), MAX_ROUTINES);
    assert_eq!(all[0]["routineId"], "rt_first");
    assert_eq!(all.last().unwrap()["routineId"], format!("rt_{}",MAX_ROUTINES-2));
    assert_eq!(parsed_file(&raw.to_string()).unwrap()["routines"], json!(all));
    assert_eq!(list(&t.store).unwrap()["routines"], json!(all));
}

#[test]
fn an_explicit_invalid_execution_is_a_visible_hold_not_an_empty_routine() {
    let t = Temp::new();
    let at = "2026-09-05T00:00:00.000Z";
    let raw = json!({"schemaVersion":1, "routines":[fresh(json!({
        "routineId":"rt_uncertain","createdAt":at,"runs":0,"execution":null
    }))]});
    fs::write(t.routines_path(), raw.to_string()).unwrap();
    // Electron routine-store.ts:251, 277–304: present malformed receipt is
    // held, even null. Never allow a damaged receipt to become replayable.
    let row = progress::get(&t.store, "rt_uncertain").unwrap().unwrap();
    assert_eq!(row["execution"]["status"],"held");
    assert_eq!(row["execution"]["canContinue"],false);
    assert_eq!(list(&t.store).unwrap()["routines"][0],row);
    let before = fs::read(t.routines_path()).unwrap();
    assert!(remove(&t.store, "rt_uncertain").unwrap_err().contains("waiting for your review"),
        "the raw remove entry must not treat a malformed receipt as a completed copy");
    assert_eq!(fs::read(t.routines_path()).unwrap(), before);
    // The word "abandoned" alone is not an acknowledged abandonment.
    let mut malformed = raw;
    malformed["routines"][0]["execution"] = json!({"status":"abandoned"});
    fs::write(t.routines_path(), malformed.to_string()).unwrap();
    let before = fs::read(t.routines_path()).unwrap();
    assert_eq!(progress::get(&t.store, "rt_uncertain").unwrap().unwrap()["execution"]["status"], "held");
    assert!(remove(&t.store, "rt_uncertain").unwrap_err().contains("waiting for your review"));
    assert_eq!(fs::read(t.routines_path()).unwrap(), before);
}

#[test]
fn a_routine_saved_with_no_route_takes_its_owners_and_codex_reading_only_when_they_have_none() {
    let t = Temp::new();
    save(&t.store, fresh(json!({"route": null}))).unwrap();
    assert_eq!(latest(&t.store)["route"], route(), "Wren's own");
    let path = t.store.root().join("teammates.json");
    let mut file: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(file["teammates"][1]["teammateId"], "tm_booty");
    file["teammates"][1]["route"] = Value::Null;
    fs::write(&path, file.to_string()).unwrap();
    save(&t.store, fresh(json!({"name": "Second", "teammateId": "tm_booty", "route": null}))).unwrap();
    let routines = progress::all(&t.store).unwrap();
    let second = routines.iter().find(|r| r["name"] == "Second").unwrap();
    assert_eq!(second["route"], json!({"runtime": "codex", "model": "account-default", "mode": "ask"}));
}

#[test]
fn job243_the_last_step_is_a_receipt_not_an_editor_field_or_an_unknown_start() {
    let t = Temp::new();
    let routine = save_with_receipt(&t.store, fresh(json!({"lastStepMissionId":"invented"}))).unwrap();
    let id = routine["routineId"].as_str().unwrap();
    assert!(routine.get("lastStepMissionId").is_none(), "editor cannot invent admission");
    assert_eq!(progress::last_step(&t.store,id), Ok(None), "legacy or never started");
    let at = "2026-09-05T00:00:00.000Z";
    let progress = |attempt:&str, status:&str, step:u64| json!({
        "attemptId":attempt,"status":status,"step":step,"of":2,
        "steps":routine["steps"],"route":routine["route"],
        "workspaceId":"ws_fixture","startedAt":at,"updatedAt":at
    });
    let first = progress("attempt_a","dispatching",1);
    progress::save_progress(&t.store,id,&first,None).unwrap();
    assert_eq!(progress::last_step(&t.store,id),Ok(None),"dispatch not confirmed");
    let mut admitted = first.clone();
    admitted["status"]=json!("running");admitted["missionId"]=json!("mission_a");admitted["runId"]=json!("run_a");
    progress::save_progress(&t.store,id,&admitted,Some("attempt_a")).unwrap();
    assert_eq!(progress::last_step(&t.store,id),Ok(Some("mission_a".into())));
    // An uncertain next step (including a crash after dispatch) leaves the
    // last confirmed step intact and its separate dispatch intent visible.
    let mut next = progress("attempt_a","dispatching",2);
    next["followUpOf"]=json!("mission_a");
    progress::save_progress(&t.store,id,&next,Some("attempt_a")).unwrap();
    let fresh_store=Store::new(t.store.root().to_path_buf(),t.store.electron().to_path_buf()).unwrap();
    assert_eq!(progress::last_step(&fresh_store,id),Ok(Some("mission_a".into())));
    assert_eq!(progress::get(&fresh_store,id).unwrap().unwrap()["execution"]["status"],"dispatching");
    let mut new = next.clone();
    new["status"]=json!("running");new["missionId"]=json!("mission_b");new["runId"]=json!("run_b");
    assert!(progress::save_progress(&fresh_store,id,&new,Some("wrong")).is_err());
    assert_eq!(progress::last_step(&fresh_store,id),Ok(Some("mission_a".into())));
    progress::save_progress(&fresh_store,id,&new,Some("attempt_a")).unwrap();
    assert_eq!(progress::last_step(&fresh_store,id),Ok(Some("mission_b".into())));
    // An upgraded profile may have the old active execution but no extra
    // top-level receipt. Completion must retain its confirmed mission.
    let mut legacy:Value=serde_json::from_slice(&fs::read(t.routines_path()).unwrap()).unwrap();
    legacy["routines"][0].as_object_mut().unwrap().remove("lastStepMissionId");
    fs::write(t.routines_path(),legacy.to_string()).unwrap();
    assert_eq!(progress::last_step(&fresh_store,id),Ok(Some("mission_b".into())), "legacy active exact mission reads before completion");
    let mut held=legacy.clone();
    held["routines"][0]["execution"]["status"]=json!("held");
    fs::write(t.routines_path(),held.to_string()).unwrap();
    assert_eq!(progress::last_step(&fresh_store,id),Ok(Some("mission_b".into())), "legacy held exact mission reads");
    held["routines"][0]["execution"]["status"]=json!("dispatching");
    fs::write(t.routines_path(),held.to_string()).unwrap();
    assert_eq!(progress::last_step(&fresh_store,id),Ok(None),"dispatching legacy never claims an admitted mission");
    fs::write(t.routines_path(),legacy.to_string()).unwrap();
    progress::record_run(&fresh_store,id,"attempt_a",None,None).unwrap();
    assert_eq!(progress::last_step(&fresh_store,id),Ok(Some("mission_b".into())));
    let updated = save_with_receipt(&fresh_store,fresh(json!({"routineId":id,"name":"Edited","lastStepMissionId":"invented"}))).unwrap();
    assert_eq!(updated["lastStepMissionId"],"mission_b");
    // An unreadable file is not "none"; the normal routine reader refuses it.
    fs::write(t.routines_path(),b"{damaged").unwrap();
    assert!(progress::last_step(&fresh_store,id).is_err());
}
