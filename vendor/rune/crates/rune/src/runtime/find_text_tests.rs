//! `El::find_text`: what is found, how it is marked, what the app hears and where `Tx::reveal_found` scrolls.
use super::*;
use crate::{Color, Cx, El, Env, TextStyle, col, row, text};

const HIT: Color = Color { r: 1.0, g: 0.0, b: 0.0, a: 0.5 };
const NOW: Color = Color { r: 0.0, g: 1.0, b: 0.0, a: 1.0 };
const INK: Color = Color { r: 0.0, g: 0.0, b: 1.0, a: 1.0 };

/// Every place `query` is in the texts run together.
fn plain(texts: &[&str], query: &str) -> Vec<FindSpan> {
    if query.is_empty() { return Vec::new(); }
    let place = |at: usize, end: bool| {
        let mut left = at;
        for (i, t) in texts.iter().enumerate() {
            if left < t.len() || (end && left == t.len()) { return (i, left); }
            left -= t.len();
        }
        unreachable!()
    };
    texts.concat().match_indices(query).map(|(at, m)| FindSpan { from: place(at, false), to: place(at + m.len(), true) }).collect()
}

struct S {
    lines: Vec<String>,
    query: String,
    open: bool,
    current: usize,
    cached: bool,
    heard: Vec<Found>,
}

fn view(s: &S, _: &mut Cx<S>) -> El {
    let mut column = col().w_full().children(s.lines.iter().enumerate().map(|(i, l)| {
        text(l.clone()).key(format!("line-{i}")).font(TextStyle::new(20.0, 400.0)).no_wrap()
    }));
    if s.cached { column = column.cache(); }
    let mut scroll = col().key("scroll").w_full().h(300.0).scroll(ScrollSpec { stick_bottom: false }).child(column);
    if s.open {
        scroll = scroll
            .find_text(FindText {
                query: s.query.clone(), find: plain, current: (!s.heard.is_empty()).then_some(s.current),
                hit: HIT, now: NOW, now_text: INK, covered: 64.0, margin: 24.0,
            })
            .on_found(|s: &mut S, found, _| {
                if found.fresh { s.current = found.first; }
                s.heard.push(found.clone());
            });
    }
    scroll
}

fn window(lines: &[&str], query: &str) -> Runtime<S> {
    let s = S { lines: lines.iter().map(|l| (*l).to_owned()).collect(), query: query.into(), open: true, current: 0, cached: false, heard: Vec::new() };
    let mut rt = Runtime::new(s, view, (400.0, 300.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn boxes<T: 'static>(rt: &Runtime<T>, c: Color) -> Vec<[f32; 4]> {
    let fill = c.premul(1.0);
    rt.instances.iter()
        .filter(|i| i.params[1] == crate::render::KIND_RECT && i.fill.iter().zip(fill).all(|(a, b)| (a - b).abs() < 0.01))
        .map(|i| i.rect).collect()
}

fn line(rt: &Runtime<S>, i: usize) -> [f32; 4] {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(format!("line-{i}").as_str())).expect("the line").rect
}

fn offset(rt: &Runtime<S>) -> f64 {
    let i = rt.nodes.iter().position(|n| n.key.as_deref() == Some("scroll")).unwrap();
    rt.scrolls[&rt.nodes[i].id].offset
}

#[test]
fn every_match_is_marked_square_around_its_letters_and_the_one_the_reader_is_on_more_strongly() {
    let mut rt = window(&["a deploy and a deploy", "nothing", "deploy"], "deploy");
    let (now, hits) = (boxes(&rt, NOW), boxes(&rt, HIT));
    assert_eq!((now.len(), hits.len()), (1, 2), "one stronger, the others plain");
    let first = line(&rt, 0);
    assert!(now[0][0] > first[0] + 5.0, "after the `a `: {now:?}");
    assert!((hits[1][0] - line(&rt, 2)[0]).abs() < 0.5, "a match that starts its line starts its mark");
    assert_eq!(now[0][3], hits[0][3]);
    assert!(rt.instances.iter().filter(|i| i.params[1] == crate::render::KIND_RECT && i.fill == NOW.premul(1.0)).all(|i| i.radii == [0.0; 4]), "square");
    // Its letters are drawn in their own colour, and only its.
    let inked: Vec<_> = rt.instances.iter().filter(|i| i.params[1] == crate::render::KIND_GLYPH && i.fill == INK.premul(1.0)).collect();
    assert_eq!(inked.len(), "deploy".len());
    assert!(inked.iter().all(|i| i.rect[0] >= now[0][0] - 1.5 && i.rect[0] + i.rect[2] <= now[0][0] + now[0][2] + 1.5));
    rt.update(|s, _| s.current = 2);
    rt.frame(0.0);
    let on = boxes(&rt, NOW);
    assert_eq!(on.len(), 1);
    assert!((on[0][1] - hits[1][1]).abs() < 0.01, "the mark moves to the match the reader is on");
    // Closed, nothing stays marked.
    rt.update(|s, _| s.open = false);
    rt.frame(0.0);
    assert!(boxes(&rt, NOW).is_empty() && boxes(&rt, HIT).is_empty());
}

#[test]
fn a_mark_is_as_tall_as_the_letters_not_the_line() {
    fn tall(_: &(), _: &mut Cx<()>) -> El {
        col().find_text(FindText { query: "word".into(), find: plain, current: None, hit: HIT, now: NOW, now_text: INK, covered: 0.0, margin: 0.0 })
            .child(text("a word").key("t").font(TextStyle::new(20.0, 400.0).lh(60.0)))
    }
    let mut rt = Runtime::new((), tall, (400.0, 300.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let mark = boxes(&rt, HIT)[0];
    let r = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("t")).unwrap().rect;
    assert!(r[3] >= 59.0, "a tall line: {r:?}");
    assert!(mark[3] > 18.0 && mark[3] < 30.0, "the letters' own height: {mark:?}");
    assert!(mark[1] > r[1] + 10.0 && mark[1] + mark[3] < r[1] + r[3] - 10.0, "around the letters: {mark:?} in {r:?}");
}

#[test]
fn a_match_runs_from_one_text_into_the_next() {
    let rt = window(&["Run ", "npm test", " again"], "un npm test a");
    assert_eq!(rt.state.heard.last().unwrap().spans, vec![FindSpan { from: (0, 1), to: (2, 2) }]);
    assert_eq!(boxes(&rt, NOW).len(), 3, "its part of each text");
}

#[test]
fn what_a_reader_does_not_read_is_not_found() {
    fn mixed(_: &Vec<Found>, _: &mut Cx<Vec<Found>>) -> El {
        let word = || text("word");
        col().find_text(FindText { query: "word".into(), find: plain, current: None, hit: HIT, now: NOW, now_text: INK, covered: 0.0, margin: 0.0 })
            .on_found(|s: &mut Vec<Found>, f, _| s.push(f.clone()))
            .child(word())
            .child(row().role("button").child(row().child(word())))
            .child(row().a11y_hidden().child(word()))
            .child(row().find_skip().child(word()))
            .child(col().h(0.0).clip_rounded(0.0).child(word()))
            .child(row().child(word()))
    }
    let mut rt = Runtime::new(Vec::new(), mixed, (400.0, 300.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert_eq!(rt.state.last().unwrap().spans.len(), 2, "only the first and the last");
}

#[test]
fn the_app_hears_a_change_in_the_frame_that_made_it_and_only_a_change() {
    let mut rt = window(&["deploy", "deploy"], "deploy");
    assert_eq!(rt.state.heard.len(), 1, "heard before the first picture");
    assert!(rt.state.heard[0].fresh);
    for _ in 0..3 {
        rt.update(|_, _| {});
        rt.frame(0.016);
    }
    assert_eq!(rt.state.heard.len(), 1, "a commit that changes no match says nothing");
    rt.update(|s, _| s.lines.push("deploy".into()));
    rt.frame(0.016);
    assert_eq!((rt.state.heard.len(), rt.state.heard[1].spans.len(), rt.state.heard[1].fresh), (2, 3, false), "the texts grew");
    rt.update(|s, _| s.query = "dep".into());
    rt.frame(0.016);
    assert!(rt.state.heard[2].fresh, "other words");
    // Closed and opened again with the same words, it is a new search.
    rt.update(|s, _| s.open = false);
    rt.frame(0.016);
    rt.update(|s, _| s.open = true);
    rt.frame(0.016);
    assert!(rt.state.heard[3].fresh);
}

#[test]
fn a_new_query_starts_from_where_the_reader_is_and_only_a_match_out_of_view_scrolls() {
    let lines: Vec<String> = (0..100).map(|i| if i % 10 == 0 { format!("deploy {i}") } else { "other words".into() }).collect();
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let mut rt = window(&lines, "");
    let step = line(&rt, 1)[1] - line(&rt, 0)[1];
    // Line 18 at the top: line 20's match is under the covered part, so the first in view is line 30's.
    rt.update(move |s, tx| { s.query = "deploy".into(); tx.scroll_to_y("scroll", step * 18.0); });
    rt.frame(0.0);
    rt.update(|s, _| s.query = "deploy ".into());
    rt.frame(0.0);
    let found = rt.state.heard.last().unwrap();
    let want = if step * 2.0 >= 64.0 { 2 } else { 3 };
    assert_eq!((found.spans.len(), found.first), (10, want));
    // In view, it stays where it is.
    rt.update(|s, tx| { s.current = 3; tx.reveal_found(); });
    rt.frame(0.0);
    let shows = step * 30.0 - step * 18.0 + step <= 300.0 - 24.0;
    assert_eq!((offset(&rt) - f64::from(step * 18.0)).abs() < 1.0, shows);
    // Out of view, it lands a third of the way down.
    rt.update(|s, tx| { s.current = 7; tx.reveal_found(); });
    rt.frame(0.0);
    let mark = boxes(&rt, NOW)[0];
    assert!((mark[1] - 100.0).abs() < 1.5, "a third of 300 down: {mark:?}");
    // Under the covered top counts as out of view.
    let at = offset(&rt) as f32;
    rt.update(move |_, tx| tx.scroll_to_y("scroll", at + 60.0));
    rt.frame(0.0);
    rt.update(|_, tx| tx.reveal_found());
    rt.frame(0.0);
    assert!((boxes(&rt, NOW)[0][1] - 100.0).abs() < 1.5);
}

#[test]
fn a_cached_picture_is_drawn_again_when_the_match_the_reader_is_on_changes() {
    let mut rt = window(&["deploy", "deploy"], "deploy");
    rt.update(|s, _| s.cached = true);
    rt.frame(0.0);
    rt.frame(0.016);
    let before = boxes(&rt, NOW);
    rt.update(|s, _| s.current = 1);
    rt.frame(0.016);
    let after = boxes(&rt, NOW);
    assert_eq!((before.len(), after.len()), (1, 1));
    assert_ne!(before[0][1], after[0][1]);
}
