//! These use the actual service/host/turns with process boundaries replaced.
use super::*;
use crate::cloud_turns::CloudTurnState;
use serde_json::json;
use std::fs;
use std::sync::atomic::AtomicUsize;
use std::time::{Duration, Instant};

struct Files {
    root: PathBuf,
}

impl Files {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "cloud-service-route-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("native")).unwrap();
        fs::create_dir(root.join("electron")).unwrap();
        Self { root }
    }

    fn paths(&self) -> CloudServicePaths {
        CloudServicePaths {
            receipt_file: self.root.join("native/owned.json"),
            electron_turns: self.root.join("electron/cloud-turns.json"),
            native_turns: self.root.join("native/cloud-turns.json"),
        }
    }

    fn populate(&self) {
        let time = "2026-01-01T00:00:00.000Z";
        let data = json!({
            "tasks": { "t_abcdef": {
                "taskId": "t_abcdef", "codespace": "owned-space", "repo": "acme/hearth",
                "folder": self.root, "base": "a".repeat(40), "createdAt": time,
            }},
            "turns": { "mission_prior": { "missionId": "mission_prior", "taskId": "t_abcdef",
                "state": "none", "at": time }},
        });
        let paths = self.paths();
        fs::write(paths.electron_turns, data.to_string()).unwrap();
        fs::write(paths.native_turns, data.to_string()).unwrap();
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn completed(ticket: Ticket) -> Result<Reply, CloudComputerError> {
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(answer) = ticket.poll() {
            return answer;
        }
        assert!(Instant::now() < until, "service worker did not finish");
        std::thread::yield_now();
    }
}

fn output(stdout: &str) -> CommandAnswer {
    CommandAnswer {
        code: 0,
        stdout: stdout.as_bytes().to_vec(),
        stderr: vec![],
    }
}

struct Fake {
    available: bool,
    looks: AtomicUsize,
    counts: AtomicUsize,
}
impl Ports for Fake {
    fn gh_path(&self) -> Option<PathBuf> {
        self.looks.fetch_add(1, Ordering::Relaxed);
        self.available.then(|| PathBuf::from("/fake/gh"))
    }

    fn gh(&self, _: &Path, req: GhRequest<'_>) -> CommandAnswer {
        if req.args[0] == "api" {
            return CommandAnswer { code: 1, stdout: vec![], stderr: vec![] };
        }

        match req.args[1].as_str() {
            "list" => output(
                r#"[{"name":"owned-space","repository":"acme/hearth","displayName":"locust-hearth","state":"Available"}]"#,
            ),
            "ssh" => {
                let script = req.args.last().unwrap();
                if script.contains("creation.log") {
                    output("Finished configuring codespace")
                } else if script.contains("opencode-ai@1.2.3") {
                    output("1.2.3\n")
                } else if script.contains("--numstat") {
                    self.counts.fetch_add(1, Ordering::Relaxed);
                    output("1\t0\thello.txt\n")
                } else if script.contains("git diff") {
                    output("diff --git a/hello.txt b/hello.txt\n")
                } else {
                    panic!("unexpected fake shell step")
                }
            }
            _ => panic!("cannot create, remove or otherwise mutate GitHub from this fake"),
        }
    }

    fn git(&self, req: GitRequest<'_>) -> CommandAnswer {
        match req.args[0].as_str() {
            "remote" => output("https://github.com/acme/hearth.git\n"),
            "rev-parse" => output("main\n"),
            "rev-list" => output("0\n"),
            "status" => output(""),
            _ => panic!("cannot touch the local checkout from this fake"),
        }
    }

    fn sign_in(&self, _: &Path) -> Box<dyn SignInIo> {
        panic!("not signing in")
    }
}

#[derive(Default)]
struct Runtime {
    ended: bool,
    notes: Mutex<Vec<String>>,
    blocked: Option<(std::sync::mpsc::SyncSender<()>, Mutex<std::sync::mpsc::Receiver<()>>)>,
}

impl DispatchRuntime for Runtime {
    fn record_mission(&self, prompt: &str) {
        self.notes.lock().unwrap().push(prompt.into());
    }

    fn brief_hint(&self, folder: Option<&str>) {
        self.notes.lock().unwrap().push(folder.unwrap().into());
    }

    fn claude(
        &self,
        _: &CloudComputerHost<'_>,
        _: &CloudTarget,
        _: CloudSpawnCall,
        _: &dyn Fn() -> bool,
    ) -> bool {
        panic!("wrong runtime")
    }
    fn codex(
        &self,
        _: &CloudComputerHost<'_>,
        _: &CloudTarget,
        _: &str,
        _: &[String],
        _: &dyn Fn() -> bool,
    ) -> bool {
        panic!("wrong runtime")
    }

    fn opencode(
        &self,
        _: &CloudComputerHost<'_>,
        target: &CloudTarget,
        args: &[String],
        cancelled: &dyn Fn() -> bool,
    ) -> bool {
        assert!(!cancelled());
        assert_eq!(target.codespace, "owned-space");
        assert_eq!(target.dir, "/workspaces/.locust/t_abcdef");
        assert_eq!(args, ["serve", "--port", "0"]);
        self.notes.lock().unwrap().push("served".into());
        if let Some((entered, release)) = &self.blocked {
            entered.send(()).unwrap();
            release.lock().unwrap().recv_timeout(Duration::from_secs(60)).expect("fixture did not release runtime");
        }
        self.ended
    }
}

fn dispatch(files: &Files) -> Request {
    Request::Dispatch(Dispatch {
        mission_id: "mission_follow".into(),
        folder: files.root.clone(),
        runtime: "opencode".into(),
        version: Some("1.2.3".into()),
        model: None,
        prompt: "continue this".into(),
        follows: Some("mission_prior".into()),
        side: false,
    })
}

#[test]
fn dispatch_uses_the_same_provider_for_admission_runtime_and_final_receipt() {
    for ended in [true, false] {
        let files = Files::new();
        files.populate();
        let ports = Arc::new(Fake {
            available: true,
            looks: Default::default(),
            counts: Default::default(),
        });
        let runtime = Arc::new(Runtime {
            ended,
            ..Runtime::default()
        });
        let service = CloudService::with_ports(
            true,
            files.paths(),
            CloudServiceHooks {
                dispatch: Some(runtime.clone()),
                ..Default::default()
            },
            ports.clone(),
        );
        let result = completed(service.request(dispatch(&files)).unwrap());
        assert_eq!(
            *runtime.notes.lock().unwrap(),
            ["/workspaces/.locust/t_abcdef", "continue this", "served"]
        );
        assert_eq!(ports.counts.load(Ordering::Relaxed), usize::from(ended));
        if ended {
            assert!(matches!(result, Ok(Reply::Dispatch(Ok(())))));
        } else {
            assert!(
                matches!(result, Err(CloudComputerError::Other(words)) if words.contains("did not finish here"))
            );
        }
        let Ok(Reply::Turns(turns)) = completed(
            service
                .request(Request::Turns(vec!["mission_follow".into()]))
                .unwrap(),
        ) else {
            panic!("missing stored turn")
        };
        let state = if ended {
            CloudTurnState::There
        } else {
            CloudTurnState::Working
        };
        assert_eq!(turns[0].state, state);
        if !ended {
            assert!(matches!(
                completed(service.startup().unwrap()),
                Ok(Reply::Done)
            ));
            assert_eq!(ports.counts.load(Ordering::Relaxed), 1);
        }
    }
}

#[test]
fn empty_startup_and_unwired_dispatch_do_not_look_up_gh() {
    let files = Files::new();
    let ports = Arc::new(Fake {
        available: false,
        looks: Default::default(),
        counts: Default::default(),
    });
    let service = CloudService::with_ports(
        true,
        files.paths(),
        CloudServiceHooks::default(),
        ports.clone(),
    );
    assert!(matches!(
        completed(service.startup().unwrap()),
        Ok(Reply::Done)
    ));
    assert!(
        matches!(completed(service.request(dispatch(&files)).unwrap()), Err(CloudComputerError::Other(words)) if words.contains("not attached"))
    );
    assert_eq!(ports.looks.load(Ordering::Relaxed), 0);
    assert!(!files.paths().receipt_file.exists());
    assert!(
        matches!(completed(service.request(Request::Computers).unwrap()), Err(CloudComputerError::Other(words)) if words == MISSING_GH)
    );
    assert_eq!(ports.looks.load(Ordering::Relaxed), 1);
    assert!(!files.paths().receipt_file.exists());
}

#[cfg(unix)]
#[test]
fn opted_in_service_runs_the_discovered_local_program_only_on_request() {
    use std::os::unix::fs::PermissionsExt;
    const CHILD: &str = "LOCUST_TEST_SERVICE_LOCAL_GH_ROOT";
    const SWITCH: &str = "LOCUST_NATIVE_CLOUD";
    if let Some(root) = std::env::var_os(CHILD) {
        let root = PathBuf::from(root);
        let paths = CloudServicePaths {
            receipt_file: root.join("native/owned.json"),
            electron_turns: root.join("electron/cloud-turns.json"),
            native_turns: root.join("native/cloud-turns.json"),
        };
        let receipt = paths.receipt_file.clone();
        let service = CloudService::new(paths, CloudServiceHooks::default());
        assert!(!root.join("called").exists());
        assert!(!receipt.exists());
        if std::env::var_os(SWITCH).is_some() {
            assert!(
                matches!(completed(service.request(Request::Computers).unwrap()),
                Ok(Reply::Computers(listed)) if listed.computers.is_empty())
            );
            assert_eq!(
                fs::read_to_string(root.join("called")).unwrap(),
                "codespace list\n"
            );
            assert!(receipt.is_file());
        } else {
            assert!(
                matches!(service.request(Request::Computers), Err(error) if error == OFF_REASON)
            );
            assert!(!root.join("called").exists());
            assert!(!receipt.exists());
        }
        return;
    }
    let files = Files::new();
    let gh = files.root.join("gh");
    fs::write(&gh, "#!/bin/sh\nprintf '%s %s\\n' \"$1\" \"$2\" > \"$LOCUST_TEST_SERVICE_LOCAL_GH_ROOT/called\"\nprintf '[]\\n'\n").unwrap();
    fs::set_permissions(&gh, fs::Permissions::from_mode(0o700)).unwrap();
    let (_, module) = module_path!().split_once("::").unwrap();
    let test =
        format!("{module}::opted_in_service_runs_the_discovered_local_program_only_on_request");
    for enabled in [false, true] {
        let mut process = std::process::Command::new(std::env::current_exe().unwrap());
        process
            .args(["--exact", &test])
            .env(CHILD, &files.root)
            .env("PATH", &files.root)
            .env_remove(SWITCH);
        if enabled {
            process.env(SWITCH, "1");
        }
        let run = process.output().unwrap();
        let out = String::from_utf8_lossy(&run.stdout);
        assert!(run.status.success() && out.contains("1 passed"), "{out}");
    }
}

struct HeldSignIn {
    entered: std::sync::mpsc::SyncSender<()>,
    release: std::sync::mpsc::Receiver<()>,
}

impl SignInIo for HeldSignIn {
    fn start(&mut self, _argv: &[String]) -> Result<u64, ()> {
        Ok(1)
    }
    fn next_event(&mut self, _max_wait: Duration) -> crate::cloud_computer::SignInEvent {
        let _ = self.entered.try_send(());
        let _ = self.release.recv_timeout(Duration::from_secs(30));
        crate::cloud_computer::SignInEvent::Cancelled
    }
    fn port_free(&mut self, _: u16) -> bool { panic!("no forwarding") }
    fn reaches(&mut self, _: u64, _: u64, _: u16, _: Duration) -> bool { panic!("no forwarding") }
    fn stop(&mut self, _: u64) {}
}

struct Interleaved {
    sign_in: Mutex<Option<HeldSignIn>>,
    stopped: Mutex<Vec<String>>,
}

impl Ports for Interleaved {
    fn gh_path(&self) -> Option<PathBuf> { Some("/fake/gh".into()) }
    fn gh(&self, _: &Path, req: GhRequest<'_>) -> CommandAnswer {
        if req.args.first().is_some_and(|arg| arg == "api") {
            // Existing migration receipt is unbound, but list shows the exact
            // owned machine. No account proof is needed for this test.
            return CommandAnswer { code: 1, stdout: vec![], stderr: vec![] };
        }
        match req.args[1].as_str() {
            "list" => output(r#"[
                {"name":"owned-space","repository":"acme/hearth","displayName":"locust-hearth","state":"Available"},
                {"name":"other-space","repository":"acme/other","displayName":"locust-other","state":"Available"}
            ]"#),
            "stop" => {
                self.stopped.lock().unwrap().push(req.args[3].clone());
                output("")
            }
            "ssh" => {
                let script = req.args.last().unwrap();
                if script.contains("creation.log") {
                    output("Finished configuring codespace")
                } else if script.contains("opencode-ai@1.2.3") {
                    output("1.2.3\n")
                } else if script.contains("codex@0.40.0") || script.contains("codex --version") {
                    output("codex-cli 0.40.0\nLOCUST_HOME=/home/fixture\n")
                } else if script.contains("login status") {
                    output("Not logged in\nLOCUST_STATUS=1\n")
                } else if script.contains("--numstat") {
                    output("1\t0\thello.txt\n")
                } else {
                    panic!("unexpected fake shell step")
                }
            }
            _ => panic!("unexpected fake operation"),
        }
    }
    fn git(&self, req: GitRequest<'_>) -> CommandAnswer {
        match req.args[0].as_str() {
            "remote" => output("https://github.com/acme/other.git\n"),
            "rev-parse" => output("main\n"),
            "rev-list" => output("0\n"),
            "status" => output(""),
            _ => panic!("fixture never mutates its checkout"),
        }
    }
    fn sign_in(&self, _: &Path) -> Box<dyn SignInIo> {
        Box::new(self.sign_in.lock().unwrap().take().expect("one fake sign-in"))
    }
}

fn held_operations_fixture(files: &Files) {
    let time = "2026-01-01T00:00:00.000Z";
    let data = json!({
        "tasks": {
          "t_abcdef": {"taskId":"t_abcdef","codespace":"owned-space","repo":"acme/hearth","folder":files.root,"base":"a".repeat(40),"createdAt":time},
          "t_abcdea": {"taskId":"t_abcdea","codespace":"other-space","repo":"acme/other","folder":files.root,"base":"a".repeat(40),"createdAt":time}
        },
        "turns": {
          "mission_held": {"missionId":"mission_held","taskId":"t_abcdef","state":"working","at":time},
          "mission_prior": {"missionId":"mission_prior","taskId":"t_abcdea","state":"none","at":time}
        }
    });
    let paths = files.paths();
    fs::write(paths.electron_turns, data.to_string()).unwrap();
    fs::write(paths.native_turns, data.to_string()).unwrap();
}

#[test]
fn a_waiting_sign_in_does_not_hold_other_tasks_computers_or_repositories() {
    use std::sync::mpsc::sync_channel;
    let files = Files::new();
    held_operations_fixture(&files);
    let (entered, observed) = sync_channel(1);
    let (resume, release) = sync_channel(1);
    let ports = Arc::new(Interleaved {
        sign_in: Mutex::new(Some(HeldSignIn { entered, release })),
        stopped: Mutex::new(Vec::new()),
    });
    let service = CloudService::with_ports(true, files.paths(), CloudServiceHooks::default(), ports.clone());
    let held = service.request(Request::SignIn {
        name: "owned-space".into(), version: Some("0.40.0".into()), agent: CloudAgent::Codex,
    }).unwrap();
    observed.recv_timeout(Duration::from_secs(5)).expect("sign-in must wait at its injected relay");
    assert!(service.0.as_ref().unwrap().scopes.held.lock().unwrap()
        .contains(&Scope::Computer("owned-space".into())));
    let other_agent = service.request(Request::SignIn {
        name: "owned-space".into(), version: Some("2.0.0".into()), agent: CloudAgent::Claude,
    }).unwrap();
    assert!(matches!(completed(other_agent), Err(CloudComputerError::Other(words)) if words == COMPUTER_BUSY));
    let other_stop = service.request(Request::Stop("other-space".into())).unwrap();
    let this_stop = service.request(Request::Stop("owned-space".into())).unwrap();
    let settle = service.request(Request::Settled("mission_held".into())).unwrap();
    let prepare = service.request(Request::Prepare(CloudPrepareRequest {
        mission_id: "mission_next".into(), folder: files.root.to_string_lossy().into_owned(),
        follows: Some("mission_prior".into()), open_code_version: Some("1.2.3".into()),
        agent: None, set_up: false,
    })).unwrap();
    // A bounded channel/poll witness, no timing assumption about how long an
    // independent action takes. Keep the held sign-in asleep until all answer.
    let deadline = Instant::now() + Duration::from_secs(5);
    while [ &other_stop, &settle, &prepare ].into_iter().any(|job| job.poll().is_none()) {
        assert!(Instant::now() < deadline, "independent work was blocked by sign-in");
        std::thread::yield_now();
    }
    assert!(matches!(other_stop.poll(), Some(Ok(Reply::Done))));
    assert!(matches!(settle.poll(), Some(Ok(Reply::Done))));
    assert!(matches!(prepare.poll(), Some(Ok(Reply::Prepared(CloudPrepared::Ok { .. })))));
    assert_eq!(*ports.stopped.lock().unwrap(), ["other-space"]);
    assert!(this_stop.poll().is_none());
    let turns = service.request(Request::Turns(vec!["mission_held".into()])).unwrap();
    assert!(matches!(completed(turns), Ok(Reply::Turns(t)) if t[0].state == CloudTurnState::There));
    resume.send(()).unwrap();
    assert!(completed(held).is_err());
    assert!(matches!(completed(this_stop), Ok(Reply::Done)));
    assert_eq!(*ports.stopped.lock().unwrap(), ["other-space", "owned-space"]);
}

fn while_follow_up_runs(body: impl FnOnce(&CloudService, &Arc<Fake>)) {
    use std::sync::mpsc::sync_channel;
    let files = Files::new();
    files.populate();
    let ledger = files.paths().native_turns;
    let mut data: serde_json::Value = serde_json::from_str(&fs::read_to_string(&ledger).unwrap()).unwrap();
    data["turns"]["mission_prior"]["state"] = json!("there");
    fs::write(ledger, data.to_string()).unwrap();
    let (entered, observed) = sync_channel(1);
    let (resume, release) = sync_channel(1);
    let ports = Arc::new(Fake { available: true, looks: Default::default(), counts: Default::default() });
    let service = CloudService::with_ports(true, files.paths(),
        CloudServiceHooks {
            dispatch: Some(Arc::new(Runtime { ended: true, blocked: Some((entered, Mutex::new(release))), ..Default::default() })),
            ..Default::default()
        }, ports.clone());
    let active = service.request(dispatch(&files)).unwrap();
    observed.recv_timeout(Duration::from_secs(30)).expect("the follow-up never reached the fake runtime");
    body(&service, &ports);
    assert!(active.poll().is_none(), "the follow-up is still running");
    resume.send(()).unwrap();
    assert!(matches!(completed(active), Ok(Reply::Dispatch(Ok(())))));
}

fn completed_while_running(ticket: Ticket) -> Result<Reply, CloudComputerError> {
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(answer) = ticket.poll() { return answer; }
        assert!(Instant::now() < until, "the request silently waited behind the cloud turn");
        std::thread::yield_now();
    }
}

#[test]
fn patch_reads_both_turns_without_waiting_for_the_running_follow_up() {
    while_follow_up_runs(|service, _| {
        for id in ["mission_prior", "mission_follow"] {
            let ticket = service.request(Request::Patch(id.into())).unwrap();
            assert!(matches!(completed_while_running(ticket), Ok(Reply::Patch(Some(patch)))
                if patch == "diff --git a/hello.txt b/hello.txt\n"));
        }
    });
}

#[test]
fn shared_copy_actions_refuse_promptly_without_contacting_provider_during_follow_up() {
    while_follow_up_runs(|service, ports| {
        let before = ports.looks.load(Ordering::Relaxed);
        for request in [Request::Apply("mission_prior".into()), Request::Discard("mission_prior".into()),
            Request::PullRequest { mission_id: "mission_prior".into(), message: "publish the change".into() },
            Request::Apply("mission_follow".into())]
        {
            let ticket = service.request(request).unwrap();
            let reply = completed_while_running(ticket).unwrap();
            assert!(matches!(reply,
                Reply::TurnAction(CloudTurnAction::Err { message })
                | Reply::PullRequest(CloudPullRequestAction::Err { message }) if message == COPY_BUSY));
        }
        assert_eq!(ports.looks.load(Ordering::Relaxed), before);
        assert_eq!(ports.counts.load(Ordering::Relaxed), 0);
    });
}

#[test]
fn missing_or_stale_turn_requests_answer_from_disk_without_a_provider() {
    let files = Files::new();
    files.populate();
    let ports = Arc::new(Fake { available: false, looks: Default::default(), counts: Default::default() });
    let service = CloudService::with_ports(true, files.paths(), CloudServiceHooks::default(), ports.clone());
    for request in [
        Request::Settled("mission_prior".into()),
        Request::Carry { mission_id: "mission_prior".into(), folder: files.root.clone(), files: vec!["secret.txt".into()] },
        Request::Carry { mission_id: "mission_unknown".into(), folder: files.root.clone(), files: vec![".locust/attachments/note.txt".into()] },
    ] {
        assert!(matches!(completed(service.request(request).unwrap()), Ok(Reply::Done)));
    }
    assert!(matches!(completed(service.request(Request::Patch("mission_unknown".into())).unwrap()), Ok(Reply::Patch(None))));
    assert!(matches!(completed(service.request(Request::Apply("mission_prior".into())).unwrap()),
        Ok(Reply::TurnAction(CloudTurnAction::Err { message })) if message == NOT_WAITING));
    assert!(matches!(completed(service.request(Request::Discard("mission_unknown".into())).unwrap()),
        Ok(Reply::TurnAction(CloudTurnAction::Err { message })) if message == NOT_WAITING));
    assert!(matches!(completed(service.request(Request::PullRequest {
        mission_id: "mission_prior".into(), message: "publish".into(),
    }).unwrap()), Ok(Reply::PullRequest(CloudPullRequestAction::Err { message })) if message == NOT_WAITING));
    assert_eq!(ports.looks.load(Ordering::Relaxed), 0);
    assert!(!files.paths().receipt_file.exists());
    assert!(matches!(completed(service.request(Request::Patch("mission_prior".into())).unwrap()), Ok(Reply::Patch(None))));
    assert_eq!(ports.looks.load(Ordering::Relaxed), 1);
}

#[test]
fn pull_request_message_boundary_counts_utf16_units_before_looking_up_gh() {
    let files = Files::new();
    files.populate();
    let ledger = files.paths().native_turns;
    let mut data: serde_json::Value = serde_json::from_str(&fs::read_to_string(&ledger).unwrap()).unwrap();
    data["turns"]["mission_prior"]["state"] = json!("there");
    fs::write(ledger, data.to_string()).unwrap();
    let ports = Arc::new(Fake { available: false, looks: Default::default(), counts: Default::default() });
    let service = CloudService::with_ports(true, files.paths(), CloudServiceHooks::default(), ports.clone());
    let request = |message| Request::PullRequest { mission_id: "mission_prior".into(), message };
    assert!(matches!(completed(service.request(request("😀".repeat(10_001))).unwrap()),
        Ok(Reply::PullRequest(CloudPullRequestAction::Err { message }))
        if message == "That change could not be sent to a pull request."));
    assert_eq!(ports.looks.load(Ordering::Relaxed), 0);
    assert!(matches!(completed(service.request(request("😀".repeat(10_000))).unwrap()),
        Err(CloudComputerError::Other(words)) if words == MISSING_GH));
    assert_eq!(ports.looks.load(Ordering::Relaxed), 1);
}
