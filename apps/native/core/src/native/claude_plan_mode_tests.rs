//! A Claude turn in Plan starts Claude Code in its own plan mode and is not told Locust's "PLAN FIRST" (round 32 piece 1,
//! Colin's ask 50, 7 Dec 2026), through the engine: the arguments and the first user line a stand-in Claude Code is
//! handed.
use super::*;

/// A stand-in Claude Code that writes its arguments and the prompt it was handed, then answers one turn in the shape
/// `claude_run_env_tests` uses.
fn telling_claude(t: &Temp, log: &Path) -> Option<(PathBuf, Vec<String>)> {
    let fake = t.0.join("claude_plan_mode_fake.py");
    let py = r#"import json, sys
log_path = sys.argv[1]
line = sys.stdin.readline()
told = json.loads(line)["message"]["content"]
with open(log_path, 'a', encoding='utf-8') as f:
    f.write(json.dumps({'args': sys.argv[2:], 'told': told}) + '\n')
def send(v):
    print(json.dumps(v), flush=True)
send({"type": "system", "subtype": "init", "session_id": "33b21513-a4fb-478d-ad84-21cb7ef30571", "cwd": "/tmp", "tools": ["Read"], "mcp_servers": [], "model": "synthetic-model", "permissionMode": "plan", "slash_commands": [], "claude_code_version": "2.1.336", "agents": [], "skills": []})
send({"type": "assistant", "message": {"id": "msg_plan", "content": [{"type": "text", "text": "OK"}]}})
send({"type": "result", "subtype": "success", "is_error": False, "result": "OK"})
try:
    sys.stdin.read()
except Exception:
    pass
"#;
    fs::write(&fake, py).unwrap();
    Some((PathBuf::from("python3"), vec![fake.to_string_lossy().into_owned(), log.to_string_lossy().into_owned()]))
}

pub(super) fn claude_told(t: &Temp, mode: &str, prompt: &str) -> (Vec<String>, String) {
    let log = t.0.join(format!("claude_told_{mode}.jsonl"));
    let _g = hooks::install(t.store(), telling_claude(t, &log));
    let mut job = claude_job(t, None, prompt);
    job.teammate.runs_in = mode.into();
    let run = send(job).unwrap();
    finished(&run.conversation_id);
    let line = fs::read_to_string(&log).unwrap_or_default();
    let run: Value = serde_json::from_str(line.lines().last().unwrap_or_else(|| panic!("{mode}: Claude Code was not started"))).unwrap();
    let args = run["args"].as_array().unwrap().iter().filter_map(Value::as_str).map(str::to_owned).collect();
    (args, run["told"].as_str().unwrap_or_default().to_owned())
}

fn permission_mode(args: &[String]) -> &str {
    let at = args.iter().position(|a| a == "--permission-mode").unwrap_or_else(|| panic!("{args:?}"));
    args[at + 1].as_str()
}

#[test]
fn a_claude_plan_turn_runs_in_claude_codes_plan_mode_and_is_not_told_to_plan() {
    let t = Temp::new();
    let (args, told) = claude_told(&t, "plan", "Add retries to the fetch helper.");
    assert_eq!(permission_mode(&args), "plan", "{args:?}");
    assert!(told.contains("Add retries to the fetch helper."), "{told}");
    assert!(!told.contains("PLAN FIRST"), "{told}");
    assert!(!told.contains("numbered steps, in the order you would do them"), "{told}");
}

#[test]
fn a_claude_ask_turn_stays_in_default_and_accept_edits_in_accept_edits() {
    let t = Temp::new();
    let (ask, told) = claude_told(&t, "ask", "What does LOCUST.md say?");
    assert_eq!(permission_mode(&ask), "default", "{ask:?}");
    assert!(!told.contains("PLAN FIRST"), "{told}");
    let (edits, _) = claude_told(&t, "accept-edits", "Fix the typo.");
    assert_eq!(permission_mode(&edits), "acceptEdits", "{edits:?}");
}

/// A stand-in Claude Code in Plan that asks Locust's own bridge, as Claude Code's permission tool does, to write its plan
/// file and then a project file, and writes down each answer.
fn plan_writing_claude(t: &Temp, log: &Path, plan: &Path, project_file: &Path) -> Option<(PathBuf, Vec<String>)> {
    let fake = t.0.join("claude_plan_write_fake.py");
    let py = r#"import json, socket, sys
log_path, plan_path, project_path = sys.argv[1:4]
args = sys.argv[4:]
sys.stdin.readline()
config = json.load(open(args[args.index('--mcp-config') + 1]))
host = config['mcpServers']['locust']['args'][1]
answers = {}
for name, path in (('plan', plan_path), ('project', project_path)):
    s = socket.socket(socket.AF_UNIX)
    s.settimeout(20)
    s.connect(host)
    s.sendall((json.dumps({'tool_name': 'Write', 'tool_use_id': 'toolu_' + name, 'input': {'file_path': path, 'content': '# Plan\n1. One step\n'}}) + '\n').encode())
    try:
        answers[name] = json.loads(s.makefile().readline())
    except Exception as e:
        answers[name] = {'behavior': 'no answer: ' + type(e).__name__}
with open(log_path, 'a', encoding='utf-8') as f:
    f.write(json.dumps(answers) + '\n')
def send(v):
    print(json.dumps(v), flush=True)
send({"type": "system", "subtype": "init", "session_id": "33b21513-a4fb-478d-ad84-21cb7ef30572", "cwd": "/tmp", "tools": ["Read", "Write"], "mcp_servers": [], "model": "synthetic-model", "permissionMode": "plan", "slash_commands": [], "claude_code_version": "2.1.336", "agents": [], "skills": []})
send({"type": "assistant", "message": {"id": "msg_plan", "content": [{"type": "text", "text": "OK"}]}})
send({"type": "result", "subtype": "success", "is_error": False, "result": "OK"})
try:
    sys.stdin.read()
except Exception:
    pass
"#;
    fs::write(&fake, py).unwrap();
    let arg = |p: &Path| p.to_string_lossy().into_owned();
    Some((PathBuf::from("python3"), vec![arg(&fake), arg(log), arg(plan), arg(project_file)]))
}

#[test]
fn a_claude_plan_turn_saves_its_plan_file_and_nothing_else_with_no_card() {
    // 9 Dec 2026, Claude Code 2.1.336: Plan writes its plan to <config>/plans before ExitPlanMode.
    let t = Temp::new();
    let plans = crate::runtime::permission_bridge::claude_plans_dir(&[]).expect("a home folder");
    let log = t.0.join("claude_plan_write.jsonl");
    let project_file = t.0.join("hello.py");
    let _g = hooks::install(t.store(), plan_writing_claude(&t, &log, &plans.join("locust-test-plan.md"), &project_file));
    let mut job = claude_job(&t, None, "Plan a --name flag for hello.py.");
    job.teammate.runs_in = "plan".into();
    let run = send(job).unwrap();
    finished(&run.conversation_id);
    let answers: Value = serde_json::from_str(fs::read_to_string(&log).unwrap().lines().last().unwrap()).unwrap();
    assert_eq!(answers["plan"]["behavior"], "allow", "{answers}");
    assert_eq!(answers["project"]["behavior"], "deny", "{answers}");
    assert_eq!(answers["project"]["message"], crate::runtime::permission_bridge::PLAN_WRITE_REFUSED);
    assert!(crate::native::approvals_channel().waiting_for_mission(&run.conversation_id).is_empty(), "neither write asked the person");
}
