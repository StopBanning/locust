use super::*;
use rune::{Env, Runtime};

const CLOCK: f64 = 1.0 / 60.0;
const QUERY: &str = "needle";

fn window() -> Runtime<State> {
    let mut s = State::default();
    s.find_show_earlier = true;
    s.find_pieces = vec!["Needle in the first turn. Needle in the second.".into()];
    open_find(&mut s);
    let mut rt = Runtime::new(s, |s, _| thread_find_bar(s, &Palette::new(true)).unwrap_or_else(el),
        (900.0, 600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn type_query(rt: &mut Runtime<State>) {
    assert!(rt.elements().into_iter().any(|el| el.focused && el.key.as_deref() == Some("find-query")));
    rt.paste(QUERY);
    rt.frame(CLOCK);
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().into_iter().filter_map(|el| el.text).any(|text| text == words)
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key} to press"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

// case: ThreadFind.tsx:109–131, 178: closing the bar and opening Find again selects the same conversation's query.
#[test]
fn close_button_keeps_this_conversations_query_and_reopen_selects_it() {
    let mut rt = window();
    type_query(&mut rt);
    press(&mut rt, "find-close");
    rt.frame(CLOCK);
    assert!(rt.find("find-query").is_none());
    assert_eq!(rt.state.find_query.text, QUERY);
    rt.update(|s, _| open_find(s));
    rt.frame(CLOCK);
    assert_eq!(rt.state.find_query.selected(), QUERY);
    assert!(says(&rt, "1 of 2"));
    rt.update(|s, _| close_find(s));
    assert!(rt.state.find_query.text.is_empty(), "the window's detach path must still forget the old conversation");
}

// case: ThreadFind.tsx:165–170: Escape from the Find input dismisses the bar without clearing the search words.
#[test]
fn escape_from_the_find_input_keeps_the_query_for_reopen() {
    let mut rt = window();
    type_query(&mut rt);
    rt.key(Key::Escape.into());
    rt.frame(CLOCK);
    assert!(!rt.state.find_open);
    assert_eq!(rt.state.find_query.text, QUERY);
    assert!(!rt.state.find_query.focused);
}

fn a11y_node<'a>(tree: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
    if tree["key"].as_str() == Some(key) { return Some(tree); }
    tree["children"].as_array()?.iter().find_map(|child| a11y_node(child, key))
}

// case: ThreadFind.tsx:171: the match count is announced politely when the answer changes.
#[test]
fn the_drawn_match_count_is_a_polite_live_region() {
    let mut rt = window();
    type_query(&mut rt);
    let tree = rt.accessibility_json();
    let node = a11y_node(&tree, "find-count").expect("the count slot is in the accessibility tree");
    assert!(node["states"].as_array().is_some_and(|states| states.iter().any(|state| state == "live-polite")));
    assert!(says(&rt, "1 of 2"));
}

// case: ThreadFind.tsx:105–114, 133–138: typing a changed query starts again at its first result.
#[test]
fn editing_the_find_query_refreshes_search_state_without_a_navigation_press() {
    let mut rt = window();
    type_query(&mut rt);
    assert_eq!(rt.state.find_hits.len(), 2, "query became the live result without a step");
    press(&mut rt, "find-next");
    rt.frame(CLOCK);
    assert_eq!(rt.state.find_index, 1, "there was a second result");
    rt.update(|s, _| open_find(s));
    rt.frame(CLOCK);
    rt.paste("second");
    rt.frame(CLOCK);
    assert_eq!(rt.state.find_hits.len(), 1, "input change refreshed the new results");
    assert_eq!(rt.state.find_index, 0);
    assert!(says(&rt, "1 of 1"));
}
