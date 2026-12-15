use super::*;
use super::composer_box_layout_tests::{css, element, near, settle, state, value, window};

fn spreads(selector: &str) -> Vec<(f32, &str)> {
    value(css(selector), "box-shadow").split(',').map(|part| {
        let mut words = part.split_whitespace();
        assert_eq!(words.next(), Some("0"));
        assert_eq!(words.next(), Some("0"));
        assert_eq!(words.next(), Some("0"));
        let width = words.next().unwrap().trim_end_matches("px").parse().unwrap();
        let token = words.next().unwrap().strip_prefix("var(--lc-").unwrap().trim_end_matches(')');
        (width, token)
    }).collect()
}

fn outlines(rt: &rune::Runtime<State>) -> Vec<(f32, [f32; 4])> {
    let [lx, ly, lw, lh] = element(rt,"composer-box").rect;
    // The compositor snaps the physical edges; the layout tree is still fractional.
    let (x,y) = (lx.round(), ly.round());
    let (w,h) = ((lx+lw).round()-x, (ly+lh).round()-y);
    rt.instances.iter().filter(|i| {
        let width = i.params[0];
        width > 0. && i.params[1] == rune::render::KIND_RECT && i.fill == [0.;4] &&
            (i.rect[0] - (x-width)).abs() < 0.25 && (i.rect[1] - (y-width)).abs() < 0.25 &&
            (i.rect[2] - (w+2.*width)).abs() < 0.25 && (i.rect[3] - (h+2.*width)).abs() < 0.25
    }).map(|i| (i.params[0], i.border)).collect()
}

// CSS-only: the element paint and priority of the actual composer box.
#[test]
fn hovering_outlines_the_box_without_taking_up_space() {
    let mut rt = window(state(""));
    let before = element(&rt,"composer-box").rect;
    assert!(outlines(&rt).is_empty());
    let (x,y) = rt.find("composer").unwrap();
    rt.pointer_move(x,y);
    settle(&mut rt);
    let expected: Vec<_> = spreads(".lc-composer__box:hover").into_iter()
        .map(|(w,token)| (w, crate::look::tokens(true).color(token).premul(1.))).collect();
    let rect = element(&rt,"composer-box").rect;
    assert_eq!(outlines(&rt), expected, "box {:?}; nearby art: {:?}", rect,
        rt.instances.iter().filter(|i| (i.rect[0] - rect[0]).abs() < 5.0 && (i.rect[1] - rect[1]).abs() < 5.0)
            .map(|i| (i.rect, i.fill, i.border, i.params)).collect::<Vec<_>>());
    assert_eq!(rect, before, "the hover outline moved or resized the box");
}

#[test]
fn the_focused_box_draws_two_separate_rings_even_under_the_pointer() {
    let mut rt = window(state(""));
    let (x,y) = rt.find("composer").unwrap();
    rt.pointer_move(x,y);
    rt.pointer_down(x,y);
    rt.pointer_up(x,y);
    settle(&mut rt);
    assert!(element(&rt,"composer").focused);
    let expected: Vec<_> = spreads(".lc-composer__box:focus-within").into_iter().rev()
        .map(|(w,token)| (w, crate::look::tokens(true).color(token).premul(1.))).collect();
    let rect = element(&rt,"composer-box").rect;
    assert_eq!(outlines(&rt), expected, "box {:?}; nearby art: {:?}", rect,
        rt.instances.iter().filter(|i| (i.rect[0] - rect[0]).abs() < 5.0 && (i.rect[1] - rect[1]).abs() < 5.0)
            .map(|i| (i.rect, i.fill, i.border, i.params)).collect::<Vec<_>>());
}

// Composer.tsx mounts the footer immediately after the box. A real error remains readable.
#[test]
fn idle_status_is_absent_but_an_error_still_gets_space() {
    let rt = window(state(""));
    let y = element(&rt,"messages").rect;
    assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("composer-status")));
    let mut error = state("");
    error.status_tone = StatusTone::Red;
    error.status = "Claude Code could not start".into();
    let rt = window(error);
    let status = element(&rt,"composer-status").rect;
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Claude Code could not start")));
    let err = element(&rt,"messages").rect;
    near(y[3] - err[3], status[3], "only a nonempty status reserves the space");
}

// Composer.tsx:1822–1829 and shell.css:8624–8651 at c29efbfd1: the notice is
// inside the same bounded composer inner as the text box.
#[test]
fn a_long_codex_refusal_stays_inside_the_composer_at_the_minimum_width() {
    let mut s = state("");
    s.status_tone = StatusTone::Red;
    let error = format!(
        "Codex CLI is not signed in. Sign in again, then send your message. {}",
        "The account could not be loaded on this computer. ".repeat(4)
    ) + &"account".repeat(20);
    s.status = error.clone();
    let width = locust_core::window_bounds::MIN_WINDOW_WIDTH as f32;
    let mut rt = rune::Runtime::new(s, crate::view, (width, 800.0), rune::Env::new(true, 1.0));
    settle(&mut rt);
    let box_ = element(&rt, "composer-box").rect;
    let notice = element(&rt, "composer-status");
    let words = rt.elements().into_iter()
        .find(|e| !e.exiting && e.text.as_deref() == Some(error.as_str()))
        .expect("the complete refusal is present");
    let edge = |r: [f32; 4]| r[0] + r[2];
    assert!((notice.rect[0] - box_[0]).abs() <= 0.5 && (edge(notice.rect) - edge(box_)).abs() <= 0.5,
            "the notice must fit both composer edges: notice {:?}, box {box_:?}", notice.rect);
    assert!(words.rect[0] >= notice.rect[0] - 0.5 && edge(words.rect) <= edge(notice.rect) + 0.5,
            "the whole refusal must fit inside its notice");
    assert!(words.rect[3] > 30.0, "the refusal must wrap rather than clip");
    assert!(edge(words.rect) <= width + 0.5, "no refusal text can leave the window");
    assert_eq!(notice.role, "status", "the mounted refusal is a status announcement");
}
