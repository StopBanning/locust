//! Electron’s shipped chain cases. Tests exercise the same loader, parser, export builder,
//! and proposal functions as the routine editor; no test-only parallel proposal.

use super::*;
use crate::routine_file::{absolute_paths_in, routine_file_text, routine_to_file};
use crate::routine_io::RoutineIO;

const CHAINS: [&str; 3] = ["fix-a-bug", "build-a-feature", "make-it-faster"];

fn read(id: &str) -> RoutineFile {
    read_shipped_template(id).unwrap_or_else(|err| panic!("{id}: {err}"))
}

fn roles(values: &[&str]) -> Vec<ChainStep> {
    values.iter().enumerate().map(|(at, role)| ChainStep {
        role: (!role.is_empty()).then(|| (*role).into()),
        check: at == values.len() - 1,
        another: false,
    }).collect()
}

fn fix() -> Vec<ChainStep> {
    roles(&["Research & Briefs", "Code & Migrations", "Docs & QA"])
}

fn council() -> Vec<ChainStep> {
    let mut out = roles(&["", "", ""]);
    out[1].another = true;
    out[2].another = true;
    out
}

fn mate(id: &str, role: &str, title: Option<&str>, runtime: &str) -> ProposableTeammate {
    ProposableTeammate {
        teammate_id: format!("tm_{id}"),
        role: role.into(),
        role_title: title.map(str::to_owned),
        runtime: Some(runtime.into()),
    }
}

fn mates(team: &[(&str, &str)]) -> Vec<ProposableTeammate> {
    team.iter().map(|(id, role)| mate(id, role, None, "opencode")).collect()
}

fn on(team: &[(&str, &str)]) -> Vec<ProposableTeammate> {
    team.iter().map(|(id, runtime)| mate(id, "Code & Migrations", None, runtime)).collect()
}

fn export(steps: &[&str], hand_offs: Value) -> RoutineFile {
    let routine = json!({
        "name": "Chain", "teammateId": "tm_wren", "handOffs": hand_offs,
        "route": {"runtime":"opencode"}
    });
    let steps = steps.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    routine_to_file(&routine, &steps, &[], &|id| Some(match id {
        "tm_wren" => "Code & Migrations",
        "tm_atlas" => "Research & Briefs",
        "tm_sable" => "Docs & QA",
        _ => return None,
    }.into()), &[])
}

#[test]
fn shipped_chains_each_ask_one_question_and_use_it() {
    // apps/desktop/src/main/the-chain-templates-hand-work-on.test.ts:44
    // case: are three, each a routine of three steps that asks one question its steps use
    for id in CHAINS {
        let file = read(id);
        assert_eq!(file.steps.len(), 3, "{id}");
        assert_eq!(file.inputs.len(), 1, "{id}");
        assert!(file.steps.iter().any(|step| step.contains(&format!("{{{{{}}}}}", file.inputs[0].key))), "{id}");
        assert_eq!(file.to_json()["route"], json!({}), "{id}");
        assert!(file.connectors.is_empty(), "{id}");
        assert!(absolute_paths_in(&file.steps).is_empty(), "{id}");
    }
}

#[test]
fn each_chain_role_is_known_and_only_its_final_step_checks() {
    // apps/desktop/src/main/the-chain-templates-hand-work-on.test.ts:56
    // case: give every step a role the roster can have, and make the last step -- and only the last -- the checker
    for id in CHAINS {
        let file = read(id);
        for (at, entry) in file.hand_offs.iter().enumerate() {
            assert!(crate::native::ROLES.contains(&entry.role.as_deref().unwrap()), "{id} step {}", at + 1);
            assert_eq!(entry.check == Some(true), at + 1 == file.hand_offs.len(), "{id} step {}", at + 1);
        }
    }
}

#[test]
fn shipped_chain_steps_are_short_and_plain() {
    // apps/desktop/src/main/the-chain-templates-hand-work-on.test.ts:67
    // case: are written short and plain: a few sentences a step, no persona, nothing that says who the reader is
    let personas = crate::static_regex!(r"(?i)\byou are (a|an|the)\b");
    for id in CHAINS {
        for step in read(id).steps {
            assert!(step.encode_utf16().count() < 700, "{id}: {step}");
            assert!(!personas.is_match(&step), "{id}: {step}");
        }
    }
}

#[test]
fn chain_checks_explain_which_result_to_check() {
    // apps/desktop/src/main/the-chain-templates-hand-work-on.test.ts:76
    // case: say what the check is for in the last step: where it broke, the plan, the same way as before
    for (id, fragments) in [
        ("fix-a-bug", &["same surface", "did not or could not test"][..]),
        ("build-a-feature", &["against the plan"][..]),
        ("make-it-faster", &["exactly the way it was measured before", "before and after"][..]),
    ] {
        for fragment in fragments {
            assert!(read(id).steps[2].contains(fragment), "{id}: {fragment}");
        }
    }
}

#[test]
fn shipped_listing_labels_only_the_chains_and_explains_every_template() {
    // apps/desktop/src/main/the-chain-templates-hand-work-on.test.ts:84
    // case: are listed as chains, with what they do; the others are not
    let listed = list_shipped_templates();
    let ids = CHAINS.into_iter().chain(["polish-overnight", "council-review"]).collect::<HashSet<_>>();
    let got = listed.iter().filter(|t| t.chain).map(|t| t.id.as_str()).collect::<HashSet<_>>();
    assert_eq!(got, ids);
    let fix = listed.iter().find(|t| t.id == "fix-a-bug").unwrap();
    assert_eq!(fix.steps, 3);
    assert_eq!(fix.asks, ["What is going wrong?"]);
    assert!(listed.iter().all(|t| t.summary.encode_utf16().count() > 10));
}

#[test]
fn only_the_working_templates_change_files() {
    // apps/desktop/src/main/the-chain-templates-hand-work-on.test.ts:91
    // case: are the ones that change files; the rest are read-only as ever
    for id in CHAINS.into_iter().chain(["polish-overnight"]) {
        assert!(template_changes_files(id), "{id}");
    }
    for id in ["review-a-file", "challenge-an-idea"] {
        assert!(!template_changes_files(id), "{id}");
    }
}

#[test]
fn overnight_polish_tests_fixes_checks_and_leaves_a_report() {
    // apps/desktop/src/main/the-chain-templates-hand-work-on.test.ts:99
    // case: runs the tests, fixes what fails, and has its fixes checked and reported -- asking nothing, naming no route
    let file = read("polish-overnight");
    assert_eq!(file.steps.len(), 3);
    assert!(file.inputs.is_empty());
    assert_eq!(file.to_json()["route"], json!({}));
    assert!(file.connectors.is_empty());
    for (step, fragment) in file.steps.iter().zip(["Do not change any file", "smallest change", "morning report"]) {
        assert!(step.contains(fragment), "{step}");
    }
    assert_eq!(file.hand_offs.iter().map(|e| e.check == Some(true)).collect::<Vec<_>>(), [false, false, true]);
}

#[test]
fn routine_parser_keeps_only_a_true_checker_and_refuses_unknown_fields() {
    // apps/desktop/src/main/the-chain-templates-hand-work-on.test.ts:113
    // case: reads a check marker, and refuses a check that is not true or a field it does not know
    let source = |entry: Value| json!({
        "format": "locust-routine", "version": 1, "name": "n", "steps": ["a"],
        "inputs": [], "handOffs": [entry], "route": {}, "connectors": []
    }).to_string();
    let checker = json!({"role":"Docs & QA", "check":true});
    assert_eq!(parse_routine_file(&source(checker.clone())).unwrap().to_json()["handOffs"], json!([checker]));
    for bad in [json!({"check":false}), json!({"check":"yes"}), json!({"teammateId":"tm_x"})] {
        assert!(parse_routine_file(&source(bad.clone())).is_err(), "{bad}");
    }
}

#[test]
fn portable_chain_contains_each_role_and_roundtrips_the_checker() {
    // apps/desktop/src/main/the-chain-templates-hand-work-on.test.ts:121
    // case: writes a chain with every step's role and its checker, so another Locust can propose for each
    let file = export(&["a", "b", "c"], json!([{}, {"teammateId":"tm_atlas"}, {"teammateId":"tm_sable", "check":true}]));
    let expected = json!([{"role":"Code & Migrations"}, {"role":"Research & Briefs"}, {"role":"Docs & QA", "check":true}]);
    assert_eq!(file.to_json()["handOffs"], expected);
    assert_eq!(parse_routine_file(&routine_file_text(&file)).unwrap().to_json()["handOffs"], expected);
}

#[test]
fn without_a_checker_only_the_steps_handed_on_export_roles() {
    // apps/desktop/src/main/the-chain-templates-hand-work-on.test.ts:129
    // case: writes a routine with no checker exactly as it always did: roles only for the steps handed on
    let file = export(&["a", "b"], json!([{}, {"teammateId":"tm_atlas"}]));
    assert_eq!(file.to_json()["handOffs"], json!([{}, {"role":"Research & Briefs"}]));
}

#[test]
fn the_only_teammate_takes_all_steps_and_still_checks() {
    // apps/desktop/src/main/the-chain-templates-hand-work-on.test.ts:137
    // case: gives every step to a teammate who is alone on the roster, the last still the checker
    let team = [mate("wren", "Custom", Some("Everything"), "opencode")];
    let steps = fix();
    assert_eq!(propose_teammates(&steps, &team), ["tm_wren"; 3]);
    assert_eq!(proposed_hand_offs(&steps, &team), (Some("tm_wren".into()), vec![json!({}), json!({}), json!({"check":true})]));
}

#[test]
fn full_roster_proposes_research_then_code_then_qa() {
    // apps/desktop/src/main/the-chain-templates-hand-work-on.test.ts:143
    // case: goes by role on a full roster: the cause to Research, the fix to Code, the check to Docs & QA
    let team = mates(&[("wren", "Code & Migrations"), ("atlas", "Research & Briefs"), ("sable", "Docs & QA"), ("ops", "Ops & Scheduling")]);
    let steps = fix();
    assert_eq!(propose_teammates(&steps, &team), ["tm_atlas", "tm_wren", "tm_sable"]);
    assert_eq!(proposed_hand_offs(&steps, &team), (Some("tm_atlas".into()), vec![json!({}), json!({"teammateId":"tm_wren"}), json!({"teammateId":"tm_sable", "check":true})]));
}

#[test]
fn roster_order_wins_and_custom_role_title_matches_case_insensitively() {
    // apps/desktop/src/main/the-chain-templates-hand-work-on.test.ts:150
    // case: takes the first teammate in roster order who has the role, and reads a custom role by its title
    let mut team = mates(&[("one", "Code & Migrations"), ("two", "Code & Migrations")]);
    team.push(mate("qa", "Custom", Some("docs & qa"), "opencode"));
    assert_eq!(propose_teammates(&fix(), &team), ["tm_one", "tm_one", "tm_qa"]);
}

#[test]
fn matching_checker_prefers_someone_who_did_not_take_a_step() {
    // apps/desktop/src/main/the-chain-templates-hand-work-on.test.ts:155
    // case: does not let whoever did the work check it when there is another teammate to
    let team = mates(&[("a", "Docs & QA"), ("b", "Docs & QA")]);
    assert_eq!(propose_teammates(&fix(), &team), ["tm_a", "tm_a", "tm_b"]);
    assert_eq!(propose_teammates(&fix(), &team[..1]), ["tm_a"; 3]);
}

#[test]
fn unmatched_steps_stay_with_the_preceding_owner_and_checker_goes_elsewhere() {
    // apps/desktop/src/main/the-chain-templates-hand-work-on.test.ts:163
    // case: still proposes someone when no role matches: the steps stay with whoever took the one before, the checker goes to another teammate
    let team = mates(&[("boss", "Chief of Staff"), ("ops", "Ops & Scheduling")]);
    assert_eq!(propose_teammates(&fix(), &team), ["tm_boss", "tm_boss", "tm_ops"]);
    assert_eq!(propose_teammates(&fix(), &team[..1]), ["tm_boss"; 3]);
}

#[test]
fn unmatched_step_follows_the_preceding_owner_even_off_the_first_row() {
    // apps/desktop/src/main/the-chain-templates-hand-work-on.test.ts:169
    // case: keeps a step nobody on the roster is suited to with whoever took the step before it, wherever they are in the roster
    let team = mates(&[("boss", "Chief of Staff"), ("code", "Code & Migrations")]);
    let steps = roles(&["Code & Migrations", "Something Nobody Has", "Docs & QA"]);
    assert_eq!(propose_teammates(&steps, &team), ["tm_code", "tm_code", "tm_boss"]);
}

#[test]
fn empty_roster_retains_checker_and_a_roleless_step_follows_preceding_owner() {
    // apps/desktop/src/main/the-chain-templates-hand-work-on.test.ts:175
    // case: proposes nobody for an empty roster, and a step with no role goes where the one before it went
    assert!(propose_teammates(&fix(), &[]).is_empty());
    assert_eq!(proposed_hand_offs(&fix(), &[]), (None, vec![json!({}), json!({}), json!({"check":true})]));
    let team = mates(&[("q", "Docs & QA"), ("c", "Code & Migrations")]);
    assert_eq!(propose_teammates(&roles(&["Docs & QA", "", ""]), &team), ["tm_q", "tm_q", "tm_c"]);
}

#[test]
fn the_real_editor_proposes_all_three_shipped_chains() {
    // apps/desktop/src/main/the-chain-templates-hand-work-on.test.ts:181
    // case: is what the three chains get from the shipped files
    let team: Vec<_> = mates(&[("wren", "Code & Migrations"), ("atlas", "Research & Briefs"), ("sable", "Docs & QA"), ("data", "Data & Reporting")])
        .into_iter().map(|who| DraftTeammate { who, route: None }).collect();
    let mut io = RoutineIO::new();
    for (id, expected_owner, hand_offs) in [
        ("fix-a-bug", "tm_atlas", json!([{}, {"teammateId":"tm_wren"}, {"teammateId":"tm_sable","check":true}])),
        ("build-a-feature", "tm_atlas", json!([{}, {"teammateId":"tm_wren"}, {"teammateId":"tm_sable","check":true}])),
        ("make-it-faster", "tm_data", json!([{}, {"teammateId":"tm_wren"}, {"check":true}])),
    ] {
        let preview = io.preview_template(id, Some("ws"), &[]).unwrap();
        let draft = chain_draft_from(&preview, &team, &json!({"runtime":"opencode"}));
        assert_eq!(draft.teammate_id.as_deref(), Some(expected_owner), "{id}");
        assert_eq!(json!(draft.hand_offs), hand_offs, "{id}");
    }
}

#[test]
fn chain_preview_exposes_roles_checker_and_file_changes_not_on_plain_routines() {
    // apps/desktop/src/main/the-chain-templates-hand-work-on.test.ts:192
    // case: previews with its roles and its checker, and says it changes files; a read-only one says neither
    let mut io = RoutineIO::new();
    let chain = io.preview_template("fix-a-bug", Some("ws"), &[]).unwrap();
    assert_eq!(chain.hand_off_roles, ["Research & Briefs", "Code & Migrations", "Docs & QA"].map(|role| Some(role.to_owned())));
    assert_eq!(chain.hand_off_checks, [false, false, true]);
    assert!(chain.changes_files);
    let plain = io.preview_template("review-a-file", Some("ws"), &[]).unwrap();
    assert_eq!(plain.hand_off_checks, [false]);
    assert!(!plain.changes_files);
}

#[test]
fn council_is_three_read_only_steps_that_end_in_a_check() {
    // apps/desktop/src/main/the-chain-templates-hand-work-on.test.ts:214
    // case: is three read-only steps that ask nothing, the last settling the other two and checking
    let file = read("council-review");
    assert_eq!(file.steps.len(), 3);
    assert!(file.inputs.is_empty());
    assert_eq!(file.to_json()["route"], json!({}));
    assert!(file.steps.iter().all(|step| step.ends_with("Do not change any file.")));
    assert!(file.steps[1].contains("agree, or disagree and say why"));
    assert!(file.steps[2].contains("at least two of the three of you"));
    assert_eq!(file.hand_offs.iter().map(|e| e.check == Some(true)).collect::<Vec<_>>(), [false, false, true]);
    assert!(!template_changes_files("council-review"));
}

#[test]
fn only_council_preview_requests_another_agent_on_later_steps() {
    // apps/desktop/src/main/the-chain-templates-hand-work-on.test.ts:226
    // case: previews which steps go to another agent; no other template says so
    assert_eq!(template_on_another_agent("council-review"), Some(&[false, true, true][..]));
    for id in CHAINS.into_iter().chain(["polish-overnight", "review-a-file", "challenge-an-idea"]) {
        assert_eq!(template_on_another_agent(id), None, "{id}");
    }
    let mut io = RoutineIO::new();
    let council = io.preview_template("council-review", Some("ws"), &[]).unwrap();
    assert_eq!(council.hand_off_checks, [false, false, true]);
    assert_eq!(council.hand_off_on_another_agent, Some(vec![false, true, true]));
    assert!(!council.changes_files);
    let fix = io.preview_template("fix-a-bug", Some("ws"), &[]).unwrap();
    assert_eq!(fix.hand_off_on_another_agent, None);
}

#[test]
fn council_proposes_each_distinct_available_agent_first() {
    // apps/desktop/src/main/the-chain-templates-hand-work-on.test.ts:245
    // case: proposes a teammate on a different agent for each review, where the roster has one
    let team = on(&[("claude", "claude"), ("claude_2", "claude"), ("codex", "codex"), ("open", "opencode")]);
    let steps = council();
    assert_eq!(propose_teammates(&steps, &team), ["tm_claude", "tm_codex", "tm_open"]);
    assert_eq!(proposed_hand_offs(&steps, &team), (Some("tm_claude".into()), vec![json!({}), json!({"teammateId":"tm_codex"}), json!({"teammateId":"tm_open", "check":true})]));
}

#[test]
fn council_falls_back_to_fresh_teammates_then_the_last_reviewer() {
    // apps/desktop/src/main/the-chain-templates-hand-work-on.test.ts:251
    // case: with two agents, the third review goes to a teammate who has not reviewed yet; with one teammate, all three are theirs
    let steps = council();
    assert_eq!(propose_teammates(&steps, &on(&[("a", "claude"), ("b", "claude"), ("c", "codex")])), ["tm_a", "tm_c", "tm_b"]);
    assert_eq!(propose_teammates(&steps, &on(&[("a", "claude"), ("b", "claude")])), ["tm_a", "tm_b", "tm_b"]);
    assert_eq!(propose_teammates(&steps, &on(&[("a", "claude")])), ["tm_a"; 3]);
}

#[test]
fn the_shipped_council_reaches_each_agent_in_the_real_editor_draft() {
    // apps/desktop/src/main/the-chain-templates-hand-work-on.test.ts:257
    // case: is what the shipped template gets, read the way the window reads it
    let team: Vec<_> = on(&[("claude", "claude"), ("codex", "codex"), ("cursor", "cursor")])
        .into_iter().map(|who| DraftTeammate { who, route: None }).collect();
    let preview = RoutineIO::new().preview_template("council-review", Some("ws"), &[]).unwrap();
    let draft = chain_draft_from(&preview, &team, &json!({"runtime":"claude"}));
    assert_eq!(draft.teammate_id.as_deref(), Some("tm_claude"));
    assert_eq!(draft.hand_offs, [json!({}), json!({"teammateId":"tm_codex"}), json!({"teammateId":"tm_cursor", "check":true})]);
}
