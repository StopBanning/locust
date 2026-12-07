//! A LIVE FACE KEEPS ITS EYES ALIVE WHILE AWAKE (Bot.tsx 2005-2045, 2207, 2360: a `<Bot>` that is not `paused` steps its
//! BotAvatarSim on every frame at BOT_FRAMES_PER_SECOND, so a resting face still blinks, drifts and looks about).
//!
//! `LifeAsk::live` asks for that: an idle, settled face keeps stepping while the app is awake and motion is not reduced.
//! Not live, or no longer awake, or reduced motion, it rests as before (`a_resting_face_draws_nothing_...`). The check
//! lives in one place, `live_now`, read by the face's `still` and by a new slot's resting start.

use super::*;

const KEY: &str = "buddy-ghost-live";

fn face(stage: &BotStage, live: bool, reduced: bool) -> BotSnapshot {
    stage.snapshot_bot_living(KEY, "buddy-ghost", FaceActivity::Idle, None, BotMotionLevel::Full, true, true, reduced, LifeAsk { size: 96.0, hears: false, live, moments_every: None })
}

/// Steps the stage at 30 a second from `from` for `span`, drawing the face each frame as a window does; true if it
/// blinked on any of those frames.
fn run(stage: &BotStage, from: f64, span: f64, live: bool, reduced: bool) -> (f64, bool) {
    let mut now = from;
    let mut blinked = false;
    while now < from + span {
        now += 1.0 / 30.0;
        stage.begin_frame();
        face(stage, live, reduced);
        stage.poll(now, reduced, true, &mut Tx::default());
        blinked |= stage.last_blinking(KEY).unwrap_or(false);
    }
    (now, blinked)
}

#[test]
fn a_live_idle_face_keeps_blinking_while_the_app_is_awake() {
    // case: bot_rig blink_at -- every 2.2-4.8 s, so 8 s of steps holds at least one blink.
    let stage = BotStage::default();
    stage.set_awake(Some(f64::INFINITY));
    face(&stage, true, false);
    let (_, blinked) = run(&stage, 0.0, 8.0, true, false);
    assert!(blinked, "a live idle face blinked at least once in 8 s");
    // Control: the same face not live blinks never: it rests between its moments.
    let rest = BotStage::default();
    rest.set_awake(Some(f64::INFINITY));
    face(&rest, false, false);
    let (_, blinked) = run(&rest, 0.0, 6.0, false, false);
    assert!(!blinked, "a face that is not live rests and never blinks");
}

#[test]
fn a_live_face_keeps_asking_for_frames_while_awake() {
    let stage = BotStage::default();
    stage.set_awake(Some(f64::INFINITY));
    face(&stage, true, false);
    let (t, _) = run(&stage, 0.0, 3.0, true, false);
    let at_three = stage.wake_count();
    run(&stage, t, 3.0, true, false);
    assert!(stage.wake_count() > at_three + 30, "it stepped on through the next 3 s: {} then {}", at_three, stage.wake_count());
    assert!(stage.active_count() > 0);
}

#[test]
fn not_live_or_asked_for_less_motion_it_rests_as_before() {
    for (live, reduced) in [(false, false), (true, true)] {
        let stage = BotStage::default();
        stage.set_awake(Some(f64::INFINITY));
        face(&stage, live, reduced);
        let (t, _) = run(&stage, 0.0, 3.0, live, reduced);
        let settled = stage.wake_count();
        run(&stage, t, 3.0, live, reduced);
        assert_eq!(stage.wake_count(), settled, "live {live}, reduced {reduced}: no frames once at rest");
    }
}

#[test]
fn a_live_face_rests_again_once_the_app_is_no_longer_awake() {
    let stage = BotStage::default();
    stage.set_awake(Some(3.0));
    face(&stage, true, false);
    let (t, _) = run(&stage, 0.0, 6.0, true, false);
    assert_eq!(stage.active_count(), 0, "past its awake time it settled");
    let rested = stage.wake_count();
    run(&stage, t, 3.0, true, false);
    assert_eq!(stage.wake_count(), rested, "and asks for no more frames");
}

#[test]
fn a_live_face_made_while_the_app_rested_comes_alive_once_it_wakes() {
    // The buddy draws its ghost before its first poll tells the stage it is awake: the face is made settled.
    let stage = BotStage::default();
    face(&stage, true, false);
    let (t, _) = run(&stage, 0.0, 1.0, true, false);
    assert_eq!(stage.wake_count(), 0, "asleep, it rests");
    stage.set_awake(Some(f64::INFINITY));
    let (_, blinked) = run(&stage, t, 8.0, true, false);
    assert!(blinked, "awake, it came alive and blinked");
    assert!(stage.active_count() > 0);
}
