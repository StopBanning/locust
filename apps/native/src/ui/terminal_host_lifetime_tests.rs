//! Electron terminal-host lifecycle through the window's own tab owner.
use super::*;
use std::{fs, path::{Path, PathBuf}, process::Command, sync::{Arc, Mutex, mpsc}};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!("locust-terminal-host-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

const WAIT: Duration = Duration::from_secs(10);

// The real before-quit callback also tears down process-wide services; exercise
// it in a child with its own empty profile, not a sibling test's engine.
fn in_own_process(test: &str, root: &Path) -> bool {
    const CHILD: &str = "LOCUST_TERMINAL_HOST_LIFETIME_CHILD";
    if std::env::var(CHILD).as_deref() == Ok(test) { return true; }
    let name = format!("{}::{test}", module_path!().split_once("::").unwrap().1);
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &name, "--test-threads=1"])
        .env(CHILD, test)
        .env("LOCUST_NATIVE_DATA", root.join("native"))
        .env("HOME", root.join("home"))
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("APPDATA", root.join("appdata"))
        .output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success() && stdout.contains("1 passed"), "{stdout}
{}", String::from_utf8_lossy(&output.stderr));
    false
}
fn owned_shell(folder: &Path, marker: &str) -> (terminal::Terminal, String) {
    let term = terminal::Terminal::open(folder, Path::new("/bin/sh"),
        &["-c", &format!("echo $$ > {marker}; exec sleep 120")]).unwrap();
    let until = std::time::Instant::now() + WAIT;
    let marker = folder.join(marker);
    loop {
        if let Some(pid) = fs::read_to_string(&marker).ok().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()) {
            return (term, pid);
        }
        assert!(std::time::Instant::now() < until, "the terminal's owned process must publish its PID");
        std::thread::sleep(Duration::from_millis(5));
    }
}
fn listed(pid: &str) -> bool {
    !String::from_utf8_lossy(&Command::new("/bin/ps").args(["-p", pid, "-o", "pid="])
        .output().unwrap().stdout).trim().is_empty()
}

// case: refuses an unknown folder or shell before spawning
// Electron: apps/desktop/src/main/a-terminal-belongs-to-the-person-and-ends-with-the-app.test.ts:48–55.
#[test]
fn terminal_refuses_unknown_folder_or_shell_without_starting_one() {
    let temp = Temp::new();
    let marker = temp.0.join("spawned");
    let cmd = format!("touch '{}'", marker.display());
    assert_eq!(
        terminal::Terminal::open(&temp.0.join("absent"), Path::new("/bin/sh"), &["-c", &cmd]).err().as_deref(),
        Some("Choose a project folder first. Your terminals are unchanged."),
    );
    assert!(!marker.exists());
    let mut state = State::default();
    state.terminal.test_open = Some(Arc::new(|_, _| panic!("unknown shell reached spawn")));
    add_shell(&mut state, Some("invented.exe"));
    assert_eq!(state.terminal.error.as_deref(), Some("That shell is unavailable. Your terminals are unchanged."));
    assert!(state.terminal.open_job.is_none(), "unknown shell must not enqueue an open");
    assert!(state.terminal.tabs.is_empty());
}

// case: closing a tab ends only that shell and quitting ends every remaining shell
// Electron: apps/desktop/src/main/a-terminal-belongs-to-the-person-and-ends-with-the-app.test.ts:56–65.
#[test]
fn close_and_app_disposal_end_only_tabs_owned_by_that_request() {
    let temp = Temp::new();
    if !in_own_process("close_and_app_disposal_end_only_tabs_owned_by_that_request", &temp.0) { return; }
    let (first, first_pid) = owned_shell(&temp.0, "first.pid");
    let (second, second_pid) = owned_shell(&temp.0, "second.pid");
    let mut state = State::default();
    state.terminal.tabs.extend([first.into(), second.into()]);
    close_tab(&mut state, 0);
    super::wait_closed(&mut state);
    assert!(!listed(&first_pid), "close must end and reap the specified shell");
    assert!(listed(&second_pid), "close must leave the other shell running");
    crate::on_quit(&mut state, &mut Tx::default());
    assert!(!listed(&second_pid), "the actual window quit path must end and reap the remaining shell");
    assert!(state.terminal.tabs.is_empty());
    add(&mut state);
    assert_eq!(state.terminal.error.as_deref(), Some("Locust is closing. No terminal was started."));
    assert!(state.terminal.open_job.is_none());
}

// case: a quit during an unfinished spawn ends the late shell too
// Electron: apps/desktop/src/main/a-terminal-belongs-to-the-person-and-ends-with-the-app.test.ts:66–76.
#[test]
fn quitting_waits_for_an_admitted_late_shell_to_be_ended() {
    let temp = Temp::new();
    if !in_own_process("quitting_waits_for_an_admitted_late_shell_to_be_ended", &temp.0) { return; }
    let folder = temp.0.clone();
    let (started, entered) = mpsc::channel();
    let (finish, finish_spawn) = mpsc::channel();
    let finish_spawn = Mutex::new(finish_spawn);
    let mut state = State::default();
    state.terminal.opening = OpenHost::default();
    let host = state.terminal.opening.clone();
    state.terminal.test_open = Some(Arc::new(move |_, _| {
        started.send(()).unwrap();
        crate::invariants::lock(&finish_spawn).recv_timeout(WAIT).unwrap();
        Ok(owned_shell(&folder, "late.pid").0)
    }));
    add(&mut state);
    entered.recv_timeout(WAIT).unwrap();
    let release = std::thread::spawn(move || {
        let until = std::time::Instant::now() + WAIT;
        while !host.closing() {
            assert!(std::time::Instant::now() < until, "quit marks admission closed before waiting");
            std::thread::sleep(Duration::from_millis(5));
        }
        finish.send(()).unwrap();
    });
    // Keep the observable cleanup inside this actual close callback, not a poll
    // that might coincidentally receive and drop the late PTY on another frame.
    crate::on_quit(&mut state, &mut Tx::default());
    let pid = fs::read_to_string(temp.0.join("late.pid")).expect("quit awaits even an unfinished spawn");
    assert!(!listed(pid.trim()), "quit cannot finish while the late PTY remains alive");
    assert!(state.terminal.open_job.is_none());
    assert!(state.terminal.tabs.is_empty());
    release.join().unwrap();
}

// case: limits concurrent opens even while their folders are still being resolved
// Electron: apps/desktop/src/main/a-terminal-belongs-to-the-person-and-ends-with-the-app.test.ts:106–116.
#[test]
fn the_host_counts_eight_requests_before_their_folders_resolve() {
    let host = OpenHost::default();
    let requests: Vec<_> = (0..8).map(|_| host.reserve(0).expect("one of the eight allowed opens")).collect();
    assert_eq!(host.reserve(0).err(), Some("Close a terminal tab before opening another."), "unresolved requests reserve tabs");
    assert_eq!(host.reserve(1).err(), Some("Close a terminal tab before opening another."));
    drop(requests);
    assert!(host.reserve(7).is_ok(), "a completed or refused request releases its reservation");
    assert!(host.reserve(8).is_err());
}
