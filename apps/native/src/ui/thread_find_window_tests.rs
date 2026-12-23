//! The find bar over a real conversation in the whole window: what it looks in, how the matches are marked, what is
//! brought into view, and where the cursor goes back to (ThreadFind.tsx; Thread.tsx:1669-1683; shell.css:7080-7081).
use super::*;
use rune::{Env, Mods, Runtime};

const TICK: f64 = 1.0 / 60.0;

fn window(items: Vec<ledger::Item>) -> Runtime<State> {
    let mut s = State::default();
    crate::ledger_scene(&mut s, false, false);
    s.voice = crate::voice_panel::Panel::picture();
    let pane = s.ledger.as_mut().expect("the scene opens a conversation");
    pane.items = items.clone();
    pane.snapshot.items = items;
    pane.snapshot.running = false;
    let mut rt = Runtime::new(s, crate::view, (1240.0, 860.0), Env::new(true, 1.0));
    rt.on_key = Some(crate::on_key);
    rt.poll = Some(crate::poll);
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) { for _ in 0..40 { rt.frame(TICK); } }

fn said(n: usize, words: &str) -> [ledger::Item; 2] {
    [ledger::Item::User(format!("Question {n}.")), ledger::Item::Assistant { item_id: format!("m_{n}"), text: words.into(), r#final: true }]
}

/// Opens the bar as Cmd+F does and types into it.
fn find(rt: &mut Runtime<State>, query: &str) {
    rt.update(|s, _| open_find(s));
    settle(rt);
    rt.paste(query);
    rt.frame(TICK);
}

fn enter(rt: &mut Runtime<State>, shift: bool) {
    rt.key(KeyEvent { key: Key::Enter, mods: Mods { shift, ..Mods::default() } });
    rt.frame(TICK);
}

/// The boxes drawn in the role's colour.
fn marks(rt: &Runtime<State>, role: &str) -> Vec<[f32; 4]> {
    let fill = crate::look::controls::Look::new(true).c(role).premul(1.0);
    rt.instances.iter()
        .filter(|i| i.params[1] == rune::render::KIND_RECT && i.fill.iter().zip(fill).all(|(a, b)| (a - b).abs() < 0.006))
        .map(|i| i.rect).collect()
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}")).rect
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let r = rect(rt, key);
    rt.pointer_down(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_up(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.frame(TICK);
}

/// Long enough to scroll, `needle` said in answers 0, 20 and 39.
fn long() -> Vec<ledger::Item> {
    (0..40).flat_map(|n| said(n, if [0, 20, 39].contains(&n) { "Here is the needle.\n\nMore words.\n\nAnd more." } else { "Nothing.\n\nMore words.\n\nAnd more." })).collect()
}

#[test]
fn the_words_found_are_marked_where_the_conversation_draws_them() {
    let mut rt = window(said(1, "The deploy failed, so **deploy** again.").to_vec());
    find(&mut rt, "DEPLOY");
    assert_eq!(rt.state.find_hits.len(), 2, "counted in the frame that typed it, letters' case aside");
    assert_eq!((marks(&rt, "find-now").len(), marks(&rt, "find-hit").len()), (1, 1), "the one the reader is on stands out");
    let first = marks(&rt, "find-now")[0];
    enter(&mut rt, false);
    let second = marks(&rt, "find-now")[0];
    assert!(second[0] > first[0] + first[2], "Enter goes on to the next: {first:?} {second:?}");
    enter(&mut rt, true);
    assert_eq!(marks(&rt, "find-now")[0], first, "and Shift+Enter back");
    press(&mut rt, "find-close");
    settle(&mut rt);
    assert!(marks(&rt, "find-now").is_empty() && marks(&rt, "find-hit").is_empty(), "closed, nothing stays marked");
}

#[test]
fn only_the_conversations_own_words_are_looked_in() {
    let mut rt = window(said(1, "A plain answer.").to_vec());
    // The message box, the sidebar and the copy button under the answer say words too.
    rt.update(|s, _| s.draft.replace_text("zebra"));
    find(&mut rt, "zebra");
    assert!(rt.state.find_hits.is_empty(), "the message box is not the conversation");
    rt.update(|s, _| s.find_query.replace_text("Question 1"));
    rt.frame(TICK);
    assert_eq!(rt.state.find_hits.len(), 1, "a person's own message is");
}

/// An unkeyed layer is named by its place among its neighbours, so any row that comes or goes above it makes a new one:
/// a new scroller starts at the bottom, wherever the reader was.
#[test]
fn every_layer_between_the_page_and_the_conversations_scroller_is_keyed() {
    let rt = window(said(1, "A plain answer.").to_vec());
    let path = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("messages")).unwrap().path;
    // The page pane's one child is always the same column.
    let inside = path.split_once("page-pane-Conversation-0/#0/").unwrap_or_else(|| panic!("{path}")).1;
    assert!(!inside.contains('#'), "{path}");
}

#[test]
fn a_new_search_waits_for_the_typing_to_stop_and_then_brings_its_match_into_view() {
    let mut rt = window(long());
    let end = rect(&rt, "messages");
    rt.update(|s, tx| { s.thread_away = true; tx.scroll_to_instant("messages", 0.0, 0.0); });
    settle(&mut rt);
    // The turns are drawn at the top before the bar opens, and stay there as it does.
    let first = |rt: &Runtime<State>| rt.elements().iter().filter(|e| e.text.as_deref() == Some("Question 0.")).map(|e| e.rect[1]).collect::<Vec<_>>();
    let read_at = first(&rt);
    assert!(read_at.len() == 1 && read_at[0] > end[1], "scrolled to the top: {read_at:?}");
    rt.update(|s, _| open_find(s));
    settle(&mut rt);
    assert_eq!(first(&rt), read_at, "opening Find leaves the reader where they were");
    find(&mut rt, "needle");
    let top = rt.elements().iter().filter(|e| e.text.as_deref() == Some("Question 0.")).map(|e| e.rect).collect::<Vec<_>>();
    assert_eq!((rt.state.find_hits.len(), rt.state.find_index), (3, 0), "from the top, where the first question is drawn at {top:?} in {end:?}: {:?}", marks(&rt, "find-hit"));
    enter(&mut rt, false);
    let now = marks(&rt, "find-now");
    assert_eq!(now.len(), 1, "the next match is on the page: {now:?}");
    assert!((now[0][1] - (end[1] + end[3] / 3.0)).abs() < 2.0, "a third of the way down {end:?}: {now:?}");
    // From here, other words start at the first match under the bar, not at the top of the conversation.
    rt.update(|s, _| s.find_query.replace_text("needl"));
    rt.frame(TICK);
    assert_eq!(rt.state.find_index, 1, "from where the reader is");
    // And from the start, with the only match far down, the page moves only once the typing has stopped.
    rt.update(|s, tx| { s.find_query.replace_text("Question 30"); tx.scroll_to_instant("messages", 0.0, 0.0); });
    rt.frame(TICK);
    assert!(marks(&rt, "find-now").iter().all(|m| m[1] > end[1] + end[3]), "not at the first letters");
    settle(&mut rt);
    let now = marks(&rt, "find-now");
    assert!(now.len() == 1 && now[0][1] > end[1] && now[0][1] < end[1] + end[3], "brought into view: {now:?}");
}

#[test]
fn enter_in_the_message_box_is_not_the_bars() {
    let mut rt = window(said(1, "deploy deploy").to_vec());
    find(&mut rt, "deploy");
    rt.update(|s, _| { s.find_query.focused = false; s.draft.focused = true; });
    settle(&mut rt);
    rt.key(KeyEvent { key: Key::Enter, mods: Mods { shift: true, ..Mods::default() } });
    rt.frame(TICK);
    assert_eq!(rt.state.find_index, 0, "a new line in a message steps no match");
    // With the cursor in neither box, Enter is nobody's: the bar takes it only in its own field.
    rt.update(|s, _| { s.find_query.focused = false; s.draft.focused = false; });
    settle(&mut rt);
    assert!(!rt.state.find_query.focused && rt.state.find_open);
    enter(&mut rt, false);
    assert_eq!(rt.state.find_index, 0, "Enter outside the bar steps no match");
    let (x, y) = rt.find("find-query").expect("the bar's field");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    enter(&mut rt, false);
    assert_eq!(rt.state.find_index, 1, "Enter in the bar's field steps to the next match");
}

#[test]
fn closing_puts_the_cursor_back_where_it_was() {
    for from_box in [true, false] {
        let mut rt = window(said(1, "deploy").to_vec());
        rt.update(move |s, _| s.draft.focused = from_box);
        settle(&mut rt);
        find(&mut rt, "deploy");
        assert!(rt.state.find_query.focused && !rt.state.draft.focused);
        press(&mut rt, "find-close");
        settle(&mut rt);
        assert_eq!(rt.state.draft.focused, from_box, "opened from the message box: {from_box}");
    }
}

#[test]
fn a_long_conversations_earlier_turns_can_be_searched_too() {
    let rows = |n: usize| std::iter::once(ledger::Item::User(format!("Question number {n}.")))
        .chain((0..60).map(move |at| ledger::Item::Assistant { item_id: format!("m_{n}_{at}"), text: format!("Answer {n}.{at}"), r#final: true }));
    let mut rt = window((0..21).flat_map(rows).collect());
    find(&mut rt, "Question number");
    settle(&mut rt);
    let held = 21 - rt.state.find_hits.len();
    assert!(held > 0, "the oldest are not on the page");
    let words = format!("Also search the {held} earlier turns");
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(words.as_str())), "{words}");
    let first = marks(&rt, "find-now");
    press(&mut rt, "find-earlier");
    settle(&mut rt);
    assert_eq!(rt.state.find_hits.len(), 21, "all of them are looked in");
    assert!(!rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains("earlier turn"))), "none left to offer");
    let _ = first;
}

// ThreadFind.tsx:109–124: returnTo holds the actual document.activeElement,
// not just whether it happened to be the composer.
#[test]
fn job207_close_find_restores_the_exact_prior_control() {
    let mut rt = window(said(1, "deploy deploy").to_vec());
    // Focus a real control via the mounted runtime. Keep the full path: a
    // different control with the same key would not be the same focus target.
    rt.update(|_, tx| tx.focus_key("plus"));
    settle(&mut rt);
    let prior = rt.elements().into_iter().find(|e| e.focused && e.key.as_deref() == Some("plus"))
        .expect("the real attachment control is focused").path;
    rt.key(KeyEvent { key: Key::Command('f'), mods: Mods { cmd: true, logo: true, ..Default::default() } });
    settle(&mut rt);
    assert!(rt.elements().iter().any(|e| e.focused && e.key.as_deref() == Some("find-query")));
    press(&mut rt, "find-close");
    settle(&mut rt);
    assert!(rt.elements().iter().any(|e| e.focused && e.path == prior), "Find returns focus to {prior}");
    rt.key(KeyEvent { key: Key::Command('f'), mods: Mods { cmd: true, logo: true, ..Default::default() } });
    settle(&mut rt);
    rt.key(Key::Escape.into());
    settle(&mut rt);
    assert!(rt.elements().iter().any(|e| e.focused && e.path == prior), "Escape also returns to {prior}");
}
