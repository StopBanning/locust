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
    sweep_rows(board,now_ms,&|s|s.pid.is_some_and(|pid|!alive(pid)),modified_ms)
}

/// Receipts gathered off-window are specific to a row's hook observation.
/// Remember the exact birth, and never drop a session for an unknown read.
pub fn sweep_observed(
    board:&mut Board,now_ms:u64,
    observed:&dyn Fn(&super::board::Session)->Option<crate::process_identity::Observation>,
    modified_ms:&dyn Fn(&Path)->Option<u64>
)->bool {
    use crate::process_identity::birth_after_ms;
    let facts:Vec<_>=board.rows().into_iter().filter_map(|s| {
        let pid=s.pid?;
        let receipt=observed(&s)?;
        let gone=receipt.gone(s.process_birth)
            || (s.process_birth.is_none()&&receipt.birth().is_some_and(|birth|birth_after_ms(birth,s.heard_ms)));
        Some((s.key.clone(),pid,s.process_visit,receipt.birth(),gone))
    }).collect();
    for (key,pid,heard,birth,gone) in &facts{
        if !gone && let Some(birth)=birth{board.note_birth(key,*pid,*heard,*birth);}
    }
    sweep_rows(board,now_ms,&|s|facts.iter().any(|(key,pid,heard,_,gone)|*gone&&s.key==*key&&s.pid==Some(*pid)&&s.process_visit==*heard),modified_ms)
}
fn sweep_rows(board:&mut Board,now_ms:u64,gone:&dyn Fn(&super::board::Session)->bool,modified_ms:&dyn Fn(&Path)->Option<u64>)->bool{
    let changes: Vec<Change> = board
        .rows()
        .into_iter()
        .filter_map(|s| {
            let key: Key = s.key.clone();
            if gone(&s) {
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
