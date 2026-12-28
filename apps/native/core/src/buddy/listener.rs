//! The buddy's ear: it hears the hook posts Claude Code makes (`POST /claude/hook`).
//!
//! They come over a private line: a Unix socket in a folder only this person's account can open ([`socket_beside`]). A
//! port on 127.0.0.1 can be taken by any program on the computer while no buddy runs, and that program's answer to an
//! ask would count as the person's. A port is still listened on for hooks an older buddy set up ([`start_holding`]),
//! until they are updated.
//!
//! The headers are checked before a body is read, as Locust's door does: the person's token as a bearer, no `Origin` (a
//! web page), the right method and path. Every accepted request is answered `200` with an empty body before the
//! buddy's own work runs, so the hook's curl never waits on the buddy. A body too big, or not a JSON object, is
//! answered the same way and dropped. The accept loop waits in `accept`: no timer, no poll.
//!
//! The one exception is a hook marked to wait (`hook_setup::HOLD_MARK`) carrying an ask or a question
//! (`answer::holdable`): its reply is held, with an [`Answer`] handed to the buddy, until the buddy sends one, lets it
//! go, or [`HOLD_FOR`] passes. An answer let go, or the time passing, replies empty, which changes nothing in Claude Code.
use crate::door::{bearer, body_length, read_body, read_head, refuse, respond, same, Wire};
use crate::quiet_listener::{accept_until_stopped, join_woken, wake_tcp, Accepts, OnError};
use serde_json::Value;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The one path the hooks post to.
pub const PATH: &str = "/claude/hook";
/// The largest hook body read; anything over is answered and dropped.
pub const BODY_LIMIT: usize = 1024 * 1024;

/// How long a held reply waits for the bubble: a little less than the hook's curl allows, so the reply gets back.
pub const HOLD_FOR: Duration = Duration::from_secs(super::hook_setup::HOLD_CURL_S - 10);

type OnEvent = Arc<dyn Fn(Value, Option<i32>, Option<Answer>) + Send + Sync>;

/// The way back to one held hook: send its reply, or drop it to reply empty.
#[derive(Debug)]
pub struct Answer(std::sync::mpsc::Sender<String>);

impl Answer {
    /// An answer and the end that hears it: what the listener makes for each held hook, and what tests stand in with.
    pub fn channel() -> (Answer, std::sync::mpsc::Receiver<String>) {
        let (tx, rx) = std::sync::mpsc::channel();
        (Answer(tx), rx)
    }

    /// Replies to the hook with `body`, the JSON Claude Code reads as the hook's output. A hook that already let go
    /// (curl gave up, the person answered in Claude Code and it moved on) simply never reads it.
    pub fn send(self, body: String) {
        let _ = self.0.send(body);
    }
}

/// Where a listener is, for its stop to wake it.
enum Place {
    Port(u16),
    /// The socket, and the lock that keeps a second buddy off it. A stop lets it go at once; otherwise it goes with this
    /// process, however it ends.
    #[cfg(unix)]
    Socket(PathBuf, #[allow(dead_code)] crate::shared_write::Locked),
}

/// A listener that is up. `stop` ends it and waits for its thread.
pub struct Listening {
    /// The port it really listens on (the system's pick when started on 0); 0 on the private line.
    pub port: u16,
    place: Place,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Listening {
    pub fn stop(mut self) {
        self.stop.store(true, Ordering::SeqCst);
        match &self.place {
            Place::Port(port) => wake_tcp(*port),
            #[cfg(unix)]
            Place::Socket(path, _) => crate::quiet_listener::wake_unix(path),
        }
        if let Some(thread) = self.thread.take() {
            join_woken(thread);
        }
        #[cfg(unix)]
        if let Place::Socket(path, _) = &self.place {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartError {
    /// A second buddy has the private line, or another program the port.
    InUse,
    Other(String),
}

/// A new bearer token: 64 lowercase hex characters.
pub fn new_token() -> Result<String, String> {
    crate::door::random_hex(32).map_err(|_| "Locust Buddy could not make a secure key. Nothing was started or changed.".into())
}

/// Where the private line is, from the hooks' header file: a folder of its own beside it.
pub fn socket_beside(header_file: &Path) -> PathBuf {
    header_file.parent().unwrap_or(Path::new("")).join("buddy-line").join("hook")
}

/// Listens on `127.0.0.1:port` and calls `on_event` with each accepted hook's JSON and the `X-Claude-Pid` header.
/// Every reply is empty: nothing is ever held.
pub fn start(port: u16, token: &str, on_event: impl Fn(Value, Option<i32>) + Send + Sync + 'static) -> Result<Listening, StartError> {
    start_holding(port, token, move |event, pid, _answer| on_event(event, pid))
}

/// As [`start`], and a hook marked to wait with an ask or a question comes with the [`Answer`] that replies to it.
pub fn start_holding(port: u16, token: &str, on_event: impl Fn(Value, Option<i32>, Option<Answer>) + Send + Sync + 'static) -> Result<Listening, StartError> {
    let listener = TcpListener::bind(("127.0.0.1", port)).map_err(|e| match e.kind() {
        std::io::ErrorKind::AddrInUse => StartError::InUse,
        _ => StartError::Other(e.to_string()),
    })?;
    let port = listener.local_addr().map_err(|e| StartError::Other(e.to_string()))?.port();
    let (stop, thread) = hear(listener, token, on_event)?;
    Ok(Listening { port, place: Place::Port(port), stop, thread: Some(thread) })
}

/// Listens on the private line at `socket`, making its folder for this account alone.
#[cfg(unix)]
pub fn start_private(socket: &Path, token: &str, on_event: impl Fn(Value, Option<i32>, Option<Answer>) + Send + Sync + 'static) -> Result<Listening, StartError> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let other = |e: std::io::Error| StartError::Other(e.to_string());
    let folder = socket.parent().filter(|folder| !folder.as_os_str().is_empty()).ok_or_else(|| StartError::Other("it has no folder".into()))?;
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(folder).map_err(other)?;
    if !std::fs::symlink_metadata(folder).map_err(other)?.is_dir() {
        return Err(StartError::Other(format!("{} is a link to another folder", folder.display())));
    }
    // Also a folder that was there before; another account's cannot be changed, which ends it here.
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700)).map_err(other)?;
    let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(socket.with_extension("lock")).map_err(other)?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => return Err(StartError::InUse),
        Err(std::fs::TryLockError::Error(e)) => return Err(other(e)),
    }
    let lock = crate::shared_write::Locked::new(lock);
    // With the lock held, a socket still there is one a buddy left behind when it was ended.
    match std::fs::remove_file(socket) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(other(e)),
        _ => {}
    }
    let listener = std::os::unix::net::UnixListener::bind(socket).map_err(other)?;
    let (stop, thread) = hear(listener, token, on_event)?;
    Ok(Listening { port: 0, place: Place::Socket(socket.to_owned(), lock), stop, thread: Some(thread) })
}

#[cfg(not(unix))]
pub fn start_private(_socket: &Path, _token: &str, _on_event: impl Fn(Value, Option<i32>, Option<Answer>) + Send + Sync + 'static) -> Result<Listening, StartError> {
    Err(StartError::Other("the buddy cannot listen to Claude Code on this system yet".into()))
}

type Hearing = (Arc<AtomicBool>, std::thread::JoinHandle<()>);

/// Hands each connection's hook to `on_event`, on a thread of its own, until stopped.
fn hear<W, A>(listener: impl Accepts<Connection = (W, A)> + Send + 'static, token: &str, on_event: impl Fn(Value, Option<i32>, Option<Answer>) + Send + Sync + 'static) -> Result<Hearing, StartError>
where
    W: Wire + Send + 'static,
{
    let stop = Arc::new(AtomicBool::new(false));
    let (stopping, token, on_event): (_, String, OnEvent) = (stop.clone(), token.to_owned(), Arc::new(on_event));
    let thread = std::thread::Builder::new()
        .name("locust-buddy-listener".into())
        .spawn(move || {
            accept_until_stopped(&listener, || stopping.load(Ordering::SeqCst), OnError::Pause(Duration::from_millis(100)), |(stream, _)| {
                let (token, on_event) = (token.clone(), on_event.clone());
                let _ = std::thread::Builder::new().name("locust-buddy-hook".into()).spawn(move || handle(stream, &token, on_event.as_ref()));
            });
        })
        .map_err(|e| StartError::Other(e.to_string()))?;
    Ok((stop, thread))
}

fn handle(mut stream: impl Wire, token: &str, on_event: &(dyn Fn(Value, Option<i32>, Option<Answer>) + Send + Sync)) {
    stream.wait_at_most(Duration::from_secs(10));
    let started = Instant::now();
    let Some(request) = read_head(&mut stream) else {
        respond(&mut stream, "400 Bad Request", None);
        return;
    };
    let supplied = bearer(&request);
    if !same(supplied, token) {
        refuse(&mut stream, "401 Unauthorized");
        return;
    }
    if request.header("origin").is_some() || request.method != "POST" || request.path != PATH {
        refuse(&mut stream, "403 Forbidden");
        return;
    }
    let marked_to_wait = request.header("x-locust-buddy-hold").is_some_and(|v| v.trim() == "1");
    let pid = request.header("x-claude-pid").and_then(|p| p.parse::<i32>().ok()).filter(|p| *p > 0);
    // Decided from the header, before any body is read: a body over the limit is answered and dropped.
    let Some(length) = body_length(&request, BODY_LIMIT) else {
        refuse(&mut stream, "200 OK");
        return;
    };
    let Some(body) = read_body(&mut stream, request.rest, length, started) else {
        respond(&mut stream, "200 OK", None);
        return;
    };
    let event = serde_json::from_slice::<Value>(&body).ok().filter(Value::is_object);
    let wait = marked_to_wait && event.as_ref().is_some_and(super::answer::holdable);
    if let (true, Some(event)) = (wait, event.clone()) {
        let (tx, rx) = std::sync::mpsc::channel();
        on_event(event, pid, Some(Answer(tx)));
        let reply = rx.recv_timeout(HOLD_FOR).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok());
        respond(&mut stream, "200 OK", reply.as_ref());
        stream.end_writing();
        return;
    }
    // Answered first: the hook's curl never waits on what the buddy does with the event.
    respond(&mut stream, "200 OK", None);
    stream.end_writing();
    if let Some(event) = event {
        on_event(event, pid, None);
    }
}

#[cfg(all(test, unix))]
#[path = "nobody_else_can_answer_for_the_person_tests.rs"]
mod nobody_else_can_answer_for_the_person_tests;

#[cfg(test)]
#[path = "the_buddy_only_listens_to_its_own_hooks_tests.rs"]
mod the_buddy_only_listens_to_its_own_hooks_tests;
