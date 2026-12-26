use super::*;
use locust_core::compare::{CompareJudge, CompareSlot};
use rune::{ElementInfo, Env, Runtime};

fn comparison(id: &str, parent: Option<&str>) -> Compare {
    let slot = |slot, letter, model| CompareSlot {
        slot, route: CompareRoute::new("codex", model), mission_ids: vec![format!("{id}_{letter}")],
        refused: None, retried: vec![], folder: None,
    };
    Compare {
        compare_id: id.into(), teammate_id: None, prompt: "Which sort is stable?".into(),
        created_at: "2026-11-20T12:00:00.000Z".into(),
        slots: vec![slot(CompareSlotId::A, "a", "model-free"), slot(CompareSlotId::B, "b", "model-b")],
        changes: false, changes_in: None, blind: false, kept: None,
        judge: Some(CompareJudge { route: CompareRoute::new("codex", "judge"), mission_ids: vec![format!("{id}_judge")],
            criteria: None, panel: vec![], panel_mission_ids: vec![] }),
        base: Some("0f8a735f0000".into()), rerun_of: parent.map(str::to_owned), reruns: vec![],
        settled: parent.is_some(), point_drafts: vec![],
    }
}

fn said(words: &str) -> ledger::Snapshot {
    ledger::Snapshot {
        items: vec![ledger::Item::Assistant { item_id: "answer".into(), text: words.into(), r#final: true }],
        ..Default::default()
    }
}

fn fixture(reran: bool) -> State {
    let mut origin = comparison("cmp_origin", None);
    let mut s = State::default();
    s.demo = true;
    crate::pages::show(&mut s, crate::pages::Page::Compare);
    s.compare.active_id = Some(origin.compare_id.clone());
    if reran { origin.reruns.push("cmp_child".into()); }
    s.compare.compares.push(origin);
    if reran { s.compare.compares.push(comparison("cmp_child", Some("cmp_origin"))); }
    for cmp in &s.compare.compares {
        let id = &cmp.compare_id;
        s.compare.snapshots.insert(format!("{id}_a"), said("Merge sort."));
        if id == "cmp_origin" {
            s.compare.snapshots.insert(format!("{id}_b"), said("Insertion sort."));
        }
        let score = "POINT 1: Names a stable sort\nSCORE A 1: met. Merge sort.\nSCORE B 1: not met — It was not explained.";
        s.compare.snapshots.insert(format!("{id}_judge"), said(score));
    }
    s
}

fn draw(s: State, dark: bool) -> Runtime<State> {
    let mut rt = Runtime::new(s, |s, cx| col().w_full().h_full().child(crate::compare_view::view(s, &Palette::new(cx.system_dark()))),
        (1215.0, 3000.0), Env::new(dark, 1.0));
    for _ in 0..24 { rt.frame(0.05); }
    rt
}

fn el(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} is drawn"))
}

fn words(rt: &Runtime<State>, words: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| e.text.as_deref() == Some(words)).unwrap_or_else(|| panic!("{words:?} is drawn"))
}

fn click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is pressable"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

// case: shell.css:14717–14723 and :14733–14738, benchmark frame and lead
#[test]
fn benchmark_is_unboxed_at_720_with_an_inset_secondary_lead() {
    for dark in [false, true] {
        let rt = draw(fixture(false), dark);
        let section = el(&rt, "compare-benchmark");
        let lead = el(&rt, "benchmark-lead");
        let l = Look::new(dark);
        assert_eq!(section.rect[2], 720.0);
        assert_eq!(section.border_width, 0.0);
        assert_eq!(section.fill, Color::TRANSPARENT);
        assert!((lead.rect[0] - section.rect[0] - 24.0).abs() < 0.1, "{:?} {:?}", section.rect, lead.rect);
        assert_eq!(lead.text_color, Some(l.c("text-secondary")));
    }
}

// case: asks to run it again before it has been, saying it starts from the same commit
#[test]
fn benchmark_first_rerun_is_primary_and_the_commit_is_named() {
    for dark in [false, true] {
        let rt = draw(fixture(false), dark);
        let l = Look::new(dark);
        let button = el(&rt, "benchmark-run-3");
        assert_eq!(button.fill, l.c("primary-bg"));
        assert_eq!(button.rect[3], 32.0);
        assert!(el(&rt, "benchmark-lead").text.unwrap().contains("from commit 0f8a735"));
        let rt = draw(fixture(true), dark);
        assert_ne!(el(&rt, "benchmark-run-3").fill, l.c("primary-bg"));
    }
}

// case: App.tsx:5355–5358 leaves the benchmark out of an unjudged comparison
#[test]
fn an_unjudged_comparison_does_not_offer_a_benchmark() {
    let mut s = fixture(false);
    s.compare.compares[0].judge = None;
    let rt = draw(s, false);
    assert!(rt.elements().iter().all(|e| e.key.as_deref() != Some("compare-benchmark")));
}

// case: CompareBenchmark.tsx:96–97, a run problem is local and the runs' tray note follows it
#[test]
fn benchmark_first_run_press_shows_its_problem_above_the_tray_note() {
    let mut rt = draw(fixture(false), true);
    click(&mut rt, "benchmark-run-1");
    // The problem gets a new slot immediately; the following note settles to its new position.
    for _ in 0..24 { rt.frame(0.05); }
    let problem = el(&rt, "benchmark-problem");
    let tray = el(&rt, "benchmark-tray-note");
    assert_eq!(problem.text.as_deref(), Some("No conversation folder."));
    assert!(problem.rect[1] < tray.rect[1]);
    assert!(tray.text.unwrap().ends_with("They belong to this comparison, not to the conversation list."));
}

// case: reads every run as one table, the best score marked, and sets a teammate on a row
#[test]
fn benchmark_uses_an_unframed_table_and_marks_the_only_best_score() {
    let rt = draw(fixture(true), true);
    let table = el(&rt, "benchmark-table");
    assert_eq!(table.role, "table");
    assert_eq!(table.border_width, 0.0);
    assert_eq!(table.fill, Color::TRANSPARENT);
    assert_eq!(words(&rt, "100").text_color, Some(Look::new(true).c("green-text")));
    // The scroll wrapper is present, but no margin/pad is applied to each whole row as a box.
    assert_eq!(words(&rt, "Model").rect[0] - table.rect[0], 6.0);
}

// case: says how many runs a model answered, when its answer failed in one
#[test]
fn benchmark_model_names_how_many_completed_runs_it_answered() {
    let mut s = fixture(true);
    let mut partial = said("I have a little of the answer");
    partial.run_end = Some(ledger::RunEnd::Cancelled);
    s.compare.snapshots.insert("cmp_child_b".into(), partial);
    let rt = draw(s, true);
    words(&rt, "answered 1 of 2 runs");
}

// case: CompareBenchmark.tsx:147, a -free model at zero dollars reads “free”
#[test]
fn benchmark_free_suffix_at_no_reported_dollars_draws_free_not_a_dash() {
    let rt = draw(fixture(true), false);
    words(&rt, "free");
}

// case: CompareBenchmark.tsx:153–155, a pending row says Setting… and blocks the other Use presses
#[test]
fn benchmark_setting_disables_all_use_presses_with_only_its_own_receipt() {
    let mut s = fixture(true);
    s.compare.compares[0].teammate_id = Some("tm".into());
    s.teammates.push(Teammate {
        id: "tm".into(), name: "Codec".into(), role: String::new(), runtime: None, model: None, account: None,
        busy: false, runs_in: "ask".into(), folder: None,
    });
    let here = std::env::temp_dir().join(format!("locust-benchmark-setting-{}", std::process::id()));
    let store = crate::store::Store::new(here.join("native"), here.join("profile")).unwrap();
    s.compare.benchmark_using = Some(SettingModel { key: "codex:model-free".into(), comparison: "cmp_origin".into(),
        teammate: "tm".into(), store, work: rune::Latest::default() });
    let rt = draw(s, true);
    assert!(!el(&rt, "benchmark-use-codex:model-free").focusable);
    assert!(!el(&rt, "benchmark-use-codex:model-b").focusable);
    words(&rt, "Setting…");
    words(&rt, "Use for Codec");
    let _ = std::fs::remove_dir_all(here);
}

// case: CompareBenchmark.tsx:168–176, run pills say the run state and are wired to that run
#[test]
fn benchmark_pills_are_transparent_show_each_state_and_open_the_clicked_run() {
    let mut rt = draw(fixture(true), true);
    let pill = el(&rt, "benchmark-open-run-cmp_child");
    assert_eq!(pill.label.as_deref(), Some("Run 2 scored"));
    assert_eq!(pill.fill, Color::TRANSPARENT);
    assert_eq!(pill.border_width, 1.0);
    assert!(pill.radius * 2.0 >= pill.rect[3]);
    words(&rt, "Each run asks the same models the same question, from commit 0f8a735, and the same judge scores it on the same points.");
    click(&mut rt, "benchmark-open-run-cmp_child");
    assert_eq!(rt.state.compare.active_id.as_deref(), Some("cmp_child"));
}

// case: shell.css:14844–14862, the run's rule and words fade to the hover inks and come to rest
#[test]
fn benchmark_pill_hover_dyes_its_text_and_border_without_moving_or_waking_at_rest() {
    let mut rt = Runtime::new((), |_, _| {
        pill(&Look::new(true), "Run 2", &Run { id: "child".into(), state: "scored".into(), done: true })
            .on_press(|_: &mut ()| {})
    }, (400.0, 120.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let read = |rt: &Runtime<()>| {
        let tree = rt.elements();
        let button = tree.iter().find(|e| e.key.as_deref() == Some("benchmark-open-run-child")).unwrap();
        let name = tree.iter().find(|e| e.text.as_deref() == Some("Run 2")).unwrap();
        (button.rect, button.hover, name.text_color)
    };
    let idle = read(&rt);
    let (x, y) = rt.find("benchmark-open-run-child").unwrap();
    rt.pointer_move(x, y);
    rt.frame(0.0);
    rt.frame(0.07);
    let half = read(&rt);
    assert!(half.1 > 0.0 && half.1 < 1.0, "{half:?}");
    assert_eq!(half.0, idle.0);
    rt.frame(0.08);
    rt.frame(0.0);
    let over = read(&rt);
    assert_eq!(over.1, 1.0, "the pill's paint reaches its hover target");
    assert_eq!(over.0, idle.0);
    assert!(!rt.frame(0.0), "hover does not keep drawing at rest");
}

// case: says which run it is on, and what that run is doing, with a way to stop
#[test]
fn benchmark_names_the_batches_current_step_in_secondary_ink_and_offers_stop() {
    let s = fixture(false);
    s.compare.rerun_progress.lock().unwrap().push(RerunProgress { origin_id: "cmp_origin".into(), run: 2, of: 3,
        step: locust_core::compare::RerunStep::Answering, compare_id: Some("cmp_child".into()) });
    let rt = draw(s, false);
    let words = words(&rt, "Running it again, 2 of 3: the models are answering");
    assert_eq!(words.text_color, Some(Look::new(false).c("text-secondary")));
    assert!(el(&rt, "benchmark-stop").focusable);
    assert!(rt.elements().iter().all(|e| e.key.as_deref() != Some("benchmark-run-3")));
}

// case: CompareBenchmark.tsx:153–155 and App.tsx:5317–5348, pressing Use saves that row's route
#[test]
fn benchmark_use_press_saves_the_model_and_keeps_the_existing_mode() {
    let mut s = fixture(true);
    s.compare.compares[0].teammate_id = Some("tm".into());
    s.teammates.push(Teammate {
        id: "tm".into(), name: "Codec".into(), role: String::new(), runtime: None, model: None, account: None,
        busy: false, runs_in: "ask".into(), folder: None,
    });
    let here = std::env::temp_dir().join(format!("locust-benchmark-save-{}", std::process::id()));
    let store = crate::store::Store::new(here.join("native"), here.join("profile")).unwrap();
    store.save_json("teammates.json", &serde_json::json!({"schemaVersion":1,"teammates":[{
        "teammateId":"tm","name":"Codec","instructions":"Keep these words",
        "route":{"runtime":"codex","model":"before","mode":"plan"}}]})).unwrap();
    s.data = Some(store.clone());
    let (signal, wake) = std::sync::mpsc::channel();
    s.people_panel.month_job.set_waker(Arc::new(move || { let _ = signal.send(()); }));
    let mut rt = draw(s, true);
    click(&mut rt, "benchmark-use-codex:model-free");
    // Never waits on the UI frame; the off-frame worker owns the wake.
    assert!(rt.state.compare.benchmark_using.is_some());
    wake.recv_timeout(Duration::from_secs(5)).expect("benchmark setting worker wakes the window");
    rt.update(|s, _| { assert!(poll_use_model(s)); });
    rt.frame(0.0);
    words(&rt, "Codec's model");
    let held = &locust_core::people::team(&store).unwrap()["teammates"][0];
    assert_eq!(held["route"], serde_json::json!({"runtime":"codex","model":"model-free","mode":"plan"}));
    assert_eq!(held["instructions"], "Keep these words");
    let _ = std::fs::remove_dir_all(here);
}

// case: CompareBenchmark.tsx:147, `/-free$/i.test(row.model) && (row.cost?.usd ?? 0) === 0`: a model named -free that
// did cost something shows its dollars, not "free".
#[test]
fn a_free_named_model_that_cost_dollars_shows_them_not_free() {
    let row = |model: &str, usd: Option<f64>| BenchmarkRow {
        key: format!("codex:{model}"), runtime: "codex".into(), model: model.into(), effort: None, name: model.into(),
        runs: 1, scored: 1, score: Some(1), every_point: 1, span_ms: None,
        cost: usd.map(|usd| locust_core::benchmark::RunCost { usd: Some(usd), ..Default::default() }),
        checked: 0, check_passed: 0, slot: None,
    };
    assert_eq!(cost(&row("model-FREE", None)), "free");
    assert_eq!(cost(&row("model-free", Some(0.0))), "free");
    let paid = row("model-free", Some(0.25));
    assert_ne!(cost(&paid), "free", "dollars reported: the cost cell, not free");
    assert_eq!(cost(&paid), cost_cell(paid.cost.as_ref(), &paid.model));
}

// case: App.tsx:5331-5332 (benchmarkOf: `origin.judge === undefined` returns undefined): a comparison with runs
// again but no judge has no benchmark.
#[test]
fn a_comparison_no_judge_scored_has_no_benchmark_even_with_runs_again() {
    let shown = draw(fixture(true), true);
    assert!(shown.find("compare-benchmark").is_some(), "judged: the benchmark shows");
    let mut s = fixture(true);
    s.compare.compares[0].judge = None;
    let rt = draw(s, true);
    assert!(rt.find("compare-benchmark").is_none(), "no judge, no benchmark");
}

// apps/desktop/src/renderer/src/a-benchmark-reads-every-run.test.tsx:100
// case: says why, in place of the buttons, when it cannot be run again
#[test]
fn benchmark_shows_the_blind_refusal_in_place_of_either_run_button() {
    let mut s = fixture(false);
    s.compare.compares[0].blind = true;
    let rt = draw(s, true);
    words(&rt, "Keep one first: the names stay hidden until you do, and a benchmark shows them.");
    for key in ["benchmark-run-3", "benchmark-run-1"] {
        assert!(rt.find(key).is_none(), "a blind refusal must replace {key}");
    }
}

/// Job 226 E1: the real Run again controls may still be drawn while the
/// startup cleanup worker is held. They must explain why nothing goes.
#[test]
fn job226_a_run_again_press_during_cleanup_says_why_and_does_not_start_a_batch() {
    let (_dir, store) = crate::org::tests::temp_store();
    let mut s = fixture(true);
    s.data = Some(store.clone());
    let mut rt = Box::new(draw(s, true));
    let (entered, seen) = std::sync::mpsc::channel();
    let (release, held) = std::sync::mpsc::channel();
    rt.state.compare.startup_live_read = Some(Box::new(move || {
        entered.send(()).unwrap();
        held.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
        Err("Fixture owner unavailable".into())
    }));
    rt.update(|s,_| {
        recover_once_joined(s);
        recover_after_join(s);
    });
    seen.recv_timeout(std::time::Duration::from_secs(30)).expect("the actual startup recovery is held");
    let before = locust_core::compare::CompareStore::from_store(&store).unwrap().list().unwrap();
    for key in ["benchmark-run-1", "benchmark-run-3"] {
        // The benchmark itself is the mounted button, not an invocation of
        // its start helper. Both repeated presses keep the same rows.
        click(&mut rt, key);
        for _ in 0..24 { rt.frame(0.05); }
        assert_eq!(el(&rt,"benchmark-problem").text.as_deref(),
            Some("Locust is still cleaning up earlier runs. Wait for it to finish, then run again."));
        assert!(!rt.state.compare.rerun_start.is_pending());
        assert!(rt.state.compare.rerun_progress.lock().unwrap().is_empty());
        assert_eq!(locust_core::compare::CompareStore::from_store(&store).unwrap().list().unwrap(),before);
    }
    release.send(()).unwrap();
    rt.update(|s,_|wait_for_compares(s));
    assert!(!rt.state.compare.startup_recovery);
    assert_eq!(locust_core::compare::CompareStore::from_store(&store).unwrap().list().unwrap(),before,
        "the refused gestures were not replayed on cleanup recovery");
    // A deliberate subsequent press takes the usual checked start road.
    // This fixture has no conversation folder; it must say that instead
    // of remaining blocked on a cleanup which has already answered.
    rt.update(|s,_|{
        s.compare.compares=fixture(true).compare.compares;
        s.compare.active_id=Some("cmp_origin".into());
    });
    for _ in 0..24 { rt.frame(0.05); }
    click(&mut rt,"benchmark-run-1");
    for _ in 0..24 { rt.frame(0.05); }
    assert_eq!(el(&rt,"benchmark-problem").text.as_deref(),Some("No conversation folder."));
}

#[test]
fn job226_a_run_again_press_while_its_start_is_unanswered_says_why_without_superseding_it() {
    let mut rt=Box::new(draw(fixture(false),true));
    let (entered,seen)=std::sync::mpsc::channel();
    let (release,held)=std::sync::mpsc::channel();
    rt.state.compare.rerun_start.request((),move |()|{
        entered.send(()).unwrap();
        held.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
        ((PathBuf::new(),PathBuf::new()),"cmp_origin".into(),Err("Fixture start refused.".into()))
    });
    seen.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
    click(&mut rt,"benchmark-run-1");
    for _ in 0..24 { rt.frame(0.05); }
    assert_eq!(el(&rt,"benchmark-problem").text.as_deref(),
        Some("Locust is still starting a benchmark. Wait for its answer, then run again."));
    assert!(rt.state.compare.rerun_start.is_pending());
    release.send(()).unwrap();
    let until=std::time::Instant::now()+std::time::Duration::from_secs(30);
    while rt.state.compare.rerun_start.is_pending(){
        assert!(std::time::Instant::now()<until);
        std::thread::yield_now();
    }
    assert_eq!(rt.state.compare.rerun_start.take().unwrap().2,Err("Fixture start refused.".into()),
        "a repeat never replaced the first worker's answer");
}

// CompareBenchmark.tsx:81–82: the already-open controls are disabled while
// the start is unanswered. A stale press in the previous frame still gets
// the explanatory refusal covered by job226 above.
#[test]
fn job233_pending_benchmark_disables_both_drawn_buttons_until_answer() {
    let mut rt = Box::new(draw(fixture(false), true));
    let (entered, seen) = std::sync::mpsc::channel();
    let (release, held) = std::sync::mpsc::channel();
    rt.update(|s, _| {
        s.compare.rerun_start.request((), move |()| {
            entered.send(()).unwrap();
            held.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
            ((PathBuf::new(), PathBuf::new()), "cmp_origin".into(), Err("Fixture start refused.".into()))
        });
    });
    seen.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
    rt.frame(0.0);
    for key in ["benchmark-run-1", "benchmark-run-3"] {
        let control = el(&rt, key);
        assert!(!control.focusable, "pending {key} may not be activated");
        let [x,y,w,h] = control.rect;
        rt.pointer_down(x+w*0.5,y+h*0.5);
        rt.pointer_up(x+w*0.5,y+h*0.5);
        rt.frame(0.0);
        assert!(rt.state.compare.benchmark_problem.is_none(), "no repeat press reaches the start helper");
    }
    release.send(()).unwrap();
    let until = std::time::Instant::now()+std::time::Duration::from_secs(30);
    while rt.state.compare.rerun_start.is_pending() {
        assert!(std::time::Instant::now() < until);
        std::thread::yield_now();
    }
    rt.update(|s, _| {
        assert_eq!(s.compare.rerun_start.take().unwrap().2, Err("Fixture start refused.".into()));
    });
    rt.frame(0.0);
    for key in ["benchmark-run-1", "benchmark-run-3"] {
        assert!(el(&rt,key).focusable, "the next deliberate press is offered");
    }
}
