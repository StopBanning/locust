//! A `claude --bg` that refuses is said in its own first line, cut at 300 characters (claude-background-runs.ts
//! `line.slice(0, 300)`). The cut was made at byte 300: a line with an accented letter there panicked the start, and
//! the window said only that Claude Code could not be reached.
use super::*;

/// A `claude` that refuses every start with `said` on stderr.
struct Refuses {
    said: String,
}

impl BackgroundHost for &Refuses {
    fn run_claude(&self, _args: &[String], _cwd: &Path, _account: Option<&str>) -> ClaudeCliOutput {
        ClaudeCliOutput { code: 1, stdout: String::new(), stderr: self.said.clone() }
    }
    fn session_of(&self, _conversation: &str, _account: Option<&str>) -> Option<String> {
        None
    }
    fn bring_in(&self, _run: &BackgroundRun) -> BringInOutcome {
        BringInOutcome::Refused("not in this test".into())
    }
}

#[test]
fn a_refusal_with_an_accented_letter_at_the_cut_is_said_not_a_crash() {
    let dir = std::env::temp_dir().join(format!("locust-bg-refusal-line-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    // 299 letters, then "é" (two bytes, so byte 300 is inside it), then more.
    let line = format!("{}é and the rest of what it said", "x".repeat(299));
    let host = Refuses { said: format!("{line}\nsecond line\n") };
    let mut runs = BackgroundRuns::new(dir.join("claude-background.json"), &host);
    let outcome = runs.start(StartBackgroundRequest {
        prompt: "Fix the cart total.".into(),
        folder: dir.to_string_lossy().into_owned(),
        sandbox: BackgroundSandbox::WorkspaceWrite,
        ask_each: false,
        conversation: None,
        teammate_id: None,
        model: None,
        effort: None,
        account: None,
    });
    let _ = fs::remove_dir_all(&dir);
    let StartBackgroundOutcome::Refused { message, needs_trust } = outcome else { panic!("{outcome:?}") };
    assert!(!needs_trust);
    // The first 300 characters, as JavaScript's `slice` counts them: the accented letter is the 300th.
    assert_eq!(message, format!("Claude Code did not start it in the background: {}é", "x".repeat(299)));
}
