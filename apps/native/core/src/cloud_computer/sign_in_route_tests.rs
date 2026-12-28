//! Crosses the production CloudTurns -> CloudComputerHost boundary with fake
//! transport and a recording browser callback only. No live host is selected.
use super::*;
use crate::cloud_tasks::Ran;
use crate::cloud_turns::{CloudAgentState, CloudSignInInput, CloudSignInStep, CloudTurns, recorded_agent_states};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

struct Link {
    starts: Vec<Vec<String>>,
    events: VecDeque<SignInEvent>,
    stopped: Vec<u64>,
}

impl SignInIo for Link {
    fn start(&mut self, argv: &[String]) -> Result<u64, ()> {
        self.starts.push(argv.to_vec());
        Ok(self.starts.len() as u64)
    }
    fn next_event(&mut self, _: Duration) -> SignInEvent {
        self.events.pop_front().expect("only the three prepared events")
    }
    fn port_free(&mut self, port: u16) -> bool {
        port == 42233
    }
    fn reaches(&mut self, relay: u64, forward: u64, port: u16, _: Duration) -> bool {
        (relay, forward, port) == (1, 2, 42233)
    }
    fn stop(&mut self, process: u64) {
        self.stopped.push(process);
    }
}

#[test]
fn the_real_turn_service_and_provider_only_record_a_confirmed_sign_in() {
    // Windows cloud admission is deliberately off, regardless of the
    // environment. Prove the actual public-facing owner refuses; keep
    // the provider/receipt fixture below unchanged for supported hosts.
    if cfg!(windows) {
        assert_eq!(crate::cloud_service::owner().err().as_deref(), Some(crate::cloud_service::OFF_REASON));
        return;
    }
    let name = "locust-hearth-x7q9";
    let repo = "acme/hearth";
    const PAGE: &str = "https://claude.com/cai/oauth/authorize?redirect_uri=http%3A%2F%2Flocalhost%3A42233%2Fcallback";
    let signed = AtomicBool::new(false);
    let checks = AtomicUsize::new(0);
    let gh = |req: GhRequest<'_>| {
        let line = req.args.last().unwrap().as_str();
        let output = if req.args.get(1).is_some_and(|arg| arg == "list") {
            serde_json::json!([{"name":name,"repository":repo,"displayName":"locust-hearth","state":"Shutdown"}]).to_string()
        } else if line.starts_with("tail -n 1 ") {
            "Finished configuring codespace\n".into()
        } else if line.contains("LOCUST_HOME=") {
            "2.1.296 (Claude Code)\nLOCUST_HOME=/home/fixture\n".into()
        } else if line.contains("auth status --json") {
            checks.fetch_add(1, Ordering::Relaxed);
            serde_json::json!({"loggedIn":signed.load(Ordering::Relaxed)}).to_string() + "\nLOCUST_STATUS=0\n"
        } else if line.contains("auth logout") {
            signed.store(false, Ordering::Relaxed);
            "\nLOCUST_STATUS=0\n".into()
        } else {
            panic!("unrecognised fake request")
        };
        CommandAnswer { code: 0, stdout: output.into_bytes(), stderr: Vec::new() }
    };
    let unused_git = |_: GitRequest<'_>| panic!("sign-in cannot touch git");
    let host = CloudComputerHost::new(&gh, &unused_git, [(name.into(), repo.into())]);
    let skip_git = |_: &[&str], _: &Path| -> Result<Ran, String> { panic!("sign-in cannot touch git") };
    let scratch = ScratchIndex::new().expect("private local test directory");
    let log = scratch.0.join("cloud-turns.json");
    let turns = CloudTurns::new(&log, &host, &skip_git, &skip_git);
    let mut steps = Vec::new();
    let mut pages = Vec::new();
    let mut link = Link {
        starts: Vec::new(),
        events: VecDeque::from([
            SignInEvent::Output { process: 1, bytes: b"LOCUST_OP".to_vec() },
            SignInEvent::Output { process: 1, bytes: format!("EN {PAGE}\n").into_bytes() },
            SignInEvent::Output { process: 1, bytes: b"LOCUST_DONE 0\n".to_vec() },
        ]),
        stopped: Vec::new(),
    };
    let mut open = |p: &str| {
        assert!(recorded_agent_states(&log, name).is_empty(), "a browser callback is not a confirmed sign-in");
        pages.push(p.to_owned());
        signed.store(true, Ordering::Relaxed); // stand-in for what the agent later confirms
        Ok(())
    };
    let mut step = |step| steps.push(step);
    turns.sign_in_agent(
        CloudSignInInput { name, agent: CloudAgent::Claude, version: Some("2.1.296"), open: &mut open, step: &mut step, cancelled: &|| false },
        CloudComputerHost::list,
        |host, name, agent, hooks| host.sign_in(name, agent, &mut link, hooks.open, hooks.waiting, hooks.cancelled),
    ).unwrap();
    assert_eq!(pages, [PAGE]);
    assert_eq!(steps, [CloudSignInStep::Waking, CloudSignInStep::Installing, CloudSignInStep::Opening, CloudSignInStep::Waiting]);
    assert_eq!(checks.load(Ordering::Relaxed), 2, "the provider must confirm before storing");
    assert_eq!(link.starts.len(), 2);
    assert_eq!(link.stopped, [1, 2]);
    assert_eq!(recorded_agent_states(&log, name).get("claude"), Some(&CloudAgentState::SignedIn));
    assert!(!std::fs::read_to_string(&log).unwrap().contains("oauth/authorize"), "the OAuth address never belongs in a receipt");
    turns.sign_out_agent(name, CloudAgent::Claude, CloudComputerHost::sign_out).unwrap();
    assert_eq!(recorded_agent_states(&log, name).get("claude"), Some(&CloudAgentState::SignedOut));
}
