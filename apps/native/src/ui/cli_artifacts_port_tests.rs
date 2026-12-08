//! Synthetic inventory, no discovery, processes, filesystem, or wall clock.
use super::*;
use locust_core::runtime_artifacts::RuntimeArtifact;
use rune::{ElementInfo, Env, Runtime};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const FOLD: &str = "agents-artifacts-fold-codex";
const ARROW: &str = "agents-artifacts-arrow-codex";
const PATH: &str = "/home/sample/.codex/agents/long-project-reviewer-config.toml";

fn css(selector: &str) -> &str {
    CSS.split_once(selector).unwrap().1.split_once('}').unwrap().0
}

fn fixture(open: bool) -> State {
    let mut s = State::default();
    s.settings_panel.agents = Some(vec![Found {
        id: "codex".into(), display_name: "Codex CLI".into(), installed: true, version: Some("1.0".into()),
        auth: agents::Auth::Authenticated, ready: true, status: agents::Probe::Ready, unsupported_note: None,
        through_cli: false, checking: false,
    }]);
    s.settings_panel.artifacts = vec![RuntimeArtifact {
        runtime: "codex".into(), kind: "agent", name: "reviewer".into(),
        description: Some("Reads the change and names what a reviewer should investigate before they approve it.".into()),
        path: std::path::PathBuf::from(PATH),
    }];
    if open {
        s.settings_panel.artifacts_open.insert("codex".into());
    }
    s
}

fn isolated(s: &State, cx: &mut rune::Cx<State>) -> El {
    let look = crate::look::controls::Look::new(cx.system_dark());
    let codex = &s.settings_panel.agents.as_ref().unwrap()[0];
    col().w_full().children(artifacts_part(s, &look, codex))
}

fn window(
    open: bool,
    dark: bool,
    smoothing: rune::FontSmoothing,
    width: f32,
    view: fn(&State, &mut rune::Cx<State>) -> El,
) -> Runtime<State> {
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    fonts.set_font_smoothing(smoothing);
    let mut rt = Runtime::with_text(fixture(open), view, (width, 500.0), Env::new(dark, 1.0), fonts);
    rt.frame(0.0);
    rt
}

fn node<'a>(nodes: &'a [ElementInfo], key: &str) -> &'a ElementInfo {
    nodes.iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("missing {key}"))
}

fn near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() <= 0.5, "drawn {actual}, CSS {expected}");
}

// case: CliArtifacts.tsx:39–45 and shell.css:13169–13175,25913–25953:
// the scoped fold is 13px/600 and its note and kind are 12px/600, all in the UI face.
#[test]
fn cli_inventory_labels_take_the_final_ui_type_and_secondary_ink() {
    let final_rule = CSS.rsplit_once(".lc-calltodos__label {").unwrap().1.split_once('}').unwrap().0;
    assert!(final_rule.contains("font-family: var(--lc-font-ui)"));
    let scoped_rule = css(".lc-settings__pane .lc-cliartifacts__summary {");
    assert!(scoped_rule.contains("font-size: var(--lc-text-description)") && scoped_rule.contains("font-family: inherit"));
    assert!(final_rule.contains("font-weight: 600") && final_rule.contains("font-size: 12px"));
    for dark in [true, false] {
        for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
            let rt = window(true, dark, smoothing, 600.0, isolated);
            let nodes = rt.elements();
            for (key, words, size) in [
                ("artifact-summary-words", "1 agent of its own", 13.0),
                ("artifact-note", locust_core::runtime_artifacts::LISTS_NOT_RUNS, 12.0),
                ("artifact-kind", "agent", 12.0),
            ] {
                let line = node(&nodes, key);
                assert_eq!(line.text.as_deref(), Some(words));
                assert_eq!(line.text_color, Some(crate::look::controls::Look::new(dark).c("text-secondary")));
                near(line.target[3], size * type_::LEADING);
            }
            let fold = node(&nodes, FOLD);
            assert_eq!(fold.expanded, Some(true));
            assert!(fold.focusable);
            assert_eq!(fold.label.as_deref(), Some("1 agent of its own"));
        }
    }
}

// case: CliArtifacts.tsx:39–41 and shell.css:2947–2960 turn the summary marker 90° in 120ms.
#[test]
fn cli_inventory_disclosure_turns_both_ways_then_requests_no_more_frames() {
    let before = css(".lc-cliartifacts__summary::before {");
    assert!(before.contains("width: 10px") && before.contains("120ms ease"));
    assert!(css(".lc-cliartifacts[open] > .lc-cliartifacts__summary::before {").contains("rotate(90deg)"));
    for dark in [true, false] {
        let mut rt = window(false, dark, rune::FontSmoothing::Off, 600.0, isolated);
        let angle = |rt: &Runtime<State>| rt.presented_pose(ARROW).expect("the ::before marker").rotation();
        near(node(&rt.elements(), ARROW).rect[2], 10.0);
        assert!(angle(&rt).abs() < 0.001);
        assert!(rt.elements().iter().all(|e| e.key.as_deref() != Some("artifact-note")));
        for open in [true, false] {
            let (x, y) = rt.find(FOLD).expect("the visible disclosure");
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.0);
            assert_eq!(node(&rt.elements(), FOLD).expanded, Some(open));
            let mut previous = angle(&rt);
            let mut saw_intermediate = false;
            for _ in 0..6 {
                assert!(rt.frame(0.01), "the rotation must request frames");
                let next = angle(&rt);
                assert!(if open { next >= previous } else { next <= previous });
                saw_intermediate |= next > 0.01 && next < std::f32::consts::FRAC_PI_2 - 0.01;
                previous = next;
            }
            assert!(saw_intermediate);
            for _ in 0..8 {
                rt.frame(0.01);
            }
            let goal = if open { std::f32::consts::FRAC_PI_2 } else { 0.0 };
            assert!((angle(&rt) - goal).abs() < 0.001);
            assert!(!rt.frame(0.01), "no new frame after 120ms and the final paint");
        }
    }
}

// case: CliArtifacts.tsx:42–55 and shell.css:2970–3017 keep a single description line and the full path on hover.
#[test]
fn cli_inventory_row_spends_its_width_on_the_path_before_the_description() {
    assert!(css(".lc-cliartifacts__kind {").contains("min-width: 8ch"));
    assert!(css(".lc-cliartifacts__desc {").contains("text-overflow: ellipsis"));
    let path_rule = css(".lc-cliartifacts__path {");
    assert!(path_rule.contains("max-width: 24ch"));
    assert!(path_rule.contains("font-size: var(--lc-text-mono-label)"));
    for dark in [true, false] {
        for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
            let rt = window(true, dark, smoothing, 370.0, isolated);
            let nodes = rt.elements();
            let row = node(&nodes, "artifact-row-0").target;
            let kind = node(&nodes, "artifact-kind").target;
            let name = node(&nodes, "artifact-name");
            let description = node(&nodes, "artifact-description");
            let path = node(&nodes, "artifact-path");
            let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
            fonts.set_font_smoothing(smoothing);
            let eight_ch = fonts.measure("00000000", type_::FACT_LABEL, 1.0).0;
            assert!(kind[2] + 0.5 >= eight_ch);
            near(name.target[0] - kind[0] - kind[2], 8.0);
            near(description.target[0] - name.target[0] - name.target[2], 8.0);
            near(path.target[0] - description.target[0] - description.target[2], 8.0);
            near(row[0] + row[2], path.target[0] + path.target[2]);
            near(name.target[3], 14.0 * type_::LEADING);
            near(description.target[3], 13.0 * type_::LEADING);
            near(path.target[3], 10.5 * type_::LEADING);
            assert!(description.target[2] < 180.0);
            let look = crate::look::controls::Look::new(dark);
            assert_eq!(name.text_color, Some(look.c("text-secondary")));
            assert_eq!(description.text_color, Some(look.c("text-muted")));
            assert_eq!(path.text.as_deref(), Some("agents/long-project-reviewer-config.toml"));
            assert_eq!(path.help.as_deref(), Some(PATH));
            assert!((path.opacity - 0.75).abs() < 0.001);
        }
    }
}

// case: Screens.tsx:2444–2455 and shell.css:2919–2926 leave the 8px top and 16px right inside the actual agent row.
#[test]
fn cli_inventory_mounts_under_the_runtime_with_the_details_insets() {
    let block = css(".lc-cliartifacts {");
    assert!(block.contains("padding-right: var(--lc-space-6)") && block.contains("margin-top: var(--lc-space-4)"));
    let rt = window(true, true, rune::FontSmoothing::Off, 680.0, |s, cx| section(s, &Palette::new(cx.system_dark())));
    let nodes = rt.elements();
    let parts = node(&nodes, "agents-artifacts-codex");
    let column = node(&nodes, "agents-text-codex");
    assert_eq!(parts.parent, nodes.iter().position(|e| e.path == column.path));
    let prior = nodes.iter().filter(|e| e.parent == parts.parent && e.path != parts.path && e.target[1] < parts.target[1])
        .map(|e| e.target[1] + e.target[3]).max_by(f32::total_cmp).expect("the runtime name or account line");
    near(parts.target[1] - prior, 8.0);
    let row = node(&nodes, "artifact-row-0").target;
    near(parts.target[0] + parts.target[2] - row[0] - row[2], 16.0);
}

// case: CliArtifacts.tsx:27,39–40 shows no disclosure without an inventory; a stale click does not recreate it.
#[test]
fn cli_inventory_refuses_a_press_after_discovery_removed_the_inventory() {
    let mut rt = window(false, true, rune::FontSmoothing::Off, 600.0, isolated);
    let (x, y) = rt.find(FOLD).unwrap();
    rt.pointer_down(x, y);
    rt.state.settings_panel.artifacts.clear();
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert!(!rt.state.settings_panel.artifacts_open.contains("codex"));
    assert!(rt.find(FOLD).is_none());
}

// case: CliArtifacts.tsx:27,39–40 — the same refusal from the keyboard: Enter on a focused fold whose inventory
// discovery has just withdrawn opens nothing.
#[test]
fn cli_inventory_refuses_enter_after_discovery_removed_the_inventory() {
    let mut rt = window(false, true, rune::FontSmoothing::Off, 600.0, isolated);
    rt.set_full_keyboard_access(true);
    let focused = |rt: &rune::Runtime<State>| rt.elements().into_iter().any(|e| e.key.as_deref() == Some(FOLD) && e.focused);
    for _ in 0..80 {
        if focused(&rt) {
            break;
        }
        rt.key(rune::Key::Tab.into());
        rt.frame(0.0);
    }
    assert!(focused(&rt), "Tab reaches the fold");
    rt.key(rune::Key::Enter.into());
    rt.frame(0.0);
    assert!(rt.state.settings_panel.artifacts_open.contains("codex"), "Enter on the focused fold opens it");
    rt.key(rune::Key::Enter.into());
    rt.frame(0.0);
    assert!(!rt.state.settings_panel.artifacts_open.contains("codex"), "a second Enter folds it again");
    // Discovery keeps another runtime's inventory, so only the runtime check can refuse the stale press.
    let mut other = rt.state.settings_panel.artifacts[0].clone();
    other.runtime = "claude".into();
    rt.state.settings_panel.artifacts = vec![other];
    rt.key(rune::Key::Enter.into());
    assert!(!rt.state.settings_panel.artifacts_open.contains("codex"), "a stale Enter marks nothing open");
}

