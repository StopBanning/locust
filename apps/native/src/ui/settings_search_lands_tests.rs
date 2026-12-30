//! Screens.tsx:1964–1991, the Settings search as the screen runs it: a search keeps the page it is on while that page
//! answers, draws the whole page (every section renders on `shownPage` alone, 2063–3475), and opens the pane at the
//! first heading that answered (`landOn`, scrolled to with `scrollIntoView({ block: 'start' })` on its section), only
//! when that heading or the page changes. No renderer test drives this effect; these hold the window to the screen's
//! source, and the index to settingsPages.ts as it stands on main.
use super::*;
use crate::settings_pages::{SETTINGS_PAGES, SettingsPageId};
use rune::{ElementInfo, Env, Runtime};

fn view(s: &State, _: &mut Cx<State>) -> El {
    super::view(s, &Palette::new(true))
}

/// Settings on `page`, in a window short enough that a page's later sections are under the fold.
fn window(page: SettingsPageId) -> Runtime<State> {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(page);
    let mut rt = Runtime::new(s, view, (1200.0, 300.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn shown(rt: &Runtime<State>) -> Vec<ElementInfo> {
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

fn elem(rt: &Runtime<State>, key: &str) -> ElementInfo {
    shown(rt).into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}"))
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("cannot press {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..4 {
        rt.frame(0.016);
    }
}

/// Types into the search field the way a person does: a press on it, then the words.
fn type_search(rt: &mut Runtime<State>, words: &str) {
    if !rt.state.settings_panel.search.focused {
        press(rt, "settings-search");
    }
    rt.paste(words);
    for _ in 0..4 {
        rt.frame(0.016);
    }
}

/// How far below the pane's top the heading's section starts: 0 when the search landed on it.
fn below_pane_top(rt: &Runtime<State>, heading: &str) -> f32 {
    elem(rt, &section_key(heading)).rect[1] - elem(rt, "settings-pane").rect[1]
}

fn headings(rt: &Runtime<State>) -> Vec<String> {
    shown(rt).into_iter().filter(|e| e.role == "heading" && e.level == Some(2)).filter_map(|e| e.text).collect()
}

// case: none (Screens.tsx:1964–1991) — "update" keeps This app and opens it at Updates, the first heading it answers
#[test]
fn a_search_draws_the_whole_page_and_opens_it_at_the_first_heading_that_answers() {
    let mut rt = window(SettingsPageId::App);
    assert!(below_pane_top(&rt, "Updates") > 400.0, "Updates starts far down This app");
    type_search(&mut rt, "update");
    assert_eq!(shown_page(&rt.state), Some(SettingsPageId::App));
    let drawn = headings(&rt);
    for heading in settings_pages::page_by_id(SettingsPageId::App).headings.iter().filter(|h| **h != "Managed by your organization")
        // Screens.tsx:3556, TalkShortcutSetting.tsx:24-28: Talk from any app is drawn on Windows only.
        .filter(|h| **h != "Talk from any app" || locust_core::machine_words::this_platform() == "win32") {
        assert!(drawn.iter().any(|h| h == heading), "{heading} is still drawn under a search: {drawn:?}");
    }
    let at = below_pane_top(&rt, "Updates");
    assert!(at.abs() < 0.5, "the pane opens at Updates: {at}");
}

// case: none (Screens.tsx:1987–1990) — a page-name match has no heading to land on and leaves the pane where it is
#[test]
fn a_page_name_match_leaves_the_pane_where_it_is() {
    let mut rt = window(SettingsPageId::Privacy);
    rt.update(|_, tx| tx.scroll_to_y("settings-pane", 5000.0));
    for _ in 0..40 {
        rt.frame(0.016);
    }
    let before = below_pane_top(&rt, "Privacy & local data");
    assert!(before < -100.0, "scrolled down the page first: {before}");
    // "Privacy & data" is the page's own name; "& data" is in none of its headings or their words.
    type_search(&mut rt, "& data");
    assert_eq!(shown_page(&rt.state), Some(SettingsPageId::Privacy));
    assert!((below_pane_top(&rt, "Privacy & local data") - before).abs() < 0.5, "the pane did not move");
}

// case: none (Screens.tsx:1991, the effect's `[landOn, shownPage]`) — more letters of the same answer leave the pane be
#[test]
fn more_letters_of_the_same_answer_do_not_move_the_pane_again() {
    let mut rt = window(SettingsPageId::App);
    type_search(&mut rt, "upd");
    assert!(below_pane_top(&rt, "Updates").abs() < 0.5, "upd lands on Updates");
    rt.update(|_, tx| tx.scroll_key_to(section_key("Voice typing"), 0.0));
    rt.frame(0.016);
    let before = below_pane_top(&rt, "Updates");
    assert!(before > 100.0, "the person scrolled back up: {before}");
    type_search(&mut rt, "ate");
    assert_eq!(rt.state.settings_panel.search.text, "update");
    assert!((below_pane_top(&rt, "Updates") - before).abs() < 0.5, "still Updates, so the pane stays where the person put it");
}

// case: none (Screens.tsx:1958, 1976–1991) — choosing another page that answers opens it at its own answer
#[test]
fn choosing_another_page_that_answers_opens_it_at_its_own_answer() {
    let mut rt = window(SettingsPageId::Connectors);
    // "github" answers on Teammates (Skills from GitHub), Connectors (GitHub) and Cloud, settingsPages.ts.
    type_search(&mut rt, "github");
    assert_eq!(shown_page(&rt.state), Some(SettingsPageId::Connectors), "the page picked still answers, so it stays");
    press(&mut rt, "settings-nav-teammates");
    assert_eq!(shown_page(&rt.state), Some(SettingsPageId::Teammates));
    let at = below_pane_top(&rt, "Skills from GitHub");
    assert!(at.abs() < 0.5, "the pane opens at Skills from GitHub: {at}");
    assert!(below_pane_top(&rt, "Your skills") < -10.0, "the section above it is scrolled past");
}

// case: none (Screens.tsx:3067–3075, settingsPages.ts:128–132) — the theme heads Appearance whatever was searched for,
// and "dark" is Sidebar's word
#[test]
fn the_theme_heads_appearance_whatever_was_searched_for() {
    let mut rt = window(SettingsPageId::Appearance);
    type_search(&mut rt, "dark");
    assert_eq!(shown_page(&rt.state), Some(SettingsPageId::Appearance));
    let drawn = headings(&rt);
    assert_eq!(drawn.first().map(String::as_str), Some("Theme"), "{drawn:?}");
    for heading in settings_pages::page_by_id(SettingsPageId::Appearance).headings {
        assert!(drawn.iter().any(|h| h == heading), "{heading} is still drawn: {drawn:?}");
    }
    assert!(below_pane_top(&rt, "Sidebar").abs() < 0.5, "dark lands on Sidebar: {}", below_pane_top(&rt, "Sidebar"));
    // A press on a row the search did not name still stands (Screens.tsx:3069: Theme renders on `shownPage` alone).
    rt.update(|_, tx| tx.scroll_to_y("settings-pane", 0.0));
    for _ in 0..40 {
        rt.frame(0.016);
    }
    press(&mut rt, "settings-theme-light");
    assert_eq!(rt.state.settings_panel.theme, ThemeChoice::Light);
}

// case: none (Screens.tsx:1946, `useState('')`; App.tsx mounts SettingsScreen only on the settings screen) — Settings
// opens with nothing typed
#[test]
fn settings_opens_with_nothing_typed() {
    let mut rt = window(SettingsPageId::Privacy);
    type_search(&mut rt, "trash");
    rt.update(|s, _| if crate::pages::is(s, crate::pages::Page::Settings) { crate::pages::show(s, crate::pages::Page::Conversation) });
    rt.frame(0.016);
    rt.update(|s, _| super::open(s));
    rt.frame(0.016);
    assert_eq!(rt.state.settings_panel.search.text, "");
    assert_eq!(shown_page(&rt.state), Some(SettingsPageId::App));
}

// case: none (settingsPages.ts on main, 3dd0bca2, pinned) — every page's headings and the words each is also known
// by are Electron's, word for word and in order
#[test]
fn the_index_is_electrons_word_for_word() {
    const PAGES: &str = include_str!("test_data/settings-pages-electron-main-3dd0bca2.ts");
    /// The strings of a TypeScript list, in either quote.
    fn quoted(list: &str) -> Vec<String> {
        let mut found = Vec::new();
        let mut chars = list.chars();
        while let Some(c) = chars.next() {
            if c == '\'' || c == '"' {
                found.push(chars.by_ref().take_while(|d| *d != c).collect());
            }
        }
        found
    }
    let blocks: Vec<&str> = PAGES.split("    id: '").skip(1).collect();
    assert_eq!(blocks.len(), SETTINGS_PAGES.len(), "one page for each of Electron's");
    for (block, page) in blocks.iter().zip(SETTINGS_PAGES) {
        let id = block.split('\'').next().unwrap();
        assert_eq!(id, page.id.as_str(), "the pages are in Electron's order");
        let listed = block.split_once("headings: [").unwrap().1.split_once(']').unwrap().0;
        // The one heading Electron's Appearance has no row for: the face replies are read in.
        let ours: Vec<String> = page.headings.iter().filter(|h| **h != "Reply font").map(|h| (*h).to_owned()).collect();
        assert_eq!(ours, quoted(listed), "{id}: headings");
        let mut words: Vec<(String, Vec<String>)> = Vec::new();
        if let Some(known) = block.split_once("alsoKnownAs: {") {
            for line in known.1.split_once("\n    }").unwrap().0.lines() {
                let line = line.split("//").next().unwrap().trim();
                let Some((heading, list)) = line.split_once(": [") else { continue };
                words.push((heading.trim_matches('\'').to_owned(), quoted(list)));
            }
        }
        words.sort();
        let mut ours: Vec<(String, Vec<String>)> = page
            .also_known_as
            .iter()
            .filter(|(h, _)| *h != "Reply font")
            // Nor the two code fonts Electron does not offer, and Cursor's new name.
            .map(|(h, w)| ((*h).to_owned(), w.iter().filter(|w| !matches!(**w, "jetbrains mono" | "atkinson hyperlegible mono" | "grok build")).map(|w| (*w).to_owned()).collect()))
            .collect();
        ours.sort();
        assert_eq!(ours, words, "{id}: the words each heading is also known by");
    }
}


#[test]
fn a_search_two_headings_answer_lands_on_the_first_of_them() {
    // Screens.tsx `landOn`: `matchedHeadings(page, query)[0]`, the first heading in the page's order that answers.
    let page = crate::settings_pages::page_by_id(SettingsPageId::Appearance);
    let answers = crate::settings_pages::matched_headings(page, "face");
    assert!(answers.len() >= 2, "the fixture needs two answers on one page: {answers:?}");
    let mut rt = window(SettingsPageId::Appearance);
    type_search(&mut rt, "face");
    assert!(below_pane_top(&rt, answers[0]).abs() < 1.0, "{} at the top", answers[0]);
    assert!(below_pane_top(&rt, answers[1]).abs() > 1.0, "not {}", answers[1]);
}

/// Cursor goes by Grok Build now, and the row in Locust keeps the name of the program it runs.
#[test]
fn a_search_for_cursors_new_name_finds_the_agents() {
    let found = SETTINGS_PAGES.iter().filter(|page| !crate::settings_pages::matched_headings(page, "Grok").is_empty()).count();
    assert_eq!(found, 1);
    let mut rt = window(SettingsPageId::Appearance);
    type_search(&mut rt, "Grok");
    assert!(rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some("AI agents & accounts")));
}
