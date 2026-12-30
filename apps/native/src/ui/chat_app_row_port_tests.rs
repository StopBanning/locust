//! ChatAppRow.tsx and shell.css:24641–24658, using the real named sections in the window.
use super::*;

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

pub(super) fn declaration(css: &'static str, selector: &str, property: &str) -> &'static str {
    let rule = css.split_once(&format!("\n{selector} {{")).expect(selector).1.split('}').next().unwrap();
    rule.split(';').find_map(|piece| piece.trim().strip_prefix(&format!("{property}:")).map(str::trim)).expect(property)
}

pub(super) fn points(value: &str) -> f32 {
    let value = if let Some(token) = value.strip_prefix("var(").and_then(|v| v.strip_suffix(')')) {
        TOKENS.split_once(&format!("{token}:")).expect(token).1.split(';').next().unwrap().trim()
    } else { value };
    value.trim_end_matches("px").parse().expect(value)
}

fn fixture(s: &State, _: &mut Cx<State>) -> El {
    crate::settings_panel::view(s, &Palette::new(true))
}

pub(super) fn window(seed: impl FnOnce(&mut State)) -> rune::Runtime<State> {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::App);
    s.settings_panel.search.text = "Chat apps".into();
    seed(&mut s);
    let mut rt = rune::Runtime::new(s, fixture, (1215.0, 1900.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).expect(key);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

fn bot() -> locust_core::chat_apps::ChatAppBot {
    locust_core::chat_apps::ChatAppBot { username: "Locust#4242".into(), name: "Locust".into(),
        invite: None, team: None, open: None }
}

pub(super) fn element(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("{key} missing"))
}

fn font_size(rt: &rune::Runtime<State>, key: &str) -> f32 {
    let tree: Vec<serde_json::Value> = serde_json::from_str(&rt.a11y_json()).unwrap();
    let real = element(rt, key);
    tree.iter().find(|n| n["p"] == real.path).unwrap_or_else(|| panic!("no drawn text for {key}"))["s"]
        .as_f64().expect("used font size") as f32
}

#[test]
fn chat_apps_use_the_electron_row_inset_type_colour_and_order() {
    let rt = window(|_| {});
    let list = element(&rt, "chat-apps-list");
    let rows = ["discord", "slack", "telegram"].map(|app| element(&rt, &format!("chat-app-{app}")));
    assert!(rows.windows(2).all(|pair| pair[0].rect[1] < pair[1].rect[1]));
    let padding = points(declaration(CSS, ".lc-chatapp", "padding-block"));
    let head = element(&rt, "chat-app-head-discord");
    let ink = |rule| declaration(CSS, rule, "color").strip_prefix("var(--lc-").unwrap().trim_end_matches(')');
    let l = crate::look::controls::Look::new(true);
    assert_eq!(head.rect[0], rows[0].rect[0], "no side padding");
    assert_eq!(head.rect[1] - rows[0].rect[1], padding);
    assert_eq!(head.rect[0], list.rect[0]);
    assert_eq!(font_size(&rt, "chat-app-name-discord"), points(declaration(CSS, ".lc-chatapp__name", "font-size")));
    assert_eq!(font_size(&rt, "chat-app-state-discord"), points(declaration(CSS, ".lc-chatapp__state", "font-size")));
    assert_eq!(element(&rt, "chat-app-name-discord").text_color, Some(l.c(ink(".lc-chatapp__name"))));
    assert_eq!(element(&rt, "chat-app-state-discord").text_color, Some(l.c(ink(".lc-chatapp__state"))));
}

#[test]
fn set_up_expands_only_its_row_and_the_pairing_code_draws_in_an_electron_box() {
    let mut rt = window(|s| s.chat_apps.slack = ChatAppSettings { connected: true, bot: Some(bot()),
        code: Some(locust_core::chat_apps::ChatAppCode { code: "12345678".into(), until: "2099-01-01T00:00:00Z".into() }),
        ..Default::default() });
    let key = "chat-app-toggle-discord";
    assert_eq!(element(&rt, key).expanded, Some(false));
    press(&mut rt, key);
    assert_eq!(element(&rt, key).expanded, Some(true));
    assert!(rt.find("chat-discord-token").is_some());
    assert!(rt.find("chat-app-toggle-slack").is_none());
    assert!(rt.find("chat-telegram-token").is_none());

    let digits = element(&rt, "chat-app-digits-slack");
    assert_eq!(digits.radius, points(declaration(CSS, ".lc-chatapp__digits", "border-radius")));
    assert_eq!(digits.border_width, 1.0);
    assert_eq!(digits.fill, crate::look::tokens(true).color("bg-field"));
    let code = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("1234 5678")).expect("grouped digits");
    assert_eq!(font_size(&rt, "chat-app-code-text-slack"), points(declaration(CSS, ".lc-chatapp__digits", "font-size")));
    assert_eq!(code.rect[0] - digits.rect[0], 11.0); // 10px CSS padding inside a 1px border.
}

#[test]
fn removing_any_chat_app_is_disabled_while_busy_and_only_removes_that_app() {
    for app in [ChatAppId::Discord, ChatAppId::Slack, ChatAppId::Telegram] {
        for paired in [false, true] {
            let mut rt = window(|s| {
                s.chat_apps.busy = true;
                s.chat_apps.remove_for_test = Some(|removed| ChatAppSettings {
                    message: Some(format!("Removed {}", removed.as_str())), ..Default::default()
                });
                for one in [ChatAppId::Discord, ChatAppId::Slack, ChatAppId::Telegram] {
                    s.chat_apps.set_settings(one, ChatAppSettings { connected: true, bot: Some(bot()),
                        chat: paired.then(|| locust_core::chat_apps::ChatAppChat { name: "Sam".into(),
                            username: Some("sam".into()), paired_at: "2026-11-18T00:00:00Z".into() }),
                        ..Default::default() });
                }
            });
            let key = format!("chat-app-remove-{}", app.as_str());
            press(&mut rt, &key);
            assert!(rt.state.chat_apps.settings_for(app).bot.is_some(), "busy never removes");
            rt.update(|s, _| s.chat_apps.busy = false);
            rt.frame(0.0);
            press(&mut rt, &key);
            assert_eq!(rt.state.chat_apps.settings_for(app).message, Some(format!("Removed {}", app.as_str())));
            for other in [ChatAppId::Discord, ChatAppId::Slack, ChatAppId::Telegram] {
                assert_eq!(rt.state.chat_apps.settings_for(other).bot.is_some(), app != other);
            }
        }
    }
}

// ChatAppsSettings.tsx:176–190 hides the apps when the organization sets them. A Remove press that lands after the
// policy arrives, before the next frame, must still not remove the bot.
#[test]
fn a_remove_press_after_the_organization_takes_over_removes_nothing() {
    let mut rt = window(|s| {
        s.chat_apps.remove_for_test = Some(|removed| ChatAppSettings {
            message: Some(format!("Removed {}", removed.as_str())), ..Default::default()
        });
        s.chat_apps.set_settings(ChatAppId::Discord, ChatAppSettings { connected: true, bot: Some(bot()), ..Default::default() });
    });
    let (x, y) = rt.find("chat-app-remove-discord").expect("the remove button");
    rt.update(|s, _| s.chat_apps.managed = true);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert!(rt.state.chat_apps.settings_for(ChatAppId::Discord).bot.is_some(), "a managed setting is never removed");
    assert_eq!(rt.state.chat_apps.settings_for(ChatAppId::Discord).message, None);
}

/// "Paste a new one", said the row, and there was no box to paste it in: only Remove, and starting over.
#[test]
fn a_refused_token_gets_a_box_for_a_new_one_and_the_pairing_stays() {
    let mut rt = window(|s| {
        s.chat_apps.set_settings(ChatAppId::Telegram, ChatAppSettings { connected: false, bot: Some(bot()),
            chat: Some(locust_core::chat_apps::ChatAppChat { name: "Sam".into(), username: None, paired_at: "2026-11-18T00:00:00Z".into() }),
            message: Some("Telegram no longer takes this bot\u{2019}s token. Paste a new one from @BotFather.".into()), ..Default::default() });
        s.chat_apps.set_settings(ChatAppId::Discord, ChatAppSettings { connected: false, bot: Some(bot()),
            message: Some("Discord could not be reached. Locust keeps trying.".into()), ..Default::default() });
        s.chat_apps.set_settings(ChatAppId::Slack, ChatAppSettings { connected: false, bot: Some(bot()),
            message: Some(locust_core::chat_slack::TOKEN_REFUSED.into()), ..Default::default() });
    });
    assert!(rt.find("chat-app-new-token-slack").is_some(), "Slack's tokens are renewed the same way");
    assert!(rt.find("chat-app-new-token-discord").is_none(), "nothing wrong with its token");
    assert!(rt.find("chat-telegram-token").is_none());
    press(&mut rt, "chat-app-new-token-telegram");
    assert!(rt.find("chat-telegram-token").is_some());
    assert!(rt.find("chat-app-remove-telegram").is_some(), "still set up");
    for _ in 0..20 { rt.frame(0.05); }
    let link = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Open BotFather") && !e.exiting).expect("the way to the bot").rect;
    let at = (link[0] + link[2] / 2.0, link[1] + link[3] / 2.0);
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    rt.frame(0.0);
    assert_eq!(rt.state.chat_apps.opened_for_test, ["https://t.me/BotFather"], "its first step works here too");
    rt.update(|s, _| s.chat_apps.telegram_token.replace_text("123456789:AAHnew"));
    rt.frame(0.0);
    assert!(rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains("send /token"))), "a new token for this bot, not a new bot");
    // One that was mistyped can be typed again.
    rt.update(|s, _| s.chat_apps.change_for_test = Some(|_, _| Some(ChatAppSettings { connected: false, bot: Some(bot()),
        message: Some("That is not a bot token.".into()), ..Default::default() })));
    press(&mut rt, "chat-app-connect-telegram");
    for _ in 0..20 { rt.frame(0.05); }
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("chat-telegram-token") && !e.exiting), "the box is still there");
    rt.update(|s, _| s.chat_apps.telegram_token.replace_text("123456789:AAHnew"));
    rt.frame(0.0);
    rt.update(|s, _| s.chat_apps.change_for_test = Some(|change, _| {
        assert!(change == Change::Connect);
        Some(ChatAppSettings { connected: true, bot: Some(bot()), ..Default::default() })
    }));
    press(&mut rt, "chat-app-connect-telegram");
    assert!(rt.state.chat_apps.telegram.connected, "the new token was taken: {:?}", rt.state.chat_apps.telegram);
    assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("chat-telegram-token") && !e.exiting), "the box is gone");
    // What was typed for one bot is not sent for another that took its place.
    rt.update(|s, _| {
        let refused = |name: &str| ChatAppSettings { bot: Some(locust_core::chat_apps::ChatAppBot { username: name.into(), ..bot() }),
            message: Some(locust_core::chat_slack::TOKEN_REFUSED.into()), ..Default::default() };
        s.chat_apps.set_settings(ChatAppId::Slack, refused("one"));
        s.chat_apps.toggle_open(ChatAppId::Slack);
        s.chat_apps.slack_bot_token.replace_text("xoxb-1");
        s.chat_apps.set_settings(ChatAppId::Slack, refused("two"));
    });
    assert!(!rt.state.chat_apps.is_open(ChatAppId::Slack) && rt.state.chat_apps.slack_bot_token.text.is_empty());
}
