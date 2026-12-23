//! BenchmarksScreen.tsx and the CSS that gives the screen its rows.
use super::*;
use locust_core::benchmark::BenchmarkRow;
use locust_core::compare::{Compare, RerunProgress};
use rune::{ElementInfo, Env, Runtime};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");
const NOW: i64 = 1_791_799_200_000; // Fixed October fixture clock.

struct Fixture {
    entries: Vec<BenchmarkEntry>,
    app: State,
    dark: bool,
    now: i64,
}

fn drawn(entries: Vec<BenchmarkEntry>, dark: bool, now: i64) -> Runtime<Fixture> {
    let s = Fixture { entries, app: State::default(), dark, now };
    let mut rt = Runtime::new(s, |s, _| draw(&s.app, &Palette::new(s.dark), &s.entries, s.now),
        (800.0, 560.0), Env::new(dark, 1.0));
    rt.frame(0.0);
    rt
}

fn rule(selector: &str) -> &'static str {
    CSS.rsplit_once(&format!("\n{selector} {{")).unwrap().1.split_once('}').unwrap().0
}

fn px(property: &str) -> f32 {
    property.split_once(": ").unwrap().1.trim_end_matches(';').trim_end_matches("px").parse().unwrap()
}

fn css_px(selector: &str, property: &str) -> f32 {
    let start = format!("{property}: ");
    let line = rule(selector).lines().map(str::trim).find(|l| l.starts_with(&start)).unwrap();
    if let Some(var) = line.split("var(").nth(1).and_then(|s| s.split(')').next()) {
        px(TOKENS.lines().map(str::trim).find(|l| l.starts_with(&format!("{var}: "))).unwrap())
    } else {
        px(line)
    }
}

fn keyed<'a>(elements: &'a [ElementInfo], key: &str) -> &'a ElementInfo {
    elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no {key}"))
}

fn texts(elements: &[ElementInfo]) -> Vec<&str> {
    elements.iter().filter_map(|e| e.text.as_deref()).collect()
}

fn close(a: f32, b: f32) {
    assert!((a - b).abs() < 1.0, "{a} vs {b}");
}

fn score(name: &str, score: Option<u64>) -> BenchmarkRow {
    BenchmarkRow {
        key: format!("opencode:{name}"), runtime: "opencode".into(), model: name.into(), effort: None,
        name: name.into(), runs: 2, scored: if score.is_some() { 2 } else { 0 }, score, every_point: 0,
        span_ms: None, cost: None, checked: 0, check_passed: 0, slot: None,
    }
}

fn entry(id: &str, time: &str) -> BenchmarkEntry {
    BenchmarkEntry {
        compare_id: id.into(), question: format!("Question {id}"), teammate_id: None,
        models: vec!["Space Bunny".into(), "Muse Spark".into()], runs: 4, judge_name: Some("Codex".into()),
        last_at: time.into(), rows: vec![score("Space Bunny", Some(83)), score("Muse Spark", Some(50))],
        progress: None, changes: false,
    }
}

fn going(id: &str) -> RerunProgress {
    RerunProgress { origin_id: id.into(), run: 2, of: 3, step: RerunStep::Judging, compare_id: None }
}

// case: names the leader, and says a tie as a tie
#[test]
fn a_benchmark_names_its_leader_and_does_not_truncate_tie() {
    let at = "2026-10-12T10:00:00.000Z";
    let mut a = entry("cmp_a", at);
    let mut b = entry("cmp_b", at);
    let mut c = entry("cmp_c", at);
    let mut d = entry("cmp_d", at);
    a.rows.push(score("equal but a much longer leader name that must be cut", Some(83)));
    a.models = ["A", "B", "C", "D"].iter().map(ToString::to_string).collect();
    b.rows = vec![score("A", Some(80)), score("B", Some(80)), score("C", None)];
    c.rows = vec![score("A", None), score("B", None)];
    c.models = ["A", "B", "C"].iter().map(ToString::to_string).collect();
    d.rows = ["D", "E", "F"].iter().map(|name| score(name, Some(80))).collect();
    let rt = drawn(vec![a, b, c, d], true, NOW);
    let elements = rt.elements();
    let words = texts(&elements);
    assert!(words.contains(&"Space Bunny and equal but a much longer leader name that must be cut"));
    assert!(words.contains(&"A and B"));
    assert!(words.contains(&"3 models"));
    assert_eq!(words.iter().filter(|&&word| word == "tie").count(), 3);
    assert!(words.contains(&"not scored yet"));
    assert!(words.contains(&"4 models · 4 runs · judged by Codex"));
    assert!(words.contains(&"A vs B vs C · 4 runs · judged by Codex"));
}

// case: puts the running ones first, then the newest
#[test]
fn a_benchmark_in_progress_is_first_then_the_newest() {
    let a = entry("cmp_old", "2026-10-10T10:00:00.000Z");
    let b = entry("cmp_new", "2026-10-12T10:00:00.000Z");
    let mut c = entry("cmp_going", "2026-10-01T10:00:00.000Z");
    c.progress = Some(going("cmp_going"));
    let rt = drawn(vec![a, b, c], true, NOW);
    let els = rt.elements();
    let rows: Vec<_> = els.iter().filter_map(|e| e.key.as_deref()).filter(|k| k.starts_with("benchmark-row-cmp_")).collect();
    assert_eq!(rows, ["benchmark-row-cmp_going", "benchmark-row-cmp_new", "benchmark-row-cmp_old"]);
}

// case: draws a row a benchmark, with what it is, who leads it, and where it is while it runs
#[test]
fn a_benchmark_row_says_what_leads_and_tracks_a_rerun() {
    let mut a = entry("cmp_a", "2026-10-12T10:00:00.000Z");
    a.changes = true;
    let mut b = entry("cmp_b", "2026-10-12T09:00:00.000Z");
    b.rows = vec![score("A", None), score("B", None)];
    let mut c = entry("cmp_c", "2026-10-12T08:00:00.000Z");
    c.progress = Some(going("cmp_c"));
    let rt = drawn(vec![a, b, c], true, NOW);
    let els = rt.elements();
    let words = texts(&els);
    assert!(words.contains(&"3 benchmarks · 12 runs"));
    assert!(words.contains(&"Space Bunny vs Muse Spark · 4 runs · judged by Codex · changes files"));
    assert!(words.contains(&"not scored yet"));
    assert!(words.contains(&"running again, 2 of 3 · judging"));
    assert_eq!(keyed(&els, "benchmark-chip-cmp_c").role, "status");
    assert_eq!(keyed(&els, "benchmark-leader").text.as_deref(), Some("Space Bunny"));
    let width = css_px(".lc-benchmarks__meter", "width");
    assert_eq!(keyed(&els, "benchmark-meter").rect[2], width);
    close(keyed(&els, "benchmark-meter-fill").rect[2], 0.83 * width);
    let buttons = els.iter().filter(|e| e.role == "button").count();
    assert_eq!(buttons, 3, "one button per row, no extra Back");
}

// case: says what a benchmark is, and how to make one, when there is none
#[test]
fn an_empty_benchmark_list_explains_the_next_step() {
    let mut s = State { demo: true, ..State::default() };
    open(&mut s);
    let mut rt = Runtime::new(s, crate::view, (1200.0, 720.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let els = rt.elements();
    assert_eq!(keyed(&els, "benchmarks-screen").label.as_deref(), Some("Benchmarks"));
    assert_eq!(keyed(&els, "benchmarks-meta").text.as_deref(), Some("none yet"));
    let explanation = keyed(&els, "benchmarks-empty-explanation");
    assert!(explanation.text.as_deref().unwrap().contains("so one lucky run does not decide which model a teammate uses."));
    assert_eq!(keyed(&els, "benchmarks-empty-how").text.as_deref(),
        Some("Compare two models, ask a judge to score them, then press Run 3 more times."));
}

// No separate Electron case pins the gutter. The visual fixture exposed the scroll box's stable space.
#[test]
fn the_empty_benchmarks_copy_keeps_the_scroll_gutter_on_both_edges() {
    assert!(rule(".lc-empty").contains("scrollbar-gutter: stable both-edges;"));
    let rt = drawn(Vec::new(), true, NOW);
    let els = rt.elements();
    let body = keyed(&els, "benchmarks-empty");
    let copy = keyed(&els, "benchmarks-empty-explanation");
    let edge = 16.0 + css_px("::-webkit-scrollbar", "width");
    assert!(copy.rect[0] >= body.rect[0] + edge - 0.5);
    assert!(copy.rect[0] + copy.rect[2] <= body.rect[0] + body.rect[2] - edge + 0.5);
}

fn scored_rows(model: &str, value: u64) -> BenchmarkRow {
    BenchmarkRow { key: format!("opencode:own-0a1b2c3d/{model}"), model: format!("own-0a1b2c3d/{model}"),
        runs: 3, scored: 3, every_point: 3, ..score(model, Some(value)) }
}

// case: averages each model over the benchmarks it ran in, each counted once, and counts its runs over all of them
#[test]
fn repeat_runs_do_not_make_a_benchmark_count_more() {
    use locust_core::benchmark::RunCost;
    let first = vec![
        BenchmarkRow { span_ms: Some(24_000), cost: Some(RunCost { usd: Some(0.06), ..RunCost::default() }),
            ..scored_rows("Haiku", 100) },
        BenchmarkRow { every_point: 2, span_ms: Some(32_000), ..scored_rows("Opus", 100) },
    ];
    let second = vec![
        BenchmarkRow { runs: 15, scored: 15, every_point: 9, span_ms: Some(42_000),
            cost: Some(RunCost { usd: Some(0.1), ..RunCost::default() }), ..scored_rows("Haiku", 80) },
        BenchmarkRow { span_ms: Some(55_000), ..scored_rows("Opus", 70) },
        scored_rows("Sonnet", 100),
    ];
    let rows = across_benchmarks(&[&first, &second]);
    assert_eq!(rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Haiku", "Opus"]);
    let h = &rows[0];
    assert_eq!((h.benchmarks, h.score, h.runs, h.scored, h.every_point, h.span_ms), (2, Some(90), 18, 18, 12, Some(33_000)));
    assert!((h.cost.as_ref().unwrap().usd.unwrap() - 0.08).abs() < 1e-10);
    assert_eq!((rows[1].score, rows[1].every_point), (Some(85), 5));
}

// case: leaves a tune's setups out: one tune's Setup A is not another's (0.811)
#[test]
fn setup_as_from_different_tunes_do_not_combine() {
    use locust_core::compare::CompareSlotId::{A, B};
    let rows = vec![
        BenchmarkRow { key: "opencode:example#a".into(), slot: Some(A), ..scored_rows("Setup A", 100) },
        BenchmarkRow { key: "opencode:example#b".into(), slot: Some(B), ..scored_rows("Setup B", 100) },
    ];
    assert!(across_benchmarks(&[&rows, &rows]).is_empty());
}

// case: reads nothing across until two models have each run in two benchmarks
#[test]
fn a_single_repeated_model_does_not_make_a_table() {
    let rows = vec![scored_rows("Haiku", 100), scored_rows("Opus", 90)];
    assert!(across_benchmarks(&[&rows]).is_empty());
    let other = vec![scored_rows("Haiku", 100), scored_rows("Sonnet", 90)];
    assert!(across_benchmarks(&[&rows, &other]).is_empty());
}

// case: stands over the list on the Benchmarks screen, in a benchmark table's own columns, and not for one benchmark
#[test]
fn the_across_table_stands_above_the_list_with_scores_and_its_note() {
    let first = BenchmarkEntry { rows: vec![scored_rows("Claude Haiku 5.5", 100), scored_rows("Claude Opus 5.5", 100)],
        ..entry("cmp_bug", "") };
    let second = BenchmarkEntry { rows: vec![scored_rows("Claude Haiku 5.5", 100),
        BenchmarkRow { every_point: 1, ..scored_rows("Claude Opus 5.5", 80) }], ..entry("cmp_html", "") };
    let one = drawn(vec![first.clone()], true, NOW);
    assert!(one.find("benchmarks-across").is_none());
    let two = drawn(vec![first, second], true, NOW);
    let els = two.elements();
    let across = keyed(&els, "benchmarks-across");
    assert_eq!(across.label.as_deref(), Some("Across your benchmarks"));
    assert!(across.rect[1] < keyed(&els, "benchmarks-list").rect[1]);
    assert_eq!(keyed(&els, "benchmarks-table").role, "table");
    let words = texts(&els);
    for word in ["ACROSS YOUR BENCHMARKS", "Model", "Benchmarks", "Score", "Met every point",
        "Time a task", "Cost a task", "Claude Haiku 5.5", "Claude Opus 5.5", "100", "90", "6 of 6"] {
        assert!(words.contains(&word), "{word}");
    }
    assert_eq!(keyed(&els, "across-cell-1-2").text_color, Some(color("#a9dda9")));
    assert!(keyed(&els, "benchmarks-across-note").text.as_deref().unwrap().contains("each benchmark counted once"));
    let line = css_px(".lc-compare__judgenote", "font-size") * 1.55;
    let note_lines = keyed(&els, "benchmarks-across-note").rect[3] / line;
    assert!(note_lines >= 1.0 && (note_lines.round() - note_lines).abs() < 0.02, "{note_lines} lines");
    close(keyed(&els, "across-rule-0").rect[3], 1.0);
}

fn comparison(id: &str) -> Compare {
    Compare {
        compare_id: id.into(), teammate_id: None, prompt: format!("Question {id}"), created_at: "".into(),
        slots: Vec::new(), changes: false, changes_in: None, blind: false, kept: None, judge: None,
        base: None, rerun_of: None, reruns: vec![format!("{id}_rerun")], settled: true, point_drafts: vec![],
    }
}

fn app_list() -> Runtime<State> {
    let mut state = State { demo: true, ..State::default() };
    state.compare.compares = vec![comparison("cmp_a"), comparison("cmp_b")];
    open(&mut state);
    let mut rt = Runtime::new(state, crate::view, (1200.0, 720.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

// No separate Electron case for dispatch; App.tsx openBenchmark selects the comparison passed by the row.
#[test]
fn pressing_one_benchmark_opens_that_comparison_not_the_next_one() {
    let mut rt = app_list();
    let (x, y) = rt.find("benchmark-row-cmp_b").unwrap();
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert_eq!(rt.state.compare.active_id.as_deref(), Some("cmp_b"));
    assert!(!crate::pages::is(&rt.state, crate::pages::Page::Benchmarks));
}

// App.tsx:5458–5469, 9880–9883, 9904 and CompareBenchmark.tsx:61–66:
// the real list press and back from a run land on the benchmark once.
#[test]
fn job205_benchmark_opens_and_returns_to_its_section_without_recapturing_scroll() {
    use locust_core::{compare::{CompareJudge, CompareRoute, CompareSlot, CompareSlotId}, ledger};

    let mut origin = comparison("origin");
    origin.slots = [CompareSlotId::A, CompareSlotId::B].into_iter().enumerate().map(|(i, slot)| CompareSlot {
        slot, route: CompareRoute::new("codex", "model"),
        mission_ids: vec![format!("answer-{i}")], refused: None, retried: vec![], folder: None,
    }).collect();
    origin.judge = Some(CompareJudge {
        route: CompareRoute::new("codex", "judge"), mission_ids: vec![], criteria: None,
        panel: vec![], panel_mission_ids: vec![],
    });
    let mut run = origin.clone();
    run.compare_id = "origin_rerun".into();
    run.rerun_of = Some("origin".into());
    run.reruns.clear();

    let mut state = State { demo: true, ..State::default() };
    state.compare.compares = vec![origin, run];
    for i in 0..2 {
        let id = format!("answer-{i}");
        let words = (0..60).map(|n| format!("This is paragraph {n} of the long answer.")).collect::<Vec<_>>().join("\n\n");
        state.compare.snapshots.insert(id.clone(), ledger::Snapshot {
            tip: id, items: vec![ledger::Item::Assistant { item_id: "reply".into(), text: words, r#final: true }],
            ..Default::default()
        });
    }
    open(&mut state);
    let mut rt = Runtime::new(state, crate::view, (1219.0, 650.0), Env::new(true, 1.0));
    let settle = |rt: &mut Runtime<State>| { for _ in 0..60 { rt.frame(0.05); } };
    let press = |rt: &mut Runtime<State>, key: &str| {
        let (x,y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        rt.pointer_move(x, y); rt.pointer_down(x, y); rt.pointer_up(x, y);
        for _ in 0..60 { rt.frame(0.05); }
    };
    let at_benchmark = |rt: &Runtime<State>| {
        let elements = rt.elements();
        let section = elements.iter().find(|e| e.key.as_deref() == Some("compare-benchmark") && !e.exiting).unwrap();
        let pane = elements.iter().find(|e| e.key.as_deref() == Some("compare-scroll") && !e.exiting).unwrap();
        section.rect[1] >= pane.rect[1] - 2.0 && section.rect[1] < pane.rect[1] + pane.rect[3] - 10.0
            && section.visible[3] > 10.0
    };
    settle(&mut rt);
    press(&mut rt, "benchmark-row-origin");
    assert!(at_benchmark(&rt), "opening the list row shows the section");
    let pane = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("compare-scroll") && !e.exiting).unwrap().rect;
    rt.wheel(pane[0] + pane[2] / 2.0, pane[1] + pane[3] / 2.0, 5000.0);
    settle(&mut rt);
    assert!(!at_benchmark(&rt), "reading the answers is not pulled back to the benchmark");
    // Bring the run button into view as the person would by scrolling. This isn't the reveal under test.
    rt.update(|_, tx| tx.scroll_into_view("benchmark-open-run-origin_rerun"));
    settle(&mut rt);
    press(&mut rt, "benchmark-open-run-origin_rerun");
    assert_eq!(rt.state.compare.active_id.as_deref(), Some("origin_rerun"));
    rt.update(|_, tx| tx.scroll_to_instant("compare-scroll", 0.0, 0.0));
    settle(&mut rt);
    press(&mut rt, "compare-back");
    assert!(at_benchmark(&rt), "returning from the run shows the benchmark again");
    let pane = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("compare-scroll") && !e.exiting).unwrap().rect;
    rt.wheel(pane[0] + pane[2] / 2.0, pane[1] + pane[3] / 2.0, 5000.0);
    settle(&mut rt);
    assert!(!at_benchmark(&rt), "return reveal is one-shot too");
}

// Electron App.tsx openBenchmark checks that the id still exists. An already-drawn button must not open a replacement.
#[test]
fn a_drawn_benchmark_that_is_gone_does_not_open_the_other_row() {
    let mut rt = app_list();
    let (x, y) = rt.find("benchmark-row-cmp_b").unwrap();
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    assert!(rt.pressing(), "the old benchmark button must be captured");
    rt.state.compare.compares.retain(|entry| entry.compare_id != "cmp_b");
    assert!(rt.find("benchmark-row-cmp_b").is_some(), "the old row must still be drawn");
    rt.pointer_up(x, y);
    rt.frame(0.0);

    assert!(crate::pages::is(&rt.state, crate::pages::Page::Benchmarks));
    assert!(rt.state.compare.active_id.is_none());
}

// No Electron case pins the geometry: shell.css .lc-screen__header, .lc-benchmarks__* and .lc-settingcard.
#[test]
fn the_header_and_benchmark_rows_follow_the_css_and_show_age_and_the_face_slot() {
    let at = "2026-10-12T10:00:00.000Z";
    let now = chrono::DateTime::parse_from_rfc3339(at).unwrap().timestamp_millis() + 125_000;
    let rt = drawn(vec![entry("cmp_a", at), entry("cmp_b", at)], true, now);
    let els = rt.elements();
    let head = keyed(&els, "benchmarks-header");
    assert_eq!(head.rect[3], css_px(".lc-screen__header", "height"));
    let title = keyed(&els, "benchmarks-title");
    close(title.rect[0] - head.rect[0], 24.0);
    let meta = keyed(&els, "benchmarks-meta");
    close(meta.rect[0] - title.rect[0] - title.rect[2], css_px(".lc-screen__header", "gap"));
    let list = keyed(&els, "benchmarks-list");
    assert_eq!(list.radius, css_px(".lc-settingcard", "border-radius"));
    close(list.rect[0] - head.rect[0], 24.0);
    assert_eq!(keyed(&els, "benchmark-row-cmp_a").border_width, 0.0);
    assert_eq!(keyed(&els, "benchmark-row-cmp_b").border_width, 1.0);
    let face = keyed(&els, "benchmark-face");
    assert_eq!(face.rect[2], css_px(".lc-benchmarks__face", "width"));
    assert_eq!(face.rect[3], css_px(".lc-benchmarks__face", "height"));
    assert_eq!(keyed(&els, "benchmark-target").rect[2], 14.0); // BenchmarksScreen.tsx:148
    let age = keyed(&els, "benchmark-ago");
    assert_eq!(age.text.as_deref(), Some("2m")); // railFlyout.ts shortAgo, no suffix.
    let chevron = keyed(&els, "benchmark-chevron");
    assert_eq!(chevron.rect[2], 14.0); // BenchmarksScreen.tsx:179
    close(chevron.rect[0] - age.rect[0] - age.rect[2], css_px(".lc-benchmarks__row", "gap"));
    assert_eq!(keyed(&els, "benchmark-chip-cmp_a").radius, css_px(".lc-benchmarks__chip", "border-radius"));
}
