use super::*;
use std::sync::mpsc;

#[test]
fn the_version_probe_keeps_stdout_delivered_after_the_child_exits() {
    let (tx, rx) = mpsc::channel();
    let mut reader = Some(tx);
    // The child has exited. Nothing has reached the channel yet. Give the pipe reader its last scheduling turn
    // when the probe enters its bounded drain, without sleeping, measuring time, or running a real agent.
    assert!(matches!(rx.try_recv(), Err(mpsc::TryRecvError::Empty)));
    let mut s = String::new();
    finish_version_stdout(&rx, &mut s, "Claude Code", || {
        if let Some(tx) = reader.take() {
            tx.send("2.1.334 (Claude Code)\n".to_owned()).unwrap();
        }
        Duration::ZERO
    })
    .unwrap();
    assert_eq!(parse(&s).unwrap().version, "2.1.334");
}

#[test]
fn a_pipe_that_stays_open_does_not_get_a_longer_version_deadline() {
    let (_holder, rx) = mpsc::channel();
    let mut s = String::new();
    let refused = finish_version_stdout(&rx, &mut s, "Claude Code", || Duration::ZERO).unwrap_err();
    assert_eq!(
        refused.to_string(),
        "Claude Code did not report its version within five seconds"
    );
}
