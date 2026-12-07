//! The real window's conversation row and Actions button. The Electron referee uses two sibling buttons
//! (Sidebar.tsx:901–913,1024–1036); its CSS controls visibility. The motion review keeps a single Tab stop.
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

fn ring_for(rt: &Runtime<State>, key: &str, dark: bool) -> bool {
    let row = part(rt, key).rect;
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

// CSS-only case: shell.css:20190–20198, with the age still taking its usual space.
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

// case: M8 single Tab stop, retaining sibling buttons and the focus ring (Sidebar.tsx:901–913,1024–1036; shell.css:20190–20198).
#[test]
fn tab_visits_each_conversation_only_once_and_the_row_still_shows_actions() {
    assert!(TOKENS.contains("outline: 2px solid var(--lc-focus-ring);\n  outline-offset: 2px;"));
    every_window(true, true, |rt, dark| {
        tab_to_row(rt);
        let row = part(rt, ROW);
        assert_eq!(row.role, "button");
        assert!(row.focus_visible && ring_for(rt, ROW, dark), "keyboard focus paints the row's 2px outline");
        shown(rt, ACTION, true);
        shown(rt, AGE, false);
        let action = part(rt, ACTION);
        assert_eq!(action.label.as_deref(), Some("Actions for Check the folder"));
        assert_eq!(action.parent, row.parent, "two sibling buttons, not nested controls");
        shown(rt, ACTION, true);
        shown(rt, AGE, false);
        press_key(rt, Key::Tab);
        assert!(!part(rt, ACTION).focused, "Tab bypasses the Actions button while leaving the row");
        assert!(!part(rt, ROW).focused);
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
        assert!(row.focused && !row.focus_visible && !ring_for(rt, ROW, dark));
        assert!(!part(rt, "composer").focused, "the row's click never moves focus into the draft");
        shown(rt, ACTION, true);
    });
}

// case: M8 reaches the same Actions through Shift+F10 or Menu (Sidebar.tsx:1024–1036).
#[test]
fn keyboard_reaches_actions_without_reopening_the_thread() {
    every_window(false, false, |rt, _| {
        tab_to_row(rt);
        rt.key(KeyEvent { key: Key::Function(10), mods: rune::Mods { shift: true, ..Default::default() } });
        settle(rt);
        assert_eq!(rt.state.org_menu_id.as_deref(), Some("row-actions"));
        assert!(rt.state.conversations.get("tm_row").is_none_or(|c| c.conversation_id.is_none()));
        press_key(rt, Key::Escape);
        assert!(rt.state.org_menu_id.is_none());
        assert!(part(rt, ROW).focused);
        press_key(rt, Key::ContextMenu);
        assert_eq!(rt.state.org_menu_id.as_deref(), Some("row-actions"));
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


// case: M8 puts the first Tab in the message box (Composer.tsx:2240–2251) and skips the logo.
#[test]
fn first_tab_starts_in_the_message_box_and_the_logo_is_not_a_tab_stop() {
    every_window(false, false, |rt, dark| {
        rt.update(|s, _| crate::scenes::empty_scene(s));
        rt.set_full_keyboard_access(true);
        settle(rt);
        press_key(rt, Key::Tab);
        assert!(part(rt, "composer").focused, "the first Tab is the message box, not the title bar");
        // The textarea has no outline (shell.css:8781); composer_box_outline_tests
        // cover the surrounding box's focus edge and glow (shell.css:8723–8742).
        assert!(!ring_for(rt, "composer", dark), "no second outline on the text field");
        let mut add_before_search = false;
        for _ in 0..70 {
            press_key(rt, Key::Tab);
            assert!(!part(rt, "sidebar-home-button").focused, "the Home logo is not a Tab stop");
            if part(rt, "sidebar-add-button").focused { add_before_search = true; }
            if part(rt, "sidebar-search").focused {
                assert!(add_before_search, "Add stays immediately before search in the sidebar order");
            }
            if part(rt, "composer").focused {
                assert!(add_before_search, "Add remains reachable from the keyboard");
                return;
            }
        }
        panic!("the focus cycle did not return to the message box");
    });
}

// case: M8 arrows move within the drawn conversation list without opening a conversation.
#[test]
fn conversation_arrows_follow_drawn_order_and_stop_at_the_ends() {
    every_window(false, false, |rt, _| {
        rt.update(|s, _| s.recent.push(ConversationRow {
            id: "other-row".into(), title: "Another thread".into(), teammate: "Row".into(),
            started_by: "native".into(), state: "completed".into(), updated: "2026-11-07T21:24:00Z".into(),
        }));
        settle(rt);
        let other = "conversation-open-other-row";
        let [first, second] = if part(rt, ROW).rect[1] < part(rt, other).rect[1] { [ROW, other] } else { [other, ROW] };
        let bounds = part(rt, second).rect;
        for _ in 0..35 {
            if part(rt, first).focused { break; }
            press_key(rt, Key::Tab);
        }
        assert!(part(rt, first).focused);
        press_key(rt, Key::Up);
        assert!(part(rt, first).focused, "Up must not wrap at the first row");
        press_key(rt, Key::Down);
        assert!(part(rt, second).focused, "Down reaches the next conversation, not Actions");
        assert_eq!(part(rt, second).rect, bounds, "a visible row never shifts under focus");
        assert!(rt.state.conversations.get("tm_row").is_none_or(|c| c.conversation_id.is_none()));
        press_key(rt, Key::Down);
        assert!(part(rt, second).focused, "Down must not wrap at the last row");
        press_key(rt, Key::Up);
        assert!(part(rt, first).focused);
        assert!(!rt.frame(1.0 / 60.0), "the settled keyboard focus shouldn't request frames");
    });
}
