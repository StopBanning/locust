//! O108 (optimisation sweep, 16 Dec): Home's cover starts no relight while it rests, and the wait starts again when it
//! wakes (PoweredLockup.tsx `resting`: HomeCover passes `!awake`, the cover's 45 s rule). Before this, a Home in front
//! that nobody touched relit every 7 to 10 s for good: about 65 frames every 10 s, 7.4% of a core on the product build.
//! The cover's clock is frozen (`at_age`) and the rest rule reads the frames' own clock, so no case reads the real one.
use super::home_lockup_tests::{at_age, home, settle};
use super::*;
use crate::look::lockup::Lighting;

/// Home in front after its first lighting has ended, with the next relight due on the cover's clock.
fn lit_once() -> rune::Runtime<State> {
    let mut rt = home("full", false, (1215.0, 1600.0));
    at_age(&mut rt, Lighting::Power, 3.0);
    settle(&mut rt);
    assert!(rt.state.window_focused, "the test needs Home in front");
    assert_eq!(rt.state.home.cover_lit_count, 1, "the power-on has lit");
    assert!(rt.state.home.cover_relight_at.is_some(), "the test needs a relight due");
    rt
}

/// Lets the frames' clock run past the cover's 45 s with no input and no work: the cover rests.
fn left_alone(rt: &mut rune::Runtime<State>) {
    for _ in 0..12 {
        rt.frame(5.0);
    }
    assert!(crate::cover_watch::away(&rt.state, rt.state.frame_clock), "the test needs the cover resting");
}

// case (O108): a resting cover starts no relight, even once one was due, and asks for no wake to start one
#[test]
fn a_resting_cover_starts_no_relight() {
    let mut rt = lit_once();
    left_alone(&mut rt);
    assert_eq!(rt.state.home.cover_relight_at, None, "resting: no relight is waited for");
    rt.update(|s, _| s.home.cover_relight_at = Some(cover_now() - 0.01));
    rt.frame(0.0);
    rt.frame(0.0);
    assert_eq!(rt.state.home.cover_lit_count, 1, "resting: the cover did not light again");
    assert_eq!(rt.state.home.cover_lighting_kind, Some(Lighting::Power), "the last lighting is still the power-on");
    assert_eq!(rt.state.home.cover_relight_at, None, "and nothing is due");
}

// case (O108): when the cover wakes, the 7 to 10 s wait starts again from then
#[test]
fn a_cover_that_wakes_waits_7_to_10_seconds_again() {
    let mut rt = lit_once();
    left_alone(&mut rt);
    rt.update(|s, _| {
        let now = s.frame_clock;
        s.cover.as_mut().expect("the cover's rule").touch(now);
    });
    rt.frame(0.0);
    assert!(!crate::cover_watch::away(&rt.state, rt.state.frame_clock), "awake again");
    let wait = rt.state.home.cover_relight_at.expect("the next relight is due again") - cover_now();
    assert!((6.5..=10.0).contains(&wait), "due 7 to 10 s after it woke: {wait}");
}
