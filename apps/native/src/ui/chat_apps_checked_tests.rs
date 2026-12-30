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
        s.chat_apps.read_for_test = Some(std::sync::Arc::new(|app| match app {
            ChatAppId::Discord => None,
            _ => Some(ChatAppSettings::default()),
        }));
    });
    rt.update(|s, _| reload(s));
    finish_read_test(&mut rt.state);
    rt.invalidate();
    rt.frame(0.0);
    assert_eq!(rt.state.chat_apps.discord, paired(PAIRED));
    let failure = element(&rt, "chat-app-failure-discord");
    assert_eq!(failure.role, "status");
    assert_eq!(failure.text.as_deref(), Some("This setting could not be read. It is unchanged."));
    assert!(rt.elements().iter().all(|e| e.key.as_deref() != Some("chat-app-failure-slack")));
}

#[test]
fn failed_remove_keeps_the_pair_says_it_may_not_have_changed_and_reads_it_again() {
    let mut rt = window(|s| {
        s.chat_apps.discord = paired(PAIRED);
        s.chat_apps.change_for_test = Some(|_, _| None);
        s.chat_apps.read_for_test = Some(std::sync::Arc::new(|app| {
            (app == ChatAppId::Discord).then(|| paired(REPLACEMENT))
        }));
    });
    press(&mut rt, "chat-app-remove-discord");
    let failure = element(&rt, "chat-app-failure-discord");
    assert_eq!(failure.role, "status");
    assert_eq!(failure.text.as_deref(), Some("This setting may not have been changed. Check what it says now."));
    assert_eq!(rt.state.chat_apps.discord, paired(PAIRED));
    assert!(rt.state.chat_apps.reading.is_some(), "a lost answer is not taken for no change");
    finish_read_test(&mut rt.state);
    assert_eq!(rt.state.chat_apps.discord, paired(REPLACEMENT));
    assert_eq!(rt.state.chat_apps.failures.get(&ChatAppId::Discord), Some(&CHANGE_FAILED));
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
    const CHILD: &str = "LOCUST_CHAT_REFUSAL_HOST_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let name = format!("{}::remove_asks_the_host_again_and_a_refusal_removes_nothing", module_path!());
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name.split_once("::").unwrap().1, "--nocapture", "--test-threads=1"])
            .env(CHILD, "1").output().unwrap();
        assert!(output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
            "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        return;
    }
    struct ChatRefusalHost {
        mutations: std::sync::atomic::AtomicUsize,
    }
    impl locust_core::engine_api::EngineApi for ChatRefusalHost {
        fn chat(&self, _app: ChatAppId, change: ChatChange) -> Result<ChatAppSettings, String> {
            match change {
                ChatChange::Read => Ok(paired(PAIRED)),
                _ => {
                    self.mutations.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    Ok(ChatAppSettings::default())
                }
            }
        }
        fn run_panel(&self, _: &str, _: &std::path::Path, _: &str, _: &str) -> Result<String, String> { unreachable!() }
        fn send(&self, _: locust_core::native::Send, _: locust_core::native::Origin) -> Result<locust_core::engine::Started, String> { unreachable!() }
        fn stop(&self, _: &str) -> Result<String, String> { unreachable!() }
        fn owns(&self, _: &str) -> bool { false }
        fn running(&self) -> Vec<String> { vec![] }
        fn waiting(&self) -> Vec<locust_core::approval::Request> { vec![] }
        fn decide(&self, _: &str, _: locust_core::approval::Decision, _: Option<String>) -> Result<(), String> { unreachable!() }
        fn answer(&self, _: &str, _: Vec<(String, Vec<String>)>) -> Result<(), String> { unreachable!() }
        fn save_rule_and_decide(&self, _: &locust_core::approval::Request, _: locust_core::approval_rules::RuleEffect) -> Result<(), String> { unreachable!() }
        fn carry(&self, _: &str, _: &str, _: Option<&str>) -> Result<(String, Option<String>, String), String> { unreachable!() }
        fn shut_down(&self) {}
        fn wait_for_shutdown(&self) {}
        fn room_notices(&self) -> Vec<locust_core::room_tasks::RoomNotice> { vec![] }
    }
    let host = std::sync::Arc::new(ChatRefusalHost { mutations: std::sync::atomic::AtomicUsize::new(0) });
    locust_core::engine_api::install(host.clone()).unwrap();
    for app in APPS {
        for change in [Change::Remove, Change::Pair, Change::Alerts(false)] {
            assert_eq!(run_change_with(app, change, paired(PAIRED), None, false), None, "{change:?} went ahead");
        }
    }
    assert_eq!(host.mutations.load(std::sync::atomic::Ordering::SeqCst), 0, "a refusal must not reach the host");
    assert_eq!(
        run_change_with(ChatAppId::Discord, Change::Remove, paired(PAIRED), None, true),
        Some(ChatAppSettings::default()),
        "with permission, the installed host would have carried out the change"
    );
    assert_eq!(host.mutations.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[test]
fn job225_a_held_chat_read_does_not_freeze_or_erase_the_last_pair(){
    let (entered,seen)=std::sync::mpsc::channel();
    let (release,held)=std::sync::mpsc::channel();
    let held=std::sync::Mutex::new(Some(held));
    let mut rt=window(|s|{
        s.chat_apps.discord=paired(PAIRED);
        s.chat_apps.read_for_test=Some(std::sync::Arc::new(move|app|{
            if let Some(held)=held.lock().unwrap().take(){
                entered.send(()).unwrap();
                held.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
            }
            if app==ChatAppId::Discord{None}else{Some(ChatAppSettings::default())}
        }));
    });
    rt.update(|s,_|reload(s));
    seen.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
    assert_eq!(rt.state.chat_apps.discord,paired(PAIRED));
    press(&mut rt,"how-it-works-chat-apps");
    assert!(rt.find("how-it-works-chat-apps-text").is_some(),"the actual disclosure still responds");
    release.send(()).unwrap();
    finish_read_test(&mut rt.state);rt.invalidate();rt.frame(0.0);
    assert_eq!(rt.state.chat_apps.discord,paired(PAIRED));
    assert_eq!(element(&rt,"chat-app-failure-discord").text.as_deref(),Some(READ_FAILED));
}

#[test]
fn job225_chat_read_cannot_put_a_replaced_pair_back(){
    let (entered,seen)=std::sync::mpsc::channel();
    let (release,held)=std::sync::mpsc::channel();
    let held=std::sync::Mutex::new(Some(held));
    let mut rt=window(|s|{
        s.chat_apps.discord=paired(PAIRED);
        s.chat_apps.read_for_test=Some(std::sync::Arc::new(move|app|{
            if let Some(held)=held.lock().unwrap().take(){
                entered.send(()).unwrap();
                held.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
            }
            Some(if app==ChatAppId::Discord{paired(PAIRED)}else{ChatAppSettings::default()})
        }));
    });
    rt.update(|s,_|reload(s));
    seen.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
    // Receipt of a host change overtakes the older read.
    rt.state.chat_apps.set_settings(ChatAppId::Discord,paired(REPLACEMENT));
    rt.state.settings_panel.page=Some(crate::settings_pages::SettingsPageId::Appearance);
    release.send(()).unwrap();
    finish_read_test(&mut rt.state);
    assert_eq!(rt.state.chat_apps.discord,paired(REPLACEMENT));
}
