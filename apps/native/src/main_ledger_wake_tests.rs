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
            }, false, Vec::new()))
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
