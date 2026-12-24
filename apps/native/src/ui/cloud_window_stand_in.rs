//! A stand-in for the cloud computer's owner: it records each request and answers only when a test says, so every
//! test here can hold an answer as long as it likes. Nothing reaches GitHub, a browser or a cloud computer.
use super::{Answer, Make, Port};
use locust_core::cloud_service::{CloudServicePaths, Progress, Reply, Request};
use locust_core::cloud_turns::CloudComputerError;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// One request's answer, held until the test gives it.
#[derive(Default)]
pub(crate) struct Held {
    answer: Mutex<Option<Result<Reply, CloudComputerError>>>,
    progress: Mutex<Option<Progress>>,
    pub(crate) cancelled: AtomicBool,
}

impl Held {
    pub(crate) fn answer(&self, answer: Result<Reply, CloudComputerError>) {
        *self.answer.lock().unwrap() = Some(answer);
    }
    pub(crate) fn step(&self, progress: Progress) {
        *self.progress.lock().unwrap() = Some(progress);
    }
}

impl Answer for Held {
    fn poll(&self) -> Option<Result<Reply, CloudComputerError>> {
        self.answer.lock().unwrap().clone()
    }
    fn progress(&self) -> Option<Progress> {
        *self.progress.lock().unwrap()
    }
    fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }
}

#[derive(Default)]
pub(crate) struct StandIn {
    pub(crate) asked: Mutex<Vec<(Request, Arc<Held>)>>,
    pub(crate) closed: AtomicBool,
    pub(crate) blocked_dispatch: AtomicBool,
    /// How many times the window built an owner.
    pub(crate) built: AtomicUsize,
    /// Where it was told to keep receipts and turns.
    pub(crate) paths: Mutex<Option<(std::path::PathBuf, std::path::PathBuf, std::path::PathBuf)>>,
}

impl StandIn {
    pub(crate) fn make(self: &Arc<Self>) -> Make {
        let me = Arc::clone(self);
        Arc::new(move |paths: CloudServicePaths, _open| {
            me.built.fetch_add(1, Ordering::SeqCst);
            *me.paths.lock().unwrap() = Some((paths.receipt_file, paths.electron_turns, paths.native_turns));
            Arc::clone(&me) as Arc<dyn Port>
        })
    }

    /// The requests asked so far, in order.
    pub(crate) fn requests(&self) -> Vec<Request> {
        self.asked.lock().unwrap().iter().map(|(r, _)| r.clone()).collect()
    }

    /// The held answer of the last request that `matches`.
    pub(crate) fn last(&self, matches: impl Fn(&Request) -> bool) -> Arc<Held> {
        let asked = self.asked.lock().unwrap();
        let (_, held) = asked.iter().rev().find(|(r, _)| matches(r)).expect("that request was asked");
        Arc::clone(held)
    }

    pub(crate) fn count(&self, matches: impl Fn(&Request) -> bool) -> usize {
        self.asked.lock().unwrap().iter().filter(|(r, _)| matches(r)).count()
    }
}

impl Port for StandIn {
    fn dispatch_attached(&self) -> bool { !self.blocked_dispatch.load(Ordering::SeqCst) }
    fn ask(&self, request: Request) -> Result<Arc<dyn Answer>, String> {
        if self.closed.load(Ordering::SeqCst) {
            return Err("Locust is closing. That cloud request was not started.".into());
        }
        let held = Arc::new(Held::default());
        self.asked.lock().unwrap().push((request, Arc::clone(&held)));
        Ok(held)
    }
    fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
    }
}
