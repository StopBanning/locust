//! Antigravity's Plan is its own plan mode (round 32 piece 4, Colin's ask 50, 7 Dec 2026). Measured on agy 1.5.25:
//! `--mode (accept-edits, auto, plan)`. Locust sent nothing for Plan before, and told it "PLAN FIRST" instead.
use super::print_args;
use crate::approval::Mode;

fn mode_flag(mode: Mode) -> Option<String> {
    let args = print_args(mode, None, None, None, &[], None);
    args.iter().position(|a| a == "--mode").map(|at| args[at + 1].clone())
}

#[test]
fn plan_starts_agy_in_its_own_plan_mode() {
    // Round 34 piece 0: agy 1.5.25 --mode plan gave no plan in print mode, so Plan is told PLAN FIRST again with no mode.
    let args = print_args(Mode::Plan, None, None, None, &[], None);
    assert_eq!(mode_flag(Mode::Plan).as_deref(), None);
    assert!(!args.iter().any(|a| a == "--dangerously-skip-permissions"), "{args:?}");
    assert!(args.iter().any(|a| a == "-p="), "{args:?}");
}

#[test]
fn no_other_mode_sends_plan_and_ask_still_sends_no_mode() {
    assert_eq!(mode_flag(Mode::Ask), None);
    assert_eq!(mode_flag(Mode::AcceptEdits).as_deref(), Some("accept-edits"));
    assert_ne!(mode_flag(Mode::Auto).as_deref(), Some("plan"));
    // Plan still reads only: its reference folders are read-only roots, as Ask's are, and it skips no permission.
    let plan = print_args(Mode::Plan, None, None, None, &["/work/reference"], None);
    assert!(plan.windows(2).any(|w| w == ["--add-dir", "/work/reference"]), "{plan:?}");
    assert!(!plan.iter().any(|a| a == "--dangerously-skip-permissions"), "{plan:?}");
}

#[test]
fn the_brief_tells_agy_nothing_about_planning() {
    // Round 34 piece 0: agy 1.5.25 --mode plan gave no plan in print mode, so Plan is told PLAN FIRST again with no mode.
    for mode in [Mode::Ask, Mode::AcceptEdits, Mode::Auto] {
        assert_eq!(crate::briefing::plan_section_for("antigravity", mode), None, "{mode:?}");
    }
    let plan = crate::briefing::plan_section_for("antigravity", Mode::Plan);
    assert_eq!(plan, Some(crate::briefing::plan_section()));
    assert!(plan.as_deref().is_some_and(|text| text.starts_with("PLAN FIRST.")), "{plan:?}");
}

#[test]
fn the_command_agy_is_started_with_carries_its_plan_mode() {
    let at = std::path::Path::new("/opt/agy/bin/agy");
    let plan = super::command_at(at, std::path::Path::new("/work"), Mode::Plan, None, None, None, &[], None).unwrap();
    let args: Vec<String> = plan.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
    // Round 34 piece 0: agy 1.5.25 --mode plan gave no plan in print mode, so Plan is told PLAN FIRST again with no mode.
    assert!(!args.windows(2).any(|w| w == ["--mode", "plan"]), "{args:?}");
    assert!(!args.iter().any(|a| a == "--mode" || a == "--dangerously-skip-permissions"), "{args:?}");
    assert!(args.iter().any(|a| a == "-p="), "{args:?}");
    let ask = super::command_at(at, std::path::Path::new("/work"), Mode::Ask, None, None, None, &[], None).unwrap();
    assert!(!ask.get_args().any(|a| a == "plan"), "{:?}", ask.get_args().collect::<Vec<_>>());
}
