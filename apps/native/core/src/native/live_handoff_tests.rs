use super::*;
use crate::engine_api::EngineApi;
use std::sync::mpsc;

struct WindDown;
impl Drop for WindDown {
    fn drop(&mut self) {
        hooks::HOLD_WIND_DOWN.store(false, Ordering::Release);
    }
}

fn request(id: &str) -> super::super::live_handoff::Request {
    super::super::live_handoff::Request {
        anchor: id.to_owned(), mission: id.to_owned(), run: format!("run_{id}"),
        runtime: "claude".into(), mode: "ask".into(), model: Some("sonnet".into()),
        effort: None, account: None,
    }
}

fn start(t: &Temp) -> Started {
    let mut source = job(t, None, "Synthetic prompt");
    source.teammate = nobody(Some("codex".into()), Some("synthetic-model".into()));
    source.teammate.folder = Some(t.0.join("work").to_string_lossy().into_owned());
    send(source).unwrap()
}

fn pause_source() -> (mpsc::Receiver<()>, mpsc::Sender<()>) {
    let (arrived, at_start) = mpsc::channel();
    let (go_on, let_start) = mpsc::channel::<()>();
    *crate::invariants::lock(&hooks::ON_BEFORE_RUNTIME) = Some(Box::new(move || {
        if arrived.send(()).is_ok() { let _ = let_start.recv(); }
    }));
    (at_start, go_on)
}

// case: refuses a second switch while one is in flight
// Electron: apps/desktop/src/renderer/src/status.test.ts:365–370 and apps/desktop/src/main/codex-mission.ts:3745–3801.
#[test]
fn a_handoff_reserves_its_exact_writer_and_refuses_a_second_even_after_the_source_is_done() {
    let t = Temp::new();
    let _installed = hooks::install(t.store(), fake("success"));
    // status.test.ts:365–370 is about admission, independent of the destination mode.
    // Use the fixed local runtime's approved Auto mode: Ask would require a live
    // permission socket, which this runner cannot bind even for a fake runtime.
    let mut settings = crate::workspace_settings::load(&t.store()).unwrap();
    settings.auto_mode = true;
    crate::workspace_settings::save(&t.store(), &settings).unwrap();
    fn successor(id: &str) -> super::super::live_handoff::Request {
        let mut next = request(id);
        next.mode = "auto".into();
        next
    }
    let (at_start, let_start) = pause_source();
    let hold = WindDown;
    hooks::HOLD_WIND_DOWN.store(true, Ordering::Release);
    let (before_next, started_next) = mpsc::channel();
    let (let_admit, admit) = mpsc::channel::<()>();
    *crate::invariants::lock(&super::super::live_handoff::BEFORE_SUCCESSOR) = Some(Box::new(move || {
        if before_next.send(()).is_ok() { let _ = admit.recv(); }
    }));
    let source = start(&t).conversation_id;
    at_start.recv_timeout(crate::load_waits::UNDER_LOAD).unwrap();
    // The source already owns its fake Codex command. The successor gets a separate fake Claude command that
    // accepts the carried words, never credentials or the person's real local runtime.
    let target = t.0.join("claude-handoff.py");
    fs::write(&target, r#"import json, sys
request = json.loads(sys.stdin.readline())
words = request["message"]["content"]
assert request["type"] == "user" and "Synthetic prompt" in words and words != "Synthetic prompt", words
def say(value):
    print(json.dumps(value), flush=True)
say({"type": "system", "subtype": "init", "session_id": "session_handoff_fake", "model": "sonnet"})
say({"type": "assistant", "message": {"id": "msg_handoff_fake", "content": [{"type": "text", "text": "The original task arrived in a handoff brief."}]}})
say({"type": "result", "subtype": "success", "is_error": False, "result": "The original task arrived in a handoff brief."})
sys.stdin.read()
"#).unwrap();
    crate::invariants::lock(&hooks::STATE).1 = Some((PathBuf::from("python3"), vec![target.to_string_lossy().into_owned()]));
    // App-window path: the real host and its serialized handoff dispatch, without a sandbox-denied Unix socket.
    use crate::engine_process::local_handoff_request as dispatch;
    let mut wrong = successor(&source);
    wrong.run = "run_another_mission".into();
    assert_eq!(dispatch(wrong).unwrap_err(), super::super::live_handoff::NOT_ACTIVE);
    let source_id = source.clone();
    let first = std::thread::spawn(move || dispatch(successor(&source_id)));
    wait("the handoff to stop its own runtime", || with_running(|m| m[&source].load(Ordering::Acquire)));
    let_start.send(()).unwrap();
    wait("the writer to reach its own wind-down", || crate::invariants::lock(&hooks::AT_WIND_DOWN).contains(&source));
    assert_eq!(ledgers(&t).len(), 1, "a terminal event alone cannot admit the successor");
    assert!(!first.is_finished(), "the engine waits for the writer's settlement receipt");
    drop(hold);
    started_next.recv_timeout(crate::load_waits::UNDER_LOAD).expect("the settled writer wakes the reserved successor");
    assert!(!with_running(|m| m.contains_key(&source)), "the source has already finished");
    assert!(super::super::owns(&source), "a reserved conversation still shows its Stop until the successor is admitted");
    assert_eq!(dispatch(successor(&source)).unwrap_err(), super::super::live_handoff::SWITCHING);
    let mut aliased = successor(&source);
    aliased.anchor = "another_anchor".into();
    assert_eq!(dispatch(aliased).unwrap_err(), super::super::live_handoff::SWITCHING,
        "the mission in flight refuses a second switch under any anchor");
    assert!(send(job(&t, Some(&source), "Not a competing reply.")).unwrap_err().contains("already running"));
    let_admit.send(()).unwrap();
    let next = first.join().unwrap().unwrap();
    assert_eq!(next.started.conversation_id, source);
    assert_ne!(next.mission, source);
    finished(&next.mission);
    let next_path = path_of(&t, &next.mission);
    assert!(kinds(&next_path).iter().any(|kind| kind == "run.completed"), "the receiving runtime read the actual handoff brief");
    let kept = &records(&next_path)[0]["metadata"];
    assert_eq!(kept["prompt"], "Synthetic prompt", "record the original ask, not the brief or a synthetic reply");
    assert_eq!(kept["continuesFrom"]["missionId"], source);
    assert_eq!(kept["continuesFrom"]["reason"], "route-switch");
    assert_eq!(kept["continuesFrom"]["checkpointEpoch"], 1);
    assert_eq!(records(&path_of(&t, &source)).iter().filter(|r| r["recordType"] == "mission.checkpoint").count(), 1);
}

#[test]
fn live_handoff_preflight_refuses_without_touching_its_active_writer() {
    let t = Temp::new();
    let _installed = hooks::install(t.store(), fake("success"));
    let (at_start, let_start) = pause_source();
    let source = start(&t).conversation_id;
    at_start.recv_timeout(crate::load_waits::UNDER_LOAD).unwrap();
    let mut no = request(&source);
    no.runtime = "codex".into();
    assert!(crate::engine_api::InProcess.handoff(no).unwrap_err().contains("Nothing was changed"));
    let mut no = request(&source);
    no.account = Some("no-signed-in-account".into());
    assert!(crate::engine_api::InProcess.handoff(no).unwrap_err().contains("Nothing was stopped"));
    let absent = t.0.join("not-installed-acp");
    t.store().save_json("acp-agents.json", &json!({"agents": [
        {"id": "acp_fixture", "name": "Fixture", "commandLine": absent.to_string_lossy()}
    ]})).unwrap();
    let mut no = request(&source);
    no.runtime = "acp".into();
    no.mode = "approve-each".into();
    no.model = Some("acp_fixture".into());
    assert!(crate::engine_api::InProcess.handoff(no).unwrap_err().contains(
        "The destination's configured program could not be found. Nothing was stopped"
    ));
    assert!(!with_running(|m| m[&source].load(Ordering::Acquire)), "an unavailable destination leaves the original live");
    assert_eq!(ledgers(&t).len(), 1);
    let_start.send(()).unwrap();
    finished(&source);
}

// A follow-up runs under its conversation's anchor; its own mission ID is not a second name for that anchor.
// Electron: apps/desktop/src/main/codex-mission.ts:3745–3801 (the switch names the conversation it hands over).
#[test]
fn live_handoff_refuses_a_follow_ups_mission_id_used_as_its_anchor() {
    let t = Temp::new();
    let _installed = hooks::install(t.store(), fake("success"));
    let source = start(&t).conversation_id;
    finished(&source);
    let (at_start, let_start) = pause_source();
    send(job(&t, Some(&source), "A follow-up.")).unwrap();
    at_start.recv_timeout(crate::load_waits::UNDER_LOAD).unwrap();
    let mission = with_running(|m| m.keys().find(|k| **k != source).cloned()).expect("the follow-up's own mission");
    assert_eq!(crate::engine_api::InProcess.handoff(request(&mission)).unwrap_err(), super::super::live_handoff::NOT_ACTIVE);
    assert!(!with_running(|m| m[&mission].load(Ordering::Acquire)), "a refused alias leaves the follow-up running");
    let_start.send(()).unwrap();
    finished(&source);
}

#[test]
fn live_handoff_settled_read_checks_the_terminal_missions_exact_run_and_the_checkpoint_epoch() {
    let t = Temp::new();
    let _installed = hooks::install(t.store(), fake("success"));
    let source = start(&t).conversation_id;
    finished(&source);
    let path = path_of(&t, &source);
    let read = crate::ledger::read_settled_handoff(&path, &source).unwrap();
    assert_eq!(read.checkpoints, 0);
    let original = records(&path);
    let write = |rows: &[Value]| fs::write(&path, rows.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
    let mut unfinished: Vec<Value> = original.iter().filter(|r| r["event"]["type"] != "run.completed").cloned().collect();
    assert_eq!(unfinished.len() + 1, original.len(), "the run has exactly one terminal receipt");
    // Renumbered, so the ledger stays whole and the missing receipt is the only thing wrong with it.
    for (n, row) in unfinished.iter_mut().enumerate() {
        if row.get("ledgerSequence").is_some() {
            row["ledgerSequence"] = (n as u64 + 1).into();
        }
    }
    write(&unfinished);
    assert!(crate::ledger::read_ledger(&path).unwrap().issues.is_empty(), "the unfinished ledger is otherwise whole");
    assert!(crate::ledger::read_settled_handoff(&path, &source).is_err(), "a writer with no terminal receipt has not settled");
    let mut replayed = original.clone();
    let first = replayed.iter().find(|r| r["recordType"] == "mission.event").unwrap()["event"]["sequence"].clone();
    let end = replayed.iter_mut().find(|r| r["event"]["type"] == "run.completed").unwrap();
    end["event"]["sequence"] = first;
    write(&replayed);
    assert!(crate::ledger::read_settled_handoff(&path, &source).is_err(), "a repeated sequence is not one whole run");
    write(&original);
    assert!(crate::ledger::read_settled_handoff(&path, &source).is_ok());
    let mut snapshot = records(&path);
    let end = snapshot.iter_mut().find(|r| r["event"]["type"] == "run.completed").unwrap();
    end["event"]["runId"] = json!("run_another_mission");
    fs::write(&path, snapshot.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
    assert!(crate::ledger::read_settled_handoff(&path, &source).is_err(), "a foreign terminal receipt cannot settle this writer");
}

/// Its work is in the cloud's copy of the folder: another agent would begin again here, in the folder itself.
#[test]
fn a_turn_on_a_cloud_computer_is_not_stopped_to_be_handed_over() {
    let t = Temp::new();
    let _installed = hooks::install(t.store(), fake("success"));
    let (at_start, let_start) = pause_source();
    let source = start(&t).conversation_id;
    at_start.recv_timeout(crate::load_waits::UNDER_LOAD).unwrap();
    let path = t.store().write_path(&source).unwrap();
    let whole = std::fs::read_to_string(&path).unwrap();
    let (first, rest) = whole.split_once('\n').unwrap();
    let mut first: Value = serde_json::from_str(first).unwrap();
    first["metadata"]["cloudComputer"] = json!(true);
    let marked = format!("{first}\n{rest}");
    std::fs::write(&path, marked).unwrap();
    assert_eq!(crate::engine_api::InProcess.handoff(request(&source)).unwrap_err(), super::super::live_handoff::ON_THE_CLOUD);
    first["metadata"].as_object_mut().unwrap().remove("cloudComputer");
    first["metadata"]["codexCloud"] = json!(true);
    std::fs::write(&path, format!("{first}\n{rest}")).unwrap();
    assert_eq!(crate::engine_api::InProcess.handoff(request(&source)).unwrap_err(), super::super::live_handoff::IN_CODEX_CLOUD);
    assert!(!with_running(|m| m[&source].load(Ordering::Acquire)), "it goes on");
    std::fs::write(&path, whole).unwrap();
    let_start.send(()).unwrap();
    finished(&source);
}
