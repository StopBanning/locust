//! States that must not stick: a session whose terminal closed, or whose ask was answered where we cannot hear.
use std::path::Path;

use super::board::{Board, BuddyState, Change, Key};

/// How often the caller sweeps, while something is live.
pub const SWEEP_EVERY_MS: u64 = 5_000;
/// A transcript written this much after an ask began means the ask is over (see `sweep`).
pub const TRANSCRIPT_MOVED_MS: u64 = 2_000;

/// Applies the changes nothing else will announce; true when any was applied. `modified_ms` is milliseconds since the
/// Unix epoch. A session with no pid and no transcript is left alone.
///
/// A known pid that is not alive ends the session in any state. A session still waiting whose transcript moved more
/// than `TRANSCRIPT_MOVED_MS` after the ask was refused or cancelled: when the person says No or presses Esc Claude
/// Code fires no hook at all but writes the transcript within 0.3 s, while an allowed tool writes it only when it
/// finishes, together with `PostToolUse` (spike C in notes/BUDDY-NOTES.md). So that is `Interrupted`, not `Answered`.
/// The time is counted from the last event heard from the session too: another tool Claude runs while the ask waits
/// writes the transcript with its own `PostToolUse`, and that write is no answer.
pub fn sweep(board: &mut Board, now_ms: u64, alive: &dyn Fn(i32) -> bool, modified_ms: &dyn Fn(&Path) -> Option<u64>) -> bool {
    let changes: Vec<Change> = board
        .rows()
        .into_iter()
        .filter_map(|s| {
            let key: Key = s.key.clone();
            if s.pid.is_some_and(|pid| !alive(pid)) {
                return Some(Change::Ended { key });
            }
            let moved = s.state == BuddyState::NeedsYou
                && s.transcript.as_deref().and_then(modified_ms).is_some_and(|m| m > s.since_ms.max(s.heard_ms).saturating_add(TRANSCRIPT_MOVED_MS));
            moved.then_some(Change::Interrupted { key })
        })
        .collect();
    let any = !changes.is_empty();
    for change in changes {
        board.apply(change, now_ms);
    }
    any
}

#[cfg(test)]
#[path = "a_state_falls_away_when_nothing_backs_it_tests.rs"]
mod a_state_falls_away_when_nothing_backs_it_tests;
