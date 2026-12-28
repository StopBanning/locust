//! The Conversations screen measured against Electron's stylesheet: its title bar, its bands' paddings, the row's
//! columns, and the box that shows only while a person points at the row or is picking.
use super::*;
use crate::look::controls::Look;
use rune::{Color, ElementInfo, Env, Runtime};

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

/// What `prop` is in the last rule written exactly `selector { … }` that sets it.
fn css(selector: &str, prop: &str) -> String {
    let head = format!("\n{selector} {{");
    let mut before = SHELL_CSS.len();
    while let Some(at) = SHELL_CSS[..before].rfind(&head) {
        let rest = &SHELL_CSS[at + head.len()..];
        let body = &rest[..rest.find('}').unwrap()];
        // A comment can hold a `;` of its own.
        let body: String = body.split("/*").enumerate().map(|(n, part)| if n == 0 { part } else { part.split_once("*/").unwrap().1 }).collect();
        if let Some(value) = body.split(';').map(str::trim).find_map(|d| d.strip_prefix(&format!("{prop}:"))) {
            return value.trim().to_owned();
        }
        before = at;
    }
    panic!("no {prop} in {selector}")
}

fn name(value: &str) -> &str {
    value.trim().strip_prefix("var(--lc-").and_then(|v| v.strip_suffix(')')).unwrap_or_else(|| panic!("{value}"))
}

fn px(l: &Look, value: &str) -> f32 {
    match value.trim() {
        "0" => 0.0,
        v if v.starts_with("var(") => l.t.px(name(v)),
        v => v.strip_suffix("px").unwrap_or_else(|| panic!("{v}")).parse().unwrap(),
    }
}

/// `padding` or `margin` as top, right, bottom, left.
fn sides(l: &Look, selector: &str, prop: &str) -> [f32; 4] {
    let v: Vec<f32> = css(selector, prop).split_whitespace().map(|p| px(l, p)).collect();
    match v[..] {
        [y, x] => [y, x, y, x],
        [t, x, b] => [t, x, b, x],
        [t, r, b, le] => [t, r, b, le],
        _ => panic!("{selector} {prop}"),
    }
}

fn asked(mission_id: &str, summary: &str) -> approval::Request {
    approval::Request {
        approval_id: format!("ap_{mission_id}"),
        mission_id: mission_id.into(),
        runtime: "codex".into(),
        kind: approval::Kind::Command,
        summary: summary.into(),
        detail: "npm test".into(),
        cwd: None,
        requested_at: "2026-12-20T10:01:00.000Z".into(),
        always_covers: None,
        always_key: None,
        data_sent_says: None,
        reversible_says: None,
        patch: None,
        skippable: false,
        answer_in: None,
        claude_input: None,
        questions: Vec::new(),
    }
}

fn near(a: f32, b: f32, what: &str) {
    assert!((a - b).abs() < 0.75, "{what}: {a} against {b}");
}

fn same(a: Color, b: Color) -> bool {
    (a.r - b.r).abs() < 2e-3 && (a.g - b.g).abs() < 2e-3 && (a.b - b.b).abs() < 2e-3 && (a.a - b.a).abs() < 2e-3
}

fn look() -> Look {
    Look::of(&Palette::new(true))
}

fn listed(id: &str, words: &str) -> (ConversationRow, ledger::Summary) {
    let at = "2026-12-20T10:00:00.000Z".to_owned();
    (
        ConversationRow { id: id.into(), teammate: "Wren".into(), title: words.into(), started_by: "native".into(), state: "completed".into(), updated: at.clone() },
        ledger::Summary {
            mission_id: id.into(), title: words.into(), words: words.into(), runtime: "codex".into(),
            model: "account-default".into(), created_at: at.clone(), updated: at, ..Default::default()
        },
    )
}

fn state(ids: &[&str]) -> State {
    let mut s = State::default();
    s.demo = true;
    for id in ids {
        let (row, summary) = listed(id, "Fix the login redirect");
        s.recent.push(row);
        s.ledger_summaries.insert((*id).into(), summary);
    }
    s
}

fn drawn(s: State, narrow: bool, width: f32) -> Runtime<State> {
    let view: fn(&State, &mut rune::Cx<State>) -> El = if narrow {
        |s, _| missions_screen::view_with_viewport(s, &Palette::new(true), true, 800.0)
    } else {
        |s, _| missions_screen::view_with_viewport(s, &Palette::new(true), false, 800.0)
    };
    let mut rt = Runtime::new(s, view, (width, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..40 {
        rt.frame(0.05);
    }
}

fn info(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no element {key}"))
}

fn right(e: &ElementInfo) -> f32 {
    e.rect[0] + e.rect[2]
}

fn bottom(e: &ElementInfo) -> f32 {
    e.rect[1] + e.rect[3]
}

#[test]
fn the_title_bar_is_the_one_every_screen_has() {
    let l = look();
    let rt = drawn(state(&["a", "b"]), false, 1500.0);
    let band = info(&rt, "missions-header");
    assert_eq!((band.rect[0], band.rect[1], band.rect[2]), (0.0, 0.0, 1500.0), "edge to edge at the top");
    near(band.rect[3], px(&l, &css(".lc-screen__header", "height")), "its height");
    assert!(same(band.fill, l.c(name(&css(".lc-screen__header", "background")))), "on the chrome");
    let title = info(&rt, "missions-title");
    assert_eq!(title.text.as_deref(), Some("Conversations"));
    near(title.rect[0], sides(&l, ".lc-screen__header", "padding")[3], "the title's inset");
    let meta = info(&rt, "missions-meta");
    near(meta.rect[0] - right(&title), px(&l, &css(".lc-screen__header", "gap")), "the count beside it");
    assert_eq!(meta.text.as_deref(), Some("2 conversations"));
}

#[test]
fn the_filters_and_the_list_stand_in_electrons_paddings() {
    let l = look();
    let rt = drawn(state(&["a"]), false, 1500.0);
    let band = info(&rt, "missions-header");
    let [top, _, _, left] = sides(&l, ".lc-filters", "padding");
    let all = info(&rt, "missions-filter-all");
    near(all.rect[1] - bottom(&band), top, "the filters under the bar");
    near(all.rect[0], left, "and in from the edge");
    near(info(&rt, "missions-filter-running").rect[0] - right(&all), px(&l, &css(".lc-filters", "gap")), "between two");
    assert!(same(all.fill, l.c(name(&css(".lc-filter.is-active", "background")))), "the chosen one's ground");
    let [top, side, _, left] = sides(&l, ".lc-screen__scroll", "padding");
    let rows = info(&rt, "missions-rows");
    near(rows.rect[1] - bottom(&all), top, "the list under the filters");
    near(rows.rect[0], left, "the list's left");
    near(1500.0 - right(&rows), side, "and right");
}

#[test]
fn a_rows_columns_are_electrons_grid() {
    let l = look();
    let rt = drawn(state(&["a"]), false, 1500.0);
    let grid = css(".lc-missionrow", "grid-template-columns");
    let widths: Vec<Option<f32>> = grid.split_whitespace().map(|w| w.strip_suffix("px").map(|n| n.parse().unwrap())).collect();
    let gap = px(&l, &css(".lc-missionrow", "gap"));
    let button = info(&rt, "missions-open-a");
    // From the row's end back: state, cost, counts, route, who, when.
    let mut end = right(&button) - sides(&l, ".lc-missionrow", "padding")[1];
    for (key, width) in ["tag", "cost", "stats", "route", "owner", "when"].iter().zip(widths.iter().rev()) {
        let cell = info(&rt, &format!("missions-{key}-a"));
        near(right(&cell), end, key);
        near(cell.rect[2], width.unwrap(), key);
        end -= width.unwrap() + gap;
    }
    let title = info(&rt, "missions-title-a");
    near(title.rect[0] - button.rect[0], sides(&l, ".lc-missionrow", "padding")[3] + widths[0].unwrap() + gap, "the title after the dot's column");
}

#[test]
fn rows_take_two_lines_at_electrons_width_and_from_the_first_frame() {
    let l = look();
    assert!(SHELL_CSS.contains(&format!("@container (max-width: {}px) {{\n  .lc-missionrows .lc-missionrow {{", missions_screen::NARROW_BELOW)));
    let narrow = |rows, window| missions_screen::narrow(rows, window, 268.0, &l);
    assert!(narrow(Some(1240.0), None) && !narrow(Some(1241.0), None), "the list's own width decides");
    assert!(narrow(None, Some(1240.0 + 268.0 + 48.0)) && !narrow(None, Some(1240.0 + 268.0 + 49.0)), "before it is laid out, the window's");
    assert!(!narrow(Some(1300.0), Some(900.0)), "once laid out the window no longer does");
}

#[test]
fn a_box_shows_on_the_row_pointed_at_and_on_every_row_once_one_is_picked() {
    let mut rt = drawn(state(&["a", "b"]), false, 1500.0);
    let shown = |rt: &Runtime<State>, id: &str| info(rt, &format!("missions-pick-{id}")).opacity;
    assert!(shown(&rt, "a") < 0.01 && shown(&rt, "b") < 0.01, "a list at rest shows no boxes");
    let row = info(&rt, "missions-row-a").rect;
    rt.pointer_move(row[0] + row[2] * 0.5, row[1] + row[3] * 0.5);
    settle(&mut rt);
    assert!(shown(&rt, "a") > 0.99 && shown(&rt, "b") < 0.01, "only the row pointed at");
    let (x, y) = rt.find("missions-pick-a").unwrap();
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.pointer_move(1.0, 1.0);
    settle(&mut rt);
    assert!(rt.state.missions.picked.contains("a"));
    assert!(shown(&rt, "a") > 0.99 && shown(&rt, "b") > 0.99, "every row while picking");
}

#[test]
fn a_conversation_waiting_on_the_person_says_what_for_under_its_title() {
    let mut s = state(&["a", "b"]);
    s.pending_approvals = vec![asked("a", "Run npm test")];
    let rt = drawn(s, false, 1500.0);
    let words = info(&rt, "missions-doing-a");
    assert_eq!(words.text.as_deref(), Some("Pending: Run npm test"));
    let title = info(&rt, "missions-title-a");
    near(words.rect[0], title.rect[0], "under the title");
    assert!(words.rect[1] >= bottom(&title));
    assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("missions-doing-b")), "the other waits on nothing");
}

#[test]
fn one_turn_says_its_checkpoints_and_none_says_nothing() {
    let mut s = state(&["a", "b", "c"]);
    s.ledger_summaries.get_mut("a").unwrap().checkpoints = 1;
    s.ledger_summaries.get_mut("b").unwrap().checkpoints = 2;
    let rt = drawn(s, false, 1500.0);
    let said = |id: &str| info(&rt, &format!("missions-stats-{id}")).text.unwrap();
    assert!(said("a").starts_with("1 checkpoint · "), "{}", said("a"));
    assert!(said("b").starts_with("2 checkpoints · "), "{}", said("b"));
    assert!(!said("c").contains("checkpoint"), "{}", said("c"));
}

#[test]
fn an_empty_screen_has_its_icon_and_words_and_no_filters() {
    let rt = drawn(State::default(), false, 1500.0);
    let tile = info(&rt, "missions-empty-tile");
    near(tile.rect[2], px(&look(), &css(".lc-emptystate__icon", "width")), "the tile");
    near(tile.rect[0] + tile.rect[2] * 0.5, 750.0, "in the middle");
    near(tile.rect[1] - bottom(&info(&rt, "missions-header")), 14.0 + 800.0 * 0.14, "14vh down the scroller");
    info(&rt, "missions-empty-inbox");
    assert_eq!(info(&rt, "missions-empty-title").text.as_deref(), Some("No conversations yet"));
    assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("missions-filters")));
}
