//! The cloud computer in the window (round 42 B), against Electron's CloudComputers.tsx, CloudSetupDialog.tsx and
//! App.tsx at 3f8b2e0b2 (and main where the round names its lines), with a stand-in owner that answers only when a
//! test says. Nothing here reaches GitHub, a browser or a cloud computer.
use super::stand_in::StandIn;
use super::*;
use crate::cloud_setup::Phase;
use locust_core::cloud_service::{Progress, Reply, Request, SetupConsent};
use locust_core::cloud_turns::{
    CloudAgent, CloudAgentState, CloudComputerError, CloudComputerListing, CloudComputerReading, CloudFolder,
    CloudSetupStep, CloudUsage, Codespace,
};
use rune::{Env, Runtime};
use std::ffi::OsStr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// A data folder of this copy's own, gone with the test.
struct Data(std::path::PathBuf);
impl Drop for Data {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn data() -> (Data, locust_core::store::Store) {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "locust-cloud-window-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&root).unwrap();
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    (Data(root), store)
}

struct Window {
    rt: Runtime<State>,
    cloud: Arc<StandIn>,
    woken: Arc<AtomicUsize>,
    _data: Data,
}

/// The main window, its switch as given, with a stand-in where the owner would be built.
fn window(switch: Option<&str>, page: Option<SettingsPageId>) -> Window {
    let (dir, store) = data();
    let cloud = Arc::new(StandIn::default());
    let woken = Arc::new(AtomicUsize::new(0));
    let mut s = State::default();
    s.data = Some(store);
    s.home.folder_path = Some(dir.0.join("hearth").display().to_string());
    let counter = Arc::clone(&woken);
    setup_with(&mut s, Arc::new(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    }), switch.map(OsStr::new));
    use_stand_in(&mut s, cloud.make());
    if let Some(page) = page {
        crate::pages::show(&mut s, crate::pages::Page::Settings);
        s.settings_panel.page = Some(page);
    }
    let mut rt = Runtime::new(s, crate::view, (1215.0, 1400.0), Env::new(true, 1.0));
    rt.frame(0.0);
    Window { rt, cloud, woken, _data: dir }
}

/// The window's poll as main.rs runs it, with the first frame drawn or not, then a frame.
fn poll(w: &mut Window, drawn: bool) -> bool {
    let mut changed = false;
    w.rt.update(|s, _| changed = super::poll(s, drawn));
    w.rt.frame(0.016);
    w.rt.frame(1.0);
    changed
}

fn words(w: &Window) -> String {
    w.rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect::<Vec<_>>().join("\n")
}

fn press(w: &mut Window, key: &str) {
    let e = w.rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no {key} on screen: {}", words(w)));
    let [x, y, wd, h] = e.rect;
    w.rt.pointer_down(x + wd / 2.0, y + h / 2.0);
    w.rt.pointer_up(x + wd / 2.0, y + h / 2.0);
    w.rt.frame(0.016);
}

/// Two presses before the window draws again, as a quick double click lands.
fn press_twice(w: &mut Window, key: &str) {
    let e = w.rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no {key} on screen: {}", words(w)));
    let [x, y, wd, h] = e.rect;
    for _ in 0..2 {
        w.rt.pointer_down(x + wd / 2.0, y + h / 2.0);
        w.rt.pointer_up(x + wd / 2.0, y + h / 2.0);
    }
    w.rt.frame(0.016);
}

fn on(page: Option<SettingsPageId>) -> Window {
    let mut w = window(Some("1"), page);
    poll(&mut w, true);
    w
}

fn reading(name: &str, state: &str, hours: Option<f64>, signed_in: &[&str]) -> CloudComputerReading {
    CloudComputerReading {
        computer: Codespace {
            name: name.into(),
            display_name: name.into(),
            state: state.into(),
            repository: "acme/hearth".into(),
            last_used_at: None,
        },
        agents: signed_in.iter().map(|a| ((*a).to_owned(), CloudAgentState::SignedIn)).collect(),
        hours_this_month: hours,
    }
}

fn listing(computers: Vec<CloudComputerReading>) -> Reply {
    Reply::Computers(CloudComputerListing {
        computers,
        usage: Some(CloudUsage {
            hours: 3.4,
            words: "3.4 hours".into(),
            by_computer: Default::default(),
            since: Some("2026-12-01T12:00:00Z".into()),
        }),
    })
}

fn is_computers(r: &Request) -> bool {
    matches!(r, Request::Computers)
}
fn is_setup(r: &Request) -> bool {
    matches!(r, Request::Setup { .. })
}

// ---- 1. The owner ----------------------------------------------------------------------------------------------

#[test]
// off by default: LOCUST_NATIVE_CLOUD unset or anything but 1 is off
fn the_switch_is_on_only_for_one() {
    assert!(!switch_from(None));
    assert!(!switch_from(Some(OsStr::new("0"))));
    assert!(!switch_from(Some(OsStr::new("true"))));
    assert!(!switch_from(Some(OsStr::new(""))));
    assert!(switch_from(Some(OsStr::new("1"))));
    // The window's setup reads it as written: unset is off.
    let w = window(None, None);
    assert!(!w.rt.state.cloud_computer.switch);
    let w = window(Some("1"), None);
    assert!(w.rt.state.cloud_computer.switch);
}

#[test]
// switch off: no owner, no thread, no request, nothing new on screen
fn off_builds_nothing_asks_nothing_and_draws_nothing_new() {
    let mut w = window(None, Some(SettingsPageId::Cloud));
    let before = words(&w);
    for _ in 0..3 {
        assert!(!poll(&mut w, true));
    }
    assert_eq!(w.cloud.built.load(Ordering::SeqCst), 0, "no owner built");
    assert!(w.cloud.requests().is_empty());
    assert!(port(&w.rt.state).is_none());
    assert_eq!(w.woken.load(Ordering::SeqCst), 0, "no watcher woke the window");
    // Settings' Cloud page is the page it was.
    assert_eq!(words(&w), before);
    assert!(!words(&w).contains("Asking GitHub"));
    assert!(setup_layer(&w.rt.state, &Palette::new(true)).is_none());
}

#[test]
// built once, after the first frame, with receipts and turns in this copy's own data folder; then the startup sweep
fn the_owner_is_built_once_after_the_first_frame_in_this_copys_own_folder() {
    let mut w = window(Some("1"), None);
    poll(&mut w, false);
    poll(&mut w, false);
    assert_eq!(w.cloud.built.load(Ordering::SeqCst), 0, "not before the first frame");
    poll(&mut w, true);
    poll(&mut w, true);
    poll(&mut w, true);
    assert_eq!(w.cloud.built.load(Ordering::SeqCst), 1, "once");
    let store = w.rt.state.data.clone().unwrap();
    let (receipts, electron, native) = w.cloud.paths.lock().unwrap().clone().unwrap();
    assert_eq!(receipts.parent(), Some(store.root()));
    assert_eq!(electron, store.electron().join("cloud-turns.json"));
    assert_eq!(native, store.root().join("cloud-turns.json"));
    assert!(w.cloud.requests() == [Request::Startup], "the startup sweep, and nothing else");
}

#[test]
// the window's own poll (main.rs) builds it, and only once a frame was drawn
fn the_windows_poll_builds_it_once_a_frame_has_been_drawn() {
    let mut w = window(Some("1"), None);
    w.rt.update(|s, tx| {
        crate::poll(s, 0.0, tx);
    });
    assert_eq!(w.cloud.built.load(Ordering::SeqCst), 0, "no frame drawn yet");
    frame_drawn();
    w.rt.update(|s, tx| {
        crate::poll(s, 0.1, tx);
    });
    assert_eq!(w.cloud.built.load(Ordering::SeqCst), 1);
}

#[test]
// quit closes the owner and waits on nothing, an answer still held
fn quit_closes_the_owner_without_waiting_on_an_answer() {
    let mut w = on(Some(SettingsPageId::Cloud));
    poll(&mut w, true);
    assert_eq!(w.cloud.count(is_computers), 1);
    // The list's answer is held; quit does not wait for it.
    let started = std::time::Instant::now();
    w.rt.update(|s, tx| crate::on_quit(s, tx));
    assert!(started.elapsed() < std::time::Duration::from_secs(5), "quit waited");
    assert!(w.cloud.closed.load(Ordering::SeqCst), "close() on quit");
    assert!(port(&w.rt.state).is_none());
    // Nothing is built again after quit.
    poll(&mut w, true);
    assert_eq!(w.cloud.built.load(Ordering::SeqCst), 1);
}

#[test]
// the window polls; an answer wakes it
fn an_answer_wakes_the_window_and_the_poll_takes_it() {
    let mut w = on(Some(SettingsPageId::Cloud));
    poll(&mut w, true);
    let woken = w.woken.load(Ordering::SeqCst);
    w.cloud.last(is_computers).answer(Ok(listing(vec![])));
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while w.woken.load(Ordering::SeqCst) == woken {
        assert!(std::time::Instant::now() < until, "the answer never woke the window");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(poll(&mut w, true));
    assert!(words(&w).contains(NONE_YET), "{}", words(&w));
}

// ---- 2. Settings, Your cloud computers --------------------------------------------------------------------------

#[test]
// asked for when the section opens, not before; asked again each time it opens
fn the_list_is_asked_for_when_the_section_opens_and_not_before() {
    let mut w = on(Some(SettingsPageId::App));
    poll(&mut w, true);
    assert_eq!(w.cloud.count(is_computers), 0, "not before the section opens");
    w.rt.update(|s, _| s.settings_panel.page = Some(SettingsPageId::Cloud));
    poll(&mut w, true);
    assert_eq!(w.cloud.count(is_computers), 1);
    assert!(words(&w).contains("Asking GitHub…"), "{}", words(&w));
    poll(&mut w, true);
    assert_eq!(w.cloud.count(is_computers), 1, "once while it is open");
    w.rt.update(|s, _| s.settings_panel.page = Some(SettingsPageId::App));
    poll(&mut w, true);
    w.rt.update(|s, _| s.settings_panel.page = Some(SettingsPageId::Cloud));
    poll(&mut w, true);
    assert_eq!(w.cloud.count(is_computers), 2, "again when it opens again");
}

#[test]
// the list, its hours, each computer's state and line, the agents there (CloudComputers.tsx:27-40,141-205)
fn the_list_shows_each_computer_with_its_hours() {
    let mut w = on(Some(SettingsPageId::Cloud));
    poll(&mut w, true);
    w.cloud.last(is_computers).answer(Ok(listing(vec![
        reading("hearth-x7q9", "Available", Some(2.46), &["claude"]),
        reading("kiln-a1b2", "Shutdown", Some(0.05), &[]),
    ])));
    poll(&mut w, true);
    let said = words(&w);
    for line in [
        "Cloud computers",
        "About 3.4 hours",
        " of the 60 GitHub includes free, or 90 with Pro",
        "Counted since Dec 1.",
        "Exact hours on GitHub",
        "hearth",
        "acme/hearth · 2 CPUs, 8 GB",
        "On",
        "On. It stops itself after 10 minutes with nothing to do. About 2.5 hours this month, by Locust's count.",
        "Stopped",
        "Stopped. It wakes when a teammate needs it, in about a minute and a half; its files stay. About a few minutes this month, by Locust's count.",
        "Claude Code",
        "Signed in",
        "Not signed in",
        "OpenCode",
        "Free models, nothing to sign in",
        "Stop now",
        "Delete…",
    ] {
        assert!(said.contains(line), "{line:?} missing from {said}");
    }
    // Stop now only on a computer that is on (:217).
    assert_eq!(said.matches("Stop now").count(), 1);
}

#[test]
// none yet, said in Electron's words (CloudComputers.tsx:146-150)
fn no_computer_yet_is_said() {
    let mut w = on(Some(SettingsPageId::Cloud));
    poll(&mut w, true);
    w.cloud.last(is_computers).answer(Ok(Reply::Computers(CloudComputerListing { computers: vec![], usage: None })));
    poll(&mut w, true);
    assert!(words(&w).contains(NONE_YET));
}

#[test]
// a refusal said, with Check again (CloudComputers.tsx:117-144)
fn a_refused_list_is_said_with_check_again() {
    let mut w = on(Some(SettingsPageId::Cloud));
    poll(&mut w, true);
    w.cloud.last(is_computers).answer(Err(CloudComputerError::Permission("GitHub has not let Locust see your codespaces yet.".into())));
    poll(&mut w, true);
    assert!(words(&w).contains("GitHub has not let Locust see your codespaces yet."));
    press(&mut w, "cloud-computers-check-again");
    assert_eq!(w.cloud.count(is_computers), 2);
}

#[test]
// Stop: one press is one request; Stopping… while it runs; the list asked again after (:91-108)
fn stop_is_one_request_and_the_list_is_asked_again() {
    let mut w = on(Some(SettingsPageId::Cloud));
    poll(&mut w, true);
    w.cloud.last(is_computers).answer(Ok(listing(vec![reading("hearth-x7q9", "Available", None, &[])])));
    poll(&mut w, true);
    press_twice(&mut w, "cloud-computer-hearth-x7q9-stop");
    assert_eq!(w.cloud.count(|r| *r == Request::Stop("hearth-x7q9".into())), 1, "one press, one request");
    assert!(words(&w).contains("Stopping…"));
    w.cloud.last(|r| matches!(r, Request::Stop(_))).answer(Ok(Reply::Done));
    poll(&mut w, true);
    assert_eq!(w.cloud.count(is_computers), 2, "asked again");
    assert!(w.rt.state.cloud_computer.busy.is_none());
}

#[test]
// Delete asks Electron's question first; Keep it sends nothing; Delete from the question is one request
fn delete_asks_first_and_runs_only_from_its_question() {
    let mut w = on(Some(SettingsPageId::Cloud));
    poll(&mut w, true);
    w.cloud.last(is_computers).answer(Ok(listing(vec![reading("hearth-x7q9", "Shutdown", None, &[])])));
    poll(&mut w, true);
    let removes = |w: &Window| w.cloud.count(|r| matches!(r, Request::Remove(_)));
    press(&mut w, "cloud-computer-hearth-x7q9-ask-delete");
    assert_eq!(removes(&w), 0, "the press only asks");
    assert!(words(&w).contains("Delete hearth's cloud computer? Its files go with it, and any change not brought home. The repository on GitHub is not touched."));
    press(&mut w, "cloud-computer-hearth-x7q9-keep");
    assert_eq!(removes(&w), 0);
    assert!(!words(&w).contains("Delete hearth's cloud computer?"));
    press(&mut w, "cloud-computer-hearth-x7q9-ask-delete");
    press_twice(&mut w, "cloud-computer-hearth-x7q9-delete");
    assert_eq!(removes(&w), 1);
    assert!(words(&w).contains("Deleting…"));
    w.cloud.last(|r| matches!(r, Request::Remove(_))).answer(Err(CloudComputerError::Other("GitHub could not delete it.".into())));
    poll(&mut w, true);
    assert!(words(&w).contains("GitHub could not delete it."), "the refusal said");
}

// ---- 3. The setup window ----------------------------------------------------------------------------------------

fn folder_answer(computer: Option<CloudComputerReading>) -> Result<Reply, CloudComputerError> {
    Ok(Reply::Folder(CloudFolder { repo: "acme/hearth".into(), branch: Some("main".into()), computer }))
}

fn is_check(r: &Request) -> bool {
    matches!(r, Request::ForFolder(_))
}

/// The setup window open on its question, from a folder check with no computer yet.
fn asking(agent: Option<CloudAgent>) -> Window {
    let mut w = on(None);
    w.rt.update(move |s, _| check_folder(s, agent));
    w.cloud.last(is_check).answer(folder_answer(None));
    poll(&mut w, true);
    w
}

#[test]
// the folder check creates nothing; its answer opens the window on cost and consent
fn the_folder_check_creates_nothing_and_its_answer_asks() {
    let mut w = on(None);
    w.rt.update(|s, _| check_folder(s, None));
    poll(&mut w, true);
    assert!(w.rt.state.cloud_computer.setup.is_none(), "nothing shown before the answer (App.tsx:9229-9230)");
    w.cloud.last(is_check).answer(folder_answer(None));
    poll(&mut w, true);
    let said = words(&w);
    for line in ["SIZE", "2 CPUs · 8 GB memory", "FREE EACH MONTH", "60 hours, from GitHub", "AFTER THAT", "$0.18 an hour", "Set it up", "Not now"] {
        assert!(said.contains(line), "{line:?} missing from {said}");
    }
    assert_eq!(w.cloud.count(is_setup), 0);
}

#[test]
// SetupConsent::Confirmed is written by the person's own press on Set up, once
fn consent_is_given_only_by_the_press_on_set_up() {
    let mut w = asking(None);
    for _ in 0..3 {
        poll(&mut w, true);
    }
    assert_eq!(w.cloud.count(is_setup), 0, "not by a poll");
    press_twice(&mut w, "cloud-setup-SetUp");
    poll(&mut w, true);
    let folder = std::path::PathBuf::from(w.rt.state.home.folder_path.clone().unwrap());
    assert!(
        w.cloud.requests().into_iter().filter(is_setup).collect::<Vec<_>>()
            == [Request::Setup { folder, reviewed_repo: "acme/hearth".into(), version: None, agent: None, consent: SetupConsent::Confirmed }],
        "one press, one Setup"
    );
    assert_eq!(w.rt.state.cloud_computer.setup.as_ref().map(|d| d.phase), Some(Phase::Making));
}

#[test]
// Check again and Not now never create anything; a reopened window asks again
fn check_again_close_and_reopen_never_create() {
    let mut w = on(None);
    w.rt.update(|s, _| check_folder(s, None));
    w.cloud.last(is_check).answer(Err(CloudComputerError::Permission("GitHub has not let Locust make codespaces yet.".into())));
    poll(&mut w, true);
    assert!(words(&w).contains("Allow it in GitHub"));
    press(&mut w, "cloud-setup-CheckAgain");
    w.cloud.last(is_check).answer(folder_answer(None));
    poll(&mut w, true);
    press(&mut w, "cloud-setup-Close");
    assert!(w.rt.state.cloud_computer.setup.is_none());
    w.rt.update(|s, _| check_folder(s, None));
    w.cloud.last(is_check).answer(folder_answer(None));
    poll(&mut w, true);
    assert_eq!(w.rt.state.cloud_computer.setup.as_ref().map(|d| d.phase), Some(Phase::Ask));
    assert_eq!(w.cloud.count(is_setup), 0);
    assert_eq!(w.cloud.count(|r| matches!(r, Request::SignIn { .. })), 0, "no sign-in page asked for");
}

#[test]
// the answer of a closed setup window never reaches the next one
fn a_closed_windows_answer_is_not_applied_to_the_next() {
    let mut w = on(None);
    w.rt.update(|s, _| check_folder(s, None));
    w.cloud.last(is_check).answer(Err(CloudComputerError::Permission("GitHub has not let Locust make codespaces yet.".into())));
    poll(&mut w, true);
    // Check again, then Not now before its answer.
    press(&mut w, "cloud-setup-CheckAgain");
    let stale = w.cloud.last(is_check);
    press(&mut w, "cloud-setup-Close");
    // The next window's own check is under way when the closed one's answer comes.
    w.rt.update(|s, _| check_folder(s, Some(CloudAgent::Claude)));
    let fresh = w.cloud.last(is_check);
    assert!(!Arc::ptr_eq(&stale, &fresh));
    stale.answer(folder_answer(None));
    poll(&mut w, true);
    assert!(w.rt.state.cloud_computer.setup.is_none(), "the closed window's answer opened nothing");
    fresh.answer(folder_answer(Some(reading("hearth-x7q9", "Available", None, &[]))));
    poll(&mut w, true);
    let d = w.rt.state.cloud_computer.setup.clone().expect("the next window's own answer");
    assert_eq!((d.phase, d.agent, d.computer.as_deref()), (Phase::SignIn, Some(CloudAgent::Claude), Some("hearth-x7q9")));
}

#[test]
// the steps as the owner reports them, then ready
fn set_up_shows_its_steps_and_then_ready() {
    let mut w = asking(None);
    press(&mut w, "cloud-setup-SetUp");
    let held = w.cloud.last(is_setup);
    held.step(Progress::Setup(CloudSetupStep::Readying, false));
    poll(&mut w, true);
    assert_eq!(w.rt.state.cloud_computer.setup.as_ref().map(|d| d.phase), Some(Phase::Readying));
    assert!(words(&w).contains("Letting it set itself up"));
    held.answer(folder_answer(Some(reading("hearth-x7q9", "Available", None, &[]))));
    poll(&mut w, true);
    assert_eq!(w.rt.state.cloud_computer.setup.as_ref().map(|d| d.phase), Some(Phase::Ready));
    assert!(words(&w).contains("Ready. Send Your teammate a task and it runs there."), "{}", words(&w));
}

#[test]
// a failed setup says why; Try again is a press on Set up, and nothing else asks again
fn a_failed_setup_is_said_and_only_a_press_tries_again() {
    let mut w = asking(None);
    press(&mut w, "cloud-setup-SetUp");
    w.cloud.last(is_setup).answer(Err(CloudComputerError::Other("GitHub could not make the codespace.".into())));
    poll(&mut w, true);
    assert!(words(&w).contains("GitHub could not make the codespace."));
    for _ in 0..3 {
        poll(&mut w, true);
    }
    assert_eq!(w.cloud.count(is_setup), 1, "an uncertain answer is never sent again by itself");
    press(&mut w, "cloud-setup-SetUp");
    assert_eq!(w.cloud.count(is_setup), 2);
}

#[test]
// sign-in opens only after its press, and Stop stops it
fn sign_in_is_asked_only_by_its_press_and_stop_cancels_it() {
    let mut w = on(None);
    w.rt.update(|s, _| check_folder(s, Some(CloudAgent::Codex)));
    w.cloud.last(is_check).answer(folder_answer(Some(reading("hearth-x7q9", "Available", None, &[]))));
    poll(&mut w, true);
    assert!(words(&w).contains("Sign in with ChatGPT"));
    let sign_ins = |w: &Window| w.cloud.count(|r| matches!(r, Request::SignIn { .. }));
    assert_eq!(sign_ins(&w), 0);
    press_twice(&mut w, "cloud-setup-SignIn");
    assert_eq!(sign_ins(&w), 1);
    let held = w.cloud.last(|r| matches!(r, Request::SignIn { .. }));
    press(&mut w, "cloud-setup-StopSignIn");
    assert!(held.cancelled.load(Ordering::SeqCst), "Stop cancels the sign-in");
    held.answer(Err(CloudComputerError::Other("Signing Codex in was stopped.".into())));
    poll(&mut w, true);
    assert!(words(&w).contains("Signing Codex in was stopped."));
}

#[test]
// nothing the window does with the switch on waits on an answer: every press returns with it held
fn no_press_or_poll_waits_on_a_held_answer() {
    let mut w = asking(None);
    let started = std::time::Instant::now();
    press(&mut w, "cloud-setup-SetUp");
    for _ in 0..5 {
        poll(&mut w, true);
    }
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
    assert!(w.cloud.last(is_setup).poll().is_none(), "still held");
}

#[test]
// a folder not on GitHub gets its own window with OK, and nothing more is asked (App.tsx:9241-9247 on main)
fn a_folder_not_on_github_is_said_with_ok_and_asks_nothing_more() {
    let mut w = on(None);
    w.rt.update(|s, _| check_folder(s, None));
    let words_core = "hearth is not on GitHub. Your cloud computer works on a copy of a GitHub repository: push this folder to GitHub first, or open one that is.";
    w.cloud.last(is_check).answer(Err(CloudComputerError::NotOnGitHub(words_core.into())));
    poll(&mut w, true);
    assert_eq!(w.rt.state.cloud_computer.setup.as_ref().map(|d| d.phase), Some(Phase::NotOnGitHub));
    let said = words(&w);
    assert!(said.contains(words_core) && said.contains("OK"), "{said}");
    assert!(!said.contains("Try again"));
    press(&mut w, "cloud-setup-Close");
    assert!(w.rt.state.cloud_computer.setup.is_none());
    assert_eq!(w.cloud.count(is_setup), 0);
}

#[test]
// CloudSetupDialog.tsx and App.tsx:11771: permission opens GitHub's
// own terminal and does not set up a computer or attempt an agent sign-in.
fn job212_d2_setup_allow_is_explicit_and_a_busy_press_does_not_repeat_it() {
    let mut w = on(None);
    w.rt.update(|s, _| check_folder(s, Some(CloudAgent::Codex)));
    w.cloud.last(is_check).answer(Err(CloudComputerError::Permission("Allow codespaces first.".into())));
    poll(&mut w, true);
    let before = w.woken.load(Ordering::SeqCst);
    let folder = std::path::PathBuf::from(w.rt.state.home.folder_path.clone().unwrap());
    press_twice(&mut w, "cloud-setup-Allow");
    assert_eq!(w.cloud.count(|r| *r == Request::Allow { folder: folder.clone() }), 1);
    let held = w.cloud.last(|r| matches!(r, Request::Allow { .. }));
    assert!(held.poll().is_none());
    assert!(words(&w).contains("Check again"));
    held.answer(Err(CloudComputerError::Other("That terminal could not be opened.".into())));
    assert!(w.woken.load(Ordering::SeqCst) > before);
    poll(&mut w, true);
    assert!(words(&w).contains("That terminal could not be opened."));
    assert!(words(&w).contains("Check again"));
    assert_eq!(w.cloud.count(is_setup), 0);
}

#[test]
// CloudComputers.tsx:119–141. A permission refusal offers a terminal
// and any refusal of THAT operation is shown in the same Settings section.
fn job212_d2_settings_allow_keeps_its_place_shows_refusal_and_never_buys() {
    let mut w = on(Some(SettingsPageId::Cloud));
    w.cloud.last(is_computers).answer(Err(CloudComputerError::Permission("Ask for codespaces.".into())));
    poll(&mut w, true);
    press_twice(&mut w, "cloud-computers-allow");
    assert_eq!(w.cloud.count(|r| matches!(r, Request::Allow { .. })), 1);
    let before = w.woken.load(Ordering::SeqCst);
    assert!(words(&w).contains("Ask for codespaces."));
    w.cloud.last(|r| matches!(r, Request::Allow { .. })).answer(Err(CloudComputerError::Other("GitHub could not be asked from here. Try again in a moment.".into())));
    assert!(w.woken.load(Ordering::SeqCst) > before);
    poll(&mut w, true);
    assert!(words(&w).contains("GitHub could not be asked from here. Try again in a moment."));
    assert_eq!(w.cloud.count(is_computers), 1, "permission is not a refresh");
    assert_eq!(w.cloud.count(is_setup), 0);
}

#[test]
// CloudComputers.tsx:94–108,232–247: only the chosen computer's
// terminal is asked; the list stays visible and is not reloaded.
fn job212_d3_settings_terminal_is_held_once_and_does_not_reload() {
    let mut w = on(Some(SettingsPageId::Cloud));
    // CloudComputers.tsx:182,187: the visible name is the repository's
    // last component, not the opaque Codespace id.
    let mut kiln = reading("kiln-a1b2", "Shutdown", None, &[]);
    kiln.computer.repository = "acme/kiln".into();
    w.cloud.last(is_computers).answer(Ok(listing(vec![
        reading("hearth-x7q9", "Available", None, &[]),
        kiln,
    ])));
    poll(&mut w, true);
    press_twice(&mut w, "cloud-computer-kiln-a1b2-terminal");
    assert_eq!(w.cloud.count(|r| matches!(r, Request::Terminal { name, .. } if name == "kiln-a1b2")), 1);
    press(&mut w, "cloud-computer-hearth-x7q9-terminal");
    assert_eq!(w.cloud.count(|r| matches!(r, Request::Terminal { .. })), 1);
    let before = w.woken.load(Ordering::SeqCst);
    w.cloud.last(|r| matches!(r, Request::Terminal { .. })).answer(Ok(Reply::Done));
    assert!(w.woken.load(Ordering::SeqCst) > before);
    poll(&mut w, true);
    assert!(words(&w).contains("kiln"));
    assert_eq!(w.cloud.count(is_computers), 1);
}

#[test]
// CloudComputers.tsx:50–54,110–131,204–221. While that exact agent
// signs in, the other agents cannot start a sign-in and Stop cancels it.
fn job212_d4_settings_sign_in_keeps_the_agent_row_and_cancel_is_exact() {
    let mut w = on(Some(SettingsPageId::Cloud));
    w.cloud.last(is_computers).answer(Ok(listing(vec![
        reading("hearth-x7q9", "Available", None, &["claude"]),
        reading("kiln-a1b2", "Shutdown", None, &[]),
    ])));
    poll(&mut w, true);
    assert!(words(&w).contains("Sign in with ChatGPT"));
    press_twice(&mut w, "cloud-computer-hearth-x7q9-codex-sign-in");
    let is_sign_in = |r: &Request| matches!(r, Request::SignIn { name, agent: CloudAgent::Codex, .. } if name == "hearth-x7q9");
    assert_eq!(w.cloud.count(is_sign_in), 1);
    press(&mut w, "cloud-computer-hearth-x7q9-claude-sign-out");
    press(&mut w, "cloud-computer-kiln-a1b2-claude-sign-in");
    assert_eq!(w.cloud.count(|r| matches!(r, Request::SignIn { .. } | Request::SignOut { .. })), 1);
    let held = w.cloud.last(is_sign_in);
    let before = w.woken.load(Ordering::SeqCst);
    held.step(Progress::SignIn(CloudSignInStep::Waiting));
    assert!(w.woken.load(Ordering::SeqCst) > before);
    poll(&mut w, true);
    assert!(words(&w).contains("Click Authorize on OpenAI's page in your browser"));
    press(&mut w, "cloud-computer-hearth-x7q9-codex-stop-sign-in");
    assert!(held.cancelled.load(Ordering::SeqCst));
    assert!(!held.poll().is_some());
    held.answer(Ok(Reply::Done));
    poll(&mut w, true);
    assert_eq!(w.cloud.count(is_computers), 2);
    w.cloud.last(is_computers).answer(Ok(listing(vec![reading("hearth-x7q9", "Available", None, &["claude", "codex"])])));
    poll(&mut w, true);
    assert!(w.rt.elements().iter().any(|e| e.key.as_deref() == Some("cloud-computer-hearth-x7q9-codex-sign-out")));
}

#[test]
// CloudComputers.tsx:122–132,216–217. Sign out belongs to one agent;
// its row shows Signing out… until its worker answers, then re-reads.
fn job212_d5_settings_sign_out_waits_for_one_agent_and_says_its_failure() {
    let mut w = on(Some(SettingsPageId::Cloud));
    w.cloud.last(is_computers).answer(Ok(listing(vec![
        reading("hearth-x7q9", "Available", None, &["claude", "codex"]),
    ])));
    poll(&mut w, true);
    press_twice(&mut w, "cloud-computer-hearth-x7q9-claude-sign-out");
    let is_sign_out = |r: &Request| matches!(r, Request::SignOut { name, agent: CloudAgent::Claude } if name == "hearth-x7q9");
    assert_eq!(w.cloud.count(is_sign_out), 1);
    assert!(words(&w).contains("Signing out…"));
    press(&mut w, "cloud-computer-hearth-x7q9-codex-sign-out");
    assert_eq!(w.cloud.count(|r| matches!(r, Request::SignOut { .. })), 1);
    let before = w.woken.load(Ordering::SeqCst);
    w.cloud.last(is_sign_out).answer(Err(CloudComputerError::Other("Claude Code could not be signed out.".into())));
    assert!(w.woken.load(Ordering::SeqCst) > before);
    poll(&mut w, true);
    assert_eq!(w.cloud.count(is_computers), 2);
    assert!(words(&w).contains("Claude Code could not be signed out."));
}

/// With two computers listed, Delete on the second deletes that one, once, and never the first.
#[test]
fn delete_on_the_second_computer_listed_deletes_that_one_only() {
    let mut w = on(Some(SettingsPageId::Cloud));
    poll(&mut w, true);
    let mut kiln = reading("kiln-a1b2", "Shutdown", None, &[]);
    kiln.computer.repository = "acme/kiln".into();
    kiln.computer.display_name = "Locust".into();
    w.cloud.last(is_computers).answer(Ok(listing(vec![reading("hearth-x7q9", "Shutdown", None, &[]), kiln])));
    poll(&mut w, true);
    press(&mut w, "cloud-computer-kiln-a1b2-ask-delete");
    assert!(words(&w).contains("Delete kiln's cloud computer?"), "{}", words(&w));
    assert!(!words(&w).contains("Delete hearth's cloud computer?"));
    press_twice(&mut w, "cloud-computer-kiln-a1b2-delete");
    let asked: Vec<_> = w.cloud.requests().into_iter().filter(|r| matches!(r, Request::Remove(_))).collect();
    assert!(asked == [Request::Remove("kiln-a1b2".into())], "the one pressed, once");
}
