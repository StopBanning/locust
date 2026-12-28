//! speed-3 row 5: the door, the phone server, the browser tools and the permission bridge wait in `accept` at rest
//! (one accept tried in two seconds, where a 20-25 ms poll tried 80-100), stop promptly (their own wake connection
//! returns the waiting `accept`), and still answer a real connection. Each listener's counts are kept by where it
//! listens, so tests running beside each other in one process never read each other's.
use super::counted::{attempts, running, tcp};
#[cfg(unix)]
use super::counted::unix;
use crate::door::{Caller, Door, Settings};
use crate::phone_host::{PhoneCalls, PhoneListenerFactory, PhoneRequestHandler, PhoneSent, PhoneState, PhoneTurn};
use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
#[cfg(unix)]
use std::os::unix::net::UnixStream;
#[cfg(unix)]
use std::path::Path;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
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

// ---- the permission bridge -----------------------------------------------------------------------------------------

/// The bridge's socket, as its MCP config names it.
#[cfg(unix)]
fn bridge_place(bridge: &crate::runtime::permission_bridge::Bridge) -> String {
    let config: Value = serde_json::from_str(&std::fs::read_to_string(bridge.config()).unwrap()).unwrap();
    unix(Path::new(config["mcpServers"]["locust"]["args"][1].as_str().unwrap()))
}

#[cfg(unix)]
fn bridge() -> crate::runtime::permission_bridge::Bridge {
    crate::runtime::permission_bridge::Bridge::prepare(
        crate::approval::Channel::new(),
        "m_quiet",
        "run_quiet",
        "/tmp",
        Arc::new(AtomicBool::new(false)),
    )
    .unwrap()
}

// Permission bridge listens on a private Unix socket.
#[cfg(unix)]
#[test]
fn the_permission_bridge_waits_for_a_connection() {
    let held = bridge();
    let tried = tries_at_rest(&bridge_place(&held));
    assert!(tried <= 1, "the permission bridge tried {tried} accepts in two seconds at rest");
    drop(held);
}

// Permission bridge listens on a private Unix socket.
#[cfg(unix)]
#[test]
fn the_permission_bridge_stops_at_once() {
    let held = bridge();
    let place = bridge_place(&held);
    assert!(stops_promptly(&place, move || drop(held)), "the bridge did not stop within 200 ms");
}

// ---- the browser tools ---------------------------------------------------------------------------------------------

/// The browser host is installed for the whole process: each browser test runs in a child of its own.
#[cfg(unix)]
fn in_a_child(test: &str) -> bool {
    const CHILD: &str = "LOCUST_QUIET_BROWSER_CHILD";
    if std::env::var_os(CHILD).is_some() {
        crate::browser_tools::install(Arc::new(Mutex::new(Default::default())));
        return true;
    }
    let name = format!("{}::{test}", module_path!().split_once("::").unwrap().1);
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &name, "--nocapture", "--test-threads", "1"])
        .env(CHILD, "1")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    false
}

/// The browser tools' socket for `mission`, as their MCP config names it.
#[cfg(unix)]
fn browser_socket(mission: &str) -> PathBuf {
    PathBuf::from(crate::browser_tools::config(mission).unwrap()["args"][1].as_str().unwrap())
}

#[cfg(unix)]
fn browser(mission: &str) -> crate::browser_tools::Registration {
    let mut command = std::process::Command::new("true");
    crate::browser_tools::Registration::prepare(
        &mut command,
        "claude",
        mission,
        "tm_quiet",
        Path::new("/tmp"),
        crate::approval::Channel::new(),
        Arc::new(AtomicBool::new(false)),
    )
    .unwrap()
    .expect("the browser host is installed")
}

// Browser tools listen on a private Unix socket.
#[cfg(unix)]
#[test]
fn the_browser_tools_wait_for_a_connection_and_still_answer_one() {
    if !in_a_child("the_browser_tools_wait_for_a_connection_and_still_answer_one") {
        return;
    }
    let held = browser("m_quiet_rest");
    let socket = browser_socket("m_quiet_rest");
    let tried = tries_at_rest(&unix(&socket));
    assert!(tried <= 1, "the browser tools tried {tried} accepts in two seconds at rest");
    // A real connection is still answered: a request it cannot read gets an error back.
    let mut stream = UnixStream::connect(&socket).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    stream.write_all(b"not a request\n").unwrap();
    let mut answer = String::new();
    BufReader::new(&stream).read_line(&mut answer).unwrap();
    assert!(answer.contains("\"isError\":true"), "{answer:?}");
    drop(held);
}

// Browser tools listen on a private Unix socket.
#[cfg(unix)]
#[test]
fn the_browser_tools_stop_at_once() {
    if !in_a_child("the_browser_tools_stop_at_once") {
        return;
    }
    let held = browser("m_quiet_stop");
    let place = unix(&browser_socket("m_quiet_stop"));
    assert!(stops_promptly(&place, move || drop(held)), "the browser tools did not stop within 200 ms");
}

/// A listener whose one connection comes after its owner has stopped it: the stop's own wake.
struct WokenOnce {
    stop: Arc<AtomicBool>,
}

impl super::Accepts for WokenOnce {
    type Connection = u32;
    fn accept_one(&self) -> std::io::Result<u32> {
        // The owner stops, then connects to wake the waiting accept: that connection is what accept returns.
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        Ok(7)
    }
    fn place(&self) -> String {
        format!("woken-once-{:p}", self)
    }
}

// accept_until_stopped's promise: "A connection that comes once stopped (the stop's own wake) is dropped unserved".
// My lane check of row 5 served it instead and no test noticed: the door would answer its own wake as a caller.
#[test]
fn the_stops_own_wake_is_dropped_unserved() {
    let stop = Arc::new(AtomicBool::new(false));
    let listener = WokenOnce { stop: stop.clone() };
    let mut served = Vec::new();
    super::accept_until_stopped(&listener, || stop.load(std::sync::atomic::Ordering::SeqCst), super::OnError::End, |c| {
        served.push(c)
    });
    assert!(served.is_empty(), "the stop's own wake is not a caller: {served:?}");
}

/// Its first `accept` fails, as one can when the computer is short of handles; the next brings a caller.
struct FailsOnce {
    tries: std::sync::atomic::AtomicUsize,
}

impl super::Accepts for FailsOnce {
    type Connection = usize;
    fn accept_one(&self) -> std::io::Result<usize> {
        match self.tries.fetch_add(1, std::sync::atomic::Ordering::SeqCst) {
            0 => Err(std::io::Error::other("too many open files")),
            n => Ok(n),
        }
    }
    fn place(&self) -> String {
        format!("fails-once-{:p}", self)
    }
}

// The permission bridge listens this way: one failed connection must not deny every later question of the turn.
#[test]
fn a_failed_accept_does_not_end_a_listener_that_pauses() {
    let listener = FailsOnce { tries: Default::default() };
    let served = std::cell::RefCell::new(Vec::new());
    super::accept_until_stopped(
        &listener,
        || !served.borrow().is_empty(),
        super::OnError::Pause(std::time::Duration::from_millis(1)),
        |c| served.borrow_mut().push(c),
    );
    assert_eq!(served.into_inner(), [1]);
}
