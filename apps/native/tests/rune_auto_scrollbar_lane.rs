//! CSS overflow-y:auto's non-overlay lane, through Locust's native Rune layout harness.
use rune::{Cx, El, Env, Runtime, ScrollSpec, col, el};

fn view(height: &f32, _: &mut Cx<f32>) -> El {
    col().key("scroll").w_full().h_full().pr(16.0)
        .scroll(ScrollSpec { stick_bottom: false }).auto_scrollbar_lane(10.0)
        .child(el().key("content").w_full().h(*height))
}

#[test]
fn the_scrollbar_lane_reflows_children_only_while_their_height_overflows() {
    let mut window = Runtime::new(150.0, view, (220.0, 180.0), Env::new(true, 1.0));
    fn widths(window: &Runtime<f32>, targets: bool) -> [f32; 2] {
        let all = window.elements();
        ["scroll", "content"].map(|key| {
            let e = all.iter().find(|e| e.key.as_deref() == Some(key)).unwrap();
            if targets { e.target[2] } else { e.rect[2] }
        })
    }
    window.frame(0.0);
    assert_eq!(widths(&window, false), [220.0, 204.0]);
    window.set_viewport((220.0, 130.0), 1.0);
    window.frame(0.016);
    assert_eq!(widths(&window, false), [220.0, 194.0], "narrower content in that same frame");
    window.set_viewport((220.0, 150.0), 1.0);
    window.frame(0.016);
    assert_eq!(widths(&window, false), [220.0, 204.0], "exact fit returns the lane");
    // A normal content edit keeps Rune's layout animation. Its very first target must
    // already include the right lane, without another state update or a drawn-width probe.
    window.update(|height, _| *height = 210.0);
    window.frame(0.016);
    assert_eq!(widths(&window, true), [220.0, 194.0], "more content needs a lane again");
    for _ in 0..120 { window.frame(0.016); }
    assert_eq!(widths(&window, false), [220.0, 194.0], "the painted width settles at that target");
    window.update(|height, _| *height = 100.0);
    window.frame(0.016);
    assert_eq!(widths(&window, true), [220.0, 204.0], "less content releases the lane");
    for _ in 0..120 { window.frame(0.016); }
    assert_eq!(widths(&window, false), [220.0, 204.0], "the painted width gives the lane back");
}
