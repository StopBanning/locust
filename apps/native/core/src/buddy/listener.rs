//! The buddy's ear: a loopback listener for the hook posts Claude Code makes (`POST /claude/hook`).
//!
//! It listens on 127.0.0.1 only and checks the headers before it reads a body, as Locust's door does: the person's
//! token as a bearer, no `Origin` (a web page), the right method and path. Every accepted request is answered `200`
//! with an empty body before the buddy's own work runs, so the hook's curl never waits on the buddy. A body too big, or
//! not a JSON object, is answered the same way and dropped. The accept loop waits in `accept`: no timer, no poll.
//!
//! The one exception is a hook marked to wait (`hook_setup::HOLD_MARK`) carrying an ask or a question
//! (`answer::holdable`): its reply is held, with an [`Answer`] handed to the buddy, until the buddy sends one, lets it
//! go, or [`HOLD_FOR`] passes. An answer let go, or the time passing, replies empty, which changes nothing in Claude Code.
use crate::door::{bearer, body_length, read_body, read_head, refuse, respond, same};
use crate::quiet_listener::{accept_until_stopped, join_woken, wake_tcp, OnError};
use serde_json::Value;
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The port the buddy asks for first; the hook command in the person's setup names the same one.
pub const DEFAULT_PORT: u16 = 47_615;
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

/// A listener that is up. `stop` ends it and waits for its thread.
pub struct Listening {
    /// The port it really listens on (the system's pick when started on 0).
    pub port: u16,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Listening {
    pub fn stop(mut self) {
        self.stop.store(true, Ordering::SeqCst);
        wake_tcp(self.port);
        if let Some(thread) = self.thread.take() {
            join_woken(thread);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartError {
    /// Another program (usually a second buddy) holds the port.
    InUse,
    Other(String),
}

/// A new bearer token: 64 lowercase hex characters.
pub fn new_token() -> Result<String, String> {
    crate::door::random_hex(32).map_err(|_| "Locust Buddy could not make a secure key. Nothing was started or changed.".into())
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
    let stop = Arc::new(AtomicBool::new(false));
    let (stopping, token, on_event): (_, String, OnEvent) = (stop.clone(), token.to_owned(), Arc::new(on_event));
    let thread = std::thread::Builder::new()
        .name("locust-buddy-listener".into())
        .spawn(move || {
            accept_until_stopped(&listener, || stopping.load(Ordering::SeqCst), OnError::Pause(Duration::from_millis(100)), |(stream, _)| {
                let _ = stream.set_nonblocking(false);
                let (token, on_event) = (token.clone(), on_event.clone());
                let _ = std::thread::Builder::new().name("locust-buddy-hook".into()).spawn(move || handle(stream, &token, on_event.as_ref()));
            });
        })
        .map_err(|e| StartError::Other(e.to_string()))?;
    Ok(Listening { port, stop, thread: Some(thread) })
}

fn handle(mut stream: TcpStream, token: &str, on_event: &(dyn Fn(Value, Option<i32>, Option<Answer>) + Send + Sync)) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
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
        let _ = stream.shutdown(Shutdown::Write);
        return;
    }
    // Answered first: the hook's curl never waits on what the buddy does with the event.
    respond(&mut stream, "200 OK", None);
    let _ = stream.shutdown(Shutdown::Write);
    if let Some(event) = event {
        on_event(event, pid, None);
    }
}

#[cfg(test)]
#[path = "the_buddy_only_listens_to_its_own_hooks_tests.rs"]
mod the_buddy_only_listens_to_its_own_hooks_tests;
