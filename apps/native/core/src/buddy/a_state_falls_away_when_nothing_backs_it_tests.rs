//! States that must not stick: closed terminals, refused prompts, sessions we cannot check.
use super::*;
use crate::buddy::process::{alive, parent};
use crate::buddy::{Ask, AskKind, Source};
use std::path::PathBuf;

fn k(id: &str) -> Key {
    Key { source: Source::ClaudeCode, id: id.into() }
}
fn seen(id: &str, pid: Option<i32>, transcript: Option<&str>) -> Change {
    Change::Seen { key: k(id), folder: PathBuf::from("/work/x"), pid, transcript: transcript.map(PathBuf::from) }
}
fn waiting_since_10s(id: &str) -> Board {
    let mut b = Board::new();
    b.apply(seen(id, None, Some("/t.jsonl")), 0);
    b.apply(Change::Asked { key: k(id), ask: Ask { kind: AskKind::Run, what: "ls".into() } }, 10_000);
    b
}
fn state(b: &Board, id: &str) -> BuddyState {
    b.get(&k(id)).unwrap().state
}

#[test]
fn a_closed_terminal_takes_its_session_away() {
    let mut b = Board::new();
    b.apply(seen("a", Some(7), None), 0);
    assert!(sweep(&mut b, 100, &|_| false, &|_| None));
    assert!(b.rows().is_empty());
    // Control: a live pid leaves it and reports no change.
    let mut c = Board::new();
    c.apply(seen("a", Some(7), None), 0);
    assert!(!sweep(&mut c, 100, &|_| true, &|_| None));
    assert_eq!(c.rows().len(), 1);
}

#[test]
fn an_answer_given_in_the_terminal_clears_the_ask() {
    // The person said No: no hook follows, but the transcript is written within 0.3 s (spike C).
    let mut b = waiting_since_10s("a");
    assert!(sweep(&mut b, 13_000, &|_| true, &|_| Some(12_001)));
    assert_eq!(state(&b, "a"), BuddyState::Idle);
    assert_eq!(b.get(&k("a")).unwrap().ask, None);
    // Control: modified at exactly since + 2000 leaves it waiting.
    let mut c = waiting_since_10s("a");
    assert!(!sweep(&mut c, 13_000, &|_| true, &|_| Some(12_000)));
    assert_eq!(state(&c, "a"), BuddyState::NeedsYou);
}

#[test]
fn an_escape_at_the_prompt_clears_the_ask() {
    // Esc is the same as No in spike C: no hook, transcript written within 0.3 s.
    let mut b = waiting_since_10s("a");
    assert!(sweep(&mut b, 20_000, &|_| true, &|_| Some(10_300 + 2_000)));
    assert_eq!(state(&b, "a"), BuddyState::Idle);
    // Control: a transcript last written before the ask leaves it waiting.
    let mut c = waiting_since_10s("a");
    assert!(!sweep(&mut c, 20_000, &|_| true, &|_| Some(9_000)));
    assert_eq!(state(&c, "a"), BuddyState::NeedsYou);
}

#[test]
fn a_transcript_written_with_a_heard_event_does_not_clear_the_ask() {
    // /buggin F2 (14 Dec): a parallel tool finishing writes the transcript together with its PostToolUse.
    let mut b = waiting_since_10s("a");
    b.apply(seen("a", None, Some("/t.jsonl")), 15_000);
    assert!(!sweep(&mut b, 16_000, &|_| true, &|_| Some(15_100)));
    assert_eq!(state(&b, "a"), BuddyState::NeedsYou);
    // Control: written later with nothing heard (the person said No in the terminal) clears it.
    assert!(sweep(&mut b, 18_000, &|_| true, &|_| Some(17_100)));
    assert_eq!(state(&b, "a"), BuddyState::Idle);
}

#[test]
fn a_session_we_cannot_check_is_left_alone() {
    let mut b = Board::new();
    b.apply(seen("a", None, None), 0);
    b.apply(Change::Asked { key: k("a"), ask: Ask { kind: AskKind::Run, what: "ls".into() } }, 10_000);
    assert!(!sweep(&mut b, 99_000, &|_| false, &|_| Some(99_000)));
    assert_eq!(state(&b, "a"), BuddyState::NeedsYou);
    // Control: the same session with a dead pid is taken away.
    b.apply(seen("a", Some(7), None), 0);
    assert!(sweep(&mut b, 99_000, &|_| false, &|_| None));
    assert!(b.rows().is_empty());
}

#[test]
fn this_process_is_alive_and_has_a_parent() {
    let me = std::process::id() as i32;
    assert!(alive(me));
    #[cfg(target_os = "macos")]
    assert_eq!(parent(me), Some(std::os::unix::process::parent_id() as i32));
    #[cfg(not(target_os = "macos"))]
    assert_eq!(parent(me), None);
    // Control: a pid that cannot exist is not alive, and pid 1 has no parent.
    assert!(!alive(i32::MAX));
    assert!(!alive(0));
    assert_eq!(parent(1), None);
}

#[test]
fn a_newer_ask_is_timed_from_itself_not_from_the_first_one() {
    let ask = || Ask { kind: AskKind::Run, what: "ls".into() };
    let mut b = Board::new();
    b.apply(seen("a", None, Some("/t.jsonl")), 0);
    b.apply(Change::Asked { key: k("a"), ask: ask() }, 0);
    b.apply(Change::Asked { key: k("a"), ask: ask() }, 10_000);
    assert!(!sweep(&mut b, 12_000, &|_| true, &|_| Some(11_000)));
    assert_eq!(state(&b, "a"), BuddyState::NeedsYou);
    // Control: modified more than 2 s after the newer ask clears it.
    assert!(sweep(&mut b, 13_000, &|_| true, &|_| Some(12_001)));
    assert_eq!(state(&b, "a"), BuddyState::Idle);
}

#[test]
fn job251_buddy_checks_its_own_observed_process_and_remembers_the_birth(){
    use crate::process_identity::Observation;
    const EPOCH:u64=116_444_736_000_000_000;
    let mut board=Board::new();
    board.apply(seen("a",Some(41),None),10);
    let observe=|birth| move |_:&super::super::board::Session|Some(Observation::Live{birth:Some(birth)});
    assert!(!super::sweep_observed(&mut board,10,&observe(EPOCH+50_000),&|_|None));
    assert_eq!(board.rows()[0].process_birth,Some(EPOCH+50_000));
    // A failed question or a receipt not belonging to this row says nothing.
    assert!(!super::sweep_observed(&mut board,11,&|_|Some(Observation::Unknown),&|_|None));
    assert!(!super::sweep_observed(&mut board,11,&|_|None,&|_|None));
    // Same PID but different creation stamp: the old session is gone.
    assert!(super::sweep_observed(&mut board,12,&observe(EPOCH+60_000),&|_|None));
    assert!(board.rows().is_empty());
    board.apply(seen("b",Some(41),None),10);
    // PID was replaced before the very first sweep; newer than the hook.
    assert!(super::sweep_observed(&mut board,20,&observe(EPOCH+110_000),&|_|None));
    assert!(board.rows().is_empty());
    // Explicit hook with a different PID drops its old birth.
    board.apply(seen("c",Some(41),None),10);
    super::sweep_observed(&mut board,10,&observe(EPOCH+30_000),&|_|None);
    board.apply(seen("c",Some(42),None),11);
    assert!(!super::sweep_observed(&mut board,11,&observe(EPOCH+100_000),&|_|None));
    assert_eq!(board.rows()[0].process_birth,Some(EPOCH+100_000));
}
