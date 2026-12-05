//! Electron's ChatAppsSettings.tsx:54–68,119–136 and TelegramSettings.tsx:34–63.
use super::*;
use super::chat_app_row_port_tests::{element, window};

fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).expect(key);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

#[test]
fn enter_in_each_private_token_field_connects_the_correct_app() {
    for (app, key) in [
        (ChatAppId::Discord, "chat-discord-token"),
        (ChatAppId::Slack, "chat-slack-bot-token"),
        (ChatAppId::Slack, "chat-slack-app-token"),
        (ChatAppId::Telegram, "chat-telegram-token"),
    ] {
        let mut rt = window(|s| {
            s.chat_apps.toggle_open(app);
            s.chat_apps.has_input_for_test = true;
            s.chat_apps.change_for_test = Some(|change, app| {
                assert_eq!(change, Change::Connect);
                Some(ChatAppSettings { message: Some(app.as_str().into()), ..Default::default() })
            });
        });
        assert!(element(&rt, key).text.is_none(), "the private input exposes no value");
        assert_eq!(element(&rt, key).rect[3], 34.0, "shell.css .lc-input");
        press(&mut rt, key);
        rt.key(rune::Key::Enter.into());
        rt.frame(0.0);
        assert_eq!(rt.state.chat_apps.settings_for(app).message.as_deref(), Some(app.as_str()));
    }
}

const URL: &str = "https://t.me/example_pair";

fn link() -> locust_core::chat_apps::ChatAppLink {
    locust_core::chat_apps::ChatAppLink { url: URL.into(), until: "2099-01-01T00:00:00Z".into() }
}

fn telegram(s: &mut State) {
    s.chat_apps.telegram = ChatAppSettings {
        bot: Some(locust_core::chat_apps::ChatAppBot {
            username: "example".into(), name: "Example".into(),
            team: None, invite: None, open: None,
        }),
        link: Some(link()),
        ..Default::default()
    };
}

#[test]
fn telegram_places_a_176_point_code_before_its_instructions_with_the_css_gap() {
    let rt = window(telegram);
    let code = element(&rt, "phone-code");
    let text = element(&rt, "chat-telegram-pair-side");
    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    let property = super::chat_app_row_port_tests::declaration;
    let points = super::chat_app_row_port_tests::points;
    let width = points(property(css, ".lc-phone__qr", "width"));
    let height = points(property(css, ".lc-phone__qr", "height"));
    let gap = points(property(css, ".lc-phone", "gap"));
    assert_eq!([code.rect[2], code.rect[3]], [width, height]);
    assert_eq!([text.rect[0] - code.rect[0], text.rect[1] - code.rect[1]], [width + gap, 0.0]);
}

#[test]
fn an_old_telegram_open_never_opens_the_replaced_link() {
    let mut rt = window(telegram);
    let old = rt.elements().into_iter()
        .find(|e| e.label.as_deref() == Some("Open in Telegram") && !e.exiting)
        .expect("Open in Telegram").rect;
    let (x, y) = (old[0] + old[2] / 2.0, old[1] + old[3] / 2.0);
    rt.pointer_down(x, y);
    assert!(rt.pressing(), "the actual Open control must take the press");
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert_eq!(rt.state.chat_apps.opened_for_test, [URL]);
    rt.update(|s, _| s.chat_apps.telegram.link.as_mut().unwrap().until = "2099-01-02T00:00:00Z".into());
    rt.pointer_down(x, y);
    assert!(rt.pressing(), "the old button must still take the press");
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert_eq!(rt.state.chat_apps.opened_for_test, [URL], "the old button did not open again");
}

#[test]
fn only_a_successful_copy_of_the_current_telegram_link_says_copied() {
    for (fail, stale) in [(false, false), (true, false), (false, true)] {
        let mut rt = window(telegram);
        let clipboard = rune::clipboard::memory();
        if fail { clipboard.set_text(URL); } // Already looked right despite this write being refused.
        clipboard.fail_writes(fail.then_some("refused"));
        rt.use_clipboard(&clipboard);
        if stale {
            rt.update(|s, _| s.chat_apps.telegram.link = None);
        }
        press(&mut rt, "chat-app-copy-telegram");
        rt.frame(0.0);
        rt.frame(0.0);
        let success = !fail && !stale;
        assert_eq!(clipboard.text().as_deref().map(String::as_str), (success || fail).then_some(URL));
        if !stale {
            let button = element(&rt, "chat-app-copy-telegram");
            assert_eq!(button.label.as_deref(), Some(if success { "Copied" } else { "Copy the link" }));
        }
    }
}

#[test]
fn a_click_from_an_unmounted_chat_apps_section_does_not_remove_the_bot() {
    let mut rt = window(|s| {
        telegram(s);
        s.chat_apps.change_for_test = Some(|_, _| panic!("a departed page cannot change a provider"));
    });
    rt.update(|s, _| s.chat_apps.clear_copied());
    press(&mut rt, "chat-app-remove-telegram");
    rt.frame(0.0);
    assert!(rt.state.chat_apps.telegram.bot.is_some());
}

#[test]
fn an_alert_press_checks_the_live_chat_and_uses_the_current_provider() {
    for stale in [false, true] {
        let mut rt = window(|s| {
            telegram(s);
            s.chat_apps.telegram.link = None;
            s.chat_apps.telegram.chat = Some(locust_core::chat_apps::ChatAppChat {
                name: "First chat".into(), username: None, paired_at: "2026-01-01T00:00:00Z".into(),
            });
            s.chat_apps.change_for_test = Some(|change, app| {
                assert_eq!((change, app), (Change::Alerts(true), ChatAppId::Telegram));
                Some(ChatAppSettings { alerts: Some(true), ..Default::default() })
            });
        });
        if stale {
            rt.update(|s, _| s.chat_apps.telegram.chat.as_mut().unwrap().name = "Replacement chat".into());
        }
        press(&mut rt, "chat-app-alerts-telegram");
        rt.frame(0.0);
        assert_eq!(rt.state.chat_apps.telegram.alerts, (!stale).then_some(true));
    }
}
