//! The bubble's words: who is asking, what for, and the one line a row shows.
use super::*;
use crate::needs_you::NEEDS_YOU_TEXT;
use crate::buddy::board::{Ask, AskKind, BuddyState, Key, Session, Source};
use std::path::PathBuf;

fn session(folder: &str, state: BuddyState, ask: Option<Ask>) -> Session {
    Session {
        key: Key { source: Source::ClaudeCode, id: "s1".into() },
        folder: PathBuf::from(folder),
        state,
        ask,
        since_ms: 0,
        turn_began_ms: None,
        took_ms: None,
        last_said: None,
        error: None,
        pid: None,
        process_birth: None,
        process_visit: 0,
        transcript: None,
        heard_ms: 0,
        desk: Default::default(),
    }
}
fn asking(folder: &str, kind: AskKind, what: &str) -> Session {
    session(folder, BuddyState::NeedsYou, Some(Ask { kind, what: what.into() }))
}
fn said(b: &Bubble) -> (&str, &str) {
    (b.title.as_str(), b.body.as_str())
}

#[test]
fn a_command_is_shown_as_it_was_asked() {
    let b = bubble(&asking("/Users/someone/now-coding", AskKind::Run, "git push"), 0).unwrap();
    assert_eq!(said(&b), ("Claude Code · now-coding needs you", "Wants to run: git push"));
    let b = bubble(&asking("/a/b", AskKind::Change, "src/main.rs"), 0).unwrap();
    assert_eq!(said(&b), ("Claude Code · b needs you", "Wants to change: src/main.rs"));
    let b = bubble(&asking("/a/b", AskKind::Use, "Browser"), 0).unwrap();
    assert_eq!(said(&b), ("Claude Code · b needs you", "Wants to use: Browser"));
    let b = bubble(&asking("/a/b", AskKind::Question, "Which one?"), 0).unwrap();
    assert_eq!(said(&b), ("Claude Code · b has a question", "Which one?"));
    let b = bubble(&asking("/a/b", AskKind::Waiting, ""), 0).unwrap();
    assert_eq!(said(&b), ("Claude Code · b is waiting for you", ""));
}

#[test]
fn a_long_command_is_cut_and_says_so() {
    let (text, was_cut) = cut(&"x".repeat(200), 90);
    assert_eq!((text.chars().count(), text.ends_with('…'), was_cut), (90, true, true));
    // Control: a short one is left alone.
    assert_eq!(cut("git push", 90), ("git push".to_string(), false));
    // The same cut reaches the bubble.
    let b = bubble(&asking("/a/b", AskKind::Run, &"x".repeat(200)), 0).unwrap();
    assert_eq!(b.body.chars().count(), "Wants to run: ".len() + NEEDS_YOU_TEXT);
    assert!(b.body.ends_with('…'));
}

#[test]
fn a_finish_through_a_real_board_says_how_long_it_took() {
    use crate::buddy::board::{Board, Change};
    let key = Key { source: Source::ClaudeCode, id: "s1".into() };
    let mut board = Board::new();
    board.apply(Change::TurnBegan { key: key.clone() }, 0);
    board.apply(Change::Finished { key: key.clone(), last_said: Some("All green.".into()) }, 14 * 60_000);
    let b = bubble(board.get(&key).unwrap(), 14 * 60_000).unwrap();
    assert!(b.body.ends_with("took 14 min"), "{}", b.body);
}

#[test]
fn a_finish_says_how_long_it_took() {
    let mut s = session("/Users/someone/now-coding", BuddyState::Ready, None);
    s.took_ms = Some(14 * 60_000);
    s.last_said = Some("All green.\nMore detail".into());
    let b = bubble(&s, 1_000 + 14 * 60_000).unwrap();
    assert_eq!(b.title, "Claude Code · now-coding finished");
    assert_eq!(b.body, "All green. · took 14 min");
}

#[test]
fn a_finish_with_no_length_says_what_it_said() {
    // Too short for Locust's finish words: the first line it said, no "took".
    let mut s = session("/a/now-coding", BuddyState::Ready, None);
    s.took_ms = Some(5_000);
    s.last_said = Some("\n  Fixed it.\nSecond line".into());
    let b = bubble(&s, 5_000).unwrap();
    assert_eq!(said(&b), ("Claude Code · now-coding finished", "Fixed it."));
    // Control: the same session after 14 minutes uses Locust's words.
    s.took_ms = Some(14 * 60_000);
    assert!(bubble(&s, 5_000).unwrap().body.ends_with("took 14 min"));
    // Nothing known about the turn, nothing said: "Done."
    s.took_ms = None;
    s.last_said = None;
    assert_eq!(bubble(&s, 5_000).unwrap().body, "Done.");
}

#[test]
fn a_stuck_session_says_why() {
    let mut s = session("/a/b", BuddyState::Blocked, None);
    s.error = Some("rate limit".into());
    assert_eq!(said(&bubble(&s, 0).unwrap()), ("Claude Code · b is stuck", "rate limit"));
    // Control: no error given.
    s.error = None;
    assert_eq!(bubble(&s, 0).unwrap().body, "The run did not finish.");
}

#[test]
fn a_working_session_has_no_bubble() {
    assert_eq!(bubble(&session("/a/b", BuddyState::Working, None), 0), None);
    assert_eq!(bubble(&session("/a/b", BuddyState::Idle, None), 0), None);
    // Control: the same session asked has one.
    assert!(bubble(&asking("/a/b", AskKind::Run, "ls"), 0).is_some());
}

#[test]
fn a_session_with_no_folder_is_just_claude_code() {
    assert_eq!(name_of(&session("", BuddyState::Working, None)), "Claude Code");
    // Control: with a folder, its last part joins the name.
    assert_eq!(name_of(&session("/a/b", BuddyState::Working, None)), "Claude Code · b");
}

#[test]
fn a_cut_never_splits_a_character() {
    let (text, was_cut) = cut(&"é".repeat(100), 90);
    assert_eq!((text.chars().count(), text.ends_with('…'), was_cut), (90, true, true));
    // Control: exactly the limit is not cut.
    assert!(!cut(&"é".repeat(90), 90).1);
}

#[test]
fn a_row_names_the_session_and_its_state() {
    assert_eq!(row_line(&session("/a/b", BuddyState::Working, None)), "Claude Code · b · working");
    assert_eq!(row_line(&session("/a/b", BuddyState::Idle, None)), "Claude Code · b · idle");
    assert_eq!(row_line(&session("/a/b", BuddyState::Ready, None)), "Claude Code · b · finished");
    assert_eq!(row_line(&session("/a/b", BuddyState::Blocked, None)), "Claude Code · b · stuck");
    assert_eq!(row_line(&asking("/a/b", AskKind::Run, "git push")), "Claude Code · b · needs you · git push");
    // Control: a question names no command.
    assert_eq!(row_line(&asking("/a/b", AskKind::Question, "Which?")), "Claude Code · b · needs you");
    // A long command keeps the row within one row's width.
    let long = row_line(&asking("/a/b", AskKind::Run, &"x".repeat(300)));
    assert_eq!((long.chars().count(), long.ends_with('…')), (NEEDS_YOU_TEXT, true));
}

#[test]
fn a_command_is_shown_exactly_with_its_line_breaks_joined() {
    let b = bubble(&asking("/a/b", AskKind::Run, "echo \"a  b\""), 0).unwrap();
    assert_eq!(b.body, "Wants to run: echo \"a  b\"");
    let b = bubble(&asking("/a/b", AskKind::Run, "cd x\nmake"), 0).unwrap();
    assert_eq!(b.body, "Wants to run: cd x ↵ make");
    let b = bubble(&asking("/a/b", AskKind::Run, "cd x\r\nmake"), 0).unwrap();
    assert_eq!(b.body, "Wants to run: cd x ↵ make");
    // Control: a one-line command has no break mark.
    assert!(!bubble(&asking("/a/b", AskKind::Run, "make"), 0).unwrap().body.contains('↵'));
    // The same for an error.
    let mut s = session("/a/b", BuddyState::Blocked, None);
    s.error = Some("not signed in\nrun login".into());
    assert_eq!(bubble(&s, 0).unwrap().body, "not signed in ↵ run login");
}

#[test]
fn a_finish_cuts_the_first_line_it_said_not_the_whole_text() {
    let mut s = session("/a/b", BuddyState::Ready, None);
    s.took_ms = Some(5_000);
    s.last_said = Some(format!("Short line.\n{}", "x".repeat(300)));
    assert_eq!(bubble(&s, 5_000).unwrap().body, "Short line.");
    // Control: a long first line is cut to a row's width.
    s.last_said = Some("y".repeat(300));
    let body = bubble(&s, 5_000).unwrap().body;
    assert_eq!((body.chars().count(), body.ends_with('…')), (NEEDS_YOU_TEXT, true));
    // A turn long enough to say what it took is cut there too, and neither shows the reply's Markdown marks.
    s.took_ms = Some(4 * 60_000);
    let body = bubble(&s, 5_000).unwrap().body;
    assert_eq!(body.strip_suffix(" · took 4 min").map(|line| line.chars().count()), Some(NEEDS_YOU_TEXT));
    s.last_said = Some("**Renamed** `__init__.py`.".into());
    assert_eq!(bubble(&s, 5_000).unwrap().body, "Renamed __init__.py. · took 4 min");
}

#[test]
fn a_session_that_needs_you_without_an_ask_is_waiting() {
    let b = bubble(&session("/a/b", BuddyState::NeedsYou, None), 0).unwrap();
    assert_eq!(said(&b), ("Claude Code · b is waiting for you", ""));
    // Control: an idle session with no ask still has no bubble.
    assert_eq!(bubble(&session("/a/b", BuddyState::Idle, None), 0), None);
}
