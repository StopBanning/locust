use super::*;

fn part(rt: &rune::Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}")).rect
}

fn covered(rt: &rune::Runtime<State>, word: &str) -> bool {
    rt.elements().into_iter().any(|e| !e.exiting && e.text.as_deref() == Some(word) && e.visible[3] > 0.0)
}

/// shell.css:721–735 and :764–809; PromptRail.tsx:89–117. At the top of a
/// long workroom, the track starts inside the thread padding and appears
/// outside the words, inside the scrollbar, with marks centred on the asks.
#[test]
fn the_busy_thread_rail_sits_inside_the_scrollbar_and_follows_the_asks() {
    let mut s = State::default();
    crate::scenes::thread_busy_164_scene::dark(&mut s);
    let mut rt = Box::new(rune::Runtime::with_text(
        s, crate::view, (1219.0, 800.0), rune::Env::new(true, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES),
    ));
    for _ in 0..6 { rt.frame(0.016); }
    rt.update(|_, tx| tx.scroll_to_instant("messages", 0.0, 0.0));
    for _ in 0..6 { rt.frame(0.016); }

    let view = part(&rt, "messages");
    let track = part(&rt, "prompt-rail-track");
    let l = crate::look::controls::Look::new(true);
    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    let properties = css.split_once(".lc-promptrail__track {").unwrap().1.split_once('}').unwrap().0;
    let right = properties.split_once("right: ").unwrap().1.split_once("px;").unwrap().0.parse::<f32>().unwrap();
    let width = properties.split_once("width: ").unwrap().1.split_once("px;").unwrap().0.parse::<f32>().unwrap();
    let gap = l.t.px("space-7");
    let near = |a: f32, b: f32| (a - b).abs() < 0.6;
    assert!(near(track[2], width), "{track:?}");
    assert!(near(view[0] + view[2] - track[0] - track[2], l.t.px("space-6") + right), "{view:?} {track:?}");
    assert!(near(track[1] - view[1], 2.0 * gap), "start below both the thread and the track's padding: {view:?}, {track:?}");
    assert!(near(track[3], view[3] - 2.0 * gap), "track uses the view's height: {track:?}");
    let ask = part(&rt, "mission_j164_1/ledger-item-0-person-bubble");
    let mark = part(&rt, "prompt-rail-mark-0");
    let top = (ask[1] - view[1]).round();
    let proportion = (top / rt.state.prompt_rail.column_rect[3] * 10_000.0).round() / 10_000.0;
    assert!(near(mark[1] + mark[3] / 2.0, track[1] + proportion * track[3]), "the first mark is centred: {mark:?}");
    assert!(covered(&rt, "Read the release checklist."));

    rt.update(|_, tx| tx.scroll_to_bottom_instant("messages"));
    for _ in 0..6 { rt.frame(0.016); }
    let sticky = part(&rt, "prompt-rail-track");
    assert!(near(sticky[1], track[1]), "the rail stays fixed at its original inset during scroll");
    assert!(near(sticky[3], track[3]));
}

/// PromptRail.tsx:25-40 `paintHit`; shell.css:7082-7083. The message jumped to has its words marked and its left edge
/// lit, 3 wide and keeping to its corners, for 2.4 s; nothing about it moves.
#[test]
fn the_message_jumped_to_is_marked_for_a_moment_and_does_not_move() {
    let mut s = State::default();
    crate::scenes::thread_busy_164_scene::dark(&mut s);
    let mut rt = Box::new(rune::Runtime::with_text(
        s, crate::view, (1219.0, 800.0), rune::Env::new(true, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES),
    ));
    for _ in 0..6 { rt.frame(0.016); }
    rt.update(|_, tx| tx.scroll_to_instant("messages", 0.0, 0.0));
    for _ in 0..6 { rt.frame(0.016); }
    let bubble = "mission_j164_1/ledger-item-0-person-bubble";
    let l = crate::look::controls::Look::new(true);
    let drawn = |rt: &rune::Runtime<State>, kind: f32, role: &str| -> Vec<[f32; 4]> {
        let fill = l.c(role).premul(1.0);
        rt.instances.iter().filter(|i| i.params[1] == kind && i.fill.iter().zip(fill).all(|(a, b)| (a - b).abs() < 0.006)).map(|i| i.rect).collect()
    };
    let before = part(&rt, bubble);
    assert!(drawn(&rt, rune::render::KIND_RECT, "find-now").is_empty());
    rt.update(|s, tx| crate::prompt_rail::jump(s, 0, "mission_j164_1/ledger-item-0", tx));
    for _ in 0..30 { rt.frame(0.016); }
    let after = part(&rt, bubble);
    assert_eq!([before[0], before[2], before[3]], [after[0], after[2], after[3]], "marked, it is as wide and as tall");
    let yellow = drawn(&rt, rune::render::KIND_RECT, "find-now");
    let edge = yellow.iter().find(|r| (r[0] - after[0]).abs() < 0.6 && (r[3] - after[3]).abs() < 0.6)
        .unwrap_or_else(|| panic!("the lit edge under the bubble {after:?}: {yellow:?}"));
    let over = drawn(&rt, rune::render::KIND_RECT, "bg-bubble-user").into_iter()
        .find(|r| (r[1] - after[1]).abs() < 0.6 && (r[3] - after[3]).abs() < 0.6).expect("the bubble's own ground over it");
    assert!((over[0] - edge[0] - 3.0).abs() < 0.6, "3 of it shows: {edge:?} {over:?}");
    let words: Vec<_> = yellow.iter().filter(|r| r[0] >= after[0] + 15.0 && r[3] < after[3] - 20.0).collect();
    assert!(!words.is_empty(), "its words are marked: {yellow:?}");
    assert!(!drawn(&rt, rune::render::KIND_GLYPH, "find-now-text").is_empty(), "in letters that read on it");
    rt.update(|s, _| s.prompt_rail.tick(std::time::Instant::now() + std::time::Duration::from_millis(2401)));
    for _ in 0..30 { rt.frame(0.016); }
    assert!(drawn(&rt, rune::render::KIND_RECT, "find-now").is_empty(), "and then no more");
}
