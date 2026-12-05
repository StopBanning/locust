//! Switching the Settings page actually unmounts its local forms in Electron.
use super::*;
use rune::{Env, Runtime};

fn window(page: SettingsPageId) -> Runtime<State> {
    let mut state = State::default();
    state.settings_panel.open = true;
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
            s.agent_accounts.name = TextEdit::new("Not saved");
            match action {
                "add" => s.agent_accounts.adding = Some(Agent::Claude),
                "rename" => s.agent_accounts.editing = Some(account.id.clone()),
                _ => s.agent_accounts.removing = Some(account.clone()),
            }
        });
        rt.frame(0.02);
        press(&mut rt, "settings-nav-appearance");
        assert_eq!(rt.state.settings_panel.page, Some(SettingsPageId::Appearance));
        let card = &rt.state.agent_accounts;
        assert!(card.adding.is_none() && card.editing.is_none() && card.removing.is_none(), "the {action} form survived leaving");
        assert!(card.name.text.is_empty(), "the old draft survived leaving");
        assert_eq!(card.accounts, [account.clone()], "leaving does not remove accounts");
    }
}
