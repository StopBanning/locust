//! Electron `main/a-refusal-in-ask-says-the-mode.test.ts` (0.822): in Ask and Plan, OpenCode's server asks about
//! anything that acts and Locust answers no with nobody shown a card. The answer names the mode, never "declined".
use super::*;

// case: names the mode and says nobody was asked
#[test]
fn a_refusal_in_ask_or_plan_names_the_mode_and_says_nobody_was_asked() {
    assert_eq!(
        open_code_read_only_refusal(Mode::Ask, None),
        "Locust refused this without asking anyone: this teammate is in Ask mode, which reads and changes nothing, so nothing was run."
    );
    assert!(open_code_read_only_refusal(Mode::Plan, None).contains("Plan mode, which reads and plans"));
    for mode in [Mode::Ask, Mode::Plan] {
        assert!(!open_code_read_only_refusal(mode, None).to_lowercase().contains("declined"));
    }
}

// case: is what a served Ask or Plan run is given, and only one nobody answers for
#[test]
fn a_served_ask_or_plan_run_is_given_the_modes_refusal_and_only_when_nobody_answers() {
    // Electron: `handler === undefined && effectiveSandbox === 'read-only'`. Ask and Plan are the read-only modes.
    assert_eq!(rejection_message(Mode::Ask, false, None), open_code_read_only_refusal(Mode::Ask, None));
    assert_eq!(rejection_message(Mode::Plan, false, None), open_code_read_only_refusal(Mode::Plan, None));
    // A person was asked: their decline, never the mode's.
    assert_eq!(rejection_message(Mode::ApproveEach, true, None), "The person declined this in Locust.");
    // Not read-only and nobody asked (Approve each with no window, Edit files): the plain unasked refusal.
    assert_eq!(rejection_message(Mode::ApproveEach, false, None), OPENCODE_REFUSED_UNASKED);
    assert_eq!(rejection_message(Mode::AcceptEdits, false, None), OPENCODE_REFUSED_UNASKED);
    assert_eq!(
        OPENCODE_REFUSED_UNASKED,
        "Locust refused this without asking anyone: this teammate's mode does not allow it, so nothing was run."
    );
}

// case: says a read outside the folder is outside it, and names the folder
#[test]
fn open_code_explains_where_it_can_read_in_ask_and_plan() {
    let folder = "/Users/me/now-coding";
    let asked = json!({"permission": "external_directory", "patterns": ["/Users/me/Documents/review/*"]});
    let outside = open_code_read_only_refusal(Mode::Ask, Some((&asked, folder)));
    assert_eq!(outside, "Locust refused this without asking anyone: in Ask mode this teammate reads only inside its folder, /Users/me/now-coding, and /Users/me/Documents/review is outside it, so nothing was read. Read files inside that folder, or ask the person to move or attach the ones you need there.");
    let asked = json!({"permission": "read", "patterns": ["/elsewhere/PLAN.md"]});
    let plan = open_code_read_only_refusal(Mode::Plan, Some((&asked, folder)));
    assert_eq!(plan, "Locust refused this without asking anyone: in Plan mode this teammate reads only inside its folder, /Users/me/now-coding, and /elsewhere/PLAN.md is outside it, so nothing was read. Read files inside that folder, or ask the person to move or attach the ones you need there.");
    let asked = json!({"permission": "external_directory", "patterns": []});
    let unnamed = open_code_read_only_refusal(Mode::Ask, Some((&asked, folder)));
    assert_eq!(unnamed, "Locust refused this without asking anyone: in Ask mode this teammate reads only inside its folder, /Users/me/now-coding, so nothing was read. Read files inside that folder, or ask the person to move or attach the ones you need there.");
}

// case: keeps the mode's words for everything that is not a read outside the folder
#[test]
fn open_code_does_not_call_a_command_edit_or_in_folder_read_outside() {
    let folder = "/Users/me/now-coding";
    let plain = "Locust refused this without asking anyone: this teammate is in Ask mode, which reads and changes nothing, so nothing was run.";
    for asked in [
        json!({"permission": "bash", "patterns": ["ls /Users/me/Documents"]}),
        json!({"permission": "edit", "patterns": ["/Users/me/Documents/a.md"]}),
        json!({"permission": "read", "patterns": ["/Users/me/now-coding/.env"]}),
    ] {
        assert_eq!(open_code_read_only_refusal(Mode::Ask, Some((&asked, folder))), plain);
    }
}
