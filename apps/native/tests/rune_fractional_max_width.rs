//! Exercise Rune's CSS-style cap in Locust's runnable Linux test harness.
use rune::{Cx, El, Env, Runtime, col, row};

#[test]
fn a_fractional_width_caps_a_long_child_without_stretching_a_short_one() {
    fn view(_: &(), _: &mut Cx<()>) -> El {
        col().w_full().px(10.0)
            .child(row().w_full().child(row().w(500.0).max_w_frac(0.6).key("long")))
            .child(row().w_full().child(row().w(20.0).max_w_frac(0.6).key("short")))
    }
    for (width, cap) in [(220.0, 120.0), (320.0, 180.0)] {
        let mut window = Runtime::new((), view, (width, 150.0), Env::new(true, 1.0));
        window.frame(0.0);
        let elements = window.elements();
        let size = |key| elements.iter().find(|e| e.key.as_deref() == Some(key)).unwrap().rect[2];
        assert!((size("long") - cap).abs() < 0.01);
        assert_eq!(size("short"), 20.0);
    }
}
