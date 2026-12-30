//! THE RUNNER'S HOST IN THE APP (main/index.ts's `createRoutineRunner({...})` options), for the native engine.
//!
//! Every turn a routine starts goes through `engine_api::api()` -- the engine may be a separate process -- with an
//! `Origin` whose `started_by` is `{kind: 'routine', routineId, step}`. Endings, answers and questions are read from
//! the turn's ledger; whether a turn is still running, from the engine. A native teammate works in a folder of its
//! own, so "the folder the window is in" is the routine's teammate's folder: a step runs there (or in the routine's
//! copy), the goal check is that folder's check command, and the watched folder is inside it.
//!
//! The folder watcher lives here too. What a teammate's turn wrote is read from Undo's own checkpoint records in the
//! native data folder, which a turn in the engine process writes as it ends, so the watcher learns of it whichever
//! process ran the turn (Electron's `turnWrote`).
use crate::door_tools::Turn;
use crate::engine::Teammate;
use crate::native::{Origin, Send};
use crate::routine_copy::RoutineCopies;
use crate::routine_files::{FileArrivals, Watch};
use crate::routine_hooks::{HookBatch, HookRelay, Options as HookOptions, ROUTINE_HOOKS_FILE, RoutineHooks, StubHookRelay};
use crate::routine_runner::{Begun, GoalCheck, Host, Peer, Phase, StartError, StartRequest, Update};
use crate::store::Store;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

/// One collector/runner per profile, from the first worker that needs it.
pub(crate) struct ArrivalOwner {
    pub(crate) store: Store,
    lease: Mutex<Option<crate::shared_write::Locked>>,
}

impl ArrivalOwner {
    pub(crate) fn new(store: Store) -> Self { Self { store, lease: Mutex::new(None) } }
    pub(crate) fn owns(&self) -> bool {
        let mut lease = self.lease.lock().unwrap_or_else(|e| e.into_inner());
        if lease.is_none() {
            *lease = crate::shared_write::try_lock(&self.store, "routine-arrival-owner").ok();
        }
        lease.is_some()
    }
}

pub struct LiveHost {
    store: Store,
    copies: RoutineCopies,
    arrivals: Mutex<FileArrivals>,
    arrivals_loaded: std::sync::atomic::AtomicBool,
    arrival_owner: Arc<ArrivalOwner>,
    hooks: Arc<RoutineHooks>,
    opened_at: DateTime<Utc>,
    updates: Mutex<Vec<Update>>,
    /// Added to the wall clock: a test moves time on rather than sleeping through a settle.
    skew_ms: Arc<AtomicI64>,
    /// Checkpoint records already read, per project folder; the first look is a baseline.
    turns_seen: Mutex<HashMap<PathBuf, HashSet<String>>>,
    #[cfg(test)]
    send_fixture: Option<Arc<dyn Fn(Send, Origin) -> Result<crate::engine::Started, String> + std::marker::Send + Sync>>,
}

/// A turn's record, read from its ledger.
pub fn read_turn(mission: &str) -> Option<Turn> {
    let path = crate::native::find_ledger(mission)?;
    Turn::from_records(&crate::ledger::Tail::new(&path, 0).poll())
}

impl LiveHost {
    pub fn new(store: Store, opened_at: DateTime<Utc>) -> Self {
        Self::with_hook_relay(store, opened_at, Arc::new(StubHookRelay))
    }

    pub fn with_hook_relay(store: Store, opened_at: DateTime<Utc>, relay: Arc<dyn HookRelay>) -> Self {
        let store_for_routines = store.clone();
        let store_for_lost = store.clone();
        let skew_ms = Arc::new(AtomicI64::new(0));
        let skew_for_hooks = skew_ms.clone();
        let hooks = RoutineHooks::new(HookOptions {
            file: store.root().join(ROUTINE_HOOKS_FILE),
            secrets: crate::own_models::secrets(),
            relay: Box::new(move || Some(relay.clone())),
            routines: Box::new(move || crate::routines::progress::all(&store_for_routines)),
            lost: Box::new(move |id, count, at| crate::routines::record_hook_loss(&store_for_lost, id, count, at)),
            tick: Box::new(|| {}),
            protect_file: None,
            now: Box::new(move || Utc::now().timestamp_millis() + skew_for_hooks.load(Ordering::SeqCst)),
            random_token: None,
        });
        let arrival_owner = Arc::new(ArrivalOwner::new(store.clone()));
        let hooks = Arc::new(hooks.with_sync_diagnostics(store.root().to_path_buf()).with_arrival_owner(arrival_owner.clone()));
        Self {
            copies: RoutineCopies::in_store(&store),
            store,
            arrivals: Mutex::new(FileArrivals::new()),
            arrivals_loaded: std::sync::atomic::AtomicBool::new(false),
            arrival_owner,
            hooks,
            opened_at,
            updates: Mutex::default(),
            skew_ms,
            turns_seen: Mutex::default(),
            #[cfg(test)]
            send_fixture: None,
        }
    }

    fn send_on_engine(&self, job: Send, origin: Origin) -> Result<crate::engine::Started, String> {
        #[cfg(test)]
        if let Some(send) = &self.send_fixture { return send(job, origin); }
        crate::engine_api::api().send(job, origin)
    }

    pub fn hooks(&self) -> &Arc<RoutineHooks> {
        &self.hooks
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    pub fn routine_copies(&self) -> &RoutineCopies {
        &self.copies
    }

    /// Move this host's clock on by `ms` (tests).
    pub fn skew(&self, ms: i64) {
        self.skew_ms.fetch_add(ms, Ordering::SeqCst);
    }

    /// What the runner said since the last look, oldest first.
    pub fn take_updates(&self) -> Vec<Update> {
        std::mem::take(&mut *self.updates.lock().unwrap_or_else(|e| e.into_inner()))
    }

    fn teammate(&self, id: &str) -> Option<Teammate> {
        let team = crate::people::team(&self.store).ok()?;
        crate::native::parse_roster(&team.to_string()).ok()?.into_iter().find(|t| t.id == id)
    }

    /// The folder a teammate works in.
    pub fn folder(&self, id: &str) -> Option<PathBuf> {
        crate::native::folder_for(&self.teammate(id)?, self.store.electron()).ok()
    }

    fn load_arrivals(&self, held: &mut FileArrivals) -> Result<(), String> {
        if !self.arrivals_loaded.load(Ordering::Acquire) {
            *held = FileArrivals::load_or_start_over(&self.store)?;
            self.arrivals_loaded.store(true, Ordering::Release);
        }
        Ok(())
    }

    fn change_arrivals<T>(&self, action: impl FnOnce(&mut FileArrivals) -> Result<T, String>) -> Result<T, String> {
        if !self.arrival_owner.owns() { return Err(crate::routine_hooks::RUN_BY_ANOTHER_WINDOW.into()); }
        let mut held = self.arrivals.lock().unwrap_or_else(|e| e.into_inner());
        self.load_arrivals(&mut held)?;
        let mut next = held.clone();
        let answer = action(&mut next)?;
        if next != *held {
            next.save(&self.store)?;
            *held = next;
        }
        Ok(answer)
    }

    fn check_watcher(&self, routine: &str, arrivals: &FileArrivals) -> Result<bool, String> {
        let Some(row) = crate::routines::progress::get(&self.store, routine)? else { return Ok(false); };
        if row["schedule"]["kind"] != "files" { return Ok(false); }
        let Some(project) = row["teammateId"].as_str().and_then(|home| self.folder(home)) else { return Ok(false); };
        let Some(folder) = row["schedule"]["folder"].as_str() else { return Ok(false); };
        if row["workspaceId"].as_str().is_some_and(|w| w != crate::people::workspace_id(&project)) { return Ok(false); }
        Ok(arrivals.matches_watch(routine, &project, folder))
    }

    /// Look at every watched folder once (`pollWatchedFolders`). True when some routine has new files ready.
    pub fn watch(&self, routines: &[Value]) -> bool {
        if !self.arrival_owner.owns() { return false; }
        let watching: Vec<Watch> = routines
            .iter()
            .filter(|r| r["schedule"]["kind"] == "files")
            .filter_map(|r| {
                let home = r["teammateId"].as_str()?;
                let project = self.folder(home)?;
                let ws = crate::people::workspace_id(&project);
                if r["workspaceId"].as_str().is_some_and(|w| w != ws) {
                    return None;
                }
                Some(Watch { routine_id: r["routineId"].as_str()?.to_owned(), project, folder: r["schedule"]["folder"].as_str()?.to_owned() })
            })
            .collect();
        if watching.is_empty() {
            let _ = self.change_arrivals(|arrivals| {
                arrivals.poll(&[], self.now().timestamp_millis(), false);
                arrivals.turns_seen.clear();
                Ok(())
            });
            self.turns_seen.lock().unwrap_or_else(|e| e.into_inner()).clear();
            return false;
        }
        let now = self.now().timestamp_millis();
        let mut held = self.arrivals.lock().unwrap_or_else(|e| e.into_inner());
        if self.load_arrivals(&mut held).is_err() { return false; }
        let mut arrivals = held.clone();
        // What each turn wrote, from its checkpoint record: none of it is an arrival.
        let mut seen = arrivals.turns_seen.clone();
        let projects: HashSet<&PathBuf> = watching.iter().map(|w| &w.project).collect();
        // Drop projects no longer watched; if watched again later, the first poll re-baselines cleanly.
        seen.retain(|project, _| projects.contains(project));
        for project in projects {
            // Skip pruning on transient read errors so existing checkpoints are never treated as new on recovery.
            let Ok(records) = crate::checkpoints::records(&self.store, project) else {
                continue;
            };
            let first = !seen.contains_key(project);
            let known = seen.entry(project.clone()).or_default();
            let current: HashSet<&str> = records.iter().map(|(id, _)| id.as_str()).collect();
            known.retain(|id| current.contains(id.as_str()));
            for (id, record) in &records {
                if known.insert(id.clone()) && !first {
                    let workspace = record["workspace"].as_str().map(PathBuf::from).unwrap_or_else(|| project.clone());
                    arrivals.wrote(&workspace, &crate::checkpoints::changed(record));
                }
            }
        }
        // A teammate at work: what settles now may be its own, held until its turn says what it wrote.
        let writing = !crate::engine_api::api().running().is_empty();
        arrivals.poll(&watching, now, writing);
        let ready = watching.iter().any(|w| !arrivals.ready(&w.routine_id, now).is_empty());
        arrivals.turns_seen = seen.clone();
        if arrivals != *held {
            if arrivals.save(&self.store).is_err() { return false; }
            *held = arrivals;
        }
        *self.turns_seen.lock().unwrap_or_else(|e| e.into_inner()) = seen;
        ready
    }
}

/// Electron's spend refusal is SPEND_LIMIT_REACHED; native says it in `spend::limit_refusal`'s words. A session the
/// other app holds is SESSION_HELD (codex-mission.ts:3072), said in `session_lock::held_by`'s words.
fn refusal_code(message: &str) -> &'static str {
    if message.contains("has reached this month's limit") {
        "SPEND_LIMIT_REACHED"
    } else if [crate::session_lock::App::Native, crate::session_lock::App::Electron]
        .iter()
        .any(|app| message == crate::session_lock::held_by(*app))
    {
        "SESSION_HELD"
    } else {
        "POLICY_REFUSED"
    }
}

impl Host for LiveHost {
    fn arrival_owner(&self) -> bool { self.arrival_owner.owns() }
    fn requires_exact_arrivals(&self) -> bool { true }
    fn workspace_id(&self, home: &str) -> String {
        self.folder(home).map_or_else(|| "unknown".into(), |f| crate::people::workspace_id(&f))
    }

    fn peer(&self, teammate: &str) -> Option<Peer> {
        self.teammate(teammate).map(|t| Peer { teammate_id: t.id, name: t.name })
    }

    /// A step's turn through the same engine as a manual Send. A definite
    /// local preflight refusal proves nothing ran, but losing the shared
    /// engine's reply does not. The latter keeps the dispatch intent for
    /// review, as routine-runner.ts keeps an unanswered start.
    fn start(&self, request: StartRequest) -> Result<Begun, StartError> {
        let Some(mut teammate) = self.teammate(&request.peer.teammate_id) else {
            return Err(StartError::Refused { code: "POLICY_REFUSED".into(), message: "That teammate no longer exists.".into() });
        };
        teammate.runs_in = request.mode.clone();
        let folder = request.cwd.clone().or_else(|| self.folder(&request.home));
        let follow_up = request.follow_up_of.clone();
        let job = Send { teammate, conversation: follow_up.clone(), prompt: request.prompt, model: request.model, effort: request.effort };
        let origin = Origin {
            mode: crate::approval::Mode::parse(&request.mode),
            folder,
            started_by: Some(request.started_by),
            runtime: Some(request.runtime),
            ..Default::default()
        };
        match self.send_on_engine(job, origin) {
            Ok(started) => {
                // A follow-up's own id: the conversation's newest turn now.
                let mission = match follow_up {
                    Some(_) => crate::native::real_tip(&started.conversation_id).map_err(StartError::Threw)?,
                    None => started.conversation_id,
                };
                Ok(Begun { run_id: format!("run_{mission}"), mission_id: mission })
            }
            Err(message) if crate::desk_actions::unknown(&message) => Err(StartError::Threw(message)),
            Err(message) => Err(StartError::Refused { code: refusal_code(&message).into(), message }),
        }
    }

    fn phase_of(&self, mission: &str) -> Option<Phase> {
        Some(match read_turn(mission)?.phase() {
            "completed" => Phase::Completed,
            "failed" => Phase::Failed,
            "cancelled" => Phase::Cancelled,
            _ => Phase::Interrupted,
        })
    }

    fn is_live(&self, mission: &str) -> bool {
        let engine = crate::engine_api::api();
        // No answer is not "no": held on that, a step still at work would wait for the person. It is looked at again on
        // the next round, once the engine can speak for it.
        engine.owns(mission) || engine.running_now().map_or(true, |running| running.iter().any(|id| id == mission))
    }

    /// The same reading the attention card makes: the last final message, and a decision block in it.
    fn asked_a_question(&self, mission: &str) -> Result<bool, String> {
        let turn = read_turn(mission).ok_or("Routine mission receipt unavailable")?;
        Ok(crate::door_tools::latest_final(&turn).is_some_and(|text| crate::protocol_tags::parse_decision(&text).is_some()))
    }

    fn route_of(&self, teammate: &str) -> Option<Value> {
        let team = crate::people::team(&self.store).ok()?;
        let row = team["teammates"].as_array()?.iter().find(|t| t["teammateId"] == teammate)?.clone();
        let t = self.teammate(teammate)?;
        let mut route = json!({
            "runtime": row["route"]["runtime"].as_str().map(str::to_owned).or(t.runtime).unwrap_or_else(|| "codex".into()),
            "model": row["route"]["model"].as_str().map(str::to_owned).or(t.model).unwrap_or_else(|| "account-default".into()),
            "mode": row["route"]["mode"].as_str().unwrap_or(&t.runs_in),
        });
        if let Some(effort) = row["route"]["effort"].as_str() {
            route["effort"] = json!(effort);
        }
        Some(route)
    }

    fn reply_of(&self, mission: &str) -> Option<String> {
        crate::door_tools::latest_final(&read_turn(mission)?)
    }

    fn notify(&self, update: Update) {
        self.updates.lock().unwrap_or_else(|e| e.into_inner()).push(update);
    }

    fn asks_first(&self,name:Option<&str>,routine:&str,step:u64,mission:&str){
        self.notify(Update::AskFirst{name:name.map(str::to_owned),routine:routine.to_owned(),step});
        crate::engine_api::changed();
        // Routine runner's worker, never the window. An uncertain alert
        // is not an uncertain run admission and is never attempted again.
        let _=crate::engine_api::api().alert_event(crate::phone_alert_owner::Event::RoutineOk{
            mission:mission.to_owned(),step,name:name.map(str::to_owned)});
    }


    fn copies(&self) -> Option<&RoutineCopies> {
        Some(&self.copies)
    }

    fn folder_now(&self, home: &str) -> Option<PathBuf> {
        self.folder(home)
    }

    fn has_goal_check(&self) -> bool {
        true
    }

    /// `runFolderCheck`: the folder's own check command (Settings > Project folder), run in `cwd`.
    fn goal_check(&self, home: &str, cwd: &Path) -> Option<GoalCheck> {
        let ws = crate::workspace_settings::workspace_id_for(&self.folder(home)?);
        let command = crate::edit_check::check_command_for(&self.store, Some(&ws)).filter(|c| !c.is_empty())?;
        let run = crate::edit_check::run_check_command(&command, cwd, crate::edit_check::CHECK_TIMEOUT_MS);
        let tail = if let Some(error) = &run.error {
            vec![error.clone()]
        } else if run.timed_out {
            vec!["The check ran past its time limit and was stopped.".into()]
        } else {
            let lines = crate::edit_check::comparable_lines(&run.output);
            let skip = lines.len().saturating_sub(25);
            lines[skip..]
                .iter()
                .map(|l| if crate::hand_off::len16(l) > 300 { format!("{}…", crate::hand_off::head16(l, 299)) } else { l.clone() })
                .collect()
        };
        Some(GoalCheck { command, passed: run.error.is_none() && !run.timed_out && run.exit_code == Some(0), tail })
    }

    /// A scheduled routine waits for any live run of the teammate's, whoever started it.
    fn teammate_busy(&self, teammate: &str) -> Option<bool> {
        Some(crate::engine_api::api().running().iter().any(|m| crate::people::owner_of(&self.store, m).as_deref() == Some(teammate)))
    }

    fn arrivals_ready(&self, routine: &str, now: i64) -> Vec<String> {
        self.arrivals_ready_checked(routine, now).unwrap_or_default()
    }

    fn arrivals_ready_checked(&self, routine: &str, now: i64) -> Result<Vec<String>, String> {
        self.change_arrivals(|arrivals| {
            if !self.check_watcher(routine, arrivals)? { return Ok(Vec::new()); }
            arrivals.checked_ready(routine, now)
        })
    }

    fn arrivals_fired(&self, routine: &str, files: &[String], now: i64) {
        let _ = self.change_arrivals(|arrivals| { arrivals.fired(routine, files, now); Ok(()) });
    }

    fn arrival_file_receipt(&self, routine: &str, files: &[String]) -> Result<Option<Value>, String> {
        self.change_arrivals(|arrivals| {
            if !self.check_watcher(routine, arrivals)? { return Err("The waiting file arrivals changed. Nothing was started.".into()); }
            arrivals.receipt(routine, files).map(Some)
        })
    }

    fn consume_file_receipt(&self, routine: &str, receipt: &Value, at: i64, recovery: bool) -> Result<(), String> {
        self.change_arrivals(|arrivals| {
            if !recovery && !self.check_watcher(routine, arrivals)? { return Err("The waiting file arrivals changed. Nothing was started.".into()); }
            arrivals.consume(routine, receipt, at, recovery)
        })
    }

    fn restore_file_receipt(&self, routine: &str, receipt: &Value, at: i64) -> Result<(), String> {
        self.change_arrivals(|arrivals| {
            if !self.check_watcher(routine, arrivals)? { return Err("The waiting file arrivals changed.".into()); }
            arrivals.restore(routine, receipt, at)
        })
    }

    fn hook_ready(&self, routine: &str) -> Option<HookBatch> {
        self.hooks.ready(routine).ok().flatten()
    }

    fn hook_fired(&self, routine: &str, batch: &HookBatch) -> Result<(), String> {
        self.hooks.fired(routine, batch)
    }

    fn hook_restore(&self, routine: &str, batch: &HookBatch) {
        let _ = self.hooks.restore(routine, batch);
    }

    fn hook_restore_checked(&self, routine: &str, batch: &HookBatch) -> Result<(), String> {
        self.hooks.restore(routine, batch)
    }

    fn hook_ready_checked(&self, routine: &str) -> Result<Option<HookBatch>, String> {
        self.hooks.ready(routine)
    }

    fn retire_hook_claim(&self, routine: &str, ids: &[String]) -> Result<(), String> {
        self.hooks.retire_claim(routine, ids)
    }

    fn drop_waiting_calls(&self, routine: &str) -> Result<(), String> {
        self.hooks.drop_waiting(routine)
    }

    fn owns_waiting_calls(&self) -> Result<(), String> {
        self.hooks.owned()
    }

    fn opened_at(&self) -> Option<DateTime<Utc>> {
        Some(self.opened_at)
    }

    fn now(&self) -> DateTime<Utc> {
        Utc::now() + chrono::Duration::milliseconds(self.skew_ms.load(Ordering::SeqCst))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routine_runner::{RoutineRunner, Routines};

    // routine-runner.ts:535,541: the engine's refusal for a session the other app holds reaches the runner as
    // SESSION_HELD, and nothing else does.
    #[test]
    fn a_session_the_other_app_holds_is_refused_as_session_held() {
        use crate::session_lock::{App, held_by};
        assert_eq!(refusal_code(held_by(App::Native)), "SESSION_HELD");
        assert_eq!(refusal_code(held_by(App::Electron)), "SESSION_HELD");
        assert_eq!(refusal_code(crate::session_lock::OWN_BUSY), "POLICY_REFUSED");
        assert_eq!(refusal_code("That teammate no longer exists."), "POLICY_REFUSED");
    }
    use crate::routines::progress::StoreRoutines;
    use std::sync::Arc;

    // The runner's worker asks; a window at rest must wake to show the question. In a process of its own: the wake is
    // the whole process's.
    #[test]
    fn a_step_that_asks_first_wakes_the_window_with_the_question_already_there() {
        const CHILD: &str = "LOCUST_TEST_ROUTINE_ASKS_WAKES";
        if std::env::var_os(CHILD).is_some() {
            use std::sync::atomic::AtomicUsize;
            let (root, store) = fixture();
            let host = Arc::new(LiveHost::new(store, Utc::now()));
            let (asked, seen) = (Arc::new(AtomicUsize::new(0)), host.clone());
            let told = asked.clone();
            crate::engine_api::wake_for_test(Arc::new(move || { told.fetch_add(seen.take_updates().len(), Ordering::SeqCst); }));
            crate::routine_runner::Host::asks_first(&*host, Some("Codec"), "Door steps", 2, "mission_step");
            assert_eq!(asked.load(Ordering::SeqCst), 1);
            let _ = std::fs::remove_dir_all(root);
            return;
        }
        let (_, module) = module_path!().split_once("::").unwrap();
        let test = format!("{module}::a_step_that_asks_first_wakes_the_window_with_the_question_already_there");
        let run = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", &test]).env(CHILD, "1").output().unwrap();
        assert!(run.status.success() && String::from_utf8_lossy(&run.stdout).contains("1 passed"),
            "{}\n{}", String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr));
    }

    // An engine that has not answered says nothing of a turn, and that is never read as the turn having ended. In a
    // process of its own: the choice of engine is the whole process's.
    #[test]
    fn a_step_the_engine_cannot_speak_for_is_not_taken_as_ended() {
        const CHILD: &str = "LOCUST_TEST_ROUTINE_ENGINE_SILENT";
        if std::env::var_os(CHILD).is_some() {
            let (root, store) = fixture();
            let host = LiveHost::new(store, Utc::now());
            assert!(!crate::routine_runner::Host::is_live(&host, "mission_step"), "this process's own engine knows it is not running");
            crate::engine_api::expect_join();
            assert!(crate::routine_runner::Host::is_live(&host, "mission_step"));
            let _ = std::fs::remove_dir_all(root);
            return;
        }
        let (_, module) = module_path!().split_once("::").unwrap();
        let test = format!("{module}::a_step_the_engine_cannot_speak_for_is_not_taken_as_ended");
        let run = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", &test]).env(CHILD, "1").output().unwrap();
        assert!(run.status.success() && String::from_utf8_lossy(&run.stdout).contains("1 passed"),
            "{}\n{}", String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr));
    }

    fn fixture() -> (PathBuf, Store) {
        fixture_at(std::env::temp_dir().join(format!("locust-routine-host-{}", crate::native::uuid_v4().unwrap())))
    }

    fn fixture_at(root: PathBuf) -> (PathBuf, Store) {
        let electron = root.join("electron");
        std::fs::create_dir_all(electron.join("mission-ledger")).unwrap();
        std::fs::create_dir_all(root.join("work")).unwrap();
        std::fs::write(electron.join("routines.json"), json!({"schemaVersion": 1, "routines": []}).to_string()).unwrap();
        std::fs::write(
            electron.join("teammates.json"),
            json!({"schemaVersion": 1, "teammates": [{"teammateId": "codec", "name": "Codec", "hue": "blue", "role": "Custom",
                "createdAt": "2026-11-01T00:00:00Z", "folder": root.join("work").to_string_lossy(),
                "route": {"runtime": "codex", "model": "synthetic-model", "mode": "ask"}}]})
            .to_string(),
        )
        .unwrap();
        (root.clone(), Store::new(root.join("native"), electron).unwrap())
    }

    fn wait(what: &str, mut done: impl FnMut() -> bool) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !done() {
            assert!(std::time::Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    // A browser's lost action reply is protected by DeskHost's call-id
    // gate; the *engine's* lost start reply must also preserve the real
    // runner's durable dispatch, including a new call id on a later press.
    #[test]
    fn job220_d3_routine_host_keeps_an_uncertain_engine_start_and_will_not_replay() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let (root, store) = fixture();
        let saved = crate::routines::save_with_receipt(&store,json!({"name":"Uncertain","teammateId":"codec","steps":["Read"]})).unwrap();
        let id = saved["routineId"].as_str().unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let count = calls.clone();
        let mut host = LiveHost::new(store.clone(),Utc::now());
        host.send_fixture = Some(Arc::new(move |_,origin| {
            assert_eq!(origin.started_by.as_ref().unwrap()["kind"],"routine");
            count.fetch_add(1,Ordering::SeqCst);
            Err("Locust's engine did not answer: fixture lost the start receipt".into())
        }));
        let runner = RoutineRunner::new(Arc::new(StoreRoutines(store.clone())), Arc::new(host));
        assert!(runner.run(id,None).unwrap_err().contains("did not answer"));
        let pending = crate::routines::progress::get(&store,id).unwrap().unwrap();
        assert_eq!(pending["execution"]["status"],"dispatching","the uncertain start keeps its durable intent");
        // A new Run must not make a second engine call. Reconciliation
        // turns the uncertain dispatch into review, never another start.
        let next = runner.run(id,None).unwrap().unwrap_err();
        assert!(next.contains("waiting for review"),"{next}");
        let held = crate::routines::progress::get(&store,id).unwrap().unwrap();
        assert_eq!(held["execution"]["status"],"held");
        assert_eq!(held["execution"]["attemptId"],pending["execution"]["attemptId"]);
        assert_eq!(calls.load(Ordering::SeqCst),1);
        let _ = std::fs::remove_dir_all(root);
    }

    // Job256 F1311: these are the actual watcher and disk-backed runner, with
    // only the engine admission replaced. No process or provider is started.
    struct F1311Profile(PathBuf);
    impl Drop for F1311Profile {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }

    fn f1311_profile() -> (F1311Profile, Store, String, Watch) {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!("locust-f1311-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let (root, store) = fixture_at(root);
        let project = root.join("work").canonicalize().unwrap();
        std::fs::create_dir_all(project.join("inbox")).unwrap();
        let saved = crate::routines::save_with_receipt(&store, json!({"name":"Inbox receipt","teammateId":"codec","steps":["Read the file."],"schedule":{"kind":"files","folder":"inbox"}})).unwrap();
        let id = saved["routineId"].as_str().unwrap().to_owned();
        let watch = Watch { routine_id:id.clone(), project, folder:"inbox".into() };
        (F1311Profile(root), store, id, watch)
    }

    fn f1311_observe_arrival(hosts: &[&LiveHost], watch: &Watch) {
        let now = Utc::now().timestamp_millis();
        // Poll the real watcher, with the quiet-engine fact normally supplied
        // by LiveHost::watch. This keeps unrelated parallel engine tests out.
        for host in hosts {
            host.arrivals.lock().unwrap().poll(std::slice::from_ref(watch), now, false);
        }
        std::fs::write(watch.project.join("inbox/fixture.txt"), "one synthetic file arrival").unwrap();
        for host in hosts {
            let mut arrivals = host.arrivals.lock().unwrap();
            arrivals.poll(std::slice::from_ref(watch), now, false);
            arrivals.poll(std::slice::from_ref(watch), now + crate::routine_files::SETTLE_MS + 1, false);
            assert_eq!(arrivals.ready(&watch.routine_id, now + crate::routine_files::SETTLE_MS + 1), ["fixture.txt"]);
            // Only the first host publishes; the second deliberately retains
            // its own local observation to test that the owner gate wins.
            host.arrivals_loaded.store(true, Ordering::Release);
        }
        hosts[0].arrivals.lock().unwrap().save(hosts[0].store()).unwrap();
    }

    #[test]
    fn job256_f1311_an_unanswered_file_dispatch_cannot_replay_its_arrival_after_review() {
        use crate::routine_runner::{Decision, RecoveryRequest};
        use std::sync::atomic::AtomicUsize;
        let (_profile, store, id, watch) = f1311_profile();
        let _hook = crate::native::hooks::install(store.clone(), None);
        let starts = Arc::new(AtomicUsize::new(0));
        let calls = starts.clone();
        let read_store=store.clone(); let read_id=id.clone();
        let mut host = LiveHost::new(store.clone(), Utc::now());
        host.send_fixture = Some(Arc::new(move |job, _| {
            assert!(job.prompt.contains("inbox/fixture.txt"));
            let saved=crate::routines::progress::get(&read_store,&read_id).unwrap().unwrap();
            assert_eq!(saved["execution"]["status"], "dispatching", "the real disk receipt precedes the engine call");
            if calls.fetch_add(1, Ordering::SeqCst) == 0 { panic!("fixture loses the worker after the engine saw this request"); }
            Err("That teammate no longer exists.".into())
        }));
        f1311_observe_arrival(&[&host], &watch);
        let host=Arc::new(host);
        let open=||RoutineRunner::new(Arc::new(StoreRoutines(store.clone())),host.clone());
        let first=open();
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| first.tick(Utc::now()))).is_err());
        assert_eq!(starts.load(Ordering::SeqCst),1);
        drop(first);
        let pending=crate::routines::progress::get(&store,&id).unwrap().unwrap();
        assert_eq!(pending["execution"]["status"],"dispatching");
        assert!(pending["execution"].get("missionId").is_none());
        let later=open();
        later.reconcile().unwrap();
        let held=crate::routines::progress::get(&store,&id).unwrap().unwrap();
        assert_eq!(held["execution"]["status"],"held");
        assert_eq!(held["execution"]["attemptId"],pending["execution"]["attemptId"]);
        let request=RecoveryRequest{routine_id:id.clone(),attempt_id:held["execution"]["attemptId"].as_str().unwrap().into(),step:1,decision:Decision::Keep};
        let _=later.recover(&request).unwrap(); // refusal to clear an unknown claim is also safe
        assert!(later.tick(Utc::now()).unwrap().is_empty());
        assert_eq!(starts.load(Ordering::SeqCst),1,"reviewing an unconfirmed attempt may not send the same file arrival again");
    }

    #[test]
    fn job256_f1311_two_watch_owners_may_not_start_the_same_file_arrival_twice() {
        use std::sync::atomic::AtomicUsize;
        let (_profile, store, id, watch)=f1311_profile();
        let _hook=crate::native::hooks::install(store.clone(),None);
        let starts=Arc::new(AtomicUsize::new(0));
        let make_host=|| {
            let mut host=LiveHost::new(store.clone(),Utc::now());
            let count=starts.clone(); let local_store=store.clone();
            host.send_fixture=Some(Arc::new(move |job,_| {
                assert!(job.prompt.contains("inbox/fixture.txt"));
                let n=count.fetch_add(1,Ordering::SeqCst);
                let mission=format!("m_f1311_{n}");
                let mut writer=crate::ledger_write::LedgerWriter::create(&local_store,&mission,"Read the file","fixture","fake-codex").unwrap();
                writer.append("run.completed",json!({}),None).unwrap();
                Ok(crate::engine::Started{conversation_id:mission.clone(),mode:"ask".into(),turn:Some(mission)})
            }));
            host
        };
        let a=make_host(); let b=make_host();
        f1311_observe_arrival(&[&a,&b],&watch);
        let first=RoutineRunner::new(Arc::new(StoreRoutines(store.clone())),Arc::new(a));
        let second=RoutineRunner::new(Arc::new(StoreRoutines(store.clone())),Arc::new(b));
        assert_eq!(first.tick(Utc::now()).unwrap(),[id.clone()]);
        first.on_run_ended("m_f1311_0").unwrap();
        let row=crate::routines::progress::get(&store,&id).unwrap().unwrap();
        assert_eq!(row["runs"],1);
        assert!(row.get("execution").is_none(),"the first ordinary run is settled");
        assert!(second.tick(Utc::now()).unwrap().is_empty(),"a second watcher must not replay the same arrival");
        assert_eq!(starts.load(Ordering::SeqCst),1);
    }

    #[test]
    fn a_damaged_arrivals_record_starts_over_without_running_what_was_already_there() {
        let (_profile, store, _id, watch) = f1311_profile();
        let _hook = crate::native::hooks::install(store.clone(), None);
        let rows = crate::routines::progress::all(&store).unwrap();
        let file = store.root().join("routine-arrivals.json");
        std::fs::write(&file, "half a rec").unwrap();
        std::fs::write(watch.project.join("inbox/old.txt"), "already there").unwrap();
        let owner = LiveHost::new(store.clone(), Utc::now());
        assert!(!owner.watch(&rows));
        owner.skew(crate::routine_files::SETTLE_MS + 1);
        assert!(!owner.watch(&rows), "a file that was already there does not run");
        let saved: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(saved["version"], 1, "the record is one that can be read again");
        assert!(saved["state"]["by_routine"].to_string().contains("old.txt"));
        let kept = std::fs::read_dir(store.root()).unwrap().flatten()
            .find(|e| e.file_name().to_string_lossy().starts_with("routine-arrivals.json.unreadable-")).expect("the damaged one is kept");
        assert_eq!(std::fs::read(kept.path()).unwrap(), b"half a rec");
    }

    #[test]
    fn an_arrival_that_could_not_be_written_down_starts_nothing_yet() {
        let (_profile, store, _id, watch) = f1311_profile();
        let _hook = crate::native::hooks::install(store.clone(), None);
        let rows = crate::routines::progress::all(&store).unwrap();
        let host = LiveHost::new(store.clone(), Utc::now());
        f1311_observe_arrival(&[&host], &watch);
        let file = store.root().join("routine-arrivals.json");
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir_all(file.join("in the way")).unwrap();
        assert!(!host.watch(&rows), "nothing on disk says this file was seen");
        std::fs::remove_dir_all(&file).unwrap();
        assert!(host.watch(&rows), "it is still waiting once it can be written down");
    }

    #[test]
    fn a_file_whose_run_was_refused_before_it_started_waits_for_the_next_one() {
        use std::sync::atomic::AtomicUsize;
        let (_profile, store, id, watch) = f1311_profile();
        let _hook = crate::native::hooks::install(store.clone(), None);
        let starts = Arc::new(AtomicUsize::new(0));
        let calls = starts.clone();
        let mut host = LiveHost::new(store.clone(), Utc::now());
        host.send_fixture = Some(Arc::new(move |job, _| {
            assert!(job.prompt.contains("inbox/fixture.txt"));
            calls.fetch_add(1, Ordering::SeqCst);
            Err("That teammate no longer exists.".into())
        }));
        f1311_observe_arrival(&[&host], &watch);
        let runner = RoutineRunner::new(Arc::new(StoreRoutines(store.clone())), Arc::new(host));
        for round in 1..=2 {
            // A refused start is left alone for a while before the next try.
            let later = chrono::Duration::hours(round as i64 - 1);
            assert!(runner.tick(Utc::now() + later).unwrap().is_empty());
            assert_eq!(starts.load(Ordering::SeqCst), round, "the file was put back");
            assert!(crate::routines::progress::get(&store, &id).unwrap().unwrap().get("execution").is_none());
        }
    }

    #[test]
    fn job257_f1311_second_window_does_not_collect_while_the_owner_is_alive() {
        let (_profile, store, _id, watch) = f1311_profile();
        let _hook = crate::native::hooks::install(store.clone(), None);
        let rows = crate::routines::progress::all(&store).unwrap();
        let owner = LiveHost::new(store.clone(), Utc::now());
        assert!(!owner.watch(&rows));
        let before = std::fs::read(store.root().join("routine-arrivals.json")).unwrap();
        let other = LiveHost::new(store.clone(), Utc::now());
        std::fs::write(watch.project.join("inbox/fixture.txt"), "new file").unwrap();
        assert!(!other.watch(&rows));
        other.skew(crate::routine_files::SETTLE_MS + 1);
        assert!(!other.watch(&rows));
        assert_eq!(std::fs::read(store.root().join("routine-arrivals.json")).unwrap(), before,
            "only the owner may write observations");
        assert!(!owner.watch(&rows));
        owner.skew(crate::routine_files::SETTLE_MS + 1);
        assert!(owner.watch(&rows));
    }

    #[test]
    fn a_window_that_does_not_own_routines_changes_nothing_about_a_waiting_file() {
        let (_profile, store, id, watch) = f1311_profile();
        let _hook = crate::native::hooks::install(store.clone(), None);
        let rows = crate::routines::progress::all(&store).unwrap();
        let owner = LiveHost::new(store.clone(), Utc::now());
        assert!(!owner.watch(&rows));
        std::fs::write(watch.project.join("inbox/fixture.txt"), "new file").unwrap();
        assert!(!owner.watch(&rows));
        owner.skew(crate::routine_files::SETTLE_MS + 1);
        assert!(owner.watch(&rows));
        let names = ["fixture.txt".to_owned()];
        let receipt = owner.arrival_file_receipt(&id, &names).unwrap().unwrap();
        let saved = || std::fs::read(store.root().join("routine-arrivals.json")).unwrap();
        let before = saved();

        let other = LiveHost::new(store.clone(), Utc::now());
        let now = Utc::now().timestamp_millis();
        assert!(other.arrival_file_receipt(&id, &names).is_err());
        assert_eq!(other.consume_file_receipt(&id, &receipt, now, true).unwrap_err(), crate::routine_hooks::RUN_BY_ANOTHER_WINDOW);
        assert!(other.restore_file_receipt(&id, &receipt, now).is_err());
        assert_eq!(saved(), before);
        owner.consume_file_receipt(&id, &receipt, now, false).unwrap();
        assert_ne!(saved(), before, "the owner's own claim is kept");
    }

    #[test]
    fn job257_f1311_claim_survives_owner_drop_and_the_same_file_returning() {
        let (_profile, store, id, watch) = f1311_profile();
        let _hook = crate::native::hooks::install(store.clone(), None);
        let file = watch.project.join("inbox/fixture.txt");
        let aside = watch.project.join("fixture-aside.txt");
        let rows = crate::routines::progress::all(&store).unwrap();
        let mut owner = LiveHost::new(store.clone(), Utc::now());
        let starts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let calls = starts.clone();
        owner.send_fixture = Some(Arc::new(move |_,_| {
            calls.fetch_add(1, Ordering::SeqCst);
            Err("Locust's engine did not answer: synthetic missing receipt".into())
        }));
        assert!(!owner.watch(&rows));
        std::fs::write(&file, "one file").unwrap();
        assert!(!owner.watch(&rows));
        owner.skew(crate::routine_files::SETTLE_MS + 1);
        assert!(owner.watch(&rows));
        let runner = RoutineRunner::new(Arc::new(StoreRoutines(store.clone())), Arc::new(owner));
        assert!(runner.tick(Utc::now()).is_err());
        assert_eq!(starts.load(Ordering::SeqCst), 1);
        let pending = crate::routines::progress::get(&store, &id).unwrap().unwrap();
        assert!(pending["execution"]["arrivalFiles"]["files"].is_array());
        drop(runner); // The process-shared owner's descriptor is gone.
        let mut next = LiveHost::new(store.clone(), Utc::now());
        let calls = starts.clone();
        next.send_fixture = Some(Arc::new(move |_,_| {
            calls.fetch_add(1, Ordering::SeqCst);
            Err("Locust's engine did not answer: synthetic missing receipt".into())
        }));
        assert!(!next.watch(&rows));
        let next = Arc::new(next);
        let runner = RoutineRunner::new(Arc::new(StoreRoutines(store.clone())), next.clone());
        runner.reconcile().unwrap();
        let held = crate::routines::progress::get(&store, &id).unwrap().unwrap();
        assert!(held["execution"]["reason"].as_str().unwrap().contains("This may already have started"));
        let request = crate::routine_runner::RecoveryRequest {
            routine_id: id.clone(), attempt_id: held["execution"]["attemptId"].as_str().unwrap().to_owned(),
            step: 1, decision: crate::routine_runner::Decision::Keep,
        };
        runner.recover(&request).unwrap().unwrap();
        std::fs::rename(&file, &aside).unwrap();
        assert!(!next.watch(&rows));
        std::fs::rename(&aside, &file).unwrap();
        assert!(!next.watch(&rows));
        next.skew(crate::routine_files::SETTLE_MS + 1);
        assert!(!next.watch(&rows));
        assert!(runner.tick(Utc::now()).unwrap().is_empty());
        assert_eq!(starts.load(Ordering::SeqCst), 1, "the exact consumed file cannot be started again after owner death");
        std::fs::write(&file, "one file was changed into a new arrival").unwrap();
        assert!(!next.watch(&rows));
        next.skew(crate::routine_files::SETTLE_MS + 1);
        assert!(next.watch(&rows));
        assert!(runner.tick(Utc::now()).is_err());
        assert_eq!(starts.load(Ordering::SeqCst), 2, "the new exact file version does get its own attempt");
    }

    #[test]
    fn job220_d3_routine_host_clears_a_definite_preflight_refusal() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let (root, store) = fixture();
        let saved = crate::routines::save_with_receipt(&store,json!({"name":"Definite","teammateId":"codec","steps":["Read"]})).unwrap();
        let id = saved["routineId"].as_str().unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let count = calls.clone();
        let mut host = LiveHost::new(store.clone(),Utc::now());
        host.send_fixture = Some(Arc::new(move |_,_| {
            count.fetch_add(1,Ordering::SeqCst);
            Err("That teammate no longer exists.".into())
        }));
        let runner = RoutineRunner::new(Arc::new(StoreRoutines(store.clone())), Arc::new(host));
        for _ in 0..2 {
            assert_eq!(runner.run(id,None).unwrap().unwrap_err(),"That teammate no longer exists.");
            assert!(crate::routines::progress::get(&store,id).unwrap().unwrap().get("execution").is_none());
        }
        assert_eq!(calls.load(Ordering::SeqCst),2);
        let _ = std::fs::remove_dir_all(root);
    }

    /// The live host over the native engine and the fake Codex: two steps run as one conversation, recorded as the
    /// routine, and the run counts once.
    #[test]
    fn two_steps_run_through_the_engine_as_one_conversation_and_count_once() {
        let (root, store) = fixture();
        let _hook = crate::native::hooks::install(
            store.clone(),
            Some(("python3".into(), vec![concat!(env!("CARGO_MANIFEST_DIR"), "/../scripts/fixtures/m1-app-server.py").into(), "cards-routine".into()])),
        );
        crate::routines::save(&store, json!({"name": "Two steps", "teammateId": "codec", "steps": ["First.", "Second."]})).unwrap();
        let id = crate::routines::progress::all(&store).unwrap()[0]["routineId"].as_str().unwrap().to_owned();
        let host = Arc::new(LiveHost::new(store.clone(), Utc::now()));
        let routines = Arc::new(StoreRoutines(store.clone()));
        let runner = RoutineRunner::new(routines.clone(), host.clone());
        let begun = runner.run(&id, None).unwrap().unwrap();
        let first = read_turn(&begun.mission_id).unwrap();
        assert_eq!(first.started_by, json!({"kind": "routine", "routineId": id, "step": 1}));
        assert_eq!(first.prompt, "First.");
        wait("step 2 to start", || {
            runner.ended().unwrap();
            runner.running().first().is_some_and(|p| p.step == 2)
        });
        let second = runner.running()[0].mission_id.clone();
        assert_ne!(second, begun.mission_id);
        assert_eq!(crate::native::real_tip(&begun.mission_id).unwrap(), second, "step 2 follows up step 1's conversation");
        wait("the run to finish", || {
            runner.ended().unwrap();
            routines.get(&id).unwrap().unwrap()["runs"] == 1
        });
        let r = routines.get(&id).unwrap().unwrap();
        assert!(r.get("execution").is_none());
        let said: Vec<String> = host.take_updates().into_iter().filter_map(|u| if let Update::Notice { message, .. } = u { Some(message) } else { None }).collect();
        assert_eq!(said.last().unwrap(), "Routine \"Two steps\" finished: 2 steps completed.");
        assert_eq!(host.reply_of(&second).as_deref(), Some("Unknown cards scenario"));
        assert_eq!(host.asked_a_question(&second), Ok(false));
        drop(_hook);
        let _ = std::fs::remove_dir_all(root);
    }

    /// The door (another app) runs a routine through the window's own runner, and reads its status: the step it is on,
    /// then the last step's answer (locust-mcp-tools.ts, 0.704).
    #[test]
    fn another_app_runs_a_routine_through_the_windows_runner_and_reads_its_answer() {
        let (root, store) = fixture();
        let _hook = crate::native::hooks::install(
            store.clone(),
            Some(("python3".into(), vec![concat!(env!("CARGO_MANIFEST_DIR"), "/../scripts/fixtures/m1-app-server.py").into(), "cards-routine".into()])),
        );
        crate::routines::save(&store, json!({"name": "Door steps", "teammateId": "codec", "steps": ["First.", "Second."]})).unwrap();
        let id = crate::routines::progress::all(&store).unwrap()[0]["routineId"].as_str().unwrap().to_owned();
        let host = Arc::new(LiveHost::new(store.clone(), Utc::now()));
        let runner = Arc::new(RoutineRunner::new(Arc::new(StoreRoutines(store.clone())), host.clone()));
        crate::door_routines::offer(runner.clone());
        assert_eq!(crate::door::routines_if_offered_for_test(&store, false), None, "no runner offered: no routines");
        let tools = crate::door::tools_over(store.clone(), false);
        let listed: serde_json::Value = serde_json::from_str(&tools.call("list_routines", &json!({})).text).unwrap();
        let row = listed.as_array().unwrap().iter().find(|r| r["id"] == id.as_str()).unwrap().clone();
        assert_eq!(row["steps"], json!([{"teammate": "Codec", "mode": "ask"}, {"teammate": "Codec", "mode": "ask"}]));
        assert_eq!(row["runs_from_here"], true);
        let ran = tools.call("run_routine", &json!({"routine": "door STEPS"}));
        assert!(!ran.is_error, "{}", ran.text);
        let ran: serde_json::Value = serde_json::from_str(&ran.text).unwrap();
        assert_eq!((ran["routine_id"].as_str(), ran["steps"].as_u64()), (Some(id.as_str()), Some(2)));
        let first = ran["first_conversation_id"].as_str().unwrap().to_owned();
        assert_eq!(read_turn(&first).unwrap().started_by, json!({"kind": "routine", "routineId": id, "step": 1}));
        assert_eq!(crate::routines::progress::last_step(&store, &id).unwrap().as_deref(), Some(first.as_str()), "kept as the step starts");
        // A separately opened store can read precisely the admitted mission,
        // before the routine finishes; no process-local map is needed.
        let reopened = Store::new(store.root().to_path_buf(), store.electron().to_path_buf()).unwrap();
        let on_disk = || serde_json::from_slice::<Value>(&std::fs::read(store.root().join("routines.json")).unwrap()).unwrap();
        assert_eq!(on_disk()["routines"][0]["lastStepMissionId"], first);
        assert_eq!(crate::routines::progress::last_step(&reopened, &id).unwrap(), Some(first.clone()));
        wait("the run to finish", || {
            runner.ended().unwrap();
            crate::routines::progress::get(&store, &id).unwrap().unwrap()["runs"] == 1
        });
        let second = crate::routines::progress::last_step(&store, &id).unwrap().unwrap();
        assert_ne!(second, first, "step 2 started and was kept");
        assert_eq!(tools.call("routine_status", &json!({"routine": id})).text, "Unknown cards scenario");
        assert_eq!(on_disk()["routines"][0]["lastStepMissionId"], second);
        assert!(on_disk()["routines"][0].get("execution").is_none());
        assert_eq!(crate::routines::progress::last_step(&reopened, &id).unwrap(), Some(second.clone()));
        // Exercise the door's actual read even if a record becomes damaged
        // after the successful start: this is not "no answer".
        let saved = on_disk();
        let mut unreadable = saved.clone();
        unreadable["routines"][0]["lastStepMissionId"] = json!("../not-a-mission");
        store.save_json("routines.json", &unreadable).unwrap();
        let answer = tools.call("routine_status", &json!({"routine": id}));
        assert!(answer.is_error);
        assert_eq!(answer.text, "The run ended, but its last step receipt could not be read.");
        store.save_json("routines.json", &saved).unwrap();
        assert_eq!(tools.call("routine_status", &json!({"routine": id})).text, "Unknown cards scenario");
        crate::routines::remove(&store, &id).unwrap();
        assert!(on_disk()["routines"].as_array().unwrap().is_empty());
        assert!(crate::routines::progress::last_step(&reopened, &id).is_err());
        assert!(tools.call("routine_status", &json!({"routine": id})).is_error);
        drop(_hook);
        let _ = std::fs::remove_dir_all(root);
    }

    /// index.ts:10425–10428 exposes the same routine runner to outside apps. The window offers
    /// its runner in a separate process; the engine's actual door still lists/runs/reads it.
    fn split_routine_door(tcp: bool, test_name: &str) {
        use crate::engine_api::{DoorChange, EngineApi};
        use std::io::{BufRead, BufReader, Write};
        use std::process::{Command, Stdio};
        const CHILD: &str = "LOCUST_ROUTINE_SPLIT_TEST";
        if let Some(path) = std::env::var_os(CHILD) {
            let root = PathBuf::from(path);
            let store = Store::new(root.join("native"), root.join("electron")).unwrap();
            // Linux cannot bind AF_UNIX. Its separate window child runs fake turns locally and
            // carries the exact same private callback protocol over a test-only loopback stream.
            let fake = tcp.then(|| ("python3".into(), vec![concat!(env!("CARGO_MANIFEST_DIR"), "/../scripts/fixtures/m1-app-server.py").into(), "cards-routine".into()]));
            let _guard = crate::native::hooks::install(store.clone(), fake);
            if !tcp {
                let client = Arc::new(crate::engine_process::Client::new(store.root().join(crate::engine_process::SOCKET)));
                crate::engine_api::install(client).unwrap();
            }
            let host = Arc::new(LiveHost::new(store.clone(), Utc::now()));
            let runner = Arc::new(RoutineRunner::new(Arc::new(StoreRoutines(store.clone())), host));
            crate::door_routines::offer(runner.clone());
            if tcp {
                let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
                println!("ROUTINE_WINDOW_READY {}", listener.local_addr().unwrap());
                let owned = store.clone();
                std::thread::spawn(move || {
                    for stream in listener.incoming() {
                        crate::door_routines::test_serve_one(&owned, &mut stream.unwrap());
                    }
                });
            } else {
                println!("ROUTINE_WINDOW_READY");
            }
            std::io::stdout().flush().unwrap();
            let mut line = String::new();
            std::io::stdin().lock().read_line(&mut line).unwrap();
            assert_eq!(line.trim(), "finish");
            wait("the outside run to finish", || {
                runner.ended().unwrap();
                crate::routines::progress::all(&store).unwrap().iter().any(|r| r["runs"] == 1)
            });
            println!("ROUTINE_WINDOW_FINISHED");
            std::io::stdout().flush().unwrap();
            line.clear();
            std::io::stdin().lock().read_line(&mut line).unwrap();
            return;
        }
        // A short socket pathname even beneath the isolated runner's canonical /private/tmp.
        let short = std::env::temp_dir().join(format!("rt-{}", crate::invariants::unique_nanos() % 10_000_000));
        let (root, store) = fixture_at(short);
        let _guard = crate::native::hooks::install(
            store.clone(),
            Some(("python3".into(), vec![concat!(env!("CARGO_MANIFEST_DIR"), "/../scripts/fixtures/m1-app-server.py").into(), "cards-routine".into()])),
        );
        crate::routines::save(&store, json!({"name": "Door steps", "teammateId": "codec", "steps": ["First.", "Second."]})).unwrap();
        let id = crate::routines::progress::all(&store).unwrap()[0]["routineId"].as_str().unwrap().to_owned();
        let server = (!tcp).then(|| crate::engine_process::Server::start(store.root()).unwrap());
        let client = server.as_ref().map(|_| crate::engine_process::Client::new(store.root().join(crate::engine_process::SOCKET)));
        let direct_door = tcp.then(|| crate::door::Door::for_store(store.clone(), "fixture-locust"));
        if let Some(client) = &client {
            client.door(DoorChange::Load).unwrap();
            assert!(client.door(DoorChange::Enabled(true)).unwrap().settings.enabled);
        } else {
            let door = direct_door.as_ref().unwrap();
            door.load();
            assert!(door.set_enabled(true).settings.enabled);
        }
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test_name, "--nocapture"])
            .env(CHILD, &root).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        struct Child(std::process::Child);
        impl Drop for Child {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let mut child = Child(child);
        let mut to = child.0.stdin.take().unwrap();
        let from = BufReader::new(child.0.stdout.take().unwrap());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in from.lines().map_while(Result::ok) {
                if tx.send(line).is_err() { break; }
            }
        });
        let read_marker = |marker: &str| loop {
            let line = rx.recv_timeout(std::time::Duration::from_secs(40)).expect("window did not answer");
            if line.contains(marker) { break line; }
        };
        let ready = read_marker("ROUTINE_WINDOW_READY");
        if tcp {
            let addr = ready.split_whitespace().last().unwrap().parse().unwrap();
            crate::door_routines::test_remote_at(&store, addr);
        }
        let connection = store.root().join(crate::door::CONNECTION_FILE);
        let call = |name: &str, args: Value| {
            let v = crate::door::bridge_call(&connection, name, &args);
            (v["isError"].as_bool().unwrap_or(false), v["content"][0]["text"].as_str().unwrap().to_owned())
        };
        let listed = call("list_routines", json!({}));
        assert!(!listed.0, "engine door has no window runner: {}", listed.1);
        assert!(serde_json::from_str::<Value>(&listed.1).unwrap().as_array().unwrap().iter().any(|r| r["id"] == id));
        // Talk straight to the private callback, simulating a stale sender or a local app
        // bypassing the outside HTTP door. The receiving owner applies the saved door rules.
        let find = |name: &str| crate::routines::progress::all(&store).unwrap().into_iter()
            .find(|row| row["name"] == name).unwrap()["routineId"].as_str().unwrap().to_owned();
        crate::routines::pause(&store, &id, true, "2026-12-22T00:00:00Z").unwrap();
        assert!(crate::door_routines::run(&store, &id, None).unwrap_err().contains("is paused in Locust"));
        crate::routines::pause(&store, &id, false, "2026-12-22T00:00:00Z").unwrap();
        crate::routines::save(&store, json!({"name": "Folder rule", "teammateId": "codec", "steps": ["Read {{folder}}."],
            "inputs": [{"key":"folder","label":"Folder","kind":"folder","required":true}]})).unwrap();
        assert!(crate::door_routines::run(&store, &find("Folder rule"), None).unwrap_err().contains("asks for a folder"));
        crate::routines::save(&store, json!({"name": "Write rule", "teammateId": "codec", "mode":"accept-edits","steps": ["Write it."]})).unwrap();
        assert!(crate::door_routines::run(&store, &find("Write rule"), None).unwrap_err().contains("Use each teammate's own mode"));
        let ran = call("run_routine", json!({"routine": id}));
        assert!(!ran.0, "{}", ran.1);
        let first = serde_json::from_str::<Value>(&ran.1).unwrap()["first_conversation_id"].as_str().unwrap().to_owned();
        assert_eq!(read_turn(&first).unwrap().started_by, json!({"kind": "routine", "routineId": id, "step": 1}));
        assert_eq!(crate::door_routines::steps(&store), vec![(id.clone(), 1, 2, first)]);
        assert_eq!(call("routine_status", json!({"routine": id})), (false, "Still working: step 1 of 2.".into()));
        writeln!(to, "finish").unwrap();
        read_marker("ROUTINE_WINDOW_FINISHED");
        assert_eq!(call("routine_status", json!({"routine": id})), (false, "Unknown cards scenario".into()));
        writeln!(to, "close").unwrap();
        assert!(child.0.wait().unwrap().success());
        assert_eq!(call("list_routines", json!({})), (true, "This Locust does not offer routines to other apps.".into()));
        if let Some(client) = client {
            client.shut_down();
            client.wait_for_shutdown();
        }
        if let Some(door) = direct_door { door.dispose(); }
        drop(server);
        let _ = std::fs::remove_dir_all(root);
    }

    // The separate process uses a Unix socket; Windows runs its one local owner.
    #[cfg(unix)]
    #[test]
    fn the_engines_outside_door_reaches_the_windows_routine_runner() {
        split_routine_door(false, "routine_host::tests::the_engines_outside_door_reaches_the_windows_routine_runner");
    }

    #[test]
    fn the_outside_door_uses_the_routine_owner_over_loopback() {
        split_routine_door(true, "routine_host::tests::the_outside_door_uses_the_routine_owner_over_loopback");
    }

    // apps/desktop/src/main/a-file-arriving-starts-its-routine.test.ts:185
    // case: reaches the watcher from every turn Undo records, and the host says when a run is live
    #[test]
    fn a_turn_that_wrote_a_file_into_the_watched_folder_does_not_start_its_routine() {
        // Like the Electron case's source pin, this checks the window's real native runner
        // forwards live occupancy. The checkpoint/arrival behavior below is exercised, not grepped.
        let source = include_str!("routine_host.rs");
        let watch = source.split_once("pub fn watch(").unwrap().1.split_once("fn refusal_code").unwrap().0;
        assert!(watch.contains("let writing = !crate::engine_api::api().running().is_empty();"));
        assert!(watch.contains("arrivals.poll(&watching, now, writing);"));
        let (root, store) = fixture();
        let work = root.join("work").canonicalize().unwrap();
        std::fs::create_dir_all(work.join("inbox")).unwrap();
        crate::routines::save(&store, json!({"name": "Inbox", "teammateId": "codec", "steps": ["Read it."], "schedule": {"kind": "files", "folder": "inbox"}})).unwrap();
        let routines = crate::routines::progress::all(&store).unwrap();
        // No other test's turn may be running: a live turn holds what settles until it says what it wrote.
        let _hook = crate::native::hooks::install(store.clone(), None);
        let host = LiveHost::new(store.clone(), Utc::now());
        assert!(!host.watch(&routines));
        // A turn writes inbox/summary.md, and Undo records it as the turn ends.
        let turn = crate::checkpoints::Turn::begin(&store, &work);
        std::fs::write(work.join("inbox/summary.md"), "mine\n").unwrap();
        turn.finish_reporting_edits(&store, "mission_writer").unwrap();
        // A person's file lands too.
        std::fs::write(work.join("inbox/invoice.pdf"), "theirs\n").unwrap();
        assert!(!host.watch(&routines));
        host.skew(crate::routine_files::SETTLE_MS + 1);
        assert!(host.watch(&routines));
        let id = routines[0]["routineId"].as_str().unwrap();
        assert_eq!(host.arrivals_ready(id, host.now().timestamp_millis()), vec!["invoice.pdf"]);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn turns_seen_drops_unwatched_projects_and_removed_checkpoints_while_keeping_active_ones() {
        let (root, store) = fixture();
        let work_a = root.join("work").canonicalize().unwrap();
        let work_b = root.join("work-b");
        std::fs::create_dir_all(work_a.join("inbox")).unwrap();
        std::fs::create_dir_all(work_b.join("inbox")).unwrap();
        let work_b = work_b.canonicalize().unwrap();
        std::fs::write(
            store.electron().join("teammates.json"),
            json!({"schemaVersion": 1, "teammates": [
                {"teammateId": "codec", "name": "Codec", "hue": "blue", "role": "Custom",
                 "createdAt": "2026-11-01T00:00:00Z", "folder": work_a.to_string_lossy(),
                 "route": {"runtime": "codex", "model": "synthetic-model", "mode": "ask"}},
                {"teammateId": "active", "name": "Active", "hue": "teal", "role": "Custom",
                 "createdAt": "2026-11-01T00:00:00Z", "folder": work_b.to_string_lossy(),
                 "route": {"runtime": "codex", "model": "synthetic-model", "mode": "ask"}}
            ]})
            .to_string(),
        )
        .unwrap();
        crate::routines::save(&store, json!({"name": "Inbox A", "teammateId": "codec", "steps": ["Read."], "schedule": {"kind": "files", "folder": "inbox"}})).unwrap();
        crate::routines::save(&store, json!({"name": "Inbox B", "teammateId": "active", "steps": ["Read."], "schedule": {"kind": "files", "folder": "inbox"}})).unwrap();
        let all = crate::routines::progress::all(&store).unwrap();
        let _hook = crate::native::hooks::install(store.clone(), None);
        let host = LiveHost::new(store.clone(), Utc::now());

        // Write 15 checkpoints in each project through the real checkpoint path.
        for i in 0..15 {
            let ta = crate::checkpoints::Turn::begin(&store, &work_a);
            std::fs::write(work_a.join(format!("a_{i}.txt")), format!("{i}\n")).unwrap();
            ta.finish_reporting_edits(&store, &format!("mission_a_{i:02}")).unwrap();

            let tb = crate::checkpoints::Turn::begin(&store, &work_b);
            std::fs::write(work_b.join(format!("b_{i}.txt")), format!("{i}\n")).unwrap();
            tb.finish_reporting_edits(&store, &format!("mission_b_{i:02}")).unwrap();
        }
        assert!(!host.watch(&all));
        {
            let seen = host.turns_seen.lock().unwrap();
            assert_eq!(seen.len(), 2);
            assert_eq!(seen[&work_b].len(), 15);
        }

        // Remove the oldest 10 checkpoint files from work_b on disk and stop watching work_a.
        let checkpoints_root = store.root().join("checkpoints");
        for entry in std::fs::read_dir(&checkpoints_root).unwrap().flatten() {
            let turns_dir = entry.path().join("turns");
            for i in 0..10 {
                let _ = std::fs::remove_file(turns_dir.join(format!("mission_b_{i:02}.json")));
            }
        }
        let active_only: Vec<Value> = all.iter().filter(|r| r["teammateId"] == "active").cloned().collect();
        assert!(!host.watch(&active_only));
        {
            let seen = host.turns_seen.lock().unwrap();
            assert_eq!(seen.len(), 1, "unwatched project must be dropped from turns_seen");
            assert!(seen.contains_key(&work_b), "active watched project must stay");
            assert_eq!(seen[&work_b].len(), 5, "removed checkpoint ids must be pruned from turns_seen");
            assert!(seen[&work_b].contains("mission_b_14"), "newest active checkpoint must stay");
        }

        // When no routines watch files, turns_seen is cleared completely.
        assert!(!host.watch(&[]));
        assert!(host.turns_seen.lock().unwrap().is_empty(), "turns_seen must clear when nothing is watched");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn turns_seen_keeps_active_checkpoints_so_a_later_person_file_is_not_suppressed() {
        let (root, store) = fixture();
        let work = root.join("work").canonicalize().unwrap();
        std::fs::create_dir_all(work.join("inbox")).unwrap();
        crate::routines::save(&store, json!({"name": "First", "teammateId": "codec", "steps": ["Read."], "schedule": {"kind": "files", "folder": "inbox"}})).unwrap();
        let first_only = crate::routines::progress::all(&store).unwrap();
        let _hook = crate::native::hooks::install(store.clone(), None);
        let host = LiveHost::new(store.clone(), Utc::now());

        assert!(!host.watch(&first_only));
        let turn = crate::checkpoints::Turn::begin(&store, &work);
        std::fs::write(work.join("inbox/report.md"), "from turn\n").unwrap();
        turn.finish_reporting_edits(&store, "mission_turn_active").unwrap();
        assert!(!host.watch(&first_only));

        // The file is cleared, then a second routine begins watching the same inbox.
        std::fs::remove_file(work.join("inbox/report.md")).unwrap();
        crate::routines::save(&store, json!({"name": "Second", "teammateId": "codec", "steps": ["Read."], "schedule": {"kind": "files", "folder": "inbox"}})).unwrap();
        let both = crate::routines::progress::all(&store).unwrap();
        let second_id = both.iter().find(|r| r["name"] == "Second").unwrap()["routineId"].as_str().unwrap().to_owned();
        assert!(!host.watch(&both));

        // A person now places a new file with the same name: the old turn's checkpoint must still be remembered as seen
        // so watch() does not re-apply it and suppress the person's arrival.
        std::fs::write(work.join("inbox/report.md"), "from person\n").unwrap();
        assert!(!host.watch(&both));
        host.skew(crate::routine_files::SETTLE_MS + 1);
        assert!(host.watch(&both));
        assert_eq!(host.arrivals_ready(&second_id, host.now().timestamp_millis()), vec!["report.md"]);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_file_routine_run_by_hand_whose_start_went_unanswered_can_be_kept() {
        // Run now names no arrived file, so there is no old file receipt to protect: Keep is the way out.
        let (_profile, store, id, _watch) = f1311_profile();
        let mut host = LiveHost::new(store.clone(), Utc::now());
        host.send_fixture = Some(Arc::new(|_,_| Err("Locust's engine did not answer: synthetic missing receipt".into())));
        let runner = RoutineRunner::new(Arc::new(StoreRoutines(store.clone())), Arc::new(host));
        assert!(runner.run(&id, None).is_err());
        runner.reconcile().unwrap();
        let held = crate::routines::progress::get(&store, &id).unwrap().unwrap();
        assert_eq!(held["execution"]["status"], "held");
        let request = crate::routine_runner::RecoveryRequest {
            routine_id: id.clone(), attempt_id: held["execution"]["attemptId"].as_str().unwrap().to_owned(),
            step: 1, decision: crate::routine_runner::Decision::Keep,
        };
        assert_eq!(runner.recover(&request).unwrap(), Ok(()));
    }

    #[test]
    fn files_given_back_after_a_refused_start_are_not_lost_when_another_arrived_meanwhile() {
        // Twenty files wait (the most a watch holds); their run is refused before anything started, and while it was
        // being refused one more file came and settled. All of them are still waiting after Locust opens again.
        let (_profile, store, id, watch) = f1311_profile();
        let _hook = crate::native::hooks::install(store.clone(), None);
        let rows = crate::routines::progress::all(&store).unwrap();
        let shared: Arc<std::sync::OnceLock<std::sync::Weak<LiveHost>>> = Arc::default();
        let inside = shared.clone();
        let (fixture_rows, inbox) = (rows.clone(), watch.project.join("inbox"));
        let mut host = LiveHost::new(store.clone(), Utc::now());
        host.send_fixture = Some(Arc::new(move |_, _| {
            let host = inside.get().and_then(std::sync::Weak::upgrade).unwrap();
            std::fs::write(inbox.join("later.txt"), "came while the start was refused").unwrap();
            host.watch(&fixture_rows);
            host.skew(crate::routine_files::SETTLE_MS + 1);
            host.watch(&fixture_rows);
            Err("That teammate no longer exists.".into())
        }));
        let host = Arc::new(host);
        let _ = shared.set(Arc::downgrade(&host));
        assert!(!host.watch(&rows));
        for n in 0..20 { std::fs::write(watch.project.join(format!("inbox/f{n:02}.txt")), "a file").unwrap(); }
        assert!(!host.watch(&rows));
        host.skew(crate::routine_files::SETTLE_MS + 1);
        assert!(host.watch(&rows));
        let runner = RoutineRunner::new(Arc::new(StoreRoutines(store.clone())), host.clone());
        assert!(runner.tick(host.now()).unwrap().is_empty(), "the start is refused");
        drop(runner);
        drop(host);
        let next = LiveHost::new(store.clone(), Utc::now());
        next.skew(2 * (crate::routine_files::SETTLE_MS + 1));
        next.watch(&rows);
        next.skew(crate::routine_files::SETTLE_MS + 1);
        assert!(next.watch(&rows));
        let waiting = next.arrivals_ready(&id, next.now().timestamp_millis());
        assert!(waiting.contains(&"f00.txt".to_owned()) && waiting.contains(&"f19.txt".to_owned()), "{waiting:?}");
    }

    #[test]
    fn a_waiting_file_replaced_before_its_run_runs_once_for_the_new_version() {
        use std::sync::atomic::AtomicUsize;
        let (_profile, store, id, watch) = f1311_profile();
        let _hook = crate::native::hooks::install(store.clone(), None);
        let rows = crate::routines::progress::all(&store).unwrap();
        let starts = Arc::new(AtomicUsize::new(0));
        let (count, local_store) = (starts.clone(), store.clone());
        let mut host = LiveHost::new(store.clone(), Utc::now());
        host.send_fixture = Some(Arc::new(move |job, _| {
            assert!(job.prompt.contains("inbox/fixture.txt"));
            let mission = format!("m_replaced_{}", count.fetch_add(1, Ordering::SeqCst));
            let mut writer = crate::ledger_write::LedgerWriter::create(&local_store, &mission, "Read the file", "fixture", "fake-codex").unwrap();
            writer.append("run.completed", json!({}), None).unwrap();
            Ok(crate::engine::Started { conversation_id: mission.clone(), mode: "ask".into(), turn: Some(mission) })
        }));
        let file = watch.project.join("inbox/fixture.txt");
        assert!(!host.watch(&rows));
        std::fs::write(&file, "first version").unwrap();
        assert!(!host.watch(&rows));
        host.skew(crate::routine_files::SETTLE_MS + 1);
        assert!(host.watch(&rows));
        // Before its run, the file is replaced by a newer version under the same name.
        std::fs::write(&file, "the second, longer version").unwrap();
        host.watch(&rows);
        host.skew(crate::routine_files::SETTLE_MS + 1);
        host.watch(&rows);
        let runner = RoutineRunner::new(Arc::new(StoreRoutines(store.clone())), Arc::new(host));
        assert_eq!(runner.tick(Utc::now()).unwrap(), [id.clone()]);
        assert_eq!(starts.load(Ordering::SeqCst), 1);
    }
}

#[cfg(test)]
#[path = "routine_hook_refresh_tests.rs"]
mod hook_refresh_tests;
