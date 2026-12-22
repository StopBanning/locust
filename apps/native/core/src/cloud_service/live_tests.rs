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
