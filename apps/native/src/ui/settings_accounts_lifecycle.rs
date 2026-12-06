//! When Screens.tsx mounts the accounts controls only on AI agents, the pending name
//! and removal disappear with that pane (AgentAccountsSettings.tsx:34–38,68–105).
use super::*;

pub(super) fn forget_form(s: &mut State) {
    s.agent_accounts.adding = None;
    s.agent_accounts.editing = None;
    s.agent_accounts.name = TextEdit::default();
    s.agent_accounts.removing = None;
    s.agent_accounts.message = None;
}
