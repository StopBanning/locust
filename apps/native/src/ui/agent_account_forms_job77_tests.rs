//! The window sends only through the real Accounts service, with one fixture-local fake sign-in.

use super::*;
use super::account_runtime_mount_tests::{fixture, held_press};
use rune::Runtime;

fn tap(rt: &mut Runtime<State>, key: &str) {
    held_press(rt, key, |_| {});
}

#[test]
fn agent_forms_keep_their_name_and_editing_target_when_the_other_runtime_changes() {
    // No Electron case names this geometry: AgentAccountsSettings.tsx:28–40,68–72,97–107 creates local state
    // for each instance, and Screens.tsx mounts one instance inside each installed runtime.
    let (mut rt, service, _, _) = fixture();
    let original = service.add("codex", "Client").unwrap();
    rt.update(|s, _| reload(s));
    rt.frame(0.02);

    tap(&mut rt, "account-add-another-claude");
    rt.paste("Studio");
    rt.frame(0.02);
    tap(&mut rt, &format!("account-rename-{}", &original.id[8..16]));
    rt.paste(" 2");
    rt.frame(0.02);
    let card = &rt.state.agent_accounts;
    assert_eq!(card.form(Agent::Claude).name.text, "Studio");
    assert!(card.form(Agent::Claude).adding);
    assert_eq!(card.form(Agent::Codex).editing.as_deref(), Some(original.id.as_str()));
    assert_eq!(card.form(Agent::Codex).edit_name.text, "Client 2");
    assert_eq!(rt.elements().iter().filter(|e| !e.exiting && e.label.as_deref() == Some("Account name")).count(), 2);

    tap(&mut rt, "account-save-name");
    rt.update(|s, _| complete_in_test(s, Agent::Codex));
    rt.frame(0.02);
    assert_eq!(service.list().unwrap()[0].name, "Client 2");
    assert_eq!(rt.state.agent_accounts.form(Agent::Claude).name.text, "Studio");
    tap(&mut rt, "account-add");
    rt.update(|s, _| complete_in_test(s, Agent::Claude));
    assert_eq!(service.list().unwrap().iter().map(|a| (a.agent, a.name.as_str())).collect::<Vec<_>>(),
        [(Agent::Codex, "Client 2"), (Agent::Claude, "Studio")]);
}

#[test]
fn blocked_host_reply_holds_only_its_runtime_busy_and_reports_the_refusal_under_it() {
    // AgentAccountsSettings.tsx:51–55,70,79–83,90,102,105: only this instance is busy; host is authority.
    let (mut rt, service, _, _) = fixture();
    let (enter, entered) = mpsc::channel();
    let (release, go) = mpsc::channel();
    let go = Mutex::new(go);
    let ui = std::thread::current().id();
    let login: Arc<locust_core::agent_accounts::Login> = Arc::new(move |_, _, _, _| {
        let worker = std::thread::current().id();
        enter.send(worker).unwrap();
        if worker == ui { return Err(locust_core::agent_accounts::NO_SIGN_IN.into()); }
        go.lock().unwrap().recv().unwrap();
        Err(locust_core::agent_accounts::NO_SIGN_IN.into())
    });
    let service = Arc::new(Accounts::new(service.root().parent().unwrap(), login, Box::new(|| None), Box::new(|_, _| false)));
    let account = service.add("claude", "Studio").unwrap();
    let another = service.add("codex", "Client").unwrap();
    rt.update(|s, _| {
        s.agent_accounts.fixture_accounts = Some(service);
        reload(s);
    });
    rt.frame(0.02);
    let short = &account.id[8..16];
    let sign_in = format!("account-sign-in-{short}");
    tap(&mut rt, &sign_in);
    assert!(rt.state.agent_accounts.busy(Agent::Claude));
    let worker = entered.recv().expect("Sign in went to the host");
    assert_ne!(worker, ui, "the host was called off frame");
    assert!(!rt.state.agent_accounts.busy(Agent::Codex));
    for (key, enabled) in [
        (sign_in, false),
        (format!("account-rename-{short}"), false),
        (format!("account-remove-{short}"), false),
        ("account-add-another-claude".into(), false),
        (format!("account-sign-in-{}", &another.id[8..16]), true),
        ("account-add-another-codex".into(), true),
    ] {
        let element = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key.as_str())).unwrap();
        // Disabled controls expose no focus stop.
        assert_eq!(element.focusable, enabled, "{key}");
    }
    tap(&mut rt, "account-add-another-codex");
    rt.paste("Other draft");
    rt.frame(0.02);
    // Reopening Settings or the model menu can also ask to read. The worker is still inside the store's serial lock.
    rt.update(|s, _| reload(s));
    assert_eq!(rt.state.agent_accounts.form(Agent::Codex).name.text, "Other draft");
    assert!(rt.state.agent_accounts.form(Agent::Claude).message.is_none());

    release.send(()).unwrap();
    rt.update(|s, _| complete_in_test(s, Agent::Claude));
    rt.frame(0.02);
    assert!(!rt.state.agent_accounts.busy(Agent::Claude));
    assert_eq!(rt.state.agent_accounts.form(Agent::Claude).message.as_deref(), Some(locust_core::agent_accounts::NO_SIGN_IN));
    assert!(rt.state.agent_accounts.form(Agent::Codex).message.is_none());
    assert_eq!(rt.state.agent_accounts.form(Agent::Codex).name.text, "Other draft");
    assert_eq!(rt.state.agent_accounts.accounts.iter().find(|a| a.id == account.id).unwrap().state, AccountState::Failed);
}

#[test]
fn finishing_a_saved_change_does_not_close_a_new_mounts_draft_or_change_its_name() {
    // No Electron test covers stale completions. AgentAccountsSettings.tsx:34–39 is local to a mount;
    // :90,99 close only the form that submitted. The store still keeps the completed request.
    let (mut rt, service, _, _) = fixture();
    tap(&mut rt, "account-add-another-codex");
    rt.paste("Kept by the store");
    rt.frame(0.02);
    tap(&mut rt, "account-add");
    assert!(rt.state.agent_accounts.busy(Agent::Codex));
    rt.update(|s, _| {
        s.agent_accounts.forget_forms();
        let form = s.agent_accounts.form_mut(Agent::Codex);
        form.adding = true;
        form.name = TextEdit::new("New form");
        complete_in_test(s, Agent::Codex);
    });
    assert_eq!(service.list().unwrap()[0].name, "Kept by the store");
    assert_eq!(rt.state.agent_accounts.accounts, service.list().unwrap());
    assert!(rt.state.agent_accounts.form(Agent::Codex).adding);
    assert_eq!(rt.state.agent_accounts.form(Agent::Codex).name.text, "New form");
}

// Both can be open in one agent's list: a name typed for a new account is not replaced by the one being renamed.
#[test]
fn renaming_an_account_leaves_the_name_typed_for_a_new_one() {
    let (mut rt, service, _, _) = fixture();
    let old = service.add("codex", "Client").unwrap();
    rt.update(|s, _| reload(s));
    rt.frame(0.02);
    tap(&mut rt, "account-add-another-codex");
    rt.paste("Studio");
    rt.frame(0.02);
    tap(&mut rt, &format!("account-rename-{}", &old.id[8..16]));
    let form = rt.state.agent_accounts.form(Agent::Codex);
    assert_eq!((form.name.text.as_str(), form.edit_name.text.as_str()), ("Studio", "Client"));
}

#[test]
fn the_same_unpainted_add_cannot_queue_twice() {
    // AgentAccountsSettings.tsx:51–55,97–102. Enter and the Add button can race one frame.
    let (mut rt, service, _, _) = fixture();
    tap(&mut rt, "account-add-another-codex");
    rt.paste("One");
    rt.frame(0.02);
    let key = rt.state.agent_accounts.form(Agent::Codex).add_key;
    let (x, y) = rt.find("account-add").expect("Add button drawn");
    rt.pointer_down(x, y);
    add_submit(&mut rt.state, &mut Tx::default(), Agent::Codex, key);
    rt.pointer_up(x, y);
    rt.frame(0.02);
    assert_eq!(rt.state.agent_accounts.jobs_started, 1);
    rt.update(|s, _| complete_in_test(s, Agent::Codex));
    assert_eq!(service.list().unwrap().len(), 1);
}

#[test]
fn an_account_that_started_a_turn_after_remove_opened_is_still_kept_by_the_host() {
    // AgentAccountsSettings.tsx:83–93 asks first. Electron main agent-accounts.ts rechecks in-use
    // when it receives the delete, not when the renderer first shows the question.
    use std::sync::atomic::{AtomicBool, Ordering};

    let (mut rt, base, _, _) = fixture();
    let in_use = Arc::new(AtomicBool::new(false));
    let running = in_use.clone();
    let login: Arc<locust_core::agent_accounts::Login> = Arc::new(|_, _, _, _| {
        panic!("this fixture never signs in")
    });
    let service = Arc::new(Accounts::new(base.root().parent().unwrap(), login, Box::new(|| None),
        Box::new(move |_, _| running.load(Ordering::Acquire))));
    let account = service.add("codex", "Studio").unwrap();
    let home = service.home_for(&account.id);
    let original = home.join("fixture.txt");
    std::fs::write(&original, "keep this file").unwrap();
    rt.update(|s, _| {
        s.agent_accounts.fixture_accounts = Some(service.clone());
        reload(s);
    });
    rt.frame(0.02);
    tap(&mut rt, &format!("account-remove-{}", &account.id[8..16]));
    assert!(rt.find("account-delete").is_some());
    held_press(&mut rt, "account-delete", |_| in_use.store(true, Ordering::Release));
    rt.update(|s, _| complete_in_test(s, Agent::Codex));
    let form = rt.state.agent_accounts.form(Agent::Codex);
    assert_eq!(form.message.as_deref(), Some(locust_core::agent_accounts::BUSY_REMOVE));
    assert_eq!(form.removing.as_ref(), Some(&account));
    assert_eq!(service.list().unwrap(), [account]);
    assert_eq!(std::fs::read_to_string(original).unwrap(), "keep this file");
}

#[test]
fn when_an_installed_agent_disappears_only_its_own_open_form_is_forgotten() {
    // Screens.tsx mounts AgentAccountsSettings only inside the installed agent's row.
    let (mut rt, _, _, _) = fixture();
    tap(&mut rt, "account-add-another-claude");
    rt.paste("Discard me");
    rt.frame(0.02);
    tap(&mut rt, "account-add-another-codex");
    rt.paste("Keep me");
    rt.frame(0.02);

    rt.update(|s, _| {
        let row = s.settings_panel.agents.as_mut().unwrap().iter_mut().find(|f| f.id == "claude").unwrap();
        row.installed = false;
        assert!(reconcile_mounts(s));
    });
    rt.frame(0.02);
    assert!(rt.find("accounts-claude").is_none());
    assert_eq!(rt.state.agent_accounts.form(Agent::Codex).name.text, "Keep me");
    rt.update(|s, _| {
        let row = s.settings_panel.agents.as_mut().unwrap().iter_mut().find(|f| f.id == "claude").unwrap();
        row.installed = true;
        assert!(!reconcile_mounts(s));
    });
    rt.frame(0.02);
    assert!(rt.find("account-add-another-claude").is_some());
    assert!(rt.state.agent_accounts.form(Agent::Claude).name.text.is_empty());
    assert!(rt.state.agent_accounts.form(Agent::Codex).adding);
}

#[test]
fn both_agent_saves_keep_their_own_host_answer_when_both_are_pending() {
    // AgentAccountsSettings.tsx:51–55 allows separate mounted instances to wait independently.
    // agentAccounts.ts:14–25 reads the host list; neither account can disappear on another completion.
    let (mut rt, store, _, _) = fixture();
    tap(&mut rt, "account-add-another-claude");
    rt.paste("Studio");
    rt.frame(0.02);
    tap(&mut rt, "account-add");
    assert!(rt.state.agent_accounts.busy(Agent::Claude));
    tap(&mut rt, "account-add-another-codex");
    rt.paste("Client");
    rt.frame(0.02);
    let key = rt.state.agent_accounts.form(Agent::Codex).add_key;
    add_submit(&mut rt.state, &mut Tx::default(), Agent::Codex, key);
    assert!(rt.state.agent_accounts.busy(Agent::Codex));

    // Ask for Codex’s worker answer while Claude also has a job. Neither can clear the other’s saved row.
    complete_in_test(&mut rt.state, Agent::Codex);
    complete_in_test(&mut rt.state, Agent::Claude);
    let names = |accounts: &[Account]| {
        let mut names: Vec<_> = accounts.iter().map(|a| (a.agent.as_str(), a.name.clone())).collect();
        names.sort();
        names
    };
    let expected = [("claude", "Studio".to_owned()), ("codex", "Client".to_owned())];
    assert_eq!(names(&store.list().unwrap()), expected);
    assert_eq!(names(&rt.state.agent_accounts.accounts), expected);
    assert!(!rt.state.agent_accounts.form(Agent::Claude).adding);
    assert!(!rt.state.agent_accounts.form(Agent::Codex).adding);
}

#[test]
fn asking_for_accounts_during_a_write_is_not_lost_when_the_agent_page_closes() {
    // Electron's local action awaits the refresh of the shared list (renderer/src/agentAccounts.ts:14–25).
    // A picker's refresh during a write must not leave the other runtime's newly signed-in account stale.
    let (mut rt, base, _, _) = fixture();
    let (claude_finished, finish_claude) = mpsc::channel::<Box<dyn FnOnce(bool) + Send>>();
    let (codex_waiting, wait_for_codex) = mpsc::channel();
    let (release_codex, finish_codex) = mpsc::channel();
    let finish_codex = Mutex::new(finish_codex);
    let login: Arc<locust_core::agent_accounts::Login> = Arc::new(move |agent, _, _, done| {
        if agent == Agent::Claude {
            claude_finished.send(done).unwrap_or_else(|_| panic!("Claude finish not used"));
            return Ok(Box::new(|| {}));
        }
        codex_waiting.send(()).unwrap();
        finish_codex.lock().unwrap().recv().unwrap();
        Err(locust_core::agent_accounts::NO_SIGN_IN.into())
    });
    let store = Arc::new(Accounts::new(base.root().parent().unwrap(), login, Box::new(|| None), Box::new(|_, _| false)));
    let claude = store.add("claude", "Studio").unwrap();
    let codex = store.add("codex", "Client").unwrap();
    store.login(&claude.id).unwrap();
    rt.update(|s, _| {
        s.agent_accounts.fixture_accounts = Some(store.clone());
        reload(s);
    });
    rt.frame(0.02);
    tap(&mut rt, &format!("account-sign-in-{}", &codex.id[8..16]));
    assert!(rt.state.agent_accounts.busy(Agent::Codex));
    wait_for_codex.recv().unwrap();
    finish_claude.recv().unwrap()(true);
    rt.update(|s, _| {
        if crate::pages::is(s, crate::pages::Page::Settings) {
            crate::pages::show(s, crate::pages::Page::Conversation);
        }
        reload(s);
        assert_eq!(s.agent_accounts.accounts.iter().find(|a| a.id == claude.id).unwrap().state, AccountState::Waiting);
    });
    release_codex.send(()).unwrap();
    complete_in_test(&mut rt.state, Agent::Codex);
    assert_eq!(rt.state.agent_accounts.accounts.iter().find(|a| a.id == claude.id).unwrap().state, AccountState::Ready);
    assert!(rt.state.agent_accounts.for_new.contains(&claude.id), "the next conversation can pick the host's account");
}

// case: AgentAccountsSettings.tsx:51–55,118–119 — a rejected call has a receipt under its own agent only.
#[test]
fn a_sign_in_request_that_loses_its_host_reply_says_what_failed_only_on_its_own_row() {
    let (mut rt, store, _, _) = fixture();
    let login: Arc<locust_core::agent_accounts::Login> = Arc::new(|_, _, _, _| {
        // Refusal at the transport boundary, not a service's domain error (which keeps its own wording).
        panic!("the test host loses its reply")
    });
    let store = Arc::new(Accounts::new(store.root().parent().unwrap(), login,
        Box::new(|| None), Box::new(|_, _| false)));
    let work = store.add("claude", "Work").unwrap();
    let personal = store.add("codex", "Personal").unwrap();
    rt.update(|s, _| {
        s.agent_accounts.fixture_accounts = Some(store);
        reload(s);
    });
    rt.frame(0.02);

    tap(&mut rt, &format!("account-sign-in-{}", &work.id[8..16]));
    let pending = rt.state.agent_accounts.jobs.get(&Agent::Claude).expect("Sign in called the host");
    assert!(matches!(pending.answer.recv_timeout(std::time::Duration::from_secs(10)), Err(mpsc::RecvTimeoutError::Disconnected)), "wait for the failing host, without timing");
    rt.update(|s, _| assert!(poll(s)));
    rt.frame(0.02);
    let nodes = rt.elements();
    let alert = nodes.iter().find(|e| e.key.as_deref() == Some("accounts-alert-claude")).expect("rendered failure receipt");
    assert_eq!(alert.role, "alert");
    assert_eq!(alert.text.as_deref(), Some("The account could not be changed. Your other accounts are unchanged."));
    assert!(!nodes.iter().any(|e| e.key.as_deref() == Some("accounts-alert-codex")), "failure stays on the Claude form");
    assert!(!rt.state.agent_accounts.busy(Agent::Claude));
    assert_eq!(rt.state.agent_accounts.accounts.iter().find(|a| a.id == personal.id), Some(&personal));
}
