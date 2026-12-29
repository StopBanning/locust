//! The door runs routines through the runner that owns their schedule, hooks and active steps (index.ts's
//! `routines`, `runRoutine`, `routineSteps`, `routineLastStep`). When the window owns the runner but the shared
//! engine owns the outside door, a private callback socket carries just those four operations. The engine does
//! not construct, tick or otherwise compete with the window's runner. A Locust with no offered runner has none.

use crate::{routine_runner::RoutineRunner, store::Store};
use serde_json::{Value, json};
use std::collections::HashMap;
#[cfg(any(unix, test))]
use std::io::{BufRead, BufReader, Read, Write};
#[cfg(unix)]
use std::os::unix::{fs::{OpenOptionsExt, PermissionsExt}, net::{UnixListener, UnixStream}};
use std::path::PathBuf;
#[cfg(unix)]
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
#[cfg(any(unix, test))]
use std::time::Duration;

type Steps = Vec<(String, u64, u64, String)>;
#[cfg(unix)]
const SOCKET: &str = "rt.sock"; // no longer than the existing engine socket
#[cfg(unix)]
const LOCK: &str = "rt.lock";
const UNAVAILABLE: &str = "This Locust does not offer routines to other apps. Nothing was started.";
pub(crate) const UNKNOWN: &str = "Locust's routine runner did not answer. The request was not retried. Check its routine card before trying again.";
#[cfg(any(unix, test))]
const WAIT: Duration = Duration::from_secs(30);
// Twelve values of 4,000 UTF-16 units can each need six JSON bytes (controls), plus escaped keys.
#[cfg(any(unix, test))]
const MAX_REQUEST: u64 = 512 * 1024;
#[cfg(any(unix, test))]
const MAX_REPLY: u64 = 5 * 1024 * 1024;

// An advertisement never owns a runner. The owning runner's registration
// contains the listener and removes only its own entry on retirement.
static RUNNERS: std::sync::LazyLock<Mutex<HashMap<PathBuf, Weak<RoutineRunner>>>> =
    std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

pub(crate) struct Offer {
    root: PathBuf,
    runner: Weak<RoutineRunner>,
    shared: bool,
    _server: Option<Server>,
}

impl Drop for Offer {
    fn drop(&mut self) {
        let mut all = crate::invariants::lock(&RUNNERS);
        if all.get(&self.root).is_some_and(|old| old.ptr_eq(&self.runner)) {
            all.remove(&self.root);
        }
        // The listener is shut down after this guard has gone; its admitted
        // requests may still be unwinding and must not wait for this mutex.
    }
}

fn root_of(store: &Store) -> PathBuf {
    store.root().canonicalize().unwrap_or_else(|_| store.root().to_path_buf())
}

const NOT_OWNER: &str = "Another Locust owns this folder's routines.";

/// Existing in-process callers use the same profile; the window's worker
/// already has its explicit store and uses offer_for instead.
pub fn offer(runner: Arc<RoutineRunner>) {
    let Some(store) = crate::native::store() else { return };
    offer_for(&store, runner);
}

/// Called on an existing routine worker, including a later owner takeover.
pub fn offer_for(store: &Store, runner: Arc<RoutineRunner>) {
    if let Err(why) = offer_in(store, runner, crate::engine_api::shared()) {
        if why != NOT_OWNER { eprintln!("Locust's routine door: {why}"); }
    }
}

fn offer_in(store: &Store, runner: Arc<RoutineRunner>, shared: bool) -> Result<(), String> {
    if !runner.owns_arrivals() {
        // A stale observer can retire its own registration only.
        runner.door_offer.lock().unwrap_or_else(|err| err.into_inner()).take();
        return Err(NOT_OWNER.into());
    }
    let root = root_of(store);
    let mut registration = runner.door_offer.lock().unwrap_or_else(|err| err.into_inner());
    if let Some(held) = registration.as_ref() {
        return if held.root == root && held.shared == shared { Ok(()) }
            else { Err("The routine runner already belongs to another Locust data folder or engine mode.".into()) };
    }
    let mut all = crate::invariants::lock(&RUNNERS);
    if all.get(&root).is_some_and(|old| old.strong_count() != 0) {
        return Err(NOT_OWNER.into());
    }
    // Keep the existing private listener. A failed bind must not advertise
    // a half-started owner. Local mode needs no listener at all.
    let server = if shared { Some(Server::start(store.clone())?) } else { None };
    let weak = Arc::downgrade(&runner);
    all.insert(root.clone(), weak.clone());
    *registration = Some(Offer { root, runner: weak, shared, _server: server });
    Ok(())
}

fn runner_for(store: &Store) -> Option<Arc<RoutineRunner>> {
    let root = root_of(store);
    crate::invariants::lock(&RUNNERS).get(&root).and_then(Weak::upgrade)
}

fn dispatch(store: &Store, runner: &RoutineRunner, request: &Value) -> Result<Value, String> {
    let id = || request["routine"].as_str().filter(|id| crate::ledger::safe_id(id)).ok_or_else(|| "Locust's routine request has no routine id.".to_owned());
    match request["op"].as_str() {
        Some("list") => crate::routines::progress::all(store).map(Value::Array),
        Some("run") => {
            let values = &request["values"];
            // The outside door checked these. Bound them again on the private wire, with no picker or folder choice.
            if !values.is_null() && !values.as_object().is_some_and(|m| m.len() <= 12 && m.iter().all(|(k,v)|
                !k.trim().is_empty() && k.encode_utf16().count() <= 80 && v.as_str().is_some_and(|s| s.encode_utf16().count() <= 4000))) {
                return Err("Locust's routine request has invalid input values.".into());
            }
            runner.run_with_inputs(id()?, None, (!values.is_null()).then_some(values), None)?.map(|begun| Value::String(begun.mission_id))
        }
        Some("steps") => Ok(json!(runner.running().into_iter().map(|p| (p.routine_id, p.step, p.of, p.mission_id)).collect::<Steps>())),
        Some("last") => Ok(json!(crate::routines::progress::last_step(store, id()?)?)),
        _ => Err("Locust's routine runner does not know that request.".into()),
    }
}

/// Both the co-located door and the shared engine's door take this route. The local runner is authoritative
/// if it exists. A request that might have reached a remote runner is never sent to another owner or retried.
fn ask(store: &Store, request: Value) -> Result<Value, String> {
    if let Some(runner) = runner_for(store) {
        return dispatch(store, &runner, &request);
    }
    #[cfg(test)]
    if let Some(addr) = test_remote(store) {
        return ask_remote(|| {
            let stream = tests::connect(addr)?;
            stream.set_read_timeout(Some(WAIT))?;
            stream.set_write_timeout(Some(WAIT))?;
            Ok(stream)
        }, &request);
    }
    #[cfg(unix)]
    {
        ask_remote(|| {
            let stream = UnixStream::connect(root_of(store).join(SOCKET))?;
            stream.set_read_timeout(Some(WAIT))?;
            stream.set_write_timeout(Some(WAIT))?;
            Ok(stream)
        }, &request)
    }
    #[cfg(not(unix))]
    {
        Err(UNAVAILABLE.to_owned())
    }
}

#[cfg(any(unix, test))]
fn ask_remote<S: Read + Write>(connect: impl Fn() -> std::io::Result<S>, request: &Value) -> Result<Value, String> {
    let mut stream = connect().map_err(|_| UNAVAILABLE.to_owned())?;
    exchange(&mut stream, request)
}

/// The saved routines, or why they cannot be listed: a runner that is there and did not answer is not a missing one.
pub(crate) fn list(store: &Store) -> Result<Vec<Value>, String> {
    let listed = ask(store, json!({"op":"list"}))
        .map_err(|why| if why == UNAVAILABLE { crate::door_tools::NO_ROUTINES.to_owned() } else { why })?;
    listed.as_array().cloned().ok_or_else(|| UNKNOWN.to_owned())
}
pub(crate) fn run(store: &Store, routine: &str, values: Option<&Value>) -> Result<String, String> {
    ask(store, json!({"op":"run", "routine":routine, "values":values}))?
        .as_str().map(str::to_owned).ok_or_else(|| UNKNOWN.to_owned())
}
pub(crate) fn steps(store: &Store) -> Steps {
    ask(store, json!({"op":"steps"})).ok().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
}
pub(crate) fn last(store: &Store, routine: &str) -> Result<Option<String>, String> {
    // The door already checked that an owner offers this routine. The shared
    // store is the sole receipt; no remote process-local map or second request.
    crate::routines::progress::last_step(store, routine)
}

#[cfg(any(unix, test))]
fn read_one(input: &mut impl Read, max: u64) -> std::io::Result<Value> {
    // A bounded whole JSON line; a truncated or oversized message never reaches the runner.
    let mut line = Vec::new();
    let n = BufReader::new(input.take(max + 1)).read_until(b'\n', &mut line)?;
    if n as u64 > max || line.last() != Some(&b'\n') {
        return Err(std::io::Error::other("Incomplete routine message."));
    }
    serde_json::from_slice(&line).map_err(std::io::Error::other)
}

#[cfg(any(unix, test))]
fn exchange(stream: &mut (impl Read + Write), request: &Value) -> Result<Value, String> {
    // A failed write may have reached the other side. No retry, even on a dropped reply.
    writeln!(stream, "{request}").map_err(|_| UNKNOWN.to_owned())?;
    let reply = read_one(stream, MAX_REPLY).map_err(|_| UNKNOWN.to_owned())?;
    if let Some(error) = reply["error"].as_str() {
        return Err(error.to_owned());
    }
    reply.get("ok").cloned().ok_or_else(|| UNKNOWN.to_owned())
}

#[cfg(any(unix, test))]
fn serve_one(store: &Store, stream: &mut (impl Read + Write)) {
    serve_one_with(stream, |request| {
        runner_for(store).ok_or_else(|| UNAVAILABLE.to_owned()).and_then(|runner| {
            if request["op"] == "run" {
                crate::door::run_on_routine_owner(store, request)
            } else {
                dispatch(store, &runner, request)
            }
        })
    });
}

#[cfg(any(unix, test))]
fn serve_one_with(
    stream: &mut (impl Read + Write),
    handle: impl FnOnce(&Value) -> Result<Value, String>,
) {
    let Ok(request) = read_one(stream, MAX_REQUEST) else { return };
    // Fail closed: a panicking request is answered as an error, never as allowed.
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| handle(&request)))
        .unwrap_or_else(|_| Err(UNKNOWN.to_owned()));
    let reply = match result { Ok(v) => json!({"ok":v}), Err(why) => json!({"error":why}) };
    let _ = writeln!(stream, "{reply}");
}

#[cfg(unix)]
fn accept_loop(
    listener: UnixListener,
    stopping: Arc<AtomicBool>,
    clear: PathBuf,
    handle: impl Fn(&mut UnixStream),
) {
    for stream in listener.incoming() {
        if stopping.load(Ordering::Acquire) { break; }
        let Ok(mut stream) = stream else { continue };
        let _ = stream.set_read_timeout(Some(WAIT));
        let _ = stream.set_write_timeout(Some(WAIT));
        // No shared listener/registry lock is held across the runner's engine request.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            handle(&mut stream);
        }));
    }
    let _ = std::fs::remove_file(clear);
}

#[cfg(unix)]
struct Server {
    root: PathBuf,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

#[cfg(unix)]
impl Server {
    fn start(store: Store) -> Result<Self, String> {
        let root = root_of(&store);
        let socket = root.join(SOCKET);
        // Same-user-only, only the process holding this data folder's routine-owner lock may
        // unlink a stale listener. The lock stays held until the listener thread actually leaves.
        let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).mode(0o600)
            .open(root.join(LOCK)).map_err(|_| "The routine runner's lock could not be opened.".to_owned())?;
        lock.try_lock().map_err(|_| "Another Locust already offers this folder's routine runner.".to_owned())?;
        let lock = crate::shared_write::Locked::new(lock);
        let _ = std::fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket).map_err(|_| "The routine runner could not listen on its private socket.".to_owned())?;
        if std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600)).is_err() {
            let _ = std::fs::remove_file(&socket);
            return Err("The routine runner's socket could not be made private.".into());
        }
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let clear = socket.clone();
        let thread = std::thread::Builder::new().name("locust-routine-door".into()).spawn(move || {
            let _lock = lock;
            accept_loop(listener, stopping, clear, |stream| serve_one(&store, stream));
        }).map_err(|_| {
            let _ = std::fs::remove_file(socket);
            "The routine runner's listener could not be started.".to_owned()
        })?;
        Ok(Self { root, stop, thread: Some(thread) })
    }
}

#[cfg(unix)]
impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = UnixStream::connect(self.root.join(SOCKET));
        if let Some(thread) = self.thread.take()
            && thread.thread().id() != std::thread::current().id()
        { let _ = thread.join(); }
    }
}

#[cfg(not(unix))]
struct Server;

#[cfg(not(unix))]
impl Server {
    fn start(_store: Store) -> Result<Self, String> {
        Err(UNAVAILABLE.to_owned())
    }
}

#[cfg(test)]
static TCP_TESTS: std::sync::LazyLock<Mutex<HashMap<PathBuf, std::net::SocketAddr>>> = std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));
#[cfg(test)]
fn test_remote(store: &Store) -> Option<std::net::SocketAddr> {
    crate::invariants::lock(&TCP_TESTS).get(&root_of(store)).copied()
}
#[cfg(test)]
pub(crate) fn test_remote_at(store: &Store, addr: std::net::SocketAddr) {
    assert!(addr.ip().is_loopback());
    crate::invariants::lock(&TCP_TESTS).insert(root_of(store), addr);
}
#[cfg(test)]
pub(crate) fn test_serve_one(store: &Store, stream: &mut std::net::TcpStream) {
    stream.set_read_timeout(Some(WAIT)).unwrap();
    stream.set_write_timeout(Some(WAIT)).unwrap();
    serve_one(store, stream);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job258_f2415_the_local_offer_follows_the_arrival_owner() {
        use crate::routine_runner::Host;
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!("routine-owner-{}-{}", std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let store = Store::new(root.join("native"), root.join("electron")).unwrap();
        std::fs::create_dir_all(store.electron()).unwrap();
        std::fs::write(store.electron().join("routines.json"), br#"{"schemaVersion":1,"routines":[]}"#).unwrap();
        let first_host = Arc::new(crate::routine_host::LiveHost::new(store.clone(), chrono::Utc::now()));
        let second_host = Arc::new(crate::routine_host::LiveHost::new(store.clone(), chrono::Utc::now()));
        let first = Arc::new(RoutineRunner::new(Arc::new(crate::routines::progress::StoreRoutines(store.clone())), first_host.clone()));
        let second = Arc::new(RoutineRunner::new(Arc::new(crate::routines::progress::StoreRoutines(store.clone())), second_host.clone()));

        assert!(first_host.arrival_owner());
        offer_in(&store, first.clone(), false).unwrap();
        assert!(Arc::ptr_eq(&runner_for(&store).unwrap(), &first));
        assert_eq!(list(&store).unwrap(), Vec::<Value>::new());
        assert!(!second_host.arrival_owner());
        assert!(offer_in(&store, second.clone(), false).is_err(), "the observer cannot advertise itself");
        assert!(Arc::ptr_eq(&runner_for(&store).unwrap(), &first), "the observer cannot withdraw the actual owner's offer");
        let old = Arc::downgrade(&first);
        drop(first);
        drop(first_host);
        assert!(old.upgrade().is_none(), "advertising must not keep a closed window's runner and lease alive");
        assert!(runner_for(&store).is_none(), "the old local offer is withdrawn");
        assert!(second_host.arrival_owner(), "the observer can take ownership after the owner goes");
        offer_in(&store, second.clone(), false).unwrap();
        assert!(Arc::ptr_eq(&runner_for(&store).unwrap(), &second));
        assert_eq!(list(&store).unwrap(), Vec::<Value>::new());
        drop(second);
        drop(second_host);
        assert!(runner_for(&store).is_none());
        let _ = std::fs::remove_dir_all(root);
    }

    /// The stand-in owner's own connection, kept here so the network list holds only what the app itself opens.
    pub(super) fn connect(address: std::net::SocketAddr) -> std::io::Result<std::net::TcpStream> {
        std::net::TcpStream::connect(address)
    }

    /// A dropped reply is not a refusal to start: a request can reach the owner and change its
    /// state before the connection goes away. Keep the original ask to a single wire request.
    #[test]
    fn a_remote_routine_run_whose_reply_was_lost_is_not_retried() {
        let base = std::env::temp_dir().join(format!("routine-wire-{}", crate::invariants::unique_nanos()));
        std::fs::create_dir_all(&base).unwrap();
        let store = Store::new(base.join("native"), base.join("electron")).unwrap();
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        test_remote_at(&store, listener.local_addr().unwrap());
        let (seen_tx, seen_rx) = std::sync::mpsc::channel();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let request = read_one(&mut stream, MAX_REQUEST).unwrap();
            seen_tx.send(request).unwrap();
            // It may already have started. Close before the reply, then accept any duplicate
            // connections without making the caller wait out a read timeout.
            drop(stream);
            listener.set_nonblocking(true).unwrap();
            loop {
                if let Ok((mut again, _)) = listener.accept() {
                    again.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                    seen_tx.send(read_one(&mut again, MAX_REQUEST).unwrap()).unwrap();
                }
                if done_rx.try_recv().is_ok() { break; }
                std::thread::yield_now();
            }
        });
        let answer = run(&store, "routine_one", Some(&json!({"topic":"One"})));
        done_tx.send(()).unwrap();
        server.join().unwrap();
        assert_eq!(answer, Err(UNKNOWN.to_owned()));
        assert_eq!(seen_rx.try_iter().collect::<Vec<_>>(), vec![json!({"op":"run", "routine":"routine_one", "values":{"topic":"One"}})]);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn a_routine_runner_that_did_not_answer_is_not_a_missing_one() {
        let base = std::env::temp_dir().join(format!("routine-list-{}", crate::invariants::unique_nanos()));
        std::fs::create_dir_all(&base).unwrap();
        let store = Store::new(base.join("native"), base.join("electron")).unwrap();
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        test_remote_at(&store, listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            read_one(&mut stream, MAX_REQUEST).unwrap();
        });
        assert_eq!(list(&store), Err(UNKNOWN.to_owned()));
        server.join().unwrap();
        // Nobody listens on port 1. The port the listener just gave back can go to another test at once.
        test_remote_at(&store, ([127, 0, 0, 1], 1).into());
        assert_eq!(list(&store), Err(crate::door_tools::NO_ROUTINES.to_owned()));
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn a_private_routine_message_must_be_complete_and_bounded() {
        let read = |text: &[u8], max| read_one(&mut &*text, max);
        assert_eq!(read(b"{\"op\":\"list\"}\n", 32).unwrap(), json!({"op":"list"}));
        assert!(read(b"{\"op\":\"run\"}", 32).is_err());
        assert!(read(b"{\"op\":\"list\"}\n", 8).is_err());
        assert!(read(b"not-json\n", 32).is_err());
        let values: serde_json::Map<String, Value> = (0..12).map(|i| (format!("k{i}"), json!("\u{001f}".repeat(4000)))).collect();
        let request = json!({"op":"run", "values":values});
        assert_eq!(read_one(&mut format!("{request}\n").as_bytes(), MAX_REQUEST).unwrap(), request);
    }

    /// The native engine's socket convention is private and owned under a lock. No process can
    /// unlink the first window's live socket; dropping the owner releases it for another window.
    // The routine callback server uses a private 0600 Unix socket.
    #[cfg(unix)]
    #[test]
    fn the_routine_socket_is_private_and_only_its_owner_may_replace_it() {
        let root = crate::invariants::socket_dir("rt").unwrap();
        let store = Store::new(root.join("n"), root.join("e")).unwrap();
        std::fs::create_dir_all(store.root()).unwrap();
        let first = Server::start(store.clone()).unwrap();
        let socket = store.root().join(SOCKET);
        assert!(socket.as_os_str().len() <= 103);
        assert_eq!(std::fs::metadata(&socket).unwrap().permissions().mode() & 0o777, 0o600);
        assert!(Server::start(store.clone()).is_err());
        assert!(socket.exists());
        drop(first);
        assert!(!socket.exists());
        let second = Server::start(store.clone()).unwrap();
        drop(second);
        assert!(!socket.exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[cfg(unix)]
    #[test]
    fn a_panicking_request_fails_closed_and_keeps_the_routine_door_serving() {
        use std::sync::atomic::AtomicUsize;

        let root = crate::invariants::socket_dir("rt-panic").unwrap();
        let socket = root.join(SOCKET);
        let listener = UnixListener::bind(&socket).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let clear = socket.clone();
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_bg = calls.clone();
        let worker = std::thread::spawn(move || {
            accept_loop(listener, stopping, clear, move |stream| {
                if calls_bg.fetch_add(1, Ordering::SeqCst) == 1 {
                    panic!("boom directly in accept handler");
                }
                serve_one_with(stream, |request| {
                    if request["op"] == "boom" {
                        panic!("boom in routine door request");
                    }
                    Ok(json!(["still-up"]))
                });
            });
        });

        let mut first = UnixStream::connect(&socket).unwrap();
        first.set_read_timeout(Some(Duration::from_millis(800))).unwrap();
        let first_reply = exchange(&mut first, &json!({"op": "boom"}));
        assert_eq!(first_reply, Err(UNKNOWN.to_owned()), "panicking request must fail closed");

        let mut second = UnixStream::connect(&socket).unwrap();
        second.set_read_timeout(Some(Duration::from_millis(800))).unwrap();
        let second_reply = exchange(&mut second, &json!({"op": "list"}));
        assert_eq!(second_reply, Err(UNKNOWN.to_owned()), "dropped panicking handler must fail closed");

        let mut third = UnixStream::connect(&socket).unwrap();
        third.set_read_timeout(Some(Duration::from_millis(800))).unwrap();
        let third_reply = exchange(&mut third, &json!({"op": "list"}));
        assert_eq!(third_reply, Ok(json!(["still-up"])), "routine door must keep serving after panics");

        stop.store(true, Ordering::Release);
        let _ = UnixStream::connect(&socket);
        worker.join().unwrap();
        assert!(!socket.exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn serve_one_with_writes_error_reply_on_panic_and_serves_next_request() {
        struct Duplex {
            input: std::io::Cursor<Vec<u8>>,
            output: Vec<u8>,
        }
        impl Read for Duplex {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                self.input.read(buf)
            }
        }
        impl Write for Duplex {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                self.output.write(buf)
            }
            fn flush(&mut self) -> std::io::Result<()> {
                self.output.flush()
            }
        }

        let mut first = Duplex {
            input: std::io::Cursor::new(b"{\"op\":\"boom\"}\n".to_vec()),
            output: Vec::new(),
        };
        serve_one_with(&mut first, |_| panic!("boom directly in serve_one_with"));
        let first_reply: Value = serde_json::from_slice(&first.output)
            .expect("serve_one_with must write a JSON error reply on panic");
        assert_eq!(first_reply, json!({"error": UNKNOWN}));

        let mut second = Duplex {
            input: std::io::Cursor::new(b"{\"op\":\"list\"}\n".to_vec()),
            output: Vec::new(),
        };
        serve_one_with(&mut second, |_| Ok(json!(["still-serving"])));
        let second_reply: Value = serde_json::from_slice(&second.output).unwrap();
        assert_eq!(second_reply, json!({"ok": ["still-serving"]}));
    }
}

