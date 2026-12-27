//! The window's direct desktop presses are answered on an owned worker:
//! ShellExecute may wait on a handler's COM activation. No idle timer,
//! no queued press is silently replaced by a newer one.
use super::*;
use std::collections::VecDeque;
type Work = Box<dyn FnOnce() -> Result<(), String> + Send>;
type Land = Box<dyn FnOnce(&mut State, Result<(), String>) + Send>;
struct Request { work: Work, land: Land }
type Receipt = (Land, Result<(), String>);

pub(super) struct Lane {
    pending: Latest<Receipt>,
    active: bool,
    queued: VecDeque<Request>,
}
impl Default for Lane {
    fn default() -> Self {
        Self { pending: Latest::default().own_workers(), active: false, queued: VecDeque::new() }
    }
}
pub(super) fn setup(s: &State, waker: Waker) { s.desktop_open_ui.pending.set_waker(waker); }

fn next(s: &mut State) {
    if s.desktop_open_ui.active { return; }
    let Some(request) = s.desktop_open_ui.queued.pop_front() else { return; };
    s.desktop_open_ui.active = true;
    s.desktop_open_ui.pending.request(request, |Request { work, land }| {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
            .unwrap_or_else(|_| Err("The system could not open that item.".into()));
        (land, result)
    });
}

pub(super) fn request(s: &mut State, work: impl FnOnce() -> Result<(), String> + Send + 'static,
    land: impl FnOnce(&mut State, Result<(), String>) + Send + 'static) {
    if s.desktop_open_ui.queued.len() >= 16 {
        land(s, Err("The system could not open that item.".into()));
        return;
    }
    s.desktop_open_ui.queued.push_back(Request { work: Box::new(work), land: Box::new(land) });
    next(s);
}

#[cfg(test)]
type FakeExternal = std::sync::Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>;
#[cfg(test)]
thread_local! {
    pub(super) static TEST_EXTERNAL: std::cell::RefCell<Option<FakeExternal>> = const { std::cell::RefCell::new(None) };
}
#[cfg(test)]
pub(super) fn has_test_external() -> bool { TEST_EXTERNAL.with(|slot| slot.borrow().is_some()) }

pub(super) fn external(s: &mut State, url: String,
    land: impl FnOnce(&mut State, Result<(), String>) + Send + 'static) {
    #[cfg(test)]
    let fake = TEST_EXTERNAL.with(|slot| slot.borrow().clone());
    request(s, move || {
        #[cfg(test)]
        if let Some(fake) = fake { return fake(&url); }
        locust_core::desktop_open::external(&url, locust_core::desktop_open::Completion::Started).map_err(|e| e.to_string())
    }, land);
}

pub(super) fn poll(s: &mut State) -> bool {
    let Some((land, result)) = s.desktop_open_ui.pending.take() else { return false; };
    s.desktop_open_ui.active = false;
    land(s, result);
    next(s);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex, mpsc};

    #[inline(never)]
    fn fresh() -> Box<State> { Box::new(State::default()) }

    #[test]
    fn job249_desktop_open_lane_keeps_held_press_order_and_wakes_each_answer() {
        let mut s = fresh();
        let (woke, wakes) = mpsc::channel();
        setup(&s, Arc::new(move || { let _ = woke.send(()); }));
        let (entered, entries) = mpsc::channel();
        let (release, held) = mpsc::channel();
        let held = Arc::new(Mutex::new(held));
        let first = entered.clone();
        request(&mut s, move || {
            first.send(1).unwrap();
            held.lock().unwrap().recv().unwrap();
            Err("first refusal".into())
        }, |s, result| { s.status = result.unwrap_err(); });
        assert_eq!(entries.recv_timeout(Duration::from_secs(8)).unwrap(), 1);
        request(&mut s, move || {
            entered.send(2).unwrap();
            Ok(())
        }, |s, result| { assert!(result.is_ok()); s.status = "second answer".into(); });
        assert!(!poll(&mut s));
        assert!(entries.try_recv().is_err(), "second press waits for first's answer");
        release.send(()).unwrap();
        if !poll(&mut s) {
            wakes.recv_timeout(Duration::from_secs(8)).unwrap();
            assert!(poll(&mut s));
        }
        assert_eq!(s.status, "first refusal");
        assert_eq!(entries.recv_timeout(Duration::from_secs(8)).unwrap(), 2);
        loop {
            if poll(&mut s) { break; }
            wakes.recv_timeout(Duration::from_secs(8)).unwrap();
        }
        assert_eq!(s.status, "second answer");
        assert!(!poll(&mut s));
    }
    #[test]
    fn job249_desktop_open_lane_refuses_over_capacity_and_does_not_drop_admitted_work() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let mut s = fresh();
        let (woke, wakes) = mpsc::channel();
        setup(&s, Arc::new(move || { let _ = woke.send(()); }));
        let (release, held) = mpsc::channel();
        let done = Arc::new(AtomicUsize::new(0));
        let first = done.clone();
        request(&mut s, move || { held.recv().unwrap(); first.fetch_add(1, Ordering::SeqCst); Ok(()) }, |_, answer| assert!(answer.is_ok()));
        for _ in 0..16 {
            let done = done.clone();
            request(&mut s, move || { done.fetch_add(1, Ordering::SeqCst); Ok(()) }, |_, answer| assert!(answer.is_ok()));
        }
        request(&mut s, || panic!("overflow must not reach the opener"), |s, answer| { s.status = answer.unwrap_err(); });
        assert_eq!(s.status, "The system could not open that item.");
        release.send(()).unwrap();
        while s.desktop_open_ui.active || !s.desktop_open_ui.queued.is_empty() {
            if !poll(&mut s) { wakes.recv_timeout(Duration::from_secs(8)).unwrap(); }
        }
        assert_eq!(done.load(Ordering::SeqCst), 17);
    }

}
