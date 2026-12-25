use super::*;
use chrono::{Local, TimeZone};
use rune::{Env, Runtime};
use std::{cell::Cell, path::PathBuf, rc::Rc};

#[derive(Default)]
struct Seen {
    visible: Cell<bool>,
    doors: RefCell<Vec<&'static str>>,
    mounts: Cell<usize>,
    tips: RefCell<Vec<String>>,
    menus: RefCell<Vec<Vec<MenuItem>>>,
    pick: RefCell<Option<Pick>>,
    badges: RefCell<Vec<String>>,
}

impl Window for Rc<Seen> {
    fn hide(&self) { self.visible.set(false); self.doors.borrow_mut().push("hide"); }
    fn visible(&self) -> bool { self.visible.get() }
    fn show(&self) { self.visible.set(true); self.doors.borrow_mut().push("show"); }
    fn focus(&self) { self.doors.borrow_mut().push("focus"); }
    fn quit(&self) { self.doors.borrow_mut().push("quit"); }
}

struct FakeTray(Rc<Seen>);

impl TrayHost for FakeTray {
    fn set_menu(&mut self, items: &[MenuItem]) { self.0.menus.borrow_mut().push(items.to_vec()); }
    fn set_tooltip(&mut self, line: &str) { self.0.tips.borrow_mut().push(line.to_owned()); }
}

impl Drop for FakeTray {
    fn drop(&mut self) { self.0.doors.borrow_mut().push("remove icon"); }
}

const FOLDER: &str = "locust-job117-tray";
fn clock() -> chrono::DateTime<Local> { Local.with_ymd_and_hms(2026, 10, 3, 7, 0, 0).single().unwrap() }

struct Rig {
    rt: Runtime<State>,
    seen: Rc<Seen>,
    wake: Receiver<()>,
    root: PathBuf,
}

impl Rig {
    fn new(keep_running: bool, working: bool, start_in_background: bool) -> Self {
        Self::with_setup(keep_running, working, start_in_background, setup)
    }

    fn with_setup(keep_running: bool, working: bool, start_in_background: bool, start: fn(&mut State, Waker)) -> Self {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!("{FOLDER}-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        std::fs::create_dir_all(store.root()).unwrap();
        locust_core::away::write_attention_mark(&store, "2026-10-02T08:00:00.000Z").unwrap();
        let created = Local.with_ymd_and_hms(2026, 10, 2, 8, 0, 0).single().unwrap().to_rfc3339();
        let routine = |name: &str, at: &str, paused: bool| serde_json::json!({
            // What every saved routine carries: a row without them is not read back (Electron routine-store.ts).
            "routineId": format!("rt_{}", at.replace(':', "_")), "teammateId": "codec", "steps": ["Read"], "runs": 0,
            "learnedFrom": [], "route": {"runtime": "codex", "mode": "ask"},
            "name": name, "schedule": {"kind":"daily","at":at}, "createdAt":created, "paused":paused,
        });
        let routines = [routine("Later", "10:00", false), routine("Paused", "07:30", true), routine("Morning digest", "08:00", false)];
        std::fs::write(store.root().join("routines.json"), serde_json::json!({"schemaVersion":1,"routines":routines}).to_string()).unwrap();

        let seen = Rc::new(Seen::default());
        seen.visible.set(!start_in_background);
        let door = seen.clone();
        let mut tray = WindowTray::new(seen.clone(), move |pick| {
            door.mounts.set(door.mounts.get() + 1);
            *door.pick.borrow_mut() = Some(pick);
            Ok(MenuBar::new(Box::new(FakeTray(door.clone()))))
        }, start_in_background);
        tray.now_local = clock;
        let badge = seen.clone();
        tray.set_badge = Box::new(move |label| badge.badges.borrow_mut().push(label.to_owned()));
        let mut s = State::default();
        crate::team_scene(&mut s);
        s.teammates[0].name = "Wren".into();
        s.teammates[1].name = "Sable".into();
        s.data = Some(store);
        // The scene is a demo, which asks no engine: this one has answered that nothing runs.
        s.engine_presentation = Some(std::sync::Arc::default());
        s.settings_panel.keep_running = keep_running;
        s.quit_guard.tray = Some(tray);
        s.flight = working.then(|| crate::Flight {
            teammate_id: s.teammates[0].id.clone(), conversation_id: None, header: None, after_tip: None, message: None,
        });
        s.draft.replace_text("Draft remains in this window");
        let mut rt = Runtime::new(s, crate::view, (1400.0, 900.0), Env::new(true, 1.0));
        rt.on_key = Some(crate::on_key);
        let (wake, receive) = mpsc::channel();
        start(&mut rt.state, std::sync::Arc::new(move || { let _ = wake.send(()); }));
        Self { rt, seen, wake: receive, root }
    }

    fn close(&mut self) {
        self.rt.update(|s, tx| assert!(close_requested(s, tx), "the native close request was handled"));
        crate::quit_guard_dialog::wait_for_close_test(&mut self.rt);
    }

    fn pick(&mut self, id: &str, now: f64) {
        (self.seen.pick.borrow().as_ref().unwrap())(id);
        self.pulse(now);
    }

    fn pulse(&mut self, now: f64) {
        self.rt.update_if(|s, tx| crate::poll(s, now, tx));
    }

    fn read(&mut self, now: f64) {
        // Discard wakes from the click/hide, then run the real app poll and its off-frame read.
        while self.wake.try_recv().is_ok() {}
        self.pulse(now);
        self.wake.recv_timeout(Duration::from_secs(10)).expect("hidden tray poll did not run the scheduled read");
        self.pulse(now);
    }

    fn last_label(&self) -> Option<String> { self.seen.tips.borrow().last().cloned() }
}

impl Drop for Rig {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.root); }
}

// Electron: apps/desktop/src/main/quit-guard.test.ts:46.
// case: a window set to keep running hides to the tray without asking, and the menu names the next routine
#[test]
fn a_window_set_to_keep_running_hides_and_the_real_tray_beat_names_the_next_routine() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    for working in [true, false] {
        let mut rig = Rig::new(true, working, false);
        rig.close();
        assert!(!rig.seen.visible.get(), "the accepted close hides the retained window");
        assert_eq!(rig.seen.mounts.get(), 1, "the main close mounts the tray once");
        assert!(rig.rt.state.quit_guard.kept_in_background && !rig.rt.state.quit_guard.open, "without the quit question");
        assert!(!rig.rt.state.quit_guard.quit_requested && rig.rt.state.flight.is_some() == working, "the runtime is not torn down");
        rig.read(0.0);
        assert_eq!(*rig.seen.menus.borrow().last().unwrap(), [
            MenuItem { id: OPEN, label: "Open Locust".into(), enabled: true },
            MenuItem { id: DUE, label: "Next: Morning digest at 8:00 AM".into(), enabled: false },
            MenuItem { id: QUIT, label: "Quit".into(), enabled: true },
        ], "the tray names the soonest scheduled routine, disabled, between Open and Quit");
        rig.pick(DUE, 0.0);
        assert!(!rig.seen.visible.get() && !rig.rt.state.quit_guard.quit_requested, "the due line does nothing");
        rig.pick(OPEN, 0.0);
        assert_eq!(*rig.seen.doors.borrow(), ["hide", "remove icon", "show", "focus"], "Open removes the icon before showing and focusing");
        assert!(!rig.rt.state.quit_guard.kept_in_background);
        assert_eq!(rig.rt.state.draft.text, "Draft remains in this window");
        rig.close();
        rig.pick(QUIT, 0.0);
        assert_eq!(&rig.seen.doors.borrow()[4..], ["hide", "remove icon", "quit"], "Quit removes the icon and quits once");
        assert!(rig.rt.state.quit_guard.confirmed && rig.rt.state.quit_guard.quit_requested);
    }

    let mut rig = Rig::new(false, true, false);
    rig.close();
    assert!(rig.seen.visible.get() && rig.rt.state.quit_guard.open, "when it is not set to keep running, active work still asks");
    assert_eq!(rig.seen.mounts.get(), 0);
    let mut rig = Rig::new(true, true, false);
    rig.rt.state.quit_guard.quit_requested = true;
    rig.close();
    assert!(rig.seen.visible.get() && !rig.rt.state.quit_guard.open, "an app quit bypasses hide and the question");
    assert_eq!(rig.seen.mounts.get(), 0);
}

// Electron main/index.ts:11497-11499: on a Mac the last window closing does not quit the app, so a routine due later
// still runs. Only a quit (Command-Q, the menu, the updater) ends it.
#[test]
fn closing_a_quiet_window_leaves_locust_in_the_dock_and_only_a_quit_ends_it() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    let command = |letter: char| rune::KeyEvent {
        key: rune::Key::Command(letter), mods: rune::Mods { cmd: true, ..Default::default() },
    };
    for by_key in [false, true] {
        let mut rig = Rig::new(false, false, false);
        let mark = |rig: &Rig| std::fs::read_to_string(rig.rt.state.data.as_ref().unwrap().root().join(locust_core::away::AWAY_FILE)).unwrap();
        let before = mark(&rig);
        if by_key { rig.rt.key(command('w')); crate::quit_guard_dialog::wait_for_close_test(&mut rig.rt); rig.rt.frame(0.0); } else { rig.close(); }
        assert!(!rig.seen.visible.get(), "the window goes, by_key={by_key}");
        assert_eq!(*rig.seen.doors.borrow(), ["hide"], "hidden, not quit");
        assert_eq!(rig.seen.mounts.get(), 0, "Keep running is off: no menu bar icon");
        assert!(!rig.rt.state.quit_guard.quit_requested && !rig.rt.state.quit_guard.open, "nothing asked and nothing torn down");
        assert_ne!(mark(&rig), before, "the visit that just ended is remembered");
        rig.wake.try_recv().expect("the hidden window's work goes on");
        assert_eq!(rig.rt.state.draft.text, "Draft remains in this window");
        rig.rt.update(|s, tx| assert!(!reopen(s, false, tx), "the Dock icon uses the system's own way back to the window"));
        assert!(!rig.rt.state.quit_guard.kept_in_background);
    }
    let mut rig = Rig::new(false, false, false);
    rig.rt.key(command('q'));
    crate::quit_guard_dialog::wait_for_close_test(&mut rig.rt);
    rig.rt.frame(0.0);
    assert!(rig.rt.state.quit_guard.quit_requested, "Command-Q quits");
    let mut rig = Rig::new(false, false, false);
    rig.rt.state.quit_guard.quit_requested = true;
    rig.close();
    assert!(rig.seen.visible.get(), "a quit under way is not turned into a hidden window");
}

// This is the live-window companion to the existing named quit-guard.test.ts:54 cases in
// quit_guard_tray_parity_tests.rs (including 2 named owners and anonymous live runs).
#[test]
fn the_window_tray_uses_the_live_owner_and_updates_to_nobody_without_rebuilding_the_menu() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    let mut rig = Rig::new(true, true, false);
    rig.close();
    rig.read(0.0);
    assert_eq!(rig.last_label().as_deref(), Some("Locust: Wren is working."), "the tray reports the live flight owner");
    let menus = rig.seen.menus.borrow().len();

    rig.rt.state.flight.as_mut().unwrap().teammate_id = rig.rt.state.teammates[1].id.clone();
    rig.read(5.0);
    assert_eq!(rig.last_label().as_deref(), Some("Locust: Sable is working."));

    rig.rt.state.flight = None;
    rig.pulse(9.999);
    assert_eq!(rig.last_label().as_deref(), Some("Locust: Sable is working."), "before the five-second beat, the old tooltip still stands");
    rig.read(10.0);
    assert_eq!(rig.last_label().as_deref(), Some("Locust: nobody is working. Click to open."));
    assert_eq!(rig.seen.menus.borrow().len(), menus, "unchanged labels did not replace an open menu");

    // Changing the saved routines is visible on the next beat, without reopening the window.
    let path = rig.rt.state.data.as_ref().unwrap().root().join("routines.json");
    std::fs::write(path, r#"{"schemaVersion":1,"routines":[]}"#).unwrap();
    rig.read(15.0);
    assert_eq!(rig.seen.menus.borrow().last().unwrap()[1].label, "No routine due");
}

#[test]
fn background_launch_and_dock_reopen_use_one_retained_window() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    let mut rig = Rig::new(false, false, true);
    assert_eq!(rig.seen.mounts.get(), 1, "background startup creates the tray without opening a window");
    assert!(!rig.seen.visible.get());
    let mark = std::fs::read_to_string(rig.rt.state.data.as_ref().unwrap().root().join(locust_core::away::AWAY_FILE)).unwrap();
    assert!(mark.contains("2026-10-02T08:00:00.000Z"), "starting without a window did not mark the away receipt as seen");
    rig.read(0.0);
    rig.rt.update(|s, tx| assert!(reopen(s, false, tx), "Dock activation reopens the hidden window"));
    assert_eq!(*rig.seen.doors.borrow(), ["hide", "remove icon", "show", "focus"]);
    rig.rt.update(|s, tx| assert!(!reopen(s, true, tx), "an already visible window uses the system default"));
}


// case: apps/desktop/src/main/index.ts:11500–11505 mounts the tray for background launch.
// The normal app's AppSpec uses crate::setup; only the AppKit host is replaced.
#[test]
fn app_setup_mounts_and_hides_the_background_window_and_wakes_on_a_tray_press() {
    // Real setup registers a process-wide engine wake. Keep it out of other window tests.
    const CHILD: &str = "LOCUST_TEST_TRAY_APP_SETUP_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let run = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "menu_bar::window::tests::app_setup_mounts_and_hides_the_background_window_and_wakes_on_a_tray_press", "--nocapture"])
            .env(CHILD, "1")
            .output().unwrap();
        assert!(run.status.success(), "app setup in isolated window: {}\n{}",
            String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr));
        return;
    }
    let _engine = locust_core::native::hooks::no_saved_rules();
    let mut rig = Rig::with_setup(false, false, true, crate::setup);
    assert_eq!(rig.seen.mounts.get(), 1, "app startup must mount the background tray");
    assert_eq!(*rig.seen.doors.borrow(), ["hide"], "setup leaves the window hidden");
    assert!(!rig.seen.visible.get() && rig.rt.state.quit_guard.kept_in_background);
    rig.read(0.0);
    assert_eq!(rig.last_label().as_deref(), Some("Locust: nobody is working. Click to open."));
    while rig.wake.try_recv().is_ok() {}
    (rig.seen.pick.borrow().as_ref().unwrap())(OPEN);
    rig.wake.try_recv().expect("the menu callback wakes the app before the poll");
    assert!(!rig.seen.visible.get(), "the callback queues rather than opening from the host thread");
    rig.pulse(0.0);
    assert_eq!(*rig.seen.doors.borrow(), ["hide", "remove icon", "show", "focus"]);
}

// case: apps/desktop/src/main/index.ts:11375–11398 updates the tooltip independently of the routines read.
#[test]
fn a_failed_routine_read_still_updates_the_tray_tooltip_at_the_next_poll() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    let mut rig = Rig::new(true, true, false);
    rig.close();
    rig.read(0.0);
    assert_eq!(rig.last_label().as_deref(), Some("Locust: Wren is working."));
    let menu = rig.seen.menus.borrow().clone();

    let store = rig.rt.state.data.as_ref().unwrap();
    std::fs::write(store.root().join("routines.json"), "{").unwrap();
    assert!(locust_core::routines::list(store).is_err(), "the saved routines are unreadable");
    rig.rt.state.flight.as_mut().unwrap().teammate_id = rig.rt.state.teammates[1].id.clone();
    rig.read(5.0);
    assert_eq!(*rig.seen.tips.borrow(), ["Locust: Wren is working.", "Locust: Sable is working."],
        "failed routines must not suppress the new owner tooltip");
    assert_eq!(*rig.seen.menus.borrow(), menu, "a failed routine read leaves the built menu alone");
}

// Electron App.tsx:8684–8687 sends the full Needs You count, including non-conversation items.
// main/index.ts:11245–11252 paints that count and uses an empty label for zero.
#[test]
fn dock_badge_tracks_needs_you_changes_and_clears_on_quit() {
    let mut rig = Rig::new(false, false, false);
    let s = &mut rig.rt.state;
    sync_badge(s);
    assert!(rig.seen.badges.borrow().is_empty());

    s.people_panel.memories = serde_json::json!({"memories": [{"status": "proposed"}, {"status": "proposed"}]});
    assert!(close_to_dock(s));
    sync_badge(s);
    sync_badge(s);
    assert_eq!(*rig.seen.badges.borrow(), ["1"], "two proposals form one Needs You row, even while hidden");

    s.people_panel.memories = serde_json::Value::Null;
    sync_badge(s);
    s.people_panel.memories = serde_json::json!({"memories": [{"status": "proposed"}]});
    sync_badge(s);
    dispose(s);
    assert_eq!(*rig.seen.badges.borrow(), ["1", "", "1", ""]);
}

// The window's own beat paints it, not only a call of `sync_badge` (App.tsx:8684–8687 runs on every change).
#[test]
fn the_windows_beat_paints_the_dock_badge() {
    let mut rig = Rig::new(false, false, false);
    rig.pulse(1.0); // the first beat reads the saved memories, none here
    rig.rt.state.people_panel.memories = serde_json::json!({"memories": [{"status": "proposed"}]});
    rig.rt.state.demo = false; // the scene is a demo, and a demo's beat ends early
    rig.pulse(1.05);
    assert_eq!(rig.seen.badges.borrow().last().map(String::as_str), Some("1"));
}

// Electron App.tsx:8684–8687 chooses the first conversation wait, and main/index.ts:11508–11516
// opens it whether or not the window needs restoring.
#[test]
fn dock_reopen_opens_the_first_waiting_conversation_from_a_visible_or_hidden_window() {
    for hidden in [false, true] {
        let mut rig = Rig::new(false, false, false);
        rig.rt.state.demo = true;
        rig.rt.state.people_panel.memories = serde_json::json!({"memories": [{"status": "proposed"}]});
        rig.rt.update(|s, tx| assert!(!reopen(s, true, tx), "memory alone leaves the current page alone"));
        let card = |mission: &str| locust_core::approval::Request {
            approval_id: format!("approval-{mission}"), mission_id: mission.into(), runtime: "codex".into(),
            kind: locust_core::approval::Kind::Command, summary: "Check storage".into(), detail: String::new(),
            cwd: None, requested_at: String::new(), always_covers: None, always_key: None,
            data_sent_says: None, reversible_says: None, patch: None, claude_input: None, skippable: false,
            answer_in: None, questions: Vec::new(),
        };
        rig.rt.state.pending_approvals = vec![card("first"), card("second")];
        rig.rt.state.recent = ["first", "second"].map(|id| crate::ConversationRow {
            id: id.into(), title: id.into(), teammate: "Wren".into(), state: "running".into(),
            started_by: "native".into(), updated: "2026-11-10T08:00:00Z".into(),
        }).into();
        rig.rt.update(|s, tx| {
            if hidden { assert!(close_to_dock(s)); }
            assert_eq!(reopen(s, !hidden, tx), hidden);
        });
        assert!(rig.seen.visible.get());
        assert_eq!(crate::selected_conversation(&rig.rt.state).and_then(|(_, conv)| conv.conversation_id.as_deref()), Some("first"));
        rig.rt.state.draft.replace_text("A reply in progress");
        rig.rt.update(|s, tx| assert!(!reopen(s, true, tx)));
        assert_eq!(rig.rt.state.draft.text, "A reply in progress");
    }
}

#[test]
fn job229_a_focus_only_notification_reopens_hidden_window_without_changing_conversation() {
    let mut rig = Box::new(Rig::new(false,false,true));
    let selected = rig.rt.state.selected;
    assert!(!rig.seen.visible.get());
    rig.rt.update(|s, tx| {
        assert!(crate::open_pressed_notification(s, tx, Some(String::new())));
    });
    assert!(rig.seen.visible.get());
    assert!(rig.seen.doors.borrow().ends_with(&["remove icon","show","focus"]));
    assert_eq!(rig.rt.state.selected, selected);
    assert!(rig.rt.state.open_when_listed.is_none());
}

#[test]
fn job229_a_waiting_update_is_offered_and_a_tray_pick_uses_the_checked_install_worker() {
    use locust_core::updates::{AppUpdatePhase, AppUpdateState, UpdateServiceOptions, UpdaterLike, NoFeedUpdater, create_update_service, NOT_READY_MESSAGE, RESTART_AND_INSTALL};
    let mut rig = Box::new(Rig::new(true,false,true));
    // No real updater is constructed: the fake unsupported service refuses
    // a stale cached Ready display when the real request arrives on its worker.
    let service = create_update_service(UpdateServiceOptions {
        updater: Box::new(NoFeedUpdater::default()) as Box<dyn UpdaterLike>,
        current_version: "0.1.0".into(), supported: false, held_back: None,
        check_only: false, package_url: None, live_mission_count: std::sync::Arc::new(||0),
        request_quit: std::sync::Arc::new(|_| panic!("a refused install cannot quit")),
        on_state_change: None, every_build: false,
    });
    rig.rt.state.settings_panel.update_service = Some(service);
    rig.rt.state.settings_panel.update = AppUpdateState {phase:AppUpdatePhase::Ready,..Default::default()};
    // Only the tray poll: the subsequent app update receipt has not landed yet.
    rig.rt.update(|s,tx| {poll(s,0.0,tx);});
    assert!(rig.seen.menus.borrow().last().unwrap().iter().any(|i|i.id==INSTALL && i.label==RESTART_AND_INSTALL && i.enabled));
    // A queued old menu callback cannot install while an existing request
    // is pending, even if it bypassed the OS's disabled control.
    rig.rt.state.settings_panel.install_pending = true;
    (rig.seen.pick.borrow().as_ref().unwrap())(INSTALL);
    rig.rt.update(|s,tx| {poll(s,0.0,tx);});
    assert!(!rig.seen.visible.get());
    assert!(rig.seen.menus.borrow().last().unwrap().iter().all(|i|i.id!=INSTALL));
    rig.rt.state.settings_panel.install_pending = false;
    rig.rt.update(|s,tx| {poll(s,0.0,tx);});
    (rig.seen.pick.borrow().as_ref().unwrap())(INSTALL);
    rig.rt.update(|s,tx| {poll(s,0.0,tx);});
    assert!(rig.seen.visible.get());
    assert!(rig.rt.state.settings_panel.install_pending);
    rig.rt.update(crate::update_banner::finish_install_test);
    assert!(!rig.rt.state.quit_guard.quit_requested);
    assert_eq!(rig.rt.state.settings_panel.update_refusal.as_deref(), Some(NOT_READY_MESSAGE), "the existing update worker returns its refusal on General");
}
