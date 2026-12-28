use super::*;
use crate::buddy::{next_wake_ms, on_event, overlay_size, pet_changed, step_desk, Moment, DONE_SHOW_MS, GAP, PET_KEY, PET_SIDE_ROOM, PILL_W};
use locust_core::buddy::settings::{BuddySettings, Corner};
use locust_core::buddy::BuddyState;
use serde_json::{json, Value};

const T0: u64 = 1_800_000_000_000;

fn hook(s: &mut State, event: &str, extra: Value, now: u64) {
    let mut body = json!({ "session_id": "a", "cwd": "/w/now-coding", "hook_event_name": event });
    body.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    on_event(s, body, None, &Moment { now_ms: now, minute_of_day: 720, front_app: None, owner_app: None });
}

fn working(helpers: usize) -> State {
    let mut s = State::new(BuddySettings::default());
    hook(&mut s, "UserPromptSubmit", json!({}), T0);
    for n in 0..helpers {
        hook(&mut s, "SubagentStart", json!({ "agent_id": format!("h{n}"), "agent_type": "Explore" }), T0);
    }
    s
}

/// The running helper's step, to `now`.
fn step(s: &mut State, now: u64) -> Option<Desk> {
    s.set_now(now);
    step_desk(s, now);
    Desk::at(s, now)
}

fn drawn(s: State, now: u64) -> Vec<rune::ElementInfo> {
    let mut s = s;
    step(&mut s, now);
    let size = overlay_size(&s);
    let mut rt = rune::Runtime::new(s, |s, cx| crate::buddy_view::view(s, cx), size, rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.elements()
}

fn rect(all: &[rune::ElementInfo], key: &str) -> [f32; 4] {
    all.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}")).rect
}

#[test]
fn the_desk_comes_with_the_work_and_packs_away_after_it() {
    let mut s = State::new(BuddySettings::default());
    assert_eq!(step(&mut s, T0), None, "nothing going on, only the buddy");
    let alone = overlay_size(&s);
    hook(&mut s, "UserPromptSubmit", json!({}), T0);
    let coming = step(&mut s, T0).expect("a desk");
    assert!(coming.size < 0.1, "it grows out of the ground");
    assert_eq!(step(&mut s, T0 + 5_000).map(|d| (d.screen, d.size)), Some((Screen::Thinking, 1.0)));
    assert!(overlay_size(&s).0 > alone.0);
    hook(&mut s, "Stop", json!({}), T0 + 10_000);
    assert_eq!(step(&mut s, T0 + 10_100).map(|d| d.screen), Some(Screen::Done));
    let over = T0 + 10_000 + DONE_SHOW_MS;
    let going = step(&mut s, over + COMES_MS / 2).expect("on its way out");
    assert!(going.screen == Screen::Done);
    assert_eq!(step(&mut s, over + COMES_MS * 2), None);
    assert_eq!(overlay_size(&s), alone);
}

#[test]
fn the_pet_stays_exactly_where_it_is_in_every_corner() {
    for corner in [Corner::BottomRight, Corner::BottomLeft, Corner::TopRight, Corner::TopLeft] {
        for asks in [false, true] {
            let mut s = working(3);
            s.settings.corner = corner;
            if asks {
                hook(&mut s, "PermissionRequest", json!({ "tool_name": "Bash", "tool_input": { "command": "ls" }, "agent_id": "h1" }), T0 + 10);
            }
            let (right, bottom) = (matches!(corner, Corner::BottomRight | Corner::TopRight), matches!(corner, Corner::BottomRight | Corner::BottomLeft));
            let all = drawn(s, T0 + 5_000);
            let whole = rect(&all, "buddy");
            let pet = rect(&all, PET_KEY);
            // From the overlay's own corner, as when the pet is alone.
            let from_side = if right { whole[2] - pet[0] - PET } else { pet[0] };
            let from_end = if bottom { whole[3] - pet[1] - PET } else { pet[1] };
            assert_eq!((from_side, from_end), (PET_SIDE_ROOM, if bottom { 0.0 } else { PET_HEADROOM }), "{corner:?}, asks {asks}");
            let computer = rect(&all, "buddy-computer");
            assert!((computer[1] + computer[3] - pet[1] - PET).abs() < 0.6, "one ground: {computer:?} and {pet:?}, {corner:?}, asks {asks}");
            assert_eq!(computer[0] < pet[0], right, "it stands on the inner side");
            for e in &all {
                assert!(e.rect[0] >= -0.5 && e.rect[0] + e.rect[2] <= whole[2] + 0.5 || e.key.as_deref() != Some("buddy-desk"), "{e:?}");
            }
        }
    }
}

#[test]
fn a_bubble_never_covers_the_desk() {
    for corner in [Corner::BottomRight, Corner::TopRight] {
        let mut s = working(2);
        s.settings.corner = corner;
        hook(&mut s, "PermissionRequest", json!({ "tool_name": "Bash", "tool_input": { "command": "ls" } }), T0 + 10);
        let all = drawn(s, T0 + 5_000);
        let (desk, open) = (rect(&all, "buddy-desk"), rect(&all, "buddy-open"));
        assert!(open[1] + open[3] <= desk[1] || open[1] >= desk[1] + desk[3], "{corner:?}: Open {open:?}, desk {desk:?}");
        assert!(rect(&all, "buddy")[2] >= PET + 2.0 * PET_SIDE_ROOM + GAP + PILL_W);
    }
}

#[test]
fn each_helper_is_a_small_buddy_and_a_crowd_is_a_number() {
    let count = |helpers| drawn(working(helpers), T0 + 5_000).iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("buddy-mini-"))).count();
    assert_eq!([count(0), count(1), count(4), count(9)], [0, 1, 4, MINIS]);
    let all = drawn(working(9), T0 + 5_000);
    assert!(all.iter().any(|e| e.text.as_deref() == Some("+4")));
    assert!(drawn(working(5), T0 + 5_000).iter().all(|e| e.text.as_deref().is_none_or(|t| !t.starts_with('+'))));
}

#[test]
fn a_helper_that_waits_puts_its_hand_up_and_is_never_left_out() {
    let mut s = working(7);
    hook(&mut s, "PermissionRequest", json!({ "tool_name": "Bash", "tool_input": { "command": "ls" }, "agent_id": "h6" }), T0 + 10);
    let desk = step(&mut s, T0 + 5_000).unwrap();
    let ids: Vec<&str> = desk.minis.iter().map(|m| m.id.as_str()).collect();
    assert_eq!((ids, desk.screen), (vec!["h0", "h1", "h2", "h3", "h6"], Screen::Asking));
    assert!(matches!(desk.minis[4].pose, Pose::WaveHigh | Pose::WaveLow));
    assert_eq!(desk.minis.iter().filter(|m| m.asks).count(), 1);
    // One that was on show already waves from where it stands.
    let mut s = working(3);
    hook(&mut s, "PermissionRequest", json!({ "tool_name": "Bash", "tool_input": { "command": "ls" }, "agent_id": "h2" }), T0 + 10);
    let desk = step(&mut s, T0 + 5_000).unwrap();
    assert_eq!(desk.minis.iter().map(|m| (m.id.as_str(), m.asks)).collect::<Vec<_>>(), [("h0", false), ("h1", false), ("h2", true)]);
}

#[test]
fn allow_in_the_bubble_puts_the_hand_down() {
    let mut s = working(1);
    let body = json!({ "session_id": "a", "cwd": "/w/now-coding", "hook_event_name": "PermissionRequest", "tool_name": "Bash", "tool_input": { "command": "npm test" }, "agent_id": "h0" });
    let (answer, reply) = locust_core::buddy::listener::Answer::channel();
    let at = Moment { now_ms: T0 + 10, minute_of_day: 720, front_app: None, owner_app: None };
    crate::buddy::on_event_held(&mut s, body, None, &at, Some(answer));
    assert!(step(&mut s, T0 + 1_000).unwrap().minis[0].asks);
    crate::buddy::answer_pressed(&mut s, &key("a"), crate::buddy::Choice::Allow);
    assert!(reply.try_recv().is_ok(), "the yes went out");
    let desk = step(&mut s, T0 + 1_100).unwrap();
    assert!(!desk.minis[0].asks && desk.screen != Screen::Asking);
}

fn key(id: &str) -> locust_core::buddy::Key {
    locust_core::buddy::Key { source: locust_core::buddy::Source::ClaudeCode, id: id.to_owned() }
}

#[test]
fn when_a_helper_leaves_the_others_move_up_without_a_jump() {
    let mut s = working(2);
    step(&mut s, T0);
    hook(&mut s, "SubagentStop", json!({ "agent_id": "h0" }), T0 + 2_000);
    let mut last: Option<f32> = None;
    for now in (T0 + 1_900..T0 + 4_000).step_by(16) {
        step(&mut s, now);
        let size = overlay_size(&s);
        let mut rt = rune::Runtime::new(std::mem::take(&mut s), |s, cx| crate::buddy_view::view(s, cx), size, rune::Env::new(true, 1.0));
        rt.frame(0.0);
        // From the overlay's right edge, where the pet stands: the window itself may change width.
        let at = size.0 - rect(&rt.elements(), "buddy-mini-h1")[0];
        assert!(last.is_none_or(|before| (before - at).abs() < 9.0), "from {last:?} to {at} at {} ms", now - T0);
        last = Some(at);
        s = std::mem::take(&mut rt.state);
    }
    assert!(last.is_some_and(|at| at < PET + 2.0 * PET_SIDE_ROOM + GAP + COMPUTER.0 + BESIDE + MINI + 1.0), "it ends beside the computer: {last:?}");
}

#[test]
fn every_kind_of_buddy_has_helpers_of_its_own_kind() {
    let mut kinds: Vec<(Option<&str>, bool)> = vec![(None, false), (None, true)];
    let ids: Vec<String> = crate::buddy_pixel::choices().into_iter().map(|pet| pet.id).collect();
    kinds.extend(ids.iter().flat_map(|id| [(Some(id.as_str()), false), (Some(id.as_str()), true)]));
    for (id, ascii) in kinds {
        let mut s = working(2);
        s.settings.pet = id.map(|id| (crate::buddy_pixel::SOURCE.to_owned(), id.to_owned()));
        s.settings.ascii = ascii;
        pet_changed(&mut s, None);
        if id.is_some() && !ascii {
            for colour in 0..LIDS.len() {
                assert!(s.minis.get(colour, Pose::TypeLeft).is_some() && s.minis.get(colour, Pose::TypeRight).is_some(), "{id:?}");
            }
        }
        let all = drawn(s, T0 + 5_000);
        assert_eq!(all.iter().filter(|e| e.label.as_deref() == Some("Helper: Explore, working")).count(), 2, "{id:?}, ascii {ascii}");
    }
}

#[test]
fn switched_off_or_with_the_dot_only_there_is_no_desk() {
    let mut s = working(2);
    crate::buddy_dot::dot_picked(&mut s, "desk", None);
    assert_eq!(step(&mut s, T0 + 5_000), None);
    crate::buddy_dot::dot_picked(&mut s, "desk", None);
    assert!(step(&mut s, T0 + 5_000).is_some());
    s.settings.look = Look::DotOnly;
    assert_eq!(step(&mut s, T0 + 5_100), None);
}

/// Between two wakes nothing changes, and it wakes no more than six times a second once everything has come.
#[test]
fn a_busy_desk_wakes_a_few_times_a_second_and_says_when() {
    let mut s = working(4);
    hook(&mut s, "PreToolUse", json!({ "tool_name": "Bash", "tool_use_id": "1", "tool_input": {} }), T0 + 5);
    step(&mut s, T0 + 10);
    let mut now = T0 + 1_000;
    step(&mut s, now);
    let mut wakes = 0;
    while now < T0 + 11_000 {
        let next = next_change(&s, now).expect("it is moving");
        let desk = Desk::at(&s, now);
        assert_eq!(Desk::at(&s, next - 1), desk, "nothing changes before the wake");
        now = next;
        step(&mut s, now);
        wakes += 1;
    }
    assert!(wakes <= 60, "{wakes} wakes in ten seconds");
}

#[test]
fn a_quiet_desk_asks_for_nothing() {
    let mut s = State::new(BuddySettings::default());
    hook(&mut s, "UserPromptSubmit", json!({}), T0);
    hook(&mut s, "Stop", json!({}), T0 + 1_000);
    for now in [T0 + 1_100, T0 + 1_000 + DONE_SHOW_MS, T0 + 60_000] {
        step(&mut s, now);
    }
    assert_eq!(next_change(&s, T0 + 60_000), None);
    assert_eq!(s.board.next_change(T0 + 60_000, DONE_SHOW_MS), None);
}

#[test]
fn asked_for_less_motion_the_desk_stands_still() {
    let mut s = working(2);
    s.note_reduced_motion(true);
    let first = step(&mut s, T0 + 1).unwrap();
    assert_eq!(first.size, 1.0);
    assert!(first.minis.iter().all(|m| m.size == 1.0 && m.up == 0.0));
    for ms in [400, 1_700, 9_000] {
        assert_eq!(Desk::at(&s, T0 + ms).as_ref(), Some(&first));
    }
    assert_eq!(next_change(&s, T0 + 9_000), None);
}

#[test]
fn the_buddy_goes_back_to_work_when_another_chat_is_still_at_it() {
    let mut s = working(0);
    let other = |s: &mut State, event: &str, now| {
        on_event(s, json!({ "session_id": "b", "cwd": "/w/other", "hook_event_name": event }), None, &Moment { now_ms: now, minute_of_day: 720, front_app: None, owner_app: None });
    };
    other(&mut s, "UserPromptSubmit", T0 + 10);
    other(&mut s, "Stop", T0 + 1_000);
    assert_eq!(s.mood(T0 + 1_001), BuddyState::Ready);
    step(&mut s, T0 + 1_001);
    let wake = next_wake_ms(&s, T0 + 1_001).unwrap();
    assert!(wake <= T0 + 1_000 + DONE_SHOW_MS);
    assert_eq!(s.mood(T0 + 1_000 + DONE_SHOW_MS), BuddyState::Working);
}
