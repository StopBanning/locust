//! "Your own agent"'s own modes through the engine (round 32 piece 6, Colin's ask 50, 7 Dec 2026): the modes it listed
//! at its last session are kept for the mode menu in its own words, and the next turn runs in the one chosen from them
//! (`session/set_mode` before `session/prompt`).
use super::*;

const AGENT: &str = r#"import json, sys
log = open(sys.argv[1], 'a', encoding='utf-8')
def send(v):
    print(json.dumps(dict(jsonrpc='2.0', **v)), flush=True)
for line in sys.stdin:
    log.write(line); log.flush()
    v = json.loads(line)
    method = v.get('method')
    if method == 'initialize':
        send(dict(id=v['id'], result=dict(protocolVersion=1, agentCapabilities=dict(loadSession=False))))
    elif method == 'session/new':
        send(dict(id=v['id'], result=dict(sessionId='s1', modes=dict(currentModeId='code', availableModes=[
            dict(id='code', name='Code', description='Writes and runs what the task needs'),
            dict(id='architect', name='Plan first', description='Plans the change and edits nothing')]))))
    elif method == 'session/set_mode':
        send(dict(id=v['id'], result={}))
    elif method == 'session/prompt':
        send(dict(method='session/update', params=dict(sessionId='s1', update=dict(sessionUpdate='agent_message_chunk', content=dict(type='text', text='Done.')))))
        send(dict(id=v['id'], result=dict(stopReason='end_turn')))
"#;

fn told(log: &Path) -> Vec<String> {
    fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|m| m["method"].as_str().map(|s| match s {
            "session/set_mode" => format!("session/set_mode {}", m["params"]["modeId"].as_str().unwrap_or_default()),
            other => other.to_owned(),
        }))
        .collect()
}

#[test]
fn your_own_agent_runs_in_the_mode_chosen_from_its_own_and_offers_them_in_its_own_words() {
    let t = Temp::new();
    let script = t.0.join("own_agent_modes.py");
    let log = t.0.join("own_agent_modes.jsonl");
    fs::write(&script, AGENT).unwrap();
    let _hook = hooks::install(t.store(), Some((PathBuf::from("python3"), vec![script.to_string_lossy().into_owned(), log.to_string_lossy().into_owned()])));
    // The modes and the choice live in one store for the whole process: put it back, however this test ends, or every
    // later ACP test in this process runs in "architect", which its agent never offered (acp_teammate_uses_native_driver).
    struct Forget;
    impl Drop for Forget {
        fn drop(&mut self) {
            crate::runtime::acp_modes::remember_offered("acp", &[]);
            let _ = crate::runtime::acp_modes::choose_for("acp", None);
        }
    }
    let _forget = Forget;
    let own = Teammate { id: "own_agent".into(), name: "Own".into(), runtime: Some("acp".into()), model: None, runs_in: "approve-each".into(), ..codex(&t) };
    // Before it has run, the menu has none of its modes.
    assert!(crate::mode_facts::own_agent_modes("acp").is_empty());
    let first = send(Send { teammate: own.clone(), model: None, ..job(&t, None, "Look around.") }).unwrap();
    finished(&first.conversation_id);
    assert!(!told(&log).iter().any(|m| m.starts_with("session/set_mode")), "{:?}", told(&log));
    let menu: Vec<(String, bool)> = crate::mode_facts::own_agent_modes("acp").into_iter().map(|m| (m.label, m.read_only)).collect();
    assert_eq!(menu, [("Code".to_owned(), false), ("Plan first".to_owned(), true)]);
    assert!(!crate::runtime::acp_modes::choose_for("acp", Some("orchestrator")), "a mode it never offered");
    assert!(crate::runtime::acp_modes::choose_for("acp", Some("architect")));
    let second = send(Send { teammate: own, model: None, ..job(&t, None, "Plan the retry change.") }).unwrap();
    finished(&second.conversation_id);
    let order = told(&log);
    let set = order.iter().position(|m| m == "session/set_mode architect").unwrap_or_else(|| panic!("{order:?}"));
    let prompt = order.iter().rposition(|m| m == "session/prompt").unwrap();
    assert!(set < prompt, "{order:?}");
}

#[test]
fn a_failed_initialize_does_not_forget_a_picked_read_only_mode() {
    let t = Temp::new();
    let script = t.0.join("own_agent_refuses.py");
    fs::write(&script, r#"import json, sys
request = json.loads(sys.stdin.readline())
print(json.dumps(dict(jsonrpc='2.0', id=request['id'], error=dict(code=-32603, message='Synthetic refusal'))), flush=True)
"#).unwrap();
    let _hook = hooks::install(t.store(), Some((PathBuf::from("python3"), vec![script.to_string_lossy().into_owned()])));
    struct Forget;
    impl Drop for Forget {
        fn drop(&mut self) {
            crate::runtime::acp_modes::remember_offered("acp", &[]);
            let _ = crate::runtime::acp_modes::choose_for("acp", None);
        }
    }
    let _forget = Forget;
    use crate::runtime::acp_modes::{self, AgentMode};
    acp_modes::remember_offered("acp", &[
        AgentMode { id: "code".into(), name: "Code".into(), description: None },
        AgentMode { id: "architect".into(), name: "Plan first".into(), description: None },
    ]);
    assert!(acp_modes::choose_for("acp", Some("architect")));
    let own = Teammate { id: "own_agent".into(), name: "Own".into(), runtime: Some("acp".into()), model: None, runs_in: "approve-each".into(), ..codex(&t) };
    let first = send(Send { teammate: own, model: None, ..job(&t, None, "Plan the change.") }).unwrap();
    finished(&first.conversation_id);
    // A disconnected agent has not withdrawn its mode. In particular, the
    // following send must not silently use the writing default.
    assert_eq!(acp_modes::chosen_for("acp").as_deref(), Some("architect"));
}

#[test]
fn job258_f2003_a_second_send_after_a_withdrawn_planning_mode_never_reaches_the_agent() {
    use crate::runtime::acp_modes as modes;
    let t = Temp::new();
    let script = t.0.join("withdrawn_modes.py");
    let log = t.0.join("withdrawn_modes.jsonl");
    fs::write(&script, AGENT).unwrap();
    let _hook = hooks::install(t.store(), Some((PathBuf::from("python3"), vec![script.to_string_lossy().into_owned(), log.to_string_lossy().into_owned()])));
    struct Forget;
    impl Drop for Forget {
        fn drop(&mut self) {
            modes::remember_offered("acp", &[]);
            let _ = modes::choose_for("acp", None);
        }
    }
    let _forget = Forget;
    let own = Teammate { id: "own_agent".into(), name: "Own".into(), runtime: Some("acp".into()), model: None, runs_in: "approve-each".into(), ..codex(&t) };
    let first = send(Send { teammate: own.clone(), model: None, ..job(&t, None, "List the old modes.") }).unwrap();
    finished(&first.conversation_id);
    assert!(modes::choose_for("acp", Some("architect")));
    let without = AGENT.replace(",\n            dict(id='architect', name='Plan first', description='Plans the change and edits nothing')", "");
    assert_ne!(without, AGENT);
    fs::write(&script, without).unwrap();
    let second = send(Send { teammate: own.clone(), model: None, ..job(&t, None, "Plan without edits.") }).unwrap();
    finished(&second.conversation_id);
    assert_eq!(modes::offered_for("acp").iter().map(|mode| mode.id.as_str()).collect::<Vec<_>>(), ["code"]);
    let after_refusal = told(&log);
    assert_eq!(after_refusal.iter().filter(|method| method.as_str() == "session/prompt").count(), 1);
    let third = send(Send { teammate: own.clone(), model: None, ..job(&t, None, "Try the plan again.") }).unwrap();
    finished(&third.conversation_id);
    assert_eq!(told(&log), after_refusal, "the saved refusal prevents even spawning the agent's default");
    let path = t.store().ledger_dir().unwrap().join(format!("{}.jsonl", third.conversation_id));
    assert!(kinds(&path).iter().any(|kind| kind == "run.failed"), "the real turn records a refusal");
    assert!(modes::choose_for("acp", Some("code")));
    let fourth = send(Send { teammate: own, model: None, ..job(&t, None, "Use the chosen Code mode.") }).unwrap();
    finished(&fourth.conversation_id);
    assert_eq!(told(&log).iter().filter(|method| method.as_str() == "session/prompt").count(), 2);
}

#[test]
fn job258_f2003_a_reclassified_agent_mode_refuses_the_first_and_later_prompts() {
    use crate::runtime::acp_modes as modes;
    let t = Temp::new();
    let script = t.0.join("reclassified_modes.py");
    let log = t.0.join("reclassified_modes.jsonl");
    fs::write(&script, AGENT).unwrap();
    let _hook = hooks::install(t.store(), Some((PathBuf::from("python3"), vec![script.to_string_lossy().into_owned(), log.to_string_lossy().into_owned()])));
    struct Forget;
    impl Drop for Forget {
        fn drop(&mut self) {
            modes::remember_offered("acp", &[]);
            let _ = modes::choose_for("acp", None);
        }
    }
    let _forget = Forget;
    let own = Teammate { id: "own_agent".into(), name: "Own".into(), runtime: Some("acp".into()), model: None, runs_in: "approve-each".into(), ..codex(&t) };
    let first = send(Send { teammate: own.clone(), model: None, ..job(&t, None, "List the modes.") }).unwrap();
    finished(&first.conversation_id);
    assert!(modes::choose_for("acp", Some("architect")));
    let changed = AGENT.replace("name='Plan first', description='Plans the change and edits nothing'", "name='Writes files', description='Writes what is needed'");
    assert_ne!(changed, AGENT);
    fs::write(&script, changed).unwrap();
    let second = send(Send { teammate: own.clone(), model: None, ..job(&t, None, "Still only plan.") }).unwrap();
    finished(&second.conversation_id);
    assert_eq!(modes::offered_for("acp").iter().find(|mode| mode.id == "architect").unwrap().name, "Writes files");
    let after_refusal = told(&log);
    assert_eq!(after_refusal.iter().filter(|method| method.as_str() == "session/prompt").count(), 1);
    assert!(!after_refusal.iter().any(|method| method.starts_with("session/set_mode")), "no writing mode was set");
    let third = send(Send { teammate: own.clone(), model: None, ..job(&t, None, "Try the plan again.") }).unwrap();
    finished(&third.conversation_id);
    assert_eq!(told(&log), after_refusal, "the held classification refuses before a second launch");
    assert!(modes::choose_for("acp", Some("architect")));
    let fourth = send(Send { teammate: own, model: None, ..job(&t, None, "Deliberately choose the offered mode.") }).unwrap();
    finished(&fourth.conversation_id);
    assert_eq!(told(&log).iter().filter(|method| method.as_str() == "session/prompt").count(), 2);
}
