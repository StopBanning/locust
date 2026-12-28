//! The browser remains in the window. A turn's browser registration is a session on the private
//! window socket: that session fixes its identity and folder for every call. The window owns WebKit;
//! the engine owns approval cards. An Ask is a round trip on this same session, not a second card
//! channel, and a broken session never retries a page action.
//!
//! Unlike the routine door's single request/reply, this wire has an intervening Ask/answer and a
//! registration lifetime. Idle listeners and idle sessions block in accept/read; only an actual
//! action waits with a cancellation check.
use crate::{browser::{Profile, Shared}, store::Store};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    io::{self, BufRead, BufReader, Read, Write},
    net::Shutdown,
    os::{fd::{AsRawFd, RawFd}, unix::{fs::{FileTypeExt, OpenOptionsExt, PermissionsExt}, net::{UnixListener, UnixStream}}},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}},
    time::{Duration, Instant},
};

pub(super) const SOCKET: &str = "br.sock";
const LOCK: &str = "br.lock";
const VERSION: u32 = 1;
const MAX_REQUEST: u64 = 512 * 1024;
const MAX_REPLY: u64 = 5 * 1024 * 1024;
const TICK: Duration = Duration::from_millis(50);
const OPEN_WAIT: Duration = Duration::from_secs(5);
pub(super) const LOST: &str = "Locust's browser window did not answer. The browser action was not retried.";
const STOPPED: &str = "This turn already ended. Nothing was changed.";

trait Stream: Read + Write + AsRawFd + Send {
    fn wait(&self, timeout: Option<Duration>) -> io::Result<()>;
    fn halt(&self);
}
impl Stream for UnixStream {
    fn wait(&self, timeout: Option<Duration>) -> io::Result<()> {
        self.set_read_timeout(timeout)
    }
    fn halt(&self) { let _ = self.shutdown(Shutdown::Both); }
}
#[cfg(test)]
impl Stream for std::net::TcpStream {
    fn wait(&self, timeout: Option<Duration>) -> io::Result<()> {
        self.set_read_timeout(timeout)
    }
    fn halt(&self) { let _ = self.shutdown(Shutdown::Both); }
}

struct Wire(BufReader<Box<dyn Stream>>);
impl Wire {
    fn new(stream: impl Stream + 'static) -> Self { Self(BufReader::new(Box::new(stream))) }
    fn wait(&self, timeout: Option<Duration>) -> io::Result<()> { self.0.get_ref().wait(timeout) }
    fn fd(&self) -> RawFd { self.0.get_ref().as_raw_fd() }
    fn halt(&self) { self.0.get_ref().halt(); }
    fn write(&mut self, value: &Value, max: u64) -> Result<(), String> {
        let mut data = serde_json::to_vec(value).map_err(|_| LOST.to_owned())?;
        if data.len() as u64 >= max { return Err("The browser message is too large. Nothing was retried.".into()); }
        data.push(b'\n');
        self.0.get_mut().write_all(&data).map_err(|_| LOST.to_owned())
    }
    fn read(&mut self, max: u64, cancelled: &dyn Fn() -> bool) -> Result<Value, String> {
        let mut line = Vec::new();
        loop {
            if cancelled() { return Err(STOPPED.into()); }
            let remaining = max.saturating_sub(line.len() as u64);
            if remaining == 0 { return Err(LOST.into()); }
            match (&mut self.0).take(remaining).read_until(b'\n', &mut line) {
                Ok(_) if line.last() == Some(&b'\n') => {
                    return serde_json::from_slice(&line).map_err(|_| LOST.to_owned());
                }
                Ok(_) => return Err(LOST.into()),
                Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted) => {}
                Err(_) => return Err(LOST.into()),
            }
        }
    }
}

// No reader runs concurrently on this connection during a page action. Peek only for EOF: the
// approval answer is still consumed by the framed reader. A peer that closes while the window is
// evaluating a page cancels the existing Evaluate command before it can be used again.
pub(super) fn closed(fd: RawFd) -> bool {
    let mut byte = 0u8;
    let n = unsafe { libc::recv(fd, (&mut byte as *mut u8).cast(), 1, libc::MSG_PEEK | libc::MSG_DONTWAIT) };
    if n == 0 { return true; }
    n < 0 && !matches!(io::Error::last_os_error().kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted)
}

/// A local agent may use its own MCP socket, but cannot present a made-up teammate identity to
/// the callback. Compare the kernel's peer PID to the endpoint holding the actual engine socket.
/// No token is in the agent's argv/env and no credential goes through this wire.
#[cfg(target_os = "linux")]
fn peer_pid(stream: &UnixStream) -> Option<libc::pid_t> {
    let mut cred: libc::ucred = unsafe { std::mem::zeroed() };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    let ok = unsafe { libc::getsockopt(stream.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, (&mut cred as *mut libc::ucred).cast(), &mut len) };
    (ok == 0 && len as usize == std::mem::size_of::<libc::ucred>()).then_some(cred.pid)
}

#[cfg(target_os = "macos")]
fn peer_pid(stream: &UnixStream) -> Option<libc::pid_t> {
    let mut pid: libc::pid_t = 0;
    let mut len = std::mem::size_of::<libc::pid_t>() as libc::socklen_t;
    // LOCAL_PEERPID (sys/un.h), SOL_LOCAL. The kernel supplies the pid of the connected peer.
    let ok = unsafe { libc::getsockopt(stream.as_raw_fd(), libc::SOL_LOCAL, libc::LOCAL_PEERPID, (&mut pid as *mut libc::pid_t).cast(), &mut len) };
    (ok == 0 && len as usize == std::mem::size_of::<libc::pid_t>()).then_some(pid)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn peer_pid(_stream: &UnixStream) -> Option<libc::pid_t> { None }

fn from_engine(root: &Path, stream: &UnixStream) -> bool {
    let Some(caller) = peer_pid(stream) else { return false; };
    let Ok(engine) = UnixStream::connect(root.join(crate::engine_process::SOCKET)) else { return false; };
    caller > 0 && peer_pid(&engine) == Some(caller)
}

pub(super) struct Server {
    root: PathBuf,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Server {
    pub(super) fn start(store: Store, host: Shared) -> Result<Self, String> {
        let root = store.root().to_path_buf();
        let socket = root.join(SOCKET);
        let lock_path = root.join(LOCK);
        if store.check(&lock_path).map_err(|e| e.to_string())? != lock_path {
            return Err("The browser window's lock must be its own file.".into());
        }
        let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&lock_path).map_err(|_| "The browser window's lock could not be opened.".to_owned())?;
        if !lock.metadata().is_ok_and(|m| m.is_file()) {
            return Err("The browser window's lock must be its own file.".into());
        }
        lock.try_lock().map_err(|_| "Another Locust window already offers this browser.".to_owned())?;
        let lock = crate::shared_write::Locked::new(lock);
        lock.set_permissions(std::fs::Permissions::from_mode(0o600))
            .map_err(|_| "The browser window's lock could not be made private.".to_owned())?;
        match std::fs::symlink_metadata(&socket) {
            Ok(m) if m.file_type().is_socket() => std::fs::remove_file(&socket)
                .map_err(|_| "The stale browser socket could not be removed.".to_owned())?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            _ => return Err("The browser window's socket must be its own file.".into()),
        }
        let listener = UnixListener::bind(&socket).map_err(|_| "The browser window could not listen on its private socket.".to_owned())?;
        if std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600)).is_err() {
            let _ = std::fs::remove_file(&socket);
            return Err("The browser window's socket could not be made private.".into());
        }
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let clear = socket.clone();
        let root_for_thread = root.clone();
        let thread = std::thread::Builder::new().name("locust-browser-callback".into()).spawn(move || {
            let _lock = lock;
            for stream in listener.incoming() {
                if stopping.load(Ordering::Acquire) { break; }
                let Ok(stream) = stream else { continue };
                if !from_engine(&root_for_thread, &stream) { continue; }
                let owner = host.clone();
                let store = store.clone();
                let stop = stopping.clone();
                let _ = stream.set_write_timeout(Some(OPEN_WAIT));
                let _ = std::thread::Builder::new().name("locust-browser-run".into()).spawn(move || {
                    serve(Wire::new(stream), &store, &owner, &stop);
                });
            }
            let _ = std::fs::remove_file(clear);
        }).map_err(|_| {
            let _ = std::fs::remove_file(socket);
            "The browser window's callback could not be started.".to_owned()
        })?;
        Ok(Self { root, stop, thread: Some(thread) })
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        crate::quiet_listener::wake_unix(&self.root.join(SOCKET));
        if let Some(thread) = self.thread.take() { let _ = thread.join(); }
    }
}

/// The saved teammate's own-browser choice, including a window which was resting without tabs.
/// A read failure is not a reason to downgrade a private teammate into the shared browser.
fn saved_profile(store: &Store, host: &Shared, teammate: &str) -> Result<Profile, String> {
    let roster = crate::people::team_read_only(store)?;
    let row = roster["teammates"].as_array().and_then(|rows| rows.iter().find(|row| row["teammateId"] == teammate));
    let own = row.is_some_and(|row| row["ownBrowser"] == true);
    let profile = Profile(own.then(|| teammate.to_owned()));
    if let Some(id) = &profile.0 {
        let mut h = crate::invariants::lock(host);
        if h.clearing.contains(&profile) { return Err("Browser sign-ins are being cleared. Try again when clearing has finished.".into()); }
        if !h.profiles.iter().any(|(p, _)| p == id) {
            let name = row.and_then(|row| row["name"].as_str()).unwrap_or("Teammate");
            h.profiles.push((id.clone(), name.to_owned()));
        }
    }
    Ok(profile)
}

fn serve(wire: Wire, store: &Store, host: &Shared, stopping: &AtomicBool) {
    serve_with_clock(wire, store, host, stopping, &Instant::now)
}

fn serve_with_clock(mut wire: Wire, store: &Store, host: &Shared, stopping: &AtomicBool, now: &dyn Fn() -> Instant) {
    let fd = wire.fd();
    let cancel = || stopping.load(Ordering::Acquire) || closed(fd);
    let start_deadline = Instant::now() + OPEN_WAIT;
    if wire.wait(Some(TICK)).is_err() { return; }
    let Ok(hello) = wire.read(MAX_REQUEST, &|| cancel() || Instant::now() >= start_deadline) else { return };
    if hello["version"] != VERSION || hello["op"] != "register" { return; }
    let (Some(mission), Some(teammate), Some(folder)) = (hello["mission"].as_str(), hello["teammate"].as_str(), hello["folder"].as_str()) else { return };
    if !crate::ledger::safe_id(mission) || !crate::ledger::safe_id(teammate) || !Path::new(folder).is_absolute() { return; }
    let folder = PathBuf::from(folder);
    let profile = match saved_profile(store, host, teammate) {
        Ok(profile) => profile,
        Err(why) => { let _ = wire.write(&json!({"error":why}), MAX_REPLY); return; }
    };
    if wire.write(&json!({"ready":VERSION}), MAX_REPLY).is_err() { return; }
    loop {
        // At rest, no timed read or worker wake. One admitted call owns the session until its answer.
        if wire.wait(None).is_err() { return; }
        let Ok(request) = wire.read(MAX_REQUEST, &cancel) else { return };
        if request["op"] != "call" { return; }
        let budget = super::CallBudget::new(now);
        let cancelled = || cancel() || budget.expired();
        let name = request["name"].as_str().unwrap_or_default();
        let args = &request["arguments"];
        let wire_cell = RefCell::new(&mut wire);
        let answer = if saved_profile(store, host, teammate).ok().as_ref() != Some(&profile) {
            Err("This teammate's browser sign-ins changed. Nothing was changed.".to_owned())
        } else {
            super::execute_for_run(host, &profile, teammate, name, args, Some(&folder),
                &|title, detail| budget.approval(|| {
                    let mut w = wire_cell.borrow_mut();
                    w.write(&json!({"ask":{"title":title,"detail":detail}}), MAX_REPLY)?;
                    w.wait(Some(TICK)).map_err(|_| LOST.to_owned())?;
                    let reply = w.read(MAX_REQUEST, &cancelled)?;
                    reply["answer"].as_bool().ok_or_else(|| LOST.to_owned())
                }), &cancelled)
        };
        drop(wire_cell);
        if cancelled() { return; }
        let reply = match answer {
            Ok(v) => json!({"ok":v}),
            Err(why) => json!({"error":why}),
        };
        if wire.write(&reply, MAX_REPLY).is_err() { return; }
    }
}

pub(super) struct Remote {
    wire: Mutex<Wire>,
    lost: AtomicBool,
}
impl Remote {
    pub(super) fn connect(store: &Store, mission: &str, teammate: &str, folder: &Path) -> Option<Self> {
        #[cfg(test)]
        if let Some(remote) = tests::connect_if_fixture(store, mission, teammate, folder) { return remote; }
        let stream = UnixStream::connect(store.root().join(SOCKET)).ok()?;
        stream.set_write_timeout(Some(OPEN_WAIT)).ok()?;
        Self::register(Wire::new(stream), mission, teammate, folder)
    }
    fn register(mut wire: Wire, mission: &str, teammate: &str, folder: &Path) -> Option<Self> {
        let folder = folder.to_str()?;
        let deadline = Instant::now() + OPEN_WAIT;
        wire.wait(Some(TICK)).ok()?;
        wire.write(&json!({"op":"register","version":VERSION,"mission":mission,"teammate":teammate,"folder":folder}), MAX_REQUEST).ok()?;
        let answer = wire.read(MAX_REPLY, &|| Instant::now() >= deadline).ok()?;
        (answer["ready"] == VERSION).then(|| Self { wire: Mutex::new(wire), lost: AtomicBool::new(false) })
    }
    pub(super) fn call(&self, name: &str, args: &Value, ask: &dyn Fn(&str, &str, &dyn Fn() -> bool) -> Result<bool, String>, cancelled: &dyn Fn() -> bool) -> Result<Value, String> {
        let mut wire = loop {
            if cancelled() { return Err(STOPPED.into()); }
            if self.lost.load(Ordering::Acquire) { return Err(LOST.into()); }
            match self.wire.try_lock() {
                Ok(w) => break w,
                Err(std::sync::TryLockError::Poisoned(_)) => return Err(LOST.into()),
                Err(std::sync::TryLockError::WouldBlock) => std::thread::sleep(TICK),
            }
        };
        if self.lost.load(Ordering::Acquire) { return Err(LOST.into()); }
        if cancelled() { return Err(STOPPED.into()); }
        let exchange = (|| {
            wire.write(&json!({"op":"call","name":name,"arguments":args}), MAX_REQUEST)?;
            loop {
                let reply = wire.read(MAX_REPLY, cancelled)?;
                if let (Some(title), Some(detail)) = (reply["ask"]["title"].as_str(), reply["ask"]["detail"].as_str()) {
                    let fd = wire.fd();
                    let stopped = || cancelled() || closed(fd);
                    let decision = ask(title, detail, &stopped);
                    if closed(fd) { return Err(LOST.to_owned()); }
                    if cancelled() { return Err(STOPPED.to_owned()); }
                    let allowed = decision?;
                    wire.write(&json!({"answer":allowed}), MAX_REQUEST)?;
                    continue;
                }
                if let Some(value) = reply.get("ok") { return Ok(Ok(value.clone())); }
                if let Some(why) = reply["error"].as_str() { return Ok(Err(why.to_owned())); }
                return Err(LOST.to_owned());
            }
        })();
        match exchange {
            Ok(result) => result,
            Err(why) => {
                self.lost.store(true, Ordering::Release);
                wire.halt();
                Err(why)
            }
        }
    }
}

#[cfg(test)]
#[path = "browser_callback_tests.rs"]
mod tests;
