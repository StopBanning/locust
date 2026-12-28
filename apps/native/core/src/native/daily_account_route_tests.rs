//! Electron's new-conversations-use-the-account-you-signed-in at the production routing boundary.
//! No runtime launches or sockets: use the ordinary start's account selector, route ID and account environment.
use super::*;

const MAX: &str = "account_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const OTHER: &str = "account_bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn ready_accounts(t: &Temp) -> crate::agent_accounts::Accounts {
    let store = t.store();
    let root = store.root().join("agent-accounts");
    for id in [MAX, OTHER] {
        fs::create_dir_all(root.join(id)).unwrap();
    }
    fs::write(root.join("accounts.json"), json!([
        {"id":MAX,"runtime":"claude","name":"max","state":"ready","forNew":true},
        {"id":OTHER,"runtime":"claude","name":"Other","state":"ready"}
    ]).to_string()).unwrap();
    crate::agent_accounts::Accounts::new(
        store.root(), std::sync::Arc::new(|_, _, _, _| panic!("fixture never signs in")),
        Box::new(|| None), Box::new(|_, _| false),
    )
}

// case: runs a start that names no account on that account, and its route says so; a named account and a cloud turn are left alone
#[test]
fn a_start_uses_the_new_account_unless_it_names_its_own() {
    let t = Temp::new();
    let accounts = ready_accounts(&t);
    let job = claude_job(&t, None, "Read this folder");
    let derive = |origin: Origin| account_at_start(&job, &origin, true, |r| accounts.for_new(r).unwrap());
    let chosen = derive(Origin::default());
    assert_eq!(chosen.as_deref(), Some(MAX));
    let route = route_id_at_start("claude", None, chosen.as_deref());
    assert_eq!(route, format!("claude:account-default-account:{MAX}"));
    let home = t.store().root().join("agent-accounts").join(MAX).to_string_lossy().into_owned();
    let env = accounts.launch_env("claude", chosen.as_deref()).unwrap();
    assert!(env.contains(&("CLAUDE_CONFIG_DIR", home)), "{env:?}");
    let named = derive(Origin { account: Some(Some(OTHER.into())), ..Default::default() });
    assert_eq!(named.as_deref(), Some(OTHER));
    accounts.use_for_new("claude", None).unwrap();
    let here = derive(Origin::default());
    assert_eq!(route_id_at_start("claude", None, here.as_deref()), "claude:account-default-account:default");
    assert!(accounts.launch_env("claude", here.as_deref()).unwrap().is_empty());
}

// case: leaves a reply in a conversation that ran on This Mac’s sign-in on it, rather than moving it to the new account
#[test]
fn the_reply_stays_on_the_computers_signin_after_a_new_default_is_set() {
    let t = Temp::new();
    let accounts = ready_accounts(&t);
    assert_eq!(accounts.for_new("claude").unwrap().as_deref(), Some(MAX));
    let prior = recorded_turn_route(&json!({
        "runtime":"claude", "model":"account-default", "resolvedRouteId":"claude-account:default", "mode":"ask"
    })).unwrap();
    let mut reply = claude_job(&t, Some("mission_prior"), "And this?");
    reply.teammate.account = Some(OTHER.into()); // An updated roster may name a different account too.
    let origin = Origin { account: Some(prior.account), ..Default::default() };
    let account = account_at_start(&reply, &origin, true, |_| panic!("an ordinary reply does not read the new default"));
    assert_eq!(account, None);
    assert_eq!(route_id_at_start("claude", None, account.as_deref()), "claude:account-default-account:default");
    assert!(accounts.launch_env("claude", account.as_deref()).unwrap().is_empty());
}

/// A failing check goes back to the account the turn ran on: not to the teammate's, and not to the computer's own.
#[test]
fn a_failing_check_goes_back_on_the_account_the_turn_ran_on() {
    let t = Temp::new();
    let mut fix = claude_job(&t, Some("mission_checked"), "The check failed.");
    fix.teammate.account = Some(OTHER.into());
    for ran_on in [Some(MAX), None] {
        let origin = check_fix_origin(json!({"kind": "check-fix"}), Mode::Auto, &t.0, "claude", ran_on);
        assert_eq!(account_at_start(&fix, &origin, true, |_| panic!("the turn's account is known")).as_deref(), ran_on);
    }
}
