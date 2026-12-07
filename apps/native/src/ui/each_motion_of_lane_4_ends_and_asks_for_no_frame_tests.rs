//! The window draws nothing at rest, so every motion of Big Brother's M3, M10 and M14 has to stop asking for frames
//! when it ends: the header icon's hover fade and press (`look::controls::head_glyph`), the theme thumb's slide
//! (`settings_components::sliding_segmented`) and the message box's rim fading in and out (`controls::composer_box`). In
//! a window of their own where nothing else moves; Rune's `Runtime::frame` says whether anything still moves, as
//! `look::press_tests` reads it.
use super::*;
use crate::look::controls::{composer_box, head_glyph, Look};
use crate::settings_panel::components::{segmented_choice_on_thumb, sliding_segmented};
use rune::{col, ElementInfo, Env, Key, KeyEvent, Runtime, TextEdit};

const STEP: f64 = 1.0 / 60.0;
const SEGMENTS: [(&str, &str); 3] = [("seg-dark", "Dark"), ("seg-light", "Light"), ("seg-system", "Match computer")];

#[derive(Clone)]
struct S {
    chosen: usize,
    rest: Option<[f32; 4]>,
    field: TextEdit,
}

fn view(s: &S, _: &mut rune::Cx<S>) -> El {
    let l = Look::new(true);
    let choices = SEGMENTS.iter().enumerate().map(|(i, (key, words))| {
        segmented_choice_on_thumb(&l, "track", key, words, i == s.chosen, s.rest).on_press(move |s: &mut S| s.chosen = i)
    });
    col()
        .padding(40.0)
        .gap(30.0)
        .child(sliding_segmented(&l, "track", "Theme", SEGMENTS[s.chosen].0, s.rest, |s: &mut S, at| s.rest = Some(at), choices))
        .child(composer_box(&l).key("box").child(rune::text_input(&s.field, l.ty.body).key("field").w(300.0).on_edit(|s: &mut S| &mut s.field)))
        .child(
            head_glyph(&l, &crate::look::icons::ACTIVITY, "Activity".into(), "Activity".into(), false, false)
                .key("head")
                .on_press(|_: &mut S| {}),
        )
        .child(el().key("away").size(40.0, 40.0))
}

fn window() -> Runtime<S> {
    let mut rt = Runtime::new(S { chosen: 0, rest: None, field: TextEdit::new("") }, view, (600.0, 400.0), Env::new(true, 1.0));
    rt.frame(0.0);
    run(&mut rt, 0.5);
    rt
}

fn info(rt: &Runtime<S>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

fn centre(rt: &Runtime<S>, key: &str) -> (f32, f32) {
    let r = info(rt, key).rect;
    (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
}

fn run(rt: &mut Runtime<S>, seconds: f64) {
    for _ in 0..(seconds / STEP).ceil() as usize {
        rt.frame(STEP);
    }
}

fn click(rt: &mut Runtime<S>, key: &str) {
    let (x, y) = centre(rt, key);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

// case: the window draws nothing at rest (the lane's CPU rule): after the header icon's hover fade in, its press, its
// fade out, the thumb's slide one way and back, and the rim's fade in and out, each asks for frames while it moves and
// none once it has ended.
#[test]
fn no_frame_is_asked_for_after_each_motion() {
    let mut rt = window();
    assert!(!rt.frame(STEP), "at rest before anything");

    // M3: the header icon (head_glyph) fades its hover in, presses, lets go and fades out.
    let (x, y) = centre(&rt, "head");
    rt.pointer_move(x, y);
    assert!(rt.frame(STEP), "the header icon's hover fade asks for frames");
    run(&mut rt, 0.2);
    assert!(!rt.frame(STEP), "and none once it is in");
    rt.pointer_down(x, y);
    rt.frame(STEP);
    rt.pointer_up(x, y);
    assert!(rt.frame(STEP), "the press lets go over frames");
    run(&mut rt, 0.2);
    assert!(!rt.frame(STEP), "and none once it has let go");
    let (ax, ay) = centre(&rt, "away");
    rt.pointer_move(ax, ay);
    assert!(rt.frame(STEP), "the fade out asks for frames");
    run(&mut rt, 0.2);
    assert!(!rt.frame(STEP), "and none once it is out");

    // M10: the thumb slides to Light and back to Dark.
    for key in ["seg-light", "seg-dark"] {
        click(&mut rt, key);
        let before = info(&rt, "track-thumb").rect[0];
        assert!(rt.frame(STEP), "the slide to {key} asks for frames");
        assert_ne!(info(&rt, "track-thumb").rect[0], before, "and moves the thumb");
        run(&mut rt, 0.3);
        let (ax, ay) = centre(&rt, "away");
        rt.pointer_move(ax, ay);
        run(&mut rt, 0.3);
        assert!(!rt.frame(STEP), "none once the thumb is under {key} and the segment's hover is out");
        assert_eq!(info(&rt, "track-thumb").rect[0], info(&rt, key).rect[0]);
    }

    // M14: the rim fades in on the click into the box, and out as Tab takes the keys to the header icon.
    click(&mut rt, "field");
    rt.frame(0.0);
    assert!(info(&rt, "field").focused, "the click puts the keys in the field");
    assert!(rt.frame(STEP), "the rim's fade in asks for frames");
    run(&mut rt, 0.3);
    let (ax, ay) = centre(&rt, "away");
    rt.pointer_move(ax, ay);
    run(&mut rt, 0.3);
    assert!(!rt.frame(STEP), "and none once the rim is in");
    rt.key(KeyEvent::from(Key::Tab));
    rt.frame(0.0);
    assert!(!info(&rt, "field").focused, "Tab takes the keys out of the box");
    assert!(rt.frame(STEP), "the rim's fade out asks for frames");
    run(&mut rt, 0.3);
    assert!(!rt.frame(STEP), "and none once the rim is gone");
}

// case: shell.css:3630-3635 (`.lc-segmented > .lc-button.is-active` is raised itself) and the sliding thumb's own
// promise (settings_components::sliding_segmented): the frame the thumb lands under the new choice, that segment is
// raised itself at once, not fading its raised look in after the thumb has already arrived.
#[test]
fn the_new_choice_is_raised_in_the_frame_the_thumb_lands() {
    let mut rt = window();
    let raised = Look::new(true).c("segment-thumb");
    click(&mut rt, "seg-light");
    let (x, y) = centre(&rt, "away");
    rt.pointer_move(x, y);
    let target = info(&rt, "seg-light").rect;
    let mut landed = false;
    for _ in 0..60 {
        rt.frame(STEP);
        if (0..4).all(|k| (info(&rt, "track-thumb").rect[k] - target[k]).abs() < 0.01) { landed = true; break; }
    }
    assert!(landed, "the thumb lands under Light");
    rt.frame(STEP);
    rt.frame(STEP);
    assert_eq!(info(&rt, "seg-light").fill, raised, "Light is raised itself two frames after the thumb lands");
}
