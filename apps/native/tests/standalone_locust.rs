//! Exercise the real Cargo-built command with its own loopback door. No window, global install or live account.

use locust_core::cli_client::CONNECTION_FILE;
use locust_core::door::{Caller, Door, Settings};
use locust_core::door_tools::ToolResult;
use serde_json::{Value, json};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        // A count as well as the time: this file's tests run at once, and two of them can read the same microsecond
        // (the gate of 28 Nov: create_dir said "File exists").
        static MADE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!("locust-standalone-{}-{n}-{stamp}", std::process::id()));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_locust"));
        cmd.arg("--profile").arg(&self.0);
        cmd
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

type Requests = Arc<Mutex<Vec<(String, Value)>>>;

fn fake(profile: &Temp, reply: impl Fn(&str, &Value) -> ToolResult + Send + Sync + 'static) -> (Door, Requests) {
    let calls: Requests = Arc::default();
    let observed = calls.clone();
    let call: Caller = Arc::new(move |name, args| {
        observed.lock().unwrap().push((name.into(), args.clone()));
        reply(name, args).to_json()
    });
    let door = Door::with(profile.0.clone(), "synthetic Locust", Arc::new(Mutex::new(Settings::default())), call)
        .with_refusal(Arc::new(|| None));
    assert!(door.set_enabled(true).settings.enabled);
    (door, calls)
}

fn ok(value: Value) -> ToolResult { ToolResult::ok(value.to_string()) }

fn team() -> Value {
    json!([{"id":"mate-one","name":"One","runtime":"codex","model":"test-model","runs_in":"ask"}])
}

// case: runs the built teammates command without a live app or a global install
#[test]
fn runs_the_built_teammates_command_without_a_live_app_or_a_global_install() {
    let profile = Temp::new();
    let (_door, calls) = fake(&profile, |name, _| {
        assert_eq!(name, "list_teammates");
        ok(team())
    });
    let out = profile.command().arg("teammates").output().unwrap();
    assert!(out.status.success(), "{:?}", out);
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "One\tmate-one\tcodex\ttest-model\task\n");
    assert!(out.stderr.is_empty());
    assert_eq!(*calls.lock().unwrap(), [("list_teammates".to_owned(), json!({}))]);
}

#[test]
fn a_built_command_with_the_wrong_token_cannot_reach_a_tool() {
    let profile = Temp::new();
    let (_door, calls) = fake(&profile, |_, _| ok(team()));
    let file = profile.0.join(CONNECTION_FILE);
    let mut connection: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let wrong = if connection["token"] == "a".repeat(64) { "b" } else { "a" };
    connection["token"] = json!(wrong.repeat(64));
    let wrong_profile = Temp::new();
    std::fs::write(wrong_profile.0.join(CONNECTION_FILE), connection.to_string()).unwrap();
    let out = wrong_profile.command().arg("teammates").output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8(out.stderr).unwrap().contains("Locust refused this connection"));
    assert!(calls.lock().unwrap().is_empty());
}

#[test]
fn the_built_send_cancels_only_its_request_if_stdout_stops_reading() {
    let profile = Temp::new();
    let (_door, calls) = fake(&profile, |name, args| match name {
        "cli/open" => ok(json!({"sessionId":"id","key":"synthetic capability","teammate":team()[0],"workspace":"fake"})),
        "cli/prompt" | "cli/cancel" | "cli/close" => {
            assert_eq!(args["sessionId"], "id");
            assert_eq!(args["key"], "synthetic capability");
            ok(json!({"ok":true}))
        }
        "cli/poll" => {
            let i = args["after"].as_u64().unwrap() + 1;
            assert!(i <= 10, "a stalled pipe ought to overflow before this");
            ok(json!({"turn":{"phase":"running"},"events":[{"sequence":i,"itemId":format!("chunk-{i}"),
                "operation":"append","text":"x".repeat(1_200_000)}],"approvals":[],"cursor":i}))
        }
        _ => ToolResult::refused("Unexpected request."),
    });
    let mut child = profile.command().args(["send","mate-one","Synthetic request"])
        .stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    // Keep the pipe open. Never read it until the process exits.
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if child.try_wait().unwrap().is_some() { break; }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("a blocked terminal held the actual process open");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8(out.stderr).unwrap().contains("The terminal did not keep up with the reply."));
    let calls = calls.lock().unwrap();
    let started = calls.iter().find(|(n, _)| n == "cli/prompt").unwrap();
    assert_eq!(started.1["message"], "Synthetic request");
    let cancels: Vec<_> = calls.iter().filter(|(n, _)| n == "cli/cancel").collect();
    assert_eq!(cancels.len(), 1);
    assert!(started.1["requestId"].is_string());
    assert_eq!(cancels[0].1["requestId"], started.1["requestId"]);
    assert_eq!(calls.last().unwrap().0, "cli/close");
    assert!(!calls.iter().any(|(n, _)| n == "cli/decide"));
}

#[test]
fn the_built_acp_command_routes_to_the_existing_agent() {
    let profile = Temp::new();
    let mut child = profile.command().args(["acp", "--teammate", "One"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    writeln!(child.stdin.take().unwrap(), "{}", json!({
        "jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1}
    })).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{:?}", out);
    assert!(out.stderr.is_empty());
    let reply: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(reply["result"]["protocolVersion"], 1);
}

// case: speaks newline-framed JSON on real stdio and stops its turn on EOF
// packages/cli/test/an-editor-can-talk-to-a-locust-teammate.test.ts:149-180: the built command, `acp`, over its own
// stdin and stdout; the in-process pipes test (acp_agent_sessions_tests.rs) drives acp_stdio, not the binary.
#[test]
fn the_built_acp_command_speaks_on_real_stdio_and_stops_its_turn_on_eof() {
    use std::io::{BufRead, BufReader};
    let profile = Temp::new();
    let key = "synthetic capability";
    let (_door, calls) = fake(&profile, move |name, _| match name {
        "list_teammates" => ok(team()),
        "cli/open" => ok(json!({"sessionId":"session-one","key":key,"teammate":team()[0],"workspace":"/project"})),
        "cli/poll" => ok(json!({"turn":{"phase":"running"},"cursor":0,"events":[],"approvals":[]})),
        _ => ok(json!({"ok":true})),
    });
    let mut child = profile.command().arg("acp")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let (lines_tx, lines) = std::sync::mpsc::channel();
    let stdout = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            if lines_tx.send(line.unwrap()).is_err() {
                return;
            }
        }
    });
    let mut said = Vec::new();
    let mut until = |what: &str| {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if said.iter().any(|l: &String| l.contains(what)) {
                return;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "no {what} in {said:?}");
            if let Ok(line) = lines.recv_timeout(left) {
                said.push(line);
            }
        }
    };
    writeln!(stdin, "{}", json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1}})).unwrap();
    until("protocolVersion");
    writeln!(stdin, "{}", json!({"jsonrpc":"2.0","id":2,"method":"session/new","params":{"cwd":"/project","mcpServers":[]}})).unwrap();
    until("configOptions");
    let opened: Value = serde_json::from_str(said.iter().find(|l| l.contains("configOptions")).unwrap()).unwrap();
    let session = opened["result"]["sessionId"].as_str().unwrap().to_owned();
    writeln!(stdin, "{}", json!({"jsonrpc":"2.0","id":3,"method":"session/prompt","params":{"sessionId":session,"prompt":[{"type":"text","text":"Start"}]}})).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while !calls.lock().unwrap().iter().any(|(n, _)| n == "cli/poll") {
        assert!(Instant::now() < deadline, "the turn never reached its poll");
        std::thread::sleep(Duration::from_millis(10));
    }
    drop(stdin);
    let deadline = Instant::now() + Duration::from_secs(20);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("the command did not end at EOF");
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    reader.join().unwrap();
    said.extend(lines.try_iter());
    let mut errors = String::new();
    std::io::Read::read_to_string(&mut child.stderr.take().unwrap(), &mut errors).unwrap();
    assert_eq!(status.code(), Some(0), "{errors}");
    let names: Vec<String> = calls.lock().unwrap().iter().map(|(n, _)| n.clone()).collect();
    assert!(names.iter().any(|n| n == "cli/cancel"), "{names:?}");
    assert!(names.iter().any(|n| n == "cli/close"), "{names:?}");
    for line in &said {
        let value: Value = serde_json::from_str(line).unwrap();
        assert_eq!(value["jsonrpc"], "2.0", "{line}");
        assert!(!line.contains(key), "{line}");
    }
    assert_eq!(errors, "");
}
