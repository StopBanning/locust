use super::*;
use crate::approval_rules::{ApprovalRule, RuleEffect, RuleKind, RuleVerdict};

fn rule(id: &str, effect: RuleEffect, pattern: &str) -> ApprovalRule {
    ApprovalRule {
        rule_id: id.into(),
        effect,
        kind: RuleKind::Command,
        pattern: pattern.into(),
        teammate_id: None,
        folder: None,
        created_at: "2026-11-13T00:00:00.000Z".into(),
        uses: None,
        last_used_at: None,
    }
}

fn rules() -> Vec<ApprovalRule> {
    let mut scoped = rule("r1", RuleEffect::Allow, "npm run test:*");
    scoped.teammate_id = Some("tm_wren".into());
    scoped.folder = Some("/work/shop".into());
    vec![scoped, rule("r2", RuleEffect::Deny, "rm:*"), rule("r3", RuleEffect::Allow, "ls")]
}

// case: asks the rules in every place they speak to, and names the rule that decides
#[test]
fn tries_a_command_everywhere_and_names_the_deciding_rule() {
    let lines = tried_rule_lines("npm run test -- --watch", &rules());
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].0.teammate_id, None);
    assert_eq!(lines[0].0.folder, None);
    assert_eq!(lines[0].1, RuleVerdict::Ask { why: None });
    assert_eq!(tried_rule_sentence(&lines[0].0, &lines[0].1, None),
        "Any teammate, anywhere: it asks you first. No saved rule speaks to it.");
    assert_eq!(lines[1].0.teammate_id.as_deref(), Some("tm_wren"));
    assert_eq!(lines[1].0.folder.as_deref(), Some("/work/shop"));
    assert!(matches!(&lines[1].1, RuleVerdict::Allow { rule } if rule.rule_id == "r1"));
    assert_eq!(tried_rule_sentence(&lines[1].0, &lines[1].1, Some("Wren")),
        "Wren in shop: it runs without asking, because of the rule “Wren may run commands starting \"npm run test\" in shop without asking.”");
}

// case: says a refusal and its rule, and a deny wins over an allow everywhere
#[test]
fn trying_a_refused_command_names_its_deny_rule() {
    let mut saved = rules();
    saved.insert(0, rule("r0", RuleEffect::Allow, "rm:*"));
    let lines = tried_rule_lines("rm -rf build", &saved);
    assert_eq!(lines.len(), 2);
    assert!(lines.iter().all(|(_, verdict)| matches!(verdict, RuleVerdict::Deny { rule } if rule.rule_id == "r2")));
    assert_eq!(tried_rule_sentence(&lines[0].0, &lines[0].1, None),
        "Any teammate, anywhere: it is refused, because of the rule “Any teammate may not run commands starting \"rm\".”");
    assert!(matches!(&tried_rule_lines("ls; rm -rf build", &saved)[0].1, RuleVerdict::Deny { rule } if rule.rule_id == "r2"));
}

// case: says why a compound command still asks though one of its parts is allowed
#[test]
fn trying_a_compound_command_explains_why_it_still_asks() {
    let lines = tried_rule_lines("ls | wc -l", &rules());
    assert_eq!(lines[0].1, RuleVerdict::Ask { why: Some("It is more than one simple command, so no saved rule allows it.".into()) });
    assert_eq!(tried_rule_sentence(&lines[0].0, &lines[0].1, None),
        "Any teammate, anywhere: it asks you first. It is more than one simple command, so no saved rule allows it.");
}

// case: tries nothing for an empty box, and only command rules make places
#[test]
fn blank_trials_are_silent_and_edit_rules_add_no_places() {
    let mut saved = rules();
    assert!(tried_rule_lines("   ", &saved).is_empty());
    let mut edit = rule("r4", RuleEffect::Allow, "src/**");
    edit.kind = RuleKind::Edit;
    edit.teammate_id = Some("tm_ada".into());
    saved.push(edit);
    assert_eq!(tried_rule_lines("ls", &saved).iter().map(|(place, _)| place.teammate_id.as_deref()).collect::<Vec<_>>(),
        [None, Some("tm_wren")]);
}

fn panel_view(s: &State, _: &mut Cx<State>) -> El {
    view(s, &Palette::new(true))
}

// case: draws the box under the rules with each place’s answer, and says nothing runs
#[test]
fn typing_below_saved_approvals_shows_each_answer_without_running_anything() {
    let mut s = State::default();
    s.people_panel.tab = 2;
    s.people_panel.rules = rules();
    s.people_panel.team = json!({"teammates":[{"teammateId":"tm_wren", "name":"Wren"}]});
    let mut rt = rune::Runtime::new(s, panel_view, (1080.0, 780.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(rt.find("try-saved-rule-answers").is_none());
    let (x, y) = rt.find("try-saved-rule-command").expect("the Saved approvals page draws the command field");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.paste("rm -rf build");
    rt.frame(0.0);
    assert_eq!(rt.state.people_panel.tried_rule.0.text, "rm -rf build");
    assert_eq!(rt.state.people_panel.rules, rules());
    assert!(rt.state.flight.is_none());
    let elements = rt.elements();
    let shown = |words: &str| elements.iter().find(|el| el.text.as_deref().is_some_and(|text| text.contains(words)))
        .unwrap_or_else(|| panic!("saved approvals did not draw {words}"));
    let field_label = shown("What would happen if a teammate asked to run:");
    let last_rule = shown("Any teammate may run \"ls\" without asking.");
    assert!(field_label.rect[1] > last_rule.rect[1], "the field goes below the rules");
    let refused = shown("Wren in shop: it is refused, because of the rule");
    assert_eq!(refused.text_color, Some(Palette::new(true).red));
    shown("Nothing runs here. It asks the saved rules the same question a card would.");
    shown("A never rule reads the command line. It can\u{2019}t see inside a script file.");
    assert!(rt.find("try-saved-rule-answers").is_some());
}


// case: SavedApprovalRules.tsx:93,174–180 — only nonempty results appear and the answers are announced politely.
#[test]
fn saved_rule_answers_are_a_polite_list_only_after_typing() {
    fn node(tree: &Value) -> Option<&Value> {
        if tree["key"] == "try-saved-rule-answers" { return Some(tree); }
        tree["children"].as_array()?.iter().find_map(node)
    }

    let mut s = State::default();
    s.people_panel.tab = 2;
    let mut empty = rune::Runtime::new(s, panel_view, (1080.0, 1100.0), rune::Env::new(true, 1.0));
    empty.frame(0.0);
    assert!(empty.find("try-saved-rule-command").is_none(), "no dry-run box without a saved rule");
    let mut s = State::default();
    s.people_panel.tab = 2;
    s.people_panel.rules = rules();
    s.people_panel.team = json!({"teammates":[{"teammateId":"tm_wren", "name":"Wren"}]});
    let mut rt = rune::Runtime::new(s, panel_view, (1080.0, 1100.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(node(&rt.accessibility_json()).is_none(), "the blank input has no results list");
    let (x, y) = rt.find("try-saved-rule-command").expect("saved rules offer the dry-run field");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.paste("ls");
    rt.frame(0.016);
    assert_eq!(rt.state.people_panel.tried_rule.0.text, "ls", "the real field took the input");
    assert!(rt.find("try-saved-rule-answers").is_some(), "typing a command draws the answers list");
    let tree = rt.accessibility_json();
    let answers = node(&tree).unwrap_or_else(|| panic!("the drawn answers list must be in the accessibility tree: {tree}"));
    assert_eq!(answers["role"], "list", "saved-rule results have list semantics");
    assert!(answers["states"].as_array().is_some_and(|states| states.iter().any(|s| s == "live-polite")),
        "saved-rule results must announce changes politely");
    assert!(rt.state.flight.is_none(), "the field must not execute the command");
}
