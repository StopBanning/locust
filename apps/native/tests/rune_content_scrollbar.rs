//! The inset overlay through Rune's actual wheel, layout, events and render-frame clock.
use rune::{Color, Cx, El, Env, Runtime, ScrollBars, ScrollSpec, col, el};
use rune_kit::{ScrollBar, ScrollBarStyle};

fn view(_: &(), _: &mut Cx<()>) -> El {
    col().key("long").size(200.0, 100.0).scroll(ScrollSpec { stick_bottom: false })
        .child(el().key("contents").size(200.0, 800.0))
        .scroll_bar_styled(ScrollBarStyle::scroll_overlay(Color::WHITE, Color::BLACK, 10.0, 3.0))
}

fn info(rt: &Runtime<()>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap()
}

fn overlay() -> Runtime<()> {
    let mut rt = Runtime::new((), view, (200.0, 100.0), Env::new(true, 1.0));
    // The two Locust reading panes use their overlay even when the OS prefers a persistent bar.
    rt.set_system_scroll_bars(ScrollBars::Always);
    rt.frame(0.0);
    rt
}

fn frames(rt: &mut Runtime<()>, count: usize) {
    for _ in 0..count { rt.frame(1.0 / 60.0); }
}

#[test]
// case: shell.css:18191–18210: a transparent 10px track, with a 4px painted thumb that does not reflow the rows.
fn content_scroll_overlay_keeps_the_clear_border_on_all_edges() {
    let mut rt = overlay();
    let start = info(&rt, "contents").rect;
    assert!(info(&rt, "scroll-bar").opacity < 0.01, "at rest");
    rt.wheel(100.0, 50.0, -60.0);
    frames(&mut rt, 20);
    let thumb = info(&rt, "thumb");
    let track = info(&rt, "scroll-bar");
    assert_eq!(track.fill, Color::TRANSPARENT);
    assert_eq!(track.rect[2], 10.0);
    assert_eq!(thumb.rect[2], 4.0);
    assert_eq!(track.rect[0] + track.rect[2] - thumb.rect[0] - thumb.rect[2], 3.0);
    assert_eq!(info(&rt, "contents").rect[2], start[2], "paint has not resized the rows");
    assert!(track.opacity > 0.8);
    rt.wheel(100.0, 50.0, 10_000.0);
    frames(&mut rt, 20);
    assert_eq!(info(&rt, "thumb").rect[1] - info(&rt, "scroll-bar").rect[1], 3.0);
}

#[test]
// case: M7 motion review: an overlay thumb appears on a scroll, stays up briefly and stops asking for frames.
fn content_scroll_overlay_fades_after_its_hold_and_goes_quiet() {
    let mut rt = overlay();
    rt.pointer_move(195.0, 10.0);
    frames(&mut rt, 12);
    assert!(info(&rt, "scroll-bar").opacity < 0.01, "a pointer on a hidden thumb is not scroll");
    rt.pointer_move(100.0, 50.0);
    rt.wheel(100.0, 50.0, -60.0);
    frames(&mut rt, 38);
    assert!(info(&rt, "scroll-bar").opacity > 0.8, "still inside the hold");
    frames(&mut rt, 18);
    let fading = info(&rt, "scroll-bar").opacity;
    assert!(fading > 0.0 && fading < 0.8, "the next frames fade, not jump: {fading}");
    frames(&mut rt, 55);
    assert!(info(&rt, "scroll-bar").opacity < 0.01);
    assert!(!rt.frame(1.0 / 60.0), "the settled bar needs no new frame");
}

fn soft_view(_: &(), _: &mut Cx<()>) -> El {
    col().size(200.0, 100.0).scroll(ScrollSpec { stick_bottom: false }).wheel_soft_stop()
        .child(el().key("contents").size(200.0, 800.0))
}

#[test]
// case: M7 motion review: soft vertical ends instead of a dead stop, with no frame left after settling.
fn content_soft_stop_glides_onto_an_edge_then_stops_and_respects_reduced_motion() {
    for reduced in [false, true] {
        let mut rt = Runtime::new((), soft_view, (200.0, 100.0), Env::new(true, 1.0));
        rt.set_system_reduced_motion(reduced);
        rt.frame(0.0);
        let top = info(&rt, "contents").rect[1];
        let offset = |rt: &Runtime<()>| top - info(rt, "contents").rect[1];
        rt.wheel(100.0, 50.0, -60.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(offset(&rt), 60.0, "in-range wheel movement remains immediate");
        rt.wheel(100.0, 50.0, 80.0);
        rt.frame(1.0 / 60.0);
        let first = offset(&rt);
        if reduced {
            assert_eq!(first, 0.0, "a reduced-motion scroll lands immediately");
        } else {
            assert!((0.0..60.0).contains(&first) && first > 0.0, "first frame approaches the edge without cutting to it: {first}");
            rt.frame(1.0 / 60.0);
            assert!(offset(&rt) < first, "the next frame moves closer");
        }
        frames(&mut rt, 75);
        assert_eq!(offset(&rt), 0.0);
        assert!(!rt.frame(1.0 / 60.0), "landing does not keep asking for frames");
        rt.wheel(100.0, 50.0, -740.0);
        rt.frame(1.0 / 60.0);
        if reduced {
            assert_eq!(offset(&rt), 700.0);
        } else {
            assert!(offset(&rt) > 0.0 && offset(&rt) < 700.0, "the other edge is also soft");
        }
        frames(&mut rt, 75);
        assert_eq!(offset(&rt), 700.0, "the exact bottom, no exposed blank space");
        assert!(!rt.frame(1.0 / 60.0));
    }
}
