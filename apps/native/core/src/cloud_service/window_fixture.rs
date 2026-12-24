//! A disposable owner for mounted-window integration witnesses. Only compiled
//! with test-hooks, only installed explicitly in an isolated test child. Every
//! provider request is intercepted; the guarded Codex protocol uses a local
//! executable that never interprets or runs the remote shell line.
use super::*;
use crate::cloud_computer::{sign_in_script, SignInEvent};
use std::sync::atomic::AtomicU64;
use std::{fs, os::unix::fs::PermissionsExt, process::Command};

const COMPUTER: &str = "owned-space";
const REPOSITORY: &str = "example/fixture";
const PATCH: &str = "diff --git a/hello.txt b/hello.txt\n--- a/hello.txt\n+++ b/hello.txt\n@@ -1 +1 @@\n-old\n+new\n";

static FIXTURE: OnceLock<Arc<Fixture>> = OnceLock::new();

pub(super) fn active() -> bool { FIXTURE.get().is_some() }

pub struct Fixture {
    root: PathBuf,
    folder: PathBuf,
    pub operations: Mutex<Vec<String>>,
    pub carried: Mutex<Vec<Vec<u8>>>,
    signed: [AtomicBool; 2],
    pub release_sign_in: AtomicBool,
    pub opened: AtomicU64,
}

fn okay(text: &str) -> CommandAnswer {
    CommandAnswer { code: 0, stdout: text.as_bytes().to_vec(), stderr: vec![] }
}
fn no() -> CommandAnswer {
    CommandAnswer { code: 1, stdout: vec![], stderr: vec![] }
}
fn index(agent: CloudAgent) -> usize {
    match agent { CloudAgent::Codex => 0, CloudAgent::Claude => 1 }
}

impl Fixture {
    pub fn log(&self) -> Vec<String> { self.operations.lock().unwrap().clone() }
    pub fn carried_scripts(&self) -> Vec<Vec<u8>> { self.carried.lock().unwrap().clone() }
    pub fn protocol(&self) -> String { fs::read_to_string(self.root.join("protocol.jsonl")).unwrap_or_default() }
    pub fn is_signed_in(&self, agent: CloudAgent) -> bool { self.signed[index(agent)].load(Ordering::Acquire) }
}

impl Ports for Fixture {
    fn gh_path(&self) -> Option<PathBuf> { Some(self.root.join("fixture-gh")) }
    fn gh(&self, _: &Path, req: GhRequest<'_>) -> CommandAnswer {
        if req.args.first().is_some_and(|arg| arg == "api") { return no(); }
        if req.args.first().is_some_and(|arg| arg == "pr") {
            assert_eq!(req.args[1], "create");
            assert!(req.args.contains(&"--head=locust/change".to_owned()));
            assert!(req.args.contains(&"--base=main".to_owned()));
            assert!(req.args.contains(&"--title=Fixture pull request".to_owned()));
            assert!(req.args.contains(&"--body=Its own body.".to_owned()));
            self.operations.lock().unwrap().push("open-pr".into());
            return okay("https://github.com/example/fixture/pull/17"); // public-guard: allow
        }
        assert_eq!(req.args[0], "codespace");
        match req.args[1].as_str() {
            "list" => okay(r#"[{"name":"owned-space","repository":"example/fixture","displayName":"locust-fixture","state":"Available"}]"#),
            "ssh" => {
                let line = req.args.last().unwrap();
                if line.contains("creation.log") { return okay("Finished configuring codespace"); }
                // Install status contains the pinned requested version.
                if line.contains("LOCUST_HOME") { return okay("0.40.0\nLOCUST_HOME=/home/fixture\n"); }
                if line.contains("LOCUST_STATUS") {
                    let agent = if line.contains("/claude") { CloudAgent::Claude } else { CloudAgent::Codex };
                    return okay(match (agent, self.is_signed_in(agent)) {
                        (CloudAgent::Codex, true) => "Logged in using ChatGPT\nLOCUST_STATUS=0\n",
                        (CloudAgent::Codex, false) => "Not logged in\nLOCUST_STATUS=1\n",
                        (CloudAgent::Claude, true) => "{\"loggedIn\":true}\nLOCUST_STATUS=0\n",
                        (CloudAgent::Claude, false) => "{\"loggedIn\":false}\nLOCUST_STATUS=1\n",
                    });
                }
                // The PR command also creates a temporary worktree, but it
                // carries a commit message, not a bundle.
                if line.contains("LOCUST_BRANCH=") {
                    assert_eq!(req.input, Some(b"Fixture pull request\n\nIts own body.\n".as_slice()));
                    self.operations.lock().unwrap().push("push-pr".into());
                    return okay("LOCUST_BRANCH=locust/change\nLOCUST_INTO=main\n");
                }
                if line.contains("git worktree add") {
                    assert!(req.input.is_some_and(|bytes| !bytes.is_empty()));
                    self.operations.lock().unwrap().push("bring".into());
                    return okay("");
                }
                if req.input.is_some_and(|bytes| bytes.windows(b"LOCUST_CARRIED".len()).any(|p| p == b"LOCUST_CARRIED")) {
                    self.carried.lock().unwrap().push(req.input.unwrap().to_vec());
                    self.operations.lock().unwrap().push("carry".into());
                    fs::write(self.root.join("carried-ready"), "yes").unwrap();
                    return okay("LOCUST_CARRIED");
                }
                if line.contains("git diff --numstat") {
                    self.operations.lock().unwrap().push("count".into());
                    return okay("1\t1\thello.txt\n");
                }
                if line.contains("git diff --binary") {
                    self.operations.lock().unwrap().push("patch".into());
                    return okay(PATCH);
                }
                if line.contains("git reset -q --hard") {
                    self.operations.lock().unwrap().push("discard".into());
                    return okay("");
                }
                if line.contains(" commit -q") && line.contains("git rev-parse") {
                    self.operations.lock().unwrap().push("settle".into());
                    return okay(&"b".repeat(40));
                }
                panic!("unexpected fixture ssh step: {line}");
            }
            other => panic!("fixture refused unrequested provider operation {other}"),
        }
    }
    fn git(&self, req: GitRequest<'_>) -> CommandAnswer {
        assert_eq!(req.folder, self.folder, "git must stay in the fixture checkout");
        // Permit only the known local git operations. Even a product mutation
        // cannot turn this witness into a remote transfer.
        assert!(matches!(req.args.first().map(String::as_str), Some(
            "remote" | "rev-parse" | "rev-list" | "status" | "read-tree" | "add" |
            "write-tree" | "-c" | "reflog" | "symbolic-ref" | "update-ref" | "bundle" | "apply"
        )), "unexpected fixture git operation");
        assert!(!req.args.iter().any(|a| a == "fetch" || a == "push"));
        if req.args.first().is_some_and(|a| a == "apply") {
            self.operations.lock().unwrap().push(if req.args.contains(&"--check".to_owned()) { "apply-check" } else { "apply" }.into());
        }
        run_git(Path::new("git"), req)
    }
    fn sign_in(&self, _: &Path) -> Box<dyn SignInIo> {
        Box::new(Login { state: FIXTURE.get().unwrap().clone(), agent: None, started: 0, offered: false })
    }
}

struct Login {
    state: Arc<Fixture>,
    agent: Option<CloudAgent>,
    started: u64,
    offered: bool,
}
impl SignInIo for Login {
    fn start(&mut self, argv: &[String]) -> Result<u64, ()> {
        self.started += 1;
        if self.started == 1 {
            let agent = [CloudAgent::Codex, CloudAgent::Claude].into_iter()
                .find(|a| argv.last() == Some(&crate::cloud_computer::script_line(&sign_in_script(*a)))).expect("one guarded login");
            self.agent = Some(agent);
            self.state.operations.lock().unwrap().push(format!("login/{}", agent.as_str()));
        } else {
            assert_eq!(self.started, 2);
            assert!(argv.iter().any(|word| word == "-L"));
            self.state.operations.lock().unwrap().push("forward".into());
        }
        Ok(self.started)
    }
    fn next_event(&mut self, left: Duration) -> SignInEvent {
        assert!(left <= Duration::from_secs(600));
        let agent = self.agent.unwrap();
        if !self.offered {
            self.offered = true;
            let host = if agent == CloudAgent::Codex { "auth.openai.com" } else { "claude.com" };
            return SignInEvent::Output { process: 1, bytes: format!("LOCUST_OPEN https://{host}/fixture?redirect_uri=http%3A%2F%2F127.0.0.1%3A1455%2Fcallback\n").into_bytes() };
        }
        if self.state.release_sign_in.swap(false, Ordering::AcqRel) {
            self.state.signed[index(agent)].store(true, Ordering::Release);
            return SignInEvent::Output { process: 1, bytes: b"LOCUST_DONE 0\n".to_vec() };
        }
        // Return control to the host to let it observe cancellation (no real
        // process/socket; bounded to the same short polling pace).
        std::thread::sleep(Duration::from_millis(5));
        SignInEvent::Output { process: 1, bytes: vec![] }
    }
    fn port_free(&mut self, port: u16) -> bool { assert_eq!(port, 1455); true }
    fn reaches(&mut self, relay: u64, forward: u64, port: u16, _: Duration) -> bool {
        assert_eq!((relay, forward, port), (1, 2, 1455)); true
    }
    fn stop(&mut self, process: u64) {
        self.state.operations.lock().unwrap().push(format!("stop-login/{process}"));
    }
}

/// Install exactly once, inside a fresh isolated child. The git repo is
/// synthetic and local; adding its remote is metadata only. No git network
/// commands run on this computer or through the stand-in.
pub fn install(store: &crate::store::Store, folder: &Path, signed_in: bool) -> Arc<Fixture> {
    assert!(enabled() && OWNER.get().is_none());
    let root = store.root().join("cloud-fixture");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(store.electron()).unwrap();
    let git = |args: &[&str]| {
        assert!(!args.contains(&"fetch") && !args.contains(&"push"));
        let result = Command::new("git").current_dir(folder).args(args)
            .env("GIT_CONFIG_NOSYSTEM", "1").env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output().unwrap();
        assert!(result.status.success(), "fixture git: {}", String::from_utf8_lossy(&result.stderr));
    };
    git(&["init", "-q", "-b", "main"]);
    // The per-message attachment area is never part of the regular bundle.
    // The D4 witness must see the explicit Carry even on the fresh copy.
    fs::write(folder.join(".git/info/exclude"), ".locust/\n").unwrap();
    fs::write(folder.join("hello.txt"), "old\n").unwrap();
    git(&["add", "hello.txt"]);
    git(&["-c", "user.name=Fixture", "-c", "user.email=fixture@localhost.invalid", "commit", "-qm", "fixture"]); // public-guard: allow (invented fixture author)
    git(&["remote", "add", "origin", "https://github.com/example/fixture.git"]); // public-guard: allow
    let path = root.join("fixture-gh");
    fs::write(&path, include_str!("window_fixture_codex.py")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    let paths = CloudServicePaths {
        receipt_file: store.root().join("cloud-computers.json"),
        electron_turns: store.electron().join("cloud-turns.json"),
        native_turns: store.root().join("cloud-turns.json"),
    };
    // Import evidence of a previously owned computer without importing a
    // turn; this send has to prepare a fresh copy. Only Electron's fixture
    // receives the ownership seed; Native's turns begin empty.
    fs::write(&paths.electron_turns, serde_json::json!({
        "tasks": {"t_abcdef": {"taskId":"t_abcdef","codespace":COMPUTER,"repo":REPOSITORY,
            "folder":folder,"base":"a".repeat(40),"createdAt":"2026-01-01T00:00:00Z" }},
        "turns":{}
    }).to_string()).unwrap();
    let sign = if signed_in { "signed-in" } else { "signed-out" };
    fs::write(&paths.native_turns, serde_json::json!({
        "tasks": {}, "turns": {}, "agents": {(COMPUTER): {"codex":sign, "claude":sign}}
    }).to_string()).unwrap();
    let state = Arc::new(Fixture {
        root, folder: folder.to_path_buf(), operations: Mutex::new(vec![]), carried: Mutex::new(vec![]),
        signed: [AtomicBool::new(signed_in), AtomicBool::new(signed_in)],
        release_sign_in: AtomicBool::new(false), opened: AtomicU64::new(0)
    });
    assert!(FIXTURE.set(state.clone()).is_ok());
    let open = state.clone();
    let service = CloudService::with_ports(true, paths, CloudServiceHooks {
        open_sign_in: Some(Arc::new(move |_| { open.opened.fetch_add(1, Ordering::SeqCst); Ok(()) })),
        ..Default::default()
    }, state.clone());
    // Real owner freezes inherited ids before publishing. No previous mission
    // is imported by this fixture, so a racing startup sweep must skip its new send.
    assert!(service.0.as_ref().unwrap().inherited.set(Default::default()).is_ok());
    assert!(OWNER.set(service).is_ok());
    state
}
