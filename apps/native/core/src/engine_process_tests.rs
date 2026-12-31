//! The engine behind its socket, with the fake app-server: no agent, no credentials, no network, no window.
use super::*;
use crate::{native, store::Store};
use std::time::Instant;

static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "locust-engine-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(p.join("electron/mission-ledger")).unwrap();
        std::fs::create_dir_all(p.join("work")).unwrap();
        Temp(p)
    }
    fn store(&self) -> Store {
        Store::new(self.0.join("native"), self.0.join("electron")).unwrap()
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn fake(scenario: &str) -> Option<(PathBuf, Vec<String>)> {
    Some((
        PathBuf::from("python3"),
        vec![concat!(env!("CARGO_MANIFEST_DIR"), "/../scripts/fixtures/m1-app-server.py").into(), scenario.into()],
    ))
}

fn codec(t: &Temp, mode: &str) -> Teammate {
    Teammate {
        id: "tm_codec".into(),
        name: "Codec".into(),
        role: "Code & Migrations".into(),
        runtime: Some("codex".into()),
        model: Some("synthetic-model".into()),
        account: None,
        busy: false,
        runs_in: mode.into(),
        folder: Some(t.0.join("work").to_string_lossy().into()),
    }
}

#[cfg(unix)]
fn kinds(store: &Store, mission: &str) -> Vec<String> {
    std::fs::read_to_string(store.ledger_dir().unwrap().join(format!("{mission}.jsonl")))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|r| r["event"]["type"].as_str().or(r["recordType"].as_str()).map(str::to_owned))
        .collect()
}

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(25));
    }
}

// A fresh named-project Send retains the destination and the previous
// project across the ordinary split engine's wire. Older packets omit
// this optional receipt field; they must not invent a move notice.
#[test]
fn job218_named_project_origin_has_both_folders_across_the_send_wire() {
    let t = Temp::new();
    let from=t.0.join("previous");
    let to=t.0.join("work");
    let origin=Origin {
        folder:Some(to.clone()),
        named_project_from:Some(from.clone()),
        as_runtime_command:true,
        ..Default::default()
    };
    let wire=origin_json(&origin);
    assert_eq!(wire["folder"],to.to_string_lossy().as_ref());
    assert_eq!(wire["namedProjectFrom"],from.to_string_lossy().as_ref());
    let back=origin_from(&wire).unwrap();
    assert_eq!(back.folder,Some(to));
    assert_eq!(back.named_project_from,Some(from));
    assert!(back.as_runtime_command);
    let plain=origin_json(&Origin::default());
    assert!(plain.get("namedProjectFrom").is_none());
    assert!(origin_from(&plain).unwrap().named_project_from.is_none());
    assert!(origin_from(&json!({"namedProjectFrom":"not-an-absolute-folder"})).unwrap().named_project_from.is_none());
}

#[test]
fn the_wire_carries_a_send_an_origin_and_a_card_whole() {
    let t = Temp::new();
    let job = Send {
        teammate: codec(&t, "approve-each"),
        conversation: Some("mission_a".into()),
        prompt: "Synthetic prompt".into(),
        model: Some("synthetic-model".into()),
        effort: Some("high".into()),
    };
    let back = send_from(&send_json(&job)).unwrap();
    assert_eq!(back.teammate, job.teammate);
    assert_eq!((back.conversation, back.prompt, back.model, back.effort), (job.conversation, job.prompt, job.model, job.effort));

    let origin = Origin {
        mode: Some(Mode::parse("plan").unwrap()),
        folder: Some(t.0.join("work")),
        started_by: Some(json!({"kind": "mcp"})),
        runtime: Some("claude".into()),
        account: Some(Some("account_0123456789abcdef0123456789abcdef".into())),
        reference_ids: Some(vec!["ref_1".into()]),
        ..Default::default()
    };
    let o = origin_from(&origin_json(&origin)).unwrap();
    assert_eq!(o.mode.map(Mode::as_str), Some("plan"));
    assert_eq!((o.folder, o.started_by, o.runtime, o.account, o.reference_ids), (origin.folder, origin.started_by, origin.runtime, origin.account, origin.reference_ids));
    // A comparison that tests a skill runs with it: the engine is told what the window was.
    let skill = crate::tune::TuneSkill { name: "sample".into(), description: "What it is for".into(), body: "How to do it".into() };
    let testing = Origin {
        slot: Some(native::SlotOrigin { key: "slot:cmp_1:a".into(), cwd: None, instructions: None, skill: Some(skill.clone()), sealed: false }),
        ..Default::default()
    };
    assert_eq!(origin_from(&origin_json(&testing)).unwrap().slot.unwrap().skill, Some(skill));
    // Left out stays left out: a window's plain send must not arrive as a door's.
    let plain = origin_from(&origin_json(&Origin::default())).unwrap();
    assert!(plain.mode.is_none() && plain.started_by.is_none() && plain.reference_ids.is_none());

    let card = Request {
        approval_id: "ap_1".into(),
        mission_id: "mission_a".into(),
        runtime: "claude".into(),
        kind: Kind::FileChange,
        summary: "Edit hello.txt".into(),
        detail: "hello.txt".into(),
        cwd: Some("/work".into()),
        requested_at: "2026-11-12T00:00:00Z".into(),
        always_covers: Some("Edits in this folder".into()),
        always_key: Some("edit:/work".into()),
        data_sent_says: None,
        reversible_says: Some("Undo with git".into()),
        patch: None,
        skippable: false, answer_in: None, claude_input: Some(json!({"file_path": "hello.txt"})),
        questions: Vec::new(),
    };
    let c = card_from(&card_json(&card)).unwrap();
    assert_eq!(card_json(&c), card_json(&card));
    let patched = Request {
        patch: Some(crate::approval_patch::ToolPatch {
            text: "--- a/hello.txt\n+++ b/hello.txt\n@@ -1 +1 @@\n-old\n+new\n".into(),
            added: 1,
            removed: 1,
            truncated: false,
        }),
        ..card
    };
    let patched_back = card_from(&card_json(&patched)).unwrap();
    assert_eq!(patched_back.patch, patched.patch);
    for d in [Decision::ApproveOnce, Decision::ApproveAlways, Decision::Deny] {
        assert_eq!(decision_from(decision_word(&d)).unwrap(), d);
    }
    assert!(decision_from("yes").is_err(), "an answer the engine does not know is refused, never guessed");
}

/// A restore, or a Mac short of memory: the engine has its lock long before it answers. Whoever started it waits, and
/// finds it, rather than running turns of its own beside it.
#[cfg(unix)]
#[test]
fn an_engine_that_has_its_lock_is_waited_for_and_one_that_never_took_it_is_not() {
    let t = Temp::new();
    let dir = t.0.join("native");
    std::fs::create_dir_all(&dir).unwrap();
    let probe = Client::new(dir.join(SOCKET));
    let began = Instant::now();
    assert!(await_engine(&dir, &probe).is_err());
    assert!(began.elapsed() < Duration::from_secs(2), "nobody is starting: {:?}", began.elapsed());
    let store = Store::new(dir.clone(), t.0.join("electron")).unwrap();
    let starting = LocalOwnerGate::default();
    starting.claim(&store).unwrap();
    let waiting = { let (dir, probe) = (dir.clone(), Client::new(dir.join(SOCKET))); std::thread::spawn(move || await_engine(&dir, &probe)) };
    // Past the first wait, and still without an answer.
    std::thread::sleep(Duration::from_millis(500));
    assert!(!waiting.is_finished());
    assert_eq!(LocalOwnerGate::default().claim(&store).unwrap_err(), ALREADY_RUNNING);
    // Now it answers, with the lock held all along: one that listens elsewhere, moved here.
    let other = t.0.join("other");
    let _engine = Server::start(&other).unwrap();
    std::fs::rename(other.join(SOCKET), dir.join(SOCKET)).unwrap();
    let answered = waiting.join().unwrap();
    // Back where it listens, for its own ending reaches it there.
    std::fs::rename(dir.join(SOCKET), other.join(SOCKET)).unwrap();
    drop(starting);
    assert_eq!(answered, Ok(()));
}

// The separate engine server listens on a private 0600 Unix socket.
#[cfg(unix)]
#[test]
fn a_second_engine_refuses_to_start_while_one_runs() {
    let t = Temp::new();
    let dir = t.0.join("native");
    let first = Server::start(&dir).unwrap();
    assert_eq!(Server::start(&dir).err().as_deref(), Some("Another Locust engine is already running."));
    let mode = std::fs::metadata(first.socket()).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600, "the socket is the owner's alone");
    let socket = first.socket().to_owned();
    drop(first);
    assert!(!socket.exists(), "an engine that ends takes its socket with it");
    // Once it has gone, the next one starts, over the socket file a crash would have left. A process another test
    // forks at that moment holds a copy of the lock's descriptor until its exec closes it, so allow two seconds; a
    // lock that never frees still fails here.
    let end = Instant::now() + Duration::from_secs(2);
    let again = loop {
        match Server::start(&dir) {
            Ok(server) => break server,
            Err(_) if Instant::now() < end => std::thread::sleep(Duration::from_millis(20)),
            Err(why) => panic!("the engine did not start again: {why}"),
        }
    };
    assert!(again.socket().exists());
}

// The separate process uses a Unix socket; Windows runs its one local owner.
#[cfg(unix)]
#[test]
fn a_turn_sent_through_the_socket_runs_and_its_card_is_answered_through_it() {
    let t = Temp::new();
    let store = t.store();
    let _hook = native::hooks::install(store.clone(), fake("approve-allow"));
    let server = Server::start(store.root()).unwrap();
    let engine = Client::new(server.socket().to_path_buf());

    let started = engine
        .send(
            Send { teammate: codec(&t, "approve-each"), conversation: None, prompt: "Synthetic prompt".into(), model: None, effort: None },
            Origin { started_by: Some(json!({"kind": "mcp"})), ..Default::default() },
        )
        .unwrap();
    let mission = native::real_tip(&started.conversation_id).unwrap_or(started.conversation_id.clone());
    assert!(engine.owns(&started.conversation_id), "the engine owns the turn it started");
    assert!(engine.running().contains(&started.conversation_id));

    until("the card", || !engine.waiting().is_empty());
    let card = engine.waiting().remove(0);
    assert_eq!(card.mission_id, mission);
    engine.decide(&card.approval_id, Decision::ApproveOnce, None).unwrap();
    until("the turn's end", || kinds(&store, &mission).iter().any(|k| k == "run.completed"));
    until("the turn to leave the running list", || !engine.owns(&started.conversation_id));
    // An answer is given once: the engine's refusal comes back through the socket in its own words.
    assert!(engine.decide(&card.approval_id, Decision::ApproveOnce, None).is_err());
    assert!(engine.stop(&started.conversation_id).is_err(), "nothing left to stop");
}

#[test]
fn with_no_engine_running_the_client_says_so() {
    let t = Temp::new();
    let engine = Client::new(t.0.join("native").join(SOCKET));
    let refused = engine
        .send(
            Send { teammate: codec(&t, "ask"), conversation: None, prompt: "x".into(), model: None, effort: None },
            Origin::default(),
        )
        .unwrap_err();
    assert_eq!(refused, "Locust's engine is not running.");
    assert!(engine.running().is_empty() && engine.waiting().is_empty() && !engine.owns("mission_a"));
}

// The separate process uses a Unix socket; Windows runs its one local owner.
#[cfg(unix)]
#[test]
fn a_turn_quick_ask_starts_is_answered_and_stopped_from_the_window() {
    // Plan E3's check: two processes on one engine. One client stands for Quick Ask, the other for the window.
    let t = Temp::new();
    let store = t.store();
    let _hook = native::hooks::install(store.clone(), fake("approve-allow"));
    let server = Server::start(store.root()).unwrap();
    let quick = Client::new(server.socket().to_path_buf());
    let window = Client::new(server.socket().to_path_buf());

    // A turn Quick Ask starts raises its card where the window reads cards, and the window's answer finishes it.
    let asked = quick
        .send(
            Send { teammate: codec(&t, "approve-each"), conversation: None, prompt: "Synthetic prompt".into(), model: None, effort: None },
            Origin::default(),
        )
        .unwrap();
    let mission = native::real_tip(&asked.conversation_id).unwrap_or(asked.conversation_id.clone());
    until("the card in the window", || window.waiting().iter().any(|c| c.mission_id == mission));
    let card = window.waiting().into_iter().find(|c| c.mission_id == mission).unwrap();
    window.decide(&card.approval_id, Decision::ApproveOnce, None).unwrap();
    until("the answered turn's end", || kinds(&store, &mission).iter().any(|k| k == "run.completed"));

    // A long turn Quick Ask starts is the window's to stop: it owns it, and Stop ends it as cancelled.
    *crate::invariants::lock(&native::hooks::STATE) = (Some(store.clone()), fake("interrupt"));
    let long = quick
        .send(
            Send { teammate: codec(&t, "ask"), conversation: None, prompt: "Synthetic prompt".into(), model: None, effort: None },
            Origin::default(),
        )
        .unwrap();
    let long_mission = native::real_tip(&long.conversation_id).unwrap_or(long.conversation_id.clone());
    // The window reads running turns from its cache, which the engine's change push refreshes (engine_process.rs:863),
    // so it sees the new turn once that push lands, as it sees the card above: under load the push can trail send().
    until("the window sees the turn as one it can stop", || window.owns(&long.conversation_id));
    window.stop(&long.conversation_id).unwrap();
    until("the stopped turn's ending", || kinds(&store, &long_mission).iter().any(|k| k == "run.cancelled"));
    until("the stopped turn to leave the running list", || !window.owns(&long.conversation_id));
}

// The separate process uses a Unix socket; Windows runs its one local owner.
#[cfg(unix)]
#[test]
fn join_or_start_finds_the_engine_that_answers() {
    let t = Temp::new();
    let dir = t.0.join("native");
    let server = Server::start(&dir).unwrap();
    // The engine is running: joining it starts nothing (the path given would fail if it were run).
    let joined = join_or_start(&dir, Path::new("/nonexistent/locust-native")).unwrap();
    // Asked through it, the engine answers (other tests' turns may be running, so ask about one that cannot exist).
    assert!(!joined.owns("mission_join_check_none"));
    assert!(joined.stop("mission_join_check_none").is_err());
    drop(server);
    // None running, and the binary cannot start: said in words, not hung.
    let refused = join_or_start(&dir, Path::new("/nonexistent/locust-native")).err().unwrap();
    assert!(refused.starts_with("Locust's engine could not be started"), "{refused}");
}

/// One call to a door, as another app's bridge makes it: the connection file's address and token.
#[cfg(unix)]
fn door_call(connection: &Path, body: &str) -> String {
    use std::io::{Read, Write};
    let c: Value = serde_json::from_str(&std::fs::read_to_string(connection).unwrap()).unwrap();
    let (url, token) = (c["url"].as_str().unwrap(), c["token"].as_str().unwrap());
    let address = url.trim_start_matches("http://").split('/').next().unwrap().to_owned();
    let mut s = std::net::TcpStream::connect(address).unwrap();
    write!(s, "POST /tools/call HTTP/1.1\r\nhost: x\r\nauthorization: Bearer {token}\r\ncontent-length: {}\r\n\r\n{body}", body.len()).unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    out
}

// The separate process uses a Unix socket; Windows runs its one local owner.
#[cfg(unix)]
#[test]
fn the_engine_serves_the_door_its_turns_are_the_engines_and_no_app_answers_a_card() {
    // Plan E4. The engine keeps one door per data folder.
    let t = Temp::new();
    let store = t.store();
    let work = t.0.join("work").to_string_lossy().into_owned();
    std::fs::write(
        t.0.join("electron/teammates.json"),
        json!({"schemaVersion": 1, "teammates": [{"teammateId": "tm_codec", "name": "Codec", "hue": "blue",
            "role": "Code & Migrations", "createdAt": "2026-11-01T00:00:00.000Z", "avatar": {}, "folder": work,
            "route": {"runtime": "codex", "model": "synthetic-model", "mode": "ask"}}],
            "missionOwners": {}, "missionTitles": {}, "missionPins": [], "missionSettled": {}, "settings": {}})
        .to_string(),
    )
    .unwrap();
    std::fs::create_dir_all(store.root()).unwrap();
    std::fs::write(store.root().join(crate::door::SETTINGS_FILE), r#"{"enabled":true}"#).unwrap();
    let _hook = native::hooks::install(store.clone(), fake("success"));
    let server = Server::start(store.root()).unwrap();
    let window = Client::new(server.socket().to_path_buf());

    // Opened as the person left it: by the engine, at the window's word.
    let opened = window.door(DoorChange::Load).unwrap();
    assert!(opened.settings.enabled, "{:?}", opened.message);
    assert!(opened.claude_command.as_deref().is_some_and(|c| c.contains("--door-bridge")));
    let connection = store.root().join(crate::door::CONNECTION_FILE);
    assert!(connection.exists());

    // Another app starts a turn through it, and the turn runs where the door is: the engine.
    let started = door_call(&connection, r#"{"name":"start_conversation","arguments":{"teammate":"Codec","message":"Synthetic prompt"}}"#);
    assert!(started.starts_with("HTTP/1.1 200"), "{started}");
    let mission = std::fs::read_dir(store.ledger_dir().unwrap())
        .unwrap()
        .flatten()
        .filter_map(|e| e.file_name().to_str().and_then(|n| n.strip_suffix(".jsonl")).map(str::to_owned))
        .next()
        .expect("the door's turn wrote its ledger in the engine's data folder");
    until("the door's turn to end", || kinds(&store, &mission).iter().any(|k| k == "run.completed"));

    // No app can answer a card: the door has no such tool.
    let refused = door_call(&connection, r#"{"name":"decide_approval","arguments":{"approval_id":"x","decision":"approve-once"}}"#);
    assert!(refused.contains("That tool is not offered by Locust."), "{refused}");

    // The switch flips through the engine, is saved, and closes the door.
    let off = window.door(DoorChange::Enabled(false)).unwrap();
    assert!(!off.settings.enabled);
    assert!(!connection.exists(), "a closed door leaves no connection file");
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(store.root().join(crate::door::SETTINGS_FILE)).unwrap()).unwrap();
    assert_eq!(saved["enabled"], false);
}

/// An engine that was started again may hear the person's choice before it is told to open its door.
#[cfg(unix)]
#[test]
fn a_door_choice_made_before_the_engine_read_the_saved_ones_keeps_the_others() {
    let t = Temp::new();
    let store = t.store();
    std::fs::create_dir_all(store.root()).unwrap();
    std::fs::write(store.root().join(crate::door::SETTINGS_FILE), r#"{"enabled":false,"conversations":true}"#).unwrap();
    let _hook = native::hooks::install(store.clone(), None);
    let server = Server::start(store.root()).unwrap();
    let window = Client::new(server.socket().to_path_buf());
    let state = window.door(DoorChange::OwnMode(true)).unwrap();
    assert!(state.settings.own_mode && state.settings.conversations, "the other switches stay as they were saved");
}

// The separate process uses a Unix socket; Windows runs its one local owner.
#[cfg(unix)]
#[test]
fn a_client_starts_the_engine_again_once_when_it_finds_it_gone_and_says_so() {
    // Plan E5. The restart here starts an engine in this process, as `locust-native --engine` would in its own.
    let t = Temp::new();
    let dir = t.0.join("native");
    let running: Arc<std::sync::Mutex<Option<Server>>> = Arc::new(std::sync::Mutex::new(None));
    let starts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (slot, count, at) = (running.clone(), starts.clone(), dir.clone());
    let restart: Restart = Arc::new(move || {
        count.fetch_add(1, Ordering::Relaxed);
        *slot.lock().unwrap() = Some(Server::start(&at)?);
        Ok(())
    });
    let window = Client::restarting(dir.join(SOCKET), restart);

    // No engine: the call starts one and is answered by it (its own refusal, not "not running").
    let said = window.stop("mission_none").unwrap_err();
    assert_ne!(said, "Locust's engine is not running.");
    assert_eq!(starts.load(Ordering::Relaxed), 1);
    assert!(window.notice().is_some_and(|n| n.contains("started again")), "the window is told");
    assert!(window.notice().is_none(), "once");

    // Gone again at once: not started again within ten seconds, so a dead binary cannot become a spawn storm.
    drop(running.lock().unwrap().take());
    assert_eq!(window.stop("mission_none").unwrap_err(), "Locust's engine is not running.");
    assert_eq!(starts.load(Ordering::Relaxed), 1);
}

/// The door for other apps is opened at the window's word. An engine started in a stopped one's place never heard it, and
/// other apps found nobody until Locust was opened again.
#[cfg(unix)]
#[test]
fn an_engine_started_again_is_asked_to_open_the_door_the_last_one_had_open() {
    use std::io::{BufRead, Write};
    use std::os::unix::net::UnixListener;
    // Each stand-in answers what it is asked and tells what that was; the first is gone after one answer.
    fn serve(listener: UnixListener, once: bool, asked: std::sync::mpsc::Sender<Value>) {
        for stream in listener.incoming().flatten() {
            let asked = asked.clone();
            let answer = move || {
                let mut incoming = std::io::BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                while incoming.read_line(&mut line).is_ok_and(|read| read > 0) {
                    let _ = (&stream).write_all(b"{\"ok\":{}}\n");
                    let _ = asked.send(serde_json::from_str(&line).unwrap());
                    line.clear();
                    if once { break; }
                }
            };
            if once { return answer(); }
            std::thread::spawn(answer);
        }
    }
    let t = Temp::new();
    let dir = t.0.join("native");
    std::fs::create_dir_all(&dir).unwrap();
    let socket = dir.join(SOCKET);
    let (told, asked) = std::sync::mpsc::channel();
    let first = UnixListener::bind(&socket).unwrap();
    let to = told.clone();
    let first = std::thread::spawn(move || serve(first, true, to));
    let at = socket.clone();
    let told = std::sync::Mutex::new(told);
    let restart: Restart = Arc::new(move || {
        std::fs::remove_file(&at).map_err(|e| e.to_string())?;
        let listener = UnixListener::bind(&at).map_err(|e| e.to_string())?;
        let to = crate::invariants::lock(&told).clone();
        std::thread::spawn(move || serve(listener, false, to));
        Ok(())
    });
    let window = Client::restarting(socket, restart);
    window.door(DoorChange::Load).unwrap();
    assert_eq!(asked.recv_timeout(crate::load_waits::UNDER_LOAD).unwrap()["op"], "door");
    first.join().unwrap();
    let _ = window.stop("mission_none");
    loop {
        let one = asked.recv_timeout(crate::load_waits::UNDER_LOAD).expect("the new engine was never asked to open the door");
        if one["op"] == "door" {
            assert_eq!(one["door"], json!({"change": "load"}));
            break;
        }
    }
}

/// Opening Locust with no engine running starts one: that is an ordinary launch, not an engine that had stopped.
#[cfg(unix)]
#[test]
fn an_engine_started_by_opening_locust_is_not_told_as_one_that_had_stopped() {
    let t = Temp::new();
    let dir = t.0.join("native");
    let running: Arc<std::sync::Mutex<Option<Server>>> = Arc::new(std::sync::Mutex::new(None));
    let (slot, at) = (running.clone(), dir.clone());
    let restart: Restart = Arc::new(move || {
        *slot.lock().unwrap() = Some(Server::start(&at)?);
        Ok(())
    });
    let window = Client::restarting(dir.join(SOCKET), restart);
    assert!(joined(&window), "the one it started answers");
    assert!(running.lock().unwrap().is_some());
    assert_eq!(window.notice(), None);
    drop(running.lock().unwrap().take());
}

/// The editors' switch and whether an editor was seen cross the socket, both ways.
#[test]
fn the_door_s_editor_switches_cross_the_socket() {
    let state = crate::door::State {
        settings: crate::door::Settings { enabled: true, editor_answers: true, editor_seen: true, ..Default::default() },
        ..Default::default()
    };
    assert_eq!(door_state_from(&door_state_json(&state)), state);
    let seen_only = crate::door::State { settings: crate::door::Settings { editor_seen: true, ..Default::default() }, ..Default::default() };
    assert_eq!(door_state_from(&door_state_json(&seen_only)), seen_only);
    for change in [DoorChange::EditorAnswers(true), DoorChange::EditorAnswers(false)] {
        assert_eq!(door_change_from(&door_change_json(change)), Ok(change));
    }
}

#[test]
fn a_window_send_is_correlated_in_history_before_the_window_takes_its_receipt() {
    let temp = Temp::new();
    let store = temp.store();
    let _hook = native::hooks::install(store.clone(), fake("success"));
    let job = Send {
        teammate: codec(&temp, "ask"),
        conversation: None,
        prompt: "Synthetic prompt".into(),
        model: None,
        effort: None,
    };
    let id = "window_42_19";
    let origin = Origin { window_send_id: Some(id.into()), ..Default::default() };
    let request = json!({"op": "send", "job": send_json(&job), "origin": origin_json(&origin)});
    let receipt = answer(&crate::engine_api::InProcess, &request);
    let mission = receipt["ok"]["conversationId"].as_str().unwrap_or_else(|| panic!("{receipt:?}"));
    assert_ne!(mission, id, "the marker must never set the real mission id");

    let dir = store.ledger_dir().unwrap();
    let path = dir.join(format!("{mission}.jsonl"));
    let recorded = crate::ledger::read_ledger(&path).expect("the first ledger record is already readable");
    assert_eq!(recorded.records[0]["metadata"]["windowSendId"], id);
    let uncached = crate::ledger::list_recent(&dir, 10);
    assert_eq!(uncached[0].window_send_id.as_deref(), Some(id));
    let cache = crate::history_cache::HistoryCache::new();
    for _ in 0..2 {
        let listed = cache.list_recent_summaries(&dir, 10).unwrap();
        assert_eq!(listed[0].window_send_id.as_deref(), Some(id), "first and cached list");
    }
}

/// Electron's startPhase.ts:13-45 carries a start's phase over from the send to the mission once it has a name. The turn is
/// held just before its runtime starts, so its phase stands still while it is read.
#[test]
fn a_real_start_keeps_its_phase_under_its_conversation_once_it_has_one() {
    let temp = Temp::new();
    let _hook = native::hooks::install(temp.store(), fake("success"));
    let (reached, at_runtime) = std::sync::mpsc::channel();
    let (release, held) = std::sync::mpsc::channel::<()>();
    *crate::invariants::lock(&native::hooks::ON_BEFORE_RUNTIME) = Some(Box::new(move || {
        let _ = reached.send(());
        let _ = held.recv_timeout(crate::load_waits::UNDER_LOAD);
    }));
    let send = "window_7_31";
    let job = Send { teammate: codec(&temp, "ask"), conversation: None, prompt: "Synthetic prompt".into(), model: None, effort: None };
    let started = native::send_from(job, Origin { window_send_id: Some(send.into()), ..Default::default() }).unwrap();
    at_runtime.recv_timeout(crate::load_waits::UNDER_LOAD).expect("the turn reaches its runtime");
    let by_send = crate::start_timing::live_label(send);
    let by_conversation = crate::start_timing::live_label(&started.conversation_id);
    let _ = release.send(());
    assert_eq!(by_send.as_deref(), Some("Starting Codex"));
    assert_eq!(by_conversation, by_send, "the conversation shows the step its send had reached");
}

// apps/desktop/src/main/a-runtime-command-is-sent-as-typed.test.ts:190–194;
// apps/desktop/src/main/codex-mission.ts:2671–2673
#[test]
fn command_intent_survives_the_window_to_host_wire_but_is_never_inferred() {
    let window = Origin { as_runtime_command: true, ..Origin::default() };
    let wire = origin_json(&window);
    assert_eq!(wire["asRuntimeCommand"], true, "the window's explicit intent is on the wire");
    assert!(origin_from(&wire).unwrap().as_runtime_command);
    assert!(!origin_from(&origin_json(&Origin::default())).unwrap().as_runtime_command);
    assert!(!origin_from(&json!({"asRuntimeCommand": "true"})).unwrap().as_runtime_command);
}

// case: apps/desktop/src/main/index.ts:10445–10449 and relay.ts:1011–1028 (mission-started reaches the window), over the
// shared engine's own Unix socket: the path a Mac window uses when it joins an engine already running.
// The separate process uses a Unix socket; Windows runs its one local owner.
#[cfg(unix)]
#[test]
fn a_window_joined_over_the_socket_hears_a_start_and_one_that_came_before_it() {
    let _flag = crate::invariants::lock(&crate::engine_api::STARTS_FLAG);
    let t = Temp::new();
    let store = t.store();
    let server = Server::start(store.root()).unwrap();
    // A start the engine admitted before the window joined is still heard once it does.
    announce_conversation_started(store.root());
    // Reads every hour, not every half second: the feed is joined with the first read, not left for the next one.
    let window = Client::with(server.socket().to_path_buf(), None, Duration::from_secs(3600));
    window.watch_conversation_starts();
    let _ = window.running();
    until("the start that came before the window", crate::engine_api::take_conversation_starts);
    // A start while the window rests is pushed to it, with no request of its own.
    announce_conversation_started(store.root());
    until("the start pushed to a resting window", crate::engine_api::take_conversation_starts);
}

// case: apps/desktop/src/main/index.ts:3058–3061 (a kept command list tells the open window), over the shared engine's own
// Unix socket. The line a window really writes to join the feed is given to a real engine, so the two ends cannot drift.
#[cfg(unix)]
#[test]
fn a_window_joining_over_the_socket_asks_for_and_is_told_of_changed_command_lists() {
    let t = Temp::new();
    let store = t.store();
    let ear = t.0.join("ear.sock");
    let listener = UnixListener::bind(&ear).unwrap();
    let window = Client::resting_for_test(ear);
    window.watch_conversation_starts();
    window.inner.watch_conversation_starts();
    let (heard, _) = listener.accept().unwrap();
    heard.set_read_timeout(Some(crate::load_waits::UNDER_LOAD)).unwrap();
    let mut request = String::new();
    BufReader::new(heard).read_line(&mut request).unwrap();

    let server = Server::start(store.root()).unwrap();
    let mut joined = UnixStream::connect(server.socket()).unwrap();
    joined.set_read_timeout(Some(crate::load_waits::UNDER_LOAD)).unwrap();
    joined.write_all(request.as_bytes()).unwrap();
    let mut feed = BufReader::new(joined);
    let mut next = || {
        let mut line = String::new();
        feed.read_line(&mut line).expect("the engine says it on the feed");
        line.trim_end().to_owned()
    };
    assert_eq!(next(), r#"{"started":false}"#);
    assert_eq!(next(), r#"{"runEvent":"ready"}"#);
    assert_eq!(next(), r#"{"commandsChanged":true}"#, "a list kept before the window joined is reread");
    let row = crate::runtime_commands::CommandInfo {
        name: "synthetic-review".into(), description: "Review the fixture".into(), argument_hint: String::new(),
    };
    assert!(crate::runtime_commands::for_store(&store).set("claude", &[row]).unwrap());
    assert_eq!(next(), r#"{"commandsChanged":true}"#, "and one kept while it rests is pushed to it");
}

// case: apps/desktop/src/main/index.ts:9768–9784 (the remove handler reads a fresh list before removing a worktree), over
// the shared engine's own Unix socket: a turn admitted after the window's last read is in the fresh answer, and an
// engine that has gone answers with a refusal at once, so the copy stays.
// Runs the shared engine over a Unix domain socket with soak_tests's #!/bin/sh fake agent.
#[cfg(unix)]
#[test]
fn a_removal_check_over_the_socket_sees_a_turn_the_cached_read_missed_and_refuses_when_the_engine_is_gone() {
    let t = crate::soak_tests::Temp::new("fresh-running");
    let store = t.store();
    let _engine = native::hooks::install(store.clone(), crate::soak_tests::fake("long"));
    let server = Server::start(store.root()).unwrap();
    // Reads every hour: what `running` says stays the snapshot taken before the turn began.
    let window = Client::with(server.socket().to_path_buf(), None, Duration::from_secs(3600));
    let _ = window.running();
    let started = native::send(crate::soak_tests::job(&t, None, "A long turn")).unwrap();
    let id = started.conversation_id;
    assert!(!window.running().contains(&id), "the cached read is the one taken before the turn began");
    let fresh = window.running_now().expect("the engine answers the removal check");
    assert!(fresh.contains(&id), "the removal check sees the turn the cached read missed: {fresh:?}");
    crate::soak_tests::finished(&id);
    drop(server);
    let asked = Instant::now();
    assert!(window.running_now().is_err(), "a gone engine cannot say no run is live");
    assert!(asked.elapsed() < Duration::from_secs(2), "the refusal comes at once: {:?}", asked.elapsed());
}

// case: main/index.ts:10283–10290; github-issues.ts:106–114.
// The admitted host receipt has already recorded the first mission, and a
// follow-up's different mission inherits it even though the anchor is unchanged.
#[test]
fn the_admitted_issue_survives_the_engine_request_and_copies_only_to_its_successor() {
    let t = Temp::new();
    let store = t.store();
    let _hook = native::hooks::install(store.clone(), fake("success"));
    let issue = crate::github_issues::StartedIssue {
        number: 23, title: "Confirm the narrow header".into(),
        url: "https://github.com/acme/locust/issues/23".into(),
    };
    let send = |conversation, explicit| {
        let job = Send {
            teammate: codec(&t, "ask"), conversation, prompt: "Synthetic prompt".into(),
            model: None, effort: None,
        };
        let origin = Origin { as_runtime_command: true, issue: explicit, ..Origin::default() };
        let wire = origin_json(&origin);
        if origin.issue.is_none() {
            assert!(wire.get("issue").is_none(), "plain requests do not synthesize an issue");
        }
        answer(&crate::engine_api::InProcess, &json!({"op":"send", "job": send_json(&job), "origin":wire}))
    };
    let first = send(None, Some(issue.clone()));
    let anchor = first["ok"]["conversationId"].as_str().unwrap_or_else(|| panic!("{first}")).to_owned();
    assert_eq!(crate::github_issues::remembered(&store, &anchor), Some(issue.clone()));
    until("the first turn released the conversation", || !native::owns(&anchor));
    let next = send(Some(anchor.clone()), None);
    assert_eq!(next["ok"]["conversationId"], anchor, "{next}");
    let tip = native::real_tip(&anchor).unwrap();
    assert_ne!(tip, anchor);
    assert_eq!(crate::github_issues::remembered(&store, &tip), Some(issue));
    let other = send(None, None);
    let other = other["ok"]["conversationId"].as_str().unwrap_or_else(|| panic!("{other}"));
    assert_eq!(crate::github_issues::remembered(&store, other), None);
}

#[test]
fn a_window_read_hears_the_engines_memory_change_without_a_second_reader() {
    let t = Temp::new();
    let _guard = native::hooks::install(t.store(), None);
    native::push_memory_changed(crate::people::MemoryChanged {
        by: "fixture".into(), kept: vec!["fixture memory".into()], ..Default::default()
    });
    let ordinary = answer(&crate::engine_api::InProcess, &json!({"op": "reads"}));
    assert!(ordinary["ok"]["memory_changes"].is_null(), "{ordinary}");
    let window = answer(&crate::engine_api::InProcess, &json!({"op": "reads", "memoryChanges": true}));
    assert!(window["ok"]["memory_changes"].as_array().is_some_and(|rows| rows.iter().any(|row| row["by"] == "fixture" && row["kept"] == json!(["fixture memory"]))), "{window}");
    let next = answer(&crate::engine_api::InProcess, &json!({"op": "reads", "memoryChanges": true}));
    assert_eq!(next["ok"]["memory_changes"], json!([]));
}

#[test]
fn checkpoint_mutations_use_the_engines_running_folder_gate() {
    let t = Temp::new();
    let store = t.store();
    let _guard = native::hooks::install(store.clone(), None);
    let folder = t.0.join("work");
    let file = folder.join("note.txt");
    std::fs::write(&file, "before").unwrap();
    let saved = crate::checkpoints::Turn::begin(&store, &folder);
    std::fs::write(&file, "after").unwrap();
    saved.finish(&store, "mission_old").unwrap();
    let active = crate::checkpoints::Turn::begin(&store, &folder);
    for op in ["undo-checkpoint", "put-back-checkpoint"] {
        let said = answer(&crate::engine_api::InProcess, &json!({"op": op, "folder": folder, "mission": "mission_old", "turns": ["mission_old"]}));
        assert_eq!(said["error"], "A turn is still running in this folder.", "{said}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "after");
    }
    drop(active);
    let said = answer(&crate::engine_api::InProcess, &json!({"op": "undo-checkpoint", "folder": folder, "mission": "mission_old"}));
    assert_eq!(said["ok"]["restored"], json!(["note.txt"]), "{said}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "before");
}

// The engine's own output had no limit at all: every start added to one file for good.
#[cfg(unix)]
#[test]
fn a_full_engine_log_is_put_aside_at_the_next_start_and_a_small_one_is_kept() {
    use std::io::Write;
    let t = Temp::new();
    let full = crate::report_problem::MAX_LOG_BYTES as usize;
    let path = t.0.join("engine.log");
    std::fs::write(&path, "one line\n").unwrap();
    engine_log(&t.0).unwrap().write_all(b"another\n").unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "one line\nanother\n", "a small log goes on");
    assert!(!t.0.join("engine.log.1").exists());

    std::fs::write(t.0.join("engine.log.1"), "the oldest").unwrap();
    std::fs::write(&path, vec![b'x'; full]).unwrap();
    engine_log(&t.0).unwrap().write_all(b"the new start\n").unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "the new start\n");
    assert_eq!(std::fs::metadata(t.0.join("engine.log.1")).unwrap().len() as usize, full, "one before it, never more");
}

// An engine's non-answer or malformed successful envelope cannot prove that
// the running agent refused a queued mid-turn handover. The actual client
// must tell its queue owner Unknown, not return these words as an ordinary
// retry. No external service is involved.
#[test]
fn job222_b_a_malformed_steering_answer_is_not_a_refusal() {
    use crate::mid_turn::Given;
    use std::io::{BufRead, Write};
    let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address=listener.local_addr().unwrap();
    let answers=[
        (json!({"ok":"steered"}),Given::Steered),
        (json!({"ok":"already"}),Given::Already),
        (json!({"ok":"refused"}),Given::Refused),
        (json!({"ok":"unknown"}),Given::Unknown),
        (json!({"ok":"new-answer"}),Given::Unknown),
        (json!({"ok":null}),Given::Unknown),
        (json!({"ok":{"answer":"refused"}}),Given::Unknown),
        (json!({"error":"No confirmed reply"}),Given::Unknown),
        (json!({}),Given::Unknown),
    ];
    let words=answers.clone();
    let worker=std::thread::spawn(move ||{
        for (reply,_) in words {
            let (mut socket,_)=listener.accept().unwrap();
            let mut line=String::new();
            std::io::BufReader::new(&mut socket).read_line(&mut line).unwrap();
            let request:Value=serde_json::from_str(&line).unwrap();
            assert_eq!(request["op"],"steer");
            assert_eq!(request["mission"],"m_fixture");
            assert_eq!(request["messageId"],"steer_fixture");
            assert_eq!(request["text"],"Queued words");
            writeln!(socket,"{reply}").unwrap();
        }
    });
    let client=Client::chat_loopback(address);
    // Collect all answers before asserting so a red mutant cannot leave the
    // stand-in waiting forever for a connection that will never be made.
    let got:Vec<_>=answers.iter().map(|_|client.steer_message("m_fixture","Queued words","person","steer_fixture")).collect();
    worker.join().unwrap();
    assert_eq!(got,answers.map(|(_,given)|given));
}

#[test]
fn job223_v2_compare_send_cannot_fall_back_to_an_older_engine(){
    use std::io::{BufRead,Write};
    let t=Temp::new();
    let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address=listener.local_addr().unwrap();
    let owner=std::thread::spawn(move||{
        let (mut socket,_)=listener.accept().unwrap();
        let mut line=String::new();BufReader::new(&mut socket).read_line(&mut line).unwrap();
        let request:Value=serde_json::from_str(&line).unwrap();
        assert_eq!(request["op"],"compare-send");
        assert_eq!(request["origin"]["windowSendId"],"compare_send_v2_cmp_fixture_123");
        writeln!(socket,"{}",json!({"error":"The engine does not know the request compare-send."})).unwrap();
    });
    let client=Client::chat_loopback(address);
    let origin=Origin{window_send_id:Some("compare_send_v2_cmp_fixture_123".into()),..Default::default()};
    let job=Send{teammate:codec(&t,"ask"),conversation:None,prompt:"Synthetic ask".into(),model:None,effort:None};
    assert_eq!(client.send(job,origin).unwrap_err(),"The engine does not know the request compare-send.");
    owner.join().unwrap();
}

/// An engine from before cloud conversations answers "I do not know that": the task is refused, never run on this computer.
#[test]
fn an_older_engine_refuses_a_cloud_task_by_name() {
    use std::io::{BufRead, Write};
    let t = Temp::new();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let owner = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let mut line = String::new();
        BufReader::new(&mut socket).read_line(&mut line).unwrap();
        let request: Value = serde_json::from_str(&line).unwrap();
        writeln!(socket, "{}", json!({"error": format!("The engine does not know the request {}.", request["op"].as_str().unwrap())})).unwrap();
    });
    let job = Send { teammate: codec(&t, "ask"), conversation: None, prompt: "Synthetic task".into(), model: None, effort: None };
    let said = Client::chat_loopback(address).send(job, Origin { codex_cloud: true, ..Default::default() });
    assert_eq!(said.unwrap_err(), "The engine does not know the request codex-cloud-send.");
    owner.join().unwrap();
}

#[test]
fn job223_real_inprocess_compare_refuses_an_unpermitted_marker_before_native_admission(){
    let t=Temp::new();let store=t.store();
    let _hooks=native::hooks::install(store.clone(),fake("success"));
    let origin=Origin{window_send_id:Some("compare_send_v2_cmp_fixture_123".into()),..Default::default()};
    let job=Send{teammate:codec(&t,"ask"),conversation:None,prompt:"Synthetic ask".into(),model:None,effort:None};
    assert_eq!(crate::engine_api::InProcess.send(job,origin).unwrap_err(),crate::compare::UNKNOWN_COMPARISON);
    let dir=store.ledger_dir().unwrap();
    assert!(!dir.exists()||std::fs::read_dir(dir).unwrap().next().is_none());
}
