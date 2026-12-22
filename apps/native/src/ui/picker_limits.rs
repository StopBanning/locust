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
    s.limits_job.cancel(); // This read supersedes the one started at launch.
    s.limited_runtimes = recorded_limits_at(store, chrono::Utc::now().timestamp_millis());
    if s.limited_runtimes.contains_key(ANTIGRAVITY) {
        s.picker_usage_job.request((), |()| locust_core::models::read_live_antigravity_usage());
    }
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
