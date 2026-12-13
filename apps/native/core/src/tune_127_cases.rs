use super::*;
use crate::compare::{named_setup};

fn draft(text: &str) -> TuneEdit {
    TuneEdit { instructions: text.to_owned(), why: String::new(), skill: None }
}

// apps/desktop/src/renderer/src/a-tune-names-its-setups.test.tsx:25
// case: names the setup a column tried from its label, and nothing for a column of an ordinary comparison
#[test]
fn tune_routes_name_each_setup_without_confusing_a_model_effort_for_one() {
    let routes = tune_routes("claude", "sonnet", None, None, None, "Be concise.", &draft("Check your work."), &draft("Name your assumptions."));
    let names = routes.iter().map(named_setup).collect::<Vec<_>>();
    assert_eq!(names, [Some("Current"), Some("How it works"), Some("What it knows")], "each drafted route names its setup");
    let ordinary = CompareRoute { label: Some("GPT-6-Luna · Low".into()), ..CompareRoute::new("codex", "gpt-6-luna") };
    assert_eq!(named_setup(&ordinary), None, "a model's effort must not become a setup name");
    let unnamed = CompareRoute { instructions: Some("x".into()), ..CompareRoute::new("codex", "gpt-6-luna") };
    assert_eq!(named_setup(&unnamed), None, "instructions alone do not invent a setup name");
}

// apps/desktop/src/renderer/src/a-tune-says-when-a-setup-repeats.test.tsx:18
// case: names the first setup a draft matches, ignoring spaces at either end, and counts the different setups
#[test]
fn repeats_find_first_matching_trimmed_setup_and_exact_distinct_count() {
    for (words, expected, distinct) in [
        (["Be concise.", "Check your work.", "Name your assumptions."], vec![], 3),
        (["Be concise.", "Be concise.", "Be concise."], vec![(1, "Current"), (2, "Current")], 1),
        (["Be concise.", "Check your work.", " Check your work.\n"], vec![(2, "How it works")], 2),
        (["", "", "Name your assumptions."], vec![(1, "Current")], 2),
    ] {
        let columns: Vec<_> = ["Current", "How it works", "What it knows"].into_iter().zip(words)
            .map(|(name, word)| (name.to_owned(), Some(word.to_owned()), None)).collect();
        let repeats = repeats_of(&columns);
        assert_eq!(repeats, expected.into_iter().collect(), "repeats point to the first trimmed match");
        assert_eq!(columns.len() - repeats.len(), distinct, "repeat count distinguishes the three setups");
    }
}

// apps/desktop/src/main/a-tune-is-measured-before-one-is-kept.test.ts:48
// case: is read whole: whole counts that add up, one a column
#[test]
fn measured_tune_passes_rounded_benchmark_counts_once_per_column() {
    use crate::benchmark::{BenchmarkAnswer, BenchmarkCheck, BenchmarkRunInput, benchmark_rows};
    use crate::compare::{CompareSlotId as Slot, CompareStore, CreateCompareInput};

    let folder = std::env::temp_dir().join(format!("locust-tune-counts-{}-{}", std::process::id(), crate::invariants::unique_nanos()));
    struct Remove(std::path::PathBuf);
    impl Drop for Remove { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
    let _remove = Remove(folder.clone());
    let store = CompareStore::new(folder, None).unwrap();
    let cmp = store.create(CreateCompareInput {
        teammate_id: Some("tm_wren".into()),
        prompt: "Explain the cause.".into(),
        routes: tune_routes("claude", "sonnet", None, None, None, "Be concise.", &draft("Check your work."), &draft("Name your assumptions.")),
        changes: true, changes_in: None, blind: true, base: None, rerun_of: None,
    }).unwrap();
    let answer = |slot: Slot, score: Option<usize>, check| BenchmarkAnswer {
        key: slot.as_str().into(), runtime: "claude".into(), model: "sonnet".into(),
        effort: None, name: slot.upper().into(), answered: true, met: score, of: score.map(|_| 3),
        span_ms: None, cost: None, check, slot: Some(slot),
    };
    let runs: Vec<_> = (0..4).map(|index| BenchmarkRunInput {
        compare_id: format!("cmp_{index}"),
        answers: vec![
            answer(Slot::A, Some(2), None),
            answer(Slot::B, Some(if index == 3 { 1 } else { 3 }), Some(BenchmarkCheck::Passed)),
            answer(Slot::C, None, None),
        ],
    }).collect();
    let measured = tune_measured_of(&cmp, &benchmark_rows(&runs));
    assert_eq!(measured.iter().map(|r| (r.slot, r.runs, r.scored, r.score, r.every_point, r.checked, r.check_passed)).collect::<Vec<_>>(),
        [(Slot::A, 4, 4, Some(67), 0, 0, 0), (Slot::B, 4, 4, Some(83), 3, 4, 4), (Slot::C, 4, 0, None, 0, 0, 0)],
        "rounded measurement crosses to the tune note whole, one row per column");
}
