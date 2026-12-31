//! A SELECT MOVES, THEN CHOOSES (`a-select-moves-and-chooses-by-the-keyboard.test.tsx`) and 1-9 PICKS A ROW IN AN OPEN
//! MENU (`menuDigit.test.ts`), pressed in the whole window: the sidebar's Conversation source select (Sidebar.tsx's
//! `<Select>`) and the message box's Permission mode menu (Composer.tsx). Electron's own tables are in
//! `look/select_keys.rs`.
use super::*;
use crate::conversation_list::ConversationSource;
use rune::{Env, Mods, Runtime};

const TRIGGER: &str = "sidebar-source-trigger";

fn window() -> Runtime<State> {
    // No organization policy, on this test's thread alone: another test may set one for the whole process meanwhile,
    // and the mode menu reads it.
    locust_core::org_policy::use_policy_on_this_thread(Some(locust_core::org_policy::PolicyState {
        path: "/test/policy.json".into(),
        present: false,
        policy: Default::default(),
        error: None,
    }));
    let mut s = State::default();
    // Narrowed to "Started here", so the sidebar offers the select (Sidebar.tsx shows it while it narrows).
    s.sidebar_source = ConversationSource::Person;
    let mate = Teammate {
        id: "tm".into(),
        name: "Codec".into(),
        role: "Custom".into(),
        model: None,
        runtime: Some("claude".into()),
        folder: None,
        runs_in: "ask".into(),
        account: None,
        busy: false,
    };
    s.teammates.push(mate);
    s.conversations.insert("tm".into(), Default::default());
    let mut rt = Runtime::new(s, crate::view, (1400.0, 900.0), Env::new(true, 1.0));
    // The window's own keys, as `main` hands them to the app.
    rt.on_key = Some(crate::on_key);
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..6 {
        rt.frame(0.05);
    }
}

fn press_with(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    settle(rt);
    rt.key(KeyEvent { key, mods });
    settle(rt);
}

fn press(rt: &mut Runtime<State>, key: Key) {
    press_with(rt, key, Mods::default());
}

fn typed(rt: &mut Runtime<State>, what: &str) {
    press(rt, Key::Text(what.into()));
}

fn focused(rt: &Runtime<State>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.focused).map(|e| e.key.unwrap_or(e.path))
}

/// Tab to the closed select, as a person would.
fn tab_to_the_select(rt: &mut Runtime<State>) {
    for _ in 0..200 {
        if focused(rt).as_deref() == Some(TRIGGER) {
            return;
        }
        press(rt, Key::Tab);
    }
    panic!("Tab never reached the source select; last focus {:?}", focused(rt));
}

/// (open, highlighted row, chosen source)
fn now(rt: &Runtime<State>) -> (bool, i64, ConversationSource) {
    (rt.state.sidebar_source_open, rt.state.sidebar_source_active, rt.state.sidebar_source)
}

const ALL: ConversationSource = ConversationSource::All;
const PERSON: ConversationSource = ConversationSource::Person;
const APP: ConversationSource = ConversationSource::App;

#[test]
fn the_sidebar_select_opens_on_the_chosen_row_and_arrows_move_without_choosing() {
    // case: opens on the chosen row, and arrows move without choosing
    let mut rt = window();
    tab_to_the_select(&mut rt);
    press(&mut rt, Key::Enter);
    assert_eq!(now(&rt), (true, 1, PERSON), "Enter opens on the chosen row");
    assert!(rt.find("sidebar-source-content").is_some(), "the list is drawn");
    press(&mut rt, Key::Down);
    assert_eq!(now(&rt), (true, 2, PERSON), "Down moves, chooses nothing");
    press(&mut rt, Key::Down);
    assert_eq!(now(&rt).1, 2, "and stops at the end");
    press(&mut rt, Key::Up);
    press(&mut rt, Key::Up);
    press(&mut rt, Key::Up);
    assert_eq!(now(&rt), (true, 0, PERSON), "Up stops at the top");
    press(&mut rt, Key::End);
    assert_eq!(now(&rt), (true, 2, PERSON));
    press(&mut rt, Key::Home);
    assert_eq!(now(&rt), (true, 0, PERSON));
    typed(&mut rt, "9");
    assert_eq!(now(&rt), (true, 0, PERSON), "a digit past the rows chooses nothing");
    typed(&mut rt, "3");
    assert_eq!(now(&rt), (false, 2, APP), "3 chooses the third row and closes");
    // Opened by the pointer, it opens on the chosen row too: Down from Via apps stays on Via apps, the last row.
    rt.update(|s, _| s.sidebar_source = PERSON);
    settle(&mut rt);
    let (x, y) = rt.find(TRIGGER).expect("the select is drawn");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(now(&rt), (true, 1, PERSON), "a click opens on the chosen row");
    press(&mut rt, Key::Down);
    assert_eq!(now(&rt), (true, 2, PERSON), "and Down moves on from there");
}

#[test]
fn the_sidebar_select_chooses_the_highlight_with_enter_or_space_and_escape_leaves_the_value() {
    // case: chooses the highlight with Enter or Space, and Escape leaves the value
    let mut rt = window();
    tab_to_the_select(&mut rt);
    press(&mut rt, Key::Enter);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Escape);
    assert_eq!(now(&rt), (false, 1, PERSON), "Escape closes and leaves the value");
    tab_to_the_select(&mut rt);
    press(&mut rt, Key::Enter);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Tab);
    assert_eq!((now(&rt).0, now(&rt).2), (false, PERSON), "Tab closes and leaves the value");
    tab_to_the_select(&mut rt);
    press(&mut rt, Key::Down);
    assert_eq!(now(&rt), (true, 2, PERSON), "Down on the closed select opens it on the next row");
    press(&mut rt, Key::Enter);
    assert_eq!(now(&rt), (false, 2, APP), "Enter chooses the highlight");
    tab_to_the_select(&mut rt);
    press(&mut rt, Key::Enter);
    press(&mut rt, Key::Home);
    typed(&mut rt, " ");
    assert_eq!(now(&rt), (false, 0, ALL), "Space chooses the highlight");
}

#[test]
fn the_sidebar_select_jumps_by_a_letter_and_leaves_a_chord_alone() {
    // case: skips a disabled row, and a letter jumps, then the same letter walks
    let mut rt = window();
    tab_to_the_select(&mut rt);
    press(&mut rt, Key::Enter);
    typed(&mut rt, "v");
    assert_eq!(now(&rt), (true, 2, PERSON), "v jumps to Via apps without choosing");
    typed(&mut rt, "z");
    assert_eq!(now(&rt), (true, 2, PERSON), "a letter nothing starts with stays");
    press(&mut rt, Key::Escape);
    tab_to_the_select(&mut rt);
    press_with(&mut rt, Key::Text("a".into()), Mods { ctrl: true, ..Default::default() });
    assert_eq!(now(&rt), (false, 1, PERSON), "a chord is left to the window");
    // This select has no row that cannot be chosen; the skip is Electron's table in `look/select_keys.rs`.
}

#[test]
fn the_sidebar_select_is_a_combobox_whose_list_names_the_chosen_row() {
    // case: is a combobox whose list names the chosen row, a description, and a disabled row
    let mut rt = window();
    let trigger = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(TRIGGER)).expect("the select is drawn");
    assert_eq!(trigger.role, "combobox");
    assert_eq!(trigger.label.as_deref(), Some("Conversation source"));
    assert_eq!(trigger.expanded, Some(false));
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Started here")), "the chosen row's words show");
    tab_to_the_select(&mut rt);
    press(&mut rt, Key::Enter);
    let all = rt.elements();
    let trigger = all.iter().find(|e| e.key.as_deref() == Some(TRIGGER)).unwrap();
    assert_eq!(trigger.expanded, Some(true));
    let list = all.iter().find(|e| e.role == "listbox").expect("a listbox");
    assert_eq!(list.label.as_deref(), Some("Conversation source"));
    let chosen: Vec<_> = all.iter().filter(|e| e.role == "option" && e.item_selected).filter_map(|e| e.label.clone()).collect();
    assert_eq!(chosen, vec!["Started here".to_owned()], "the list names the chosen row");
}

#[test]
fn draws_a_disabled_control_as_a_disabled_combobox() {
    // case: draws a disabled control as a disabled combobox
    fn view(_: &bool, _: &mut Cx<bool>) -> El {
        let l = crate::look::controls::Look::new(true);
        let field = rune_kit::Select::new("hours", &["4 hours"])
            .label("Hours between runs")
            .current(Some("4 hours"))
            .disabled(true)
            .build(&l.k, &mut Vec::new());
        col().size(400.0, 200.0).child(field)
    }
    let mut rt = Runtime::new(false, view, (400.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let all = rt.elements();
    let combo = all.iter().find(|e| e.role == "combobox").expect("a combobox");
    assert!(!combo.focusable, "a disabled select takes no focus");
    assert!(combo.inert || !combo.focusable);
    assert!(all.iter().any(|e| e.text.as_deref() == Some("4 hours")), "it still says its value");
    // Taking no focus is not the same as being said to be disabled: a screen reader that reaches it by reading the
    // window has to hear that it cannot be changed, as Electron's disabled combobox says.
    let tree = rt.accessibility_tree();
    let (_, node) = tree.nodes.iter().find(|(_, n)| n.role() == rune::accesskit::Role::ComboBox).expect("the combobox is in the accessibility tree");
    assert!(node.is_disabled(), "the disabled select is announced as disabled");
}

// ---- 1-9 in an open menu (menuDigit.test.ts), on the Permission mode menu ---------------------------------------

fn mode_menu_open(rt: &mut Runtime<State>) {
    rt.update(|s, _| {
        s.draft.focused = false;
        s.mode_menu = true;
    });
    settle(rt);
    assert!(rt.find("mode-menu").is_some(), "the mode menu is open");
}

#[test]
fn thread_view_mode_menu_counts_from_the_top_1_through_9() {
    // case: counts from the top, 1 through 9
    let mut rt = window();
    mode_menu_open(&mut rt);
    typed(&mut rt, "3");
    assert_eq!(rt.state.composer_mode.as_deref(), Some("plan"), "3 is the third row: Plan");
    assert!(!rt.state.mode_menu, "choosing closes the menu");
    mode_menu_open(&mut rt);
    typed(&mut rt, "1");
    assert_eq!(rt.state.composer_mode.as_deref(), Some("ask"), "1 is the top row");
    mode_menu_open(&mut rt);
    typed(&mut rt, "0");
    typed(&mut rt, "9");
    assert_eq!(rt.state.composer_mode.as_deref(), Some("ask"), "0, and a row past the end, choose nothing");
    assert!(rt.state.mode_menu, "and leave the menu open");
}

#[test]
fn thread_view_mode_menu_leaves_a_digit_alone_in_a_search_box_and_leaves_chords_alone() {
    // case: leaves a digit alone in a search box, and leaves chords alone
    let mut rt = window();
    mode_menu_open(&mut rt);
    for mods in [Mods { ctrl: true, ..Default::default() }, Mods { shift: true, ..Default::default() }, Mods { alt: true, ..Default::default() }] {
        press_with(&mut rt, Key::Text("2".into()), mods);
        assert_eq!(rt.state.composer_mode, None, "{mods:?}: a chord picks nothing");
        assert!(rt.state.mode_menu, "{mods:?}: and the menu stays");
    }
    // The message box has the keyboard: the digit is typed there, and the mode stays.
    rt.update(|s, _| s.draft.focused = true);
    settle(&mut rt);
    typed(&mut rt, "2");
    assert_eq!(rt.state.composer_mode, None, "a digit typed into the box picks nothing");
    assert!(rt.state.draft.text.contains('2'), "it is typed: {:?}", rt.state.draft.text);
}

#[test]
fn thread_view_mode_menu_digit_counts_only_the_rows_that_can_be_chosen() {
    // Cursor Agent cannot stop and ask, so Approve each is greyed: 4 is Auto, the fourth row that can be chosen.
    let mut rt = window();
    rt.update(|s, _| s.teammates[0].runtime = Some("cursor".into()));
    mode_menu_open(&mut rt);
    typed(&mut rt, "4");
    assert_eq!(rt.state.composer_mode.as_deref(), Some("auto"));
}

// Job259 A01: a real offscreen walk of the mode chip skipped every visible
// radio on Tab (held separately), and Escape from the composer blurred it
// without closing the menu. These mounted witnesses never start a turn.
#[inline(never)]
fn job259_mode_state(runtime: &str, mode: &str) -> State {
    locust_core::org_policy::use_policy_on_this_thread(Some(locust_core::org_policy::PolicyState {
        path: "/test/policy.json".into(),
        present: false,
        policy: Default::default(),
        error: None,
    }));
    let mut s = State::default();
    s.teammates.push(Teammate {
        id: "tm".into(),
        name: "Fixture".into(),
        role: "Custom".into(),
        model: None,
        runtime: Some(runtime.into()),
        folder: None,
        runs_in: mode.into(),
        account: None,
        busy: false,
    });
    s.conversations.insert("tm".into(), Default::default());
    s.browser.initialized = true;
    s
}

#[inline(never)]
fn job259_mode_window(runtime: &str, mode: &str) -> Box<Runtime<State>> {
    let mut rt = Box::new(Runtime::new(
        job259_mode_state(runtime, mode), crate::view, (1240.0, 860.0), Env::new(true, 1.0),
    ));
    rt.on_key = Some(crate::on_key);
    rt.set_tab_visits_controls(true);
    settle(&mut rt);
    rt
}

fn job259_press_keyed(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

// Composer.tsx:2546–2547: the selected row's check is not just its painted
// glyph; assistive technology must receive the selected state.
#[test]
fn job259_a01_permission_radio_reports_selected_and_unselected_before_and_after_ask() {
    use rune::accesskit::{Role, Toggled};
    let mut rt = job259_mode_window("claude", "plan");
    let check = |rt: &Runtime<State>, key: &str, want| {
        let tree = rt.accessibility_tree();
        let (_, row) = tree.nodes.iter().find(|(_, n)| n.author_id() == Some(key))
            .unwrap_or_else(|| panic!("mode radio not exposed: {key}"));
        assert_eq!(row.role(), Role::MenuItemRadio);
        assert_eq!(row.toggled(), Some(want), "{key} selection is not spoken");
    };
    job259_press_keyed(&mut rt, "mode-chip");
    check(&rt, "mode-plan", Toggled::True);
    check(&rt, "mode-ask", Toggled::False);
    job259_press_keyed(&mut rt, "mode-ask");
    assert!(!rt.state.mode_menu);
    job259_press_keyed(&mut rt, "mode-chip");
    check(&rt, "mode-ask", Toggled::True);
    check(&rt, "mode-plan", Toggled::False);
    assert!(rt.state.flight.is_none() && rt.state.conversations["tm"].turns.is_empty());
}

// Composer.tsx:831–833, useDismissOnOutsidePress.ts:34–38,66: Escape
// dismisses the open menu even while the box has the keyboard. Do not send
// or stop, change the draft, or choose a mode in order to dismiss it.
#[test]
fn job259_a01_escape_closes_permission_menu_without_blurring_or_editing_the_composer() {
    let mut rt = job259_mode_window("claude", "ask");
    job259_press_keyed(&mut rt, "composer");
    typed(&mut rt, "unsent");
    assert_eq!(focused(&rt).as_deref(), Some("composer"));
    press_with(&mut rt, Key::Command('m'), Mods { cmd: true, shift: true, ..Default::default() });
    assert!(rt.state.mode_menu && rt.find("mode-menu").is_some());
    assert_eq!(focused(&rt).as_deref(), Some("composer"), "the opening chord leaves the draft focused");
    // A composition gets first refusal of Escape, before the open menu.
    rt.ime(rune::Ime::Preedit("marked".into(), Some((6, 6))));
    settle(&mut rt);
    press(&mut rt, Key::Escape);
    assert!(rt.state.mode_menu);
    assert_eq!(focused(&rt).as_deref(), Some("composer"));
    assert_eq!(rt.state.draft.text, "unsent");
    rt.ime(rune::Ime::Preedit(String::new(), None));
    settle(&mut rt);
    press(&mut rt, Key::Escape);
    assert!(!rt.state.mode_menu && rt.find("mode-menu").is_none(), "Escape dismisses the open permission menu");
    assert_eq!(focused(&rt).as_deref(), Some("composer"), "the draft does not lose the keyboard");
    assert_eq!(rt.state.draft.text, "unsent");
    assert!(rt.state.composer_mode.is_none());
    assert!(rt.state.flight.is_none() && rt.state.conversations["tm"].turns.is_empty());
    // A bare Escape still belongs to the focused editor, just as before.
    press(&mut rt, Key::Escape);
    assert_ne!(focused(&rt).as_deref(), Some("composer"));
    assert_eq!(rt.state.draft.text, "unsent");
}
