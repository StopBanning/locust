//! The Chat Apps forms belong to the App section, not the window. Electron
//! Screens.tsx:3521–3542 unmounts them on another section. ChatAppRow.tsx:11–20
//! reads the actual app state again when mounted.
use super::*;

pub(super) fn forget_forms(s: &mut State) {
    let apps = &mut s.chat_apps;
    apps.discord_open = false;
    apps.slack_open = false;
    apps.telegram_open = false;
    apps.discord_token = TextEdit::default();
    apps.slack_bot_token = TextEdit::default();
    apps.slack_app_token = TextEdit::default();
    apps.telegram_token = TextEdit::default();
    apps.clear_copied();
}
