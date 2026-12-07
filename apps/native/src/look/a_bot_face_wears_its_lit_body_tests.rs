//! A BOT'S FACE WEARS ITS LIT BODY, WARPED ONLY AS IT MOVES (Home at rest under 1% of a core).
//!
//! Electron draws every bot over bot-avatars' lit body. The port lights the body once (`bot_material::lit_body`); the
//! window shows it as a picture behind the face (`bot_body::lit_bot`). A still face shares one picture across rebuilds
//! (`faces::face`); a live face's picture is the stage's (`BotStage::live_body`), warped again only when the pose
//! moves, never for a blink or a glance.
use super::*;
use crate::look::bot_stage::{BotStage, FaceDrawing};
use crate::look::bots::BotDrawSpec;
use crate::look::bots::bot_body::BODY_SCALE;
use locust_core::bot_rig::{BotMotionLevel, FaceActivity};
use locust_core::bot_spec::BotFace;
use rune::{Env, Runtime};

const SLOT: &str = "roster-tm_wren";

/// The real window, focused, the wide sidebar showing Wren, whose face moves while `busy` (as in bot_stage_live_tests).
fn window(busy: bool) -> Runtime<State> {
    let mut s = State {
        layout_pref: "wide".into(),
        window_focused: true,
        ..State::default()
    };
    apply_team(
        &mut s,
        vec![Teammate {
            id: "tm_wren".into(),
            name: "Wren".into(),
            role: String::new(),
            runtime: Some("codex".into()),
            model: None,
            account: None,
            busy,
            runs_in: "ask".into(),
            folder: None,
        }],
    );
    s.browser.initialized = true;
    let mut rt = Runtime::new(s, view, (1100.0, 780.0), Env::new(true, 1.0));
    rt.poll = Some(poll);
    rt.frame(0.0);
    rt
}

#[test]
fn a_moving_face_warps_its_body_as_it_moves_and_a_face_at_rest_warps_none() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    let mut rt = window(true);
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    let before = rt.state.bot_stage.body_warps(SLOT);
    assert!(before >= 1, "the face wears a lit body");
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    let moving = rt.state.bot_stage.body_warps(SLOT) - before;
    assert!(
        moving >= 10,
        "a working face's body follows its pose: {moving} warps in a second"
    );
    // Control: a face at rest, once it has settled, warps its body no more.
    let mut rt = window(false);
    for _ in 0..240 {
        rt.frame(1.0 / 60.0);
    }
    let settled = rt.state.bot_stage.body_warps(SLOT);
    assert!(settled >= 1, "the idle face wears a lit body too");
    for _ in 0..120 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(
        rt.state.bot_stage.body_warps(SLOT),
        settled,
        "two seconds at rest warped nothing"
    );
}

#[test]
fn a_blink_or_a_glance_keeps_the_bodys_picture_and_a_step_warps_it() {
    let stage = BotStage::default();
    let slot = "test-lit-body-warps";
    let mut snap = stage.snapshot_bot(
        slot,
        "tm_x",
        FaceActivity::Idle,
        None,
        BotMotionLevel::Full,
        false,
        false,
        true,
    );
    let with = FaceDrawing::Bot {
        shape: "circle".into(),
        face: BotFace::Eyes,
        hue: "blue".into(),
        size: 40.0,
        light_theme: false,
        presence: None,
        ring: false,
    };
    fn spec(snap: &crate::look::bot_stage::BotSnapshot) -> BotDrawSpec<'_> {
        BotDrawSpec {
            shape: "circle",
            face: BotFace::Eyes,
            hue: "blue",
            size: 40.0,
            light_theme: false,
            presence: None,
            ring: false,
            snap,
        }
    }
    stage
        .live_face(slot, with, rune::Shape::new())
        .expect("the stage holds the face");
    let first = stage.live_body(slot, &spec(&snap)).expect("a lit body");
    assert_eq!(stage.body_warps(slot), 1);
    // A blink and a glance move the eyes alone.
    snap.pose.blink_l = 0.8;
    snap.pose.look_x = 0.6;
    let again = stage.live_body(slot, &spec(&snap)).expect("a lit body");
    assert_eq!(stage.body_warps(slot), 1, "the eyes moved, not the body");
    assert_eq!(
        format!("{first:?}"),
        format!("{again:?}"),
        "the same picture, not uploaded again"
    );
    // Control: a step across warps it.
    snap.pose.x += 2.0;
    stage.live_body(slot, &spec(&snap)).expect("a lit body");
    assert_eq!(stage.body_warps(slot), 2);
}

#[test]
fn a_still_face_is_drawn_over_its_lit_body() {
    // `faces::face` in a window of its own: the body's picture (an image, 1.5 times the face) behind the face.
    fn view(_: &(), _: &mut rune::Cx<()>) -> rune::El {
        let l = crate::look::controls::Look::new(true);
        rune::el().size(200.0, 200.0).child(
            crate::look::faces::face(None, "tm_still", "", None, 40.0, false, &l)
                .absolute(80.0, 80.0),
        )
    }
    let mut rt = Runtime::new((), view, (200.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    // rune's image instances (`render::KIND_IMAGE`).
    let images: Vec<[f32; 4]> = rt
        .instances
        .iter()
        .filter(|i| i.params[1] == 7.0)
        .map(|i| i.rect)
        .collect();
    assert!(
        images
            .iter()
            .any(|r| (r[0] - 70.0).abs() < 1.0 && (r[2] - 60.0).abs() < 1.0),
        "the lit body, 60 points wide at 70: {images:?}"
    );
    // Control: nothing else in the window is a picture.
    assert_eq!(images.len(), 1, "{images:?}");
}

#[test]
fn a_still_face_wears_the_body_lit_for_its_theme() {
    // Pearl is the hue whose body is another colour in the light theme (`hue_hex`), so its two bodies differ.
    let look = locust_core::native::FaceLook {
        hue: "pearl".into(),
        parts: Some([0, 0, 0]),
        bot: Some(("ghost".into(), "eyes".into())),
        bot_screen: None,
        pet: None,
    };
    let body_in = |dark: bool| {
        let _ = crate::look::faces::face(
            None,
            "tm_theme",
            "",
            Some(&look),
            40.0,
            false,
            &crate::look::controls::Look::new(dark),
        );
        format!(
            "{:?}",
            crate::look::faces::drawn_still_body("tm_theme")
                .expect("the still face wears a lit body")
        )
    };
    let lit_for = |light_theme: bool| {
        format!(
            "{:?}",
            crate::look::bots::bot_body::static_bot_body(
                "ghost",
                "pearl",
                40.0,
                false,
                light_theme,
                BODY_SCALE
            )
        )
    };
    assert_eq!(
        body_in(true),
        lit_for(false),
        "a dark window's still face wears the dark theme's body"
    );
    assert_eq!(
        body_in(false),
        lit_for(true),
        "a light window's still face wears the light theme's body"
    );
    // Control: the two themes' bodies are two pictures.
    assert_ne!(lit_for(false), lit_for(true));
}

/// A change to one part of a pose, and what it is called.
type Move = (&'static str, fn(&mut crate::look::bot_stage::BotSnapshot));

#[test]
fn every_way_a_pose_moves_the_body_warps_it_again() {
    // `body_pose_key`: each part of a pose that moves the body, changed alone, is a new picture.
    let stage = BotStage::default();
    let slot = "test-lit-body-every-move";
    let mut snap = stage.snapshot_bot(
        slot,
        "tm_y",
        FaceActivity::Idle,
        None,
        BotMotionLevel::Full,
        false,
        false,
        true,
    );
    let with = FaceDrawing::Bot {
        shape: "square".into(),
        face: BotFace::Eyes,
        hue: "clay".into(),
        size: 40.0,
        light_theme: false,
        presence: None,
        ring: false,
    };
    fn spec(snap: &crate::look::bot_stage::BotSnapshot) -> BotDrawSpec<'_> {
        BotDrawSpec {
            shape: "square",
            face: BotFace::Eyes,
            hue: "clay",
            size: 40.0,
            light_theme: false,
            presence: None,
            ring: false,
            snap,
        }
    }
    stage
        .live_face(slot, with, rune::Shape::new())
        .expect("the stage holds the face");
    stage.live_body(slot, &spec(&snap)).expect("a lit body");
    let moves: [Move; 9] = [
        ("a step across", |s| s.pose.x += 1.0),
        ("a step down", |s| s.pose.y += 1.0),
        ("a turn", |s| s.pose.yaw += 0.2),
        ("a nod", |s| s.pose.pitch += 0.2),
        ("a tilt", |s| s.pose.roll += 0.2),
        ("a stretch", |s| s.pose.sx += 0.05),
        ("a squash", |s| s.pose.sy += 0.05),
        ("a breath", |s| s.pose.breath += 0.3),
        ("a hop", |s| s.hop = !s.hop),
    ];
    for (k, (what, step)) in moves.iter().enumerate() {
        step(&mut snap);
        stage.live_body(slot, &spec(&snap)).expect("a lit body");
        assert_eq!(
            stage.body_warps(slot),
            k as u64 + 2,
            "{what} warps the body"
        );
    }
    // Control: the same pose again warps nothing, and nor does a whirl's angle: bot-avatars spends it on the whirl's
    // streaks round the face (`Qa`), never on the body, which would spin the whole ghost round.
    stage.live_body(slot, &spec(&snap)).expect("a lit body");
    snap.pose.whirl_angle += 2.0;
    stage.live_body(slot, &spec(&snap)).expect("a lit body");
    assert_eq!(stage.body_warps(slot), moves.len() as u64 + 1);
}
