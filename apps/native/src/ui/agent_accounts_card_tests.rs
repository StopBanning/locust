//! Settings › AI agents, "Use for new conversations" (Electron `AgentAccountsSettings.tsx` 0.876): a ready account that
//! is not the one new conversations use offers the button, the one that is says so, and the press moves new
//! conversations through `Accounts::use_for_new`. Driven in the real view with no screen, as a person would.
use super::*;
use locust_core::agent_accounts::{Accounts, Cancel};
use rune::{Env, Runtime};
use std::path::Path;

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..40 {
        rt.frame(0.05);
    }
}

fn click(rt: &mut Runtime<State>, key: &str) {
    settle(rt);
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element {key} on screen"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.02);
    rt.update(|s, _| {
        complete_in_test(s, Agent::Claude);
        complete_in_test(s, Agent::Codex);
    });
    settle(rt);
}

fn text_in(rt: &Runtime<State>, key: &str) -> String {
    let ([x, y, w, h], _) = rt.presented(key).unwrap_or_else(|| panic!("no element {key} on screen"));
    rt.elements()
        .into_iter()
        .filter_map(|e| {
            let (cx, cy) = (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0);
            (cx >= x && cx <= x + w && cy >= y && cy <= y + h).then_some(e.text?)
        })
        .collect::<Vec<_>>()
        .join(" | ")
}

/// The account new Codex conversations use, as the window's own accounts hold it.
fn for_new_codex(s: &State) -> Option<String> {
    let Some(Access::Here(held)) = accounts(s) else { panic!("this window holds its accounts itself") };
    held.for_new("codex").unwrap()
}

#[test]
fn a_ready_account_can_be_picked_for_new_conversations_and_back_to_this_computer() {
    let _reset = test_guard();
    let root = std::env::temp_dir().join(format!("locust-for-new-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()));
    std::fs::create_dir_all(&root).unwrap();
    let dones: Arc<Mutex<Vec<Box<dyn FnOnce(bool) + Send>>>> = Arc::default();
    let held = dones.clone();
    let login: Arc<locust_core::agent_accounts::Login> = Arc::new(move |_: Agent, _: &Path, _: &[(&'static str, String)], done: Box<dyn FnOnce(bool) + Send>| {
        held.lock().unwrap().push(done);
        Ok(Box::new(|| {}) as Cancel)
    });
    let added = Accounts::new(&root, login, Box::new(|| None), Box::new(|_, _| false));
    let work = added.add("codex", "Work").unwrap().id;
    let home = added.add("codex", "Home").unwrap().id;
    // Work signs in first and takes new conversations; Home signs in after and does not.
    added.login(&work).unwrap();
    (dones.lock().unwrap().remove(0))(true);
    added.login(&home).unwrap();
    (dones.lock().unwrap().remove(0))(true);
    assert_eq!(added.for_new("codex").unwrap().as_deref(), Some(work.as_str()));
    use_accounts(added);

    let data = root.join("data");
    std::fs::create_dir_all(data.join("electron")).unwrap();
    let store = crate::store::Store::new(data.join("native"), data.join("electron")).unwrap();
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Runtimes);
    let mut mounted = State::default();
    crate::agents_section::scene(&mut mounted);
    s.settings_panel.agents = mounted.settings_panel.agents.take();
    s.data = Some(store);
    let mut rt = Runtime::new(s, crate::view, (1100.0, 780.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update(|s, _| {
        crate::settings_panel::open(s);
        s.settings_panel.page = crate::settings_pages::SettingsPageId::from_str("runtimes");
        let mut discovery = State::default();
        crate::agents_section::scene(&mut discovery);
        s.settings_panel.agents = discovery.settings_panel.agents.take().map(|mut found| {
            found.retain(|a| a.id == "codex" || a.id == "claude");
            found
        });
    });
    settle(&mut rt);
    let (w, h) = (work[8..16].to_owned(), home[8..16].to_owned());

    let work_row = text_in(&rt, &format!("account-{w}"));
    assert!(work_row.contains("Signed in. New conversations use this account."), "{work_row}");
    assert!(rt.find(&format!("account-for-new-{w}")).is_none(), "the account new conversations use offers no button");
    let home_row = text_in(&rt, &format!("account-{h}"));
    assert!(home_row.contains("Signed in.") && !home_row.contains("New conversations use this account."), "{home_row}");
    assert!(home_row.contains("Use for new conversations"), "{home_row}");
    assert!(rt.find("account-for-new-this-computer-codex").is_some(), "this computer's sign-in can take new conversations back");
    // Lane check 23 Nov: a Codex account taking new conversations says nothing about Claude, whose new conversations
    // still use this computer's sign-in, so Claude's row offers no button.
    assert!(rt.find("account-this-computer-claude").is_some(), "Claude's own block is drawn");
    assert!(rt.find("account-for-new-this-computer-claude").is_none(), "Codex's pick does not move Claude off this computer");

    // Home is picked: new conversations move to it, and Work offers the button now.
    click(&mut rt, &format!("account-for-new-{h}"));
    let picked = rt.state.agent_accounts.accounts.len();
    assert_eq!(picked, 2, "{:?}", rt.state.agent_accounts.form(Agent::Codex).message);
    let now = for_new_codex(&rt.state);
    assert_eq!(now.as_deref(), Some(home.as_str()));
    assert!(text_in(&rt, &format!("account-{h}")).contains("Signed in. New conversations use this account."));
    assert!(rt.find(&format!("account-for-new-{h}")).is_none());
    assert!(rt.find(&format!("account-for-new-{w}")).is_some());

    // Back to this computer's sign-in: no added account has new conversations, and both offer the button.
    click(&mut rt, "account-for-new-this-computer-codex");
    let now = for_new_codex(&rt.state);
    assert_eq!(now, None);
    assert!(rt.find("account-for-new-this-computer-codex").is_none());
    assert!(rt.find(&format!("account-for-new-{w}")).is_some() && rt.find(&format!("account-for-new-{h}")).is_some());

    clear_accounts();
    let _ = std::fs::remove_dir_all(&root);
}

// case: offers the switch in the agent's accounts list once it has an added account, and not before
#[test]
fn an_added_account_offers_the_chip_switch_and_the_press_is_kept() {
    let root = std::env::temp_dir().join(format!("locust-chip-account-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()));
    let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Runtimes);
    let mut mounted = State::default();
    crate::agents_section::scene(&mut mounted);
    s.settings_panel.agents = mounted.settings_panel.agents.take();
    s.data = Some(store.clone());
    let mut rt = Runtime::new(s, |s, _| agent_block(s, &crate::look::controls::Look::new(true), Agent::Claude),
        (950.0, 700.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(rt.find("account-on-chip-claude").is_none());
    rt.update(|s, _| s.agent_accounts.accounts.push(Account {
        id: "account_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into(), agent: Agent::Claude, name: "max".into(), state: AccountState::Ready
    }));
    rt.frame(0.0);
    assert!(!rt.state.settings_panel.settings.account_on_chip);
    // :80-83: `role="switch" aria-checked="false" aria-label="Show the account on the model chip"`, then checked.
    let switch = |rt: &Runtime<State>| {
        const NAME: &str = "Show the account on the model chip";
        let tree = rt.accessibility_tree();
        let named: Vec<_> = tree.nodes.iter().filter(|(_, n)| n.role() == rune::accesskit::Role::Switch && n.label() == Some(NAME)).collect();
        assert_eq!(named.len(), 1, "one switch named {NAME}");
        named[0].1.toggled()
    };
    assert_eq!(switch(&rt), Some(rune::accesskit::Toggled::False));
    click(&mut rt, "account-on-chip-claude");
    assert_eq!(switch(&rt), Some(rune::accesskit::Toggled::True));
    assert!(rt.state.settings_panel.settings.account_on_chip);
    assert!(locust_core::workspace_settings::load(&store).unwrap().account_on_chip);
    click(&mut rt, "account-on-chip-claude");
    assert!(!locust_core::workspace_settings::load(&store).unwrap().account_on_chip);
    let _ = std::fs::remove_dir_all(root);
}

// Regression for the placement change in AgentAccountsSettings.tsx (b3e92b05); Electron adds no test here.
#[test]
fn the_delete_confirmation_stays_below_the_account_you_picked() {
    let max = "account_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let work = "account_bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Runtimes);
    let mut mounted = State::default();
    crate::agents_section::scene(&mut mounted);
    s.settings_panel.agents = mounted.settings_panel.agents.take();
    s.agent_accounts.accounts = vec![
        Account { id: max.into(), agent: Agent::Claude, name: "Max".into(), state: AccountState::Ready },
        Account { id: work.into(), agent: Agent::Claude, name: "Work".into(), state: AccountState::Ready },
    ];
    let mut rt = Runtime::new(s, |s, _| agent_block(s, &crate::look::controls::Look::new(true), Agent::Claude),
        (1000.0, 850.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(rt.find("account-remove-confirm").is_none());
    click(&mut rt, "account-remove-aaaaaaaa");
    assert_eq!(rt.state.agent_accounts.accounts.len(), 2, "asking does not delete");
    let ([_, y_max, _, h_max], _) = rt.presented("account-aaaaaaaa").unwrap();
    let ([_, y_confirm, _, h_confirm], _) = rt.presented("account-remove-confirm").unwrap();
    let ([_, y_work, _, _], _) = rt.presented("account-bbbbbbbb").unwrap();
    assert!(y_confirm > y_max + h_max && y_confirm + h_confirm < y_work,
        "the prompt is between Max and Work: {y_max}, {y_confirm}, {y_work}");
    assert!(text_in(&rt, "account-remove-confirm").contains("Remove Max?"));
    click(&mut rt, "account-keep");
    assert!(rt.find("account-remove-confirm").is_none());
    assert_eq!(rt.state.agent_accounts.accounts.len(), 2);
    click(&mut rt, "account-remove-bbbbbbbb");
    assert!(text_in(&rt, "account-remove-confirm").contains("Remove Work?"));
    let ([_, y_work, _, h_work], _) = rt.presented("account-bbbbbbbb").unwrap();
    let ([_, y_confirm, _, _], _) = rt.presented("account-remove-confirm").unwrap();
    assert!(y_confirm > y_work + h_work);
}

/// Whether the element with this key is drawn faded, as a disabled `.lc-button` is.
fn faded(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no element {key}")).opacity < 0.9
}

/// Settings › AI agents open in the real window, on these accounts.
fn agents_page(root: &Path, accounts: Accounts) -> Runtime<State> {
    use_accounts(accounts);
    let data = root.join("data");
    std::fs::create_dir_all(data.join("electron")).unwrap();
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Runtimes);
    let mut mounted = State::default();
    crate::agents_section::scene(&mut mounted);
    s.settings_panel.agents = mounted.settings_panel.agents.take();
    s.data = Some(crate::store::Store::new(data.join("native"), data.join("electron")).unwrap());
    let mut rt = Runtime::new(s, crate::view, (1100.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update(|s, _| {
        crate::settings_panel::open(s);
        s.settings_panel.page = crate::settings_pages::SettingsPageId::from_str("runtimes");
        let mut discovery = State::default();
        crate::agents_section::scene(&mut discovery);
        s.settings_panel.agents = discovery.settings_panel.agents.take().map(|mut found| {
            found.retain(|a| a.id == "codex" || a.id == "claude");
            found
        });
    });
    settle(&mut rt);
    rt
}

fn scratch(name: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("locust-{name}-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()));
    std::fs::create_dir_all(&root).unwrap();
    root
}

// case: shows the agent-owned sign-in card without starting a login on render
#[test]
fn the_card_draws_a_new_and_a_waiting_account_and_starts_no_sign_in() {
    let _reset = test_guard();
    let root = scratch("accounts-card");
    let logins = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = logins.clone();
    let login: Arc<locust_core::agent_accounts::Login> = Arc::new(move |_: Agent, _: &Path, _: &[(&'static str, String)], _done: Box<dyn FnOnce(bool) + Send>| {
        counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(Box::new(|| {}) as Cancel)
    });
    let added = Accounts::new(&root, login, Box::new(|| None), Box::new(|_, _| false));
    let work = added.add("codex", "Work").unwrap().id;
    let personal = added.add("codex", "Personal").unwrap().id;
    // Personal's sign-in is under way: its browser is open and the agent has not answered.
    added.login(&personal).unwrap();
    assert_eq!(logins.load(std::sync::atomic::Ordering::SeqCst), 1);
    let mut rt = agents_page(&root, added);
    for _ in 0..20 {
        rt.frame(0.05);
    }
    let (w, p) = (work[8..16].to_owned(), personal[8..16].to_owned());
    let work_row = text_in(&rt, &format!("account-{w}"));
    assert!(work_row.contains("Work") && work_row.contains("Ready to sign in."), "{work_row}");
    assert!(work_row.contains("Sign in") && work_row.contains("Rename") && work_row.contains("Remove"), "{work_row}");
    let personal_row = text_in(&rt, &format!("account-{p}"));
    assert!(personal_row.contains("Finish signing in in your browser. This waits for the agent."), "{personal_row}");
    assert!(personal_row.contains("Cancel sign-in") && personal_row.contains("Rename"), "{personal_row}");
    // Electron draws Remove on a waiting account, disabled: it is there, and it cannot be pressed.
    assert!(faded(&rt, &format!("account-remove-{p}")), "Remove waits for the sign-in");
    click(&mut rt, &format!("account-remove-{p}"));
    assert!(rt.find("account-remove-confirm").is_none(), "a disabled Remove asks nothing");
    assert!(!faded(&rt, &format!("account-remove-{w}")));
    assert!(text_in(&rt, "accounts-codex").contains("Add another account"));
    assert_eq!(logins.load(std::sync::atomic::Ordering::SeqCst), 1, "drawing the card starts no sign-in");
    clear_accounts();
    let _ = std::fs::remove_dir_all(&root);
}

// case: hides added routes under organization policy while saying why Add is unavailable
#[test]
fn under_the_organization_s_policy_every_control_is_drawn_disabled_and_says_why() {
    let _reset = test_guard();
    let root = scratch("accounts-policy");
    let added = Accounts::new(&root, Arc::new(|_, _, _, _| Ok(Box::new(|| {}) as Cancel)), Box::new(|| None), Box::new(|_, _| false));
    let work = added.add("codex", "Work").unwrap().id;
    let mut policy = locust_core::org_policy::PolicyState { path: "/policy.json".into(), present: true, policy: Default::default(), error: None };
    policy.policy.insert("accounts".into(), serde_json::json!(false));
    locust_core::org_policy::use_policy_on_this_thread(Some(policy));
    let mut rt = agents_page(&root, added);
    let w = work[8..16].to_owned();
    let said = text_in(&rt, "accounts-codex");
    assert!(said.contains("Set by your organization"), "{said}");
    for key in ["account-add-another-codex".to_owned(), format!("account-sign-in-{w}"), format!("account-rename-{w}")] {
        assert!(faded(&rt, &key), "{key} is drawn disabled");
    }
    // Remove is not the organization's to stop (Electron disables it only while a sign-in waits).
    assert!(!faded(&rt, &format!("account-remove-{w}")));
    click(&mut rt, "account-add-another-codex");
    assert!(!rt.state.agent_accounts.form(Agent::Codex).adding, "a disabled Add opens no name");
    click(&mut rt, &format!("account-rename-{w}"));
    assert!(rt.state.agent_accounts.form(Agent::Codex).editing.is_none(), "a disabled Rename opens no name");
    locust_core::org_policy::use_policy_on_this_thread(None);
    rt.update(|_, _| {});
    settle(&mut rt);
    assert!(!text_in(&rt, "accounts-codex").contains("Set by your organization"));
    assert!(!faded(&rt, "account-add-another-codex"));
    clear_accounts();
    let _ = std::fs::remove_dir_all(&root);
}

// Electron's own test for these words reads its source for "this PC" (a-mac-says-menu-bar-and-log-in.test.tsx); this one
// reads what the card draws.
#[test]
fn this_machine_s_row_names_the_machine_and_says_what_uses_it() {
    use locust_core::machine_words::{machine_words, this_machine};
    assert_eq!(this_sign_in(machine_words(Some("darwin"))), "This Mac's sign-in");
    assert_eq!(this_sign_in(machine_words(Some("win32"))), "This PC's sign-in");
    let max = "account_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Runtimes);
    let mut mounted = State::default();
    crate::agents_section::scene(&mut mounted);
    s.settings_panel.agents = mounted.settings_panel.agents.take();
    s.agent_accounts.accounts = vec![Account { id: max.into(), agent: Agent::Claude, name: "Max".into(), state: AccountState::Ready }];
    let mut rt = Runtime::new(s, |s, _| agent_block(s, &crate::look::controls::Look::new(true), Agent::Claude),
        (1000.0, 850.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let own = text_in(&rt, "account-this-computer-claude");
    assert!(own.contains(&this_sign_in(this_machine())), "{own}");
    assert!(own.contains("New conversations use this, and a teammate with no account picked."), "{own}");
    rt.update(|s, _| s.agent_accounts.for_new = vec![max.into()]);
    rt.frame(0.0);
    let own = text_in(&rt, "account-this-computer-claude");
    assert!(own.contains("Used when a conversation picks it.") && !own.contains("New conversations use this"), "{own}");
    click(&mut rt, "account-remove-aaaaaaaa");
    let asked = text_in(&rt, "account-remove-confirm");
    assert!(asked.contains(&format!("{} and your project files stay where they are.", this_sign_in(this_machine()))), "{asked}");
    assert!(!asked.contains("This computer's"), "{asked}");
}

// Electron draws the accounts under an agent only when it is installed (Screens.tsx `runtime.installed &&`).
#[test]
fn an_agent_that_is_not_installed_has_no_accounts_card() {
    let _reset = test_guard();
    let root = scratch("accounts-installed");
    let added = Accounts::new(&root, Arc::new(|_, _, _, _| Ok(Box::new(|| {}) as Cancel)), Box::new(|| None), Box::new(|_, _| false));
    let mut rt = agents_page(&root, added);
    // Screens.tsx:2444–2445 only mounts accounts under an installed runtime row.
    rt.update(|s, _| s.settings_panel.agents = None);
    settle(&mut rt);
    assert!(rt.find("accounts-claude").is_none() && rt.find("accounts-codex").is_none(), "before installed agents are known, no account row");
    let found = |id: &str, installed: bool| locust_core::agents::Found {
        id: id.into(),
        display_name: id.into(),
        installed,
        version: None,
        auth: locust_core::agents::Auth::Authenticated,
        ready: installed,
        status: if installed { locust_core::agents::Probe::Ready } else { locust_core::agents::Probe::Missing },
        unsupported_note: None,
        through_cli: false,
        checking: false,
    };
    rt.update(|s, _| s.settings_panel.agents = Some(vec![found("codex", true), found("claude", false)]));
    settle(&mut rt);
    assert!(rt.find("accounts-codex").is_some());
    assert!(rt.find("accounts-claude").is_none(), "Claude Code is not installed");
    clear_accounts();
    let _ = std::fs::remove_dir_all(&root);
}

const READING: &str = "weekly window 64% used · resets 2099-11-04T06:36:18.000Z · 5-hour window 15% left · as of 2026-11-23T10:00:00.000Z";

/// The element with this key, as drawn.
fn drawn(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no element {key}"))
}

// shell.css 24701-24800 (.lc-agentaccounts): Electron has no test of the card's look, so this one reads its rules.
#[test]
fn the_card_is_drawn_to_electron_s_rules_in_both_themes() {
    let _reset = test_guard();
    let root = scratch("accounts-look");
    let dones: Arc<Mutex<Vec<Box<dyn FnOnce(bool) + Send>>>> = Arc::default();
    let held = dones.clone();
    let login: Arc<locust_core::agent_accounts::Login> = Arc::new(move |_: Agent, _: &Path, _: &[(&'static str, String)], done: Box<dyn FnOnce(bool) + Send>| {
        held.lock().unwrap().push(done);
        Ok(Box::new(|| {}) as Cancel)
    });
    let added = Accounts::new(&root, login, Box::new(|| None), Box::new(|_, _| false));
    let max = added.add("claude", "Max").unwrap().id;
    let work = added.add("claude", "Work").unwrap().id;
    added.login(&work).unwrap();
    (dones.lock().unwrap().remove(0))(true);
    // Work signed in first and took new conversations; Max is new. Work's plan has a reading.
    let mut rt = agents_page(&root, added);
    let (m, w) = (max[8..16].to_owned(), work[8..16].to_owned());
    rt.update(|s, _| {
        s.usage_readings.insert(locust_core::agent_accounts::usage_key("claude", Some(&work)), READING.into());
        s.agent_accounts.form_mut(Agent::Claude).removing = s.agent_accounts.accounts.iter().find(|a| a.id == max).cloned();
    });
    for dark in [true, false] {
        rt.update(move |s, _| s.appearance = Some(dark));
        settle(&mut rt);
        let l = crate::look::controls::Look::new(dark);
        // `.lc-agentaccounts .lc-button`: 28 high, 8 across.
        for key in [format!("account-sign-in-{m}"), format!("account-rename-{w}"), "account-delete".into(), "account-add-another-claude".into()] {
            let ([_, _, width, height], _) = rt.presented(&key).unwrap_or_else(|| panic!("no {key}"));
            assert_eq!(height, 28.0, "{key}");
            assert!(width < 200.0, "{key} is {width} wide");
        }
        // The list's top edge and each row's bottom edge: one hairline each.
        for key in ["account-rule-top-claude".to_owned(), "account-rule-this-computer-claude".into(), format!("account-rule-{m}"), format!("account-rule-{w}")] {
            let rule = drawn(&rt, &key);
            assert_eq!(rule.rect[3], 1.0, "{key}");
            assert_eq!(rule.fill, l.c("border-hairline"), "{key} dark={dark}");
        }
        // A row's name in the primary text, where its sign-in stands in the muted text.
        let words = |said: &str| rt.elements().into_iter().find(|e| e.text.as_deref() == Some(said)).unwrap_or_else(|| panic!("no {said}"));
        assert_eq!(words("Work").text_color, Some(l.c("text-primary")));
        assert_eq!(words("Signed in. New conversations use this account.").text_color, Some(l.c("text-muted")));
        assert_eq!(words("Ready to sign in.").text_color, Some(l.c("text-muted")));
        // Delete this account is the danger button; Keep account is not.
        assert_eq!(drawn(&rt, "account-delete").fill, l.c("red-tint"), "dark={dark}");
        assert_eq!(drawn(&rt, "account-keep").fill, l.c("bg-control"));
        // Add another account leads with its plus.
        let ([ax, _, _, _], _) = rt.presented("account-add-another-claude").unwrap();
        let ([px, _, pw, _], _) = rt.presented("account-add-another-claude-plus").unwrap();
        assert!(px > ax && pw == 13.0, "the plus is 13 and inside the button");
        // Work's plan, under its row and above its rule.
        let ([_, row_y, _, row_h], _) = rt.presented(&format!("account-{w}")).unwrap();
        let ([_, meter_y, _, _], _) = rt.presented(&format!("account-usage-{w}")).unwrap();
        let ([_, rule_y, _, _], _) = rt.presented(&format!("account-rule-{w}")).unwrap();
        assert!(meter_y >= row_y + row_h && meter_y < rule_y, "{row_y} {meter_y} {rule_y}");
        assert!(rt.find(&format!("account-usage-{m}")).is_none(), "no reading, no meters");
    }
    clear_accounts();
    let _ = std::fs::remove_dir_all(&root);
}

// The pictures are judged by eye (`--scene settings-accounts`, `settings-accounts-light`); this says they draw the card
// on screen with every state it is there to show.
#[test]
fn the_accounts_scenes_draw_every_state_on_screen_in_both_themes() {
    let _reset = test_guard();
    // `--scene` reads main's own list, which no test can call: its two lines are read here.
    let main = include_str!("../main.rs");
    for line in [r#"("settings-accounts", agent_accounts_card::scene),"#, r#"("settings-accounts-light", agent_accounts_card::light_scene),"#] {
        assert!(main.contains(line), "main.rs's --scene list has {line}");
    }
    for (light, scene_fn) in [(false, scene as fn(&mut State)), (true, light_scene)] {
        let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Runtimes);
    let mut mounted = State::default();
    crate::agents_section::scene(&mut mounted);
    s.settings_panel.agents = mounted.settings_panel.agents.take();
        scene_fn(&mut s);
        assert!(!light || s.appearance == Some(false), "the light scene is light");
        // The headless window's size (main.rs, `placement` when headless).
        let mut rt = Runtime::new(s, crate::view, (1215.0, 800.0), Env::new(true, 1.0));
        settle(&mut rt);
        // Screens.tsx:2337–2345 puts Remote Control before the accounts on a machine with Claude.
        // The pane scrolls. Reveal the card before checking that the full thing still fits on screen.
        rt.update(|_, tx| tx.scroll_into_view("accounts-claude"));
        settle(&mut rt);
        let ([_, y, _, h], _) = rt.presented("accounts-claude").expect("the Claude Code accounts");
        assert!(y >= 0.0 && y + h <= 800.0, "the card is on screen: {y} {h}");
        let claude = text_in(&rt, "accounts-claude");
        for said in ["Signed in. New conversations use this account.", "Finish signing in in your browser. This waits for the agent.", "Cancel sign-in", "Add another account", "Show the account on the model chip"] {
            assert!(claude.contains(said), "{said}: {claude}");
        }
        assert!(rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("account-usage-"))), "Max's plan is read");
        assert!(text_in(&rt, "accounts-codex").contains("Sign-in did not finish. Your other accounts are unchanged."));
        assert!(rt.state.agent_accounts.form(Agent::Codex).message.is_none(), "{:?}", rt.state.agent_accounts.form(Agent::Codex).message);
    }
    let _ = std::fs::remove_dir_all(std::env::temp_dir().join(format!("locust-accounts-scene-{}", std::process::id())));
}

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

/// The declaration `name` in Electron's rule for `selector`, read from shell.css.
fn electron_rule(selector: &str, name: &str) -> &'static str {
    let start = SHELL_CSS.rfind(&format!("\n{selector} {{")).unwrap_or_else(|| panic!("no {selector} in shell.css")) + selector.len() + 3;
    let rule = SHELL_CSS[start..].split('}').next().unwrap();
    rule.lines().map(str::trim).find_map(|l| l.strip_prefix(&format!("{name}:"))).unwrap_or_else(|| panic!("no {name} in {selector}")).trim().trim_end_matches(';')
}

/// The token a `var(--lc-NAME)` names.
fn token(value: &str) -> &str {
    let at = value.find("var(--lc-").unwrap_or_else(|| panic!("no var in {value}")) + "var(--lc-".len();
    value[at..].split(')').next().unwrap()
}

fn a11y_node<'a>(node: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
    if node["key"] == key {
        return Some(node);
    }
    node["children"].as_array()?.iter().find_map(|child| a11y_node(child, key))
}

fn said_disabled(rt: &Runtime<State>, key: &str) -> bool {
    let tree = rt.accessibility_json();
    let node = a11y_node(&tree, key).unwrap_or_else(|| panic!("{key} is not in the accessibility tree"));
    node["states"].as_array().is_some_and(|states| states.iter().any(|s| s == "disabled"))
}

// Under the same Electron case as the test above: Electron's Add is a `<button disabled>`: a screen reader hears it as unavailable, not only sees it faded.
#[test]
fn under_the_organization_s_policy_add_another_account_tells_a_screen_reader_it_is_unavailable() {
    let _reset = test_guard();
    let root = scratch("accounts-policy-a11y");
    let added = Accounts::new(&root, Arc::new(|_, _, _, _| Ok(Box::new(|| {}) as Cancel)), Box::new(|| None), Box::new(|_, _| false));
    added.add("codex", "Work").unwrap();
    let mut rt = agents_page(&root, added);
    assert!(!said_disabled(&rt, "account-add-another-codex"), "without a policy Add is available");
    let mut policy = locust_core::org_policy::PolicyState { path: "/policy.json".into(), present: true, policy: Default::default(), error: None };
    policy.policy.insert("accounts".into(), serde_json::json!(false));
    locust_core::org_policy::use_policy_on_this_thread(Some(policy));
    rt.update(|_, _| {});
    settle(&mut rt);
    assert!(said_disabled(&rt, "account-add-another-codex"), "under the policy Add says it is unavailable");
    locust_core::org_policy::use_policy_on_this_thread(None);
    clear_accounts();
    let _ = std::fs::remove_dir_all(&root);
}

// shell.css `.lc-agentaccounts__confirm` and `.lc-agentaccounts__add`, read here rather than retyped.
#[test]
fn the_remove_question_s_edge_and_the_gap_above_add_are_electron_s() {
    let edge = electron_rule(".lc-agentaccounts__confirm", "border");
    assert!(edge.starts_with("1px solid"), "{edge}");
    for dark in [true, false] {
        let l = crate::look::controls::Look::new(dark);
        assert_eq!(super::confirm_edge(&l), l.c(token(edge)), "dark={dark}");
    }
    let _reset = test_guard();
    let root = scratch("accounts-add-gap");
    let added = Accounts::new(&root, Arc::new(|_, _, _, _| Ok(Box::new(|| {}) as Cancel)), Box::new(|| None), Box::new(|_, _| false));
    let work = added.add("codex", "Work").unwrap().id;
    let mut rt = agents_page(&root, added);
    let want = crate::look::controls::Look::new(true).t.px(token(electron_rule(".lc-agentaccounts__add", "margin-top")));
    let ([_, rule_y, _, rule_h], _) = rt.presented(&format!("account-rule-{}", &work[8..16])).unwrap();
    let ([_, add_y, _, _], _) = rt.presented("account-add-another-codex").unwrap();
    assert!((add_y - (rule_y + rule_h) - want).abs() < 0.5, "gap {} where Electron's is {want}", add_y - (rule_y + rule_h));
    // The question as drawn: its ring is the edge above, one point wide, in both themes.
    click(&mut rt, &format!("account-remove-{}", &work[8..16]));
    for dark in [true, false] {
        rt.update(move |s, _| s.appearance = Some(dark));
        settle(&mut rt);
        let l = crate::look::controls::Look::new(dark);
        let asked = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("account-remove-confirm")).expect("the question is drawn");
        assert_eq!((asked.border, asked.border_width), (l.c(token(edge)), 1.0), "dark={dark}");
    }
    clear_accounts();
    let _ = std::fs::remove_dir_all(&root);
}

// Job 77's shared-run failures: one test's fake accounts reached a discovery fixture on another thread. A test's
// accounts now belong to its own thread; a window on another thread sees none of them.
#[test]
fn a_tests_accounts_stay_on_its_own_thread() {
    let _guard = test_guard();
    let root = std::env::temp_dir().join(format!("locust-own-thread-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()));
    std::fs::create_dir_all(&root).unwrap();
    let login: Arc<locust_core::agent_accounts::Login> = Arc::new(|_: Agent, _: &Path, _: &[(&'static str, String)], _done: Box<dyn FnOnce(bool) + Send>| {
        Ok(Box::new(|| {}) as Cancel)
    });
    use_accounts(Accounts::new(&root, login, Box::new(|| None), Box::new(|_, _| false)));
    assert!(accounts(&State::default()).is_some(), "this test's window reads its own accounts");
    let elsewhere = std::thread::spawn(|| accounts(&State::default()).is_none()).join().unwrap();
    assert!(elsewhere, "a window on another thread sees none of them");
    clear_accounts();
    let _ = std::fs::remove_dir_all(&root);
}

fn quiet_login() -> Arc<locust_core::agent_accounts::Login> {
    Arc::new(|_: Agent, _: &Path, _: &[(&'static str, String)], _done: Box<dyn FnOnce(bool) + Send>| Ok(Box::new(|| {}) as Cancel))
}

// Regression for job 77's move off the frame: AgentAccountsSettings.tsx keeps re-reading a waiting sign-in (its
// one-second poll, 57-119). The window's own poll must keep asking for that wake; nothing else re-reads the store.
#[test]
fn a_waiting_sign_in_keeps_the_window_s_poll_awake_and_nothing_waiting_lets_it_sleep() {
    let _reset = test_guard();
    let root = scratch("accounts-wake");
    let fixture = Accounts::new(&root, quiet_login(), Box::new(|| None), Box::new(|_, _| false));
    let personal = fixture.add("codex", "Personal").unwrap().id;
    let mut rt = agents_page(&root, fixture);
    // Only the call site under test: Settings' own sync, which the window's poll runs (main.rs `poll`).
    rt.poll = Some(|s, _, tx| crate::settings_panel::sync_code_font(s, tx));
    settle(&mut rt);
    let calm = rt.wake_deadline();
    assert!(calm.is_none(), "a ready-to-sign-in account asks for no wake, found {calm:?}");
    rt.update(|s, _| {
        let held = accounts(s).expect("the test's accounts");
        held.login(&personal).unwrap();
        s.agent_accounts.accounts.iter_mut().filter(|a| a.id == personal).for_each(|a| a.state = AccountState::Waiting);
    });
    settle(&mut rt);
    assert!(rt.wake_deadline().is_some(), "a sign-in under way keeps the window polling for the agent's answer");
    clear_accounts();
    let _ = std::fs::remove_dir_all(&root);
}

// Regression for job 77's per-runtime forms (Screens.tsx mounts the form only in an installed runtime's row): a
// runtime that leaves discovery takes its draft with it, so coming back shows Add another account, not the old name.
#[test]
fn a_runtime_that_leaves_discovery_forgets_its_draft_and_the_other_runtime_keeps_its_own() {
    let _reset = test_guard();
    let root = scratch("accounts-unmount");
    let accounts = Accounts::new(&root, quiet_login(), Box::new(|| None), Box::new(|_, _| false));
    let mut rt = agents_page(&root, accounts);
    // Only the call site under test: the agents section's poll, as the window's poll runs it (main.rs `poll`).
    rt.poll = Some(|s, _, _| crate::agents_section::poll(s));
    for (agent, name) in [(Agent::Claude, "Draft"), (Agent::Codex, "Kept")] {
        rt.update(|s, _| {
            let form = s.agent_accounts.form_mut(agent);
            form.adding = true;
            form.name.text = name.into();
        });
    }
    settle(&mut rt);
    assert!(rt.find("account-add-form-claude").is_some() && rt.find("account-add-form-codex").is_some());
    let set_claude = |rt: &mut Runtime<State>, installed: bool| {
        rt.update(|s, _| {
            for found in s.settings_panel.agents.as_mut().unwrap().iter_mut().filter(|f| f.id == "claude") {
                found.installed = installed;
            }
        });
        settle(rt);
    };
    set_claude(&mut rt, false);
    set_claude(&mut rt, true);
    assert!(rt.find("account-add-form-claude").is_none(), "Claude's draft went with its row");
    assert!(rt.find("account-add-another-claude").is_some());
    assert!(rt.state.agent_accounts.form(Agent::Claude).name.text.is_empty());
    assert_eq!(rt.state.agent_accounts.form(Agent::Codex).name.text, "Kept", "Codex's row never left");
    assert!(rt.find("account-add-form-codex").is_some());
    clear_accounts();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_account_change_wakes_the_window_after_leaving_the_agents_page() {
    let _reset = test_guard();
    let root = scratch("account-completion-wake");
    let fixture = Accounts::new(&root, quiet_login(), Box::new(|| None), Box::new(|_, _| false));
    let mut rt = agents_page(&root, fixture);
    let (wake, woke) = mpsc::channel();
    rt.state.agent_accounts.set_waker(Arc::new(move || { let _ = wake.send(()); }));
    let (release, hold) = mpsc::channel();
    rt.update(|s, tx| {
        act(s, tx, Agent::Codex, ChangesForm::None, move |accounts| {
            hold.recv().unwrap();
            accounts.add("codex", "Work from the worker")
        });
    });
    rt.settle_all();
    rt.frame(0.0);
    assert!(rt.wake_deadline().is_none());
    rt.update(|s, _| s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Chat));
    release.send(()).unwrap();
    woke.recv_timeout(Duration::from_secs(5)).unwrap();
    rt.update(|s, _| { assert!(poll(s)); });
    let account = rt.state.agent_accounts.accounts.iter().find(|a| a.name == "Work from the worker").unwrap();
    let key = format!("account-{}", &account.id[8..16]);
    rt.update(|s, _| s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Runtimes));
    rt.settle_all();
    rt.frame(0.0);
    assert!(text_in(&rt, &key).contains("Work from the worker"));
    clear_accounts();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_account_read_leaves_the_window_live_and_wakes_it_when_it_lands() {
    let _reset = test_guard();
    let root = scratch("account-first-read-wake");
    let fixture = Accounts::new(&root, quiet_login(), Box::new(|| None), Box::new(|_, _| false));
    let id = fixture.add("codex", "Work from the first read").unwrap().id;
    let mut rt = agents_page(&root, fixture);
    let (wake, woke) = mpsc::channel();
    let (release, hold) = mpsc::channel();
    rt.state.agent_accounts.set_waker(Arc::new(move || { let _ = wake.send(()); }));
    rt.state.agent_accounts.hold_read = Some(hold);
    let key = format!("account-{}", &id[8..16]);
    rt.update(|s, _| {
        s.agent_accounts.accounts.clear();
        reload(s);
    });
    rt.settle_all();
    rt.frame(0.0);
    assert!(rt.find(&key).is_none());
    assert!(rt.find("account-this-computer-codex").is_some());
    rt.key(rune::Key::Tab.into());
    rt.frame(0.0);
    assert!(rt.elements().iter().any(|element| element.focused));

    release.send(()).unwrap();
    woke.recv_timeout(Duration::from_secs(5)).unwrap();
    rt.update(|s, _| { assert!(poll(s)); });
    rt.settle_all();
    rt.frame(0.0);
    assert!(text_in(&rt, &key).contains("Work from the first read"));
    clear_accounts();
    let _ = std::fs::remove_dir_all(&root);
}
