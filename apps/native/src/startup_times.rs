//! `--startup-times` (round 33, Colin's ask 49: "the Rust window takes about 3 s to its first frame"). A real window over
//! the real data folder, exactly as a launch opens it, that says on stdout where its first seconds went and quits:
//!
//! `locust-startup-times {"setup_ms":…,"first_poll_ms":…,"first_frame_ms":…,"parts":{"<part>_ms":…}}`
//!
//! - `setup_ms`: process start (the top of `main`, so not the loader's time before it) to the first `State` set up,
//!   when the window's `setup` returns.
//! - `first_poll_ms`: to the core's first read of the data folder landing in the window: the conversation list
//!   (`land_recent`), the first answer read from the ledger folders.
//! - `first_frame_ms`: to the first frame Rune reports drawn (`App::on_frame_drawn`: encoded, submitted, presented).
//! - `parts`: the startup path's own steps on the same clock, each the moment it was done, in the order they came.
//!
//! A time not reached within the run's limit is `null`. Test tooling: only a `tooling` build has it (the build that
//! ships refuses the flag), and unlike the other tooling flags it does not make the run headless, since what it measures
//! is the person's own window. The clock is the recorder's own, so the tests give it ticks, never the wall clock.
use std::{cell::RefCell, time::Duration};

/// The flag itself.
pub(crate) const FLAG: &str = crate::STARTUP_TIMES;
/// How the line on stdout starts, beside Rune's own `rune-first-pixels {json}`.
pub(crate) const PREFIX: &str = "locust-startup-times";
/// The three times the round asks for.
pub(crate) const SETUP: &str = "setup";
pub(crate) const FIRST_POLL: &str = "first_poll";
pub(crate) const FIRST_FRAME: &str = "first_frame";
/// How long a run waits for all three before it says what it has and quits.
pub(crate) const LIMIT: Duration = Duration::from_secs(30);

struct Recorder {
    now: Box<dyn FnMut() -> Duration>,
    marks: Vec<(&'static str, Duration)>,
}

thread_local! {
    // The window's setup, poll, view and frame hooks all run on the one UI thread, the thread `main` starts on.
    static CLOCK: RefCell<Option<Recorder>> = const { RefCell::new(None) };
}

/// Start the clock: `now` says how long it has been since process start. Marks made before this are not kept.
pub(crate) fn begin(now: impl FnMut() -> Duration + 'static) {
    CLOCK.with(|clock| *clock.borrow_mut() = Some(Recorder { now: Box::new(now), marks: Vec::new() }));
}

/// Stop the clock and forget its marks.
pub(crate) fn end() {
    CLOCK.with(|clock| *clock.borrow_mut() = None);
}

/// Whether a run is being timed.
pub(crate) fn running() -> bool {
    CLOCK.with(|clock| clock.borrow().is_some())
}

/// `name` is done now. Only its first time counts; nothing is kept while no run is being timed.
pub(crate) fn mark(name: &'static str) {
    CLOCK.with(|clock| {
        if let Some(recorder) = clock.borrow_mut().as_mut()
            && !recorder.marks.iter().any(|(seen, _)| *seen == name)
        {
            let at = (recorder.now)();
            recorder.marks.push((name, at));
        }
    });
}

/// The marks so far, in the order they came.
pub(crate) fn marks() -> Vec<(&'static str, Duration)> {
    CLOCK.with(|clock| clock.borrow().as_ref().map(|recorder| recorder.marks.clone()).unwrap_or_default())
}

/// All three of the round's times are in.
pub(crate) fn complete() -> bool {
    let marks = marks();
    [SETUP, FIRST_POLL, FIRST_FRAME].iter().all(|name| marks.iter().any(|(seen, _)| seen == name))
}

/// A frame was drawn: the first one is marked. True once all three times are in, so the run can say them and quit.
pub(crate) fn frame_drawn() -> bool {
    mark(FIRST_FRAME);
    complete()
}

/// The line the run prints for these marks.
pub(crate) fn line(marks: &[(&'static str, Duration)]) -> String {
    let ms = |at: Duration| serde_json::json!((at.as_secs_f64() * 10_000.0).round() / 10.0);
    let time = |name: &str| marks.iter().find(|(seen, _)| *seen == name).map_or(serde_json::Value::Null, |(_, at)| ms(*at));
    let parts: serde_json::Map<String, serde_json::Value> = marks
        .iter()
        .filter(|(name, _)| ![SETUP, FIRST_POLL, FIRST_FRAME].contains(name))
        .map(|(name, at)| (format!("{name}_ms"), ms(*at)))
        .collect();
    let times = serde_json::json!({
        "setup_ms": time(SETUP),
        "first_poll_ms": time(FIRST_POLL),
        "first_frame_ms": time(FIRST_FRAME),
        "parts": parts,
    });
    format!("{PREFIX} {times}")
}
