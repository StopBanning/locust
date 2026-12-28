use super::*;
use crate::cloud_computer::{CloudComputerHost, CommandAnswer, GhRequest, GitRequest};
use std::cell::RefCell;
use std::sync::atomic::AtomicBool;

const NAME: &str = "locust-hearth-x7q9";
const REPO: &str = "acme/hearth";
const PAGE: &str =
    "https://claude.com/cai/oauth/authorize?redirect_uri=http%3A%2F%2Flocalhost%3A42233%2Fcallback";

#[derive(Default)]
struct Machine {
    signed_in: AtomicBool,
    calls: Mutex<Vec<String>>,
}

impl Machine {
    fn saw(&self, what: &str) {
        self.calls.lock().unwrap().push(what.into());
    }

    fn handle(&self, request: GhRequest<'_>) -> CommandAnswer {
        let args = request.args;
        let line = args.last().map(String::as_str).unwrap_or_default();
        let text = if args.get(1).is_some_and(|verb| verb == "list") {
            self.saw("list");
            json!([{
                "name": NAME, "displayName": "locust-hearth", "state": "Shutdown", "repository": REPO,
            }]).to_string()
        } else if line.contains("creation.log") {
            self.saw("ready");
            "Finished configuring codespace\n".into()
        } else if line.contains("claude-code@2.1.296") {
            self.saw("claude@2.1.296");
            "2.1.296 (Claude Code)\nLOCUST_HOME=/home/codespace\n".into()
        } else if line.contains("/bin/claude auth status") {
            self.saw("signed-in?claude");
            format!(
                "{{\"loggedIn\":{}}}\nLOCUST_STATUS=0\n",
                self.signed_in.load(Ordering::SeqCst)
            )
        } else if line.contains("@openai/codex@0.162.1") {
            self.saw("codex@0.162.1");
            "codex-cli 0.162.1\nLOCUST_HOME=/home/codespace\n".into()
        } else if line.contains("/bin/codex login status") {
            self.saw("signed-in?codex");
            if self.signed_in.load(Ordering::SeqCst) {
                "Logged in\nLOCUST_STATUS=0\n".into()
            } else {
                "Not logged in\nLOCUST_STATUS=1\n".into()
            }
        } else if line.contains("git worktree add") {
            self.saw("bring");
            String::new()
        } else {
            panic!("unexpected fixture gh request")
        };
        CommandAnswer {
            code: 0,
            stdout: text.into_bytes(),
            stderr: Vec::new(),
        }
    }
}

struct Spot(PathBuf);
impl Spot {
    fn new() -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let number = SEQ.fetch_add(1, Ordering::Relaxed);
        let folder = std::env::temp_dir().join(format!(
            "locust-signin-core-{}-{number}",
            std::process::id()
        ));
        fs::create_dir(&folder).unwrap();
        Self(folder)
    }
}
impl Drop for Spot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn with_machine(
    signed_in: bool,
    f: impl FnOnce(&CloudTurns<'_, CloudComputerHost<'_>>, &Machine, &Path, &Path),
) {
    let spot = Spot::new();
    let file = spot.0.join("cloud-turns.json");
    let machine = Machine {
        signed_in: AtomicBool::new(signed_in),
        ..Default::default()
    };
    let gh = |req: GhRequest<'_>| machine.handle(req);
    let git = |req: GitRequest<'_>| CommandAnswer {
        // Electron cloud-computer.ts:805–812 claims and deletes a temporary
        // bundle ref. Native's crash-safe claim also asks the common directory
        // and distinguishes an absent ref from a present one.
        code: if req.args.get(1).is_some_and(|arg| arg == "--verify") { 1 } else { 0 },
        stdout: match req.args.first().map(String::as_str) {
            Some("rev-parse") if req.args.get(1).is_some_and(|arg| arg == "--path-format=absolute") =>
                spot.0.as_os_str().as_encoded_bytes().to_vec(),
            Some("write-tree") => "b".repeat(40).into_bytes(),
            Some("bundle") => b"bundle-fixture".to_vec(),
            _ if req.args.iter().any(|part| part == "commit-tree") => "a".repeat(40).into_bytes(),
            _ => Vec::new(),
        },
        stderr: Vec::new(),
    };
    let git_facts = |args: &[&str], _: &Path| {
        Ok(match args.first().copied() {
            Some("remote") => Ran::new(0, "https://github.com/acme/hearth.git\n", ""),
            Some("rev-parse") => Ran::new(0, "main\n", ""),
            _ => Ran::new(0, "", ""),
        })
    };
    let provider = CloudComputerHost::new(&gh, &git, [(NAME.into(), REPO.into())]);
    let turns = CloudTurns::new(&file, &provider, &git_facts, &git_facts)
        .with_now(|| "2026-10-13T10:00:00.000Z".into());
    f(&turns, &machine, &file, &spot.0);
}

// a-cloud-agent-signs-in-with-one-click.test.ts:316; cloud-turns.ts:675–695.
// case: wakes the computer, puts the agent on it, and opens its sign-in: each step said, then kept as signed in
#[test]
fn wakes_installs_opens_and_records_a_verified_sign_in() {
    with_machine(false, |turns, machine, file, _| {
        let steps = RefCell::new(Vec::new());
        let opened = RefCell::new(Vec::new());
        turns
            .sign_in_agent(
                CloudSignInInput {
                    name: NAME,
                    agent: CloudAgent::Claude,
                    version: Some("2.1.296"),
                    open: &mut |url| {
                        opened.borrow_mut().push(url.to_owned());
                        Ok(())
                    },
                    step: &mut |step| steps.borrow_mut().push(step),
                    cancelled: &|| false,
                },
                CloudComputerHost::list,
                |_host, name, who, hooks| {
                    assert_eq!((name, who), (NAME, CloudAgent::Claude));
                    machine.saw("sign-in:claude");
                    (hooks.open)(PAGE).unwrap();
                    (hooks.waiting)();
                    machine.signed_in.store(true, Ordering::SeqCst);
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(
            steps.into_inner(),
            [
                CloudSignInStep::Waking,
                CloudSignInStep::Installing,
                CloudSignInStep::Opening,
                CloudSignInStep::Waiting,
            ]
        );
        assert_eq!(opened.into_inner(), [PAGE]);
        let calls = [
            "list",
            "ready",
            "claude@2.1.296",
            "signed-in?claude",
            "sign-in:claude",
            "signed-in?claude",
        ];
        assert_eq!(*machine.calls.lock().unwrap(), calls);
        assert_eq!(
            recorded_agent_states(file, NAME),
            BTreeMap::from([("claude".into(), CloudAgentState::SignedIn)])
        );
        assert_eq!(
            *machine.calls.lock().unwrap(),
            calls,
            "reopening the local readout does not call the provider"
        );
        assert!(
            !fs::read_to_string(file).unwrap().contains(PAGE),
            "the login URL is never stored"
        );
        assert!(recorded_usage(file, time("2026-10-13T10:02:00Z").unwrap()).is_some());
    });
}

// a-cloud-agent-signs-in-with-one-click.test.ts:330; cloud-turns.ts:685,702–707.
// case: does not sign in again an agent that already is, and signs one out
#[test]
fn never_opens_again_when_already_signed_in_and_remembers_sign_out() {
    with_machine(true, |turns, machine, file, _| {
        let result = turns.sign_in_agent(
            CloudSignInInput {
                name: NAME,
                agent: CloudAgent::Codex,
                version: Some("0.162.1"),
                open: &mut |_| panic!("no page for an agent already signed in"),
                step: &mut |_| {},
                cancelled: &|| false,
            },
            CloudComputerHost::list,
            |_, _, _, _| panic!("no second sign-in"),
        );
        result.unwrap();
        assert_eq!(
            recorded_agent_states(file, NAME)["codex"],
            CloudAgentState::SignedIn
        );
        assert!(
            turns
                .ready
                .lock()
                .unwrap()
                .contains_key(&format!("{NAME}/codex"))
        );
        turns
            .sign_out_agent(NAME, CloudAgent::Codex, |_, name, agent| {
                assert_eq!((name, agent), (NAME, CloudAgent::Codex));
                machine.saw("sign-out:codex");
                Ok(())
            })
            .unwrap();
        assert_eq!(
            *machine.calls.lock().unwrap(),
            [
                "list",
                "ready",
                "codex@0.162.1",
                "signed-in?codex",
                "sign-out:codex"
            ]
        );
        assert_eq!(
            recorded_agent_states(file, NAME)["codex"],
            CloudAgentState::SignedOut
        );
        assert!(
            !turns
                .ready
                .lock()
                .unwrap()
                .contains_key(&format!("{NAME}/codex"))
        );
    });
}

// a-cloud-agent-signs-in-with-one-click.test.ts:340; cloud-turns.ts:407–422.
// case: readies a turn of an agent that is signed in there, and hands back one that is not
#[test]
fn actual_prepare_hands_back_signed_out_and_uses_the_whole_path_when_signed_in() {
    // Windows cloud admission is deliberately off, regardless of the
    // environment. Prove the actual public-facing owner refuses; keep
    // the provider/receipt fixture below unchanged for supported hosts.
    if cfg!(windows) {
        assert_eq!(crate::cloud_service::owner().err().as_deref(), Some(crate::cloud_service::OFF_REASON));
        return;
    }
    with_machine(false, |turns, machine, file, folder| {
        let prepare = |mission_id, agent, version| {
            turns.prepare(
                PrepareInput {
                    mission_id,
                    folder,
                    follows: None,
                    open_code_version: None,
                    agent: Some((agent, version)),
                    set_up: false,
                },
                &mut |_| {},
            )
        };
        assert_eq!(
            prepare("mission_a", CloudAgent::Claude, Some("2.1.296")),
            CloudPrepared::Err {
                message: "Claude Code is not signed in on your cloud computer yet.".into(),
                setup: None,
                sign_in: Some(CloudSignIn {
                    computer: NAME.into(),
                    repo: REPO.into(),
                    agent: CloudAgent::Claude
                }),
            }
        );
        assert_eq!(
            recorded_agent_states(file, NAME)["claude"],
            CloudAgentState::SignedOut
        );
        machine.signed_in.store(true, Ordering::SeqCst);
        assert!(
            matches!(prepare("mission_b", CloudAgent::Claude, Some("2.1.296")), CloudPrepared::Ok {
            codespace, bin: Some(bin), ..
        } if codespace == NAME && bin == "/home/codespace/.locust/npm/bin/claude")
        );
        assert_eq!(
            recorded_agent_states(file, NAME)["claude"],
            CloudAgentState::SignedIn
        );
        assert_eq!(prepare("mission_c", CloudAgent::Codex, None), CloudPrepared::Err {
            message: "Locust could not tell which Codex is installed here, so it cannot put the same one on your cloud computer.".into(),
            setup: None, sign_in: None,
        });
    });
}

#[test]
fn refuses_to_record_a_success_that_the_agent_does_not_confirm() {
    with_machine(false, |turns, _machine, file, _| {
        let result = turns.sign_in_agent(
            CloudSignInInput {
                name: NAME,
                agent: CloudAgent::Claude,
                version: Some("2.1.296"),
                open: &mut |_| Ok(()),
                step: &mut |_| {},
                cancelled: &|| false,
            },
            CloudComputerHost::list,
            |_, _, _, _| Ok(()),
        );
        assert!(
            matches!(result, Err(CloudComputerError::Other(ref words)) if words.contains("does not say it is signed in"))
        );
        assert_eq!(
            recorded_agent_states(file, NAME)["claude"],
            CloudAgentState::SignedOut
        );
    });
}

#[test]
fn a_stop_during_listing_never_wakes_the_machine() {
    use std::cell::Cell;
    with_machine(false, |turns, machine, file, _| {
        let stop = Cell::new(false);
        let result = turns.sign_in_agent(
            CloudSignInInput {
                name: NAME,
                agent: CloudAgent::Claude,
                version: Some("2.1.296"),
                open: &mut |_| panic!("a cancelled operation must never open"),
                step: &mut |_| panic!("a cancelled operation must never start"),
                cancelled: &|| stop.get(),
            },
            |provider| {
                let listed = provider.list();
                stop.set(true);
                listed
            },
            |_, _, _, _| panic!("no login after cancel"),
        );
        assert_eq!(
            result,
            Err(CloudComputerError::Other(
                "Signing Claude Code in was stopped.".into()
            ))
        );
        assert_eq!(*machine.calls.lock().unwrap(), ["list"]);
        assert!(recorded_agent_states(file, NAME).is_empty());
    });
}

#[test]
fn a_stop_during_confirmation_never_saves_success() {
    with_machine(false, |turns, machine, file, _| {
        let result = turns.sign_in_agent(
            CloudSignInInput {
                name: NAME,
                agent: CloudAgent::Claude,
                version: Some("2.1.296"),
                open: &mut |_| Ok(()),
                step: &mut |_| {},
                cancelled: &|| {
                    machine
                        .calls
                        .lock()
                        .unwrap()
                        .iter()
                        .filter(|s| *s == "signed-in?claude")
                        .count()
                        == 2
                },
            },
            CloudComputerHost::list,
            |_, _, _, _| {
                machine.signed_in.store(true, Ordering::SeqCst);
                Ok(())
            },
        );
        assert_eq!(
            result,
            Err(CloudComputerError::Other(
                "Signing Claude Code in was stopped.".into()
            ))
        );
        assert!(recorded_agent_states(file, NAME).is_empty());
    });
}

// cloud-turns.ts:681–699: a readiness failure keeps permission or the safe reason, never the browser.
#[test]
fn sign_in_keeps_permission_and_safe_refusals_from_each_readiness_step() {
    const PERMISSION: &str = "GitHub has not let Locust make codespaces yet. Allow it once in your browser, then send again.";
    const HOURS: &str = "You have used all of your included Codespaces hours.";
    for stage in ["ready", "install", "check"] {
        for permission in [true, false] {
            if stage == "ready" && !permission { continue; } // ordinary readiness retries until the separate setup timeout
            let spot = Spot::new();
            let file = spot.0.join("cloud-turns.json");
            let machine = Machine::default();
            let gh = |request: GhRequest<'_>| {
                let line = request.args.last().map(String::as_str).unwrap_or_default();
                let at = if line.contains("creation.log") { "ready" }
                    else if line.contains("claude-code@") { "install" }
                    else if line.contains("/bin/claude auth status") { "check" }
                    else { "" };
                if at == stage {
                    let message = if permission { "HTTP 403 codespaces scope required" } else { HOURS };
                    CommandAnswer { code: 1, stdout: Vec::new(), stderr: message.as_bytes().to_vec() }
                } else {
                    machine.handle(request)
                }
            };
            let git = |_: GitRequest<'_>| panic!("sign-in does not use git");
            let facts = |_: &[&str], _: &Path| panic!("sign-in does not read a repository");
            let host = CloudComputerHost::new(&gh, &git, [(NAME.into(), REPO.into())]);
            let turns = CloudTurns::new(&file, &host, &facts, &facts);
            let failed = turns.sign_in_agent(
                CloudSignInInput { name: NAME, agent: CloudAgent::Claude, version: Some("2.1.296"),
                    open: &mut |_| panic!("refused readiness never opens a browser"),
                    step: &mut |_| {}, cancelled: &|| false },
                CloudComputerHost::list,
                |_, _, _, _| panic!("refused readiness never starts sign-in"),
            );
            if permission {
                assert_eq!(failed, Err(CloudComputerError::Permission(PERMISSION.into())), "{stage}");
            } else {
                let subject = if stage == "install" { "Claude Code could not be installed on your cloud computer" }
                    else { "Your cloud computer did not say whether Claude Code is signed in" };
                assert_eq!(failed, Err(CloudComputerError::Other(format!("{subject}: {HOURS}"))), "{stage}");
            }
            assert!(recorded_agent_states(&file, NAME).is_empty());
        }
    }
}

// cloud-turns.ts:316–318,660–668: deletion forgets exactly this computer's ready keys and saved sign-ins.
#[test]
fn removing_a_computer_forgets_only_its_sign_ins_and_ready_entries() {
    let spot = Spot::new();
    let file = spot.0.join("cloud-turns.json");
    let machine = Machine::default();
    let deleted = std::cell::Cell::new(false);
    let gh = |request: GhRequest<'_>| {
        if request.args.get(1).is_some_and(|arg| arg == "delete") {
            assert_eq!(request.args, ["codespace","delete","-c",NAME,"--force"]);
            // The callback is called from the service while the records still exist.
            CommandAnswer { code: 0, stdout: Vec::new(), stderr: Vec::new() }
        } else { machine.handle(request) }
    };
    let git = |_: GitRequest<'_>| panic!("delete does not use git");
    let facts = |_: &[&str], _: &Path| panic!("delete does not read a repository");
    let other = "locust-other-a9";
    let host = CloudComputerHost::new(&gh, &git, [(NAME.into(), REPO.into()), (other.into(), "acme/other".into())]);
    let turns = CloudTurns::new(&file, &host, &facts, &facts);
    for name in [NAME, other] {
        for agent in [CloudAgent::Claude, CloudAgent::Codex] {
            turns.remember_agent(name, agent, CloudAgentState::SignedIn).unwrap();
            turns.ready.lock().unwrap().insert(format!("{name}/{}", agent.as_str()),
                ReadyEntry { version: "2.1.296".into(), at: Instant::now(), bin: Some("/bin/agent".into()) });
        }
        turns.ready.lock().unwrap().insert(name.into(), ReadyEntry { version: "1.2.3".into(), at: Instant::now(), bin: None });
    }
    // Failed deletion keeps the record and ready entries.
    assert!(turns.remove_computer(NAME, |_, _| Err("not deleted".into())).is_err());
    assert_eq!(recorded_agent_states(&file, NAME).len(), 2);
    assert_eq!(turns.ready.lock().unwrap().len(), 6);
    turns.remove_computer(NAME, |host, name| {
        assert_eq!(recorded_agent_states(&file, NAME).len(), 2);
        host.remove(name)?;
        deleted.set(true);
        Ok(())
    }).unwrap();
    assert!(deleted.get());
    assert!(recorded_agent_states(&file, NAME).is_empty());
    assert_eq!(recorded_agent_states(&file, other).len(), 2);
    let ready = turns.ready.lock().unwrap();
    assert_eq!(ready.len(), 3);
    assert!(ready.keys().all(|key| key == other || key.starts_with(&format!("{other}/"))));
    assert!(!host.creation_receipts().contains_key(NAME));
}

/// A record of cloud turns that cannot be read is not replaced by an empty one.
#[test]
fn removing_a_computer_leaves_a_record_it_cannot_read_as_it_is() {
    let spot = Spot::new();
    let file = spot.0.join("cloud-turns.json");
    let gh = |_: GhRequest<'_>| CommandAnswer { code: 0, stdout: Vec::new(), stderr: Vec::new() };
    let git = |_: GitRequest<'_>| panic!("delete does not use git");
    let facts = |_: &[&str], _: &Path| panic!("delete does not read a repository");
    let host = CloudComputerHost::new(&gh, &git, [(NAME.into(), REPO.into())]);
    let turns = CloudTurns::new(&file, &host, &facts, &facts);
    std::fs::write(&file, "{\"turns\": {").unwrap();
    assert!(turns.remove_computer(NAME, |_, _| Ok(())).is_err());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{\"turns\": {");
}
