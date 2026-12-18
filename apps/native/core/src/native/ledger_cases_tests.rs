//! codex-mission.test.ts cases on the ledger under a run (lines 221-245, 3873-3894, 4261-4325, at the tree's
//! apps/desktop), through the engine: a real start, a fake runtime, and the run's own ledger read back from disk.
use super::*;

/// A Codex app-server that says "About to ask." and, straight after it with no pause, asks to run `pnpm build`; the
/// turn ends once the card is answered.
fn asking_codex(t: &Temp) -> Option<(PathBuf, Vec<String>)> {
    let script = t.0.join("asking-codex.py");
    fs::write(&script, r#"import json, sys
def send(value):
    print(json.dumps(dict(jsonrpc='2.0', **value)), flush=True)
def notify(method, **params):
    send(dict(method=method, params=dict(threadId='thread-live', **params)))
for line in sys.stdin:
    msg = json.loads(line)
    method = msg.get('method')
    if method is None:
        if msg.get('id') == 'ask-1':
            notify('turn/completed', turn={'id': 'turn-1', 'status': 'completed'})
        continue
    if 'id' not in msg:
        continue
    if method == 'thread/start':
        send(dict(id=msg['id'], result={'thread': {'id': 'thread-live'}}))
    elif method == 'turn/start':
        send(dict(id=msg['id'], result={'turn': {'id': 'turn-1'}}))
        notify('turn/started', turn={'id': 'turn-1'})
        notify('item/agentMessage/delta', itemId='answer', delta='About to ask.')
        send(dict(id='ask-1', method='item/commandExecution/requestApproval',
                  params={'threadId': 'thread-live', 'turnId': 'turn-1', 'itemId': 'cmd-1', 'command': 'pnpm build', 'cwd': '/tmp'}))
    elif method == 'turn/interrupt':
        send(dict(id=msg['id'], result={}))
        notify('turn/completed', turn={'id': 'turn-1', 'status': 'interrupted'})
    else:
        send(dict(id=msg['id'], result={}))
"#).unwrap();
    Some((PathBuf::from("python3"), vec![script.to_string_lossy().into_owned()]))
}

fn said(path: &Path) -> String {
    records(path)
        .iter()
        .filter(|r| r["event"]["type"] == "message.delta")
        .filter_map(|r| r["event"]["payload"]["text"].as_str().map(str::to_owned))
        .collect()
}

// codex-mission.test.ts:3873-3894 over codex-mission.ts:2312-2315 and 3273-3276 (flushBeforeApproval): what the agent
// said before asking is on disk when its card is shown, not held for the 50 ms text window, which a card that waits
// for a person would hold until the answer.
// case: shows pending text durably before an approval card without waiting for the text deadline
#[test]
fn what_the_agent_said_before_asking_is_on_disk_when_its_card_shows() {
    let t = Temp::new();
    let _installed = hooks::install(t.store(), asking_codex(&t));
    let mut asking = job(&t, None, "Ask before running a command.");
    asking.teammate.runs_in = "approve-each".into();
    let started = send(asking).unwrap();
    let id = started.conversation_id.clone();
    let mut card = None;
    wait("the run to ask", || {
        card = waiting_approvals_for(&id).into_iter().next();
        card.is_some()
    });
    let card = card.unwrap();
    // Read the moment the card is there: the window shows only what the ledger holds.
    let on_disk = said(&path_of(&t, &id));
    decide_approval(&card.approval_id, Decision::Deny, None).unwrap();
    finished(&id);
    assert_eq!(on_disk, "About to ask.");
    assert_eq!(card.detail, "pnpm build");
}

/// A Cursor run's events as its reader gives them, one a call, then nothing.
struct Scripted(std::collections::VecDeque<crate::runtime::Event>);
impl crate::runtime::Runtime for Scripted {
    fn start(&mut self, _turn: &crate::runtime::Turn) -> io::Result<()> {
        Ok(())
    }
    fn next_event(&mut self) -> io::Result<Option<crate::runtime::Event>> {
        Ok(self.0.pop_front())
    }
    fn stop(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn event(kind: &str, payload: Value) -> crate::runtime::Event {
    crate::runtime::Event { kind: kind.into(), payload, thread: Some("session-1".into()) }
}

// codex-mission.test.ts:221-224: 0.87 wrote the denied-read notice into the ledger out of the run's numbering, and
// every later run in such a folder then failed to read its own record. Native shows a run only from its ledger
// (the window has no other feed of the run's events), so the notice is written there, as the run's next event and
// numbered by its writer (native.rs run_turn's Cursor branch, ExplainsDeniedReads); what the case guards is held: the
// record reads whole, in order, once, and the run's later events follow it.
// case: never writes it to the ledger, which once broke every run in such a folder
#[test]
fn a_denied_read_notice_never_breaks_the_record_of_the_run_it_explains() {
    let t = Temp::new();
    let folder = t.0.join("work/scratch");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join(".cursorignore"), "scratch/\n").unwrap();
    let denied = |item: &str| event("tool.failed", json!({"itemId": item, "evidence": {"runtimeEventType": "tool_call", "raw": {"errorMessage": "Permission denied"}}}));
    let mut inner = Scripted(
        vec![
            event("run.started", json!({"runtimeThreadId": "session-1"})),
            denied("read-1"),
            denied("read-2"),
            event("message.delta", json!({"itemId": "answer", "operation": "replace", "text": "Done.", "final": true})),
            event("run.completed", json!({"process": {"exitCode": 0}})),
        ]
        .into(),
    );
    let mut explained = crate::cursor_ignore::ExplainsDeniedReads::new(&mut inner, &folder, None);
    let store = t.store();
    let mut writer = LedgerWriter::create_runtime(&store, "mission_cursor", "Read the scratch folder.", "account-default", "cursor", "cursor", &[], None).unwrap();
    let flag = Arc::new(AtomicBool::new(false));
    let mut registered = Some(Registered(Vec::new(), None, None));
    let channel = Channel::new();
    drive_runtime(&mut explained, &mut writer, &flag, &mut registered, &channel, "mission_cursor", &store);
    let path = writer.path.clone();
    drop(writer);
    let read = crate::ledger::read_ledger(&path).unwrap();
    assert!(!read.unreadable && read.issues.is_empty(), "{:?}", read.issues);
    let events: Vec<Value> = records(&path).into_iter().filter(|r| r["recordType"] == "mission.event").collect();
    let notices: Vec<&Value> = events.iter().filter(|r| r["event"]["payload"]["code"] == "host.cursorignore.runtime_error").collect();
    assert_eq!(notices.len(), 1);
    let numbers: Vec<u64> = events.iter().map(|r| r["event"]["sequence"].as_u64().unwrap()).collect();
    assert_eq!(numbers, (1..=numbers.len() as u64).collect::<Vec<_>>());
    let kinds: Vec<&str> = events.iter().map(|r| r["event"]["type"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["run.started", "tool.failed", "adapter.diagnostic", "tool.failed", "message.delta", "run.completed"]);
}
