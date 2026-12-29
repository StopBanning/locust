//! What a frame looks for among all the elements (what scrolls, what answers the pointer, who asked to be told of a
//! place) is found once for each set of elements. A long conversation used to be walked for each of them on every
//! picture, though only a small face in it moved. Debug builds hold every kept list against a fresh walk.
use rune::{Color, Cx, El, Env, Runtime, ScrollSpec, Transition, col, el, text};

const RED: Color = Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 };
const GREY: Color = Color { r: 0.3, g: 0.3, b: 0.3, a: 1.0 };

#[derive(Default)]
struct S {
    face: f32,
    more: bool,
    pressable: bool,
    leaving: bool,
    seen: Vec<bool>,
}

fn view(s: &S, _: &mut Cx<S>) -> El {
    let rows: Vec<El> = (0..200 + usize::from(s.more)).map(|k| col().key(format!("row{k}")).w_full().h(20.0).child(text(format!("row {k}")))).collect();
    let mut button = el().key("button").size(40.0, 20.0).fill(GREY).on_press(|_: &mut S| {});
    if s.pressable { button = button.press(RED); }
    let mut page = col().size(300.0, 400.0)
        .child(el().key("face").size(10.0, 10.0).fill(RED).opacity(0.5 + s.face))
        .child(button)
        .child(col().key("scroll").size(300.0, 200.0).scroll(ScrollSpec { stick_bottom: false }).child(col().key("list").w_full().children(rows)));
    if !s.leaving {
        page = page.child(el().key("card").size(50.0, 50.0).fill(GREY).hover(RED).transition(Transition::opacity())
            .on_visible(|s: &mut S, on, _| s.seen.push(on)));
    }
    page
}

fn window() -> Runtime<S> {
    let mut rt = Runtime::new(S { pressable: true, ..S::default() }, view, (300.0, 400.0), Env::new(true, 2.0));
    for _ in 0..3 { rt.frame(1.0 / 60.0); }
    rt
}

#[test]
fn pictures_between_two_changes_find_what_they_look_for_once() {
    let mut rt = window();
    rt.pointer_move(20.0, 100.0);
    rt.update(|s, tx| { s.face = 0.5; tx.animated(); });
    rt.frame(1.0 / 60.0);
    let found = rt.lists_found();
    for _ in 0..30 { assert!(rt.frame(1.0 / 240.0), "the face still moves"); }
    assert_eq!(rt.lists_found(), found, "nothing but the face changed");
    rt.update(|s, _| s.more = true);
    rt.frame(1.0 / 60.0);
    assert!(rt.lists_found() > found, "a change of the elements asks again");
}

#[test]
fn a_press_colour_taken_away_under_the_finger_does_not_come_back_pressed() {
    let mut rt = window();
    let still: Vec<_> = rt.instances.clone();
    rt.pointer_down(20.0, 20.0);
    for _ in 0..30 { rt.frame(1.0 / 60.0); }
    assert_ne!(format!("{still:?}"), format!("{:?}", rt.instances), "the press shows");
    rt.update(|s, _| s.pressable = false);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(20.0, 20.0);
    rt.pointer_leave();
    for _ in 0..120 { rt.frame(1.0 / 60.0); }
    let held: Vec<f32> = rt.elements().iter().map(|e| e.press).filter(|p| *p != 0.0).collect();
    assert_eq!(held, [0.0; 0], "nothing is still pressed once the finger is gone");
    rt.update(|s, _| s.pressable = true);
    rt.frame(0.0);
    assert_eq!(format!("{still:?}"), format!("{:?}", rt.instances), "the button is at rest");
}

#[test]
fn an_element_on_its_way_out_is_told_nothing_and_goes() {
    let mut rt = window();
    rt.frame(0.0);
    assert_eq!(rt.state.seen, [true]);
    rt.update(|s, _| s.leaving = true);
    rt.frame(1.0 / 60.0);
    let card = |rt: &Runtime<S>| rt.elements().iter().find(|e| e.key.as_deref() == Some("card")).map(|e| e.exiting);
    assert_eq!(card(&rt), Some(true));
    for _ in 0..240 { rt.frame(1.0 / 60.0); }
    assert_eq!(card(&rt), None, "it left");
    assert_eq!(rt.state.seen, [true], "nobody hears from an element that is leaving");
    rt.update(|s, _| s.leaving = false);
    for _ in 0..3 { rt.frame(1.0 / 60.0); }
    assert_eq!(rt.state.seen, [true, true], "and the next one is told again");
}
