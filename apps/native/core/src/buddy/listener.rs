//! The buddy's ear: a loopback listener for the hook posts Claude Code makes (`POST /claude/hook`).
//!
//! It listens on 127.0.0.1 only and checks the headers before it reads a body, as Locust's door does: the person's
//! token as a bearer, no `Origin` (a web page), the right method and path. Every accepted request is answered `200`
//! with an empty body before the buddy's own work runs, so the hook's curl never waits on the buddy. A body too big, or
//! not a JSON object, is answered the same way and dropped. The accept loop waits in `accept`: no timer, no poll.
use crate::door::{read_head, refuse, respond, same};
use crate::quiet_listener::{accept_until_stopped, join_woken, wake_tcp, OnError};
use serde_json::Value;
use std::io::Read;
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

type OnEvent = Arc<dyn Fn(Value, Option<i32>) + Send + Sync>;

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
pub fn new_token() -> String {
    crate::door::random_hex(32).expect("the system's random source")
}

/// Listens on `127.0.0.1:port` and calls `on_event` with each accepted hook's JSON and the `X-Claude-Pid` header.
pub fn start(port: u16, token: &str, on_event: impl Fn(Value, Option<i32>) + Send + Sync + 'static) -> Result<Listening, StartError> {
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

fn handle(mut stream: TcpStream, token: &str, on_event: &(dyn Fn(Value, Option<i32>) + Send + Sync)) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let started = Instant::now();
    let Some(request) = read_head(&mut stream) else {
        respond(&mut stream, "400 Bad Request", None);
        return;
    };
    let supplied = request
        .header("authorization")
        .and_then(|a| a.strip_prefix("Bearer "))
        .filter(|t| t.len() == 64 && t.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
        .unwrap_or("");
    if !same(supplied, token) {
        refuse(&mut stream, "401 Unauthorized");
        return;
    }
    if request.header("origin").is_some() || request.method != "POST" || request.path != PATH {
        refuse(&mut stream, "403 Forbidden");
        return;
    }
    let pid = request.header("x-claude-pid").and_then(|p| p.parse::<i32>().ok()).filter(|p| *p > 0);
    // Decided from the header, before any body is read: a body over the limit is answered and dropped.
    let length = request.header("content-length").and_then(|l| l.parse::<usize>().ok());
    let Some(length) = length.filter(|l| *l <= BODY_LIMIT && request.header("transfer-encoding").is_none()) else {
        refuse(&mut stream, "200 OK");
        return;
    };
    let mut body = request.rest;
    let mut chunk = [0u8; 8192];
    while body.len() < length {
        if started.elapsed() > Duration::from_secs(30) {
            respond(&mut stream, "200 OK", None);
            return;
        }
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => {
                respond(&mut stream, "200 OK", None);
                return;
            }
            Ok(n) => body.extend_from_slice(&chunk[..n]),
        }
    }
    body.truncate(length);
    // Answered first: the hook's curl never waits on what the buddy does with the event.
    respond(&mut stream, "200 OK", None);
    let _ = stream.shutdown(Shutdown::Write);
    if let Ok(event) = serde_json::from_slice::<Value>(&body)
        && event.is_object()
    {
        on_event(event, pid);
    }
}

#[cfg(test)]
#[path = "the_buddy_only_listens_to_its_own_hooks_tests.rs"]
mod the_buddy_only_listens_to_its_own_hooks_tests;
