//! Locust's "PLAN FIRST" paragraph goes only to a Plan run on a runtime with no plan mode of its own (round 32 piece 8,
//! Colin's ask 50, 7 Dec 2026): Apple, Muse, Kilo and Cursor (until re-read) keep it. Claude Code, Codex, Antigravity
//! and OpenCode run Plan in their own plan mode and are told nothing about planning. Copilot, Gemini and "Your own
//! agent" start in no plan mode of theirs yet, so they keep it too (named in the round's report).
use super::*;
use crate::approval::Mode;

#[test]
fn a_plan_run_with_no_plan_mode_of_its_own_is_told_to_plan() {
    for runtime in ["apple", "muse", "kilo", "cursor", "copilot", "gemini", "acp"] {
        assert_eq!(plan_section_for(runtime, Mode::Plan), Some(plan_section()), "{runtime}");
    }
}

#[test]
fn a_runtime_in_its_own_plan_mode_is_told_nothing_about_planning() {
    for runtime in ["claude", "codex", "antigravity", "opencode"] {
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
