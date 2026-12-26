//! The timing and keyframes come from Electron's cover and its Bot.
use super::*;
use locust_core::bot_rig::rest_pose;
use locust_core::cover_script::{STILL_WORKER, WORKER};

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const BOT: &str = include_str!("../../../desktop/src/renderer/src/components/Bot.tsx");
const HOME: &str = include_str!("../../../desktop/src/renderer/src/components/HomeCover.tsx");

fn number_between(source: &str, before: &str, after: &str) -> f64 {
    source
        .split_once(before)
        .unwrap()
        .1
        .split_once(after)
        .unwrap()
        .0
        .replace('_', "")
        .parse()
        .unwrap()
}

// case: shell.css gives lcBotFloat its keyframes and stepped infinite loop
#[test]
fn the_ghost_follows_each_float_keyframe_and_the_steps_between_them() {
    let rule = SHELL
        .split_once(".lc-bot.is-floating {")
        .unwrap()
        .1
        .split_once("\n}")
        .unwrap()
        .0;
    let period = number_between(rule, "animation: lcBotFloat ", "s");
    let steps = number_between(rule, "steps(", ")");
    assert!(rule.contains(" infinite;"));
    let frames = SHELL
        .split_once("@keyframes lcBotFloat {")
        .unwrap()
        .1
        .split_once("\n}")
        .unwrap()
        .0;
    let rows = frames.split("translateY(").collect::<Vec<_>>();
    let frames = rows
        .windows(2)
        .map(|r| {
            let at = r[0]
                .lines()
                .rev()
                .find_map(|line| line.trim().strip_suffix("% {"))
                .unwrap();
            let shift = r[1].split_once(')').unwrap().0.trim_end_matches('%');
            (
                at.parse::<f64>().unwrap() / 100.0,
                shift.parse::<f64>().unwrap() / 100.0,
            )
        })
        .collect::<Vec<_>>();
    let spec = ghost_float();
    assert_eq!(spec.period, period);
    let rune::LoopKind::SlideEased { from, to, easing } = spec.kind else {
        panic!("the ghost floats")
    };
    for keys in frames.windows(2) {
        let [(start, a), (end, b)] = [keys[0], keys[1]];
        for step in 0..steps as u32 {
            let u = (f64::from(step) + 0.5) / steps;
            let at = start + u * (end - start);
            let want = a + (b - a) * f64::from(step) / steps;
            let got = f64::from(from[1] + (to[1] - from[1]) * easing.eval(at as f32));
            assert!((want - got).abs() < 1e-6, "phase {at}: {got} != {want}");
        }
    }
}

fn face(beat: CoverBeat) -> ShownFace {
    ShownFace {
        pair: beat.eyes.map(|eyes| eyes.map(str::to_owned)),
        tone: beat.phosphor,
        key: None,
    }
}

fn prompt() -> CoverBotMotion {
    let seed = number_between(HOME, "seed={", " + index");
    let stride = number_between(HOME, "index * ", "}");
    CoverBotMotion::new(
        seed + stride,
        1.0,
        BotAvatarState::Default,
        BotSnapshot {
            pose: rest_pose(BotAvatarState::Default),
            eyes: face(STILL_WORKER).pair,
            tone: STILL_WORKER.phosphor,
            flash: None,
            flash_progress: 1.0,
            power_on: None,
            shut: 0.0,
            lag_x: 0.0,
            lag_y: 0.0,
            hop: false,
            screen: true,
            plush: false,
            s_seconds: 0.0,
        },
        0.0,
        false,
        96.0,
    )
}

// case: Bot.tsx holds a beat's glance before it lets the pointer take over
#[test]
fn a_cover_glance_holds_for_electrons_time_and_points_a_little_down() {
    let held = number_between(BOT, "const GLANCE_HOLD_MS = ", "\n") / 1000.0;
    let down = number_between(HOME, "return { x: -1, y: ", " }");
    let mut bot = prompt();
    let beat = WORKER
        .iter()
        .copied()
        .find(|b| b.glance == Some(Glance::Left))
        .unwrap();
    let pointer = Some(Pull {
        x: 0.5,
        y: 0.5,
        strength: 1.0,
    });
    bot.ask(BotAvatarState::Default, beat, face(beat), true, 0.0);
    bot.step(held - 0.001, pointer);
    assert_eq!(bot.rig.pointer_target(), (-1.0, down, 1.0));
    bot.step(held, pointer);
    assert_eq!(bot.rig.pointer_target(), (0.5, 0.5, 1.0));
}

// case: Bot.tsx waits for the new eyes before a glad hop and restores spin on the rig clock
#[test]
fn the_cover_hop_waits_for_its_eyes_and_holds_spin_until_the_rig_lands() {
    let duration = number_between(BOT, "export const HOP_MS = ", "\n");
    assert!(BOT.contains("spin: 0, squashEase: 'bouncy', riseEase: 'bouncy'"));
    let mut bot = prompt();
    let beat = WORKER.iter().copied().find(|b| b.hop).unwrap();
    bot.ask(BotAvatarState::Default, beat, face(beat), true, 0.0);
    let fps = number_between(BOT, "const BOT_FRAMES_PER_SECOND = ", "\n");
    bot.step(1.0 / fps, None);
    let seed = number_between(HOME, "seed={", " + index") + number_between(HOME, "index * ", "}");
    let offset = number_between(BOT, "performance.now() / 1000 + seed * ", "\n");
    assert!((bot.snapshot().s_seconds - 1.0 / fps - seed * offset).abs() < 1e-9);
    assert!(bot.spin_back.is_none(), "the face is still changing");
    let mut trigger = None;
    for step in 2..=fps as u32 {
        bot.step(f64::from(step) / fps, None);
        if let Some(until) = bot.spin_back {
            trigger = Some(step);
            assert!((until - bot.rig_time - duration / 1000.0).abs() < 1e-9);
            break;
        }
    }
    let trigger = trigger.expect("the hop began once the eyes opened");
    for step in trigger + 1..=trigger + (duration * fps / 1000.0).ceil() as u32 + 1 {
        bot.step(f64::from(step) / fps, None);
    }
    assert!(
        bot.spin_back.is_none() && !bot.hop,
        "spin is restored and a beat hops just once"
    );
}

fn drawn() -> FaceDrawing {
    let atlas = locust_core::home_cover::COVER_CAST[1];
    FaceDrawing::Bot {
        shape: atlas.bot.to_owned(),
        face: locust_core::bot_spec::BotFace::Eyes,
        hue: atlas.hue.unwrap_or("").to_owned(),
        size: 96.0,
        light_theme: false,
        presence: None,
        ring: false,
    }
}

// case: Bot.tsx paints at most BOT_FRAMES_PER_SECOND times a second; the body is placed, not repainted, at each one
#[test]
fn a_cover_body_is_placed_every_step_and_painted_only_as_its_turn_or_tilt_moves_a_step() {
    let fps = number_between(BOT, "const BOT_FRAMES_PER_SECOND = ", "\n");
    let mut bot = prompt();
    bot.paint(drawn());
    let first = bot.paints;
    assert_eq!(first, 1, "the first picture");
    let mut rects = std::collections::BTreeSet::new();
    let steps = 6 * fps as u32;
    for step in 1..=steps {
        bot.step(f64::from(step) / fps, None);
        rects.insert(bot.rect.get().map(f32::to_bits));
    }
    assert!(rects.len() > 20, "the body is placed anew as it breathes: {}", rects.len());
    assert!(bot.paints - first < steps / 2, "{} paints in {steps} steps", bot.paints - first);
}

// case: the tilt painted into a cover body's picture is within half a step of the rig's own
#[test]
fn the_painted_tilt_is_within_half_a_step_of_the_rigs() {
    let mut bot = prompt();
    bot.paint(drawn());
    for step in 1..=300 {
        bot.step(f64::from(step) / 30.0, None);
        let FaceDrawing::Bot { shape, face, hue, size, light_theme, presence, ring } = bot.with.clone().unwrap() else {
            unreachable!()
        };
        let spec = BotDrawSpec { shape: &shape, face, hue: &hue, size, light_theme, presence, ring, snap: bot.snapshot() };
        let painted = bot_body::rolled_only(&spec).pose.roll;
        assert!((painted - spec.snap.pose.roll).abs() <= bot_body::ROLL_STEP / 2.0 + 1e-12);
    }
}

// case: a rig started again keeps the body it painted when nothing it is painted for changed
#[test]
fn a_cover_rig_started_again_keeps_its_painted_body() {
    let mut old = prompt();
    old.paint(drawn());
    old.step(1.0 / 30.0, None);
    let painted = old.paints;
    let mut next = prompt();
    next.adopt(old);
    next.paint(drawn());
    assert_eq!(next.paints, painted, "nothing to paint again");
    let FaceDrawing::Bot { shape, face, hue, size, light_theme, presence, ring } = drawn() else { unreachable!() };
    next.paint(FaceDrawing::Bot { shape, face, hue, size: size * 2.0, light_theme, presence, ring });
    assert_eq!(next.paints, painted + 1, "a bigger body is painted again");
}

#[test]
fn job237_home_float_plateaus_are_exact_and_the_authored_loop_has_a_deadline() {
    let spec = ghost_float();
    let rune::LoopKind::SlideEased { easing: rune::Easing::Piecewise(points), .. } = spec.kind else {
        panic!("the real Home float is a staircase");
    };
    assert!(points.windows(2).all(|w| w[0][0] == w[1][0] || w[0][1] == w[1][1]),
        "every authored interval between jumps is an actual plateau");
    let mut rt = rune::Runtime::new((), |_, _| rune::col().child(rune::el().key("home-float")
        .size(80.0, 80.0).fill(rune::Color::WHITE).looping(ghost_float())),
        (200.0, 200.0), rune::Env::new(true, 1.0));
    assert!(!rt.frame(0.0), "the actual Home staircase is not a display-rate loop");
    let first = rt.presented("home-float").unwrap().0[1];
    let next = rt.wake_deadline().unwrap();
    let expected = spec.period / 110.0;
    assert!((next - expected).abs() < 1e-6, "first keyframe step, not a new frame cap");
    rt.frame(next * 0.5);
    assert_eq!(rt.presented("home-float").unwrap().0[1], first);
    assert!((rt.wake_deadline().unwrap() - next).abs() < 1e-6);
    rt.frame(next * 0.5 + 1e-7);
    let phase = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("home-float")).unwrap().loop_phase.unwrap();
    let raw = first - 80.0 * rune::Easing::Piecewise(points).eval(phase as f32);
    // presented() returns the retained r_exact rectangle, not the raw
    // phase offset. paint/build.rs snap_px applies the 1/64-device-pixel
    // grid from rune-motion/snap.rs::grid before recording that rectangle.
    // At this fixture's scale 1 the first actual step is subpixel.
    let want = (raw * 64.0).round() / 64.0;
    let drawn = rt.presented("home-float").unwrap().0[1];
    assert_ne!(drawn, first, "the first authored jump actually moves the mounted box");
    assert_eq!(drawn, want, "actual position follows the same sampled curve on Rune's exact drawing grid");
}

#[test]
fn job237_exact_float_endpoint_keeps_the_same_painted_position_and_ink_at_the_same_time() {
    let corrected = ghost_float();
    let rune::LoopKind::SlideEased { easing: rune::Easing::Piecewise(points), .. } = corrected.kind else { panic!("the float") };
    let mut prior = points.to_vec();
    // Restore the former end-of-interval arithmetic, not another curve:
    // 11 steps per keyframe, two stops per step. The source now uses the
    // exact authored next endpoint instead of evaluating t=1 in f32.
    for k in 1..=10 {
        let a = points[(k-1)*22][1];
        let b = points[k*22][1];
        prior[k*22][1] = a + (b - a);
    }
    let prior = corrected.easing(rune::Easing::Piecewise(Box::leak(prior.into_boxed_slice())));
    let make = |spec| rune::Runtime::new(spec, |spec, _| rune::col().child(
        rune::el().key("float").size(80.0,80.0).fill(rune::Color::WHITE).looping(*spec)),
        (200.0,200.0), rune::Env::new(true,1.0));
    let mut old = make(prior);
    let mut new = make(corrected);
    old.frame(0.0);
    new.frame(0.0);
    let mut max_delta = 0.0f32;
    for phase in [0.11, 0.21, 0.405, 0.85, 0.899, 0.9001, 0.902, 0.905, 0.909, 0.91, 0.999, 1.01] {
        let when = corrected.period * phase;
        old.frame(when - old.clock);
        new.frame(when - new.clock);
        assert_eq!(old.instances.len(), new.instances.len());
        for (a,b) in old.instances.iter().zip(&new.instances) {
            assert_eq!(a.fill, b.fill);
            for (a,b) in a.rect.into_iter().zip(b.rect) { max_delta = max_delta.max((a-b).abs()); }
        }
    }
    assert!(max_delta < 0.00001, "actual draw coordinate difference {max_delta} px");
    eprintln!("JOB237_FLOAT_MAX_PAINT_DELTA {max_delta}");
}

// The public Rune runtime road, also linked into the real app binary so
// the same mutation build can prove its scheduler and this Home caller.
mod job237_mounted_clock {
    use rune::{Runtime, Cx, Env, El, el, col, Color};
    // Job237: the actual uncapped SlideEased staircase is paint-only at its
    // discontinuities. External paints still sample its original curve, while a
    // sloped segment and a genuinely moving spring must keep display frames.
    const JOB237_STAIR: &[[f32; 2]] = &[
        [0.0, 0.0], [0.25, 0.0], [0.25, 0.4], [0.5, 0.4],
        [0.5, 0.8], [0.75, 0.8], [0.75, 0.4], [1.0, 0.4], [1.0, 0.0]
    ];

    fn job237_loop_scene(s: &(bool, bool, f32), _: &mut Cx<(bool, bool, f32)>) -> El {
        let easing = if s.0 { rune::Easing::Piecewise(&[[0.0, 0.0], [0.25, 0.0], [0.25, 0.3], [0.5, 0.3], [1.0, 1.0]]) }
            else { rune::Easing::Piecewise(JOB237_STAIR) };
        col().size(100.0, 100.0)
            .child(el().key("actual-stair").size(20.0, 20.0).fill(Color::WHITE).time_scale(s.2)
                .looping(rune::LoopSpec::slide(1.0, [0.0, 0.0], [0.0, 1.0]).easing(easing)))
            .child(el().key("actual-fade").size(20.0, 20.0).fill(Color::WHITE)
                .opacity(if s.1 { 0.3 } else { 1.0 }).opacity_motion(rune::Curve::ease_in_out(0.18)))
    }

    #[test]
    fn job237_staircase_wakes_at_real_steps_and_same_time_paints_are_identical_mounted() {
        let make = || Runtime::new((false, false, 1.0), job237_loop_scene, (100.0, 100.0), Env::new(true, 1.0));
        let mut sparse = make();
        let mut dense = make();
        assert!(!sparse.frame(0.0), "no display-rate animation for a settled staircase");
        dense.frame(0.0);
        let original = sparse.presented("actual-stair").unwrap().0;
        let close = |at: Option<f64>, want: f64| assert!((at.unwrap() - want).abs() < 1e-6, "{at:?} != {want}");
        close(sparse.wake_deadline(), 0.25);
        sparse.frame(0.10);
        close(sparse.wake_deadline(), 0.25); // an unrelated frame cannot defer its step
        assert_eq!(sparse.presented("actual-stair").unwrap().0, original);
        for at in [0.24, 0.26, 0.49, 0.51, 0.74, 0.76, 0.99, 1.01, 1.26] {
            while dense.clock + 1.0 / 60.0 < at { dense.frame(1.0 / 60.0); }
            dense.frame(at - dense.clock);
            sparse.frame(at - sparse.clock);
            assert_eq!(dense.presented("actual-stair").unwrap(), sparse.presented("actual-stair").unwrap(),
                "a faster external paint must not change the sampled geometry/ink at {at}");
            assert_eq!(dense.instances.iter().map(|i| (i.rect, i.fill)).collect::<Vec<_>>(),
                sparse.instances.iter().map(|i| (i.rect, i.fill)).collect::<Vec<_>>());
            assert!(!sparse.animating);
            assert!(sparse.wake_deadline().unwrap() > sparse.clock);
        }
        sparse.set_system_reduced_motion(true);
        sparse.frame(0.0);
        assert_eq!(sparse.wake_deadline(), None);
        sparse.set_system_reduced_motion(false);
        sparse.frame(0.0);
        assert!(sparse.wake_deadline().is_some());
        sparse.window_focus(false);
        sparse.frame(0.0);
        assert_eq!(sparse.wake_deadline(), None);
    }

    #[test]
    fn job237_continuous_curve_and_real_fade_keep_display_frames_but_scaled_step_sleeps_mounted() {
        let mut sloped = Runtime::new((true, false, 1.0), job237_loop_scene, (100.0, 100.0), Env::new(true, 1.0));
        assert!(sloped.frame(0.0), "a curve with a slope stays on display frames even before its slope starts");
        assert!(sloped.wake_audit_animations().contains(&"loop"));
        let mut capped = Runtime::new((), |_,_| el().key("actual-capped").size(20.0,20.0)
            .fill(Color::WHITE).looping(rune::LoopSpec::rotation(2.0).max_fps(10.0)),
            (100.0,100.0), Env::new(true,1.0));
        assert!(!capped.frame(0.0), "an explicitly capped loop already had no display-frame owner");
        assert!((capped.wake_deadline().unwrap() - 0.10).abs() < 1e-6);
        let mut slowed = Runtime::new((false, false, 0.5), job237_loop_scene, (100.0, 100.0), Env::new(true, 1.0));
        assert!(!slowed.frame(0.0));
        assert!((slowed.wake_deadline().unwrap() - 0.5).abs() < 1e-6, "the next local step uses the node's clock scale");
        slowed.update(|s, _| s.1 = true);
        assert!(slowed.frame(1.0 / 60.0), "the independent fade needs display frames");
        assert!(slowed.wake_audit_animations().contains(&"tracks"));
        let mut paused = Runtime::new((false, false, 0.0), job237_loop_scene, (100.0, 100.0), Env::new(true, 1.0));
        assert!(!paused.frame(0.0));
        assert_eq!(paused.wake_deadline(), None, "a held local clock cannot reach its next step");
    }
}
