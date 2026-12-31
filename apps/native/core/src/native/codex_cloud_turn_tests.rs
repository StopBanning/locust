//! A script stands in for Codex; nothing here reaches a cloud.
use super::*;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;

const THREAD: &str = "6b000000-0000-83e9-b000-000000000001";

struct Rig { root: PathBuf, _guard: hooks::Guard }
impl Drop for Rig {
    fn drop(&mut self) {
        STAND_IN.with(|held| held.borrow_mut().take());
        let _ = fs::remove_dir_all(&self.root);
    }
}
impl Rig {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("codex-cloud-{}", crate::invariants::unique_nanos()));
        fs::create_dir_all(root.join("electron")).unwrap();
        fs::create_dir_all(root.join("work")).unwrap();
        let git = |args: &[&str]| assert!(std::process::Command::new("git").args(args).current_dir(root.join("work")).output().unwrap().status.success());
        git(&["init", "-q"]);
        git(&["remote", "add", "origin", "https://github.com/example/demo.git"]);
        let store = Store::new(root.join("native"), root.join("electron")).unwrap();
        Self { _guard: hooks::install(store, None), root }
    }
    fn store(&self) -> Store { Store::new(self.root.join("native"), self.root.join("electron")).unwrap() }
    /// Codex as a script that keeps the words it was started with, and what its view would show.
    fn codex(&self, body: &str, drawn: &str) {
        let program = self.root.join("codex");
        fs::write(&program, format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n{body}\n", self.root.join("args").display())).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let drawn = drawn.to_owned();
        STAND_IN.with(|held| *held.borrow_mut() = Some((program, Arc::new(move |_| Some(drawn.clone())))));
    }
    fn args(&self) -> String { fs::read_to_string(self.root.join("args")).unwrap() }
    fn job(&self, conversation: Option<&str>, prompt: &str) -> Send {
        let mut teammate = nobody(Some("codex".into()), Some("synthetic-model".into()));
        teammate.folder = Some(self.root.join("work").to_string_lossy().into_owned());
        Send { teammate, conversation: conversation.map(str::to_owned), prompt: prompt.into(), model: Some("synthetic-model".into()), effort: None }
    }
    fn events(&self, id: &str) -> Vec<Value> { turn_records(id).unwrap().events }
}

fn asked() -> Origin { Origin { codex_cloud: true, ..Origin::default() } }

fn over(id: &str) {
    let end = std::time::Instant::now() + crate::load_waits::UNDER_LOAD;
    while owns(id) {
        assert!(std::time::Instant::now() < end, "the turn did not end");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn said_words(events: &[Value]) -> Vec<String> {
    events.iter().filter(|e| e["type"] == "message.delta").map(|e| e["payload"]["text"].as_str().unwrap().to_owned()).collect()
}

fn line(kind: &str, words: &str) -> String {
    let event = match kind {
        "thread" => json!({"type": "thread.started", "thread_id": THREAD}),
        "say" => json!({"type": "item.completed", "item": {"id": "item_0", "type": "agent_message", "text": words}}),
        "fail" => json!({"type": "turn.failed", "error": {"message": words}}),
        other => json!({"type": other}),
    };
    format!("printf '%s\\n' '{event}'\n")
}

#[test]
fn a_cloud_task_is_a_conversation_and_a_follow_up_stays_in_the_cloud() {
    let rig = Rig::new();
    rig.codex(&[line("thread", ""), line("turn.started", ""), line("say", "First words"), line("say", "Last words"), line("turn.completed", "")].concat(), "");
    let started = send_from(rig.job(None, "Look at it"), asked()).unwrap();
    let id = started.turn.clone().unwrap();
    over(&id);
    let turn = turn_records(&id).unwrap();
    assert!(marked(&turn.metadata));
    // It was sent in Ask, which nothing told Codex Cloud: no record calls it read-only.
    assert_eq!((&turn.metadata["mode"], &turn.metadata["sandbox"]), (&json!("ask"), &json!("workspace-write")));
    assert_eq!(said_words(&turn.events), ["First words", "Last words"]);
    assert_eq!(turn.events.iter().filter(|e| e["type"] == "run.completed").count(), 1);
    assert_eq!(CloudTaskService::rows_of(&rig.store()).row(THREAD).unwrap().status.state, CloudState::Ready, "the Cloud tasks panel lists it");
    assert!(followed(&rig.store()).unwrap().is_empty());
    assert!(rig.args().starts_with("exec\n--cloud\n--json\n"), "{}", rig.args());

    // An ordinary message, from anywhere: it asks for no cloud, and never runs here.
    let next = send_from(rig.job(Some(&started.conversation_id), "And then?"), Origin::default()).unwrap();
    assert_eq!(next.conversation_id, started.conversation_id);
    let started_in = started.conversation_id;
    over(next.turn.as_deref().unwrap());
    assert!(rig.args().starts_with("exec\nresume\n--cloud\n") && rig.args().contains(&format!("--\n{THREAD}\nAnd then?")), "{}", rig.args());
    let turn = turn_records(next.turn.as_deref().unwrap()).unwrap();
    assert!(marked(&turn.metadata));
    assert_eq!(turn.metadata["continuesFrom"]["missionId"], json!(id));
    let started = turn.events.iter().filter(|e| e["type"] == "run.started").collect::<Vec<_>>();
    assert_eq!(started.len(), 1, "a follow-up says that it started, once");
    assert_eq!(started[0]["payload"]["runtimeThreadId"], THREAD);

    // What was sent after an older message is not put after a newer one.
    fs::remove_file(rig.root.join("args")).unwrap();
    let store = rig.store();
    let mode = Mode::Ask;
    let late = super::send(rig.job(Some(started_in.as_str()), "Too late"), asked(), store, mode, crate::start_timing::Clock::default(), None, Some(&id));
    assert_eq!(late.err().as_deref(), Some(MOVED_ON));
    assert!(!rig.root.join("args").exists());
}

/// Codex refused a follow-up: its words end the turn at once. Read as a line that dropped, it was waited for for ever.
#[test]
fn a_follow_up_codex_refuses_ends_with_its_words() {
    let rig = Rig::new();
    let first = || {
        rig.codex(&[line("thread", ""), line("turn.started", ""), line("say", "First words"), line("turn.completed", "")].concat(), "");
        let started = send_from(rig.job(None, "Look at it"), asked()).unwrap();
        over(started.turn.as_deref().unwrap());
        started.conversation_id
    };
    for (said, why) in [("Cloud resume uses the thread's saved environment and model", "Cloud resume uses the thread's saved environment and model"),
        ("thread/resume failed: no such thread", "no such thread"), ("turn/start failed: too large", "too large")] {
        let chat = first();
        rig.codex(&format!("echo \"Error: {said}\" >&2\nexit 1\n"), "");
        let id = send_from(rig.job(Some(&chat), "And then?"), Origin::default()).unwrap().turn.unwrap();
        over(&id);
        let events = rig.events(&id);
        assert!(events.iter().any(|e| e["type"] == "run.failed" && e["payload"]["message"] == why), "{said}: {events:?}");
        assert!(!events.iter().any(|e| e["payload"]["code"] == "codex.cloud_line_dropped"), "{said}: {events:?}");
    }
    // One whose outcome Codex itself does not know may have arrived: it is read back, never called refused.
    for said in ["app-server stream disconnected: gone", "thread/resume failed: mutation outcome unknown; do not automatically retry"] {
        let chat = first();
        rig.codex(&format!("echo 'Error: {said}' >&2\nexit 1\n"),
            "\r\n› Look at it\r\n\r\n• First words\r\n\r\n  Worked for 1m 2s\r\n\r\n› And then?\r\n\r\n• Later words\r\n\r\n  Worked for 4s\r\n");
        let id = send_from(rig.job(Some(&chat), "And then?"), Origin::default()).unwrap().turn.unwrap();
        over(&id);
        let events = rig.events(&id);
        assert!(events.iter().any(|e| e["type"] == "run.completed"), "{said}: {events:?}");
        assert_eq!(said_words(&events), ["Later words"], "{said}");
    }
}

/// A chat in the cloud keeps its model: another one picked since is neither sent nor written down as what answered.
#[test]
fn a_follow_up_keeps_the_model_the_chat_began_with() {
    let rig = Rig::new();
    rig.codex(&[line("thread", ""), line("turn.started", ""), line("say", "Words"), line("turn.completed", "")].concat(), "");
    let mut job = rig.job(None, "Look at it");
    job.effort = Some("high".into());
    let started = send_from(job, asked()).unwrap();
    over(started.turn.as_deref().unwrap());
    assert!(rig.args().contains("--model\nsynthetic-model\n--effort\nhigh\n"), "{}", rig.args());
    let mut job = rig.job(Some(&started.conversation_id), "And then?");
    (job.model, job.effort) = (Some("another-model".into()), Some("low".into()));
    let next = send_from(job, Origin::default()).unwrap().turn.unwrap();
    over(&next);
    assert_eq!(rig.args(), format!("exec\nresume\n--cloud\n--json\n--\n{THREAD}\nAnd then?\n"));
    let turn = turn_records(&next).unwrap();
    assert_eq!((&turn.metadata["model"], &turn.metadata["effort"]), (&json!("synthetic-model"), &json!("high")));
}

/// Codex ended without naming a task: it may have begun, and that is what is said, never that it is done.
#[test]
fn a_start_codex_says_nothing_about_is_uncertain() {
    let rig = Rig::new();
    for body in ["exit 0\n", "echo 'Error: app-server stream disconnected: gone' >&2\nexit 1\n"] {
        rig.codex(body, "");
        let id = send_from(rig.job(None, "Look at it"), asked()).unwrap().turn.unwrap();
        over(&id);
        let events = rig.events(&id);
        assert!(events.iter().any(|e| e["type"] == "run.failed" && e["payload"]["message"] == codex_cloud::START_UNCERTAIN), "{body}: {events:?}");
        assert!(!events.iter().any(|e| e["type"] == "run.completed"), "{body}");
    }
}

#[test]
fn when_the_line_drops_the_rest_is_read_back() {
    let rig = Rig::new();
    rig.codex(&[line("thread", ""), line("turn.started", ""), line("say", "First words"),
        "echo 'Error: app-server stream disconnected: Cloud stream ended. Reopen the conversation to reconnect.' >&2\nexit 1\n".into()].concat(),
        "\r\n› Look at it\r\n\r\n• First words\r\n\r\n• Last words\r\n\r\n  Worked for 1m 2s\r\n");
    let id = send_from(rig.job(None, "Look at it"), asked()).unwrap().turn.unwrap();
    over(&id);
    let events = rig.events(&id);
    assert_eq!(said_words(&events), ["First words", "Last words"]);
    assert_eq!(events.iter().filter(|e| e["payload"]["message"] == codex_cloud::LINE_DROPPED).count(), 1);
    assert!(events.iter().any(|e| e["type"] == "run.completed") && !events.iter().any(|e| e["type"] == "run.failed"));
}

#[test]
fn codexs_own_reason_for_a_failure_is_said() {
    let rig = Rig::new();
    rig.codex(&[line("thread", ""), line("turn.started", ""), line("fail", "You have hit your usage limit. Try again at 8:36 AM.")].concat(), "");
    let id = send_from(rig.job(None, "Look at it"), asked()).unwrap().turn.unwrap();
    over(&id);
    let events = rig.events(&id);
    let failed = events.iter().find(|e| e["type"] == "run.failed").unwrap();
    assert_eq!(failed["payload"]["message"], "You have hit your usage limit. Try again at 8:36 AM.");
    assert!(events.iter().any(|e| e["type"] == "route.limit_detected"));

    rig.codex("echo 'Error: remote thread already has an active turn' >&2\nexit 1\n", "");
    let id = send_from(rig.job(None, "Look at it"), asked()).unwrap().turn.unwrap();
    over(&id);
    assert!(rig.events(&id).iter().any(|e| e["type"] == "run.failed" && e["payload"]["message"] == codex_cloud::BUSY));
}

/// A turn as Locust leaves it when it closes: no ending.
fn left(rig: &Rig, id: &str, thread: Option<&str>) {
    let store = rig.store();
    let mut w = LedgerWriter::create_runtime_with(&store, id, "Look at it", "synthetic-model", "codex", "codex", &[], None,
        &json!({"cwd": rig.root.join("work"), "codexCloud": true, "mode": "ask", "sandbox": "read-only"})).unwrap();
    if let Some(thread) = thread {
        w.append("run.started", json!({"runtimeThreadId": thread, "evidence": {"redacted": true}}), Some(thread)).unwrap();
        w.append("message.delta", json!({"itemId": "cloud_0", "operation": "replace", "text": "First words", "final": true, "evidence": {"redacted": true}}), Some(thread)).unwrap();
    }
    drop(w);
    change_followed(&store, |held| held.push(id.to_owned())).unwrap();
}

#[test]
fn after_a_restart_the_conversation_fills_in_what_was_said_meanwhile() {
    let rig = Rig::new();
    rig.codex("exit 9", "\r\n› Look at it\r\n\r\n• First words\r\n\r\n• Last words\r\n\r\n  Worked for 1m 2s\r\n");
    left(&rig, "mission_left", Some(THREAD));
    rejoin_all(&rig.store());
    over("mission_left");
    let events = rig.events("mission_left");
    assert_eq!(said_words(&events), ["First words", "Last words"]);
    assert_eq!(events.iter().map(|e| e["sequence"].as_u64().unwrap()).collect::<Vec<_>>(), (1..=events.len() as u64).collect::<Vec<_>>());
    assert!(!rig.root.join("args").exists(), "the task is never started again");
    assert!(followed(&rig.store()).unwrap().is_empty());
    rejoin_all(&rig.store());
    assert_eq!(rig.events("mission_left").len(), events.len());
    assert!(LedgerWriter::reopen(&rig.store(), "mission_left").is_err(), "a turn that ended is not written on");
}

#[test]
fn a_task_codex_never_named_is_said_to_be_uncertain_after_a_restart() {
    let rig = Rig::new();
    rig.codex("exit 9", "");
    left(&rig, "mission_unnamed", None);
    rejoin_all(&rig.store());
    assert!(rig.events("mission_unnamed").iter().any(|e| e["type"] == "run.failed"
        && e["payload"]["message"].as_str().unwrap().contains(codex_cloud::START_UNCERTAIN)));
    assert!(followed(&rig.store()).unwrap().is_empty() && !rig.root.join("args").exists());
}

#[test]
fn what_a_cloud_task_cannot_take_is_refused_before_anything_starts() {
    let rig = Rig::new();
    rig.codex("exit 9", "");
    let refused = |job: Send, origin: Origin| send_from(job, origin).err().expect("refused");
    let files = Origin { picked_files: vec!["/tmp/notes.txt".into()], ..asked() };
    assert_eq!(refused(rig.job(None, "Look at it"), files), NO_FILES);
    let mut other = rig.job(None, "Look at it");
    other.teammate.runtime = Some("opencode".into());
    assert_eq!(refused(other, asked()), NOT_CODEX);
    let w = LedgerWriter::create_runtime(&rig.store(), "mission_here", "Local", "synthetic-model", "codex", "codex", &[], None).unwrap();
    drop(w);
    let mut w = LedgerWriter::reopen(&rig.store(), "mission_here").unwrap();
    w.append("run.completed", json!({}), None).unwrap();
    drop(w);
    assert_eq!(refused(rig.job(Some("mission_here"), "Look at it"), asked()), OWN_CHAT);
    left(&rig, "mission_cloudy", Some(THREAD));
    let mut w = LedgerWriter::reopen(&rig.store(), "mission_cloudy").unwrap();
    w.append("run.completed", json!({}), None).unwrap();
    drop(w);
    let edit = Origin { rewind: Some(Rewind { tip: "mission_cloudy".into(), before: None, set_aside: Vec::new() }), ..Origin::default() };
    assert_eq!(refused(rig.job(Some("mission_cloudy"), "Look again"), edit), NO_EDIT);
    let side = Origin { started_by: Some(json!({"kind": "side", "of": "mission_cloudy", "question": 1})), ..Origin::default() };
    assert_eq!(refused(rig.job(None, "A question"), side), NO_SIDE);
    std::process::Command::new("git").args(["remote", "remove", "origin"]).current_dir(rig.root.join("work")).output().unwrap();
    assert!(refused(rig.job(None, "Look at it"), asked()).contains("works on a GitHub repository"));
    assert!(!rig.root.join("args").exists(), "Codex was never asked");
}

/// The window asks its engine over a socket: that it is a cloud task has to arrive with the words.
#[test]
fn a_cloud_task_sent_over_the_engines_socket_still_goes_to_the_cloud() {
    use crate::engine_api::EngineApi;
    use std::io::{BufRead, BufReader, Write};
    let rig = Rig::new();
    rig.codex(&[line("thread", ""), line("turn.started", ""), line("say", "Done"), line("turn.completed", "")].concat(), "");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let job = rig.job(None, "Look at it");
    let window = std::thread::spawn(move || crate::engine_process::Client::chat_loopback(address).send(job, asked()));
    // The stand-in for Codex belongs to this thread, so the engine's half answers here.
    let (mut socket, _) = listener.accept().unwrap();
    let mut request = String::new();
    BufReader::new(&mut socket).read_line(&mut request).unwrap();
    let answer = crate::engine_process::answer_chat_loopback(&serde_json::from_str(&request).unwrap());
    writeln!(socket, "{answer}").unwrap();
    let started = window.join().unwrap().unwrap();
    let id = started.turn.unwrap();
    over(&id);
    let turn = turn_records(&id).unwrap();
    assert!(marked(&turn.metadata));
    assert_eq!(said_words(&turn.events), ["Done"]);
    assert!(rig.args().starts_with("exec\n--cloud\n--json\n"), "{}", rig.args());
}

/// Closing Locust raises every turn's flag as Stop does, and that must not end a task that goes on in the cloud: here it
/// closes just after the run loop looked whether it was closing.
#[test]
fn closing_locust_is_never_a_stop_in_the_cloud() {
    struct Closes { closing: Arc<AtomicBool>, flag: Arc<AtomicBool>, stopped: Arc<AtomicBool> }
    impl crate::runtime::Runtime for Closes {
        fn start(&mut self, _: &Turn) -> io::Result<()> { Ok(()) }
        fn asks_next(&self) -> bool {
            self.closing.store(true, Ordering::SeqCst);
            self.flag.store(true, Ordering::SeqCst);
            false
        }
        fn next_event(&mut self) -> io::Result<Option<crate::runtime::Event>> { Ok(None) }
        fn stop(&mut self) -> io::Result<()> { self.stopped.store(true, Ordering::SeqCst); Ok(()) }
    }
    let rig = Rig::new();
    let store = rig.store();
    let mission = "mission_cloud_closing";
    let mut writer = LedgerWriter::create_runtime(&store, mission, "Look at it", "account-default", "codex", "codex", &[], None).unwrap();
    let [closing, flag, stopped] = std::array::from_fn(|_| Arc::new(AtomicBool::new(false)));
    let mut runtime = Closes { closing: closing.clone(), flag: flag.clone(), stopped: stopped.clone() };
    let pipe = Pipe { max_waiting: MAX_WAITING_EVENTS, before_append: &|_| {} };
    let end = drive_runtime_controlled(&mut runtime, &mut writer, &flag, &mut None, &Channel::new(), mission, &store, pipe, Some(&closing));
    assert_eq!(end, DriveEnd::Detached);
    assert!(!stopped.load(Ordering::SeqCst));
}

/// Locust cannot read a cloud task back on Windows, so it neither starts one as a chat nor goes on with one there.
#[test]
fn on_windows_a_chat_in_the_cloud_is_refused_in_words() {
    let rig = Rig::new();
    rig.codex("exit 9", "");
    left(&rig, "mission_cloudy", Some(THREAD));
    let mut w = LedgerWriter::reopen(&rig.store(), "mission_cloudy").unwrap();
    w.append("run.completed", json!({}), None).unwrap();
    drop(w);
    change_followed(&rig.store(), |held| held.clear()).unwrap();
    AS_ON_WINDOWS.set(true);
    let new = send_from(rig.job(None, "Look at it"), asked()).err();
    let next = send_from(rig.job(Some("mission_cloudy"), "And then?"), Origin::default()).err();
    AS_ON_WINDOWS.set(false);
    assert_eq!(new.as_deref(), Some(NOT_FOLLOWED_HERE));
    assert_eq!(next.as_deref(), Some(NOT_FOLLOWED_HERE), "and it is never run on this computer instead");
    assert!(!rig.root.join("args").exists(), "Codex was never asked");
    assert!(followed(&rig.store()).unwrap().is_empty());
}

/// A turn left as Locust closed, under an id that names a process which is gone.
fn left_by_another(rig: &Rig, thread: Option<&str>, goes_on: Option<Continuation>, prompt: &str) -> String {
    let mut peer = crate::process_identity::tests::HeldPeer::new();
    let id = peer.mission();
    peer.release();
    let store = rig.store();
    let mut w = LedgerWriter::create_runtime_with(&store, &id, prompt, "synthetic-model", "codex", "codex", &[], goes_on.as_ref(),
        &json!({"cwd": rig.root.join("work"), "codexCloud": true, "mode": "ask", "sandbox": "workspace-write"})).unwrap();
    if let Some(thread) = thread {
        w.append("run.started", json!({"runtimeThreadId": thread, "evidence": {"redacted": true}}), Some(thread)).unwrap();
    }
    drop(w);
    change_followed(&store, |held| held.push(id.clone())).unwrap();
    id
}

const AT_WORK: &str = "\u{1b}]7501;state=working:app=codex\u{1b}\\\r\n› Look at it\r\n";

/// Gone back to after a restart, a turn is this engine's: it runs, a browser can stop it, and nothing else starts in its
/// conversation. Its id names the process that began it, and that once made it nobody's.
#[test]
fn a_turn_gone_back_to_is_running_and_can_be_stopped() {
    let rig = Rig::new();
    rig.codex("exit 9", AT_WORK);
    let id = left_by_another(&rig, Some(THREAD), None, "Look at it");
    assert!(orphaned(&id), "until it is gone back to");
    // Before the engine has gone back to it, a message would start a second turn beside it.
    let early = send_from(rig.job(Some(&id), "And then?"), Origin::default()).err();
    assert!(early.as_deref().is_some_and(|why| why.contains("still running")), "{early:?}");
    crate::people::record_owner(&rig.store(), &id, "tm_cloud").unwrap();
    rejoin_all(&rig.store());
    assert!(owns(&id) && !orphaned(&id));
    assert!(running_with_live_mission_ids().1.contains(&id));
    assert!(prior_of(&id).unwrap().running);
    // Another teammate's urgent message does not end it: its task would never read the message.
    assert!(!crate::relay::RelayHost::stop_work_of(&NativeRelayHost, "tm_cloud"));
    assert!(!rig.events(&id).iter().any(|e| e["type"] == "run.cancelled"));
    stop_mission(&id).unwrap();
    over(&id);
    assert!(rig.events(&id).iter().any(|e| e["type"] == "run.cancelled"));
    assert!(!rig.root.join("args").exists(), "nothing was sent");
}

/// The window is another process than the engine: all it has is the record, whose id names a process that is gone, and
/// the list of what is followed. It once said such a task had finished, with the engine still following it.
#[test]
fn the_window_shows_a_followed_task_at_work_after_a_restart_however_quiet_it_is() {
    let rig = Rig::new();
    let id = left_by_another(&rig, Some(THREAD), None, "Look at it");
    let shown = || {
        let listed = list_recent(10, true).unwrap().summaries.into_iter().find(|s| s.mission_id == id).unwrap().running;
        let mut open = session(rig.store().electron().join("mission-ledger"), id.clone());
        (listed, open.poll().unwrap().running)
    };
    assert_eq!(shown(), (true, true), "the engine has not come to it yet");
    let hours_ago = std::time::SystemTime::now() - Duration::from_secs(3 * 3600);
    let record = find_ledger(&id).unwrap();
    fs::OpenOptions::new().write(true).open(&record).unwrap().set_modified(hours_ago).unwrap();
    assert_eq!(shown(), (true, true), "a task may say nothing for hours");
    // Followed no more, it is a record without an end whose process is gone, like any other.
    change_followed(&rig.store(), |held| held.clear()).unwrap();
    assert_eq!(shown(), (false, false));
    // And one that ended is over, though the list still names it for a moment.
    change_followed(&rig.store(), |held| held.push(id.clone())).unwrap();
    let mut w = LedgerWriter::reopen(&rig.store(), &id).unwrap();
    w.append("run.completed", json!({}), None).unwrap();
    drop(w);
    assert_eq!(shown(), (false, false));
}

/// Closed before Codex answered for a follow-up: its task is known from the turn before, so the answer is read there.
#[test]
fn a_follow_up_cut_off_before_codex_answered_is_read_in_its_task() {
    let rig = Rig::new();
    rig.codex(&[line("thread", ""), line("turn.started", ""), line("say", "First words"), line("turn.completed", "")].concat(), "");
    let first = send_from(rig.job(None, "Look at it"), asked()).unwrap().turn.unwrap();
    over(&first);
    rig.codex("exit 9", "\r\n› Look at it\r\n\r\n• First words\r\n\r\n  Worked for 2s\r\n\r\n› And then?\r\n\r\n• Later words\r\n\r\n  Worked for 4s\r\n");
    let id = left_by_another(&rig, None, Some(Continuation { mission_id: first, thread: Some(THREAD.into()) }), "And then?");
    rejoin_all(&rig.store());
    over(&id);
    let events = rig.events(&id);
    assert_eq!(said_words(&events), ["Later words"]);
    assert!(events.iter().any(|e| e["type"] == "run.completed"), "{events:?}");
}

/// The same words sent again are counted, so that an older answer is never taken for a newer one's. A message nothing
/// answered may not be in the task at all.
#[test]
fn messages_asked_before_in_the_same_words_are_counted() {
    let rig = Rig::new();
    let answers = [line("thread", ""), line("turn.started", ""), line("say", "Words"), line("turn.completed", "")].concat();
    rig.codex(&answers, "");
    let started = send_from(rig.job(None, "Continue"), asked()).unwrap();
    let mut tip = started.turn.unwrap();
    over(&tip);
    let answered = |tip: Option<&str>, words: &str| asked_before(tip, words).answered;
    assert_eq!((answered(None, "Continue"), answered(Some(&tip), "Continue"), answered(Some(&tip), "Stop")), (0, 1, 0));
    for (body, words, times) in [("echo 'Error: thread/resume failed: no' >&2\nexit 1\n", "Continue", 1), (answers.as_str(), "Something else", 1), (answers.as_str(), "continue", 2)] {
        rig.codex(body, "");
        tip = send_from(rig.job(Some(&started.conversation_id), words), Origin::default()).unwrap().turn.unwrap();
        over(&tip);
        assert_eq!(answered(Some(&tip), "Continue"), times, "after {words}");
    }
    // Stopped before it said anything: it may be in the task, and it may not.
    let before = asked_before(Some(&tip), "Continue");
    let id = left_by_another(&rig, Some(THREAD), Some(Continuation { mission_id: tip, thread: Some(THREAD.into()) }), "Continue");
    assert_eq!(asked_before(Some(&id), "Continue"), Before { answered: 2, maybe: before.maybe + 1 });
}

/// Stop pressed before anything was sent: Codex is never started, only to be ended with nobody knowing what it began.
#[test]
fn a_turn_stopped_before_it_was_sent_starts_nothing() {
    let rig = Rig::new();
    rig.codex("exit 9", "");
    let store = rig.store();
    let id = new_id();
    let folder = rig.root.join("work");
    let mut teammate = nobody(Some("codex".into()), None);
    teammate.folder = Some(folder.to_string_lossy().into_owned());
    let flag = Arc::new(AtomicBool::new(true));
    let registered = register_turn(&id, &id, &teammate, &folder, "codex", None, None, None, &flag, None, true, None).unwrap();
    let writer = LedgerWriter::create_runtime(&store, &id, "Look at it", "account-default", "codex", "codex", &[], None).unwrap();
    let tools = tools(&store, None, &folder).unwrap();
    let turn = Turn { prompt: "Look at it".into(), folder, model: None, effort: None, resume: None, mode: Mode::Ask, approvals: None,
        mission_id: id.clone(), run_id: format!("run_{id}") };
    follow(Following { id: id.clone(), teammate, row: None }, store, CodexCloud::new(tools.program, tools.env, tools.look), Some(turn), writer, flag, registered, ()).unwrap();
    over(&id);
    let events = rig.events(&id);
    assert!(events.iter().any(|e| e["type"] == "run.cancelled") && !events.iter().any(|e| e["type"] == "run.failed"), "{events:?}");
    assert!(!rig.root.join("args").exists());
    // One that was started and ended at once can leave no words behind, but then its record says it may have begun.
    assert!(!events.iter().any(|e| e["type"] == "adapter.diagnostic"), "{events:?}");
}

/// A record the disk would not give as Locust started once took its task off the list for good.
#[test]
fn a_task_whose_record_cannot_be_read_just_now_is_kept_for_the_next_start() {
    let rig = Rig::new();
    rig.codex("exit 9", "\r\n› Look at it\r\n\r\n• First words\r\n\r\n• Last words\r\n\r\n  Worked for 1m 2s\r\n");
    left(&rig, "mission_locked", Some(THREAD));
    let record = find_ledger("mission_locked").unwrap();
    std::fs::set_permissions(&record, std::fs::Permissions::from_mode(0o000)).unwrap();
    rejoin_all(&rig.store());
    assert_eq!(followed(&rig.store()).unwrap(), ["mission_locked"]);
    std::fs::set_permissions(&record, std::fs::Permissions::from_mode(0o600)).unwrap();
    rejoin_all(&rig.store());
    over("mission_locked");
    assert_eq!(said_words(&rig.events("mission_locked")), ["First words", "Last words"]);
    // One that is gone is forgotten.
    change_followed(&rig.store(), |held| held.push("mission_gone".into())).unwrap();
    rejoin_all(&rig.store());
    assert!(followed(&rig.store()).unwrap().is_empty());
}

/// Nobody knows which task the first message began. Going on from it once began a second one, with the later words alone.
#[test]
fn a_chat_whose_task_is_not_known_does_not_begin_another() {
    let rig = Rig::new();
    rig.codex("exit 9", "");
    left(&rig, "mission_unsure", None);
    rejoin_all(&rig.store());
    assert_eq!(send_from(rig.job(Some("mission_unsure"), "And then?"), Origin::default()).err().as_deref(), Some(TASK_UNKNOWN));
    assert!(!rig.root.join("args").exists(), "nothing was started");
    // Certain that nothing began, the next message begins it.
    let w = LedgerWriter::create_runtime_with(&rig.store(), "mission_refused", "Look at it", "synthetic-model", "codex", "codex", &[], None,
        &json!({"cwd": rig.root.join("work"), "codexCloud": true, "mode": "ask", "sandbox": "workspace-write"}));
    let mut w = w.unwrap();
    record_failure(&mut w, false, &io::Error::other("You've hit your usage limit."));
    drop(w);
    rig.codex(&[line("thread", ""), line("turn.started", ""), line("say", "Done"), line("turn.completed", "")].concat(), "");
    let id = send_from(rig.job(Some("mission_refused"), "Look at it"), Origin::default()).unwrap().turn.unwrap();
    over(&id);
    assert_eq!(said_words(&rig.events(&id)), ["Done"]);
}

/// A task whose folder was away as Locust started is kept for the next start. Nobody follows it meanwhile, and the chat
/// once said it was still working for as long as Locust was open.
#[test]
fn a_task_that_could_not_be_gone_back_to_is_not_shown_at_work() {
    let rig = Rig::new();
    rig.codex("exit 9", "\r\n› Look at it\r\n\r\n• Last words\r\n\r\n  Worked for 1m 2s\r\n");
    let id = left_by_another(&rig, Some(THREAD), None, "Look at it");
    assert_eq!(followed_now(), [id.clone()], "the engine has not come to it yet");
    let (work, away) = (rig.root.join("work"), rig.root.join("away"));
    fs::rename(&work, &away).unwrap();
    rejoin_all(&rig.store());
    assert_eq!(followed(&rig.store()).unwrap(), [id.clone()], "kept for the next start");
    assert!(followed_now().is_empty());
    assert!(!list_recent(10, true).unwrap().summaries.into_iter().find(|s| s.mission_id == id).unwrap().running);
    fs::rename(&away, &work).unwrap();
    rejoin_all(&rig.store());
    over(&id);
    assert_eq!(said_words(&rig.events(&id)), ["Last words"]);
    assert!(followed(&rig.store()).unwrap().is_empty() && unreached(&rig.store()).is_empty());
}

/// One Locust could not go back to, and that is not here any more at the next start, leaves nothing behind: its id kept
/// as unreached would grow the list for good.
#[test]
fn a_task_no_longer_followed_is_not_kept_as_unreached() {
    let rig = Rig::new();
    let store = rig.store();
    let two = |gone: &str, kept: &str| (vec![gone.to_owned(), kept.to_owned()], vec![gone.to_owned(), kept.to_owned()]);
    change_both(&store, |held, lost| (*held, *lost) = two("mission_gone", "mission_kept")).unwrap();
    assert_eq!(unreached(&store), ["mission_gone", "mission_kept"]);
    change_followed(&store, |held| held.retain(|id| id != "mission_gone")).unwrap();
    assert_eq!(followed(&store).unwrap(), ["mission_kept"]);
    assert_eq!(unreached(&store), ["mission_kept"]);
}

/// What another app sent into a chat at work waits for its turn to end, a cloud task's too.
#[test]
fn what_an_app_queued_goes_on_when_a_cloud_task_ends() {
    let rig = Rig::new();
    rig.codex("exit 9", "\r\n› Look at it\r\n\r\n• Last words\r\n\r\n  Worked for 1m 2s\r\n");
    left(&rig, "mission_queued", Some(THREAD));
    let (told, heard) = std::sync::mpsc::channel();
    let told = Mutex::new(told);
    crate::app_queue::set_drain(Arc::new(move |mission: &str| {
        let _ = crate::invariants::lock(&told).send((mission.to_owned(), owns(mission)));
    }));
    rejoin_all(&rig.store());
    // Every turn that ends in this process tells it.
    let at_work = loop {
        let (mission, at_work) = heard.recv_timeout(crate::load_waits::UNDER_LOAD).expect("the queue was never told");
        if mission == "mission_queued" { break at_work; }
    };
    assert!(!at_work, "told only once the turn has let go of its conversation");
}
