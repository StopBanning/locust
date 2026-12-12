//! Electron main af9822642, apps/desktop/src/main/a-tune-can-give-a-claude-teammate-a-skill.test.ts.
use super::*;
use crate::compare::{CompareKept, CompareSlotId, CompareStore, CreateCompareInput};
use crate::skills::{Sources, copies_of, prepare_claude, remove_copies, sources_for_store};
use std::{fs, path::PathBuf};

const CURRENT: &str = "Be concise.";

fn skill() -> TuneSkill {
    TuneSkill {
        name: "check-the-cause".into(),
        description: "Use when explaining why something failed: name the evidence before the cause.".into(),
        body: "- Quote the line that shows the failure.\n- Say which assumption the cause rests on.".into(),
    }
}

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!("locust-job122-skill-{}-{}", std::process::id(), crate::invariants::unique_nanos()));
        fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

fn routes(current: &str) -> Vec<CompareRoute> {
    let how = TuneEdit { instructions: "Be concise. Check your work before you finish.".into(), why: "The answer stopped before checking.".into(), skill: None };
    let knows = TuneEdit { instructions: CURRENT.into(), why: "The answer named a cause with no evidence.".into(), skill: Some(skill()) };
    tune_routes("claude", "claude-haiku-5-5", None, None, None, current, &how, &knows)
}

fn compare(store: &CompareStore, routes: Vec<CompareRoute>) -> Result<Compare, String> {
    store.create(CreateCompareInput {
        teammate_id: Some("tm_wren".into()), prompt: "Why did it fail?".into(), routes,
        changes: false, changes_in: None, blind: true, base: None, rerun_of: None,
    })
}

// a-tune-can-give-a-claude-teammate-a-skill.test.ts:52–64
// case: takes a name Claude Code takes, one line on when, and what it says
#[test]
fn a_tune_skill_reads_only_a_full_valid_name_description_and_body() {
    assert_eq!(tune_skill_of(&json!({"name":" check-the-cause ","description":"Use when\n  explaining.","body":"\r\nSay it.\r\n"})),
        Some(TuneSkill { name: "check-the-cause".into(), description: "Use when explaining.".into(), body: "Say it.".into() }));
    for name in ["Check-The-Cause".to_owned(), "check the cause".into(), "-check".into(), "check--cause".into(), "check-".into(), "a".repeat(65), "".into(), "check_cause".into(), "check\0".into()] {
        let mut input = skill().to_json(); input["name"] = json!(name);
        assert_eq!(tune_skill_of(&input), None, "invalid skill name {name:?}");
    }
    for (k, bad) in [("description", "".to_owned()), ("description", "Use when\u{7}.".into()), ("description", "x".repeat(1025)), ("description", "😀".repeat(513)), ("body", "   ".into()), ("body", "x".repeat(8001)), ("body", "x\0y".into())] {
        let mut input = skill().to_json(); input[k] = json!(bad);
        assert_eq!(tune_skill_of(&input), None, "invalid {k}");
    }
    assert_eq!(tune_skill_of(&json!([skill().to_json()])), None);
    assert_eq!(tune_skill_of(&json!("check-the-cause")), None);
}

// a-tune-can-give-a-claude-teammate-a-skill.test.ts:66–70
// case: is written as Claude Code reads a SKILL.md: a colon in its description cannot break the header
#[test]
fn a_tune_skill_quotes_the_yaml_description_even_with_a_colon() {
    let v = TuneSkill { description: "Use when: a cause is asked for.".into(), ..skill() };
    assert_eq!(skill_markdown(&v), "---\nname: check-the-cause\ndescription: \"Use when: a cause is asked for.\"\n---\n\n- Quote the line that shows the failure.\n- Say which assumption the cause rests on.\n");
}

// a-tune-can-give-a-claude-teammate-a-skill.test.ts:74–82 (Codex/OpenCode also take skills since Electron 0.813).
// case: are asked for "knows" as a skill, and only for Claude Code
#[test]
fn a_tune_prompt_asks_for_the_skill_only_for_a_runtime_that_takes_skills() {
    let asked = tune_draft_prompt(CURRENT, &[], crate::skill_runtimes::takes_skills(Some("claude")), Some("Claude Code"));
    assert!(asked.contains("This teammate runs on Claude Code"));
    assert!(asked.contains(r#""knows":{"skill":{"name":"#));
    assert!(asked.contains(r#""how":{"instructions":"complete replacement text""#));
    let plain = tune_draft_prompt(CURRENT, &[], crate::skill_runtimes::takes_skills(Some("gemini")), None);
    assert!(!plain.contains("skill"));
    assert!(plain.contains(r#""knows":{"instructions":"complete replacement text""#));
}

// a-tune-can-give-a-claude-teammate-a-skill.test.ts:100–105
// case: run the skill in its own column alone, over Current as the card has it
#[test]
fn a_tune_skill_goes_only_in_what_it_knows_over_the_edited_current() {
    let cards = routes("Be concise. Edited on the card.");
    assert_eq!(cards.iter().map(|r| r.skill.clone()).collect::<Vec<_>>(), vec![None, None, Some(skill())]);
    assert_eq!(cards[2].instructions.as_deref(), Some("Be concise. Edited on the card."));
    assert_eq!(cards.iter().map(|r| r.label.as_deref().unwrap()).collect::<Vec<_>>(),
        ["Haiku 5.5 · Current", "Haiku 5.5 · How it works", "Haiku 5.5 · What it knows"]);
}

// a-tune-can-give-a-claude-teammate-a-skill.test.ts:107–109
// case: never call a skill setup the same as Current
#[test]
fn a_tune_counts_a_skill_as_a_distinct_setup_even_with_identical_words() {
    let setups = [
        ("Current".into(), Some(CURRENT.into()), None),
        ("How it works".into(), Some(CURRENT.into()), None),
        ("What it knows".into(), Some(CURRENT.into()), Some(skill())),
    ];
    let repeats = repeats_of(&setups);
    assert_eq!(repeats, HashMap::from([(1, "Current")]));
    assert_eq!(setups.len() - repeats.len(), 2);
}

// a-tune-can-give-a-claude-teammate-a-skill.test.ts:113–119
// case: starts only on Claude Code, and only beside its instructions
#[test]
fn a_tune_skill_requires_an_eligible_runtime_and_column_instructions() {
    let mut card = routes(CURRENT).pop().unwrap();
    for runtime in ["claude", "codex"] {
        card.runtime = runtime.into();
        assert_eq!(crate::compare::compare_skill_refusal(&[card.clone()]), None);
    }
    card.runtime = "gemini".into();
    assert_eq!(crate::compare::compare_skill_refusal(&[card.clone()]).as_deref(),
        Some("A skill reaches only a Claude Code, Codex, OpenCode, Copilot, Antigravity or Cursor teammate for now. Nothing was started."));
    card.runtime = "claude".into();
    card.instructions = None;
    assert_eq!(crate::compare::compare_skill_refusal(&[card]).as_deref(),
        Some("A skill goes with a tune’s column, beside its instructions. Nothing was started."));
}

// a-tune-can-give-a-claude-teammate-a-skill.test.ts:121–128
// case: is remembered whole with its tune, and one that will not read whole is refused
#[test]
fn a_tune_store_reopens_the_whole_skill_and_refuses_an_invalid_skill_before_writing() {
    let dir = Scratch::new();
    let store = CompareStore::new(dir.0.clone(), None).unwrap();
    let started = compare(&store, routes(CURRENT)).unwrap();
    assert_eq!(started.slots[2].route.skill, Some(skill()));
    let reopened = CompareStore::new(dir.0.clone(), None).unwrap().get(&started.compare_id).unwrap().unwrap();
    assert_eq!(reopened.slots[2].route.skill, Some(skill()));
    let mut bad = routes(CURRENT);
    bad[2].skill.as_mut().unwrap().name = "Bad Name".into();
    assert_eq!(compare(&store, bad).unwrap_err(), "A skill goes with a tune’s column, whole and valid. Nothing was started.");
}

// a-tune-can-give-a-claude-teammate-a-skill.test.ts:142–151
// case: is the kept setup’s own, or with How it works kept the other’s, beside it; none when Current was kept
#[test]
fn a_tune_offers_the_kept_skill_or_the_other_edit_but_never_when_current_wins() {
    let dir = Scratch::new();
    let store = CompareStore::new(dir.0.clone(), None).unwrap();
    let mut saved = compare(&store, routes(CURRENT)).unwrap();
    assert_eq!((kept_skill(&saved), other_skill(&saved)), (None, None));
    for (slot, expected) in [(CompareSlotId::C, (Some(skill()), None)), (CompareSlotId::B, (None, Some(("What it knows".into(), skill())))), (CompareSlotId::A, (None, None))] {
        saved.kept = Some(CompareKept { slot, at: "2026-10-21T12:00:00.000Z".into(), brought: None });
        assert_eq!((kept_skill(&saved), other_skill(&saved)), expected);
    }
}

fn set_up_skill_store(dir: &Scratch) -> crate::store::Store {
    let store = crate::store::Store::new(dir.0.join("profile"), dir.0.join("electron")).unwrap();
    crate::teammate_skills::add(&store, "tm_wren", &TuneSkill { body: "Kept check-the-cause.".into(), ..skill() }, None).unwrap();
    let folder = crate::teammate_skills::folder_of(&store, "tm_wren").unwrap();
    for (name, body) in [("unlisted", "Kept unlisted."), (".check-the-cause.0000.tmp", "half written")] {
        fs::create_dir_all(folder.join(name)).unwrap();
        fs::write(folder.join(name).join("SKILL.md"), skill_markdown(&TuneSkill { name: name.into(), body: body.into(), ..skill() })).unwrap();
    }
    store
}

// a-tune-can-give-a-claude-teammate-a-skill.test.ts:207–217
// case: is handed the skills its record lists, as the plugin `teammate`, Auto included
#[test]
fn claude_code_tune_plugin_copies_only_listed_teammate_skills_even_in_auto() {
    let dir = Scratch::new();
    let store = set_up_skill_store(&dir);
    let sources = sources_for_store(&store, "tm_wren");
    for auto in [false, true] {
        let plugins = prepare_claude(&dir.0.join("copies"), &dir.0.join("work"), false, None, auto, &sources);
        let [p] = plugins.as_slice() else { panic!("exactly the teammate plugin: {plugins:?}") };
        assert_eq!((p.name, p.skills.as_slice()), ("teammate", ["teammate:check-the-cause".to_owned()].as_slice()));
        let manifest: Value = serde_json::from_slice(&fs::read(p.dir.join(".claude-plugin/plugin.json")).unwrap()).unwrap();
        assert_eq!(manifest["name"], "teammate");
        assert_eq!(manifest["description"], "This teammate's own skills");
        assert!(fs::read_to_string(p.dir.join("skills/check-the-cause/SKILL.md")).unwrap().contains("Kept check-the-cause."));
        remove_copies(&copies_of(&plugins, None));
    }
}

// a-tune-can-give-a-claude-teammate-a-skill.test.ts:219–230
// case: in a tune’s column is handed that column’s skill, standing in for a kept one of its name
#[test]
fn claude_code_tune_plugin_replaces_only_the_candidate_name_and_disposes_its_copy() {
    let dir = Scratch::new();
    let store = set_up_skill_store(&dir);
    let mut sources = sources_for_store(&store, "tm_wren");
    sources.teammate_skills.push("unlisted".into());
    sources.candidate = Some(skill());
    let copies = dir.0.join("copies");
    let plugins = prepare_claude(&copies, &dir.0.join("work"), false, None, false, &sources);
    assert_eq!(plugins[0].skills, ["teammate:check-the-cause", "teammate:unlisted"]);
    assert_eq!(fs::read_to_string(plugins[0].dir.join("skills/check-the-cause/SKILL.md")).unwrap(), skill_markdown(&skill()));
    remove_copies(&copies_of(&plugins, None));
    let alone = prepare_claude(&copies, &dir.0.join("work"), false, None, false, &Sources { candidate: Some(skill()), ..Sources::default() });
    assert_eq!(alone[0].skills, ["teammate:check-the-cause"]);
    remove_copies(&copies_of(&alone, None));
    assert_eq!(fs::read_dir(copies).unwrap().count(), 0);
}

// a-tune-can-give-a-claude-teammate-a-skill.test.ts:232–236
// case: is handed none when the teammate keeps none
#[test]
fn claude_code_tune_plugin_adds_nothing_for_a_teammate_with_no_listed_skills() {
    let dir = Scratch::new();
    let store = set_up_skill_store(&dir);
    assert!(prepare_claude(&dir.0.join("copies"), &dir.0.join("work"), false, None, false, &sources_for_store(&store, "tm_other")).is_empty());
}
