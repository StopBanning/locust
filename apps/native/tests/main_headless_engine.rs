//! main.rs's headless replay (`--bench-headless ... --tree`, the real-input capture) leaves no `locust-native --engine`
//! behind, whether it finishes or errors. On 29 Nov each capture started one (`join_engine` from `setup`'s team load) and
//! exited without ending it: 18 engines orphaned to launchd. The real binary is run here on its own data folder, forced
//! onto the native engine as the capture is, and the engine socket in that folder must not answer once it has exited.

// Probes the separate engine process over its Unix domain socket (`engine.sock`).
#![cfg(unix)]

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

struct Temp(PathBuf);
impl Temp {
    fn new(name: &str) -> Self {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        // Short: the engine's socket lives in here and a Unix socket path must stay under 104 bytes.
        let path = std::env::temp_dir().join(format!("hl-{name}-{}-{}", std::process::id(), stamp % 1_000_000_000));
        for sub in ["native", "electron/mission-ledger", "home", "tmp", "config", "codex"] {
            std::fs::create_dir_all(path.join(sub)).unwrap();
        }
        // One unfinished turn, as a scrubbed cut is: the conversation the replay opens.
        let records = [
            r#"{"schemaVersion":27,"recordType":"mission.created","metadata":{"missionId":"mission_replayed","prompt":"first ask","runtime":"codex","model":"sample","createdAt":"2020-06-15T12:00:00Z"}}"#,
            r#"{"schemaVersion":27,"recordType":"mission.event","event":{"sequence":1,"occurredAt":"2020-06-15T12:00:00Z","type":"run.started","payload":{}}}"#,
        ];
        std::fs::write(path.join("electron/mission-ledger/mission_replayed.jsonl"), records.join("\n") + "\n").unwrap();
        Self(path)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The engine answering on `socket`, if any: `ping` is answered `"engine"`.
fn answers(socket: &Path) -> bool {
    let Ok(mut stream) = UnixStream::connect(socket) else { return false };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    if stream.write_all(b"{\"op\":\"ping\"}\n").is_err() {
        return false;
    }
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).is_ok() && line.contains("engine")
}

/// The built `locust-native`, as Cargo names it: `CARGO_BIN_EXE_locust-native` while the test runs, else when it was
/// compiled. Failing both, the profile folder above this test's own (`target/debug/build/<pkg>/<hash>/out/`).
fn binary() -> PathBuf {
    if let Some(path) = std::env::var_os("CARGO_BIN_EXE_locust-native") {
        return PathBuf::from(path);
    }
    if let Some(path) = option_env!("CARGO_BIN_EXE_locust-native") {
        return PathBuf::from(path);
    }
    let exe = std::env::current_exe().unwrap();
    exe.ancestors()
        .map(|dir| dir.join("locust-native"))
        .find(|path| path.is_file())
        .unwrap_or_else(|| panic!("no locust-native built above {}", exe.display()))
}

/// Run the headless replay to its end on `temp`'s folders, then fail if an engine is answering in its data folder. An
/// engine found is shut down first, so a failing run (or a break check) leaves nothing behind either.
fn assert_no_engine_after(temp: &Temp, out: &Path, conversation: &str, seconds: &str) -> std::process::ExitStatus {
    let root = &temp.0;
    let status = Command::new(binary())
        .args(["--bench-headless"])
        .arg(out)
        .args(["--bench-conversation", conversation, "--bench-seconds", seconds, "--tree"])
        .arg(root.join("tree.json"))
        .args(["--now", "1592222700000", "--assume-live"])
        .env("LOCUST_NATIVE_ENGINE", "1")
        .env("LOCUST_NATIVE_DATA", root.join("native"))
        .env("LOCUST_ELECTRON_DATA", root.join("electron"))
        .env("HOME", root.join("home"))
        .env("TMPDIR", root.join("tmp"))
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("CODEX_HOME", root.join("codex"))
        .env_remove("LOCUST_MCP_CONNECTION")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("locust-native runs");
    let socket = root.join("native").join("engine.sock");
    // A started engine is waited for up to five seconds (`join_or_start`): look for a little longer than that.
    let end = Instant::now() + Duration::from_secs(6);
    while Instant::now() < end {
        if answers(&socket) {
            if let Ok(mut stream) = UnixStream::connect(&socket) {
                let _ = stream.write_all(b"{\"op\":\"shut-down\"}\n");
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let _ = BufReader::new(stream).read_line(&mut String::new());
            }
            panic!("the headless replay left an engine answering on {} after it ended ({status})", socket.display());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    status
}

#[test]
fn main_headless_replay_that_finishes_leaves_no_engine() {
    let temp = Temp::new("done");
    let status = assert_no_engine_after(&temp, &temp.0.join("bench.json"), "mission_replayed", "30");
    assert!(status.success(), "the replay itself ended {status}");
    assert!(temp.0.join("tree.json").is_file(), "the replay wrote its tree");
}

#[test]
fn main_headless_replay_that_cannot_write_its_result_leaves_no_engine() {
    let temp = Temp::new("err");
    // Its result's folder is not there: it ends with exit 1 once the capture is drawn.
    let status = assert_no_engine_after(&temp, &temp.0.join("missing").join("bench.json"), "mission_replayed", "30");
    assert_eq!(status.code(), Some(1), "the replay was meant to fail writing its result");
}

#[test]
fn main_headless_replay_that_times_out_leaves_no_engine() {
    let temp = Temp::new("late");
    // No such conversation: rune's capture gives up after the time and exits 2 from inside the vendored crate.
    let status = assert_no_engine_after(&temp, &temp.0.join("bench.json"), "mission_not_there", "3");
    assert_eq!(status.code(), Some(2), "the replay was meant to time out");
}
