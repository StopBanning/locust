use super::*;
use crate::buddy_view::drawn_ghost;
use crate::look::bot_stage::{FaceDrawing, PresenceDot};
use locust_core::bot_spec::BotFace;

/// Some afternoon in 2027, as milliseconds since the Unix epoch.
const T0: u64 = 1_800_000_000_000;

fn hook(s: &mut State, event: &str, extra: Value, at_ms: u64) {
    let mut body = json!({ "session_id": "ghost-1", "cwd": "/Users/you/now-coding", "hook_event_name": event });
    if let (Some(body), Value::Object(extra)) = (body.as_object_mut(), extra) {
        body.extend(extra);
    }
    on_event(s, body, None, &Moment { now_ms: at_ms, minute_of_day: 12 * 60, front_app: None, owner_app: None });
}

/// A buddy whose one session is in `state`, its pet clock where the poll would have put it: the top state began at T0.
fn in_state(state: BuddyState) -> State {
    let mut s = State::default();
    match state {
        BuddyState::Idle => {}
        BuddyState::Working => hook(&mut s, "UserPromptSubmit", json!({}), T0),
        BuddyState::NeedsYou => {
            hook(&mut s, "UserPromptSubmit", json!({}), T0);
            hook(&mut s, "PermissionRequest", json!({ "tool_name": "Bash", "tool_input": { "command": "ls" } }), T0);
        }
        BuddyState::Ready => {
            hook(&mut s, "UserPromptSubmit", json!({}), T0);
            hook(&mut s, "Stop", json!({ "last_assistant_message": "Done." }), T0);
        }
        BuddyState::Blocked => {
            hook(&mut s, "UserPromptSubmit", json!({}), T0);
            hook(&mut s, "StopFailure", json!({ "error": "rate_limit" }), T0);
        }
    }
    assert_eq!(s.board.top(), state);
    s.now_ms = T0;
    s.pet_since = (state, T0);
    s
}

fn runtime(s: State) -> rune::Runtime<State> {
    let mut rt = rune::Runtime::new(s, |s, cx| crate::buddy_view::view(s, cx), SCENE_SIZE, rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

/// Steps the window's clock and the ghost's stage from `from_s` for `span_s`, as the running helper's poll does.
fn step(rt: &mut rune::Runtime<State>, from_s: f64, span_s: f64) -> f64 {
    let mut tx = rune::Tx::default();
    let mut t = from_s;
    while t < from_s + span_s {
        rt.frame(1.0 / 30.0);
        rt.state.bot_stage.poll(t, false, true, &mut tx);
        t += 1.0 / 30.0;
    }
    t
}

#[test]
fn with_no_pet_chosen_the_buddy_is_the_violet_ghost_with_a_screen_face() {
    let rt = runtime(State::default());
    let (with, screen) = drawn_ghost().expect("the ghost is drawn");
    let FaceDrawing::Bot { shape, face, hue, size, .. } = with else { panic!("drawn as a bot, not Codex Buddy: {with:?}") };
    assert_eq!((shape.as_str(), face, hue.as_str(), size), (GHOST_SHAPE, BotFace::Eyes, GHOST_HUE, PET));
    assert_eq!((GHOST_SHAPE, GHOST_HUE), ("ghost", "violet"));
    assert!(screen, "its face is the computer screen");
    assert!(locust_core::bot_spec::HUES.contains(&GHOST_HUE));
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("buddy-ghost")));
    assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("buddy-face")), "the plain round face is gone");
}

#[test]
fn a_chosen_pet_still_wins_over_the_ghost() {
    let mut s = State::new(BuddySettings { pet: Some(("bundled".into(), "some-pet".into())), ..BuddySettings::default() });
    let images = rune::ImageCache::new(Arc::new(|| {}));
    s.sheet = PetSheet::Ready { cells: HashMap::from([((0, 0), images.rgba(1, 1, vec![255u8, 0, 0, 255]))]), rows: 9 };
    let rt = runtime(s);
    assert_eq!(drawn_ghost(), None, "the pet is drawn, not the ghost");
    assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("buddy-ghost")));
    assert_eq!(rt.state.bot_stage.desired_activity(GHOST_SLOT), None);
    // Control: the same pet before its sheet is ready has the ghost standing in, as a teammate's bot does.
    let s = State::new(BuddySettings { pet: Some(("bundled".into(), "some-pet".into())), ..BuddySettings::default() });
    let rt = runtime(s);
    assert!(drawn_ghost().is_some());
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("buddy-ghost")));
}

#[test]
fn each_board_state_puts_the_ghost_in_its_mood() {
    let cases = [
        (BuddyState::NeedsYou, FaceActivity::Waiting, Some(PresenceDot::Waiting), true),
        (BuddyState::Blocked, FaceActivity::Blocked, Some(PresenceDot::Blocked), false),
        (BuddyState::Ready, FaceActivity::Done, None, false),
        (BuddyState::Working, FaceActivity::Working, Some(PresenceDot::Working), false),
        (BuddyState::Idle, FaceActivity::Idle, None, false),
    ];
    for (state, activity, dot, ringed) in cases {
        let rt = runtime(in_state(state));
        assert_eq!(rt.state.bot_stage.desired_activity(GHOST_SLOT), Some(activity), "{state:?}");
        let Some((FaceDrawing::Bot { presence, ring, .. }, _)) = drawn_ghost() else { panic!("{state:?}: no ghost") };
        assert_eq!((presence, ring), (dot, ringed), "{state:?}: the teammate face's dot, and the amber ring only when it waits");
    }
}

#[test]
fn a_finish_hops_for_a_moment_then_the_ghost_rests() {
    let mut rt = runtime(in_state(BuddyState::Ready));
    assert_eq!(rt.state.bot_stage.desired_activity(GHOST_SLOT), Some(FaceActivity::Done));
    // The hop's frames are scheduled, none past its end.
    let wake = next_wake_ms(&rt.state, T0 + 100).expect("the hop moves");
    assert!(wake > T0 + 100 && wake <= T0 + DONE_HOP_MS, "{wake}");
    // Once the hop is over the ghost rests as Idle and, once settled, nothing is scheduled.
    rt.update(|s, _| s.now_ms = T0 + DONE_HOP_MS);
    rt.frame(0.0);
    assert_eq!(rt.state.bot_stage.desired_activity(GHOST_SLOT), Some(FaceActivity::Idle));
    step(&mut rt, 0.0, 4.0);
    assert_eq!(rt.state.bot_stage.active_count(), 0, "settled");
    assert_eq!(next_wake_ms(&rt.state, T0 + DONE_HOP_MS + 4_000), None);
    // Control: still inside the hop, the same buddy has a frame to come.
    assert!(next_wake_ms(&rt.state, T0 + DONE_HOP_MS - 500).is_some());
}

#[test]
fn an_idle_ghost_schedules_nothing_and_a_working_one_does() {
    let mut rt = runtime(in_state(BuddyState::Idle));
    assert_eq!(next_wake_ms(&rt.state, T0), None);
    step(&mut rt, 0.0, 2.0);
    assert_eq!(rt.state.bot_stage.wake_count(), 0, "the stage asked for no frame");
    assert_eq!(next_wake_ms(&rt.state, T0 + 2_000), None);
    // Control: Working, the ghost's next frame comes long before the next sweep.
    let mut rt = runtime(in_state(BuddyState::Working));
    assert_eq!(next_wake_ms(&rt.state, T0), Some(T0 + GHOST_STEP_MS));
    step(&mut rt, 0.0, 2.0);
    assert!(rt.state.bot_stage.wake_count() > 10, "the stage stepped the working ghost");
}

#[test]
fn a_blocked_ghost_settles_and_stops_asking_for_frames() {
    let mut rt = runtime(in_state(BuddyState::Working));
    let t = step(&mut rt, 0.0, 1.0);
    rt.update(|s, _| hook(s, "StopFailure", json!({ "error": "rate_limit" }), T0 + 1_000));
    rt.frame(0.0);
    assert_eq!(rt.state.bot_stage.desired_activity(GHOST_SLOT), Some(FaceActivity::Blocked));
    // Its screen flicks and the body eases down, then it is still.
    let t = step(&mut rt, t, 4.0);
    let settled = rt.state.bot_stage.wake_count();
    step(&mut rt, t, 2.0);
    assert_eq!(rt.state.bot_stage.wake_count(), settled, "no frame once settled");
    assert_eq!(rt.state.bot_stage.active_count(), 0);
    assert_eq!(next_wake_ms(&rt.state, T0 + 7_000), None, "a blocked board is at rest");
    // Control: a working ghost over the same span keeps asking.
    let mut rt = runtime(in_state(BuddyState::Working));
    let t = step(&mut rt, 0.0, 5.0);
    let before = rt.state.bot_stage.wake_count();
    step(&mut rt, t, 2.0);
    assert!(rt.state.bot_stage.wake_count() > before);
}

#[test]
fn asked_for_less_motion_the_ghost_schedules_no_frames() {
    let s = in_state(BuddyState::Working);
    s.reduced_motion.set(true);
    // Only the sweep is left: a live board is still checked on.
    assert_eq!(next_wake_ms(&s, T0), Some(T0 + SWEEP_EVERY_MS));
    let mut rt = rune::Runtime::new(s, |s, cx| crate::buddy_view::view(s, cx), SCENE_SIZE, rune::Env::new(true, 1.0));
    rt.set_system_reduced_motion(true);
    rt.frame(0.0);
    let mut tx = rune::Tx::default();
    for i in 0..30 {
        rt.state.bot_stage.poll(f64::from(i) / 30.0, true, true, &mut tx);
    }
    assert_eq!(rt.state.bot_stage.wake_count(), 0, "the stage asked for no frame");
    // Control: moving, the same board asks for the ghost's next frame.
    let s = in_state(BuddyState::Working);
    assert_eq!(next_wake_ms(&s, T0), Some(T0 + GHOST_STEP_MS));
}
