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
                if let Some(sent) = req.input.filter(|sent| sent.ends_with(b"echo LOCUST_CARRIED\n")) {
                    // The one file a sender here names: the project's NOTES.md, placed for the run.
                    let sent = String::from_utf8_lossy(sent);
                    assert!(sent.contains("base64 -d > '.locust/attachments/NOTES.md' <<'LOCUST_FILE'\nbm90ZXM=\nLOCUST_FILE\n"), "{sent}");
                    output("LOCUST_CARRIED\n")
                } else if script.contains("creation.log") {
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
    fn preflight(&self, _: &Dispatch) -> Result<(), CloudDispatchError> { Ok(()) }

    fn record_mission(&self, mission_id: &str, target: &CloudTarget, prompt: &str, _warning: Option<&str>) -> Result<(), String> {
        assert!(matches!(mission_id, "mission_follow" | "mission_next"));
        assert_eq!(target.codespace, "owned-space");
        assert_eq!(target.dir, "/workspaces/.locust/t_abcdef");
        self.notes.lock().unwrap().push(prompt.into());
        Ok(())
    }

    fn brief_hint(&self, folder: Option<&str>) {
        self.notes.lock().unwrap().push(folder.unwrap().into());
    }

    fn claude(
        &self,
        _: &CloudComputerHost<'_>,
        _: &CloudTarget,
        _: CloudSpawnCall,
        _: &CloudRunControl<'_>,
    ) -> bool {
        panic!("wrong runtime")
    }
    fn codex(
        &self,
        _: &CloudComputerHost<'_>,
        _: &CloudTarget,
        _: &str,
        _: &[String],
        _: &CloudRunControl<'_>,
    ) -> bool {
        panic!("wrong runtime")
    }

    fn opencode(
        &self,
        _: &CloudComputerHost<'_>,
        target: &CloudTarget,
        args: &[String],
        control: &CloudRunControl<'_>,
    ) -> bool {
        assert!(!control.stop_requested());
        assert!(!control.closing());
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
        prompt: "continue this".into(), files: Vec::new(),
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
        .contains_key(&Scope::Computer("owned-space".into())));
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

// Electron codex-mission.ts:3438–3442 detaches counting from agent exit;
// cloud-turns.ts:450–475 records each result and quiets the previous card.
struct HeldSettlement {
    underlying: Fake,
    settled: std::sync::mpsc::SyncSender<()>,
    release: Mutex<std::sync::mpsc::Receiver<()>>,
}

impl Ports for HeldSettlement {
    fn gh_path(&self) -> Option<PathBuf> {
        self.underlying.gh_path()
    }

    fn gh(&self, exe: &Path, request: GhRequest<'_>) -> CommandAnswer {
        if request.args[0] == "codespace" && request.args[1] == "ssh"
            && request.args.last().unwrap().contains("--numstat")
            && self.underlying.counts.load(Ordering::Acquire) == 0
        {
            self.settled.send(()).unwrap();
            self.release.lock().unwrap().recv_timeout(Duration::from_secs(30))
                .expect("fixture must release settlement");
        }
        self.underlying.gh(exe, request)
    }

    fn git(&self, request: GitRequest<'_>) -> CommandAnswer {
        self.underlying.git(request)
    }

    fn sign_in(&self, exe: &Path) -> Box<dyn SignInIo> {
        self.underlying.sign_in(exe)
    }
}

struct SettlementFixture {
    files: Files,
    service: CloudService,
    runtime: Arc<Runtime>,
    provider: Arc<HeldSettlement>,
    first: Ticket,
    changes: Arc<Mutex<Vec<PublicCloudTurn>>>,
    release: std::sync::mpsc::SyncSender<()>,
}

impl SettlementFixture {
    fn new() -> Self {
        use std::sync::mpsc::sync_channel;
        let files = Files::new();
        files.populate();
        let (settled, wait) = sync_channel(1);
        let (release, hold) = sync_channel(1);
        let provider = Arc::new(HeldSettlement {
            underlying: Fake {
                available: true,
                looks: Default::default(),
                counts: Default::default(),
            },
            settled,
            release: Mutex::new(hold),
        });
        let runtime = Arc::new(Runtime { ended: true, ..Runtime::default() });
        let changes = Arc::new(Mutex::new(Vec::new()));
        let publish = changes.clone();
        let service = CloudService::with_ports(
            true, files.paths(),
            CloudServiceHooks {
                dispatch: Some(runtime.clone()),
                changed: Some(Arc::new(move |turn| publish.lock().unwrap().push(turn.clone()))),
                ..Default::default()
            },
            provider.clone(),
        );
        let first = service.request(dispatch(&files)).unwrap();
        wait.recv_timeout(Duration::from_secs(30))
            .expect("agent exited but settlement never reached the held fake");
        assert_eq!(runtime.notes.lock().unwrap().iter().filter(|n| *n == "served").count(), 1);
        assert!(first.poll().is_none(), "Dispatch has not answered before recording");
        Self { files, service, runtime, provider, first, changes, release }
    }

    fn request(&self, standalone: bool) -> Request {
        if standalone {
            Request::Prepare(CloudPrepareRequest {
                mission_id: "mission_next".into(),
                folder: self.files.root.to_string_lossy().into_owned(),
                follows: Some("mission_follow".into()),
                open_code_version: Some("1.2.3".into()),
                agent: None,
                set_up: false,
            })
        } else {
            let Request::Dispatch(mut input) = dispatch(&self.files) else { unreachable!() };
            input.mission_id = "mission_next".into();
            input.follows = Some("mission_follow".into());
            Request::Dispatch(input)
        }
    }

    fn wait_for_brief(&self, ticket: &Ticket) {
        let until = Instant::now() + Duration::from_secs(30);
        loop {
            assert!(ticket.poll().is_none(), "a follow-up answered before settlement");
            assert_eq!(self.state("mission_next"), None, "a follow-up was admitted before settlement");
            if ticket.progress() == Some(Progress::Prepare(CloudStartPhase::CloudBringing)) {
                break;
            }
            assert!(Instant::now() < until, "a waiting follow-up did not report progress");
            std::thread::yield_now();
        }
        assert!(crate::cloud_turns::recorded_of(&self.files.paths().native_turns, "mission_next").is_none());
        assert_eq!(self.provider.underlying.counts.load(Ordering::Acquire), 0);
        assert_eq!(self.runtime.notes.lock().unwrap().iter().filter(|n| *n == "served").count(), 1);
    }

    fn state(&self, mission: &str) -> Option<CloudTurnState> {
        crate::cloud_turns::recorded_state(&self.files.paths().native_turns, mission)
    }
}

#[test]
fn a_follow_up_waits_past_the_interactive_deadline_until_settlement_is_recorded() {
    let fixture = SettlementFixture::new();
    let next = fixture.service.request(fixture.request(false)).unwrap();
    fixture.wait_for_brief(&next);
    // A real deadline is the regression. Prove both that it elapsed with the
    // worker demonstrably waiting and that no admission occurred in that span.
    let elapsed = Instant::now() + Duration::from_millis(5200);
    while Instant::now() < elapsed {
        assert!(next.poll().is_none(), "follow-up timed out behind counting");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(fixture.state("mission_follow"), Some(CloudTurnState::Working));
    assert_eq!(fixture.state("mission_next"), None);
    fixture.release.send(()).unwrap();
    assert!(matches!(completed(fixture.first.clone()), Ok(Reply::Dispatch(Ok(())))));
    assert!(matches!(completed(next), Ok(Reply::Dispatch(Ok(())))));
    assert_eq!(fixture.provider.underlying.counts.load(Ordering::Acquire), 2);
    assert_eq!(fixture.state("mission_follow"), Some(CloudTurnState::Carried));
    assert_eq!(fixture.state("mission_next"), Some(CloudTurnState::There));
    assert_eq!(fixture.runtime.notes.lock().unwrap().iter().filter(|n| *n == "served").count(), 2);
    let changes = fixture.changes.lock().unwrap();
    assert_eq!(changes.iter().map(|turn| (turn.mission_id.as_str(), turn.state)).collect::<Vec<_>>(), [
        ("mission_follow", CloudTurnState::Working),
        ("mission_follow", CloudTurnState::There),
        ("mission_next", CloudTurnState::Working),
        ("mission_follow", CloudTurnState::Carried),
        ("mission_next", CloudTurnState::There),
    ]);
    assert_eq!(changes[1].files.as_ref().unwrap()[0].path, "hello.txt");
    assert_eq!(changes[3].files, changes[1].files, "carry keeps the earlier change");
    drop(changes);
    // Explicit duplicate reconciliation cannot count again.
    assert!(matches!(completed(fixture.service.request(Request::Settled("mission_follow".into())).unwrap()), Ok(Reply::Done)));
    assert_eq!(fixture.provider.underlying.counts.load(Ordering::Acquire), 2);
}

#[test]
fn cancelling_a_follow_up_waiting_for_counting_starts_nothing() {
    let fixture = SettlementFixture::new();
    let next = fixture.service.request(fixture.request(false)).unwrap();
    fixture.wait_for_brief(&next);
    next.cancel();
    assert!(matches!(completed_while_running(next), Err(CloudComputerError::Other(words)) if words == STOPPED));
    assert_eq!(fixture.state("mission_next"), None);
    fixture.release.send(()).unwrap();
    assert!(matches!(completed(fixture.first.clone()), Ok(Reply::Dispatch(Ok(())))));
    assert_eq!(fixture.state("mission_follow"), Some(CloudTurnState::There));
    assert_eq!(fixture.provider.underlying.counts.load(Ordering::Acquire), 1);
}

#[test]
fn closing_while_prepare_waits_for_counting_starts_nothing() {
    let fixture = SettlementFixture::new();
    let next = fixture.service.request(fixture.request(true)).unwrap();
    fixture.wait_for_brief(&next);
    fixture.service.close();
    assert!(matches!(completed_while_running(next), Err(CloudComputerError::Other(words)) if words == CLOSED));
    assert_eq!(fixture.state("mission_next"), None);
    fixture.release.send(()).unwrap();
    assert!(matches!(completed(fixture.first.clone()), Ok(Reply::Dispatch(Ok(())))));
    assert_eq!(fixture.state("mission_follow"), Some(CloudTurnState::There));
    assert_eq!(fixture.provider.underlying.counts.load(Ordering::Acquire), 1);
}

struct HeldDelete {
    underlying: Fake,
    deleting: std::sync::mpsc::SyncSender<()>,
    release: Mutex<std::sync::mpsc::Receiver<()>>,
    detail_calls: AtomicUsize,
}

impl Ports for HeldDelete {
    fn gh_path(&self) -> Option<PathBuf> {
        self.underlying.gh_path()
    }

    fn gh(&self, exe: &Path, request: GhRequest<'_>) -> CommandAnswer {
        match &request.args[..2] {
            [command, verb] if command == "codespace" && verb == "delete" => {
                self.deleting.send(()).unwrap();
                self.release.lock().unwrap().recv_timeout(Duration::from_secs(60))
                    .expect("fixture must release delete");
                output("")
            }
            [command, verb] if command == "codespace" && verb == "list" => output("[]"),
            _ if request.args[0] == "api" => match request.args[4].as_str() {
                "user" => output("HTTP/2.0 200 OK\nX-Oauth-Scopes: codespace, repo\r\n\r\n{\"id\":42}"),
                "user/codespaces/owned-space" => {
                    self.detail_calls.fetch_add(1, Ordering::Relaxed);
                    output(concat!(
                        "HTTP/2.0 200 OK\nX-Oauth-Scopes: codespace, repo\r\n\r\n",
                        r#"{"name":"owned-space","owner":{"id":42},"repository":{"full_name":"acme/hearth"}}"#,
                    ))
                }
                _ => panic!("unexpected API path in fake"),
            },
            _ => self.underlying.gh(exe, request),
        }
    }

    fn git(&self, request: GitRequest<'_>) -> CommandAnswer {
        self.underlying.git(request)
    }

    fn sign_in(&self, exe: &Path) -> Box<dyn SignInIo> {
        self.underlying.sign_in(exe)
    }
}

#[test]
fn closing_releases_a_receipt_wait_before_the_other_request_returns() {
    use std::sync::mpsc::sync_channel;
    let files = Files::new();
    files.populate();
    let (deleting, held) = sync_channel(1);
    let (resume, release) = sync_channel(1);
    let ports = Arc::new(HeldDelete {
        underlying: Fake { available: true, looks: Default::default(), counts: Default::default() },
        deleting, release: Mutex::new(release), detail_calls: Default::default(),
    });
    let service = CloudService::with_ports(true, files.paths(), CloudServiceHooks::default(), ports.clone());
    let remove = service.request(Request::Remove("owned-space".into())).unwrap();
    held.recv_timeout(Duration::from_secs(30)).expect("Delete did not reach its held provider step");
    let refresh = service.request(Request::ForFolder(files.root.clone())).unwrap();
    let receipt = files.paths().receipt_file;
    let ceiling = Instant::now() + Duration::from_secs(30);
    while !crate::cloud_computer::receipt_operation_waiting(&receipt, "acme/hearth") {
        assert!(refresh.poll().is_none(), "refresh did not enter the receipt wait");
        assert!(Instant::now() < ceiling, "refresh never reached the receipt lock");
        std::thread::yield_now();
    }
    service.close();
    // Use a bounded channel wait with explicit release on failure so a break
    // cannot strand the fixture's held provider thread.
    let ceiling = Instant::now() + Duration::from_secs(30);
    let answer = loop {
        if let Some(answer) = refresh.poll() { break Some(answer); }
        if Instant::now() >= ceiling { break None; }
        std::thread::sleep(Duration::from_millis(5));
    };
    let removal_still_held = remove.poll().is_none();
    resume.send(()).unwrap();
    assert!(matches!(completed(remove), Ok(Reply::Done)));
    assert!(removal_still_held, "receipt waiter must finish while the owner is still admitted");
    assert!(matches!(answer, Some(Err(CloudComputerError::Other(words))) if words == CLOSED));
    assert_eq!(ports.detail_calls.load(Ordering::Acquire), 1, "closed refresh must not probe an account or receipt");
    assert_eq!(service.active(), 0);
}

#[test]
fn a_second_send_joins_the_running_receipt_but_never_replays_it_afterward() {
    let files = Files::new();
    files.populate();
    let ports = Arc::new(Fake {
        available: true, looks: Default::default(), counts: Default::default(),
    });
    let (entered, wait) = std::sync::mpsc::sync_channel(1);
    let (release, held) = std::sync::mpsc::sync_channel(1);
    let runtime = Arc::new(Runtime {
        ended: true, notes: Default::default(), blocked: Some((entered, Mutex::new(held))),
    });
    let service = CloudService::with_ports(
        true, files.paths(),
        CloudServiceHooks { dispatch: Some(runtime.clone()), ..Default::default() },
        ports.clone(),
    );
    let first = service.request(dispatch(&files)).unwrap();
    wait.recv_timeout(Duration::from_secs(30)).unwrap();
    let second = service.request(dispatch(&files)).unwrap();
    assert!(first.joins(&second));
    assert!(first.poll().is_none());
    // The worker owns the live runtime while the caller remains free.
    assert_eq!(runtime.notes.lock().unwrap().len(), 3);
    release.send(()).unwrap();
    assert!(matches!(completed(first), Ok(Reply::Dispatch(Ok(())))));
    assert!(matches!(completed(second), Ok(Reply::Dispatch(Ok(())))));
    // Retain the first receipt; a delayed repeated request must not spawn again.
    // Send from another service to cover a restart as well as a repeated press.
    let reopened_runtime = Arc::new(Runtime { ended: true, ..Default::default() });
    let reopened = CloudService::with_ports(
        true, files.paths(),
        CloudServiceHooks { dispatch: Some(reopened_runtime.clone()), ..Default::default() },
        ports.clone(),
    );
    let looked = ports.looks.load(Ordering::Relaxed);
    assert!(matches!(completed(reopened.request(dispatch(&files)).unwrap()),
        Err(CloudComputerError::Other(message))
            if message == crate::cloud_turns::ALREADY_ADMITTED));
    assert_eq!(ports.looks.load(Ordering::Relaxed), looked, "already admitted must never reach the provider");
    assert!(reopened_runtime.notes.lock().unwrap().is_empty());
    assert_eq!(ports.counts.load(Ordering::Relaxed), 1);
}

#[cfg(unix)]
#[test]
fn dispatch_does_not_claim_a_settlement_whose_receipt_could_not_be_saved() {
    use std::os::unix::fs::PermissionsExt;
    let files = Files::new();
    files.populate();
    let (entered, wait) = std::sync::mpsc::sync_channel(1);
    let (release, held) = std::sync::mpsc::sync_channel(1);
    let runtime = Arc::new(Runtime {
        ended: true, notes: Default::default(), blocked: Some((entered, Mutex::new(held))),
    });
    let ports = Arc::new(Fake { available: true, looks: Default::default(), counts: Default::default() });
    let service = CloudService::with_ports(true, files.paths(), CloudServiceHooks {
        dispatch: Some(runtime), ..Default::default()
    }, ports.clone());
    let turn = service.request(dispatch(&files)).unwrap();
    wait.recv_timeout(Duration::from_secs(30)).unwrap();
    let folder = files.paths().native_turns.parent().unwrap().to_path_buf();
    let permissions = fs::metadata(&folder).unwrap().permissions();
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o500)).unwrap();
    release.send(()).unwrap();
    let answer = completed(turn);
    fs::set_permissions(folder, permissions).unwrap();
    assert!(matches!(answer, Err(CloudComputerError::Other(words)) if words.contains("could not save its changes")));
    assert_eq!(crate::cloud_turns::recorded_state(&files.paths().native_turns, "mission_follow"), Some(CloudTurnState::Working));
    assert!(matches!(completed(service.startup().unwrap()), Ok(Reply::Done)));
    assert_eq!(crate::cloud_turns::recorded_state(&files.paths().native_turns, "mission_follow"), Some(CloudTurnState::There));
}

#[test]
fn attribution_never_calls_an_unreadable_cloud_receipt_local() {
    let files = Files::new();
    let ports = Arc::new(Fake { available: false, looks: Default::default(), counts: Default::default() });
    let service = CloudService::with_ports(true, files.paths(), CloudServiceHooks::default(), ports.clone());
    let paths = files.paths();
    let where_ran = || completed(service.request(Request::Of("mission_prior".into())).unwrap());
    assert!(matches!(where_ran(), Ok(Reply::Of(None))));
    // Native damage cannot be mistaken for an unchosen/local conversation.
    fs::write(&paths.native_turns, "{broken").unwrap();
    assert!(matches!(where_ran(), Err(CloudComputerError::Other(_))));
    assert_eq!(fs::read(&paths.native_turns).unwrap(), b"{broken");
    fs::remove_file(&paths.native_turns).unwrap();
    // A directory occupying the receipt name is unreadable, not NotFound.
    fs::create_dir(&paths.native_turns).unwrap();
    assert!(matches!(where_ran(), Err(CloudComputerError::Other(_))));
    fs::remove_dir(&paths.native_turns).unwrap();
    // Valid Native absence is not enough if the companion file is damaged.
    fs::write(&paths.electron_turns, "{broken").unwrap();
    assert!(matches!(where_ran(), Err(CloudComputerError::Other(_))));
    assert!(!paths.native_turns.exists());
    assert!(!paths.receipt_file.exists());
    assert_eq!(ports.looks.load(Ordering::Relaxed), 0);
}

#[test]
fn attribution_reads_an_electron_cloud_turn_without_importing_its_copy() {
    let files = Files::new();
    files.populate();
    let paths = files.paths();
    fs::remove_file(&paths.native_turns).unwrap();
    let before = fs::read(&paths.electron_turns).unwrap();
    let ports = Arc::new(Fake { available: false, looks: Default::default(), counts: Default::default() });
    let service = CloudService::with_ports(true, files.paths(), CloudServiceHooks::default(), ports.clone());
    // cloud-turns.ts:334-338: of returns the task and computer for the old turn.
    assert!(matches!(completed(service.request(Request::Of("mission_prior".into())).unwrap()),
        Ok(Reply::Of(Some((task, computer)))) if task == "t_abcdef" && computer == "owned-space"));
    assert!(matches!(completed(service.request(Request::Of("mission_other".into())).unwrap()),
        Ok(Reply::Of(None))));
    assert_eq!(fs::read(paths.electron_turns).unwrap(), before);
    assert!(!paths.native_turns.exists(), "attribution is not a copy migration");
    assert!(!paths.receipt_file.exists(), "attribution is not proof of current provider ownership");
    assert_eq!(ports.looks.load(Ordering::Relaxed), 0);
}

struct HeldFailedAdmission {
    observed: std::sync::mpsc::SyncSender<(String, CloudTarget, String)>,
    release: Mutex<std::sync::mpsc::Receiver<()>>,
    launches: AtomicUsize,
}
impl DispatchRuntime for HeldFailedAdmission {
    fn preflight(&self, _: &Dispatch) -> Result<(), CloudDispatchError> { Ok(()) }

    fn record_mission(&self, id: &str, target: &CloudTarget, prompt: &str, _warning: Option<&str>) -> Result<(), String> {
        self.observed.send((id.into(), target.clone(), prompt.into())).unwrap();
        self.release.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
        Err("fake ledger failure; an untrusted diagnostic".into())
    }
    fn brief_hint(&self, folder: Option<&str>) {
        assert_eq!(folder, Some("/workspaces/.locust/t_abcdef"));
    }
    fn claude(&self, _: &CloudComputerHost<'_>, _: &CloudTarget, _: CloudSpawnCall, _: &CloudRunControl<'_>) -> bool {
        self.launches.fetch_add(1, Ordering::SeqCst);
        false
    }
    fn codex(&self, _: &CloudComputerHost<'_>, _: &CloudTarget, _: &str, _: &[String], _: &CloudRunControl<'_>) -> bool {
        self.launches.fetch_add(1, Ordering::SeqCst);
        false
    }
    fn opencode(&self, _: &CloudComputerHost<'_>, _: &CloudTarget, _: &[String], _: &CloudRunControl<'_>) -> bool {
        self.launches.fetch_add(1, Ordering::SeqCst);
        false
    }
}

#[test]
fn a_cloud_mission_that_could_not_be_recorded_starts_no_agent_and_is_not_retried() {
    use std::sync::mpsc::sync_channel;
    let files = Files::new();
    files.populate();
    let (seen, observed) = sync_channel(1);
    let (resume, release) = sync_channel(1);
    let runtime = Arc::new(HeldFailedAdmission { observed: seen, release: Mutex::new(release), launches: Default::default() });
    let ports = Arc::new(Fake { available: true, looks: Default::default(), counts: Default::default() });
    let service = CloudService::with_ports(true, files.paths(), CloudServiceHooks {
        dispatch: Some(runtime.clone()), ..Default::default()
    }, ports.clone());
    let first = service.request(dispatch(&files)).unwrap();
    let (id, target, prompt) = observed.recv_timeout(Duration::from_secs(30)).unwrap();
    // The prepare receipt exists before local admission (codex-mission.ts:2831–2857).
    assert_eq!(id, "mission_follow");
    assert_eq!(target, CloudTarget { codespace: "owned-space".into(), dir: "/workspaces/.locust/t_abcdef".into() });
    assert_eq!(prompt, "continue this");
    assert_eq!(crate::cloud_turns::recorded_state(&files.paths().native_turns, &id), Some(CloudTurnState::Working));
    assert!(first.poll().is_none());
    assert_eq!(runtime.launches.load(Ordering::SeqCst), 0);
    let second = service.request(dispatch(&files)).unwrap();
    assert!(first.joins(&second));
    resume.send(()).unwrap();
    // The local persistence result is checked before spawning. Do not leak
    // the backend diagnostic or present this as a retryable typed refusal.
    for answer in [completed(first), completed(second)] {
        assert!(matches!(answer, Err(CloudComputerError::Other(words)) if words ==
            "Locust could not confirm the cloud mission in the durable local ledger. It was not started again."));
    }
    assert_eq!(crate::cloud_turns::recorded_state(&files.paths().native_turns, &id), Some(CloudTurnState::Working));
    assert_eq!(ports.counts.load(Ordering::SeqCst), 0);
    assert_eq!(runtime.launches.load(Ordering::SeqCst), 0);
    assert!(matches!(completed(service.request(dispatch(&files)).unwrap()),
        Err(CloudComputerError::Other(words)) if words == crate::cloud_turns::ALREADY_ADMITTED));
    assert_eq!(runtime.launches.load(Ordering::SeqCst), 0);
}

struct HeldRunControl {
    entered: std::sync::mpsc::SyncSender<()>,
    release: Mutex<std::sync::mpsc::Receiver<()>>,
    seen: Mutex<Vec<(bool, bool)>>,
}
impl DispatchRuntime for HeldRunControl {
    fn preflight(&self, _: &Dispatch) -> Result<(), CloudDispatchError> { Ok(()) }

    fn record_mission(&self, _: &str, _: &CloudTarget, _: &str, _warning: Option<&str>) -> Result<(), String> { Ok(()) }
    fn brief_hint(&self, _: Option<&str>) {}
    fn claude(&self, _: &CloudComputerHost<'_>, _: &CloudTarget, _: CloudSpawnCall, _: &CloudRunControl<'_>) -> bool { panic!("wrong runtime") }
    fn codex(&self, _: &CloudComputerHost<'_>, _: &CloudTarget, _: &str, _: &[String], _: &CloudRunControl<'_>) -> bool { panic!("wrong runtime") }
    fn opencode(&self, _: &CloudComputerHost<'_>, _: &CloudTarget, _: &[String], control: &CloudRunControl<'_>) -> bool {
        assert!(!control.stop_requested() && !control.closing());
        self.entered.send(()).unwrap();
        self.release.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
        let (stop, closing) = (control.stop_requested(), control.closing());
        self.seen.lock().unwrap().push((stop, closing));
        // The stand-in acknowledges a real Stop. Quit merely detaches,
        // leaving its eventual outcome to the next startup sweep.
        stop
    }
}

#[test]
fn explicit_cloud_stop_ends_the_turn_but_close_only_detaches_it() {
    use std::sync::mpsc::sync_channel;
    // Electron codex-mission.ts:3441–3442 settles completion, while main/index.ts:6179
    // reconciles the inherited working records without stopping their computers.
    for explicit_stop in [true, false] {
        let files = Files::new();
        files.populate();
        let ports = Arc::new(Fake { available: true, looks: Default::default(), counts: Default::default() });
        let (entered, wait) = sync_channel(1);
        let (resume, release) = sync_channel(1);
        let runtime = Arc::new(HeldRunControl { entered, release: Mutex::new(release), seen: Default::default() });
        let service = CloudService::with_ports(true, files.paths(), CloudServiceHooks {
            dispatch: Some(runtime.clone()), ..Default::default()
        }, ports.clone());
        let job = service.request(dispatch(&files)).unwrap();
        wait.recv_timeout(Duration::from_secs(30)).unwrap();
        assert!(job.poll().is_none());
        if explicit_stop { job.cancel(); } else { service.close(); }
        assert!(job.poll().is_none());
        resume.send(()).unwrap();
        let result = completed(job);
        let state = || crate::cloud_turns::recorded_state(&files.paths().native_turns, "mission_follow");
        assert_eq!(*runtime.seen.lock().unwrap(), [(explicit_stop, !explicit_stop)]);
        if explicit_stop {
            assert!(matches!(result, Ok(Reply::Dispatch(Ok(())))));
            assert_eq!(state(), Some(CloudTurnState::There));
            assert!(matches!(completed(service.request(Request::Settled("mission_follow".into())).unwrap()), Ok(Reply::Done)));
        } else {
            assert!(matches!(result, Err(CloudComputerError::Other(words)) if words.contains("did not finish here")));
            assert_eq!(state(), Some(CloudTurnState::Working));
            assert_eq!(ports.counts.load(Ordering::SeqCst), 0);
            let reopened = CloudService::with_ports(true, files.paths(), CloudServiceHooks::default(), ports.clone());
            assert!(matches!(completed(reopened.startup().unwrap()), Ok(Reply::Done)));
            assert_eq!(state(), Some(CloudTurnState::There));
        }
        assert_eq!(ports.counts.load(Ordering::SeqCst), 1);
    }
}

#[cfg(unix)]
struct CodexFixturePorts { base: Fake, signed_in: bool }
#[cfg(unix)]
impl Ports for CodexFixturePorts {
    fn gh_path(&self) -> Option<PathBuf> { self.base.gh_path() }
    fn gh(&self, exe: &Path, req: GhRequest<'_>) -> CommandAnswer {
        if req.args.get(1).is_some_and(|arg| arg == "ssh") {
            let script = req.args.last().unwrap();
            if script.contains("codex@0.40.0") || script.contains("codex --version") {
                return output("codex-cli 0.40.0\nLOCUST_HOME=/home/fixture\n");
            }
            if script.contains("login status") {
                return output(if self.signed_in { "Logged in using ChatGPT\nLOCUST_STATUS=0\n" }
                    else { "Not logged in\nLOCUST_STATUS=1\n" });
            }
        }
        self.base.gh(exe, req)
    }
    fn git(&self, req: GitRequest<'_>) -> CommandAnswer { self.base.git(req) }
    fn sign_in(&self, _: &Path) -> Box<dyn SignInIo> { panic!("no real sign-in") }
}
#[cfg(unix)]
fn native_input(files: &Files) -> Dispatch {
    let Request::Dispatch(mut input) = dispatch(files) else { unreachable!() };
    input.runtime = "codex".into();
    input.version = Some("0.40.0".into());
    input
}

#[test]
#[cfg(unix)]
fn job213_native_rendezvous_prepares_before_admission_and_launches_once_only_after_the_ledger() {
    use crate::{ledger_write::LedgerWriter, runtime::{Runtime as _, Turn, codex::{Codex, CloudEnd}}};
    let files = Files::new();
    files.populate();
    let ports = Arc::new(CodexFixturePorts { base: Fake { available:true, looks:Default::default(), counts:Default::default() }, signed_in:true });
    let service = CloudService::with_ports(true, files.paths(), CloudServiceHooks::default(), ports.clone());
    let store = crate::store::Store::new(files.root.join("native"), files.root.join("electron")).unwrap();
    let ledger_path = store.write_path("mission_follow").unwrap();
    let launches = Arc::new(AtomicUsize::new(0));
    let launch_count = launches.clone();
    let path = ledger_path.clone();
    let launch: native_bridge::Launch = Arc::new(move |_, target, bin, _, _| {
        assert!(path.is_file(), "the ledger must exist before the guarded runtime can launch");
        assert!(fs::read_to_string(&path).unwrap().contains("mission.created"));
        assert_eq!(bin, "/home/fixture/.locust/npm/bin/codex");
        assert_eq!(target.dir, "/workspaces/.locust/t_abcdef");
        launch_count.fetch_add(1, Ordering::SeqCst);
        let mut fake = std::process::Command::new("python3");
        fake.args(["-u", "-c", r#"
import json,sys
def emit(x): print(json.dumps(x),flush=True)
for line in sys.stdin:
    v=json.loads(line); m=v.get('method'); p=v.get('params',{})
    if m=='initialized': continue
    if m=='initialize': emit({'id':v['id'],'result':{}})
    elif m=='config/read': emit({'id':v['id'],'result':{'config':{}}})
    elif m=='thread/goal/get': emit({'id':v['id'],'result':{'goal':None}})
    elif m=='thread/start':
        assert p['cwd']=='/workspaces/.locust/t_abcdef'
        emit({'id':v['id'],'result':{'thread':{'id':'thread'}}})
    elif m=='turn/start':
        assert p['input'][0]['text']=='continue this'
        emit({'id':v['id'],'result':{'turn':{'id':'turn'}}})
        emit({'method':'turn/completed','params':{'threadId':'thread','turn':{'id':'turn','status':'completed'}}})
    else: raise RuntimeError(m)
"#]);
        Codex::spawn_cloud(&mut fake, target.dir.clone().into()).map_err(|_| "fake driver did not start".into())
    });
    let input = native_input(&files);
    let mut run = native_bridge::begin_on(&service, input.clone(), Arc::new(AtomicBool::new(false)), |_| {}, launch.clone()).unwrap();
    assert_eq!(run.target.dir, "/workspaces/.locust/t_abcdef");
    assert_eq!(crate::cloud_turns::recorded_state(&files.paths().native_turns, "mission_follow"), Some(CloudTurnState::Working));
    assert!(!ledger_path.exists());
    assert_eq!(launches.load(Ordering::SeqCst), 0);
    assert!(matches!(native_bridge::begin_on(&service, input, Arc::new(AtomicBool::new(false)), |_| {}, launch), Err(CloudDispatchError::AdmissionUncertain { .. })));
    assert_eq!(launches.load(Ordering::SeqCst), 0);
    let mut writer = LedgerWriter::create_runtime(&store,"mission_follow","continue this","account-default",
        "codex","codex",&["app-server".into()],None).unwrap();
    run.recorded().unwrap();
    let mut codex = run.take_codex().unwrap();
    codex.start(&Turn { prompt:"continue this".into(), folder:run.target.dir.clone().into(),
        model:None, effort:None, resume:None, mode:crate::approval::Mode::AcceptEdits, approvals:None,
        mission_id:"mission_follow".into(), run_id:"run_mission_follow".into() }).unwrap();
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        assert!(Instant::now() < until, "the fake runtime never ended");
        if let Some(event) = codex.next_event().unwrap() {
            let end = event.kind == "run.completed";
            writer.append(&event.kind, event.payload, event.thread.as_deref()).unwrap();
            if end { break; }
        }
    }
    assert_eq!(codex.cloud_end(), Some(CloudEnd::Confirmed));
    drop(writer);
    run.finish(true).unwrap();
    assert_eq!(launches.load(Ordering::SeqCst), 1);
    assert_eq!(ports.base.counts.load(Ordering::Relaxed), 1);
    assert_eq!(crate::cloud_turns::recorded_state(&files.paths().native_turns, "mission_follow"), Some(CloudTurnState::There));
    assert!(matches!(completed(service.request(Request::Settled("mission_follow".into())).unwrap()), Ok(Reply::Done)));
    assert_eq!(ports.base.counts.load(Ordering::Relaxed), 1);
}

#[test]
#[cfg(unix)]
fn job213_native_rendezvous_typed_sign_in_refusal_and_dropped_admission_launch_nothing() {
    for signed_in in [false,true] {
        let files = Files::new();
        files.populate();
        let ports = Arc::new(CodexFixturePorts { base: Fake { available:true, looks:Default::default(), counts:Default::default() }, signed_in });
        let service = CloudService::with_ports(true, files.paths(), CloudServiceHooks::default(), ports.clone());
        let launches = Arc::new(AtomicUsize::new(0));
        let count = launches.clone();
        let launch: native_bridge::Launch = Arc::new(move |_,_,_,_,_| {
            count.fetch_add(1, Ordering::SeqCst); Err("the ledger was not confirmed".into())
        });
        let result = native_bridge::begin_on(&service, native_input(&files), Arc::new(AtomicBool::new(false)), |_| {}, launch);
        if signed_in {
            // The native writer died after prepare, before the acknowledgement.
            drop(result.unwrap());
        } else {
            assert!(matches!(result, Err(CloudDispatchError::CloudSignInNeeded { .. })));
        }
        let until = Instant::now() + Duration::from_secs(30);
        while service.active() != 0 { assert!(Instant::now() < until); std::thread::yield_now(); }
        assert_eq!(launches.load(Ordering::SeqCst), 0);
        assert_eq!(ports.base.counts.load(Ordering::Relaxed), 0);
        assert_eq!(crate::cloud_turns::recorded_state(&files.paths().native_turns, "mission_follow"),
            signed_in.then_some(CloudTurnState::Working));
    }
}

#[test]
#[cfg(unix)]
fn a_cloud_turn_refused_before_anything_started_says_why() {
    let launch: native_bridge::Launch = Arc::new(|_,_,_,_,_| panic!("nothing may launch"));
    let refused = |files: &Files, available: bool| {
        let ports = Arc::new(Fake { available, looks: Default::default(), counts: Default::default() });
        let service = CloudService::with_ports(true, files.paths(), CloudServiceHooks::default(), ports);
        native_bridge::begin_on(&service, native_input(files), Arc::new(AtomicBool::new(false)), |_| {}, launch.clone()).err()
    };
    let files = Files::new();
    files.populate();
    assert!(matches!(refused(&files, false), Some(CloudDispatchError::RuntimeStartFailed { message }) if message == MISSING_GH));
    fs::write(files.paths().receipt_file, "not receipts").unwrap();
    assert!(matches!(refused(&files, true), Some(CloudDispatchError::RuntimeStartFailed { message })
        if message == crate::cloud_computer::receipts::UNREADABLE));
}

/// Native's isolated integration witness uses this very same service and
/// provider ports, with a known previous task and no real git/gh process.
#[cfg(unix)]
fn native_fixture_paths(store: &crate::store::Store, folder: &Path) -> CloudServicePaths {
    let time = "2026-01-01T00:00:00.000Z";
    let data = json!({
        "tasks": {"t_abcdef": {
            "taskId":"t_abcdef", "codespace":"owned-space", "repo":"acme/hearth",
            "folder":folder, "base":"a".repeat(40), "createdAt":time
        }},
        "turns":{"mission_prior":{"missionId":"mission_prior","taskId":"t_abcdef","state":"none","at":time}}
    });
    let paths = CloudServicePaths {
        receipt_file:store.root().join("cloud-computers.json"),
        electron_turns:store.electron().join("cloud-turns.json"),
        native_turns:store.root().join("cloud-turns.json"),
    };
    fs::create_dir_all(store.root()).unwrap();
    fs::write(&paths.electron_turns,data.to_string()).unwrap();
    fs::write(&paths.native_turns,data.to_string()).unwrap();
    paths
}
#[cfg(unix)]
pub(crate) fn native_fixture_service(store: &crate::store::Store, folder: &Path, signed_in: bool) -> CloudService {
    CloudService::with_ports(true, native_fixture_paths(store, folder), CloudServiceHooks::default(), Arc::new(CodexFixturePorts {
        base:Fake { available:true, looks:Default::default(), counts:Default::default() }, signed_in
    }))
}

#[cfg(unix)]
struct ClaudeFixturePorts {
    base: Fake,
    signed_in: bool,
    exe: PathBuf,
    settlements: Arc<AtomicUsize>,
}
#[cfg(unix)]
impl Ports for ClaudeFixturePorts {
    fn gh_path(&self) -> Option<PathBuf> { Some(self.exe.clone()) }
    fn gh(&self, exe: &Path, req: GhRequest<'_>) -> CommandAnswer {
        assert_eq!(exe, self.exe);
        if req.args.get(1).is_some_and(|arg| arg == "ssh") {
            let script = req.args.last().unwrap();
            if script.contains("claude-code@2.1.296") || script.contains("claude --version") {
                return output("2.1.296 (Claude Code)\nLOCUST_HOME=/home/fixture\n");
            }
            if script.contains("auth status --json") {
                return output(if self.signed_in { "{\"loggedIn\":true}\nLOCUST_STATUS=0\n" }
                    else { "{\"loggedIn\":false}\nLOCUST_STATUS=0\n" });
            }
            if script.contains("--numstat") { self.settlements.fetch_add(1, Ordering::SeqCst); }
        }
        self.base.gh(exe, req)
    }
    fn git(&self, req: GitRequest<'_>) -> CommandAnswer { self.base.git(req) }
    fn sign_in(&self, _: &Path) -> Box<dyn SignInIo> { panic!("no real sign-in") }
}

#[cfg(unix)]
pub(crate) fn native_fixture_claude_service(
    store: &crate::store::Store, folder: &Path, exe: PathBuf, signed_in: bool,
) -> (CloudService, Arc<AtomicUsize>) {
    let settlements = Arc::new(AtomicUsize::new(0));
    let service = CloudService::with_ports(true, native_fixture_paths(store, folder), CloudServiceHooks::default(), Arc::new(ClaudeFixturePorts {
        base: Fake { available:true, looks:Default::default(), counts:Default::default() },
        signed_in, exe, settlements:settlements.clone(),
    }));
    (service, settlements)
}

#[cfg(unix)]
struct OpenCodeFixturePorts {
    base: Fake,
    exe: PathBuf,
    settlements: Arc<AtomicUsize>,
}
#[cfg(unix)]
impl Ports for OpenCodeFixturePorts {
    fn gh_path(&self) -> Option<PathBuf> { Some(self.exe.clone()) }
    fn gh(&self, exe: &Path, req: GhRequest<'_>) -> CommandAnswer {
        assert_eq!(exe, self.exe);
        if req.args.get(1).is_some_and(|arg| arg == "ssh") {
            let script = req.args.last().unwrap();
            if script.contains("opencode-ai@1.18.27") { return output("1.18.27\n"); }
            if script.contains("--numstat") { self.settlements.fetch_add(1, Ordering::SeqCst); }
        }
        self.base.gh(exe, req)
    }
    fn git(&self, req: GitRequest<'_>) -> CommandAnswer { self.base.git(req) }
    fn sign_in(&self, _: &Path) -> Box<dyn SignInIo> { panic!("no real sign-in") }
}

#[cfg(unix)]
pub(crate) fn native_fixture_open_code_service(
    store: &crate::store::Store, folder: &Path, exe: PathBuf,
) -> (CloudService, Arc<AtomicUsize>) {
    let settlements = Arc::new(AtomicUsize::new(0));
    let service = CloudService::with_ports(true, native_fixture_paths(store, folder), CloudServiceHooks::default(), Arc::new(OpenCodeFixturePorts {
        base:Fake { available:true, looks:Default::default(), counts:Default::default() },
        exe, settlements:settlements.clone(),
    }));
    (service, settlements)
}

#[test]
fn job213_startup_sweep_never_settles_a_newly_admitted_cloud_mission() {
    let files = Files::new();
    files.populate();
    let ports = Arc::new(Fake { available:true, looks:Default::default(), counts:Default::default() });
    let service = CloudService::with_ports(true,files.paths(),CloudServiceHooks::default(),ports.clone());
    let path = files.paths().native_turns;
    service.0.as_ref().unwrap().inherited.set(crate::cloud_turns::recorded_working_ids(&path)).unwrap();
    // Simulate the newly admitted receipt arriving before the startup worker
    // is scheduled, not an inherited turn from the previous engine.
    let mut data: serde_json::Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    data["turns"]["mission_prior"]["state"] = json!("working");
    fs::write(&path,data.to_string()).unwrap();
    assert!(matches!(completed(service.startup().unwrap()),Ok(Reply::Done)));
    assert_eq!(ports.counts.load(Ordering::Relaxed),0);
    assert_eq!(crate::cloud_turns::recorded_state(&path,"mission_prior"),Some(CloudTurnState::Working));
}

#[cfg(unix)]
struct MissingComputer(Fake);
#[cfg(unix)]
impl Ports for MissingComputer {
    fn gh_path(&self) -> Option<PathBuf> { self.0.gh_path() }
    fn gh(&self, _: &Path, req: GhRequest<'_>) -> CommandAnswer {
        if req.args.first().is_some_and(|arg| arg == "api") {
            return CommandAnswer { code:1,stdout:vec![],stderr:vec![] };
        }
        assert_eq!(req.args.get(1).map(String::as_str),Some("list"),"a Send may not create or install");
        output("[]")
    }
    fn git(&self, req: GitRequest<'_>) -> CommandAnswer { self.0.git(req) }
    fn sign_in(&self, _: &Path) -> Box<dyn SignInIo> { panic!("Send may not sign in") }
}
#[cfg(unix)]
pub(crate) fn native_fixture_missing_service(store: &crate::store::Store) -> CloudService {
    CloudService::with_ports(true, CloudServicePaths {
        receipt_file:store.root().join("cloud-computers.json"),
        electron_turns:store.electron().join("cloud-turns.json"),
        native_turns:store.root().join("cloud-turns.json"),
    }, CloudServiceHooks::default(), Arc::new(MissingComputer(Fake {
        available:true, looks:Default::default(), counts:Default::default()
    })))
}

#[test]
fn job214_d3_working_and_settled_receipts_advance_the_owner_revision_only_when_saved() {
    let files = Files::new();
    files.populate();
    let ports = Arc::new(Fake { available: true, looks: Default::default(), counts: Default::default() });
    let off = CloudService::with_ports(false, files.paths(), CloudServiceHooks::default(), ports.clone());
    assert_eq!(off.revision(), None);
    assert_eq!(ports.looks.load(Ordering::Relaxed), 0);

    let (entered, wait) = std::sync::mpsc::sync_channel(1);
    let (release, held) = std::sync::mpsc::sync_channel(1);
    let runtime = Arc::new(Runtime {
        ended: true, notes: Default::default(), blocked: Some((entered, Mutex::new(held))),
    });
    let service = CloudService::with_ports(true, files.paths(), CloudServiceHooks {
        dispatch: Some(runtime), ..Default::default()
    }, ports);
    assert_eq!(service.revision(), Some(0));
    let request = service.request(dispatch(&files)).unwrap();
    wait.recv_timeout(Duration::from_secs(30)).unwrap();
    assert_eq!(crate::cloud_turns::recorded_state(&files.paths().native_turns, "mission_follow"), Some(CloudTurnState::Working));
    let working = service.revision();
    assert_eq!(working, Some(1));
    assert!(matches!(completed(service.request(Request::Of("mission_follow".into())).unwrap()), Ok(Reply::Of(Some(_)))));
    assert_eq!(service.revision(), working, "reading the existing receipt is not a write");
    release.send(()).unwrap();
    assert!(matches!(completed(request), Ok(Reply::Dispatch(Ok(())))));
    assert_eq!(crate::cloud_turns::recorded_state(&files.paths().native_turns, "mission_follow"), Some(CloudTurnState::There));
    assert_eq!(service.revision(), Some(2));
}

/// In a process of its own: the wake is the whole process's.
#[test]
fn a_saved_cloud_receipt_wakes_the_window_and_reading_one_does_not() {
    const CHILD: &str = "LOCUST_TEST_CLOUD_RECEIPT_WAKES";
    if std::env::var_os(CHILD).is_some() {
        let files = Files::new();
        files.populate();
        let wakes = Arc::new(AtomicUsize::new(0));
        let woken = wakes.clone();
        crate::engine_api::wake_for_test(Arc::new(move || { woken.fetch_add(1, Ordering::SeqCst); }));
        let ports = Arc::new(Fake { available: true, looks: Default::default(), counts: Default::default() });
        let runtime = Arc::new(Runtime { ended: true, notes: Default::default(), blocked: None });
        let service = CloudService::with_ports(true, files.paths(), CloudServiceHooks { dispatch: Some(runtime), ..Default::default() }, ports);
        let _ = completed(service.request(Request::Of("mission_prior".into())).unwrap());
        assert_eq!(wakes.load(Ordering::SeqCst), 0);
        assert!(matches!(completed(service.request(dispatch(&files)).unwrap()), Ok(Reply::Dispatch(Ok(())))));
        assert_eq!(wakes.load(Ordering::SeqCst), 2, "once when it starts working and once when it settles");
        return;
    }
    let (_, module) = module_path!().split_once("::").unwrap();
    let test = format!("{module}::a_saved_cloud_receipt_wakes_the_window_and_reading_one_does_not");
    let run = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", &test]).env(CHILD, "1").output().unwrap();
    assert!(run.status.success() && String::from_utf8_lossy(&run.stdout).contains("1 passed"),
        "{}\n{}", String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr));
}
