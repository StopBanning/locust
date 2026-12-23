//! One final receipt per process's quit. Waiting is bounded independently of
//! a worker stuck in a filesystem or connection, and its late answer cannot
//! turn a refused install into a successful one.
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

pub(crate) const MISSING: &str = "Locust did not receive its engine's final shutdown receipt. The update was not installed.";

enum State {
    Unasked,
    Pending,
    Finished(Result<(), String>),
}

pub(crate) struct QuitReceipt {
    state: Mutex<State>,
    ended: Condvar,
}

impl QuitReceipt {
    pub(crate) fn new() -> Self {
        Self { state: Mutex::new(State::Unasked), ended: Condvar::new() }
    }

    /// Only the first caller prepares work or starts a thread. Prepare
    /// synchronously closes admission/sets stop flags; the waits are in work.
    pub(crate) fn ask<W: FnOnce() -> Result<(), String> + Send + 'static>(
        self: &Arc<Self>,
        name: &str,
        prepare: impl FnOnce() -> W,
    ) {
        let mut state = crate::invariants::lock(&self.state);
        if !matches!(*state, State::Unasked) { return; }
        *state = State::Pending;
        let work = prepare();
        let receipt = self.clone();
        if std::thread::Builder::new().name(name.into()).spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
                .unwrap_or_else(|_| Err(MISSING.into()));
            let mut state = crate::invariants::lock(&receipt.state);
            if matches!(*state, State::Pending) {
                *state = State::Finished(result);
                receipt.ended.notify_all();
            }
        }).is_err() {
            *state = State::Finished(Err(MISSING.into()));
            self.ended.notify_all();
        }
    }

    pub(crate) fn wait(&self, limit: Duration) -> Result<(), String> {
        let state = crate::invariants::lock(&self.state);
        let (mut state, _) = self.ended.wait_timeout_while(state, limit, |s| matches!(s, State::Pending))
            .unwrap_or_else(|e| e.into_inner());
        if let State::Finished(result) = &*state { return result.clone(); }
        let result = Err(MISSING.into());
        if matches!(*state, State::Unasked) { return result; }
        // A lost or late response never becomes success. Subsequent quits
        // neither repeat the operation nor renew the wait's deadline.
        *state = State::Finished(result.clone());
        self.ended.notify_all();
        result
    }

    /// A fixture/legacy wait may run before a quit. Don't consume the future
    /// receipt just by checking whether anything is being written.
    pub(crate) fn asked(&self) -> bool {
        !matches!(*crate::invariants::lock(&self.state), State::Unasked)
    }
}
