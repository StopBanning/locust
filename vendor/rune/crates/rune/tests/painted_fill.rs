//! `Runtime::painted_fill`: the fill an element paints this frame, its hover and press overlays
//! included, which `ElementInfo::fill` leaves out.
use rune::{Color, Cx, El, Env, Runtime, col, el};

const BASE: Color = Color { r: 0.2, g: 0.2, b: 0.2, a: 1.0 };
const PRESS: Color = Color { r: 0.8, g: 1.0, b: 0.2, a: 1.0 };
const HOVER: Color = Color { r: 0.4, g: 0.4, b: 0.4, a: 1.0 };

fn view(_: &(), _: &mut Cx<()>) -> El {
    col().w_full().h_full().child(el().key("button").size(40.0, 40.0).fill(BASE).hover(HOVER).press(PRESS).on_press(|_: &mut ()| {}))
}

fn settle(rt: &mut Runtime<()>) {
    for _ in 0..20 {
        rt.frame(0.05);
    }
}

fn near(a: Color, b: Color) -> bool {
    (a.r - b.r).abs() < 2e-3 && (a.g - b.g).abs() < 2e-3 && (a.b - b.b).abs() < 2e-3 && (a.a - b.a).abs() < 2e-3
}

#[test]
fn a_held_press_paints_its_press_colour_and_letting_go_paints_the_fill_again() {
    let mut rt = Runtime::new((), view, (200.0, 200.0), Env::new(true, 1.0));
    settle(&mut rt);
    let painted = |rt: &Runtime<()>| rt.painted_fill("button").expect("drawn");
    assert!(near(painted(&rt), BASE), "at rest, its own fill");
    rt.pointer_move(20.0, 20.0);
    settle(&mut rt);
    assert!(near(painted(&rt), HOVER), "under the pointer, the hover colour: {:?}", painted(&rt));
    rt.pointer_down(20.0, 20.0);
    settle(&mut rt);
    assert!(near(painted(&rt), PRESS), "held, the opaque press colour over it: {:?}", painted(&rt));
    let info = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("button")).expect("drawn");
    assert!(near(info.fill, BASE), "which ElementInfo::fill does not show");
    rt.pointer_up(20.0, 20.0);
    rt.pointer_move(150.0, 150.0);
    settle(&mut rt);
    assert!(near(painted(&rt), BASE), "let go and left, its own fill again: {:?}", painted(&rt));
    assert!(rt.painted_fill("nothing").is_none());
}
