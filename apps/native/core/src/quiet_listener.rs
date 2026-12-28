//! ACCEPT UNTIL STOPPED: a listener thread that waits for a connection instead of checking for one (speed-3 row 5).
//!
//! The door, the phone server, the browser tools and the permission bridge each set their listener non-blocking and
//! slept 20-25 ms on every `WouldBlock`, so each woke the Mac 40-50 times a second with nobody connecting (the door
//! server measured about 37 interrupt wakeups a second at rest, 28 Nov). Electron's listeners wait in its event loop and
//! cost nothing at rest. Here the listener stays blocking and its thread waits in `accept`; to stop, the owner sets the
//! flag and then connects once to the listener itself ([`wake_tcp`], [`wake_unix`]), so the waiting `accept` returns,
//! the loop sees the flag and ends, and the wake connection is dropped unserved.
use std::io;
use std::net::{SocketAddr, TcpListener, TcpStream};
#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};
#[cfg(unix)]
use std::path::Path;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// A listener the loop waits on.
pub(crate) trait Accepts {
    type Connection;
    fn accept_one(&self) -> io::Result<Self::Connection>;
    /// Where it listens, naming its counts in the tests (`counted`).
    #[cfg(test)]
    fn place(&self) -> String;
}

impl Accepts for TcpListener {
    type Connection = (TcpStream, SocketAddr);
    fn accept_one(&self) -> io::Result<Self::Connection> {
        self.accept()
    }
    #[cfg(test)]
    fn place(&self) -> String {
        counted::tcp(self.local_addr().map(|a| a.port()).unwrap_or(0))
    }
}

#[cfg(unix)]
impl Accepts for UnixListener {
    type Connection = (UnixStream, std::os::unix::net::SocketAddr);
    fn accept_one(&self) -> io::Result<Self::Connection> {
        self.accept()
    }
    #[cfg(test)]
    fn place(&self) -> String {
        let at = self.local_addr().ok().and_then(|a| a.as_pathname().map(Path::to_path_buf)).unwrap_or_default();
        counted::unix(&at)
    }
}

/// What a loop does when `accept` fails: pause and accept again (the door and the phone server), or end (the browser
/// tools and the permission bridge, whose turn is over when their socket fails).
pub(crate) enum OnError {
    Pause(Duration),
    End,
}

/// Accepts on `listener` until `stopped`, handing each connection to `take`. A connection that comes once stopped (the
/// stop's own wake) is dropped unserved.
pub(crate) fn accept_until_stopped<L: Accepts>(
    listener: &L,
    stopped: impl Fn() -> bool,
    on_error: OnError,
    mut take: impl FnMut(L::Connection),
) {
    #[cfg(test)]
    let (place, _running) = { let place = listener.place(); (place.clone(), counted::Running::enter(place)) };
    while !stopped() {
        #[cfg(test)]
        counted::attempted(&place);
        match listener.accept_one() {
            Ok(_) if stopped() => break,
            Ok(connection) => take(connection),
            Err(_) if stopped() => break,
            Err(_) => match on_error {
                OnError::Pause(pause) => std::thread::sleep(pause),
                OnError::End => break,
            },
        }
    }
}

/// Wakes a TCP listener's waiting `accept` (on any address, port `port`) with one connection from this computer.
pub(crate) fn wake_tcp(port: u16) {
    let _ = TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], port)), Duration::from_secs(1));
}

/// Wakes a Unix socket listener's waiting `accept` with one connection to its path.
#[cfg(unix)]
pub(crate) fn wake_unix(path: &Path) {
    let _ = UnixStream::connect(path);
}

/// How long a stop waits for its woken listener thread before leaving it: a stop must never hang Locust's quit, even
/// if the wake connection could not be made.
const JOIN_WITHIN: Duration = Duration::from_secs(1);

/// Joins a woken listener thread, or leaves it after `JOIN_WITHIN`.
pub(crate) fn join_woken(thread: JoinHandle<()>) {
    let start = Instant::now();
    while !thread.is_finished() && start.elapsed() < JOIN_WITHIN {
        std::thread::sleep(Duration::from_millis(1));
    }
    if thread.is_finished() {
        let _ = thread.join();
    }
}

/// What each listener's loop did, by where it listens, for the tests: accepts tried, and loops running.
#[cfg(test)]
pub(crate) mod counted {
    use std::collections::HashMap;
    #[cfg(unix)]
    use std::path::Path;
    use std::sync::Mutex;

    static BY_PLACE: Mutex<Option<HashMap<String, (usize, usize)>>> = Mutex::new(None);

    fn with(place: &str, change: impl FnOnce(&mut (usize, usize))) {
        let mut all = BY_PLACE.lock().unwrap_or_else(|e| e.into_inner());
        change(all.get_or_insert_with(HashMap::new).entry(place.to_owned()).or_default());
    }

    fn read(place: &str) -> (usize, usize) {
        let all = BY_PLACE.lock().unwrap_or_else(|e| e.into_inner());
        all.as_ref().and_then(|all| all.get(place).copied()).unwrap_or_default()
    }

    /// A TCP listener's place, by its port.
    pub(crate) fn tcp(port: u16) -> String {
        format!("tcp:{port}")
    }

    /// A Unix socket listener's place, by its path.
    #[cfg(unix)]
    pub(crate) fn unix(path: &Path) -> String {
        format!("unix:{}", path.display())
    }

    pub(super) fn attempted(place: &str) {
        with(place, |(tries, _)| *tries += 1);
    }

    /// Accepts tried by the loop listening at `place`.
    pub(crate) fn attempts(place: &str) -> usize {
        read(place).0
    }

    /// Loops running at `place`.
    pub(crate) fn running(place: &str) -> usize {
        read(place).1
    }

    pub(super) struct Running(String);

    impl Running {
        pub(super) fn enter(place: String) -> Self {
            with(&place, |(_, running)| *running += 1);
            Self(place)
        }
    }

    impl Drop for Running {
        fn drop(&mut self) {
            with(&self.0, |(_, running)| *running -= 1);
        }
    }
}

#[cfg(test)]
#[path = "quiet_listener_tests.rs"]
mod tests;
