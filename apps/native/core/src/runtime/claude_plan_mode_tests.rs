//! Claude Code's Plan is its own plan mode (round 32 piece 1, Colin's ask 50, 7 Dec 2026): `--permission-mode plan`,
//! measured on Claude Code 2.1.336 to start a `--print` run in plan. Ask keeps `default` and the read-only tool list;
//! Plan keeps that list underneath. Accept edits never reaches `plan` (Electron codex-mission.ts:2198 records the
//! 3 Sep mapping bug where every Claude run was held in plan whatever the composer said).
use super::{BRIDGE_TOOL, PrintOptions, print_args};
use crate::approval::Mode;

const BRIDGE: &str = "/locust/bridge/mcp.json";

fn args(mode: Mode) -> Vec<String> {
    print_args(&PrintOptions { mode, bridge: Some(BRIDGE), ..Default::default() }).unwrap()
}

fn after<'a>(args: &'a [String], flag: &str) -> &'a str {
    let at = args.iter().position(|a| a == flag).unwrap_or_else(|| panic!("no {flag} in {args:?}"));
    args[at + 1].as_str()
}

#[test]
fn plan_starts_claude_code_in_its_own_plan_mode_reading_only() {
    let plan = args(Mode::Plan);
    assert_eq!(after(&plan, "--permission-mode"), "plan", "{plan:?}");
    let tools: Vec<&str> = after(&plan, "--tools").split(',').collect();
    for reads in ["Read", "Glob", "Grep"] {
        assert!(tools.contains(&reads), "{tools:?}");
    }
    for writes in ["NotebookEdit", "Bash", "MultiEdit"] {
        assert!(!tools.contains(&writes), "Plan changes nothing but its plan file: {tools:?}");
    }
    // Its plan file's Write and Edit, beside the bridge that refuses them anywhere else (claude_plan_write_tests).
    assert!(tools.contains(&"Write") && tools.contains(&"Edit"), "{tools:?}");
    // The bridge still answers the plan run's questions (the tool Claude Code needs to keep its ask and plan tools).
    assert_eq!(after(&plan, "--permission-prompt-tool"), BRIDGE_TOOL);
    assert!(plan.iter().any(|a| a == "--restricted"), "{plan:?}");
}

#[test]
fn no_mode_but_plan_sends_plan_and_accept_edits_never_does() {
    assert_eq!(after(&args(Mode::Ask), "--permission-mode"), "default");
    assert_eq!(after(&args(Mode::AcceptEdits), "--permission-mode"), "acceptEdits");
    assert_eq!(after(&args(Mode::ApproveEach), "--permission-mode"), "default");
    assert_eq!(after(&args(Mode::Auto), "--permission-mode"), "bypassPermissions");
    for mode in [Mode::Ask, Mode::AcceptEdits, Mode::ApproveEach, Mode::Auto] {
        assert!(!args(mode).iter().any(|a| a == "plan"), "{mode:?} never sends plan");
    }
}

#[test]
fn the_brief_tells_claude_code_nothing_about_planning_in_any_mode() {
    for mode in [Mode::Ask, Mode::Plan, Mode::AcceptEdits, Mode::ApproveEach, Mode::Auto] {
        assert_eq!(crate::briefing::plan_section_for("claude", mode), None, "{mode:?}");
    }
}
