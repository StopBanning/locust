//! An account's Claude run (CLAUDE_CONFIG_DIR = the account's home, agent_accounts::env_for) writes its plan to
//! `<home>/plans`, not `~/.claude/plans` (9 Dec 2026, Claude Code 2.1.336): the run's own reader takes that folder from
//! the command it starts, so an empty ExitPlanMode still shows the plan.
use super::*;

fn plan_card(config_dir: Option<&str>, plan_path: &str) -> Option<Event> {
    let mut command = Command::new("python3");
    command.args(["-c", r##"
import json, sys
sys.stdin.readline()
def send(v):
    print(json.dumps(v), flush=True)
send({"type": "system", "subtype": "init", "session_id": "plan_fixture"})
send({"type": "assistant", "message": {"id": "msg_w", "content": [{"type": "tool_use", "id": "toolu_w", "name": "Write",
      "input": {"file_path": sys.argv[1], "content": "# Plan\n1. Add the flag\n2. Print the name\n"}}]}})
send({"type": "assistant", "message": {"id": "msg_x", "content": [{"type": "tool_use", "id": "toolu_x", "name": "ExitPlanMode", "input": {}}]}})
send({"type": "result", "subtype": "success", "session_id": "plan_fixture", "result": "Ready", "num_turns": 1})
"##, plan_path]);
    if let Some(dir) = config_dir {
        command.env("CLAUDE_CONFIG_DIR", dir);
    }
    let mut runtime = Claude::spawn(&mut command).unwrap();
    runtime.start(&Turn {
        prompt: "Plan a --name flag.".into(),
        folder: std::env::temp_dir(),
        model: None,
        effort: None,
        resume: None,
        mode: Mode::Plan,
        approvals: None,
        mission_id: "plan_fixture".into(),
        run_id: "plan_run".into(),
    }).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut card = None;
    while Instant::now() < deadline {
        if let Some(event) = runtime.next_event().unwrap() {
            match event.kind.as_str() {
                "plan.updated" => card = Some(event),
                "run.completed" => return card,
                "run.failed" | "run.cancelled" => panic!("stand-in stopped early: {}", event.payload),
                _ => {}
            }
        }
    }
    panic!("stand-in did not finish");
}

#[test]
fn an_accounts_run_shows_the_plan_it_wrote_under_its_own_home() {
    let home = "/data/agent-accounts/account_0123456789abcdef0123456789abcdef";
    let card = plan_card(Some(home), &format!("{home}/plans/add-a-flag.md")).expect("the plan card");
    assert_eq!(card.payload["plan"].as_array().map(Vec::len), Some(2), "{}", card.payload);
}

#[test]
fn a_run_with_no_account_reads_no_other_folder_as_its_plan() {
    let home = "/data/agent-accounts/account_0123456789abcdef0123456789abcdef";
    assert!(plan_card(None, &format!("{home}/plans/add-a-flag.md")).is_none());
}
