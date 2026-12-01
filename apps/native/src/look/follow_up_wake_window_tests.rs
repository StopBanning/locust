//! speed-3 row 4: after a poll that changed what shows while a turn runs, the window asks to be woken at its next
//! 30-a-second beat (`working_shimmer::next_beat_wake`, the orb's beat too), once a beat however many polls change. It
//! asked a wake 33 ms on from every changed poll, each a deadline of its own off every grid, so while text landed
//! faster than that the wakes never stopped and the window framed on them as well as on its steps and beats.
//!
//! Text lands inside the window's poll here, as a ledger read that found more puts it: the poll that lands it reports
//! a change. The ledger read's own flag needs a real reader, so a handoff glance that has already ended (between two
//! teammates on no roster: no face turns) is handed to the poll with each chunk, and the poll's `expire` reports it.
use super::*;
use crate::lane_running_window_measure_tests::{land_text, step, window};
use crate::working_shimmer::beat_wakes_asked;
use rune::{Runtime, Tx};

const TIMER_FRAME: f64 = 0.016_667;

thread_local! {
    /// When the next poll-read chunk is due, and how often one comes (none at zero).
    static LANDING: std::cell::Cell<(f64, f64)> = const { std::cell::Cell::new((0.0, 0.0)) };
}

/// The window's poll, with what a ledger read found by now landing in it.
fn poll_reading(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let (mut due, every) = LANDING.with(std::cell::Cell::get);
    while every > 0.0 && due <= now + 1e-9 {
        if s.ledger.as_ref().is_some_and(|pane| matches!(pane.items.last(), Some(ledger::Item::Assistant { .. }))) {
            land_text(s);
        }
        s.handoff_glances.held.push(crate::handoff_glances::HeldHandoff {
            key: format!("read_{due}"),
            from: "tm_nobody".into(),
            to: "tm_no_one".into(),
            until_s: now - 1.0,
        });
        due += every;
    }
    LANDING.with(|landing| landing.set((due, every)));
    poll(s, now, tx)
}

/// A turn in flight in a window that is not focused and whose running row has finished (no band, no rail dot): the
/// conversation open with its live line (`live`: the orb turns, the word sweeps) or without one (nothing moves but what
/// the poll changes). No teammate is listed, so no face is drawn: a running teammate's face works on its own beat, and
/// while one does the poll asks no follow-up wake (main.rs `poll`).
fn in_flight(live: bool) -> Runtime<State> {
    // The window's own clock only: the live line's seconds clock would otherwise tick with the real clock.
    crate::messages::TEST_NOW_MS.with(|now| now.set(Some(1_796_000_000_000)));
    let mut rt = window("m_1", live);
    rt.poll = Some(poll_reading);
    rt.update(|s, _| {
        apply_team(s, Vec::new());
        s.window_focused = false;
        s.recent.iter_mut().for_each(|r| r.state = "completed".into());
        s.flight = Some(Flight {
            teammate_id: "tm_codec".into(),
            conversation_id: Some("m_1".into()),
            header: None,
            after_tip: None,
            message: None,
        });
    });
    rt.frame(0.0);
    rt
}

#[derive(Debug, Default)]
struct Run {
    /// Beat wakes asked a second.
    wakes: f64,
    /// Frames a second.
    frames: f64,
    /// Frames the window's own wakes took that stood on neither its 20 steps nor its 30 beats a second.
    off_grid: u32,
}

/// At most one frame a run may stand off the grids: an open conversation's started label wakes just after each wall
/// minute begins (speed-3 row 3), wherever that falls on the window's clock.
fn on_grid(at: f64, rate: f64) -> bool {
    let steps = at * rate;
    (steps - steps.round()).abs() < 1e-6
}

/// `secs` of window time from `clock` as the host frames it (the next vsync while the window animates; at rest, the
/// next read or wake, a wake floored at a frame interval after the last poll), a ledger read finding more every
/// `every` seconds (none when zero).
fn run(rt: &mut Runtime<State>, clock: &mut f64, secs: f64, every: f64) -> Run {
    let (start, wakes, mut frames, mut off_grid, mut animating) = (*clock, beat_wakes_asked(), 0u32, 0u32, false);
    LANDING.with(|landing| landing.set((start + every, every)));
    while *clock - start < secs {
        let due = LANDING.with(std::cell::Cell::get).0;
        let at = if animating {
            *clock + 1.0 / 60.0
        } else {
            let wake = rt.wake_deadline();
            let woken = wake.map(|wake| wake.max(*clock + TIMER_FRAME));
            match woken {
                Some(at) if every <= 0.0 || at < due => {
                    // Taken at a wake the window asked, not floored: it stands on one of the window's grids.
                    if wake == Some(at) && !on_grid(at, 20.0) && !on_grid(at, 30.0) {
                        off_grid += 1;
                    }
                    at
                }
                _ if every > 0.0 => due,
                _ => break,
            }
        };
        animating = step(rt, clock, at).2;
        frames += 1;
    }
    LANDING.with(|landing| landing.set((0.0, 0.0)));
    let span = (*clock - start).max(1e-9);
    Run { wakes: (beat_wakes_asked() - wakes) as f64 / span, frames: f64::from(frames) / span, off_grid }
}

#[test]
fn a_running_turn_asks_one_follow_up_wake_a_beat_while_text_lands_every_10_to_20_ms() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    let mut landing_frames = Vec::new();
    for every in [0.010, 0.015, 0.020] {
        let mut rt = in_flight(true);
        let mut clock = 0.0;
        run(&mut rt, &mut clock, 0.5, 0.0);
        let landing = run(&mut rt, &mut clock, 3.0, every);
        // The text stops; its growth settles.
        run(&mut rt, &mut clock, 1.0, 0.0);
        let after = run(&mut rt, &mut clock, 3.0, 0.0);
        println!("follow-up-wake every={every} landing: {landing:?}; after: {after:?}");
        assert!(landing.wakes <= 31.0, "{:.1} beat wakes a second while text landed every {every} s", landing.wakes);
        assert!(landing.wakes >= 29.0, "the beat still comes each beat while text lands: {:.1} a second", landing.wakes);
        assert!(landing.frames <= 61.0, "{:.1} frames a second while text landed every {every} s", landing.frames);
        assert!(landing.off_grid <= 1, "{} frames taken at a wake off the window's grids while text landed every {every} s", landing.off_grid);
        // With the text stopped, the window frames on the sweep's 20 steps and the 30 beats a second, which meet 10
        // times a second: 40.
        assert!(after.wakes <= 31.0 && after.wakes >= 29.0, "{:.1} beat wakes a second after the text stopped", after.wakes);
        assert!(after.frames <= 42.0 && after.frames >= 38.0, "{:.1} frames a second after the text stopped", after.frames);
        assert!(after.off_grid <= 1, "{} frames taken at a wake off the window's grids after the text stopped", after.off_grid);
        landing_frames.push(landing.frames);
    }
    // The frames match: however fast the text lands, the window frames on its beats and vsyncs, not once per chunk.
    let (low, high) = landing_frames.iter().fold((f64::MAX, 0.0_f64), |(l, h), f| (l.min(*f), h.max(*f)));
    assert!(high - low <= 3.0, "frames a second differ with the text's rate: {landing_frames:?}");
}

#[test]
fn polls_that_change_every_15_ms_share_one_follow_up_wake_a_beat_with_nothing_else_moving() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    // No live line: no orb turns and no word sweeps, so every beat wake asked is the poll's follow-up.
    let mut rt = in_flight(false);
    let mut clock = 0.0;
    run(&mut rt, &mut clock, 0.5, 0.0);
    let changing = run(&mut rt, &mut clock, 3.0, 0.015);
    let after = run(&mut rt, &mut clock, 2.0, 0.0);
    println!("follow-up-wake alone changing: {changing:?}; after: {after:?}");
    assert_eq!(rt.state.bot_stage.active_count(), 0, "no face works on its own beat here");
    assert!(changing.wakes <= 31.0, "{:.1} follow-up wakes a second", changing.wakes);
    assert!(changing.wakes >= 29.0, "a changed poll still asks the next beat: {:.1} a second", changing.wakes);
    assert!(changing.off_grid <= 1, "{} frames taken at a wake off the window's grids", changing.off_grid);
    // The reads stop, and so do the follow-up wakes: it asked one 33 ms on from every changed poll, and while polls
    // changed faster than that the chain never ended.
    assert_eq!(after.wakes, 0.0, "follow-up wakes asked once nothing changes");
}

