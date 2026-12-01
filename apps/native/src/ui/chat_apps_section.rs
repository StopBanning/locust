//! Settings › General › "Chat apps" (Electron `ChatAppsSettings.tsx`, `ChatAppRow.tsx`, `TelegramSettings.tsx`,
//! 0.831-0.832): Discord, Slack, and Telegram rows, each walking from token setup to pairing and alerts.

use super::*;
use locust_core::chat_apps::{ChatAppId, ChatAppSettings, SlackTokens, spaced_code};
use locust_core::chat_discord_fmt::DISCORD_DEVELOPER_PORTAL;
use locust_core::chat_host;
use locust_core::chat_link::TokenInput;
use locust_core::chat_slack_fmt::slack_manifest_link;

/// TelegramSettings.tsx: the code a phone's camera reads to open the bot and pair, before a chat is paired and after.
const TELEGRAM_QR_PAIR: &str = "A code for your phone\u{2019}s camera. It opens your bot in Telegram to pair your chat.";
// shell.css:25733 (58ch). Chromium’s 12px Figtree line resolves this to 446.125 CSS px.
const CHAT_NOTE_CAP: f32 = 446.125;

// ChatAppRow.tsx:17,25: a failed call leaves the previous settings in place.
const READ_FAILED: &str = "This setting could not be read. It is unchanged.";
const CHANGE_FAILED: &str = "This setting could not be changed. It is unchanged.";
const APPS: [ChatAppId; 3] = [ChatAppId::Discord, ChatAppId::Slack, ChatAppId::Telegram];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Change {
    Connect,
    Pair,
    Remove,
    Alerts(bool),
}

#[cfg(test)]
type FakeChange = fn(Change, ChatAppId) -> Option<ChatAppSettings>;

const TELEGRAM_QR_PAIR_AGAIN: &str = "A code for your phone\u{2019}s camera. It pairs another Telegram chat in place of this one.";

#[derive(Default)]
pub(super) struct ChatAppsState {
    pub discord: ChatAppSettings,
    pub slack: ChatAppSettings,
    pub telegram: ChatAppSettings,
    pub discord_open: bool,
    pub slack_open: bool,
    pub telegram_open: bool,
    pub discord_token: TextEdit,
    pub slack_bot_token: TextEdit,
    pub slack_app_token: TextEdit,
    pub telegram_token: TextEdit,
    pub copied: Option<ChatAppId>,
    pub busy: bool,
    pub managed: bool,
    failures: HashMap<ChatAppId, &'static str>,
    #[cfg(test)]
    read_for_test: Option<fn(ChatAppId) -> Option<ChatAppSettings>>,
    #[cfg(test)]
    change_for_test: Option<FakeChange>,
    // Tests can exercise dispatch without creating, reading or printing any credential.
    #[cfg(test)]
    has_input_for_test: bool,
    #[cfg(test)]
    remove_for_test: Option<fn(ChatAppId) -> ChatAppSettings>,
}

impl ChatAppsState {
    pub fn settings_for(&self, app: ChatAppId) -> &ChatAppSettings {
        match app {
            ChatAppId::Discord => &self.discord,
            ChatAppId::Slack => &self.slack,
            ChatAppId::Telegram => &self.telegram,
        }
    }

    pub fn set_settings(&mut self, app: ChatAppId, next: ChatAppSettings) {
        match app {
            ChatAppId::Discord => self.discord = next,
            ChatAppId::Slack => self.slack = next,
            ChatAppId::Telegram => self.telegram = next,
        }
    }

    pub fn is_open(&self, app: ChatAppId) -> bool {
        match app {
            ChatAppId::Discord => self.discord_open,
            ChatAppId::Slack => self.slack_open,
            ChatAppId::Telegram => self.telegram_open,
        }
    }

    pub fn toggle_open(&mut self, app: ChatAppId) {
        match app {
            ChatAppId::Discord => self.discord_open = !self.discord_open,
            ChatAppId::Slack => self.slack_open = !self.slack_open,
            ChatAppId::Telegram => self.telegram_open = !self.telegram_open,
        }
    }
}

pub(super) fn reload(s: &mut State) {
    s.chat_apps.managed = chat_host::managed_refusal().is_some();
    for app in APPS {
        #[cfg(test)]
        let answer = if let Some(read) = s.chat_apps.read_for_test {
            read(app)
        } else {
            // The host is disabled for the ordinary test binary; that is not a UI failure fixture.
            Some(chat_host::settings(app))
        };
        #[cfg(not(test))]
        let answer = chat_host::settings_available().then(|| chat_host::settings(app));
        if let Some(settings) = answer {
            if s.chat_apps.failures.get(&app) == Some(&READ_FAILED) {
                s.chat_apps.failures.remove(&app);
            }
            s.chat_apps.set_settings(app, settings);
        } else {
            s.chat_apps.failures.insert(app, READ_FAILED);
        }
    }
}

fn editable(s: &State) -> bool {
    !s.chat_apps.busy && !s.chat_apps.managed
}

fn has_input(s: &State, app: ChatAppId) -> bool {
    #[cfg(test)]
    if s.chat_apps.has_input_for_test {
        return true;
    }
    let entered = |field: &TextEdit| !field.text.trim().is_empty();
    match app {
        ChatAppId::Discord => entered(&s.chat_apps.discord_token),
        ChatAppId::Slack => entered(&s.chat_apps.slack_bot_token) && entered(&s.chat_apps.slack_app_token),
        ChatAppId::Telegram => entered(&s.chat_apps.telegram_token),
    }
}

/// Call the host only after the current control context was checked. Leave the displayed app alone on failure.
fn change_settings(s: &mut State, app: ChatAppId, change: Change) {
    s.chat_apps.failures.remove(&app);
    #[cfg(test)]
    let answer = if let Some(fake) = s.chat_apps.change_for_test {
        fake(change, app)
    } else if change == Change::Remove {
        s.chat_apps.remove_for_test.map(|remove| remove(app)).or_else(|| execute_change(s, app, change))
    } else {
        execute_change(s, app, change)
    };
    #[cfg(not(test))]
    let answer = execute_change(s, app, change);
    if let Some(next) = answer {
        s.chat_apps.set_settings(app, next);
    } else {
        s.chat_apps.failures.insert(app, CHANGE_FAILED);
    }
}

fn execute_change(s: &mut State, app: ChatAppId, change: Change) -> Option<ChatAppSettings> {
    // The native host remains the authority if policy changed after the Settings snapshot was read.
    let allowed = chat_host::managed_refusal().is_none() && chat_host::settings_available();
    execute_change_with(s, app, change, allowed)
}

/// `execute_change` once the host has answered whether a change is allowed now.
fn execute_change_with(s: &mut State, app: ChatAppId, change: Change, allowed: bool) -> Option<ChatAppSettings> {
    let allowed = || allowed;
    Some(match change {
        Change::Connect => {
            let take = |value: &mut TextEdit| {
                let mut submitted = std::mem::take(value);
                std::mem::take(&mut submitted.text)
            };
            let a = &mut s.chat_apps;
            let input = match app {
                ChatAppId::Discord => TokenInput::Single(take(&mut a.discord_token)),
                ChatAppId::Slack => TokenInput::Slack(SlackTokens {
                    bot: take(&mut a.slack_bot_token),
                    app: take(&mut a.slack_app_token),
                }),
                ChatAppId::Telegram => TokenInput::Single(take(&mut a.telegram_token)),
            };
            // Electron clears the password inputs after submission even when the host refuses.
            return allowed().then(|| chat_host::set_token(app, input));
        }
        Change::Pair if allowed() => chat_host::new_link(app),
        Change::Remove if allowed() => chat_host::remove(app),
        Change::Alerts(on) if allowed() => chat_host::set_alerts(app, on),
        _ => return None,
    })
}

pub(super) fn chat_status(state: &ChatAppSettings) -> String {
    if state.bot.is_none() {
        return "Off".into();
    }
    match &state.chat {
        None => {
            if state.connected {
                "Not paired yet".into()
            } else {
                "Connecting\u{2026}".into()
            }
        }
        Some(chat) => {
            if state.connected {
                format!("On \u{00b7} {}", chat.name)
            } else {
                format!("On \u{00b7} {} \u{00b7} not connected now", chat.name)
            }
        }
    }
}

pub(super) fn section(s: &State, p: &Palette) -> El {
    let l = crate::look::controls::Look::new(p.dark);
    // ChatAppsSettings.tsx:176–190; shell.css:25722–25754. The label and note remain under a policy.
    let head = text("Chat apps").key("chat-apps-heading").role("heading").level(2)
        .font(rune::TextStyle { weight: 500.0, ..type_::BODY }).color(l.c("text-primary"));
    let note = if s.chat_apps.managed {
        "Set by your organization"
    } else {
        "Write to your teammates from Discord, Slack or Telegram, get their answers there, and answer their approval cards, while Locust is open on this computer."
    };
    // .lc-settings__lede/.lc-settings__note: 12px/1.42, at most 58ch.
    let note = text(note).key("chat-apps-lede").font(type_::LABEL.lh(12.0 * 1.42))
        .color(l.c("text-secondary")).max_w(CHAT_NOTE_CAP).wrap();
    let line = col().key("chat-apps-heading-line").w_full().min_h(24.0).gap(1.0).child(head).child(note);
    let box_ = col().key("chat-apps-section").w_full().child(line);
    if s.chat_apps.managed {
        box_
    } else {
        box_.child(chat_rows(s, p, &l).mt(l.t.px("space-3")))
    }
}

// ChatAppsSettings.tsx:185–189 and shell.css:24641.
fn chat_rows(s: &State, p: &Palette, l: &crate::look::controls::Look) -> El {
    col().key("chat-apps-list").role("list").label("Chat apps").w_full()
        .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline")).pt(1.0)
        .child(app_row(s, p, l, ChatAppId::Discord))
        .child(app_row(s, p, l, ChatAppId::Slack))
        .child(app_row(s, p, l, ChatAppId::Telegram))
}

fn btn(l: &crate::look::controls::Look, label: &str, disabled: bool) -> El {
    crate::look::controls::button(l, label, crate::look::controls::Tone::Neutral, disabled)
}

// shell.css:24642–24647: 6px vertical padding, no side inset, 4px between the head and its body.
fn app_row(s: &State, p: &Palette, l: &crate::look::controls::Look, app: ChatAppId) -> El {
    let state = s.chat_apps.settings_for(app);
    let set = state.bot.is_some();
    let open = s.chat_apps.is_open(app);
    let id = app.as_str();
    let mut head = row().key(format!("chat-app-head-{id}")).w_full().center_y().flex_wrap().gaps(l.t.px("space-3"), l.t.px("space-4"))
        .child(col().grow(1.0).min_w(0.0).gap(2.0)
            .child(text(app.display_name().to_owned()).key(format!("chat-app-name-{id}"))
                .font(l.ty.control.lh(l.ty.control.size * 1.55)).color(l.c("text-primary")))
            .child(text(chat_status(state)).key(format!("chat-app-state-{id}"))
                .font(l.ty.body.lh(l.ty.body.size * 1.55)).color(l.c("text-muted")).wrap()));
    if !set {
        head = head.child(
            btn(l, if open { "Hide" } else { "Set up" }, false)
                .key(format!("chat-app-toggle-{id}")).expanded(open)
                .on_press(move |s: &mut State| {
                    if !s.chat_apps.managed && s.chat_apps.settings_for(app).bot.is_none() {
                        s.chat_apps.toggle_open(app);
                    }
                }),
        );
    }
    let mut card = col().key(format!("chat-app-{id}")).role("listitem").w_full().gap(l.t.px("space-2"))
        .py(l.t.px("space-3")).pb(l.t.px("space-3") + 1.0).border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline"))
        .child(head);
    if let Some(msg) = &state.message {
        card = card.child(text(msg.clone()).font(type_::LABEL.lh(12.0 * 1.42)).color(l.c("text-secondary"))
            .role("status").wrap());
    }
    if let Some(failure) = s.chat_apps.failures.get(&app) {
        card = card.child(text(*failure).key(format!("chat-app-failure-{id}"))
            .font(type_::LABEL.lh(12.0 * 1.42)).color(l.c("text-secondary")).role("status").wrap());
    }
    if set || open {
        card = card.child(col().key(format!("chat-app-body-{id}")).w_full().gap(l.t.px("space-2"))
            .child(app_body(s, p, l, app, state)));
    }
    card
}

// ChatAppRow.tsx:113–117. Keep the raw code for Copy; the grouped digits are only for reading.
fn pairing_code(s: &State, l: &crate::look::controls::Look, app: ChatAppId, code: &str) -> El {
    let raw = code.to_owned();
    let label = if app == ChatAppId::Slack { "The code to send the Locust app" } else { "The code to send the bot" };
    // shell.css:24657–24658: 22px tabular mono, .12em tracking, 4×10 padding and an 8px radius.
    let digits = rune::TextStyle { size: 22.0, ..l.ty.mono }.lh(22.0 * 1.55).tracking(22.0 * 0.12).features("tnum");
    row().key(format!("chat-app-code-{}", app.as_str())).center_y().flex_wrap().gap(l.t.px("space-3"))
        .child(col().key(format!("chat-app-digits-{}", app.as_str())).px(11.0).py(5.0).radius(8.0)
            .fill(l.c("bg-field")).border(1.0, l.c("border-hairline")).label(label)
            .child(text(spaced_code(code)).key(format!("chat-app-code-text-{}", app.as_str())).font(digits).color(l.c("text-primary")).selectable(true)))
        .child(boxed(l, if s.chat_apps.copied == Some(app) { "Copied" } else { "Copy the code" })
            .key(format!("chat-app-copy-{}", app.as_str()))
            .on_press_tx(move |s: &mut State, tx| {
                crate::reply_actions::request_copy(tx, raw.clone());
                s.chat_apps.copied = Some(app);
            }))
}

// .lc-control and .lc-control--boxed, shell.css:9095–9129. Not a taller .lc-button.
fn boxed(l: &crate::look::controls::Look, label: &str) -> El {
    row().center_y().px(l.t.px("space-3") + 1.0).py(l.t.px("space-2") + 1.0).radius(l.t.px("radius-control"))
        .fill(l.c("bg-control")).border(1.0, l.c("border-control"))
        .hover(l.c("hover-surface")).hover_border(l.c("border-hover"))
        .role("button").label(label).focusable(true).focus_ring(2.0, 2.0, l.c("focus-ring"))
        .child(text(label.to_owned()).font(l.ty.control.lh(l.ty.control.size * 1.55)).color(l.c("text-secondary")))
}

/// Public account identity only; no credential or pairing code is captured by a control.
type PairTarget = (
    Option<locust_core::chat_apps::ChatAppBot>,
    Option<locust_core::chat_apps::ChatAppChat>,
);

fn target_of(state: &ChatAppSettings) -> PairTarget {
    (state.bot.clone(), state.chat.clone())
}

fn remove_button(s: &State, l: &crate::look::controls::Look, app: ChatAppId, label: &str) -> El {
    let button = btn(l, label, s.chat_apps.busy).key(format!("chat-app-remove-{}", app.as_str()));
    if s.chat_apps.busy {
        return button;
    }
    let target = target_of(s.chat_apps.settings_for(app));
    button.on_press(move |s: &mut State| {
        if !editable(s) || target.0.is_none() || target_of(s.chat_apps.settings_for(app)) != target {
            return;
        }
        change_settings(s, app, Change::Remove);
    })
}

fn connect_button(s: &State, l: &crate::look::controls::Look, app: ChatAppId) -> El {
    btn(l, "Connect", !editable(s) || !has_input(s, app))
        .key(format!("chat-app-connect-{}", app.as_str()))
        .on_press(move |s: &mut State| {
            if !editable(s) || !s.chat_apps.is_open(app) || s.chat_apps.settings_for(app).bot.is_some()
                || !has_input(s, app)
            {
                return;
            }
            change_settings(s, app, Change::Connect);
        })
}

fn pairing_action(s: &State, l: &crate::look::controls::Look, app: ChatAppId, word: &str, boxed_style: bool) -> El {
    let target = target_of(s.chat_apps.settings_for(app));
    let disabled = !editable(s);
    let control = if boxed_style {
        // ChatAppsSettings.tsx:76,134 and TelegramSettings.tsx make unpaired renewal a boxed control.
        boxed(l, word).disabled(disabled).focusable(!disabled).opacity(if disabled { 0.5 } else { 1.0 })
    } else {
        btn(l, word, disabled)
    };
    control.key(format!("chat-app-pair-{}", app.as_str())).on_press(move |s: &mut State| {
        if editable(s) && target.0.is_some() && target_of(s.chat_apps.settings_for(app)) == target {
            change_settings(s, app, Change::Pair);
        }
    })
}

fn app_body(
    s: &State,
    p: &Palette,
    l: &crate::look::controls::Look,
    app: ChatAppId,
    state: &ChatAppSettings,
) -> El {
    match (&state.bot, &state.chat) {
        (None, _) => token_steps(s, p, l, app),
        (Some(bot), None) => pairing_steps(s, p, l, app, state, bot),
        (Some(bot), Some(chat)) => paired_steps(s, p, l, app, state, bot, chat),
    }
}

fn open_url(url: &str) {
    if cfg!(test) || !url.starts_with("https://") {
        return;
    }
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("/usr/bin/open").arg(url).spawn();
    #[cfg(not(target_os = "macos"))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

fn chat_note(p: &Palette, words: impl Into<String>) -> El {
    text(words.into()).font(type_::LABEL.lh(12.0 * 1.42)).color(p.secondary).max_w(CHAT_NOTE_CAP).wrap()
}

fn token_steps(s: &State, p: &Palette, l: &crate::look::controls::Look, app: ChatAppId) -> El {
    let mut body = col().w_full().gap(8.0).items_start();
    match app {
        ChatAppId::Discord => {
            body = body
                .child(text("1. In Discord\u{2019}s Developer Portal, press New Application, name it (Locust will do), and press Create.".to_owned()).font(type_::LABEL.lh(12.0 * 1.42)).color(p.secondary).max_w(CHAT_NOTE_CAP).wrap())
                .child(boxed(l, "Open the Developer Portal").on_press(|_: &mut State| {
                    open_url(DISCORD_DEVELOPER_PORTAL);
                }))
                .child(text("2. On its Bot page, press Reset Token (Discord may ask for your password) and copy the token. Paste it here. It is kept encrypted on this computer and sent only to Discord.".to_owned()).font(type_::LABEL.lh(12.0 * 1.42)).color(p.secondary).max_w(CHAT_NOTE_CAP).wrap())
                .child(
                    row()
                        .w_full()
                        .gap(6.0)
                        .center_y()
                        .child(token_input(&s.chat_apps.discord_token, p, s.chat_apps.busy, "MTI\u{2026}", "chat-discord-token", "Your bot\u{2019}s token from Discord", |s| &mut s.chat_apps.discord_token))
                        .child(connect_button(s, l, ChatAppId::Discord)),
                );
        }
        ChatAppId::Slack => {
            let link = slack_manifest_link();
            body = body
                .child(text("1. Make the app in Slack. This opens Slack with everything filled in: pick your workspace, press Next, then Create.".to_owned()).font(type_::LABEL.lh(12.0 * 1.42)).color(p.secondary).max_w(CHAT_NOTE_CAP).wrap())
                .child(boxed(l, "Create the app in Slack").on_press(move |_: &mut State| {
                    open_url(&link);
                }))
                .child(text("2. In the app\u{2019}s settings, open Install App, install it to your workspace, and press Allow. Copy the Bot User OAuth Token and paste it here.".to_owned()).font(type_::LABEL.lh(12.0 * 1.42)).color(p.secondary).max_w(CHAT_NOTE_CAP).wrap())
                .child(token_input(&s.chat_apps.slack_bot_token, p, s.chat_apps.busy, "xoxb-\u{2026}", "chat-slack-bot-token", "The bot\u{2019}s token from Slack", |s| &mut s.chat_apps.slack_bot_token))
                .child(text("3. Then open Basic Information. Under App-Level Tokens, press Generate Token and Scopes, add the scope connections:write, and press Generate. Paste that token here. Both are kept encrypted on this computer and sent only to Slack.".to_owned()).font(type_::LABEL.lh(12.0 * 1.42)).color(p.secondary).max_w(CHAT_NOTE_CAP).wrap())
                .child(
                    row()
                        .w_full()
                        .gap(6.0)
                        .center_y()
                        .child(token_input(&s.chat_apps.slack_app_token, p, s.chat_apps.busy, "xapp-\u{2026}", "chat-slack-app-token", "The app\u{2019}s own token from Slack", |s| &mut s.chat_apps.slack_app_token))
                        .child(connect_button(s, l, ChatAppId::Slack)),
                );
        }
        ChatAppId::Telegram => {
            body = body
                .child(text("1. In Telegram, open @BotFather and send /newbot. Give your bot any name; BotFather answers with its token.".to_owned()).font(type_::LABEL.lh(12.0 * 1.42)).color(p.secondary).max_w(CHAT_NOTE_CAP).wrap())
                .child(boxed(l, "Open BotFather").on_press(|_: &mut State| {
                    open_url("https://t.me/BotFather");
                }))
                .child(text("2. Paste the token here. It is kept encrypted on this computer and sent only to Telegram.".to_owned()).font(type_::LABEL.lh(12.0 * 1.42)).color(p.secondary).max_w(CHAT_NOTE_CAP).wrap())
                .child(
                    row()
                        .w_full()
                        .gap(6.0)
                        .center_y()
                        .child(token_input(&s.chat_apps.telegram_token, p, s.chat_apps.busy, "123456789:AAH\u{2026}", "chat-telegram-token", "Your bot\u{2019}s token from BotFather", |s| &mut s.chat_apps.telegram_token))
                        .child(connect_button(s, l, ChatAppId::Telegram)),
                );
        }
    }
    body
}

fn token_input(
    edit: &TextEdit,
    p: &Palette,
    disabled: bool,
    placeholder: &str,
    key: &str,
    label: &str,
    pick: fn(&mut State) -> &mut TextEdit,
) -> El {
    // A token is never shown (Electron's type="password"): the field draws a mask, not what was pasted.
    text_input(edit, type_::BODY)
        .key(key)
        .single_line()
        .secure()
        .disabled(disabled)
        .label(label)
        .placeholder(placeholder, p.secondary)
        .grow(1.0)
        .h(32.0)
        .padding(6.0)
        .radius(6.0)
        .fill(p.bg)
        .color(p.text)
        .on_edit(pick)
}

fn pairing_steps(
    s: &State,
    p: &Palette,
    l: &crate::look::controls::Look,
    app: ChatAppId,
    state: &ChatAppSettings,
    bot: &locust_core::chat_apps::ChatAppBot,
) -> El {
    let mut body = col().w_full().gap(8.0).items_start();
    match app {
        ChatAppId::Discord => {
            let status_line = if state.connected {
                format!("Connected to {}. It reads only its direct messages.", bot.username)
            } else {
                "Connecting to Discord\u{2026}".into()
            };
            body = body
                .child(chat_note(p, status_line).role("status"))
                .child(text("3. Add the bot to a server of yours. If you have none, make one first: in Discord, the + under your servers, then Create My Own.".to_owned()).font(type_::LABEL.lh(12.0 * 1.42)).color(p.secondary).max_w(CHAT_NOTE_CAP).wrap());
            if let Some(ref invite) = bot.invite {
                let inv = invite.clone();
                body = body.child(boxed(l, "Add the bot to a server").on_press(move |_: &mut State| {
                    open_url(&inv);
                }));
            }
            body = body.child(text("4. In that server, click the bot in the members list and send it this code in a message. It pairs your account, once, within ten minutes.".to_owned()).font(type_::LABEL.lh(12.0 * 1.42)).color(p.secondary).max_w(CHAT_NOTE_CAP).wrap());
            if let Some(ref code) = state.code {
                body = body.child(pairing_code(s, l, ChatAppId::Discord, &code.code));
            } else {
                body = body.child(pairing_action(s, l, ChatAppId::Discord, "Make a pairing code", true));
            }
            let mut btns = row().flex_wrap().gap(8.0);
            if let Some(ref open) = bot.open {
                let u = open.clone();
                btns = btns.child(boxed(l, "Open the bot in Discord").on_press(move |_: &mut State| {
                    open_url(&u);
                }));
            }
            btns = btns.child(remove_button(s, l, ChatAppId::Discord, "Remove the bot"));
            body = body.child(btns);
        }
        ChatAppId::Slack => {
            let where_team = bot.team.as_deref().unwrap_or("your workspace");
            let status_line = if state.connected {
                format!("Connected to the Locust app in {where_team}.")
            } else {
                "Connecting to Slack\u{2026}".into()
            };
            body = body
                .child(chat_note(p, status_line).role("status"))
                .child(text("4. In Slack, open Locust under Apps in the sidebar, or search for it, and send it this code. It pairs your account, once, within ten minutes.".to_owned()).font(type_::LABEL.lh(12.0 * 1.42)).color(p.secondary).max_w(CHAT_NOTE_CAP).wrap());
            if let Some(ref code) = state.code {
                body = body.child(pairing_code(s, l, ChatAppId::Slack, &code.code));
            } else {
                body = body.child(pairing_action(s, l, ChatAppId::Slack, "Make a pairing code", true));
            }
            let mut btns = row().flex_wrap().gap(8.0);
            if let Some(ref open) = bot.open {
                let u = open.clone();
                btns = btns.child(boxed(l, "Open Locust in Slack").on_press(move |_: &mut State| {
                    open_url(&u);
                }));
            }
            btns = btns.child(remove_button(s, l, ChatAppId::Slack, "Remove the app"));
            body = body.child(btns);
        }
        ChatAppId::Telegram => {
            let status_line = if state.connected {
                format!("Reading @{}\u{2019}s messages.", bot.username)
            } else {
                "Connecting to Telegram\u{2026}".into()
            };
            body = body.child(chat_note(p, status_line).role("status"));
            if let Some(ref link) = state.link {
                let u1 = link.url.clone();
                let u2 = link.url.clone();
                let copied = s.chat_apps.copied == Some(ChatAppId::Telegram);
                if let Some(code) = crate::phone_section::qr_with_label(&link.url, TELEGRAM_QR_PAIR) {
                    body = body.child(code);
                }
                body = body
                    .child(text("3. Scan the code with your phone, or open the link here, and press Start. It pairs one chat, once, within ten minutes.".to_owned()).font(type_::LABEL.lh(12.0 * 1.42)).color(p.secondary).max_w(CHAT_NOTE_CAP).wrap())
                    .child(
                        row()
                            .gap(8.0)
                            .child(boxed(l, "Open in Telegram").on_press(move |_: &mut State| {
                                open_url(&u1);
                            }))
                            .child(boxed(l, if copied { "Copied" } else { "Copy the link" }).on_press_tx(move |s: &mut State, tx| {
                                crate::reply_actions::request_copy(tx, u2.clone());
                                s.chat_apps.copied = Some(ChatAppId::Telegram);
                            })),
                    );
            } else {
                body = body.child(pairing_action(s, l, ChatAppId::Telegram, "Make a pairing link", true));
            }
            body = body.child(remove_button(s, l, ChatAppId::Telegram, "Remove the bot"));
        }
    }
    body
}

fn paired_steps(
    s: &State,
    p: &Palette,
    l: &crate::look::controls::Look,
    app: ChatAppId,
    state: &ChatAppSettings,
    bot: &locust_core::chat_apps::ChatAppBot,
    chat: &locust_core::chat_apps::ChatAppChat,
) -> El {
    let who = match &chat.username {
        Some(u) => format!("{} (@{u})", chat.name),
        None => chat.name.clone(),
    };
    let paired_label = match app {
        ChatAppId::Discord => format!("Paired with {}", bot.username),
        ChatAppId::Slack => format!("Paired in {}", bot.team.as_deref().unwrap_or("your workspace")),
        ChatAppId::Telegram => format!("Paired with @{}", bot.username),
    };
    let paired_state = if state.connected {
        paired_label
    } else {
        format!("{paired_label} \u{00b7} not connected now")
    };
    let another_label = if app == ChatAppId::Telegram { "Pair another chat" } else { "Pair another account" };

    // ChatAppsSettings.tsx:22–34; shell.css:24629–24633,24649. A zero-margin list with its own rules.
    let devices = col().w_full().role("list").label(if app == ChatAppId::Telegram { "Your Telegram chat" } else { "The paired account" })
        .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline")).pt(1.0)
        .child(row().key(format!("chat-app-paired-{}", app.as_str())).role("listitem").w_full().center_y().flex_wrap()
            .gap(l.t.px("space-4")).py(l.t.px("space-3")).pb(l.t.px("space-3") + 1.0).border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline"))
            .child(col().grow(1.0).min_w(0.0).gap(2.0)
                .child(text(who).font(l.ty.control.lh(l.ty.control.size * 1.55)).color(l.c("text-primary")).wrap())
                .child(text(paired_state).font(l.ty.body.lh(l.ty.body.size * 1.55)).color(l.c("text-muted")).wrap()))
            .child(pairing_action(s, l, app, another_label, false))
            .child(remove_button(s, l, app, "Remove")));
    let mut body = col().w_full().gap(l.t.px("space-2")).child(devices);

    if let Some(ref code) = state.code {
        let target = if app == ChatAppId::Slack { "the Locust app" } else { "the bot" };
        body = body.child(col().w_full().gap(8.0)
            .child(text(format!("Send this code to {target} from the account that should take {}’s place, within ten minutes.", chat.name))
                .font(type_::LABEL.lh(12.0 * 1.42)).color(p.secondary).max_w(CHAT_NOTE_CAP).wrap())
            .child(pairing_code(s, l, app, &code.code)));
    } else if let Some(ref link) = state.link {
        let u = link.url.clone();
        if let Some(code) = crate::phone_section::qr_with_label(&link.url, TELEGRAM_QR_PAIR_AGAIN) {
            body = body.child(code);
        }
        body = body
            .child(
                text(format!("The chat that presses Start with this link takes the place of {}\u{2019}s, within ten minutes.", chat.name))
                    .font(type_::LABEL)
                    .color(p.secondary)
                    .wrap(),
            )
            .child(boxed(l, "Open in Telegram").on_press(move |_: &mut State| {
                open_url(&u);
            }));
    }

    let note = match app {
        ChatAppId::Discord => "In your messages with the bot, type / to pick a teammate, or write a name and a colon: \u{201c}Ada: check the build\u{201d}. Discord\u{2019}s servers can read what you and your teammates write there. Locust takes out anything shaped like a key before it sends, but keep secrets out of it. Approval cards there offer Allow once and Deny; Always stays here.".to_owned(),
        ChatAppId::Slack => "In Slack, write to the Locust app with a teammate\u{2019}s name and a colon: \u{201c}Ada: check the build\u{201d}. Reply in an answer\u{2019}s thread to carry on that conversation. Slack\u{2019}s servers can read what you and your teammates write there. Locust takes out anything shaped like a key before it sends, but keep secrets out of it. Approval cards there offer Allow once and Deny; Always stays here.".to_owned(),
        ChatAppId::Telegram => format!("In Telegram, write /name and a message to @{}. Telegram\u{2019}s servers can read what you and your teammates write there: a bot\u{2019}s chat is not end-to-end encrypted. Locust takes out anything shaped like a key before it sends, but keep secrets out of it. Approval cards there offer Allow once and Deny; Always stays here.", bot.username),
    };
    body = body.child(chat_note(p, note));

    let alerts_on = state.alerts == Some(true);
    let label = format!("Tell me in {} when something needs me", app.display_name());
    let mut switch = crate::look::controls::switch(l, alerts_on, &label, s.chat_apps.busy);
    if !s.chat_apps.busy {
        let target = target_of(state);
        switch = switch.on_press(move |s: &mut State| {
            let current = s.chat_apps.settings_for(app);
            if !editable(s) || target_of(current) != target || (current.alerts == Some(true)) != alerts_on {
                return;
            }
            change_settings(s, app, Change::Alerts(!alerts_on));
        });
    }
    body = body.child(
        row().w_full().center_y().gap(24.0).mt(l.t.px("space-2")).pt(l.t.px("space-3") + 1.0)
            .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline"))
            .child(col().grow(1.0).min_w(0.0).gap(1.0)
                .child(text("Tell me here when something needs me").role("heading").level(3)
                    .font(rune::TextStyle { weight: 500.0, ..type_::BODY }).color(p.text))
                .child(chat_note(p, format!("While you are away from this window, the cards that wait on you come here with Allow once and Deny, and so do Scout’s urgent finds and a teammate that hits its limit, by your phone’s rules: merged, a few a day, held in quiet hours. {}’s servers can read who is asking, what the card asks to do and the first line of its file or command, with anything shaped like a key taken out.", app.display_name()))))
            .child(switch),
    );
    body
}

pub(super) fn scene(s: &mut State) {
    s.demo = true;
    s.appearance = Some(true);
    s.settings_panel.open = true;
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::App);
    s.chat_apps.discord = ChatAppSettings {
        connected: true,
        bot: Some(locust_core::chat_apps::ChatAppBot {
            username: "Locust#4242".into(),
            name: "Locust".into(),
            invite: Some("https://discord.com/oauth2/authorize?client_id=1".into()),
            team: None,
            open: Some("https://discord.com/users/1".into()),
        }),
        code: Some(locust_core::chat_apps::ChatAppCode {
            code: "47291836".into(),
            until: "2026-11-18T04:00:00Z".into(),
        }),
        ..Default::default()
    };
    s.chat_apps.slack = ChatAppSettings {
        connected: true,
        bot: Some(locust_core::chat_apps::ChatAppBot {
            username: "locust".into(),
            name: "locust".into(),
            invite: None,
            team: Some("Tides".into()),
            open: None,
        }),
        chat: Some(locust_core::chat_apps::ChatAppChat {
            name: "Sam".into(),
            username: Some("sam_here".into()),
            paired_at: "2026-11-17T00:00:00Z".into(),
        }),
        alerts: Some(true),
        ..Default::default()
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use locust_core::chat_apps::{ChatAppBot, ChatAppChat, ChatAppCode, ChatAppLink};

    #[test]
    fn chat_status_matches_electron_words() {
        assert_eq!(chat_status(&ChatAppSettings::default()), "Off");
        let bot = ChatAppBot { username: "Locust#4242".into(), name: "Locust".into(), invite: None, team: None, open: None };
        assert_eq!(
            chat_status(&ChatAppSettings { bot: Some(bot.clone()), connected: false, ..Default::default() }),
            "Connecting\u{2026}"
        );
        assert_eq!(
            chat_status(&ChatAppSettings { bot: Some(bot.clone()), connected: true, ..Default::default() }),
            "Not paired yet"
        );
        let chat = ChatAppChat { name: "Sam".into(), username: Some("sam_here".into()), paired_at: "2026-11-17T00:00:00Z".into() };
        assert_eq!(
            chat_status(&ChatAppSettings { bot: Some(bot.clone()), chat: Some(chat.clone()), connected: true, ..Default::default() }),
            "On \u{00b7} Sam"
        );
        assert_eq!(
            chat_status(&ChatAppSettings { bot: Some(bot), chat: Some(chat), connected: false, ..Default::default() }),
            "On \u{00b7} Sam \u{00b7} not connected now"
        );
    }

    #[test]
    fn builds_section_in_discord_slack_telegram_order_and_all_states() {
        let mut s = State::default();
        s.chat_apps.discord = ChatAppSettings {
            connected: true,
            bot: Some(ChatAppBot { username: "Locust#4242".into(), name: "Locust".into(), invite: Some("https://discord.com".into()), team: None, open: None }),
            code: Some(ChatAppCode { code: "47291836".into(), until: "2026-11-17T01:00:00Z".into() }),
            ..Default::default()
        };
        s.chat_apps.slack = ChatAppSettings {
            connected: true,
            bot: Some(ChatAppBot { username: "locust".into(), name: "locust".into(), invite: None, team: Some("Tides".into()), open: None }),
            chat: Some(ChatAppChat { name: "Sam".into(), username: Some("sam".into()), paired_at: "2026-11-17T00:00:00Z".into() }),
            alerts: Some(true),
            ..Default::default()
        };
        s.chat_apps.telegram = ChatAppSettings {
            connected: true,
            bot: Some(ChatAppBot { username: "tides_bot".into(), name: "Tides".into(), invite: None, team: None, open: None }),
            link: Some(ChatAppLink { url: "https://t.me/tides_bot?start=abc".into(), until: "2026-11-17T01:00:00Z".into() }),
            ..Default::default()
        };
        let p = Palette::new(true);
        let _el = section(&s, &p);
    }
}

#[cfg(test)]
#[path = "chat_apps_steps_tests.rs"]
mod steps_tests;

#[cfg(test)]
#[path = "chat_apps_qr_tests.rs"]
mod qr_tests;

#[cfg(test)]
#[path = "chat_app_row_port_tests.rs"]
mod chat_app_row_port_tests;

#[cfg(test)]
#[path = "chat_apps_section_port_tests.rs"]
mod chat_apps_section_port_tests;

#[cfg(test)]
#[path = "chat_apps_checked_tests.rs"]
mod checked_tests;
