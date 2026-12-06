//! Press old Claude app controls before a new frame, through the mounted Settings page.
use super::*;
use crate::settings_pages::SettingsPageId;
use locust_core::org_policy::{PolicyState, use_policy_on_this_thread};
use rune::{Env, Runtime};
use serde_json::json;
use std::path::PathBuf;
use std::sync::{atomic::{AtomicUsize, Ordering}, mpsc};
use std::time::Duration;

static FIXTURES: AtomicUsize = AtomicUsize::new(0);

struct Host {
    folder: PathBuf,
    config: PathBuf,
    command: String,
    door: Arc<AtomicUsize>,
    relaunch: Arc<AtomicUsize>,
}

impl Host {
    fn new(entry: Option<&str>, running: bool) -> Self {
        use_policy_on_this_thread(Some(PolicyState {
            path: "test-policy".into(), present: false, policy: Default::default(), error: None,
        }));
        let folder = std::env::temp_dir().join(format!("locust-claude-press-{}-{}", std::process::id(), FIXTURES.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&folder).unwrap();
        let exe = folder.join("native");
        std::fs::write(&exe, "").unwrap();
        let command = exe.display().to_string();
        let config = folder.join("claude_desktop_config.json");
        let marks_file = folder.join("marks.json");
        if running {
            std::fs::write(&marks_file, r#"{"changedAt":1000}"#).unwrap();
        }
        let door = Arc::new(AtomicUsize::new(0));
        let door_calls = door.clone();
        let relaunch = Arc::new(AtomicUsize::new(0));
        let relaunch_calls = relaunch.clone();
        use_connector(Connector {
            file: Some(config.clone()), entry: Entry { command: command.clone(), args: vec!["--door-bridge".into(), "this-door".into()] },
            marks_file, started_at: Box::new(move || running.then_some(Some(500))), now: Box::new(|| 1000),
            relaunch: Some(Box::new(move || { relaunch_calls.fetch_add(1, Ordering::SeqCst); Ok(()) })),
        }, Arc::new(move || {
            door_calls.fetch_add(1, Ordering::SeqCst);
            Some(locust_core::door::State {
                settings: locust_core::door::Settings { enabled: true, ..Default::default() },
                ..Default::default()
            })
        }));
        let host = Self { folder, config, command, door, relaunch };
        host.put(entry);
        host
    }

    fn put(&self, entry: Option<&str>) {
        let content = entry.map(|which| json!({"mcpServers":{"locust":{"command":self.command, "args":["--door-bridge",which]}}}))
            .unwrap_or_else(|| json!({"mcpServers":{}}));
        std::fs::write(&self.config, content.to_string()).unwrap();
    }

    fn contents(&self) -> String { std::fs::read_to_string(&self.config).unwrap() }
}

impl Drop for Host {
    fn drop(&mut self) {
        TEST_HOST.with_borrow_mut(|host| *host = None);
        use_policy_on_this_thread(None);
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn panel() -> (Runtime<State>, mpsc::Receiver<()>) {
    fn settings(s: &State, _cx: &mut Cx<State>) -> El {
        crate::settings_panel::view(s, &Palette::new(true))
    }
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(SettingsPageId::App);
    s.settings_panel.door = Some(Default::default());
    let (tx, rx) = mpsc::channel();
    s.claude_app_job.set_waker(Arc::new(move || { let _ = tx.send(()); }));
    let mut rt = Runtime::new(s, settings, (1160.0, 1000.0), Env::new(true, 1.0));
    rt.update(|s, _| request(s));
    finish(&mut rt, &rx);
    for _ in 0..20 { rt.frame(0.02); }
    (rt, rx)
}

fn finish(rt: &mut Runtime<State>, wake: &mpsc::Receiver<()>) {
    wake.recv_timeout(Duration::from_secs(2)).expect("Claude fixture did not finish");
    rt.update(|s, _| assert!(poll(s)));
}

fn old_press(rt: &mut Runtime<State>, key: &str, change: impl FnOnce(&mut State)) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}: {:?}", rt.state.claude_app.connection));
    rt.pointer_down(x, y);
    rt.update(|s, _| change(s));
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

// Native stale-press guard for the row and controls Electron mounts in LocustMcpSettings.tsx:100,116.
#[test]
fn leaving_the_app_settings_before_release_does_not_add_to_claude() {
    let host = Host::new(None, false);
    let (mut rt, _) = panel();
    old_press(&mut rt, "claude-app-add", |s| s.settings_panel.page = Some(SettingsPageId::Appearance));
    assert_eq!(host.door.load(Ordering::SeqCst), 0);
    assert!(!rt.state.claude_app.busy);
}

// Native stale-press guard for LocustMcpSettings.tsx:99–100,117.
#[test]
fn an_update_drawn_before_management_cannot_turn_on_the_door() {
    let host = Host::new(Some("old-door"), false);
    let (mut rt, _) = panel();
    let before = host.contents();
    old_press(&mut rt, "claude-app-update", |_| use_policy_on_this_thread(Some(PolicyState {
        path: "test-policy".into(), present: true, policy: json!({"otherApps":false}).as_object().unwrap().clone(), error: None,
    })));
    assert_eq!(host.door.load(Ordering::SeqCst), 0);
    assert!(!rt.state.claude_app.busy);
    assert_eq!(host.contents(), before);
}

// Native stale-press guard for LocustMcpSettings.tsx:118.
#[test]
fn a_restart_drawn_for_an_old_status_does_not_restart_claude() {
    let host = Host::new(Some("this-door"), true);
    let (mut rt, _) = panel();
    old_press(&mut rt, "claude-app-restart", |s| {
        s.claude_app.connection = Some(Connection::Added { restart: false, stale: false });
    });
    assert!(!rt.state.claude_app.busy);
    assert_eq!(host.relaunch.load(Ordering::SeqCst), 0);
}

// Native post-press worker check for LocustMcpSettings.tsx:119 and main/index.ts setClaudeApp.
#[test]
fn remove_does_not_take_out_the_entry_that_replaced_the_one_shown() {
    let host = Host::new(Some("this-door"), false);
    let (mut rt, rx) = panel();
    old_press(&mut rt, "claude-app-remove", |_| host.put(Some("replacement-door")));
    finish(&mut rt, &rx);
    assert_eq!(serde_json::from_str::<serde_json::Value>(&host.contents()).unwrap()["mcpServers"]["locust"]["args"][1], "replacement-door");
    assert_eq!(rt.state.claude_app.connection, Some(Connection::Added { restart: false, stale: true }));
}
