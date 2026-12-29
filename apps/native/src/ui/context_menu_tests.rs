//! a-context-menu-stays-in-the-window.test.tsx, "what a menu draws", drawn headless; and the menu opened by a real
//! right-click on a sidebar row, placed by `place_menu` in the window it is in.
use super::*;
use rune::{Env, Key, Runtime};

const VIEW: (f32, f32) = (1477.0, 920.0);

/// The Electron test's five rows, at (10, 10), titled for what was clicked.
fn electron_items() -> Vec<Item> {
    vec![
        Item::new("Open", "open").key('o'),
        Item::new("Rename", "rename").key('r'),
        Item::new("Move to group", "").divided().list(vec![Item::new("Work", "group:g_work").checked(true)]),
        Item::new("Assign to", "")
            .refused(Some("Wait for the run to finish before handing it over."))
            .list(vec![Item::new("Yurt", "assign:yurt")]),
        Item::new("Delete", "delete").key('d').divided().danger("Delete for good?"),
    ]
}

fn drawn() -> Runtime<State> {
    let mut s = State::default();
    s.row_menu = Some(MenuState {
        x: 10.0,
        y: 10.0,
        title: "Say hello to my friend Kevin".into(),
        target: "m_kevin".into(),
        anchor: None,
        items: electron_items(),
        armed: None,
        open_sub: None,
        ..Default::default()
    });
    let mut rt = Runtime::new(
        s,
        |s, cx| {
            let measured = cx.layout("row-menu").map(|r| (r[2], r[3]));
            col().w_full().h_full().children(view(s, &Palette::new(true), VIEW, measured))
        },
        VIEW,
        Env::new(true, 1.0),
    );
    for _ in 0..3 {
        rt.frame(0.016);
    }
    rt
}

fn element(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no element {key}"))
}

fn has(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element {key} on screen"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
}

fn type_key(rt: &mut Runtime<State>, c: &str) {
    rt.key(Key::Text(c.into()).into());
    rt.frame(0.016);
}

#[test]
fn has_no_title_bar_what_was_clicked_is_the_menus_name() {
    let rt = drawn();
    let menu = element(&rt, "row-menu");
    assert_eq!(menu.role, "menu");
    assert_eq!(menu.label.as_deref(), Some("Say hello to my friend Kevin"));
    assert!(
        !rt.elements().iter().any(|e| e.text.as_deref() == Some("Say hello to my friend Kevin")),
        "the title is the menu's name, never drawn as a bar"
    );
}

#[test]
fn shows_each_rows_key_at_its_end() {
    let rt = drawn();
    for (row, key) in [("open", "O"), ("delete", "D")] {
        let shown = element(&rt, &format!("row-menu-item-{row}-key"));
        assert_eq!(shown.text.as_deref(), Some(key));
        let label = element(&rt, &format!("row-menu-item-{row}-label"));
        let item = element(&rt, &format!("row-menu-item-{row}"));
        assert!(shown.rect[0] > label.rect[0] + label.rect[2] - 0.5, "{row}: the key sits after the label");
        assert!(shown.rect[0] + shown.rect[2] > item.rect[0] + item.rect[2] - 16.0, "{row}: the key sits at the row's end");
    }
}

#[test]
fn draws_a_hairline_between_kinds_of_action_and_red_for_the_one_that_deletes() {
    let rt = drawn();
    let separators = rt.elements().into_iter().filter(|e| e.role == "separator" && !e.exiting).count();
    assert_eq!(separators, 2);
    let l = crate::look::controls::Look::new(true);
    assert_eq!(element(&rt, "row-menu-item-delete-label").text_color, Some(l.c("red-text")));
    assert_ne!(element(&rt, "row-menu-item-open-label").text_color, Some(l.c("red-text")));
}

#[test]
fn puts_a_list_behind_one_row_and_says_why_when_it_cannot_open() {
    let rt = drawn();
    let moving = element(&rt, "row-menu-item-move-to-group");
    assert_eq!(moving.expanded, Some(false), "a row with a list behind it says it can open");
    assert_eq!(element(&rt, "row-menu-item-move-to-group-more").text.as_deref(), Some("›"));
    // A list that cannot be used now is a greyed row with its reason, not an arrow into a list that would refuse.
    let assign = element(&rt, "row-menu-item-assign-to");
    assert!(!assign.focusable, "refused, it cannot be chosen");
    assert_eq!(assign.expanded, None);
    assert!(!has(&rt, "row-menu-item-assign-to-more"));
    assert_eq!(
        element(&rt, "row-menu-item-assign-to-why").text.as_deref(),
        Some("Wait for the run to finish before handing it over.")
    );
}

#[test]
fn a_letter_chooses_its_row_and_delete_asks_in_place_before_it_acts() {
    let mut rt = drawn();
    press(&mut rt, "row-menu-item-rename-label");
    // Rename ran (against no data folder it says so) and the menu closed.
    assert!(rt.state.row_menu.is_none());

    let mut rt = drawn();
    type_key(&mut rt, "d");
    assert_eq!(rt.state.row_menu.as_ref().and_then(|m| m.armed.as_deref()), Some("Delete"));
    assert_eq!(element(&rt, "row-menu-item-delete-label").text.as_deref(), Some("Delete for good?"));
    type_key(&mut rt, "D");
    assert!(rt.state.row_menu.is_none(), "the second press acts and closes the menu");
    assert_eq!(rt.state.status, "No native data folder for conversation organization.");
}

#[test]
fn a_list_opens_from_its_row_and_its_entry_is_chosen_there() {
    let mut rt = drawn();
    press(&mut rt, "row-menu-item-move-to-group");
    assert_eq!(rt.state.row_menu.as_ref().and_then(|m| m.open_sub.as_deref()), Some("Move to group"));
    let sub = element(&rt, "row-menu-sub-move-to-group");
    let menu = element(&rt, "row-menu");
    assert!(sub.rect[0] >= menu.rect[0] + menu.rect[2] - 2.0, "the list opens to the right of its row");
    assert!(has(&rt, "row-menu-tick-work"), "the tick says which one it is already in");
    press(&mut rt, "row-menu-sub-item-work");
    assert!(rt.state.row_menu.is_none());
}

/// HANDOFF-lockup-1 row 5 (review leftover): a submenu is its own panel, set apart from the menu by a hairline, as
/// shell.css's `.lc-context__sub` draws it: border 1px var(--lc-border-strong), background var(--lc-bg-raised-2),
/// overlapping the menu by a pixel (left: calc(100% - 1px)).
#[test]
fn a_submenu_is_set_apart_from_its_menu_by_a_hairline() {
    let mut rt = drawn();
    press(&mut rt, "row-menu-item-move-to-group");
    let sub = element(&rt, "row-menu-sub-move-to-group");
    let menu = element(&rt, "row-menu");
    assert!((sub.rect[0] - (menu.rect[0] + menu.rect[2] - 1.0)).abs() < 0.5, "a pixel over the menu's edge: sub {:?} menu {:?}", sub.rect, menu.rect);
    let l = crate::look::controls::Look::new(true);
    assert_eq!(SUB_EDGE.with(|c| c.get()), Some((1.0, l.c("border-strong"))), "border: 1px solid var(--lc-border-strong)");
    assert_eq!(sub.fill, color("#1b1e1f"), "background: var(--lc-bg-raised-2), tokens.css's dark value");
    // Changed in round 24: `.lc-context` is `background: var(--lc-bg-raised-2)` too (shell.css:16007-16018 at 3f8b2e0b2),
    // the same ground as `.lc-context__sub` (shell.css:20893), so the list is not a step apart from its menu.
    assert_eq!(sub.fill, menu.fill, "the list sits on the menu's own ground, bg-raised-2 (shell.css:16007, :20893)");
    assert_eq!(sub.radius, 8.0, "border-radius: 8px");
}

#[test]
fn escape_or_a_press_anywhere_else_closes_it() {
    let mut rt = drawn();
    rt.key(Key::Escape.into());
    rt.frame(0.016);
    assert!(rt.state.row_menu.is_none());

    let mut rt = drawn();
    rt.pointer_down(900.0, 700.0);
    rt.pointer_up(900.0, 700.0);
    rt.frame(0.016);
    assert!(rt.state.row_menu.is_none());
}

/// The window, wide enough for the full sidebar (1199 points or less draws the rail), with one conversation in it.
fn window(size: (f32, f32)) -> Runtime<State> {
    let mut s = State::default();
    s.demo = true;
    s.teammates.push(Teammate { id: "tm_wren".into(), name: "Wren".into(), role: "Custom".into(), runtime: None, model: None, account: None, busy: false, runs_in: "ask".into(), folder: None });
    s.recent = vec![ConversationRow {
        id: "m_kevin".into(),
        teammate: "Wren".into(),
        title: "Say hello to my friend Kevin".into(),
        started_by: "native".into(),
        state: "completed".into(),
        updated: "2026-11-18T10:00:00Z".into(),
    }];
    let mut rt = Runtime::new(s, crate::view, size, Env::new(true, 1.0));
    for _ in 0..10 {
        rt.frame(0.05);
    }
    rt
}

fn right_click(rt: &mut Runtime<State>, x: f32, y: f32) {
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    for _ in 0..10 {
        rt.frame(0.05);
    }
}

#[test]
fn a_right_click_on_a_conversation_opens_its_menu_at_the_pointer() {
    let mut rt = window((1400.0, 780.0));
    let (x, y) = rt.find("recent-m_kevin").expect("the conversation's row");
    right_click(&mut rt, x, y);
    let menu = rt.state.row_menu.as_ref().expect("the menu opened");
    assert_eq!(menu.title, "Say hello to my friend Kevin");
    assert_eq!(menu.target, "m_kevin");
    let ([left, top, _, _], _) = rt.presented("row-menu").expect("the menu is drawn");
    assert_eq!((left, top), (x, y), "it fits there, so it opens at the pointer");
    assert!(has(&rt, "row-menu-item-open-key"));
}

// ContextMenu.tsx:247–258: one double-click only arms Delete; a
// distinct later press acts. The real context menu and action are mounted.
#[test]
fn a_double_click_on_conversation_delete_only_arms_it() {
    let mut rt = window((1400.0, 780.0));
    let (x, y) = rt.find("recent-m_kevin").unwrap();
    right_click(&mut rt, x, y);
    let status = rt.state.status.clone();
    press(&mut rt, "row-menu-item-delete");
    press(&mut rt, "row-menu-item-delete");
    assert_eq!(rt.state.row_menu.as_ref().and_then(|menu| menu.armed.as_deref()), Some("Delete"));
    assert_eq!(element(&rt, "row-menu-item-delete-label").text.as_deref(), Some("Delete for good?"));
    assert_eq!(rt.state.status, status, "the destructive action was not called");
    assert!(has(&rt, "recent-m_kevin"));
    for _ in 0..16 { rt.frame(0.05); }
    press(&mut rt, "row-menu-item-delete");
    assert!(rt.state.row_menu.is_none());
    assert_eq!(rt.state.status, "No native data folder for conversation organization.");
}

#[test]
fn a_menu_opened_low_in_a_short_window_stays_inside_it() {
    let mut rt = window((1400.0, 440.0));
    let row = element(&rt, "recent-m_kevin");
    let (x, y) = (row.visible[0] + 20.0, row.visible[1] + 4.0);
    right_click(&mut rt, x, y);
    let ([left, top, w, h], _) = rt.presented("row-menu").expect("the menu is drawn");
    let ([bx, by, bw, bh], _) = rt.presented("app-body").expect("the window body");
    let win = (bx + bw, by + bh);
    assert_eq!((left, top), place_menu((x, y), (w, h), win));
    assert!(top + h <= win.1 - 8.0 + 0.5, "all of it inside the window: {top} + {h} in {}", win.1);
    assert!(top >= 8.0 - 0.5);
}

// ContextMenu.tsx:381 keys a menu's rows by their whole labels: "Ask Юлия" and "Ask 晓明" are two rows, though what is left
// of each in plain Latin letters is the same. A row whose name is Latin keeps the key it always had.
#[test]
fn the_tidy_menus_rows_for_two_non_latin_names_are_two_rows() {
    let mut s = State::default();
    s.teammates = [("tm_1", "Юлия"), ("tm_2", "晓明"), ("tm_3", "Wren")].into_iter().map(|(id, name)| Teammate {
        id: id.into(), name: name.into(), role: "Custom".into(), runtime: None, model: None, account: None,
        busy: false, runs_in: "local".into(), folder: None,
    }).collect();
    toggle_tidy_menu(&mut s, "memory-tidy", [10.0, 10.0, 80.0, 30.0]);
    let mut rt = Runtime::new(s, |s, _| col().w_full().h_full().children(view(s, &Palette::new(true), VIEW, None)), VIEW, Env::new(true, 1.0));
    rt.frame(0.016);
    let rows: Vec<_> = rt.elements().into_iter().filter(|e| e.role == "menuitem").collect();
    assert_eq!(rows.iter().filter_map(|e| e.label.as_deref()).collect::<Vec<_>>(), ["Ask Юлия", "Ask 晓明", "Ask Wren"]);
    let keys: std::collections::BTreeSet<_> = rows.iter().map(|e| e.key.clone().unwrap()).collect();
    assert_eq!(keys.len(), 3, "{keys:?}");
    assert!(keys.contains("row-menu-item-ask-wren"));
    // Each is pressed where it is drawn, not where the last of its key is.
    let places: Vec<_> = rows.iter().map(|e| rt.find(e.key.as_deref().unwrap()).unwrap().1).collect();
    assert!(places.windows(2).all(|pair| pair[0] < pair[1]), "{places:?}");
}

#[test]
fn a_row_with_no_latin_letters_at_all_takes_its_place_for_a_name_and_no_label_can_spell_it() {
    let names = |labels: &[&str]| row_names(&labels.iter().map(|l| Item::new(l, "")).collect::<Vec<_>>());
    assert_eq!(names(&["晓明", "Юлия", "Wren", "wren"]), [".0", ".1", "wren", "wren.3"]);
    assert_eq!(names(&["Ask 晓明", "Ask Юлия", "Ask .1"]), ["ask-", "ask-.1", "ask-1"]);
}

// A page in a card gives way to the list open beside a menu's row, which it looks for by `sub_key`
// (page_card_ui.rs `over`): it is the drawn list's own key, whatever letters the row's label has.
#[test]
fn the_list_beside_a_row_is_looked_for_by_the_key_it_is_drawn_with() {
    for open in ["Move to", "移动到", "Поручить"] {
        let lists = ["Move to", "移动到", "Поручить"].map(|label| Item::new(label, "").list(vec![Item::new("Work", "w")]));
        let s = State { row_menu: Some(MenuState {
            x: 10.0, y: 10.0, title: "A row".into(), target: "m_1".into(), anchor: None, items: lists.into(), armed: None,
            open_sub: Some(open.into()),
            ..Default::default()
        }), ..State::default() };
        let key = s.row_menu.as_ref().unwrap().sub_key().expect("a list is open");
        let mut rt = Runtime::new(s, |s, _| col().w_full().h_full().children(view(s, &Palette::new(true), VIEW, None)), VIEW, Env::new(true, 1.0));
        rt.frame(0.016);
        let drawn = rt.elements().into_iter().find(|e| e.role == "menu" && e.label.as_deref() == Some(open)).expect("the list is drawn");
        assert_eq!(drawn.key.as_deref(), Some(key.as_str()), "{open}");
    }
}

fn job205_focused(rt: &Runtime<State>, key: &str) {
    let focused = rt.elements().into_iter().find(|e| e.focused);
    assert_eq!(focused.and_then(|e| e.key).as_deref(), Some(key));
}

fn job205_key(rt: &mut Runtime<State>, key: Key) {
    rt.key(key.into());
    for _ in 0..3 { rt.frame(0.016); }
}

// ContextMenu.tsx:264–302 at 3f8b2e0b2: the keyboard traverses eligible rows,
// enters a submenu and returns one level at a time, then returns to its opener.
#[test]
fn job205_menu_keys_wrap_skip_refusals_and_return_focus_to_the_origin() {
    let mut rt = Runtime::new(State::default(), |s, cx| {
        let measured = cx.layout("row-menu").map(|r| (r[2], r[3]));
        col().w_full().h_full().child(row().key("job205-origin").size(150., 30.)
            .focusable(true).role("button").label("Actions").on_press(|s: &mut State| {
                s.row_menu = Some(MenuState {
                    x: 10., y: 45., anchor: Some("job205-origin".into()),
                    items: electron_items(), ..Default::default()
                });
            }))
            .children(view(s, &Palette::new(true), VIEW, measured))
    }, VIEW, Env::new(true, 1.0));
    rt.frame(0.016);
    press(&mut rt, "job205-origin");
    job205_key(&mut rt, Key::End);
    job205_focused(&rt, "row-menu-item-delete");
    job205_key(&mut rt, Key::Down);
    job205_focused(&rt, "row-menu-item-open");
    job205_key(&mut rt, Key::Up);
    job205_focused(&rt, "row-menu-item-delete");
    job205_key(&mut rt, Key::Home);
    job205_focused(&rt, "row-menu-item-open");
    job205_key(&mut rt, Key::Down);
    job205_focused(&rt, "row-menu-item-rename");
    job205_key(&mut rt, Key::Down);
    job205_focused(&rt, "row-menu-item-move-to-group");
    job205_key(&mut rt, Key::Down);
    job205_focused(&rt, "row-menu-item-delete");
    job205_key(&mut rt, Key::Up);
    job205_key(&mut rt, Key::Right);
    job205_focused(&rt, "row-menu-sub-item-work");
    job205_key(&mut rt, Key::Escape);
    assert!(!has(&rt, "row-menu-sub-item-work"));
    job205_focused(&rt, "row-menu-item-move-to-group");
    job205_key(&mut rt, Key::Right);
    job205_focused(&rt, "row-menu-sub-item-work");
    job205_key(&mut rt, Key::Left);
    job205_focused(&rt, "row-menu-item-move-to-group");
    assert!(!has(&rt, "row-menu-sub-item-work"));
    job205_key(&mut rt, Key::Escape);
    assert!(!has(&rt, "row-menu"));
    job205_focused(&rt, "job205-origin");
}

// ContextMenu.tsx:145–147,159–168,264–302: choose an enabled submenu entry,
// not a disabled entry or the parent, with real keyboard activation.
#[test]
fn job205_submenu_keyboard_choice_performs_only_the_enabled_entry() {
    let mut rt = drawn();
    rt.update(|s, _| {
        s.row_menu.as_mut().unwrap().items[2].submenu = Some(vec![
            Item::new("Unavailable", "").refused(Some("Not now")),
            Item::new("Copy id", "copy-id"),
            Item::new("Other", ""),
        ]);
    });
    let board = rune::clipboard::memory();
    rt.use_clipboard(&board);
    job205_key(&mut rt, Key::Home);
    job205_key(&mut rt, Key::Down);
    job205_key(&mut rt, Key::Down);
    job205_key(&mut rt, Key::Right);
    job205_focused(&rt, "row-menu-sub-item-copy-id");
    job205_key(&mut rt, Key::Up);
    job205_focused(&rt, "row-menu-sub-item-other");
    job205_key(&mut rt, Key::Down);
    job205_focused(&rt, "row-menu-sub-item-copy-id");
    job205_key(&mut rt, Key::Enter);
    assert!(!has(&rt, "row-menu"));
    assert_eq!(board.text().as_deref().map(String::as_str), Some("m_kevin"));
}

/// A menu opened from a control that never had the keyboard (its chord, a press on a plain element) still hands it back
/// to the control it hangs from.
#[test]
fn a_menu_gives_the_keyboard_to_the_control_it_hangs_from() {
    let mut rt = Runtime::new(State::default(), |s, cx| {
        let measured = cx.layout("row-menu").map(|r| (r[2], r[3]));
        col().w_full().h_full()
            .child(row().key("menu-origin").size(150., 30.).focusable(true).role("button").label("Actions").on_press(|_: &mut State| {}))
            .children(view(s, &Palette::new(true), VIEW, measured))
    }, VIEW, Env::new(true, 1.0));
    rt.frame(0.016);
    assert!(rt.elements().iter().all(|e| !e.focused));
    rt.update(|s, _| s.row_menu = Some(MenuState { x: 10., y: 45., anchor: Some("menu-origin".into()), items: electron_items(), ..Default::default() }));
    for _ in 0..3 { rt.frame(0.016); }
    assert!(has(&rt, "row-menu"));
    job205_key(&mut rt, Key::Escape);
    assert!(!has(&rt, "row-menu"));
    job205_focused(&rt, "menu-origin");
}

/// An entry that cannot be chosen says so to a screen reader, in the list beside a row as in the menu itself.
#[test]
fn a_refused_entry_in_the_list_beside_a_row_is_said_to_be_unavailable() {
    fn states(node: &serde_json::Value, key: &str) -> Option<String> {
        if node["key"] == key { return Some(node["states"].to_string()); }
        node["children"].as_array()?.iter().find_map(|n| states(n, key))
    }
    let mut rt = drawn();
    rt.update(|s, _| {
        s.row_menu.as_mut().unwrap().items[2].submenu = Some(vec![Item::new("Unavailable", "").refused(Some("Not now")), Item::new("Other", "")]);
    });
    job205_key(&mut rt, Key::Home);
    job205_key(&mut rt, Key::Down);
    job205_key(&mut rt, Key::Down);
    job205_key(&mut rt, Key::Right);
    let tree = rt.accessibility_json();
    let said = |key: &str| states(&tree, key).unwrap_or_else(|| panic!("no {key}"));
    assert!(said("row-menu-sub-item-unavailable").contains("disabled"));
    assert!(!said("row-menu-sub-item-other").contains("disabled"));
}


// ContextMenu.tsx:165,388: both levels carry the full disabled reason as a title.
#[test]
fn job207_context_menu_hover_explains_refusals_in_both_levels() {
    let mut rt = drawn();
    assert_eq!(element(&rt, "row-menu-item-assign-to").help.as_deref(), Some("Wait for the run to finish before handing it over."));
    rt.update(|s, _| {
        s.row_menu.as_mut().unwrap().items[2].submenu = Some(vec![Item::new("Unavailable", "").refused(Some("Not now")), Item::new("Other", "")]);
    });
    job205_key(&mut rt, Key::Home);
    job205_key(&mut rt, Key::Down);
    job205_key(&mut rt, Key::Down);
    job205_key(&mut rt, Key::Right);
    assert_eq!(element(&rt, "row-menu-sub-item-unavailable").help.as_deref(), Some("Not now"));
}

// ContextMenu.tsx:240–245; useDismissOnOutsidePress.ts:55–72 (3f8b2e0b2).
// The exact control that opened the menu decides which scroll closes it.
fn job208_scroll_menu(s: &mut State) {
    s.row_menu = Some(MenuState {
        x: 40., y: 100., anchor: Some("scroll-menu-anchor".into()),
        items: electron_items(), ..Default::default()
    });
}

fn job208_scroll_rig() -> Runtime<State> {
    let mut rt = Runtime::new(State::default(), |s, cx| {
        let measured = cx.layout("row-menu").map(|r| (r[2], r[3]));
        col().w_full().h_full()
            .child(row().w_full().h_full()
                .child(col().key("scroll-outer").size(620., 650.)
                    .scroll_xy()
                    .child(col().key("scroll-content").w(1400.).h(1600.)
                        .children((!s.demo).then(|| row().key("scroll-menu-anchor").size(150., 50.)
                            .role("button").label("Actions").focusable(true)
                            .on_press(job208_scroll_menu)
                            .on_secondary_press(|s, _, _| job208_scroll_menu(s))))))
                .child(col().key("scroll-unrelated").size(620., 650.)
                    .scroll(ScrollSpec { stick_bottom: false })
                    .child(el().key("scroll-other-content").w_full().h(1600.))))
            .children(view(s, &Palette::new(true), VIEW, measured))
    }, VIEW, Env::new(true, 1.));
    for _ in 0..3 { rt.frame(0.016); }
    rt
}

fn job208_scroll_frames(rt: &mut Runtime<State>) {
    for _ in 0..4 { rt.frame(0.016); }
}

fn job208_drawn_scroll(rt: &Runtime<State>, key: &str) -> f32 {
    element(rt, key).scrolled[1]
}

#[test]
fn job208_context_menu_wheel_closes_only_for_the_clicked_rows_scroller() {
    let mut rt = job208_scroll_rig();
    let (x, y) = rt.find("scroll-menu-anchor").unwrap();
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    job208_scroll_frames(&mut rt);
    assert!(has(&rt, "row-menu"));
    rt.wheel(900., 300., -80.);
    job208_scroll_frames(&mut rt);
    assert_eq!(job208_drawn_scroll(&rt, "scroll-other-content"), 80.);
    assert_eq!(job208_drawn_scroll(&rt, "scroll-content"), 0.);
    assert!(has(&rt, "row-menu"), "unrelated scroll leaves the menu");
    rt.wheel(550., 300., -60.);
    job208_scroll_frames(&mut rt);
    assert_eq!(job208_drawn_scroll(&rt, "scroll-content"), 60.);
    assert!(!has(&rt, "row-menu"), "the source's scroll dismisses");
}

#[test]
fn job208_context_menu_programmatic_scroll_knows_the_primary_and_keyboard_sources() {
    for keyboard in [false, true] {
        let mut rt = job208_scroll_rig();
        if keyboard {
            rt.update(|_, tx| tx.focus_key("scroll-menu-anchor"));
            job208_scroll_frames(&mut rt);
            job205_focused(&rt, "scroll-menu-anchor");
            job205_key(&mut rt, Key::ContextMenu);
        } else {
            press(&mut rt, "scroll-menu-anchor");
        }
        assert!(has(&rt, "row-menu"), "keyboard={keyboard}");
        rt.update(|_, tx| tx.scroll_to_instant("scroll-unrelated", 0., 80.));
        job208_scroll_frames(&mut rt);
        assert_eq!(job208_drawn_scroll(&rt, "scroll-other-content"), 80.);
        assert!(has(&rt, "row-menu"));
        rt.update(|_, tx| tx.scroll_to_instant("scroll-outer", 0., 60.));
        job208_scroll_frames(&mut rt);
        assert_eq!(job208_drawn_scroll(&rt, "scroll-content"), 60.);
        assert!(!has(&rt, "row-menu"), "keyboard={keyboard}");
    }
}

#[test]
fn job208_menu_padding_and_submenu_wheel_do_not_scroll_behind_them() {
    let mut rt = job208_scroll_rig();
    press(&mut rt, "scroll-menu-anchor");
    let [x, y, _, _] = element(&rt, "row-menu").rect;
    rt.wheel(x + 3., y + 3., -70.);
    job208_scroll_frames(&mut rt);
    assert_eq!(job208_drawn_scroll(&rt, "scroll-content"), 0.);
    assert!(has(&rt, "row-menu"));
    // Make a real scrollable submenu, then open it through the keyboard.
    rt.update(|s, _| {
        s.row_menu.as_mut().unwrap().items[2].submenu =
            Some((0..40).map(|i| Item::new(&format!("Choice {i}"), "")).collect());
    });
    job205_key(&mut rt, Key::Home);
    job205_key(&mut rt, Key::Down);
    job205_key(&mut rt, Key::Down);
    job205_key(&mut rt, Key::Right);
    let [x, y, w, h] = element(&rt, "row-menu-sub-move-to-group").rect;
    let before = job208_drawn_scroll(&rt, "row-menu-sub-item-choice-0");
    rt.wheel(x + w / 2., y + h / 2., -40.);
    job208_scroll_frames(&mut rt);
    let after = job208_drawn_scroll(&rt, "row-menu-sub-item-choice-0");
    assert!(after > before, "the submenu itself moved");
    assert_eq!(job208_drawn_scroll(&rt, "scroll-content"), 0.);
    assert_eq!(job208_drawn_scroll(&rt, "scroll-other-content"), 0.);
    assert!(has(&rt, "row-menu"));
}


#[test]
fn job208_horizontal_trackpad_uses_the_same_menu_scrim_and_anchor() {
    let mut rt = job208_scroll_rig();
    press(&mut rt, "scroll-menu-anchor");
    let [x, y, _, _] = element(&rt, "row-menu").rect;
    rt.wheel_began();
    rt.wheel_xy(x + 3., y + 3., -50., 0.);
    rt.wheel_ended();
    job208_scroll_frames(&mut rt);
    assert_eq!(element(&rt, "scroll-content").scrolled[0], 0.);
    assert!(has(&rt, "row-menu"));
    rt.wheel_began();
    rt.wheel_xy(550., 300., -60., 0.);
    rt.wheel_ended();
    job208_scroll_frames(&mut rt);
    assert_eq!(element(&rt, "scroll-content").scrolled[0], 60.);
    assert!(!has(&rt, "row-menu"));
}

// The scroll-aware menu is opt-in; a normal dialog must still keep both axes inert.
#[test]
fn job208_an_ordinary_dialog_still_blocks_background_wheel() {
    let mut rt = Runtime::new(false, |open: &bool, _| {
        col().w_full().h_full()
            .child(col().key("dialog-background-scroll").size(240., 200.).scroll_xy()
                .child(el().key("dialog-background-content").size(900., 900.)))
            .children(open.then(|| col().key("ordinary-dialog").absolute(100., 0.).size(100., 100.)
                .modal(true, |open: &mut bool| *open = false)))
    }, (300., 300.), Env::new(true, 1.));
    rt.frame(0.);
    rt.update(|open, _| *open = true);
    rt.frame(0.016);
    rt.wheel(50., 50., -35.);
    rt.wheel_xy(50., 50., -40., 0.);
    rt.frame(0.016);
    let content = rt.elements().into_iter()
        .find(|e| e.key.as_deref() == Some("dialog-background-content")).unwrap();
    assert_eq!(content.scrolled, [0., 0.]);
    assert!(rt.find("ordinary-dialog").is_some());
}

// ContextMenu.tsx:244 drops an anchor that is no longer connected.
#[test]
fn job208_a_disconnected_menu_anchor_does_not_follow_its_former_scroller() {
    let mut rt = job208_scroll_rig();
    press(&mut rt, "scroll-menu-anchor");
    assert!(has(&rt, "row-menu"));
    rt.update(|s, tx| {
        s.demo = true; // remove only the opener from this mounted fixture
        tx.scroll_to_instant("scroll-outer", 0., 60.);
    });
    job208_scroll_frames(&mut rt);
    assert!(!has(&rt, "scroll-menu-anchor"));
    assert_eq!(job208_drawn_scroll(&rt, "scroll-content"), 60.);
    assert!(has(&rt, "row-menu"), "a disconnected anchor has no scroll ancestor left to watch");
}

// useDismissOnOutsidePress.ts:55–72: either scrolling ancestor of the opener contains it.
#[test]
fn job208_either_nested_ancestor_scroll_dismisses_the_context_menu() {
    for scroller in ["nested-outer", "nested-inner"] {
        let mut rt = Runtime::new(State::default(), |s, cx| {
            let measured = cx.layout("row-menu").map(|r| (r[2], r[3]));
            col().w_full().h_full()
                .child(col().key("nested-outer").size(600., 600.).scroll(ScrollSpec { stick_bottom: false })
                    .child(col().w_full().h(1400.)
                        .child(col().key("nested-inner").size(500., 400.).scroll(ScrollSpec { stick_bottom: false })
                            .child(col().key("nested-content").w_full().h(1000.)
                                .child(row().key("scroll-menu-anchor").size(150., 50.)
                                    .role("button").label("Actions").focusable(true).on_press(job208_scroll_menu))))))
                .children(view(s, &Palette::new(true), VIEW, measured))
        }, VIEW, Env::new(true, 1.));
        job208_scroll_frames(&mut rt);
        press(&mut rt, "scroll-menu-anchor");
        assert!(has(&rt, "row-menu"));
        rt.update(|_, tx| tx.scroll_to_instant(scroller, 0., 60.));
        job208_scroll_frames(&mut rt);
        assert_eq!(job208_drawn_scroll(&rt, "nested-content"), 60., "{scroller} really moved");
        assert!(!has(&rt, "row-menu"), "the opener is inside {scroller}");
    }
}
