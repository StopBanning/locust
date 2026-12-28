//! Hover under an open menu: what the menu covers is not hovered, as in CSS, where `:hover` follows what the pointer can
//! reach. What holds the menu stays hovered, and an `inert` overlay lets the pointer through.
mod support;

use rune::{Align, Color, Cx, El, Env, Runtime, Side, col, el};
use support::find;

#[derive(Default)]
struct S {
    open: bool,
    inert: bool,
    heard: Vec<(&'static str, bool)>,
}

/// Three rows 40 tall; the menu hangs under the first, 10 up over it, and covers the second and most of the third, 10 of
/// padding around its item.
fn view(s: &S, _: &mut Cx<S>) -> El {
    let lit = Color::WHITE.alpha(0.2);
    let mut menu = col().key("menu").size(120.0, 80.0).padding(10.0).fill(Color::BLACK)
        .child(el().key("item").size(100.0, 20.0).hover(lit).on_press(|_: &mut S| {}))
        .anchored("chip", Side::Bottom, Align::Start, -10.0)
        // An anchored element draws in tree order: raised, it is over the rows that come after it.
        .raise();
    if s.inert {
        menu = menu.inert();
    }
    col().key("root").w_full().h_full()
        .child(col().key("holder").hover(lit)
            .child(el().key("chip").size(200.0, 40.0).hover(lit).on_press(|s: &mut S| s.open = !s.open))
            .children(s.open.then_some(menu)))
        .child(el().key("row").size(200.0, 40.0).hover(lit).on_press(|_: &mut S| {})
            .on_hover_change(|s: &mut S, inside, _| s.heard.push(("row", inside))))
        .child(el().key("shared").size(200.0, 40.0).hover(lit).hover_group_shared("pair"))
}

fn runtime(s: S) -> Runtime<S> {
    let mut rt = Runtime::new(s, view, (300.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn hover(rt: &Runtime<S>, key: &str) -> f32 {
    find(rt, key).hover
}

fn point(rt: &mut Runtime<S>, x: f32, y: f32) {
    rt.pointer_move(x, y);
    for _ in 0..30 { rt.frame(1.0 / 60.0); }
}

#[test]
fn a_row_under_an_open_menu_does_not_light() {
    let mut rt = runtime(S { open: true, ..S::default() });
    // On the item, then on the menu's own padding (it stays 8 inside the window), which takes no press.
    for (x, y, item) in [(50.0, 50.0, 1.0), (12.0, 50.0, 0.0)] {
        point(&mut rt, x, y);
        assert_eq!(hover(&rt, "item"), item, "at {x},{y}");
        assert_eq!(hover(&rt, "row"), 0.0, "at {x},{y}");
    }
    // Where the menu lies over what holds it, the holder is hovered as in CSS and the chip beside the menu's branch is not.
    point(&mut rt, 12.0, 35.0);
    assert_eq!((hover(&rt, "holder"), hover(&rt, "chip")), (1.0, 0.0));
    point(&mut rt, 50.0, 100.0);
    assert_eq!(hover(&rt, "shared"), 0.0, "nor does one that lights with others");
    assert!(rt.state.heard.is_empty(), "and none of them hears the pointer: {:?}", rt.state.heard);
    // Beside the menu the same row is reached.
    point(&mut rt, 150.0, 60.0);
    assert_eq!(hover(&rt, "row"), 1.0);
    assert_eq!(rt.state.heard, [("row", true)]);
}

#[test]
fn the_row_lights_once_the_menu_is_gone_and_goes_out_when_one_opens_over_it() {
    let mut rt = runtime(S::default());
    point(&mut rt, 50.0, 60.0);
    assert_eq!(hover(&rt, "row"), 1.0);
    rt.update(|s, _| s.open = true);
    for _ in 0..30 { rt.frame(1.0 / 60.0); }
    assert_eq!(hover(&rt, "row"), 0.0, "a menu opened over a still pointer");
    rt.update(|s, _| s.open = false);
    for _ in 0..30 { rt.frame(1.0 / 60.0); }
    assert_eq!(hover(&rt, "row"), 1.0, "and closed again");
    assert_eq!(rt.state.heard, [("row", true), ("row", false), ("row", true)]);
}

#[test]
fn an_inert_overlay_lets_the_pointer_through() {
    let mut rt = runtime(S { open: true, inert: true, ..S::default() });
    point(&mut rt, 50.0, 60.0);
    assert_eq!(hover(&rt, "item"), 0.0);
    assert_eq!(hover(&rt, "row"), 1.0);
}
