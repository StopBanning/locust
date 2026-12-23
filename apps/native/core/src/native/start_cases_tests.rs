//! codex-mission.test.ts cases on a start that fails or is stopped (lines 282-301, 403-505, 740-762, 818-838, 893-946,
//! 947-974, 1011-1047, at the tree's apps/desktop), through the engine: what is left behind is read from disk.
use super::*;
use std::io::Write as _;
use std::sync::mpsc;

/// A skill in Locust's own library, so every run that reads skills gets a copy of it.
fn a_skill(t: &Temp) {
    let skill = t.store().root().join("skill-library/skills/review/SKILL.md");
    fs::create_dir_all(skill.parent().unwrap()).unwrap();
    fs::write(&skill, "---\nname: review\ndescription: Review a change.\n---\nRead twice.\n").unwrap();
}

/// The run copies of skills still on disk.
fn skill_copies(t: &Temp) -> Vec<PathBuf> {
    fs::read_dir(t.store().root().join("run-skills")).map(|dir| dir.flatten().map(|e| e.path()).collect()).unwrap_or_default()
}

/// The turn is held on its own thread just before its runtime is launched, until the sender is dropped or sent to.
fn held_before_launch() -> mpsc::Sender<()> {
    let (release, held) = mpsc::channel::<()>();
    *crate::invariants::lock(&hooks::ON_BEFORE_RUNTIME) = Some(Box::new(move || {
        let _ = held.recv();
    }));
    release
}

/// The run's last event (a checkpoint a quit writes after it is not one).
fn last_record(path: &Path) -> Value {
    records(path).into_iter().filter(|r| r["recordType"] == "mission.event").last().unwrap()
}

// codex-mission.test.ts:282-301 over codex-mission.ts:3192-3208 and 3243: a run stopped while Locust read the folder
// before it is not launched, and its record says it was stopped before launch.
// case: does not spawn a run the app stopped while it looked at the tree
#[test]
fn a_run_stopped_while_its_folder_is_read_is_never_launched() {
    let t = Temp::new();
    let _installed = hooks::install(t.store(), codex_commands_hook(&t));
    let (release, held) = mpsc::channel::<()>();
    *crate::invariants::lock(&hooks::ON_BEFORE_CHECKPOINT) = Some(Box::new(move || {
        let _ = held.recv();
    }));
    let mut editing = job(&t, None, "Fix the typo.");
    editing.teammate.runs_in = "accept-edits".into();
    let started = send(editing).unwrap();
    stop(&started.conversation_id).unwrap();
    drop(release);
    finished(&started.conversation_id);
    assert!(codex_requests(&t).is_empty(), "nothing was launched");
    let ended = last_record(&path_of(&t, &started.conversation_id));
    assert_eq!(ended["event"]["type"], "run.cancelled");
    assert_eq!(ended["event"]["payload"]["process"]["stderr"], "The Codex mission was stopped before launch.");
}

// codex-mission.test.ts:403-423 over codex-mission.ts:3640-3643: a start whose record cannot be made takes its copy of
// the run's skills with it, and nothing is launched.
// case: removes the actual skill copy before returning a failed ledger start
#[test]
fn a_start_whose_record_cannot_be_made_leaves_no_copy_of_its_skills() {
    let t = Temp::new();
    a_skill(&t);
    let store = t.store();
    fs::create_dir_all(store.root()).unwrap();
    let _ = fs::remove_dir_all(store.root().join("mission-ledger"));
    fs::write(store.root().join("mission-ledger"), "not a directory").unwrap();
    let _installed = hooks::install(store.clone(), codex_commands_hook(&t));
    let refused = send(job(&t, None, "Read safely.")).unwrap_err();
    assert!(refused.ends_with(" Locust stopped the run rather than continue without a durable record."), "{refused}");
    // The copy was made (its folder is there) and taken away again.
    assert!(store.root().join("run-skills").is_dir(), "the run's skills were prepared");
    assert_eq!(skill_copies(&t), Vec::<PathBuf>::new());
    assert!(codex_requests(&t).is_empty(), "nothing was launched");
}

// codex-mission.test.ts:425-441 over codex-mission.ts:3243: a run stopped after its skills were copied and before its
// runtime is launched is not launched, and its copy goes with it.
// case: removes a skill copy if interrupted after preparation but before launch
#[test]
fn a_run_stopped_between_its_skills_and_its_launch_leaves_no_copy_and_is_not_launched() {
    let t = Temp::new();
    a_skill(&t);
    let _installed = hooks::install(t.store(), codex_commands_hook(&t));
    let release = held_before_launch();
    let started = send(job(&t, None, "Read safely.")).unwrap();
    assert_eq!(skill_copies(&t).len(), 1, "the run's skills are copied before it is launched");
    stop(&started.conversation_id).unwrap();
    drop(release);
    finished(&started.conversation_id);
    assert_eq!(skill_copies(&t), Vec::<PathBuf>::new());
    assert!(codex_requests(&t).is_empty(), "nothing was launched");
    assert_eq!(last_record(&path_of(&t, &started.conversation_id))["event"]["type"], "run.cancelled");
}

// codex-mission.test.ts:443-458 over codex-mission.ts:3640-3643: a start refused while its command is put together
// (Copilot's command guard, here one that cannot be written) leaves no copy of the run's skills and launches nothing.
// case: removes prepared skills when the command builder refuses its options
#[test]
fn a_start_whose_command_cannot_be_put_together_leaves_no_copy_of_its_skills() {
    let t = Temp::new();
    a_skill(&t);
    let store = t.store();
    fs::create_dir_all(store.root()).unwrap();
    // A plain file where the command guard's folder belongs.
    fs::write(store.root().join("guard"), "not a directory").unwrap();
    let _installed = hooks::install(store.clone(), codex_commands_hook(&t));
    let mut copilot = job(&t, None, "Read safely.");
    copilot.teammate.runtime = Some("copilot".into());
    copilot.teammate.model = None;
    copilot.model = None;
    let refused = send(copilot).unwrap_err();
    assert!(refused.starts_with("Locust's command guard could not be set up: "), "{refused}");
    assert!(store.root().join("run-skills").is_dir(), "the run's skills were prepared");
    assert_eq!(skill_copies(&t), Vec::<PathBuf>::new());
    assert!(ledgers(&t).is_empty(), "nothing was recorded");
    assert!(codex_requests(&t).is_empty(), "nothing was launched");
}

// codex-mission.test.ts:478-505 over codex-mission.ts:3530-3536 and run-skills.ts: a Cursor run is given its copy of
// the skills as a Cursor plugin, with no model asked for when none was chosen, and the copy goes when its process ends.
// case: gives a Cursor run its copied skills plugin and removes it when the process finishes
#[test]
fn a_cursor_run_has_its_skills_as_a_plugin_while_it_runs_and_not_after() {
    let t = Temp::new();
    a_skill(&t);
    let script = t.0.join("cursor-looks.py");
    let seen = t.0.join("cursor-saw.json");
    let copies = t.store().root().join("run-skills");
    fs::write(&script, format!(r#"import json, os, sys
sys.stdin.read()
copies = sorted(os.listdir({copies:?}))
plugins = [c for c in copies if os.path.isfile(os.path.join({copies:?}, c, '.cursor-plugin', 'plugin.json'))]
open({seen:?}, 'w').write(json.dumps(dict(copies=copies, plugins=plugins)))
"#)).unwrap();
    let _installed = hooks::install(t.store(), Some((PathBuf::from("python3"), vec![script.to_string_lossy().into_owned()])));
    let cursor = Teammate { id: "tm_cursor".into(), name: "Cur".into(), runtime: Some("cursor".into()), runs_in: "ask".into(), model: None, ..codex(&t) };
    let started = send(Send { teammate: cursor, model: None, ..job(&t, None, "Review.") }).unwrap();
    finished(&started.conversation_id);
    let saw: Value = serde_json::from_str(&fs::read_to_string(&seen).expect("Cursor was started")).unwrap();
    assert_eq!(saw["copies"].as_array().unwrap().len(), 1, "{saw}");
    assert_eq!(saw["plugins"], saw["copies"], "the copy is a Cursor plugin: {saw}");
    assert_eq!(skill_copies(&t), Vec::<PathBuf>::new());
    // What Cursor itself is given for that copy (under the hook the fake's argv stands in for Cursor's own).
    let dir = copies.join(saw["copies"][0].as_str().unwrap());
    let args = crate::runtime::cursor::print_args(&t.0.join("work"), Mode::Ask, None, None, Some(&dir.to_string_lossy())).unwrap();
    let at = args.iter().position(|a| a == "--plugin-dir").expect("--plugin-dir");
    assert_eq!(args[at + 1], dir.to_string_lossy());
    assert!(!args.iter().any(|a| a == "--model"), "{args:?}");
}

// codex-mission.test.ts:740-762 over codex-mission.ts:4029-4036 (dispose): a window that closes while a run is still
// starting launches nothing for it, and the next start is refused while the engine is shutting down.
// case: does not launch a process when its owning window closes during discovery
// case: drains in-flight work on dispose, latches the service closed, and keeps interrupt reusable
#[test]
fn a_window_that_closes_while_a_run_starts_launches_nothing_and_takes_no_more_starts() {
    let t = Temp::new();
    let _installed = hooks::install(t.store(), codex_commands_hook(&t));
    let release = held_before_launch();
    let started = send(job(&t, None, "Do safe work.")).unwrap();
    shutdown_in_background_for(Duration::from_secs(8));
    drop(release);
    wait_for_shutdown();
    assert!(!owns(&started.conversation_id), "the shutdown waited for the run to end");
    assert!(codex_requests(&t).is_empty(), "nothing was launched");
    assert_eq!(last_record(&path_of(&t, &started.conversation_id))["event"]["type"], "run.cancelled");
    assert_eq!(send(job(&t, None, "After shutdown.")).unwrap_err(), "The mission service is shutting down.");
    assert_eq!(ledgers(&t).len(), 1, "nothing more was recorded");
}

// codex-mission.test.ts:1043-1047: a stop is not a shutdown; the next start goes ahead.
#[test]
fn a_stopped_run_does_not_stop_the_next_start() {
    let t = Temp::new();
    let _installed = hooks::install(t.store(), codex_commands_hook(&t));
    let release = held_before_launch();
    let first = send(job(&t, None, "Do safe work.")).unwrap();
    stop(&first.conversation_id).unwrap();
    drop(release);
    finished(&first.conversation_id);
    let next = send(job(&t, None, "After interrupt.")).unwrap();
    finished(&next.conversation_id);
    assert!(kinds(&path_of(&t, &next.conversation_id)).iter().any(|k| k == "run.completed"));
}

/// A program that is not there, in a folder whose name a person would not want shown.
fn missing_program(t: &Temp) -> Option<(PathBuf, Vec<String>)> {
    Some((t.0.join("private-folder/not-a-program"), Vec::new()))
}

fn notices(id: &str) -> Vec<String> {
    relay_live_state(&[id.to_owned()]).notices.into_iter().map(|n| n.message).collect()
}

// codex-mission.test.ts:893-916 over codex-mission.ts:3505-3527: a runtime that cannot be launched is recorded as a
// failed start, said in the window's words; and when even that cannot be written, the failed write is said instead.
// codex-mission.test.ts:818-838: what the window shows of it names neither the folder nor the system's own error.
// case: records host launch failures durably and reports a persistence failure when even that write fails
// case: never forwards process rejection details to the renderer
#[test]
fn a_runtime_that_cannot_be_launched_is_recorded_and_a_record_that_cannot_be_written_is_said() {
    let t = Temp::new();
    let _installed = hooks::install(t.store(), missing_program(&t));
    let started = send(job(&t, None, "Do safe work.")).unwrap();
    finished(&started.conversation_id);
    let ended = last_record(&path_of(&t, &started.conversation_id));
    assert_eq!(ended["event"]["type"], "run.failed");
    let message = ended["event"]["payload"]["message"].as_str().unwrap();
    let shown = crate::failure_words::failure_message(message, None, Some("codex"));
    // transportSentence in the runtime's own name, as discovery.ts:119 gives it.
    assert_eq!(shown, "Codex CLI could not be started: its program was not found. It may have been moved or uninstalled; Settings can install it again.");
    assert!(!shown.contains("private") && !shown.contains("os error"), "{shown}");

    // The record moves under the run's writer before the launch, as a full disk would refuse the failure's write.
    let doomed_path = Arc::new(Mutex::new(None::<PathBuf>));
    let store = t.store();
    let at = doomed_path.clone();
    *crate::invariants::lock(&hooks::ON_BEFORE_RUNTIME) = Some(Box::new(move || {
        let newest = fs::read_dir(store.ledger_dir().unwrap()).unwrap().flatten().map(|e| e.path()).max_by_key(|p| fs::metadata(p).unwrap().modified().unwrap()).unwrap();
        fs::OpenOptions::new().append(true).open(&newest).unwrap().write_all(b"{\"recordType\":\"written.elsewhere\"}\n").unwrap();
        *at.lock().unwrap() = Some(newest);
    }));
    let doomed = send(job(&t, None, "Do safe work.")).unwrap();
    finished(&doomed.conversation_id);
    assert_eq!(doomed_path.lock().unwrap().as_deref(), Some(path_of(&t, &doomed.conversation_id).as_path()));
    assert!(!kinds(&path_of(&t, &doomed.conversation_id)).iter().any(|k| k == "run.failed"), "the failure could not be written");
    let said = notices(&doomed.conversation_id);
    assert!(said.iter().any(|m| m == crate::ledger_failure::TITLE), "{said:?}");
    assert!(said.iter().any(|m| m.ends_with("Locust stopped the run rather than continue without a durable record.")), "{said:?}");
}

/// A Codex app-server that starts the turn and, a second later, is gone, as a transport that dies does.
fn dying_codex(t: &Temp) -> Option<(PathBuf, Vec<String>)> {
    let script = t.0.join("dying-codex.py");
    fs::write(&script, r#"import json, sys, time
def send(value):
    print(json.dumps(dict(jsonrpc='2.0', **value)), flush=True)
for line in sys.stdin:
    msg = json.loads(line)
    method = msg.get('method')
    if 'id' not in msg or method is None:
        continue
    if method == 'thread/start':
        send(dict(id=msg['id'], result={'thread': {'id': 'thread-live'}}))
    elif method == 'config/read':
        send(dict(id=msg['id'], result={'config': {}}))
    elif method == 'turn/start':
        send(dict(id=msg['id'], result={'turn': {'id': 'turn-1'}}))
        send(dict(method='turn/started', params={'threadId': 'thread-live', 'turn': {'id': 'turn-1'}}))
        time.sleep(1.0)
        sys.exit(3)
    else:
        send(dict(id=msg['id'], result={}))
"#).unwrap();
    Some((PathBuf::from("python3"), vec![script.to_string_lossy().into_owned()]))
}

// codex-mission.test.ts:918-945 over codex-mission.ts:874-891 (persistTransportFailure): a runtime that dies mid-turn
// is recorded as a failed run; and when that cannot be written, the failed write is said instead.
// case: persists a transport failure and downgrades to a persistence error when the write fails
#[test]
fn a_runtime_that_dies_mid_turn_is_recorded_and_a_record_that_cannot_be_written_is_said() {
    let t = Temp::new();
    let _installed = hooks::install(t.store(), dying_codex(&t));
    let started = send(job(&t, None, "Safe prompt.")).unwrap();
    finished(&started.conversation_id);
    let ran = kinds(&path_of(&t, &started.conversation_id));
    assert!(ran.iter().any(|k| k == "run.started") && ran.iter().any(|k| k == "run.failed"), "{ran:?}");
    assert!(notices(&started.conversation_id).is_empty());

    let doomed = send(job(&t, None, "Safe prompt.")).unwrap();
    let path = path_of(&t, &doomed.conversation_id);
    wait("the run to start", || path.exists() && kinds(&path).iter().any(|k| k == "run.started"));
    fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(b"{\"recordType\":\"written.elsewhere\"}\n").unwrap();
    finished(&doomed.conversation_id);
    assert!(!kinds(&path).iter().any(|k| k == "run.failed"), "the failure could not be written");
    let said = notices(&doomed.conversation_id);
    assert!(said.iter().any(|m| m == crate::ledger_failure::TITLE), "{said:?}");
}

// codex-mission.test.ts:947-974 over codex-mission.ts:1876-1920: a second start for the same conversation while the
// first is still starting (its runtime not launched yet) is refused; the claim is the conversation's from the start.
// case: rejects a second start while the first is still resolving discovery
#[test]
fn a_second_start_for_a_conversation_still_starting_is_refused() {
    let t = Temp::new();
    synthetic_electron_codex_ledger(&t, "mission_earlier", "thread_fake");
    let _installed = hooks::install(t.store(), fake("resume-interrupt"));
    let release = held_before_launch();
    let first = send(job(&t, Some("mission_earlier"), "Synthetic follow-up")).unwrap();
    let second = send(job(&t, Some("mission_earlier"), "Synthetic follow-up")).unwrap_err();
    assert_eq!(second, "A turn is already running in this conversation.");
    drop(release);
    let _ = first;
    stop("mission_earlier").unwrap();
    finished("mission_earlier");
}

#[test]
fn a_turn_thread_that_panics_ends_with_words_and_is_never_retried() {
    let t = Temp::new();
    let _installed = hooks::install(t.store(), codex_commands_hook(&t));
    *crate::invariants::lock(&hooks::ON_BEFORE_RUNTIME) = Some(Box::new(|| {
        panic!("boom in turn worker");
    }));
    let started = send(job(&t, None, "Say hello.")).unwrap();
    finished(&started.conversation_id);
    let path = path_of(&t, &started.conversation_id);
    let transcript = ledger::read_transcript(&path);
    assert!(!transcript.running, "a panicked turn must not stay running forever");
    assert!(transcript.failed, "a panicked turn must be marked failed");
    let ended = last_record(&path);
    assert_eq!(ended["event"]["type"], "run.failed");
    let stderr = ended["event"]["payload"]["process"]["stderr"].as_str().unwrap_or("");
    assert!(
        stderr.contains("unknown") && stderr.contains("stopped unexpectedly"),
        "expected plain words explaining the turn stopped unexpectedly with unknown outcome, got: {stderr}"
    );
    assert!(codex_requests(&t).is_empty(), "a panicked turn must never be retried");
}
