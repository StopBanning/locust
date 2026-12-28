//! What the app starts at launch (Electron main/index.ts: `setTimeout(() => updates.check(), 8_000)` and
//! `updates.startPeriodicChecks()`): real looks on a copy with a feed, and nothing at all on a copy without one.
use super::test_support::*;
use super::*;
use std::sync::atomic::AtomicUsize;
use std::time::{Duration, Instant};

fn until(what: &str, done: impl Fn() -> bool) {
    let limit = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < limit, "{what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_copy_with_a_feed_looks_on_real_time_soon_after_launch_and_then_again_and_again() {
    let updater = FakeUpdater::new();
    let service = create_update_service(default_options(updater.clone(), "0.366.0", true));
    let looking = service.keep_looking_with(5, 20, 20).expect("a copy with an updater keeps looking");
    until("the look at launch and two periodic ones", || updater.check_calls() >= 3);
    assert_eq!(service.state().phase, AppUpdatePhase::Current);
    // Stopped, nothing is left set, so the thread that waits on the clock has nothing to wait for.
    looking.stop();
    until("no timer is left", || service.clock().waiting() == 0);
}

#[test]
fn an_hour_on_the_clock_is_an_hour_however_many_looks_have_been() {
    let clock = UpdateClock::new();
    let rang = Arc::new(Mutex::new(Vec::new()));
    let started = Instant::now();
    fn ring(clock: &UpdateClock, rang: &Arc<Mutex<Vec<Duration>>>, started: Instant) {
        let (clock_in, rang_in) = (clock.clone(), Arc::clone(rang));
        clock.schedule_after(30, move || {
            rang_in.lock().unwrap().push(started.elapsed());
            if rang_in.lock().unwrap().len() < 4 {
                ring(&clock_in, &rang_in, started);
            }
        });
    }
    ring(&clock, &rang, started);
    clock.run_on_real_time();
    until("four timers, each set by the one before", || rang.lock().unwrap().len() == 4);
    for (n, at) in rang.lock().unwrap().iter().enumerate() {
        assert!(*at >= Duration::from_millis(30 * (n as u64 + 1)), "timer {n} rang early, after {at:?}");
    }
}

#[test]
fn it_looks_eight_seconds_after_launch_and_every_hour() {
    let updater = FakeUpdater::new();
    let service = create_update_service(default_options(updater.clone(), "0.366.0", true));
    let _looking = service.keep_looking().expect("a copy with an updater keeps looking");
    assert_eq!(service.clock().waiting(), 2, "the look at launch, and the first hourly one");
    // On by a virtual hour; the thread's own real seconds are far from the first look.
    service.advance_timers_by_ms(UPDATE_FIRST_CHECK_MS - 1);
    assert_eq!(updater.check_calls(), 0);
    service.advance_timers_by_ms(1);
    assert_eq!(updater.check_calls(), 1);
    service.advance_timers_by_ms(UPDATE_CHECK_EVERY_MS - UPDATE_FIRST_CHECK_MS);
    assert_eq!(updater.check_calls(), 2);
    assert_eq!(UPDATE_FIRST_CHECK_MS, 8_000);
}

#[test]
fn a_copy_with_no_feed_sets_no_timer_starts_no_thread_and_asks_nothing() {
    let polled = Arc::new(AtomicUsize::new(0));
    let polled_in = Arc::clone(&polled);
    let service = app_update_service(
        None,
        |_| -> Option<NoFeedUpdater> { panic!("no self-updater is made without a feed") },
        "0.883.0",
        Arc::new(move || {
            polled_in.fetch_add(1, Ordering::SeqCst);
            0
        }),
        Arc::new(|_| {}),
    );
    let before = service.state();
    // The clock's thread is only ever started with a timer set, and it is what hands back the `Some`.
    assert!(service.keep_looking().is_none());
    assert_eq!(service.clock().waiting(), 0, "no timer");
    service.advance_timers_by_ms(UPDATE_CHECK_EVERY_MS * 3);
    assert_eq!(polled.load(Ordering::SeqCst), 0);
    assert_eq!(service.state(), before);
    assert_eq!(update_control_line(Some(&service.state()), false), NO_FEED_MESSAGE);
}

#[test]
fn each_change_is_told_so_an_idle_window_can_be_woken() {
    let told = Arc::new(Mutex::new(Vec::new()));
    let told_in = Arc::clone(&told);
    let updater = FakeUpdater::new();
    let service = app_update_service_telling(
        Some("https://feed.test/r.json"),
        |_| Some(updater.clone()),
        Launch { updates_itself: true, lane: TESTER_LANE },
        "0.366.0",
        Arc::new(|| 0),
        Arc::new(|_| {}),
        Some(Arc::new(move |state: &AppUpdateState| told_in.lock().unwrap().push(state.phase))),
    );
    service.check();
    updater.emit("update-downloaded", Some(EventPayload::version("0.367.0")));
    assert_eq!(*told.lock().unwrap(), [AppUpdatePhase::Checking, AppUpdatePhase::Current, AppUpdatePhase::Ready]);
}

#[test]
fn keep_looking_keeps_checking_on_real_time_after_a_panicking_check() {
    struct PanickingFirstCheck {
        inner: FakeUpdater,
        calls: Arc<AtomicUsize>,
    }

    impl UpdaterLike for PanickingFirstCheck {
        fn auto_download(&self) -> bool {
            self.inner.auto_download()
        }
        fn set_auto_download(&mut self, value: bool) {
            self.inner.set_auto_download(value);
        }
        fn allow_prerelease(&self) -> bool {
            self.inner.allow_prerelease()
        }
        fn set_allow_prerelease(&mut self, value: bool) {
            self.inner.set_allow_prerelease(value);
        }
        fn auto_install_on_app_quit(&self) -> bool {
            self.inner.auto_install_on_app_quit()
        }
        fn set_auto_install_on_app_quit(&mut self, value: bool) {
            self.inner.set_auto_install_on_app_quit(value);
        }
        fn check_for_updates(&mut self) -> Result<Option<CheckForUpdatesResult>, String> {
            if self.calls.fetch_add(1, Ordering::SeqCst) == 0 {
                panic!("boom in initial update check");
            }
            self.inner.check_for_updates()
        }
        fn download_update(&mut self) -> Result<(), String> {
            self.inner.download_update()
        }
        fn quit_and_install(&mut self, is_silent: Option<bool>, is_force_run_after: Option<bool>) {
            self.inner.quit_and_install(is_silent, is_force_run_after);
        }
        fn on(&mut self, event: &str, listener: EventListener) {
            self.inner.on(event, listener);
        }
    }

    let inner = FakeUpdater::new();
    let updater = PanickingFirstCheck {
        inner: inner.clone(),
        calls: Arc::new(AtomicUsize::new(0)),
    };
    let live_calls = Arc::new(AtomicUsize::new(0));
    let live_calls_in = Arc::clone(&live_calls);
    let service = create_update_service(UpdateServiceOptions {
        updater,
        current_version: "0.366.0".to_owned(),
        supported: true,
        held_back: None,
        check_only: false,
        package_url: None,
        live_mission_count: Arc::new(move || {
            if live_calls_in.fetch_add(1, Ordering::SeqCst) == 0 {
                panic!("boom in live mission count");
            }
            0
        }),
        request_quit: Arc::new(|_| {}),
        on_state_change: None,
        every_build: false,
    });
    service.clock().schedule_after(2, || {
        panic!("boom in scheduled clock task");
    });
    let looking = service
        .keep_looking_with(5, 20, 20)
        .expect("a copy with an updater keeps looking");
    let deadline = Instant::now() + Duration::from_millis(800);
    while inner.check_calls() < 2 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    looking.stop();
    assert!(
        inner.check_calls() >= 2,
        "periodic update checks should keep running after panics (got {} successful checks)",
        inner.check_calls()
    );
    assert_eq!(service.state().phase, AppUpdatePhase::Current);
    until("no timer is left", || service.clock().waiting() == 0);
}
