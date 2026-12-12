use super::*;

fn answer(key: &str, met: Option<usize>, span_ms: Option<u64>, usd: Option<f64>) -> BenchmarkAnswer {
    let (runtime, model) = key.split_once(':').unwrap();
    BenchmarkAnswer {
        key: key.into(), runtime: runtime.into(), model: model.into(), name: model.into(),
        answered: true, met, of: met.map(|_| 2), span_ms,
        cost: usd.map(|usd| RunCost { usd: Some(usd), ..Default::default() }),
        effort: None, check: None, slot: None,
    }
}
fn run(id: &str, answers: Vec<BenchmarkAnswer>) -> BenchmarkRunInput {
    BenchmarkRunInput { compare_id: id.into(), answers }
}
const SONNET: &str = "claude:claude-sonnet-5-5";
const BUNNY: &str = "opencode:opencode/space-bunny-free";
const SOL: &str = "codex:gpt-6-sol";
const MUSE: &str = "opencode:opencode/muse-spark-1.3-contributor-free";

// apps/desktop/src/renderer/src/a-benchmark-reads-every-run.test.tsx:27
// case: averages the points met over the runs the judge scored, and counts the runs that met every one
#[test]
fn benchmark_averages_only_scored_runs_but_counts_every_answer() {
    let rows = benchmark_rows(&[
        run("cmp_1", vec![answer(SONNET, Some(2), Some(60_000), Some(0.02)), answer(BUNNY, Some(1), Some(90_000), Some(0.0))]),
        run("cmp_2", vec![answer(SONNET, Some(2), Some(80_000), Some(0.04)), answer(BUNNY, Some(2), Some(100_000), Some(0.0))]),
        run("cmp_3", vec![answer(SONNET, None, Some(70_000), Some(0.03)), BenchmarkAnswer { answered: false, ..answer(BUNNY, None, None, None) }]),
    ]);
    assert_eq!(rows.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(), [SONNET, BUNNY]);
    let a = &rows[0];
    let b = &rows[1];
    assert_eq!((a.score, a.scored, a.every_point, a.runs, a.span_ms), (Some(100), 2, 2, 3, Some(70_000)));
    assert!((a.cost.as_ref().unwrap().usd.unwrap() - 0.03).abs() < 1e-9);
    assert_eq!((b.score, b.scored, b.every_point, b.runs, b.span_ms), (Some(75), 2, 1, 2, Some(95_000)));
}

// apps/desktop/src/renderer/src/a-benchmark-reads-every-run.test.tsx:50
// case: charts score against cost when at least two models were priced in dollars, a free one at $0
#[test]
fn benchmark_uses_cost_with_two_usd_models_and_keeps_zero() {
    let rows = benchmark_rows(&[run("cmp_1", vec![
        answer(SONNET, Some(2), Some(1_000), Some(0.02)), answer(BUNNY, Some(1), Some(2_000), Some(0.0)),
        BenchmarkAnswer { cost: Some(RunCost { plan: true, ..Default::default() }), ..answer(SOL, Some(2), Some(1_500), None) },
    ])]);
    let chart = benchmark_chart(&rows).unwrap();
    assert_eq!(chart.axis, ChartAxis::Cost);
    let mut keys = chart.points.iter().map(|p| p.key.as_str()).collect::<Vec<_>>();
    keys.sort_unstable();
    assert_eq!(keys, [SONNET, BUNNY]);
    let free = chart.points.iter().find(|p| p.key == BUNNY).unwrap();
    assert!(free.free);
    assert_eq!(free.x, 0.0);
    assert_eq!(chart.left, ["gpt-6-sol"]);
}

// apps/desktop/src/renderer/src/a-benchmark-reads-every-run.test.tsx:63
// case: charts score against time when too few were priced, and draws no chart for fewer than two scored
#[test]
fn benchmark_falls_back_to_time_and_does_not_chart_one_scored_model() {
    let plan = |key, met, span_ms| BenchmarkAnswer {
        cost: Some(RunCost { plan: true, ..Default::default() }),
        ..answer(key, Some(met), Some(span_ms), None)
    };
    let timed = benchmark_chart(&benchmark_rows(&[run("cmp_1", vec![plan(SONNET, 2, 1_000), plan(SOL, 1, 2_000)])])).unwrap();
    assert_eq!((timed.axis, timed.because), (ChartAxis::Time, Some(TimeBecause::Unpriced)));
    assert_eq!(benchmark_chart(&benchmark_rows(&[run("cmp_1", vec![
        answer(SONNET, Some(2), None, None), answer(SOL, None, None, None),
    ])])), None);
}

// apps/desktop/src/renderer/src/a-benchmark-reads-every-run.test.tsx:69
// case: charts two free models against time: on cost they would stand on one line
#[test]
fn benchmark_explains_time_when_two_free_models_cost_the_same() {
    let chart = benchmark_chart(&benchmark_rows(&[run("cmp_1", vec![
        answer(BUNNY, Some(2), Some(41_000), Some(0.0)), answer(MUSE, Some(0), Some(33_000), Some(0.0)),
    ])])).unwrap();
    assert_eq!((&chart.axis, chart.because.as_ref()), (&ChartAxis::Time, Some(&TimeBecause::SamePrice)));
    let mut xs = chart.points.iter().map(|p| p.x).collect::<Vec<_>>();
    xs.sort_by(f64::total_cmp);
    assert_eq!(xs, [33_000.0, 41_000.0]);
    assert_eq!(crate::compare_chart::chart_layout(&chart).caption,
               "Up is better, left is faster: every one cost the same here, so the chart is against time.");
}
