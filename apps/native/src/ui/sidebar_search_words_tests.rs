//! what-running-it-again-does.test.ts, its sidebar half: the search names what the list holds (conversations), and a
//! search that matches nothing says so in the same noun, instead of the empty fold's "Nothing in here yet."

use super::*;

fn drawn(recents: usize, query: &str) -> Vec<String> {
    let mut s = State::default();
    for i in 0..recents {
        s.recent.push(ConversationRow { id: format!("mission_{i}"), title: format!("Tidy the release notes {i}"),
            teammate: String::new(), started_by: String::new(), state: "completed".into(), updated: "2026-11-20T05:00:00.000Z".into() });
    }
    s.sidebar_query.replace_text(query);
    let mut rt = rune::Runtime::new(s, |s, _| sidebar(s, &Palette::new(true)), (280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.elements().into_iter().flat_map(|e| [e.text, e.label]).flatten().collect()
}

// case: names what this list actually holds
// case: does not promise missions, which live on their own screen and do not filter
#[test]
fn the_search_names_conversations_not_missions() {
    let src = include_str!("sidebar.rs");
    assert!(src.contains(".placeholder(\"Search conversations\""));
    assert!(!src.contains("Search missions"));
}

// case: agrees with itself when nothing matches
#[test]
fn a_search_that_matches_nothing_says_so_in_the_same_noun() {
    let words = drawn(2, "zebra crossing");
    assert!(words.iter().any(|w| w == "No conversations match that."), "{words:?}");
    assert!(!words.iter().any(|w| w == "Nothing in here yet."), "{words:?}");
    assert!(!words.iter().any(|w| w.contains("No missions match")), "{words:?}");
    // With nothing to search at all, it still says the search found nothing.
    assert!(drawn(0, "zebra").iter().any(|w| w == "No conversations match that."));
    // A search that finds one, or no search, never says it.
    assert!(!drawn(2, "release").iter().any(|w| w == "No conversations match that."));
    assert!(!drawn(2, "").iter().any(|w| w == "No conversations match that."));
}

#[test]
fn job231_empty_sidebar_guides_the_reader_only_toward_a_visible_composer() {
    let mut s = State::default();
    s.demo = true;
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    let mut rt = Box::new(rune::Runtime::new(s, |s,_| sidebar(s, &Palette::new(true)),
        (280.0, 800.0), rune::Env::new(true, 1.0)));
    rt.frame(0.0);
    let entry = |rt: &rune::Runtime<State>| rt.elements().into_iter().find(|e| e.key.as_deref() == Some("sidebar-empty-list")).unwrap();
    assert_eq!(entry(&rt).text.as_deref(), Some("No conversations yet. They are kept here as they happen."));
    rt.update(|s,_| crate::pages::show(s, crate::pages::Page::Conversation));
    rt.frame(0.016);
    assert_eq!(entry(&rt).text.as_deref(), Some("No conversations yet. Write below and it is kept on this machine as it happens."));
}


#[test]
fn job231_empty_project_keeps_its_own_heading_even_without_conversations() {
    let mut s = State::default();
    s.demo = true;
    s.org.groups.push(locust_core::groups::Group::new("g_test".into(), "Made-up project".into(),
        "2026-09-23T04:00:00.000Z".into(), String::new(), None));
    let mut rt = Box::new(rune::Runtime::new(s, |s,_| sidebar(s, &Palette::new(true)),
        (280.0, 800.0), rune::Env::new(true, 1.0)));
    rt.frame(0.0);
    let els=rt.elements();
    let note=els.iter().find(|e| e.key.as_deref()==Some("group-empty-g_test")).unwrap();
    assert_eq!(note.text.as_deref(), Some("Nothing in here yet."));
    assert!(rt.find("group-head-g_test").is_some());
    rt.update(|s,_| s.sidebar_query.replace_text("not in this project"));
    rt.frame(0.016);
    assert!(rt.elements().iter().any(|e| e.text.as_deref()==Some(NO_MATCH)));
    let nodes = rt.elements();
    assert!(nodes.iter().any(|e| !e.exiting && e.key.as_deref()==Some("group-empty-g_test") && e.text.as_deref()==Some(NO_MATCH)));
    assert!(!nodes.iter().any(|e| !e.exiting && e.text.as_deref()==Some("Nothing in here yet.")));
}
