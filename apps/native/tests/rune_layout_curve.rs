use rune::{Curve, Easing, El, Env, Runtime, col, el};

fn view(state: &u8, _: &mut rune::Cx<u8>) -> El {
    let width = if *state == 0 { 50.0 } else { 150.0 };
    let motion = if *state < 2 { Curve::linear(0.32) } else { Curve::Instant };
    col().child(el().key("box").w(width).h(20.0).layout_motion(motion))
        .child(el().key("css").w(width).h(20.0).layout_motion(Curve::tween(0.32, Easing::cubic(0.22, 1.0, 0.36, 1.0))))
}

#[test]
fn a_leaf_box_can_use_a_css_curve_without_changing_layouts_default() {
    let mut rt = Runtime::new(0, view, (400.0, 300.0), Env::new(true, 1.0));
    let width = |rt: &Runtime<u8>, key| rt.presented(key).unwrap().0[2];
    rt.frame(0.0);
    assert_eq!(width(&rt, "box"), 50.0);
    rt.state = 1;
    rt.invalidate();
    rt.frame(0.0);
    rt.frame(0.16);
    assert!((width(&rt,"box") - 100.0).abs() < 0.1);
    assert!(width(&rt, "css") > 135.0 && width(&rt, "css") < 150.0);
    rt.frame(0.16);
    assert_eq!(width(&rt,"box"), 150.0);
}
