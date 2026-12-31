//! The Claude start in `run_turn` goes through `Claude::launch`: a turn already stopped when its runtime would start is
//! never launched, and is recorded as the person's stop (process-runner.ts abortBeforeLaunchError).
use super::*;

#[test]
fn a_claude_turn_stopped_before_its_launch_is_never_started_and_is_recorded_as_stopped() {
    let t = Temp::new();
    let store = t.store();
    let mark = t.0.join("launched");
    let mut command = Command::new("/usr/bin/touch");
    command.arg(&mark);
    let writer = LedgerWriter::create_runtime(&store, "mission_stopped_early", "Do work.", "account-default", "claude", "claude", &[], None)
        .unwrap();
    let path = writer.path.clone();
    let turn = Turn {
        prompt: "Do work.".into(),
        folder: t.0.join("work"),
        model: None,
        effort: None,
        resume: None,
        mode: Mode::Ask,
        approvals: None,
        mission_id: "mission_stopped_early".into(),
        run_id: "run_mission_stopped_early".into(),
    };
    run_turn(
        writer,
        command,
        turn,
        Arc::new(AtomicBool::new(true)),
        Registered(Vec::new(), None, None),
        "claude".into(),
        Channel::new(),
        None,
        store,
        false,
        false,
        None,
        None,
        None,
    );
    std::thread::sleep(Duration::from_millis(300));
    assert!(!mark.exists(), "a stopped turn's Claude was launched");
    assert_eq!(kinds(&path).last().map(String::as_str), Some("run.cancelled"), "{:?}", kinds(&path));

    // Also test Claude::launch directly so run_turn's earlier stop check cannot mask a broken guard in Claude::launch.
    let direct_mark = t.0.join("launched-direct");
    let mut direct_command = Command::new("/usr/bin/touch");
    direct_command.arg(&direct_mark);
    let err = match Claude::launch(&mut direct_command, &Arc::new(AtomicBool::new(true))) {
        Ok(_) => panic!("Claude::launch must refuse an already-stopped turn"),
        Err(err) => err,
    };
    assert_eq!(err.kind(), io::ErrorKind::Interrupted, "{err}");
    assert!(!direct_mark.exists(), "Claude::launch spawned a stopped command");

    // And prove run_turn launches Claude via Claude::launch (which attaches `flag`) rather than bare Claude::spawn:
    // while Claude waits inside ask_claude, only the flag carried by Claude::launch can unblock the wait.
    let script = t.0.join("claude-asks-once.py");
    fs::write(
        &script,
        r#"import json, sys
sys.stdin.readline()
print(json.dumps({"type": "control_request", "request_id": "req_1", "request": {"subtype": "can_use_tool", "tool_name": "Bash", "input": {"command": "ls"}}}), flush=True)
sys.stdin.readline()
"#,
    )
    .unwrap();
    let mut ask_cmd = Command::new("python3");
    ask_cmd.arg(&script);
    let ask_writer = LedgerWriter::create_runtime(&t.store(), "mission_claude_cancel_wired", "Do work.", "account-default", "claude", "claude", &[], None).unwrap();
    let ask_channel = Channel::new();
    let ask_flag = Arc::new(AtomicBool::new(false));
    let ask_turn = Turn {
        prompt: "Do work.".into(),
        folder: t.0.join("work"),
        model: None,
        effort: None,
        resume: None,
        mode: Mode::ApproveEach,
        approvals: Some(ask_channel.clone()),
        mission_id: "mission_claude_cancel_wired".into(),
        run_id: "run_mission_claude_cancel_wired".into(),
    };
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let thread_store = t.store();
    let thread_channel = ask_channel.clone();
    let thread_flag = ask_flag.clone();
    let handle = std::thread::spawn(move || {
        run_turn(
            ask_writer,
            ask_cmd,
            ask_turn,
            thread_flag,
            Registered(Vec::new(), None, None),
            "claude".into(),
            thread_channel,
            None,
            thread_store,
            false,
            false,
            None,
            None,
            None,
        );
        let _ = done_tx.send(());
    });
    wait("the Claude approval card", || !ask_channel.waiting_for_mission("mission_claude_cancel_wired").is_empty());
    ask_flag.store(true, Ordering::SeqCst);
    let unblocked = done_rx.recv_timeout(crate::load_waits::UNDER_LOAD).is_ok();
    if !unblocked {
        ask_channel.release("mission_claude_cancel_wired");
    }
    handle.join().unwrap();
    assert!(unblocked, "run_turn did not pass the stop flag to Claude via Claude::launch");
}
