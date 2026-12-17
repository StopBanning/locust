//! missionView.test.ts: a tool the app has words for, as a row (0.610), and OpenCode's failed call and Locust's git tool
//! as rows (0.818): `activityEntries` names them by what they did, as the drawer's row does here (`tool_row_label`).
use super::*;

fn row(tool: &str) -> String {
    tool_row_label(tool, ledger::Status::Done, tool, &ledger::ToolDetail { arguments: tool.into(), finished: true, ..Default::default() }, true)
}

/// The row's name: its words before the first " · " (the tool's word and its result follow).
fn named(tool: &str) -> String {
    row(tool).split(" \u{b7} ").next().unwrap_or("").to_owned()
}

// case: reads as what it did, not the program name
#[test]
fn a_tool_with_words_reads_as_what_it_did_not_the_program_name() {
    assert_eq!(named("imageGeneration"), "Made an image", "{}", row("imageGeneration"));
    assert!(!row("imageGeneration").contains("imageGeneration"), "{}", row("imageGeneration"));
}

/// The rows of the git and the failed-call cases (their lines and live words are core's `steps_line_tests`).
#[test]
fn locusts_git_tool_and_opencodes_failed_call_read_as_what_they_did() {
    assert_eq!(named("locust_git_branches"), "Ran git branch", "{}", row("locust_git_branches"));
    assert_eq!(named("invalid"), "Made a tool call that did not work", "{}", row("invalid"));
    // Another server's tool does not claim to be Locust's registered action.
    // Electron missionView.ts:198–209 (toolRowFallback) uses plain words for the unknown id.
    assert_eq!(named("locust_git_push"), "Used locust git push", "{}", row("locust_git_push"));
}
