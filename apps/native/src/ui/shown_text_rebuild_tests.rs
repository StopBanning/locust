//! O161 (optimisation sweep, 14 Dec): rebuilding an open thread whose replies have not changed strips no reply again.
//! With the longest conversation open, the strips were 8.7% of every rebuild (3-4 per reply per build).

use super::*;
use rune::{Env, Runtime};

// case (O161): a thread rebuilt with the same replies works none of their shown text out again
#[test]
fn rebuilding_an_unchanged_thread_strips_no_reply_again() {
    let mut s = State::default();
    // Three finished replies with steps between them, drawn in the thread (the rich scene has steps but no reply).
    crate::scenes::thread_pictures_scene(&mut s);
    s.demo = false;
    // The scene's setup may already have asked for its replies' shown text; forget it, so the first build works it out.
    locust_core::protocol_tags::forget_shown_texts();
    let first = locust_core::protocol_tags::shown_texts_made();
    let mut rt = Runtime::new(s, crate::view, (1215.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    let built = locust_core::protocol_tags::shown_texts_made();
    assert!(built > first, "the scene draws replies, so its first build works their shown text out");
    for _ in 0..3 {
        rt.invalidate();
        rt.frame(0.016);
    }
    assert_eq!(locust_core::protocol_tags::shown_texts_made(), built, "three rebuilds of the same replies strip none again");
}
