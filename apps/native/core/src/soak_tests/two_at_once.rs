//! ROW 4, TWO AT ONCE: again and again (50 times in the long form), a second engine on the same data folder is refused
//! with "Another Locust engine is already running." (engine_process.rs) and the lock is free again after the first
//! exits, whether it quit or was killed (SIGKILL, which leaves its socket file behind).
//!
//! Each round: engine A (this binary again, `engine_child`, a real `Server::start`) takes the folder; this process and a
//! second child are both refused; A exits (quitting on even rounds, killed on odd ones); this process then takes the
//! lock and lets it go; and two children started at once race for it, of which exactly one may win.
//!
//! No child lets go after a fixed time: an engine that took the folder holds it until this process closes its stdin,
//! which it does only once every child has answered. So a loser that is slow to start still meets a held lock, and while
//! the winner holds, its socket is checked: an engine that was refused must leave the running engine's socket alone.
use super::*;
use crate::engine_process::{LOCK, SOCKET, Server};
use std::io::{BufRead, BufReader};
use std::process::Stdio;

const CHILD_TEST: &str = "soak_tests::two_at_once::engine_child";
const REFUSED: &str = "Another Locust engine is already running.";

/// The child: tries once to take the folder and, when it does, keeps it until its stdin closes.
#[test]
#[ignore = "the engine half of two_at_once_*; runs only as their child (SOAK_CHILD)"]
fn engine_child() {
    if !is_child() {
        return;
    }
    let dir = PathBuf::from(std::env::var("SOAK_DIR").unwrap());
    match Server::start(&dir) {
        Ok(server) => {
            println!("SOAK took=1");
            let mut rest = String::new();
            let _ = std::io::Read::read_to_string(&mut std::io::stdin(), &mut rest);
            drop(server);
        }
        Err(e) => println!("SOAK refused={}", e.replace(' ', "_")),
    }
}

fn spawn(dir: &Path) -> std::process::Child {
    child(CHILD_TEST, &[("SOAK_DIR", dir.to_string_lossy().into())])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

/// What a child said: Ok(()) when it took the folder, Err(words) when it was refused.
fn answer(out: &mut BufReader<std::process::ChildStdout>) -> Result<(), String> {
    let mut line = String::new();
    loop {
        line.clear();
        if out.read_line(&mut line).unwrap() == 0 {
            return Err("the child ended without saying".into());
        }
        if line.starts_with("SOAK took=") {
            return Ok(());
        }
        if let Some(words) = line.trim().strip_prefix("SOAK refused=") {
            return Err(words.replace('_', " "));
        }
    }
}

/// What each child said, each read on a thread of its own, so a child that says nothing cannot hold the others: one
/// that has not answered by `UNDER_LOAD` reads as an error.
fn answers(children: &mut [std::process::Child]) -> Vec<Result<(), String>> {
    let said: Vec<_> = children
        .iter_mut()
        .map(|c| {
            let mut out = BufReader::new(c.stdout.take().unwrap());
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(answer(&mut out));
            });
            rx
        })
        .collect();
    let deadline = Instant::now() + crate::load_waits::UNDER_LOAD;
    said.into_iter()
        .map(|rx| {
            rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap_or_else(|_| Err("the child neither took the folder nor was refused".into()))
        })
        .collect()
}

/// Closes the children's stdin, which lets a holder go, and waits for them to end (killed if one has not by
/// `UNDER_LOAD`).
fn let_go(children: &mut [std::process::Child]) {
    for c in children.iter_mut() {
        drop(c.stdin.take());
    }
    let deadline = Instant::now() + crate::load_waits::UNDER_LOAD;
    for c in children.iter_mut() {
        while c.try_wait().unwrap().is_none() {
            if Instant::now() > deadline {
                let _ = c.kill();
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// The running engine still answers at its socket.
fn answers_at_socket(dir: &Path) -> bool {
    std::os::unix::net::UnixStream::connect(dir.join(SOCKET)).is_ok()
}

/// The first engine, killed when a round ends early, so a fault leaves no engine running behind it.
struct First(std::process::Child);
impl Drop for First {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// One round; returns what went wrong, if anything.
fn round(i: usize) -> Result<String, String> {
    let t = Temp::new("two-at-once");
    let dir = t.native();
    let started = Instant::now();

    let mut a = First(spawn(&dir));
    let mut a_out = BufReader::new(a.0.stdout.take().unwrap());
    answer(&mut a_out).map_err(|e| format!("round {i}: the first engine could not start: {e}"))?;

    // A second engine in this process, and one in another, both refused in Electron's words.
    match Server::start(&dir) {
        Ok(_) => return Err(format!("round {i}: a second engine (in-process) started beside the first")),
        Err(e) if e != REFUSED => return Err(format!("round {i}: the second engine was refused in other words: {e:?}")),
        Err(_) => {}
    }
    let mut b = [spawn(&dir)];
    let b_said = answers(&mut b).remove(0);
    let_go(&mut b);
    match b_said {
        Ok(()) => return Err(format!("round {i}: a second engine (another process) started beside the first")),
        Err(e) if e != REFUSED => return Err(format!("round {i}: the second process was refused in other words: {e:?}")),
        Err(_) => {}
    }
    if !answers_at_socket(&dir) {
        return Err(format!("round {i}: after two engines were refused, the first no longer answers at its socket"));
    }

    // The first exits: quits on even rounds, is killed on odd ones.
    let how = if i % 2 == 0 {
        drop(a.0.stdin.take());
        "quit"
    } else {
        a.0.kill().unwrap();
        "killed"
    };
    a.0.wait().unwrap();
    let stale_socket = dir.join(SOCKET).exists();

    // Free again: this process takes it at once, and lets it go.
    let server = Server::start(&dir).map_err(|e| format!("round {i}: after the first engine {how}, the lock was not free: {e}"))?;
    if !server.socket().exists() {
        return Err(format!("round {i}: the engine that took the lock after a {how} engine has no socket"));
    }
    drop(server);

    // Two at once: exactly one wins, and holds the folder until both have answered.
    let mut racers = [spawn(&dir), spawn(&dir)];
    let said = answers(&mut racers);
    let won = said.iter().filter(|s| s.is_ok()).count();
    let (held, at_socket) = if won == 1 { (Server::start(&dir).err(), answers_at_socket(&dir)) } else { (None, false) };
    let_go(&mut racers);
    if won != 1 {
        return Err(format!("round {i}: two engines started at once, {won} took the folder: {said:?}"));
    }
    if let Some(Err(e)) = said.iter().find(|s| s.is_err())
        && e != REFUSED
    {
        return Err(format!("round {i}: the racer that lost was refused in other words: {e:?}"));
    }
    if held.as_deref() != Some(REFUSED) {
        return Err(format!("round {i}: while the racer that won still held the folder, another engine was not refused: {held:?}"));
    }
    if !at_socket {
        return Err(format!("round {i}: once the racer that lost had answered, the one that won no longer answered at its socket"));
    }
    // And the lock file is the one lock: still there, and free again once the winner has gone.
    if !dir.join(LOCK).exists() {
        return Err(format!("round {i}: the lock file is gone"));
    }
    drop(Server::start(&dir).map_err(|e| format!("round {i}: after the racer that won ended, the lock was not free: {e}"))?);
    Ok(format!("round {i}: first engine {how} (socket left behind: {stale_socket}), {:.0} ms", since(started)))
}

fn rounds(n: usize) {
    let mut faults = Vec::new();
    let start = Instant::now();
    for i in 0..n {
        match round(i) {
            Ok(line) => eprintln!("{line}"),
            Err(f) => {
                eprintln!("FAULT {f}");
                faults.push(f);
            }
        }
    }
    eprintln!("two at once: {n} rounds in {:.1} s, {} faults", start.elapsed().as_secs_f64(), faults.len());
    assert!(faults.is_empty(), "{faults:#?}");
}

#[test]
fn two_at_once_short() {
    rounds(6);
}

#[test]
#[ignore = "long form (50 rounds): cargo test -p locust-core two_at_once_long -- --ignored --nocapture"]
fn two_at_once_long() {
    rounds(50);
}
