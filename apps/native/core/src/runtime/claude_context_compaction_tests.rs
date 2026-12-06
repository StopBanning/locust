use super::*;

fn reported_compaction(trigger: &str, prompt: &str) -> Vec<Event> {
    let mut command = Command::new("python3");
    command.args(["-c", r#"
import json, sys
sys.stdin.readline()
print(json.dumps({"type": "system", "subtype": "init", "session_id": "fixture_session"}), flush=True)
print(json.dumps({"type": "system", "subtype": "compact_boundary", "session_id": "fixture_session",
                  "compact_metadata": {"trigger": sys.argv[1], "pre_tokens": 300000}}), flush=True)
print(json.dumps({"type": "result", "subtype": "success", "session_id": "fixture_session",
                  "result": "Ready", "num_turns": 1}), flush=True)
"#, trigger]);
    let mut runtime = Claude::spawn(&mut command).unwrap();
    runtime.start(&Turn {
        prompt: prompt.into(),
        folder: std::env::temp_dir(),
        model: None,
        effort: None,
        resume: None,
        mode: Mode::Ask,
        approvals: None,
        mission_id: "context_fixture".into(),
        run_id: "context_run".into(),
    }).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut rows = Vec::new();
    while Instant::now() < deadline {
        if let Some(event) = runtime.next_event().unwrap() {
            match event.kind.as_str() {
                "run.completed" => return rows,
                "run.failed" | "run.cancelled" => panic!("stand-in stopped early: {}", event.payload),
                "adapter.diagnostic" if event.payload["code"] == "claude.context_compacted" => rows.push(event),
                _ => {}
            }
        }
    }
    panic!("stand-in did not finish");
}

fn assert_compaction(trigger: &str, prompt: &str, message: &str) {
    let rows = reported_compaction(trigger, prompt);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].payload["level"], "info");
    assert_eq!(rows[0].payload["terminal"], false);
    assert_eq!(rows[0].payload["message"], message);
}

// case: Claude Code rail: an automatic compaction reports one quiet diagnostic
#[test]
fn an_automatic_compaction_reports_one_quiet_diagnostic() {
    assert_compaction("auto", "Summarize the fixture.",
        "The conversation outgrew the model's context, so Claude Code summarized it and carried on from the summary.");
}

// case: Claude Code rail: a requested compaction reports one diagnostic that says it was asked for
#[test]
fn a_requested_compaction_reports_one_diagnostic_that_says_it_was_asked_for() {
    assert_compaction("manual", "/compact",
        "Claude Code summarized the conversation so far, as asked, and carries on from the summary.");
}
