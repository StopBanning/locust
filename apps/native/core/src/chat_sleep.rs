//! On macOS, `Instant` excludes system sleep and the wall clock includes it.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub(crate) const SAMPLE_EVERY: Duration = Duration::from_secs(1);
pub(crate) const SLACK_GRACE: Duration = Duration::from_millis(750);
pub(crate) const DISCORD_GRACE: Duration = Duration::from_secs(1);
pub(crate) const TELEGRAM_GRACE: Duration = Duration::from_millis(1250);
pub(crate) const PHONE_GRACE: Duration = Duration::from_millis(1500);

#[derive(Clone, Copy)]
pub struct SleepGap {
    before: SystemTime,
    after: SystemTime,
}

impl SleepGap {
    pub(crate) fn contains(&self, sent_ms: u64) -> bool {
        UNIX_EPOCH
            .checked_add(Duration::from_millis(sent_ms))
            .is_some_and(|sent| sent >= self.before && sent <= self.after)
    }
}

pub(crate) struct SleepCheck(Instant, SystemTime);

impl SleepCheck {
    pub(crate) fn new(instant: Instant, wall: SystemTime) -> Self {
        Self(instant, wall)
    }

    pub(crate) fn observe(&mut self, instant: Instant, wall: SystemTime) -> Option<SleepGap> {
        let Self(before, before_wall) = std::mem::replace(self, Self(instant, wall));
        let wall_elapsed = wall.duration_since(before_wall).ok()?;
        let awake_elapsed = instant.checked_duration_since(before)?;
        // Tolerate small clock corrections and time spent between the two reads.
        (wall_elapsed.saturating_sub(awake_elapsed) >= Duration::from_secs(2)).then_some(SleepGap {
            before: before_wall,
            after: wall,
        })
    }

    pub(crate) fn start() -> Self {
        Self::new(Instant::now(), SystemTime::now())
    }

    pub(crate) fn slept(&mut self) -> Option<SleepGap> {
        self.observe(Instant::now(), SystemTime::now())
    }
}

/// A local backoff may be replaced on wake. A service-requested wait keeps its deadline.
pub(crate) struct Retry {
    pub(crate) at: Instant,
    pub(crate) service_wait: bool,
}

impl Retry {
    pub(crate) fn after_sleep(&mut self, at: Instant) {
        if !self.service_wait {
            self.at = at;
        }
    }
}

#[cfg(test)]
pub(crate) fn test_gap() -> SleepGap {
    let instant = Instant::now();
    let wall = UNIX_EPOCH + Duration::from_secs(3600);
    SleepCheck::new(instant, wall)
        .observe(
            instant + Duration::from_secs(1),
            wall + Duration::from_secs(7201),
        )
        .expect("two hours passed while the monotonic clock advanced one second")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backwards_wall_clock_rebases_and_two_forward_gaps_are_each_reported_once() {
        let instant = Instant::now();
        let wall = UNIX_EPOCH + Duration::from_secs(60);
        let mut check = SleepCheck::new(instant, wall);
        let at = |seconds| instant + Duration::from_secs(seconds);
        let wall_at = |seconds| UNIX_EPOCH + Duration::from_secs(seconds);
        assert!(check.observe(at(1), wall_at(30)).is_none());
        assert!(check.observe(at(2), wall_at(31)).is_none());

        let first = check.observe(at(3), wall_at(1832)).unwrap();
        assert!(first.contains(100_000));
        assert!(!first.contains(29_000));
        assert!(check.observe(at(4), wall_at(1833)).is_none());
        let second = check.observe(at(5), wall_at(5434)).unwrap();
        assert!(second.contains(2_000_000));
        assert!(!second.contains(100_000));
        assert!(check.observe(at(6), wall_at(5435)).is_none());
    }

    #[test]
    fn sleep_can_shorten_local_backoff_but_not_a_provider_wait() {
        let now = Instant::now();
        let original = now + Duration::from_secs(60);
        let mut local = Retry {
            at: original,
            service_wait: false,
        };
        let mut provider = Retry {
            at: original,
            service_wait: true,
        };
        local.after_sleep(now + SLACK_GRACE);
        provider.after_sleep(now + DISCORD_GRACE);
        assert_eq!(local.at, now + SLACK_GRACE);
        assert_eq!(provider.at, original);
    }

    #[test]
    fn elapsed_awake_time_does_not_interrupt_a_transport() {
        let instant = Instant::now();
        let wall = UNIX_EPOCH + Duration::from_secs(60);
        let mut check = SleepCheck::new(instant, wall);
        assert!(check.observe(instant + Duration::from_secs(5), wall + Duration::from_secs(5)).is_none(),
            "a scheduling pause with the computer awake is not sleep");
        assert!(check.observe(instant + Duration::from_secs(6), wall + Duration::from_millis(6_999)).is_none());
    }

    #[test]
    fn exactly_two_seconds_of_extra_wall_time_reports_sleep() {
        let instant = Instant::now();
        let wall = UNIX_EPOCH + Duration::from_secs(60);
        let mut check = SleepCheck::new(instant, wall);
        assert!(check.observe(instant + Duration::from_secs(1), wall + Duration::from_secs(3)).is_some(),
            "the two-second tolerance is inclusive");
    }
}
