//! Electron's a-remote-control-server-lives-only-while-enabled.test.ts, against a launcher that records what it was
//! asked and lets each test say what the process does. Nothing here runs `claude remote-control`, and nothing ever
//! answers Claude Code's trust question.
use super::*;
use std::sync::mpsc;

#[derive(Default)]
struct Fake {
    spawned: Mutex<Vec<(PathBuf, Vec<String>, PathBuf)>>,
    kills: Mutex<u32>,
    setups: Mutex<Vec<(PathBuf, PathBuf)>>,
    events: Mutex<Option<Events>>,
    discovers: Mutex<u32>,
    /// The process closes by itself when it is killed (Electron's autoClose).
    auto_close: bool,
    found: Mutex<Option<Result<Option<PathBuf>, String>>>,
    /// Discovery waits for this before it answers.
    hold: Mutex<Option<mpsc::Receiver<()>>>,
    spawn_fails: Option<String>,
    setup_fails: Option<String>,
}

struct FakeChild(Arc<Fake>);
impl Owned for FakeChild {
    fn pid(&self) -> u32 {
        24680
    }
    fn kill_tree(&self) {
        *self.0.kills.lock().unwrap() += 1;
        if self.0.auto_close {
            let events = self.0.events.lock().unwrap().clone();
            // Later, as a process reports its end: never from inside the kill.
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(5));
                if let Some(events) = events {
                    events.closed(None);
                }
            });
        }
    }
}

struct Launch(Arc<Fake>);
impl Launcher for Launch {
    fn discover(&self) -> Result<Option<PathBuf>, String> {
        *self.0.discovers.lock().unwrap() += 1;
        let hold = self.0.hold.lock().unwrap().take();
        if let Some(hold) = hold {
            let _ = hold.recv();
        }
        self.0.found.lock().unwrap().clone().unwrap_or_else(|| Ok(Some(PathBuf::from("/fake/claude"))))
    }
    fn spawn(&self, program: &Path, args: &[&str], cwd: &Path, events: Events) -> Result<Box<dyn Owned>, String> {
        if let Some(why) = &self.0.spawn_fails {
            return Err(why.clone());
        }
        self.0.spawned.lock().unwrap().push((program.to_path_buf(), args.iter().map(|a| a.to_string()).collect(), cwd.to_path_buf()));
        *self.0.events.lock().unwrap() = Some(events);
        Ok(Box::new(FakeChild(self.0.clone())))
    }
    fn open_setup(&self, program: &Path, cwd: &Path) -> Result<(), String> {
        self.0.setups.lock().unwrap().push((program.to_path_buf(), cwd.to_path_buf()));
        self.0.setup_fails.clone().map_or(Ok(()), Err)
    }
}

fn world_with(fake: Fake, deadline: Duration) -> (RemoteControl, Arc<Fake>) {
    let fake = Arc::new(fake);
    let service = RemoteControl::with_deadline(Arc::new(Launch(fake.clone())), Box::new(|| PathBuf::from("/project")), deadline);
    (service, fake)
}

fn world(auto_close: bool) -> (RemoteControl, Arc<Fake>) {
    world_with(Fake { auto_close, ..Default::default() }, Duration::from_millis(4000))
}

fn events(fake: &Fake) -> Events {
    fake.events.lock().unwrap().clone().expect("a process was started")
}

/// Until `done`, or fail: the setup terminal opens on a thread of its own.
fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn starts_off_and_runs_no_discovery_or_command_until_enabled() {
    let (service, fake) = world(true);
    assert_eq!(service.snapshot(), RemoteControlState::default());
    assert!(fake.spawned.lock().unwrap().is_empty());
    assert_eq!(*fake.discovers.lock().unwrap(), 0);
}

#[test]
fn runs_exactly_server_mode_with_worktree_spawning_and_the_locust_name_in_the_folder() {
    let (service, fake) = world(true);
    service.set_enabled(true);
    assert_eq!(
        fake.spawned.lock().unwrap().clone(),
        vec![(PathBuf::from("/fake/claude"), vec!["remote-control".into(), "--spawn".into(), "worktree".into(), "--name".into(), "Locust".into()], PathBuf::from("/project"))]
    );
    assert!(!REMOTE_CONTROL_ARGS.contains(&"-p"));
    assert_eq!(service.snapshot().phase, Phase::Starting);
    events(&fake).spawned();
    assert_eq!(service.snapshot().phase, Phase::Running);
    service.dispose();
}

#[test]
fn enabling_twice_owns_just_one_server_and_still_receives_its_spawn_event() {
    let (service, fake) = world(true);
    service.set_enabled(true);
    service.set_enabled(true);
    events(&fake).spawned();
    assert_eq!(fake.spawned.lock().unwrap().len(), 1);
    assert_eq!(service.snapshot().phase, Phase::Running);
    service.dispose();
}

#[test]
fn switching_off_kills_only_the_owned_tree_and_waits_until_the_process_reports_close() {
    let (service, fake) = world(false);
    service.set_enabled(true);
    let off = { let service = service.clone(); std::thread::spawn(move || service.set_enabled(false)) };
    until("the kill", || *fake.kills.lock().unwrap() == 1);
    std::thread::sleep(Duration::from_millis(30));
    assert!(!off.is_finished(), "off returned before the process closed");
    assert_eq!(service.snapshot().phase, Phase::Stopping);
    events(&fake).closed(None);
    let state = off.join().unwrap();
    assert!(!state.enabled);
    assert_eq!(state.phase, Phase::Off);
}

#[test]
fn quitting_waits_for_the_owned_process_to_close_and_refuses_any_later_enable() {
    let (service, fake) = world(false);
    service.set_enabled(true);
    let quitting = { let service = service.clone(); std::thread::spawn(move || service.dispose()) };
    until("the kill", || *fake.kills.lock().unwrap() == 1);
    std::thread::sleep(Duration::from_millis(30));
    assert!(!quitting.is_finished());
    events(&fake).closed(None);
    quitting.join().unwrap();
    service.set_enabled(true);
    assert_eq!(fake.spawned.lock().unwrap().len(), 1);
    assert!(!service.snapshot().enabled);
}

#[test]
fn a_pending_discovery_cannot_start_a_server_after_off_or_quit() {
    for quit in [false, true] {
        let (tx, rx) = mpsc::channel();
        let (service, fake) = world_with(Fake { auto_close: true, hold: Mutex::new(Some(rx)), ..Default::default() }, Duration::from_millis(4000));
        let starting = { let service = service.clone(); std::thread::spawn(move || service.set_enabled(true)) };
        until("discovery to begin", || *fake.discovers.lock().unwrap() == 1);
        if quit { service.dispose() } else { service.set_enabled(false); }
        tx.send(()).unwrap();
        starting.join().unwrap();
        assert!(fake.spawned.lock().unwrap().is_empty(), "quit: {quit}");
        assert!(!service.snapshot().enabled);
    }
}

#[test]
fn discovery_errors_are_shown_verbatim_without_starting_a_command() {
    let (service, fake) = world_with(Fake { found: Mutex::new(Some(Err("exact discovery error\r\n  next".into()))), ..Default::default() }, Duration::from_millis(4000));
    let state = service.set_enabled(true);
    assert_eq!((state.error.as_deref(), state.enabled, state.phase), (Some("exact discovery error\r\n  next"), false, Phase::Error));
    assert!(fake.spawned.lock().unwrap().is_empty());
}

#[test]
fn missing_claude_code_leaves_the_switch_off_with_installation_help() {
    let (service, fake) = world_with(Fake { found: Mutex::new(Some(Ok(None))), ..Default::default() }, Duration::from_millis(4000));
    let state = service.set_enabled(true);
    assert!(state.error.as_deref().is_some_and(|e| e.contains("not installed")), "{state:?}");
    assert!(fake.spawned.lock().unwrap().is_empty());
}

// case: A spawn exception is preserved verbatim.
// Electron: apps/desktop/src/main/a-remote-control-server-lives-only-while-enabled.test.ts:76.
#[test]
fn a_spawn_failure_is_kept_verbatim() {
    let (service, _) = world_with(Fake { spawn_fails: Some("spawn EPERM: exact".into()), ..Default::default() }, Duration::from_millis(4000));
    let state = service.set_enabled(true);
    assert_eq!((state.error.as_deref(), state.enabled), (Some("spawn EPERM: exact"), false));
}

#[test]
fn an_asynchronous_spawn_error_and_close_remain_an_error() {
    let (service, fake) = world(true);
    service.set_enabled(true);
    events(&fake).error("spawn ENOENT: exact");
    events(&fake).closed(Some(-2));
    let state = service.snapshot();
    assert_eq!((state.error.as_deref(), state.phase, state.enabled), (Some("spawn ENOENT: exact"), Phase::Error, false));
}

#[test]
fn first_lines_whitespace_ansi_bytes_and_a_split_character_survive_unchanged() {
    let (service, fake) = world(true);
    service.set_enabled(true);
    let line = "  first\r\nhttps://claude.ai/code/session_fake\r\n\u{1b}[31m\u{1F41B}\u{1b}[0m\n";
    let bytes = line.as_bytes();
    let split = line.find('\u{1F41B}').unwrap() + 1;
    events(&fake).output(Stream::Stdout, &bytes[..split]);
    events(&fake).output(Stream::Stdout, &bytes[split..]);
    events(&fake).output(Stream::Stderr, b"  exact error\r\n");
    let state = service.snapshot();
    assert_eq!(state.stdout, line);
    assert_eq!(state.stderr, "  exact error\r\n");
    service.dispose();
}

#[test]
fn a_failed_server_keeps_stderr_and_exit_code_without_translating_or_retrying() {
    let (service, fake) = world(true);
    service.set_enabled(true);
    events(&fake).output(Stream::Stderr, b"Remote Control requires a claude.ai subscription\r\n");
    events(&fake).closed(Some(1));
    let state = service.snapshot();
    assert_eq!(state.stderr, "Remote Control requires a claude.ai subscription\r\n");
    assert_eq!((state.exit_code, state.phase, state.enabled), (Some(Some(1)), Phase::Error, false));
    assert_eq!(fake.spawned.lock().unwrap().len(), 1);
}

#[test]
fn a_server_that_exits_successfully_turns_the_switch_off_without_a_retry() {
    let (service, fake) = world(true);
    service.set_enabled(true);
    events(&fake).closed(Some(0));
    let state = service.snapshot();
    assert_eq!((state.phase, state.enabled, state.exit_code), (Phase::Ended, false, Some(Some(0))));
    assert_eq!(fake.spawned.lock().unwrap().len(), 1);
}

#[test]
fn stops_for_a_trust_question_without_answering_and_opens_setup_only_after_close() {
    for line in ["Trust /project? [y/N]", "Trust /project? \u{1b}[31m[y/N]\u{1b}[0m", "Workspace not trusted", "Enable Remote Control? (y/n)"] {
        let (service, fake) = world(false);
        service.set_enabled(true);
        events(&fake).output(Stream::Stdout, &line.as_bytes()[..9]);
        events(&fake).output(Stream::Stdout, &line.as_bytes()[9..]);
        until("the kill", || *fake.kills.lock().unwrap() == 1);
        std::thread::sleep(Duration::from_millis(30));
        assert!(fake.setups.lock().unwrap().is_empty(), "setup opened before the server closed: {line}");
        events(&fake).closed(None);
        until("the setup terminal", || !fake.setups.lock().unwrap().is_empty());
        let state = service.snapshot();
        assert_eq!((state.phase, state.enabled, state.stdout.as_str()), (Phase::NeedsPerson, false, line));
        assert_eq!(fake.setups.lock().unwrap().clone(), vec![(PathBuf::from("/fake/claude"), PathBuf::from("/project"))]);
    }
}

// case: Electron apps/desktop/src/main/claude-remote-control.ts:104–108 opens trust setup with the server's launch and cwd.
#[test]
fn trust_setup_uses_the_spawned_program_and_folder_even_after_settings_change() {
    let folder = Arc::new(Mutex::new(PathBuf::from("/original/project")));
    let fake = Arc::new(Fake::default());
    let service = RemoteControl::with_deadline(
        Arc::new(Launch(fake.clone())),
        Box::new({
            let folder = folder.clone();
            move || folder.lock().unwrap().clone()
        }),
        Duration::from_secs(4),
    );
    service.set_enabled(true);
    let server = events(&fake);
    server.output(Stream::Stderr, b"Workspace not trusted");
    until("the owned server to receive its trust stop", || *fake.kills.lock().unwrap() == 1);
    *folder.lock().unwrap() = PathBuf::from("/new/project");
    *fake.found.lock().unwrap() = Some(Ok(Some(PathBuf::from("/new/claude"))));
    assert!(fake.setups.lock().unwrap().is_empty(), "must wait for server close");
    server.closed(None);
    until("the setup terminal", || !fake.setups.lock().unwrap().is_empty());
    assert_eq!(fake.setups.lock().unwrap().as_slice(), &[(PathBuf::from("/fake/claude"), PathBuf::from("/original/project"))], "setup must use the exact server launch and folder");
    assert_eq!(*fake.discovers.lock().unwrap(), 1);
    assert_eq!(service.snapshot().phase, Phase::NeedsPerson);
}

// case: Does not open a setup window if %s happens while ending for trust.
// Electron: apps/desktop/src/main/a-remote-control-server-lives-only-while-enabled.test.ts:112.
#[test]
fn no_setup_terminal_opens_when_off_or_quit_happens_while_ending_for_trust() {
    for quit in [false, true] {
        let (service, fake) = world(false);
        service.set_enabled(true);
        events(&fake).output(Stream::Stderr, b"Workspace not trusted");
        until("the kill", || *fake.kills.lock().unwrap() == 1);
        let ending = { let service = service.clone(); std::thread::spawn(move || if quit { service.dispose() } else { service.set_enabled(false); }) };
        until("off or quit to supersede trust setup", || service.lock().generation > 1);
        events(&fake).closed(None);
        ending.join().unwrap();
        std::thread::sleep(Duration::from_millis(50));
        assert!(fake.setups.lock().unwrap().is_empty(), "quit: {quit}");
    }
}

#[test]
fn a_setup_terminal_failure_is_kept_verbatim_and_leaves_the_server_off() {
    let (service, fake) = world_with(Fake { auto_close: true, setup_fails: Some("terminal failed: exact".into()), ..Default::default() }, Duration::from_millis(4000));
    service.set_enabled(true);
    events(&fake).output(Stream::Stderr, b"Workspace not trusted");
    until("the refusal", || service.snapshot().error.is_some());
    let state = service.snapshot();
    assert_eq!((state.enabled, state.error.as_deref(), state.phase), (false, Some("terminal failed: exact"), Phase::Error));
}

// case: Retains bounded first output independently for both streams and still detects a later trust error.
// Electron: apps/desktop/src/main/a-remote-control-server-lives-only-while-enabled.test.ts:123.
#[test]
fn keeps_bounded_first_output_for_each_stream_and_still_sees_a_later_trust_question() {
    let (service, fake) = world(true);
    service.set_enabled(true);
    events(&fake).output(Stream::Stdout, "x".repeat(70_000).as_bytes());
    events(&fake).output(Stream::Stderr, "y".repeat(70_000).as_bytes());
    let state = service.snapshot();
    assert_eq!((state.stdout.len(), state.stderr.len(), state.truncated), (65536, 65536, true), "retains only the first 65,536 bytes of each stream");
    assert_eq!((state.stdout, state.stderr, state.truncated), ("x".repeat(65536), "y".repeat(65536), true));
    events(&fake).output(Stream::Stderr, b"Workspace not trusted");
    until("the setup terminal", || fake.setups.lock().unwrap().len() == 1);
}

// case: A termination timeout is an error and does not pretend the process ended or start another one.
// Electron: apps/desktop/src/main/a-remote-control-server-lives-only-while-enabled.test.ts:130.
#[test]
fn a_termination_timeout_is_an_error_and_starts_no_other_server() {
    let (service, fake) = world_with(Fake::default(), Duration::from_millis(5));
    service.set_enabled(true);
    let state = service.set_enabled(false);
    assert_eq!((state.phase, state.enabled, state.error.as_deref()), (Phase::Error, false, Some(DID_NOT_END)));
    service.set_enabled(true);
    assert_eq!(fake.spawned.lock().unwrap().len(), 1, "a child without a close receipt still owns the slot");
    events(&fake).closed(None);
}

// case: An older off request cannot overwrite a newer startup.
// Electron: apps/desktop/src/main/a-remote-control-server-lives-only-while-enabled.test.ts:149.
#[test]
fn an_earlier_off_cannot_overwrite_a_later_start() {
    let (service, fake) = world(true);
    let (paused, at_stop) = mpsc::channel();
    let (resume, released) = mpsc::channel();
    service.shared.before_off_stop.lock().unwrap().replace(Box::new(move || {
        paused.send(()).unwrap();
        released.recv_timeout(Duration::from_secs(5)).unwrap();
    }));
    let old_off = { let service = service.clone(); std::thread::spawn(move || service.set_enabled(false)) };
    at_stop.recv_timeout(Duration::from_secs(5)).unwrap();
    let startup = service.set_enabled(true);
    events(&fake).spawned();
    resume.send(()).unwrap();
    let state = old_off.join().unwrap();
    assert_eq!(startup.phase, Phase::Starting);
    assert_eq!((state.enabled, state.phase), (true, Phase::Running), "the earlier off leaves the newer child running");
    assert_eq!(state, service.snapshot());
    assert_eq!(*fake.kills.lock().unwrap(), 0);
    service.dispose();
}

#[test]
fn repeated_trust_output_opens_setup_only_once() {
    let (service, fake) = world(true);
    service.set_enabled(true);
    events(&fake).output(Stream::Stdout, b"Workspace not trusted");
    events(&fake).output(Stream::Stderr, b"Workspace not trusted");
    until("the setup terminal", || !fake.setups.lock().unwrap().is_empty());
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(fake.setups.lock().unwrap().len(), 1);
}

#[test]
fn an_ended_process_reports_nothing_into_a_later_one() {
    let (service, fake) = world(true);
    service.set_enabled(true);
    let first = events(&fake);
    first.closed(Some(0));
    service.set_enabled(true);
    first.output(Stream::Stdout, b"late words");
    first.closed(Some(1));
    let state = service.snapshot();
    assert_eq!((state.stdout.as_str(), state.phase), ("", Phase::Starting));
    service.dispose();
}

// Electron's a-remote-control-switch-shows-claudes-own-words.test.tsx: the line under the switch.
#[test]
fn the_switch_says_where_it_stands_first() {
    let state = |phase, exit_code| RemoteControlState { phase, exit_code, ..Default::default() };
    assert!(says(&state(Phase::Off, None)).starts_with("Off. When on, you can start Claude Code sessions in this folder from claude.ai"));
    assert!(says(&state(Phase::Running, None)).starts_with("On. Start a session in this folder"));
    assert_eq!(says(&state(Phase::NeedsPerson, None)), "Complete setup in the Claude Code terminal, then enable this switch again.");
    assert_eq!(says(&state(Phase::Error, Some(Some(1)))), "Claude Code reported a problem (exit 1).");
    assert_eq!(says(&state(Phase::Error, Some(None))), "Claude Code reported a problem (exit unknown).");
    assert_eq!(says(&state(Phase::Error, None)), "Claude Code reported a problem.");
    assert_eq!(says(&state(Phase::Stopping, None)), "Waiting for Claude Code to end\u{2026}");
}

// case: A cmd shim uses the existing launcher quoting instead of enabling a shell.
// Electron: apps/desktop/src/main/a-remote-control-server-lives-only-while-enabled.test.ts:136–142.
#[test]
fn a_cmd_shim_gets_one_verbatim_line_from_the_shared_launcher() {
    let system = Path::new(r"C:\Windows");
    let shim = Path::new(r"C:\a b\claude.cmd");
    let (host, line) = cmd_launch(shim, &REMOTE_CONTROL_ARGS, system).unwrap().unwrap();
    assert_eq!(host, system.join("System32").join("cmd.exe"), "uses the system command host");
    assert_eq!(line, r#"/d /s /c "C:\a^ b\claude.cmd ^"remote-control^" ^"--spawn^" ^"worktree^" ^"--name^" ^"Locust^"""#,
        "one already-quoted remote-control argument");
    assert!(!REMOTE_CONTROL_ARGS.contains(&"-p"));
    assert!(cmd_launch(shim, &["line\nbreak"], system).is_err(), "the shared launcher still refuses unrepresentable arguments");
    assert!(cmd_launch(Path::new(r"C:\a b\claude.exe"), &REMOTE_CONTROL_ARGS, system).unwrap().is_none(),
        "a native executable does not get a command interpreter");
}

// case: Off Windows the owned server has its own process group for ending the tree.
// Electron: apps/desktop/src/main/a-remote-control-server-lives-only-while-enabled.test.ts:144–147.
#[cfg(unix)]
#[test]
fn the_real_unix_remote_launcher_owns_and_ends_its_process_group() {
    use std::os::unix::fs::PermissionsExt;
    struct LocalExecutable(PathBuf);
    impl Drop for LocalExecutable {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }
    const LOCAL_CLAUDE: &str = "LOCUST_TEST_REMOTE_GROUP_CLAUDE";
    if let Some(expected) = std::env::var_os(LOCAL_CLAUDE).map(PathBuf::from) {
        let launcher = RealLauncher { store: None };
        assert_eq!(launcher.discover().unwrap().as_ref(), Some(&expected), "the real launcher discovers Claude Code, not Codex");
        let cwd = expected.parent().unwrap().to_path_buf();
        let service = RemoteControl::new(Arc::new(launcher), Box::new(move || cwd.clone()));
        let start = service.set_enabled(true);
        let pid = service.lock().child.as_ref().map(|child| child.pid()).unwrap_or_else(|| panic!("{start:?}"));
        let group = unsafe { libc::getpgid(pid as i32) };
        service.dispose();
        assert_eq!(group, pid as i32, "the launched server needs its own process group");
        assert!(service.lock().child.is_none(), "disposal waits for the owned process to close");
        assert!(!service.snapshot().enabled);
        return;
    }
    let folder = LocalExecutable(std::env::temp_dir().join(format!("locust-remote-group-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos())));
    std::fs::create_dir(&folder.0).unwrap();
    for file in ["claude", "codex"] {
        let script = folder.0.join(file);
        // Bounded idle process, no real CLI, endpoint or prompt. Exec keeps the PID even if group creation is broken.
        std::fs::write(&script, "#!/bin/sh\nexec /bin/sleep 20\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    // Discovery reads PATH; contain the fixture to a fresh process instead of mutating shared test state.
    let module = module_path!().split_once("::").unwrap().1;
    let test = format!("{module}::the_real_unix_remote_launcher_owns_and_ends_its_process_group");
    let tested = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &test, "--nocapture"])
        .env("PATH", &folder.0).env(LOCAL_CLAUDE, folder.0.join("claude"))
        .output().unwrap();
    assert!(tested.status.success(), "isolated launcher failed:\n{}\n{}",
        String::from_utf8_lossy(&tested.stdout), String::from_utf8_lossy(&tested.stderr));
    assert!(String::from_utf8_lossy(&tested.stdout).contains("1 passed"), "the actual Unix launcher test ran in the child");
}

fn setup_test_store() -> (std::path::PathBuf, crate::store::Store) {
    let root = std::env::temp_dir().join(format!("locust-rc-terminal-{}-{}", std::process::id(), crate::invariants::unique_nanos()));
    let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    (root, store)
}

// apps/desktop/src/main/a-remote-control-setup-question-belongs-to-the-person.test.ts:27
// case: macOS opens the same normal Claude setup command with its environment, not a server.
#[test]
fn mac_setup_passes_the_captured_ordinary_command_to_the_terminal() {
    let (root, store) = setup_test_store();
    let program = Path::new("/fake folder/node");
    let cwd = Path::new("/project");
    let prefix = vec!["/fake folder/claude.js".to_owned()];
    let env = [("ELECTRON_RUN_AS_NODE", "1")];
    let mut opens = 0;
    let result = open_mac_setup_with(&store, cwd, program, &prefix, &env, |file, args, folder, script, _, vars| {
        opens += 1;
        assert_eq!(file, program, "setup uses the captured executable, not another launcher");
        assert_eq!(args, prefix.as_slice(), "setup must open the ordinary command without server arguments");
        assert_eq!(folder, cwd);
        assert_eq!(vars, env.as_slice());
        assert_eq!(script.extension().and_then(|s| s.to_str()), Some("command"));
        assert_eq!(crate::runtime_terminal::mac_script_with_env(file, args, folder, vars),
            "#!/bin/zsh -l\nrm -f -- \"$0\"\ncd '/project' || exit 1\nexport ELECTRON_RUN_AS_NODE='1'\nexec '/fake folder/node' '/fake folder/claude.js'\n");
        Ok(())
    });
    assert!(result.is_ok());
    assert_eq!(opens, 1);
    let _ = std::fs::remove_dir_all(root);
}

// apps/desktop/src/main/a-remote-control-setup-question-belongs-to-the-person.test.ts:33
// case: macOS terminal failures are shown verbatim.
#[test]
fn mac_setup_reports_the_terminal_refusal_without_rewording_it() {
    let (root, store) = setup_test_store();
    let mut opens = 0;
    let result = open_mac_setup_with(&store, Path::new("/project"), Path::new("/fake/claude"), &[], &[],
        |_, _, _, _, _, _| { opens += 1; Err("exact mac error".into()) });
    assert_eq!(opens, 1);
    assert_eq!(result, Err("exact mac error".to_owned()), "backend refusal must reach the setup state verbatim");
    let _ = std::fs::remove_dir_all(root);
}
