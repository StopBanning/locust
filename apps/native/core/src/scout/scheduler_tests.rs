//! The real timer thread (scheduler.rs `RealScheduler`). Scout's other tests run on the virtual clock, which has no
//! lock, so these are the only ones that run a callback on the real thread.

use super::scheduler::{RealScheduler, ScoutScheduler};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Weak};
use std::time::Duration;

const PATIENCE: Duration = Duration::from_secs(5);

/// A scheduler whose thread may be stuck is never dropped: dropping it waits for that thread, and the test would hang
/// instead of failing.
fn fail_without_waiting(scheduler: Arc<RealScheduler>, why: &str) -> ! {
    std::mem::forget(scheduler);
    panic!("{why}");
}

#[test]
fn a_repeating_job_may_ask_for_a_later_one() {
    // Scout's repeating look asks for a later look while the person is busy (scout.rs `due`).
    let scheduler = RealScheduler::new();
    let me: Weak<RealScheduler> = Arc::downgrade(&scheduler);
    let (tx, rx) = mpsc::channel();
    scheduler.schedule(
        20,
        Box::new(move || {
            if let Some(me) = me.upgrade() {
                let tx = tx.clone();
                me.later(
                    1,
                    Box::new(move || {
                        let _ = tx.send(());
                    }),
                );
            }
        }),
    );
    if rx.recv_timeout(PATIENCE).is_err() {
        fail_without_waiting(
            scheduler,
            "the later job asked for by a repeating job never ran",
        );
    }
    scheduler.shutdown();
}

#[test]
fn a_repeating_job_that_clears_itself_runs_once() {
    let scheduler = RealScheduler::new();
    let me: Weak<RealScheduler> = Arc::downgrade(&scheduler);
    let own = Arc::new(AtomicU64::new(0));
    let runs = Arc::new(AtomicUsize::new(0));
    let (tx, rx) = mpsc::channel();
    let (own_in, runs_in) = (own.clone(), runs.clone());
    let handle = scheduler.schedule(
        50,
        Box::new(move || {
            runs_in.fetch_add(1, Ordering::SeqCst);
            if let Some(me) = me.upgrade() {
                me.clear(own_in.load(Ordering::SeqCst));
            }
            let _ = tx.send(());
        }),
    );
    own.store(handle, Ordering::SeqCst);
    if rx.recv_timeout(PATIENCE).is_err() {
        fail_without_waiting(
            scheduler,
            "a repeating job that clears itself never finished its run",
        );
    }
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        runs.load(Ordering::SeqCst),
        1,
        "a job cleared while it ran came back"
    );
    scheduler.shutdown();
}

#[test]
fn a_repeating_job_keeps_repeating() {
    let scheduler = RealScheduler::new();
    let (tx, rx) = mpsc::channel();
    scheduler.schedule(
        10,
        Box::new(move || {
            let _ = tx.send(());
        }),
    );
    for run in 1..=3 {
        if rx.recv_timeout(PATIENCE).is_err() {
            fail_without_waiting(
                scheduler,
                &format!("run {run} of a repeating job never came"),
            );
        }
    }
    scheduler.shutdown();
}
