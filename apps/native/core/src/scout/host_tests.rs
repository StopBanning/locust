use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::connectors_off::FREE_MODELS_BEST_FIRST;
use crate::ledger;
use crate::native::{hooks, set_open_folder};
use crate::people::{record_owner, save_teammate_id, team};
use crate::store::Store;
use crate::workspace_settings::{self, workspace_id_for};

use super::host::{ScoutHost, ScoutHostDeps, is_free_route, on_diagnostic};
use super::scheduler::FakeScheduler;
use super::{AnswerResult, ScoutDeps, ScoutRoute};

struct HostTemp {
    root: PathBuf,
    work: PathBuf,
    store: Store,
}

impl HostTemp {
    fn new(tag: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "locust_scout_host_{}_{}_{}",
            tag,
            std::process::id(),
            crate::invariants::unique_nanos()
        ));
        let native = root.join("native");
        let electron = root.join("electron");
        let work = root.join("work");
        fs::create_dir_all(native.join("mission-ledger")).unwrap();
        fs::create_dir_all(electron.join("mission-ledger")).unwrap();
        fs::create_dir_all(&work).unwrap();
        let store = Store::new(native, electron).unwrap();
        Self { root, work, store }
    }

    fn seed_workspace(&self) {
        set_open_folder(&self.store, &self.work).unwrap();
    }
}

impl Drop for HostTemp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[cfg(unix)]
#[test]
fn job255_scout_reads_each_saved_look_in_the_local_offset_of_that_day() {
    // TZ is private to this child, not a process-global mutation beside other tests.
    if std::env::var_os("LOCUST_JOB255_SCOUT_TIME_CHILD").is_none() {
        let result=std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact","scout::host_tests::job255_scout_reads_each_saved_look_in_the_local_offset_of_that_day","--nocapture"])
            .env("TZ","America/New_York").env("LOCUST_JOB255_SCOUT_TIME_CHILD","1")
            .output().unwrap();
        assert!(result.status.success(),"{}{}",String::from_utf8_lossy(&result.stdout),String::from_utf8_lossy(&result.stderr));
        return;
    }
    let t=HostTemp::new("historic_look_time");
    let teammate="tm_fixture";
    fs::write(t.store.root().join("scout.json"),json!({"settings":{"on":true,"teammateId":teammate}}).to_string()).unwrap();
    fs::write(t.store.root().join("scout-looks.json"),json!([
        {"at":"2026-10-31T16:00:00Z","until":"2026-11-01T17:00:00Z","looks":2,"raised":[],"aside":[],"off":[]}
    ]).to_string()).unwrap();
    let slot=super::host::asking_scout_slot(&t.store,teammate,None).expect("the saved Scout route");
    let brief=slot.instructions.expect("the record is attached to the question");
    assert!(brief.contains("The 2 looks from Sat Oct 31, 12:00 PM to Sun Nov 1, 12:00 PM:"),"{brief}");
}

#[test]
fn is_free_route_matches_opencode_kilo_and_acp_free_routes() {
    assert!(is_free_route(
        "opencode",
        Some("opencode/deepseek-v4.1-flash-free")
    ));
    assert!(is_free_route(
        "opencode",
        Some("opencode/nemotron-3.5-lightning-free")
    ));
    assert!(!is_free_route("opencode", Some("opencode/x-free-pro")));
    assert!(!is_free_route("opencode", None));

    assert!(is_free_route("kilo", Some("kilo/kilo-auto/free")));
    assert!(is_free_route("kilo", Some("openrouter/qwen:free")));
    assert!(!is_free_route("kilo", Some("kilo/claude-sonnet")));

    assert!(is_free_route(
        "acp",
        Some("acp_1::opencode/glm-5.3-flash-free")
    ));
    assert!(!is_free_route("acp", Some("acp_1::anthropic/claude-sonnet")));
    assert!(!is_free_route("codex", Some("gpt-5.4-mini-free")));
}

#[test]
fn next_free_model_picks_untried_best_first_and_never_leaves_free_routes() {
    let t = HostTemp::new("free_fallback");
    let deps = ScoutHostDeps::new(t.store.clone());

    let paid_id = deps
        .make_teammate(&ScoutRoute {
            runtime: "codex".into(),
            model: "gpt-5.4-mini".into(),
            account: None,
        })
        .unwrap();
    assert_eq!(deps.next_free_model(&paid_id, &[]), None);

    // Swap teammate to free OpenCode model directly via save_teammate_id on a fresh store.
    let t2 = HostTemp::new("free_fallback_2");
    let deps2 = ScoutHostDeps::new(t2.store.clone());
    let first_free = FREE_MODELS_BEST_FIRST[0];
    let second_free = FREE_MODELS_BEST_FIRST[1];
    let third_free = FREE_MODELS_BEST_FIRST[2];
    let free_id = deps2
        .make_teammate(&ScoutRoute {
            runtime: "opencode".into(),
            model: first_free.into(),
            account: None,
        })
        .unwrap();
    assert_eq!(
        deps2.next_free_model(&free_id, &[]),
        Some(second_free.to_owned())
    );
    assert_eq!(
        deps2.next_free_model(&free_id, &[second_free.to_owned()]),
        Some(third_free.to_owned())
    );
    let all: Vec<String> = FREE_MODELS_BEST_FIRST
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    assert_eq!(deps2.next_free_model(&free_id, &all), None);
}

#[test]
fn make_teammate_and_teammate_exists_create_and_reuse_keeps_watch_teammate() {
    let t = HostTemp::new("make_mate");
    let deps = ScoutHostDeps::new(t.store.clone());

    let first_id = deps
        .make_teammate(&ScoutRoute {
            runtime: "codex".into(),
            model: "account-default".into(),
            account: None,
        })
        .unwrap();
    assert!(deps.teammate_exists(&first_id).unwrap());

    // Calling make_teammate again reuses the existing Custom / Keeps watch teammate.
    let reused_id = deps
        .make_teammate(&ScoutRoute {
            runtime: "claude".into(),
            model: "claude-sonnet-4-6".into(),
            account: None,
        })
        .unwrap();
    assert_eq!(reused_id, first_id);

    let roster = team(&t.store).unwrap();
    assert_eq!(roster["teammates"].as_array().unwrap().len(), 1);
    assert_eq!(roster["teammates"][0]["name"], "Scout");
    assert_eq!(roster["teammates"][0]["hue"], "teal");
    assert_eq!(roster["teammates"][0]["role"], "Custom");
    assert_eq!(roster["teammates"][0]["roleTitle"], "Keeps watch");
    assert_eq!(roster["teammates"][0]["route"]["mode"], "ask");
    assert!(!deps.teammate_exists("tm_missing").unwrap());
}

#[test]
fn make_teammate_skips_taken_names_until_scout_2() {
    let t = HostTemp::new("taken_name");
    save_teammate_id(
        &t.store,
        json!({
            "name": "Scout",
            "hue": "lime",
            "role": "Custom",
            "roleTitle": "Other work",
            "route": {"runtime": "codex", "model": "account-default", "mode": "ask"}
        }),
    )
    .unwrap();
    let deps = ScoutHostDeps::new(t.store.clone());
    let id = deps
        .make_teammate(&ScoutRoute {
            runtime: "codex".into(),
            model: "account-default".into(),
            account: None,
        })
        .unwrap();
    let mate = deps
        .team()
        .unwrap()
        .into_iter()
        .find(|m| m.teammate_id == id)
        .unwrap();
    assert_eq!(mate.name, "Scout 2");
}

#[test]
fn brief_facts_counts_newest_80_excluding_own_looks_and_answer_of_reads_transcript() {
    let t = HostTemp::new("brief_facts");
    let deps = ScoutHostDeps::new(t.store.clone());
    let dir = t.store.ledger_dir().unwrap();

    // 90 non-own missions with explicit mtimes: oldest 10 failed, newest 80 completed, plus 1 even newer own look.
    let base_secs: u64 = 1_700_000_000;
    let base = std::time::UNIX_EPOCH + Duration::from_secs(base_secs);
    for i in 0..90u64 {
        let id = format!("m_{i:03}");
        let end_type = if i < 10 {
            "run.failed"
        } else {
            "run.completed"
        };
        let payload = if end_type == "run.failed" {
            json!({"message": "Boom"})
        } else {
            json!({"usage": {}})
        };
        let content = format!(
            "{}\n{}\n",
            json!({"schemaVersion":27,"recordType":"mission.created","metadata":{"missionId":id,"prompt":"Task","runtime":"codex","model":"gpt-5.4-mini","createdAt":"2026-01-01T00:00:00Z"}}),
            json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":1,"type":end_type,"payload":payload}})
        );
        let path = dir.join(format!("{id}.jsonl"));
        fs::write(&path, content).unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(base + Duration::from_secs(i))
            .unwrap();
    }
    let own_content = format!(
        "{}\n{}\n{}\n",
        json!({"schemaVersion":27,"recordType":"mission.created","metadata":{"missionId":"look_1","prompt":"Look","runtime":"codex","model":"gpt-5.4-mini","createdAt":"2026-01-01T00:00:00Z","startedBy":{"kind":"scout"}}}),
        json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":1,"type":"message.delta","payload":{"itemId":"a1","text":"ITEM 1\nTAKE: Ok."}}}),
        json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":2,"type":"run.completed","payload":{}}})
    );
    let own_path = dir.join("look_1.jsonl");
    fs::write(&own_path, own_content).unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(&own_path)
        .unwrap()
        .set_modified(base + Duration::from_secs(100))
        .unwrap();

    // Sleep 20ms isn't needed if since is in the past; use year 2020.
    let runs = deps
        .brief_facts("2020-01-01T00:00:00.000Z", &["look_1".to_owned()])
        .unwrap();
    assert!(runs.more);
    assert_eq!(runs.finished + runs.failed, 80);
    assert_eq!(runs.finished, 80, "newest 80 must exclude the 10 older failed runs");
    assert_eq!(runs.failed, 0, "oldest failed runs must be outside the newest 80");

    // Narrow window containing only m_089 (base+89s) and look_1 (base+100s) proves look_1 is excluded.
    let since_last = chrono::DateTime::<chrono::Utc>::from_timestamp((base_secs + 89) as i64, 0)
        .unwrap()
        .to_rfc3339();
    let without_own = deps
        .brief_facts(&since_last, &["look_1".to_owned()])
        .unwrap();
    assert!(!without_own.more);
    assert_eq!((without_own.finished, without_own.failed), (1, 0));
    let with_own = deps.brief_facts(&since_last, &[]).unwrap();
    assert_eq!((with_own.finished, with_own.failed), (2, 0));

    assert_eq!(
        deps.answer_of("look_1"),
        AnswerResult::Text("ITEM 1\nTAKE: Ok.".into())
    );
    assert_eq!(
        deps.answer_of("m_000"),
        AnswerResult::Failed("Scout’s model did not answer: Boom".into())
    );
    assert_eq!(
        deps.answer_of("missing_id"),
        AnswerResult::Failed("Scout’s look left no record to read.".into())
    );

    // Check failed_turn + continues_from + owner attribution.
    let tm = save_teammate_id(
        &t.store,
        json!({
            "name": "Wren",
            "role": "Custom",
            "roleTitle": "Builder",
            "route": {"runtime": "codex", "model": "gpt-5.4-mini", "mode": "ask"}
        }),
    )
    .unwrap();
    let child = format!(
        "{}\n{}\n",
        json!({"schemaVersion":27,"recordType":"mission.created","metadata":{"missionId":"m_child","prompt":"Fix build","runtime":"codex","model":"gpt-5.4-mini","createdAt":"2026-01-01T00:00:01Z","continuesFrom":{"missionId":"m_000"}}}),
        json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":1,"type":"run.failed","payload":{"message":"Exit 1"}}})
    );
    fs::write(dir.join("m_child.jsonl"), child).unwrap();
    record_owner(&t.store, "m_child", &tm).unwrap();

    let ft = deps.failed_turn("m_child").unwrap().unwrap();
    assert_eq!(ft.asked, "Fix build");
    assert_eq!(ft.teammate_id.as_deref(), Some(tm.as_str()));
    assert_eq!(ft.name.as_deref(), Some("Wren"));
    assert_eq!(ft.why.as_deref(), Some("Exit 1"));
    assert_eq!(deps.continues_from("m_child").unwrap(), Some("m_000".into()));
}

#[test]
fn run_check_and_has_check_support_run_configured_check_command_and_clip_tail() {
    let t = HostTemp::new("check_cmd");
    t.seed_workspace();
    let deps = ScoutHostDeps::new(t.store.clone());
    assert!(!deps.has_check_support());
    assert_eq!(deps.run_check(), None);

    let ws_id = workspace_id_for(&t.work);
    let mut cmds = BTreeMap::new();
    // Emit 30 lines with one 350-char line inside the final 25-line tail (at index 6), then fail.
    #[cfg(windows)]
    let command={
        // The Windows runner installs python.exe, not the Unix python3 alias.
        // A file also avoids CMD reinterpreting the quoted expression.
        fs::write(t.work.join("check-fixture.py"),"[print('x'*350 if i==6 else f'line-{i}') for i in range(30)]; import sys; sys.exit(1)\n").unwrap();
        "python check-fixture.py".to_owned()
    };
    #[cfg(not(windows))]
    let command="python3 -c \"[print('x'*350 if i==6 else f'line-{i}') for i in range(30)]; import sys; sys.exit(1)\"".to_owned();
    cmds.insert(ws_id,command);
    let mut settings = workspace_settings::load(&t.store).unwrap();
    settings.check_commands = cmds;
    workspace_settings::save(&t.store, &settings).unwrap();

    assert!(deps.has_check_support());
    let ran = deps.run_check().unwrap();
    assert!(!ran.passed);
    assert_eq!(ran.lines.len(), 25);
    assert_eq!(ran.lines[0], "line-5");
    assert_eq!(ran.lines[1].chars().count(), 300);
    assert!(ran.lines[1].ends_with('…'));
    assert_eq!(ran.lines[24], "line-29");
}

#[test]
fn host_end_to_end_turn_on_runs_sealed_look_and_populates_cards_and_notes() {
    let t = HostTemp::new("e2e_sealed");
    t.seed_workspace();

    // Seed a teammate ("Wren") so HAND TO has a roster peer, plus a failing check command so Scout has a fact.
    save_teammate_id(
        &t.store,
        json!({
            "name": "Wren",
            "role": "Custom",
            "roleTitle": "Fixes tests",
            "route": {"runtime": "codex", "model": "gpt-5.4-mini", "mode": "ask"}
        }),
    )
    .unwrap();
    let ws_id = workspace_id_for(&t.work);
    let mut cmds = BTreeMap::new();
    cmds.insert(
        ws_id,
        "python3 -c \"print('check fail 42'); import sys; sys.exit(1)\"".to_owned(),
    );
    let mut settings = workspace_settings::load(&t.store).unwrap();
    settings.check_commands = cmds;
    workspace_settings::save(&t.store, &settings).unwrap();

    // Make workspace a git repo with an initial commit so folder_mark returns Some(...).
    let git_init = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(&t.work)
        .status()
        .unwrap();
    assert!(git_init.success());
    fs::write(t.work.join("README.md"), "hello\n").unwrap();
    let git_add = std::process::Command::new("git")
        .args(["add", "README.md"])
        .current_dir(&t.work)
        .status()
        .unwrap();
    assert!(git_add.success());
    let git_commit = std::process::Command::new("git")
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=scout-test",
            "commit",
            "-q",
            "-m",
            "init",
        ])
        .current_dir(&t.work)
        .status()
        .unwrap();
    assert!(git_commit.success());

    // Wrapper around m1-app-server.py that inspects thread/start + turn/start for sealing and replies with ITEM 1 / NOTE.
    let inspect_log = t.root.join("captured_rpc.jsonl");
    let wrapper = t.root.join("mock_app_server.py");
    let py = r#"import json, sys
log_path = sys.argv[1]
answer = (
    "ITEM 1\n"
    "TAKE: Check failed with check fail 42.\n"
    "HAND TO: Wren\n"
    "DRAFT: Fix check fail 42.\n"
    "NOTE: Check fail 42 appeared right after init.\n"
    "<locust-memory>\nremember :: sealed look must not write memory.\n</locust-memory>"
)
def send(v):
    sys.stdout.write(json.dumps(dict(jsonrpc="2.0", **v)) + "\n")
    sys.stdout.flush()
def notify(method, **params):
    send(dict(method=method, params=dict(threadId="th_scout_1", **params)))

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    m = msg.get("method")
    rid = msg.get("id")
    if m == "initialize":
        send(dict(id=rid, result={}))
    elif m == "config/read":
        send(dict(id=rid, result={"config": {"mcp_servers": {"local": {"command": "node"}, "remote": {"url": "https://example.invalid"}}}}))
    elif m == "thread/start":
        with open(log_path, "a", encoding="utf-8") as f:
            f.write(json.dumps({"method": "thread/start", "params": msg.get("params")}) + "\n")
        send(dict(id=rid, result={"thread": {"id": "th_scout_1"}}))
    elif m == "turn/start":
        with open(log_path, "a", encoding="utf-8") as f:
            f.write(json.dumps({"method": "turn/start", "params": msg.get("params")}) + "\n")
        tid = "tu_scout_1"
        send(dict(id=rid, result={"turn": {"id": tid}}))
        notify("turn/started", turn={"id": tid})
        notify("item/agentMessage/delta", itemId="it_1", operation="replace", delta=answer)
        notify("item/completed", item={"id": "it_1", "type": "agentMessage", "text": answer})
        notify("turn/completed", turn={"id": tid, "status": "completed", "usage": {"input_tokens": 10, "output_tokens": 20}})
"#;
    fs::write(&wrapper, py).unwrap();

    let _g = hooks::install(
        t.store.clone(),
        Some((
            PathBuf::from("python3"),
            vec![
                wrapper.to_string_lossy().into_owned(),
                inspect_log.to_string_lossy().into_owned(),
            ],
        )),
    );

    let sched = FakeScheduler::new(1_760_000_000_000);
    let host = ScoutHost::start_with_scheduler(t.store.clone(), sched);
    // Avoid shelling out to real `gh` during the end-to-end test.
    host.deps.set_gh_hook(Some(Arc::new(|_args, _cwd| {
        Ok("[]".to_owned())
    })));

    host.scout.set(&super::types::ScoutChange {
        watches: Some(super::types::ScoutWatchesPatch {
            check: Some(true),
            ..Default::default()
        }),
        ..Default::default()
    });
    let outcome = host.scout.turn_on(Some(&ScoutRoute {
        runtime: "codex".into(),
        model: "gpt-5.4-mini".into(),
        account: None,
    }));
    let super::TurnOnOutcome::Ok(_) = outcome else {
        panic!("expected TurnOnOutcome::Ok, got {outcome:?}");
    };

    // Wait up to 5 seconds for the sealed turn thread to complete and trigger `on_run_ended`.
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let st = host.scout.state();
        // The take and the note land in two writes, as in Electron (settle, then the note): wait for both.
        if st.cards.iter().any(|c| c.take.is_some()) && !st.notes.is_empty() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for Scout look completion; state={st:?}"
        );
        std::thread::sleep(Duration::from_millis(25));
    }

    let st = host.scout.state();
    assert_eq!(st.cards.len(), 1);
    assert_eq!(
        st.cards[0].take.as_deref(),
        Some("Check failed with check fail 42.")
    );
    let draft = st.cards[0].fact.draft.as_ref().unwrap();
    assert_eq!(draft.name, "Wren");
    assert_eq!(draft.message, "Fix check fail 42.");
    assert_eq!(st.notes.len(), 1);
    assert!(
        st.notes[0].ends_with(": Check fail 42 appeared right after init."),
        "expected dated note, got {:?}",
        st.notes
    );

    // Asking Scout while it runs: its slot carries What Scout saw from the running Scout (index.ts scout.whyBrief()).
    let teammate = host.scout.teammate_id().expect("Scout is on the team");
    let asking = super::host::asking_scout_slot(&t.store, &teammate, None).expect("a turn with Scout's teammate is asking Scout");
    let brief = host.scout.why_brief();
    assert!(!brief.trim().is_empty());
    assert_eq!(asking.instructions.as_deref(), Some(brief.as_str()));
    assert!(asking.sealed && asking.key == format!("scout-chat:{teammate}"));
    // An app's own work sent through the door is not asking Scout, even while Scout runs (asks_scout); a voice call is.
    assert!(super::host::asking_scout_slot(&t.store, &teammate, Some(&serde_json::json!({"kind": "mcp"}))).is_none());
    assert!(super::host::asking_scout_slot(&t.store, &teammate, Some(&serde_json::json!({"kind": "mcp", "via": "voice"}))).is_some());

    // 1. Sealed turn never wrote developerInstructions and applied sealed Codex thread config.
    let rpc_lines: Vec<Value> = fs::read_to_string(&inspect_log)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let thread_start = rpc_lines
        .iter()
        .find(|v| v["method"] == "thread/start")
        .unwrap();
    assert!(thread_start["params"].get("developerInstructions").is_none());
    assert_eq!(thread_start["params"]["sandbox"], "read-only");
    assert_eq!(thread_start["params"]["approvalPolicy"], "never");
    assert_eq!(
        thread_start["params"]["config"]["features.shell_tool"],
        false
    );
    assert_eq!(
        thread_start["params"]["config"]["web_search"],
        "disabled"
    );

    assert_eq!(host.deps.answer_wait_ms(), 180_000);
    // 2. Sealed look wrote only native Scout files, never memories.json or electron/, and is hidden from list_recent.
    assert!(t.store.root().join("scout.json").is_file());
    assert!(t.store.root().join("scout-looks.json").is_file());
    assert!(!t.store.root().join("memories.json").exists());
    assert!(!t.store.electron().join("scout.json").exists());
    assert!(!t.store.electron().join("scout-looks.json").exists());

    let recent = ledger::try_list_recent(&t.store.ledger_dir().unwrap(), 20).unwrap();
    assert!(
        recent.is_empty(),
        "Scout's look should be hidden from recent conversations: {recent:?}"
    );
}

#[test]
fn on_diagnostic_from_opencode_provider_busy_asks_next_free_model() {
    let t = HostTemp::new("diag_retry");
    t.seed_workspace();

    let ws_id = workspace_id_for(&t.work);
    let mut cmds = BTreeMap::new();
    cmds.insert(
        ws_id,
        "python3 -c \"print('check fail busy'); import sys; sys.exit(1)\"".to_owned(),
    );
    let mut settings = workspace_settings::load(&t.store).unwrap();
    settings.check_commands = cmds;
    workspace_settings::save(&t.store, &settings).unwrap();

    let git_init = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(&t.work)
        .status()
        .unwrap();
    assert!(git_init.success());
    fs::write(t.work.join("README.md"), "hello\n").unwrap();
    assert!(
        std::process::Command::new("git")
            .args(["add", "README.md"])
            .current_dir(&t.work)
            .status()
            .unwrap()
            .success()
    );
    assert!(
        std::process::Command::new("git")
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=scout-test",
                "commit",
                "-q",
                "-m",
                "init",
            ])
            .current_dir(&t.work)
            .status()
            .unwrap()
            .success()
    );

    let req_log = t.root.join("opencode_models.jsonl");
    let script = t.root.join("mock_opencode_busy.py");
    let first_free = FREE_MODELS_BEST_FIRST[0];
    let second_free = FREE_MODELS_BEST_FIRST[1];
    let py = r#"import json, os, sys, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import socket; socket.getfqdn = lambda name='': name  # load_waits.rs: a slow name lookup must not hold the server up

log_path = sys.argv[1]
first_model = sys.argv[2]
password = os.environ.get('OPENCODE_SERVER_PASSWORD', '')
import base64
auth = 'Basic ' + base64.b64encode(f'opencode:{password}'.encode()).decode()
state = {'session': None, 'subscribers': [], 'lock': threading.Lock(), 'answer': 'Recovered'}

def publish(event):
    raw = f"data: {json.dumps(event)}\n\n"
    with state['lock']:
        for q in list(state['subscribers']):
            q.append(raw)

class Handler(BaseHTTPRequestHandler):
    protocol_version = 'HTTP/1.1'
    def log_message(self, *args):
        pass
    def _auth(self):
        return self.headers.get('Authorization') == auth
    def _read(self):
        n = int(self.headers.get('Content-Length', '0'))
        body = self.rfile.read(n) if n else b''
        return json.loads(body) if body else None
    def _json(self, code, body):
        data = b'' if body is None else json.dumps(body).encode()
        self.send_response(code)
        self.send_header('Content-Type', 'application/json')
        self.send_header('Content-Length', str(len(data)))
        self.end_headers()
        if data:
            self.wfile.write(data)
    def do_GET(self):
        if not self._auth():
            return self._json(401, {'error': 'unauthorized'})
        if self.path.startswith('/event'):
            self.send_response(200)
            self.send_header('Content-Type', 'text/event-stream')
            self.send_header('Cache-Control', 'no-cache')
            self.send_header('Connection', 'close')
            self.end_headers()
            q = []
            with state['lock']:
                state['subscribers'].append(q)
            try:
                while True:
                    while q:
                        self.wfile.write(q.pop(0).encode())
                        self.wfile.flush()
                    time.sleep(0.02)
            except Exception:
                with state['lock']:
                    if q in state['subscribers']:
                        state['subscribers'].remove(q)
            return
        if self.path.startswith('/session/status'):
            sid = state['session']
            return self._json(200, {sid: {'type': 'idle'}} if sid else {})
        if self.path.startswith('/session/') and self.path.endswith('/message'):
            sid = self.path.split('/')[2]
            return self._json(200, [{
                'info': {'id': 'msg_a', 'role': 'assistant', 'sessionID': sid, 'parentID': 'msg_u', 'finish': 'stop', 'error': None, 'time': {'created': 1, 'completed': 2}},
                'parts': [{'id': 'prt_2', 'type': 'text', 'text': state['answer'], 'messageID': 'msg_a', 'sessionID': sid, 'time': {'end': 1}}]
            }])
        return self._json(404, {'error': 'missing'})
    def do_POST(self):
        if not self._auth():
            return self._json(401, {'error': 'unauthorized'})
        body = self._read()
        if self.path == '/session':
            state['session'] = 'sess1'
            return self._json(200, {'id': 'sess1'})
        if '/prompt_async' in self.path:
            m = (body or {}).get('model') or {}
            model_name = f"{m.get('providerID', '')}/{m.get('modelID', '')}"
            with open(log_path, 'a', encoding='utf-8') as f:
                f.write(json.dumps({'model': model_name}) + '\n')
            sid = 'sess1'
            def work():
                time.sleep(0.03)
                publish({'type': 'message.updated', 'properties': {'sessionID': sid, 'info': {'id': 'msg_u', 'role': 'user', 'sessionID': sid}}})
                publish({'type': 'message.updated', 'properties': {'sessionID': sid, 'info': {'id': 'msg_a', 'role': 'assistant', 'sessionID': sid, 'parentID': 'msg_u'}}})
                if model_name == first_model:
                    publish({'type': 'session.status', 'properties': {'sessionID': sid, 'status': {'type': 'retry', 'message': '429 busy', 'attempt': 1}}})
                    return
                answer = 'ITEM 1\nTAKE: Recovered on next free model.'
                state['answer'] = answer
                publish({'type': 'message.part.updated', 'properties': {'sessionID': sid, 'part': {'id': 'prt_1', 'type': 'step-start', 'messageID': 'msg_a', 'sessionID': sid}}})
                publish({'type': 'message.part.updated', 'properties': {'sessionID': sid, 'part': {'id': 'prt_2', 'type': 'text', 'text': answer, 'messageID': 'msg_a', 'sessionID': sid, 'time': {'end': 1}}}})
                publish({'type': 'message.part.updated', 'properties': {'sessionID': sid, 'part': {'id': 'prt_3', 'type': 'step-finish', 'messageID': 'msg_a', 'sessionID': sid, 'reason': 'stop', 'tokens': {'input': 3, 'output': 2, 'reasoning': 0, 'cache': {'read': 0, 'write': 0}}, 'cost': 0}}})
                publish({'type': 'session.idle', 'properties': {'sessionID': sid}})
            threading.Thread(target=work, daemon=True).start()
            return self._json(200, None)
        if self.path.endswith('/abort'):
            publish({'type': 'session.idle', 'properties': {'sessionID': state['session'] or 'sess1'}})
            return self._json(200, None)
        return self._json(404, {'error': 'missing'})

httpd = ThreadingHTTPServer(('127.0.0.1', 0), Handler)
host, port = httpd.server_address
print(f'listening on http://127.0.0.1:{port}', flush=True)
httpd.serve_forever()
"#;
    fs::write(&script, py).unwrap();

    let _g = hooks::install(
        t.store.clone(),
        Some((
            PathBuf::from("python3"),
            vec![
                script.to_string_lossy().into_owned(),
                req_log.to_string_lossy().into_owned(),
                first_free.to_owned(),
            ],
        )),
    );

    let sched = FakeScheduler::new(1_760_000_000_000);
    let host = ScoutHost::start_with_scheduler(t.store.clone(), sched);
    host.deps
        .set_gh_hook(Some(Arc::new(|_args, _cwd| Ok("[]".to_owned()))));

    host.scout.set(&super::types::ScoutChange {
        watches: Some(super::types::ScoutWatchesPatch {
            check: Some(true),
            ..Default::default()
        }),
        ..Default::default()
    });
    let outcome = host.scout.turn_on(Some(&ScoutRoute {
        runtime: "opencode".into(),
        model: first_free.to_owned(),
        account: None,
    }));
    let super::TurnOnOutcome::Ok(_) = outcome else {
        panic!("expected TurnOnOutcome::Ok, got {outcome:?}");
    };

    // Two runs of a Python server, each started when the machine gets round to it: six seconds was not enough
    // under load. The state is printed if the wait gives up.
    let took = crate::load_waits::wait_for("the provider_busy fallback's card", || host.scout.state().cards.iter().any(|c| c.take.is_some()));
    crate::load_waits::note_time("on_diagnostic_from_opencode_provider_busy_asks_next_free_model", took);

    let st = host.scout.state();
    assert_eq!(st.cards.len(), 1);
    assert_eq!(
        st.cards[0].take.as_deref(),
        Some("Recovered on next free model.")
    );

    let models: Vec<String> = fs::read_to_string(&req_log)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap()["model"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(models, vec![first_free.to_owned(), second_free.to_owned()]);
}

fn use_job127_scout_admission(
    chosen_override: Option<&str>,
    check: impl FnOnce(&str, crate::native::Send, crate::native::Origin),
) {
    let temp = HostTemp::new("job127-scout-admission");
    temp.seed_workspace();
    let host = ScoutHostDeps::new(temp.store.clone());
    let teammate = host
        .make_teammate(&ScoutRoute {
            runtime: "codex".into(),
            model: "gpt-5.4-mini".into(),
            account: None,
        })
        .unwrap();
    let outcome = host.ask_through(&teammate, "Read these cards", chosen_override, |job, origin| {
        check(&teammate, job, origin);
        Ok(crate::engine::Started { conversation_id: "mis-test-look".into(), mode: "ask".into(), turn: None })
    });
    assert!(matches!(
        outcome, super::AskResult::Started { mission_id, run_id }
            if mission_id == "mis-test-look" && run_id == "mis-test-look"
    ));
}

// apps/desktop/src/main/scouts-look-is-sealed.test.ts:12
// case: starts every look in its own slot, sealed
#[test]
fn every_scout_look_has_its_own_sealed_slot_for_the_chosen_model() {
    for (model_override, chosen) in [(None, "gpt-5.4-mini"), (Some("opencode/test-free"), "opencode/test-free")] {
        use_job127_scout_admission(model_override, |teammate, job, origin| {
            let slot = origin.slot.expect("every look has an isolated slot");
            assert_eq!(slot.key, format!("scout:{teammate}:{chosen}"));
            assert_eq!(job.model.as_deref(), Some(chosen));
            assert_eq!(job.prompt, "Read these cards");
            assert!(slot.sealed, "the look must reach admission sealed");
            assert!(job.conversation.is_none());
        });
    }
}

// apps/desktop/src/main/scouts-look-is-sealed.test.ts:16
// case: on the mode that reads and changes nothing
#[test]
fn a_scout_look_is_admitted_in_ask_even_when_the_model_changes() {
    for model_override in [None, Some("opencode/test-free")] {
        use_job127_scout_admission(model_override, |_, _, origin| {
            assert_eq!(origin.mode, Some(crate::approval::Mode::Ask));
        });
    }
}

// Job 197: keep Scout in a real window-side process, and run the sealed fake Codex turn in
// another process answering the actual Server/Client Unix protocol. Both children use a
// private Store; the production API's once-only installation never affects other tests.
#[cfg(unix)] // The separate engine is a Unix-only process; Windows has one local owner.
fn scout_socket_processes(late: bool, reopen: bool, test_name: &str) {
    use crate::engine_api::{self, EngineApi};
    use crate::engine_process::{Client, Server};
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Child, Command, Stdio};
    use std::sync::mpsc;
    use super::types::{ScoutFact, ScoutUrgency, card_of};

    struct KillOnDrop(Child);
    impl Drop for KillOnDrop {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    const STAGE: &str = "LOCUST_SCOUT_SOCKET_TEST_STAGE";
    const ROOT: &str = "LOCUST_SCOUT_SOCKET_TEST_ROOT";
    match std::env::var(STAGE).as_deref() {
        Ok("engine") => {
            let root = PathBuf::from(std::env::var_os(ROOT).unwrap());
            let store = Store::new(root.join("native"), root.join("electron")).unwrap();
            let fake = Some((PathBuf::from("python3"), vec![
                concat!(env!("CARGO_MANIFEST_DIR"), "/../scripts/fixtures/m1-app-server.py").into(),
                "sealed-scout-look".into(),
            ]));
            let _engine = hooks::install(store.clone(), fake);
            let (release, gate) = mpsc::channel();
            let (ended, end) = mpsc::channel();
            *crate::invariants::lock(&hooks::ON_BEFORE_RUNTIME) = Some(Box::new(move || {
                gate.recv_timeout(Duration::from_secs(30)).expect("window never released the fake run");
            }));
            *crate::invariants::lock(&hooks::BEFORE_CARRY_ON) = Some(Box::new(move |_| { ended.send(()).unwrap(); }));
            let _server = Server::start(store.root()).expect("the engine opens its own Unix socket");
            // Both old and new windows receive this initial start line; it is a subscription
            // handshake independent of the new named event. A red baseline reaches the fake turn
            // and only fails after its end, rather than failing because it has no ready notice.
            crate::engine_process::announce_conversation_started(store.root());
            println!("\nSCOUT_SOCKET_READY");
            std::io::stdout().flush().unwrap();
            let mut line = String::new();
            std::io::stdin().lock().read_line(&mut line).unwrap();
            assert_eq!(line.trim(), "release");
            release.send(()).unwrap();
            end.recv_timeout(Duration::from_secs(30)).expect("fake turn never ended");
            println!("\nSCOUT_SOCKET_ENDED");
            std::io::stdout().flush().unwrap();
            line.clear();
            std::io::stdin().lock().read_line(&mut line).unwrap();
            assert_eq!(line.trim(), "close");
        }
        Ok("window") => {
            // Darwin's sun_path is shorter than the long descriptive HostTemp names. Keep the
            // real Unix socket well inside that limit even under the isolated test runner's root.
            let root = std::env::temp_dir().join(format!("sc-{}", std::process::id()));
            let work = root.join("work");
            fs::create_dir_all(&work).unwrap();
            fs::create_dir_all(root.join("electron").join("mission-ledger")).unwrap();
            let store = Store::new(root.join("native"), root.join("electron")).unwrap();
            let temp = HostTemp { root, work, store };
            let child = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", test_name, "--nocapture"])
                .env(STAGE, "engine").env(ROOT, &temp.root)
                .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
            let mut child = KillOnDrop(child);
            let stdout = child.0.stdout.take().unwrap();
            // A blocking line reader reports named boundaries through a channel. No assumed sleep
            // between socket setup, admission, the real run ending, and reopening the window.
            let (lines, read) = mpsc::channel();
            let reader = std::thread::spawn(move || {
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    let _ = lines.send(line);
                }
            });
            let await_line = |want: &str| {
                let deadline = Instant::now() + Duration::from_secs(30);
                loop {
                    let line = read.recv_timeout(deadline.saturating_duration_since(Instant::now()))
                        .unwrap_or_else(|e| panic!("engine did not say {want}: {e}"));
                    if line.trim() == want { break; }
                }
            };
            await_line("SCOUT_SOCKET_READY");
            let _window_store = hooks::install(temp.store.clone(), None);
            let window = Arc::new(Client::resting_for_test(temp.store.root().join(crate::engine_process::SOCKET)));
            engine_api::install(window.clone()).unwrap();
            window.watch_conversation_starts();
            let (wake, heard) = mpsc::channel();
            engine_api::on_change(Arc::new(move || { let _ = wake.send(()); }));
            let mut host = ScoutHost::start_with_scheduler(temp.store.clone(), FakeScheduler::new(0));
            host.deps.set_folder(Some(temp.work.clone()));
            let mate = host.deps.make_teammate(&ScoutRoute {
                runtime: "codex".into(), model: "synthetic-model".into(), account: None,
            }).unwrap();
            let at = host.deps.now();
            host.scout.mutate(|latest| {
                let mut next = latest.clone();
                next.settings.on = true;
                next.settings.teammate_id = Some(mate.clone());
                next.cards = vec![card_of(ScoutFact::simple("test:look", ScoutUrgency::Later, "A look"), "card_socket", at, true)];
                next
            });
            if !late {
                assert!(window.running().is_empty());
                heard.recv_timeout(Duration::from_secs(30)).expect("the initial start notice never woke the window");
            }
            let first = host.scout.ask_for(mate, "Synthetic prompt".into(), vec!["card_socket".into()],
                host.deps.team().unwrap(), Vec::new(), at, None, None).unwrap();
            assert!(first.cards[0].reading, "the fake provider is held until the window releases it");
            let input = child.0.stdin.as_mut().unwrap();
            writeln!(input, "release").unwrap();
            input.flush().unwrap();
            await_line("SCOUT_SOCKET_ENDED");
            if late {
                assert!(host.scout.state().cards[0].reading, "no running-list read or feed was made yet");
                if reopen {
                    drop(host);
                    host = ScoutHost::start_with_scheduler(temp.store.clone(), FakeScheduler::new(0));
                    host.scout.start(3_600_000);
                } else {
                    assert!(window.running().is_empty(), "the turn began and ended before the first running read");
                }
            }
            let deadline = Instant::now() + Duration::from_secs(30);
            while host.scout.state().cards[0].reading {
                heard.recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    .expect("Scout never heard the engine's named end");
            }
            let settled = host.scout.state();
            assert_eq!(settled.cards[0].take.as_deref(), Some("The answer from the engine."));
            assert_eq!(settled.look_ids.len(), 1, "did not ask again");
            assert_eq!(settled.today.unwrap().asked, 1);
            let raw: Value = serde_json::from_str(&fs::read_to_string(host.deps.files().scout_path().unwrap()).unwrap()).unwrap();
            assert!(raw["pendingLooks"].is_null(), "no receipt capable of replaying the same answer remains");
            writeln!(child.0.stdin.as_mut().unwrap(), "close").unwrap();
            assert!(child.0.wait().unwrap().success());
            reader.join().unwrap();
        }
        _ => {
            let output = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", test_name, "--nocapture"])
                .env(STAGE, "window").output().unwrap();
            assert!(output.status.success(), "window process failed:\n{}\n{}",
                String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        }
    }
}

#[cfg(unix)] // Uses the separate process and its actual Unix socket; the loopback feed witnesses below remain.
#[test]
fn scout_window_hears_its_named_end_from_the_shared_engine() {
    scout_socket_processes(false, false, "scout::host_tests::scout_window_hears_its_named_end_from_the_shared_engine");
}

#[cfg(unix)] // Uses the separate process and its actual Unix socket; the loopback feed witnesses below remain.
#[test]
fn scout_window_hears_the_end_before_its_first_running_snapshot() {
    scout_socket_processes(true, false, "scout::host_tests::scout_window_hears_the_end_before_its_first_running_snapshot");
}

#[cfg(unix)] // Uses the separate process and its actual Unix socket; the loopback feed witnesses below remain.
#[test]
fn scout_window_reopens_after_the_named_end_and_uses_the_saved_answer() {
    scout_socket_processes(true, true, "scout::host_tests::scout_window_reopens_after_the_named_end_and_uses_the_saved_answer");
}

// A real ScoutHost and native-format ledger pair, over a loopback feed because some cloud
// sandboxes refuse AF_UNIX even for a private socket. This is the actual subscription
// writer, JSON reader, window dispatch and Scout settlement, not a simulation of them.
fn scout_feed_fixture(tag: &str) -> (HostTemp, ScoutHost) {
    use super::types::{ScoutFact, ScoutUrgency, card_of};
    let temp = HostTemp::new(tag);
    let host = ScoutHost::start_with_scheduler(temp.store.clone(), FakeScheduler::new(0));
    host.deps.set_folder(Some(temp.work.clone()));
    let mate = host.deps.make_teammate(&ScoutRoute {
        runtime: "codex".into(), model: "synthetic-model".into(), account: None,
    }).unwrap();
    let at = host.deps.now();
    let team = host.deps.team().unwrap();
    host.scout.mutate(|latest| {
        let mut next = latest.clone();
        next.settings.on = true;
        next.settings.teammate_id = Some(mate.clone());
        next.cards = vec![card_of(ScoutFact::simple("test:look", ScoutUrgency::Later, "Look"), "card_feed", at, false)];
        next.look_ids.push("look_feed".into());
        next.pending_looks.insert("look_feed".into(), super::PendingLook {
            teammate_id: mate, prompt: "Synthetic prompt".into(), card_ids: vec!["card_feed".into()],
            team, run_id: "look_feed".into(), tried: Vec::new(), at,
            deadline_ms: at.timestamp_millis() + super::ANSWER_WAIT_MS as i64, stop_requested: false, retrying:false, expires_handle: None,
        });
        next
    });
    feed_ledger(&temp.store, None);
    (temp, host)
}

fn feed_ledger(store: &Store, outcome: Option<&str>) {
    let path = store.ledger_dir().unwrap().join("look_feed.jsonl");
    let mut rows = vec![
        json!({"schemaVersion":27,"recordType":"mission.created","metadata":{
            "missionId":"look_feed","prompt":"Synthetic prompt","runtime":"codex","model":"synthetic-model",
            "createdAt":"2026-01-01T00:00:00Z","startedBy":{"kind":"scout"}
        }}),
        json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":1,"type":"run.started","payload":{}}}),
    ];
    match outcome {
        Some("completed") => {
            rows.push(json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":2,"type":"message.delta","payload":{"itemId":"answer","text":"ITEM 1\nTAKE: The recorded answer.","final":true}}}));
            rows.push(json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":3,"type":"run.completed","payload":{}}}));
        }
        Some("refused") => {
            rows.push(json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":2,"type":"adapter.diagnostic","payload":{
                "level":"warning","code":"opencode.runtime_error","message":"Provider refused the synthetic request.","terminal":false
            }}}));
        }
        _ => {}
    }
    fs::write(path, rows.iter().map(Value::to_string).collect::<Vec<_>>().join("\n") + "\n").unwrap();
}

fn take_feed_line(store: &Store, input: &mut impl std::io::BufRead) -> String {
    let mut line = String::new();
    assert!(input.read_line(&mut line).unwrap() > 0);
    crate::engine_process::scout_notice_line_for_test(store.root(), &line);
    line
}

fn attach_feed(store: &Store) -> std::io::BufReader<std::net::TcpStream> {
    let mut wire = crate::engine_process::scout_notice_stream_for_test(store.root(), true);
    take_feed_line(store, &mut wire); // the old start invalidation
    assert!(take_feed_line(store, &mut wire).contains("\"ready\""));
    wire
}

#[test]
fn scout_feed_delivers_a_named_end_once_while_the_window_rests() {
    let (temp, host) = scout_feed_fixture("feed-end");
    host.scout.start(3_600_000);
    assert!(host.scout.state().cards[0].reading);
    let mut wire = attach_feed(&temp.store);
    feed_ledger(&temp.store, Some("completed"));
    // The callback in the separate engine publishes the named notice; no window running-list read.
    crate::engine_process::announce_run_ended(temp.store.root(), "look_feed");
    assert!(host.scout.state().cards[0].reading);
    assert!(take_feed_line(&temp.store, &mut wire).contains("look_feed"));
    let settled = host.scout.state();
    assert_eq!(settled.cards[0].take.as_deref(), Some("The recorded answer."));
    assert!(!settled.cards[0].reading);
    crate::engine_process::announce_run_ended(temp.store.root(), "look_feed");
    take_feed_line(&temp.store, &mut wire);
    assert_eq!(host.scout.state(), settled);
    crate::engine_process::close_notice_streams_for_test(temp.store.root());
}

#[test]
fn scout_feed_rejoin_uses_the_terminal_record_even_after_an_engine_restart() {
    let (temp, host) = scout_feed_fixture("feed-rejoin");
    host.scout.start(3_600_000);
    assert!(host.scout.state().cards[0].reading);
    let _wire = attach_feed(&temp.store);
    // A destroyed feed has no transient notices to replay. The terminal record survives.
    crate::engine_process::close_notice_streams_for_test(temp.store.root());
    feed_ledger(&temp.store, Some("completed"));
    crate::engine_process::announce_run_ended(temp.store.root(), "look_feed");
    assert!(host.scout.state().cards[0].reading);
    let _second_wire = attach_feed(&temp.store);
    assert_eq!(host.scout.state().cards[0].take.as_deref(), Some("The recorded answer."));
    assert!(!host.scout.state().cards[0].reading);
    crate::engine_process::close_notice_streams_for_test(temp.store.root());
}

#[test]
fn scout_feed_reopening_the_window_uses_the_receipt_and_completed_ledger() {
    let (temp, host) = scout_feed_fixture("feed-reopen");
    // The ledger finishes while no host has received its transient notification.
    drop(host);
    feed_ledger(&temp.store, Some("completed"));
    let reopened = ScoutHost::start_with_scheduler(temp.store.clone(), FakeScheduler::new(0));
    reopened.scout.start(3_600_000);
    let state = reopened.scout.state();
    assert_eq!(state.cards[0].take.as_deref(), Some("The recorded answer."));
    assert!(!state.cards[0].reading);
    assert_eq!(state.look_ids, vec!["look_feed"]);
    let raw: Value = serde_json::from_str(&fs::read_to_string(reopened.deps.files().scout_path().unwrap()).unwrap()).unwrap();
    assert!(raw["pendingLooks"].is_null(), "resolved receipt is removed with the answer");
}

#[test]
fn scout_feed_provider_refusal_arrives_while_the_turn_is_still_running() {
    let (temp, host) = scout_feed_fixture("feed-refusal");
    // No local turn owns this mission; calling stop through the real host is harmless.
    let _engine = hooks::install(temp.store.clone(), None);
    host.scout.start(3_600_000);
    assert!(host.scout.state().cards[0].reading);
    let mut wire = attach_feed(&temp.store);
    feed_ledger(&temp.store, Some("refused"));
    assert!(ledger::read_transcript(temp.store.ledger_dir().unwrap().join("look_feed.jsonl")).running);
    crate::engine_process::announce_provider_refused(temp.store.root(), "look_feed", "Provider refused the synthetic request.");
    assert!(host.scout.state().cards[0].reading);
    take_feed_line(&temp.store, &mut wire);
    let settled = host.scout.state();
    assert!(!settled.cards[0].reading);
    assert_eq!(settled.model_said.as_deref(), Some("Provider refused the synthetic request. These cards are in Locust’s words."));
    crate::engine_process::announce_provider_refused(temp.store.root(), "look_feed", "Another notice");
    take_feed_line(&temp.store, &mut wire);
    assert_eq!(host.scout.state(), settled);
    crate::engine_process::close_notice_streams_for_test(temp.store.root());
}

#[test]
fn scout_feed_carries_a_refusal_the_engine_itself_met_to_a_window_in_another_process() {
    // No host here: this process is the engine, and the window that shows the cards is at the far end of the feed.
    let temp = HostTemp::new("feed-engine-refusal");
    let mut wire = attach_feed(&temp.store);
    on_diagnostic(&temp.store, "look_feed", &json!({ "code": "opencode.working", "detail": "Reading files." }));
    on_diagnostic(&temp.store, "look_feed", &json!({ "code": "opencode.runtime_error", "detail": "The provider is out of room." }));
    let line = take_feed_line(&temp.store, &mut wire);
    assert!(line.contains("look_feed") && line.contains("The provider is out of room."), "the first notice is the refusal: {line}");
    crate::engine_process::close_notice_streams_for_test(temp.store.root());
}

#[test]
fn scout_feed_an_old_window_still_gets_only_the_old_start_messages() {
    let temp = HostTemp::new("feed-old-window");
    let mut old = crate::engine_process::scout_notice_stream_for_test(temp.store.root(), false);
    assert_eq!(take_feed_line(&temp.store, &mut old).trim_end(), "{\"started\":false}");
    crate::engine_process::announce_run_ended(temp.store.root(), "look_feed");
    crate::engine_process::announce_provider_refused(temp.store.root(), "look_feed", "Provider refused.");
    crate::engine_process::announce_conversation_started(temp.store.root());
    assert_eq!(take_feed_line(&temp.store, &mut old).trim_end(), "{\"started\":true}");
    crate::engine_process::close_notice_streams_for_test(temp.store.root());
}

#[test]
fn scout_feed_never_settles_from_a_malformed_or_partial_terminal_record() {
    use std::io::Write;
    let (temp, host) = scout_feed_fixture("feed-partial");
    let path = temp.store.ledger_dir().unwrap().join("look_feed.jsonl");
    let mut ledger = fs::OpenOptions::new().append(true).open(&path).unwrap();
    // A structurally complete record with no event sequence is not a terminal event the
    // transcript accepts; a subsequent torn line has not landed on disk at all.
    writeln!(ledger, "{}", json!({"schemaVersion":27,"recordType":"mission.event","event":{"type":"run.completed","payload":{}}})).unwrap();
    write!(ledger, "{{\"schemaVersion\":27,\"recordType\":\"mission.event\",\"event\":").unwrap();
    drop(ledger);
    host.scout.start(3_600_000);
    assert!(host.scout.state().cards[0].reading);
    assert_eq!(host.deps.look_status("look_feed"), super::LookStatus::Running);
    let mut wire = attach_feed(&temp.store);
    assert!(host.scout.state().cards[0].reading);
    feed_ledger(&temp.store, Some("completed"));
    crate::engine_process::announce_run_ended(temp.store.root(), "look_feed");
    take_feed_line(&temp.store, &mut wire);
    assert_eq!(host.scout.state().cards[0].take.as_deref(), Some("The recorded answer."));
    crate::engine_process::close_notice_streams_for_test(temp.store.root());
}

#[test]
fn job258_reading_a_look_leaves_its_record_in_the_same_place() {
    let (temp, host) = scout_feed_fixture("look-read-only");
    let path = temp.store.ledger_dir().unwrap().join("look_feed.jsonl");
    let before = fs::read(&path).unwrap();
    assert_eq!(host.deps.look_status("look_feed"), super::LookStatus::Running);
    assert_eq!(fs::read(&path).unwrap(), before);

    // A later recorded answer is read through the same host callback.
    feed_ledger(&temp.store, Some("completed"));
    let after = fs::read(&path).unwrap();
    assert_eq!(host.deps.look_status("look_feed"), super::LookStatus::Ended);
    assert_eq!(fs::read(&path).unwrap(), after);
    assert!(matches!(host.deps.answer_of("look_feed"), AnswerResult::Text(words) if words.contains("The recorded answer.")));
    assert_eq!(fs::read(&path).unwrap(), after);
}

#[test]
fn job258_reading_scouts_damaged_saved_file_does_not_move_it() {
    let t = HostTemp::new("read-only-damaged");
    t.seed_workspace();
    let path = t.store.root().join("scout.json");
    let bytes = b"not a Scout record";
    fs::write(&path, bytes).unwrap();
    let before = || {
        let mut files = fs::read_dir(t.store.root()).unwrap().map(|e| e.unwrap().file_name()).collect::<Vec<_>>();
        files.sort();
        files
    };
    let names = before();
    let deps = ScoutHostDeps::new(t.store.clone());
    assert!(deps.last_teammate().is_none());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(before(), names, "reading must not move the damaged Scout record");
    assert!(super::host::asking_scout_slot(&t.store, "tm_fixture", None).is_none());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(before(), names);
}

/// A fix goes into a folder in its turn, after whatever a comparison or a routine is putting there.
#[test]
fn a_fix_waits_for_the_keep_that_is_already_in_its_folder() {
    let t = HostTemp::new("fix_turn");
    use super::fix::ScoutFixDeps as _;
    let host = ScoutHostDeps::new(t.store.clone());
    host.set_fix_root(Some(t.store.root().join("fixes-here")));
    let copies = super::host::HostFixDeps { host: Arc::downgrade(&host) }.copies();
    let id = super::fix::new_fix_id();
    std::fs::write(t.work.join("notes.md"), "before\n").unwrap();
    std::fs::write(copies.make(&id, &t.work).unwrap().join("notes.md"), "fixed\n").unwrap();
    let other = t.store.hold_folders().unwrap();
    let fix = std::thread::spawn(move || copies.keep(&id));
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert!(!fix.is_finished());
    drop(other);
    assert!(matches!(fix.join().unwrap().unwrap(), crate::routine_copy::BringIn::Brought(_)));
}
