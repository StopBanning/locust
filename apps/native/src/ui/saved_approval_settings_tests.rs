use super::*;
use locust_core::approval_rules::{ApprovalRule, RuleEffect, RuleKind};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

fn rule(id: &str, effect: RuleEffect) -> ApprovalRule {
    ApprovalRule {
        rule_id: id.into(), effect, kind: RuleKind::Command, pattern: "echo hello".into(),
        teammate_id: None, folder: None, created_at: "2026-11-29T12:00:00Z".into(),
        uses: None, last_used_at: None,
    }
}

fn settings(mut s: State) -> rune::Runtime<State> {
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Teammates);
    let mut rt = rune::Runtime::new(s, |s, _| crate::settings_panel::view(s, &Palette::new(true)),
        (1200.0, 1800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.2);
}

fn words(rt: &rune::Runtime<State>) -> String {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect::<Vec<_>>().join("\n")
}

fn element(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn css_px(selector: &str, property: &str) -> f32 {
    let block = CSS.rsplit_once(&format!("\n{selector} {{")).unwrap().1.split_once('}').unwrap().0;
    let value = block.lines().find_map(|line| line.trim().strip_prefix(&format!("{property}: "))).unwrap();
    value.trim_end_matches(';').trim_end_matches("px").parse().unwrap()
}

// case: offers to start over, and nothing more, until pressed
#[test]
fn saved_approvals_are_in_settings_without_a_second_open_button() {
    let mut s = State::default();
    s.people_panel.rules = vec![rule("a", RuleEffect::Allow)];
    let rt = settings(s);
    assert!(rt.find("ask-remove-all-rules").is_some());
    assert!(rt.find("confirm-remove-all-rules").is_none());
    assert!(!words(&rt).contains("Open saved approvals"));
    assert!(!words(&rt).contains("Every card asks again"));
}

// case: then says how many go and that every card asks again, with a way back
#[test]
fn saved_approvals_names_the_count_and_uses_the_red_confirmation() {
    let mut s = State::default();
    s.people_panel.rules = (0..3).map(|i| rule(&i.to_string(), RuleEffect::Allow)).collect();
    let mut rt = settings(s);
    press(&mut rt, "ask-remove-all-rules");
    assert!(words(&rt).contains("Remove all 3 saved rules? Every card asks again afterwards."));
    let confirm = element(&rt, "confirm-remove-all-rules");
    assert_eq!(confirm.target[3], css_px(".lc-denybutton", "height"));
    assert_eq!(confirm.border, crate::look::controls::Look::new(true).c("red-border"));
    press(&mut rt, "keep-saved-rules");
    assert!(rt.find("confirm-remove-all-rules").is_none());
    assert_eq!(rt.state.people_panel.rules.len(), 3);
}

// No Electron case measures .lc-tag or .lc-ghostbutton. shell.css supplies geometry.
#[test]
fn saved_approvals_draws_sentence_case_dots_and_ghost_actions() {
    let mut s = State::default();
    s.people_panel.rules = vec![rule("a", RuleEffect::Allow), rule("b", RuleEffect::Deny)];
    let rt = settings(s);
    assert!(words(&rt).lines().any(|line| line == "Allow"));
    assert!(words(&rt).lines().any(|line| line == "Never"));
    let draws = rt.elements();
    let dot = draws.iter().find(|e| e.path.contains("rule-tag-a") && e.key.as_deref() == Some("dot")).unwrap();
    let (_, rule) = CSS.rsplit_once("radial-gradient(circle at 3px 55%, currentColor 0 ").unwrap();
    let radius: f32 = rule.split_once("px").unwrap().0.parse().unwrap();
    assert_eq!(dot.target[2], radius * 2.0);
    assert_eq!(dot.fill, crate::look::controls::Look::new(true).c("lime-text"));
    assert_eq!(element(&rt, "rule-remove-a").target[3], css_px(".lc-ghostbutton", "height"));
    let section = element(&rt, "saved-approvals");
    assert!(section.target[2] <= 680.0);
    assert_eq!(section.radius, css_px(".lc-settings__pane .lc-settings__section--line", "border-radius"));
}

// No Electron renderer test rejects these promises. SavedApprovalRules.tsx:26,55 are the referee.
#[test]
fn saved_approvals_reports_read_and_remove_failures_without_lying_about_rules() {
    let mut read = State::default();
    reload_rules(&mut read);
    let rt = settings(read);
    assert!(words(&rt).contains("The saved rules could not be read. Every card asks until they can."));
    assert!(!words(&rt).contains("None yet."));
    let mut remove = State::default();
    remove.people_panel.rules = vec![rule("a", RuleEffect::Allow)];
    let mut rt = settings(remove);
    press(&mut rt, "ask-remove-all-rules");
    press(&mut rt, "confirm-remove-all-rules");
    assert!(words(&rt).contains("The rules could not be removed. They still answer cards; try again."));
    assert_eq!(rt.state.people_panel.rules.len(), 1);
}
