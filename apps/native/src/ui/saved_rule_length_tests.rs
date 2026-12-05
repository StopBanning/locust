//! SavedApprovalRules.tsx:164–172 sets HTML maxLength={500}. Its renderer case already lives in
//! try_saved_rule_tests.rs. These event drives cover the browser behavior that the JSX delegates.
use super::*;
use locust_core::approval_rules::{ApprovalRule, RuleEffect, RuleKind};
use rune::{Env, Ime, Key, Runtime};

const MAX: usize = 500;

fn fixture_rule() -> ApprovalRule {
    ApprovalRule {
        rule_id: "ls-check".into(), effect: RuleEffect::Allow, kind: RuleKind::Command,
        pattern: "ls".into(), teammate_id: None, folder: None,
        created_at: "2026-11-29T12:00:00Z".into(), uses: None, last_used_at: None,
    }
}

fn mounted() -> Runtime<State> {
    let mut state = State::default();
    state.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Teammates);
    state.people_panel.rules = vec![fixture_rule()];
    let mut rt = Runtime::new(state, |s, _| crate::settings_panel::view(s, &Palette::new(true)),
        (1215.0, 2600.0), Env::new(true, 1.0));
    focus(&mut rt);
    rt
}

fn focus(rt: &mut Runtime<State>) {
    rt.frame(0.0);
    let (x, y) = rt.find("try-saved-rule-command").expect("the Saved approvals trial field is mounted");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

fn value(rt: &Runtime<State>) -> &str {
    &rt.state.people_panel.tried_rule.0.text
}

#[test]
fn trial_paste_keeps_exactly_500_ascii_units_and_refuses_another_key() {
    let mut rt = mounted();
    let ascii = "x".repeat(MAX);
    rt.paste(format!("{ascii}y"));
    rt.frame(0.0);
    assert_eq!(value(&rt), ascii);
    rt.key(Key::Text("z".into()).into());
    rt.frame(0.0);
    assert_eq!(value(&rt), ascii);
}

#[test]
fn trial_paste_counts_surrogate_pairs_without_splitting_one() {
    let mut rt = mounted();
    let text = "🦀".repeat(MAX / 2 - 1) + "a";
    rt.paste(format!("{text}🦀"));
    rt.frame(0.0);
    assert_eq!(value(&rt), text);
    rt.ime(Ime::Commit("b".into()));
    rt.frame(0.0);
    assert_eq!(value(&rt), text + "b");
}

#[test]
fn replacing_a_selection_at_the_limit_frees_room_for_the_next_insert() {
    let mut rt = mounted();
    let text = "x".repeat(MAX - 2) + "ab";
    rt.paste(text);
    rt.frame(0.0);
    rt.update(|s, _| {
        s.people_panel.tried_rule.0.anchor = MAX - 2;
        s.people_panel.tried_rule.0.focus = MAX;
    });
    rt.frame(0.0);
    rt.paste("🦀Z");
    rt.frame(0.0);
    assert_eq!(value(&rt), "x".repeat(MAX - 2), "the first paste removes the selection at capacity");
    rt.paste("🦀Z");
    rt.frame(0.0);
    assert_eq!(value(&rt), "x".repeat(MAX - 2) + "🦀");
    rt.key(Key::Backspace.into());
    rt.frame(0.0);
    assert_eq!(value(&rt), "x".repeat(MAX - 2));
}

#[test]
fn the_trial_value_after_paste_is_the_value_the_verdict_reads() {
    let mut rt = mounted();
    rt.paste(format!("ls{} unoffered", " ".repeat(MAX - 2)));
    rt.frame(0.0);
    assert_eq!(value(&rt).encode_utf16().count(), MAX);
    assert!(rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|s| s.contains("it runs without asking"))));
    assert!(!rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|s| s.contains("Use 500 characters"))));
    assert!(rt.state.flight.is_none(), "a trial never starts a run");
}

#[test]
fn reopening_the_panel_keeps_the_trial_limit() {
    let mut rt = mounted();
    rt.update(|s, _| {
        open(s);
        s.people_panel.rules = vec![fixture_rule()];
        s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Teammates);
    });
    focus(&mut rt);
    rt.paste("a".repeat(MAX + 1));
    rt.frame(0.0);
    assert_eq!(value(&rt).len(), MAX);
}

// This draws only the live trial control beside the equivalent Electron fixture. It is not a reference pin.
#[test]
#[ignore = "optional Job 74 review image; run this test alone with LOCUST_RULE_TRIAL_REVIEW"]
fn draw_the_trial_for_the_side_by_side() {
    let Ok(path) = std::env::var("LOCUST_RULE_TRIAL_REVIEW") else { return };
    let spec = rune::tooling::AppSpec {
        fonts: crate::look::FONTS,
        families: crate::look::FAMILIES,
        ..rune::tooling::AppSpec::new("Saved-rule trial", (680.0, 240.0), || {
            let mut s = State::default();
            s.people_panel.rules.push(fixture_rule());
            s.people_panel.tried_rule.0.paste(&format!("ls{} unoffered", " ".repeat(MAX - 2)));
            assert_eq!(s.people_panel.tried_rule.0.text.encode_utf16().count(), MAX);
            s
        }, |s, _| {
            col().w_full().h_full().fill(crate::look::tokens(true).color("bg-app"))
                .child(try_saved_rule(&s.people_panel, &Palette::new(true)))
        })
    };
    let app = rune::App::new(spec).srgb_blend(true).font_smoothing(crate::look::type_::SMOOTHING);
    rune::tooling::headless(app, rune::tooling::Args::parse_from(
        ["--snap", &path, "--at", "0", "--scale", "1"].map(str::to_owned).into(),
    ));
}
