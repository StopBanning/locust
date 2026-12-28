//! speed-3 row 4: a pull request watch call wakes the window when it is done, and while it runs the window asks for no
//! wake to look for what it said. With no waker kept, the window comes back once each 50 ms step of the chip's clock,
//! however many polls ask. It asked a wake 50 ms on from every poll, so every frame something else drew started a chain
//! of its own.
use super::*;
use rune::{Env, Runtime};
use std::sync::atomic::Ordering;

const TIMER_FRAME: f64 = 0.016_667;

/// The chip's own poll, with its clock on the window's.
fn chip_poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    WATCH_CLOCK.with(|clock| clock.set(Some(now)));
    poll(s, tx)
}

#[test]
fn a_watch_call_wakes_the_window_when_it_is_done_and_asks_nothing_while_it_runs() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    let mut rt = Runtime::new(State::default(), |_: &State, _: &mut Cx<State>| col(), (400.0, 200.0), Env::new(true, 1.0));
    rt.poll = Some(chip_poll);
    let woken = Arc::new(AtomicUsize::new(0));
    let counted = woken.clone();
    *rt.state.pet_faces.waker.borrow_mut() = Some(Arc::new(move || {
        counted.fetch_add(1, Ordering::SeqCst);
    }));
    // A call that runs until the test lets it finish, as `gh` does.
    let (finish, finished) = std::sync::mpsc::channel::<()>();
    watch_off_thread(&rt.state, move |_| {
        let _ = finished.recv();
    });
    for _ in 0..20 {
        rt.frame(0.01);
    }
    assert_eq!(rt.state.pr.watch_out.load(Ordering::SeqCst), 1, "the call is still out");
    assert_eq!(rt.wake_deadline(), None, "no wake asked while the call runs: it wakes the window when it is done");
    assert_eq!(woken.load(Ordering::SeqCst), 0, "not woken before the call is done");
    finish.send(()).unwrap();
    let t0 = Instant::now();
    while woken.load(Ordering::SeqCst) == 0 && t0.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(woken.load(Ordering::SeqCst), 1, "the call woke the window once when it was done");
    assert_eq!(rt.state.pr.watch_out.load(Ordering::SeqCst), 0, "the call was counted in before it woke the window");
    rt.frame(TIMER_FRAME);
    assert_eq!(rt.wake_deadline(), None, "nothing out: no wake asked");
    WATCH_CLOCK.with(|clock| clock.set(None));
}

#[test]
fn a_watch_call_out_wakes_the_window_once_a_step_with_no_waker_kept() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    let mut rt = Runtime::new(State::default(), |_: &State, _: &mut Cx<State>| col(), (400.0, 200.0), Env::new(true, 1.0));
    rt.poll = Some(chip_poll);
    // A watch call is out, and stays out for the run.
    rt.state.pr.watch_out.fetch_add(1, Ordering::SeqCst);
    rt.frame(0.0);
    let mut clock = 0.0;
    // A burst: twenty frames in 0.2 s, as a hover or a landing reply draws them.
    for _ in 0..20 {
        clock += 0.01;
        rt.frame(0.01);
    }
    let (start, mut frames) = (clock, 0u32);
    while clock - start < 2.0 {
        let Some(wake) = rt.wake_deadline() else { break };
        let at = wake.max(clock + TIMER_FRAME);
        rt.frame(at - clock);
        clock = at;
        frames += 1;
    }
    let per_second = f64::from(frames) / (clock - start).max(1e-9);
    println!("watch-wake frames_per_s={per_second:.1} frames={frames}");
    assert!(frames >= 38, "the window still comes back each step while the call is out: {frames} frames in two seconds");
    assert!(per_second <= 21.0, "{per_second:.1} frames a second while a watch call was out");
    // The call comes back: one more look, then nothing is asked.
    rt.state.pr.watch_out.fetch_sub(1, Ordering::SeqCst);
    for _ in 0..3 {
        let Some(wake) = rt.wake_deadline() else { break };
        let at = wake.max(clock + TIMER_FRAME);
        rt.frame(at - clock);
        clock = at;
    }
    assert_eq!(rt.wake_deadline(), None, "nothing out: no wake asked");
    WATCH_CLOCK.with(|clock| clock.set(None));
}

#[test]
fn job224_a_panicking_watch_worker_releases_its_window_wake_reservation() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    let mut rt = Box::new(Runtime::new(State::default(), |_: &State, _: &mut Cx<State>| col(), (400.0, 200.0), Env::new(true, 1.0)));
    rt.poll = Some(chip_poll);
    let (wake, woken) = std::sync::mpsc::sync_channel(1);
    *rt.state.pet_faces.waker.borrow_mut() = Some(Arc::new(move || { let _ = wake.try_send(()); }));
    let (go, held) = std::sync::mpsc::sync_channel(1);
    watch_off_thread(&rt.state, move |_| {
        held.recv_timeout(Duration::from_secs(30)).unwrap();
        panic!("the stand-in watch worker failed");
    });
    rt.frame(0.0);
    assert_eq!(rt.state.pr.watch_out.load(Ordering::SeqCst), 1);
    go.send(()).unwrap();
    woken.recv_timeout(Duration::from_secs(30)).expect("the failed watch wakes the window too");
    assert_eq!(rt.state.pr.watch_out.load(Ordering::SeqCst), 0, "a panic cannot keep the worker counted as live");
    rt.frame(TIMER_FRAME);
    assert_eq!(rt.wake_deadline(), None);
    WATCH_CLOCK.with(|clock| clock.set(None));
}
