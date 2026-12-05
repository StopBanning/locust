//! missionView.test.ts: a tool the app has words for, as a row (0.610), and OpenCode's failed call and Locust's git tool
//! as rows (0.818): `activityEntries` names them by what they did, as the drawer's row does here (`tool_row_label`).
use super::*;

fn row(tool: &str) -> String {
    tool_row_label(tool, ledger::Status::Done, tool, &ledger::ToolDetail { arguments: tool.into(), finished: true, ..Default::default() }, true)
}

// case: reads as what it did, not the program name
#[test]
fn a_tool_with_words_reads_as_what_it_did_not_the_program_name() {
    let label = row("imageGeneration");
    assert!(label.starts_with("Made an image"), "{label}");
    assert!(!label.contains("imageGeneration"), "{label}");
}

/// The rows of the git and the failed-call cases (their lines and live words are core's `steps_line_tests`).
#[test]
fn locusts_git_tool_and_opencodes_failed_call_read_as_what_they_did() {
    assert!(row("locust_git_branches").starts_with("Ran git branch"), "{}", row("locust_git_branches"));
    assert!(row("invalid").starts_with("Made a tool call that did not work"), "{}", row("invalid"));
    // Another server's tool that only looks like it keeps its own name.
    assert!(row("locust_git_push").starts_with("locust_git_push"), "{}", row("locust_git_push"));
}
