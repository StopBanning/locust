//! The side panels beside a long reply. Electron gives none of them a transition (`.lc-inspector`, shell.css:9320):
//! the reply re-wraps in the frame the panel takes its room, and never leaves the screen. Rust slid every line from its
//! old place while the scroll place jumped, so the reply was empty until the lines came home (seen 23 Dec).
use super::*;

const LAST: &str = "Tax is added after the discount.";

fn long_reply() -> String {
    (0..60).map(|n| format!("Paragraph {n}: {}", "the order of the two sums decides the total, and the receipt names both. ".repeat(6)))
        .collect::<Vec<_>>().join("\n\n")
}

/// How far above the bottom of the reply's box its newest line stands.
fn foot(rt: &rune::Runtime<State>) -> f32 {
    let all = rt.elements();
    let view = all.iter().find(|e| !e.exiting && e.key.as_deref() == Some("messages")).expect("the reply's box").rect;
    let last = words(rt, LAST).rect;
    view[1] + view[3] - last[1] - last[3]
}

/// The reply is where layout put it, its newest line `rest` above the foot of the reply's own box.
fn reply_is_home(rt: &rune::Runtime<State>, rest: f32, when: &str) {
    let all = rt.elements();
    let view = all.iter().find(|e| !e.exiting && e.key.as_deref() == Some("messages")).expect("the reply's box");
    let last = words(rt, LAST);
    // Its target's height on the page is counted from the top of the whole conversation, not of the box.
    near(foot(rt), rest, &format!("{when}: the newest line stands at the foot"));
    for side in 0..4 {
        if side != 1 { near(last.rect[side], last.target[side], &format!("{when}: the newest line is in its place")); }
        near(view.rect[side], view.target[side], &format!("{when}: the reply's box is in its place"));
    }
    assert!(last.rect[1] >= view.rect[1] && last.rect[1] + last.rect[3] <= view.rect[1] + view.rect[3] + 1.0,
        "{when}: the newest line left the screen: {:?} in {:?}", last.rect, view.rect);
}

#[test]
fn a_panel_opening_or_closing_beside_a_long_reply_never_empties_it() {
    let mut rt = window(&long_reply());
    for _ in 0..60 { rt.frame(0.016); }
    let rest = foot(&rt);
    reply_is_home(&rt, rest, "at rest");
    let wide = words(&rt, LAST).rect;
    for open in [true, false, true] {
        rt.update(|s, _| s.inspector_open = open);
        for frame in 0..40 {
            rt.frame(if frame == 0 { 0.0 } else { 0.016 });
            reply_is_home(&rt, rest, &format!("open={open}, frame {frame}"));
        }
        assert_eq!(rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("inspector-panel")), open);
        assert_eq!((words(&rt, LAST).rect[0] - wide[0]).abs() < 1.0, !open, "the reply gave the panel its room, and took it back");
    }
}

#[test]
fn only_a_change_of_width_rewraps_the_reply_at_once() {
    let mut s = State::default();
    assert!(!thread_view::reply_rewraps(&s, Some(700.0)), "never drawn yet: its page brings it in");
    s.prompt_rail.viewport_rect = [280.0, 60.0, 700.0, 500.0];
    assert!(!thread_view::reply_rewraps(&s, Some(700.0)));
    assert!(!thread_view::reply_rewraps(&s, None), "another page is shown");
    assert!(thread_view::reply_rewraps(&s, Some(560.0)));
}
