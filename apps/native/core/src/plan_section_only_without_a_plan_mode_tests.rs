//! Locust's "PLAN FIRST" paragraph goes only to a Plan run on a runtime with no plan mode of its own (round 32 piece 8,
//! Colin's ask 50, 7 Dec 2026): Apple, Muse, Kilo and Cursor (until re-read) keep it. Claude Code, Codex and OpenCode
//! run Plan in their own plan mode and are told nothing about planning. Antigravity keeps it since round 34 (its
//! `--mode plan` gave no plan in print mode). Copilot, Gemini and "Your own
//! agent" start in no plan mode of theirs yet, so they keep it too (named in the round's report).
use super::*;
use crate::approval::Mode;

#[test]
fn a_plan_run_with_no_plan_mode_of_its_own_is_told_to_plan() {
    // Round 34 piece 0: agy 1.5.25 --mode plan gave no plan in print mode, so Plan is told PLAN FIRST again with no mode.
    for runtime in ["apple", "muse", "kilo", "cursor", "copilot", "gemini", "acp", "antigravity"] {
        assert_eq!(plan_section_for(runtime, Mode::Plan), Some(plan_section()), "{runtime}");
    }
}

#[test]
fn a_runtime_in_its_own_plan_mode_is_told_nothing_about_planning() {
    // Round 34 piece 0: agy 1.5.25 --mode plan gave no plan in print mode, so Plan is told PLAN FIRST again with no mode.
    for runtime in ["claude", "codex", "opencode"] {
        assert_eq!(plan_section_for(runtime, Mode::Plan), None, "{runtime}");
    }
}

#[test]
fn no_run_but_plan_is_told_to_plan() {
    for runtime in ["apple", "muse", "kilo", "cursor", "copilot", "gemini", "acp", "claude", "codex"] {
        for mode in [Mode::Ask, Mode::AcceptEdits, Mode::ApproveEach, Mode::Auto] {
            assert_eq!(plan_section_for(runtime, mode), None, "{runtime} {mode:?}");
        }
    }
}
