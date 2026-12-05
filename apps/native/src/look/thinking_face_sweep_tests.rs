//! Electron's thinking face cases through the native head projection and painter.
use super::*;
use crate::look::bot_stage::BotStage;
use locust_core::bot_rig::{BotAvatarState, BotMotionLevel, FaceActivity, HeadGlance, rest_pose, screen_pose, thinking_glance};

#[derive(Debug)]
struct Ink {
    points: Vec<f32>,
    width: f32,
    round: bool,
}

// Rune keeps Shape's stroke list private. Inspect the emitted strokes the same way as
// glyph_eyes_tests, not a second copy of the eye geometry.
fn ink(shape: Shape) -> Vec<Ink> {
    format!("{shape:?}").split("Stroke { points: [").skip(1).map(|s| {
        let (points, fields) = s.split_once("], closed: ").expect("Rune stroke points");
        let width = fields.split_once(", width: ").unwrap().1.split(',').next().unwrap().parse().unwrap();
        Ink {
            points: points.split([',', '[', ']']).map(str::trim).filter(|p| !p.is_empty())
                .map(|p| p.parse().unwrap()).collect(),
            width,
            round: fields.split_once(", cap: ").unwrap().1.starts_with("Round,"),
        }
    }).collect()
}

fn lights(pair: [&str; 2], at: f64, open: f64) -> Vec<Ink> {
    ink(draw_screen_light(
        Shape::new(), &[], Phosphor::Cyan, None, 1.0, None, &pair.map(str::to_owned),
        [-11.5, 0.0], [11.5, 0.0], 1.0, open, open,
        &|p| [p[0] as f32, p[1] as f32], 1.0, at, 0.0, GlyphInk::older(Phosphor::Cyan),
    ))
}

fn draw(snap: &BotSnapshot) -> Shape {
    draw_bot_shape(&BotDrawSpec {
        shape: "prompt", face: BotFace::Eyes, hue: "blue", size: 64.0, light_theme: false,
        presence: None, ring: false, snap,
    })
}

// case: is at rest on a still bot, drawn at second 0 (reduced motion holds still): the head where the rig has it, the dots where they hold
#[test]
fn sweep_thinking_face_in_reduced_motion_draws_and_keeps_its_rest() {
    assert_eq!(thinking_glance(0.0).mix, 0.0);
    assert_eq!(thinking_glance(-0.1).mix, 0.0);
    let stage = BotStage::default();
    let snap = || stage.snapshot_bot("test-sweep-thinking", "prompt", FaceActivity::Thinking, None, BotMotionLevel::Full, true, false, true);
    let first = snap();
    assert_eq!(first.s_seconds, 0.0);
    // A teammate thinking wears the working face; the dots are one of its beats (TeammateBot.tsx:371, `wornActivity`).
    assert_eq!(first.eyes.as_ref().map(|pair| pair.concat()).as_deref(), Some(">▮"));
    stage.poll(10.0, true, true, &mut rune::Tx::default());
    let later = snap();
    assert_eq!(later.s_seconds, 0.0);
    assert_eq!(draw(&first), draw(&later));
}

// case: replaces the rig's heading as its mix rises, rather than adding a second turn to it
#[test]
fn sweep_screen_head_takes_the_glance_instead_of_adding_it() {
    let mut rig = rest_pose(BotAvatarState::Default);
    rig.yaw = 0.5;
    rig.pitch = -0.2;
    for (mix, yaw, pitch) in [(0.0, 0.5, -0.2), (0.5, 0.1, -0.04), (1.0, -0.3, 0.12)] {
        let pose = screen_pose(rig, Some(0.5), Some(HeadGlance { yaw: -0.3, pitch: 0.12, mix, wander: 1.0 }));
        assert!((pose.yaw - yaw).abs() < 1e-9);
        assert!((pose.pitch - pitch).abs() < 1e-9);
    }
    for n in 0..420 {
        assert!(thinking_glance(n as f64 / 100.0).yaw.abs() < 0.75);
    }
}

// case: share one gaze: at any moment the two are the same distance apart, and level
#[test]
fn sweep_thinking_dots_are_level_and_stay_one_fixed_distance_apart() {
    // The first half of the cycle is the shared gaze, not the later typing bounce.
    for n in 0..63 {
        let strokes = lights(["•", "•"], 8.4 + n as f64 / 30.0, 1.0);
        assert_eq!(strokes.len(), 4, "two lit dots and their two glows");
        let (left, right) = (&strokes[1].points, &strokes[3].points);
        assert!((right[0] - left[0] - 23.0).abs() < 1e-5);
        assert!((right[1] - left[1]).abs() < 1e-5);
    }
}

// case: never thin in a blink: every stroke keeps its weight, open, blinking or shut
#[test]
fn sweep_nondot_eye_strokes_keep_their_weight_during_blinks() {
    for pair in [[">", "▮"], ["^", "^"], [">", "<"], ["x", "x"], ["|", "|"]] {
        let weights = |open| lights(pair, 1.0, open).into_iter().map(|stroke| stroke.width).collect::<Vec<_>>();
        let open = weights(1.0);
        assert!(!open.is_empty(), "{pair:?}");
        for blink in [0.6, 0.3, 0.05] {
            assert_eq!(weights(blink), open, "{pair:?} at {blink}");
        }
    }
}

// case: never thin as the head turns: a round dot is drawn round, the same size, however far it is turned
#[test]
fn sweep_the_painted_dots_stay_round_and_the_same_width_through_head_turns() {
    let stage = BotStage::default();
    let mut snap = stage.snapshot_bot("test-sweep-turn", "prompt", FaceActivity::Thinking, None, BotMotionLevel::Full, true, false, true);
    snap.pose = rest_pose(BotAvatarState::Default);
    snap.pose.eye_open = 1.0;
    let widths = |snap: &BotSnapshot| {
        let strokes = ink(draw(snap));
        let dots = &strokes[strokes.len() - 4..];
        assert!(dots.iter().all(|stroke| stroke.round));
        assert!(dots.iter().all(|stroke| stroke.points.len() == 4));
        dots.iter().map(|stroke| stroke.width).collect::<Vec<_>>()
    };
    let front = widths(&snap);
    assert!(front[1] > 0.6 && front[3] > 0.6);
    for yaw in [0.3, 0.6, 0.75] {
        snap.pose.yaw = yaw;
        assert_eq!(widths(&snap), front);
    }
}

// case: keep their place on the glass while the rig looks about: its look turns the head, not the dots
#[test]
fn a_screens_dots_keep_their_place_however_the_rig_looks() {
    // Electron's frame: a still head (no turn, no tilt) whose rig looks about; the dots' lit strokes are compared with
    // the same frame looking ahead. bots.rs's screen path places the eyes from screen_eye_layout and never from the
    // rig's look (Bot.tsx withGlyphEyes, `screenEyes`, on main 3dd0bca:1375-1404).
    let stage = BotStage::default();
    let mut snap = stage.snapshot_bot("test-sweep-look", "prompt", FaceActivity::Thinking, None, BotMotionLevel::Full, true, false, true);
    snap.eyes = Some(["•".to_owned(), "•".to_owned()]);
    snap.pose = rest_pose(BotAvatarState::Default);
    snap.pose.eye_open = 1.0;
    let dots = |snap: &BotSnapshot| {
        let strokes = ink(draw(snap));
        strokes[strokes.len() - 4..].iter().map(|s| s.points.clone()).collect::<Vec<_>>()
    };
    for seconds in [0.3, 0.9, 1.6] {
        snap.s_seconds = seconds;
        snap.pose.look_x = 0.0;
        snap.pose.look_y = 0.0;
        let ahead = dots(&snap);
        for (x, y) in [(4.5, 0.0), (-4.5, 3.0), (3.6, -2.4), (-9.0, 7.0)] {
            snap.pose.look_x = x;
            snap.pose.look_y = y;
            assert_eq!(dots(&snap), ahead, "look {x},{y} at {seconds}");
        }
    }
}

// case: blink, dots too: a dot, with no length to squash, closes into the screen's dash and never thinner (2026-10-05)
#[test]
fn a_blinking_dot_closes_into_the_screens_dash_and_never_thinner() {
    // Bot.tsx traceGlyph (main 3dd0bca:1068-1071): a dot's closing is (1 - squash) / 0.92, so the shut squash (0.08)
    // closes it all the way, into a dash as wide as the screen's own `-` and as heavy. `lights` draws at a scale of 1
    // through the older ink, whose strokes are 0.65 of a glyph's weight.
    let k = 0.65_f32;
    let (dot, dash) = (8.4 * k, 4.6 * k);
    let lit = |open: f64| lights(["•", "•"], 1.0, open).into_iter().skip(1).step_by(2).collect::<Vec<_>>();
    let mut last = f32::INFINITY;
    for openness in [1.0, 0.8, 0.6, 0.4, 0.2, 0.05] {
        let strokes = lit(openness);
        assert_eq!(strokes.len(), 2);
        for stroke in &strokes {
            // Round however far it has shut, as heavy as the dash at the least, and lighter only as it shuts.
            assert!(stroke.round, "at {openness}");
            assert!(stroke.width >= dash - 1e-5, "at {openness}: {} under the dash's {dash}", stroke.width);
            assert!(stroke.width <= dot + 1e-5, "at {openness}: {} over the dot's {dot}", stroke.width);
            assert!(stroke.width <= last + 1e-5, "at {openness}: heavier than before");
        }
        last = strokes.iter().map(|s| s.width).fold(f32::INFINITY, f32::min);
    }
    // Shut, it is a dash: level, and as wide as the screen's own `-` (9.6 units across).
    let shut = &lit(0.0)[0];
    let p = &shut.points;
    assert!((p[3] - p[1]).abs() < 1e-6, "not level: {p:?}");
    assert!(((p[2] - p[0]).abs() - 9.6).abs() < 1e-3, "{} across, not the dash's 9.6", (p[2] - p[0]).abs());
    assert!((shut.width - dash).abs() < 1e-5);
}
