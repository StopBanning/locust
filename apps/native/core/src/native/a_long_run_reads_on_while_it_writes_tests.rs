//! codex-mission.test.ts's "durable write pipelining" (0.603), over codex-mission.ts:1176-1250 (`consume`) and
//! streamed-event-batches.ts (`createStreamedEventBatcher`): one durable write at a time, and the run loop reads and
//! normalizes while it is on the disk; everything that arrived meanwhile goes in the next append; past
//! `maxWaitingEvents` (codex-mission.ts:442, `MAX_WAITING_EVENTS`) the loop waits for the disk, so the runtime's records
//! back up into its own bounded queue. Electron paces a record stream and holds its fake ledger's first append; these
//! pace a runtime's events and hold the run loop's first append, over a real ledger in a temporary data folder. Native
//! shows a run from its ledger, so "not shown" is "not in the ledger".
use super::*;
use crate::runtime::{Event, Runtime};
use std::sync::Condvar;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::time::{Duration, Instant};

/// An event the test gives, tagged with its record's number so the test can count what the run loop took.
fn given(n: u64, kind: &str) -> Event {
    let payload = match kind {
        "message.delta" => json!({"itemId": "a", "operation": "append", "text": "one", "final": true, "given": n}),
        "run.completed" => json!({"process": {"exitCode": 0}, "given": n}),
        _ => json!({"itemId": "turn", "stepKind": "turn", "given": n}),
    };
    Event { kind: kind.into(), payload, thread: None }
}

/// A runtime the test paces (codex-mission.test.ts `pacedStream`): it hands over what it is given, when it is given, and
/// counts what the run loop took.
struct Paced {
    given: Receiver<Event>,
    taken: Arc<Mutex<Vec<u64>>>,
}
impl Paced {
    fn took(&self, event: Event) -> io::Result<Option<Event>> {
        self.taken.lock().unwrap().push(event.payload["given"].as_u64().unwrap());
        Ok(Some(event))
    }
}
impl Runtime for Paced {
    fn start(&mut self, _turn: &crate::runtime::Turn) -> io::Result<()> {
        Ok(())
    }
    fn next_event(&mut self) -> io::Result<Option<Event>> {
        match self.given.recv_timeout(Duration::from_millis(5)) {
            Ok(event) => self.took(event),
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => Ok(None),
        }
    }
    fn ready_event(&mut self) -> io::Result<Option<Event>> {
        match self.given.try_recv() {
            Ok(event) => self.took(event),
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => Ok(None),
        }
    }
    fn stop(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The run loop's first append held until the test lets it land (Electron's `firstAppend` deferred).
#[derive(Default)]
struct Hold {
    released: Mutex<bool>,
    let_go: Condvar,
}
impl Hold {
    fn wait(&self) {
        let mut released = self.released.lock().unwrap();
        while !*released {
            released = self.let_go.wait(released).unwrap();
        }
    }
    fn release(&self) {
        *self.released.lock().unwrap() = true;
        self.let_go.notify_all();
    }
}

/// A run in progress: the test gives events, watches what was taken and appended, and lets the first append land.
struct Run {
    give: Sender<Event>,
    taken: Arc<Mutex<Vec<u64>>>,
    /// Each append's event types, in the order the appends began.
    appends: Arc<Mutex<Vec<Vec<String>>>>,
    /// What the ledger held as each append began: what had been written, so shown, before it.
    on_disk_at_append: Arc<Mutex<Vec<Vec<String>>>>,
    hold: Arc<Hold>,
    driving: std::thread::JoinHandle<PathBuf>,
    _temp: Temp,
}

fn kinds_on_disk(path: &Path) -> Vec<String> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|r| r["event"]["type"].as_str().map(str::to_owned))
        .collect()
}

/// Drive a paced runtime through the run loop, with at most `max_waiting` events waiting for the disk.
fn start_run(mission: &str, max_waiting: usize) -> Run {
    let temp = Temp::new();
    let store = temp.store();
    let (give, given) = mpsc::channel();
    let taken = Arc::new(Mutex::new(Vec::new()));
    let appends = Arc::new(Mutex::new(Vec::new()));
    let on_disk_at_append = Arc::new(Mutex::new(Vec::new()));
    let hold = Arc::new(Hold::default());
    let mut writer =
        LedgerWriter::create_runtime(&store, mission, "Do work.", "account-default", "codex", "codex", &[], None).unwrap();
    let path = writer.path.clone();
    let mission = mission.to_owned();
    let (seen, at_append, held, runtime_taken) = (appends.clone(), on_disk_at_append.clone(), hold.clone(), taken.clone());
    let driving = std::thread::spawn(move || {
        let mut runtime = Paced { given, taken: runtime_taken };
        let before_append = move |batch: &[Event]| {
            at_append.lock().unwrap().push(kinds_on_disk(&path));
            let mut seen = seen.lock().unwrap();
            seen.push(batch.iter().map(|e| e.kind.clone()).collect());
            let first = seen.len() == 1;
            drop(seen);
            if first {
                held.wait();
            }
        };
        let flag = Arc::new(AtomicBool::new(false));
        let mut registered = Some(Registered(Vec::new(), None, None));
        let channel = Channel::new();
        let pipe = Pipe { max_waiting, before_append: &before_append };
        drive_runtime_with(&mut runtime, &mut writer, &flag, &mut registered, &channel, &mission, &store, pipe);
        writer.path.clone()
    });
    Run { give, taken, appends, on_disk_at_append, hold, driving, _temp: temp }
}

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + crate::load_waits::UNDER_LOAD;
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

// case: reads and normalizes while an append is on the disk, and writes what arrived in one append when it lands
#[test]
fn reads_on_while_an_append_is_on_the_disk_and_writes_what_arrived_in_one_append() {
    let run = start_run("mission_pipelined", MAX_WAITING_EVENTS);
    run.give.send(given(1, "run.started")).unwrap();
    until("the first append", || run.appends.lock().unwrap().len() == 1);
    assert_eq!(run.appends.lock().unwrap()[0], ["run.started"]);
    // Three more records while the first append is still on the disk.
    run.give.send(given(2, "step.started")).unwrap();
    run.give.send(given(3, "message.delta")).unwrap();
    run.give.send(given(4, "step.completed")).unwrap();
    until("the three records to be taken", || *run.taken.lock().unwrap() == [1, 2, 3, 4]);
    // Taken, not yet written or shown: the disk still holds the first append.
    assert_eq!(run.appends.lock().unwrap().len(), 1);
    run.hold.release();
    until("the second append", || run.appends.lock().unwrap().len() == 2);
    // One append for everything that arrived meanwhile, in order.
    assert_eq!(run.appends.lock().unwrap()[1], ["step.started", "message.delta", "step.completed"]);
    // Persist-before-emit, per batch: when the second append began, only the first batch was on disk.
    assert_eq!(run.on_disk_at_append.lock().unwrap()[1], ["run.started"]);
    run.give.send(given(5, "run.completed")).unwrap();
    let path = run.driving.join().unwrap();
    assert_eq!(run.appends.lock().unwrap()[2], ["run.completed"]);
    assert_eq!(kinds_on_disk(&path), ["run.started", "step.started", "message.delta", "step.completed", "run.completed"]);
}

// case: stops reading at the bound and lets a flood back up into the runner, as it always did
#[test]
fn stops_reading_at_the_bound_until_the_append_on_the_disk_lands() {
    let run = start_run("mission_bounded", 2);
    run.give.send(given(1, "run.started")).unwrap();
    until("the first append", || run.appends.lock().unwrap().len() == 1);
    // Two events waiting is the bound: the third record is not taken while the disk holds the first append.
    run.give.send(given(2, "step.started")).unwrap();
    run.give.send(given(3, "message.delta")).unwrap();
    run.give.send(given(4, "step.completed")).unwrap();
    until("two records to be taken", || *run.taken.lock().unwrap() == [1, 2, 3]);
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(*run.taken.lock().unwrap(), [1, 2, 3]);
    run.hold.release();
    until("the fourth record to be taken", || *run.taken.lock().unwrap() == [1, 2, 3, 4]);
    until("the second append", || run.appends.lock().unwrap().len() >= 2);
    assert_eq!(run.appends.lock().unwrap()[1], ["step.started", "message.delta"]);
    run.give.send(given(5, "run.completed")).unwrap();
    let path = run.driving.join().unwrap();
    let written = kinds_on_disk(&path);
    assert!(written.iter().any(|k| k == "step.completed") && written.last().map(String::as_str) == Some("run.completed"), "{written:?}");
}

/// A Codex app server that answers the start and then floods: `count` commands, each said as it completes, as fast as
/// it can write them, then the turn's end.
const FLOOD: &str = r#"
import json, sys
count = int(sys.argv[1])
def out(text):
    sys.stdout.write(text)
    sys.stdout.flush()
for line in sys.stdin:
    msg = json.loads(line)
    method = msg.get('method')
    if method is None or 'id' not in msg:
        continue
    reply = {'jsonrpc': '2.0', 'id': msg['id']}
    if method == 'initialize':
        reply['result'] = {'userAgent': 'codex'}
    elif method in ('thread/start', 'thread/resume', 'thread/fork'):
        reply['result'] = {'thread': {'id': 'thread_flood'}}
    elif method == 'config/read':
        reply['result'] = {'config': {}}
    elif method == 'turn/start':
        reply['result'] = {'turn': {'id': 'turn_flood'}}
        out(json.dumps(reply) + '\n')
        out(json.dumps({'method': 'turn/started', 'params': {'threadId': 'thread_flood', 'turn': {'id': 'turn_flood'}}}) + '\n')
        line = '{"method":"item/completed","params":{"threadId":"thread_flood","item":{"id":"c%d","type":"commandExecution","command":"echo %d","aggregatedOutput":"%d","exitCode":0,"status":"completed"}}}\n'
        sys.stdout.write(''.join(line % (i, i, i) for i in range(count)))
        out(json.dumps({'method': 'turn/completed', 'params': {'threadId': 'thread_flood', 'turn': {'id': 'turn_flood', 'status': 'completed'}}}) + '\n')
        continue
    else:
        reply['result'] = {}
    out(json.dumps(reply) + '\n')
"#;

// Beyond Electron's two cases, Colin's ask in round 38: a run that floods far past Codex's queue of 4,096 records
// (runtime/codex.rs MAX_QUEUED_RECORDS) finishes, with every record written in order and no overflow failure, because
// the loop reads on while the disk writes and takes what waits in batches instead of one append a record.
#[test]
fn a_codex_run_that_floods_far_past_its_queue_is_written_whole_and_in_order() {
    let count = 6 * crate::runtime::codex::MAX_QUEUED_RECORDS;
    let temp = Temp::new();
    let store = temp.store();
    fs::write(temp.0.join("flood.py"), FLOOD).unwrap();
    let mission = "mission_flood";
    let mut writer =
        LedgerWriter::create_runtime(&store, mission, "Run every command.", "account-default", "codex", "codex", &[], None).unwrap();
    let mut command = Command::new("python3");
    command.arg(temp.0.join("flood.py")).arg(count.to_string()).current_dir(temp.0.join("work"));
    let mut runtime = crate::runtime::codex::Codex::spawn(&mut command).unwrap();
    let turn = crate::runtime::Turn {
        prompt: "Run every command.".into(),
        folder: temp.0.join("work"),
        model: None,
        effort: None,
        resume: None,
        mode: Mode::Ask,
        approvals: None,
        mission_id: mission.into(),
        run_id: writer.run.clone(),
    };
    runtime.start(&turn).unwrap();
    let flag = Arc::new(AtomicBool::new(false));
    let mut registered = Some(Registered(Vec::new(), None, None));
    let channel = Channel::new();
    drive_runtime(&mut runtime, &mut writer, &flag, &mut registered, &channel, mission, &store);
    let path = writer.path.clone();
    drop(writer);
    let text = fs::read_to_string(&path).unwrap();
    assert!(!text.contains("faster than Locust could record it"), "the run was stopped for its pace");
    let events: Vec<Value> = text.lines().map(|l| serde_json::from_str::<Value>(l).unwrap()).filter(|r| r["recordType"] == "mission.event").collect();
    assert_eq!(events.last().and_then(|r| r["event"]["type"].as_str()), Some("run.completed"));
    let mut commands: Vec<String> = Vec::new();
    for record in &events {
        if let Some(id) = record["event"]["payload"]["itemId"].as_str().filter(|id| id.starts_with('c'))
            && commands.last().map(String::as_str) != Some(id)
        {
            commands.push(id.to_owned());
        }
    }
    assert_eq!(commands.len(), count, "every command written");
    assert!(commands.iter().enumerate().all(|(i, id)| *id == format!("c{i}")), "in order");
    let numbers: Vec<u64> = events.iter().map(|r| r["event"]["sequence"].as_u64().unwrap()).collect();
    assert_eq!(numbers, (1..=numbers.len() as u64).collect::<Vec<_>>());
}

/// A window told of a refusal reads the turn's record to see it, so the record is on disk first, even while an append is
/// slow. The announcement is watched for from inside the refusal's own append, before it is written.
#[test]
fn a_provider_refusal_is_on_disk_before_a_scout_window_hears_of_it() {
    use std::io::BufRead;
    let temp = Temp::new();
    let store = temp.store();
    let mission = "mission_refused_look";
    let mut wire = crate::engine_process::scout_notice_stream_for_test(store.root(), true);
    let mut line = String::new();
    while !line.contains("\"ready\"") {
        line.clear();
        assert!(wire.read_line(&mut line).unwrap() > 0);
    }
    wire.get_ref().set_read_timeout(Some(Duration::from_millis(300))).unwrap();
    let wire = Mutex::new(wire);
    let early = Mutex::new(None);
    let mut writer =
        LedgerWriter::create_runtime(&store, mission, "Look.", "account-default", "opencode", "opencode", &[], None).unwrap();
    let path = writer.path.clone();
    let (give, given_events) = mpsc::channel();
    let refusal = json!({"code": "opencode.runtime_error", "detail": "The provider is out of room.", "given": 1});
    give.send(Event { kind: "adapter.diagnostic".into(), payload: refusal, thread: None }).unwrap();
    give.send(given(2, "run.completed")).unwrap();
    let before_append = |batch: &[Event]| {
        if batch.iter().any(|e| e.kind == "adapter.diagnostic") {
            let mut heard = String::new();
            let _ = wire.lock().unwrap().read_line(&mut heard);
            *early.lock().unwrap() = Some(heard);
        }
    };
    let mut runtime = Paced { given: given_events, taken: Arc::default() };
    let flag = Arc::new(AtomicBool::new(false));
    let mut registered = Some(Registered(Vec::new(), None, None));
    let pipe = Pipe { max_waiting: MAX_WAITING_EVENTS, before_append: &before_append };
    drive_runtime_with(&mut runtime, &mut writer, &flag, &mut registered, &Channel::new(), mission, &store, pipe);
    assert_eq!(early.lock().unwrap().as_deref(), Some(""), "nothing is announced while the refusal is still unwritten");
    let mut heard = String::new();
    wire.lock().unwrap().read_line(&mut heard).unwrap();
    assert!(heard.contains(mission) && heard.contains("The provider is out of room."), "{heard}");
    assert!(kinds_on_disk(&path).contains(&"adapter.diagnostic".to_owned()));
    crate::engine_process::close_notice_streams_for_test(store.root());
}
