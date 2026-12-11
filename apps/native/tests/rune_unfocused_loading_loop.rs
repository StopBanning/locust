use rune::{Color, Env, LoopSpec, Runtime, el};

#[test]
fn only_a_visible_unfocused_loop_with_opt_in_requests_animation_frames() {
    let spec = LoopSpec::opacity(1.0, 0.0, 0.4, 1.0).max_fps(24.0);
    for opt_in in [false, true] {
        let spec = if opt_in { spec.while_unfocused() } else { spec };
        let mut rt = Runtime::new(spec, |spec, _| {
            el().w_full().h_full().fill(Color::WHITE).looping(*spec).key("fixture")
        }, (100.0, 100.0), Env::new(true, 1.0));
        rt.window_focus(false);
        rt.frame(0.0);
        assert_eq!(rt.wake_deadline().is_some(), opt_in, "only the opt-in loop has a visible non-key wake");
        rt.set_live_visible(false);
        rt.frame(0.02);
        assert_eq!(rt.wake_deadline(), None, "hidden windows never ask for another loading frame");
    }
}
