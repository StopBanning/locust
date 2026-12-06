//! Switching the Settings page actually unmounts its local forms in Electron.
use super::*;
use rune::{Env, Key, KeyEvent, Runtime};

fn window(page: SettingsPageId) -> Runtime<State> {
    let mut state = State::default();
    crate::pages::show(&mut state, crate::pages::Page::Settings);
    state.settings_panel.page = Some(page);
    state.settings_panel.landed = (Some(page), None);
    let mut rt = Runtime::new(state, |s, cx| view(s, &Palette::new(cx.system_dark())),
        (1215.0, 1500.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("not on the screen: {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.02);
}

#[test]
fn leaving_ai_agents_cancels_its_unsaved_account_forms_but_not_its_accounts() {
    // AgentAccountsSettings.tsx:34–38 and Screens.tsx:2445 (the component only lives in the agent row).
    use locust_core::agent_accounts::{Account, AccountState, Agent};
    let account = Account { id: "account_cccccccccccccccccccccccccccccccc".into(),
        name: "Work".into(), agent: Agent::Claude, state: AccountState::Ready };
    for action in ["add", "rename", "remove"] {
        let mut rt = window(SettingsPageId::Runtimes);
        rt.update(|s, _| {
            s.agent_accounts.accounts = vec![account.clone()];
            for agent in [Agent::Claude, Agent::Codex] {
                let form = s.agent_accounts.form_mut(agent);
                form.name = TextEdit::new("Not saved");
                match action {
                    "add" => form.adding = true,
                    "rename" => form.editing = Some(account.id.clone()),
                    _ => form.removing = Some(account.clone()),
                }
            }
        });
        rt.frame(0.02);
        press(&mut rt, "settings-nav-appearance");
        assert_eq!(rt.state.settings_panel.page, Some(SettingsPageId::Appearance));
        let card = &rt.state.agent_accounts;
        for agent in [Agent::Claude, Agent::Codex] {
            let form = card.form(agent);
            assert!(!form.adding && form.editing.is_none() && form.removing.is_none(), "the {action} form survived leaving");
            assert!(form.name.text.is_empty(), "the old draft survived leaving");
        }
        assert_eq!(card.accounts, [account.clone()], "leaving does not remove accounts");
    }
}

#[test]
fn leaving_general_or_closing_settings_clears_its_unsubmitted_chat_setup() {
    // ChatAppsSettings.tsx:60–68,120–136, TelegramSettings.tsx:34–42; Screens.tsx:3521–3542.
    // Screens.tsx:1993–2003 passes no Close to ScreenHeader. Use the real window Escape and unmount.
    for destination in ["settings-nav-appearance", "escape"] {
        let mut rt = window(SettingsPageId::App);
        rt.update(|s, _| {
            let a = &mut s.chat_apps;
            a.discord_open = true;
            a.slack_open = true;
            a.telegram_open = true;
            a.discord_token = TextEdit::new("synthetic field fixture");
            a.slack_bot_token = TextEdit::new("synthetic field fixture");
            a.slack_app_token = TextEdit::new("synthetic field fixture");
            a.telegram_token = TextEdit::new("synthetic field fixture");
        });
        rt.frame(0.02);
        if destination == "escape" {
            rt.update(|s, tx| { super::sync_code_font(s, tx); }); // the normal tick while Settings is open
            rt.update(|s, tx| {
                assert!(crate::on_key(s, &KeyEvent::from(Key::Escape), tx));
                assert!(!crate::pages::is(s, crate::pages::Page::Settings));
                assert!(super::sync_code_font(s, tx), "leaving Settings unmounts its local forms");
            });
            rt.frame(0.02);
        } else {
            press(&mut rt, destination);
            assert_eq!(rt.state.settings_panel.page, Some(SettingsPageId::Appearance));
        }
        let a = &rt.state.chat_apps;
        assert!(!a.discord_open && !a.slack_open && !a.telegram_open, "a setup disclosure survived {destination}");
        assert!([&a.discord_token, &a.slack_bot_token, &a.slack_app_token, &a.telegram_token]
            .into_iter().all(|edit| edit.text.is_empty()), "an unsubmitted field survived {destination}");
    }
}

#[test]
fn coming_back_to_general_reads_the_chat_policy_that_arrived_while_it_was_hidden() {
    // ChatAppRow.tsx:11–20 and Screens.tsx:3521–3542: every mount reads the current setting.
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) { locust_core::org_policy::use_policy_on_this_thread(None); }
    }
    let _reset = Reset;
    let mut rt = window(SettingsPageId::Appearance);
    assert!(!rt.state.chat_apps.managed);
    let mut policy = locust_core::org_policy::PolicyState {
        path: "/fixture/policy.json".into(), present: true, policy: Default::default(), error: None,
    };
    policy.policy.insert("chatApps".into(), false.into());
    locust_core::org_policy::use_policy_on_this_thread(Some(policy));
    press(&mut rt, "settings-nav-app");
    assert!(rt.state.chat_apps.managed);
    assert!(!rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("chat-apps-list")));
}
