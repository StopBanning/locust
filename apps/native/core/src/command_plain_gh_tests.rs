//! A `gh` command with one word after it (`gh status`, `gh browse`) has nothing to say in plain words. Electron's `gh`
//! rule in `shared/command-plain.ts` takes `args.slice(2)`, which is empty for one word, so `plainCommand` answers
//! `undefined` for each of these; the Rust rule must answer `None` the same way, and never panic: the approval card
//! asks for these words on every rebuild of the window.
use super::*;

#[test]
fn a_gh_command_with_one_word_has_no_plain_words_and_does_not_panic() {
    for command in ["gh status", "gh browse", "gh help", "gh -h", "gh pr", "gh"] {
        assert!(plain_command(command).is_none(), "{command}");
    }
}

#[test]
fn a_gh_version_check_still_reads_as_one() {
    assert_eq!(
        plain_command("gh version").map(|p| (p.said, p.only_looks)),
        Some(("Shows which version of gh is installed. It only looks.".to_string(), true))
    );
}
