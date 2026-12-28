//! Electron ArmedButton.tsx:17,40–69 as used by YourAccountSettings.tsx:122,150,162.

use super::*;
use std::collections::BTreeMap;
const SETTLE_MS: u64 = 400;

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Action {
    Delete,
    Bring,
    BringApproved { code: String },
    Approve { room: String, match_code: String },
}

#[derive(Clone, Copy)]
enum PressTime {
    #[cfg(not(test))]
    Input(rune::time::Instant),
    #[cfg(test)]
    Manual(u64),
}

impl PressTime {
    fn distinct_from(self, earlier: Self) -> bool {
        match (self, earlier) {
            #[cfg(not(test))]
            (Self::Input(now), Self::Input(before)) => {
                now.saturating_duration_since(before) >= std::time::Duration::from_millis(SETTLE_MS)
            }
            #[cfg(test)]
            (Self::Manual(now), Self::Manual(before)) => now.saturating_sub(before) >= SETTLE_MS,
        }
    }
}

#[derive(Default)]
pub(super) struct Arms {
    // Each button owns its own armed time. Keep the signed-in identity so a changed
    // account cannot inherit an armed press from the previous copy.
    at: BTreeMap<Action, (String, PressTime)>,
    #[cfg(test)]
    pub(super) milliseconds: u64,
}

impl Arms {
    pub(super) fn clear(&mut self) {
        self.at.clear();
    }

    pub(super) fn forget_approval(&mut self, ignored_room: &str) {
        self.at.retain(|action, _| !matches!(action, Action::Approve { room, .. } if room == ignored_room));
    }
}

impl Action {
    fn available(&self, state: &AccountPanelState) -> bool {
        if state.busy() { return false; }
        match self {
            Self::Delete => state.status.sync == AccountSyncState::On || state.status.has_key,
            Self::Bring => state.status.sync != AccountSyncState::On && state.status.elsewhere.is_some()
                && state.bringing.is_none() && state.recovery_input.text.trim().encode_utf16().count() >= 10,
            Self::BringApproved { code } => state.status.sync != AccountSyncState::On && state.status.elsewhere.is_some()
                && state.bringing.is_none()
                && state.status.asking.as_ref().is_some_and(|asking| asking.approvals.contains(code)),
            Self::Approve { room, match_code } => state.status.asks.iter()
                .any(|ask| &ask.room == room && &ask.match_code == match_code),
        }
    }
}

fn mounted(s: &State) -> bool {
    crate::pages::is(s, crate::pages::Page::Settings)
        && crate::settings_panel::shown_page(s) == Some(crate::settings_pages::SettingsPageId::App)
}

pub(super) fn drop_disabled_bring(s: &mut State) {
    if !Action::Bring.available(&s.settings_panel.account) {
        disarm(s, &Action::Bring);
    }
}

fn disarm(s: &mut State, action: &Action) -> bool {
    s.settings_panel.account.arms.at.remove(action).is_some()
}

fn press(
    s: &mut State,
    tx: &Tx,
    action: &Action,
    login: &str,
    confirm: &impl Fn(&mut State),
) {
    let acct = &mut s.settings_panel.account;
    if acct.status.signed_in.as_ref().is_none_or(|user| user.login != login) || !action.available(acct) {
        disarm(s, action);
        return;
    }
    #[cfg(test)]
    let now = PressTime::Manual(acct.arms.milliseconds);
    #[cfg(not(test))]
    let now = PressTime::Input(tx.input_time().unwrap_or_else(rune::time::Instant::now));
    #[cfg(test)]
    let _ = tx;
    match acct.arms.at.get(action) {
        Some((armed_user, before)) if armed_user == login => {
            // The too-fast second press does not start another 400ms interval.
            if now.distinct_from(*before) {
                disarm(s, action);
                confirm(s);
            }
        }
        _ => {
            acct.arms.at.insert(action.clone(), (login.to_owned(), now));
        }
    }
}

pub(super) fn button(
    s: &State,
    l: &crate::look::controls::Look,
    action: Action,
    key: impl Into<String>,
    rest: &str,
    aria: String,
    confirm_label: &'static str,
    confirm: impl Fn(&mut State) + 'static,
) -> El {
    let acct = &s.settings_panel.account;
    let login = acct.status.signed_in.as_ref().map(|user| user.login.clone());
    let disabled = login.is_none() || !action.available(acct);
    let armed = !disabled && acct.arms.at.get(&action)
        .is_some_and(|(user, _)| Some(user) == login.as_ref());
    let field = crate::phone_section::phone_boxed(l, if armed { confirm_label } else { rest }, disabled)
        .key(key).label(if armed { confirm_label.to_owned() } else { aria });
    let field = if armed { field.help(confirm_label) } else { field };
    let Some(login) = login.filter(|_| !disabled) else { return field };
    let blur = action.clone();
    let escape = action.clone();
    field.on_focus_change_before_next_input(move |s: &mut State, focused, _| {
        if !focused { disarm(s, &blur); }
    })
    .on_key(move |s: &mut State, event, _| event.key == Key::Escape && disarm(s, &escape))
    .on_press_tx(move |s: &mut State, tx| {
        if !mounted(s) {
            disarm(s, &action);
            return;
        }
        press(s, tx, &action, &login, &confirm);
    })
}

#[cfg(test)]
#[path = "your_account_armed_tests.rs"]
mod tests;
