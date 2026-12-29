//! Electron's an-added-account-has-only-its-own-home.test.ts (the account store's cases) and
//! an-account-sign-in-belongs-to-its-agent.test.ts, against scratch folders and a sign-in that the test answers.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

type Done = Box<dyn FnOnce(bool) + Send>;

#[derive(Default)]
struct Sign {
    started: Mutex<Vec<(Agent, PathBuf, Vec<(&'static str, String)>)>>,
    dones: Mutex<Vec<Done>>,
    cancelled: Arc<AtomicBool>,
    fails: bool,
}

fn scratch() -> Scratch {
    let root = std::env::temp_dir().join(format!("locust-accounts-{}-{}", std::process::id(), crate::invariants::unique_nanos()));
    std::fs::create_dir_all(&root).unwrap();
    Scratch(root)
}

fn accounts_with(data: &Path, sign: Arc<Sign>, refusal: Arc<Mutex<Option<String>>>, busy: Arc<AtomicBool>) -> Accounts {
    let login: Arc<Login> = Arc::new(move |agent: Agent, home: &Path, env: &[(&'static str, String)], done: Done| {
        if sign.fails {
            return Err("spawn failed with a token-shaped secret".into());
        }
        sign.started.lock().unwrap().push((agent, home.to_path_buf(), env.to_vec()));
        sign.dones.lock().unwrap().push(done);
        let cancelled = sign.cancelled.clone();
        Ok(Box::new(move || cancelled.store(true, Ordering::SeqCst)) as Cancel)
    });
    Accounts::new(data, login, Box::new(move || refusal.lock().unwrap().clone()), Box::new(move |_, _| busy.load(Ordering::SeqCst)))
}

fn accounts(data: &Path) -> (Accounts, Arc<Sign>) {
    let sign = Arc::new(Sign::default());
    (accounts_with(data, sign.clone(), Arc::default(), Arc::default()), sign)
}

#[test]
fn keeps_the_exact_launch_and_environment_when_no_account_is_chosen() {
    let s = scratch();
    let (accounts, _) = accounts(&s.0);
    assert_eq!(accounts.launch_env("claude", None).unwrap(), vec![]);
    assert_eq!(accounts.launch_env("codex", None).unwrap(), vec![]);
}

#[test]
fn gives_each_supported_agent_and_account_a_separate_home_under_locust_data() {
    let s = scratch();
    let (accounts, _) = accounts(&s.0);
    let work = accounts.add("claude", "  Work  ").unwrap();
    let home = accounts.add("claude", "Home").unwrap();
    let codex = accounts.add("codex", "Team").unwrap();
    assert_eq!(work.name, "Work");
    assert!(is_account_id(&work.id) && is_account_id(&codex.id));
    let dirs: HashSet<PathBuf> = [&work, &home, &codex].iter().map(|a| accounts.home_for(&a.id)).collect();
    assert_eq!(dirs.len(), 3);
    for dir in &dirs {
        assert!(dir.is_dir() && dir.starts_with(s.0.join(FOLDER)));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(dir).unwrap().permissions().mode() & 0o777, 0o700);
        }
    }
    let claude_env = accounts.launch_env("claude", Some(&work.id)).unwrap();
    assert!(claude_env.contains(&("CLAUDE_CONFIG_DIR", accounts.home_for(&work.id).to_string_lossy().into_owned())));
    assert!(claude_env.contains(&("ANTHROPIC_API_KEY", String::new())) && claude_env.contains(&("CLAUDE_CODE_OAUTH_TOKEN", String::new())));
    let codex_env = accounts.launch_env("codex", Some(&codex.id)).unwrap();
    assert!(codex_env.contains(&("CODEX_HOME", accounts.home_for(&codex.id).to_string_lossy().into_owned())));
    assert!(codex_env.contains(&("OPENAI_API_KEY", String::new())));
    assert_eq!(accounts.launch_env("codex", Some(&work.id)), Err(OTHER_AGENT.into()));
    assert_eq!(accounts.add("opencode", "x").unwrap_err(), NOT_SUPPORTED);
    for bad in ["", "   ", &"x".repeat(81), "line\nbreak"] {
        assert_eq!(accounts.add("claude", bad).unwrap_err(), NAME_IT);
    }
    // The list survives a restart, names and states only.
    let list = std::fs::read_to_string(s.0.join(FOLDER).join(LIST)).unwrap();
    assert!(list.contains("\"Work\"") && !list.contains("CLAUDE_CONFIG_DIR"));
    let (again, _) = super::tests::accounts(&s.0);
    assert_eq!(again.list().unwrap().len(), 3);
}

#[test]
fn never_reads_copies_or_prints_a_credential_file_while_managing_accounts() {
    let s = scratch();
    let (accounts, _) = accounts(&s.0);
    let a = accounts.add("claude", "Work").unwrap();
    let secret = accounts.home_for(&a.id).join(".credentials.json");
    std::fs::write(&secret, "SECRET-TOKEN-VALUE").unwrap();
    accounts.rename(&a.id, "Renamed").unwrap();
    let listed = format!("{:?}", accounts.list().unwrap());
    assert!(!listed.contains("SECRET-TOKEN-VALUE"));
    let saved = std::fs::read_to_string(s.0.join(FOLDER).join(LIST)).unwrap();
    assert!(!saved.contains("SECRET-TOKEN-VALUE") && saved.contains("Renamed"));
    assert_eq!(std::fs::read_to_string(&secret).unwrap(), "SECRET-TOKEN-VALUE");
}

#[test]
fn removes_only_the_home_locust_made_and_refuses_a_link_pointing_elsewhere() {
    let s = scratch();
    let (accounts, _) = accounts(&s.0);
    let a = accounts.add("codex", "Work").unwrap();
    let b = accounts.add("codex", "Other").unwrap();
    accounts.remove(&a.id).unwrap();
    assert!(!accounts.home_for(&a.id).exists());
    assert_eq!(accounts.list().unwrap().iter().map(|x| x.id.clone()).collect::<Vec<_>>(), vec![b.id.clone()]);
    assert_eq!(accounts.launch_env("codex", Some(&a.id)), Err(REMOVED.into()));
    // A home swapped for a link to somewhere else: nothing there is touched.
    // Creating symlinks without elevation is Unix-only.
    #[cfg(unix)]
    {
        let elsewhere = s.0.join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::write(elsewhere.join("keep.txt"), "mine").unwrap();
        std::fs::remove_dir_all(accounts.home_for(&b.id)).unwrap();
        std::os::unix::fs::symlink(&elsewhere, accounts.home_for(&b.id)).unwrap();
        assert_eq!(accounts.remove(&b.id), Err(MOVED.into()));
        assert_eq!(accounts.launch_env("codex", Some(&b.id)), Err(MOVED.into()));
        assert!(elsewhere.join("keep.txt").exists());
        assert_eq!(accounts.list().unwrap().len(), 1);
    }
}

#[test]
fn tracks_waiting_success_cancellation_and_interrupted_sign_ins() {
    let s = scratch();
    let (accounts, sign) = accounts(&s.0);
    let a = accounts.add("claude", "Work").unwrap();
    accounts.login(&a.id).unwrap();
    let state = |acc: &Accounts| acc.list().unwrap()[0].state;
    assert_eq!(state(&accounts), AccountState::Waiting);
    let (agent, home, env) = sign.started.lock().unwrap()[0].clone();
    assert_eq!((agent, home.clone()), (Agent::Claude, accounts.home_for(&a.id)));
    assert!(env.contains(&("CLAUDE_CONFIG_DIR", home.to_string_lossy().into_owned())));
    // Pressing again while it waits starts nothing more; a run cannot use the account until it ends.
    accounts.login(&a.id).unwrap();
    assert_eq!(sign.started.lock().unwrap().len(), 1);
    assert_eq!(accounts.launch_env("claude", Some(&a.id)), Err(IN_PROGRESS.into()));
    (sign.dones.lock().unwrap().remove(0))(true);
    assert_eq!(state(&accounts), AccountState::Ready);
    assert!(accounts.launch_env("claude", Some(&a.id)).is_ok());

    // Cancelled: stopped, failed, and its late answer changes nothing.
    accounts.login(&a.id).unwrap();
    accounts.cancel(&a.id).unwrap();
    assert!(sign.cancelled.load(Ordering::SeqCst));
    assert_eq!(state(&accounts), AccountState::Failed);
    (sign.dones.lock().unwrap().remove(0))(true);
    assert_eq!(state(&accounts), AccountState::Failed);

    // Interrupted: a sign-in left waiting when Locust ended reads as failed.
    accounts.login(&a.id).unwrap();
    let (later, _) = super::tests::accounts(&s.0);
    assert_eq!(state(&later), AccountState::Failed);
}

// Electron agent-accounts.ts:142 disposes the owner's pending sign-ins on quit.
#[test]
fn closing_the_owner_stops_a_pending_sign_in_and_ignores_its_late_success() {
    let s = scratch();
    let (accounts, sign) = accounts(&s.0);
    let a = accounts.add("codex", "Work").unwrap();
    accounts.login(&a.id).unwrap();
    accounts.dispose();
    assert!(sign.cancelled.load(Ordering::SeqCst));
    (sign.dones.lock().unwrap().remove(0))(true);
    assert_eq!(accounts.list().unwrap()[0].state, AccountState::Failed);
    assert!(accounts.login(&a.id).is_err(), "closing cannot start another sign-in");
    assert_eq!(sign.started.lock().unwrap().len(), 1);
}

#[test]
fn closing_the_owner_also_cancels_a_sign_in_handle_returned_after_quit() {
    use std::sync::mpsc;
    let s = scratch();
    let (entered, in_start) = mpsc::channel();
    let (release, held) = mpsc::channel();
    let held = Mutex::new(held);
    let cancelled = Arc::new(AtomicBool::new(false));
    let cancelled_by_login = cancelled.clone();
    let login: Arc<Login> = Arc::new(move |_, _, _, done: Done| {
        entered.send(done).unwrap();
        held.lock().unwrap().recv_timeout(crate::load_waits::UNDER_LOAD).unwrap();
        let cancelled = cancelled_by_login.clone();
        Ok(Box::new(move || cancelled.store(true, Ordering::SeqCst)) as Cancel)
    });
    let accounts = Accounts::new(&s.0, login, Box::new(|| None), Box::new(|_, _| false));
    let a = accounts.add("codex", "Work").unwrap();
    std::thread::scope(|threads| {
        let worker = threads.spawn(|| accounts.login(&a.id));
        let done = in_start.recv_timeout(crate::load_waits::UNDER_LOAD).unwrap();
        accounts.dispose();
        let before = accounts.wait_for_closed_changes(std::time::Duration::ZERO);
        // Let the opening job hand back its process handle only now.
        release.send(()).unwrap();
        let _ = worker.join().unwrap();
        let after = accounts.wait_for_closed_changes(std::time::Duration::ZERO);
        done(true);
        assert!(!before, "a clean quit cannot be confirmed while the child handle is outstanding");
        assert!(after, "after the late handle was cancelled, quit can be confirmed");
    });
    assert!(cancelled.load(Ordering::SeqCst), "a handle that arrived after dispose must be cancelled");
    assert_eq!(accounts.list().unwrap()[0].state, AccountState::Failed);
    assert!(accounts.for_new("codex").unwrap().is_none());
}

#[test]
fn a_sign_in_that_cannot_start_says_so_without_the_agents_own_words() {
    let s = scratch();
    let sign = Arc::new(Sign { fails: true, ..Default::default() });
    let accounts = accounts_with(&s.0, sign, Arc::default(), Arc::default());
    let a = accounts.add("codex", "Work").unwrap();
    assert_eq!(accounts.login(&a.id), Err(NO_SIGN_IN.into()));
    assert_eq!(accounts.list().unwrap()[0].state, AccountState::Failed);
}

#[test]
fn the_accounts_policy_holds_adding_signing_in_and_launching_and_still_allows_removal() {
    let s = scratch();
    let refusal = Arc::new(Mutex::new(None));
    let accounts = accounts_with(&s.0, Arc::default(), refusal.clone(), Arc::default());
    let a = accounts.add("claude", "Work").unwrap();
    *refusal.lock().unwrap() = Some("Added accounts are off.".into());
    assert_eq!(accounts.add("claude", "Another").unwrap_err(), "Added accounts are off.");
    assert_eq!(accounts.login(&a.id), Err("Added accounts are off.".into()));
    assert_eq!(accounts.launch_env("claude", Some(&a.id)), Err("Added accounts are off.".into()));
    assert_eq!(accounts.rename(&a.id, "x"), Err("Added accounts are off.".into()));
    // Without an account nothing is refused.
    assert_eq!(accounts.launch_env("claude", None), Ok(vec![]));
    accounts.remove(&a.id).unwrap();
}

#[test]
fn refuses_removal_or_a_new_sign_in_while_the_account_is_in_use() {
    let s = scratch();
    let busy = Arc::new(AtomicBool::new(false));
    let accounts = accounts_with(&s.0, Arc::default(), Arc::default(), busy.clone());
    let a = accounts.add("codex", "Work").unwrap();
    busy.store(true, Ordering::SeqCst);
    assert_eq!(accounts.remove(&a.id), Err(BUSY_REMOVE.into()));
    assert_eq!(accounts.login(&a.id), Err(BUSY_LOGIN.into()));
    assert!(accounts.home_for(&a.id).exists());
}

#[test]
fn keeps_usage_separate_for_each_account_and_reads_the_account_a_route_names() {
    let id = "account_0123456789abcdef0123456789abcdef";
    assert_eq!(usage_key("codex", None), "codex");
    assert_eq!(usage_key("codex", Some(id)), format!("codex:{id}"));
    assert_eq!(account_from_route(&format!("codex-gpt-5-account:{id}")), Some(id));
    assert_eq!(account_from_route("codex-gpt-5"), None);
    assert_eq!(account_from_route("codex-account:account_xyz"), None);
    assert!(!is_account_id("account_0123456789ABCDEF0123456789abcdef"));
}

#[test]
fn an_unreadable_list_changes_no_account() {
    let s = scratch();
    std::fs::create_dir_all(s.0.join(FOLDER)).unwrap();
    std::fs::write(s.0.join(FOLDER).join(LIST), "{not a list").unwrap();
    let (accounts, _) = accounts(&s.0);
    assert_eq!(accounts.list(), Err(UNREADABLE.into()));
    assert_eq!(accounts.add("claude", "Work").unwrap_err(), UNREADABLE);
    assert_eq!(std::fs::read_to_string(s.0.join(FOLDER).join(LIST)).unwrap(), "{not a list");
}

// An isolated copy of the actual harness captures inherited streams without changing process-wide descriptors.
#[cfg(unix)]
fn an_isolated_login_observes_no_process_output(test: &str) -> bool {
    const CHILD: &str = "LOCUST_TEST_LOGIN_PROBE_CHILD";
    if std::env::var_os(CHILD).is_some() {
        return false;
    }
    let check = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test, "--nocapture"])
        .env(CHILD, "1")
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&check.stdout);
    let err = String::from_utf8_lossy(&check.stderr);
    assert!(check.status.success() && out.contains("1 passed"), "isolated fixture failed: {out}\n{err}");
    assert!(!out.contains("DO_NOT_FORWARD_FIXTURE_STDOUT"), "login stdout was inherited");
    assert!(!err.contains("DO_NOT_FORWARD_FIXTURE_STDERR"), "login stderr was inherited");
    true
}

// apps/desktop/src/main/an-account-sign-in-belongs-to-its-agent.test.ts:12
// case: runs each documented login command hidden with its home and discards all process output
#[cfg(unix)]
#[test]
fn runs_each_documented_login_hidden_with_its_home_and_reports_only_whether_it_worked() {
    if an_isolated_login_observes_no_process_output(concat!(module_path!(), "::runs_each_documented_login_hidden_with_its_home_and_reports_only_whether_it_worked").trim_start_matches("locust_core::")) {
        return;
    }
    let s = scratch();
    let program = s.0.join("agent");
    std::fs::write(&program, "#!/bin/sh\necho \"$@|$CODEX_HOME|$CLAUDE_CONFIG_DIR|$(pwd -P)\" > \"$RECORD\"\necho DO_NOT_FORWARD_FIXTURE_STDOUT\necho DO_NOT_FORWARD_FIXTURE_STDERR >&2\nexit ${EXIT_WITH:-0}\n").unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let home = s.0.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let home = std::fs::canonicalize(home).unwrap();
    for (agent, exit, expect) in [(Agent::Claude, "0", "auth login"), (Agent::Codex, "0", "login"), (Agent::Codex, "1", "login")] {
        let record = s.0.join("record.txt");
        let mut env = env_for(agent, &home);
        env.push(("RECORD", record.to_string_lossy().into_owned()));
        env.push(("EXIT_WITH", exit.to_owned()));
        let (tx, rx) = std::sync::mpsc::channel();
        let _stop = start_login(&program, agent, &home, &env, Box::new(move |ok| tx.send(ok).unwrap())).unwrap();
        let ok = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        assert_eq!(ok, exit == "0");
        assert!(rx.recv_timeout(std::time::Duration::from_millis(50)).is_err(), "told more than once");
        let seen = std::fs::read_to_string(&record).unwrap();
        let fields: Vec<&str> = seen.trim().split('|').collect();
        assert_eq!(fields[0], expect);
        let home_var = if agent == Agent::Codex { fields[1] } else { fields[2] };
        assert_eq!(home_var, home.to_string_lossy());
        assert_eq!(fields[3], home.to_string_lossy());
    }
}

// apps/desktop/src/main/an-account-sign-in-belongs-to-its-agent.test.ts:26
// case: reports failure once without returning the process error or any token
#[cfg(unix)]
#[test]
fn reports_failure_once_without_returning_the_process_error_or_any_token() {
    if an_isolated_login_observes_no_process_output(concat!(module_path!(), "::reports_failure_once_without_returning_the_process_error_or_any_token").trim_start_matches("locust_core::")) {
        return;
    }
    let s = scratch();
    let program = s.0.join("agent");
    std::fs::write(&program, "#!/bin/sh\necho DO_NOT_FORWARD_FIXTURE_STDOUT\necho DO_NOT_FORWARD_FIXTURE_STDERR >&2\nexit 1\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let _stop = start_login(&program, Agent::Codex, &s.0, &env_for(Agent::Codex, &s.0), Box::new(move |ok| tx.send(ok).unwrap())).unwrap();
    assert!(!rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap());
    assert!(matches!(rx.recv_timeout(std::time::Duration::from_secs(2)), Err(std::sync::mpsc::RecvTimeoutError::Disconnected)), "the reply is finished, with one Boolean and no open sender");
    let missing = start_login(&s.0.join("missing-agent"), Agent::Codex, &s.0, &[], Box::new(|_| panic!("no child has accepted sign-in")));
    assert_eq!(missing.err().as_deref(), Some(NO_SIGN_IN));
}

#[test]
fn for_new_moves_on_first_sign_in_and_respects_use_for_new_and_ready_state() {
    let s = scratch();
    let (accounts, sign) = accounts(&s.0);
    let max = accounts.add("claude", "max").unwrap();
    assert_eq!(accounts.for_new("claude").unwrap(), None);
    // Failed sign-in leaves for_new unset.
    accounts.login(&max.id).unwrap();
    (sign.dones.lock().unwrap().remove(0))(false);
    assert_eq!(accounts.for_new("claude").unwrap(), None);
    // First successful sign-in claims for_new.
    accounts.login(&max.id).unwrap();
    (sign.dones.lock().unwrap().remove(0))(true);
    assert_eq!(accounts.for_new("claude").unwrap().as_deref(), Some(max.id.as_str()));
    // Second signed-in account does not steal for_new.
    let personal = accounts.add("claude", "Personal").unwrap();
    accounts.login(&personal.id).unwrap();
    (sign.dones.lock().unwrap().remove(0))(true);
    assert_eq!(accounts.for_new("claude").unwrap().as_deref(), Some(max.id.as_str()));
    // use_for_new switches to Personal, or back to None (This Mac's sign-in).
    accounts.use_for_new("claude", Some(&personal.id)).unwrap();
    assert_eq!(accounts.for_new("claude").unwrap().as_deref(), Some(personal.id.as_str()));
    // Unrelated agent choice stays independent; wrong agent or unsigned account refused.
    let codex = accounts.add("codex", "Plus").unwrap();
    accounts.login(&codex.id).unwrap();
    (sign.dones.lock().unwrap().remove(0))(true);
    let fresh = accounts.add("claude", "Fresh").unwrap();
    assert_eq!(
        accounts.use_for_new("claude", Some(&fresh.id)).unwrap_err(),
        "Sign in to Fresh first. New conversations are unchanged."
    );
    assert_eq!(accounts.use_for_new("claude", Some(&codex.id)).unwrap_err(), OTHER_AGENT_FOR_NEW);
    assert_eq!(accounts.use_for_new("cursor", None).unwrap_err(), NOT_SUPPORTED);
    // Re-signing in makes it Waiting, so for_new returns None until ready again.
    accounts.login(&personal.id).unwrap();
    assert_eq!(accounts.for_new("claude").unwrap(), None);
    (sign.dones.lock().unwrap().remove(0))(true);
    assert_eq!(accounts.for_new("claude").unwrap().as_deref(), Some(personal.id.as_str()));
    // Clearing claude leaves codex untouched.
    accounts.use_for_new("claude", None).unwrap();
    assert_eq!(accounts.for_new("claude").unwrap(), None);
    assert_eq!(accounts.for_new("codex").unwrap().as_deref(), Some(codex.id.as_str()));
}

fn finish_signin(accounts: &Accounts, sign: &Sign, id: &str, ok: bool) {
    accounts.login(id).unwrap();
    (sign.dones.lock().unwrap().remove(0))(ok);
}

// case: moves new conversations to an added account the moment its sign-in finishes
#[test]
fn a_finished_signin_takes_new_conversations() {
    let scratch = scratch();
    let (a, sign) = accounts(&scratch.0);
    let max = a.add("claude", "max").unwrap().id;
    assert_eq!(a.for_new("claude").unwrap(), None);
    finish_signin(&a, &sign, &max, true);
    assert_eq!(a.for_new("claude").unwrap().as_deref(), Some(max.as_str()));
    assert_eq!(a.list().unwrap()[0].state, AccountState::Ready);
}

// case: leaves them where they are when the sign-in fails, or when another added account already has them
#[test]
fn a_failed_or_second_signin_does_not_steal_new_conversations() {
    let scratch = scratch();
    let (a, sign) = accounts(&scratch.0);
    let work = a.add("claude", "Work").unwrap().id;
    finish_signin(&a, &sign, &work, false);
    assert_eq!(a.for_new("claude").unwrap(), None);
    finish_signin(&a, &sign, &work, true);
    let home = a.add("claude", "Personal").unwrap().id;
    finish_signin(&a, &sign, &home, true);
    assert_eq!(a.for_new("claude").unwrap().as_deref(), Some(work.as_str()));
}

// case: moves them to another signed-in account, or back to This Mac’s sign-in, with one press
#[test]
fn one_pick_moves_new_conversations_to_another_account_or_back_here() {
    let scratch = scratch();
    let (a, sign) = accounts(&scratch.0);
    let work = a.add("claude", "Work").unwrap().id;
    let home = a.add("claude", "Personal").unwrap().id;
    finish_signin(&a, &sign, &work, true);
    finish_signin(&a, &sign, &home, true);
    a.use_for_new("claude", Some(&home)).unwrap();
    assert_eq!(a.for_new("claude").unwrap().as_deref(), Some(home.as_str()));
    a.use_for_new("claude", None).unwrap();
    assert_eq!(a.for_new("claude").unwrap(), None);
}

// case: refuses an account not signed in, or another agent’s, and changes nothing
#[test]
fn a_wrong_or_unsigned_account_cannot_take_new_conversations() {
    let scratch = scratch();
    let (a, sign) = accounts(&scratch.0);
    let work = a.add("claude", "Work").unwrap().id;
    let fresh = a.add("claude", "Fresh").unwrap().id;
    let codex = a.add("codex", "Codex work").unwrap().id;
    finish_signin(&a, &sign, &work, true);
    finish_signin(&a, &sign, &codex, true);
    assert_eq!(a.use_for_new("claude", Some(&fresh)).unwrap_err(), "Sign in to Fresh first. New conversations are unchanged.");
    assert!(a.use_for_new("claude", Some(&codex)).unwrap_err().contains("another agent"));
    assert!(a.use_for_new("cursor", None).unwrap_err().contains("does not support"));
    assert_eq!(a.for_new("claude").unwrap().as_deref(), Some(work.as_str()));
}

// case: keeps each agent’s choice its own
#[test]
fn a_change_for_claude_does_not_move_new_codex_conversations() {
    let scratch = scratch();
    let (a, sign) = accounts(&scratch.0);
    let max = a.add("claude", "Max").unwrap().id;
    let plus = a.add("codex", "Plus").unwrap().id;
    finish_signin(&a, &sign, &max, true);
    finish_signin(&a, &sign, &plus, true);
    a.use_for_new("claude", None).unwrap();
    assert_eq!(a.for_new("claude").unwrap(), None);
    assert_eq!(a.for_new("codex").unwrap().as_deref(), Some(plus.as_str()));
}

// case: does not use an account whose sign-in is being redone or failed
#[test]
fn a_pending_or_failed_signin_does_not_take_new_conversations() {
    let scratch = scratch();
    let (a, sign) = accounts(&scratch.0);
    let max = a.add("claude", "max").unwrap().id;
    finish_signin(&a, &sign, &max, true);
    a.login(&max).unwrap();
    assert_eq!(a.for_new("claude").unwrap(), None);
    (sign.dones.lock().unwrap().remove(0))(false);
    assert_eq!(a.for_new("claude").unwrap(), None);
}

// ---- the account at work: a real start, a backup, background work (Electron's last three cases) ----

/// An agent in place of the real one: it writes its arguments and the account keys of its environment as one JSON line
/// to `log`, then does `then` (Python, with `args` bound to its arguments).
fn logging_agent(dir: &Path, name: &str, log: &Path, then: &str) -> (PathBuf, Vec<String>) {
    let script = dir.join(name);
    let body = format!(
        "import json, os, sys\nargs = sys.argv[1:]\nkeys = ['CODEX_HOME', 'CODEX_SQLITE_HOME', 'OPENAI_API_KEY', 'CLAUDE_CONFIG_DIR', 'ANTHROPIC_API_KEY']\nwith open({log:?}, 'a', encoding='utf-8') as f:\n    f.write(json.dumps({{'args': args, 'env': {{k: os.environ.get(k) for k in keys}}}}) + '\\n')\n{then}\n",
        log = log.to_string_lossy(),
    );
    std::fs::write(&script, body).unwrap();
    (PathBuf::from("python3"), vec![script.to_string_lossy().into_owned()])
}

fn logged(log: &Path) -> Vec<Value> {
    std::fs::read_to_string(log).unwrap_or_default().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
}

/// The machine's own policy back after a test that set none (the engine reads it on the turn's own threads).
struct NoPolicy;
impl NoPolicy {
    fn set() -> NoPolicy {
        crate::org_policy::use_policy(None);
        NoPolicy
    }
}
impl Drop for NoPolicy {
    fn drop(&mut self) {
        crate::org_policy::use_policy(None);
    }
}

/// The engine's store over a scratch folder, with `accounts` as the store's own (what `native::accounts_for` finds).
fn engine_store(s: &Scratch) -> (crate::store::Store, Arc<Accounts>) {
    std::fs::create_dir_all(s.0.join("electron/mission-ledger")).unwrap();
    std::fs::create_dir_all(s.0.join("work")).unwrap();
    let store = crate::store::Store::new(s.0.join("native"), s.0.join("electron")).unwrap();
    let accounts = Accounts::new(store.root(), Arc::new(|_, _, _, _| Ok(Box::new(|| {}) as Cancel)), Box::new(|| None), Box::new(|_, _| false));
    (store.clone(), register(Arc::new(accounts)))
}

#[test]
fn a_real_start_on_an_account_runs_with_its_home_and_a_start_without_one_is_left_as_it_was() {
    // case: dispatches a real mission service command with its account home and leaves a default command unchanged
    let s = scratch();
    let (store, accounts) = engine_store(&s);
    let log = s.0.join("codex.jsonl");
    let fixture = concat!(env!("CARGO_MANIFEST_DIR"), "/../scripts/fixtures/m1-app-server.py");
    let command = logging_agent(&s.0, "codex.py", &log, &format!("os.execv(sys.executable, [sys.executable, {fixture:?}, 'success'] + args)"));
    let _engine = crate::native::hooks::install(store.clone(), Some(command));
    let _policy = NoPolicy::set();
    let work = accounts.add("codex", "Work").unwrap();
    let teammate = |account: Option<String>| crate::engine::Teammate {
        id: "tm_codec".into(),
        name: "Codec".into(),
        role: "Code & Migrations".into(),
        runtime: Some("codex".into()),
        model: Some("synthetic-model".into()),
        account,
        busy: false,
        runs_in: "ask".into(),
        folder: Some(s.0.join("work").to_string_lossy().into_owned()),
    };
    let start = |account: Option<String>| {
        let begun = crate::native::send(crate::native::Send {
            teammate: teammate(account),
            conversation: None,
            prompt: "Read this folder".into(),
            model: Some("synthetic-model".into()),
            effort: None,
        })
        .unwrap();
        let deadline = std::time::Instant::now() + crate::load_waits::UNDER_LOAD;
        while crate::native::owns(&begun.conversation_id) {
            assert!(std::time::Instant::now() < deadline, "the turn did not end");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let created = std::fs::read_to_string(store.write_path(&begun.conversation_id).unwrap()).unwrap();
        serde_json::from_str::<Value>(created.lines().next().unwrap()).unwrap()["metadata"]["resolvedRouteId"].as_str().unwrap().to_owned()
    };
    let one = start(Some(work.id.clone()));
    let two = start(None);

    let ran = logged(&log);
    assert_eq!(ran.len(), 2, "{ran:?}");
    let home = accounts.home_for(&work.id).to_string_lossy().into_owned();
    assert_eq!(ran[0]["env"]["CODEX_HOME"].as_str(), Some(home.as_str()));
    // The start with no account is the command as it was: nothing set, nothing taken away.
    assert_eq!(ran[1]["env"]["CODEX_HOME"].as_str(), std::env::var("CODEX_HOME").ok().as_deref());
    assert_eq!(ran[1]["env"]["OPENAI_API_KEY"].as_str(), std::env::var("OPENAI_API_KEY").ok().as_deref());
    assert_eq!(account_from_route(&one), Some(work.id.as_str()), "{one}");
    assert!(two.ends_with("-account:default"), "{two}");
}

#[test]
fn keeps_account_homes_out_of_backups_and_refuses_removal_while_that_account_is_in_use() {
    // case: keeps account homes out of backups and refuses removal while that account is in use
    let s = scratch();
    let busy: Arc<Mutex<Option<String>>> = Arc::default();
    let in_use = busy.clone();
    let accounts = Accounts::new(
        &s.0,
        Arc::new(|_, _, _, _| Ok(Box::new(|| {}) as Cancel)),
        Box::new(|| None),
        Box::new(move |_, id| in_use.lock().unwrap().as_deref() == Some(id)),
    );
    let a = accounts.add("codex", "Work").unwrap();
    let b = accounts.add("codex", "Personal").unwrap();
    *busy.lock().unwrap() = Some(a.id.clone());
    assert!(accounts.remove(&a.id).unwrap_err().contains("busy"));
    accounts.remove(&b.id).unwrap();
    assert_eq!(accounts.list().unwrap().into_iter().map(|x| x.id).collect::<Vec<_>>(), vec![a.id.clone()]);

    // A backup of this profile: the conversations go, the account's home and its sign-in stay on this machine.
    std::fs::create_dir_all(s.0.join("mission-ledger")).unwrap();
    std::fs::write(s.0.join("mission-ledger/m1.jsonl"), "{}\n").unwrap();
    std::fs::write(accounts.home_for(&a.id).join("auth.json"), "{\"token\":\"secret\"}").unwrap();
    let parent = s.0.join("backups");
    std::fs::create_dir_all(&parent).unwrap();
    let written = crate::profile_backup::write_backup(&s.0, &parent, "0.0.0", chrono::Local::now()).unwrap();
    let copied = crate::profile_backup::files_under(&written.folder.join("profile"), "").unwrap();
    assert!(copied.iter().any(|f| f.contains("mission-ledger")), "{copied:?}");
    assert!(!copied.iter().any(|f| f.contains(FOLDER)), "{copied:?}");
    let manifest: Value = serde_json::from_str(&std::fs::read_to_string(written.folder.join(crate::profile_backup::BACKUP_MANIFEST)).unwrap()).unwrap();
    assert!(manifest["leftOut"].as_array().unwrap().iter().any(|v| v == FOLDER));
    let why = crate::profile_backup::LEFT_OUT.iter().find(|(k, _)| *k == "agent-accounts").map(|(_, why)| *why).unwrap_or_default();
    assert!(why.contains("never copied"), "{why}");
    assert!(!crate::profile_backup::BACKED_UP_FOLDERS.contains(&"agent-accounts"));
}

#[test]
fn starts_watches_and_stops_background_work_on_the_same_account() {
    // case: starts, watches and stops background work on the same account
    use crate::claude_background::{BackgroundSandbox, StartBackgroundOutcome, StartBackgroundRequest};
    let s = scratch();
    let (store, accounts) = engine_store(&s);
    let _policy = NoPolicy::set();
    let work = accounts.add("claude", "Work").unwrap();
    let log = s.0.join("claude.jsonl");
    let (program, prefix) = logging_agent(
        &s.0,
        "claude.py",
        &log,
        "print('[]' if args[:1] == ['agents'] else '' if args[:1] == ['stop'] else 'backgrounded \u{b7} abcdef12')",
    );
    let folder = s.0.join("work").to_string_lossy().into_owned();
    let mut background = crate::native::background_runs_for_with_program(&store, &program.to_string_lossy(), prefix, Vec::new());
    let started = background.start(StartBackgroundRequest {
        prompt: "Read this".into(),
        folder: folder.clone(),
        sandbox: BackgroundSandbox::ReadOnly,
        ask_each: false,
        conversation: None,
        teammate_id: None,
        model: None,
        effort: None,
        account: Some(work.id.clone()),
    });
    let StartBackgroundOutcome::Started(run) = started else { panic!("not started: {started:?}") };
    assert_eq!(run.account.as_deref(), Some(work.id.as_str()));
    background.poll_once().unwrap();
    assert!(background.stop("abcdef12"));

    let home = accounts.home_for(&work.id).to_string_lossy().into_owned();
    let ran = logged(&log);
    assert_eq!(ran.len(), 3, "{ran:?}");
    for call in &ran {
        assert_eq!(call["env"]["CLAUDE_CONFIG_DIR"].as_str(), Some(home.as_str()), "{call}");
    }
    assert!(ran[0]["args"].as_array().unwrap().iter().any(|a| a == "--bg"), "{}", ran[0]);
    assert_eq!(ran[1]["args"], json!(["agents", "--json", "--all"]));
    assert_eq!(ran[2]["args"], json!(["stop", "abcdef12"]));
}

// The start/carry cases below use the public Native engine with a real account store and real ledgers.
// Only the sign-in callback and runtime subprocess stand in for a real CLI and its provider.
mod new_conversation_sends {
    use super::*;
    use crate::native::{Origin, Send, carry_with, send, send_from};

    pub(super) struct Drive {
        _engine: crate::native::hooks::Guard,
        _policy: NoPolicy,
        _scratch: Scratch,
        pub(super) store: crate::store::Store,
        pub(super) accounts: Arc<Accounts>,
        sign: Arc<Sign>,
        work: PathBuf,
        log: PathBuf,
    }

    impl Drive {
        fn new() -> Self { Self::with_engine_account_gate(false) }

        pub(super) fn with_engine_account_gate(engine_gate: bool) -> Self {
            let scratch = scratch();
            let work = scratch.0.join("work");
            let log = scratch.0.join("account-launches.jsonl");
            std::fs::create_dir_all(&work).unwrap();
            std::fs::create_dir_all(scratch.0.join("electron/mission-ledger")).unwrap();
            let store = crate::store::Store::new(scratch.0.join("native"), scratch.0.join("electron")).unwrap();
            let (mut accounts, sign) = accounts(store.root());
            if engine_gate { accounts.in_use = Box::new(crate::native::account_in_use); }
            let accounts = register(Arc::new(accounts));
            let codex = concat!(env!("CARGO_MANIFEST_DIR"), "/../scripts/fixtures/m1-app-server.py");
            let fake = scratch.0.join("agent.py");
            // Record configuration paths only. No credentials, not even the presence of them.
            std::fs::write(&fake, format!(r#"
import json, os, sys
args = sys.argv[1:]
claude = '--input-format' in args
key = 'CLAUDE_CONFIG_DIR' if claude else 'CODEX_HOME'
with open({:?}, 'a', encoding='utf-8') as log:
    log.write(json.dumps({{'key': key, 'home': os.environ.get(key)}}) + '\n')
if not claude:
    os.execv(sys.executable, [sys.executable, {codex:?}, 'success'] + args)
sys.stdin.readline()
print(json.dumps({{'type': 'system', 'subtype': 'init', 'session_id': '33b21513-a4fb-478d-ad84-21cb7ef30571', 'model': 'synthetic-model'}}), flush=True)
print(json.dumps({{'type': 'assistant', 'message': {{'id': 'msg_account', 'content': [{{'type': 'text', 'text': 'OK'}}]}}}}), flush=True)
print(json.dumps({{'type': 'result', 'subtype': 'success', 'is_error': False, 'result': 'OK'}}), flush=True)
"#, log.to_string_lossy())).unwrap();
            let engine = crate::native::hooks::install(store.clone(), Some((PathBuf::from("python3"), vec![fake.to_string_lossy().into_owned()])));
            let policy = NoPolicy::set();
            // Auto exercises the ordinary Claude launch without changing its separate permissions-bridge path.
            store.save_json("teammates.json", &json!({"schemaVersion": 1, "teammates": [
                {"teammateId": "tm_carry", "name": "Carry", "role": "Custom", "hue": "lime",
                 "createdAt": "2026-11-12T00:00:00.000Z", "folder": work, "route": {"runtime": "claude", "model": "synthetic-model", "mode": "auto"}}
            ], "missionOwners": {}, "settings": {"autoMode": true}})).unwrap();
            Self { _engine: engine, _policy: policy, _scratch: scratch, store, accounts, sign, work, log }
        }

        pub(super) fn job(&self, runtime: &str, conversation: Option<&str>) -> Send {
            Send {
                teammate: crate::engine::Teammate {
                    id: "tm_test_account".into(),
                    name: "Account test".into(),
                    role: "Code".into(),
                    runtime: Some(runtime.into()),
                    model: None,
                    account: None,
                    busy: false,
                    runs_in: if runtime == "claude" { "auto" } else { "ask" }.into(),
                    folder: Some(self.work.to_string_lossy().into_owned()),
                },
                conversation: conversation.map(str::to_owned),
                prompt: "Read this folder".into(),
                model: None,
                effort: None,
            }
        }

        pub(super) fn sign_in(&self, id: &str, ok: bool) {
            finish_signin(&self.accounts, &self.sign, id, ok);
        }

        pub(super) fn finish_cancelled_sign_in(&self) {
            (self.sign.dones.lock().unwrap().remove(0))(false);
        }

        pub(super) fn observe(&self, runtime: &str, id: &str, account: Option<&str>, expected_launches: usize) -> Value {
            let deadline = std::time::Instant::now() + crate::load_waits::UNDER_LOAD;
            while crate::native::owns(id) {
                assert!(std::time::Instant::now() < deadline, "the fake agent did not settle");
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let ledger = std::fs::read_to_string(self.store.write_path(id).unwrap()).unwrap();
            let metadata = serde_json::from_str::<Value>(ledger.lines().next().unwrap()).unwrap()["metadata"].clone();
            let route = metadata["resolvedRouteId"].as_str().unwrap();
            assert!(route.starts_with(runtime), "{route}");
            assert_eq!(account_from_route(route), account, "{route}");
            if account.is_none() {
                assert!(route.ends_with("-account:default"), "{route}");
            }
            let launched = logged(&self.log);
            assert_eq!(launched.len(), expected_launches, "{launched:?}");
            let key = if runtime == "claude" { "CLAUDE_CONFIG_DIR" } else { "CODEX_HOME" };
            let expected_home = account.map(|id| self.accounts.home_for(id).to_string_lossy().into_owned())
                .or_else(|| std::env::var(key).ok());
            assert_eq!(launched.last().unwrap(), &json!({"key": key, "home": expected_home}));
            metadata
        }

        fn start(&self, runtime: &str, conversation: Option<&str>, named: Option<&str>, uses: Option<&str>) -> String {
            let before = logged(&self.log).len();
            let job = self.job(runtime, conversation);
            let start = match named {
                Some(id) => send_from(job, Origin { account: Some(Some(id.into())), ..Default::default() }),
                None => send(job),
            }.unwrap();
            let id = crate::native::real_tip(&start.conversation_id).unwrap();
            self.observe(runtime, &id, uses, before + 1);
            start.conversation_id
        }
    }

    // case: moves new conversations to an added account the moment its sign-in finishes
    // Electron: apps/desktop/src/main/new-conversations-use-the-account-you-signed-in.test.ts:41–47.
    #[test]
    fn a_fresh_send_moves_when_sign_in_finishes() {
        let d = Drive::new();
        let max = d.accounts.add("claude", "max").unwrap().id;
        assert_eq!(d.accounts.for_new("claude").unwrap(), None);
        d.start("claude", None, None, None);
        d.sign_in(&max, true);
        assert!(d.accounts.list().unwrap().iter().any(|a| a.name == "max" && a.state == AccountState::Ready));
        d.start("claude", None, None, Some(&max));
    }

    // No Electron case: a rejected promise leaves its queue usable (agent-accounts.ts:80–119), and so must a panic here.
    // Turns wait for the same gate as a sign-in, so a gate left poisoned would stop every later turn until a restart.
    #[test]
    fn a_sign_in_that_panics_does_not_stop_later_account_changes_or_turns() {
        let d = Drive::new();
        let broken = Accounts::new(&d._scratch.0.join("broken"), Arc::new(|_, _, _, _| panic!("this sign-in panics")),
            Box::new(|| None), Box::new(|_, _| false));
        let id = broken.add("codex", "Work").unwrap().id;
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| broken.request(Change::Login(id.clone())))).is_err());

        assert_eq!(broken.request(Change::Read).unwrap().accounts.len(), 1, "the same list still reads");
        broken.request(Change::Cancel(id.clone())).unwrap();
        assert!(broken.request(Change::Remove(id)).unwrap().accounts.is_empty());
        let work = d.accounts.add("claude", "Work").unwrap().id;
        d.sign_in(&work, true);
        d.start("claude", None, None, Some(&work));
    }

    // case: leaves them where they are when the sign-in fails, or when another added account already has them
    // Electron: apps/desktop/src/main/new-conversations-use-the-account-you-signed-in.test.ts:50–59.
    #[test]
    fn a_failed_or_second_sign_in_does_not_move_a_fresh_send() {
        let d = Drive::new();
        let work = d.accounts.add("claude", "Work").unwrap().id;
        d.sign_in(&work, false);
        d.start("claude", None, None, None);
        d.sign_in(&work, true);
        let personal = d.accounts.add("claude", "Personal").unwrap().id;
        d.sign_in(&personal, true);
        d.start("claude", None, None, Some(&work));
    }

    // case: moves them to another signed-in account, or back to This Mac’s sign-in, with one press
    // Electron: apps/desktop/src/main/new-conversations-use-the-account-you-signed-in.test.ts:62–73.
    #[test]
    fn a_pick_for_new_moves_the_actual_send_and_can_put_it_back() {
        let d = Drive::new();
        let work = d.accounts.add("claude", "Work").unwrap().id;
        let personal = d.accounts.add("claude", "Personal").unwrap().id;
        d.sign_in(&work, true);
        d.sign_in(&personal, true);
        d.accounts.use_for_new("claude", Some(&personal)).unwrap();
        let selected: Vec<_> = d.accounts.load_records().unwrap().into_iter().filter(|r| r.for_new).map(|r| r.account.name).collect();
        assert_eq!(selected, ["Personal"]);
        d.start("claude", None, None, Some(&personal));
        d.accounts.use_for_new("claude", None).unwrap();
        assert!(!d.accounts.load_records().unwrap().into_iter().any(|r| r.for_new));
        d.start("claude", None, None, None);
    }

    // case: refuses an account not signed in, or another agent’s, and changes nothing
    // Electron: apps/desktop/src/main/new-conversations-use-the-account-you-signed-in.test.ts:76–86.
    #[test]
    fn a_refused_account_pick_leaves_the_fresh_send_where_it_was() {
        let d = Drive::new();
        let work = d.accounts.add("claude", "Work").unwrap().id;
        let fresh = d.accounts.add("claude", "Fresh").unwrap().id;
        let codex = d.accounts.add("codex", "Codex work").unwrap().id;
        d.sign_in(&work, true);
        d.sign_in(&codex, true);
        assert_eq!(d.accounts.use_for_new("claude", Some(&fresh)).unwrap_err(), "Sign in to Fresh first. New conversations are unchanged.");
        assert!(d.accounts.use_for_new("claude", Some(&codex)).unwrap_err().contains("another agent"));
        assert!(d.accounts.use_for_new("cursor", None).unwrap_err().contains("does not support"));
        d.start("claude", None, None, Some(&work));
    }

    // case: keeps each agent’s choice its own
    // Electron: apps/desktop/src/main/new-conversations-use-the-account-you-signed-in.test.ts:89–97.
    #[test]
    fn changing_the_claude_pick_does_not_move_a_fresh_codex_send() {
        let d = Drive::new();
        let claude = d.accounts.add("claude", "Max").unwrap().id;
        let codex = d.accounts.add("codex", "Plus").unwrap().id;
        d.sign_in(&claude, true);
        d.sign_in(&codex, true);
        d.accounts.use_for_new("claude", None).unwrap();
        d.start("claude", None, None, None);
        d.start("codex", None, None, Some(&codex));
    }

    // case: does not use an account whose sign-in is being redone or failed
    // Electron: apps/desktop/src/main/new-conversations-use-the-account-you-signed-in.test.ts:100–105.
    #[test]
    fn redoing_or_failing_sign_in_uses_the_computers_sign_in() {
        let d = Drive::new();
        let max = d.accounts.add("claude", "max").unwrap().id;
        d.sign_in(&max, true);
        d.accounts.login(&max).unwrap();
        d.start("claude", None, None, None);
        (d.sign.dones.lock().unwrap().remove(0))(false);
        d.start("claude", None, None, None);
    }

    // case: runs a start that names no account on that account, and its route says so; a named account and a cloud turn are left alone
    // Electron: apps/desktop/src/main/new-conversations-use-the-account-you-signed-in.test.ts:108–130.
    #[test]
    fn the_new_default_the_explicit_account_and_this_computer_reach_the_runtime() {
        let d = Drive::new();
        let max = d.accounts.add("claude", "max").unwrap().id;
        let other = d.accounts.add("claude", "Other").unwrap().id;
        d.sign_in(&max, true);
        d.sign_in(&other, true);
        d.start("claude", None, None, Some(&max));
        d.start("claude", None, Some(&other), Some(&other));
        d.accounts.use_for_new("claude", None).unwrap();
        d.start("claude", None, None, None);
        // The title mentions cloud; the Electron test has no cloud start or assertion.
    }

    // case: carries a turn on with the same agent only on another account than the one whose plan ran out
    // Electron: apps/desktop/src/main/new-conversations-use-the-account-you-signed-in.test.ts:144–159.
    #[test]
    fn a_same_agent_carry_launches_only_on_the_other_account() {
        let d = Drive::new();
        let max = d.accounts.add("claude", "max").unwrap().id;
        let pro = d.accounts.add("claude", "pro").unwrap().id;
        d.sign_in(&max, true);
        d.sign_in(&pro, true);
        let past = |id: &str, spent: &str| {
            let mut w = crate::ledger_write::LedgerWriter::create_runtime_with(
                &d.store, id, "Read this folder", "synthetic-model", "claude", "claude", &[], None,
                &json!({"mode": "auto", "sandbox": "full-access", "resolvedRouteId": format!("claude-account:{spent}")})
            ).unwrap();
            w.append("run.failed", json!({"kind": "quota-exhausted", "message": "limit"}), None).unwrap();
            drop(w);
            crate::people::record_owner(&d.store, id, "tm_carry").unwrap();
        };
        let carry = |id, account: Option<&str>| carry_with(id, "claude", None, &crate::carry_on::CarryOnAlso {
            account: account.map(str::to_owned), ..Default::default()
        });
        past("mission_71a1540cc1", &max);
        past("mission_71a1540cc2", &pro);
        assert_eq!(carry("mission_71a1540cc1", Some(&max)).unwrap_err(), "Claude Code is the agent whose plan ran out.");
        assert_eq!(carry("mission_71a1540cc2", None).unwrap_err(), "Claude Code is the agent whose plan ran out.");
        assert!(logged(&d.log).is_empty());
        past("mission_71a1540cc3", "default");
        assert!(carry("mission_71a1540cc3", Some("../elsewhere")).is_err());
        let (id, _, _) = carry("mission_71a1540cc3", Some(&max)).unwrap();
        let metadata = d.observe("claude", &id, Some(&max), 1);
        assert_eq!(metadata["startedBy"]["from"], "claude");
        assert_eq!(metadata["continuesFrom"]["missionId"], "mission_71a1540cc3");
    }

    // case: leaves a reply in a conversation that ran on This Mac’s sign-in on it, rather than moving it to the new account
    // Electron: apps/desktop/src/main/new-conversations-use-the-account-you-signed-in.test.ts:162–178.
    #[test]
    fn an_actual_reply_retains_the_recorded_default_after_a_sign_in() {
        let d = Drive::new();
        let first = d.start("claude", None, None, None);
        let max = d.accounts.add("claude", "max").unwrap().id;
        d.sign_in(&max, true);
        assert_eq!(d.accounts.for_new("claude").unwrap().as_deref(), Some(max.as_str()));
        let reply = d.start("claude", Some(&first), None, None);
        assert_eq!(reply, first, "the fresh default does not turn a reply into a new conversation");
    }
    #[test]
    fn the_actual_engine_quit_cancels_its_registered_account_sign_in() {
        // Electron agent-accounts.ts:142 disposes the owner's sign-ins on quit.
        // The real engine shutdown is process-wide, so isolate it.
        const CHILD: &str = "LOCUST_ACCOUNT_QUIT_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "agent_accounts::tests::new_conversation_sends::the_actual_engine_quit_cancels_its_registered_account_sign_in", "--nocapture"])
                .env(CHILD, "1").output().unwrap();
            assert!(out.status.success(), "{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
            assert!(String::from_utf8_lossy(&out.stdout).contains("1 passed"));
            return;
        }
        let d = Drive::with_engine_account_gate(true);
        let id = d.accounts.add("claude", "Fixture").unwrap().id;
        d.accounts.login(&id).unwrap();
        assert_eq!(d.accounts.list().unwrap()[0].state, AccountState::Waiting);
        crate::native::shutdown_in_background();
        crate::native::shutdown_receipt().unwrap();
        assert!(d.sign.cancelled.load(Ordering::SeqCst), "the engine quit must cancel the login it owns");
        assert!(crate::native::account_command(Change::Login(id)).unwrap_err().contains("closing"));
    }
}

#[path = "agent_accounts_engine_tests.rs"]
mod engine_accounts;

#[path = "agent_accounts_detached_witnesses.rs"]
mod detached_witnesses;

/// A program being started holds a copy of every open file until it is running. The copy must not keep an account busy
/// after its run or its sign-in let go of it.
#[test]
fn an_account_let_go_is_free_while_a_program_being_started_still_holds_the_file() {
    let scratch = scratch();
    let (accounts, _) = accounts(&scratch.0);
    let account = accounts.add("claude", "Fixture").unwrap();
    let change = accounts.change_lease(&account.id, BUSY_LOGIN).unwrap();
    let _copy = change.0.try_clone().unwrap();
    assert!(accounts.lease_for_launch("claude", Some(&account.id)).is_err(), "held while the change is going on");
    drop(change);
    let run = accounts.lease_for_launch("claude", Some(&account.id)).expect("the change let go").unwrap();
    let _copy = run.0.try_clone().unwrap();
    drop(run);
    assert!(accounts.change_lease(&account.id, BUSY_LOGIN).is_ok(), "the run let go");
}

/// agent-account-login.ts:24: the page was closed without finishing, and the agent would wait for good.
#[cfg(unix)]
#[test]
fn a_sign_in_nobody_finishes_is_ended() {
    use std::os::unix::fs::PermissionsExt;
    let s = scratch();
    let program = s.0.join("agent");
    std::fs::write(&program, "#!/bin/sh\nsleep 60\n").unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    super::LOGIN_LIMIT_HERE.with(|c| c.set(Some(std::time::Duration::from_millis(300))));
    let (tx, rx) = std::sync::mpsc::channel();
    let _stop = start_login(&program, Agent::Codex, &s.0, &[], Box::new(move |ok| tx.send(ok).unwrap())).unwrap();
    super::LOGIN_LIMIT_HERE.with(|c| c.set(None));
    assert!(!rx.recv_timeout(std::time::Duration::from_secs(20)).expect("ended, not left waiting"));
}
