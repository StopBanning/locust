//! The command palette ported from Electron's `CommandPalette.tsx` and the actions App.tsx gives it (main 3f8b2e0b2),
//! drawn headless. Sizes and colours are read from `shell.css` (main's line named in each comment), words from the
//! components. Electron has no test of its own for this layout; these measure what its code decides.
use super::*;
use crate::look::controls::Look;
use rune::{Color, ElementInfo, Env, Runtime};

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");
const APP_TSX: &str = include_str!("../../../desktop/src/renderer/src/App.tsx");
const PALETTE_TSX: &str = include_str!("../../../desktop/src/renderer/src/components/CommandPalette.tsx");

fn rule(selector: &str) -> &'static str {
    let mut at = None;
    for end in [" {", ",\n"] {
        let head = format!("\n{selector}{end}");
        if let Some(found) = SHELL.rfind(&head) {
            at = Some(at.map_or(found, |a: usize| a.max(found)));
        }
    }
    let at = at.unwrap_or_else(|| panic!("no {selector} rule in shell.css"));
    let open = at + SHELL[at..].find('{').unwrap() + 1;
    &SHELL[open..open + SHELL[open..].find('}').unwrap()]
}

fn decl(selector: &str, prop: &str) -> &'static str {
    rule(selector)
        .lines()
        .map(str::trim)
        .find_map(|line| line.strip_prefix(&format!("{prop}:")))
        .map(|v| v.trim().trim_end_matches(';').trim())
        .unwrap_or_else(|| panic!("{selector} has no {prop}"))
}

fn token(v: &str) -> &str {
    v.trim().strip_prefix("var(--lc-").and_then(|v| v.strip_suffix(')')).unwrap_or_else(|| panic!("{v} is not a token"))
}

fn length(l: &Look, v: &str) -> f32 {
    let v = v.trim();
    match v.strip_suffix("px") {
        Some(n) if !v.starts_with("var(") => n.parse().unwrap(),
        _ => l.t.px(token(v)),
    }
}

/// `padding` as top, right, bottom, left.
fn sides(l: &Look, selector: &str) -> [f32; 4] {
    let parts: Vec<f32> = decl(selector, "padding").split_whitespace().map(|p| length(l, p)).collect();
    match parts.as_slice() {
        [a] => [*a; 4],
        [y, x] => [*y, *x, *y, *x],
        [t, x, b] => [*t, *x, *b, *x],
        [t, r, b, le] => [*t, *r, *b, *le],
        _ => panic!("{selector} padding"),
    }
}

fn palette_leading() -> f32 {
    let inherited = SHELL.split("\nbody {").find_map(|section| {
        section.split('}').next()?.lines().find_map(|line| line.trim().strip_prefix("line-height:"))
    }).unwrap();
    let inherited = token(inherited.trim().trim_end_matches(';'));
    let name = format!("--lc-{inherited}:");
    TOKENS.lines().find_map(|line| line.trim().strip_prefix(&name))
        .unwrap().trim().trim_end_matches(';').parse().unwrap()
}

fn colour(l: &Look, selector: &str, prop: &str) -> Color {
    l.c(token(decl(selector, prop)))
}

fn same(a: Color, b: Color) -> bool {
    (a.r - b.r).abs() < 2e-3 && (a.g - b.g).abs() < 2e-3 && (a.b - b.b).abs() < 2e-3 && (a.a - b.a).abs() < 2e-3
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.6
}

fn look() -> Look {
    Look::new(true)
}

fn palette_state(actions: Vec<PaletteAction>) -> State {
    let mut s = State::default();
    s.palette_actions = actions;
    s.palette_open = true;
    s.palette_query.focused = true;
    s
}

fn draw(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, |s, _| col().w_full().child(command_palette(s, &Palette::new(true))), (900.0, 900.0), Env::new(true, 1.0));
    for _ in 0..10 {
        rt.frame(0.05);
    }
    rt
}

fn info(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key} on screen"))
}

fn has(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().into_iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let r = info(rt, key).rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..10 {
        rt.frame(0.05);
    }
}

fn actions() -> Vec<PaletteAction> {
    default_palette_actions(&[], true, true)
}

#[test]
fn the_head_is_one_row_the_search_mark_the_bare_box_and_the_close() {
    // CommandPalette.tsx:129-145; `.lc-palette__head` (shell.css:13299-13306), `.lc-dialog__close` (10753-10767).
    let l = look();
    let mut rt = draw(palette_state(actions()));
    let texts: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(!texts.iter().any(|t| t == "Command palette"), "no title over the box: {texts:?}");
    assert_eq!(info(&rt, "command-palette").label.as_deref(), Some("Command palette"), "named as Electron's aria-label");
    let box_ = info(&rt, "command-palette");
    let row = info(&rt, "palette-head-row");
    let mark = info(&rt, "palette-search-mark");
    let query = info(&rt, "palette-query");
    let close = info(&rt, "palette-close");
    let [top, right, _, left] = sides(&l, ".lc-palette__head");
    let gap = length(&l, decl(".lc-palette__head", "gap"));
    let size: f32 = PALETTE_TSX.split("<Icon name=\"search\" size={").nth(1).unwrap().split('}').next().unwrap().parse().unwrap();
    assert!(near(mark.rect[2], size), "the search mark at {size}");
    assert!(near(mark.rect[0] - row.rect[0], left), "{left} in");
    assert!(near(query.rect[0] - (mark.rect[0] + mark.rect[2]), gap), "the box {gap} after it");
    assert!(query.fill.a < 0.01, "a bare box, no field behind it");
    assert!(near(close.rect[2], length(&l, decl(".lc-dialog__close", "width"))) && near(close.rect[3], length(&l, decl(".lc-dialog__close", "height"))));
    assert!(near(row.rect[0] + row.rect[2] - (close.rect[0] + close.rect[2]), right), "the × {right} from the right");
    assert!(near(close.rect[1] - row.rect[1], top), "{top} down");
    assert!(close.rect[0] < box_.rect[0] + box_.rect[2]);
    press(&mut rt, "palette-close");
    assert!(!rt.state.palette_open, "the × closes it");
}

#[test]
fn the_box_is_620_wide_radius_14_on_the_second_raised_ground_and_as_high_as_its_list() {
    // `.lc-palette` (shell.css:13276-13285), `.lc-palette__list` max-height (13330).
    let l = look();
    let short = vec![PaletteAction { id: "back".into(), group: "This conversation".into(), label: "Back to the conversation".into(), keywords: None, when_typed: false, hint: None }];
    let rt = draw(palette_state(short));
    let box_ = info(&rt, "command-palette");
    assert!(near(box_.rect[2], length(&l, decl(".lc-palette", "width"))));
    assert!(near(box_.radius, length(&l, decl(".lc-palette", "border-radius"))));
    assert!(same(box_.fill, colour(&l, ".lc-palette", "background")));
    let edge = decl(".lc-palette", "border");
    assert!(same(box_.border, l.c(token(edge.split_whitespace().nth(2).unwrap()))) && near(box_.border_width, 1.0));
    let head = info(&rt, "palette-head");
    let list = info(&rt, "palette-list");
    assert!(near(box_.rect[3], head.rect[3] + list.rect[3] + 2.0), "as high as its head and list: {:?} {:?} {:?}", box_.rect, head.rect, list.rect);
    let mut many = actions();
    for n in 0..30 {
        many.push(PaletteAction { id: format!("x{n}"), group: "Go to".into(), label: format!("Row {n}"), keywords: None, when_typed: false, hint: None });
    }
    let rt = draw(palette_state(many));
    let box_ = info(&rt, "command-palette");
    let head = info(&rt, "palette-head");
    assert!(box_.rect[3] <= head.rect[3] + length(&l, decl(".lc-palette__list", "max-height")) + 2.5, "the list stops at its max: {:?}", box_.rect);
}

#[test]
fn an_action_says_its_hint_at_its_right() {
    // CommandPalette.tsx:165-170 and App.tsx's hints; `.lc-palette__hint` (shell.css:13358-13361).
    let l = look();
    let mut s = palette_state(vec![]);
    let missions = vec![crate::conversation_list::SidebarMission {
        mission_id: "mission_a".into(),
        title: "Fix the signup form".into(),
        phase: "completed".into(),
        last_at: Some((chrono::Utc::now() - chrono::Duration::hours(2)).to_rfc3339()),
        root_id: None,
        member_ids: vec![],
        owner_id: None,
        said: String::new(),
        nested_under: None,
        integrity_issue_count: 0,
        needs_you: false,
        app_started: false,
    }];
    s.palette_actions = default_palette_actions(&missions, false, true);
    s.recent = vec![ConversationRow { id: "mission_a".into(), title: "Fix the signup form".into(), teammate: "Wren".into(), started_by: String::new(), state: "completed".into(), updated: String::new() }];
    with_owner_names(&mut s);
    let rt = draw(s);
    let said = |id: &str| APP_TSX.split(&format!("id: '{id}'")).nth(1).unwrap().split("hint: '").nth(1).unwrap().split('\'').next().unwrap().to_owned();
    let usage = info(&rt, "palette-hint-usage");
    assert_eq!(usage.text.as_deref(), Some(said("go-usage").as_str()));
    assert!(same(usage.text_color.unwrap(), colour(&l, ".lc-palette__hint", "color")));
    let row = info(&rt, "palette-usage");
    assert!(near(row.rect[0] + row.rect[2] - (usage.rect[0] + usage.rect[2]), 10.0), "at the row's right");
    assert_eq!(info(&rt, "palette-hint-save-record").text.as_deref(), Some(said("save-record").as_str()));
    assert_eq!(info(&rt, "palette-hint-conv:mission_a").text.as_deref(), Some("Wren · 2h"), "owner · age");
}

#[test]
fn the_actions_are_electrons_in_its_groups_and_order() {
    // App.tsx:11432-11545.
    let mut s = palette_state(vec![]);
    s.palette_actions = default_palette_actions(&[], true, true);
    s.inspector_open = true;
    with_owner_names(&mut s);
    let drawn: Vec<(String, String)> = s.palette_actions.iter().map(|a| (a.group.clone(), a.label.clone())).collect();
    let want: Vec<(String, String)> = [
        ("This conversation", "Back to the conversation"),
        ("This conversation", "Keyboard shortcuts"),
        ("Go to", "Conversations"),
        ("Go to", "Team"),
        ("Go to", "Settings"),
        ("Go to", "Rooms"),
        ("Go to", "Memory"),
        ("Go to", "Usage"),
        ("Teammates", "New teammate"),
        ("Conversation", "Close the Activity panel"),
        ("Conversation", "Stop the running reply"),
        ("Conversation", "Save the record…"),
    ]
    .iter()
    .map(|(g, l)| (g.to_string(), l.to_string()))
    .collect();
    assert_eq!(drawn, want);
    for (_, label) in &want {
        let label = label.replace("Close the Activity panel", "Open the Activity panel");
        assert!(APP_TSX.contains(&format!("'{label}'")), "{label} is App.tsx's word");
    }
    // Each goes where Electron's does.
    let (_dir, store) = crate::org::tests::temp_store();
    let go = |id: &str| {
        let mut state = palette_state(actions());
        if id == "new-teammate" { state.data = Some(store.clone()); }
        let mut rt = draw(state);
        rt.update(move |s, tx| run_palette_action(s, id, tx));
        if id == "new-teammate" {
            rt.update(|s,_| crate::people_panel::wait_for_form_test(s));
            rt.frame(0.0);
        }
        rt
    };
    let rt = go("go-teammates");
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Team) && rt.state.people_panel.tab == 0 && !rt.state.people_panel.memory_tab, "Team");
    let rt = go("go-memory");
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Team) && rt.state.people_panel.memory_tab, "Memory");
    let rt = go("go-rooms");
    assert_eq!(rt.state.rooms.active, crate::room_screen::RoomView::List, "Rooms");
    let rt = go("new-teammate");
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Team) && rt.state.people_panel.form_open, "New teammate");
}

#[test]
fn a_groups_name_is_the_mono_caption_muted_padded_as_electrons() {
    // `.lc-palette__group` (shell.css:13332-13337).
    let l = look();
    let rt = draw(palette_state(actions()));
    let list = info(&rt, "palette-list");
    let group = info(&rt, "palette-group-Go to");
    assert!(same(group.text_color.unwrap(), colour(&l, ".lc-palette__group", "color")));
    let [top, x, bottom, _] = sides(&l, ".lc-palette__group");
    // case: shell.css:24–36,13330–13335 — the Figtree heading inherits body leading.
    let line = length(&l, decl(".lc-palette__group", "font-size")) * palette_leading();
    assert!(near(group.rect[3], top + line + bottom), "{top} above and {bottom} under: {:?}", group.rect);
    assert!(near(group.rect[0] - list.rect[0], length(&l, decl(".lc-palette__list", "padding"))));
    let first = info(&rt, "palette-label-go-missions");
    assert!(near(first.rect[0] - group.rect[0], x), "its words line up with the rows' ({x} in)");
}

#[test]
fn a_row_is_padded_9_10_radius_8_and_the_chosen_one_on_the_strong_hover() {
    // `.lc-palette__item` (shell.css:13339-13351) and `:hover, .is-active` (13353-13356), `.lc-palette__label` (13358).
    let l = look();
    let rt = draw(palette_state(actions()));
    let first = info(&rt, "palette-back");
    let second = info(&rt, "palette-keyboard");
    let label = info(&rt, "palette-label-back");
    let [py, px, _, _] = sides(&l, ".lc-palette__item");
    assert!(near(label.rect[0] - first.rect[0], px), "{px} in");
    assert!(near(label.rect[1] - first.rect[1], py), "{py} down");
    // case: shell.css:24–36,13337–13360 — a row without a chord inherits the body line.
    let line = length(&l, decl(".lc-palette__label", "font-size")) * palette_leading();
    assert!(near(first.rect[3], line + 2.0 * py), "the row is {:?}; expected {line} plus two {py} insets", first.rect);
    assert!(near(first.radius, l.t.px(token(decl(".lc-palette__item", "border-radius")))));
    assert!(same(first.fill, colour(&l, ".lc-palette__item.is-active", "background")), "the chosen row");
    assert!(second.fill.a < 0.01, "the others clear until the pointer is on them");
    assert!(near(second.rect[1], first.rect[1] + first.rect[3]), "no gap between rows");
    assert!(same(label.text_color.unwrap(), colour(&l, ".lc-palette__label", "color")));
}

#[test]
fn nothing_matches_is_the_inspectors_empty_line_padded_10() {
    // CommandPalette.tsx:147 and `.lc-inspector__empty` (shell.css:9404-9409).
    let l = look();
    let mut s = palette_state(actions());
    s.palette_query.replace_text("zzzz nothing");
    let rt = draw(s);
    let empty = info(&rt, "palette-empty");
    assert_eq!(empty.text.as_deref(), Some("Nothing matches that."));
    assert!(same(empty.text_color.unwrap(), colour(&l, ".lc-inspector__empty", "color")));
    let pad: f32 = PALETTE_TSX.split("style={{ padding: '").nth(1).unwrap().split("px").next().unwrap().parse().unwrap();
    // case: shell.css:24–29,9404–9409 — the empty paragraph inherits the same leading.
    let line = length(&l, decl(".lc-inspector__empty", "font-size")) * palette_leading();
    assert!(near(empty.rect[3], 2.0 * pad + line), "padded {pad}: {:?}", empty.rect);
}

#[test]
fn escape_closes_it_from_the_box() {
    // CommandPalette.tsx:100-104: Escape closes the palette.
    let mut s = palette_state(actions());
    s.palette_query.focused = true;
    let mut rt = Runtime::new(s, crate::view, (1200.0, 900.0), Env::new(true, 1.0));
    for _ in 0..10 {
        rt.frame(0.05);
    }
    assert!(has(&rt, "command-palette"));
    rt.key(rune::Key::Escape.into());
    for _ in 0..10 {
        rt.frame(0.05);
    }
    assert!(!rt.state.palette_open, "Escape closed it");
}

fn mission(id: &str, title: &str, hours_ago: Option<i64>, said: &str) -> crate::conversation_list::SidebarMission {
    crate::conversation_list::SidebarMission {
        mission_id: id.into(),
        title: title.into(),
        phase: "completed".into(),
        last_at: hours_ago.map(|h| (chrono::Utc::now() - chrono::Duration::hours(h)).to_rfc3339()),
        root_id: None,
        member_ids: vec![],
        owner_id: None,
        said: said.into(),
        nested_under: None,
        integrity_issue_count: 0,
        needs_you: false,
        app_started: false,
    }
}

#[test]
fn back_to_the_conversation_closes_the_screen_that_is_open() {
    // App.tsx:11445 `run: () => setScreen('workroom')`: from Team, Settings or Memory, the conversation comes to the front.
    for open in [
        (|s: &mut State| crate::pages::show(s, crate::pages::Page::Team)) as fn(&mut State),
        |s: &mut State| crate::pages::show(s, crate::pages::Page::Settings),
        |s: &mut State| crate::pages::show(s, crate::pages::Page::Routines),
    ] {
        let mut s = palette_state(actions());
        open(&mut s);
        let mut rt = draw(s);
        let (x, y) = rt.find("palette-back").expect("Back to the conversation is listed");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.05);
        assert!(!rt.state.palette_open, "the palette closes");
        assert!(!crate::pages::is(&rt.state, crate::pages::Page::Team) && !crate::pages::is(&rt.state, crate::pages::Page::Settings) && !crate::pages::is(&rt.state, crate::pages::Page::Routines), "the screen closes");
    }
}

#[test]
fn conversations_are_listed_newest_first_whatever_order_the_sidebar_keeps() {
    // App.tsx:11522-11524: sorted by lastAt, newest first; the five newest show before anything is typed.
    let sidebar = vec![
        mission("m_old", "Oldest", Some(90), ""),
        mission("m_none", "Undated", None, ""),
        mission("m_new", "Newest", Some(1), ""),
        mission("m_mid", "Middle", Some(30), ""),
    ];
    let order: Vec<String> = default_palette_actions(&sidebar, false, false)
        .into_iter()
        .filter_map(|a| a.id.strip_prefix("conv:").map(str::to_owned))
        .collect();
    assert_eq!(order, ["m_new", "m_mid", "m_old", "m_none"]);
    let many: Vec<_> = (0..7).map(|i| mission(&format!("m{i}"), &format!("Task {i}"), Some(10 - i), "")).collect();
    let shown: Vec<String> = palette_matches(&default_palette_actions(&many, false, false), "")
        .into_iter()
        .filter_map(|a| a.id.strip_prefix("conv:").map(str::to_owned))
        .collect();
    assert_eq!(shown, ["m6", "m5", "m4", "m3", "m2"], "the five newest before anything is typed");
}

#[test]
fn a_conversation_is_found_by_its_words_and_teammate_not_by_its_id() {
    // App.tsx:11534 `keywords: ${mission.said ?? ''} ${owner ?? ''}`.
    let mut s = palette_state(vec![]);
    s.palette_actions = default_palette_actions(&[mission("mission_zq7", "Fix the signup form", Some(2), "the invoice total is off")], false, false);
    s.recent = vec![ConversationRow { id: "mission_zq7".into(), title: "Fix the signup form".into(), teammate: "Wren".into(), started_by: String::new(), state: "completed".into(), updated: String::new() }];
    with_owner_names(&mut s);
    let found = |q: &str| palette_matches(&s.palette_actions, q).iter().any(|a| a.id == "conv:mission_zq7");
    assert!(found("invoice"), "by a word said in it");
    assert!(found("wren"), "by its teammate");
    assert!(!found("zq7"), "not by its id, which Electron never searches");
}

// case: shell.css:13268–13278 and tokens.css:580 — the palette keeps its outer
// clearance without narrowing the 620px surface when the window is wide enough.
#[test]
fn the_palette_caps_its_width_without_losing_its_side_clearance() {
    for dark in [true, false] {
        let l = Look::new(dark);
        let clearance = decl(".lc-palette", "max-width")
            .strip_prefix("calc(100% - ").unwrap().strip_suffix(')').unwrap();
        let wide = length(&l, decl(".lc-palette", "width"));
        for width in [640.0_f32, 900.0] {
            let mut rt = Runtime::new(palette_state(actions()), crate::view, (width, 800.0), Env::new(dark, 1.0));
            for _ in 0..12 {
                rt.frame(0.05);
            }
            let [x, y, w, _] = info(&rt, "command-palette").rect;
            assert!(near(w, wide.min(width - length(&l, clearance))), "{width}pt window: palette at {x} and {w} wide");
            assert!(near(x + w / 2.0, width / 2.0), "still centered across the window");
            assert!(near(y, 120.0), "the width cap does not move the top");
        }
    }
}

// case: CommandPalette.tsx:129–145,155–170 and tokens.css:1007–1015 — the Close
// and action buttons are keyboard-focusable; Space on the row runs that action.
#[test]
fn tab_moves_from_search_to_close_then_reaches_the_action_buttons() {
    for dark in [true, false] {
        let mut rt = Runtime::new(palette_state(actions()), crate::view, (900.0, 800.0), Env::new(dark, 1.0));
        rt.set_full_keyboard_access(true);
        for _ in 0..10 {
            rt.frame(0.05);
        }
        assert!(info(&rt, "palette-query").focused, "the search is initially focused");
        for k in ["palette-close", "palette-back", "palette-keyboard"] {
            rt.key(rune::Key::Tab.into());
            rt.frame(0.05);
            let button = info(&rt, k);
            assert!(button.focused && button.focus_visible, "{k} has keyboard-visible focus");
        }
        rt.key(rune::Key::Text(" ".into()).into());
        for _ in 0..10 {
            rt.frame(0.05);
        }
        assert!(!rt.state.palette_open, "the selected button closed the palette");
        assert!(rt.find("keyboard-sheet").is_some(), "Space ran the actual shortcut action");
    }
}

// case: CommandPalette.tsx:82–97 — Escape works after focus leaves the input.
#[test]
fn escape_closes_after_the_palette_close_button_takes_focus() {
    let mut rt = Runtime::new(palette_state(actions()), crate::view, (900.0, 800.0), Env::new(true, 1.0));
    rt.set_full_keyboard_access(true);
    for _ in 0..10 {
        rt.frame(0.05);
    }
    rt.key(rune::Key::Tab.into());
    rt.frame(0.05);
    assert!(info(&rt, "palette-close").focused);
    rt.key(rune::Key::Escape.into());
    for _ in 0..10 {
        rt.frame(0.05);
    }
    assert!(!rt.state.palette_open);
    assert!(!has(&rt, "command-palette"));
}
