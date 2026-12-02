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
        // Tall enough for the whole Teammates page: the saved approvals sit below the teammates' own sections.
        (1200.0, 2600.0), rune::Env::new(true, 1.0));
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

// case: then says how many go and that every card asks again, with a way back (the way back removes nothing)
#[test]
fn keep_them_goes_back_without_trying_to_remove_a_rule() {
    // SavedApprovalRules (Electron 3f8b2e0b2): Keep them only closes the confirmation. With no data folder any remove
    // fails and says so, so a Keep that removed would leave the failure words here.
    let mut s = State::default();
    s.people_panel.rules = (0..2).map(|i| rule(&i.to_string(), RuleEffect::Allow)).collect();
    let mut rt = settings(s);
    press(&mut rt, "ask-remove-all-rules");
    press(&mut rt, "keep-saved-rules");
    assert!(rt.state.people_panel.rules_problem.is_none(), "Keep them tried a remove: {:?}", rt.state.people_panel.rules_problem);
    assert!(!words(&rt).contains("could not be removed"));
    assert!(rt.find("ask-remove-all-rules").is_some(), "back to the offer to start over");
}

struct RuleStoreDir(std::path::PathBuf);
impl Drop for RuleStoreDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// case: removing one rule removes that rule and the list shows what is left
#[test]
fn removing_one_rule_removes_only_it_and_the_list_shows_the_rest() {
    // SavedApprovalRules (Electron 3f8b2e0b2): each rule's Remove deletes that rule, then the list is read again.
    let root = std::env::temp_dir().join(format!("locust-saved-rules-{}", locust_core::invariants::unique_nanos()));
    let _dir = RuleStoreDir(root.clone());
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let draft = |pattern: &str| locust_core::approval_rules::ApprovalRuleDraft {
        effect: RuleEffect::Allow, kind: RuleKind::Command, pattern: pattern.into(), teammate_id: None, folder: None,
    };
    let first = crate::approval_rule_store::add(&store, draft("echo one")).unwrap();
    crate::approval_rule_store::add(&store, draft("echo two")).unwrap();
    let mut s = State::default();
    s.data = Some(store.clone());
    reload_rules(&mut s);
    assert_eq!(s.people_panel.rules.len(), 2);
    let mut rt = settings(s);
    press(&mut rt, &format!("rule-remove-{}", first.rule_id));
    let left = crate::approval_rule_store::list(&store).unwrap();
    assert_eq!(left.iter().map(|r| r.pattern.as_str()).collect::<Vec<_>>(), ["echo two"], "only the pressed rule goes");
    assert_eq!(rt.state.people_panel.rules.iter().map(|r| r.pattern.as_str()).collect::<Vec<_>>(), ["echo two"],
        "the list is read again after the remove");
    assert!(rt.state.people_panel.rules_problem.is_none());
}

