//! This fixture draws the AI agents page through Settings. Its Renderer component is at 3f8b2e0b2.
use super::*;
use crate::settings_pages::SettingsPageId;
use rune::{Cx, ElementInfo, Env, Runtime};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

fn settings(installed: bool, state: Option<RemoteControlState>) -> Runtime<State> {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(SettingsPageId::Runtimes);
    s.settings_panel.agents = Some(vec![found_claude(installed)]);
    s.remote_control = state;
    let mut rt = Runtime::new(s, |s, _: &mut Cx<State>| crate::settings_panel::view(s, &Palette::new(true)),
        (1200.0, 2600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(1.0);
    rt
}

fn get<'a>(all: &'a [ElementInfo], key: &str) -> &'a ElementInfo {
    all.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}"))
}

fn rule(selector: &str) -> &'static str {
    CSS.rsplit_once(&format!("\n{selector} {{")).unwrap().1.split_once('}').unwrap().0
}

// Code-only: Screens.tsx:2337–2345 and RemoteControlSetting.tsx:69–74 decide mount, order and first-read affordance.
#[test]
fn remote_control_is_below_the_agents_heading_only_when_claude_is_installed() {
    let absent = settings(false, Some(RemoteControlState::default()));
    assert!(absent.find("remote-control").is_none());
    let mut installed = settings(true, None);
    let els = installed.elements();
    let card = get(&els, "remote-control");
    let head = els.iter().find(|e| e.text.as_deref() == Some("AI agents & accounts")).unwrap();
    let lede = get(&els, "agents-lede");
    assert!(head.target[1] < card.target[1] && card.target[1] < lede.target[1]);
    let switch = get(&els, "remote-control-switch");
    assert!(!switch.focusable, "cannot press while the initial read is pending");
    assert_eq!(get(&els, "remote-control-lede").text.as_deref(), Some(NEEDS_SIGN_IN));
    installed.update(|s, _| s.remote_control = Some(RemoteControlState::default()));
    installed.frame(2.0);
    assert!(get(&installed.elements(), "remote-control-switch").focusable);
}

// Code-only: RemoteControlSetting.tsx:65–74 delegates to the organization note and refuses unmetered starts too.
#[test]
fn remote_control_names_the_organization_policy_that_holds_the_switch() {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            locust_core::org_policy::use_policy_on_this_thread(None);
        }
    }
    let _reset = Reset;
    for (field, value) in [("phone", serde_json::json!(false)), ("monthlyLimitUsd", serde_json::json!(10))] {
        let mut policy = crate::managed_controls_tests::sample_policy();
        policy.policy.clear();
        policy.policy.insert(field.into(), value);
        locust_core::org_policy::use_policy_on_this_thread(Some(policy));
        let state = RemoteControlState { enabled: true, phase: Phase::Running, ..RemoteControlState::default() };
        let all = settings(true, Some(state)).elements();
        assert_eq!(get(&all, "remote-control-managed").text.as_deref(), Some("Set by your organization"));
        let switch = get(&all, "remote-control-switch");
        assert!(!switch.focusable);
        assert!(!crate::look::controls::switch_track_is_on(&all, switch, &crate::look::controls::Look::new(true)));
    }
}

// Code-only: .lc-remoteoutput and .lc-remoteoutput__text decide dimensions and ink.
#[test]
fn remote_control_output_uses_independent_bounded_quiet_rows() {
    let long = "A line Claude Code printed unchanged.\n".repeat(80);
    let state = RemoteControlState {
        phase: Phase::Running,
        enabled: true,
        stdout: long.clone(),
        stderr: "one exact warning\n".into(),
        ..RemoteControlState::default()
    };
    let all = settings(true, Some(state)).elements();
    let output = get(&all, "remote-control-output-row");
    let rule_el = get(&all, "remote-control-output-rule");
    assert_eq!(output.fill, rune::Color::TRANSPARENT);
    assert_eq!(rule_el.target[2], output.target[2]);
    let cap: f32 = rule(".lc-remoteoutput__text").split_once("max-height: ").unwrap()
        .1.split_once("px").unwrap().0.parse().unwrap();
    let first = get(&all, "remote-control-output");
    let second = get(&all, "remote-control-errors");
    assert_eq!(first.target[3], cap);
    assert!(second.target[3] < first.target[3]);
    let words = get(&all, "remote-control-output-text");
    assert_eq!(words.text.as_deref(), Some(long.as_str()));
    assert_eq!(words.text_color, Some(crate::look::tokens(true).color("text-secondary")));
    assert_eq!(get(&all, "remote-control-output-label").text_color, Some(crate::look::tokens(true).color("text-muted")));
}

// Code-only: the base lede margin survives the Settings type override in shell.css.
#[test]
fn remote_control_lede_uses_the_unrounded_css_width_and_keeps_its_bottom_margin() {
    let all = settings(true, Some(RemoteControlState::default())).elements();
    let row = get(&all, "remote-control-row");
    let lede = get(&all, "remote-control-lede");
    assert!(rule(".lc-settings__lede").contains("margin: 0 0 var(--lc-space-4)"));
    let note = rule(".lc-settings__pane .lc-settings__note");
    let max_ch: f32 = note.split_once("max-width: ").unwrap().1.split_once("ch").unwrap().0.parse().unwrap();
    let size: f32 = note.split_once("font-size: ").unwrap().1.split_once("px").unwrap().0.parse().unwrap();
    let expected_width = max_ch * rune::text::advance("0", rune::TextStyle { size, ..type_::LABEL });
    assert!((lede.target[2] - expected_width).abs() < 1.0, "{:?}", lede.target);
    let scoped_row = rule(".lc-settings__pane .lc-policyrow");
    let pad: f32 = scoped_row.split_once("padding: ").unwrap().1.split_once("px").unwrap().0.parse().unwrap();
    let bottom_gap = row.target[1] + row.target[3] - lede.target[1] - lede.target[3];
    let margin = crate::look::tokens(true).px("space-4");
    assert!((bottom_gap - pad - margin).abs() < 0.1, "{bottom_gap}");
}

// case: RemoteControlSetting.tsx:26–31,73; main/claude-remote-control.ts:88 — a pending switch
// cannot be pressed a second time and launches with the current workspace, not the selected teammate's.
#[test]
fn remote_control_press_uses_current_workspace_and_holds_the_switch_until_return() {
    use locust_core::remote_control::{Events, Launcher, Owned};
    use std::{path::Path, sync::mpsc::{channel, Receiver}, time::Duration};
    struct Fake {
        entered: std::sync::mpsc::Sender<()>,
        release: Mutex<Receiver<()>>,
        launched: std::sync::mpsc::Sender<PathBuf>,
    }
    impl Launcher for Fake {
        fn discover(&self) -> Result<Option<PathBuf>, String> {
            self.entered.send(()).unwrap();
            self.release.lock().unwrap().recv_timeout(Duration::from_secs(5)).unwrap();
            Ok(Some(PathBuf::from("fixture-claude")))
        }
        fn spawn(&self, _: &Path, _: &[&str], folder: &Path, _: Events) -> Result<Box<dyn Owned>, String> {
            self.launched.send(folder.to_path_buf()).unwrap();
            Err("fixture launcher stopped here".into())
        }
        fn open_setup(&self, _: &Path, _: &Path) -> Result<(), String> { panic!("no setup in this fixture") }
    }
    let (arrive, entered) = channel();
    let (resume, release) = channel();
    let (notice, launched) = channel();
    let folder = Arc::new(Mutex::new(PathBuf::from("/previous-project")));
    let on_launch = folder.clone();
    let control = RemoteControl::new(Arc::new(Fake { entered: arrive, release: Mutex::new(release), launched: notice }),
        Box::new(move || on_launch.lock().unwrap().clone()));
    struct Reset(Option<Service>);
    impl Drop for Reset {
        fn drop(&mut self) { TEST_SERVICE.with(|slot| slot.replace(self.0.take())); }
    }
    let _reset = Reset(TEST_SERVICE.with(|slot| slot.replace(Some(Service {
        control, folder, pending: Arc::new(AtomicU8::new(0)), answer: Arc::new(Mutex::new(None)),
    }))));
    let mut rt = settings(true, Some(RemoteControlState::default()));
    rt.update(|s, _| s.home.folder_path = Some("/new-project".into()));
    rt.frame(0.0);
    let press = |rt: &mut Runtime<State>| rt.accessibility_action("remote-control-switch", rune::accesskit::Action::Click, None);
    assert!(press(&mut rt));
    rt.frame(0.0);
    entered.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(!get(&rt.elements(), "remote-control-switch").focusable);
    let service = held_service().unwrap();
    assert!(!start_request(service, PathBuf::from("/stale-project"), false, None), "a press still pending must not launch twice");
    resume.send(()).unwrap();
    assert_eq!(launched.recv_timeout(Duration::from_secs(5)).unwrap(), PathBuf::from("/new-project"));
}

/// The frame a landed answer asks its host for: a data frame, even while an animation has its own repaints due (a plain
/// `frame` is then a repaint, and reads nothing). An update's wake is scheduled by the next frame and due on the one after.
fn woken_frame(rt: &mut Runtime<State>) {
    rt.update_if(|_, tx| { tx.wake_after(Duration::ZERO); false });
    rt.frame(0.0);
    rt.frame(0.0);
}

/// RemoteControlSetting.tsx:13–24. A mounted AI agents card reads at once and
/// at the one-second deadline, not when an unrelated window frame is drawn.
#[test]
fn job210_remote_control_state_ticks_only_while_the_card_is_present() {
    use locust_core::remote_control::{Events, Launcher, Owned};
    use std::sync::mpsc;
    struct NoProcess;
    impl Launcher for NoProcess {
        fn discover(&self) -> Result<Option<PathBuf>, String> { Err("fixture server ended".into()) }
        fn spawn(&self, _: &std::path::Path, _: &[&str], _: &std::path::Path, _: Events) -> Result<Box<dyn Owned>, String> {
            panic!("the fixture never launches Claude")
        }
        fn open_setup(&self, _: &std::path::Path, _: &std::path::Path) -> Result<(), String> {
            panic!("the fixture never opens a terminal")
        }
    }
    struct Reset(Option<Service>);
    impl Drop for Reset {
        fn drop(&mut self) { TEST_SERVICE.with(|slot| slot.replace(self.0.take())); }
    }
    let control = RemoteControl::new(Arc::new(NoProcess), Box::new(PathBuf::new));
    let _reset = Reset(TEST_SERVICE.with(|slot| slot.replace(Some(Service {
        control: control.clone(), folder: Arc::new(Mutex::new(PathBuf::new())), pending: Arc::new(AtomicU8::new(0)), answer: Arc::new(Mutex::new(None)),
    }))));
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(SettingsPageId::Appearance);
    s.settings_panel.agents = Some(vec![found_claude(true)]);
    s.window_focused = false;
    s.browser.initialized = true;
    let (wake, woken) = mpsc::channel();
    set_waker(&mut s, Arc::new(move || { let _ = wake.send(()); }));
    let mut rt = Runtime::new(s, crate::view, (1219.0, 1400.0), Env::new(true, 1.0));
    rt.set_system_reduced_motion(true);
    rt.poll = Some(crate::poll);
    rt.frame(0.0);
    assert!(rt.find("remote-control-switch").is_none());
    assert!(rt.accessibility_action("settings-nav-runtimes", rune::accesskit::Action::Click, None));
    rt.frame(0.0);
    assert!(rt.find("remote-control-switch").is_some());
    // Rune may queue the layout callback for the following frame rather
    // than run it inside the frame that mounted the card. Its host treats
    // that queue precisely like a wake request.
    let ready = |rt: &Runtime<State>, now: f64| rt.has_pending_input() || rt.wake_deadline().is_some_and(|due| due <= now + 1e-6);
    assert!(ready(&rt, 0.0), "the card's actual first layout asks for a frame after navigation");
    for _ in 0..4 {
        if ready(&rt, 0.0) { rt.frame(0.0); }
    }
    let due = rt.state.remote_control_read.due.expect("mounted card's status deadline");
    assert!((due - 1.0).abs() < 0.001, "one second: {due}");
    // The window may owe an earlier frame to something else it draws: another test of the same process can leave work
    // running that this window shows. It must wake by the card's deadline.
    let wake = rt.wake_deadline().expect("the card asks for its next frame");
    assert!(wake <= due + 0.001, "the window sleeps past the card's read: {wake}");
    // Something else in the window is moving, so its next frame is only a repaint.
    rt.update_if(|_, tx| { tx.paint_after(Duration::from_millis(33)); false });
    rt.frame(0.0);
    woken.recv_timeout(Duration::from_secs(30)).expect("initial status read wakes the window");
    woken_frame(&mut rt);
    let words = |rt: &Runtime<State>| get(&rt.elements(), "remote-control-lede").text.clone().unwrap();
    assert!(words(&rt).starts_with("Off."));
    // The server changes between intervals. A frame, including an unrelated
    // user event, is not permission to resample it.
    assert_eq!(control.set_enabled(true).phase, Phase::Error);
    rt.frame(0.999);
    assert!(words(&rt).starts_with("Off."));
    assert!(woken.try_recv().is_err());
    rt.frame(0.002);
    woken.recv_timeout(Duration::from_secs(30)).expect("the one-second read lands with no input");
    woken_frame(&mut rt);
    assert!(words(&rt).starts_with("Claude Code reported a problem"));
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("fixture server ended")));
    assert!(rt.accessibility_action("settings-nav-appearance", rune::accesskit::Action::Click, None));
    rt.frame(0.0);
    assert!(rt.find("remote-control-switch").is_none());
    assert_eq!(control.set_enabled(false).phase, Phase::Off);
    rt.frame(1.0); // let the already-armed deadline pass once
    assert!(woken.try_recv().is_err(), "a card that went away no longer asks the server");
    assert!(rt.accessibility_action("settings-nav-runtimes", rune::accesskit::Action::Click, None));
    rt.frame(0.0);
    assert!(ready(&rt, 2.001), "remount requests a fresh data frame at once");
    for _ in 0..4 {
        if ready(&rt, 2.001) { rt.frame(0.0); }
    }
    woken.recv_timeout(Duration::from_secs(30)).expect("the remounted card reads at once");
    woken_frame(&mut rt);
    assert!(words(&rt).starts_with("Off."));
}

/// The status interval of RemoteControlSetting.tsx:13–24 awaits the host.
/// A real server launch may hold the host's snapshot lock. While it does,
/// the window must still draw and let the Settings search accept input.
#[test]
fn job210_remote_status_read_does_not_freeze_the_window_behind_a_held_launch() {
    use locust_core::remote_control::{Events, Launcher, Owned};
    use std::sync::mpsc;
    struct Held {
        arrive: mpsc::Sender<()>,
        release: Mutex<mpsc::Receiver<()>>,
    }
    impl Launcher for Held {
        fn discover(&self) -> Result<Option<PathBuf>, String> { Ok(Some(PathBuf::from("fixture-claude"))) }
        fn spawn(&self, _: &std::path::Path, _: &[&str], _: &std::path::Path, _: Events) -> Result<Box<dyn Owned>, String> {
            self.arrive.send(()).unwrap();
            self.release.lock().unwrap().recv_timeout(Duration::from_secs(30)).expect("fixture launch release");
            Err("fixture ended".into())
        }
        fn open_setup(&self, _: &std::path::Path, _: &std::path::Path) -> Result<(), String> { panic!("no real terminal") }
    }
    struct Reset(Option<Service>);
    impl Drop for Reset {
        fn drop(&mut self) { TEST_SERVICE.with(|slot| slot.replace(self.0.take())); }
    }
    let (arrive, entered) = mpsc::channel();
    let (release, gate) = mpsc::channel();
    let control = RemoteControl::new(Arc::new(Held { arrive, release: Mutex::new(gate) }), Box::new(PathBuf::new));
    let _reset = Reset(TEST_SERVICE.with(|slot| slot.replace(Some(Service {
        control, folder: Arc::new(Mutex::new(PathBuf::new())), pending: Arc::new(AtomicU8::new(0)), answer: Arc::new(Mutex::new(None)),
    }))));
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(SettingsPageId::Runtimes);
    s.settings_panel.agents = Some(vec![found_claude(true)]);
    s.window_focused = false;
    s.browser.initialized = true;
    let (wake, woken) = mpsc::channel();
    set_waker(&mut s, Arc::new(move || { let _ = wake.send(()); }));
    let mut rt = Runtime::new(s, crate::view, (1219.0, 1400.0), Env::new(true, 1.0));
    rt.set_system_reduced_motion(true);
    rt.poll = Some(crate::poll);
    rt.frame(0.0);
    woken.recv_timeout(Duration::from_secs(30)).unwrap();
    rt.woken(); rt.frame(0.0);
    assert!(rt.accessibility_action("remote-control-switch", rune::accesskit::Action::Click, None));
    rt.frame(0.0);
    entered.recv_timeout(Duration::from_secs(30)).expect("real toggle reached the stand-in launcher");
    // The launcher owns the snapshot lock for this entire interval. The UI
    // cannot demand a synchronous snapshot; the read must wait off-thread.
    rt.frame(1.001);
    assert!(!get(&rt.elements(), "remote-control-switch").focusable);
    let (x, y) = rt.find("settings-search").expect("search is still drawn");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.paste("Claude");
    rt.frame(0.0);
    assert_eq!(rt.state.settings_panel.search.text, "Claude");
    assert!(rt.find("remote-control-switch").is_some(), "search still shows the AI agents section");
    release.send(()).expect("the launcher was still held as input was accepted");
    // Either the held status read or the direct toggle receipt can wake first.
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        woken.recv_timeout(left).expect("the worker wakes a window that received no new input");
        rt.woken(); rt.frame(0.0);
        if rt.elements().iter().any(|e| e.text.as_deref() == Some("fixture ended"))
            && get(&rt.elements(), "remote-control-switch").focusable { break; }
    }
}
