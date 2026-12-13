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
