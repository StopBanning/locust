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
    // While there are words in the box the list is flat, so the project's own row is gone with its heading.
    assert!(!nodes.iter().any(|e| !e.exiting && e.key.as_deref()==Some("group-empty-g_test")));
    assert!(!nodes.iter().any(|e| !e.exiting && e.text.as_deref()==Some("Nothing in here yet.")));
}

// Sidebar.tsx:773,1929,1942; shell.css:383–389,11513–11517,20499–20501,
// tokens.css:565. Measure the mounted text layout, not a type constant alone.
#[test]
fn job235_sidebar_meta_notes_keep_their_own_type_insets_and_wrapping() {
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    let mut s = State::default();
    s.demo = true;
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    let mut rt = Box::new(rune::Runtime::new(s, |s,_| sidebar(s, &Palette::new(true)),
        (280.0,800.0), rune::Env::new(true,1.0)));
    let settle = |rt: &mut rune::Runtime<State>| {
        for _ in 0..24 {rt.frame(0.016);}
        rt.settle_all(); rt.frame(0.016);
    };
    let check = |rt: &rune::Runtime<State>, key: &str, words: &str, group: bool| {
        let elements = rt.elements();
        let note = elements.iter().find(|e|!e.exiting && e.key.as_deref()==Some(key)).expect(key);
        assert_eq!(note.text.as_deref(),Some(words));
        assert!(note.visible[2] > 0.0 && note.visible[3] > 0.0);
        let style = note.text_style.expect("the visible note has a shaped font");
        assert_eq!(style.size,11.5);
        assert_eq!(style.family,rune::Family::Sans);
        assert_eq!(note.text_color,Some(crate::look::tokens(true).color("text-muted")));
        let probe=rt.layout_audit().into_iter().find(|p|p.path==note.path).expect("same visible text layout");
        let (width, inner)=probe.text_width.expect("shaped words inside the note");
        let near=|a:f32,b:f32|assert!((a-b).abs()<0.25,"{key}: {a} vs {b}");
        near(note.rect[2]-inner,if group {34.0}else{20.0});
        assert!(width<=inner+0.25);
        assert_eq!(probe.wraps_text,!group);
        assert_eq!(probe.cuts_text,group);
        let line = 11.5*1.55;
        if group {near(note.rect[3],line+4.0+6.0);}
        else if words=="No conversations match that." {near(note.rect[3],line+8.0);}
    };
    settle(&mut rt);
    check(&rt,"sidebar-empty-list","No conversations yet. They are kept here as they happen.",false);
    rt.update(|s,_|s.sidebar_query.replace_text("not in this project"));
    settle(&mut rt);
    check(&rt,"sidebar-empty-list","No conversations match that.",false);
    rt.update(|s,_|{
        s.sidebar_query.replace_text("");
        s.org.groups.push(locust_core::groups::Group::new("g_test".into(),"Made-up project".into(),
            "2026-09-23T04:00:00.000Z".into(),String::new(),None));
    });
    settle(&mut rt);
    check(&rt,"group-empty-g_test","Nothing in here yet.",true);
    // One sentence and no project headings while there are words in the box.
    rt.update(|s,_|s.sidebar_query.replace_text("not in this project"));
    settle(&mut rt);
    check(&rt,"sidebar-empty-list","No conversations match that.",false);
    assert!(!rt.elements().iter().any(|e|!e.exiting&&e.key.as_deref().is_some_and(|key|key.contains("g_test"))));
}
