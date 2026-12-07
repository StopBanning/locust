//! `El::focus_within_motion`: a `focus_within_ring` and `focus_within_glow` come in when focus enters the box and go
//! out when it leaves, on the curve given, as CSS `transition: box-shadow 140ms ease` fades a `:focus-within` glow
//! (Locust's message box, shell.css:8714). Without it, or under Reduce Motion, they land at once, so nothing that does
//! not ask changes.
use rune::{col, el, text_input, Color, Curve, Easing, Env, Key, KeyEvent, Runtime, TextEdit, TextStyle};

const STEP: f64 = 1.0 / 60.0;
const EDGE: Color = Color { r: 1.0, g: 1.0, b: 1.0, a: 0.8 };
const GLOW: Color = Color { r: 1.0, g: 1.0, b: 1.0, a: 0.3 };

#[derive(Clone)]
struct S {
    fade: Option<f32>,
    field: TextEdit,
}

fn window(fade: Option<f32>) -> Runtime<S> {
    window_with(fade, TextEdit::new(""))
}

fn window_with(fade: Option<f32>, field: TextEdit) -> Runtime<S> {
    let mut rt = Runtime::new(
        S { fade, field },
        |s, _| {
            let mut field_box = el()
                .key("box")
                .size(200.0, 40.0)
                .padding(8.0)
                .fill(Color::BLACK)
                .focus_within_ring(1.0, 0.0, EDGE)
                .focus_within_glow(3.0, GLOW)
                .child(text_input(&s.field, TextStyle::new(14.0, 400.0)).key("field").w(180.0).on_edit(|s: &mut S| &mut s.field));
            if let Some(seconds) = s.fade {
                field_box = field_box.focus_within_motion(Curve::tween(seconds, Easing::EASE));
            }
            let next = el().key("next").size(40.0, 40.0).fill(Color::BLACK).focusable(true).on_press(|_: &mut S| {});
            col().padding(40.0).gap(20.0).child(field_box).child(next)
        },
        (400.0, 300.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt
}

/// The alpha of the ring `width` points wide drawn round the box (0 when none is).
fn ring(rt: &Runtime<S>, width: f32) -> f32 {
    let b = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("box")).unwrap().rect;
    rt.instances
        .iter()
        .filter(|i| i.params[0] == width && i.fill == [0.0; 4] && (i.rect[0] - (b[0] - width)).abs() < 0.3 && (i.rect[2] - (b[2] + 2.0 * width)).abs() < 0.3)
        .map(|i| i.border[3])
        .fold(0.0, f32::max)
}

fn focus(rt: &mut Runtime<S>) {
    rt.pointer_move(100.0, 60.0);
    rt.pointer_down(100.0, 60.0);
    rt.pointer_up(100.0, 60.0);
    rt.pointer_move(390.0, 290.0);
}

fn frames(rt: &mut Runtime<S>, n: usize) -> Vec<(f32, f32)> {
    (0..n)
        .map(|_| {
            rt.frame(STEP);
            (ring(rt, 1.0), ring(rt, 3.0))
        })
        .collect()
}

// case: CSS `transition: box-shadow 140ms ease` (Locust's message box, shell.css:8714): the edge and the glow rise over
// 140 ms after focus enters, fall over 140 ms after it leaves, and the window asks for no frame either side.
#[test]
fn a_focus_within_ring_with_a_curve_fades_in_and_out_on_it_and_then_asks_for_no_frame() {
    let mut rt = window(Some(0.14));
    assert_eq!(ring(&rt, 1.0), 0.0, "no ring before focus");
    focus(&mut rt);
    let rise = frames(&mut rt, 10);
    assert!(rise[3].0 > 0.05 && rise[3].0 < EDGE.a - 0.05, "the edge on its way in at 4 frames: {rise:?}");
    assert!(rise[3].1 > 0.01 && rise[3].1 < GLOW.a - 0.01, "the glow with it: {rise:?}");
    assert!(rise.windows(2).all(|w| w[1].0 >= w[0].0 && w[1].1 >= w[0].1), "only rising: {rise:?}");
    assert!((rise[8].0 - EDGE.a).abs() < 1e-3 && (rise[8].1 - GLOW.a).abs() < 1e-3, "whole by 140 ms: {rise:?}");
    assert!(!rt.frame(STEP), "at rest once it is in");
    rt.key(KeyEvent::from(Key::Tab));
    let fall = frames(&mut rt, 10);
    assert!(fall[3].0 > 0.05 && fall[3].0 < EDGE.a - 0.05, "the edge on its way out at 4 frames: {fall:?}");
    assert!(fall.windows(2).all(|w| w[1].0 <= w[0].0 && w[1].1 <= w[0].1), "only falling: {fall:?}");
    assert_eq!(fall[8], (0.0, 0.0), "gone by 140 ms: {fall:?}");
    assert!(!rt.frame(STEP), "at rest once it is out");
}

// case: an element with no focus_within_motion keeps the ring landing at once (no change for every other box).
#[test]
fn without_a_curve_the_ring_lands_at_once() {
    let mut rt = window(None);
    focus(&mut rt);
    rt.frame(STEP);
    assert_eq!((ring(&rt, 1.0), ring(&rt, 3.0)), (EDGE.a, GLOW.a), "there on the first frame");
    rt.key(KeyEvent::from(Key::Tab));
    rt.frame(STEP);
    assert_eq!((ring(&rt, 1.0), ring(&rt, 3.0)), (0.0, 0.0), "gone on the first frame");
}

// case: Reduce Motion lands the ring at once even with a curve (Rune's rule for every transition it runs).
#[test]
fn under_reduce_motion_a_ring_with_a_curve_lands_at_once() {
    let mut rt = window(Some(0.14));
    rt.set_system_reduced_motion(true);
    rt.frame(STEP);
    focus(&mut rt);
    rt.frame(STEP);
    assert_eq!((ring(&rt, 1.0), ring(&rt, 3.0)), (EDGE.a, GLOW.a), "there on the first frame");
}

// case: a field focused as its box mounts shows the ring at once and asks for no frame, as CSS runs no transition on
// an element's first style (Locust's composer takes the keys as the window opens).
#[test]
fn focus_that_arrives_as_the_box_mounts_lands_at_once() {
    let mut field = TextEdit::new("");
    field.focused = true;
    let mut rt = window_with(Some(0.14), field);
    assert_eq!((ring(&rt, 1.0), ring(&rt, 3.0)), (EDGE.a, GLOW.a), "there on the first frame");
    assert!(!rt.frame(STEP), "and nothing to animate");
}
