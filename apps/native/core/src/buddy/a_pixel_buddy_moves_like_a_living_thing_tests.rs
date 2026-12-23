use super::*;
use crate::buddy::play::{PET_MOVES, SQUEEZE_MS, TRICK};

const MOODS: [Doing; 5] = [Doing::Resting, Doing::Working, Doing::Asking, Doing::Finished, Doing::Stuck];

fn everything() -> Vec<(Doing, u64)> {
    let mut all: Vec<(Doing, u64)> = MOODS.iter().map(|mood| (*mood, 90_000)).collect();
    all.extend(PET_MOVES.iter().chain([&TRICK]).map(|act| (Doing::Act(act.name), act.ms)));
    all.extend([(Doing::Act("startle"), 1_200), (Doing::Act("peek"), PEEK_MS), (Doing::Act("back"), 1_600), (Doing::Act("doze"), 70_000)]);
    all.extend([(Doing::Squeezed, SQUEEZE_MS), (Doing::Landed, LANDED_MS)]);
    all
}

#[test]
fn it_holds_exactly_as_long_as_it_says() {
    for (doing, ms) in everything() {
        let mut t = 0;
        while t < ms {
            let now = stance(doing, t, false);
            let until = now.holds_ms.map_or(ms, |holds| t + holds);
            for at in (t..until.min(ms)).step_by(7).chain([until.min(ms).max(t + 1) - 1]) {
                assert!(stance(doing, at, false).looks_like(&now), "{doing:?}: held from {t} to {until}, but changed by {at}");
            }
            t = until.max(t + 16);
        }
    }
}

#[test]
fn it_never_sinks_leaves_its_window_or_jumps_across_a_frame() {
    for (doing, ms) in everything() {
        let mut before: Option<Stance> = None;
        for t in (0..ms).step_by(8) {
            let now = stance(doing, t, false);
            assert!((0.0..=0.36).contains(&now.up), "{doing:?} at {t}: up {}", now.up);
            assert!((0.7..=1.13).contains(&now.tall) && (0.9..=1.25).contains(&now.wide), "{doing:?} at {t}: {now:?}");
            assert!(now.across.abs() <= 0.06, "{doing:?} at {t}");
            if let Some(before) = before {
                let turned = (now.tilt - before.tilt).rem_euclid(360.0);
                assert!(turned.min(360.0 - turned) < 9.0, "{doing:?} at {t}: tilted {} to {}", before.tilt, now.tilt);
                assert!((now.up - before.up).abs() < 0.045 && (now.tall - before.tall).abs() < 0.07, "{doing:?} at {t}: {before:?} to {now:?}");
            }
            before = Some(now);
        }
    }
}

#[test]
fn at_rest_it_blinks_unevenly_has_its_moments_and_is_mostly_still() {
    let (mut blinks, mut moving, mut poses) = (Vec::new(), 0, std::collections::HashSet::new());
    let mut shut = false;
    let ms = 5 * 60_000;
    for t in (1_000..ms).step_by(10) {
        let now = stance(Doing::Resting, t, false);
        poses.insert(now.pose as usize);
        moving += u64::from(now.holds_ms == Some(0)) * 10;
        let shuts = now.pose == Pose::Blink && now.tall == 1.0 && now.tilt == 0.0;
        if shuts && !shut {
            blinks.push(t);
        }
        shut = shuts;
    }
    let gaps: std::collections::HashSet<u64> = blinks.windows(2).map(|w| (w[1] - w[0]) / 100).collect();
    assert!(blinks.len() > 50 && gaps.len() > 20, "{} blinks, {} different gaps", blinks.len(), gaps.len());
    assert!(moving * 100 / ms < 15, "it moves {}% of a rest", moving * 100 / ms);
    for pose in [Pose::Think, Pose::Jump, Pose::WaveHigh] {
        assert!(poses.contains(&(pose as usize)), "never {pose:?}");
    }
}

#[test]
fn at_work_it_types_with_both_hands_in_bursts_and_looks_up_to_think() {
    let (mut hands, mut longest, mut thought) = ([0, 0], 0, 0);
    let mut t = 1_000;
    while t < 60_000 {
        let now = stance(Doing::Working, t, false);
        let holds = now.holds_ms.expect("work goes on").max(16);
        match now.pose {
            Pose::TypeLeft => hands[0] += 1,
            Pose::TypeRight => hands[1] += 1,
            Pose::Think => thought += holds,
            other => panic!("{other:?} at work"),
        }
        if now.pose != Pose::Think {
            longest = longest.max(holds);
        }
        t += holds;
    }
    assert!(hands[0] > 100 && hands[1] > 100, "{hands:?}");
    assert!(longest > 400, "it never takes a breath: {longest}");
    assert!((3_000..15_000).contains(&thought), "{thought} ms of thinking in a minute");
}

#[test]
fn the_trick_goes_right_over_in_the_air_and_lands_on_its_feet() {
    let upside_down = stance(Doing::Act("flip"), 500, false);
    assert_eq!((upside_down.pose, upside_down.tilt), (Pose::Jump, 180.0));
    assert!(upside_down.up > 0.3);
    let end = stance(Doing::Act("flip"), TRICK.ms, false);
    assert_eq!((end.tilt, end.up, end.tall), (0.0, 0.0, 1.0));
}

#[test]
fn every_act_play_can_start_has_moves_of_its_own() {
    for act in PET_MOVES.iter().chain([&TRICK]) {
        assert!((0..act.ms).any(|t| stance(Doing::Act(act.name), t, false).holds_ms == Some(0)), "{} never moves", act.name);
    }
}

#[test]
fn a_finish_is_cheered_then_rested_from() {
    assert!((0..HOORAY_MS).any(|t| stance(Doing::Finished, t, false).up > 0.29));
    assert_eq!(stance(Doing::Finished, HOORAY_MS + 40_000, false).up, 0.0);
    assert!(stance(Doing::Finished, HOORAY_MS, false).holds_ms > Some(0));
}

#[test]
fn a_doze_breathes_with_zs_for_a_minute_then_costs_nothing() {
    assert!(!zs(3_000).is_empty());
    assert!(zs(DOZE_BREATHES_MS).is_empty());
    assert!(zs(DOZE_BREATHES_MS - 40).iter().all(|z| z.alpha < 0.15), "none is cut off in the air");
    assert_eq!(stance(Doing::Act("doze"), DOZE_BREATHES_MS, false).holds_ms, None);
}

#[test]
fn asked_for_less_motion_it_only_changes_pose() {
    for (doing, ms) in everything() {
        for t in (0..ms).step_by(500) {
            let now = stance(doing, t, true);
            assert_eq!((now.up, now.across, now.tall, now.tilt, now.holds_ms), (0.0, 0.0, 1.0, 0.0, None), "{doing:?}");
        }
    }
}

#[test]
fn carried_it_swings_out_behind_the_hand_and_settles() {
    let mut swing = Swing::default();
    for _ in 0..10 {
        swing.pulled(12.0);
        swing.step(16);
    }
    assert!(swing.tilt > 8.0 && swing.tilt <= SWING_MOST, "{}", swing.tilt);
    let mut other_way = false;
    for _ in 0..150 {
        swing.step(16);
        other_way |= swing.tilt < -0.5;
    }
    assert!(other_way && swing.at_rest(), "{swing:?}");
}
