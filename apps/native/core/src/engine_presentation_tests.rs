//! A held reply is not an empty engine. The real Client reader is the sole
//! presentation reader; the test drives the other side of its wire.
use super::*;
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{self, Receiver};
use std::thread;

const LIMIT: Duration = Duration::from_secs(30);

// These replies also populate the existing process-wide approval-word
// cache. Keep that cache out of other tests' shared process, as the older
// card-wire witnesses do.
fn isolated(name: &str) -> bool {
    const CHILD: &str = "LOCUST_PRESENTATION_WIRE_CHILD";
    if std::env::var_os(CHILD).is_some() { return true; }
    let name = format!("{}::{name}", module_path!());
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name.split_once("::").unwrap().1, "--test-threads=1"])
        .env(CHILD, "1").output().unwrap();
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(result.status.success() && stdout.contains("1 passed"), "{stdout}");
    false
}

struct Wire {
    next: Receiver<(Value, TcpStream)>,
    window: Arc<Client>,
    wakes: Receiver<()>,
    stop: mpsc::Sender<()>,
}
impl Drop for Wire {
    fn drop(&mut self) { let _ = self.stop.send(()); }
}
impl Wire {
    fn new(every: Duration) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (tx, next) = mpsc::channel();
        let mut client = Client::with(PathBuf::new(), None, every);
        Arc::get_mut(&mut client.inner).unwrap().test_address = Some(address);
        let window = Arc::new(client);
        let (wake, wakes) = mpsc::channel();
        *crate::invariants::lock(&window.inner.wake) = Some(Arc::new(move || { let _ = wake.send(()); }));
        let (stop, stopped) = mpsc::channel();
        listener.set_nonblocking(true).unwrap();
        thread::spawn(move || loop {
            match listener.accept() {
                Ok((mut socket, _)) => {
                    // On a Mac an accepted socket takes the listener's non-blocking mode with it.
                    socket.set_nonblocking(false).unwrap();
                    socket.set_read_timeout(Some(LIMIT)).unwrap();
                    let mut line = String::new();
                    BufReader::new(&mut socket).read_line(&mut line).unwrap();
                    if tx.send((serde_json::from_str(&line).unwrap(), socket)).is_err() { break; }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    // Only the fixture's accept is polled; the test's
                    // assertions wait on the real request and wake channels.
                    if stopped.recv_timeout(Duration::from_millis(2)).is_ok() { break; }
                }
                Err(e) => panic!("{e}"),
            }
        });
        Self { next, window, wakes, stop }
    }
    fn request(&self, op: &str) -> TcpStream {
        let (request, socket) = self.next.recv_timeout(LIMIT).expect("the reader asked");
        assert_eq!(request["op"], op);
        socket
    }
    fn notice(&self) { self.wakes.recv_timeout(LIMIT).expect("the answer woke the window"); }
}

fn reply(mut socket: TcpStream, value: Value) {
    writeln!(socket, "{}", value).unwrap();
}

fn snapshot(mission: &str) -> Value {
    json!({"running":[mission], "running_checks":[[mission,"Check"]],
        "waiting":[{"approvalId":"approval_fixture","missionId":mission,
        "runtime":"codex","kind":"file-change","detail":"Waiting for an answer"}],
        "mid_turn":[mission],"end_unsaid":[],"end_carried":[]})
}

#[test]
fn the_first_presentation_read_returns_unknown_while_one_reader_is_held() {
    if !isolated("the_first_presentation_read_returns_unknown_while_one_reader_is_held") { return; }
    let w = Wire::new(Duration::from_secs(3600));
    let client = Arc::clone(&w.window);
    let (done, heard) = mpsc::channel();
    thread::spawn(move || { done.send(client.presentation_snapshot().is_none()).unwrap(); });
    let held = w.request("reads");
    assert!(heard.recv_timeout(LIMIT).expect("paint waited for the held first answer"));
    for _ in 0..20 {
        assert!(w.window.presentation_snapshot().is_none(), "unknown never means an empty answer");
    }
    assert!(w.next.try_recv().is_err(), "one held reader, not another socket per paint");
    reply(held, json!({"ok":snapshot("mission_fixture")}));
    w.notice();
    let known = w.window.presentation_snapshot().unwrap();
    assert_eq!(known.running, ["mission_fixture"]);
    assert_eq!(known.checks[0].1, "Check");
    assert_eq!(known.waiting[0].detail, "Waiting for an answer");
    assert!(known.takes_mid_turn("mission_fixture"));
    assert!(Arc::ptr_eq(&known, &w.window.presentation_snapshot().unwrap()));
    assert!(w.wakes.try_recv().is_err());
    assert!(w.next.try_recv().is_err(), "no second reader took a connection");
}

#[test]
fn a_change_during_a_held_first_reply_does_not_publish_it_but_delivers_its_notice() {
    if !isolated("a_change_during_a_held_first_reply_does_not_publish_it_but_delivers_its_notice") { return; }
    let w = Wire::new(Duration::from_millis(20));
    assert!(w.window.presentation_snapshot().is_none());
    let held = w.request("reads");
    let client = Arc::clone(&w.window);
    let stop = thread::spawn(move || client.stop("mission_old"));
    reply(w.request("stop"), json!({"ok":"Stop requested"}));
    assert_eq!(stop.join().unwrap().as_deref(), Ok("Stop requested"));
    let mut stale = snapshot("mission_old");
    stale["room_notices"] = json!([{"roomId":"room_fixture","roomName":"Room","message":"A receipt"}]);
    reply(held, json!({"ok":stale}));
    w.notice();
    assert!(w.window.presentation_snapshot().is_none(), "the reply began before Stop");
    assert_eq!(w.window.presentation_room_notices()[0].message, "A receipt");
    assert!(w.window.presentation_room_notices().is_empty());
    // The SAME reader asks again on its ordinary cadence.
    reply(w.request("reads"), json!({"ok":snapshot("mission_new")}));
    w.notice();
    assert_eq!(w.window.presentation_snapshot().unwrap().running, ["mission_new"]);
    assert!(w.window.presentation_room_notices().is_empty());
}

#[test]
fn a_failed_or_invalidated_answer_wakes_once_on_unknown_and_once_on_recovery() {
    if !isolated("a_failed_or_invalidated_answer_wakes_once_on_unknown_and_once_on_recovery") { return; }
    let w = Wire::new(Duration::from_millis(20));
    assert!(w.window.presentation_snapshot().is_none());
    reply(w.request("reads"), json!({"ok":snapshot("mission_fixture")}));
    w.notice();
    let known = w.window.presentation_snapshot().unwrap();
    for _ in 0..2 {
        reply(w.request("reads"), json!({"error":"The engine is unavailable."}));
    }
    w.notice();
    assert!(w.wakes.try_recv().is_err(), "repeated unknown only wakes once");
    assert!(w.window.presentation_snapshot().is_none());
    assert_eq!(known.running, ["mission_fixture"], "the caller can retain the real last answer");
    reply(w.request("reads"), json!({"ok":snapshot("mission_fixture")}));
    w.notice();
    assert!(w.window.presentation_snapshot().unwrap().owns("mission_fixture"));
    let client = Arc::clone(&w.window);
    let stop = thread::spawn(move || client.stop("mission_fixture"));
    let mut next_read = None;
    loop {
        let (request, socket) = w.next.recv_timeout(LIMIT).unwrap();
        if request["op"] == "stop" { reply(socket, json!({"ok":"Stop requested"})); break; }
        assert_eq!(request["op"], "reads");
        assert!(next_read.replace(socket).is_none(), "only one reader while a read is held");
    }
    stop.join().unwrap().unwrap();
    w.notice();
    assert!(w.window.presentation_snapshot().is_none());
    assert!(w.wakes.try_recv().is_err());
}

#[test]
fn an_old_generation_never_erases_a_new_answer_or_restores_its_card_words() {
    if !isolated("an_old_generation_never_erases_a_new_answer_or_restores_its_card_words") { return; }
    let client = Client::chat_loopback("127.0.0.1:1".parse().unwrap());
    client.inner.changes.store(1, Ordering::Relaxed);
    let mut new = snapshot("mission_new");
    new["waiting"][0]["approvalId"] = json!("approval_generation_fixture");
    new["waiting"][0]["askedAgain"] = json!("New reason");
    client.inner.accept_reads(1, &new);
    let mut old = snapshot("mission_old");
    old["waiting"][0]["approvalId"] = json!("approval_generation_fixture");
    old["waiting"][0]["askedAgain"] = json!("Old reason");
    client.inner.accept_reads(0, &old);
    client.inner.failed_read(0);
    assert_eq!(crate::invariants::lock(&client.inner.reads).as_ref().unwrap().running, ["mission_new"]);
    assert_eq!(crate::approval::asked_again_of("approval_generation_fixture").as_deref(), Some("New reason"));
}

#[test]
fn the_local_owner_has_an_explicit_presentation_answer() {
    const CHILD: &str = "LOCUST_PRESENTATION_LOCAL_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "engine_process::presentation_tests::the_local_owner_has_an_explicit_presentation_answer", "--test-threads=1"])
            .env(CHILD, "1").output().unwrap();
        assert!(child.status.success(), "{}", String::from_utf8_lossy(&child.stdout));
        return;
    }
    let api: &dyn EngineApi = &InProcess;
    let snapshot = api.presentation_snapshot().expect("local memory has a known answer");
    assert_eq!(snapshot.running, api.running());
    assert_eq!(snapshot.checks, api.running_checks());
    assert_eq!(snapshot.end_attention, Some(api.end_attention_state()));
}

#[test]
fn job217_the_ledger_failure_receipt_is_distinct_from_an_unknown_answer() {
    let (old, _) = decode_reads(&json!({"running":[]}));
    assert!(old.ledger_failures.is_none());
    let (known, _) = decode_reads(&json!({"running":[], "ledger_failures":{"m_synthetic":"The record refused a write."}}));
    assert_eq!(known.ledger_failures.as_ref().unwrap()["m_synthetic"], "The record refused a write.");
    assert!(!known.same_presentation(&old));
    let (empty, _) = decode_reads(&json!({"running":[], "ledger_failures":{}}));
    assert!(empty.ledger_failures.as_ref().unwrap().is_empty());
    assert!(!old.same_presentation(&empty));
    let (bad, _) = decode_reads(&json!({"running":[], "ledger_failures":"wrong"}));
    assert!(bad.ledger_failures.is_none());
}

// The existing reader is the only owner of this presentation field. Its
// content (including known-empty vs old/unknown) decides the same key.
#[test]
fn job219_live_mission_ids_are_an_optional_exact_field_on_the_existing_read() {
    let (old, _) = decode_reads(&json!({"running":["anchor","tip"]}));
    assert!(old.live_mission_ids.is_none());
    let (known, _) = decode_reads(&json!({"running":["anchor","tip"],"live_mission_ids":["tip"]}));
    assert_eq!(known.live_mission_ids, Some(vec!["tip".into()]));
    assert!(!known.same_presentation(&old));
    let (malformed, _) = decode_reads(&json!({"running":["anchor","tip"],"live_mission_ids":["tip",42]}));
    assert!(malformed.live_mission_ids.is_none(), "a malformed field isn't a partial known answer");
    let (empty, _) = decode_reads(&json!({"running":["anchor","tip"],"live_mission_ids":[]}));
    assert_eq!(empty.live_mission_ids, Some(Vec::<String>::new()));
    assert!(!empty.same_presentation(&old));
    assert!(!known.same_presentation(&empty));
}

#[test]
fn job219_the_owner_read_sends_the_known_empty_exact_live_missions_field() {
    if !isolated("job219_the_owner_read_sends_the_known_empty_exact_live_missions_field") { return; }
    let reply = answer(&InProcess, &json!({"op":"reads"}));
    assert_eq!(reply["ok"]["live_mission_ids"], json!([]), "the actual reads answer carries an explicit known empty list");
    let (decoded, _) = decode_reads(&reply["ok"]);
    assert_eq!(decoded.live_mission_ids, Some(Vec::<String>::new()));
}
