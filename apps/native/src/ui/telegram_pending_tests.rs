use super::*;
use super::chat_app_row_port_tests::{element, window};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

const WAIT: Duration = Duration::from_secs(5);

fn paired() -> ChatAppSettings {
    ChatAppSettings {
        bot: Some(locust_core::chat_apps::ChatAppBot {
            username: "example_bot".into(), name: "Example".into(),
            invite: None, team: None, open: None,
        }),
        chat: Some(locust_core::chat_apps::ChatAppChat {
            name: "Example chat".into(), username: None, paired_at: "2026-12-01T00:00:00Z".into(),
        }),
        connected: true,
        alerts: Some(false),
        ..Default::default()
    }
}

fn click(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

struct Held {
    started: mpsc::Receiver<(Change, std::thread::ThreadId)>,
    release: mpsc::Sender<Option<ChatAppSettings>>,
    landed: mpsc::Receiver<()>,
}

fn held(change: Change) -> (rune::Runtime<State>, Held) {
    held_for(ChatAppId::Telegram, change)
}

fn held_for(app: ChatAppId, change: Change) -> (rune::Runtime<State>, Held) {
    let (started_send, started) = mpsc::channel();
    let (release, release_rx) = mpsc::channel();
    let (landed_send, landed) = mpsc::channel();
    let release_rx = Mutex::new(release_rx);
    let rt = window(|s| {
        let a = &mut s.chat_apps;
        a.discord = paired();
        a.slack = paired();
        match change {
            Change::Connect => {
                match app {
                    ChatAppId::Discord => { a.discord = ChatAppSettings::default(); a.discord_open = true; }
                    ChatAppId::Slack => { a.slack = ChatAppSettings::default(); a.slack_open = true; }
                    ChatAppId::Telegram => a.telegram_open = true,
                }
                // A credential-free fake dispatches. Do not create or record a secret.
                a.has_input_for_test = true;
            }
            _ => a.telegram = paired(),
        }
        // The read that follows a lost answer finds nothing new here.
        a.read_for_test = Some(Arc::new(|_| None));
        a.work_for_test = Some((app, Arc::new(move |request| {
            started_send.send((request, std::thread::current().id())).unwrap();
            release_rx.lock().unwrap().recv_timeout(WAIT).unwrap_or(None)
        })));
        a.change_for_test = Some(|what, app| {
            assert_eq!(what, Change::Remove);
            Some(ChatAppSettings { message: Some(format!("Removed {}", app.as_str())), ..Default::default() })
        });
        s.settings_panel.agents_job.set_waker(Arc::new(move || {
            let _ = landed_send.send(());
        }));
    });
    (rt, Held { started, release, landed })
}

fn observe(held: &Held, requested: Change) {
    let (what, worker) = held.started.recv_timeout(WAIT).expect("the mounted Telegram action dispatched");
    assert_eq!(what, requested);
    assert_ne!(worker, std::thread::current().id(), "the host change is off the frame");
}

fn finish(rt: &mut rune::Runtime<State>, held: Held, answer: Option<ChatAppSettings>) {
    held.release.send(answer).unwrap();
    held.landed.recv_timeout(WAIT).expect("the async answer woke the window");
    rt.update(|s, tx| assert!(poll(s, tx), "the actual chat-app poll takes the completed Telegram result"));
    rt.frame(0.0);
    assert!(rt.state.chat_apps.changing.is_empty(), "the control is no longer pending");
}

fn focusable(rt: &rune::Runtime<State>, key: &str) -> bool {
    element(rt, key).focusable
}

// case: TelegramSettings.tsx:39–41 and ChatAppRow.tsx:20–27 — Telegram only disables its host controls during Connect.
#[test]
fn a_pending_telegram_connect_disables_only_its_row_until_the_poll_lands() {
    let (mut rt, held) = held(Change::Connect);
    assert!(focusable(&rt, "chat-telegram-token") && focusable(&rt, "chat-app-connect-telegram"));
    click(&mut rt, "chat-app-connect-telegram");
    observe(&held, Change::Connect);
    assert!(!focusable(&rt, "chat-telegram-token") && !focusable(&rt, "chat-app-connect-telegram"), "the token and Connect are held");
    assert!(focusable(&rt, "chat-app-remove-discord") && focusable(&rt, "chat-app-remove-slack"));
    click(&mut rt, "chat-app-remove-discord");
    assert_eq!(rt.state.chat_apps.discord.message.as_deref(), Some("Removed discord"));
    assert!(rt.state.chat_apps.telegram.bot.is_none(), "Telegram still waits on its own answer");
    finish(&mut rt, held, Some(paired()));
    assert_eq!(rt.state.chat_apps.telegram, paired());
    assert_eq!(element(&rt, "chat-app-state-telegram").text.as_deref(), Some("On · Example chat"));
}

// case: TelegramSettings.tsx:75–76,89 — a pairing request disables Pair another chat, Remove and alerts for Telegram.
#[test]
fn pairing_another_telegram_chat_holds_pair_remove_and_alerts_not_the_other_apps() {
    let (mut rt, held) = held(Change::Pair);
    click(&mut rt, "chat-app-pair-telegram");
    observe(&held, Change::Pair);
    for key in ["chat-app-pair-telegram", "chat-app-remove-telegram", "chat-app-alerts-telegram"] {
        assert!(!focusable(&rt, key), "{key} should wait for the Telegram request");
    }
    assert!(focusable(&rt, "chat-app-remove-slack"));
    let mut linked = paired();
    linked.link = Some(locust_core::chat_apps::ChatAppLink {
        url: "https://t.me/example_bot?start=example".into(), until: "2099-01-01T00:00:00Z".into(),
    });
    finish(&mut rt, held, Some(linked.clone()));
    assert_eq!(rt.state.chat_apps.telegram, linked);
    assert!(focusable(&rt, "chat-app-remove-telegram"));
}

#[test]
fn a_discord_or_slack_change_is_off_the_window_and_holds_only_its_own_row() {
    for (app, other) in [(ChatAppId::Discord, "slack"), (ChatAppId::Slack, "discord")] {
        let (mut rt, held) = held_for(app, Change::Remove);
        let key = format!("chat-app-remove-{}", app.as_str());
        click(&mut rt, &key);
        observe(&held, Change::Remove);
        assert!(!focusable(&rt, &key));
        assert!(focusable(&rt, &format!("chat-app-remove-{other}")) && focusable(&rt, "chat-app-remove-telegram"));
        assert_eq!(rt.state.chat_apps.settings_for(app), &paired(), "waiting is not a success receipt");
        finish(&mut rt, held, Some(ChatAppSettings::default()));
        assert_eq!(rt.state.chat_apps.settings_for(app), &ChatAppSettings::default());
        assert_eq!(rt.state.chat_apps.telegram, paired());
    }
}

// case: TelegramSettings.tsx:76 and ChatAppRow.tsx:20–27 — repeated stale clicks cannot remove a second time.
#[test]
fn one_telegram_remove_dispatches_once_and_only_its_own_row_is_removed() {
    let (mut rt, held) = held(Change::Remove);
    let (x, y) = rt.find("chat-app-remove-telegram").expect("Remove");
    for _ in 0..2 {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
    }
    rt.frame(0.0);
    observe(&held, Change::Remove);
    assert!(!focusable(&rt, "chat-app-remove-telegram"));
    assert!(rt.state.chat_apps.telegram.bot.is_some(), "waiting is not a success receipt");
    assert!(held.started.try_recv().is_err(), "the second stale press queued nothing");
    finish(&mut rt, held, Some(ChatAppSettings::default()));
    assert_eq!(element(&rt, "chat-app-state-telegram").text.as_deref(), Some("Off"));
    assert_eq!(rt.state.chat_apps.slack, paired());
}

// case: TelegramSettings.tsx:89 and ChatAppRow.tsx:21–27 — alert failure keeps the old setting and re-enables the row.
#[test]
fn a_failed_telegram_alert_change_keeps_it_off_and_releases_the_row() {
    let (mut rt, held) = held(Change::Alerts(true));
    click(&mut rt, "chat-app-alerts-telegram");
    observe(&held, Change::Alerts(true));
    assert!(!focusable(&rt, "chat-app-alerts-telegram"));
    assert_eq!(rt.state.chat_apps.telegram.alerts, Some(false));
    finish(&mut rt, held, None);
    let failure = element(&rt, "chat-app-failure-telegram");
    assert_eq!(failure.role, "status");
    assert_eq!(failure.text.as_deref(), Some("This setting may not have been changed. Check what it says now."));
    assert_eq!(rt.state.chat_apps.telegram.alerts, Some(false));
    assert!(focusable(&rt, "chat-app-alerts-telegram"));
}

#[test]
fn job256_s7_discord_and_slack_held_tokens_leave_the_keyboard_order() {
    for (app, keys) in [(ChatAppId::Discord, &["chat-discord-token"][..]),
                        (ChatAppId::Slack, &["chat-slack-bot-token", "chat-slack-app-token"][..])] {
        let (rt, work) = held_for(app, Change::Connect);
        let mut rt = Box::new(rt);
        for key in keys { assert!(focusable(&rt, key)); }
        click(&mut rt, &format!("chat-app-connect-{}", app.as_str()));
        observe(&work, Change::Connect);
        for key in keys { assert!(!focusable(&rt, key), "{key} is not editable while Connect waits"); }
        for _ in 0..30 {
            rt.key(rune::KeyEvent { key:rune::Key::Tab, mods:Default::default() });
            rt.frame(0.0);
            for key in keys { assert!(!element(&rt, key).focused, "Tab cannot land on {key}"); }
        }
        finish(&mut rt, work, None);
    }
}
