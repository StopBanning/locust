//! The engine's notices over its private socket. Starts invalidate the list; an opt-in window also receives named
//! Scout lifecycle notices. The ledger stays authoritative on every rejoin, even after an engine restart.

#[cfg(any(unix, test))]
use std::io::BufRead;
use std::{
    collections::HashMap,
    io::Write,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
};

#[cfg(any(unix, test))]
const UNCHANGED: &str = "{\"started\":false}";
const STARTED: &str = "{\"started\":true}";
#[cfg(any(unix, test))]
const READY: &str = "{\"runEvent\":\"ready\"}";
const COMMANDS_CHANGED: &str = "{\"commandsChanged\":true}";

#[cfg(any(unix, test))]
#[derive(Debug, PartialEq, Eq)]
pub(super) enum RunNotice {
    Ready,
    CommandsChanged,
    Ended(String),
    Refused(String, String),
}

struct Subscriber {
    out: Box<dyn Write + Send>,
    run_events: bool,
    command_events: bool,
}

#[derive(Default)]
struct Starts {
    announced: bool,
    subscribers: HashMap<u64, Subscriber>,
}

impl Starts {
    #[cfg(any(unix, test))]
    fn attach(&mut self, id: u64, mut out: Box<dyn Write + Send>, run_events: bool, command_events: bool) -> std::io::Result<()> {
        // Register and answer under the same lock. A start between the initial list read and subscription is not lost.
        writeln!(out, "{}", if self.announced { STARTED } else { UNCHANGED })?;
        if run_events {
            // Sent before any event on this subscription, with the same registration lock. The receiver
            // reconciles its own pending receipts from the ledger; no unbounded event log in the engine.
            writeln!(out, "{READY}")?;
        }
        // The durable list may have changed before subscription or while the previous feed was down.
        if command_events { writeln!(out, "{COMMANDS_CHANGED}")?; }
        self.subscribers.insert(id, Subscriber { out, run_events, command_events });
        Ok(())
    }

    fn announce(&mut self) {
        self.announced = true;
        self.subscribers.retain(|_, sub| writeln!(sub.out, "{STARTED}").is_ok());
    }

    fn commands_changed(&mut self) {
        self.subscribers.retain(|_, sub| !sub.command_events || writeln!(sub.out, "{COMMANDS_CHANGED}").is_ok());
    }

    fn run_notice(&mut self, notice: &serde_json::Value) {
        self.subscribers.retain(|_, sub| !sub.run_events || writeln!(sub.out, "{notice}").is_ok());
    }
}

static FEEDS: LazyLock<Mutex<HashMap<PathBuf, Starts>>> = LazyLock::new(Mutex::default);

pub(crate) fn announce(root: &Path) {
    crate::invariants::lock(&FEEDS).entry(root.to_owned()).or_default().announce();
}

pub(crate) fn commands_changed(root: &Path) {
    if let Some(feed) = crate::invariants::lock(&FEEDS).get_mut(root) {
        feed.commands_changed();
    }
}

pub(crate) fn ended(root: &Path, mission: &str) {
    notice(root, serde_json::json!({"runEvent":"ended","mission":mission}));
}

pub(crate) fn refused(root: &Path, mission: &str, why: &str) {
    notice(root, serde_json::json!({"runEvent":"refused","mission":mission,"why":why}));
}

fn notice(root: &Path, value: serde_json::Value) {
    // A window that was absent does not need these transient notices replayed: it has its own
    // durable pending receipt, and can read the associated ledger when it joins.
    if let Some(feed) = crate::invariants::lock(&FEEDS).get_mut(root) {
        feed.run_notice(&value);
    }
}

/// A failed delivery disconnects both sides, so they can reopen the feed and reconcile from the ledger.
#[cfg(unix)]
pub(super) struct Subscription(pub(super) std::os::unix::net::UnixStream);
#[cfg(unix)]
impl Drop for Subscription {
    fn drop(&mut self) {
        let _ = self.0.shutdown(std::net::Shutdown::Both);
    }
}
#[cfg(unix)]
impl Write for Subscription {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> { self.0.write(bytes) }
    fn flush(&mut self) -> std::io::Result<()> { self.0.flush() }
}

#[cfg(unix)]
pub(super) fn serve(root: &Path, id: u64, stream: std::os::unix::net::UnixStream, reader: &mut impl BufRead, run_events: bool, command_events: bool) {
    // A resting subscriber sends no requests. Give a stalled writer a bounded time, then let it reconnect.
    let _ = stream.set_read_timeout(None);
    let _ = stream.set_write_timeout(Some(std::time::Duration::from_millis(10)));
    if crate::invariants::lock(&FEEDS).entry(root.to_owned()).or_default().attach(id, Box::new(Subscription(stream)), run_events, command_events).is_err() {
        return;
    }
    // The socket's close (or any further request) removes this subscriber, without a timer or ping.
    let _ = reader.read(&mut [0]);
    if let Some(feed) = crate::invariants::lock(&FEEDS).get_mut(root) {
        feed.subscribers.remove(&id);
    }
}

#[cfg(any(unix, test))]
pub(super) fn close(root: &Path) {
    crate::invariants::lock(&FEEDS).remove(root);
}

#[cfg(any(unix, test))]
pub(super) fn read(mut input: impl BufRead, mut started: impl FnMut(), mut run_notice: impl FnMut(RunNotice)) {
    let mut line = String::new();
    loop {
        line.clear();
        if !input.read_line(&mut line).is_ok_and(|count| count > 0) {
            return;
        }
        match line.trim_end() {
            STARTED => started(),
            UNCHANGED => {}
            READY => run_notice(RunNotice::Ready),
            COMMANDS_CHANGED => run_notice(RunNotice::CommandsChanged),
            other => {
                let Ok(value) = serde_json::from_str::<serde_json::Value>(other) else { return };
                let Some(mission) = value["mission"].as_str().filter(|m| crate::ledger::safe_id(m)) else { return };
                match value["runEvent"].as_str() {
                    Some("ended") => run_notice(RunNotice::Ended(mission.to_owned())),
                    Some("refused") => {
                        let Some(why) = value["why"].as_str() else { return };
                        run_notice(RunNotice::Refused(mission.to_owned(), why.to_owned()));
                    }
                    _ => return,
                }
            }
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::{io::BufReader, net::{TcpListener, TcpStream}, time::Duration};

    pub(in crate::engine_process) fn test_stream(root: &Path, run_events: bool) -> std::io::BufReader<std::net::TcpStream> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let window = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        window.set_read_timeout(Some(std::time::Duration::from_secs(2))).unwrap();
        let (engine, _) = listener.accept().unwrap();
        crate::invariants::lock(&FEEDS).entry(root.to_owned()).or_default()
            .attach(crate::invariants::unique_nanos() as u64, Box::new(engine), run_events, false).unwrap();
        std::io::BufReader::new(window)
    }

    // Use a private loopback stream for the same writer/reader protocol; it is usable in Linux sandboxes that
    // prohibit even private AF_UNIX sockets. Server::serve and Client::watch_conversation_starts use Unix in Locust.
    fn stream() -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let window = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        window.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let (engine, _) = listener.accept().unwrap();
        (engine, window)
    }

    #[test]
    fn a_resting_subscriber_is_pushed_only_after_a_start() {
        let (engine, window) = stream();
        let mut feed = Starts::default();
        feed.attach(7, Box::new(engine), false, false).unwrap();
        let mut window = BufReader::new(window);
        let mut ready = String::new();
        window.read_line(&mut ready).unwrap();
        assert_eq!(ready.trim_end(), UNCHANGED);
        feed.announce();
        // The window made no follow-up request. A started notice is already on the stream.
        let mut notice = String::new();
        window.read_line(&mut notice).unwrap();
        let mut heard = 0;
        read(notice.as_bytes(), || heard += 1, |_| panic!("legacy start feed got a run notice"));
        assert_eq!(heard, 1, "a host start pushes a real notice");
    }

    #[test]
    fn a_subscriber_catches_a_start_that_preceded_its_connection() {
        let (engine, window) = stream();
        let mut feed = Starts::default();
        feed.announce();
        feed.attach(7, Box::new(engine), false, false).unwrap();
        drop(feed);
        let mut heard = 0;
        read(BufReader::new(window), || heard += 1, |_| panic!("legacy start feed got a run notice"));
        assert_eq!(heard, 1, "a completed turn still invalidates the list on subscription");
    }
}

#[cfg(test)]
#[path = "engine_commands_feed_tests.rs"]
mod command_feed_tests;
