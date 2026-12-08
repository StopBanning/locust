//! `--startup-times` (round 33 Track B piece 1, Colin's ask 49). The round names the three times: "setup (process start
//! to the first `State`), first poll (the core's first read of the data folder), first frame drawn". The line's shape is
//! startup_times.rs's own doc. The recorder runs on ticks given here, never on the wall clock.
use super::*;
use std::time::Duration;

fn ms(n: f64) -> Duration {
    Duration::from_secs_f64(n / 1000.0)
}

/// A clock that moves one millisecond each time it is read.
fn ticks() -> impl FnMut() -> Duration {
    let mut at = 0_u64;
    move || {
        at += 1;
        Duration::from_millis(at)
    }
}

fn owned(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| (*arg).to_owned()).collect()
}

#[test]
fn the_flag_is_test_tooling_that_the_build_that_ships_refuses() {
    assert_eq!(tooling_flag(&owned(&["--startup-times"])), Some("--startup-times"));
}

#[test]
fn the_flag_times_the_persons_own_window_not_a_headless_one() {
    assert!(!headless_run(&owned(&["--startup-times"])), "a timed launch is the real window");
    assert!(headless_run(&owned(&["--startup-times", "--snap", "a.png"])), "a snapshot is still headless");
    assert!(headless_run(&owned(&["--scene", "empty"])));
    assert!(!headless_run(&owned(&[])));
}

#[test]
fn the_line_gives_the_three_times_then_the_parts_in_the_order_they_came() {
    let line = startup_times::line(&[
        ("shell_path", ms(3.0)),
        (startup_times::SETUP, ms(12.0)),
        ("window", ms(20.0)),
        (startup_times::FIRST_FRAME, ms(30.25)),
        (startup_times::FIRST_POLL, ms(40.5)),
    ]);
    assert_eq!(
        line,
        r#"locust-startup-times {"setup_ms":12.0,"first_poll_ms":40.5,"first_frame_ms":30.3,"parts":{"shell_path_ms":3.0,"window_ms":20.0}}"#
    );
}

#[test]
fn a_time_the_run_never_reached_is_null() {
    let line = startup_times::line(&[(startup_times::SETUP, ms(7.0))]);
    assert_eq!(line, r#"locust-startup-times {"setup_ms":7.0,"first_poll_ms":null,"first_frame_ms":null,"parts":{}}"#);
}

#[test]
fn only_the_first_time_of_each_mark_counts() {
    startup_times::begin(ticks());
    startup_times::mark("shell_path");
    startup_times::mark(startup_times::FIRST_POLL);
    startup_times::mark(startup_times::FIRST_POLL);
    let marks = startup_times::marks();
    startup_times::end();
    assert_eq!(marks, [("shell_path", ms(1.0)), (startup_times::FIRST_POLL, ms(2.0))]);
}

#[test]
fn nothing_is_kept_while_no_run_is_timed() {
    startup_times::end();
    startup_times::mark(startup_times::SETUP);
    assert!(startup_times::marks().is_empty());
    assert!(!startup_times::running());
}

#[test]
fn the_run_says_its_times_only_once_all_three_are_in() {
    startup_times::begin(ticks());
    let first = startup_times::frame_drawn();
    startup_times::mark(startup_times::SETUP);
    let second = startup_times::frame_drawn();
    startup_times::mark(startup_times::FIRST_POLL);
    let third = startup_times::frame_drawn();
    let marks = startup_times::marks();
    startup_times::end();
    assert_eq!((first, second, third), (false, false, true));
    assert_eq!(marks.iter().filter(|(name, _)| *name == startup_times::FIRST_FRAME).count(), 1, "the first frame, once");
}

#[test]
fn the_windows_setup_marks_the_first_state_set_up() {
    startup_times::begin(ticks());
    let mut s = State { demo: true, ..Default::default() };
    setup(&mut s, Arc::new(|| {}));
    let marks = startup_times::marks();
    startup_times::end();
    assert!(marks.iter().any(|(name, _)| *name == startup_times::SETUP), "setup is on the clock: {marks:?}");
}

#[test]
fn the_first_conversation_list_to_land_is_the_first_poll() {
    startup_times::begin(ticks());
    let mut s = State::default();
    let (landed, wait) = std::sync::mpsc::channel::<()>();
    s.recents.set_waker(Arc::new(move || {
        let _ = landed.send(());
    }));
    s.recents.request((), |()| {
        Ok(RecentBatch {
            rows: Vec::new(),
            summaries: HashMap::new(),
            workroom_messages: HashMap::new(),
            mission_owners: HashMap::new(),
            relay_hop_cap: locust_core::workspace_settings::DEFAULT_RELAY_HOP_CAP,
            local: true,
            total: None,
            damage: native::ListDamage::default(),
        })
    });
    wait.recv_timeout(Duration::from_secs(20)).expect("the list's answer came");
    let before = startup_times::marks();
    let mut tx = Tx::default();
    assert!(land_recent(&mut s, &mut tx, 0.0), "the list landed");
    let after = startup_times::marks();
    startup_times::end();
    assert!(!before.iter().any(|(name, _)| *name == startup_times::FIRST_POLL));
    assert!(after.iter().any(|(name, _)| *name == startup_times::FIRST_POLL), "landing the list is the first poll: {after:?}");
}

// case: the round's third time, "first frame drawn": the window's frame hook notes the first frame itself, and its
// quit comes once, on the frame that completes the three times, never on a later one.
#[test]
fn the_windows_drawn_frame_notes_the_first_frame_and_quits_once() {
    startup_times::begin(ticks());
    let mut said = false;
    startup_times::mark(startup_times::SETUP);
    assert!(!first_frame_completes(&mut said), "no first poll yet");
    assert!(startup_times::marks().iter().any(|(name, _)| *name == startup_times::FIRST_FRAME), "the drawn frame is noted");
    startup_times::mark(startup_times::FIRST_POLL);
    assert!(first_frame_completes(&mut said), "the frame after the first poll completes the three");
    assert!(!first_frame_completes(&mut said), "and only once");
    startup_times::end();
}

