//! Click the mounted Settings controls after their context changes, with no network or credentials.
//! ChatAppRow.tsx:17,25 provides the read/change failure words; ChatAppsSettings.tsx:20–34,56–66,106–124
//! and TelegramSettings.tsx:34–42 define the disabled actions. The Electron steps cases already have
//! one Rust test each in chat_apps_steps_tests.rs. None pins these failed requests or stale presses.
use super::*;
use super::chat_app_row_port_tests::{element, window};

const PAIRED: &str = "The first member";
const REPLACEMENT: &str = "A different member";

fn paired(name: &str) -> ChatAppSettings {
    ChatAppSettings {
        bot: Some(locust_core::chat_apps::ChatAppBot {
            username: "example-bot".into(), name: "Example bot".into(),
            team: Some("Example workspace".into()), invite: None, open: None,
        }),
        chat: Some(locust_core::chat_apps::ChatAppChat {
            name: name.into(), username: None, paired_at: "2026-11-29T00:00:00Z".into(),
        }),
        connected: true,
        ..Default::default()
    }
}

fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

#[test]
fn failed_settings_read_retains_the_pair_and_draws_electrons_status_sentence() {
    let mut rt = window(|s| {
        s.chat_apps.discord = paired(PAIRED);
        s.chat_apps.read_for_test = Some(|app| match app {
            ChatAppId::Discord => None,
            _ => Some(ChatAppSettings::default()),
        });
    });
    rt.update(|s, _| reload(s));
    rt.frame(0.0);
    assert_eq!(rt.state.chat_apps.discord, paired(PAIRED));
    let failure = element(&rt, "chat-app-failure-discord");
    assert_eq!(failure.role, "status");
    assert_eq!(failure.text.as_deref(), Some("This setting could not be read. It is unchanged."));
    assert!(rt.elements().iter().all(|e| e.key.as_deref() != Some("chat-app-failure-slack")));
}

#[test]
fn failed_remove_keeps_the_pair_and_draws_electrons_change_sentence() {
    let mut rt = window(|s| {
        s.chat_apps.discord = paired(PAIRED);
        s.chat_apps.change_for_test = Some(|_, _| None);
    });
    press(&mut rt, "chat-app-remove-discord");
    let failure = element(&rt, "chat-app-failure-discord");
    assert_eq!(failure.role, "status");
    assert_eq!(failure.text.as_deref(), Some("This setting could not be changed. It is unchanged."));
    assert_eq!(rt.state.chat_apps.discord, paired(PAIRED));
}

#[test]
fn the_mounted_remove_does_not_remove_a_different_pair_or_a_managed_or_busy_pair() {
    for app in APPS {
        for change in [0, 1, 2] {
            let mut rt = window(|s| {
                s.chat_apps.set_settings(app, paired(PAIRED));
                s.chat_apps.change_for_test = Some(|change, _| {
                    assert!(change == Change::Remove);
                    Some(ChatAppSettings::default())
                });
            });
            let (_, _) = rt.find(&format!("chat-app-remove-{}", app.as_str())).expect("drawn Remove");
            rt.update(|s, _| match change {
                0 => s.chat_apps.set_settings(app, paired(REPLACEMENT)),
                1 => s.chat_apps.managed = true,
                _ => s.chat_apps.busy = true,
            });
            press(&mut rt, &format!("chat-app-remove-{}", app.as_str()));
            assert_eq!(rt.state.chat_apps.settings_for(app), &paired(if change == 0 { REPLACEMENT } else { PAIRED }));
        }
    }
}

#[test]
fn each_connect_press_keeps_its_provider_and_rechecks_managed_busy_and_current_input() {
    for app in APPS {
        for change in [0, 1, 2, 3, 4] {
            let mut rt = window(|s| {
                s.chat_apps.toggle_open(app);
                s.chat_apps.has_input_for_test = true;
                s.chat_apps.change_for_test = Some(|change, target| {
                    assert!(change == Change::Connect);
                    Some(ChatAppSettings { message: Some(format!("Connected through {}", target.as_str())),
                        ..ChatAppSettings::default() })
                });
            });
            let key = format!("chat-app-connect-{}", app.as_str());
            assert!(rt.find(&key).is_some());
            // Apply the update without redrawing. The old, enabled Connect still receives the press.
            rt.update(|s, _| match change {
                0 => s.chat_apps.managed = true,
                1 => s.chat_apps.busy = true,
                2 => s.chat_apps.has_input_for_test = false,
                3 => s.chat_apps.set_settings(app, paired(REPLACEMENT)),
                _ => {}
            });
            press(&mut rt, &key);
            let message = rt.state.chat_apps.settings_for(app).message.as_deref();
            if change == 4 {
                assert_eq!(message, Some(format!("Connected through {}", app.as_str()).as_str()));
            } else {
                assert_eq!(message, None);
            }
            for other in APPS.into_iter().filter(|&one| one != app) {
                assert_eq!(rt.state.chat_apps.settings_for(other), &ChatAppSettings::default());
            }
        }
    }
}

#[test]
fn pair_another_does_not_renew_against_a_replaced_or_managed_account() {
    for app in APPS {
        for change in [0, 1, 2] {
            let mut rt = window(|s| {
                s.chat_apps.set_settings(app, paired(PAIRED));
                s.chat_apps.change_for_test = Some(|change, app| {
                    assert!(change == Change::Pair);
                    let mut result = paired(PAIRED);
                    result.message = Some(format!("Pairing requested for {}", app.as_str()));
                    Some(result)
                });
            });
            rt.update(|s, _| match change {
                0 => s.chat_apps.set_settings(app, paired(REPLACEMENT)),
                1 => s.chat_apps.managed = true,
                _ => {}
            });
            press(&mut rt, &format!("chat-app-pair-{}", app.as_str()));
            let message = rt.state.chat_apps.settings_for(app).message.as_deref();
            if change == 2 {
                assert_eq!(message, Some(format!("Pairing requested for {}", app.as_str()).as_str()));
            } else {
                assert_eq!(message, None);
            }
        }
    }
}

#[test]
fn remove_asks_the_host_again_and_a_refusal_removes_nothing() {
    // ChatAppsSettings.tsx:56-66 -- the main process stays the authority on a change; a Settings snapshot never is.
    // When the host says no now (policy turned managed, or the host went away after the snapshot), every change is
    // refused: nothing is removed, renewed, connected or switched.
    let mut s = State::default();
    s.chat_apps.discord = paired(PAIRED);
    for change in [Change::Remove, Change::Pair, Change::Alerts(false)] {
        assert_eq!(execute_change_with(&mut s, ChatAppId::Discord, change, false), None, "{change:?} went ahead");
    }
    assert_eq!(s.chat_apps.discord, paired(PAIRED));
}
