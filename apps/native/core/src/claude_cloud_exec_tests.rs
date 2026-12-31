//! This computer's Claude Code run for a follow-up's receipt (`run_exec`, Electron's `execFile` in index.ts's
//! `createClaudeCloud`): a shell script stands in for Claude Code, never the real one.

use super::{ClaudeCloud, ClaudeLaunch, CloudPlatform, CloudSendResult, ExecOptions, run_exec};
use std::collections::BTreeMap;
use std::path::PathBuf;

struct Temp(PathBuf);

impl Temp {
    fn new(label: &str) -> Self {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("locust-cloud-exec-{label}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path.canonicalize().unwrap())
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(unix)]
fn script(dir: &std::path::Path, body: &str) -> String {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join("claude");
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path.to_string_lossy().into_owned()
}

#[cfg(unix)]
#[test]
fn a_run_keeps_stdout_apart_from_what_it_said_in_its_folder_with_its_environment() {
    let dir = Temp::new("run");
    let file = script(&dir.0, r#"echo "{\"ok\":true,\"in\":\"$(pwd)\",\"task\":\"$LOCUST_CLAUDE_CLOUD_TASK\",\"arg\":\"$1\"}"; echo 'a warning' >&2; exit 3"#);
    let env = BTreeMap::from([("LOCUST_CLAUDE_CLOUD_TASK".to_string(), "Fix it".to_string())]);
    let options = ExecOptions { cwd: dir.0.to_string_lossy().into(), env, verbatim: false };
    // A different test's fork may briefly retain the script writer after our
    // write has closed. Linux then refuses direct exec (ETXTBSY) before any
    // stdout exists. Keep a writer here to prove the exact run_exec result,
    // and use the ordinary interpreter for this *fixture* body. The real CLI
    // launch code is unchanged: stdout, stderr, cwd, env and $1 are still
    // the same observations of run_exec.
    #[cfg(target_os = "linux")]
    let inherited_writer = {
        let held = std::fs::OpenOptions::new().write(true).open(&file).unwrap();
        let direct = run_exec(&file, &["--cloud".into()], &options);
        assert_eq!(direct.code, -1);
        assert!(direct.stdout.is_none());
        assert!(direct.output.contains("Text file busy"), "{}", direct.output);
        held
    };
    let ran = run_exec("/bin/sh", &[file, "--cloud".into()], &options);
    #[cfg(target_os = "linux")]
    drop(inherited_writer);
    let stdout = ran.stdout.expect("stdout kept apart");
    assert_eq!(ran.code, 3);
    assert_eq!(
        stdout.trim(),
        format!(r#"{{"ok":true,"in":"{}","task":"Fix it","arg":"--cloud"}}"#, dir.0.display())
    );
    assert!(!stdout.contains("a warning"));
    assert_eq!(ran.output, format!("{stdout}a warning\n"));
}

#[test]
fn a_run_that_cannot_start_says_why_with_no_stdout() {
    let ran = run_exec("/nonexistent/claude", &[], &ExecOptions { cwd: String::new(), env: BTreeMap::new(), verbatim: false });
    assert_eq!(ran.code, -1);
    assert!(ran.stdout.is_none());
    assert!(!ran.output.is_empty());
}

#[cfg(unix)]
#[test]
fn a_follow_up_on_this_computer_is_confirmed_by_claude_codes_receipt() {
    let dir = Temp::new("send");
    let file = script(&dir.0, r#"printf '%s\n' "$@" > args.txt; echo '{"ok":true}'"#);
    let store = dir.0.join("claude-cloud.json");
    let sessions = serde_json::json!({ "sessions": [{ "id": "cc_0123456789abcdef0123", "startedAt": "2026-10-02T20:00:00.000Z",
        "prompt": "Fix the cart total", "folder": dir.0.to_string_lossy(), "sessionId": "session_01G8RT9yXr7dbhVM7EUzpvEa" }] });
    std::fs::write(&store, sessions.to_string()).unwrap();
    let launch = file.clone();
    let claude = ClaudeCloud::new(&store, CloudPlatform::Darwin, move || {
        // The fake is a shell body, not an installed Claude executable. Its
        // positional arguments still start with the actual Claude arguments.
        Some(ClaudeLaunch { discovered_path: launch.clone(), executable_path: "/bin/sh".into(), prefix_args: vec![launch.clone()], env: None })
    })
    .with_exec(run_exec);
    assert_eq!(claude.send("cc_0123456789abcdef0123", "Also the tax"), CloudSendResult::Ok);
    let args = std::fs::read_to_string(dir.0.join("args.txt")).unwrap();
    assert_eq!(args, "-p\n--cloud\nsession_01G8RT9yXr7dbhVM7EUzpvEa\n--output-format\njson\nAlso the tax\n");
}

#[cfg(unix)]
#[test]
fn a_run_that_never_answers_is_ended_with_what_it_started() {
    let dir = Temp::new("timeout");
    let options = ExecOptions { cwd: dir.0.to_string_lossy().into_owned(), env: BTreeMap::new(), verbatim: false };
    let began = std::time::Instant::now();
    let ran = super::run_exec_within(
        "/bin/sh",
        &["-c".into(), "sleep 8 & echo $! > child.pid; wait".into()],
        &options,
        std::time::Duration::from_millis(500),
    );
    assert_eq!((ran.code, ran.stdout), (-1, None));
    assert!(began.elapsed() < std::time::Duration::from_secs(120));

    let pid = std::fs::read_to_string(dir.0.join("child.pid")).expect("the command started a child");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        let status = std::process::Command::new("ps").args(["-o", "stat=", "-p", pid.trim()]).output().unwrap();
        let status = String::from_utf8(status.stdout).unwrap();
        if status.trim().is_empty() || status.trim().starts_with('Z') {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "the timed-out command left its child running");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// Written at 300 characters and read back at 300 characters, whatever they weigh in bytes.
#[test]
fn a_task_in_any_alphabet_is_still_in_the_list_the_next_time_it_is_read() {
    let session = super::ClaudeCloudSession {
        id: "cc_abcdef".into(), started_at: "2026-10-02T20:00:00.000Z".into(), prompt: "\u{0439}".repeat(300), folder: "/work".into(),
        teammate_id: None, session_id: None, url: None, title: Some("\u{2014}".repeat(120)), note: Some("\u{00e9}".repeat(400)),
    };
    let read = super::session_from_json(&super::session_to_json(&session)).expect("it reads back");
    assert_eq!((read.prompt, read.title, read.note), (session.prompt, session.title, session.note));
}

#[test]
fn a_task_is_never_cut_short_and_a_list_that_cannot_be_read_is_never_written_over() {
    let dir = Temp::new("whole");
    let store = dir.0.join("claude-cloud.json");
    let claude = ClaudeCloud::new(&store, CloudPlatform::Darwin, || panic!("nothing may be started"));
    let folder = dir.0.to_string_lossy().into_owned();
    let refused = |task: &str| match claude.start(&folder, task, None, None) {
        super::ClaudeCloudAnswer::Err { message } => message,
        super::ClaudeCloudAnswer::Ok { .. } => panic!("it was sent"),
    };
    let why = refused(&"x".repeat(4_001));
    assert!(why.contains("up to 4,000 characters") && why.contains("Nothing was sent."), "{why}");
    std::fs::write(&store, "{\"sessions\": [").unwrap();
    let why = refused("Fix the cart total");
    assert!(why.contains("could not read its list") && why.contains("Nothing was sent."), "{why}");
    claude.forget("cc_abcdef");
    assert_eq!(std::fs::read_to_string(&store).unwrap(), "{\"sessions\": [");
}
