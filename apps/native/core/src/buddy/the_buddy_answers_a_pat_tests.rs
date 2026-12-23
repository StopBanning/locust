//! Petting, startling, peeking and dozing, by the clock.
use super::*;
use serde_json::json;

const T: u64 = 1_800_000_000_000;
const WORKING: Around = Around { working: true, resting: false, idle_ms: Some(0) };

fn resting(idle_ms: u64) -> Around {
    Around { working: false, resting: true, idle_ms: Some(idle_ms) }
}

fn hook(event: &str, session: &str, tool: &str) -> Value {
    json!({ "hook_event_name": event, "session_id": session, "tool_use_id": tool })
}

fn playing(p: &Play, now: u64) -> Option<&'static str> {
    p.act(now).map(|act| act.name)
}

#[test]
fn one_click_opens_the_list_and_two_quick_ones_pet_it() {
    let mut p = Play::default();
    assert!(!p.click(T));
    assert!(!p.list_due(T + 100), "it waits for a second click");
    assert_eq!(p.next_wake(T, true, 33), Some(T + DOUBLE_CLICK_MS));
    assert!(p.list_due(T + DOUBLE_CLICK_MS));
    assert!(!p.list_due(T + DOUBLE_CLICK_MS), "once");
    let mut p = Play::default();
    assert!(!p.click(T));
    assert!(p.click(T + 150));
    assert!(!p.list_due(T + 5_000), "a pat never opens the list");
    // Petting goes on with every click; once it has stopped, a click is a click again.
    assert!(p.click(T + 1_000));
    p.step(T + 9_000, WORKING);
    assert!(!p.click(T + 9_000));
    // Control: two slow clicks are two clicks.
    let mut p = Play::default();
    assert!(!p.click(T));
    assert!(p.list_due(T + 400));
    assert!(!p.click(T + 500));
}

#[test]
fn a_pat_squeezes_its_eyes_then_gets_a_happy_move_and_ends() {
    let mut p = Play::default();
    assert_eq!(p.face(T), None);
    p.click(T);
    p.click(T + 100);
    let at = T + 100;
    assert_eq!(p.face(at).unwrap().eyes, Some([">", "<"]));
    let face = p.face(at + SQUEEZE_MS).expect("the move");
    assert!(face.lively && face.eyes != Some([">", "<"]));
    p.step(at + 4_000, WORKING);
    assert_eq!(p.face(at + 4_000), None, "back to its everyday face");
    assert_eq!(p.next_wake(at + 4_000, true, 33), None, "and nothing is left to wake for");
}

#[test]
fn no_move_comes_twice_running_and_every_fourth_is_the_flip() {
    let mut p = Play::default();
    p.click(T);
    let mut names = Vec::new();
    for i in 0..24 {
        let at = T + 100 + i * 500;
        assert!(p.click(at));
        names.push(playing(&p, at + SQUEEZE_MS).unwrap());
    }
    assert!(names.windows(2).all(|w| w[0] != w[1]), "{names:?}");
    for (i, name) in names.iter().enumerate() {
        assert_eq!(*name == "flip", (i + 1) % 4 == 0, "{names:?}");
    }
    let mut seen = names.clone();
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen.len(), PET_MOVES.len() + 1, "every move turns up: {names:?}");
}

#[test]
fn hearts_rise_and_fade_and_hang_still_when_less_motion_is_asked_for() {
    let mut p = Play::default();
    p.click(T);
    p.click(T + 100);
    let at = T + 100;
    let height = |now| p.hearts(now, true).iter().map(|h| h.up).fold(0.0, f64::max);
    assert_eq!(p.hearts(at + 600, true).len(), 5);
    assert!(height(at + 900) > height(at + 400));
    for ms in 0..HEARTS_MS {
        for h in p.hearts(at + ms, true) {
            assert!((-1.0..=1.0).contains(&h.x) && (0.0..=1.0).contains(&h.up) && (0.0..=1.0).contains(&h.alpha) && (0.0..=1.0).contains(&h.size), "{h:?}");
        }
    }
    assert!(p.hearts(at + HEARTS_MS, true).is_empty());
    assert_eq!(p.hearts(at + 100, false), p.hearts(at + 900, false));
    assert_eq!(p.hearts(at + 100, false).len(), 1);
}

#[test]
fn a_failed_tool_startles_it_now_and_then_only_while_it_shows_work() {
    let mut p = Play::default();
    p.heard(&hook("PostToolUseFailure", "a", "t1"), true, T);
    assert_eq!(playing(&p, T), Some("startle"));
    p.step(T + 2_000, WORKING);
    p.heard(&hook("PostToolUseFailure", "a", "t2"), true, T + 2_000);
    assert_eq!(playing(&p, T + 2_000), None, "not for each of a run of failures");
    p.heard(&hook("PostToolUseFailure", "a", "t3"), true, T + STARTLE_EVERY_MS);
    assert_eq!(playing(&p, T + STARTLE_EVERY_MS), Some("startle"));
    // Control: a session that needs you is what it shows, so it keeps that face; and a tool that worked is nothing.
    let mut p = Play::default();
    p.heard(&hook("PostToolUseFailure", "a", "t1"), false, T);
    p.heard(&hook("PostToolUse", "a", "t2"), true, T);
    assert_eq!(playing(&p, T), None);
}

#[test]
fn a_tool_that_runs_long_gets_a_look_every_so_often() {
    let mut p = Play::default();
    p.heard(&hook("PreToolUse", "a", "build"), true, T);
    p.heard(&hook("PreToolUse", "b", "other"), true, T + 1);
    p.heard(&hook("PostToolUse", "b", "other"), true, T + 500);
    assert_eq!(p.next_wake(T, true, 33), Some(T + PEEK_AFTER_MS));
    p.step(T + PEEK_AFTER_MS - 1, WORKING);
    assert_eq!(playing(&p, T + PEEK_AFTER_MS - 1), None);
    p.step(T + PEEK_AFTER_MS, WORKING);
    assert_eq!(playing(&p, T + PEEK_AFTER_MS), Some("peek"));
    let later = T + PEEK_AFTER_MS + 5_000;
    p.step(later, WORKING);
    assert_eq!(playing(&p, later), None);
    assert_eq!(p.next_wake(later, true, 33), Some(T + PEEK_AFTER_MS + PEEK_EVERY_MS));
    // The turn ending ends its tools, one that was refused and never said so among them.
    p.heard(&hook("Stop", "a", ""), true, later);
    assert_eq!(p.next_wake(later, true, 33), None);
}

#[test]
fn it_dozes_while_you_are_away_and_is_glad_when_you_are_back() {
    let mut p = Play::default();
    p.step(T, resting(60_000));
    assert_eq!(p.face(T), None);
    assert_eq!(p.next_wake(T, true, 33), Some(T + DOZE_AFTER_MS - 60_000), "one look, when you could have been away long enough");
    p.step(T + 10_000, resting(DOZE_AFTER_MS));
    let asleep = p.face(T + 10_000).expect("asleep");
    assert_eq!((asleep.eyes, asleep.state, asleep.lively), (Some(["c", "c"]), Some(BotAvatarState::Sleeping), false));
    assert_eq!(p.next_wake(T + 10_000, true, 33), Some(T + 10_000 + BACK_CHECK_MS));
    p.step(T + 13_000, resting(DOZE_AFTER_MS + 3_000));
    assert_eq!(p.face(T + 13_000), Some(asleep), "one sleep, not a new one each look");
    p.step(T + 16_000, resting(200));
    assert_eq!(playing(&p, T + 16_000), Some("back"));
    // Work wakes it with no welcome, and where nobody knows whether you are there it never dozes nor looks.
    let mut p = Play::default();
    p.step(T, resting(DOZE_AFTER_MS));
    p.step(T + 1, Around { idle_ms: Some(DOZE_AFTER_MS), ..WORKING });
    assert_eq!((p.face(T + 1), p.next_wake(T + 1, true, 33)), (None, None));
    p.step(T + 2, Around { working: false, resting: true, idle_ms: None });
    assert_eq!((p.face(T + 2), p.next_wake(T + 2, true, 33)), (None, None));
}
