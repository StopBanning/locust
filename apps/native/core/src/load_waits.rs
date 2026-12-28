//! How tests that wait on another process wait (findings 8 of the 15 Nov review; notes/LOAD-NOTES.md).
//!
//! A test that starts a process (a shell, a fake agent, a Python server) waits for the thing it is checking to
//! happen, polling, and gives up only after `UNDER_LOAD`. When the event comes, the test goes on at once, so a long
//! limit costs nothing on a quiet machine. On a machine running four agents' builds, a process can take tens of
//! seconds to be scheduled, and a short limit failed tests on unchanged source.

use std::time::{Duration, Instant};

/// The outer limit for a wait on an event from a process the test started.
pub const UNDER_LOAD: Duration = Duration::from_secs(60);

/// Polls `done` every 10 ms until it is true, or panics with `what` after `UNDER_LOAD`. Returns how long it took.
pub fn wait_for(what: &str, mut done: impl FnMut() -> bool) -> Duration {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < UNDER_LOAD, "timed out after {UNDER_LOAD:?} waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
    start.elapsed()
}

/// With `LOCUST_LOAD_TIMES` set to a file, adds `name<TAB>milliseconds` to it: how long a load-sensitive test took,
/// for the worst-time table in notes/LOAD-NOTES.md. Without it, nothing.
pub fn note_time(name: &str, took: Duration) {
    let Ok(path) = std::env::var("LOCUST_LOAD_TIMES") else {
        return;
    };
    use std::io::Write;
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{name}\t{}", took.as_millis());
    }
}

/// Python's `HTTPServer` asks the machine for its full name (`socket.getfqdn`) before it can say where it listens. On
/// one GitHub Mac (27 Dec 2026) that answer took over 30 seconds each time, and 90 tests with a stand-in OpenCode server
/// failed on unchanged source. No stand-in needs the name, so each one answers it itself.
#[cfg(test)]
mod tests {
    use std::path::Path;

    fn walk(dir: &Path, seen: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, seen);
            } else if path.extension().is_some_and(|e| e == "rs" || e == "py")
                && let Ok(text) = std::fs::read_to_string(&path)
                && text.lines().any(|l| l.starts_with("from http.server import"))
            {
                assert!(text.contains("socket.getfqdn = lambda"), "{}: its server waits for a name lookup", path.display());
                seen.push(path.display().to_string());
            }
        }
    }

    #[test]
    fn no_stand_in_server_waits_for_a_name_lookup() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let mut seen = Vec::new();
        for dir in ["core/src", "src", "scripts", "tests"] {
            walk(&root.join(dir), &mut seen);
        }
        assert!(seen.len() >= 8, "the scan found only {seen:?}");
    }
}
