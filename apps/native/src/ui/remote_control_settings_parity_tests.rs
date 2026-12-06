//! This fixture draws the AI agents page through Settings. Its Renderer component is at 3f8b2e0b2.
use super::*;
use crate::settings_pages::SettingsPageId;
use rune::{Cx, ElementInfo, Env, Runtime};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

fn settings(installed: bool, state: Option<RemoteControlState>) -> Runtime<State> {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(SettingsPageId::Runtimes);
    s.settings_panel.agents = Some(vec![found_claude(installed)]);
    s.remote_control = state;
    let mut rt = Runtime::new(s, |s, _: &mut Cx<State>| crate::settings_panel::view(s, &Palette::new(true)),
        (1200.0, 2600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(1.0);
    rt
}

fn get<'a>(all: &'a [ElementInfo], key: &str) -> &'a ElementInfo {
    all.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}"))
}

fn rule(selector: &str) -> &'static str {
    CSS.rsplit_once(&format!("\n{selector} {{")).unwrap().1.split_once('}').unwrap().0
}

// Code-only: Screens.tsx:2337–2345 and RemoteControlSetting.tsx:69–74 decide mount, order and first-read affordance.
#[test]
fn remote_control_is_below_the_agents_heading_only_when_claude_is_installed() {
    let absent = settings(false, Some(RemoteControlState::default()));
    assert!(absent.find("remote-control").is_none());
    let mut installed = settings(true, None);
    let els = installed.elements();
    let card = get(&els, "remote-control");
    let head = els.iter().find(|e| e.text.as_deref() == Some("AI agents & accounts")).unwrap();
    let lede = get(&els, "agents-lede");
    assert!(head.target[1] < card.target[1] && card.target[1] < lede.target[1]);
    let switch = get(&els, "remote-control-switch");
    assert!(!switch.focusable, "cannot press while the initial read is pending");
    assert_eq!(get(&els, "remote-control-lede").text.as_deref(), Some(NEEDS_SIGN_IN));
    installed.update(|s, _| s.remote_control = Some(RemoteControlState::default()));
    installed.frame(2.0);
    assert!(get(&installed.elements(), "remote-control-switch").focusable);
}

// Code-only: RemoteControlSetting.tsx:65–74 delegates to the organization note and refuses unmetered starts too.
#[test]
fn remote_control_names_the_organization_policy_that_holds_the_switch() {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            locust_core::org_policy::use_policy_on_this_thread(None);
        }
    }
    let _reset = Reset;
    for (field, value) in [("phone", serde_json::json!(false)), ("monthlyLimitUsd", serde_json::json!(10))] {
        let mut policy = crate::managed_controls_tests::sample_policy();
        policy.policy.clear();
        policy.policy.insert(field.into(), value);
        locust_core::org_policy::use_policy_on_this_thread(Some(policy));
        let state = RemoteControlState { enabled: true, phase: Phase::Running, ..RemoteControlState::default() };
        let all = settings(true, Some(state)).elements();
        assert_eq!(get(&all, "remote-control-managed").text.as_deref(), Some("Set by your organization"));
        let switch = get(&all, "remote-control-switch");
        assert!(!switch.focusable);
        assert_ne!(switch.fill, crate::look::tokens(true).color("switch-on"));
    }
}

// Code-only: .lc-remoteoutput and .lc-remoteoutput__text decide dimensions and ink.
#[test]
fn remote_control_output_uses_independent_bounded_quiet_rows() {
    let long = "A line Claude Code printed unchanged.\n".repeat(80);
    let state = RemoteControlState {
        phase: Phase::Running,
        enabled: true,
        stdout: long.clone(),
        stderr: "one exact warning\n".into(),
        ..RemoteControlState::default()
    };
    let all = settings(true, Some(state)).elements();
    let output = get(&all, "remote-control-output-row");
    let rule_el = get(&all, "remote-control-output-rule");
    assert_eq!(output.fill, rune::Color::TRANSPARENT);
    assert_eq!(rule_el.target[2], output.target[2]);
    let cap: f32 = rule(".lc-remoteoutput__text").split_once("max-height: ").unwrap()
        .1.split_once("px").unwrap().0.parse().unwrap();
    let first = get(&all, "remote-control-output");
    let second = get(&all, "remote-control-errors");
    assert_eq!(first.target[3], cap);
    assert!(second.target[3] < first.target[3]);
    let words = get(&all, "remote-control-output-text");
    assert_eq!(words.text.as_deref(), Some(long.as_str()));
    assert_eq!(words.text_color, Some(crate::look::tokens(true).color("text-secondary")));
    assert_eq!(get(&all, "remote-control-output-label").text_color, Some(crate::look::tokens(true).color("text-muted")));
}

// Code-only: the base lede margin survives the Settings type override in shell.css.
#[test]
fn remote_control_lede_uses_the_unrounded_css_width_and_keeps_its_bottom_margin() {
    let all = settings(true, Some(RemoteControlState::default())).elements();
    let row = get(&all, "remote-control-row");
    let lede = get(&all, "remote-control-lede");
    assert!(rule(".lc-settings__lede").contains("margin: 0 0 var(--lc-space-4)"));
    let note = rule(".lc-settings__pane .lc-settings__note");
    let max_ch: f32 = note.split_once("max-width: ").unwrap().1.split_once("ch").unwrap().0.parse().unwrap();
    let size: f32 = note.split_once("font-size: ").unwrap().1.split_once("px").unwrap().0.parse().unwrap();
    let expected_width = max_ch * rune::text::advance("0", rune::TextStyle { size, ..type_::LABEL });
    assert!((lede.target[2] - expected_width).abs() < 1.0, "{:?}", lede.target);
    let scoped_row = rule(".lc-settings__pane .lc-policyrow");
    let pad: f32 = scoped_row.split_once("padding: ").unwrap().1.split_once("px").unwrap().0.parse().unwrap();
    let bottom_gap = row.target[1] + row.target[3] - lede.target[1] - lede.target[3];
    let margin = crate::look::tokens(true).px("space-4");
    assert!((bottom_gap - pad - margin).abs() < 0.1, "{bottom_gap}");
}
