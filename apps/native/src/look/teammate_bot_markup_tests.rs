//! every-teammate-is-a-bot.test.tsx, "what a teammate bot draws": Electron reads TeammateBot's markup. Here the same three
//! cases read the real face in a window: what it is drawn as, what the rig is told, and its accessibility tree.

use super::*;
use crate::look::bot_stage::PresenceDot;
use locust_core::bot_spec::seed_avatar;
use serde_json::Value;

/// `{ ...seedAvatar('tm_atlas'), bot: { shape: 'droid', face: 'eyes' } }` in `hue`.
fn atlas(hue: &str) -> FaceLook {
    let a = seed_avatar("tm_atlas");
    FaceLook {
        hue: hue.to_owned(),
        parts: Some([a.headwear, a.accessory, a.mouth]),
        bot: Some(("droid".to_owned(), "eyes".to_owned())),
        bot_screen: None,
        pet: None,
    }
}

thread_local! {
    /// The face the test window draws: its hue, size and options (a view is a plain `fn`, so it reads them here).
    static CASE: std::cell::Cell<(&'static str, f32, FaceActivity, Option<PresenceDot>, Option<&'static str>)> =
        const { std::cell::Cell::new(("teal", 26.0, FaceActivity::Idle, None, None)) };
}

fn view(s: &crate::State, _: &mut rune::Cx<crate::State>) -> El {
    let (hue, size, activity, presence, a11y_label) = CASE.with(std::cell::Cell::get);
    let l = super::super::controls::Look::new(true);
    let opts = BotFaceOpts { activity, presence, a11y_label, ..Default::default() };
    row().child(bot_face_with_look(s, "atlas", "tm_atlas", "Atlas", Some(&atlas(hue)), size, opts, &l))
}

fn draw(hue: &'static str, size: f32, activity: FaceActivity, presence: Option<PresenceDot>, name: Option<&'static str>) -> rune::Runtime<crate::State> {
    CASE.with(|case| case.set((hue, size, activity, presence, name)));
    let mut rt = rune::Runtime::new(crate::State::default(), view, (200.0, 200.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn node<'a>(tree: &'a Value, key: &str) -> Option<&'a Value> {
    if tree["key"] == key {
        return Some(tree);
    }
    tree["children"].as_array()?.iter().find_map(|child| node(child, key))
}

/// The amber ring (`.lc-bot__ring`) is the one stroke drawn under the body, so it comes first.
fn ringed(key: &str) -> bool {
    format!("{:?}", drawn_shape(key).expect("drawn")).starts_with("Shape { ops: [Stroke")
}

#[test]
fn keeps_the_hooks_the_face_had_the_activity_the_teammate_and_its_own_shape() {
    let rt = draw("teal", 26.0, FaceActivity::Working, None, None);
    // data-activity="working"
    assert_eq!(rt.state.bot_stage.desired_activity("atlas"), Some(FaceActivity::Working));
    // data-bot="droid"
    assert_eq!(drawn_look("atlas"), Some(("droid".to_owned(), "teal".to_owned())));
    // data-teammate="tm_atlas": the face is the teammate's own, its rig seeded from the id.
    assert_eq!(rt.state.bot_stage.seed("atlas"), Some(locust_core::bot_spec::seed_of("tm_atlas")));
    // aria-hidden="true": drawn, but not in the accessibility tree.
    assert!(rt.presented("bot-atlas").is_some());
    assert!(node(&rt.accessibility_json(), "bot-atlas").is_none());
}

#[test]
fn wears_locusts_marks_the_amber_ring_and_dot_of_a_teammate_waiting_on_you() {
    let _rt = draw("blue", 32.0, FaceActivity::Waiting, Some(PresenceDot::Waiting), None);
    assert!(ringed("atlas"), "lc-bot__ring");
    assert_eq!(drawn_presence("atlas"), Some(Some(PresenceDot::Waiting)), "lc-presence--amber");
    let _rt = draw("blue", 32.0, FaceActivity::Idle, None, None);
    assert!(!ringed("atlas"), "no ring at rest");
}

// TeammateBot.tsx 445: the ring is the waiting activity's; the amber dot alone does not bring it.
#[test]
fn the_ring_is_the_waiting_activitys_not_the_dots() {
    let _rt = draw("blue", 32.0, FaceActivity::Waiting, None, None);
    assert!(ringed("atlas"));
    let _rt = draw("blue", 32.0, FaceActivity::Working, Some(PresenceDot::Waiting), None);
    assert!(!ringed("atlas"));
}

#[test]
fn answers_to_the_name_where_it_stands_in_for_one() {
    let rt = draw("rose", 32.0, FaceActivity::Idle, None, Some("Atlas"));
    let tree = rt.accessibility_json();
    let face = node(&tree, "bot-atlas").expect("in the accessibility tree");
    assert_eq!(face["name"], "Atlas");
    assert_eq!(face["role"], "image");
}

// Electron only-the-face-you-talk-to-hops.test.tsx:55–64, TeammateBot.tsx:361.
// This checks the implicit Subtle mode; the rendered class's bounce still needs the protected bot stage.
#[test]
fn a_teammate_bot_defaults_to_subtle_on_the_actual_team_card() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    let mut s = crate::State::default();
    s.browser.initialized = true;
    crate::pages::show(&mut s, crate::pages::Page::Team);
    s.people_panel.team = serde_json::json!({
        "teammates": [{"teammateId":"tm_yurt", "name":"Yurt", "role":"Docs & QA", "route":{"runtime":"codex"}}]
    });
    let mut rt = rune::Runtime::new(s, crate::view, (1100.0, 780.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let slot = "team-face-tm_yurt";
    assert!(rt.find(&format!("bot-{slot}")).is_some(), "the real Team card mounts the face");
    assert_eq!(DRAWN_MOTION.with(|d| d.borrow().get(slot).copied()), Some(BotMotionLevel::Subtle),
        "the Team card asks for subtle motion when not told otherwise");
    for activity in [FaceActivity::Working, FaceActivity::Thinking, FaceActivity::Waiting] {
        let _rt = draw("pearl", 26.0, activity, None, None);
        assert_eq!(DRAWN_MOTION.with(|d| d.borrow().get("atlas").copied()), Some(BotMotionLevel::Subtle));
    }
}

// Electron only-the-face-you-talk-to-hops.test.tsx:55–64; TeammateBot.tsx:432–446.
// case: is what a teammate bot is unless it is told otherwise
#[test]
fn the_default_teammate_bot_bounces_while_working_or_thinking_not_waiting() {
    use rune::{Cx, Env, Runtime};
    fn view(s: &crate::State, _: &mut Cx<crate::State>) -> El {
        let (hue, size, activity, presence, a11y_label) = CASE.with(std::cell::Cell::get);
        let look = super::super::controls::Look::new(true);
        let opts = BotFaceOpts { activity, presence, a11y_label, runtime: Some("codex"), ..Default::default() };
        row().pixel_snap(false).child(bot_face_with_look(s, "bounce", "tm_yurt", "Yurt", Some(&atlas(hue)), size, opts, &look))
    }
    fn bounds(rt: &Runtime<crate::State>, key: &str) -> [f32; 4] {
        rt.presented(key).unwrap_or_else(|| panic!("missing {key}")).0
    }
    for (activity, bounces) in [(FaceActivity::Working, true), (FaceActivity::Thinking, true), (FaceActivity::Waiting, false)] {
        // A badge-bearing size tests the actual outer wrapper, not only its canvas.
        CASE.with(|case| case.set(("pearl", 44.0, activity, Some(PresenceDot::Working), Some("Yurt"))));
        let mut rt = Runtime::new(crate::State::default(), view, (200.0, 200.0), Env::new(true, 1.0));
        rt.frame(0.0);
        assert_eq!(DRAWN_MOTION.with(|d| d.borrow().get("bounce").copied()), Some(BotMotionLevel::Subtle));
        assert_eq!(rt.state.bot_stage.bounces("bounce"), bounces, "{activity:?} bounce decision");
        let face = bounds(&rt, "bot-bounce");
        let badge = bounds(&rt, "bot-mark-bounce-codex");
        rt.frame(0.02); // Before the first step, there is no interpolation.
        assert_eq!(bounds(&rt, "bot-bounce")[1], face[1], "steps(3) holds before the first jump");
        rt.frame(0.34); // Within the 23% peak's first step.
        let delta = bounds(&rt, "bot-bounce")[1] - face[1];
        let want = if bounces { -0.07 * 44.0 } else { 0.0 };
        assert!((delta - want).abs() < 0.55, "{activity:?}: face's seven-percent wrapper lift, got {delta}");
        assert!((bounds(&rt, "bot-mark-bounce-codex")[1] - badge[1] - delta).abs() < 0.55,
            "runtime badge rides with the whole face");
        rt.frame(0.5);
        assert_eq!(bounds(&rt, "bot-bounce")[1], face[1], "the longer rest is at the original position");
    }
}

fn mounted_working_bounce(reduced: bool, activity: FaceActivity) -> rune::Runtime<crate::State> {
    let s = crate::State::default();
    s.reduced_motion.set(reduced);
    CASE.with(|case| case.set(("pearl", 44.0, activity, Some(PresenceDot::Working), Some("Atlas"))));
    let mut rt = rune::Runtime::new(s, view, (200.0, 200.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn face_top(rt: &rune::Runtime<crate::State>) -> f32 {
    rt.presented("bot-atlas").expect("the mounted teammate face").0[1]
}

// apps/desktop/src/main/only-the-face-you-talk-to-hops.test.ts:63–71
// Renderer components/TeammateBot.tsx:432–446; shell.css:5466–5500.
// case: is a small lift and a longer rest
#[test]
fn the_mounted_subtle_face_lifts_seven_percent_then_rests_for_most_of_its_cycle() {
    let mut rt = mounted_working_bounce(false, FaceActivity::Working);
    let original = face_top(&rt);
    let height = rt.presented("bot-atlas").unwrap().0[3];
    rt.frame(0.02);
    assert_eq!(face_top(&rt), original, "step easing holds before the first step");
    rt.frame(0.34);
    assert!((face_top(&rt) - original + height * 0.07).abs() < 0.55,
        "mounted subtle face travels seven percent at the CSS peak");
    rt.frame(0.34); // 0.70: just after 46% of the 1.5-second cycle.
    assert_eq!(face_top(&rt), original, "the face is back by the shorter half of the cycle");
    for _ in 0..3 {
        rt.frame(0.24); // 0.94, 1.18, 1.42: sample the rest of that same cycle.
        assert_eq!(face_top(&rt), original, "the longer rest does not move the face");
    }
}

// apps/desktop/src/main/only-the-face-you-talk-to-hops.test.ts:73–75
// Renderer components/TeammateBot.tsx:432–446; shell.css:5515–5521.
// case: stops for a person who asked for less motion
#[test]
fn a_reduced_motion_window_does_not_attach_the_teammate_bounce() {
    let mut moving = mounted_working_bounce(false, FaceActivity::Working);
    let start = face_top(&moving);
    moving.frame(0.36);
    assert!(face_top(&moving) < start, "same working face animates without reduced motion");

    let mut still = mounted_working_bounce(true, FaceActivity::Working);
    let reduced_start = face_top(&still);
    for step in [0.02, 0.34, 0.34, 0.24] {
        still.frame(step);
        assert_eq!(face_top(&still), reduced_start, "reduced motion keeps the whole face still through the peak");
    }
}
