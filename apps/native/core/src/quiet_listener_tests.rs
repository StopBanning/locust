//! speed-3 row 5: the door and the phone server wait in `accept` at rest (one accept tried in two seconds, where a 25 ms
//! poll tried about 80), stop promptly (a wake connection of their own returns the waiting `accept`), and still answer a
//! real connection. Each listener's counts are kept by where it listens, so tests running beside each other in one
//! process never read each other's.
use super::counted::{attempts, running, tcp};
use crate::door::{Caller, Door, Settings};
use crate::phone_host::{PhoneCalls, PhoneListenerFactory, PhoneRequestHandler, PhoneSent, PhoneState, PhoneTurn};
use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

/// How long a listener is left alone to show it rests.
const IDLE: Duration = Duration::from_secs(2);
/// How soon a stopped listener's loop must have ended.
const PROMPT: Duration = Duration::from_millis(200);

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join(format!("locust-quiet-{name}-{}-{}", std::process::id(), crate::invariants::unique_nanos()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Waits up to `limit` for `done`.
fn within(limit: Duration, done: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    while !done() {
        if start.elapsed() > limit {
            return false;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    true
}

/// Waits for the loop listening at `place` to start.
fn started(place: &str) {
    assert!(within(Duration::from_secs(2), || running(place) == 1), "the loop at {place} started");
}

/// Leaves the started loop listening at `place` alone for two seconds and says how many accepts it tried meanwhile,
/// checking it still listens.
fn tries_at_rest(place: &str) -> usize {
    started(place);
    let before = attempts(place);
    std::thread::sleep(IDLE);
    assert_eq!(running(place), 1, "{place} still listens after two seconds at rest");
    attempts(place) - before
}

/// Runs `stop` off this thread and says whether it came back, and the loop at `place` ended, within 200 ms.
fn stops_promptly(place: &str, stop: impl FnOnce() + Send + 'static) -> bool {
    started(place);
    let (done, stopped) = mpsc::channel();
    std::thread::spawn(move || {
        stop();
        let _ = done.send(());
    });
    stopped.recv_timeout(PROMPT).is_ok() && within(PROMPT, || running(place) == 0)
}

// ---- the door ----------------------------------------------------------------------------------------------------

fn door() -> Door {
    let call: Caller = Arc::new(|_: &str, _: &Value| Value::Null);
    Door::with(temp("door"), "/x/locust-native", Arc::new(Mutex::new(Settings::default())), call)
        .with_refusal(Arc::new(|| None))
}

fn door_port(door: &Door) -> u16 {
    let connection: Value = serde_json::from_str(&std::fs::read_to_string(door.connection_path()).unwrap()).unwrap();
    url::Url::parse(connection["url"].as_str().unwrap()).unwrap().port().unwrap()
}

/// The first line of an HTTP answer to `request`, on `port` of this computer.
fn http_status(port: u16, request: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    stream.write_all(request.as_bytes()).unwrap();
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).unwrap();
    line
}

#[test]
fn an_open_door_waits_for_a_connection_and_still_answers_one() {
    let door = door();
    assert!(door.set_enabled(true).settings.enabled);
    let tried = tries_at_rest(&tcp(door_port(&door)));
    assert!(tried <= 1, "the door tried {tried} accepts in two seconds at rest");
    // A real connection is still answered: one without the door's token is refused, by `handle`.
    let status = http_status(door_port(&door), "POST /tools/call HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 0\r\n\r\n");
    assert!(status.starts_with("HTTP/1.1 401"), "{status:?}");
    door.dispose();
}

#[test]
fn a_door_closing_stops_its_listener_at_once() {
    let door = Arc::new(door());
    assert!(door.set_enabled(true).settings.enabled);
    let closing = door.clone();
    assert!(stops_promptly(&tcp(door_port(&door)), move || closing.dispose()), "the door's listener did not stop within 200 ms");
}

// ---- the phone server ----------------------------------------------------------------------------------------------

struct NoCalls;

impl PhoneCalls for NoCalls {
    fn state(&self) -> PhoneState {
        PhoneState { waiting: Vec::new(), conversations: Vec::new(), scout: None }
    }
    fn turns(&self, _mission_id: &str) -> Option<Vec<PhoneTurn>> {
        None
    }
    fn answer_card(&self, _approval_id: &str, _approve: bool) -> bool {
        false
    }
    fn send(&self, _mission_id: &str, _text: &str) -> PhoneSent {
        PhoneSent::Ok
    }
}

fn phone() -> Box<dyn crate::phone_host::PhoneBound> {
    let handler = PhoneRequestHandler::new(
        Arc::new(|| Some("abcdefghijklmnopqrstuvwxyz012345".to_owned())),
        Arc::new(|| "<html>page</html>".to_owned()),
        Arc::new(NoCalls),
        Arc::new(|| 1_000),
    );
    crate::phone_server::TcpPhoneListener.bind(0, Arc::new(handler)).unwrap()
}

#[test]
fn the_phone_server_waits_for_a_connection_and_still_answers_one() {
    let bound = phone();
    let tried = tries_at_rest(&tcp(bound.port()));
    assert!(tried <= 1, "the phone server tried {tried} accepts in two seconds at rest");
    let status = http_status(bound.port(), "GET /api/state HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
    assert!(status.starts_with("HTTP/1.1 "), "the phone server answered: {status:?}");
    bound.stop();
}

#[test]
fn the_phone_server_stops_at_once() {
    let bound = phone();
    let place = tcp(bound.port());
    assert!(stops_promptly(&place, move || bound.stop()), "the phone server did not stop within 200 ms");
}
