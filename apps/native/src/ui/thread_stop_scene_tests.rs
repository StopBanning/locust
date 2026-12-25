//! The composer while this window's own turn runs (`thread-stop`, beside electron-refs.mjs's live `quiet` turn): the
//! send seat is Electron's stop, `.lc-composer__controls .lc-send.is-stop` holding `.lc-stopsquare` (Composer.tsx
//! `running && !canQueue`). Electron has no test of the composer's running state in a thread; this measures what its
//! rules decide, read from shell.css, in the scene Colin's 22:33 note 6 is judged by.

use super::*;

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

/// A declaration's pixels in the last rule for exactly `selector`.
fn px(selector: &str, name: &str) -> f32 {
    let start = CSS.rfind(&format!("\n{selector} {{")).unwrap_or_else(|| panic!("no rule {selector}"));
    let rule = CSS[start..].split('}').next().unwrap();
    rule.lines().map(str::trim).find_map(|l| l.strip_prefix(&format!("{name}:")))
        .unwrap_or_else(|| panic!("no {name} in {selector}")).trim().trim_end_matches(';').trim_end_matches("px")
        .parse().unwrap()
}

/// A scene's state, built in a frame of its own: a debug build keeps every whole `State` a function names on its stack.
#[inline(never)]
fn built(build: fn(&mut State)) -> Box<State> {
    let mut s = Box::new(State::default());
    build(&mut s);
    s
}

#[inline(never)]
fn window(build: fn(&mut State)) -> Box<rune::Runtime<State>> {
    Box::new(rune::Runtime::new(*built(build), |s, cx| crate::view(s, cx), (1215.0, 800.0), rune::Env::new(true, 1.0)))
}

fn drawn(build: fn(&mut State)) -> (Box<State>, Vec<rune::ElementInfo>) {
    let mut rt = window(build);
    rt.frame(0.0);
    rt.frame(0.016);
    (built(build), rt.elements().into_iter().filter(|e| !e.exiting).collect())
}

fn keyed<'a>(all: &'a [rune::ElementInfo], key: &str) -> Option<&'a rune::ElementInfo> {
    all.iter().find(|e| e.key.as_deref() == Some(key))
}

fn inside(outer: &rune::ElementInfo, inner: &rune::ElementInfo) -> bool {
    let [x, y, w, h] = outer.rect;
    let [a, b, c, d] = inner.rect;
    a >= x && b >= y && a + c <= x + w && b + d <= y + h
}

#[test]
fn a_turn_this_window_runs_offers_electrons_stop_in_the_send_seat() {
    let (s, all) = drawn(crate::scenes::thread_stop_scene);
    assert!(crate::can_stop(&s), "the scene gives can_stop what it needs: no demo, a flight, its own turn at the tip");
    let send = keyed(&all, "send").expect("the send seat");
    assert_eq!(send.label.as_deref(), Some("Stop the running reply"), "Composer.tsx's aria-label on .is-stop");
    assert_eq!([send.rect[2], send.rect[3]], [crate::look::controls::SEND_SIZE; 2], "the stop takes the send's seat and size");
    assert_eq!(send.radius, 999.0, "a disc");
    let square = keyed(&all, "stop-square").expect("the stop square, not the arrow");
    assert!(inside(send, square), "the square sits in the disc: {:?} in {:?}", square.rect, send.rect);
    let rule = ".lc-composer__controls .lc-stopsquare";
    assert_eq!([square.rect[2], square.rect[3]], [px(rule, "width"), px(rule, "height")]);
    assert_eq!(square.radius, px(rule, "border-radius"));
    assert!(keyed(&all, "send-arrow").is_none(), "no arrow while the turn runs and nothing is typed");
}

#[test]
fn the_same_quiet_turn_in_a_demo_offers_no_stop() {
    let (s, all) = drawn(crate::scenes::thread_quiet_scene);
    assert!(!crate::can_stop(&s), "a demo never stops a turn");
    assert!(keyed(&all, "stop-square").is_none(), "so the seat holds no stop square");
}

#[test]
fn two_renders_of_thread_stop_say_the_same_duration() {
    struct AmbientTime(Option<i64>);
    impl Drop for AmbientTime {
        fn drop(&mut self) {
            crate::messages::TEST_NOW_MS.set(self.0);
        }
    }

    // The Electron harness freezes Date. Its quiet fixture began ten minutes before that fixed
    // clock, and last spoke seven minutes before it. These two unrelated ambient times cannot
    // change either label. The clock hook is thread-local and restored even if an assertion fails.
    let _restore = AmbientTime(crate::messages::TEST_NOW_MS.get());
    for now in [1_796_000_000_000, 1_796_000_004_000] {
        crate::messages::TEST_NOW_MS.set(Some(now));
        let (_, all) = drawn(crate::scenes::thread_stop_scene);
        assert_eq!(keyed(&all, "live-step-time").and_then(|e| e.text.as_deref()), Some("10m 0s"));
        assert_eq!(keyed(&all, "live-step-time-dot").map(|e| (e.role, e.text.as_deref())), Some(("presentation", None)));
        assert_eq!(keyed(&all, "live-step-quiet-note").and_then(|e| e.text.as_deref()), Some("no word for 7 min"));
        assert_eq!(keyed(&all, "live-step-quiet-dot").map(|e| (e.role, e.text.as_deref())), Some(("presentation", None)));
    }
}
