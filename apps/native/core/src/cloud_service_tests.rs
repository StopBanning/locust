use super::*;
use crate::cloud_computer::{CommandAnswer, GhRequest, GitRequest, SignInIo};
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::{Duration, Instant};

struct Fixture {
    root: PathBuf,
    paths: CloudServicePaths,
}

impl Fixture {
    fn paths(&self) -> CloudServicePaths {
        CloudServicePaths {
            receipt_file: self.paths.receipt_file.clone(),
            electron_turns: self.paths.electron_turns.clone(),
            native_turns: self.paths.native_turns.clone(),
        }
    }

    fn new(electron: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "locust-cloud-service-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("native")).unwrap();
        fs::create_dir(root.join("electron")).unwrap();
        let paths = CloudServicePaths {
            receipt_file: root.join("native/receipts.json"),
            electron_turns: root.join("electron/cloud-turns.json"),
            native_turns: root.join("native/cloud-turns.json"),
        };
        fs::write(&paths.electron_turns, electron).unwrap();
        Self { root, paths }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

const EMPTY: &str = r#"{"turns":{},"tasks":{}}"#;

fn answer(code: i32, stdout: &str, stderr: &str) -> CommandAnswer {
    CommandAnswer {
        code,
        stdout: stdout.as_bytes().to_vec(),
        stderr: stderr.as_bytes().to_vec(),
    }
}

#[derive(Default)]
struct FakePorts {
    lookups: AtomicUsize,
    gh_calls: AtomicUsize,
    git_calls: AtomicUsize,
    makes: AtomicUsize,
    succeed_create: bool,
    lists: AtomicUsize,
    blocked_first_list: Option<(SyncSender<()>, Mutex<Receiver<()>>)>,
    blocked_second_list: Option<(SyncSender<()>, Mutex<Receiver<()>>)>,
    blocked_make: Option<(SyncSender<()>, Mutex<Receiver<()>>)>,
    blocked_terminal: Option<(SyncSender<()>, Mutex<Receiver<()>>)>,
    terminals: Mutex<Vec<(PathBuf, Vec<String>, PathBuf)>>,
}

impl Ports for FakePorts {
    fn gh_path(&self) -> Option<PathBuf> {
        self.lookups.fetch_add(1, Ordering::SeqCst);
        Some(PathBuf::from("/fake/gh-that-must-never-execute"))
    }

    fn gh(&self, _: &Path, req: GhRequest<'_>) -> CommandAnswer {
        if req.args[0] == "api" {
            return CommandAnswer { code: 1, stdout: vec![], stderr: vec![] };
        }

        self.gh_calls.fetch_add(1, Ordering::SeqCst);
        match req.args.get(1).map(String::as_str) {
            Some("list") => {
                let number = self.lists.fetch_add(1, Ordering::SeqCst);
                let block = match number {
                    0 => &self.blocked_first_list,
                    1 => &self.blocked_second_list,
                    _ => &None,
                };
                if let Some((entered, release)) = block {
                    let _ = entered.try_send(());
                    let _ = release.lock().unwrap().recv_timeout(Duration::from_secs(30));
                }
                answer(0, "[]", "")
            }
            Some("create") => {
                self.makes.fetch_add(1, Ordering::SeqCst);
                if let Some((entered, release)) = &self.blocked_make {
                    let _ = entered.try_send(());
                    let _ = release
                        .lock()
                        .unwrap()
                        .recv_timeout(Duration::from_secs(30));
                }
                if self.succeed_create {
                    answer(
                        0,
                        "made-hearth
",
                        "",
                    )
                } else {
                    answer(
                        1,
                        "",
                        "You have used all of your included Codespaces hours.",
                    )
                }
            }
            Some("ssh") if self.succeed_create => {
                let script = req.args.last().unwrap();
                if script.contains("creation.log") {
                    answer(0, "Finished configuring codespace", "")
                } else if script.contains("opencode-ai@1.18.27") {
                    answer(
                        0, "1.18.27
", "",
                    )
                } else {
                    panic!("unexpected fake setup script")
                }
            }
            _ => panic!("unexpected gh operation"),
        }
    }

    fn git(&self, req: GitRequest<'_>) -> CommandAnswer {
        self.git_calls.fetch_add(1, Ordering::SeqCst);
        match req.args.first().map(String::as_str) {
            Some("remote") => answer(0, "https://github.com/acme/hearth.git\n", ""),
            Some("rev-parse") => answer(0, "main\n", ""),
            Some("rev-list") => answer(0, "0\n", ""),
            Some("status") => answer(0, "", ""),
            _ => panic!("unexpected git operation"),
        }
    }

    fn sign_in(&self, _: &Path) -> Box<dyn SignInIo> {
        panic!("test must not start a sign-in process")
    }

    fn terminal(&self, _: &CloudServicePaths, exe: &Path, args: &[String], folder: &Path) -> Result<(), String> {
        self.terminals.lock().unwrap().push((exe.to_owned(), args.to_vec(), folder.to_owned()));
        if let Some((entered, release)) = &self.blocked_terminal {
            let _ = entered.try_send(());
            let _ = release.lock().unwrap().recv_timeout(Duration::from_secs(30));
        }
        Ok(())
    }
}

fn wait(ticket: Ticket) -> Result<Reply, String> {
    let limit = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(result) = ticket.poll() {
            return result.map_err(CloudComputerError::words);
        }
        assert!(Instant::now() < limit, "cloud reply did not land");
        std::thread::yield_now();
    }
}

fn result(service: &CloudService, request: Request) -> Result<Reply, String> {
    service.request(request).and_then(wait)
}

fn request_prepare(folder: &Path, set_up: bool) -> Request {
    Request::Prepare(crate::cloud_turn_dispatch::CloudPrepareRequest {
        mission_id: "m_test".into(),
        folder: folder.to_string_lossy().into_owned(),
        follows: None,
        open_code_version: Some("1.18.27".into()),
        agent: None,
        set_up,
    })
}

fn setup(folder: &Path, consent: SetupConsent) -> Request {
    Request::Setup {
        folder: folder.to_owned(),
        reviewed_repo: "acme/hearth".into(),
        version: Some("1.18.27".into()),
        agent: None,
        consent,
    }
}

#[test]
fn disabled_service_rejects_every_entry_before_looking_up_gh_or_touching_disk() {
    let f = Fixture::new("this is deliberately not a cloud ledger");
    let ports = Arc::new(FakePorts::default());
    let service = CloudService::with_ports(
        false,
        f.paths(),
        CloudServiceHooks::default(),
        ports.clone(),
    );
    for request in [
        Request::Startup,
        Request::Computers,
        Request::ForFolder(f.root.clone()),
        Request::Turns(vec!["m_test".into()]),
        Request::Of("m_test".into()),
        Request::Patch("m_test".into()),
        Request::Apply("m_test".into()),
        Request::Discard("m_test".into()),
        Request::PullRequest {
            mission_id: "m_test".into(),
            message: "test".into(),
        },
        Request::Stop("test-cloud".into()),
        Request::Remove("test-cloud".into()),
        Request::Allow { folder: f.root.clone() },
        Request::Terminal { name: "test-cloud".into(), folder: f.root.clone() },
        Request::Carry {
            mission_id: "m_test".into(),
            folder: f.root.clone(),
            files: vec![],
        },
        Request::Settled("m_test".into()),
        Request::Dispatch(Dispatch {
            mission_id: "m_test".into(),
            folder: f.root.clone(),
            runtime: "opencode".into(),
            version: Some("1.18.27".into()),
            model: None,
            prompt: "test".into(), files: Vec::new(),
            follows: None,
            side: false,
        }),
        Request::SignIn {
            name: "test-cloud".into(),
            agent: CloudAgent::Codex,
            version: Some("1.18.27".into()),
        },
        Request::SignOut {
            name: "test-cloud".into(),
            agent: CloudAgent::Codex,
        },
        request_prepare(&f.root, true),
        setup(&f.root, SetupConsent::Confirmed),
    ] {
        assert!(matches!(service.request(request), Err(error) if error == OFF_REASON));
    }
    assert_eq!(service.active(), 0);
    assert_eq!(ports.lookups.load(Ordering::SeqCst), 0);
    assert_eq!(ports.gh_calls.load(Ordering::SeqCst), 0);
    assert_eq!(ports.git_calls.load(Ordering::SeqCst), 0);
    assert!(ports.terminals.lock().unwrap().is_empty());
    assert!(!f.paths.receipt_file.exists());
    assert!(!f.paths.native_turns.exists());
    assert_eq!(fs::read_dir(f.root.join("native")).unwrap().count(), 0);
    assert_eq!(fs::read_dir(f.root.join("electron")).unwrap().count(), 1);
}

#[test]
fn prepare_cannot_buy_a_computer_even_with_a_legacy_setup_bit() {
    let f = Fixture::new(EMPTY);
    let ports = Arc::new(FakePorts::default());
    let service =
        CloudService::with_ports(true, f.paths(), CloudServiceHooks::default(), ports.clone());
    assert!(matches!(wait(service.startup().unwrap()), Ok(Reply::Done)));
    assert_eq!(ports.lookups.load(Ordering::SeqCst), 0);
    assert!(
        matches!(result(&service, Request::ForFolder(f.root.clone())),
        Ok(Reply::Folder(folder)) if folder.repo == "acme/hearth" && folder.computer.is_none())
    );
    assert!(
        matches!(result(&service, Request::Turns(vec!["m_test".into()])),
        Ok(Reply::Turns(rows)) if rows.is_empty())
    );
    for _ in 0..2 {
        assert!(matches!(result(&service, Request::Computers),
            Ok(Reply::Computers(listing)) if listing.computers.is_empty()));
    }
    for legacy_bit in [false, true] {
        let reported = result(&service, request_prepare(&f.root, legacy_bit));
        assert!(
            matches!(
                reported,
                Ok(Reply::Prepared(CloudPrepared::Err {
                    setup: Some(setup), sign_in: None, ..
                })) if setup.repo == "acme/hearth"
            ),
            "prepare must offer explicit setup instead of purchasing"
        );
    }
    let before = ports.lookups.load(Ordering::SeqCst);
    assert!(
        matches!(service.request(setup(&f.root, SetupConsent::NotGranted)), Err(error) if error == CONSENT)
    );
    assert_eq!(ports.lookups.load(Ordering::SeqCst), before);
    assert_eq!(service.active(), 0);
    assert_eq!(ports.makes.load(Ordering::SeqCst), 0);
    assert!(!f.paths.native_turns.exists());
}

#[test]
fn repeated_confirmed_setup_joins_the_same_refusal_and_never_retries_create() {
    let f = Fixture::new(EMPTY);
    let (entered, observed) = sync_channel(1);
    let (proceed, release) = sync_channel(1);
    let ports = Arc::new(FakePorts {
        blocked_make: Some((entered, Mutex::new(release))),
        ..FakePorts::default()
    });
    let service =
        CloudService::with_ports(true, f.paths(), CloudServiceHooks::default(), ports.clone());
    let first = service
        .request(setup(&f.root, SetupConsent::Confirmed))
        .unwrap();
    observed
        .recv_timeout(Duration::from_secs(30))
        .expect("explicit Set Up never reached the fake create");
    let second = service
        .request(setup(&f.root, SetupConsent::Confirmed))
        .unwrap();
    assert!(first.joins(&second), "the second press started a new job");
    proceed.send(()).unwrap();
    let first = wait(first);
    let second = wait(second);
    assert_eq!(ports.makes.load(Ordering::SeqCst), 1);
    // A pending receipt alone would prevent another purchase but report different
    // words on the second press. Each ticket must instead see the original result.
    assert!(
        matches!((&first, &second), (Err(a), Err(b)) if a == b && a.contains("included Codespaces hours"))
    );
}

#[test]
fn closed_service_cannot_admit_new_paid_work() {
    let f = Fixture::new(EMPTY);
    let ports = Arc::new(FakePorts::default());
    let service =
        CloudService::with_ports(true, f.paths(), CloudServiceHooks::default(), ports.clone());
    service.close();
    assert!(
        service
            .request(setup(&f.root, SetupConsent::Confirmed))
            .is_err()
    );
    assert_eq!(service.active(), 0);
    assert_eq!(ports.lookups.load(Ordering::SeqCst), 0);
    assert_eq!(ports.makes.load(Ordering::SeqCst), 0);
}

#[derive(Default)]
struct NoDispatch {
    refusal: Option<String>,
    held_check: Option<(SyncSender<Dispatch>, Mutex<Receiver<()>>)>,
}

impl DispatchRuntime for NoDispatch {
    fn preflight(&self, input: &Dispatch) -> Result<(), CloudDispatchError> {
        if let Some((seen, release)) = &self.held_check {
            assert!(seen.send(input.clone()).is_ok());
            release.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
        }
        self.refusal.as_ref().map_or(Ok(()), |message| Err(CloudDispatchError::RuntimeStartFailed { message: message.clone() }))
    }
    fn record_mission(&self, _: &str, _: &CloudTarget, _: &str, _warning: Option<&str>) -> Result<(), String> {
        panic!("a refused dispatch must not record a mission")
    }
    fn brief_hint(&self, _: Option<&str>) {
        panic!("a refused dispatch must not brief an agent")
    }
    fn claude(
        &self,
        _: &CloudComputerHost<'_>,
        _: &CloudTarget,
        _: CloudSpawnCall,
        _: &CloudRunControl<'_>,
    ) -> bool {
        panic!("a refused dispatch must not spawn Claude")
    }
    fn codex(
        &self,
        _: &CloudComputerHost<'_>,
        _: &CloudTarget,
        _: &str,
        _: &[String],
        _: &CloudRunControl<'_>,
    ) -> bool {
        panic!("a refused dispatch must not spawn Codex")
    }
    fn opencode(
        &self,
        _: &CloudComputerHost<'_>,
        _: &CloudTarget,
        _: &[String],
        _: &CloudRunControl<'_>,
    ) -> bool {
        panic!("a refused dispatch must not spawn OpenCode")
    }
}

#[test]
fn dispatch_offers_setup_without_launching_or_recording_a_turn() {
    let f = Fixture::new(EMPTY);
    let ports = Arc::new(FakePorts::default());
    let service = CloudService::with_ports(
        true,
        f.paths(),
        CloudServiceHooks {
            dispatch: Some(Arc::new(NoDispatch::default())),
            ..CloudServiceHooks::default()
        },
        ports.clone(),
    );
    let reported = result(
        &service,
        Request::Dispatch(Dispatch {
            mission_id: "m_test".into(),
            folder: f.root.clone(),
            runtime: "opencode".into(),
            version: Some("1.18.27".into()),
            model: Some("provider/model".into()),
            prompt: "Do some work.".into(), files: Vec::new(),
            follows: None,
            side: false,
        }),
    );
    assert!(
        matches!(
            reported,
            Ok(Reply::Dispatch(Err(CloudDispatchError::CloudSetupNeeded { setup, .. })))
                if setup.repo == "acme/hearth"
        ),
        "dispatch must show the setup offer, not launch"
    );
    assert_eq!(ports.makes.load(Ordering::SeqCst), 0);
    assert!(!f.paths.native_turns.exists());
}

#[test]
fn default_switch_requires_the_literal_one() {
    const CHILD: &str = "LOCUST_TEST_CLOUD_SWITCH";
    const SWITCH: &str = "LOCUST_NATIVE_CLOUD";
    if let Some(expected) = std::env::var_os(CHILD) {
        let f = Fixture::new("must not be read on construction");
        let service = CloudService::new(f.paths(), CloudServiceHooks::default());
        if cfg!(windows) {
            // Even a literal 1 is not an admission on this platform.
            assert!(service.0.is_none());
            assert!(matches!(service.startup(), Err(reason) if reason == OFF_REASON));
            assert!(matches!(service.request(Request::Computers), Err(reason) if reason == OFF_REASON));
            assert_eq!(service.active(), 0);
            assert_eq!(fs::read_dir(f.root.join("native")).unwrap().count(), 0);
            return;
        }
        assert_eq!(service.0.is_some(), expected == "enabled");
        if expected == "disabled" {
            assert!(matches!(service.startup(), Err(reason) if reason == OFF_REASON));
            assert!(
                matches!(service.request(Request::Computers), Err(reason) if reason == OFF_REASON)
            );
        }
        assert_eq!(service.active(), 0);
        assert_eq!(fs::read_dir(f.root.join("native")).unwrap().count(), 0);
        return;
    }
    let exe = std::env::current_exe().unwrap();
    let (_, module) = module_path!().split_once("::").unwrap();
    let test = format!("{module}::default_switch_requires_the_literal_one");
    for (value, expected) in [
        (None, "disabled"),
        (Some(""), "disabled"),
        (Some("true"), "disabled"),
        (Some("0"), "disabled"),
        (Some("01"), "disabled"),
        (Some("1"), "enabled"),
    ] {
        let mut process = std::process::Command::new(&exe);
        process.args(["--exact", &test]);
        process.env(CHILD, expected).env_remove(SWITCH);
        if let Some(value) = value {
            process.env(SWITCH, value);
        }
        let run = process.output().unwrap();
        assert!(
            String::from_utf8_lossy(&run.stdout).contains("1 passed"),
            "isolated switch witness was not run"
        );
        assert!(run.status.success(), "the isolated opt-in check failed");
    }
}

#[test]
fn closing_cancels_a_paid_setup_queued_behind_an_in_flight_one() {
    let f = Fixture::new(EMPTY);
    let (entered, observed) = sync_channel(1);
    let (proceed, release) = sync_channel(1);
    let ports = Arc::new(FakePorts {
        blocked_make: Some((entered, Mutex::new(release))),
        ..FakePorts::default()
    });
    let service =
        CloudService::with_ports(true, f.paths(), CloudServiceHooks::default(), ports.clone());
    let first = service
        .request(setup(&f.root, SetupConsent::Confirmed))
        .unwrap();
    observed
        .recv_timeout(Duration::from_secs(30))
        .expect("first setup never reached the fake create");
    let second = service
        .request(setup(&f.root.join("different"), SetupConsent::Confirmed))
        .unwrap();
    assert!(!first.joins(&second));
    service.close();
    proceed.send(()).unwrap();
    let _ = wait(first);
    assert!(matches!(wait(second), Err(error) if error == CLOSED));
    assert_eq!(ports.lookups.load(Ordering::SeqCst), 1);
    assert_eq!(ports.makes.load(Ordering::SeqCst), 1);
    assert_eq!(service.active(), 0);
}

#[test]
fn closing_during_the_last_provider_check_prevents_the_create() {
    let f = Fixture::new(EMPTY);
    let (entered, observed) = sync_channel(1);
    let (proceed, release) = sync_channel(1);
    let ports = Arc::new(FakePorts {
        blocked_second_list: Some((entered, Mutex::new(release))),
        ..FakePorts::default()
    });
    let service =
        CloudService::with_ports(true, f.paths(), CloudServiceHooks::default(), ports.clone());
    let ticket = service
        .request(setup(&f.root, SetupConsent::Confirmed))
        .unwrap();
    observed
        .recv_timeout(Duration::from_secs(30))
        .expect("the host never reached its final ownership check");
    service.close();
    proceed.send(()).unwrap();
    assert!(wait(ticket).is_err());
    assert_eq!(ports.lists.load(Ordering::SeqCst), 2);
    assert_eq!(ports.makes.load(Ordering::SeqCst), 0);
}

#[test]
fn repeated_confirmed_setup_joins_one_successful_create_and_returns_the_same_computer() {
    let f = Fixture::new(EMPTY);
    let (entered, observed) = sync_channel(1);
    let (proceed, release) = sync_channel(1);
    let ports = Arc::new(FakePorts {
        succeed_create: true,
        blocked_make: Some((entered, Mutex::new(release))),
        ..FakePorts::default()
    });
    let service =
        CloudService::with_ports(true, f.paths(), CloudServiceHooks::default(), ports.clone());
    let first = service
        .request(setup(&f.root, SetupConsent::Confirmed))
        .unwrap();
    observed
        .recv_timeout(Duration::from_secs(30))
        .expect("setup did not reach the fake create");
    let second = service
        .request(setup(&f.root, SetupConsent::Confirmed))
        .unwrap();
    assert!(first.joins(&second));
    proceed.send(()).unwrap();
    let (Ok(Reply::Folder(first)), Ok(Reply::Folder(second))) = (wait(first), wait(second)) else {
        panic!("joined setup did not return a computer");
    };
    assert_eq!(first, second);
    assert_eq!(first.computer.unwrap().computer.name, "made-hearth");
    // This fake deliberately keeps returning an empty listing after creation.
    // A later explicit press must not purchase a second computer while the
    // provider has not yet reported the one Locust already recorded.
    let quiet = result(&service, setup(&f.root, SetupConsent::Confirmed));
    assert!(
        matches!(quiet, Err(words) if words.contains("did not list it") && words.contains("No new computer"))
    );
    assert_eq!(ports.makes.load(Ordering::SeqCst), 1);
}

#[test]
fn different_folders_for_the_same_repository_do_not_send_two_creates() {
    let f = Fixture::new(EMPTY);
    let (entered, observed) = sync_channel(1);
    let (proceed, release) = sync_channel(1);
    let ports = Arc::new(FakePorts {
        blocked_make: Some((entered, Mutex::new(release))),
        ..FakePorts::default()
    });
    let service = CloudService::with_ports(true, f.paths(), CloudServiceHooks::default(), ports.clone());
    let first = service.request(setup(&f.root, SetupConsent::Confirmed)).unwrap();
    observed.recv_timeout(Duration::from_secs(5)).expect("first create reached fake");
    assert!(service.0.as_ref().unwrap().scopes.held.lock().unwrap()
        .contains_key(&Scope::Repository("acme/hearth".into())));
    let second = service.request(setup(&f.root.join("linked-worktree"), SetupConsent::Confirmed)).unwrap();
    assert!(!first.joins(&second));
    proceed.send(()).unwrap();
    assert!(wait(first).is_err());
    assert!(matches!(wait(second), Err(words) if words.contains("earlier cloud computer start")));
    assert_eq!(ports.makes.load(Ordering::SeqCst), 1);
}

fn wait_independently(ticket: Ticket) -> Result<Reply, CloudComputerError> {
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(answer) = ticket.poll() { return answer; }
        assert!(Instant::now() < until, "unrelated read or prepare got stuck");
        std::thread::yield_now();
    }
}

#[test]
fn prepare_can_finish_while_folder_refresh_is_waiting_on_its_list() {
    let f = Fixture::new(EMPTY);
    let (entered, observed) = sync_channel(1);
    let (proceed, release) = sync_channel(1);
    let ports = Arc::new(FakePorts { blocked_first_list: Some((entered, Mutex::new(release))), ..Default::default() });
    let service = CloudService::with_ports(true, f.paths(), CloudServiceHooks::default(), ports.clone());
    let refresh = service.request(Request::ForFolder(f.root.clone())).unwrap();
    observed.recv_timeout(Duration::from_secs(30)).expect("folder refresh never reached its fake list");
    let preparing = service.request(request_prepare(&f.root, false)).unwrap();
    assert!(matches!(wait_independently(preparing), Ok(Reply::Prepared(CloudPrepared::Err { setup: Some(_), .. }))));
    assert!(refresh.poll().is_none());
    proceed.send(()).unwrap();
    assert!(matches!(wait(refresh), Ok(Reply::Folder(folder)) if folder.computer.is_none()));
    assert_eq!(ports.makes.load(Ordering::SeqCst), 0);
}

#[test]
fn folder_lookup_finishes_during_the_same_repositorys_confirmed_create() {
    let f = Fixture::new(EMPTY);
    let (entered, observed) = sync_channel(1);
    let (proceed, release) = sync_channel(1);
    let ports = Arc::new(FakePorts {
        blocked_make: Some((entered, Mutex::new(release))),
        ..Default::default()
    });
    let service = CloudService::with_ports(true, f.paths(), CloudServiceHooks::default(), ports.clone());
    let paid = service.request(setup(&f.root, SetupConsent::Confirmed)).unwrap();
    observed.recv_timeout(Duration::from_secs(30)).expect("create never reached the fake process");
    let refresh = service.request(Request::ForFolder(f.root.clone())).unwrap();
    assert!(matches!(wait_independently(refresh), Ok(Reply::Folder(folder)) if folder.computer.is_none()));
    assert!(paid.poll().is_none());
    assert_eq!(ports.makes.load(Ordering::SeqCst), 1);
    proceed.send(()).unwrap();
    assert!(wait(paid).is_err());
}

#[test]
fn a_held_policy_or_spend_refusal_never_reaches_cloud_prepare() {
    // codex-mission.ts:1686 onward (policy and spending gates), :2831 (prepare).
    for refusal in [
        "Cloud computers and cloud tasks are off.",
        "This teammate has reached this month's effective limit of 10.00 USD. It starts again next month.",
    ] {
        let f = Fixture::new(EMPTY);
        let ports = Arc::new(FakePorts::default());
        let (seen, observed) = sync_channel(1);
        let (resume, release) = sync_channel(1);
        let runtime = Arc::new(NoDispatch { refusal: Some(refusal.into()), held_check: Some((seen, Mutex::new(release))) });
        let service = CloudService::with_ports(true, f.paths(), CloudServiceHooks {
            dispatch: Some(runtime), ..Default::default()
        }, ports.clone());
        let input = Dispatch {
            mission_id: "m_policy".into(), folder: f.root.clone(), runtime: "opencode".into(),
            version: Some("1.18.27".into()), model: Some("provider/model".into()),
            prompt: "Do some work.".into(), files: Vec::new(), follows: None, side: false,
        };
        let first = service.request(Request::Dispatch(input.clone())).unwrap();
        let received = observed.recv_timeout(Duration::from_secs(30)).expect("admission gate was bypassed");
        assert!(received == input, "gate must see the exact request");
        assert!(first.poll().is_none());
        assert_eq!(ports.lookups.load(Ordering::SeqCst), 0);
        assert_eq!(ports.git_calls.load(Ordering::SeqCst), 0);
        assert!(!f.paths.receipt_file.exists());
        assert!(!f.paths.native_turns.exists());
        let second = service.request(Request::Dispatch(input)).unwrap();
        assert!(first.joins(&second));
        resume.send(()).unwrap();
        for answer in [wait(first), wait(second)] {
            assert!(matches!(answer, Ok(Reply::Dispatch(Err(CloudDispatchError::RuntimeStartFailed { message }))) if message == refusal));
        }
        assert_eq!(ports.lookups.load(Ordering::SeqCst), 0);
        assert_eq!(ports.git_calls.load(Ordering::SeqCst), 0);
        assert_eq!(ports.gh_calls.load(Ordering::SeqCst), 0);
        assert_eq!(ports.makes.load(Ordering::SeqCst), 0);
        assert!(!f.paths.receipt_file.exists());
        assert!(!f.paths.native_turns.exists());
    }
}

#[test]
fn job212_d1_the_worker_wakes_for_the_held_answer_and_a_late_registration() {
    let f = Fixture::new(EMPTY);
    let (entered, started) = sync_channel(1);
    let (release, wait_for_release) = sync_channel(1);
    let ports = Arc::new(FakePorts {
        blocked_first_list: Some((entered, Mutex::new(wait_for_release))),
        ..Default::default()
    });
    let service = CloudService::with_ports(true, f.paths(), Default::default(), ports);
    let ticket = service.request(Request::Computers).unwrap();
    started.recv_timeout(Duration::from_secs(30)).unwrap();
    let woken = Arc::new(AtomicUsize::new(0));
    let count = woken.clone();
    let (notice, wake) = sync_channel(1);
    let observed = ticket.clone();
    ticket.on_answer(Arc::new(move || {
        assert!(observed.poll().is_some(), "the callback sees the answer without waiting for a lock");
        count.fetch_add(1, Ordering::SeqCst);
        let _ = notice.try_send(());
    }));
    assert!(ticket.poll().is_none());
    assert_eq!(woken.load(Ordering::SeqCst), 0);
    release.send(()).unwrap();
    wake.recv_timeout(Duration::from_secs(30)).unwrap();
    assert!(matches!(ticket.poll(), Some(Ok(Reply::Computers(_)))));
    assert_eq!(woken.load(Ordering::SeqCst), 1);
    let count = woken.clone();
    ticket.on_answer(Arc::new(move || { count.fetch_add(1, Ordering::SeqCst); }));
    assert_eq!(woken.load(Ordering::SeqCst), 2, "an answer that won the race is not lost");
}

#[test]
fn job212_d1_only_new_progress_and_the_final_answer_wake() {
    let job = Arc::new(Job { answer: OnceLock::new(), state: Mutex::new(JobState::default()), cancelled: AtomicBool::new(false) });
    let ticket = Ticket(job.clone());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let record = seen.clone();
    let observed = ticket.clone();
    ticket.on_answer(Arc::new(move || {
        record.lock().unwrap().push((observed.progress(), observed.poll().is_some()));
    }));
    job.progress(Progress::SignIn(CloudSignInStep::Waking));
    job.progress(Progress::SignIn(CloudSignInStep::Waking));
    job.progress(Progress::SignIn(CloudSignInStep::Waiting));
    job.finish(Ok(Reply::Done));
    assert_eq!(*seen.lock().unwrap(), vec![
        (Some(Progress::SignIn(CloudSignInStep::Waking)), false),
        (Some(Progress::SignIn(CloudSignInStep::Waiting)), false),
        (Some(Progress::SignIn(CloudSignInStep::Waiting)), true),
    ]);
}

#[test]
// Electron main/index.ts:6292–6299: permission is a terminal command, not setup.
fn job212_d2_allow_opens_only_the_persons_auth_refresh_and_joins_a_held_press() {
    let f = Fixture::new("broken import must not hide the permission action");
    let (entered, started) = sync_channel(1);
    let (release, wait_for_release) = sync_channel(1);
    let ports = Arc::new(FakePorts {
        blocked_terminal: Some((entered, Mutex::new(wait_for_release))),
        ..Default::default()
    });
    let service = CloudService::with_ports(true, f.paths(), Default::default(), ports.clone());
    let request = Request::Allow { folder: f.root.clone() };
    let first = service.request(request.clone()).unwrap();
    started.recv_timeout(Duration::from_secs(30)).unwrap();
    let second = service.request(request).unwrap();
    assert!(first.joins(&second));
    assert!(first.poll().is_none());
    assert_eq!(ports.terminals.lock().unwrap().as_slice(), &[
        (PathBuf::from("/fake/gh-that-must-never-execute"), ["auth", "refresh", "-h", "github.com", "-s", "codespace"].map(str::to_owned).to_vec(), f.root.clone()),
    ]);
    assert_eq!(ports.gh_calls.load(Ordering::SeqCst), 0, "no captured provider process");
    assert!(!f.paths.receipt_file.exists());
    release.send(()).unwrap();
    assert!(matches!(wait(first), Ok(Reply::Done)));
    assert!(matches!(second.poll(), Some(Ok(Reply::Done))));
}

#[test]
// Electron main/index.ts:6218–6226: the person's ssh, never an agent command.
// Native's creation receipts restrict the destination to Locust's own computer.
fn job212_d3_terminal_for_an_owned_computer_only_names_that_computer() {
    let f = Fixture::new(EMPTY);
    fs::write(&f.paths.receipt_file, r#"{"version":1,"pending":false,"owned":{"owned-space":"acme/hearth"}}"#).unwrap();
    let ports = Arc::new(FakePorts::default());
    let service = CloudService::with_ports(true, f.paths(), Default::default(), ports.clone());
    let request = |name: &str| Request::Terminal { name: name.into(), folder: f.root.clone() };
    for name in ["--help", "unknown-space"] {
        assert!(result(&service, request(name)).is_err());
    }
    assert!(ports.terminals.lock().unwrap().is_empty());
    assert!(matches!(result(&service, request("owned-space")), Ok(Reply::Done)));
    assert_eq!(ports.terminals.lock().unwrap().as_slice(), &[
        (PathBuf::from("/fake/gh-that-must-never-execute"), ["codespace", "ssh", "-c", "owned-space"].map(str::to_owned).to_vec(), f.root.clone()),
    ]);
    assert_eq!(ports.gh_calls.load(Ordering::SeqCst), 0);
    assert_eq!(ports.makes.load(Ordering::SeqCst), 0);
}


#[test]
fn job212_d1_completion_stays_known_even_during_observer_bookkeeping() {
    let job = Arc::new(Job {
        answer: OnceLock::new(), state: Mutex::new(JobState::default()),
        cancelled: AtomicBool::new(false),
    });
    let ticket = Ticket(job.clone());
    job.finish(Ok(Reply::Patch(Some("the complete change".into()))));
    // Deterministically hold the same mutex registration uses. There is no
    // subsequent wake to rescue a poll that treats contention as pending.
    let _observer = job.state.lock().unwrap();
    assert!(matches!(ticket.poll(), Some(Ok(Reply::Patch(Some(ref patch)))) if patch == "the complete change"));
}

#[test]
fn job213_setup_and_settings_share_the_one_sign_in_controller() {
    // Electron main/index.ts:6244–6249,6254–6268. Even if the old
    // provider list is held before the sign-in's first page, a replacement
    // marks it cancelled at admission. Both requests go to this one service.
    let f = Fixture::new(EMPTY);
    let (entered, started) = sync_channel(1);
    let (release, held) = sync_channel(1);
    let ports = Arc::new(FakePorts {
        blocked_first_list: Some((entered, Mutex::new(held))),
        ..Default::default()
    });
    let service = CloudService::with_ports(true, f.paths(), CloudServiceHooks::default(), ports.clone());
    let prior = service.request(Request::SignIn {
        name: "old-space".into(), version: Some("1.2.3".into()), agent: CloudAgent::Codex,
    }).unwrap();
    started.recv_timeout(Duration::from_secs(30)).unwrap();
    let replacement = service.request(Request::Setup {
        folder: f.root.clone(), reviewed_repo: "acme/hearth".into(), version: Some("1.2.3".into()), agent: Some(CloudAgent::Claude),
        consent: SetupConsent::Confirmed,
    }).unwrap();
    assert!(prior.was_cancelled(), "Setup and Settings replace the same held sign-in");
    release.send(()).unwrap();
    let _ = wait(prior);
    let _ = wait(replacement);
    assert_eq!(ports.makes.load(Ordering::SeqCst), 1, "only the explicit Set up press may ask to create");
}

#[cfg(unix)]
#[test]
fn job223_f_cloud_browser_reads_fail_closed_and_bind_the_exact_stored_copy(){
    let f=Fixture::new(EMPTY);
    let folder=f.root.join("work");fs::create_dir(&folder).unwrap();let folder=folder.canonicalize().unwrap();
    let other=f.root.join("other");fs::create_dir(&other).unwrap();let other=other.canonicalize().unwrap();
    let id="mission_cloud_fixture";
    let ports=Arc::new(FakePorts::default());
    let service=CloudService::with_ports(true,f.paths(),CloudServiceHooks::default(),ports.clone());
    let turns=|folder:PathBuf|Request::DeskRead(DeskRead::Turns{folder,ids:vec![id.into()]});
    assert!(matches!(result(&service,turns(folder.clone())),Ok(Reply::Turns(rows)) if rows.is_empty()));
    fs::write(&f.paths.native_turns,"damaged").unwrap();
    assert!(result(&service,turns(folder.clone())).is_err(),"unknown must not turn into empty");
    assert!(result(&service,Request::DeskRead(DeskRead::Patch{folder:folder.clone(),id:id.into()})).is_err());
    assert_eq!(ports.lookups.load(Ordering::SeqCst),0);
    let receipt=serde_json::json!({"tasks":{"t_abcdef":{"taskId":"t_abcdef","codespace":"made-hearth","repo":"acme/hearth",
        "folder":folder,"base":"a".repeat(40),"createdAt":"2026-01-01T00:00:00Z"}},
        "turns":{(id):{"missionId":id,"taskId":"t_abcdef","state":"there","at":"2026-01-01T00:00:00Z","files":[{"path":"hello.txt","added":1,"removed":0}]}}});
    fs::write(&f.paths.native_turns,receipt.to_string()).unwrap();
    assert!(matches!(result(&service,turns(folder.clone())),Ok(Reply::Turns(rows)) if rows.len()==1&&rows[0].mission_id==id));
    assert!(result(&service,turns(other.clone())).is_err());
    assert!(result(&service,Request::DeskRead(DeskRead::Patch{folder:other,id:id.into()})).is_err());
    assert_eq!(ports.lookups.load(Ordering::SeqCst),0,"a wrong-folder patch must not reach gh");
    assert_eq!(ports.makes.load(Ordering::SeqCst),0);
    // The browser's stricter reader may not follow a linked cloud receipt.
    let outside=f.root.join("elsewhere.json");fs::rename(&f.paths.native_turns,&outside).unwrap();
    std::os::unix::fs::symlink(outside,&f.paths.native_turns).unwrap();
    assert!(result(&service,turns(folder)).is_err());
}

#[test]
fn job256_c504_setup_refuses_a_repository_other_than_the_one_reviewed() {
    let f = Fixture::new(EMPTY);
    let ports = Arc::new(FakePorts::default());
    let service = CloudService::with_ports(true, f.paths(), CloudServiceHooks::default(), ports.clone());
    let old = Request::Setup {
        folder: f.root.clone(), reviewed_repo: "acme/other".into(),
        version: Some("1.18.27".into()), agent: None, consent: SetupConsent::Confirmed,
    };
    let refused = result(&service, old);
    assert_eq!(ports.makes.load(Ordering::SeqCst), 0, "an old review cannot create a different computer");
    assert_eq!(ports.lists.load(Ordering::SeqCst), 0, "refuse before reading the remote computer list");
    assert!(matches!(refused, Err(ref message) if message == "The repository changed since you reviewed it. Review it again before setting up your cloud computer."));
}
