//! Account rows and actions through the installed runtime's real Settings row.
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use rune::{Env, Runtime};

pub(super) fn fixture() -> (Runtime<State>, Arc<Accounts>, Arc<AtomicUsize>, Arc<AtomicUsize>) {
    static SERIAL: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!("settings-accounts-{}-{}", std::process::id(), SERIAL.fetch_add(1, Ordering::Relaxed)));
    let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let sign_ins = Arc::new(AtomicUsize::new(0));
    let cancellations = Arc::new(AtomicUsize::new(0));
    let asks = sign_ins.clone();
    let cancelled = cancellations.clone();
    let service = Arc::new(Accounts::new(&root, Arc::new(move |_, _, _, _| {
        asks.fetch_add(1, Ordering::Relaxed);
        let cancelled = cancelled.clone();
        Ok(Box::new(move || { cancelled.fetch_add(1, Ordering::Relaxed); }))
    }), Box::new(|| None), Box::new(|_, _| false)));
    let mut s = State::default();
    crate::agents_section::scene(&mut s);
    s.settings_panel.agents.as_mut().unwrap().retain(|f| matches!(f.id.as_str(), "codex" | "claude"));
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Runtimes);
    s.agent_accounts.fixture_accounts = Some(service.clone());
    s.data = Some(store);
    let mut rt = Runtime::new(s, |s, cx| crate::settings_panel::view(s, &Palette::new(cx.system_dark())),
        (1215.0, 1800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    (rt, service, sign_ins, cancellations)
}

pub(super) fn press(rt: &mut Runtime<State>, key: &str) {
    held_press(rt, key, |_| {});
    rt.update(|s, _| complete_in_test(s, Agent::Codex));
    rt.frame(0.02);
}

pub(super) fn held_press(rt: &mut Runtime<State>, key: &str, update: impl FnOnce(&mut State)) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key} in the Settings pane"));
    rt.pointer_down(x, y);
    update(&mut rt.state);
    rt.pointer_up(x, y);
    for _ in 0..12 { rt.frame(0.02); }
}

#[test]
fn the_account_lists_are_inside_only_their_installed_runtime_rows() {
    // No Electron case holds the node positions. Screens.tsx:2444–2452 and AgentAccountsSettings.tsx:57–60.
    let (mut rt, _, _, _) = fixture();
    let els = rt.elements();
    for agent in ["claude", "codex"] {
        let row = format!("agents-row-{agent}");
        let key = format!("accounts-{agent}");
        let item = els.iter().find(|e| e.key.as_deref() == Some(&key)).expect("installed account list");
        let parent = item.parent.map(|i| &els[i]).expect("runtime parent");
        let column = format!("agents-text-{agent}");
        assert_eq!(parent.key.as_deref(), Some(column.as_str()), "{agent} goes inside the text column");
        assert_eq!(parent.parent.and_then(|i| els[i].key.as_deref()), Some(row.as_str()),
            "{agent} must be inside its own runtime row");
        assert!((item.rect[2] - parent.rect[2]).abs() < 0.01, "account controls use the text column's width");
        assert_eq!(item.label.as_deref(), Some(format!("{agent} accounts").as_str()));
        assert!(!els.iter().any(|e| e.text.as_deref() == Some("Codex accounts") || e.text.as_deref() == Some("Claude Code accounts")));
    }
    rt.update(|s, _| s.settings_panel.agents.as_mut().unwrap().retain(|f| f.id == "codex"));
    rt.frame(0.02);
    assert!(rt.find("accounts-claude").is_none());
    assert!(rt.find("accounts-codex").is_some());
}

#[test]
fn adding_and_renaming_an_account_use_the_current_in_place_form() {
    // AgentAccountsSettings.tsx:68–71,97–107. The old Save has no right to a newer form.
    let (mut rt, service, logins, _) = fixture();
    press(&mut rt, "account-add-another-codex");
    assert!(rt.find("account-name").is_some());
    rt.paste("Work");
    rt.frame(0.02);
    press(&mut rt, "account-add");
    let [account]: [Account; 1] = service.list().unwrap().try_into().expect("one added account");
    assert_eq!((account.agent, account.name.as_str()), (Agent::Codex, "Work"));
    assert_eq!(logins.load(Ordering::Relaxed), 0, "Add does not sign in");
    let rename = format!("account-rename-{}", &account.id[8..16]);
    press(&mut rt, &rename);
    rt.update(|s, _| s.agent_accounts.form_mut(Agent::Codex).edit_name.replace_text("Work renamed"));
    rt.frame(0.02);
    held_press(&mut rt, "account-save-name", |s| s.agent_accounts.form_mut(Agent::Codex).editing = None);
    assert!(!rt.state.agent_accounts.busy(Agent::Codex), "the stale press must not queue a host operation");
    assert_eq!(service.list().unwrap()[0].name, "Work");
    rt.frame(0.1);
    press(&mut rt, &rename);
    rt.update(|s, _| s.agent_accounts.form_mut(Agent::Codex).edit_name.replace_text("Work renamed"));
    rt.frame(0.02);
    press(&mut rt, "account-save-name");
    assert_eq!(service.list().unwrap()[0].name, "Work renamed");
}

#[test]
fn sign_in_and_cancel_ask_the_account_host_once_each() {
    // AgentAccountsSettings.tsx:78–83. Add left the fake account ready to sign in.
    let (mut rt, service, logins, cancelled) = fixture();
    let work = service.add("codex", "Work").unwrap();
    let short = &work.id[8..16];
    rt.update(|s, _| reload(s));
    rt.frame(0.02);
    press(&mut rt, &format!("account-sign-in-{short}"));
    assert_eq!(logins.load(Ordering::Relaxed), 1);
    assert_eq!(service.list().unwrap()[0].state, AccountState::Waiting);
    press(&mut rt, &format!("account-cancel-{short}"));
    assert_eq!(cancelled.load(Ordering::Relaxed), 1);
    assert_ne!(service.list().unwrap()[0].state, AccountState::Waiting);
}

#[test]
fn deletion_cannot_cross_to_another_account_confirmation() {
    // AgentAccountsSettings.tsx:85–93 keeps confirmation inside the selected row.
    let (mut rt, service, _, _) = fixture();
    let first = service.add("codex", "Work").unwrap();
    let second = service.add("codex", "Personal").unwrap();
    rt.update(|s, _| reload(s));
    rt.frame(0.02);
    let remove_first = format!("account-remove-{}", &first.id[8..16]);
    press(&mut rt, &remove_first);
    held_press(&mut rt, "account-delete", |s| s.agent_accounts.form_mut(Agent::Codex).removing = Some(second.clone()));
    assert!(!rt.state.agent_accounts.busy(Agent::Codex), "the stale press must not queue a host operation");
    assert_eq!(service.list().unwrap(), [first.clone(), second.clone()]);
    rt.update(|_, _| {});
    for _ in 0..12 { rt.frame(0.02); }
    press(&mut rt, "account-keep");
    assert_eq!(service.list().unwrap(), [first, second]);
    assert!(rt.state.agent_accounts.form(Agent::Codex).removing.is_none(), "Keep closes the current question only");

}

// A sign-in that ends while the question is open changes the account's record: Delete still means this account.
#[test]
fn delete_still_works_when_the_account_changed_under_the_question() {
    let (mut rt, store, _, _) = fixture();
    let account = store.add("codex", "Work").unwrap();
    rt.update(|s, _| reload(s));
    rt.frame(0.02);
    press(&mut rt, &format!("account-remove-{}", &account.id[8..16]));
    store.rename(&account.id, "Studio").unwrap();
    rt.update(|s, _| reload(s));
    for _ in 0..12 { rt.frame(0.02); }
    press(&mut rt, "account-delete");
    assert!(store.list().unwrap().is_empty(), "{:?}", rt.state.agent_accounts.form(Agent::Codex).message);
}

#[test]
fn delete_this_account_removes_just_the_account_it_named() {
    // AgentAccountsSettings.tsx:85–93: the positive Delete press belongs to this account.
    let (mut fresh, store, _, _) = fixture();
    // The one asked about is not the first in the list, so taking the first away instead is seen.
    let kept = store.add("codex", "Keep me").unwrap();
    let only = store.add("codex", "Personal").unwrap();
    fresh.update(|s, _| reload(s));
    fresh.frame(0.02);
    press(&mut fresh, &format!("account-remove-{}", &only.id[8..16]));
    assert_eq!(fresh.state.agent_accounts.form(Agent::Codex).removing.as_ref(), Some(&only));
    let (x, y) = fresh.find("account-delete").unwrap();
    fresh.pointer_move(x, y);
    fresh.frame(0.02);
    press(&mut fresh, "account-delete");
    assert_eq!(store.list().unwrap(), [kept], "{:?}", fresh.state.agent_accounts.form(Agent::Codex).message);
}

// AgentAccountsSettings.tsx:68–71,78–93,97–107: a newly added
// account is not a sign-in. A successful sign-in changes the consumer's
// route; Keep does nothing, Delete removes the account and its owned home.
#[inline(never)]
fn job247_account_window(store: &crate::store::Store, service: Arc<Accounts>) -> Box<Runtime<State>> {
    let mut s = State::default();
    s.demo = true;
    s.browser.initialized = true;
    crate::agents_section::scene(&mut s);
    s.settings_panel.agents.as_mut().unwrap().retain(|f| f.id == "codex");
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Runtimes);
    s.agent_accounts.fixture_accounts = Some(service);
    s.data = Some(store.clone());
    reload(&mut s);
    let mut rt = Box::new(Runtime::new(s, |s, cx| crate::settings_panel::view(s, &Palette::new(cx.system_dark())),
        (1215.0, 1800.0), Env::new(true, 1.0)));
    rt.frame(0.0);
    rt
}

struct Job247AccountProfile(std::path::PathBuf);
impl Drop for Job247AccountProfile {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

#[test]
fn job247_account_add_sign_in_keep_and_delete_are_visible_to_a_fresh_owner_and_launch() {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = Job247AccountProfile(std::env::temp_dir().join(format!("locust-job247-account-{}-{}", std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed))));
    let store = crate::store::Store::new(root.0.join("native"), root.0.join("electron")).unwrap();
    let sign_ins = Arc::new(AtomicUsize::new(0));
    let service = || {
        let sign_ins = sign_ins.clone();
        Arc::new(Accounts::new(store.root(), Arc::new(move |_, _, _, done| {
            sign_ins.fetch_add(1, Ordering::Relaxed);
            done(true);
            Ok(Box::new(|| {}))
        }), Box::new(|| None), Box::new(|_, _| false)))
    };
    let owner = service();
    let mut rt = job247_account_window(&store, owner.clone());
    press(&mut rt, "account-add-another-codex");
    rt.paste("Fixture account");
    rt.frame(0.02);
    press(&mut rt, "account-add");
    let [added]: [Account; 1] = owner.list().unwrap().try_into().unwrap();
    assert_eq!(added.name, "Fixture account");
    assert_eq!(sign_ins.load(Ordering::Relaxed), 0);
    assert!(owner.for_new("codex").unwrap().is_none());
    let short = &added.id[8..16];
    press(&mut rt, &format!("account-sign-in-{short}"));
    assert_eq!(sign_ins.load(Ordering::Relaxed), 1);
    assert_eq!(owner.for_new("codex").unwrap().as_deref(), Some(added.id.as_str()));
    drop(rt);
    drop(owner);

    let owner = service();
    let mut fresh = job247_account_window(&store, owner.clone());
    let picked = owner.for_new("codex").unwrap();
    assert_eq!(picked.as_deref(), Some(added.id.as_str()));
    let expected_home = owner.home_for(&added.id);
    let env = owner.launch_env("codex", picked.as_deref()).unwrap();
    assert_eq!(env, locust_core::agent_accounts::env_for(Agent::Codex, &expected_home));
    assert!(expected_home.is_dir());
    let remove = format!("account-remove-{short}");
    assert!(fresh.find(&remove).is_some());
    assert!(fresh.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some("Signed in. New conversations use this account.")));
    press(&mut fresh, &remove);
    press(&mut fresh, "account-keep");
    assert!(owner.for_new("codex").unwrap().is_some());
    press(&mut fresh, &remove);
    press(&mut fresh, "account-delete");
    assert!(owner.list().unwrap().is_empty());
    assert!(owner.for_new("codex").unwrap().is_none());
    assert!(owner.launch_env("codex", Some(&added.id)).is_err());
    assert!(!expected_home.exists());
    drop(fresh);
    drop(owner);
    let after_owner = service();
    let after = job247_account_window(&store, after_owner.clone());
    assert!(after.find(&remove).is_none());
    assert!(after_owner.for_new("codex").unwrap().is_none());
    assert!(after_owner.launch_env("codex", None).unwrap().is_empty());
}

// Several account rows can wrap when a second account becomes Ready. A
// newly inserted action has its final hit rectangle only after layout settles.
// Check the visible pointer target, rather than pressing a moving transition.
fn job248_account_press(rt:&mut Runtime<State>,key:&str){
    rt.update(|_,tx|tx.scroll_into_view(key));
    rt.settle_all();
    for _ in 0..10 {rt.frame(0.05);}
    let drawn=rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref()==Some(key)).expect("current account control");
    let (x,y)=rt.find(key).unwrap();
    let target=rt.element_at(x,y).expect("the account control lies in the visible pane");
    assert!(target.path()==drawn.path||target.path().starts_with(&(drawn.path.clone()+"/")),"{key} must receive its own press");
    press(rt,key);
}

// AgentAccountsSettings.tsx:64,68–83. New-conversation routing survives
// rename, an actually canceled second sign-in, and another desktop's
// freshly loaded owner. The callback is a held child, not a real login.
#[test]
fn job248_account_rename_cancel_sign_in_and_pick_survive_fresh_owner_launch() {
    static NEXT:AtomicUsize=AtomicUsize::new(0);
    type Completion=Arc<Mutex<Option<Box<dyn FnOnce(bool)+Send>>>>;
    let root=Job247AccountProfile(std::env::temp_dir().join(format!("locust-job248-account-{}-{}",
        std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed))));
    let store=crate::store::Store::new(root.0.join("native"),root.0.join("electron")).unwrap();
    let (began,held)=mpsc::channel::<Completion>();
    let cancelled=Arc::new(AtomicUsize::new(0));
    let login:Arc<locust_core::agent_accounts::Login>=Arc::new({
        let cancelled=cancelled.clone();
        move|_,_,_,done|{
            let slot=Arc::new(Mutex::new(Some(done)));
            began.send(slot.clone()).unwrap();
            let cancelled=cancelled.clone();
            Ok(Box::new(move||{
                cancelled.fetch_add(1,Ordering::Relaxed);
                if let Some(done)=slot.lock().unwrap().take(){done(false);}
            }))
        }
    });
    let owner=Arc::new(Accounts::new(store.root(),login,Box::new(||None),Box::new(|_,_|false)));
    let first=owner.add("codex","Fixture one").unwrap();
    let second=owner.add("codex","Fixture two").unwrap();
    let mut rt=job247_account_window(&store,owner.clone());
    let a=&first.id[8..16];let b=&second.id[8..16];
    job248_account_press(&mut rt,&format!("account-sign-in-{a}"));
    let answer=held.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
    answer.lock().unwrap().take().unwrap()(true);
    rt.update(|s,_|reload(s));rt.frame(0.02);
    assert_eq!(owner.for_new("codex").unwrap().as_deref(),Some(first.id.as_str()));
    job248_account_press(&mut rt,&format!("account-sign-in-{b}"));
    let answer=held.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
    assert!(rt.find(&format!("account-cancel-{b}")).is_some());
    job248_account_press(&mut rt,&format!("account-cancel-{b}"));
    assert_eq!(cancelled.load(Ordering::Relaxed),1);
    assert!(answer.lock().unwrap().is_none());
    assert_eq!(owner.for_new("codex").unwrap().as_deref(),Some(first.id.as_str()));
    assert_eq!(owner.list().unwrap().iter().find(|x|x.id==second.id).unwrap().state,AccountState::Failed);
    // A new, deliberate sign-in can finish and move new conversations.
    job248_account_press(&mut rt,&format!("account-sign-in-{b}"));
    held.recv_timeout(std::time::Duration::from_secs(30)).unwrap().lock().unwrap().take().unwrap()(true);
    rt.update(|s,_|reload(s));rt.frame(0.02);
    assert_eq!(owner.list().unwrap().iter().find(|x|x.id==second.id).unwrap().state,AccountState::Ready);
    let started=rt.state.agent_accounts.jobs_started;
    job248_account_press(&mut rt,&format!("account-for-new-{b}"));
    assert_eq!(rt.state.agent_accounts.jobs_started,started+1,"one real route selection starts one job");
    assert_eq!(owner.for_new("codex").unwrap().as_deref(),Some(second.id.as_str()));
    job248_account_press(&mut rt,&format!("account-rename-{b}"));
    rt.paste(" renamed");rt.frame(0.02);
    job248_account_press(&mut rt,"account-save-name");
    assert_eq!(owner.list().unwrap().iter().find(|x|x.id==second.id).unwrap().name,"Fixture two renamed");
    drop(rt);drop(owner);
    let fresh_owner=Arc::new(Accounts::new(store.root(),Arc::new(|_,_,_,_| panic!("a read starts no login")),
        Box::new(||None),Box::new(|_,_|false)));
    let mut fresh=job247_account_window(&store,fresh_owner.clone());
    assert!(fresh.elements().iter().any(|e|!e.exiting&&e.text.as_deref()==Some("Fixture two renamed")));
    let picked=fresh_owner.for_new("codex").unwrap();
    assert_eq!(picked.as_deref(),Some(second.id.as_str()));
    assert_eq!(fresh_owner.launch_env("codex",picked.as_deref()).unwrap(),
        locust_core::agent_accounts::env_for(Agent::Codex,&fresh_owner.home_for(&second.id)));
    job248_account_press(&mut fresh,"account-for-new-this-computer-codex");
    assert!(fresh_owner.for_new("codex").unwrap().is_none());
    assert!(fresh_owner.launch_env("codex",None).unwrap().is_empty());
    drop(fresh);
    let reopened=job247_account_window(&store,fresh_owner);
    assert!(reopened.find("account-for-new-this-computer-codex").is_none());
    assert!(reopened.find(&format!("account-for-new-{b}")).is_some());
}
