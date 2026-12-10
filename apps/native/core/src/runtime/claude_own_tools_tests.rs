//! Claude Code's own ask, plan and to-do tools on its command line (round 32 piece 2, Colin's ask 50, 7 Dec 2026).
//! Measured on 2.1.336: headless Claude drops AskUserQuestion, ExitPlanMode, EnterPlanMode and TodoWrite even when
//! `--tools` names them, unless `--permission-prompt-tool` is set; with Locust's bridge (every mode but Auto) the ask
//! and plan tools come back. TodoWrite is gone: TaskCreate / TaskUpdate replace it, and stay in every mode.
use super::{PrintOptions, print_args};
use crate::approval::Mode;

fn tools(mode: Mode) -> Vec<String> {
    let args = print_args(&PrintOptions { mode, bridge: Some("/locust/bridge/mcp.json"), ..Default::default() }).unwrap();
    let at = args.iter().position(|a| a == "--tools").unwrap();
    args[at + 1].split(',').map(str::to_owned).collect()
}

#[test]
fn every_mode_but_auto_lists_claude_codes_ask_and_plan_tools() {
    for mode in [Mode::Ask, Mode::Plan, Mode::AcceptEdits, Mode::ApproveEach] {
        let listed = tools(mode);
        assert!(listed.iter().any(|t| t == "AskUserQuestion"), "{mode:?}: {listed:?}");
        assert!(listed.iter().any(|t| t == "ExitPlanMode"), "{mode:?}: {listed:?}");
    }
    // Auto has no bridge: Claude Code would drop them, and nobody could answer one.
    let auto = tools(Mode::Auto);
    assert!(!auto.iter().any(|t| t == "AskUserQuestion" || t == "ExitPlanMode"), "{auto:?}");
}

#[test]
fn every_mode_lists_its_task_tools_and_never_the_old_todo_tool() {
    for mode in [Mode::Ask, Mode::Plan, Mode::AcceptEdits, Mode::ApproveEach, Mode::Auto] {
        let listed = tools(mode);
        assert!(listed.iter().any(|t| t == "TaskCreate") && listed.iter().any(|t| t == "TaskUpdate"), "{mode:?}: {listed:?}");
        assert!(!listed.iter().any(|t| t == "TodoWrite"), "{mode:?}: {listed:?}");
    }
    // Ask holds no editing tool. Plan holds only its plan file's Write and Edit, which the bridge confines to the plans
    // folder (permission_bridge::plan_write_answer, 9 Dec 2026): never a shell or a notebook edit.
    let ask = tools(Mode::Ask);
    assert!(!ask.iter().any(|t| matches!(t.as_str(), "Edit" | "Write" | "NotebookEdit" | "Bash")), "{ask:?}");
    let plan = tools(Mode::Plan);
    assert!(!plan.iter().any(|t| matches!(t.as_str(), "NotebookEdit" | "Bash" | "MultiEdit")), "{plan:?}");
    assert!(plan.iter().any(|t| t == "Write") && plan.iter().any(|t| t == "Edit"), "{plan:?}");
}
