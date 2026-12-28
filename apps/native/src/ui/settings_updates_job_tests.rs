use super::*;
use crate::{Palette, State};
use locust_core::updates::{
    CheckForUpdatesResult, EventListener, EventPayload, NoFeedUpdater, UpdateInfo, UpdateServiceOptions,
    create_update_service,
};
use rune::{Env, Runtime};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

const OLD: &str = "0.822.0";
const NEW: &str = "0.823.0";

struct FakeUpdate {
    config: NoFeedUpdater,
    listeners: Arc<Mutex<HashMap<String, EventListener>>>,
    gate: Option<(mpsc::Sender<()>, Mutex<Receiver<()>>)>,
    fail: bool,
}

impl UpdaterLike for FakeUpdate {
    fn auto_download(&self) -> bool { self.config.auto_download }
    fn set_auto_download(&mut self, value: bool) { self.config.auto_download = value; }
    fn allow_prerelease(&self) -> bool { self.config.allow_prerelease }
    fn set_allow_prerelease(&mut self, value: bool) { self.config.allow_prerelease = value; }
    fn auto_install_on_app_quit(&self) -> bool { self.config.auto_install_on_app_quit }
    fn set_auto_install_on_app_quit(&mut self, value: bool) { self.config.auto_install_on_app_quit = value; }
    fn check_for_updates(&mut self) -> Result<Option<CheckForUpdatesResult>, String> {
        if let Some((started, release)) = self.gate.take() {
            let _ = started.send(());
            let _ = release.into_inner().unwrap().recv();
        }
        if self.fail { return Err("The fixture feed is down.".to_owned()); }
        Ok(Some(CheckForUpdatesResult {
            update_info: UpdateInfo { version: NEW.to_owned(), files: None },
            download_result: None,
            is_update_available: Some(true),
        }))
    }
    fn download_update(&mut self) -> Result<(), String> { Ok(()) }
    fn quit_and_install(&mut self, _: Option<bool>, _: Option<bool>) {}
    fn on(&mut self, event: &str, listener: EventListener) {
        self.listeners.lock().unwrap().insert(event.to_owned(), listener);
    }
}

pub(crate) fn fake(fail: bool, package: bool) -> (Service, FakeHost) {
    let (started, active) = mpsc::channel();
    let (finish, held) = mpsc::channel();
    let listeners = Arc::new(Mutex::new(HashMap::new()));
    let service = create_update_service(UpdateServiceOptions {
        updater: Box::new(FakeUpdate {
            config: NoFeedUpdater::default(),
            listeners: listeners.clone(),
            gate: Some((started, Mutex::new(held))),
            fail,
        }) as Box<dyn UpdaterLike>,
        current_version: OLD.to_owned(),
        supported: true,
        held_back: None,
        check_only: false,
        package_url: if package { Some(Arc::new(|_| Some("https://example.test/locust.deb".to_owned()))) } else { None },
        live_mission_count: Arc::new(|| 0),
        request_quit: Arc::new(|_| panic!("this fixture must not restart the app")),
        on_state_change: None,
        every_build: false,
    });
    (service, FakeHost { active, finish, listeners })
}

pub(crate) struct FakeHost {
    pub(crate) active: Receiver<()>,
    pub(crate) finish: mpsc::Sender<()>,
    listeners: Arc<Mutex<HashMap<String, EventListener>>>,
}

impl FakeHost {
    fn emit(&self, event: &str, payload: EventPayload) {
        let callback = self.listeners.lock().unwrap().get(event).unwrap().clone();
        callback(Some(payload));
    }
}

fn window(svc: Service) -> Runtime<State> {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(SettingsPageId::App);
    s.settings_panel.update = svc.state();
    s.settings_panel.update_service = Some(svc);
    let mut rt = Runtime::new(s, |s, _| crate::settings_panel::view(s, &Palette::new(true)), (1200.0, 5000.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn element(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).expect(key)
}

fn words(rt: &Runtime<State>) -> String {
    element(rt, "settings-update-line").text.expect("status sentence")
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).expect(key);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

fn frame(rt: &mut Runtime<State>) {
    rt.update(|s, tx| { crate::settings_panel::sync_code_font(s, tx); });
    rt.frame(0.016);
}

fn finish_check(rt: &mut Runtime<State>, host: &FakeHost) {
    host.finish.send(()).expect("check is running");
    rt.update(wait_for_work);
    frame(rt);
}

// case: still says Checking when the person presses Check now
// an-open-locust-keeps-looking-for-updates.test.ts:137–145; Screens.tsx:1302–1303,1328–1339.
#[test]
fn settings_check_now_shows_checking_and_refuses_a_stale_second_press() {
    let (svc, host) = fake(false, false);
    let mut rt = window(svc);
    assert_eq!(words(&rt), "Not checked yet.");
    assert!(element(&rt, "settings-update-check").focusable);
    press(&mut rt, "settings-update-check");
    // Both presses are queued against one rendered, enabled frame.
    press(&mut rt, "settings-update-check");
    rt.frame(0.016);
    assert!(rt.state.settings_panel.update_jobs.checking(), "the real press started the worker");
    host.active.recv().expect("worker entered the host");
    frame(&mut rt);
    assert_eq!(words(&rt), "Checking…");
    let button = element(&rt, "settings-update-check");
    assert!(!button.focusable);
    assert_eq!(button.help.as_deref(), Some("Checking now."));
    assert!(host.active.try_recv().is_err(), "only one check started");
    finish_check(&mut rt, &host);
    assert_eq!(words(&rt), "Version 0.823.0 is available. Downloading it now.");
    assert!(element(&rt, "settings-update-check").focusable);
}

// Screens.tsx:1311–1316 renders the version and only a reported percent; the download is not a second press.
#[test]
fn settings_shows_live_download_progress_and_reveals_install_only_when_ready() {
    let (svc, host) = fake(false, false);
    let mut rt = window(svc);
    press(&mut rt, "settings-update-check");
    rt.frame(0.016);
    assert!(rt.state.settings_panel.update_jobs.checking());
    host.active.recv().unwrap();
    finish_check(&mut rt, &host);
    host.emit("download-progress", EventPayload { percent: None, ..EventPayload::default() });
    frame(&mut rt);
    assert_eq!(words(&rt), "Downloading 0.823.0");
    assert!(rt.find("settings-update-install").is_none());
    assert!(element(&rt, "settings-update-check").focusable, "only a current check disables Check now");
    host.emit("download-progress", EventPayload::percent(43.7));
    frame(&mut rt);
    assert_eq!(words(&rt), "Downloading 0.823.0 · 44%");
    host.emit("update-downloaded", EventPayload::version(NEW));
    frame(&mut rt);
    assert!(element(&rt, "settings-update-install").focusable);
    assert_eq!(words(&rt), "Version 0.823.0 is downloaded and ready to install. Locust closes while it installs and opens again by itself in a minute or two.");
}

// Screens.tsx:1317–1318,1328–1336: failed checks restore the same button.
#[test]
fn settings_failed_check_clears_the_checking_control_and_old_refusal() {
    let (svc, host) = fake(true, false);
    let mut rt = window(svc);
    rt.state.settings_panel.update_refusal = Some("old refusal".to_owned());
    press(&mut rt, "settings-update-check");
    rt.frame(0.016);
    assert!(rt.state.settings_panel.update_jobs.checking());
    assert!(rt.state.settings_panel.update_refusal.is_none());
    host.active.recv().unwrap();
    finish_check(&mut rt, &host);
    assert_eq!(words(&rt), "The update check could not complete.");
    assert!(element(&rt, "settings-update-check").focusable);
}

// Screens.tsx:3663–3675: the Beta builds press changes the host's lane, not just the switch in the frame.
#[test]
fn settings_beta_builds_keeps_responsive_during_a_check_and_changes_the_host_lane() {
    let (svc, host) = fake(false, false);
    let mut rt = window(svc.clone());
    press(&mut rt, "settings-update-check");
    rt.frame(0.016);
    assert!(rt.state.settings_panel.update_jobs.checking());
    host.active.recv().unwrap();
    frame(&mut rt);
    press(&mut rt, "settings-update-beta-builds");
    rt.frame(0.016);
    assert_eq!(rt.state.settings_panel.update_jobs.next_lane, Some(true));
    assert!(!svc.state().every_build);
    finish_check(&mut rt, &host);
    assert!(svc.state().every_build);
    assert!(rt.state.settings_panel.update.every_build);
}

/// main/index.ts:9719-9727: the lane is kept for the next launch before anything else, then taken, then looked at.
#[test]
fn choosing_beta_builds_keeps_the_choice_and_looks_at_the_new_lane_at_once() {
    let root = std::env::temp_dir().join(format!("locust-lane-press-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let store = locust_core::store::Store::new(root.join("data"), root.join("electron")).unwrap();
    let file = store.root().join(UPDATE_LANE_FILE);
    let (svc, host) = fake(false, false);
    let mut rt = window(svc.clone());
    rt.state.data = Some(store);
    assert!(!file.exists());

    press(&mut rt, "settings-update-beta-builds");
    rt.frame(0.016);
    host.active.recv_timeout(Duration::from_secs(20)).expect("the new lane is looked at without another press");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), r#"{"everyBuild":true}"#);
    assert!(svc.state().every_build, "the look is on the new lane");
    finish_check(&mut rt, &host);
    assert_eq!(svc.state().phase, AppUpdatePhase::Available);
    assert!(rt.state.settings_panel.update.every_build);

    // Off again, chosen while a check runs: the queued choice is kept too.
    press(&mut rt, "settings-update-check");
    rt.frame(0.016);
    press(&mut rt, "settings-update-beta-builds");
    rt.frame(0.016);
    rt.update(wait_for_work);
    frame(&mut rt);
    assert!(!svc.state().every_build);
    assert_eq!(locust_core::updates::read_update_lane(&file), locust_core::updates::TESTER_LANE);
    let _ = std::fs::remove_dir_all(&root);
}

// Screens.tsx:1341–1352: the download link is only available for the advertised package.
#[test]
fn settings_package_link_passes_only_the_current_package_to_the_local_host() {
    let (svc, host) = fake(false, true);
    let mut rt = window(svc);
    press(&mut rt, "settings-update-check");
    rt.frame(0.016);
    assert!(rt.state.settings_panel.update_jobs.checking());
    host.active.recv().unwrap();
    finish_check(&mut rt, &host);
    assert_eq!(words(&rt), "Version 0.823.0 is out. Download it, then open the file to install it.");
    press(&mut rt, "settings-update-download");
    rt.frame(0.016);
    assert_eq!(rt.state.opened_links, ["https://example.test/locust.deb"]);
    // Queue a press against the painted item, then replace its authority before the frame.
    press(&mut rt, "settings-update-download");
    rt.update(|s, _| {
        s.settings_panel.update_service = None;
        s.settings_panel.update.download_url = Some("https://example.test/new.deb".to_owned());
    });
    rt.frame(0.016);
    assert_eq!(rt.state.opened_links, ["https://example.test/locust.deb"]);
}

// Screens.tsx:1355–1374: an old Ready control cannot ask for a restart after the check is busy.
#[test]
fn settings_old_install_press_cannot_restart_once_a_check_is_pending() {
    let (svc, host) = fake(false, false);
    host.emit("update-downloaded", EventPayload::version(NEW));
    let mut rt = window(svc);
    assert!(element(&rt, "settings-update-install").focusable);
    press(&mut rt, "settings-update-install");
    // The worker has been queued but has not yet published Checking to the host. The old
    // Ready receipt cannot make the Press legitimate, and the fake would panic on a restart.
    let (_hold, pending) = mpsc::channel();
    rt.state.settings_panel.update_jobs.check = Some(pending);
    rt.frame(0.016);
    assert!(!rt.state.settings_panel.update_installing);
    assert!(!element(&rt, "settings-update-install").focusable);
}

#[test]
fn check_now_is_disabled_while_a_manual_check_runs_even_when_a_download_is_shown() {
    // Screens.tsx:1328,1359–1374: the manual check's promise disables Check now; Downloading alone does not.
    let downloading = locust_core::updates::AppUpdateState { phase: locust_core::updates::AppUpdatePhase::Downloading, ..Default::default() };
    assert!(!check_disabled(&downloading, false), "Downloading alone leaves Check now pressable");
    assert!(check_disabled(&downloading, true), "a check in flight disables it");
}

#[path = "settings_mac_download_tests.rs"]
mod mac_download;

#[test]
fn update_completion_wakes_the_window_after_leaving_app_settings() {
    let (svc, host) = fake(true, false);
    let mut rt = window(svc);
    let (wake, woke) = mpsc::channel();
    rt.state.settings_panel.set_update_waker(Arc::new(move || { let _ = wake.send(()); }));
    rt.settle_all();
    rt.frame(0.0);
    press(&mut rt, "settings-update-check");
    let timeout = Duration::from_secs(5);
    rt.pointer_move(0.0, 0.0); // off the button: its "Checking now." hint asks for a frame half a second on
    frame(&mut rt); // the press is delivered on the next frame
    host.active.recv_timeout(timeout).unwrap();
    assert_eq!(rt.wake_deadline(), None, "a check under way asks for no frames of its own");
    rt.update(|s, _| s.settings_panel.page = Some(SettingsPageId::Chat));
    host.finish.send(()).unwrap();
    woke.recv_timeout(timeout).unwrap();
    frame(&mut rt);
    assert!(!rt.state.settings_panel.update_jobs.checking());
    rt.update(|s, _| s.settings_panel.page = Some(SettingsPageId::App));
    rt.frame(0.0);
    assert_eq!(words(&rt), "The update check could not complete.");
}
