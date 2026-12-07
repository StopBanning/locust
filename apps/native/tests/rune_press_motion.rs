//! `El::press_motion`: the press overlay and the press scale land on the down and go back to rest on the curve given,
//! as CSS's `transition: background 120ms ease` lets an `:active` background out. Without it Rune keeps its own
//! springs, so nothing that does not ask changes.
use rune::{col, el, Color, Curve, Easing, Env, Runtime};

const STEP: f64 = 1.0 / 60.0;

fn window(release: Option<f32>) -> Runtime<Option<f32>> {
    let mut rt = Runtime::new(
        release,
        |release, _| {
            let mut button = el()
                .key("button")
                .size(100.0, 40.0)
                .fill(Color::BLACK)
                .press(Color::WHITE)
                .press_scale(0.9)
                .on_press(|_: &mut Option<f32>| {});
            if let Some(seconds) = *release {
                button = button.press_motion(Curve::tween(seconds, Easing::EASE));
            }
            col().padding(40.0).child(button)
        },
        (300.0, 200.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt
}

fn down(rt: &mut Runtime<Option<f32>>) {
    rt.pointer_move(90.0, 60.0);
    rt.pointer_down(90.0, 60.0);
    rt.frame(STEP);
}

fn press(rt: &Runtime<Option<f32>>) -> f32 {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("button"))
        .unwrap()
        .press
}

fn width(rt: &Runtime<Option<f32>>) -> f32 {
    rt.instances
        .iter()
        .filter(|i| i.fill[3] > 0.0)
        .map(|i| i.rect[2])
        .fold(0.0, f32::max)
}

/// Down, one frame, up, then the press and the drawn width after each of `frames` frames.
fn release(rt: &mut Runtime<Option<f32>>, frames: usize) -> Vec<(f32, f32)> {
    down(rt);
    assert_eq!(press(rt), 1.0, "the press lands on the down");
    assert!(
        (width(rt) - 90.0).abs() < 0.01,
        "and the scale with it: {}",
        width(rt)
    );
    rt.pointer_up(90.0, 60.0);
    (0..frames)
        .map(|_| {
            rt.frame(STEP);
            (press(rt), width(rt))
        })
        .collect()
}

// case: CSS `transition: background 120ms` letting an `:active` background out (tokens.css:585): the press overlay
// and press scale are gone 120 ms after release, and the window asks for no frame after.
#[test]
fn a_press_with_a_release_curve_lets_go_on_it_and_then_asks_for_no_frame() {
    let mut rt = window(Some(0.12));
    let out = release(&mut rt, 8);
    let (half, half_w) = out[3];
    assert!(half > 0.05 && half < 0.95, "on its way at 4 frames: {half}");
    assert!(
        half_w > 90.5 && half_w < 99.5,
        "growing back at 4 frames: {half_w}"
    );
    let (end, end_w) = out[7];
    assert_eq!(end, 0.0, "gone by 120 ms");
    assert!((end_w - 100.0).abs() < 0.01, "whole by 120 ms: {end_w}");
    assert!(!rt.frame(STEP), "at rest once it has let go");
}

// case: the release follows the curve it is given, not a fixed one.
#[test]
fn a_longer_release_curve_lets_go_more_slowly() {
    let mut quick = window(Some(0.12));
    let mut slow = window(Some(0.4));
    let (q, s) = (release(&mut quick, 6), release(&mut slow, 6));
    assert!(
        s[5].0 > q[5].0 + 0.2,
        "slow {} beside quick {}",
        s[5].0,
        q[5].0
    );
}

// case: an element with no press_motion keeps Rune's own springs (no change for every other control).
#[test]
fn without_a_release_curve_rune_keeps_its_own() {
    // Rune's quick spring in, as before the patch: not there in one frame.
    let mut rt = window(None);
    down(&mut rt);
    let first = press(&rt);
    assert!(
        first > 0.0 && first < 0.99,
        "Rune's quick spring, not a cut: {first}"
    );
    // And its snappy spring and pop out: neither has let go in 120 ms.
    for _ in 0..30 {
        rt.frame(STEP);
    }
    rt.pointer_up(90.0, 60.0);
    let mut last = (0.0, 0.0);
    for _ in 0..8 {
        rt.frame(STEP);
        last = (press(&rt), width(&rt));
    }
    assert!(
        last.0 > 0.0 || (last.1 - 100.0).abs() > 0.01,
        "Rune's own springs, not a 120 ms tween: {last:?}"
    );
}

// case: a press whose colour is dropped while held (the model chip, pointer left) goes back to rest and does not
// show at once when the colour comes back.
#[test]
fn a_press_colour_dropped_while_held_leaves_no_press_behind() {
    // The app takes the press colour away mid-press (the pointer left), then gives it back: the press must not show.
    #[derive(Clone, Copy)]
    struct S {
        colour: bool,
    }
    let mut rt = Runtime::new(
        S { colour: true },
        |s, _| {
            let mut button = el()
                .key("button")
                .size(100.0, 40.0)
                .on_press(|_: &mut S| {});
            if s.colour {
                button = button
                    .press(Color::WHITE)
                    .press_motion(Curve::tween(0.12, Easing::EASE));
            }
            col().padding(40.0).child(button)
        },
        (300.0, 200.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    let press = |rt: &Runtime<S>| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("button"))
            .unwrap()
            .press
    };
    rt.pointer_move(90.0, 60.0);
    rt.pointer_down(90.0, 60.0);
    rt.frame(STEP);
    assert_eq!(press(&rt), 1.0);
    rt.update(|s, _| s.colour = false);
    rt.pointer_move(5.0, 5.0);
    rt.pointer_up(5.0, 5.0);
    for _ in 0..30 {
        rt.frame(STEP);
    }
    assert_eq!(
        press(&rt),
        0.0,
        "the press went back to rest without its colour"
    );
    rt.update(|s, _| s.colour = true);
    rt.frame(STEP);
    assert_eq!(
        press(&rt),
        0.0,
        "and does not show when the colour comes back"
    );
}
