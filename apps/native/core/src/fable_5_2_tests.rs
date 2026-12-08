//! Fable 5.2 is the newest Fable (Electron main bec1f38aa, 4 Dec: "The picker names Fable 5.2 as the newest Fable").
//! Claude Code 2.1.334's registry maps `fable` to claude-fable-5-2; when its handshake does not name the alias's
//! version, the copied table stands in, and it still said 5.1 (Colin: "Still showing 5.1 is the newest fable").
//! Expected values are Electron's own (model-catalog.test.ts:379 and :392, a-claude-route-names-its-version.test.tsx:61
//! at bec1f38aa), written out.
use super::*;

fn names(models: &[Value], older: bool) -> Vec<String> {
    models.iter().filter(|m| (m["older"] == true) == older).map(|m| m["displayName"].as_str().unwrap().to_owned()).collect()
}

// case: claude-models.ts:45 and :81 (main af9822642, bec1f38aa) — the picker names Fable 5.2 as the newest Fable, and Fable 5.1 joins the older versions
#[test]
fn the_picker_names_fable_5_2_as_the_newest_fable_and_5_1_joins_the_older_versions() {
    // What a route on the alias reads as on the controls that pick it, with nothing learned from a run.
    assert_eq!(crate::teammate_tooltip::route_model_name("claude", "fable"), "Fable 5.2");
    // The picker before Claude Code's handshake lists anything: each alias, then the fold.
    let models = claude_models_from(Some(&json!({"aliases": ["fable", "opus", "sonnet"], "efforts": []})));
    assert_eq!(names(&models, false), ["Fable 5.2", "Opus 5.5", "Sonnet 5.5", "Haiku 5.5"]);
    assert_eq!(
        names(&models, true),
        ["Opus 5", "Opus 4.8", "Opus 4.7", "Opus 4.6", "Opus 4.5", "Fable 5.1", "Fable 5", "Sonnet 5", "Sonnet 4.6", "Sonnet 4.5", "Haiku 4.5"]
    );
    // Its levels are its registry entry's: all five (claude-models.ts:81, `efforts: FIVE`).
    let fable_5_1 = models.iter().find(|m| m["id"] == "claude-fable-5-1").expect("Fable 5.1 is offered");
    assert_eq!(fable_5_1["supportedEfforts"], json!(["low", "medium", "high", "xhigh", "max"]));
    // The picker's fold beside the current rows (RoutePicker): Fable 5.1 is offered once Fable 5.2 is the alias's.
    let offered: Vec<String> = claude_older_offered(&["Fable 5.2".to_owned()]).into_iter().map(|(_, name, _)| name).collect();
    assert_eq!(offered.iter().position(|n| n == "Fable 5.1").map(|i| offered[i + 1].as_str()), Some("Fable 5"));
}
