//! Esc in the middle of a turn sends no `Stop`; the `idle_prompt` that follows lets the session fall back to Idle.
use super::*;
use crate::buddy::board::{Board, BuddyState, Change, Key, Pop, Source};
use serde_json::Value;

fn idle_prompt() -> Value {
    serde_json::from_str(include_str!("fixtures/Notification-idle_prompt.json")).expect("fixture is JSON")
}

fn key() -> Key {
    Key { source: Source::ClaudeCode, id: idle_prompt()["session_id"].as_str().unwrap().to_owned() }
}

/// Applies every change the idle notification means, and returns the bubbles they earned.
fn apply_idle_prompt(board: &mut Board, now_ms: u64) -> Vec<Pop> {
    changes_from_hook(&idle_prompt(), Some(7)).into_iter().filter_map(|change| board.apply(change, now_ms)).collect()
}

#[test]
fn a_working_session_falls_back_to_idle_with_no_bubble() {
    let mut board = Board::new();
    board.apply(Change::TurnBegan { key: key() }, 1_000);
    assert!(board.live());
    let pops = apply_idle_prompt(&mut board, 120_000);
    assert!(pops.is_empty(), "{pops:?}");
    let session = board.get(&key()).unwrap();
    assert_eq!(session.state, BuddyState::Idle);
    assert_eq!(session.since_ms, 120_000);
    assert!(session.ask.is_none());
    assert!(!board.live(), "nothing left to watch, so the sweep stops");
    // Control: a tool event that does follow (the turn was still running) wakes it again.
    board.apply(Change::Active { key: key() }, 121_000);
    assert_eq!(board.get(&key()).unwrap().state, BuddyState::Working);
    assert!(board.live());
    // Control: an ask on the same session does earn a bubble.
    let ask = Ask { kind: AskKind::Run, what: "cargo test".into() };
    assert_eq!(board.apply(Change::Asked { key: key(), ask }, 122_000), Some(Pop { key: key(), state: BuddyState::NeedsYou }));
}

#[test]
fn a_finished_or_waiting_session_is_left_as_it_is() {
    // Control: Ready (the usual reminder 60 s after a Stop) stays Ready, with no bubble.
    let mut board = Board::new();
    board.apply(Change::TurnBegan { key: key() }, 1_000);
    board.apply(Change::Finished { key: key(), last_said: None }, 2_000);
    let pops = apply_idle_prompt(&mut board, 62_000);
    assert!(pops.is_empty(), "{pops:?}");
    let session = board.get(&key()).unwrap();
    assert_eq!((session.state, session.since_ms), (BuddyState::Ready, 2_000));

    // Control: a waiting ask stays waiting, with its ask, and is not asked again.
    let mut board = Board::new();
    let ask = Ask { kind: AskKind::Run, what: "cargo test".into() };
    board.apply(Change::Asked { key: key(), ask: ask.clone() }, 1_000);
    let pops = apply_idle_prompt(&mut board, 62_000);
    assert!(pops.is_empty(), "{pops:?}");
    let session = board.get(&key()).unwrap();
    assert_eq!((session.state, session.since_ms, session.ask.as_ref()), (BuddyState::NeedsYou, 1_000, Some(&ask)));
    assert!(board.live());
}
