//! The whole view shown larger or smaller while the mouse lies still: it stays at the same place in the window, so what is
//! under it afterwards is what lights up.
use rune::*;

fn view(_: &(), _: &mut Cx<()>) -> El {
    row().children(["one", "two"].map(|key| el().key(key).w(100.0).h(100.0).hover(Color::WHITE).on_press(|_: &mut ()| {})))
}

fn lit(rt: &Runtime<()>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| e.hover > 0.5).filter_map(|e| e.key).filter(|k| k == "one" || k == "two").collect()
}

#[test]
fn a_still_mouse_stays_where_it_is_in_the_window() {
    let mut rt = Runtime::new((), view, (400.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.pointer_move(150.0, 50.0);
    rt.frame(0.1);
    assert_eq!(lit(&rt), ["two"]);
    rt.set_view_zoom(2.0);
    rt.frame(0.1);
    rt.frame(0.1);
    assert_eq!(rt.pointer(), Some((75.0, 25.0)));
    assert_eq!(lit(&rt), ["one"], "twice as large, the first one reaches under it");
    rt.set_view_zoom(1.0);
    rt.frame(0.1);
    rt.frame(0.1);
    assert_eq!((rt.pointer(), lit(&rt)), (Some((150.0, 50.0)), vec!["two".to_owned()]));
}
