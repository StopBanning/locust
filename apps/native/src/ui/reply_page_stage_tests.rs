//! A whole page written into a reply runs in it (Electron ReplyPage.tsx), drawn headless as the window draws an open
//! conversation. No web view is made in a test; the page's host is what browser_mac.rs keeps its views in step with.
use super::*;
use crate::messages::a_page_runs_tests::{Temp, keys, pane, state, temp, texts};
use crate::page_card_ui::{OPENING, built, poll};

const PAGE: &str = "<!DOCTYPE html>\n<html><body><h1>Cozy Corner Coffee</h1></body></html>";
const HIGH: f32 = 1200.0;
/// Low enough that a page 16 by 10 in the reply's column would be more than 70 hundredths of it.
const LOW: f32 = 600.0;

fn reply(text: String) -> ledger::Item {
    ledger::Item::Assistant { item_id: "page-1".into(), text, r#final: true }
}

fn fenced(language: &str, code: &str) -> String {
    format!("Here it is:\n\n```{language}\n{code}\n```\n\nPress start.\n")
}

/// The open conversation holding `replies`, on a window that can run pages (`here`) or not.
fn thread(name: &str, here: bool, window: (f32, f32), replies: Vec<String>) -> (Temp, rune::Runtime<State>) {
    let (kept, work) = temp(name);
    let mut s = state(&work);
    s.data = Some(crate::store::Store::new(work.join("native"), work.join("electron")).unwrap());
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    s.ledger = Some(pane(&s, "mission_page", replies.into_iter().map(reply).collect()));
    s.page_cards.here = here;
    let mut rt = rune::Runtime::new(s, |s, _| {
        let _memo = s.view_memo.open();
        let drawn = col().key("app-window").w_full().h_full().child(col().key("messages").w_full().h_full()
            .scroll(ScrollSpec { stick_bottom: false })
            .on_layout_tx(|s: &mut State, r, _| s.prompt_rail.viewport_rect = r)
            .child(message_column(&s.ledger.as_ref().unwrap().items, "Codec", &Palette::new(true), s)));
        built(s, |_| None);
        drawn
    }, window, rune::Env::new(true, 1.0));
    rt.poll = Some(|s, _, tx| poll(s, tx));
    settle(&mut rt);
    (kept, rt)
}

fn settle(rt: &mut rune::Runtime<State>) {
    for _ in 0..8 { rt.frame(0.05); }
}

fn running(s: &State) -> Vec<(u64, String)> {
    let Some(host) = s.page_cards.host() else { return Vec::new() };
    crate::invariants::lock(host).tabs.iter().filter_map(|t| t.commands.iter().find_map(|c| match c {
        crate::browser::Command::Load(url) => Some((t.id, url.clone())),
        _ => None,
    })).collect()
}

fn ending(rt: &rune::Runtime<State>, end: &str) -> Vec<rune::ElementInfo> {
    rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("reply-page/") && k.ends_with(end))).collect()
}

fn one(rt: &rune::Runtime<State>, end: &str) -> rune::ElementInfo {
    let mut found = ending(rt, end);
    assert_eq!(found.len(), 1, "{end}: {:?}", keys(rt));
    found.remove(0)
}

fn press(rt: &mut rune::Runtime<State>, end: &str) {
    let [x, y, w, h] = one(rt, end).rect;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    rt.frame(0.05);
}

#[test]
fn a_whole_page_in_a_reply_runs_in_it_from_a_folder_of_its_own() {
    let (_t, rt) = thread("reply", true, (800.0, HIGH), vec![fenced("html", PAGE)]);
    let said = texts(&rt);
    let pages = running(&rt.state);
    assert_eq!(pages.len(), 1, "{said}");
    let (tab, url) = &pages[0];
    let host = crate::invariants::lock(rt.state.page_cards.host().unwrap());
    let answer = host.read_preview(*tab, url, url);
    assert_eq!((answer.status, answer.body.as_slice()), (200, PAGE.as_bytes()));
    let written = std::fs::read_dir(rt.state.data.as_ref().unwrap().root().join(REPLY_PAGES_FOLDER)).unwrap().count();
    assert_eq!(written, 1);
    assert!(crate::invariants::lock(&rt.state.browser.host).tabs.is_empty(), "the browser is not where it runs");
    assert!(!said.contains(OPEN_THE_PAGE) && !said.contains(OPENING), "{said}");
    for words in [PAGE_TAB, CODE_TAB, LIVE, RELOAD, "Show the page or its code", "The page in this reply, running", "Press start."] {
        assert!(said.lines().any(|line| line == words), "{words}: {said}");
    }
    // `.lc-replypage__frame`: 16 by 10, where the page's view stands.
    let page = one(&rt, "/page").rect;
    assert!((page[3] - page[2] * 10.0 / 16.0).abs() < 1.0, "{page:?}");
    let place = *host.places.as_ref().unwrap().values().next().expect("its place");
    assert_eq!(place.rect, page);
}

#[test]
fn a_page_is_never_more_than_seventy_hundredths_of_the_window_high() {
    let (_t, rt) = thread("high", true, (1800.0, LOW), vec![fenced("html", PAGE)]);
    let page = one(&rt, "/page").rect;
    assert!(page[2] * 10.0 / 16.0 > LOW * 0.7 + 1.0, "this window says nothing about the limit: {page:?}");
    assert!((page[3] - LOW * 0.7).abs() < 1.0, "{page:?}");
    // The view itself fills it, and is not made narrower by being held short.
    let view = one(&rt, "/page/frame").rect;
    assert!(view.iter().zip(page).all(|(a, b)| (a - b).abs() < 1.0), "{view:?} in {page:?}");
}

#[test]
fn its_code_is_a_tab_away_and_the_page_is_let_go_there() {
    let (_t, mut rt) = thread("code", true, (800.0, HIGH), vec![fenced("html", PAGE)]);
    let first = running(&rt.state);
    assert!(one(&rt, "/tab-Page").item_selected && !one(&rt, "/tab-Code").item_selected);
    press(&mut rt, "/tab-Code");
    settle(&mut rt);
    assert!(one(&rt, "/tab-Code").item_selected && !one(&rt, "/tab-Page").item_selected);
    let said = texts(&rt);
    assert!(said.contains(PAGE) && said.lines().any(|line| line == "HTML"), "{said}");
    assert!(!said.contains(LIVE) && !said.contains(RELOAD), "both are the page's: {said}");
    assert!(ending(&rt, "/page").is_empty() && running(&rt.state).is_empty(), "nothing of it goes on running");
    one(&rt, "/copy");
    press(&mut rt, "/tab-Page");
    settle(&mut rt);
    let again = running(&rt.state);
    assert_eq!(again.len(), 1);
    assert_ne!(again, first, "afresh");
}

#[test]
fn reload_starts_the_page_again_once_it_has_loaded() {
    let (_t, mut rt) = thread("reload", true, (800.0, HIGH), vec![fenced("html", PAGE)]);
    let reloads = |rt: &rune::Runtime<State>| {
        let host = crate::invariants::lock(rt.state.page_cards.host().unwrap());
        host.tabs[0].commands.iter().filter(|c| matches!(c, crate::browser::Command::Reload)).count()
    };
    press(&mut rt, "/reload");
    assert_eq!(reloads(&rt), 0, "it is on its way already");
    crate::invariants::lock(rt.state.page_cards.host().unwrap()).tabs[0].commands.clear();
    press(&mut rt, "/reload");
    assert_eq!(reloads(&rt), 1);
    press(&mut rt, "/reload");
    assert_eq!(reloads(&rt), 1, "one is enough");
}

#[test]
fn the_same_page_in_two_replies_is_two_pages_with_a_tab_each() {
    let (_t, mut rt) = thread("twice", true, (500.0, HIGH), vec![fenced("html", PAGE), fenced("html", PAGE)]);
    assert_eq!(running(&rt.state).len(), 2);
    let codes = ending(&rt, "/tab-Code");
    assert_eq!(codes.len(), 2);
    let [x, y, w, h] = codes[1].rect;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    settle(&mut rt);
    assert_eq!(ending(&rt, "/tab-Code").iter().map(|e| e.item_selected).collect::<Vec<_>>(), [false, true]);
    assert_eq!(running(&rt.state).len(), 1);
}

#[test]
fn only_a_whole_page_runs_and_the_blocks_around_it_keep_their_places() {
    let text = format!("```js\nconst a = 1\n```\n\n> ```html\n> <p>piece</p>\n> ```\n\n{}\n```js\n{PAGE}\n```\n", fenced("html", PAGE));
    let (_t, rt) = thread("places", true, (800.0, HIGH), vec![text]);
    assert_eq!(running(&rt.state).len(), 1);
    one(&rt, "/page");
    let said = texts(&rt);
    assert!(said.contains("<p>piece</p>"), "{said}");
    assert_eq!(said.lines().filter(|line| *line == "JS").count(), 2, "{said}");
}

#[test]
fn where_no_page_can_run_the_block_keeps_its_way_to_the_browser() {
    let (_t, rt) = thread("elsewhere", false, (800.0, HIGH), vec![fenced("html", PAGE)]);
    let said = texts(&rt);
    assert!(said.contains(OPEN_THE_PAGE) && !said.contains(LIVE), "{said}");
    assert!(ending(&rt, "").is_empty() && rt.state.page_cards.host().is_none());
}

#[test]
fn a_page_that_cannot_be_written_says_where_its_code_is() {
    let (_t, mut rt) = thread("refused", true, (800.0, HIGH), vec!["Nothing yet.".into()]);
    let root = rt.state.data.as_ref().unwrap().root().to_path_buf();
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join(REPLY_PAGES_FOLDER), "a file where the folder goes").unwrap();
    rt.update(|s, _| s.ledger = Some(pane(s, "mission_page", vec![reply(fenced("html", PAGE))])));
    settle(&mut rt);
    let said = texts(&rt);
    assert!(said.contains(NOT_OPENED) && !said.contains(LIVE) && !said.contains(RELOAD), "{said}");
    assert!(running(&rt.state).is_empty());
    press(&mut rt, "/tab-Code");
    assert!(texts(&rt).contains(PAGE));
}
