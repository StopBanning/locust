use super::*;
use crate::buddy_view::drawn_ghost;
use crate::look::bot_stage::FaceDrawing;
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

/// Where the ghost's lit body is drawn now: its rect and its tilt.
fn body_drawn(rt: &rune::Runtime<State>) -> ([f32; 4], f32) {
    let body = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("lit-body")).expect("the ghost's lit body");
    (body.rect, rt.presented_pose("lit-body").expect("its pose").rotation())
}

/// Over 12 s of the stage's clock the ghost's eyes look about and its body moves with the face (Electron's tilts and
/// bobs), placed by the GPU: its picture is painted again only as the head turns, a few times, not every step.
fn assert_eyes_live_and_body_holds(rt: &mut rune::Runtime<State>) {
    let mut gazes = Vec::new();
    let mut places = Vec::new();
    let mut t = 0.0;
    for _ in 0..24 {
        t = step(rt, t, 0.5);
        let pose = rt.state.bot_stage.drawn_pose(GHOST_SLOT).expect("a ghost");
        gazes.push(((pose.look_x * 100.0).round(), (pose.look_y * 100.0).round(), (pose.blink_l * 10.0).round()));
        let (rect, roll) = body_drawn(rt);
        places.push(((rect[1] * 4.0).round() as i32, (roll * 200.0).round() as i32));
    }
    gazes.dedup();
    places.dedup();
    assert!(gazes.len() >= 4, "its eyes moved in at most {} of 24 looks: {gazes:?}", gazes.len());
    assert!(places.len() >= 6, "its body moved in at most {} of 24 looks: {places:?}", places.len());
    let warps = rt.state.bot_stage.body_warps(GHOST_SLOT);
    // Every step would be 360; the picture is painted again only as the head turns a step.
    assert!(warps < 120, "{warps} body paints over 12 s: the GPU moves it, not a repaint each step");
}

/// Steps the window's clock and the ghost's stage from `from_s` for `span_s`, as the running helper's poll does.
fn step(rt: &mut rune::Runtime<State>, from_s: f64, span_s: f64) -> f64 {
    let mut tx = rune::Tx::default();
    let mut t = from_s;
    while t < from_s + span_s {
        rt.frame(1.0 / 30.0);
        // As the overlay's poll: a step that drew anything has the view built again.
        if step_ghost(&mut rt.state, t, &mut tx) {
            rt.update(|_, _| {});
        }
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
    s.sheet = PetSheet::Ready { cells: HashMap::from([((0, 0), images.rgba(1, 1, vec![255u8, 0, 0, 255]))]), rows: 9, tweens: 1 };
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
        (BuddyState::NeedsYou, FaceActivity::Waiting, None, true),
        (BuddyState::Blocked, FaceActivity::Blocked, None, false),
        (BuddyState::Ready, FaceActivity::Done, None, false),
        (BuddyState::Working, FaceActivity::Working, None, false),
        (BuddyState::Idle, FaceActivity::Idle, None, false),
    ];
    for (state, activity, dot, ringed) in cases {
        let rt = runtime(in_state(state));
        assert_eq!(rt.state.bot_stage.desired_activity(GHOST_SLOT), Some(activity), "{state:?}");
        let Some((FaceDrawing::Bot { presence, ring, .. }, _)) = drawn_ghost() else { panic!("{state:?}: no ghost") };
        assert_eq!((presence, ring), (dot, ringed), "{state:?}: no presence dot (the face says it), and the amber ring only when it waits");
    }
}

#[test]
fn a_finish_shows_its_happy_eyes_for_a_few_seconds_then_rests_and_blinks() {
    // Colin, 2 Dec: the eyes never blinked, as a finished session held Done's face still for as long as it was Ready.
    let mut rt = runtime(in_state(BuddyState::Ready));
    assert_eq!(rt.state.bot_stage.desired_activity(GHOST_SLOT), Some(FaceActivity::Done));
    assert_eq!(rt.state.done_ends_at(T0 + 100), Some(T0 + DONE_SHOW_MS), "a wake when the happy eyes end");
    rt.update(|s, _| s.now_ms = T0 + DONE_SHOW_MS);
    rt.frame(0.0);
    assert_eq!(rt.state.bot_stage.desired_activity(GHOST_SLOT), Some(FaceActivity::Idle));
    assert_eq!(rt.state.ghost_awake_until(), Some(f64::INFINITY), "resting, it has its moments");
    assert_eq!(rt.state.done_ends_at(T0 + DONE_SHOW_MS), None, "and the happy eyes' wake is spent");
    // It still floats, so it asks for its next step; held still, nothing at all.
    assert_eq!(next_wake_ms(&rt.state, T0 + DONE_SHOW_MS), Some(T0 + DONE_SHOW_MS + GHOST_STEP_MS));
    rt.state.reduced_motion.set(true);
    assert_eq!(next_wake_ms(&rt.state, T0 + DONE_SHOW_MS), None);
}

#[test]
fn a_working_ghost_bobs_and_looks_about_as_electrons_does() {
    // faceState.ts: working is `lcBob2` and `lcEyesDown`, a face that moves all the time.
    let mut rt = runtime(in_state(BuddyState::Working));
    assert_eq!(rt.state.bot_stage.desired_activity(GHOST_SLOT), Some(FaceActivity::Working));
    assert!(!rt.state.ghost_still());
    assert_eq!(rt.state.ghost_awake_until(), Some(f64::INFINITY));
    assert_eyes_live_and_body_holds(&mut rt);
}

#[test]
fn only_a_ghost_that_needs_you_jumps() {
    // Colin, 2 Dec: "Jumping is usually something you do when you try to get someone's attention".
    let lowest = |state: BuddyState| {
        let mut rt = runtime(in_state(state));
        let mut t = 0.0;
        let mut top = 0.0_f64;
        for _ in 0..200 {
            t = step(&mut rt, t, 0.1);
            top = top.min(rt.state.bot_stage.drawn_pose(GHOST_SLOT).expect("a ghost").y);
        }
        top
    };
    for state in [BuddyState::Working, BuddyState::Idle, BuddyState::Ready] {
        let lift = lowest(state);
        assert!(lift > -8.0, "{state:?} lifted {lift} units: it hopped");
    }
    // Control: a ghost that needs you jumps well up.
    let lift = lowest(BuddyState::NeedsYou);
    assert!(lift < -10.0, "a waiting ghost lifted only {lift}");
}

#[test]
fn only_a_stuck_ghost_keeps_still() {
    // faceState.ts: idle and blocked are the motionless states; the buddy's idle lives (it looks about), blocked holds.
    let mut rt = runtime(in_state(BuddyState::Blocked));
    assert!(rt.state.ghost_still());
    step(&mut rt, 0.0, 2.0);
    assert_eq!(rt.state.bot_stage.wake_count(), 0, "the stage asked for no frame");
    for state in [BuddyState::Idle, BuddyState::Working, BuddyState::NeedsYou, BuddyState::Ready] {
        assert!(!runtime(in_state(state)).state.ghost_still(), "{state:?}");
    }
    // Control: Needs you, the ghost jumps at the rig's full rate.
    let mut rt = runtime(in_state(BuddyState::NeedsYou));
    assert_eq!(next_wake_ms(&rt.state, T0), Some(T0 + GHOST_STEP_MS));
    step(&mut rt, 0.0, 2.0);
    assert!(rt.state.bot_stage.wake_count() > 10, "the stage stepped the waiting ghost");
}

#[test]
fn a_ghost_with_nothing_to_do_has_a_moment_now_and_then_and_rests_between() {
    // Electron's resting face (faceState.ts MOTIONLESS): still, with a moment now and then (a blink, a look, a tilt).
    // Colin, 2 Dec, on the always-live face's breathing: "he's like throbbing".
    // It floats all the while (the stage steps it for that), but its face holds between moments.
    let mut rt = runtime(in_state(BuddyState::Idle));
    assert!(!rt.state.ghost_still());
    assert_eq!(rt.state.ghost_awake_until(), Some(f64::INFINITY));
    let face = |rt: &rune::Runtime<State>| {
        let p = rt.state.bot_stage.drawn_pose(GHOST_SLOT).expect("a ghost");
        [p.look_x, p.look_y, p.blink_l, p.blink_r, p.roll, p.breath].map(|v| (v * 1000.0).round() as i64)
    };
    let (mut faces, mut heights) = (Vec::new(), Vec::new());
    let mut t = 0.0;
    for _ in 0..12 {
        t = step(&mut rt, t, 0.5);
        faces.push(face(&rt));
        heights.push((rt.state.float_offset.get()[1] * 100.0).round() as i64);
    }
    faces.dedup();
    assert_eq!(faces.len(), 1, "the face holds in the first quiet seconds: {faces:?}");
    // Floating moves the painted fur; it is not painted again (Colin, 2 Dec: "5% is still too much").
    let painted = rt.state.bot_stage.body_warps(GHOST_SLOT);
    assert!(painted <= 2, "{painted} fur paints in 6 quiet seconds of floating");
    heights.sort_unstable();
    heights.dedup();
    assert!(heights.len() >= 4, "while its body floats: {heights:?}");
    let rest = faces[0];
    // Its moments are spaced out (`GHOST_MOMENTS_EVERY_S`, Colin 4 Dec): none before the least gap, one by the most.
    let (least, most) = crate::buddy_view::GHOST_MOMENTS_EVERY_S;
    let mut moments = 0;
    let mut first = None;
    let mut was_rest = true;
    while t < most + 5.0 {
        t = step(&mut rt, t, 1.0 / 30.0);
        let is_rest = face(&rt) == rest;
        if was_rest && !is_rest {
            moments += 1;
            first.get_or_insert(t);
        }
        was_rest = is_rest;
    }
    assert!(moments > 0, "a moment came and was drawn");
    let first = first.unwrap();
    assert!(first >= least, "the first moment came at {first:.1} s, before the {least} s gap");
    assert!(moments < 20, "{moments} moments in {most} s: it rests between them");
    // Control: asked for less motion, an idle ghost has no moments at all.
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
    // The float's height over a period: at rest at the start, at the top halfway, eased at both ends.
    let top = FLOAT_RISE * PET;
    assert_eq!(float_lift(0.0), 0.0);
    assert!((float_lift(FLOAT_PERIOD_S / 2.0) - top).abs() < 1e-4);
    assert!((float_lift(FLOAT_PERIOD_S * 0.1) - 0.095 * top).abs() < 1e-4);
    assert!((float_lift(FLOAT_PERIOD_S * 1.5) - top).abs() < 1e-3, "and again each period");
}

#[test]
fn the_float_moves_the_ghost_without_rebuilding_the_window() {
    // A float step sets a live offset on the ghost's node: Rune redraws it, with no view built and no layout.
    let mut rt = runtime(in_state(BuddyState::Idle));
    let mut tx = rune::Tx::default();
    let mut rebuilt = 0;
    let mut offsets = Vec::new();
    let mut t = 0.0;
    while t < 6.0 {
        rt.frame(1.0 / 30.0);
        rebuilt += usize::from(step_ghost(&mut rt.state, t, &mut tx));
        offsets.push((rt.state.float_offset.get()[1] * 100.0).round() as i64);
        t += 1.0 / 30.0;
    }
    offsets.dedup();
    assert!(offsets.len() > 100, "the offset moved {} times in 180 steps", offsets.len());
    assert!(rebuilt <= 2, "{rebuilt} rebuilds in 6 quiet seconds");
    // Control: a ghost that needs you jumps on its rig, which builds the view as it moves, and does not float.
    let mut rt = runtime(in_state(BuddyState::NeedsYou));
    let (mut rebuilt, mut t) = (0, 0.0);
    while t < 6.0 {
        rt.frame(1.0 / 30.0);
        rebuilt += usize::from(step_ghost(&mut rt.state, t, &mut tx));
        t += 1.0 / 30.0;
    }
    assert!(rebuilt > 30, "a jumping ghost rebuilt only {rebuilt} times");
    assert_eq!(rt.state.float_offset.get(), [0.0, 0.0]);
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
    let mut rt = runtime(in_state(BuddyState::Blocked));
    let warps = rt.state.bot_stage.body_warps(GHOST_SLOT);
    assert!(warps >= 1, "the ghost's face is laid over a lit body");
    // A still ghost keeps the picture it has.
    step(&mut rt, 0.0, 1.0);
    assert_eq!(rt.state.bot_stage.body_warps(GHOST_SLOT), warps, "a still body is not re-lit");
    // Control: a ghost that needs the person jumps, and its body goes up with it.
    let mut rt = runtime(in_state(BuddyState::NeedsYou));
    let rest = body_drawn(&rt).0[1];
    let mut highest = rest;
    let mut t = 0.0;
    let mut lifted = 0.0_f64;
    for _ in 0..200 {
        t = step(&mut rt, t, 0.1);
        highest = highest.min(body_drawn(&rt).0[1]);
        lifted = lifted.min(rt.state.bot_stage.drawn_pose(GHOST_SLOT).expect("a ghost").y);
    }
    assert!(lifted < -10.0, "the rig jumped ({lifted})");
    assert!(highest < rest - 5.0, "a jumping body follows its pose: {rest} -> {highest}");
}

#[test]
fn a_ghost_floating_alone_is_floated_by_core_animation_and_asks_for_no_frames() {
    // The layer's keyframes are lcBotFloat's curve in points: at rest, up 6% of the ghost halfway, down again.
    let frames = crate::buddy_float::keyframes();
    let top = f64::from(FLOAT_RISE * PET);
    assert_eq!(frames.len(), 11);
    assert_eq!(frames[0], (0.0, 0.0));
    assert!((frames[5].0 - 0.5).abs() < 1e-6 && (frames[5].1 - top).abs() < 1e-4);
    assert_eq!(frames[10].1, 0.0);
    // Floated on its layer, an idle ghost asks for no frames of its own (Colin, 2 Dec: "5% is still too much").
    let mut s = in_state(BuddyState::Idle);
    s.float_layer = Some(7);
    assert_eq!(next_wake_ms(&s, T0 + 100), None);
    // Control: floated by the view (the bubble showing), it asks for its next step.
    s.float_layer = None;
    assert_eq!(next_wake_ms(&s, T0 + 100), Some(T0 + 100 + GHOST_STEP_MS));
}


#[test]
fn he_looks_at_a_pointer_over_him_and_lets_go_when_it_leaves() {
    for state in [BuddyState::Idle, BuddyState::Working] {
        let mut rt = runtime(in_state(state));
        let mut t = step(&mut rt, 0.0, 1.0);
        let mut look = |rt: &mut rune::Runtime<State>, x: f32| {
            let mut tx = rune::Tx::default();
            pet_hovered(&mut rt.state, true, &mut tx);
            look_at(&rt.state, (f64::from(x), 56.0));
            t = step(rt, t, 1.5);
            rt.state.bot_stage.drawn_pose(GHOST_SLOT).expect("a ghost").yaw
        };
        let (left, right) = (look(&mut rt, 4.0), look(&mut rt, 92.0));
        assert!((left - right).abs() > 0.08 && left.signum() != right.signum(), "{state:?}: he turns {left} then {right}");
        pet_hovered(&mut rt.state, false, &mut rune::Tx::default());
        step(&mut rt, t, 3.0);
        assert_eq!(rt.state.bot_stage.pointer_target(GHOST_SLOT).map(|(_, _, strength)| strength), Some(0.0), "{state:?}");
    }
}

#[test]
fn put_down_his_body_gives_with_its_hem_in_place_and_springs_back() {
    let mut rt = runtime(in_state(BuddyState::Idle));
    let mut t = step(&mut rt, 0.0, 1.0);
    let (standing, _) = body_drawn(&rt);
    (rt.state.landed_ms, rt.state.now_ms) = (Some(T0), T0 + 90);
    t = step(&mut rt, t, 0.1);
    let (landed, _) = body_drawn(&rt);
    assert!(landed[3] < standing[3] * 0.82 && landed[2] > standing[2] * 1.1, "{standing:?} then {landed:?}");
    // The picture has a clear margin under his hem, which sits a third of its height below the middle.
    let hem = |r: [f32; 4]| r[1] + r[3] * (0.5 + HEM);
    const HEM: f32 = 0.33;
    assert!((hem(landed) - hem(standing)).abs() < 2.5, "{} then {}", hem(standing), hem(landed));
    rt.state.now_ms = T0 + moves::LANDED_MS + 1;
    step(&mut rt, t, 0.5);
    let (after, _) = body_drawn(&rt);
    assert!((after[3] - standing[3]).abs() < 1.5, "{standing:?} then {after:?}");
}
