//! The engine's start announcement over its private socket. The ledger is still authoritative; a notice only says
//! to read the list again. No promise about how long the turn remains in the running snapshot.
use std::{
    collections::HashMap,
    io::{BufRead, Write},
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
};

const UNCHANGED: &str = "{\"started\":false}";
const STARTED: &str = "{\"started\":true}";

#[derive(Default)]
struct Starts {
    announced: bool,
    subscribers: HashMap<u64, Box<dyn Write + Send>>,
}

impl Starts {
    fn attach(&mut self, id: u64, mut out: Box<dyn Write + Send>) -> std::io::Result<()> {
        // Register and answer under the same lock. A start between the initial list read and subscription is not lost.
        writeln!(out, "{}", if self.announced { STARTED } else { UNCHANGED })?;
        self.subscribers.insert(id, out);
        Ok(())
    }

    fn announce(&mut self) {
        self.announced = true;
        self.subscribers.retain(|_, out| writeln!(out, "{STARTED}").is_ok());
    }
}

static FEEDS: LazyLock<Mutex<HashMap<PathBuf, Starts>>> = LazyLock::new(Mutex::default);

pub(crate) fn announce(root: &Path) {
    crate::invariants::lock(&FEEDS).entry(root.to_owned()).or_default().announce();
}

/// A failed delivery disconnects both sides, so they can reopen the feed and reconcile from the ledger.
pub(super) struct Subscription(pub(super) std::os::unix::net::UnixStream);
impl Drop for Subscription {
    fn drop(&mut self) {
        let _ = self.0.shutdown(std::net::Shutdown::Both);
    }
}
impl Write for Subscription {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> { self.0.write(bytes) }
    fn flush(&mut self) -> std::io::Result<()> { self.0.flush() }
}

pub(super) fn serve(root: &Path, id: u64, stream: std::os::unix::net::UnixStream, reader: &mut impl BufRead) {
    // A resting subscriber sends no requests. Give a stalled writer a bounded time, then let it reconnect.
    let _ = stream.set_read_timeout(None);
    let _ = stream.set_write_timeout(Some(std::time::Duration::from_millis(10)));
    if crate::invariants::lock(&FEEDS).entry(root.to_owned()).or_default().attach(id, Box::new(Subscription(stream))).is_err() {
        return;
    }
    // The socket's close (or any further request) removes this subscriber, without a timer or ping.
    let _ = reader.read(&mut [0]);
    if let Some(feed) = crate::invariants::lock(&FEEDS).get_mut(root) {
        feed.subscribers.remove(&id);
    }
}

pub(super) fn close(root: &Path) {
    crate::invariants::lock(&FEEDS).remove(root);
}

pub(super) fn read(mut input: impl BufRead, mut started: impl FnMut()) {
    let mut line = String::new();
    loop {
        line.clear();
        if !input.read_line(&mut line).is_ok_and(|count| count > 0) {
            return;
        }
        match line.trim_end() {
            STARTED => started(),
            UNCHANGED => {}
            _ => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::BufReader, net::{TcpListener, TcpStream}, time::Duration};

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
        feed.attach(7, Box::new(engine)).unwrap();
        let mut window = BufReader::new(window);
        let mut ready = String::new();
        window.read_line(&mut ready).unwrap();
        assert_eq!(ready.trim_end(), UNCHANGED);
        feed.announce();
        // The window made no follow-up request. A started notice is already on the stream.
        let mut notice = String::new();
        window.read_line(&mut notice).unwrap();
        let mut heard = 0;
        read(notice.as_bytes(), || heard += 1);
        assert_eq!(heard, 1, "a host start pushes a real notice");
    }

    #[test]
    fn a_subscriber_catches_a_start_that_preceded_its_connection() {
        let (engine, window) = stream();
        let mut feed = Starts::default();
        feed.announce();
        feed.attach(7, Box::new(engine)).unwrap();
        drop(feed);
        let mut heard = 0;
        read(BufReader::new(window), || heard += 1);
        assert_eq!(heard, 1, "a completed turn still invalidates the list on subscription");
    }
}
