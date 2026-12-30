use super::*;

#[test]
fn ledger_worker_results_share_the_next_minute_wake() {
    // A minute rolls over 30 seconds into this window's clock.
    let wall = 1_800_000_000.0 - 30.0;
    LABEL_WALL_BASE.with(|base| base.set(Some(wall)));
    let mut s = messages::tests_live_state();
    s.demo = true;
    let pane = s.ledger.as_mut().unwrap();
    pane.snapshot.running = false;
    pane.due = f64::INFINITY;
    let (wake, woke) = std::sync::mpsc::channel();
    s.ledger_job.set_waker(Arc::new(move || { let _ = wake.send(()); }));
    let mut rt = rune::Runtime::new(s, |_, _| rune::el(), (100.0, 100.0), rune::Env::new(true, 1.0));
    rt.poll = Some(ledger_tick);
    rt.frame(0.0);
    assert!(rt.wake_deadline().is_none(), "a pane without a started label needs no minute wake");

    for _ in 0..5 {
        rt.state.ledger_job.request((), |()| {
            Ok((ledger::Session::new(std::path::PathBuf::new(), "m_1".into()), ledger::Snapshot {
                started_at: "2026-11-27T05:00:00Z".into(),
                started_label: Some("Started 1 min ago".into()),
                ..Default::default()
            }.into(), false, Vec::new()))
        });
        woke.recv_timeout(Duration::from_secs(20)).expect("the ledger worker landed");
        rt.frame(0.1);
        let next = rt.wake_deadline().expect("the first ledger result arms the minute wake");
        assert!((30.0..31.0).contains(&next), "next minute wake at {next:.3} s");
    }

    rt.frame(30.1 - 0.5);
    let next = rt.wake_deadline().expect("the label keeps refreshing once a minute");
    assert!((90.0..91.0).contains(&next), "a late ledger wake remained at {next:.3} s");
    assert_eq!(
        rt.state.ledger.as_ref().unwrap().snapshot.started_label_minute,
        ((wall + 30.1) as i64).div_euclid(60)
    );
}

/// A record that could not be read once says nothing about its turn, which is still there to stop.
#[test]
fn one_failed_read_leaves_a_running_turn_its_stop() {
    for running in [true, false] {
        let mut s = messages::tests_live_state();
        s.demo = true;
        let pane = s.ledger.as_mut().unwrap();
        pane.snapshot.running = running;
        pane.due = f64::INFINITY;
        pane.conversation.conversation_id = Some("m_1".into());
        s.flight = Some(Flight { teammate_id: pane.header.id.clone(), conversation_id: Some("m_1".into()), header: None, after_tip: None, message: None });
        let (wake, woke) = std::sync::mpsc::channel();
        s.ledger_job.set_waker(Arc::new(move || { let _ = wake.send(()); }));
        let mut rt = rune::Runtime::new(s, |_, _| rune::el(), (100.0, 100.0), rune::Env::new(true, 1.0));
        rt.poll = Some(ledger_tick);
        rt.frame(0.0);
        rt.state.ledger_job.request((), |()| {
            Err(Box::new((ledger::Session::new(std::path::PathBuf::new(), "m_1".into()), "Could not be read.".to_string())))
        });
        woke.recv_timeout(Duration::from_secs(20)).expect("the ledger worker landed");
        rt.frame(0.1);
        assert_eq!(rt.state.status, "Could not be read.");
        assert_eq!(rt.state.flight.is_some(), running);
    }
}

/// Home's usage check now lands from a worker (speed-5): the window's setup must arm its wake, or the AT LIMIT tags
/// appear only when something else happens to redraw the window.
#[test]
fn the_window_wakes_when_the_usage_check_lands() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let mut s = State { demo: true, ..Default::default() };
    let woken = Arc::new(AtomicUsize::new(0));
    let count = woken.clone();
    setup(&mut s, Arc::new(move || {
        count.fetch_add(1, Ordering::SeqCst);
    }));
    let before = woken.load(Ordering::SeqCst);
    s.limits_job.request((), |()| HashMap::from([("codex".to_string(), "at its limit".to_string())]));
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while woken.load(Ordering::SeqCst) == before && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(woken.load(Ordering::SeqCst) > before, "the window was never woken when the usage check landed");
    assert!(take_limits(&mut s), "the landed check is applied");
    assert!(s.limited_runtimes.contains_key("codex"));
}

/// A usage check that lands after a limit's reset time has passed does not mark that agent AT LIMIT: the worker read
/// the ledger before the reset, and the window applies it later (speed-5).
#[test]
fn a_landed_usage_check_drops_limits_whose_reset_time_has_passed() {
    let mut s = State { demo: true, ..Default::default() };
    let (wake, woke) = std::sync::mpsc::channel();
    s.limits_job.set_waker(Arc::new(move || { let _ = wake.send(()); }));
    s.limits_job.request((), |()| {
        HashMap::from([
            ("antigravity".to_string(), "Antigravity's quota is used up · resets 2020-11-22T05:28:22Z".to_string()),
            ("codex".to_string(), "You've hit your usage limit · resets 2999-01-01T00:00:00Z".to_string()),
        ])
    });
    woke.recv_timeout(Duration::from_secs(10)).expect("the usage check landed");
    assert!(take_limits(&mut s));
    assert!(!s.limited_runtimes.contains_key("antigravity"), "a limit that reset in 2020 is lifted");
    assert!(s.limited_runtimes.contains_key("codex"), "a limit still in force stays");
}

/// A turn that failed at once is over when it is first read. Its record still says whether the plan ran out.
#[test]
fn a_turn_first_read_when_it_is_over_is_asked_about_its_plan() {
    let dir = std::env::temp_dir().join(format!("locust-over-at-once-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()));
    let store = locust_core::store::Store::new(dir.join("native"), dir.join("electron")).unwrap();
    let _hook = locust_core::native::hooks::install(store.clone(), None);
    let mut s = messages::tests_live_state();
    s.demo = true;
    s.data = Some(store);
    let pane = s.ledger.as_mut().unwrap();
    (pane.snapshot.running, pane.snapshot.tip, pane.due) = (false, "m_1".into(), f64::INFINITY);
    pane.conversation.conversation_id = Some("m_1".into());
    let (wake, woke) = std::sync::mpsc::channel();
    s.ledger_job.set_waker(Arc::new(move || { let _ = wake.send(()); }));
    let mut rt = rune::Runtime::new(s, |_, _| rune::el(), (100.0, 100.0), rune::Env::new(true, 1.0));
    rt.poll = Some(ledger_tick);
    rt.frame(0.0);
    for (tip, asked) in [("m_1", false), ("m_2", true)] {
        rt.state.ledger_job.request((), move |()| Ok((ledger::Session::new(std::path::PathBuf::new(), "m_1".into()),
            ledger::Snapshot { tip: tip.into(), failed: true, ..Default::default() }.into(), false, Vec::new())));
        woke.recv_timeout(Duration::from_secs(20)).expect("the read landed");
        rt.frame(0.1);
        rt.state.ledger.as_mut().unwrap().due = f64::INFINITY;
        assert_eq!(rt.state.ended_turns.contains(&tip.to_owned()), asked, "{tip}");
    }
    let _ = std::fs::remove_dir_all(dir);
}
