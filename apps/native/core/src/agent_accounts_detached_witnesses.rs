//! Scratch-only witnesses for the missing account lease, not intended for a shipping patch
//! until both the durable detached-start receipt and the transient panel lease are in place.
//! Electron main/index.ts:2834, codex-mission.ts:3829.
use super::*;
use crate::{claude_background::{BackgroundSandbox, StartBackgroundOutcome, StartBackgroundRequest},
            engine_api::{EngineApi, InProcess}, native, store::Store};
use std::{fs, process::{Command, Child}, time::{Duration, Instant}};

const SIDE: &str = "LOCUST_ACCOUNT_DETACHED_WITNESS";
const ROOT: &str = "LOCUST_ACCOUNT_DETACHED_ROOT";
const ACCOUNT: &str = "LOCUST_ACCOUNT_DETACHED_ID";

struct Worker(Child);
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn wait_file(path: &Path) {
    let until = Instant::now() + Duration::from_secs(30);
    while !path.is_file() {
        assert!(Instant::now() < until, "fake process did not reach its boundary");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn run_child(root: &Path, kind: &str) {
    let account = std::env::var(ACCOUNT).unwrap();
    let store = Store::new(root.join("native"), root.join("electron")).unwrap();
    let program = root.join("fake.py");
    let _engine = native::hooks::install(store.clone(), Some((PathBuf::from("python3"), vec![program.to_string_lossy().into_owned()])));
    let _policy = NoPolicy::set();
    if kind == "background" {
        let mut runs = native::background_runs_for_with_program(
            &store, "python3", vec![program.to_string_lossy().into_owned()], vec![],
        );
        let started = runs.start(StartBackgroundRequest {
            prompt: "Read the fixture".into(),
            folder: root.to_string_lossy().into_owned(),
            sandbox: BackgroundSandbox::ReadOnly, ask_each: false, conversation: None,
            teammate_id: None, model: None, effort: None, account: Some(account),
        });
        assert!(matches!(started, StartBackgroundOutcome::Started(_)), "{started:?}");
        assert!(store.root().join("claude-background.json").is_file());
        fs::write(root.join("ready"), "").unwrap();
        wait_file(&root.join("release"));
        // Disposing Locust's watcher never stops this detached session.
        runs.dispose();
    } else {
        let teammate = crate::engine::Teammate {
            id: "tm_fixture".into(), name: "Fixture".into(), role: "Code".into(),
            runtime: Some("codex".into()), model: Some("synthetic-model".into()), account: Some(account.clone()),
            busy: false, runs_in: "ask".into(), folder: Some(root.to_string_lossy().into_owned()),
        };
        // The fake process writes "ready" after the provider process starts. The
        // parent writes "release" after the engine checks the account.
        if kind == "panel" {
            let _ = native::run_once(&teammate, root, "Synthetic prompt");
        } else {
            let started = native::send_from(native::Send {
                teammate, conversation: None, prompt: "Synthetic prompt".into(), model: None, effort: None,
            }, native::Origin { account: Some(Some(account)), ..Default::default() }).unwrap();
            let until = Instant::now() + Duration::from_secs(30);
            while native::owns(&started.conversation_id) {
                assert!(Instant::now() < until, "foreground run did not finish");
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }
}

fn witness(kind: &str, test: &str) {
    if std::env::var_os(SIDE).is_some() {
        run_child(&PathBuf::from(std::env::var_os(ROOT).unwrap()), kind);
        return;
    }
    let scratch = scratch();
    let root = &scratch.0;
    let store = Store::new(root.join("native"), root.join("electron")).unwrap();
    let _engine = native::hooks::install(store.clone(), None);
    let _policy = NoPolicy::set();
    let (mut account_owner, sign) = accounts(store.root());
    account_owner.in_use = Box::new(native::account_in_use);
    let account_owner = register(Arc::new(account_owner));
    let account = account_owner.add(if kind == "background" { "claude" } else { "codex" }, "Fixture").unwrap();
    finish_signin(&account_owner, &sign, &account.id, true);
    let appserver = concat!(env!("CARGO_MANIFEST_DIR"), "/../scripts/fixtures/m1-app-server.py");
    let fake = root.join("fake.py");
    // A detached CLI acknowledges its start and exits. A panel CLI instead stays
    // alive at the boundary where the credential env is already selected.
    let script = if kind == "background" {
        "print('backgrounded · ad39859a')".to_owned()
    } else {
        format!(r#"
import os, pathlib, sys, time
root = pathlib.Path({:?})
(root / 'ready').write_text('')
until = time.monotonic() + 30
while not (root / 'release').is_file():
    if time.monotonic() >= until: sys.exit(1)
    time.sleep(.005)
os.execv(sys.executable, [sys.executable, {appserver:?}, 'success'])
"#, root.to_string_lossy())
    };
    fs::write(&fake, script).unwrap();
    let mut worker = Worker(Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test, "--nocapture", "--test-threads=1"])
        .env(SIDE, "window").env(ROOT, root).env(ACCOUNT, &account.id).spawn().unwrap());
    wait_file(&root.join("ready"));
    // The window and the engine have separate native hooks and account stores.
    // This is the exact handler used by the shared engine's agent-accounts RPC.
    let answer = InProcess.accounts(Change::Remove(account.id.clone()));
    let signed = InProcess.accounts(Change::Login(account.id.clone()));
    let renamed = InProcess.accounts(Change::Rename { id: account.id.clone(), name: "Another".into() });
    let exists = account_owner.home_for(&account.id).is_dir();
    fs::write(root.join("release"), "").unwrap();
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(status) = worker.0.try_wait().unwrap() {
            assert!(status.success());
            break;
        }
        assert!(Instant::now() < until, "window witness did not finish");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(answer.unwrap_err(), BUSY_REMOVE, "a named account must survive its window-owned run");
    assert_eq!(signed.unwrap_err(), BUSY_LOGIN);
    // agent-accounts.ts:76–79: changing a label does not change the credential home,
    // even while the provider is using it. Removal and sign-in still refuse above.
    let label = renamed.unwrap();
    let saved = label.accounts.iter().find(|a| a.id == account.id).unwrap();
    assert_eq!(saved.name, "Another");
    assert_eq!(saved.agent, account.agent);
    assert_eq!(saved.state, AccountState::Ready);
    assert!(exists, "the selected home must stay intact");
}

#[test]
fn a_panel_run_in_the_window_protects_its_account_from_the_engine() {
    witness("panel", "agent_accounts::tests::detached_witnesses::a_panel_run_in_the_window_protects_its_account_from_the_engine");
}

#[test]
fn a_detached_background_run_protects_its_account_from_the_engine() {
    witness("background", "agent_accounts::tests::detached_witnesses::a_detached_background_run_protects_its_account_from_the_engine");
}

#[test]
fn a_foreground_run_in_another_process_protects_its_account() {
    witness("foreground", "agent_accounts::tests::detached_witnesses::a_foreground_run_in_another_process_protects_its_account");
}

#[test]
fn a_cancelled_sign_in_protects_the_account_until_its_actual_process_end() {
    let scratch = scratch();
    let (owner, sign) = accounts(&scratch.0);
    let account = owner.add("claude", "Fixture").unwrap();
    let (other, _) = accounts(&scratch.0);
    owner.login(&account.id).unwrap();
    // agent-accounts.ts:76–79: a label can change while sign-in is waiting.
    owner.rename(&account.id, "Another").unwrap();
    assert_eq!(owner.list().unwrap()[0].name, "Another");
    other.cancel(&account.id).unwrap();
    assert_eq!(owner.list().unwrap()[0].state, AccountState::Waiting,
        "a process without this sign-in cannot cancel it or write a failed state");
    assert_eq!(other.lease_for_launch("claude", Some(&account.id)).unwrap_err(), IN_PROGRESS);
    owner.cancel(&account.id).unwrap();
    assert_eq!(other.remove(&account.id), Err(BUSY_REMOVE.into()));
    assert_eq!(other.login(&account.id), Err(BUSY_LOGIN.into()));
    assert_eq!(other.lease_for_launch("claude", Some(&account.id)).unwrap_err(), IN_PROGRESS);
    // This is the provider-exit callback, not the earlier cancellation request.
    (sign.dones.lock().unwrap().remove(0))(false);
    let held = other.lease_for_launch("claude", Some(&account.id)).unwrap().unwrap();
    assert_eq!(owner.remove(&account.id), Err(BUSY_REMOVE.into()));
    drop(held);
    owner.remove(&account.id).unwrap();
}

// codex-mission.ts:1744–1747: only the new, unpicked account lookup catches
// an unreadable list; a name selected explicitly cannot use the machine's login.
#[test]
fn a_broken_account_list_falls_back_only_for_a_new_unpicked_conversation() {
    let scratch = scratch();
    let store = Store::new(scratch.0.join("native"), scratch.0.join("electron")).unwrap();
    let (owner, _) = accounts(store.root());
    let owner = register(Arc::new(owner));
    let chosen = owner.add("codex", "Fixture").unwrap();
    let home = owner.home_for(&chosen.id);
    fs::write(owner.root().join(LIST), "{not a list").unwrap();
    // Actual turn admission and provider lifecycle, using the local synthetic app-server.
    let fake = concat!(env!("CARGO_MANIFEST_DIR"), "/../scripts/fixtures/m1-app-server.py");
    let _engine = native::hooks::install(store.clone(), Some((PathBuf::from("python3"), vec![fake.into(), "success".into()])));
    let _policy = NoPolicy::set();
    let teammate = crate::engine::Teammate {
        id: "tm_fixture".into(), name: "Fixture".into(), role: "Code".into(),
        runtime: Some("codex".into()), model: Some("synthetic-model".into()), account: None, busy: false,
        runs_in: "ask".into(), folder: Some(scratch.0.to_string_lossy().into_owned()),
    };
    let job = || native::Send {
        teammate: teammate.clone(), conversation: None, prompt: "Synthetic prompt".into(), model: None, effort: None,
    };
    let named = native::send_from(job(), native::Origin {
        account: Some(Some(chosen.id.clone())), ..Default::default()
    });
    assert!(named.is_err_and(|why| why == UNREADABLE), "an explicitly named account never falls back");
    assert_eq!(InProcess.accounts(Change::Remove(chosen.id.clone())), Err(UNREADABLE.into()));
    assert!(home.is_dir(), "an unreadable list does not authorize credential removal");

    let started = native::send_from(job(), native::Origin::default()).expect("the new unpicked route falls back");
    let turn = started.turn.unwrap_or_else(|| started.conversation_id.clone());
    let until = Instant::now() + Duration::from_secs(30);
    while native::owns(&started.conversation_id) {
        assert!(Instant::now() < until, "the synthetic turn did not finish");
        std::thread::sleep(Duration::from_millis(5));
    }
    let body = fs::read_to_string(store.write_path(&turn).unwrap()).unwrap();
    let header: Value = serde_json::from_str(body.lines().next().unwrap()).unwrap();
    assert_eq!(header["metadata"]["resolvedRouteId"], "codex:synthetic-model-account:default");
    assert!(header["metadata"]["account"].is_null());
    assert!(body.contains("run.completed"), "the fallback actually runs on the machine route");
    assert!(home.is_dir());
}

#[test]
fn a_failed_sign_in_keeps_its_lease_until_the_refusal_is_written() {
    let scratch = scratch();
    let (another_owner, _) = accounts(&scratch.0);
    let another_owner = Arc::new(another_owner);
    let checked = another_owner.clone();
    let login: Arc<Login> = Arc::new(move |_, home, _, done| {
        let id = home.file_name().unwrap().to_str().unwrap();
        drop(done); // Failed spawn returns no callback.
        assert_eq!(checked.lease_for_launch("claude", Some(id)).unwrap_err(), IN_PROGRESS);
        Err("synthetic failure".into())
    });
    let owner = Accounts::new(&scratch.0, login, Box::new(|| None), Box::new(|_, _| false));
    let account = owner.add("claude", "Fixture").unwrap();
    assert_eq!(owner.login(&account.id), Err(NO_SIGN_IN.into()));
    assert_eq!(owner.list().unwrap()[0].state, AccountState::Failed);
    assert!(another_owner.lease_for_launch("claude", Some(&account.id)).unwrap().is_some());
}

// agent-accounts.ts:76–79 changes only the record's name, even while another
// account operation owns a credential home. The live sign-in callback must not
// lose its state or the renamed label when it eventually writes.
#[test]
fn renaming_changes_only_the_label_while_a_sign_in_is_waiting() {
    let scratch = scratch();
    let (owner, sign) = accounts(&scratch.0);
    let waiting = owner.add("claude", "Pending").unwrap();
    let ready = owner.add("claude", "Ready").unwrap();
    finish_signin(&owner, &sign, &ready.id, true);
    owner.login(&waiting.id).unwrap();

    let (another_reader, _) = accounts(&scratch.0);
    another_reader.rename(&waiting.id, "New label").unwrap();
    let records = owner.list().unwrap();
    let renamed = records.iter().find(|a| a.id == waiting.id).unwrap();
    assert_eq!(renamed.state, AccountState::Waiting);
    assert_eq!(renamed.name, "New label");
    assert_eq!(renamed.agent, waiting.agent);
    let unchanged = records.iter().find(|a| a.id == ready.id).unwrap();
    assert_eq!(unchanged.name, ready.name);
    assert_eq!(unchanged.state, AccountState::Ready);
    assert_eq!(owner.for_new("claude").unwrap().as_deref(), Some(ready.id.as_str()));
    (sign.dones.lock().unwrap().remove(0))(false);
    let settled = owner.list().unwrap();
    assert_eq!(settled.iter().find(|a| a.id == waiting.id).unwrap().name, "New label");
    assert_eq!(settled.iter().find(|a| a.id == waiting.id).unwrap().state, AccountState::Failed);
    assert_eq!(settled.iter().find(|a| a.id == ready.id), Some(unchanged));
}
