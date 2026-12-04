//! Electron main's `renderer/src/apple-intelligence-runs-in-ask-only.test.ts` (3dd0bca, 0.878): Apple Intelligence as
//! the window offers it, Ask and Plan only, wearing Apple's logo.

/// RUNTIME_MARKS.apple's one path (runtimeMarks.ts:86 on Electron main, 3dd0bca): Simple Icons "Apple", apple.com.
const APPLE_PATH: &str = "M12.152 6.896c-.948 0-2.415-1.078-3.96-1.04-2.04.027-3.91 1.183-4.961 3.014-2.117 3.675-.546 9.103 1.519 12.09 1.013 1.454 2.208 3.09 3.792 3.039 1.52-.065 2.09-.987 3.935-.987 1.831 0 2.35.987 3.96.948 1.637-.026 2.676-1.48 3.676-2.948 1.156-1.688 1.636-3.325 1.662-3.415-.039-.013-3.182-1.221-3.22-4.857-.026-3.04 2.48-4.494 2.597-4.559-1.429-2.09-3.623-2.324-4.39-2.376-2-.156-3.675 1.09-4.61 1.09zM15.53 3.83c.843-1.012 1.4-2.427 1.245-3.83-1.207.052-2.662.805-3.532 1.818-.78.896-1.454 2.338-1.273 3.714 1.338.104 2.715-.688 3.559-1.701";

// case: runs in Ask and Plan only, because it has no tools
#[test]
fn runs_in_ask_and_plan_only_because_it_has_no_tools() {
    use locust_core::mode_facts::{modes_for, runs_on};
    assert!(runs_on("ask", "apple"));
    assert!(runs_on("plan", "apple"));
    for mode in ["accept-edits", "approve-each", "auto"] {
        assert!(!runs_on(mode, "apple"), "{mode}");
    }
    // The mode menu offers exactly those, on the Mac it runs on.
    assert_eq!(modes_for("apple", Some("darwin")), ["ask", "plan"]);
}

// case: wears Apple’s logo, as every other agent wears its maker’s mark
#[test]
fn wears_apples_logo_as_every_other_agent_wears_its_makers_mark() {
    let mark = super::controls::mark_drawn("apple", false).expect("Apple Intelligence has a mark");
    // No viewBox of its own: the 24 x 24 box every Simple Icons mark is drawn in.
    assert_eq!(mark.view, 24.0);
    assert_eq!(mark.body, format!(r#"<path d="{APPLE_PATH}" fill="currentColor"/>"#));
    assert!(super::controls::mark_drawn("apple", true).is_some_and(|muted| std::ptr::eq(muted, mark)), "muted, the same logo");
}
