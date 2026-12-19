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
