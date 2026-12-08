//! Antigravity's Plan is Locust's PLAN FIRST paragraph again, with no `--mode plan` (round 34 Track A piece 0). Measured
//! by the Locust chat on the Mac with agy 1.5.25: `agy --mode plan --output-format json -p` answered 2 of 2 runs with one
//! sentence and no plan, while the same prompt told PLAN FIRST with no mode gave a full numbered plan, 1 of 1. Electron
//! (createAgyPrintCommand, commands.ts:1326 at 3f8b2e0b2) sends a mode only for workspace-write, none for Plan.
use super::print_args;
use crate::approval::Mode;

#[test]
fn plan_sends_the_paragraph_and_no_mode_plan() {
    let args = print_args(Mode::Plan, None, None, None, &[], None);
    assert!(!args.windows(2).any(|w| w == ["--mode", "plan"]), "{args:?}");
    let at = std::path::Path::new("/opt/agy/bin/agy");
    let command = super::command_at(at, std::path::Path::new("/work"), Mode::Plan, None, None, None, &[], None).unwrap();
    assert!(!command.get_args().any(|a| a == "plan"), "{:?}", command.get_args().collect::<Vec<_>>());
    assert_eq!(crate::briefing::plan_section_for("antigravity", Mode::Plan), Some(crate::briefing::plan_section()));
    assert!(crate::briefing::plan_section().starts_with("PLAN FIRST."));
}
