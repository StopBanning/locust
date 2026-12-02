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
        let still = rt.state.ghost_still();
        rt.state.bot_stage.set_awake(rt.state.ghost_awake_until());
        rt.state.bot_stage.poll(t, still, true, &mut tx);
        t += 1.0 / 30.0;
    }
    t
}

#[test]
fn with_no_pet_chosen_the_buddy_is_the_white_plush_ghost_with_a_screen_face() {
    let rt = runtime(State::default());
    let (with, screen) = drawn_ghost().expect("the ghost is drawn");
    let FaceDrawing::Bot { shape, face, hue, size, .. } = with else { panic!("drawn as a bot, not Codex Buddy: {with:?}") };
    assert_eq!((shape.as_str(), face, hue.as_str(), size), (GHOST_SHAPE, BotFace::Eyes, GHOST_HUE, PET));
    assert_eq!((GHOST_SHAPE, GHOST_HUE, GHOST_PLUSH), ("ghost", "pearl", true));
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
fn a_finish_shows_its_happy_eyes_still_for_as_long_as_it_is_ready() {
    let mut rt = runtime(in_state(BuddyState::Ready));
    assert_eq!(rt.state.bot_stage.desired_activity(GHOST_SLOT), Some(FaceActivity::Done));
    assert!(rt.state.ghost_still());
    // It only floats: redrawn at the float's slow rate, never the rig's.
    assert_eq!(next_wake_ms(&rt.state, T0 + 100), Some(T0 + 100 + FLOAT_STEP_MS), "a finish only floats");
    step(&mut rt, 0.0, 3.0);
    assert_eq!(rt.state.bot_stage.wake_count(), 0, "the stage asked for no frame");
    // Long after, it still wears Done: it no longer falls back to Idle.
    rt.update(|s, _| s.now_ms = T0 + 60_000);
    rt.frame(0.0);
    assert_eq!(rt.state.bot_stage.desired_activity(GHOST_SLOT), Some(FaceActivity::Done));
    // Control: a ghost that needs the person does move.
    let rt = runtime(in_state(BuddyState::NeedsYou));
    assert!(!rt.state.ghost_still());
}

#[test]
fn a_busy_ghost_holds_its_rig_still_and_only_an_idle_or_waiting_one_moves() {
    for state in [BuddyState::Working, BuddyState::Blocked, BuddyState::Ready] {
        let mut rt = runtime(in_state(state));
        assert!(rt.state.ghost_still(), "{state:?}");
        step(&mut rt, 0.0, 2.0);
        assert_eq!(rt.state.bot_stage.wake_count(), 0, "{state:?}: the stage asked for no frame");
        assert_ne!(next_wake_ms(&rt.state, T0 + 2_000), Some(T0 + 2_000 + GHOST_STEP_MS), "{state:?}: no ghost frame");
    }
    // An idle ghost's eyes are alive: the overlay draws only when woken, so it asks for frames at the rig's rate.
    let rt = runtime(in_state(BuddyState::Idle));
    assert_eq!(next_wake_ms(&rt.state, T0), Some(T0 + GHOST_STEP_MS));
    // Control: Needs you, the ghost jumps at the rig's full rate.
    let mut rt = runtime(in_state(BuddyState::NeedsYou));
    assert_eq!(next_wake_ms(&rt.state, T0), Some(T0 + GHOST_STEP_MS));
    step(&mut rt, 0.0, 2.0);
    assert!(rt.state.bot_stage.wake_count() > 10, "the stage stepped the waiting ghost");
}

#[test]
fn a_ghost_with_nothing_to_do_keeps_its_eyes_alive_and_blinks() {
    // Colin, 1 Dec: "There's like stuff the eyes do. There is latent motion". Electron's unpaused <Bot> steps its rig on
    // every frame (Bot.tsx 2005-2045): blinks every 2.2-4.8 s, drift and gaze, with face_life's moments on top.
    let mut rt = runtime(in_state(BuddyState::Idle));
    assert!(!rt.state.ghost_still());
    assert_eq!(rt.state.ghost_awake_until(), Some(f64::INFINITY));
    let mut t = 0.0;
    let mut blinked = false;
    while t < 8.0 {
        t = step(&mut rt, t, 1.0 / 30.0);
        blinked |= rt.state.bot_stage.last_blinking(GHOST_SLOT).unwrap_or(false);
    }
    assert!(blinked, "the idle ghost blinked in 8 s");
    assert!(rt.state.bot_stage.wake_count() > 120, "its rig stepped on: {} frames", rt.state.bot_stage.wake_count());
    // Control: asked for less motion, an idle ghost is not awake and keeps still.
    let s = in_state(BuddyState::Idle);
    s.reduced_motion.set(true);
    assert!(s.ghost_still());
    assert_eq!(s.ghost_awake_until(), None);
}

#[test]
fn the_ghost_floats_on_the_cover_ghosts_slow_bob_except_when_it_jumps_or_should_keep_still() {
    // shell.css:5381-5420 at 3f8b2e0b2: lcBotFloat, 3.8 s, up 6% of the face and back, the curve sampled every 10%.
    assert_eq!((FLOAT_PERIOD_S, FLOAT_RISE), (3.8, 0.06));
    let curve = crate::buddy_view::FLOAT_CURVE;
    assert_eq!((curve.len(), curve[0], curve[5], curve[10]), (11, [0.0, 0.0], [0.5, 1.0], [1.0, 0.0]));
    for state in [BuddyState::Idle, BuddyState::Working, BuddyState::Ready, BuddyState::Blocked] {
        assert!(in_state(state).ghost_floats(), "{state:?} floats");
    }
    // A waiting ghost jumps instead of floating.
    assert!(!in_state(BuddyState::NeedsYou).ghost_floats());
    // Asked for less motion, it holds still.
    let s = in_state(BuddyState::Idle);
    s.reduced_motion.set(true);
    assert!(!s.ghost_floats());
}

#[test]
fn the_ghost_moves_at_the_rigs_full_rate() {
    assert_eq!(GHOST_STEP_MS, (1000.0 / locust_core::bot_rig::BOT_FRAMES_PER_SECOND) as u64);
    // Control: not the side faces' half rate it had before.
    assert_ne!(GHOST_STEP_MS, (2000.0 / locust_core::bot_rig::BOT_FRAMES_PER_SECOND) as u64);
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
    // Control: moving, a waiting board asks for the ghost's next frame.
    let s = in_state(BuddyState::NeedsYou);
    assert_eq!(next_wake_ms(&s, T0), Some(T0 + GHOST_STEP_MS));
}

#[test]
fn the_ghost_wears_a_body_lit_like_electrons_and_relights_it_only_when_it_moves() {
    // Colin, 1 Dec: the flat white ghost was not Electron's; its body is bot-avatars' lit plush fur (bot_body.rs).
    let mut rt = runtime(in_state(BuddyState::Idle));
    let warps = rt.state.bot_stage.body_warps(GHOST_SLOT);
    assert!(warps >= 1, "the ghost's face is laid over a lit body");
    // An idle ghost is latently alive (Electron's unpaused `<Bot>`): it breathes, so its body follows.
    step(&mut rt, 0.0, 1.0);
    assert!(rt.state.bot_stage.body_warps(GHOST_SLOT) > warps, "an idle ghost breathes");
    // Asked for less motion, it holds still and keeps the picture it has.
    let s = in_state(BuddyState::Idle);
    s.reduced_motion.set(true);
    let mut rt = runtime(s);
    rt.set_system_reduced_motion(true);
    let t = step(&mut rt, 0.0, 0.5);
    let warps = rt.state.bot_stage.body_warps(GHOST_SLOT);
    step(&mut rt, t, 1.0);
    assert_eq!(rt.state.bot_stage.body_warps(GHOST_SLOT), warps, "a still body is not re-lit");
    // Control: a ghost that needs the person jumps, and its body is warped as it moves.
    let mut rt = runtime(in_state(BuddyState::NeedsYou));
    let before = rt.state.bot_stage.body_warps(GHOST_SLOT);
    step(&mut rt, 0.0, 2.0);
    assert!(rt.state.bot_stage.body_warps(GHOST_SLOT) > before, "a jumping body follows its pose");
}
