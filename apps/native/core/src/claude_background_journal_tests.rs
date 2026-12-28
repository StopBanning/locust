//! The CLI's detached process survives Locust, including loss of the usual receipt.
use super::*;
use sha2::{Digest, Sha256};
use std::{cell::Cell, process::{Child, Command}, time::{Duration, Instant}};
const ACCOUNT: &str = "account_00000000000000000000000000000001";
const SIDE: &str = "LOCUST_BACKGROUND_RECEIPT_WITNESS_SIDE";
const ROOT: &str = "LOCUST_BACKGROUND_RECEIPT_WITNESS_ROOT";
const NAME: &str = "claude_background::journal_tests::a_detached_run_is_recovered_after_the_window_dies_before_its_list_save";

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("locust-bg-journal-{}-{}", std::process::id(), crate::invariants::unique_nanos()));
        fs::create_dir_all(&root).unwrap();
        Self(root)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}
fn request(root: &Path) -> StartBackgroundRequest {
    StartBackgroundRequest {
        prompt: "Read it.".into(), folder: root.to_string_lossy().into_owned(),
        sandbox: BackgroundSandbox::WorkspaceWrite, ask_each: false, conversation: None,
        teammate_id: None, model: None, effort: None, account: Some(ACCOUNT.into()),
    }
}
fn pending_path(root: &Path) -> PathBuf {
    root.join("claude-background.launches").join(format!("{:x}", Sha256::digest(ACCOUNT.as_bytes()))).join("pending.json")
}
fn wait(path: &Path) {
    let deadline = Instant::now() + crate::load_waits::UNDER_LOAD;
    while !path.exists() {
        assert!(Instant::now() < deadline, "waiting for the receipt witness");
        std::thread::sleep(Duration::from_millis(5));
    }
}
struct Host {
    root: PathBuf,
    ran: Cell<usize>,
    check_pending: bool,
    hold_save: bool,
    unknown: bool,
}
impl BackgroundHost for &Host {
    fn replace_receipt(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        if self.hold_save {
            fs::write(self.root.join("receipt.ready"), b"").unwrap();
            wait(&self.root.join("never.release"));
        }
        fs::rename(from, to)
    }
    fn run_claude(&self, args: &[String], _: &Path, account: Option<&str>) -> ClaudeCliOutput {
        assert_eq!(account, Some(ACCOUNT));
        if args == ["agents", "--json", "--all"] {
            // This older output-only witness still has no complete provider
            // answer. One look is now allowed by the user's recovery rule.
            return ClaudeCliOutput { code: 1, stdout: String::new(), stderr: String::new() };
        }
        assert_eq!(args.first().map(String::as_str), Some("--bg"));
        self.ran.set(self.ran.get() + 1);
        if self.check_pending {
            let value: Value = serde_json::from_slice(&fs::read(pending_path(&self.root)).expect("the pending launch is durable BEFORE the CLI is entered")).unwrap();
            assert_eq!(value["run"]["account"], ACCOUNT);
            assert_eq!(value["idKnown"], false);
        }
        ClaudeCliOutput { code: if self.unknown { 1 } else { 0 },
            stdout: if self.unknown { String::new() } else { "backgrounded · ad39859a".into() }, stderr: String::new() }
    }
    fn session_of(&self, _: &str, _: Option<&str>) -> Option<String> { None }
    fn bring_in(&self, _: &BackgroundRun) -> BringInOutcome { BringInOutcome::Refused("No synthetic transcript".into()) }
}
fn host(root: &Path, check_pending: bool, hold_save: bool, unknown: bool) -> Host {
    Host { root: root.into(), ran: Cell::new(0), check_pending, hold_save, unknown }
}

#[test]
fn the_account_and_pending_launch_are_durable_before_the_detached_cli() {
    let dir = Scratch::new();
    let host = host(&dir.0, true, false, false);
    let mut runs = BackgroundRuns::new(dir.0.join("claude-background.json"), &host);
    assert!(matches!(runs.start(request(&dir.0)), StartBackgroundOutcome::Started(_)));
    assert_eq!(host.ran.get(), 1);
}

#[test]
fn a_detached_run_is_recovered_after_the_window_dies_before_its_list_save() {
    if std::env::var_os(SIDE).is_some() {
        let root = PathBuf::from(std::env::var_os(ROOT).unwrap());
        let host = host(&root, false, true, false);
        let mut runs = BackgroundRuns::new(root.join("claude-background.json"), &host);
        let _ = runs.start(request(&root));
        panic!("parent must have killed this process");
    }
    struct Worker(Child);
    impl Drop for Worker { fn drop(&mut self) { let _ = self.0.kill(); let _ = self.0.wait(); } }
    let dir = Scratch::new();
    let mut child = Worker(Command::new(std::env::current_exe().unwrap())
        .args(["--exact", NAME, "--nocapture", "--test-threads=1"]).env(SIDE,"child").env(ROOT,&dir.0).spawn().unwrap());
    wait(&dir.0.join("receipt.ready"));
    child.0.kill().unwrap();
    assert!(!child.0.wait().unwrap().success());
    let reopened_host = host(&dir.0, false, false, false);
    let mut again = BackgroundRuns::new(dir.0.join("claude-background.json"), &reopened_host);
    assert_eq!(again.resume(), ["ad39859a"]);
    assert_eq!(again.list()[0].account.as_deref(), Some(ACCOUNT));
    assert!(named_account_in_use(&dir.0, ACCOUNT), "ordinary receipt lost; the journal protects the exact named account");
    assert_eq!(reopened_host.ran.get(), 0, "reopening never starts another detached run");
}

#[test]
fn an_unclear_launch_never_retries_under_the_same_account_even_after_reopening() {
    let dir = Scratch::new();
    let first = host(&dir.0, false, false, true);
    let file = dir.0.join("claude-background.json");
    assert!(matches!(BackgroundRuns::new(file.clone(), &first).start(request(&dir.0)), StartBackgroundOutcome::Refused {..}));
    assert_eq!(first.ran.get(), 1);
    let second = host(&dir.0, false, false, false);
    let mut again = BackgroundRuns::new(file, &second);
    assert!(matches!(again.start(request(&dir.0)), StartBackgroundOutcome::Refused {..}));
    assert_eq!(second.ran.get(), 0);
    assert!(named_account_in_use(&dir.0, ACCOUNT), "an ambiguous launch protects its account");
    assert!(!named_account_in_use(&dir.0, "account_00000000000000000000000000000002"));
}

#[test]
fn only_a_complete_provider_list_for_the_same_account_can_release_a_known_detached_run() {
    let dir = Scratch::new();
    let host = host(&dir.0, false, false, false);
    let mut runs = BackgroundRuns::new(dir.0.join("claude-background.json"), &host);
    assert!(matches!(runs.start(request(&dir.0)), StartBackgroundOutcome::Started(_)));
    assert!(named_account_in_use(&dir.0, ACCOUNT));
    let other = "account_00000000000000000000000000000002";
    assert!(!named_account_in_use(&dir.0, other));
    let PollStart::Ask(ask) = runs.begin_poll() else { panic!("a known receipt is watched") };
    assert_eq!(ask.accounts, vec![Some(ACCOUNT.into())]);
    let incomplete = ClaudeCliOutput { code: 0, stdout: r#"[{"kind":"background"}]"#.into(), stderr: String::new() };
    assert!(runs.finish_poll(&[incomplete]).is_err(), "missing IDs cannot establish absence");
    assert!(named_account_in_use(&dir.0, ACCOUNT));
    let PollStart::Ask(_) = runs.begin_poll() else { panic!("still watched") };
    let complete = ClaudeCliOutput { code: 0, stdout: "[]".into(), stderr: String::new() };
    runs.finish_poll(&[complete]).unwrap();
    assert!(!named_account_in_use(&dir.0, ACCOUNT), "a definite same-account absence ends the run");
    fs::write(dir.0.join("claude-background.json"), "not readable JSON").unwrap();
    assert!(named_account_in_use(&dir.0, ACCOUNT), "an unreadable list is not an empty one");
    assert!(named_account_in_use(&dir.0, other));
}

#[test]
fn a_short_provider_id_shared_by_two_accounts_never_selects_one_for_stop_or_dismiss() {
    let dir = Scratch::new();
    let file = dir.0.join("claude-background.json");
    let host = host(&dir.0, false, false, false);
    let row = |account| json!({"id":"ad39859a","account":account,"folder":dir.0,"prompt":"Read it.",
        "startedAt":"2026-10-06T22:00:00.000Z","state":"done"});
    fs::write(&file, json!([row(ACCOUNT), row("account_00000000000000000000000000000002")]).to_string()).unwrap();
    let mut runs = BackgroundRuns::new(file, &host);
    assert!(!runs.stop("ad39859a"));
    assert!(!runs.dismiss("ad39859a"));
    assert_eq!(host.ran.get(), 0);
    assert_eq!(runs.list().len(), 2);
}

#[test]
fn an_old_named_run_whose_folder_is_gone_is_not_proof_of_a_released_account() {
    let dir = Scratch::new();
    let file = dir.0.join("claude-background.json");
    let host = host(&dir.0, false, false, false);
    fs::write(&file, json!([{"id":"ad39859a","account":ACCOUNT,"folder":dir.0.join("gone"),
        "prompt":"Read it.","startedAt":"2026-10-06T22:00:00.000Z","state":"working"}]).to_string()).unwrap();
    let mut runs = BackgroundRuns::new(file, &host);
    assert_eq!(runs.resume(), ["ad39859a"]);
    assert!(matches!(runs.begin_poll(), PollStart::Done(_)));
    assert!(named_account_in_use(&dir.0, ACCOUNT), "a missing folder is not a definite Claude answer");
    assert!(!runs.dismiss("ad39859a"), "do not erase the only account protection");
}

#[test]
fn a_native_program_that_cannot_be_spawned_does_not_reserve_an_unclear_launch() {
    let dir = Scratch::new();
    let store = crate::store::Store::new(dir.0.join("native"), dir.0.join("electron")).unwrap();
    let missing = dir.0.join("no-such-background-executable");
    let mut runs = crate::native::background_runs_for_with_program(
        &store, missing.to_str().unwrap(), vec![], vec![],
    );
    let mut job = request(&dir.0);
    job.account = None;
    let StartBackgroundOutcome::Refused { message: first, needs_trust: false } = runs.start(job.clone()) else {
        panic!("the missing executable must refuse before spawn");
    };
    assert!(first.starts_with("Claude Code did not start it in the background: "));
    assert!(runs.save_problem().is_none(), "no detached child could exist");
    let StartBackgroundOutcome::Refused { message: retry, needs_trust: false } = runs.start(job) else {
        panic!("retrying a definite pre-spawn refusal must reach the same local failure");
    };
    assert_eq!(first, retry);
}

#[test]
fn a_definite_pre_spawn_refusal_releases_the_named_pending_launch_for_retry() {
    struct PreSpawn {
        calls: Cell<usize>,
        root: PathBuf,
    }
    impl BackgroundHost for &PreSpawn {
        fn run_claude(&self, _: &[String], _: &Path, _: Option<&str>) -> ClaudeCliOutput {
            panic!("starting must use the typed pre-spawn seam");
        }
        fn start_claude(&self, _: &[String], _: &Path, account: Option<&str>) -> Result<ClaudeCliOutput, String> {
            assert_eq!(account, Some(ACCOUNT));
            assert!(pending_path(&self.root).is_file(), "reserve the receipt before attempting spawn");
            self.calls.set(self.calls.get()+1);
            if self.calls.get() == 1 {
                Err("The executable could not be opened.".into())
            } else {
                Ok(ClaudeCliOutput { code: 0, stdout: "backgrounded · ad39859a".into(), stderr: String::new() })
            }
        }
        fn session_of(&self, _: &str, _: Option<&str>) -> Option<String> { None }
        fn bring_in(&self, _: &BackgroundRun) -> BringInOutcome { panic!("not watching yet") }
    }
    let dir = Scratch::new();
    let host = PreSpawn { calls: Cell::new(0), root: dir.0.clone() };
    let file = dir.0.join("claude-background.json");
    let mut runs = BackgroundRuns::new(file.clone(), &host);
    assert!(matches!(runs.start(request(&dir.0)), StartBackgroundOutcome::Refused { needs_trust: false, .. }));
    assert!(!pending_path(&dir.0).exists());
    assert!(!named_account_in_use(&dir.0, ACCOUNT));
    let mut again = BackgroundRuns::new(file, &host);
    assert!(matches!(again.start(request(&dir.0)), StartBackgroundOutcome::Started(_)));
    assert_eq!(host.calls.get(), 2);
    assert!(named_account_in_use(&dir.0, ACCOUNT));
}

#[cfg(unix)]
#[test]
fn an_actual_nonzero_cli_exit_without_an_id_releases_the_reservation() {
    // claude-background-runs.ts:187–198 returns the actual refusal and
    // permits the person to try again. This synthetic child really exits 9.
    let dir = Scratch::new();
    let store = crate::store::Store::new(dir.0.join("native"), dir.0.join("electron")).unwrap();
    let mut service = crate::native::background_runs_for_with_program(&store, "/bin/sh",
        vec!["-c".into(), "printf 'fixture refused\\n' >&2; exit 9".into(), "fixture".into()], vec![]);
    let mut job = request(&dir.0);
    job.account = None;
    let StartBackgroundOutcome::Refused { message, needs_trust: false } = service.start(job.clone()) else {
        panic!("actual nonzero exit was not a refusal");
    };
    assert_eq!(message, "Claude Code did not start it in the background: fixture refused");
    assert!(service.save_problem().is_none(), "a returned nonzero status without an ID is not an unclear launch");
    let StartBackgroundOutcome::Refused { message: again, needs_trust: false } = service.start(job) else { panic!("retry") };
    assert_eq!(again, message, "the retry reaches the CLI instead of an unrecoverable reservation");
}

#[test]
fn an_unclear_reservation_can_be_cleared_by_one_complete_same_account_list_before_retrying() {
    struct Reconcile {
        launches: Cell<usize>, looks: Cell<usize>, folder: PathBuf, now: Cell<&'static str>,
    }
    impl BackgroundHost for &Reconcile {
        fn run_claude(&self, args: &[String], cwd: &Path, account: Option<&str>) -> ClaudeCliOutput {
            assert_eq!(account, Some(ACCOUNT));
            assert_eq!(cwd, self.folder);
            if args == ["agents", "--json", "--all"] {
                self.looks.set(self.looks.get()+1);
                return ClaudeCliOutput { code: 0, stdout: "[]".into(), stderr: String::new() };
            }
            assert_eq!(args.first().map(String::as_str), Some("--bg"));
            self.launches.set(self.launches.get()+1);
            ClaudeCliOutput { code: 0, stdout: if self.launches.get() == 1 { String::new() } else { "backgrounded · ad39859a".into() },
                stderr: String::new() }
        }
        fn session_of(&self, _: &str, _: Option<&str>) -> Option<String> { None }
        fn bring_in(&self, _: &BackgroundRun) -> BringInOutcome { BringInOutcome::Refused("fixture".into()) }
        fn now_iso(&self) -> String { self.now.get().into() }
    }
    let dir = Scratch::new();
    let path = dir.0.join("claude-background.json");
    let host = Reconcile { launches: Cell::new(0), looks: Cell::new(0), folder: dir.0.clone(), now: Cell::new("2026-10-06T22:00:00.000Z") };
    let mut runs = BackgroundRuns::new(path.clone(), &host);
    assert!(matches!(runs.start(request(&dir.0)), StartBackgroundOutcome::Refused { .. }));
    assert_eq!(host.launches.get(), 1);
    assert_eq!(host.looks.get(), 0, "no timer or extra launch-time probe");
    // Pressed again at once: Claude may not list that run yet, so an empty list does not say it never began.
    host.now.set("2026-10-06T22:00:02.000Z");
    assert!(matches!(BackgroundRuns::new(path.clone(), &host).start(request(&dir.0)), StartBackgroundOutcome::Refused { .. }));
    assert_eq!((host.looks.get(), host.launches.get()), (1, 1), "nothing is sent again");
    host.now.set("2026-10-06T22:01:00.000Z");
    let mut again = BackgroundRuns::new(path, &host);
    assert!(matches!(again.start(request(&dir.0)), StartBackgroundOutcome::Started(_)));
    assert_eq!(host.looks.get(), 2);
    assert_eq!(host.launches.get(), 2);
}

#[test]
fn a_malformed_unrelated_row_does_not_hide_the_known_ended_run() {
    // Electron claude-background.ts:79–82 skips malformed rows, not the
    // valid row that reports this run's end.
    let dir = Scratch::new();
    let host = host(&dir.0, false, false, false);
    let mut runs = BackgroundRuns::new(dir.0.join("claude-background.json"), &host);
    assert!(matches!(runs.start(request(&dir.0)), StartBackgroundOutcome::Started(_)));
    let PollStart::Ask(_) = runs.begin_poll() else { panic!("watching") };
    let partial = ClaudeCliOutput { code: 0,
        stdout: r#"[null,{"kind":"bad-kind"},{"id":"ad39859a","kind":"background","state":"done"}]"#.into(),
        stderr: String::new() };
    runs.finish_poll(&[partial]).expect("the exact matching ended run is not hidden");
    assert_eq!(runs.list()[0].state, BackgroundState::Done);
    assert!(!named_account_in_use(&dir.0, ACCOUNT));
}

#[cfg(unix)]
#[test]
fn a_child_lost_to_a_signal_is_not_a_returned_nonzero_exit() {
    let dir = Scratch::new();
    let store = crate::store::Store::new(dir.0.join("native"), dir.0.join("electron")).unwrap();
    let mut service = crate::native::background_runs_for_with_program(&store, "/bin/sh",
        vec!["-c".into(), "kill -TERM $$".into(), "fixture".into()], vec![]);
    let mut job = request(&dir.0);
    job.account = None;
    assert!(matches!(service.start(job), StartBackgroundOutcome::Refused { .. }));
    assert!(service.save_problem().is_some(), "a signal has no normal exit status");
    let default = store.root().join("claude-background.launches").join(format!("{:x}", Sha256::digest(b""))).join("pending.json");
    assert!(default.is_file());
}

#[test]
fn an_unidentified_candidate_or_incomplete_listing_never_authorizes_a_second_send() {
    use std::cell::RefCell;
    struct Reconcile {
        launches: Cell<usize>, looks: Cell<usize>, list: RefCell<String>,
    }
    impl BackgroundHost for &Reconcile {
        fn run_claude(&self, args: &[String], _: &Path, account: Option<&str>) -> ClaudeCliOutput {
            assert_eq!(account, Some(ACCOUNT));
            if args == ["agents", "--json", "--all"] {
                self.looks.set(self.looks.get()+1);
                return ClaudeCliOutput { code: 0, stdout: self.list.borrow().clone(), stderr: String::new() };
            }
            self.launches.set(self.launches.get()+1);
            ClaudeCliOutput { code: 0, stdout: if self.launches.get()==1 { String::new() } else { "backgrounded · ad39859a".into() },
                stderr: String::new() }
        }
        fn session_of(&self, _: &str, _: Option<&str>) -> Option<String> { None }
        fn bring_in(&self, _: &BackgroundRun) -> BringInOutcome { BringInOutcome::Refused("fixture".into()) }
        fn now_iso(&self) -> String { if self.launches.get() == 0 { "2026-10-06T22:00:00.000Z" } else { "2026-10-06T22:02:00.000Z" }.into() }
    }
    let dir = Scratch::new();
    let folder = dir.0.canonicalize().unwrap();
    let file = dir.0.join("claude-background.json");
    let other = "account_00000000000000000000000000000002";
    let row = |account| json!({"id":"deadbeef","account":account,"folder":folder,"prompt":"Read it.",
        "startedAt":"2026-10-06T22:01:00.000Z","state":"done"});
    // The same short ID on another sign-in is not a receipt for this account.
    fs::write(&file, json!([row(other)]).to_string()).unwrap();
    let host = Reconcile { launches: Cell::new(0), looks: Cell::new(0), list: RefCell::new("[]".into()) };
    assert!(matches!(BackgroundRuns::new(file.clone(), &host).start(request(&folder)), StartBackgroundOutcome::Refused { .. }));
    let candidate = json!({"id":"deadbeef","kind":"background","cwd":folder,
        "startedAt":"2026-10-06T22:01:00.000Z","state":"done"});
    // An ended run is still a possible accepted send, not evidence nothing started.
    for answer in [json!([candidate]), json!([{"id":"deadbeef","kind":"background","state":"working"}]),
        json!([{"kind":"new-kind","id":"deadbeef"}])] {
        *host.list.borrow_mut() = answer.to_string();
        let mut again = BackgroundRuns::new(file.clone(), &host);
        assert!(matches!(again.start(request(&folder)), StartBackgroundOutcome::Refused { .. }));
        assert_eq!(host.launches.get(), 1, "never dispatch while a candidate or incomplete row exists");
        assert!(named_account_in_use(&dir.0, ACCOUNT));
    }
    assert_eq!(host.looks.get(), 3, "each press asks once, no extra probe");
    // A short ID reused by this account cannot hide a new candidate either:
    // the older receipt predates the pending launch, the provider row does not.
    let mut old = row(ACCOUNT);
    old["startedAt"] = json!("2026-10-06T21:00:00.000Z");
    fs::write(&file, json!([old]).to_string()).unwrap();
    *host.list.borrow_mut() = json!([{"id":"deadbeef","kind":"background","cwd":folder,
        "startedAt":"2026-10-06T22:01:00.000Z","state":"done"}]).to_string();
    assert!(matches!(BackgroundRuns::new(file.clone(), &host).start(request(&folder)), StartBackgroundOutcome::Refused { .. }));
    assert_eq!(host.launches.get(), 1);
    // Only a receipt for the same exact provider ID AND exact sign-in
    // allows this candidate to be excluded from the new-unknown test.
    fs::write(&file, json!([row(ACCOUNT)]).to_string()).unwrap();
    *host.list.borrow_mut() = json!([{"id":"deadbeef","kind":"background","cwd":folder,
        "startedAt":"2026-10-06T22:01:00.000Z","state":"done"},
        {"pid":4321,"kind":"interactive","cwd":folder,"startedAt":"2026-10-06T22:01:00.000Z",
            "sessionId":"s-2","name":"mine","status":"idle"}]).to_string();
    let mut again = BackgroundRuns::new(file, &host);
    assert!(matches!(again.start(request(&folder)), StartBackgroundOutcome::Started(_)));
    assert_eq!(host.looks.get(), 5);
    assert_eq!(host.launches.get(), 2);
}

#[test]
fn job254_an_old_run_in_a_gone_folder_cannot_be_the_unidentified_launch() {
    use std::cell::RefCell;
    struct Reconcile { launches: Cell<usize>, list: RefCell<String> }
    impl BackgroundHost for &Reconcile {
        fn run_claude(&self, args: &[String], _: &Path, account: Option<&str>) -> ClaudeCliOutput {
            assert_eq!(account, Some(ACCOUNT));
            if args == ["agents", "--json", "--all"] {
                return ClaudeCliOutput { code: 0, stdout: self.list.borrow().clone(), stderr: String::new() };
            }
            assert_eq!(args.first().map(String::as_str), Some("--bg"));
            self.launches.set(self.launches.get()+1);
            ClaudeCliOutput { code: 0, stdout: if self.launches.get()==1 { String::new() } else { "backgrounded · ad39859a".into() }, stderr: String::new() }
        }
        fn session_of(&self, _: &str, _: Option<&str>) -> Option<String> { None }
        fn bring_in(&self, _: &BackgroundRun) -> BringInOutcome { BringInOutcome::Refused("fixture".into()) }
        fn now_iso(&self) -> String { if self.launches.get()==0 {"2026-10-06T22:00:00.000Z"}else{"2026-10-06T22:02:00.000Z"}.into() }
    }
    let dir=Scratch::new();
    let folder=dir.0.canonicalize().unwrap();
    let file=dir.0.join("claude-background.json");
    let host=Reconcile { launches: Cell::new(0), list: RefCell::new("[]".into()) };
    assert!(matches!(BackgroundRuns::new(file.clone(),&host).start(request(&folder)),StartBackgroundOutcome::Refused{..}));
    let row=|time:Value| json!([{"kind":"background","id":"deadbeef","cwd":folder.join("gone"),"startedAt":time,"state":"done"}]);
    for time in [Value::Null,json!("2026-10-06T21:59:30Z")] {
        *host.list.borrow_mut()=row(time).to_string();
        assert!(matches!(BackgroundRuns::new(file.clone(),&host).start(request(&folder)),StartBackgroundOutcome::Refused{..}));
        assert_eq!(host.launches.get(),1,"a possible earlier launch remains unknown");
    }
    *host.list.borrow_mut()=row(json!("2026-10-06T21:58:00Z")).to_string();
    assert!(matches!(BackgroundRuns::new(file,&host).start(request(&folder)),StartBackgroundOutcome::Started(_)));
    assert_eq!(host.launches.get(),2);
}

#[test]
fn a_reconciled_reservation_followed_by_a_definite_refusal_clears_only_the_old_warning() {
    struct RefusalAfterLook { starts: Cell<usize> }
    impl BackgroundHost for &RefusalAfterLook {
        fn run_claude(&self, args: &[String], _: &Path, account: Option<&str>) -> ClaudeCliOutput {
            assert_eq!(args, ["agents", "--json", "--all"]);
            assert_eq!(account, Some(ACCOUNT));
            ClaudeCliOutput { code: 0, stdout: "[]".into(), stderr: String::new() }
        }
        fn start_observation(&self, _: &[String], _: &Path, _: Option<&str>) -> Result<BackgroundLaunchAnswer, String> {
            self.starts.set(self.starts.get()+1);
            if self.starts.get() == 1 {
                Ok(BackgroundLaunchAnswer { output: ClaudeCliOutput { code: 0, stdout: String::new(), stderr: String::new() }, returned: true })
            } else {
                Err("fixture local refusal".into())
            }
        }
        fn session_of(&self, _: &str, _: Option<&str>) -> Option<String> { None }
        fn bring_in(&self, _: &BackgroundRun) -> BringInOutcome { BringInOutcome::Refused("fixture".into()) }
        fn now_iso(&self) -> String { if self.starts.get() == 0 { "2026-10-06T22:00:00.000Z" } else { "2026-10-06T22:02:00.000Z" }.into() }
    }
    let dir = Scratch::new();
    let host = RefusalAfterLook { starts: Cell::new(0) };
    let file = dir.0.join("claude-background.json");
    let mut runs = BackgroundRuns::new(file.clone(), &host);
    assert!(matches!(runs.start(request(&dir.0)), StartBackgroundOutcome::Refused { .. }));
    assert_eq!(runs.save_problem(), Some(journal::UNCLEAR));
    assert!(matches!(runs.start(request(&dir.0)), StartBackgroundOutcome::Refused { .. }));
    assert!(runs.save_problem().is_none());
    assert!(!pending_path(&dir.0).exists());

    // An independent save warning must survive a definite refusal.
    runs.save_problem = Some(SAVE_PROBLEM);
    assert!(matches!(runs.start(request(&dir.0)), StartBackgroundOutcome::Refused { .. }));
    assert_eq!(runs.save_problem(), Some(SAVE_PROBLEM));
}

/// A press right after an unclear start: Claude may not list that run yet, or may put its start a moment before ours.
#[test]
fn a_run_only_just_asked_for_is_not_called_absent_and_an_earlier_start_time_is_still_it() {
    let dir = Scratch::new();
    let folder = dir.0.canonicalize().unwrap();
    let file = dir.0.join("claude-background.json");
    let pending = BackgroundRun::from_json(&json!({"id":"000000","account":ACCOUNT,"folder":folder,"prompt":"Read it.",
        "startedAt":"2026-10-06T22:00:00.400Z","state":"working"})).unwrap();
    let says = |list: serde_json::Value, now: &str| journal::proves_no_unidentified_launch(&file, &pending, now,
        &ClaudeCliOutput { code: 0, stdout: list.to_string(), stderr: String::new() });
    assert!(!says(json!([]), "2026-10-06T22:00:02.000Z"), "two seconds later it may not be listed yet");
    assert!(!says(json!([]), "2026-10-06T21:59:00.000Z"), "a clock set back proves nothing");
    assert!(says(json!([]), "2026-10-06T22:00:31.000Z"), "half a minute later an empty list is an answer");
    let row = |at: &str| json!([{"id":"deadbeef","kind":"background","cwd":folder,"startedAt":at,"state":"working"}]);
    assert!(!says(row("2026-10-06T22:00:00Z"), "2026-10-06T22:02:00.000Z"), "rounded down to the second, it is still that launch");
    assert!(says(row("2026-10-06T21:58:00Z"), "2026-10-06T22:02:00.000Z"), "a run from well before it is another one");
}

/// Claude's list is read with the journal let go, so another window may answer for the same reservation meanwhile. What
/// it wrote is not this look's to clear, and no second launch is made on the strength of it.
#[test]
fn a_reservation_that_changes_while_claude_is_asked_is_left_alone_and_refuses_the_send() {
    let dir = Scratch::new();
    let file = dir.0.join("claude-background.json");
    let run = |id: &str, prompt: &str| BackgroundRun::from_json(&json!({"id":id,"account":ACCOUNT,"folder":dir.0,"prompt":prompt,
        "startedAt":"2026-10-06T22:00:00.400Z","state":"working"})).unwrap();
    drop(journal::Admission::begin(&file, &run("000000", "Read it."), |_| panic!("nothing was reserved before")).unwrap());
    let path = pending_path(&dir.0);
    let known = json!({"run": run("ad39859a", "Read it.").to_json(), "idKnown": true});
    let asked = journal::Admission::begin(&file, &run("000000", "Write it."), |earlier| {
        assert_eq!(earlier.id, "000000");
        fs::write(&path, known.to_string()).unwrap();
        true
    });
    assert_eq!(asked.err().as_deref(), Some(journal::UNCLEAR));
    let kept: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(kept, known, "the receipt the other window wrote is still there");
}
