//! speed-3 row 3: a restored conversation's Started label is read again once a minute. The window's poll
//! asked a wake 60 s on from every poll while the label showed, so every frame of a busy minute (a running row's band,
//! the rail's dot, a moving face, landing text) came back a minute later, asked again, and came back again: the window
//! went on framing as often as it had while the lane ran, long after it ended. Now the window keeps one wake a minute,
//! at the next minute.
use super::*;
use crate::lane_running_window_measure_tests::{step, window};
use rune::Runtime;

/// The wall clock this test runs on: a minute starts 30 s into the window's own clock.
const WALL_BASE: f64 = 1_800_000_000.0 - 30.0;
const TIMER_FRAME: f64 = 0.016_667;
/// When the window rests after its last input or work (`COVER_REST_AFTER_MS`), in seconds.
const REST: f64 = locust_core::cover_activity::COVER_REST_AFTER_MS as f64 / 1000.0;

/// State A with its conversation's started label: a listed row running, the rail's dot drawing, an idle conversation
/// open. The wall clock follows the window's.
fn state_a() -> Runtime<State> {
    LABEL_WALL_BASE.with(|base| base.set(Some(WALL_BASE)));
    let mut rt = window("m_other", false);
    rt.update(|s, _| {
        let pane = s.ledger.as_mut().expect("a conversation is open");
        // App.tsx:10720–10724 (3f8b2e0b2) supplies the restored turn's
        // createdAt to Thread. Seed that record, not just the origin clock.
        let snapshot = &mut pane.snapshot;
        let started_at = "2026-11-28T18:00:00.000Z";
        snapshot.started_at = started_at.into();
        let shown = snapshot.turn_metas.last_mut().expect("the shown turn has metadata");
        assert_eq!(shown.mission_id, snapshot.tip);
        shown.created_at = started_at.into();
        let wall = chrono::DateTime::from_timestamp(WALL_BASE as i64, 0).unwrap();
        snapshot.started_label = locust_core::time_marker::started_label(
            started_at, wall.with_timezone(&chrono::Local).naive_local(),
        );
        assert!(snapshot.started_label.is_some());
        s.ledger_restored = true;
    });
    rt.frame(0.0);
    rt
}

/// Steps the window as its host does, from `clock` to `until`: the next vsync while it animates, else the next wake,
/// never sooner than a frame interval after the last poll; with no wake asked, the host sleeps to `until`. Returns
/// the window clock of every frame.
fn run_until(rt: &mut Runtime<State>, clock: &mut f64, until: f64) -> Vec<f64> {
    let (mut frames, mut animating) = (Vec::new(), false);
    loop {
        let at = if animating {
            *clock + 1.0 / 60.0
        } else {
            match rt.wake_deadline() {
                Some(wake) => wake.max(*clock + TIMER_FRAME),
                None => break,
            }
        };
        if at > until {
            break;
        }
        animating = step(rt, clock, at).2;
        frames.push(*clock);
    }
    *clock = until.max(*clock);
    frames
}

/// Frames in each whole minute from `from`, three of them.
fn per_minute(frames: &[f64], from: f64) -> [usize; 3] {
    [0, 1, 2].map(|m| frames.iter().filter(|&&t| t >= from + 60.0 * m as f64 && t < from + 60.0 * (m + 1) as f64).count())
}

#[test]
fn after_a_run_ends_the_window_frames_once_a_minute_for_its_started_label() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    let mut rt = state_a();
    let mut clock = 0.0;
    let during = run_until(&mut rt, &mut clock, 60.0);
    assert!(during.len() > 600, "the run framed the window ({} frames in its minute)", during.len());
    // The run ends: the row is completed, its band and the rail's dot stop.
    rt.update(|s, _| s.recent.iter_mut().filter(|r| r.state == "running").for_each(|r| r.state = "completed".into()));
    let ended_at = clock;
    let mut minutes = Vec::new();
    let mut after = Vec::new();
    // Step to each wake in turn, noting the label's minute at each frame.
    let mut animating = false;
    while clock < ended_at + REST + 182.0 {
        let at = if animating {
            clock + 1.0 / 60.0
        } else {
            match rt.wake_deadline() {
                Some(wake) => wake.max(clock + TIMER_FRAME),
                None => break,
            }
        };
        animating = step(&mut rt, &mut clock, at).2;
        after.push(clock);
        minutes.push(rt.state.ledger.as_ref().unwrap().snapshot.started_label_minute);
    }
    // Until the window rests (the cover's COVER_REST_AFTER_MS), a face may have a moment of its own (faceLife.ts): one,
    // a few seconds long, and nothing else. The minutes are counted from when it rests.
    let on_a_minute = |t: f64| (WALL_BASE + t).rem_euclid(60.0) < 0.5;
    let before_rest: Vec<f64> =
        after.iter().copied().filter(|t| *t > ended_at + 2.0 && *t < ended_at + REST && !on_a_minute(*t)).collect();
    if let (Some(first), Some(last)) = (before_rest.first(), before_rest.last()) {
        assert!(last - first < 8.0, "more than one moment's frames before the window rested: {first}..{last}");
    }
    let counts = per_minute(&after, ended_at + REST + 2.0);
    println!("minute-wake frames_in_the_run_minute={} frames_per_minute_after={counts:?}", during.len());
    for (n, count) in counts.iter().enumerate() {
        assert!(*count <= 2, "minute {} after the run framed the window {count} times ({counts:?})", n + 1);
    }
    // The label was read again at each minute, with nothing else drawing.
    let mut seen = minutes.clone();
    seen.dedup();
    let first = ((WALL_BASE + ended_at + REST + 2.0).floor() as i64).div_euclid(60);
    let read: Vec<i64> = seen.into_iter().filter(|&m| m > first).collect();
    assert!(read.len() >= 3, "the started label was read at {} minute boundaries in three minutes: {read:?}", read.len());
}
