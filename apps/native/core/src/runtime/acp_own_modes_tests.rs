//! "Your own agent" runs in the mode the person chose from its own modes (round 32 piece 6, Colin's ask 50, 7 Dec
//! 2026). An ACP agent lists its modes at `session/new` (`modes.availableModes` with `currentModeId`, ACP
//! session-modes); the chosen one is set with `session/set_mode` before the prompt, a mode it no longer offers starts
//! nothing, and a mode whose words say it plans or asks keeps Locust's read-only lock (anything but reading is refused
//! without a card).
use super::*;
use crate::approval::{Channel, Mode};

const AGENT: &str = r#"
import json, os, sys
log = open(os.environ['AGENT_LOG'], 'a', encoding='utf-8')
asks = os.environ.get('AGENT_ASKS', 'edit')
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
            dict(id='architect', name='Plan  first', description='Plans the change and edits nothing'),
            dict(id='code', name='Code again'),
            dict(id='', name='No id'),
            dict(id='nameless')]))))
    elif method == 'session/set_mode':
        send(dict(id=v['id'], result={}))
    elif method == 'session/prompt':
        prompt = v
        send(dict(id=900, method='session/request_permission', params=dict(sessionId='s1',
            toolCall=dict(toolCallId='t1', title='Change fetch.ts', kind=asks),
            options=[dict(optionId='yes', name='Allow', kind='allow_once'), dict(optionId='no', name='Reject', kind='reject_once')])))
    elif 'method' not in v and v.get('id') == 900:
        send(dict(method='session/update', params=dict(sessionId='s1', update=dict(sessionUpdate='agent_message_chunk', content=dict(type='text', text='Done.')))))
        send(dict(id=prompt['id'], result=dict(stopReason='end_turn')))
"#;

struct Agent {
    dir: std::path::PathBuf,
}
impl Drop for Agent {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Agent {
    fn new(asks: &str) -> (Self, Acp) {
        let dir = std::env::temp_dir().join(format!("locust-acp-own-modes-{}", crate::invariants::unique_nanos()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("agent.py"), AGENT).unwrap();
        let mut command = Command::new("python3");
        command.arg(dir.join("agent.py")).env("AGENT_LOG", dir.join("told.jsonl")).env("AGENT_ASKS", asks).current_dir(&dir);
        let rt = Acp::spawn(&mut command).unwrap();
        (Self { dir }, rt)
    }
    fn told(&self) -> Vec<Value> {
        std::fs::read_to_string(self.dir.join("told.jsonl")).unwrap_or_default().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }
    fn asked(&self, method: &str) -> Vec<Value> {
        self.told().into_iter().filter(|m| m["method"] == method).collect()
    }
    /// What Locust answered the permission request with.
    fn answer(&self) -> Value {
        self.told().into_iter().find(|m| m["id"] == 900 && m.get("method").is_none()).map(|m| m["result"].clone()).unwrap_or(Value::Null)
    }
}

fn turn(dir: &std::path::Path, channel: &Arc<Channel>) -> Turn {
    Turn {
        prompt: "Add retries to the fetch helper.".into(),
        folder: dir.to_path_buf(),
        model: None,
        effort: None,
        resume: None,
        mode: Mode::ApproveEach,
        approvals: Some(channel.clone()),
        mission_id: format!("acp_own_modes_{}", crate::invariants::unique_nanos()),
        run_id: "run_acp_own_modes".into(),
    }
}

fn to_the_end(rt: &mut Acp) -> Vec<Event> {
    let deadline = Instant::now() + crate::load_waits::UNDER_LOAD;
    let mut events = vec![];
    loop {
        assert!(Instant::now() < deadline, "the ACP turn never ended");
        if let Some(e) = rt.next_event().unwrap() {
            let end = matches!(e.kind.as_str(), "run.completed" | "run.failed" | "run.cancelled");
            events.push(e);
            if end {
                return events;
            }
        }
    }
}

#[test]
fn the_agents_own_modes_are_read_from_its_session_in_its_own_words() {
    let (agent, mut rt) = Agent::new("read");
    let channel = Channel::new();
    rt.start(&turn(&agent.dir, &channel)).unwrap();
    let modes = rt.modes_offered().to_vec();
    assert_eq!(
        modes,
        [
            super::super::acp_modes::AgentMode { id: "code".into(), name: "Code".into(), description: Some("Writes and runs what the task needs".into()) },
            super::super::acp_modes::AgentMode { id: "architect".into(), name: "Plan first".into(), description: Some("Plans the change and edits nothing".into()) },
        ]
    );
    // No mode chosen: the agent stays in its own current mode.
    assert!(agent.asked("session/set_mode").is_empty());
    rt.stop().unwrap();
}

#[test]
fn the_chosen_mode_is_set_before_the_prompt_and_a_planning_mode_reads_only() {
    let (agent, rt) = Agent::new("edit");
    let mut rt = rt.with_agent_mode(Some("architect".into()));
    let channel = Channel::new();
    // A card here is a failure, not a wait: one shown is denied at once and remembered.
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    let (carded, done) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let (ch, seen, stop) = (channel.clone(), carded.clone(), done.clone());
    let watcher = std::thread::spawn(move || {
        while !stop.load(Relaxed) {
            if let Some(card) = ch.waiting().first().cloned() {
                seen.store(true, Relaxed);
                let _ = ch.decide(crate::approval::Answer::Decision { approval_id: card.approval_id, decision: crate::approval::Decision::Deny, reason: None });
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    });
    rt.start(&turn(&agent.dir, &channel)).unwrap();
    let set = agent.asked("session/set_mode");
    assert_eq!(set.len(), 1, "{set:?}");
    assert_eq!(set[0]["params"], json!({"sessionId": "s1", "modeId": "architect"}));
    let events = to_the_end(&mut rt);
    let order: Vec<String> = agent.told().iter().filter_map(|m| m["method"].as_str().map(str::to_owned)).collect();
    let at = |m: &str| order.iter().position(|o| o == m).unwrap_or_else(|| panic!("no {m} in {order:?}"));
    assert!(at("session/set_mode") < at("session/prompt"), "{order:?}");
    // An edit, in a mode that plans: refused without a card.
    done.store(true, Relaxed);
    watcher.join().unwrap();
    assert!(!carded.load(Relaxed), "a planning mode showed a card for an edit");
    assert!(channel.waiting().is_empty());
    assert_eq!(agent.answer()["outcome"], json!({"outcome": "selected", "optionId": "no"}), "{:?}", events.iter().map(|e| e.kind.as_str()).collect::<Vec<_>>());
}

#[test]
fn a_mode_that_acts_still_asks_the_person() {
    let (agent, rt) = Agent::new("edit");
    let mut rt = rt.with_agent_mode(Some("code".into()));
    let channel = Channel::new();
    rt.start(&turn(&agent.dir, &channel)).unwrap();
    // Already in `code`: nothing to set.
    assert!(agent.asked("session/set_mode").is_empty());
    let ch = channel.clone();
    let person = std::thread::spawn(move || {
        crate::load_waits::wait_for("the edit's card", || !ch.waiting().is_empty());
        let card = ch.waiting()[0].clone();
        ch.decide(crate::approval::Answer::Decision { approval_id: card.approval_id, decision: crate::approval::Decision::ApproveOnce, reason: None }).unwrap();
    });
    let _ = to_the_end(&mut rt);
    person.join().unwrap();
    assert_eq!(agent.answer()["outcome"], json!({"outcome": "selected", "optionId": "yes"}));
}

#[test]
fn a_mode_the_agent_no_longer_offers_starts_nothing() {
    let (agent, rt) = Agent::new("edit");
    let mut rt = rt.with_agent_mode(Some("orchestrator".into()));
    let channel = Channel::new();
    rt.start(&turn(&agent.dir, &channel)).unwrap();
    let events = to_the_end(&mut rt);
    let kinds: Vec<&str> = events.iter().map(|e| e.kind.as_str()).collect();
    let failed = events.iter().find(|e| e.kind == "run.failed").unwrap_or_else(|| panic!("{kinds:?}"));
    assert!(failed.payload.to_string().contains("no longer offers"), "{}", failed.payload);
    assert!(agent.asked("session/prompt").is_empty());
    assert!(agent.asked("session/set_mode").is_empty());
}
