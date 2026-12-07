//! A Claude turn asks the person with Claude Code's own AskUserQuestion wherever the bridge can answer it (every mode
//! but Auto), so it is not taught Locust's `<locust-ask>` block there (round 32 piece 2, Colin's ask 50, 7 Dec 2026).
//! Auto has no bridge, and keeps the block.
use super::*;

#[test]
fn a_claude_turn_is_taught_the_ask_block_only_in_auto() {
    let t = Temp::new();
    for mode in ["ask", "plan", "accept-edits", "approve-each"] {
        let (args, told) = super::claude_plan_mode::claude_told(&t, mode, "Pick a database for the fixture.");
        assert!(args.iter().any(|a| a == "--permission-prompt-tool"), "{mode}: {args:?}");
        assert!(!told.contains("<locust-ask>"), "{mode}: {told}");
        assert!(!told.contains("stop and ask instead of choosing"), "{mode}: {told}");
        // The other formats still go: a file handed over, and follow-ups.
        assert!(told.contains("<locust-file>"), "{mode}: {told}");
    }
    // Auto runs only where Settings allow it, as in Electron.
    let mut settings = crate::workspace_settings::load(&t.store()).unwrap();
    settings.auto_mode = true;
    crate::workspace_settings::save(&t.store(), &settings).unwrap();
    let (args, told) = super::claude_plan_mode::claude_told(&t, "auto", "Pick a database for the fixture.");
    assert!(!args.iter().any(|a| a == "--permission-prompt-tool"), "{args:?}");
    assert!(told.contains("<locust-ask>"), "{told}");
}
