//! A RESTING FACE DRAWS NOTHING BETWEEN ITS MOMENTS (faceLife.ts, TeammateBot.tsx 417-425, through the stage).
//!
//! At rest the stage draws no frames: a face's next moment is one wake at its seeded time, and between moments nothing is
//! stepped or drawn. Nothing of a face's own life happens while the app is not awake (the cover's rule), and a face
//! below PRESENCE_MIN, a mark beside a name, has none.

use super::*;
use locust_core::bot_rig::{CRT_FLICK_S, seeded, working_lead};

const KEY: &str = "idle-teammate";
const NEVER_RESTS: Option<f64> = Some(f64::INFINITY);

fn face(stage: &BotStage, activity: FaceActivity, size: f32, hears: bool, screen: bool) {
    stage.snapshot_bot_living(
        KEY,
        "tm_wren",
        activity,
        None,
        BotMotionLevel::Subtle,
        screen,
        false,
        false,
        LifeAsk { size, hears, live: false, moments_every: None },
    );
}

fn poll(stage: &BotStage, now: f64) -> bool {
    stage.poll(now, false, true, &mut Tx::default())
}

/// A resting face polled every `step` from `from` until it has settled: it has drawn its last frame.
fn settle(stage: &BotStage, from: f64) -> f64 {
    let mut now = from;
    while stage.active_count() > 0 {
        now += 0.066;
        poll(stage, now);
        assert!(now < from + 10.0, "the face never settled");
    }
    now
}

/// The gap before a face's `count`th moment, at the subtle level.
fn gap(stage: &BotStage, count: u32) -> f64 {
    let (least, most) = moment_every(BotMotionLevel::Subtle);
    least + (most - least) * seeded(stage.seed(KEY).unwrap(), count, 0)
}

#[test]
fn a_resting_face_asks_for_one_wake_at_its_next_moment_and_draws_nothing_until_then() {
    // case: faceLife.ts:171-183 -- one timer, `(least + (most - least) * seeded(seed, at)) * 1000` away, and nothing else.
    let stage = BotStage::default();
    stage.set_awake(NEVER_RESTS);
    face(&stage, FaceActivity::Idle, 56.0, false, true);
    let rested = settle(&stage, 0.0);
    let frames = stage.wake_count();
    let due = gap(&stage, 0);
    let mut now = rested;
    while now < due {
        assert!(!poll(&stage, now), "a resting face drew at {now}");
        now += 0.75;
    }
    assert_eq!(
        stage.wake_count(),
        frames,
        "a resting face asked for frames between moments"
    );
    let asked: std::collections::BTreeSet<u64> =
        stage.rest_asks().iter().map(|at| at.to_bits()).collect();
    assert_eq!(
        asked.len(),
        1,
        "it asked for more than one wake: {:?}",
        stage.rest_asks()
    );
    assert_eq!(stage.rest_asks()[0], due);
    // Control: at that wake its moment comes, and it moves for it.
    poll(&stage, due);
    assert!(
        stage.face_key(KEY).unwrap().starts_with("idle:"),
        "{:?}",
        stage.face_key(KEY)
    );
    poll(&stage, due + 0.1);
    assert!(stage.wake_count() > frames, "the moment was not drawn");
}

#[test]
fn after_a_moment_it_settles_and_asks_for_the_next_one_only() {
    // case: faceLife.ts:177-180 -- the moment ends after its seconds, and `next()` sets one timer for the one after.
    let stage = BotStage::default();
    stage.set_awake(NEVER_RESTS);
    face(&stage, FaceActivity::Idle, 56.0, false, true);
    settle(&stage, 0.0);
    let due = gap(&stage, 0);
    poll(&stage, due);
    let mut now = due;
    while stage.face_key(KEY).unwrap() != "idle" {
        now += 0.066;
        poll(&stage, now);
        assert!(now < due + 5.0, "the moment never ended");
    }
    let ended = settle(&stage, now);
    let frames = stage.wake_count();
    let asks = stage.rest_asks().len();
    for step in 1..=20 {
        assert!(!poll(&stage, ended + f64::from(step) * 0.5));
    }
    assert_eq!(
        stage.wake_count(),
        frames,
        "a face that had its moment kept drawing"
    );
    let next: std::collections::BTreeSet<u64> = stage.rest_asks()[asks..]
        .iter()
        .map(|at| at.to_bits())
        .collect();
    // Control: the one wake it asks for is the next moment's, a gap (count 1) on.
    assert_eq!(next.len(), 1);
    assert!(stage.rest_asks().last().unwrap() > &(ended + 5.0));
}

#[test]
fn nothing_of_its_own_happens_while_the_app_is_not_awake() {
    // case: faceLife.ts:61, 164 -- `useAwake()`: behind other windows, untouched for COVER_REST_AFTER_MS, no moments.
    let stage = BotStage::default();
    stage.set_awake(None);
    face(&stage, FaceActivity::Idle, 56.0, false, true);
    let rested = settle(&stage, 0.0);
    let mut now = rested;
    while now < 120.0 {
        poll(&stage, now);
        assert_eq!(
            stage.face_key(KEY).as_deref(),
            Some("idle"),
            "a moment came at {now} while the app rested"
        );
        now += 1.0;
    }
    assert!(
        stage.rest_asks().is_empty(),
        "it asked to wake while the app rested: {:?}",
        stage.rest_asks()
    );
    // Control: awake, it asks for its moment's wake.
    stage.set_awake(NEVER_RESTS);
    poll(&stage, now);
    assert_eq!(stage.rest_asks(), vec![now + gap(&stage, 0)]);
}

#[test]
fn a_wake_past_when_the_app_rests_is_never_asked_for_and_waking_waits_a_whole_gap() {
    // case: faceLife.ts:164-166, 185 -- the cover resting stops the timer; awake again, the next is a whole gap away.
    let stage = BotStage::default();
    stage.set_awake(Some(5.0));
    face(&stage, FaceActivity::Idle, 56.0, false, true);
    settle(&stage, 0.0);
    poll(&stage, 1.0);
    assert!(
        stage.rest_asks().is_empty(),
        "it asked for a moment after the app rests: {:?}",
        stage.rest_asks()
    );
    // Long after, the person comes back: a poll with the app awake again.
    let back = 200.0;
    stage.set_awake(Some(back + 45.0));
    poll(&stage, back);
    assert_eq!(
        stage.face_key(KEY).as_deref(),
        Some("idle"),
        "an overdue moment came the instant it woke"
    );
    // Control: its next is a gap from waking, and it falls before the app rests again.
    assert_eq!(stage.rest_asks(), vec![back + gap(&stage, 0)]);
}

#[test]
fn a_face_below_presence_size_has_no_moments() {
    // case: TeammateBot.tsx:420 -- `useIdleMoment(atRest && presenceSized && ...)`; PRESENCE_MIN is 28.
    let stage = BotStage::default();
    stage.set_awake(NEVER_RESTS);
    face(&stage, FaceActivity::Idle, PRESENCE_MIN - 2.0, false, true);
    let rested = settle(&stage, 0.0);
    poll(&stage, rested + 100.0);
    assert!(
        stage.rest_asks().is_empty(),
        "a mark asked for a moment: {:?}",
        stage.rest_asks()
    );
    assert_eq!(stage.face_key(KEY).as_deref(), Some("idle"));
    // Control: the same face at PRESENCE_MIN does.
    face(&stage, FaceActivity::Idle, PRESENCE_MIN, false, true);
    let grown = settle(&stage, rested + 101.0);
    poll(&stage, grown + 0.1);
    assert!(!stage.rest_asks().is_empty());
}

#[test]
fn the_face_you_type_to_listens_and_stops_four_seconds_after_the_last_key() {
    // case: faceLife.ts:87 and TeammateBot.tsx:337 -- typed to, a resting face is `o o`, perked, LISTEN_HOLD_MS long.
    let stage = BotStage::default();
    stage.set_awake(NEVER_RESTS);
    face(&stage, FaceActivity::Idle, 56.0, true, true);
    let rested = settle(&stage, 0.0);
    stage.note_typing();
    poll(&stage, rested);
    assert_eq!(stage.face_key(KEY).as_deref(), Some("idle:listening"));
    // Listening, it is lively: its head lifted, it moves (EverydayFace `lively`).
    poll(&stage, rested + 3.95);
    assert_eq!(
        stage.face_key(KEY).as_deref(),
        Some("idle:listening"),
        "it stopped listening early"
    );
    poll(&stage, rested + 4.0);
    assert_eq!(
        stage.face_key(KEY).as_deref(),
        Some("idle"),
        "it listened past LISTEN_HOLD_MS"
    );
    // Control: a face that does not hear the composer never listens.
    let other = BotStage::default();
    other.set_awake(NEVER_RESTS);
    other.snapshot_bot_living(
        KEY,
        "tm_wren",
        FaceActivity::Idle,
        None,
        BotMotionLevel::Subtle,
        true,
        false,
        false,
        LifeAsk {
            size: 56.0,
            hears: false,
            live: false,
            moments_every: None,
        },
    );
    other.note_typing();
    poll(&other, 0.1);
    assert_eq!(other.face_key(KEY).as_deref(), Some("idle"));
}

/// A working face at `motion` stepped through `seconds`: the faces it went round, each switch-on as (the face it came in
/// for, how long), and for each step whether it was in a beat and whether it hopped.
struct AtWork {
    keys: Vec<String>,
    boots: Vec<(String, f64)>,
    steps: Vec<(bool, bool)>,
}

fn at_work(motion: BotMotionLevel, seconds: f64) -> AtWork {
    let stage = BotStage::default();
    stage.set_awake(NEVER_RESTS);
    stage.snapshot_bot_living(
        KEY,
        "tm_wren",
        FaceActivity::Working,
        None,
        motion,
        true,
        false,
        false,
        LifeAsk {
            size: 56.0,
            hears: false,
            live: false,
            moments_every: None,
        },
    );
    let (mut keys, mut boots, mut steps) = (Vec::new(), Vec::new(), Vec::new());
    let mut last = stage.face_key(KEY).unwrap();
    let mut last_boot = stage.boot(KEY);
    let mut now = 0.0;
    while now < seconds {
        now += 0.033;
        poll(&stage, now);
        let key = stage.face_key(KEY).unwrap();
        steps.push((
            key.starts_with("working:"),
            stage.rig_state(KEY) == Some(locust_core::bot_rig::BotAvatarState::Working),
        ));
        if key != last {
            keys.push(key.clone());
            last = key.clone();
        }
        let boot = stage.boot(KEY);
        if boot != last_boot {
            if let Some((_, span)) = boot {
                boots.push((key, span));
            }
            last_boot = boot;
        }
    }
    AtWork { keys, boots, steps }
}

#[test]
fn at_work_about_one_beat_in_three_comes_in_with_a_flick() {
    // case: faceLife.ts:257 -- `if (to.startsWith('working:')) return seeded(seed, count, 5) < CRT_FLICK_SHARE ? 'flick'`.
    let AtWork { keys, boots, .. } = at_work(BotMotionLevel::Subtle, 150.0);
    let beats: Vec<&String> = keys.iter().filter(|k| k.starts_with("working:")).collect();
    assert!(beats.len() >= 6, "too few beats to judge: {keys:?}");
    let flicks: Vec<&(String, f64)> = boots
        .iter()
        .filter(|(_, span)| *span == CRT_FLICK_S)
        .collect();
    assert!(
        !flicks.is_empty(),
        "no beat came in with a flick: {boots:?} of {keys:?}"
    );
    assert!(
        flicks.iter().all(|(key, _)| key.starts_with("working:")),
        "{flicks:?}"
    );
    // Control: not every beat flicks.
    assert!(flicks.len() < beats.len(), "{flicks:?} of {beats:?}");
    assert_eq!(working_lead(BotMotionLevel::Subtle), (8.0, 13.0));
}

#[test]
fn a_beat_at_work_eases_the_body_off_the_hop() {
    // case: TeammateBot.tsx:327-335 -- a beat's face is its own, with the rig's `state: 'default'`, not the hop.
    let AtWork { keys, steps, .. } = at_work(BotMotionLevel::Full, 30.0);
    assert!(
        keys.iter().any(|k| k.starts_with("working:")),
        "no beat came: {keys:?}"
    );
    assert!(
        !steps.iter().any(|&(beat, hop)| beat && hop),
        "a beat hopped"
    );
    // Control: between beats, the lead hops.
    assert!(
        steps.iter().any(|&(beat, hop)| !beat && hop),
        "the lead never hopped"
    );
}

#[test]
fn a_face_asked_for_rarer_moments_rests_until_its_own_spacing_comes_due() {
    // case: the buddy's ghost sits on screen all day, so it spaces its moments out (`LifeAsk::moments_every`).
    let stage = BotStage::default();
    stage.set_awake(NEVER_RESTS);
    let every = (30.0, 60.0);
    stage.snapshot_bot_living(
        KEY,
        "tm_wren",
        FaceActivity::Idle,
        None,
        BotMotionLevel::Subtle,
        true,
        false,
        false,
        LifeAsk { size: 56.0, hears: false, live: false, moments_every: Some(every) },
    );
    let rested = settle(&stage, 0.0);
    let due = every.0 + (every.1 - every.0) * seeded(stage.seed(KEY).unwrap(), 0, 0);
    assert!(due > gap(&stage, 0), "the spacing asked for is no rarer than the level's own");
    let mut now = rested;
    while now < due {
        assert!(!poll(&stage, now), "a face with rarer moments drew at {now}");
        now += 0.75;
    }
    assert_eq!(stage.rest_asks()[0], due);
    poll(&stage, due);
    assert!(stage.face_key(KEY).unwrap().starts_with("idle:"), "{:?}", stage.face_key(KEY));
}

// TeammateBot.tsx:421–434: the subtle bounce is absent while the working beat wears another face.
#[test]
fn a_working_beat_suspends_the_subtle_wrapper_bounce() {
    let stage = BotStage::default();
    stage.set_awake(NEVER_RESTS);
    stage.snapshot_bot_living(KEY, "tm_wren", FaceActivity::Working, None, BotMotionLevel::Subtle,
        true, false, false, LifeAsk { size: 56.0, hears: false, live: false, moments_every: None });
    let mut saw = [false; 2];
    for frame in 1..2400 {
        poll(&stage, f64::from(frame) * 0.033);
        let beat = stage.face_key(KEY).unwrap().starts_with("working:");
        assert_eq!(stage.bounces(KEY), !beat, "the subtle wrapper bounces only between beats");
        saw[usize::from(beat)] = true;
        if saw == [true, true] { break; }
    }
    assert_eq!(saw, [true, true], "the actual face life exercised both poses");
}
