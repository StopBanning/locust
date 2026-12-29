//! Settings › AI agents: other accounts for Claude Code and Codex (Electron `AgentAccountsSettings.tsx`, 0.797). One
//! row per account: this computer's own sign-in first, then each added one with where its sign-in stands, and Sign in,
//! Rename and Remove. Adding one opens its name in place; removing one asks first. The accounts and their sign-ins are
//! `locust_core::agent_accounts`'s.

use super::*;
use locust_core::agent_accounts::{Account, AccountState, Agent, Change, Snapshot};
#[cfg(any(test, feature = "tooling"))]
use locust_core::agent_accounts::Accounts;
use std::sync::mpsc;
#[cfg(any(test, feature = "tooling"))]
use std::sync::Arc;
#[cfg(test)]
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// State that disappears when this agent's account section unmounts (Electron's local useState).
#[derive(Default)]
pub(super) struct Form {
    pub adding: bool,
    pub name: TextEdit,
    pub editing: Option<String>,
    /// The new name for the account being renamed: Add's own name can be open at the same time.
    pub edit_name: TextEdit,
    pub removing: Option<Account>,
    pub message: Option<String>,
    add_key: u64,
    edit_key: u64,
    remove_key: u64,
}

/// A sign-in started under a failed turn, for the account that turn ran on.
struct ThreadSignIn {
    agent: Agent,
    account: String,
    mission: String,
    /// The press has not been answered yet.
    sent: bool,
    refused: Option<String>,
}

#[derive(Default)]
pub(super) struct Card {
    pub accounts: Vec<Account>,
    claude: Form,
    codex: Form,
    next_key: u64,
    read_error: Option<String>,
    reload_after_changes: bool,
    pub read_at: Option<Instant>,
    /// The added accounts new conversations run on, one per agent at most (`Accounts::for_new`, Electron `forNew`).
    pub for_new: Vec<String>,
    waker: Option<rune::Waker>,
    jobs: std::collections::HashMap<Agent, Pending>,
    reading: Option<(Option<std::path::PathBuf>, mpsc::Receiver<Result<Snapshot, String>>)>,
    chip: Option<ChipChange>,
    thread_sign_ins: Vec<ThreadSignIn>,
    #[cfg(test)]
    pub(super) hold_chip: Option<Box<dyn FnOnce()+Send>>,
    #[cfg(test)]
    hold_read: Option<mpsc::Receiver<()>>,
    #[cfg(test)]
    jobs_started: usize,
    #[cfg(any(test, feature = "tooling"))]
    fixture_accounts: Option<Arc<Accounts>>,
}

impl Card {
    pub(super) fn set_waker(&mut self, waker: rune::Waker) {
        self.waker = Some(waker);
    }

    /// The accounts have been read, so one that is not here is really gone.
    pub(super) fn known(&self) -> bool { self.read_at.is_some() && self.read_error.is_none() }

    pub(super) fn form(&self, agent: Agent) -> &Form {
        match agent { Agent::Claude => &self.claude, Agent::Codex => &self.codex }
    }

    pub(super) fn form_mut(&mut self, agent: Agent) -> &mut Form {
        match agent { Agent::Claude => &mut self.claude, Agent::Codex => &mut self.codex }
    }

    pub(super) fn forget_forms(&mut self) {
        self.forget_form(Agent::Claude);
        self.forget_form(Agent::Codex);
        self.read_error = None;
    }

    fn forget_form(&mut self, agent: Agent) -> bool {
        let form = self.form_mut(agent);
        let changed = form.adding || form.editing.is_some() || form.removing.is_some() || form.message.is_some()
            || !form.name.text.is_empty();
        if changed { *form = Form::default(); }
        // A submitted operation still belongs to the store, even if Settings closed. Its list may
        // land, but a completion for the old mount cannot close a replacement form or announce an error there.
        if let Some(job) = self.jobs.get_mut(&agent) { job.form_is_mounted = false; }
        changed
    }

    fn form_key(&mut self) -> u64 {
        self.next_key += 1;
        self.next_key
    }

    fn busy(&self, agent: Agent) -> bool { self.jobs.contains_key(&agent) }
}

#[cfg(test)]
thread_local! {
    /// A test's own accounts: the process-wide slot handed one window's fixture to another test running beside it
    /// (job 77's shared-run discovery failures). Jobs capture their Arc before leaving the window thread.
    static TEST_ACCOUNTS: std::cell::RefCell<Option<Arc<Accounts>>> = const { std::cell::RefCell::new(None) };
}

enum Access {
    /// The accounts themselves, for tests and pictures: the app always asks its engine.
    #[cfg(any(test, feature = "tooling"))]
    Here(Arc<Accounts>),
    /// A window beside a separate engine; tests hold their accounts themselves.
    #[cfg_attr(test, allow(dead_code))]
    Local(locust_core::store::Store),
}

impl Access {
    fn request(&self, change: Change) -> Result<Snapshot, String> {
        match self {
            #[cfg(any(test, feature = "tooling"))]
            Self::Here(accounts) => accounts.request(change),
            Self::Local(store) => {
                if locust_core::engine_api::shared() {
                    locust_core::engine_api::api().accounts(change)
                } else {
                    locust_core::native::accounts_for(store).request(change)
                }
            }
        }
    }
    fn home_for(&self, id: &str) -> std::path::PathBuf {
        match self {
            #[cfg(any(test, feature = "tooling"))]
            Self::Here(accounts) => accounts.home_for(id),
            Self::Local(store) => store.root().join(locust_core::agent_accounts::FOLDER).join(id),
        }
    }
    fn add(&self, runtime: &str, name: &str) -> Result<(), String> {
        self.request(Change::Add { runtime: runtime.into(), name: name.into() }).map(|_| ())
    }
    fn rename(&self, id: &str, name: &str) -> Result<(), String> {
        self.request(Change::Rename { id: id.into(), name: name.into() }).map(|_| ())
    }
    fn login(&self, id: &str) -> Result<(), String> { self.request(Change::Login(id.into())).map(|_| ()) }
    fn cancel(&self, id: &str) -> Result<(), String> { self.request(Change::Cancel(id.into())).map(|_| ()) }
    fn remove(&self, id: &str) -> Result<(), String> { self.request(Change::Remove(id.into())).map(|_| ()) }
    fn use_for_new(&self, runtime: &str, id: Option<&str>) -> Result<(), String> {
        self.request(Change::UseForNew { runtime: runtime.into(), id: id.map(str::to_owned) }).map(|_| ())
    }
}

/// The process that can admit turns holds the account owner. In a separately
/// running engine the window never constructs a second live sign-in handle.
fn accounts(s: &State) -> Option<Access> {
    #[cfg(any(test, feature = "tooling"))]
    if let Some(accounts) = &s.agent_accounts.fixture_accounts {
        return Some(Access::Here(accounts.clone()));
    }
    #[cfg(test)]
    {
        TEST_ACCOUNTS.with_borrow(Clone::clone).map(Access::Here)
    }
    #[cfg(not(test))]
    {
        s.data.clone().map(Access::Local)
    }
}

fn profile(s: &State) -> Option<std::path::PathBuf> {
    s.data.as_ref().map(|store| store.root().to_path_buf())
}

#[cfg(test)]
pub(super) struct AccountsTestGuard(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

#[cfg(test)]
impl Drop for AccountsTestGuard {
    fn drop(&mut self) {
        clear_accounts();
    }
}

#[cfg(test)]
pub(super) fn test_guard() -> AccountsTestGuard {
    static TEST_LOCK: Mutex<()> = Mutex::new(());
    AccountsTestGuard(TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner()))
}

#[cfg(test)]
pub(super) fn use_accounts(accounts: Accounts) {
    let arc = locust_core::agent_accounts::register(Arc::new(accounts));
    TEST_ACCOUNTS.with_borrow_mut(|held| *held = Some(arc));
}

#[cfg(test)]
pub(super) fn clear_accounts() {
    TEST_ACCOUNTS.with_borrow_mut(|held| *held = None);
}

pub(super) fn reload(s: &mut State) {
    // The same store serializes changes. A read here must not join its lock on the window thread.
    if !s.agent_accounts.jobs.is_empty() {
        s.agent_accounts.reload_after_changes = true;
        return;
    }
    let Some(accounts) = accounts(s) else {
        s.agent_accounts.accounts.clear();
        return;
    };
    // Older window fixtures seed their initial snapshot synchronously. Fixtures
    // with a presentation waker exercise the same worker path as the app.
    #[cfg(test)]
    if s.agent_accounts.waker.is_none() {
        land_read(s, accounts.request(Change::Read));
        return;
    }
    if s.agent_accounts.reading.is_none() {
        let (send, receive) = mpsc::channel();
        s.agent_accounts.reading = Some((profile(s), receive));
        let wake = s.agent_accounts.waker.clone();
        #[cfg(test)]
        let hold = s.agent_accounts.hold_read.take();
        let _ = std::thread::Builder::new().name("locust-account-read".into()).spawn(move || {
            let _wake = CompletionWake(wake);
            let send = send;
            #[cfg(test)]
            if let Some(hold) = hold { let _ = hold.recv(); }
            let _ = send.send(accounts.request(Change::Read));
        });
    }
}

fn land_read(s: &mut State, answer: Result<Snapshot, String>) {
    match answer {
        Ok(snapshot) => {
            s.agent_accounts.accounts = snapshot.accounts;
            s.agent_accounts.for_new = snapshot.for_new;
            s.agent_accounts.read_error = None;
        },
        Err(why) => s.agent_accounts.read_error = Some(why),
    }
    s.agent_accounts.read_at = Some(Instant::now());
}

/// Called from the Settings tick already reached by the window. A worker never needs an
/// input event to land. After that, Electron refreshes waiting sign-ins once per second.
pub(super) fn schedule(s: &State, tx: &mut Tx) {
    if s.agent_accounts.jobs.is_empty() && s.agent_accounts.reading.is_none() && waiting_here(s) {
        let age = s.agent_accounts.read_at.map(|at| at.elapsed()).unwrap_or_default();
        tx.wake_after(Duration::from_secs(1).saturating_sub(age));
    }
}

pub(super) fn poll(s: &mut State) -> bool {
    let mut changed = poll_chip(s);
    if let Some(answer) = s.agent_accounts.reading.as_ref().and_then(|(_, r)| match r.try_recv() {
        Ok(answer) => Some(answer),
        Err(mpsc::TryRecvError::Empty) => None,
        Err(mpsc::TryRecvError::Disconnected) => Some(Err(CHANGE_FAILED.into())),
    }) {
        let (requested, _) = s.agent_accounts.reading.take().unwrap();
        if requested == profile(s) {
            land_read(s, answer);
            changed = true;
        } else {
            reload(s);
        }
    }
    for agent in [Agent::Claude, Agent::Codex] {
        let answer = s.agent_accounts.jobs.get(&agent).and_then(|pending| match pending.answer.try_recv() {
            Ok(answer) => Some(answer),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Answer {
                result: Err(CHANGE_FAILED.into()), refreshed: None,
            }),
        });
        if let Some(answer) = answer {
            finish(s, agent, answer);
            changed = true;
        }
    }
    if changed {
        // A picker or another screen may have requested a whole-store read, not just
        // the runtime whose worker finished. Keep that request across the serial writes.
        if s.agent_accounts.jobs.is_empty() && std::mem::take(&mut s.agent_accounts.reload_after_changes) {
            reload(s);
        }
        return true;
    }
    if !waiting_here(s) || !s.agent_accounts.jobs.is_empty()
        || s.agent_accounts.read_at.is_some_and(|at| at.elapsed() < Duration::from_secs(1))
    {
        return false;
    }
    let before = s.agent_accounts.accounts.clone();
    let previous_pick = s.agent_accounts.for_new.clone();
    reload(s);
    s.agent_accounts.accounts != before || s.agent_accounts.for_new != previous_pick
}

fn waiting_here(s: &State) -> bool {
    let in_thread = |id: &str| s.agent_accounts.thread_sign_ins.iter().any(|one| one.account == id);
    s.agent_accounts.accounts.iter().any(|a| a.state == AccountState::Waiting && (active(s, a.agent) || in_thread(&a.id)))
}

const CHANGE_FAILED: &str = "The account could not be changed. Your other accounts are unchanged.";

#[derive(Clone, Copy)]
enum ChangesForm {
    None,
    Add(u64),
    Rename(u64),
    Remove(u64),
}

pub(super) struct CompletionWake(pub(super) Option<rune::Waker>);

impl Drop for CompletionWake {
    fn drop(&mut self) {
        if let Some(wake) = &self.0 {
            wake();
        }
    }
}

struct Pending {
    answer: mpsc::Receiver<Answer>,
    changed_form: ChangesForm,
    form_is_mounted: bool,
    profile: Option<std::path::PathBuf>,
}

struct Answer {
    result: Result<(), String>,
    refreshed: Option<Refreshed>,
}

struct Refreshed {
    list: Result<Vec<Account>, String>,
    for_new: Result<Option<String>, String>,
}

/// AgentAccountsSettings.tsx:51–55. Busy belongs to this runtime; the store does every
/// mutation and its policy checks off the frame, and remains the source of the visible list.
fn act(s: &mut State, tx: &mut Tx, agent: Agent, changed_form: ChangesForm, f: impl FnOnce(&Access) -> Result<(), String> + Send + 'static) {
    if s.agent_accounts.busy(agent) { return; }
    let Some(accounts) = accounts(s) else { return };
    let (send, answer) = mpsc::channel();
    s.agent_accounts.reading = None; // an older snapshot cannot overwrite this change
    s.agent_accounts.form_mut(agent).message = None;
    s.agent_accounts.jobs.insert(agent, Pending { answer, changed_form, form_is_mounted: true, profile: profile(s) });
    #[cfg(test)]
    { s.agent_accounts.jobs_started += 1; }
    schedule(s, tx);
    let wake = s.agent_accounts.waker.clone();
    let _ = std::thread::Builder::new().name("locust-account-change".into()).spawn(move || {
        let _wake = CompletionWake(wake);
        let send = send;
        let result = f(&accounts);
        let (list, for_new) = match accounts.request(Change::Read) {
            Ok(snapshot) => {
                let only: Vec<_> = snapshot.accounts.into_iter().filter(|a| a.agent == agent).collect();
                let picked = snapshot.for_new.into_iter().find(|id| only.iter().any(|a| &a.id == id));
                (Ok(only), Ok(picked))
            }
            Err(why) => (Err(why.clone()), Err(why)),
        };
        let _ = send.send(Answer { result, refreshed: Some(Refreshed { list, for_new }) });
    });
}

fn finish(s: &mut State, agent: Agent, answer: Answer) {
    let Some(pending) = s.agent_accounts.jobs.remove(&agent) else { return; };
    if pending.profile != profile(s) {
        s.agent_accounts.reload_after_changes = true;
        return;
    }
    let card = &mut s.agent_accounts;
    // A worker that never replied has no replacement snapshot. Like a rejected action in
    // AgentAccountsSettings.tsx:51–55, its receipt belongs only to the runtime that sent it.
    if let Some(Refreshed { list, for_new }) = answer.refreshed {
        match list {
            Ok(only) => {
                match for_new {
                    Ok(picked) => {
                        let was: Vec<_> = card.accounts.iter().filter(|x| x.agent == agent).map(|x| x.id.clone()).collect();
                        card.for_new.retain(|id| !was.contains(id));
                        card.for_new.extend(picked);
                        card.read_error = None;
                    }
                    Err(error) => card.read_error = Some(error),
                }
                card.accounts.retain(|x| x.agent != agent);
                card.accounts.extend(only);
            }
            Err(error) => card.read_error = Some(error),
        }
    }
    for one in card.thread_sign_ins.iter_mut().filter(|one| one.sent && one.agent == agent) {
        one.sent = false;
        one.refused = answer.result.as_ref().err().cloned();
    }
    if !pending.form_is_mounted || !active(s, agent) { return; }
    let form = s.agent_accounts.form_mut(agent);
    match answer.result {
        Err(why) => form.message = Some(why),
        Ok(()) => match pending.changed_form {
            ChangesForm::Add(key) if form.add_key == key => {
                form.adding = false;
                form.name = TextEdit::default();
            }
            ChangesForm::Rename(key) if form.edit_key == key => form.editing = None,
            ChangesForm::Remove(key) if form.remove_key == key => form.removing = None,
            _ => {}
        },
    }
}

#[cfg(test)]
pub(super) fn complete_in_test(s: &mut State, agent: Agent) {
    if let Some(chip) = &mut s.agent_accounts.chip {
        let answer = chip.answer.recv().expect("chip worker sent its answer");
        let (send, next) = mpsc::channel();
        send.send(answer).unwrap();
        chip.answer = next;
        poll_chip(s);
    }
    if let Some(job) = s.agent_accounts.jobs.get_mut(&agent) {
        let answer = job.answer.recv().expect("account fixture worker sent its answer");
        let (send, next) = mpsc::channel();
        send.send(answer).unwrap_or_else(|_| panic!("fixture completion channel was closed"));
        job.answer = next;
        poll(s);
    }
}

fn blocked() -> bool {
    locust_core::org_policy::feature_refusal(Some(&locust_core::org_policy::current()), "accounts").is_some()
}

fn state_sentence(state: AccountState) -> &'static str {
    match state {
        AccountState::Waiting => "Finish signing in in your browser. This waits for the agent.",
        AccountState::Ready => "Signed in.",
        AccountState::Failed => "Sign-in did not finish. Your other accounts are unchanged.",
        AccountState::New => "Ready to sign in.",
    }
}

/// `.lc-agentaccounts .lc-button`: the page's button, 28 high and 8 across (shell.css `height: 28px; padding: 0 space-4`).
fn sized(e: El) -> El {
    e.h(28.0).px(8.0).border_layout()
}

fn button(l: &crate::look::controls::Look, label: &str, key: String) -> El {
    sized(crate::look::controls::button(l, label, crate::look::controls::Tone::Neutral, false)).key(key)
}

/// `border-bottom: 1px solid var(--lc-border-hairline)` under each row, and the list's `border-top`.
fn rule(l: &crate::look::controls::Look, key: String) -> El {
    el().w_full().h(1.0).fill(l.c("border-hairline")).key(key).a11y_hidden()
}

/// `.lc-agentaccounts__add`: Add another account, its plus (13) before the words, 8 below the list, at the start.
fn add_another(l: &crate::look::controls::Look, key: String, disabled: bool) -> El {
    const WORDS: &str = "Add another account";
    let mut e = row()
        .h(28.0)
        .px(8.0)
        .gap(7.0)
        .center_y()
        .radius(l.t.px("radius-control"))
        .fill(l.c("bg-control"))
        .border(1.0, l.c("border-control")).border_layout()
        .child(crate::look::controls::glyph(l, &crate::look::icons::PLUS, 13.0, Some(l.c("text-secondary"))).key(format!("{key}-plus")))
        .child(text(WORDS).font(l.ty.body).color(l.c("text-secondary")));
    if disabled {
        e = e.opacity(0.5);
    } else {
        let ease = rune::Curve::tween(crate::look::motion::ACCOUNT_CONTROL_HOVER_SECONDS, rune::Easing::EASE);
        e = e.hover(l.c("hover-surface")).hover_border(l.c("hover-border")).hover_motion(ease, ease).press_scale(0.98);
    }
    e.focusable(!disabled).focus_ring(2.0, 2.0, l.c("focus-ring")).role("button").label(WORDS).disabled(disabled).key(key).self_start().mt(l.t.px("space-4")) // shell.css .lc-agentaccounts__add margin-top
}

/// A button that can be refused (`disabled={busy || blocked}`): drawn faded and given nothing to do, as a disabled
/// `<button>` takes no press.
fn may_press(l: &crate::look::controls::Look, label: &str, key: String, disabled: bool, press: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    let e = sized(crate::look::controls::button(l, label, crate::look::controls::Tone::Neutral, disabled)).key(key);
    if disabled { e } else { e.on_press_tx(press) }
}

/// `This ${windowWords().computer}'s sign-in`: "This Mac's sign-in" on a Mac, "This PC's sign-in" elsewhere.
pub(super) fn this_sign_in(words: locust_core::machine_words::MachineWords) -> String {
    format!("This {}'s sign-in", words.computer)
}

fn active(s: &State, agent: Agent) -> bool {
    crate::pages::is(s, crate::pages::Page::Settings)
        && crate::settings_panel::shown_page(s) == Some(crate::settings_pages::SettingsPageId::Runtimes)
        && s.settings_panel.agents.as_ref().is_some_and(|found| {
            found.iter().any(|f| f.id == agent.as_str() && f.installed)
        })
}

/// Screens.tsx mounts the form only in an installed runtime's row. Losing that runtime
/// must forget its draft without affecting another row that is still mounted or the saved accounts.
pub(super) fn reconcile_mounts(s: &mut State) -> bool {
    let mut changed = false;
    for agent in [Agent::Claude, Agent::Codex] {
        if !active(s, agent) {
            changed |= s.agent_accounts.forget_form(agent);
        }
    }
    changed
}

fn same_account(s: &State, drawn: &Account) -> bool {
    active(s, drawn.agent) && s.agent_accounts.accounts.contains(drawn)
}

fn button_allowed(s: &mut State, tx: &mut Tx, drawn: &Account, command: fn(&Access, &str) -> Result<(), String>) {
    if same_account(s, drawn) && !blocked() {
        let id = drawn.id.clone();
        act(s, tx, drawn.agent, ChangesForm::None, move |a| command(a, &id));
    }
}

/// A press under a failed turn, where no Settings row stands: the account as it was drawn, or nothing.
fn from_the_thread(s: &mut State, tx: &mut Tx, drawn: &Account, command: fn(&Access, &str) -> Result<(), String>) {
    if s.agent_accounts.accounts.contains(drawn) && !blocked() {
        let id = drawn.id.clone();
        act(s, tx, drawn.agent, ChangesForm::None, move |a| command(a, &id));
    }
}

/// What a turn that failed signed out says when it ran on an added account: that account's own sign-in, never this
/// computer's, which would leave the account as it was. None for an account that is not here any more.
pub(super) fn signed_out_note(s: &State, l: &crate::look::controls::Look, mission: &str, account: &str) -> Option<El> {
    let card = &s.agent_accounts;
    let account = card.accounts.iter().find(|a| a.id == account)?.clone();
    let mine = card.thread_sign_ins.iter().find(|one| one.account == account.id && one.mission == mission);
    let busy = card.busy(account.agent);
    if account.state == AccountState::Waiting {
        let asked = account.clone();
        let cancel = crate::rerun_note::press(l, None, "Cancel sign-in", busy).key("sign-in-action");
        let cancel = if busy { cancel } else {
            cancel.on_press_tx(move |s: &mut State, tx| from_the_thread(s, tx, &asked, Access::cancel))
        };
        return Some(crate::rerun_note::view(l, Some(state_sentence(AccountState::Waiting).into()), cancel).flex_wrap());
    }
    if account.state == AccountState::Ready && mine.is_some_and(|one| !one.sent && one.refused.is_none()) {
        return Some(crate::failure_offers::signed_in_again(s, l, &account.name));
    }
    let sentence = match mine.and_then(|one| one.refused.clone()) {
        Some(why) => why,
        None if mine.is_some() && account.state == AccountState::Failed => state_sentence(AccountState::Failed).into(),
        None => locust_core::failure_words::signed_out_account_sentence(account.agent.as_str(), &account.name),
    };
    let off = busy || blocked();
    let sign_in = crate::rerun_note::press(l, None, "Sign in", off).key("sign-in-action");
    let mission = mission.to_owned();
    let sign_in = if off { sign_in } else {
        sign_in.on_press_tx(move |s: &mut State, tx| {
            if s.agent_accounts.busy(account.agent) { return; }
            s.agent_accounts.thread_sign_ins.retain(|one| one.mission != mission);
            s.agent_accounts.thread_sign_ins.push(ThreadSignIn { agent: account.agent, account: account.id.clone(), mission: mission.clone(), sent: true, refused: None });
            from_the_thread(s, tx, &account, Access::login);
            if !s.agent_accounts.busy(account.agent) { s.agent_accounts.thread_sign_ins.pop(); }
        })
    };
    Some(crate::rerun_note::view(l, Some(sentence), sign_in).flex_wrap())
}

fn who(l: &crate::look::controls::Look, name: &str, said: &str, status: bool) -> El {
    // shell.css:24754–24757 inherits body's 1.55 leading (24–29); the
    // generic Look description is 18px high, 2.15px short per account row.
    let said = state_words(l, said);
    let said = if status { said.role("status").live_region(rune::LiveRegion::Polite) } else { said };
    col()
        .grow(1.0).shrink().min_w(0.0)
        .gap(2.0)
        .child(text(name.to_owned()).font(l.ty.control.lh(l.ty.control.size * 1.55)).color(l.c("text-primary")))
        .child(said)
}

/// shell.css:24740–24744: the same status treatment serves the account rows and the add-form note.
fn state_words(l: &crate::look::controls::Look, said: &str) -> El {
    text(said.to_owned()).font(type_::BODY).color(l.c("text-muted")).wrap()
}

fn name_field(s: &State, l: &crate::look::controls::Look, agent: Agent, editing: bool, placeholder: &str, submit: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    let form = s.agent_accounts.form(agent);
    text_input(if editing { &form.edit_name } else { &form.name }, l.ty.control)
        .key("account-name")
        .label("Account name")
        .placeholder(placeholder, l.c("text-muted"))
        .w(200.0)
        .h(28.0)
        .single_line()
        .px(11.0)
        .radius(l.t.px("radius-button"))
        .border(1.0, l.c("border-card")).border_layout()
        // shell.css:10846–10862: a focus edge and a separate soft glow, not a lime outline.
        .focus_within_ring(1.0, -1.0, l.c("focus-edge"))
        .focus_within_glow(3.0, l.c("focus-glow"))
        .fill(l.c("bg-raised"))
        .color(l.c("text-primary"))
        .on_edit(move |s: &mut State| {
            let form = s.agent_accounts.form_mut(agent);
            if editing { &mut form.edit_name } else { &mut form.name }
        })
        .on_submit(submit)
}

fn add_submit(s: &mut State, tx: &mut Tx, agent: Agent, key: u64) {
    let form = s.agent_accounts.form(agent);
    if !active(s, agent) || blocked() || !form.adding || form.add_key != key {
        return;
    }
    let name = form.name.text.clone();
    if name.trim().is_empty() { return; }
    act(s, tx, agent, ChangesForm::Add(key), move |a| a.add(agent.as_str(), &name).map(|_| ()));
}

fn rename_submit(s: &mut State, tx: &mut Tx, drawn: &Account, key: u64) {
    let form = s.agent_accounts.form(drawn.agent);
    if !same_account(s, drawn) || blocked() || form.edit_key != key || form.editing.as_deref() != Some(&drawn.id) {
        return;
    }
    let name = form.edit_name.text.clone();
    let id = drawn.id.clone();
    act(s, tx, drawn.agent, ChangesForm::Rename(key), move |a| a.rename(&id, &name));
}

struct ChipChange {
    root: std::path::PathBuf,
    shown: bool,
    agent: Agent,
    answer: mpsc::Receiver<Result<bool, String>>,
}

fn poll_chip(s: &mut State) -> bool {
    let Some(pending) = &s.agent_accounts.chip else { return false };
    let answer = match pending.answer.try_recv() {
        Ok(answer) => answer,
        Err(mpsc::TryRecvError::Empty) => return false,
        Err(mpsc::TryRecvError::Disconnected) => Err(CHANGE_FAILED.into()),
    };
    let pending = s.agent_accounts.chip.take().unwrap();
    if s.data.as_ref().is_some_and(|store| store.root() == pending.root)
        && s.settings_panel.settings.account_on_chip == pending.shown
    {
        match answer {
            Ok(kept) => s.settings_panel.settings.account_on_chip = kept,
            Err(why) if active(s, pending.agent) => s.agent_accounts.form_mut(pending.agent).message = Some(why),
            Err(_) => {}
        }
    }
    true
}

pub(super) fn chip_write_pending(s:&State)->bool{s.agent_accounts.chip.is_some()}

fn choose_account_on_chip(s: &mut State, agent: Agent, shown: bool) {
    if s.agent_accounts.chip.is_some() || !active(s, agent) || s.settings_panel.settings.account_on_chip != shown
        || !s.agent_accounts.accounts.iter().any(|a| a.agent == agent) { return; }
    let Some(store) = s.data.clone() else { return; };
    let (send, answer) = mpsc::channel();
    crate::settings_panel::local_focus_choice(s,"accountOnChip");
    s.agent_accounts.chip = Some(ChipChange { root: store.root().to_path_buf(), shown, agent, answer });
    let wake = s.agent_accounts.waker.clone();
    #[cfg(test)]
    let hold=s.agent_accounts.hold_chip.take();
    let _ = std::thread::Builder::new().name("locust-account-chip".into()).spawn(move || {
        let _wake = CompletionWake(wake);
        #[cfg(test)]
        if let Some(hold)=hold{hold();}
        let send = send;
        let result = locust_core::workspace_settings::write_settings(&store, &serde_json::json!({ "accountOnChip": !shown }))
            .map(|kept| kept.account_on_chip);
        let _ = send.send(result);
    });
}

/// shell.css `.lc-agentaccounts__confirm` border: 1px solid var(--lc-border-hairline).
pub(super) fn confirm_edge(l: &crate::look::controls::Look) -> rune::Color {
    l.c("border-hairline")
}

fn remove_confirmation(s: &State, l: &crate::look::controls::Look, removing: &Account) -> El {
    let agent = removing.agent;
    let key = s.agent_accounts.form(agent).remove_key;
    let busy = s.agent_accounts.busy(agent) || removing.state == AccountState::Waiting;
    let asked_for = removing.clone();
    let kept = removing.clone();
    let home = accounts(s).map(|a| a.home_for(&removing.id).display().to_string());
    let asked = col()
        .w_full()
        .gap(6.0).mt(l.t.px("space-4"))
        .padding(12.0)
        .radius(crate::look::shape::AGENT_ACCOUNTS_CARD_REMOVE_CONFIRMATION_ASKED)
        .border(1.0, confirm_edge(l)).border_layout()
        .key("account-remove-confirm")
        .role("alertdialog")
        .label(format!("Remove {}?", removing.name))
        .child(text(format!("Remove {}?", removing.name)).font(rune::TextStyle { weight: 600.0, ..l.ty.body }).color(l.c("text-primary")))
        .child(
            text(format!(
                "This deletes only {}'s agent home that Locust created: its sign-in, settings, session history and plugins. {} and your project files stay where they are. Teammates using this account will need another account selected.",
                removing.name,
                this_sign_in(locust_core::machine_words::this_machine())
            ))
            .font(l.ty.body)
            .color(l.c("text-secondary"))
            .wrap(),
        )
        // The home Locust made, said only when it is known (`removing.home !== undefined`), as a mono settings note.
        .children(home.map(|home| {
            // AgentAccountsSettings.tsx:88, shell.css:25731–25736: the ordinary Settings note,
            // with .lc-mono changing only its family.
            let note = crate::look::type_::SETTINGS_NOTE_PX;
            let style = rune::TextStyle { size: note, line_height: note * 1.42, ..l.ty.body.mono() };
            text(home).font(style).color(l.c("text-secondary")).max_w(58.0 * rune::text::advance("0", style))
                .wrap_anywhere().key("account-remove-home")
        }));
    asked.child(
            row()
                .gap(4.0)
                .child({
                    let delete = sized(crate::look::controls::button(l, "Delete this account", crate::look::controls::Tone::Danger, busy)).key("account-delete");
                    if busy { delete } else { delete.on_press_tx(move |s: &mut State, tx| {
                        // By its id: its state or name can have changed since Remove was pressed.
                        let form = s.agent_accounts.form(agent);
                        if active(s, agent)
                            && s.agent_accounts.accounts.iter().any(|x| x.id == asked_for.id && x.state != AccountState::Waiting)
                            && form.remove_key == key && form.removing.as_ref().is_some_and(|picked| picked.id == asked_for.id)
                        {
                            let id = asked_for.id.clone();
                            act(s, tx, agent, ChangesForm::Remove(key), move |a| a.remove(&id));
                        }
                    }) }
                })
                .child(button(l, "Keep account", "account-keep".into()).on_press(move |s: &mut State| {
                    let form = s.agent_accounts.form_mut(agent);
                    if form.remove_key == key && form.removing.as_ref().is_some_and(|picked| picked.id == kept.id) {
                        form.removing = None;
                    }
                })),
        )
}

fn agent_block(s: &State, l: &crate::look::controls::Look, agent: Agent) -> El {
    let card = &s.agent_accounts;
    let managed = blocked();
    let busy = card.busy(agent);
    let locked = managed || busy;
    let form = card.form(agent);
    let a = agent.as_str();
    // `.lc-agentaccounts`: a hairline over the list, then one row each, each with a hairline under it.
    let mut block = col()
        .w_full()
        .mt(l.t.px("space-4"))
        .key(format!("accounts-{a}"))
        .label(format!("{a} accounts"))
        .child(rule(l, format!("account-rule-top-{a}")));
    let on_mac = !card.accounts.iter().any(|x| x.agent == agent && x.state == AccountState::Ready && card.for_new.contains(&x.id));
    // `.lc-agentaccounts__account`: 8 above and below, 8 between who and what can be done.
    let mut mac = row().w_full().gaps(6.0, 8.0).py(8.0).center_y().flex_wrap().key(format!("account-this-computer-{a}"));
    let said = if on_mac { "New conversations use this, and a teammate with no account picked." } else { "Used when a conversation picks it." };
    mac = mac.child(who(l, &this_sign_in(locust_core::machine_words::this_machine()), said, false));
    if !on_mac {
        // New conversations go back to this computer's own sign-in (Electron `for-new` with no id).
        mac = mac.child(may_press(l, "Use for new conversations", format!("account-for-new-this-computer-{a}"), locked, move |s: &mut State, tx| {
            if active(s, agent) && !blocked() && s.agent_accounts.accounts.iter().any(|x|
                x.agent == agent && x.state == AccountState::Ready && s.agent_accounts.for_new.contains(&x.id))
            {
                act(s, tx, agent, ChangesForm::None, move |x| x.use_for_new(agent.as_str(), None));
            }
        }));
    }
    block = block.child(mac).child(rule(l, format!("account-rule-this-computer-{a}")));
    for account in card.accounts.iter().filter(|x| x.agent == agent) {
        let short = account.id[8..16].to_owned();
        if form.editing.as_deref() == Some(&account.id) {
            let key = form.edit_key;
            let enter = account.clone();
            let save_for = account.clone();
            let cancelled = account.id.clone();
            block = block
                .child(
                    row()
                        .w_full()
                        .gap(4.0)
                        .py(8.0)
                        .center_y()
                        .flex_wrap().key(format!("account-edit-form-{a}"))
                        .child(name_field(s, l, agent, true, "", move |s, tx| rename_submit(s, tx, &enter, key)))
                        .child({
                            let save = sized(crate::look::controls::button(l, "Save name", crate::look::controls::Tone::Neutral, locked)).key("account-save-name");
                            if locked { save } else { save.on_press_tx(move |s: &mut State, tx| rename_submit(s, tx, &save_for, key)) }
                        })
                        .child(button(l, "Cancel", "account-rename-cancel".into()).on_press(move |s: &mut State| {
                            let form = s.agent_accounts.form_mut(agent);
                            if form.edit_key == key && form.editing.as_deref() == Some(&cancelled) { form.editing = None; }
                        })),
                )
                .child(rule(l, format!("account-rule-{short}")));
            continue;
        }
        // `.lc-agentaccounts__actions`: 4 between the buttons.
        let mut actions = row().gap(4.0).flex_wrap();
        if account.state == AccountState::Waiting {
            let asked = account.clone();
            actions = actions.child(may_press(l, "Cancel sign-in", format!("account-cancel-{short}"), busy, move |s: &mut State, tx| {
                if same_account(s, &asked) {
                    let id = asked.id.clone();
                    act(s, tx, agent, ChangesForm::None, move |x| x.cancel(&id));
                }
            }));
        } else {
            let asked = account.clone();
            let words = if account.state == AccountState::Ready { "Sign in again" } else { "Sign in" };
            actions = actions.child(may_press(l, words, format!("account-sign-in-{short}"), locked, move |s: &mut State, tx| {
                button_allowed(s, tx, &asked, Access::login);
            }));
        }
        let for_new = account.state == AccountState::Ready && card.for_new.contains(&account.id);
        if account.state == AccountState::Ready && !for_new {
            let asked = account.clone();
            actions = actions.child(may_press(l, "Use for new conversations", format!("account-for-new-{short}"), locked, move |s: &mut State, tx| {
                if same_account(s, &asked) && !blocked() && !s.agent_accounts.for_new.contains(&asked.id) {
                    let id = asked.id.clone();
                    act(s, tx, agent, ChangesForm::None, move |x| x.use_for_new(agent.as_str(), Some(&id)));
                }
            }));
        }
        {
            let asked = account.clone();
            actions = actions.child(may_press(l, "Rename", format!("account-rename-{short}"), locked, move |s: &mut State, _| {
                if !same_account(s, &asked) || blocked() || s.agent_accounts.busy(agent) { return; }
                let key = s.agent_accounts.form_key();
                let form = s.agent_accounts.form_mut(agent);
                form.edit_key = key;
                form.editing = Some(asked.id.clone());
                form.edit_name = TextEdit::new(&asked.name).html_input_max_length(80);
                form.edit_name.focused = true;
            }));
        }
        {
            // Drawn while a sign-in waits, disabled (`disabled={busy || a.state === 'waiting'}`): the policy does not stop it.
            let account = account.clone();
            let waiting = account.state == AccountState::Waiting;
            actions = actions.child(may_press(l, "Remove", format!("account-remove-{short}"), waiting || busy, move |s: &mut State, _| {
                if same_account(s, &account) && account.state != AccountState::Waiting && !s.agent_accounts.busy(agent) {
                    let key = s.agent_accounts.form_key();
                    let form = s.agent_accounts.form_mut(agent);
                    form.remove_key = key;
                    form.removing = Some(account.clone());
                }
            }));
        }
        let state = if for_new { "Signed in. New conversations use this account." } else { state_sentence(account.state) };
        let mut one = col()
            .key(format!("account-card-{short}"))
            .w_full()
            .gap(6.0)
            .py(8.0)
            .child(row().w_full().gaps(6.0, 8.0).center_y().flex_wrap().key(format!("account-{short}")).child(who(l, &account.name, state, true)).child(actions));
        if form.removing.as_ref().is_some_and(|picked| picked.id == account.id) {
            one = one.child(remove_confirmation(s, l, account));
        }
        // `.lc-agentaccounts__usage`: the account's own plan, when its windows are known (accountUsageKey).
        if let Some(said) = s.usage_readings.get(&locust_core::agent_accounts::usage_key(a, Some(&account.id))) {
            let now = s.scene_live_now_ms.and_then(chrono::DateTime::from_timestamp_millis)
                .unwrap_or_else(chrono::Utc::now);
            one = one.child(col().w_full().key(format!("account-usage-{short}"))
                .child(crate::agent_card_ui::settings_meters(l, said, now)));
        }
        block = block.child(one).child(rule(l, format!("account-rule-{short}")));
    }
    if form.adding {
        let key = form.add_key;
        // `.lc-agentaccounts__adding`: the name, Add account and Cancel, and under them what Sign in does.
        block = block.child(
            col()
                .w_full()
                .gap(6.0)
                .py(8.0).key(format!("account-add-form-{a}"))
                .child(
                    row()
                        .gap(4.0)
                        .center_y()
                        .flex_wrap()
                        .child(name_field(s, l, agent, false, "Name it, like Work", move |s, tx| add_submit(s, tx, agent, key)))
                        .child({
                            let refused = locked || form.name.text.trim().is_empty();
                            let add = sized(crate::look::controls::button(l, "Add account", crate::look::controls::Tone::Neutral, refused)).key("account-add");
                            if refused { add } else { add.on_press_tx(move |s: &mut State, tx| add_submit(s, tx, agent, key)) }
                        })
                        .child(button(l, "Cancel", "account-add-cancel".into()).on_press(move |s: &mut State| {
                            let form = s.agent_accounts.form_mut(agent);
                            if form.add_key == key { form.adding = false; }
                        })),
                )
                .child(state_words(l, "Then Sign in opens the agent's own sign-in in your browser.").key("account-add-note")),
        );
    } else {
        let add = add_another(l, format!("account-add-another-{a}"), locked);
        block = block.child(if locked {
            add
        } else {
            add.on_press(move |s: &mut State| {
                if !active(s, agent) || blocked() || s.agent_accounts.busy(agent) || s.agent_accounts.form(agent).adding { return; }
                let key = s.agent_accounts.form_key();
                let form = s.agent_accounts.form_mut(agent);
                form.add_key = key;
                form.adding = true;
                form.name = TextEdit::default().html_input_max_length(80);
                form.name.focused = true;
            })
        });
    }
    if card.accounts.iter().any(|x| x.agent == agent) {
        // `.lc-agentaccounts__chip`: a row like an account's, its switch at the end, no rule under it.
        const WORDS: &str = "Show the account on the model chip";
        let shown = s.settings_panel.settings.account_on_chip;
        block = block.child(row().w_full().center_y().gaps(6.0, 8.0).flex_wrap().py(8.0)
            .child(who(l, WORDS, "Adds its name beside the model, for every agent. The model menu names it either way.", false))
            .child(crate::look::controls::switch(l, s.settings_panel.settings.account_on_chip, WORDS, card.chip.is_some())
                .key(format!("account-on-chip-{a}"))
                .on_press(move |s: &mut State| choose_account_on_chip(s, agent, shown))));
    }
    if managed {
        // ManagedPolicyNote (`.lc-settings__note`): why every control above is disabled.
        block = block.child(crate::settings_panel::components::setting_lede(l, &format!("accounts-managed-{a}"), "Set by your organization"));
    }
    if let Some(why) = form.message.as_ref().or(card.read_error.as_ref()) {
        block = block.child(crate::settings_panel::components::setting_lede(l, &format!("accounts-alert-{a}"), why.clone())
            .role("alert").live_region(rune::LiveRegion::Assertive));
    }
    block
}

/// Screens.tsx:2445: one supported account list embedded in the installed
/// runtime's row, not a separate list underneath the runtimes.
pub(super) fn for_runtime(s: &State, p: &Palette, runtime: &str) -> Option<El> {
    let agent = Agent::parse(runtime)?;
    accounts(s)?;
    Some(agent_block(s, &crate::look::controls::Look::of(p), agent))
}

#[cfg(any(test, feature = "tooling"))]
/// `--scene settings-accounts`: Settings › AI agents with each state an added account can be in -- signed in and taking
/// new conversations with its plan read, a sign-in waiting on the browser, one that did not finish -- under the two
/// agents that take accounts. The accounts are a folder of the scene's own under the temp folder; nothing signs in.
pub(super) fn scene(s: &mut State) {
    crate::agents_section::scene(s);
    if let Some(found) = &mut s.settings_panel.agents {
        found.retain(|f| f.id == "claude" || f.id == "codex");
        // Both signed in, as they are for a person adding a second account: the rows above the card stay short.
        for f in found.iter_mut() {
            f.auth = locust_core::agents::Auth::Authenticated;
            f.status = locust_core::agents::Probe::Ready;
            f.ready = true;
        }
    }
    let root = std::env::temp_dir().join(format!("locust-accounts-scene-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let login: Arc<locust_core::agent_accounts::Login> = Arc::new(|_, _, _, _| Ok(Box::new(|| {}) as locust_core::agent_accounts::Cancel));
    let accounts = Accounts::new(&root, login, Box::new(|| None), Box::new(|_, _| false));
    let made = (|| -> Result<String, String> {
        let max = accounts.add("claude", "Max")?.id;
        let work = accounts.add("claude", "Work")?.id;
        let personal = accounts.add("codex", "Personal")?.id;
        let list = serde_json::json!([
            { "id": max, "runtime": "claude", "name": "Max", "state": "ready", "forNew": true },
            { "id": work, "runtime": "claude", "name": "Work", "state": "new" },
            { "id": personal, "runtime": "codex", "name": "Personal", "state": "failed" },
        ]);
        std::fs::write(accounts.root().join("accounts.json"), serde_json::to_vec_pretty(&list).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        accounts.login(&work)?;
        Ok(max)
    })();
    s.agent_accounts.fixture_accounts = Some(locust_core::agent_accounts::register(Arc::new(accounts)));
    reload(s);
    match made {
        Ok(max) => {
            s.usage_readings.insert(
                locust_core::agent_accounts::usage_key("claude", Some(&max)),
                "weekly window 64% used · resets 2099-11-04T06:36:18.000Z · 5-hour window 15% left · as of 2026-11-23T10:00:00.000Z".into(),
            );
        }
        Err(why) => s.agent_accounts.read_error = Some(why),
    }
}

#[cfg(any(test, feature = "tooling"))]
/// `--scene settings-accounts-light`: the same, in the light theme.
pub(super) fn light_scene(s: &mut State) {
    scene(s);
    s.appearance = Some(false);
}

#[cfg(test)]
#[path = "agent_accounts_card_tests.rs"]
mod agent_accounts_card_tests;

#[cfg(test)]
#[path = "account_runtime_mount_tests.rs"]
mod account_runtime_mount_tests;

#[cfg(test)]
#[path = "agent_account_forms_job77_tests.rs"]
mod agent_account_forms_job77_tests;


#[cfg(test)]
#[path = "agent_account_row_geometry_tests.rs"]
mod agent_account_row_geometry_tests;
