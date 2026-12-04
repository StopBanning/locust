//! Row 53 of Colin's 28 Nov look: a conversation's title in the sidebar was cut about ten characters sooner than
//! Electron's ("A quick check for…" against "A quick check for Colin, re…"). No Electron test pins the widths: its
//! stylesheet decides them, so these draw the sidebar and measure the row against it --
//! `.lc-conv { padding: 0 var(--lc-space-3) }` (6), no strip held for the `⋯`, which floats `right: 4px` over the age's
//! slot while the age is `visibility: hidden` (`shell.css:19913-19931`, `:11378-11395`, `:20066-20089`), and a routine's
//! clock or an app's plug 12 square with `margin-right: -2px` (`.lc-conv__routine`, `:19987-19995`).
use super::*;
use rune::{Env, Runtime};

const AT: &str = "2026-11-28T07:31:07.919Z";
const TITLE: &str = "A quick check for Colin, relayed by the Claude session working on Claufari";

fn colins(started_by: &str, waiting: bool) -> State {
    let mut s = State::default();
    s.demo = true;
    s.teammates.push(Teammate { id: "tm_wren".into(), name: "Wren".into(), role: "Custom".into(), runtime: None,
        model: None, account: None, busy: false, runs_in: "ask".into(), folder: None });
    s.recent.push(ConversationRow { id: "quick".into(), title: TITLE.into(), teammate: "Wren".into(),
        started_by: started_by.into(), state: "completed".into(), updated: AT.into() });
    s.ledger_summaries.insert("quick".into(), ledger::Summary {
        mission_id: "quick".into(), title: TITLE.into(), runtime: "claude".into(), created_at: AT.into(), updated: AT.into(),
        started_by_kind: Some(started_by.into()), waiting_question: waiting.then(|| "Which folder?".to_owned()),
        ..Default::default()
    });
    s
}

fn draw(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, |s, _| sidebar(s, &Palette::new(true)), (crate::window_glass::SIDEBAR_WIDTH, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

fn info(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

/// Frames from `from` seconds for half a second, long enough for a fade to finish.
fn settle(rt: &mut Runtime<State>, from: f64) {
    for i in 0..32 {
        rt.frame(from + f64::from(i) * 0.016);
    }
}

fn right(r: [f32; 4]) -> f32 {
    r[0] + r[2]
}

// Measured against `.lc-conv`'s padding and `.lc-convrow:hover .lc-teammate__missionmenu` (no strip held): at rest the
// title runs to 6 from the row's right end.
#[test]
fn a_title_runs_to_six_from_the_rows_end_with_no_strip_held_for_the_menu() {
    let rt = draw(colins("native", false));
    let row = info(&rt, "recent-quick").rect;
    let title = info(&rt, "conversation-title-quick").rect;
    assert!((right(title) - (right(row) - 6.0)).abs() < 0.5, "title {title:?} in row {row:?}");
    assert_eq!(info(&rt, "org-menu-open-quick").opacity, 0.0, "no visible `⋯` at rest (shell.css:11392)");
}

// Measured against `.lc-teammate__missionmenu { position: absolute; right: 4px; width: 22px; height: 22px }`: the `⋯`
// floats over the row's end, and the title keeps the width it had at rest.
#[test]
fn the_menu_floats_over_the_rows_end_and_the_title_keeps_its_width() {
    let mut rt = draw(colins("native", false));
    let at_rest = info(&rt, "conversation-title-quick").rect;
    let (x, y) = rt.find("recent-quick").unwrap();
    rt.pointer_move(x, y);
    rt.frame(0.032);
    let row = info(&rt, "recent-quick").rect;
    let menu = info(&rt, "org-menu-open-quick").rect;
    assert_eq!((menu[2], menu[3]), (22.0, 22.0));
    assert!((right(menu) - (right(row) - 4.0)).abs() < 0.5, "4 from the row's end: {menu:?} in {row:?}");
    assert!((menu[1] - (row[1] + 5.0)).abs() < 0.5, "centred on the 32 row: {menu:?} in {row:?}");
    assert_eq!(info(&rt, "conversation-title-quick").rect, at_rest, "the title is not pushed by the `⋯`");
}

// Measured against `.lc-convrow:hover .lc-conv__age { visibility: hidden }`: what sits in the age's slot ("needs you")
// steps out of sight while the `⋯` is over it, keeping its place, and is back when the pointer leaves.
#[test]
fn the_age_steps_out_of_sight_while_the_menu_is_over_it() {
    let mut rt = draw(colins("native", true));
    let words = info(&rt, "conversation-needs-you-quick");
    assert_eq!(words.text.as_deref(), Some("needs you"));
    assert!(words.opacity > 0.99, "seen at rest");
    let (x, y) = rt.find("recent-quick").unwrap();
    rt.pointer_move(x, y);
    settle(&mut rt, 0.032);
    let hidden = info(&rt, "conversation-needs-you-quick");
    assert!(hidden.opacity < 0.01, "out of sight under the `⋯`: {}", hidden.opacity);
    assert_eq!(hidden.rect, words.rect, "it keeps its place, as `visibility: hidden` does");
    rt.pointer_leave();
    settle(&mut rt, 1.0);
    assert!(info(&rt, "conversation-needs-you-quick").opacity > 0.99);
}

// Measured against `.lc-conv__routine` (an app's plug wears the same class): 12 wide, and 2 of the gap after it taken
// back, so the title starts 2 sooner than the row's gap alone would put it.
#[test]
fn an_apps_plug_is_twelve_wide_and_tucks_two_into_the_gap_after_it() {
    let rt = draw(colins("mcp", false));
    let face = info(&rt, "conversation-owner-quick").rect;
    let plug = info(&rt, "conversation-app-quick").rect;
    let title = info(&rt, "conversation-title-quick").rect;
    assert_eq!(plug[2], 12.0, "{plug:?}");
    let gap = plug[0] - right(face);
    assert!((title[0] - (right(plug) + gap - 2.0)).abs() < 0.5, "face {face:?}, plug {plug:?}, title {title:?}");
}

// Colin's row, before and after: the title has 30 more points than with the strip held for the `⋯` (22 and the 8 of
// gap before it) and 4 more beside the plug, and still runs to the row's end.
#[test]
fn colins_app_started_title_runs_to_six_from_the_rows_end() {
    let rt = draw(colins("mcp", false));
    let row = info(&rt, "recent-quick").rect;
    let title = info(&rt, "conversation-title-quick").rect;
    assert!((right(title) - (right(row) - 6.0)).abs() < 0.5, "title {title:?} in row {row:?}");
}

// ---- The row's left side and the list's inset, read from Electron's stylesheets ---------------------------------

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS_CSS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

/// The declaration `prop` in the first rule `selector {` of shell.css, as written.
fn declared(selector: &str, prop: &str) -> String {
    let at = SHELL_CSS.find(&format!("\n{selector} {{")).unwrap_or_else(|| panic!("no {selector}"));
    let body = &SHELL_CSS[at..at + SHELL_CSS[at..].find('}').unwrap()];
    let line = body.lines().find(|l| l.trim_start().starts_with(&format!("{prop}:"))).unwrap_or_else(|| panic!("no {prop} in {selector}"));
    line.trim().trim_start_matches(&format!("{prop}:")).trim_end_matches(';').trim().to_owned()
}

/// A length as Electron's stylesheet resolves it: `6px`, `0`, or `var(--lc-…)` from tokens.css.
fn points(value: &str) -> f32 {
    if let Some(name) = value.strip_prefix("var(").and_then(|v| v.strip_suffix(')')) {
        let at = TOKENS_CSS.find(&format!("{name}:")).unwrap_or_else(|| panic!("no {name}"));
        return points(TOKENS_CSS[at + name.len() + 1..].split(';').next().unwrap().trim());
    }
    if value == "0" { 0.0 } else { value.strip_suffix("px").unwrap_or_else(|| panic!("{value}")).parse().unwrap() }
}

/// The side padding of `padding: <block> <inline> …`.
fn inline_padding(selector: &str) -> f32 {
    let padding = declared(selector, "padding");
    points(padding.split_whitespace().nth(1).expect("an inline padding"))
}

/// Electron's row, from the stylesheet: how far in from the column it starts, its end padding and gap, and the dot.
fn electrons_row() -> (f32, f32, f32, f32) {
    let inset = inline_padding(".lc-sidebar__scroll") + inline_padding(".lc-convlist");
    let pad = inline_padding(".lc-conv");
    let gap = points(&declared(".lc-conv", "gap"));
    let dot = points(&declared(".lc-dot", "width"));
    (inset, pad, gap, dot)
}

// Measured against `.lc-sidebar__scroll`, `.lc-convlist`, `.lc-conv`, `.lc-dot` and `BOT_SIZE.conversationOwner`: a row
// starts 14 in from the column, and its title 6 + 6 + 6 + 20 + 6 into the row; the title runs to 6 from its end.
#[test]
fn a_rows_title_stands_where_electrons_does() {
    let (inset, pad, gap, dot) = electrons_row();
    assert_eq!((inset, pad, gap, dot), (14.0, 6.0, 6.0, 6.0), "Electron's values, as read");
    let rt = draw(colins("native", false));
    let sidebar = info(&rt, "sidebar").rect;
    let row = info(&rt, "recent-quick").rect;
    let title = info(&rt, "conversation-title-quick").rect;
    assert_eq!(row[0] - sidebar[0], inset, "the row stands in from the column");
    assert!((right(sidebar) - right(row) - inset).abs() <= 1.0, "and from its other side (the hairline is 1): {row:?} in {sidebar:?}");
    assert_eq!(title[0] - row[0], pad + dot + gap + OWNER_FACE + gap, "the title after the dot and the face");
    assert!((right(title) - (right(row) - pad)).abs() < 0.5);
}

// The same, beside Colin's plug (`.lc-conv__routine`, 12 with 2 tucked back): the title has 16 less.
#[test]
fn colins_app_started_title_stands_where_electrons_does() {
    let (_, pad, gap, dot) = electrons_row();
    let rt = draw(colins("mcp", false));
    let row = info(&rt, "recent-quick").rect;
    let title = info(&rt, "conversation-title-quick").rect;
    assert_eq!(title[0] - row[0], pad + dot + gap + OWNER_FACE + gap + ROW_MARK - ROW_MARK_TUCK + gap);
}
