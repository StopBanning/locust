//! The real window's conversation row and Actions button. The Electron referee uses two sibling buttons
//! (Sidebar.tsx:876,911–923,1044–1056); its CSS controls their visibility rather than mounting or tabbing.
use super::*;
use rune::{Env, FontSmoothing, Runtime};

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");
const ROW: &str = "conversation-open-row-actions";
const ACTION: &str = "org-menu-open-row-actions";
const AGE: &str = "conversation-needs-you-row-actions";
const TITLE: &str = "Check the folder";

fn every_window(waiting: bool, already_open: bool, mut check: impl FnMut(&mut Runtime<State>, bool)) {
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    for size in [(1215.0, 800.0), (1900.0, 1000.0)] {
        for dark in [true, false] {
            for smoothing in [FontSmoothing::On, FontSmoothing::Off] {
                let mut s = State::default();
                s.demo = true;
                s.appearance = Some(dark);
                s.layout_pref = "wide".into();
                s.browser.initialized = true;
                s.teammates.push(Teammate { id: "tm_row".into(), name: "Row".into(), role: "Custom".into(),
                    runtime: None, model: None, account: None, busy: false, runs_in: "ask".into(), folder: None });
                let id = "row-actions".to_owned();
                let at = "2026-11-08T21:24:00Z".to_owned();
                s.recent.push(ConversationRow { id: id.clone(), title: TITLE.into(), teammate: "Row".into(),
                    started_by: "native".into(), state: "completed".into(), updated: at.clone() });
                if waiting {
                    s.ledger_summaries.insert(id.clone(), ledger::Summary { mission_id: id.clone(), title: TITLE.into(),
                        created_at: at.clone(), updated: at, waiting_question: Some("Which folder?".into()), ..Default::default() });
                }
                if already_open {
                    s.conversations.insert("tm_row".into(), Conversation {
                        conversation_id: Some(id), turns: vec![("You".into(), TITLE.into())],
                    });
                }
                let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
                fonts.set_font_smoothing(smoothing);
                let mut rt = Runtime::with_text(s, crate::view, size, Env::new(dark, 1.0), fonts);
                rt.on_key = Some(crate::on_key);
                // The conversation and Actions must be reachable even on a Mac with this preference off.
                rt.set_full_keyboard_access(false);
                settle(&mut rt);
                check(&mut rt, dark);
            }
        }
    }
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..6 { rt.frame(0.05); }
}

fn part(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("real window did not draw {key}"))
}

fn shown(rt: &Runtime<State>, key: &str, visible: bool) {
    let opacity = part(rt, key).opacity;
    assert_eq!(opacity, if visible { 1.0 } else { 0.0 }, "{key} opacity (visible = {visible})");
}

fn press_key(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent { key, mods: Default::default() });
    settle(rt);
}

fn tab_to_row(rt: &mut Runtime<State>) {
    for _ in 0..35 {
        press_key(rt, Key::Tab);
        if part(rt, ROW).focused { return; }
    }
    panic!("the real Tab order did not reach the conversation");
}

fn ring(rt: &Runtime<State>, dark: bool) -> bool {
    let row = part(rt, ROW).rect;
    let bounds = [row[0].round() - 4.0, row[1].round() - 4.0, row[2].round() + 8.0, row[3].round() + 8.0];
    let ink = crate::look::tokens(dark).color("focus-ring").premul(1.0);
    rt.instances.iter().any(|i| (i.params[0] - 2.0).abs() < 0.01
        && i.border.iter().zip(ink).all(|(a, b)| (a - b).abs() < 0.001)
        && i.rect.iter().zip(bounds).all(|(a, b)| (a - b).abs() < 1.01))
}

// CSS-only case: shell.css:11378–11394,19938–19941,20081–20089.
#[test]
fn a_selected_conversation_at_rest_shows_its_age_not_its_actions() {
    assert!(SHELL.contains("color: var(--lc-text-muted);\n  opacity: 0;\n  cursor: pointer;"));
    every_window(true, true, |rt, dark| {
        assert_eq!(part(rt, "recent-row-actions").fill, crate::look::tokens(dark).color("bg-selected"));
        shown(rt, ACTION, false);
        shown(rt, AGE, true);
    });
}

// CSS-only case: shell.css:20081–20089, with the age still taking its usual space.
#[test]
fn pointer_hover_swaps_the_age_for_actions_without_moving_the_title() {
    assert!(SHELL.contains(".lc-convrow:hover .lc-conv__age,\n.lc-convrow:focus-within .lc-conv__age {\n  visibility: hidden;"));
    every_window(true, true, |rt, _| {
        let title = part(rt, "conversation-title-row-actions").rect;
        let age = part(rt, AGE).rect;
        let (x, y) = rt.find(ROW).unwrap();
        rt.pointer_move(x, y);
        settle(rt);
        shown(rt, ACTION, true);
        shown(rt, AGE, false);
        assert_eq!(part(rt, AGE).rect, age);
        assert_eq!(part(rt, "conversation-title-row-actions").rect, title);
        let (x, y) = rt.find(ACTION).unwrap();
        rt.pointer_move(x, y);
        settle(rt);
        shown(rt, ACTION, true);
        rt.pointer_leave();
        settle(rt);
        shown(rt, ACTION, false);
        shown(rt, AGE, true);
    });
}

// CSS-only case: Sidebar.tsx:911–923,1044–1056; shell.css:20081–20089; tokens.css:1007–1015.
#[test]
fn tab_reaches_the_row_then_its_actions_keeps_them_visible_and_leaves_them_again() {
    assert!(TOKENS.contains("outline: 2px solid var(--lc-focus-ring);\n  outline-offset: 2px;"));
    every_window(true, true, |rt, dark| {
        tab_to_row(rt);
        let row = part(rt, ROW);
        assert_eq!(row.role, "button");
        assert!(row.focus_visible && ring(rt, dark), "keyboard focus paints the row's 2px outline");
        shown(rt, ACTION, true);
        shown(rt, AGE, false);
        press_key(rt, Key::Tab);
        let action = part(rt, ACTION);
        assert!(action.focused && action.focus_visible, "Actions is the very next tab stop");
        assert_eq!(action.label.as_deref(), Some("Actions for Check the folder"));
        assert_eq!(action.parent, row.parent, "two sibling buttons, not nested controls");
        shown(rt, ACTION, true);
        shown(rt, AGE, false);
        press_key(rt, Key::Tab);
        assert!(!part(rt, ACTION).focused);
        shown(rt, ACTION, false);
        shown(rt, AGE, true);
    });
}

// Code-only case: Sidebar.tsx:912–922 -> App.tsx:9417–9423,7546–7627. Opening does not focus the textarea.
#[test]
fn clicking_a_conversation_leaves_focus_on_the_row_not_the_composer() {
    every_window(false, false, |rt, dark| {
        let (x, y) = rt.find(ROW).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(rt);
        assert_eq!(rt.state.conversations["tm_row"].conversation_id.as_deref(), Some("row-actions"));
        rt.pointer_leave();
        settle(rt);
        let row = part(rt, ROW);
        assert!(row.focused && !row.focus_visible && !ring(rt, dark));
        assert!(!part(rt, "composer").focused, "the row's click never moves focus into the draft");
        shown(rt, ACTION, true);
    });
}

// Code-only case: the native HTML button at Sidebar.tsx:1044–1056.
#[test]
fn enter_on_the_actions_button_opens_its_menu_without_reopening_the_thread() {
    every_window(false, false, |rt, _| {
        tab_to_row(rt);
        press_key(rt, Key::Tab);
        assert!(part(rt, ACTION).focused);
        press_key(rt, Key::Enter);
        assert_eq!(rt.state.org_menu_id.as_deref(), Some("row-actions"));
        assert!(rt.state.conversations.get("tm_row").is_none_or(|c| c.conversation_id.is_none()));
    });
}

// Code-only case: Sidebar.tsx:918–922,1049–1052. The row and Actions have separate handlers.
#[test]
fn the_keyboard_opens_the_row_and_the_pointer_opens_only_its_actions_menu() {
    every_window(false, false, |rt, _| {
        tab_to_row(rt);
        press_key(rt, Key::Enter);
        assert_eq!(rt.state.conversations["tm_row"].conversation_id.as_deref(), Some("row-actions"));
        assert!(part(rt, ROW).focused);
        assert!(!part(rt, "composer").focused);
        let (x, y) = rt.find(ACTION).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(rt);
        assert_eq!(rt.state.org_menu_id.as_deref(), Some("row-actions"));
        assert!(part(rt, ACTION).focused);
        let (x, y) = rt.find(ROW).unwrap();
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        settle(rt);
        assert!(rt.state.org_menu_id.is_none());
        assert_eq!(rt.state.row_menu.as_ref().unwrap().target, "row-actions");
    });
}

// Native rule (sidebar.rs enter_on_conversation_button): a held Enter's auto-repeats and a modified Enter
// (Cmd/Ctrl/Shift+Enter belong to app shortcuts) do not open the row; one plain Enter does.
#[test]
fn only_a_plain_first_enter_opens_the_row_not_a_held_or_modified_one() {
    every_window(false, false, |rt, _| {
        tab_to_row(rt);
        rt.repeat_key(KeyEvent { key: Key::Enter, mods: Default::default() });
        settle(rt);
        assert!(rt.state.conversations.get("tm_row").is_none(), "a held Enter's repeat opened the row");
        rt.key(KeyEvent { key: Key::Enter, mods: rune::Mods { shift: true, ..Default::default() } });
        settle(rt);
        assert!(rt.state.conversations.get("tm_row").is_none(), "Shift+Enter opened the row");
        press_key(rt, Key::Enter);
        assert_eq!(rt.state.conversations["tm_row"].conversation_id.as_deref(), Some("row-actions"));
    });
}

// Sidebar.tsx:911–923: the row is a <button> whose accessible name is the conversation's title.
#[test]
fn the_row_button_reads_as_its_conversation_title() {
    every_window(false, false, |rt, _| {
        let row = part(rt, ROW);
        assert_eq!(row.label.as_deref(), Some(TITLE));
    });
}
