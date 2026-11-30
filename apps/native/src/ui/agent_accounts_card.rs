//! Settings › AI agents: other accounts for Claude Code and Codex (Electron `AgentAccountsSettings.tsx`, 0.797). One
//! row per account: this computer's own sign-in first, then each added one with where its sign-in stands, and Sign in,
//! Rename and Remove. Adding one opens its name in place; removing one asks first. The accounts and their sign-ins are
//! `locust_core::agent_accounts`'s.

use super::*;
use locust_core::agent_accounts::{Account, AccountState, Accounts, Agent};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Card {
    pub accounts: Vec<Account>,
    pub adding: Option<Agent>,
    pub name: TextEdit,
    pub editing: Option<String>,
    pub removing: Option<Account>,
    pub message: Option<String>,
    pub read_at: Option<Instant>,
    /// The added accounts new conversations run on, one per agent at most (`Accounts::for_new`, Electron `forNew`).
    pub for_new: Vec<String>,
}

static ACCOUNTS: Mutex<Option<Arc<Accounts>>> = Mutex::new(None);

/// This computer's accounts, under the native data folder. Tests never run an agent's sign-in: without accounts of
/// their own there is no card.
fn accounts(s: &State) -> Option<Arc<Accounts>> {
    let mut held = ACCOUNTS.lock().unwrap_or_else(|e| e.into_inner());
    if cfg!(test) {
        return held.clone();
    }
    if held.is_none() {
        let store = s.data.clone()?;
        let login: Arc<locust_core::agent_accounts::Login> = Arc::new(|agent: Agent, home: &std::path::Path, env: &[(&'static str, String)], done| {
            let program = crate::runtime::find_executable(agent.as_str()).map_err(|e| e.to_string())?;
            locust_core::agent_accounts::start_login(&program, agent, home, env, done)
        });
        let shared = locust_core::agent_accounts::shared(
            store.root(),
            login,
            Box::new(|| locust_core::org_policy::feature_refusal(Some(&locust_core::org_policy::current()), "accounts")),
            Box::new(|agent, id| locust_core::engine_api::api().account_in_use(agent, id)),
        );
        *held = Some(shared);
    }
    held.clone()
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
    *ACCOUNTS.lock().unwrap_or_else(|e| e.into_inner()) = Some(arc);
}

#[cfg(test)]
pub(super) fn clear_accounts() {
    *ACCOUNTS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub(super) fn reload(s: &mut State) {
    let accounts = accounts(s).or_else(|| {
        let store = s.data.as_ref().filter(|store| {
            store.root().join(locust_core::agent_accounts::FOLDER).join("accounts.json").exists()
        })?;
        let login: Arc<locust_core::agent_accounts::Login> =
            Arc::new(|_, _, _, _| Err(locust_core::agent_accounts::NO_SIGN_IN.into()));
        Some(Arc::new(Accounts::new(
            store.root(),
            login,
            Box::new(|| locust_core::org_policy::feature_refusal(Some(&locust_core::org_policy::current()), "accounts")),
            Box::new(|agent, id| locust_core::engine_api::api().account_in_use(agent, id)),
        )))
    });
    let Some(accounts) = accounts else {
        s.agent_accounts.accounts.clear();
        return;
    };
    match accounts.list() {
        Ok(list) => s.agent_accounts.accounts = list,
        Err(why) => s.agent_accounts.message = Some(why),
    }
    s.agent_accounts.for_new = [Agent::Claude, Agent::Codex]
        .into_iter()
        .filter_map(|agent| accounts.for_new(agent.as_str()).ok().flatten())
        .collect();
    s.agent_accounts.read_at = Some(Instant::now());
}

/// While a sign-in waits, read again each second (Electron's refresh while waiting).
pub(super) fn poll(s: &mut State) -> bool {
    let waiting = s.agent_accounts.accounts.iter().any(|a| a.state == AccountState::Waiting);
    if !s.settings_panel.open || !waiting || s.agent_accounts.read_at.is_some_and(|at| at.elapsed() < Duration::from_secs(1)) {
        return false;
    }
    let before = s.agent_accounts.accounts.clone();
    reload(s);
    s.agent_accounts.accounts != before
}

fn act(s: &mut State, f: impl FnOnce(&Accounts) -> Result<(), String>) -> bool {
    let Some(accounts) = accounts(s) else { return false };
    s.agent_accounts.message = None;
    let done = f(&accounts);
    if let Err(why) = &done {
        s.agent_accounts.message = Some(why.clone());
    }
    reload(s);
    done.is_ok()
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
    e.h(28.0).px(8.0)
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
        .border(1.0, l.c("border-control"))
        .child(crate::look::controls::glyph(l, &crate::look::icons::PLUS, 13.0, Some(l.c("text-secondary"))).key(format!("{key}-plus")))
        .child(text(WORDS).font(l.ty.body).color(l.c("text-secondary")));
    if disabled {
        e = e.opacity(0.5);
    } else {
        let ease = rune::Curve::tween(0.14, rune::Easing::EASE);
        e = e.hover(l.c("hover-surface")).hover_border(l.c("hover-border")).hover_motion(ease, ease).press_scale(0.98);
    }
    e.focusable(!disabled).focus_ring(2.0, 2.0, l.c("focus-ring")).role("button").label(WORDS).disabled(disabled).key(key).self_start().mt(l.t.px("space-4")) // shell.css .lc-agentaccounts__add margin-top
}

/// A button that can be refused (`disabled={busy || blocked}`): drawn faded and given nothing to do, as a disabled
/// `<button>` takes no press.
fn may_press(l: &crate::look::controls::Look, label: &str, key: String, disabled: bool, press: impl Fn(&mut State) + 'static) -> El {
    let e = sized(crate::look::controls::button(l, label, crate::look::controls::Tone::Neutral, disabled)).key(key);
    if disabled { e } else { e.on_press(press) }
}

/// `This ${windowWords().computer}'s sign-in`: "This Mac's sign-in" on a Mac, "This PC's sign-in" elsewhere.
pub(super) fn this_sign_in(words: locust_core::machine_words::MachineWords) -> String {
    format!("This {}'s sign-in", words.computer)
}

/// Electron draws an agent's accounts inside its row only when it is installed (Screens.tsx `runtime.installed &&`).
/// Before the agents are known, both are drawn.
fn installed(s: &State, agent: Agent) -> bool {
    s.settings_panel.agents.as_ref().is_none_or(|found| found.iter().any(|f| f.id == agent.as_str() && f.installed))
}

fn who(l: &crate::look::controls::Look, name: &str, said: &str) -> El {
    col()
        .grow(1.0)
        .gap(2.0)
        .child(text(name.to_owned()).font(l.ty.control).color(l.c("text-primary")))
        .child(text(said.to_owned()).font(l.ty.body).color(l.c("text-muted")).wrap())
}

fn name_field(s: &State, l: &crate::look::controls::Look, placeholder: &str, submit: fn(&mut State, &mut Tx)) -> El {
    text_input(&s.agent_accounts.name, l.ty.body)
        .key("account-name")
        .label("Account name")
        .placeholder(placeholder, l.c("text-muted"))
        .w(200.0)
        .h(28.0)
        .padding(6.0)
        .radius(6.0)
        .fill(l.c("bg-control"))
        .color(l.c("text-primary"))
        .on_edit(|s: &mut State| &mut s.agent_accounts.name)
        .on_submit(submit)
}

fn add_submit(s: &mut State, _: &mut Tx) {
    let (Some(agent), name) = (s.agent_accounts.adding, s.agent_accounts.name.text.clone()) else { return };
    if name.trim().is_empty() {
        return;
    }
    if act(s, |a| a.add(agent.as_str(), &name).map(|_| ())) {
        s.agent_accounts.adding = None;
        s.agent_accounts.name = TextEdit::default();
    }
}

fn rename_submit(s: &mut State, _: &mut Tx) {
    let (Some(id), name) = (s.agent_accounts.editing.clone(), s.agent_accounts.name.text.clone()) else { return };
    if act(s, |a| a.rename(&id, &name)) {
        s.agent_accounts.editing = None;
    }
}

fn choose_account_on_chip(s: &mut State) {
    let Some(store) = &s.data else { return; };
    let wanted = !s.settings_panel.settings.account_on_chip;
    match locust_core::workspace_settings::write_settings(store, &serde_json::json!({ "accountOnChip": wanted })) {
        Ok(kept) => s.settings_panel.settings.account_on_chip = kept.account_on_chip,
        Err(why) => s.agent_accounts.message = Some(why),
    }
}

/// shell.css `.lc-agentaccounts__confirm` border: 1px solid var(--lc-border-hairline).
pub(super) fn confirm_edge(l: &crate::look::controls::Look) -> rune::Color {
    l.c("border-hairline")
}

fn remove_confirmation(s: &State, l: &crate::look::controls::Look, removing: &Account) -> El {
    let id = removing.id.clone();
    let home = accounts(s).map(|a| a.home_for(&removing.id).display().to_string());
    let asked = col()
        .w_full()
        .gap(6.0)
        .padding(12.0)
        .radius(8.0)
        .border(1.0, confirm_edge(l))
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
        .children(home.map(|home| text(home).font(l.ty.body.mono()).color(l.c("text-secondary")).wrap_anywhere()));
    asked.child(
            row()
                .gap(4.0)
                .child(sized(crate::look::controls::button(l, "Delete this account", crate::look::controls::Tone::Danger, false)).key("account-delete").on_press(move |s: &mut State| {
                    if act(s, |a| a.remove(&id)) {
                        s.agent_accounts.removing = None;
                    }
                }))
                .child(button(l, "Keep account", "account-keep".into()).on_press(|s: &mut State| s.agent_accounts.removing = None)),
        )
}

fn agent_block(s: &State, l: &crate::look::controls::Look, agent: Agent, label: &str) -> El {
    let card = &s.agent_accounts;
    let blocked = blocked();
    let a = agent.as_str();
    // `.lc-agentaccounts`: a hairline over the list, then one row each, each with a hairline under it.
    let mut block = col()
        .w_full()
        .padding(10.0)
        .key(format!("accounts-{a}"))
        .label(format!("{a} accounts"))
        .child(text(label.to_owned()).font(l.ty.control).color(l.c("text-primary")).pb(8.0))
        .child(rule(l, format!("account-rule-top-{a}")));
    let on_mac = !card.accounts.iter().any(|x| x.agent == agent && card.for_new.contains(&x.id));
    // `.lc-agentaccounts__account`: 8 above and below, 8 between who and what can be done.
    let mut mac = row().w_full().gap(8.0).py(8.0).center_y().key(format!("account-this-computer-{a}"));
    let said = if on_mac { "New conversations use this, and a teammate with no account picked." } else { "Used when a conversation picks it." };
    mac = mac.child(who(l, &this_sign_in(locust_core::machine_words::this_machine()), said));
    if !on_mac {
        // New conversations go back to this computer's own sign-in (Electron `for-new` with no id).
        mac = mac.child(may_press(l, "Use for new conversations", format!("account-for-new-this-computer-{a}"), blocked, move |s: &mut State| {
            act(s, |x| x.use_for_new(agent.as_str(), None));
        }));
    }
    block = block.child(mac).child(rule(l, format!("account-rule-this-computer-{a}")));
    for account in card.accounts.iter().filter(|x| x.agent == agent) {
        let id = account.id.clone();
        let short = account.id[8..16].to_owned();
        if card.editing.as_deref() == Some(&account.id) {
            block = block
                .child(
                    row()
                        .w_full()
                        .gap(4.0)
                        .py(8.0)
                        .center_y()
                        .child(name_field(s, l, "", rename_submit))
                        .child({
                            let save = sized(crate::look::controls::button(l, "Save name", crate::look::controls::Tone::Neutral, blocked)).key("account-save-name");
                            if blocked { save } else { save.on_press_tx(rename_submit) }
                        })
                        .child(button(l, "Cancel", "account-rename-cancel".into()).on_press(|s: &mut State| s.agent_accounts.editing = None)),
                )
                .child(rule(l, format!("account-rule-{short}")));
            continue;
        }
        // `.lc-agentaccounts__actions`: 4 between the buttons.
        let mut actions = row().gap(4.0);
        if account.state == AccountState::Waiting {
            let id = id.clone();
            actions = actions.child(button(l, "Cancel sign-in", format!("account-cancel-{short}")).on_press(move |s: &mut State| {
                act(s, |x| x.cancel(&id));
            }));
        } else {
            let id = id.clone();
            let words = if account.state == AccountState::Ready { "Sign in again" } else { "Sign in" };
            actions = actions.child(may_press(l, words, format!("account-sign-in-{short}"), blocked, move |s: &mut State| {
                act(s, |x| x.login(&id));
            }));
        }
        let for_new = account.state == AccountState::Ready && card.for_new.contains(&account.id);
        if account.state == AccountState::Ready && !for_new {
            let id = id.clone();
            actions = actions.child(may_press(l, "Use for new conversations", format!("account-for-new-{short}"), blocked, move |s: &mut State| {
                act(s, |x| x.use_for_new(agent.as_str(), Some(&id)));
            }));
        }
        {
            let (id, name) = (id.clone(), account.name.clone());
            actions = actions.child(may_press(l, "Rename", format!("account-rename-{short}"), blocked, move |s: &mut State| {
                s.agent_accounts.editing = Some(id.clone());
                s.agent_accounts.name = TextEdit::new(&name);
                s.agent_accounts.name.focused = true;
            }));
        }
        {
            // Drawn while a sign-in waits, disabled (`disabled={busy || a.state === 'waiting'}`): the policy does not stop it.
            let account = account.clone();
            let waiting = account.state == AccountState::Waiting;
            actions = actions.child(may_press(l, "Remove", format!("account-remove-{short}"), waiting, move |s: &mut State| s.agent_accounts.removing = Some(account.clone())));
        }
        let state = if for_new { "Signed in. New conversations use this account." } else { state_sentence(account.state) };
        let mut one = col()
            .w_full()
            .gap(6.0)
            .py(8.0)
            .child(row().w_full().gap(8.0).center_y().key(format!("account-{short}")).child(who(l, &account.name, state)).child(actions));
        if let Some(removing) = card.removing.as_ref().filter(|picked| picked.id == account.id) {
            one = one.child(remove_confirmation(s, l, removing));
        }
        // `.lc-agentaccounts__usage`: the account's own plan, when its windows are known (accountUsageKey).
        if let Some(said) = s.usage_readings.get(&locust_core::agent_accounts::usage_key(a, Some(&account.id))) {
            one = one.child(crate::agent_card_ui::usage_meters(l, said.as_str(), chrono::Utc::now()).key(format!("account-usage-{short}")));
        }
        block = block.child(one).child(rule(l, format!("account-rule-{short}")));
    }
    if card.adding == Some(agent) {
        // `.lc-agentaccounts__adding`: the name, Add account and Cancel, and under them what Sign in does.
        block = block.child(
            col()
                .w_full()
                .gap(6.0)
                .py(8.0)
                .child(
                    row()
                        .gap(4.0)
                        .center_y()
                        .child(name_field(s, l, "Name it, like Work", add_submit))
                        .child({
                            let refused = blocked || s.agent_accounts.name.text.trim().is_empty();
                            let add = sized(crate::look::controls::button(l, "Add account", crate::look::controls::Tone::Neutral, refused)).key("account-add");
                            if refused { add } else { add.on_press_tx(add_submit) }
                        })
                        .child(button(l, "Cancel", "account-add-cancel".into()).on_press(|s: &mut State| s.agent_accounts.adding = None)),
                )
                .child(text("Then Sign in opens the agent's own sign-in in your browser.").font(l.ty.body).color(l.c("text-muted")).wrap()),
        );
    } else {
        let add = add_another(l, format!("account-add-another-{a}"), blocked);
        block = block.child(if blocked {
            add
        } else {
            add.on_press(move |s: &mut State| {
                s.agent_accounts.adding = Some(agent);
                s.agent_accounts.name = TextEdit::default();
                s.agent_accounts.name.focused = true;
            })
        });
    }
    if card.accounts.iter().any(|x| x.agent == agent) {
        // `.lc-agentaccounts__chip`: a row like an account's, its switch at the end, no rule under it.
        const WORDS: &str = "Show the account on the model chip";
        block = block.child(row().w_full().center_y().gap(8.0).py(8.0)
            .child(who(l, WORDS, "Adds its name beside the model, for every agent. The model menu names it either way."))
            .child(crate::look::controls::switch(l, s.settings_panel.settings.account_on_chip, WORDS, false)
                .key(format!("account-on-chip-{a}"))
                .on_press(choose_account_on_chip)));
    }
    if blocked {
        // ManagedPolicyNote (`.lc-settings__note`): why every control above is disabled.
        block = block.child(text("Set by your organization").font(l.ty.body).color(l.c("text-secondary")).key(format!("accounts-managed-{a}")));
    }
    block
}

pub(super) fn section(s: &State, p: &Palette) -> Option<El> {
    accounts(s)?;
    let l = crate::look::controls::Look::new(p.dark);
    let card = &s.agent_accounts;
    let mut out = col().w_full().gap(4.0).key("agent-accounts");
    for (agent, label) in [(Agent::Claude, "Claude Code accounts"), (Agent::Codex, "Codex accounts")] {
        if installed(s, agent) {
            out = out.child(agent_block(s, &l, agent, label));
        }
    }
    if let Some(why) = &card.message {
        // `.lc-settings__note` with role alert: 13, the secondary text.
        out = out.child(text(why.clone()).font(l.ty.body).color(l.c("text-secondary")).wrap().role("alert").px(10.0));
    }
    Some(out)
}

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
    *ACCOUNTS.lock().unwrap_or_else(|e| e.into_inner()) = Some(locust_core::agent_accounts::register(Arc::new(accounts)));
    reload(s);
    match made {
        Ok(max) => {
            s.usage_readings.insert(
                locust_core::agent_accounts::usage_key("claude", Some(&max)),
                "weekly window 64% used · resets 2099-11-04T06:36:18.000Z · 5-hour window 15% left · as of 2026-11-23T10:00:00.000Z".into(),
            );
        }
        Err(why) => s.agent_accounts.message = Some(why),
    }
}

/// `--scene settings-accounts-light`: the same, in the light theme.
pub(super) fn light_scene(s: &mut State) {
    scene(s);
    s.appearance = Some(false);
}

#[cfg(test)]
#[path = "agent_accounts_card_tests.rs"]
mod agent_accounts_card_tests;
