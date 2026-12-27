use super::*;

fn short_child() -> OwnedChild {
    spawn(Command::new("sh").args(["-c","exit 0"]),Stdio::null(),Stdio::null()).unwrap()
}

// case: packages/runtime-adapters/src/process-runner.ts:968-988
#[test]
fn a_live_child_remains_watchable_when_a_nonblocking_reap_has_no_status() {
    let mut child=spawn(Command::new("sh").args(["-c","read -r _ || :"]),Stdio::piped(),Stdio::null()).unwrap();
    let control = Arc::new(Control::default());
    assert!(control.try_wait(&mut child).unwrap().is_none());
    // The callback records one force without sending any signal, even under mutation.
    let signals = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let calls = signals.clone();
    control.cancel_at(Instant::now());
    control.watch_with(child.id(), move |_| { calls.fetch_add(1, Ordering::Relaxed); }).join().unwrap();
    // Always clean up the fixture before asserting about the call.
    drop(child.stdin.take());
    assert!(child.wait().unwrap().success());
    assert_eq!(signals.load(Ordering::Relaxed), 1, "a pending wait must not disarm the actual deadline");
    assert!(control.forced());
}

// case: packages/runtime-adapters/src/process-runner.ts:899-903,968-978
#[test]
fn no_foreground_stop_signal_is_sent_after_a_confirmed_reap() {
    let mut child = short_child();
    assert!(child.wait().unwrap().success());
    let control = Control::default();
    assert!(control.try_wait(&mut child).unwrap().is_some());
    let mut signals = 0;
    control.signal_if_live(child.id(), |_| signals += 1);
    assert_eq!(signals, 0, "an already reaped child cannot receive a foreground signal");
}

// case: packages/runtime-adapters/src/process-runner.ts:888-901,976-988
#[test]
fn closing_a_previously_reaped_child_does_not_signal_its_group() {
    let mut child = short_child();
    // std::process caches a wait result; close_and_reap must recognize it even without a prior poll.
    assert!(child.wait().unwrap().success());
    let control = Arc::new(Control::default());
    let mut signals = 0;
    control.close_and_reap_with(&mut child, |_| signals += 1);
    assert_eq!(signals, 0, "closing a reaped child must not signal its former group");
    assert!(crate::invariants::lock(&control.state).closed);
}
