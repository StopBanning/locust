//! The buddy's board: which session comes first, and which changes earn a bubble.
use super::*;
use BuddyState::*;

fn k(id: &str) -> Key {
    Key { source: Source::ClaudeCode, id: id.into() }
}
fn began(key: Key) -> Change {
    Change::TurnBegan { key }
}
fn finished(key: Key) -> Change {
    Change::Finished { key, last_said: None }
}
fn asked(key: Key) -> Change {
    Change::Asked { key, ask: Ask { kind: AskKind::Run, what: "cargo test".into() } }
}
fn failed(key: Key) -> Change {
    Change::Failed { key, error: "rate limit".into() }
}
fn states(board: &Board) -> Vec<BuddyState> {
    board.rows().iter().map(|s| s.state).collect()
}

#[test]
fn a_waiting_session_comes_before_a_stuck_a_finished_and_a_working_one() {
    let mut board = Board::new();
    board.apply(began(k("working")), 1);
    board.apply(finished(k("ready")), 2);
    board.apply(failed(k("blocked")), 3);
    board.apply(asked(k("needs")), 4);
    assert_eq!(states(&board), [NeedsYou, Blocked, Ready, Working]);
    assert_eq!(board.top(), NeedsYou);
    // Control: with nothing waiting or stuck, the finished one leads.
    let mut calm = Board::new();
    calm.apply(began(k("working")), 1);
    calm.apply(finished(k("ready")), 2);
    assert_eq!(states(&calm), [Ready, Working]);
    assert_eq!(calm.top(), Ready);
    assert_eq!(Board::new().top(), Idle);
}

#[test]
fn the_session_in_its_state_longest_comes_first_and_ties_keep_arrival_order() {
    let mut board = Board::new();
    board.apply(began(k("late")), 20);
    board.apply(began(k("early")), 10);
    board.apply(began(k("tie1")), 30);
    board.apply(began(k("tie2")), 30);
    let ids: Vec<&str> = board.rows().iter().map(|s| s.key.id.as_str()).collect();
    assert_eq!(ids, ["early", "late", "tie1", "tie2"]);
}

#[test]
fn a_turn_of_a_minute_earns_a_bubble_and_a_shorter_one_does_not() {
    let mut b = Board::new();
    b.apply(began(k("a")), 0);
    assert_eq!(b.apply(finished(k("a")), 59_999), None);
    // Control: one millisecond more does.
    b.apply(began(k("b")), 0);
    assert_eq!(b.apply(finished(k("b")), 60_000), Some(Pop { key: k("b"), state: Ready }));
}

#[test]
fn a_finish_with_no_known_start_only_changes_the_state() {
    let mut b = Board::new();
    assert_eq!(b.apply(finished(k("a")), 1_000_000), None);
    assert_eq!(b.get(&k("a")).unwrap().state, Ready);
    // Control: the same finish after a known start long enough ago does pop.
    b.apply(began(k("b")), 0);
    assert!(b.apply(finished(k("b")), 1_000_000).is_some());
}

#[test]
fn an_ask_and_a_failure_always_earn_a_bubble() {
    let mut b = Board::new();
    assert_eq!(b.apply(asked(k("a")), 1), Some(Pop { key: k("a"), state: NeedsYou }));
    assert_eq!(b.apply(failed(k("b")), 1), Some(Pop { key: k("b"), state: Blocked }));
    // Control: beginning a turn and a tool starting do not.
    assert_eq!(b.apply(began(k("c")), 1), None);
    assert_eq!(b.apply(Change::Active { key: k("c") }, 2), None);
}

#[test]
fn two_sessions_in_one_folder_are_two_rows() {
    let mut b = Board::new();
    for id in ["a", "b"] {
        b.apply(Change::Seen { key: k(id), folder: "/work/repo".into(), pid: None, transcript: None }, 1);
    }
    assert_eq!(b.rows().len(), 2);
    assert!(b.rows().iter().all(|s| s.folder == std::path::Path::new("/work/repo")));
    // Control: the same id seen again is still one row.
    b.apply(Change::Seen { key: k("a"), folder: "/work/repo".into(), pid: Some(7), transcript: None }, 2);
    assert_eq!(b.rows().len(), 2);
    assert_eq!(b.get(&k("a")).unwrap().pid, Some(7));
}

#[test]
fn seeing_a_session_again_never_changes_its_state_or_blanks_what_is_known() {
    let mut b = Board::new();
    b.apply(Change::Seen { key: k("a"), folder: "/work/repo".into(), pid: Some(7), transcript: Some("/t.jsonl".into()) }, 1);
    assert_eq!(b.get(&k("a")).unwrap().state, Idle);
    b.apply(asked(k("a")), 2);
    b.apply(Change::Seen { key: k("a"), folder: "".into(), pid: None, transcript: None }, 3);
    let s = b.get(&k("a")).unwrap();
    assert_eq!(s.state, NeedsYou);
    assert_eq!(s.folder, std::path::Path::new("/work/repo"));
    assert_eq!(s.pid, Some(7));
    // Control: a non-empty folder does replace it.
    b.apply(Change::Seen { key: k("a"), folder: "/elsewhere".into(), pid: None, transcript: None }, 4);
    assert_eq!(b.get(&k("a")).unwrap().folder, std::path::Path::new("/elsewhere"));
}

#[test]
fn a_late_tool_event_does_not_wake_a_finished_session() {
    let mut b = Board::new();
    b.apply(began(k("a")), 0);
    b.apply(finished(k("a")), 10);
    b.apply(Change::Active { key: k("a") }, 11);
    b.apply(Change::Answered { key: k("a"), ask: None }, 12);
    assert_eq!(b.get(&k("a")).unwrap().state, Ready);
    // Control: a new TurnBegan gives Working, and then tools count again.
    b.apply(began(k("a")), 20);
    assert_eq!(b.get(&k("a")).unwrap().state, Working);
    // A failed session is also not woken by a late tool event.
    b.apply(failed(k("f")), 1);
    b.apply(Change::Active { key: k("f") }, 2);
    assert_eq!(b.get(&k("f")).unwrap().state, Blocked);
}

#[test]
fn a_question_after_a_finish_still_needs_you() {
    let mut b = Board::new();
    b.apply(began(k("a")), 0);
    b.apply(finished(k("a")), 10);
    // Claude Code's idle prompt arrives after the stop.
    b.apply(asked(k("a")), 11);
    assert_eq!(b.get(&k("a")).unwrap().state, NeedsYou);
}

#[test]
fn a_tool_starting_does_not_clear_an_ask() {
    let mut b = Board::new();
    b.apply(asked(k("a")), 1);
    b.apply(Change::Active { key: k("a") }, 2);
    assert_eq!(b.get(&k("a")).unwrap().state, NeedsYou);
    assert!(b.get(&k("a")).unwrap().ask.is_some());
    // Control: Asked then Answered is Working, with the ask gone.
    b.apply(asked(k("b")), 1);
    b.apply(Change::Answered { key: k("b"), ask: None }, 2);
    assert_eq!(b.get(&k("b")).unwrap().state, Working);
    assert!(b.get(&k("b")).unwrap().ask.is_none());
}

#[test]
fn another_tools_finish_does_not_answer_a_waiting_ask() {
    // /buggin F2 (14 Dec): Claude runs other tools while an ask waits, and a subagent's tools share the session.
    let run = |what: &str| Some(Ask { kind: AskKind::Run, what: what.into() });
    let mut b = Board::new();
    b.apply(Change::Asked { key: k("a"), ask: Ask { kind: AskKind::Run, what: "npm test".into() } }, 1);
    b.apply(Change::Answered { key: k("a"), ask: Some(Ask { kind: AskKind::Use, what: "Read".into() }) }, 2);
    b.apply(Change::Answered { key: k("a"), ask: run("ls") }, 3);
    assert_eq!(b.get(&k("a")).unwrap().state, NeedsYou);
    b.apply(Change::Answered { key: k("a"), ask: run("npm test") }, 4);
    assert_eq!(b.get(&k("a")).unwrap().state, Working);
    // A question waits for its own tool only.
    b.apply(Change::Asked { key: k("q"), ask: Ask { kind: AskKind::Question, what: "Which?".into() } }, 1);
    b.apply(Change::Answered { key: k("q"), ask: run("ls") }, 2);
    assert_eq!(b.get(&k("q")).unwrap().state, NeedsYou);
    b.apply(Change::Answered { key: k("q"), ask: Some(Ask { kind: AskKind::Question, what: "Which?".into() }) }, 3);
    assert_eq!(b.get(&k("q")).unwrap().state, Working);
}

#[test]
fn a_state_keeps_its_start_while_it_does_not_change() {
    let mut b = Board::new();
    b.apply(began(k("a")), 10);
    b.apply(Change::Active { key: k("a") }, 50);
    assert_eq!(b.get(&k("a")).unwrap().since_ms, 10);
    // Control: a change of state moves it.
    b.apply(asked(k("a")), 60);
    assert_eq!(b.get(&k("a")).unwrap().since_ms, 60);
}

#[test]
fn an_ended_session_is_gone() {
    let mut b = Board::new();
    b.apply(began(k("a")), 1);
    b.apply(began(k("b")), 1);
    b.apply(Change::Ended { key: k("a") }, 2);
    assert!(b.get(&k("a")).is_none());
    // Control: the other session remains.
    assert!(b.get(&k("b")).is_some());
    // Ending one never seen does not create it.
    b.apply(Change::Ended { key: k("zzz") }, 3);
    assert!(b.get(&k("zzz")).is_none());
}

#[test]
fn dismissing_clears_ready_and_stuck_but_not_a_waiting_ask() {
    let mut b = Board::new();
    b.apply(finished(k("ready")), 1);
    b.apply(failed(k("blocked")), 1);
    b.apply(asked(k("needs")), 1);
    for id in ["ready", "blocked", "needs"] {
        b.dismiss(&k(id));
    }
    assert_eq!(b.get(&k("ready")).unwrap().state, Idle);
    let blocked = b.get(&k("blocked")).unwrap();
    assert_eq!((blocked.state, blocked.error.as_deref()), (Idle, None));
    // Control: the waiting ask is untouched.
    let needs = b.get(&k("needs")).unwrap();
    assert_eq!(needs.state, NeedsYou);
    assert!(needs.ask.is_some());
}

#[test]
fn nothing_is_live_when_every_session_is_idle_or_finished() {
    let mut b = Board::new();
    assert!(!b.live());
    b.apply(Change::Seen { key: k("idle"), folder: "/x".into(), pid: None, transcript: None }, 1);
    b.apply(finished(k("ready")), 1);
    b.apply(failed(k("blocked")), 1);
    assert!(!b.live());
    // Control: one Working makes it true, and so does one waiting.
    b.apply(began(k("w")), 2);
    assert!(b.live());
    b.apply(Change::Ended { key: k("w") }, 3);
    b.apply(asked(k("n")), 3);
    assert!(b.live());
}

#[test]
fn an_interrupted_ask_goes_idle_without_a_bubble() {
    let mut b = Board::new();
    b.apply(began(k("a")), 0);
    b.apply(asked(k("a")), 10);
    assert_eq!(b.apply(Change::Interrupted { key: k("a") }, 20), None);
    assert_eq!(b.get(&k("a")).unwrap().state, Idle);
    assert_eq!(b.get(&k("a")).unwrap().ask, None);
    // Control: on a working session it changes nothing.
    b.apply(began(k("w")), 0);
    b.apply(Change::Interrupted { key: k("w") }, 20);
    assert_eq!(b.get(&k("w")).unwrap().state, Working);
}

#[test]
fn an_ask_after_a_finish_makes_the_next_answer_count() {
    let mut b = Board::new();
    b.apply(began(k("a")), 0);
    b.apply(finished(k("a")), 5);
    b.apply(asked(k("a")), 10);
    b.apply(Change::Answered { key: k("a"), ask: None }, 20);
    assert_eq!(b.get(&k("a")).unwrap().state, Working);
    // Control: with no ask in between, an answer after a finish is ignored.
    b.apply(began(k("c")), 0);
    b.apply(finished(k("c")), 5);
    b.apply(Change::Answered { key: k("c"), ask: None }, 20);
    assert_eq!(b.get(&k("c")).unwrap().state, Ready);
}

#[test]
fn a_second_finish_with_no_new_turn_does_not_pop_again() {
    let mut b = Board::new();
    b.apply(began(k("a")), 0);
    assert_eq!(b.apply(finished(k("a")), 60_000), Some(Pop { key: k("a"), state: Ready }));
    assert_eq!(b.apply(finished(k("a")), 120_000), None);
    // Control: a new turn that runs a minute pops again.
    b.apply(began(k("a")), 130_000);
    assert_eq!(b.apply(finished(k("a")), 190_000), Some(Pop { key: k("a"), state: Ready }));
}

#[test]
fn a_finished_turn_keeps_how_long_it_took() {
    let mut board = Board::new();
    board.apply(began(k("a")), 0);
    board.apply(finished(k("a")), 840_000);
    let session = board.get(&k("a")).unwrap();
    assert_eq!((session.took_ms, session.turn_began_ms), (Some(840_000), None));
    // Control: a Finished with no known start gives no length.
    board.apply(finished(k("b")), 840_000);
    assert_eq!(board.get(&k("b")).unwrap().took_ms, None);
}
