//! The window builds its update service through updates.rs (`this_copys_update_service`, Electron's `updater:` in
//! main/index.ts), so the Mac self-updater is reachable from the app: switched off, the default, the service is
//! held back as no-feed and nothing is fetched, downloaded or replaced. It is built at launch, from the window's poll,
//! and on a copy with a feed it looks from then on.
use super::*;
use locust_core::updates::{
    AppUpdatePhase, HeldBack, NO_FEED_MESSAGE, NoFeedUpdater, SELF_UPDATE_FEED, SELF_UPDATE_SWITCH, UpdateServiceOptions, UpdaterLike,
    app_update_service, create_update_service,
};
use std::sync::Arc;

fn settle(rt: &mut rune::Runtime<State>) {
    for _ in 0..10 {
        rt.frame(0.016);
    }
}

/// Settings opened as the person opens it, on a copy that says it is `version`.
fn opened(version: &str, before: impl FnOnce(&mut State)) -> rune::Runtime<State> {
    assert!(std::env::var_os(SELF_UPDATE_SWITCH).is_none() && std::env::var_os(SELF_UPDATE_FEED).is_none(), "these tests run with the switch off");
    let mut s = State::default();
    s.home.current_version = version.to_owned();
    before(&mut s);
    let mut rt = rune::Runtime::new(s, |s, _| view(s, &Palette::new(true)), (1200.0, 5000.0), rune::Env::new(true, 1.0));
    rt.update(|s, _| {
        open(s);
        s.settings_panel.page = Some(SettingsPageId::App);
    });
    settle(&mut rt);
    rt
}

fn line(rt: &rune::Runtime<State>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some("settings-update-line") && !e.exiting).and_then(|e| e.text)
}

#[test]
fn opening_settings_builds_this_copys_update_service_off_by_default() {
    let rt = opened("0.790.0", |_| {});
    let svc = rt.state.settings_panel.update_service.clone().expect("Settings built the app's update service");
    let state = svc.state();
    assert_eq!(state.current_version, "0.790.0", "the service knows the version the window shows");
    assert_eq!(state.phase, AppUpdatePhase::Unsupported);
    assert_eq!(state.held_back, Some(HeldBack::NoFeed), "switched off, it is held back as no-feed");
    assert_eq!(rt.state.settings_panel.update, state, "the section shows the service's own state");
    assert_eq!(line(&rt).as_deref(), Some(NO_FEED_MESSAGE));
    // Off, Check now asks no updater anything: the service says the same after it.
    let _ = svc.check();
    assert_eq!(svc.state().phase, AppUpdatePhase::Unsupported);
    assert_eq!(svc.state().held_back, Some(HeldBack::NoFeed));
}

#[test]
fn a_copy_that_shows_no_version_gives_the_service_its_build_version() {
    let rt = opened("", |_| {});
    let svc = rt.state.settings_panel.update_service.clone().expect("Settings built the app's update service");
    assert_eq!(svc.state().current_version, env!("CARGO_PKG_VERSION"));
}

#[test]
fn a_service_already_there_is_kept_when_settings_opens_again() {
    let rt = opened("0.790.0", |s| {
        s.settings_panel.update_service = Some(app_update_service(None, |_| None::<NoFeedUpdater>, "9.9.9", Arc::new(|| 0), Arc::new(|_| {})));
    });
    let svc = rt.state.settings_panel.update_service.clone().expect("a service");
    assert_eq!(svc.state().current_version, "9.9.9", "the service already built was not replaced");
}

/// A window as `setup` leaves it, with a wake to give, on a copy with no feed.
fn launched() -> rune::Runtime<State> {
    assert!(std::env::var_os(SELF_UPDATE_SWITCH).is_none() && std::env::var_os(SELF_UPDATE_FEED).is_none(), "these tests run with the switch off");
    let s = State { send_waker: Some(Arc::new(|| {})), ..State::default() };
    // Settings is not on screen until it is opened.
    let draw: fn(&State, &mut rune::Cx<State>) -> El = |s, _| if s.settings_panel.page.is_some() { view(s, &Palette::new(true)) } else { col() };
    rune::Runtime::new(s, draw, (1200.0, 5000.0), rune::Env::new(true, 1.0))
}

#[test]
fn the_window_builds_its_update_service_at_launch_and_with_no_feed_it_sets_no_timer_and_says_the_same_in_settings() {
    let mut rt = launched();
    let woken = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let woken_in = woken.clone();
    rt.state.send_waker = Some(Arc::new(move || {
        woken_in.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }));
    rt.frame(0.0);
    assert!(rt.state.settings_panel.update_service.is_none());
    rt.update(|s, tx| {
        crate::poll(s, 0.0, tx);
    });
    let svc = rt.state.settings_panel.update_service.clone().expect("built at launch, with Settings never opened");
    assert_eq!(svc.state().current_version, env!("CARGO_PKG_VERSION"));
    assert_eq!(svc.state().held_back, Some(HeldBack::NoFeed));
    assert_eq!(svc.clock().waiting(), 0, "no feed, no timer");
    assert!(!rt.state.settings_panel.update_making.is_pending(), "and no job was started for it");

    rt.update(|s, _| {
        open(s);
        s.settings_panel.page = Some(SettingsPageId::App);
    });
    settle(&mut rt);
    assert_eq!(line(&rt).as_deref(), Some(NO_FEED_MESSAGE));
    assert_eq!(rt.state.settings_panel.update, svc.state());

    // Whatever the service comes to say wakes the window, so one at rest shows it.
    assert_eq!(woken.load(std::sync::atomic::Ordering::SeqCst), 0, "and until then it wakes nothing");
    let _ = svc.check();
    assert_eq!(woken.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[test]
fn nothing_is_built_before_the_first_frame_unless_the_window_starts_hidden() {
    // Frames are counted by thread, so this has one of its own.
    std::thread::spawn(|| {
        let mut s = State { send_waker: Some(Arc::new(|| {})), ..State::default() };
        assert_eq!(rune::commit_generation(), 0);
        launch_update_service(&mut s, &rune::Tx::default());
        assert!(s.settings_panel.update_service.is_none(), "the first frame comes first");
        let mut rt = launched();
        rt.frame(0.0);
        assert!(rune::commit_generation() > 0);
        launch_update_service(&mut s, &rune::Tx::default());
        assert!(s.settings_panel.update_service.is_some());
    })
    .join()
    .unwrap();
    std::thread::spawn(|| {
        let mut rt = launched();
        rt.set_live_visible(false);
        rt.update(|s, tx| {
            assert!(!tx.shown());
            launch_update_service(s, tx);
            assert!(s.settings_panel.update_service.is_some(), "a window that starts hidden has no first frame to wait for");
        });
    })
    .join()
    .unwrap();
}

#[test]
fn a_window_setup_has_not_wired_builds_no_update_service() {
    let mut rt = launched();
    rt.frame(0.0);
    rt.update(|s, tx| {
        s.send_waker = None;
        launch_update_service(s, tx);
        assert!(s.settings_panel.update_service.is_none());
    });
}

#[test]
fn a_copy_with_a_feed_makes_its_service_off_the_window_s_thread_once_and_starts_its_checks() {
    let made = Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut rt = launched();
    rt.frame(0.0);
    let make = |made: &Arc<std::sync::Mutex<Vec<(Option<String>, std::thread::ThreadId)>>>| {
        let made = made.clone();
        move |feed: Option<&str>| {
            made.lock().unwrap().push((feed.map(str::to_owned), std::thread::current().id()));
            create_update_service(UpdateServiceOptions {
                updater: Box::new(NoFeedUpdater::default()) as Box<dyn UpdaterLike>,
                current_version: "9.9.8".into(),
                supported: true,
                held_back: None,
                check_only: false,
                package_url: None,
                live_mission_count: Arc::new(|| 0),
                request_quit: Arc::new(|_| {}),
                on_state_change: None,
                every_build: false,
            })
        }
    };
    let feed = || Some("https://feed.test/r.json".to_owned());
    rt.update(|s, _| {
        build_update_service_with(s, feed(), make(&made));
        assert!(s.settings_panel.update_service.is_none(), "the window's thread does not wait for it");
        // Settings opened meanwhile does not make a second one.
        build_update_service_with(s, feed(), make(&made));
    });
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while rt.state.settings_panel.update_making.is_pending() {
        assert!(std::time::Instant::now() < limit, "the service was never made");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    rt.update(|s, tx| {
        crate::poll(s, 0.0, tx);
    });
    let svc = rt.state.settings_panel.update_service.clone().expect("the next poll takes it");
    assert_eq!(svc.state().current_version, "9.9.8");
    assert_eq!(svc.clock().waiting(), 2, "the look at launch and the hourly one are set");
    assert_eq!(rt.state.settings_panel.update, svc.state(), "and the window shows where it stands");
    let made = made.lock().unwrap();
    assert_eq!(made.len(), 1, "one service, however often it is asked for");
    assert_eq!(made[0].0.as_deref(), Some("https://feed.test/r.json"));
    assert_ne!(made[0].1, std::thread::current().id());
}
