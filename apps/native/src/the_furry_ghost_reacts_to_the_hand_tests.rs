//! The furry ghost looks at a pointer over him, swings wide-eyed while carried and gives as he lands; his look at rest is
//! the same as ever.
use super::*;

const AREA: fn() -> Vec<Area> = || vec![[0.0, 0.0, 2_000.0, 1_200.0]];

fn ghost() -> State {
    let mut s = State::new(BuddySettings::default());
    s.screens = AREA;
    s.now_ms = 10_000;
    s
}

/// One poll's worth of the hand, `ms` later.
fn pass(s: &mut State, ms: u64) {
    if s.drag.is_some() {
        s.swing.step(ms);
    }
    s.now_ms += ms;
}

fn carried_right(s: &mut State) {
    pet_drag_began(s, (0.0, 0.0), (500.0, 500.0));
    for step in 1..=12 {
        pet_drag_moved(s, (500.0 + 14.0 * step as f32, 500.0));
        pass(s, 16);
    }
}

#[test]
fn carried_he_swings_behind_the_hand_and_is_drawn_every_step() {
    let mut s = ghost();
    assert_eq!((s.in_hand(s.now_ms), s.hand_tilt_now()), (None, 0.0));
    carried_right(&mut s);
    assert!(s.hand_tilt_now() > 4.0, "{}", s.hand_tilt_now());
    assert!(next_wake_ms(&s, s.now_ms).is_some_and(|at| at <= s.now_ms + GHOST_STEP_MS));
    // Held still, he hangs straight again.
    for _ in 0..200 {
        pass(&mut s, 16);
    }
    assert!(s.hand_tilt_now().abs() < 0.5);
}

#[test]
fn put_down_his_swing_dies_out_and_he_rests() {
    let mut s = ghost();
    carried_right(&mut s);
    let tilt = s.hand_tilt_now();
    pet_drag_ended(&mut s, false, None);
    assert_eq!(s.in_hand(s.now_ms), Some((Doing::Landed, 0)));
    assert_eq!(s.hand_tilt_now(), tilt, "no jump as he is let go");
    pass(&mut s, moves::LANDED_MS / 2);
    assert!(s.hand_tilt_now() < tilt);
    pass(&mut s, moves::LANDED_MS);
    assert_eq!((s.in_hand(s.now_ms), s.hand_tilt_now()), (None, 0.0));
}

#[test]
fn asked_for_less_motion_he_is_carried_upright() {
    let mut s = ghost();
    s.note_reduced_motion(true);
    carried_right(&mut s);
    assert_eq!(s.hand_tilt_now(), 0.0);
}
