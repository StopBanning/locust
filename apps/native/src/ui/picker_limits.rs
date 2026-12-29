//! Keep the open model picker's AT LIMIT badges on the provider's clock.
use super::*;
use locust_core::limits::{reading_has_quota_left, recorded_limits_at, reset_millis};

const ANTIGRAVITY: &str = "antigravity";

pub(super) fn opened(s: &mut State) {
    s.picker_usage_job.cancel();
    // The listed model's public endpoint is the only Own-model metadata the picker displays.
    crate::own_models_card::reload(s);
    let Some(store) = &s.data else { return };
    // A previous account's reading need not describe this account. While
    // waiting, show what the ledger says, without borrowing that reading.
    s.limits_job.cancel(); // This read supersedes the one started at launch, and those of turns that have just ended.
    s.ended_turns_job.cancel();
    s.ended_turns.clear();
    s.limited_runtimes = recorded_limits_at(store, chrono::Utc::now().timestamp_millis());
    if s.limited_runtimes.contains_key(ANTIGRAVITY) {
        s.picker_usage_job.request((), |()| locust_core::models::read_live_antigravity_usage());
    }
}

/// A turn ended: its own record says whether its agent's plan ran out, or works again. Known at start-up alone, a plan
/// spent since was still offered to carry a stopped turn on.
pub(super) fn turn_ended(s: &mut State, mission: &str) {
    let Some(store) = s.data.clone() else { return };
    if mission.is_empty() || s.ended_turns.iter().any(|id| id == mission) { return; }
    s.ended_turns.push(mission.to_owned());
    // The newest read answers for every turn still waiting for its own.
    s.ended_turns_job.request((store, s.ended_turns.clone()), |(store, ids)| locust_core::limits::limits_of_turns(&store, &ids));
}

/// Turns of a fresh list of conversations that were running in the one before it, or began and ended in between.
pub(super) fn note_ended(s: &mut State, next: &[ConversationRow]) {
    let newest = s.recent.iter().map(|row| row.updated.as_str()).max();
    let ended: Vec<String> = next.iter().filter(|row| row.state != "running" && match s.recent.iter().find(|old| old.id == row.id) {
        Some(old) => old.state == "running",
        None => newest.is_some_and(|newest| row.updated.as_str() > newest),
    }).map(|row| row.id.clone()).collect();
    for id in ended { turn_ended(s, &id); }
}

/// What those turns said, once the read has landed. A full read under way goes first: it may have begun before they ended.
pub(super) fn take_ended(s: &mut State, now_ms: i64) -> bool {
    if s.limits_job.is_pending() { return false; }
    let Some(said) = s.ended_turns_job.take() else { return false };
    s.ended_turns.clear();
    let before = s.limited_runtimes.clone();
    for (key, said) in said {
        // Turns do not end in the order their records are read: an older word never takes the place of a newer one.
        if s.limits_said_at.get(&key).is_some_and(|held| *held > said.at) { continue; }
        s.limits_said_at.insert(key.clone(), said.at);
        match said.limit.filter(|said| !locust_core::limits::limit_has_reset(said, now_ms)) {
            Some(said) => { s.limited_runtimes.insert(key, said); }
            None => { s.limited_runtimes.remove(&key); }
        }
    }
    s.limited_runtimes != before
}

fn apply_live_reading(s: &mut State, reading: &str) -> bool {
    reading_has_quota_left(reading) && s.limited_runtimes.remove(ANTIGRAVITY).is_some()
}

pub(super) fn poll(s: &mut State, now_ms: i64, tx: &mut Tx) -> bool {
    if s.model_menu.is_none() && s.compare.model_menu.is_none() {
        return false;
    }
    let mut changed = false;
    if let Some(Some(reading)) = s.picker_usage_job.take() {
        changed |= apply_live_reading(s, &reading);
    }
    let mut next_reset = None::<i64>;
    s.limited_runtimes.retain(|_, why| match reset_millis(why) {
        None => true,
        Some(at) if at <= now_ms => {
            changed = true;
            false
        }
        Some(at) => {
            next_reset = Some(next_reset.map_or(at, |next| next.min(at)));
            true
        }
    });
    let now = std::time::Instant::now();
    if let Some(next) = next_reset {
        // Frame polling must not queue another near-identical timer each
        // time the user types. Re-arm only if the reset changed or the
        // timer passed before the wall clock reached the reset.
        if !s.picker_reset_wake.is_some_and(|(at, armed)| at == next && armed > now) {
            let delay = Duration::from_millis(next.saturating_sub(now_ms) as u64);
            tx.wake_after(delay);
            s.picker_reset_wake = now.checked_add(delay).map(|armed| (next, armed));
        }
    } else {
        s.picker_reset_wake = None;
    }
    changed
}

#[cfg(test)]
#[path = "picker_limits_tests.rs"]
mod tests;
