//! codex-mission.test.ts cases on a message sent into a running turn (lines 976-1009, 2545-2556, 3801-3856, at the
//! tree's apps/desktop), through the engine: a real start, a fake runtime, and the engine's own steer and send.
use super::*;
use crate::engine_api::EngineApi;

/// A Codex app-server for one turn that runs until it is interrupted: it answers turn/start with the turn's id, says
/// "1. ", writes each turn/steer it is sent to `steers`, and answers it with the same turn.
fn steerable_codex(t: &Temp) -> (Option<(PathBuf, Vec<String>)>, PathBuf) {
    let steers = t.0.join("steers.jsonl");
    let script = t.0.join("steerable-codex.py");
    fs::write(&script, format!(r#"import json, sys
STEERS = {steers:?}
def send(value):
    print(json.dumps(dict(jsonrpc='2.0', **value)), flush=True)
def notify(method, **params):
    send(dict(method=method, params=dict(threadId='thread-live', **params)))
for line in sys.stdin:
    msg = json.loads(line)
    method = msg.get('method')
    if 'id' not in msg or method is None:
        continue
    if method == 'thread/start':
        send(dict(id=msg['id'], result={{'thread': {{'id': 'thread-live'}}}}))
    elif method == 'config/read':
        send(dict(id=msg['id'], result={{'config': {{}}}}))
    elif method == 'turn/start':
        send(dict(id=msg['id'], result={{'turn': {{'id': 'turn-1'}}}}))
        notify('item/agentMessage/delta', itemId='m1', delta='1. ')
    elif method == 'turn/steer':
        with open(STEERS, 'a') as f:
            f.write(json.dumps(msg['params']) + '\n')
        send(dict(id=msg['id'], result={{'turnId': 'turn-1'}}))
    elif method == 'turn/interrupt':
        send(dict(id=msg['id'], result={{}}))
        notify('turn/completed', turn={{'id': 'turn-1', 'status': 'interrupted'}})
    else:
        send(dict(id=msg['id'], result={{}}))
"#)).unwrap();
    (Some((PathBuf::from("python3"), vec![script.to_string_lossy().into_owned()])), steers)
}

// codex-mission.test.ts:3802-3856; codex-mission.ts steer (mid-turn.ts steerMessage): the message goes into the running
// turn as turn/steer on its thread with that turn's id, the run is not stopped, and a run nobody has is told nothing.
// case: sends the message into the running turn, and the run keeps going
#[test]
fn a_message_for_a_running_codex_turn_goes_into_it_and_the_run_keeps_going() {
    let t = Temp::new();
    let (command, steers) = steerable_codex(&t);
    let _installed = hooks::install(t.store(), command);
    let mut counting = job(&t, None, "Count to 200.");
    counting.teammate.runs_in = "accept-edits".into();
    let id = send(counting).unwrap().conversation_id;
    let path = path_of(&t, &id);
    wait("the turn's first words", || kinds(&path).iter().any(|k| k == "message.delta"));
    let given = crate::engine_api::InProcess.steer_message(&id, "Stop editing app.ts.", "Colin", "message_1");
    assert_eq!(given, crate::mid_turn::Given::Steered);
    let sent: Vec<Value> = fs::read_to_string(&steers).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(sent, vec![json!({"threadId": "thread-live", "expectedTurnId": "turn-1", "input": [{"type": "text", "text": "Stop editing app.ts."}]})]);
    // Not stopped: still live, nothing cancelled.
    assert!(owns(&id), "the run is still live");
    assert!(!with_running(|m| m[&id].load(Ordering::Acquire)), "the run was not told to stop");
    assert!(!kinds(&path).iter().any(|k| k == "run.cancelled" || k == "run.failed"), "{:?}", kinds(&path));
    assert_eq!(
        crate::engine_api::InProcess.steer_message("mission_nobody", "anyone?", "Colin", "message_2"),
        crate::mid_turn::Given::Refused
    );
    stop(&id).unwrap();
    finished(&id);
}

// codex-mission.test.ts:2545-2556; codex-mission.ts:1876-1920 ("only a reply to a turn still running waits"). The
// refusal is said in native's words, "A turn is already running in this conversation." (native.rs, send_inner): the
// window queues a message on it (src/ui/composer_wiring.rs, `error.contains("already running")`), as Electron's
// window queues on RUN_ALREADY_ACTIVE, so neither app shows the person those words.
// case: starts a second conversation with the same teammate, and holds a reply to a turn still running (0.551)
#[test]
fn a_teammate_starts_a_second_conversation_while_a_reply_to_its_running_turn_is_held() {
    let t = Temp::new();
    // Each run lasts until it is stopped.
    let _installed = hooks::install(t.store(), fake("interrupt"));
    let first = send(job(&t, None, "Synthetic prompt")).unwrap().conversation_id;
    let second = send(job(&t, None, "Synthetic prompt")).expect("a second conversation with the same teammate starts");
    assert_ne!(second.conversation_id, first);
    assert!(owns(&first) && owns(&second.conversation_id), "both run side by side");
    assert_eq!(send(job(&t, Some(&first), "Synthetic follow-up")).unwrap_err(), "A turn is already running in this conversation.");
    assert_eq!(ledgers(&t).len(), 2, "the held reply started nothing");
    stop(&first).unwrap();
    stop(&second.conversation_id).unwrap();
    finished(&first);
    finished(&second.conversation_id);
}

// codex-mission.test.ts:976-1009; codex-mission.ts:1902-1910 (0.813): Locust's fix of a turn goes only from the
// conversation's newest turn; once the person's own reply continues it, the fix is refused, and that reply went
// through. Native refuses it as a turn already running there; edit_check's start maps that to busy and notes Electron's
// "You were already talking to …, so Locust did not send the failing check back." (native.rs run_check_fix).
// case: refuses Locust's fix of a turn once another turn continues it, and lets a person's own reply through
#[test]
fn locusts_fix_of_a_turn_is_refused_once_the_persons_reply_continues_it() {
    let t = Temp::new();
    synthetic_electron_codex_ledger(&t, "mission_earlier", "thread_fake");
    let _installed = hooks::install(t.store(), fake("resume-interrupt"));
    send(job(&t, Some("mission_earlier"), "Synthetic follow-up")).expect("the person's own reply goes through");
    let reply = wait_for_child(&t);
    wait("the reply to start", || started(&reply));
    let fix = Origin {
        started_by: Some(json!({"kind": "check-fix", "fix": 1, "of": 2, "command": "npm test"})),
        ..Origin::default()
    };
    let refused = send_from(job(&t, Some("mission_earlier"), "Synthetic follow-up"), fix).unwrap_err();
    assert!(refused.contains("already running"), "{refused}");
    assert_eq!(ledgers(&t).len(), 1, "the fix started nothing");
    stop("mission_earlier").unwrap();
    finished("mission_earlier");
}
