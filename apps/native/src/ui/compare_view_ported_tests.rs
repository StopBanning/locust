//! The compare screen's bar, column heads, quiet cells and feet ported from Electron's `CompareView.tsx` (main
//! 3f8b2e0b2), drawn headless through `compare_view::view`. Sizes and colours are read from `shell.css` (main's line
//! named in each comment), words from the component, `App.tsx` and the Electron test named in each `// case:` line.
use super::*;
use crate::look::controls::Look;
use locust_core::compare::{Compare, CompareJudge, CompareKept, CompareSlot, CompareSlotId};
use rune::{Color, ElementInfo, Env, Runtime};
use serde_json::Value;

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const VIEW_TSX: &str = include_str!("../../../desktop/src/renderer/src/components/CompareView.tsx");
const APP_TSX: &str = include_str!("../../../desktop/src/renderer/src/App.tsx");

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
        .flat_map(|line| line.split(';'))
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

fn colour(l: &Look, selector: &str, prop: &str) -> Color {
    l.c(token(decl(selector, prop)))
}

/// The colour token at the end of a `border: 1px solid var(--lc-…)` declaration.
fn edge(l: &Look, selector: &str, prop: &str) -> Color {
    l.c(token(decl(selector, prop).split_whitespace().last().unwrap()))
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

/// A word the component says, read from `source`: the text between `start` and the next `end` after it.
fn said(source: &str, start: &str, end: &str) -> String {
    let at = source.find(start).unwrap_or_else(|| panic!("the component does not say {start}"));
    let rest = &source[at + start.len()..];
    rest[..rest.find(end).unwrap()].to_owned()
}

fn slot(id: CompareSlotId, model: &str, label: &str, missions: &[&str]) -> CompareSlot {
    CompareSlot {
        slot: id,
        route: CompareRoute { runtime: "opencode".into(), model: model.into(), account: None, effort: None, label: Some(label.into()),
            mode: None, instructions: None, why: None, skill: None },
        mission_ids: missions.iter().map(|m| (*m).to_owned()).collect(),
        refused: None,
        retried: vec![],
        folder: None,
    }
}

/// a-failed-column-cannot-be-kept.test.tsx's comparison: Nemotron answered, Ling's provider was down. `change` edits
/// the state before the screen is drawn.
fn screen(change: impl FnOnce(&mut State)) -> Runtime<State> {
    let mut rt = unsettled_screen(change);
    for _ in 0..6 {
        rt.frame(0.05);
    }
    rt
}

/// The same, before its first frame.
fn unsettled_screen(change: impl FnOnce(&mut State)) -> Runtime<State> {
    let mut s = State::default();
    let answered = vec![ledger::Item::Assistant { item_id: "m_a_1".into(), text: "It lets you check out a second branch in its own folder.".into(), r#final: true }];
    s.compare.snapshots.insert("m_a".into(), ledger::Snapshot { tip: "m_a".into(), items: answered, ..Default::default() });
    s.compare.snapshots.insert("m_b".into(), ledger::Snapshot { tip: "m_b".into(), failed: true, ..Default::default() });
    s.compare.compares = vec![Compare {
        compare_id: "cmp_1".into(),
        teammate_id: None,
        prompt: "What does a git worktree let you do?".into(),
        created_at: "2026-09-28T12:00:00.000Z".into(),
        slots: vec![
            slot(CompareSlotId::A, "opencode/nemotron-3-ultra-free", "Nemotron 3 Ultra Free", &["m_a"]),
            slot(CompareSlotId::B, "opencode/ling-3.0-flash-fin-free", "Ling 3.0 Flash Fin Free", &["m_b"]),
        ],
        changes: false,
        changes_in: None,
        blind: false,
        kept: None,
        judge: None,
        base: None,
        rerun_of: None,
        reruns: vec![],
        settled: false,
        point_drafts: vec![],
    }];
    crate::pages::show(&mut s, crate::pages::Page::Compare);
    s.compare.active_id = Some("cmp_1".into());
    s.compare.loaded = true;
    change(&mut s);
    Runtime::new(s, |s: &State, _: &mut Cx<State>| col().w_full().h_full().child(view(s, &Palette::new(true))), (1400.0, 1600.0), Env::new(true, 1.0))
}

fn cmp(s: &mut State) -> &mut Compare {
    &mut s.compare.compares[0]
}

fn info(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key} on screen"))
}

fn has(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().into_iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

/// The words drawn inside the element keyed `key`.
fn text_in(rt: &Runtime<State>, key: &str) -> Vec<String> {
    let [x, y, w, h] = info(rt, key).rect;
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| {
            let (cx, cy) = (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0);
            (cx >= x && cx <= x + w && cy >= y && cy <= y + h).then_some(e.text?)
        })
        .collect()
}

/// The first text drawn inside the element keyed `key`.
fn words_of(rt: &Runtime<State>, key: &str) -> ElementInfo {
    let [x, y, w, h] = info(rt, key).rect;
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.text.is_some())
        .find(|e| e.rect[0] >= x - 0.5 && e.rect[1] >= y - 0.5 && e.rect[0] + e.rect[2] <= x + w + 0.5 && e.rect[1] + e.rect[3] <= y + h + 0.5)
        .unwrap_or_else(|| panic!("no words in {key}"))
}

fn node(rt: &Runtime<State>, key: &str) -> Value {
    fn walk(v: &Value, key: &str) -> Option<Value> {
        if v["key"].as_str() == Some(key) {
            return Some(v.clone());
        }
        v["children"].as_array().into_iter().flatten().find_map(|c| walk(c, key))
    }
    walk(&rt.accessibility_json(), key).unwrap_or_else(|| panic!("no {key} in the accessibility tree"))
}

fn in_state(rt: &Runtime<State>, key: &str, state: &str) -> bool {
    node(rt, key)["states"].as_array().into_iter().flatten().any(|s| s == state)
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let r = info(rt, key).rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..6 {
        rt.frame(0.05);
    }
}

// case: is offered on a finished answer and refused on a failed one, saying why
#[test]
fn keep_is_offered_on_a_finished_answer_and_a_failed_one_offers_try_again() {
    let rt = screen(|_| {});
    // One Keep, pressable, under the answer that finished.
    assert!(has(&rt, "compare-keep-a") && !in_state(&rt, "compare-keep-a", "disabled"));
    assert!(!has(&rt, "compare-keep-b"), "the failed column has no Keep");
    // Try again where Keep would be, saying what it does.
    let again = info(&rt, "compare-retry-b");
    let title = said(VIEW_TSX, "title=\"Ask it again, on the same model.", "\"");
    assert_eq!(again.help.as_deref(), Some(format!("Ask it again, on the same model.{title}").as_str()));
    assert!(!in_state(&rt, "compare-retry-b", "disabled"));
    assert!(!has(&rt, "compare-retry-a"));
    // Copy is there for both, and pressable only where there are words.
    assert_eq!(info(&rt, "compare-copy-a").label.as_deref(), Some("Copy Nemotron 3 Ultra Free's answer"));
    assert_eq!(info(&rt, "compare-copy-b").label.as_deref(), Some("Copy Ling 3.0 Flash Fin Free's answer"));
    assert!(!in_state(&rt, "compare-copy-a", "disabled"));
    assert!(in_state(&rt, "compare-copy-b", "disabled"));
    // (Its Focus tools are not ported: see the report.)
    assert_eq!(
        info(&rt, "compare-bar-said").text.as_deref().map(|t| t.split(". ").next().unwrap().to_owned()),
        Some("Comparing Nemotron 3 Ultra Free and Ling 3.0 Flash Fin Free".to_owned())
    );
}

#[test]
fn the_bar_is_muted_description_type_with_its_padding_and_no_way_back_before_keeping() {
    // CompareView.tsx:309-329; `.lc-compare__bar` (shell.css:14467-14475), `.lc-compare__problem` (14482-14484);
    // App.tsx:9880-9882: no onBack before one is kept.
    let l = look();
    let rt = screen(|s| s.compare.problem = Some("Could not keep it.".into()));
    let bar = info(&rt, "compare-bar");
    let [top, right, _, left] = sides(&l, ".lc-compare__bar");
    let words = info(&rt, "compare-bar-said");
    assert!(near(words.rect[0] - bar.rect[0], left), "{left} in");
    assert!(words.rect[1] - bar.rect[1] >= top - 0.5, "{top} above");
    assert!(same(words.text_color.unwrap(), colour(&l, ".lc-compare__bar", "color")));
    assert!(near(l.ty.body.size, length(&l, decl(".lc-compare__bar", "font-size"))));
    let problem = info(&rt, "compare-problem");
    assert!(same(problem.text_color.unwrap(), colour(&l, ".lc-compare__problem", "color")), "the problem in amber");
    assert!(near(problem.rect[0] - (words.rect[0] + words.rect[2]), length(&l, decl(".lc-compare__bar", "gap"))));
    assert!(near(bar.rect[0] + bar.rect[2] - (problem.rect[0] + problem.rect[2]), right), "{right} from the right");
    assert!(!has(&rt, "compare-back"), "no way back before one is kept");
}

#[test]
fn a_benchmarks_run_says_so_and_its_way_back_is_to_the_benchmark() {
    // CompareView.tsx:312; App.tsx:9880, 9883.
    let mut rt = screen(|s| cmp(s).rerun_of = Some("cmp_origin".into()));
    let lead = said(VIEW_TSX, "compare.rerunOf === undefined ? 'Comparing' : '", "'");
    assert!(info(&rt, "compare-bar-said").text.unwrap().starts_with(&format!("{lead} Nemotron 3 Ultra Free")));
    let back_words = said(APP_TSX, "comparing.rerunOf !== undefined ? { backLabel: '", "'");
    assert!(text_in(&rt, "compare-back").contains(&back_words), "{back_words}");
    assert!(!has(&rt, "compare-rerun-back"), "no second way back in the body");
    assert!(!has(&rt, "compare-keep-a") && !has(&rt, "compare-retry-b"), "a measurement: nothing kept or asked again");
    press(&mut rt, "compare-back");
    assert_eq!(rt.state.compare.active_id.as_deref(), Some("cmp_origin"));
}

#[test]
fn once_kept_its_head_is_ruled_lime_its_foot_says_kept_and_back_returns_to_the_conversation() {
    // CompareView.tsx:156, 360, 624-626; `.lc-compare__head.is-kept` (shell.css:14943-14945), `.lc-compare__kept`
    // (15149-15155); App.tsx:9882.
    let l = look();
    let mut rt = screen(|s| cmp(s).kept = Some(CompareKept { slot: CompareSlotId::A, at: "2026-09-28T12:05:00.000Z".into(), brought: None }));
    assert!(same(info(&rt, "compare-head-a").border, l.c(token(decl(".lc-compare__head.is-kept", "border-bottom-color")))));
    assert!(same(info(&rt, "compare-head-b").border, edge(&l, ".lc-compare__head", "border-bottom")));
    let kept = info(&rt, "compare-kept-a");
    let words = words_of(&rt, "compare-kept-a");
    assert_eq!(words.text.as_deref(), Some(said(VIEW_TSX, "<span className=\"lc-compare__kept lc-mono\">", "<").as_str()));
    assert!(same(kept.border, edge(&l, ".lc-compare__kept", "border")) && near(kept.radius, length(&l, decl(".lc-compare__kept", "border-radius"))));
    let [top, _, _, left] = sides(&l, ".lc-compare__kept");
    assert!(near(words.rect[0] - kept.rect[0], left + 1.0) && near(words.rect[1] - kept.rect[1], top + 1.0), "{left} by {top} inside its edge");
    assert!(same(words.text_color.unwrap(), colour(&l, ".lc-compare__kept", "color")));
    assert!(near(l.ty.mono.size, length(&l, decl(".lc-compare__kept", "font-size"))));
    assert!(!has(&rt, "compare-kept-b") && !has(&rt, "compare-keep-a") && !has(&rt, "compare-keep-b"));
    assert!(!text_in(&rt, "compare-head-a").contains(&"Kept".to_owned()), "Kept is said in the foot, not the head");
    let back = said(VIEW_TSX, "backLabel = '", "'");
    assert!(text_in(&rt, "compare-back").contains(&back), "{back}");
    press(&mut rt, "compare-back");
    assert_eq!(rt.state.compare.active_id, None);
}

#[test]
fn a_head_is_its_mark_name_runtime_in_mono_and_its_state_as_a_pill() {
    // CompareView.tsx:360-377; `.lc-compare__head` (shell.css:14882-14892), `__runtime` (14956-14963), `__state`
    // (14986-14997).
    let l = look();
    let rt = screen(|_| {});
    let head = info(&rt, "compare-head-a");
    let mark = info(&rt, "compare-mark-a");
    assert!(near(mark.rect[2], 13.0) && near(mark.rect[3], 13.0), "RuntimeMark size={{13}}");
    let runtime = info(&rt, "compare-runtime-a");
    assert_eq!(runtime.text.as_deref(), Some("OpenCode"));
    assert!(same(runtime.text_color.unwrap(), colour(&l, ".lc-compare__runtime", "color")));
    assert!(near(l.ty.mono.size, length(&l, decl(".lc-compare__runtime", "font-size"))));
    let state = info(&rt, "compare-state-a");
    let state_words = words_of(&rt, "compare-state-a");
    assert_eq!(state_words.text.as_deref(), Some("done"));
    assert!(same(state.border, edge(&l, ".lc-compare__state", "border")) && state.radius >= state.rect[3] / 2.0 - 0.5, "a pill");
    let [top, _, _, left] = sides(&l, ".lc-compare__state");
    assert!(near(state_words.rect[0] - state.rect[0], left + 1.0), "{left} in, past the edge");
    assert!(state.rect[3] >= state_words.rect[3] + 2.0 * (top + 1.0) - 0.5);
    assert!(same(state_words.text_color.unwrap(), colour(&l, ".lc-compare__state", "color")));
    // Space-3 between them, the mark first.
    let gap = length(&l, decl(".lc-compare__head", "gap"));
    assert!(mark.rect[0] < runtime.rect[0] && runtime.rect[0] < state.rect[0]);
    assert!(near(state.rect[0] - (runtime.rect[0] + runtime.rect[2]), gap) || state.rect[0] > runtime.rect[0] + runtime.rect[2], "{gap} apart");
    assert!(same(head.border, edge(&l, ".lc-compare__head", "border-bottom")), "the card-coloured rule under it");
    // Refused before it ran: App.tsx:5568.
    let rt = screen(|s| {
        let column = &mut cmp(s).slots[1];
        column.mission_ids.clear();
        column.refused = Some("Its account is signed out.".into());
    });
    let words = said(APP_TSX, "column.refused === undefined ? 'waiting' : '", "'");
    assert_eq!(words_of(&rt, "compare-state-b").text.as_deref(), Some(words.as_str()));
}

#[test]
fn the_judges_pick_is_a_pill_in_the_head() {
    // CompareView.tsx:364-366; `.lc-compare__judgebadge` (shell.css:23261-23270).
    let l = look();
    let rt = screen(|s| {
        let items = vec![ledger::Item::Assistant { item_id: "m_j_1".into(), text: "I would keep Answer A.".into(), r#final: true }];
        s.compare.snapshots.insert("m_j".into(), ledger::Snapshot { tip: "m_j".into(), items, ..Default::default() });
        s.compare.snapshots.insert("m_b".into(), ledger::Snapshot { tip: "m_b".into(), items: vec![ledger::Item::Assistant { item_id: "m_b_1".into(), text: "Another.".into(), r#final: true }], ..Default::default() });
        cmp(s).judge = Some(CompareJudge {
            route: CompareRoute { runtime: "opencode".into(), model: "opencode/nemotron-3-ultra-free".into(), account: None, effort: None, label: None, mode: None, instructions: None, why: None, skill: None },
            mission_ids: vec!["m_j".into()],
            criteria: None,
            panel: vec![],
            panel_mission_ids: vec![],
        });
    });
    let badge = info(&rt, "compare-judgebadge-a");
    let words = words_of(&rt, "compare-judgebadge-a");
    assert_eq!(words.text.as_deref(), Some("Judge's pick"));
    assert_eq!(badge.help.as_deref(), Some(said(VIEW_TSX, "<span className=\"lc-compare__judgebadge\" title=\"", "\"").as_str()));
    assert!(same(badge.border, edge(&l, ".lc-compare__judgebadge", "border")) && badge.radius >= badge.rect[3] / 2.0 - 0.5);
    let [top, _, _, left] = sides(&l, ".lc-compare__judgebadge");
    assert!(near(words.rect[0] - badge.rect[0], left + 1.0), "{left} in, past the edge");
    let font = judge_badge_style(&l);
    assert!(near(font.size, length(&l, decl(".lc-compare__judgebadge", "font-size"))) && near(font.line_height, length(&l, decl(".lc-compare__judgebadge", "line-height"))));
    assert!(near(badge.rect[3], font.line_height + 2.0 * (top + 1.0)));
    assert!(same(words.text_color.unwrap(), colour(&l, ".lc-compare__judgebadge", "color")));
    assert!(!has(&rt, "compare-judgebadge-b"));
}

#[test]
fn copy_is_a_quiet_tool_that_copies_and_shows_its_check() {
    // CompareView.tsx:284-288, 378-388; `.lc-compare__tool` (shell.css:14918-14941).
    let l = look();
    let mut rt = screen(|_| {});
    let tool = info(&rt, "compare-copy-a");
    assert!(near(tool.rect[2], length(&l, decl(".lc-compare__tool", "width"))) && near(tool.rect[3], length(&l, decl(".lc-compare__tool", "height"))));
    assert!(near(tool.radius, length(&l, decl(".lc-compare__tool", "border-radius"))) && tool.fill.a < 0.01);
    assert_eq!(tool.help.as_deref(), Some("Copy its answer."));
    let none = info(&rt, "compare-copy-b");
    assert_eq!(none.help.as_deref(), Some("No answer to copy yet."));
    assert!(near(none.opacity, decl(".lc-compare__tool:disabled", "opacity").parse().unwrap()), "dimmed with nothing to copy");
    press(&mut rt, "compare-copy-a");
    assert!(rt.state.compare.copied.as_ref().is_some_and(|(_, slot, _)| *slot == CompareSlotId::A));
    assert_eq!(info(&rt, "compare-copy-a").help.as_deref(), Some("Copied."));
    press(&mut rt, "compare-copy-b");
    assert!(rt.state.compare.copied.as_ref().is_some_and(|(_, slot, _)| *slot == CompareSlotId::A), "nothing copied from an empty column");
    // Another comparison opened within the hold: its column A was not copied.
    rt.update(|s, _| {
        s.compare.compares[0].compare_id = "cmp_2".into();
        s.compare.active_id = Some("cmp_2".into());
    });
    rt.frame(0.05);
    assert_eq!(info(&rt, "compare-copy-a").help.as_deref(), Some("Copy its answer."));
}

#[test]
fn a_cell_with_no_answer_says_so_quietly() {
    // CompareView.tsx:421-426; `.lc-compare__quiet` (shell.css:15099-15103).
    let l = look();
    let quiet = colour(&l, ".lc-compare__quiet", "color");
    let rt = screen(|_| {});
    let failed = info(&rt, "compare-said-b");
    assert_eq!(failed.text.as_deref(), Some(said(VIEW_TSX, "cell.running ? 'Starting…' : '", "'").as_str()));
    assert!(same(failed.text_color.unwrap(), quiet) && near(l.ty.body.size, length(&l, decl(".lc-compare__quiet", "font-size"))));
    assert!(!same(words_of(&rt, "compare-said-a").text_color.unwrap(), quiet), "an answer is not quiet");
    let rt = screen(|s| {
        s.compare.snapshots.insert("m_b".into(), ledger::Snapshot { tip: "m_b".into(), running: true, ..Default::default() });
    });
    assert_eq!(info(&rt, "compare-said-b").text.as_deref(), Some(said(VIEW_TSX, "{cell.running ? '", "'").as_str()));
    let rt = screen(|s| cmp(s).slots[1].mission_ids.clear());
    assert_eq!(info(&rt, "compare-said-b").text.as_deref(), Some(said(VIEW_TSX, "column.refused : '", "'").as_str()));
    let rt = screen(|s| {
        let column = &mut cmp(s).slots[1];
        column.mission_ids.clear();
        column.refused = Some("Its account is signed out.".into());
    });
    let refused = info(&rt, "compare-said-b");
    assert_eq!(refused.text.as_deref(), Some("Its account is signed out."));
    assert!(same(refused.text_color.unwrap(), quiet));
}

#[test]
fn keep_is_the_primary_button() {
    // CompareView.tsx:606-620: `.lc-primarybutton` (shell.css:11317).
    let l = look();
    let rt = screen(|_| {});
    let keep = info(&rt, "compare-keep-a");
    assert!(same(keep.fill, colour(&l, ".lc-primarybutton", "background")), "the primary fill, not lime");
    assert_eq!(text_in(&rt, "compare-keep-a"), vec!["Keep this one".to_owned()]);
}

// case: CompareView.tsx:386–399 gives the focus button the width, and :349–358 lets a rail take it next.
#[test]
fn the_focus_tool_rails_other_answers_and_can_show_each_answer_again() {
    let l = look();
    let rail_width = length(&l, decl(".lc-compare", "--lc-compare-rail"));
    let mut rt = screen(|_| {});
    for _ in 0..20 { rt.frame(0.05); }
    let a = info(&rt, "compare-col-a").rect;
    let b = info(&rt, "compare-col-b").rect;
    assert!(near(a[2], b[2]), "the unselected answers share the width: {a:?}, {b:?}");
    press(&mut rt, "compare-focus-a");
    assert!(near(info(&rt, "compare-rail-b").rect[2], rail_width));
    assert!(info(&rt, "compare-col-a").rect[2] > a[2]);
    assert!(!has(&rt, "compare-body-b") && !has(&rt, "compare-retry-b"));
    assert_eq!(info(&rt, "compare-focus-a").label.as_deref(), Some(said(VIEW_TSX, "aria-label={focused === column.slot ? '", "'").as_str()));
    press(&mut rt, "compare-rail-b");
    assert!(has(&rt, "compare-rail-a") && has(&rt, "compare-body-b") && !has(&rt, "compare-body-a"));
    press(&mut rt, "compare-focus-b");
    // Width is animated by the window's existing layout spring. Compare the settled track, not an in-flight sample.
    for _ in 0..20 { rt.frame(0.05); }
    assert!(near(info(&rt, "compare-col-a").rect[2], a[2]), "restored track {:?}, starting {a:?}", info(&rt, "compare-col-a").rect);
    assert!(!rt.frame(0.05), "no extra paint after the focus layout settles");
    assert!(has(&rt, "compare-body-b") && has(&rt, "compare-retry-b"));
}

// case: shell.css:14501–14509,14869–14892 use one unboxed grid with one rule between columns.
#[test]
fn compare_columns_are_divided_unboxed_and_scroll_when_their_minimum_exceeds_the_window() {
    let l = look();
    let min = length(&l, decl(".lc-compare", "--lc-compare-min"));
    let mut rt = screen(|_| {});
    let heads = info(&rt, "compare-heads").rect;
    let a = info(&rt, "compare-col-a");
    let b = info(&rt, "compare-col-b");
    assert!(a.fill.a < 0.01 && b.fill.a < 0.01);
    assert!(near(a.rect[0] + a.rect[2], b.rect[0]), "adjacent columns have a rule, not a gap");
    assert!(same(b.border, edge(&l, ".lc-compare__cell + .lc-compare__cell", "border-left")));
    assert!(same(info(&rt, "compare-head-a").fill, colour(&l, ".lc-compare__head", "background")));
    assert!(near(info(&rt, "compare-head-a").rect[1], heads[1]));
    rt.set_viewport((480.0, 700.0), 1.0);
    for _ in 0..16 { rt.frame(0.05); }
    assert!(near(info(&rt, "compare-col-a").rect[2], min), "A: {:?}; port {:?}", info(&rt, "compare-col-a").rect, info(&rt, "compare-scroll").rect);
    assert!(near(info(&rt, "compare-col-b").rect[2], min));
    let previous = info(&rt, "compare-col-b").rect[0];
    rt.update(|_, tx| tx.scroll_to_instant("compare-scroll", 134.0, 0.0));
    for _ in 0..16 { rt.frame(0.05); }
    assert!(info(&rt, "compare-col-b").rect[0] < previous);
}

// `.lc-compare__name` (shell.css:14947-14954) is `min-width: 0` with an ellipsis: a long name is cut before its state.
#[test]
fn a_long_name_in_a_narrow_column_is_cut_before_its_state() {
    let mut rt = screen(|s| cmp(s).slots[1].route.label = Some("Nemotron 3 Ultra Free With A Very Long Name Indeed · High".into()));
    rt.set_viewport((480.0, 700.0), 1.0);
    for _ in 0..16 { rt.frame(0.05); }
    for letter in ["a", "b"] {
        let name = info(&rt, &format!("compare-name-text-{letter}")).rect;
        let state = info(&rt, &format!("compare-state-{letter}")).rect;
        let head = info(&rt, &format!("compare-head-{letter}")).rect;
        assert!(name[0] + name[2] <= state[0] + 0.5, "{letter}: the name {name:?} ends before its state {state:?}");
        assert!(name[2] > 40.0, "{letter}: and is still there to read, {name:?}");
        assert!(state[0] + state[2] <= head[0] + head[2], "{letter}: the state stays inside the head");
    }
}

// Seen in the window on 22 December: a comparison opened with its columns at their least width and the rest of the
// pane empty and a long name drawn over "working", then glided out to full width. A grid in Electron (shell.css:14501-14507) is never seen at another width.
#[test]
fn a_comparison_is_not_seen_before_its_columns_have_their_width() {
    let settled = info(&screen(|_| {}), "compare-col-a").rect[2];
    let mut rt = unsettled_screen(|_| {});
    let mut seen = 0;
    for frame in 0..6 {
        rt.frame(0.016);
        let column = info(&rt, "compare-col-a");
        if column.opacity > 0.01 {
            assert!(column.opacity > 0.99, "frame {frame}: it does not fade in, {}", column.opacity);
            seen += 1;
            assert!(near(column.rect[2], settled), "frame {frame}: {:?}, settled at {settled}", column.rect);
        }
    }
    assert!(seen >= 4, "and it is there at once: seen in {seen} of 6 frames");
}

// case: shell.css:15105–15124 keeps the feet under the scroll and horizontally aligned with their heads.
#[test]
fn the_compare_feet_stay_below_the_scroll_and_follow_its_horizontal_offset() {
    let mut rt = screen(|s| {
        let snapshot = s.compare.snapshots.get_mut("m_a").unwrap();
        if let ledger::Item::Assistant { text, .. } = &mut snapshot.items[0] {
            *text = "A substantial answer.\n".repeat(120);
        }
    });
    rt.set_viewport((490.0, 700.0), 1.0);
    for _ in 0..16 { rt.frame(0.05); }
    let port = info(&rt, "compare-scroll").rect;
    let feet = info(&rt, "compare-feet").rect;
    let foot = info(&rt, "compare-foot-b").rect;
    assert!(near(feet[1], port[1] + port[3]), "{feet:?} after {port:?}");
    assert!(near(foot[0], info(&rt, "compare-col-b").rect[0]));
    rt.update(|_, tx| tx.scroll_to_instant("compare-scroll", 87.0, 400.0));
    for _ in 0..16 { rt.frame(0.05); }
    let moved = info(&rt, "compare-foot-b").rect;
    assert!(near(moved[0], foot[0] - 87.0) && near(moved[1], foot[1]), "{moved:?} from {foot:?}");
    assert!(near(moved[0], info(&rt, "compare-col-b").rect[0]));
}

// case: CompareView.tsx:404–408 and shell.css:14999–15018 show the common question across both columns.
#[test]
fn the_comparison_question_is_one_centered_bubble_below_the_heads() {
    let l = look();
    let rt = screen(|_| {});
    let question = info(&rt, "compare-question");
    let head = info(&rt, "compare-head-a").rect;
    let column = info(&rt, "compare-col-a").rect;
    let grid = info(&rt, "compare-turn-grid").rect;
    assert!(head[1] + head[3] <= question.rect[1] && question.rect[1] + question.rect[3] <= column[1]);
    assert!(near(question.rect[0] + question.rect[2] / 2.0, grid[0] + grid[2] / 2.0));
    assert!(same(question.fill, colour(&l, ".lc-compare__ask", "background")));
    assert!(near(question.radius, length(&l, decl(".lc-compare__ask", "border-radius"))));
}

// case: CompareView.tsx:544–575 shows the model's across-comparison record only once a reply is kept.
#[test]
fn keeping_one_brings_up_the_comparison_record_with_unreported_cells_blank() {
    let rt = screen(|_| {});
    assert!(!has(&rt, "compare-record"));
    let rt = screen(|s| {
        cmp(s).kept = Some(CompareKept { slot: CompareSlotId::A, at: "2026-09-28T12:05:00.000Z".into(), brought: None });
    });
    let words = text_in(&rt, "compare-record");
    for expected in ["YOUR RECORD", "Model", "Kept", "Typical time", "Typical tokens", "1 of 1", "0 of 1"] {
        assert!(words.iter().any(|w| w == expected), "{expected}: {words:?}");
    }
    assert_eq!(words.iter().filter(|w| *w == "—").count(), 4);
}

// case: App.tsx:5603–5606 takes each ask once from the longest column; CompareView.tsx:404–426 places its own cells under it.
#[test]
fn the_followup_has_its_own_bubble_and_does_not_erase_an_earlier_answer() {
    let rt = screen(|s| {
        cmp(s).slots[0].mission_ids.push("m_a2".into());
        s.compare.snapshots.insert("m_a2".into(), ledger::Snapshot {
            tip: "m_a2".into(),
            items: vec![
                ledger::Item::User("What does a git worktree let you do?".into()),
                ledger::Item::Assistant { item_id: "m_a_1".into(), text: "Earlier words must not repeat.".into(), r#final: true },
                ledger::Item::User("Which branch changed?".into()),
                ledger::Item::Assistant { item_id: "m_a_2".into(), text: "The docs branch.".into(), r#final: true },
            ],
            timings: vec![
                locust_core::time_marker::TurnTiming { before_item: 0, ..Default::default() },
                locust_core::time_marker::TurnTiming { before_item: 2, ..Default::default() },
            ],
            turn_metas: vec![ledger::Metadata { mission_id: "m_a2".into(), prompt: "Which branch changed?".into(), ..Default::default() }],
            ..Default::default()
        });
    });
    let question = info(&rt, "compare-question");
    let first = words_of(&rt, "compare-said-a-0");
    let second_question = info(&rt, "compare-question-1");
    let second = words_of(&rt, "compare-said-a");
    assert!(question.rect[1] < first.rect[1] && first.rect[1] < second_question.rect[1] && second_question.rect[1] < second.rect[1]);
    assert_eq!(first.text.as_deref(), Some("It lets you check out a second branch in its own folder."));
    assert_eq!(second_question.text.as_deref(), Some("Which branch changed?"));
    assert_eq!(second.text.as_deref(), Some("The docs branch."));
    assert_eq!(info(&rt, "compare-said-b").text.as_deref(), Some("Not asked this."));
}

#[test]
fn scorecard_shows_the_panel_consensus_dots_and_lead_words() {
    // apps/desktop/src/renderer/src/three-judges-vote.test.tsx:87
    // case: draws each point as the vote, a dot a judge, and names the three
    let mut rt = scored_panel();
    rt.update(|s, _| {
        let judge = cmp(s).judge.as_mut().unwrap();
        judge.route.label = Some("Codex".into());
        judge.panel[0].route.label = Some("Ling 3.1".into());
        judge.panel[1].route.label = Some("Nemotron".into());
        for i in 1..=3 {
            let snap = s.compare.snapshots.get_mut(&format!("judge-{i}")).unwrap();
            let text = format!("Keep answer A.\nSCORE A 1: {} — Names merge sort.\nSCORE B 1: not met — No example.", if i < 3 { "met" } else { "not met" });
            snap.items = vec![ledger::Item::Assistant { item_id: format!("said-{i}"), text, r#final: true }];
        }
    });
    for _ in 0..20 { rt.frame(0.05); }
    let words = text_in(&rt, "compare-judge-view").join(" ");
    assert!(words.contains("THE JUDGES' VIEW · Codex, Ling 3.1 and Nemotron"), "{words}");
    assert!(words.contains("The words below are Codex's."), "{words}");
    let elements = rt.elements();
    assert!(elements.iter().any(|e| e.label.as_deref() == Some("2 of 3 judges said met") && e.role == "img"));
    assert_eq!(elements.iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("compare-verdict-") && k.contains("-vote-"))).count(), 6);
}

fn scored_panel() -> Runtime<State> {
    use locust_core::compare::JudgePanelMember;
    screen(|s| {
        let route = CompareRoute::new("opencode", "judge");
        cmp(s).judge = Some(CompareJudge {
            route: route.clone(),
            mission_ids: vec!["judge-1".into()],
            criteria: Some("Names a stable sort ×2".into()),
            panel: vec![
                JudgePanelMember { route: route.clone(), mission_id: "judge-2".into() },
                JudgePanelMember { route, mission_id: "judge-3".into() },
            ],
            panel_mission_ids: vec![],
        });
        for i in 1..=3 {
            let id = format!("judge-{i}");
            let text = format!("SCORE A 1: {} — Names merge sort.\nSCORE B 1: not met — No example.",
                if i < 3 { "met" } else { "not met" });
            s.compare.snapshots.insert(id.clone(), ledger::Snapshot {
                tip: id, items: vec![ledger::Item::Assistant { item_id: format!("said-{i}"), text, r#final: true }],
                ..Default::default()
            });
        }
    })
}

// case: CompareView.tsx:487–499 and shell.css:14540–14548, the judgement sits in an unboxed band under the answers.
#[test]
fn the_judges_view_is_an_unboxed_720_wide_band() {
    let mut rt = scored_panel();
    for _ in 0..20 { rt.frame(0.05); }
    let l = look();
    let view = info(&rt, "compare-judge-view");
    assert_eq!(view.fill, Color::TRANSPARENT);
    assert_eq!(view.border_width, 0.0);
    assert!(near(view.rect[2], length(&l, decl(".lc-compare__checkacross", "max-width"))), "{:?}", view.rect);
    let table = info(&rt, "compare-scorecard").rect;
    assert!(near(table[0] - view.rect[0], l.t.px("space-5") * 2.0));
}

// case: CompareView.tsx:847–935 and shell.css:14603–14709, the table shows verdicts, counted dots and a sole best.
#[test]
fn the_scorecard_has_weighted_votes_and_a_table_instead_of_a_filled_card() {
    let rt = scored_panel();
    let l = look();
    let shell = info(&rt, "compare-scorecard");
    let table = info(&rt, "compare-scorecard-table");
    assert_eq!(shell.fill, Color::TRANSPARENT);
    assert_eq!(table.role, "table");
    let met = info(&rt, "compare-verdict-a-0");
    let missed = info(&rt, "compare-verdict-b-0");
    assert_eq!(met.text_color, Some(colour(&l, ".lc-compare__verdict.is-met", "color")));
    assert_eq!(missed.text_color, Some(colour(&l, ".lc-compare__verdict.is-missed", "color")));
    let dot = info(&rt, "compare-verdict-a-0-vote-1");
    assert!(near(dot.rect[2], length(&l, decl(".lc-compare__vote", "width"))));
    assert_eq!(dot.fill, colour(&l, ".lc-compare__vote.is-met", "background"));
    assert_eq!(info(&rt, "compare-verdict-a-0-vote-2").fill, Color::TRANSPARENT);
    let all = rt.elements();
    assert!(all.iter().any(|e| e.label.as_deref() == Some("2 of 3 judges said met") && e.role == "img"));
    assert!(all.iter().any(|e| e.text.as_deref() == Some("×2") && e.help.as_deref() == Some("Counts 2 times in the score")));
    assert!(all.iter().any(|e| e.text.as_deref() == Some("2 of 2") && e.text_color == met.text_color));
    assert!(!text_in(&rt, "compare-scorecard").iter().any(|word| word.contains("(2 of 3 judges said met)")));
}

// case: the copy check goes when its hold ends, and the poll that sees it go asks for the window to be built again
#[test]
fn the_copy_check_goes_when_its_hold_ends() {
    let hold = crate::look::motion::COMPARE_COPY_RECEIPT_HOLD;
    let mut s = State::default();
    s.compare.copied = Some(("cmp_1".into(), CompareSlotId::A, std::time::Instant::now()));
    assert!(!poll(&mut s), "within its hold the check stands and nothing asks for a rebuild");
    assert!(s.compare.copied.is_some());
    let ended = std::time::Instant::now().checked_sub(hold + std::time::Duration::from_millis(10)).unwrap();
    s.compare.copied = Some(("cmp_1".into(), CompareSlotId::A, ended));
    assert!(poll(&mut s), "the poll at the end of the hold rebuilds the window");
    assert!(s.compare.copied.is_none(), "and the check is gone");
}

#[test]
fn a_comparison_draws_the_recorded_replies_and_thought_in_order_without_the_shared_ask_twice() {
    // case: CompareView.tsx:404–449 draws the ask once and each cell through ThreadItems.
    // shell.css:15051–15060 hides the face gutter inside each comparison answer.
    assert!(VIEW_TSX.contains("items={cell.items}") && VIEW_TSX.contains("faces={false}"));
    let rt = screen(|s| {
        let snapshot = s.compare.snapshots.get_mut("m_a").unwrap();
        snapshot.items = vec![
            ledger::Item::Assistant { item_id: "earlier".into(), text: "An earlier turn must not appear.".into(), r#final: true },
            ledger::Item::User("What does a git worktree let you do?".into()),
            ledger::Item::Assistant { item_id: "prelude".into(), text: "**First answer**".into(), r#final: true },
            ledger::Item::Thought { id: "compare_thought".into(), text: String::new(), duration_ms: Some(3000) },
            ledger::Item::Assistant { item_id: "finish".into(), text: "Second answer".into(), r#final: true },
        ];
    });
    let words = text_in(&rt, "compare-said-a");
    assert_eq!(words, ["First answer", "Thought for 3s", "Second answer"]);
    assert_eq!(text_in(&rt, "compare-question"), ["What does a git worktree let you do?"]);
}

#[test]
fn a_column_that_only_thought_is_not_an_empty_answer() {
    // case: CompareView.tsx:424–439 checks the cell's items, not the column's Copy text.
    let rt = screen(|s| {
        s.compare.snapshots.get_mut("m_b").unwrap().items = vec![
            ledger::Item::Thought { id: "compare_thought_b".into(), text: String::new(), duration_ms: Some(3000) },
        ];
    });
    assert_eq!(text_in(&rt, "compare-said-b"), ["Thought for 3s"]);
    assert_eq!(info(&rt, "compare-copy-b").help.as_deref(), Some("No answer to copy yet."));
}


// CompareView.tsx:597: a Keep in flight disables Try again on every column until its reply lands.
#[test]
fn retry_does_not_reach_the_store_while_keep_is_waiting_for_its_receipt() {
    let root = std::env::temp_dir().join(format!("compare-retry-held-{}", locust_core::invariants::unique_nanos()));
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let cmp_store = locust_core::compare::CompareStore::from_store(&store).unwrap();
    let mut rt = screen(|s| {
        let shown = s.compare.compares[0].clone();
        let saved = cmp_store.create(CreateCompareInput {
            teammate_id: None, prompt: shown.prompt.clone(),
            routes: shown.slots.iter().map(|c| c.route.clone()).collect(),
            changes: false, changes_in: None, blind: false, base: None, rerun_of: None,
        }).unwrap();
        let saved = cmp_store.add_turn(&saved.compare_id, CompareSlotId::A, "m_a").unwrap();
        let saved = cmp_store.add_turn(&saved.compare_id, CompareSlotId::B, "m_b").unwrap();
        // The worker completed Keep and wrote the receipt. The window has not read that result yet.
        cmp_store.keep(&saved.compare_id, CompareSlotId::A, None).unwrap();
        s.data = Some(store.clone());
        s.compare.active_id = Some(saved.compare_id.clone());
        s.compare.compares = vec![saved.clone()];
        s.compare.file_request = Some(FileRequest {
            store: store.clone(), page_visit: s.page_visit,
            draft_key: None, draft_words: None, project: None,
            compare: Some(saved.compare_id), action: FileAction::Keep(CompareSlotId::A),
        });
    });
    // The old press would reach retry_column, which reads the durable kept receipt and sets its refusal.
    assert!(rt.state.compare.problem.is_none());
    press(&mut rt, "compare-retry-b");
    assert!(rt.state.compare.retry_admission.is_none(), "the blocked press must not start a retry admission");
    rt.update(|s, _| await_admissions(s));
    assert!(rt.state.compare.problem.is_none(), "the blocked press must not call retry");
    // A press already on its way when the Keep began finds the button gone but the call made.
    rt.update(|s, _| retry_column(s, CompareSlotId::B));
    assert!(rt.state.compare.retry_admission.is_none(), "a retry that arrives anyway is held too");
    rt.update(|s, _| await_admissions(s));
    assert!(rt.state.compare.problem.is_none(), "a retry that arrives anyway is held too");
    assert!(in_state(&rt, "compare-retry-b", "disabled"));
    assert!(in_state(&rt, "compare-keep-a", "disabled"));
    let id = rt.state.compare.active_id.clone().unwrap();
    assert_eq!(cmp_store.get(&id).unwrap().unwrap().kept.unwrap().slot, CompareSlotId::A);
    drop(rt);
    let _ = std::fs::remove_dir_all(root);
}


// App.tsx:1994,9889 keeps keepingCompare at window scope; CompareView.tsx:597 consumes it.
#[test]
fn another_comparisons_keep_also_holds_the_visible_retry() {
    let root = std::env::temp_dir().join(format!("compare-other-keep-{}", locust_core::invariants::unique_nanos()));
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let cmp_store = locust_core::compare::CompareStore::from_store(&store).unwrap();
    let mut rt = screen(|s| {
        let shown = s.compare.compares[0].clone();
        let saved = cmp_store.create(CreateCompareInput {
            teammate_id: None, prompt: shown.prompt.clone(),
            routes: shown.slots.iter().map(|c| c.route.clone()).collect(),
            changes: false, changes_in: None, blind: false, base: None, rerun_of: None,
        }).unwrap();
        let saved = cmp_store.add_turn(&saved.compare_id, CompareSlotId::A, "m_a").unwrap();
        let saved = cmp_store.add_turn(&saved.compare_id, CompareSlotId::B, "m_b").unwrap();
        // Stand-in for a stale displayed comparison: any erroneous Retry press reaches a
        // deterministic local refusal, never an agent or network.
        cmp_store.keep(&saved.compare_id, CompareSlotId::A, None).unwrap();
        s.data = Some(store.clone());
        s.compare.active_id = Some(saved.compare_id.clone());
        s.compare.compares = vec![saved.clone()];
        // Keep started in a different comparison before this comparison was opened.
        s.compare.file_request = Some(FileRequest {
            store: store.clone(), page_visit: s.page_visit,
            draft_key: None, draft_words: None, project: None,
            compare: Some("cmp_other".into()), action: FileAction::Keep(CompareSlotId::A),
        });
    });
    press(&mut rt, "compare-retry-b");
    assert!(rt.state.compare.problem.is_none(), "another comparison's Keep must hold Retry");
    assert!(in_state(&rt, "compare-retry-b", "disabled"));
    // Electron's keepingCompare is not a generic file operation flag: a launch is distinct.
    rt.update(|s, _| {
        s.compare.file_request.as_mut().unwrap().action = FileAction::Launch { tune: None, packet: None };
    });
    rt.frame(0.0);
    assert!(!in_state(&rt, "compare-retry-b", "disabled"));
    press(&mut rt, "compare-retry-b");
    rt.update(|s, _| await_admissions(s));
    assert_eq!(rt.state.compare.problem.as_deref(), Some("You kept one already; this conversation carries on with it."));
    drop(rt);
    let _ = std::fs::remove_dir_all(root);
}

// PromptRail.tsx:99–107: the rail is withheld in .lc-compare even if
// there are enough asks, a vertical scroll and ample room. The actual
// focused comparison is wider, but still not an ordinary thread.
#[test]
fn job237_a_long_focused_comparison_scrolls_its_real_questions_without_a_prompt_rail() {
    let _families=rune::text::with_families(crate::look::FAMILIES.0,crate::look::FAMILIES.1);
    let mut rt=job237_long_comparison_window();
    let no_rail=|rt:&Runtime<State>| {
        assert!(rt.elements().iter().all(|e|e.exiting||!e.key.as_deref().is_some_and(|k|k.starts_with("prompt-rail-"))),
            "comparison has no prompt rail even with many turns");
    };
    let see=|rt:&Runtime<State>,key:&str|info(rt,key).visible[3]>0.5;
    assert!(see(&rt,"compare-question"));
    assert!(!see(&rt,"compare-question-11"),"the last ask is genuinely outside the viewport");
    no_rail(&rt);
    let width=info(&rt,"compare-col-a").rect[2];
    press(&mut rt,"compare-focus-a");
    for _ in 0..20 {rt.frame(0.05);}
    let wider=info(&rt,"compare-col-a").rect[2];
    assert!(wider>width+100.0&&wider>1000.0,"focused width {wider}, split {width}");
    assert!(has(&rt,"compare-rail-b"));
    no_rail(&rt);
    let [x,y,w,h]=info(&rt,"compare-scroll").rect;
    rt.wheel_xy(x+w/2.0,y+h/2.0,0.0,-100_000.0);
    rt.frame(0.032);rt.frame(0.2);
    assert!(see(&rt,"compare-question-11"),"the real compare scroller reaches the late ask");
    assert!(!see(&rt,"compare-question"),"and leaves the earlier ask out of view");
    no_rail(&rt);
    eprintln!("comparison split {width}, focused {wider}, scroller {w}×{h}, late question {:?}",info(&rt,"compare-question-11").rect);
}

#[inline(never)]
fn job237_long_comparison_window()->Box<Runtime<State>> {
    let mut rt=Box::new(unsettled_screen(|s|{
        for i in 1..12 {
            let id=format!("made-up-history-{i}");
            cmp(s).slots[0].mission_ids.push(id.clone());
            let prompt=format!("Content of follow-up {i}");
            let answer=format!("Answer {i}: {}","This is recorded text, not a new run. ".repeat(30));
            s.compare.snapshots.insert(id.clone(),ledger::Snapshot{
                tip:id.clone(),items:vec![
                    ledger::Item::User(prompt.clone()),
                    ledger::Item::Assistant{item_id:format!("said-{i}"),text:answer,r#final:true}
                ],
                timings:vec![locust_core::time_marker::TurnTiming{before_item:0,..Default::default()}],
                turn_metas:vec![ledger::Metadata{mission_id:id,prompt,..Default::default()}],
                ..Default::default()
            });
        }
    }));
    rt.set_viewport((1400.0,720.0),1.0);
    for _ in 0..12 {rt.frame(0.05);}
    rt
}
