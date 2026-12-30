use super::*;
use locust_core::agent_accounts::{Account, AccountState, Agent};
use locust_core::engine::{Model, Models};
use rune::{Env, Runtime};

const MAX: &str = "account_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const REMOVED: &str = "account_ffffffffffffffffffffffffffffffff";

fn max() -> Account {
    Account { id: MAX.into(), agent: Agent::Claude, name: "max".into(), state: AccountState::Ready }
}

fn read_chip(shown: bool, accounts: Vec<Account>, account: Option<&str>, for_new: bool) -> String {
    read_chip_on("claude-opus-5-5", None, shown, accounts, account, for_new)
}

/// The chip on `model`; `resolved` is the model a finished run said `account-default` is (Electron's `resolvedModels`).
fn read_chip_on(model: &str, resolved: Option<&str>, shown: bool, accounts: Vec<Account>, account: Option<&str>, for_new: bool) -> String {
    let mut s = State::default();
    if let Some(resolved) = resolved {
        s.resolved_model_names.insert(format!("claude:{model}"), resolved.into());
    }
    s.settings_panel.settings.account_on_chip = shown;
    s.agent_accounts.accounts = accounts;
    if for_new {
        s.agent_accounts.for_new.push(MAX.into());
    }
    let mut header = Teammate {
        id: LEDGER_TARGET.into(), name: "Claude Code".into(), role: "Conversation".into(),
        runtime: Some("claude".into()), model: Some(model.into()),
        account: None, busy: false, runs_in: "accept-edits".into(), folder: None,
    };
    let conversation = Conversation { conversation_id: (!for_new).then(|| "mission_chip".into()), turns: vec![] };
    if for_new {
        header.id = "tm_claude".into();
        s.teammates.push(header.clone());
        s.conversations.insert(header.id.clone(), conversation);
    } else {
        let tip = "mission_chip".to_owned();
        let route = format!("claude-account:{}", account.unwrap_or("default"));
        s.ledger = Some(LedgerPane {
            cold_tip: None, header: header.clone(), conversation, items: vec![], dir: Default::default(),
            worker: None, snapshot: ledger::Snapshot {
                tip: tip.clone(),
                turn_metas: vec![ledger::Metadata { mission_id: tip, runtime: "claude".into(), resolved_route_id: route, ..Default::default() }],
                ..Default::default()
            }, due: 0.0, loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.0,
        });
    }
    s.models.insert(header.id.clone(), vec![Models {
        teammate: None, runtime: "claude".into(), model: header.model.clone(), effort: None,
        models: vec![Model { id: "claude-opus-5-5".into(), name: "Opus 5.5".into(), efforts: vec![] }],
    }]);
    s.settings_panel.agents = Some(vec![locust_core::agents::Found {
        id: "claude".into(), display_name: "Claude Code".into(), installed: true, version: None,
        auth: locust_core::agents::Auth::Authenticated, ready: true, status: locust_core::agents::Probe::Ready,
        unsupported_note: None, through_cli: false, checking: false,
    }]);
    let mut rt = Runtime::new(s, |s, _| thread_view(s, &Palette::new(true)), (1000.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let ([x, y, w, h], _) = rt.presented("model-chip").unwrap();
    rt.elements().into_iter()
        .filter(|e| (x..=x+w).contains(&(e.rect[0]+e.rect[2]/2.0)) && (y..=y+h).contains(&(e.rect[1]+e.rect[3]/2.0)))
        .filter_map(|e| e.text).collect::<Vec<_>>().join(" ")
}

// case: names nothing extra while the computer's own sign-in is the only account
#[test]
fn the_only_signin_needs_no_account_name() {
    let label = read_chip(true, vec![], None, false);
    assert!(label.contains("Opus 5.5"), "{label}");
    assert!(!label.contains("This Mac") && !label.contains("This computer"), "{label}");
    // Electron's own row here is the account's default model (`account-default`, :27, :43-48).
    let label = read_chip_on("account-default", None, true, vec![], None, false);
    assert!(label.contains("Claude"), "{label}");
    assert!(!label.contains("This Mac") && !label.contains("This computer"), "{label}");
}

// case: names nothing for the computer's own sign-in, even beside an added account
#[test]
fn the_computers_signin_stays_unnamed_beside_added_accounts() {
    let label = read_chip(true, vec![max()], None, false);
    assert!(label.contains("Opus 5.5"), "{label}");
    assert!(!label.contains("This Mac") && !label.contains(" · max"), "{label}");
    // The account's default model, before and after a run has said which model that is (:52-54, :58-59).
    for resolved in [None, Some("claude-opus-5-5")] {
        let label = read_chip_on("account-default", resolved, true, vec![max()], None, false);
        assert!(label.contains("Claude"), "{label}");
        assert_eq!(label.contains("Opus 5.5"), resolved.is_some(), "{label}");
        assert!(!label.contains("This Mac") && !label.contains("This computer") && !label.contains(" · max"), "{label}");
    }
}

// case: names no account on the chip unless the person turned it on, even on an added account
#[test]
fn added_accounts_are_unnamed_on_the_chip_by_default() {
    let default_shown = State::default().settings_panel.settings.account_on_chip;
    assert!(!default_shown, "account_on_chip should be off by default");
    let label = read_chip(default_shown, vec![max()], Some(MAX), false);
    assert!(label.contains("Opus 5.5") && !label.contains(" · max"), "{label}");
    assert!(!read_chip(default_shown, vec![max()], None, true).contains(" · max"));
    // The account's default model, picked on the added account and set for new conversations (:70-72).
    for (account, for_new) in [(Some(MAX), false), (None, true)] {
        let label = read_chip_on("account-default", None, default_shown, vec![max()], account, for_new);
        assert!(label.contains("Claude") && !label.contains(" · max"), "{label}");
    }
}

// case: names the added account when the conversation is on it, or when it is set for new conversations, once turned on
#[test]
fn the_enabled_chip_names_both_the_recorded_account_and_a_new_default() {
    assert!(read_chip(true, vec![max()], Some(MAX), false).contains(" · max"));
    assert!(read_chip(true, vec![max()], None, true).contains(" · max"));
    // The model and the account are one name (:91-92), and the account's default model takes it too (:89-90, :93-96).
    let label = read_chip(true, vec![max()], Some(MAX), false);
    assert!(label.contains("Opus 5.5 · max"), "{label}");
    for (account, for_new) in [(Some(MAX), false), (None, true)] {
        let label = read_chip_on("account-default", None, true, vec![max()], account, for_new);
        assert!(label.contains("Claude · max"), "{label}");
        assert!(!label.contains("This Mac") && !label.contains("This computer"), "{label}");
    }
}

// case: says Removed account for an id that is no longer on the list
#[test]
fn the_enabled_chip_names_a_removed_account_honestly() {
    assert!(read_chip(true, vec![max()], Some(REMOVED), false).contains("Removed account"));
}
