//! Time markers between turns in a long conversation, and the rail clock format.
//! Port of `clockTime`, `clockOf`, `elapsedInLabel`, `minutesBetween`, and `threadMarkers`
//! from `apps/desktop/src/renderer/src/missionView.ts`.

use chrono::{DateTime, Datelike, Local, Timelike};

/// A quiet gap worth marking. Below this a marker is noise; above it, the
/// reader deserves to know the mission sat still.
pub const QUIET_GAP_MINUTES: i64 = 2;

/// One turn's boundaries in a `ledger::Snapshot`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TurnTiming {
    /// Index in `Snapshot.items` where this turn's items start.
    pub before_item: usize,
    /// RFC3339 timestamp of the turn's first event, if any.
    pub first_at: Option<String>,
    /// RFC3339 timestamp of the turn's last event, if any.
    pub last_at: Option<String>,
}

/// A marker sitting above a turn after a quiet gap.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadMarker {
    /// Index of the item in `Snapshot.items` this marker sits above.
    pub before_item: usize,
    pub at: String,
    pub minutes_in: i64,
    /// Said only when the gap is the point, e.g. `waited 6 min`.
    pub note: Option<String>,
    /// `45 min in`, `3h 20m in`, `2d 4h in` -- never `959 min in`.
    pub elapsed: String,
    /// The date, when this turn is on a different day from the conversation's first.
    pub day: Option<String>,
}

/// A time of day on screen, 12-hour, whatever the computer's own clock setting (Electron `shared/clock.ts`, 0.882).
/// Colin, 22 Nov: "I think we should just stop using military time, honestly." `5:34 PM`, `12:00 AM`, and with
/// seconds `11:59:07 PM`. Stored schedules and file names keep their 24-hour form; only what a person reads changes.
pub fn clock<T: Timelike>(at: &T, with_seconds: bool) -> String {
    let (pm, hour) = at.hour12();
    let seconds = if with_seconds { format!(":{:02}", at.second()) } else { String::new() };
    format!("{hour}:{:02}{seconds} {}", at.minute(), if pm { "PM" } else { "AM" })
}

/// The signal rail's clock, 12-hour with its seconds, or empty string for an invalid timestamp.
pub fn clock_of(iso: &str) -> String {
    DateTime::parse_from_rfc3339(iso).map(|at| clock(&at.with_timezone(&Local), true)).unwrap_or_default()
}

/// Local 12-hour clock for a time marker (`5:34 PM`), or `--:--` for an invalid timestamp.
pub fn clock_time(iso: &str) -> String {
    let Ok(at) = DateTime::parse_from_rfc3339(iso) else {
        return "--:--".to_owned();
    };
    clock(&at.with_timezone(&Local), false)
}

/// The mission's local start time: older days carry a date and older years a year.
/// Compute during ledger polling, never while drawing. The explicit clock also makes midnight testable.
pub fn started_label(iso: &str, now: chrono::NaiveDateTime) -> Option<String> {
    let at = DateTime::parse_from_rfc3339(iso).ok().map(|at| at.with_timezone(&Local).naive_local())
        .or_else(|| chrono::NaiveDateTime::parse_from_str(iso, "%Y-%m-%dT%H:%M:%S").ok())?;
    let time = clock(&at, false);
    if at.date() == now.date() {
        Some(time.to_string())
    } else if at.year() == now.year() {
        Some(format!("{}, {time}", at.format("%b %-d")))
    } else {
        Some(format!("{}, {time}", at.format("%b %-d, %Y")))
    }
}

#[cfg(test)]
mod mission_start_tests {
    use super::*;
    fn label(iso: &str) -> Option<String> {
        started_label(iso, chrono::NaiveDateTime::parse_from_str("2026-09-03T14:00:00", "%Y-%m-%dT%H:%M:%S").unwrap())
    }
    // case: shows the bare time for a mission started today
    #[test]
    fn shows_the_bare_time_for_a_mission_started_today() {
        let label = label("2026-09-03T09:15:00").unwrap();
        assert_eq!(label, "9:15 AM", "12-hour, no leading zero (Electron 0.882)");
        assert!(!label.contains("Sep"));
        assert!(!label.as_bytes().windows(4).any(|part| part.iter().all(u8::is_ascii_digit)));
    }
    #[test]
    fn carries_the_date_once_the_mission_is_not_from_today() {
        let label = label("2026-09-02T23:25:00").unwrap();
        assert_eq!(label, "Sep 2, 11:25 PM");
    }
    #[test]
    fn adds_the_year_only_when_the_mission_is_from_another_one() {
        assert!(label("2025-12-31T23:59:00").unwrap().contains("2025"));
        assert!(!label("2026-09-01T10:00:00").unwrap().contains("2026"));
    }
    #[test]
    fn says_nothing_for_a_timestamp_it_cannot_read() {
        assert_eq!(label("not a date"), None);
    }
}

/// How far into a conversation a turn is, in units a person thinks in.
pub fn elapsed_in_label(minutes: i64) -> String {
    let minutes = minutes.max(0);
    if minutes < 90 {
        return format!("{minutes} min in");
    }
    let hours = minutes / 60;
    if hours < 24 {
        let rest = minutes % 60;
        return if rest == 0 {
            format!("{hours}h in")
        } else {
            format!("{hours}h {rest}m in")
        };
    }
    let days = hours / 24;
    let rest = hours % 24;
    if rest == 0 {
        format!("{days}d in")
    } else {
        format!("{days}d {rest}h in")
    }
}

/// Whole minutes between two RFC3339 instants, floored, never negative.
pub fn minutes_between(from: &str, to: &str) -> i64 {
    let (Ok(start), Ok(end)) = (DateTime::parse_from_rfc3339(from), DateTime::parse_from_rfc3339(to)) else {
        return 0;
    };
    let ms = end.timestamp_millis() - start.timestamp_millis();
    if ms <= 0 {
        0
    } else {
        ms / 60_000
    }
}

fn same_calendar_day(first: &str, second: &str) -> bool {
    let (Ok(left), Ok(right)) = (DateTime::parse_from_rfc3339(first), DateTime::parse_from_rfc3339(second)) else {
        return true;
    };
    let left = left.with_timezone(&Local);
    let right = right.with_timezone(&Local);
    left.year() == right.year() && left.month() == right.month() && left.day() == right.day()
}

fn day_label(iso: &str) -> Option<String> {
    let at = DateTime::parse_from_rfc3339(iso).ok()?;
    Some(at.with_timezone(&Local).format("%b %-d").to_string())
}

/// Where a long conversation earns a time marker.
pub fn thread_markers(turns: &[TurnTiming]) -> Vec<ThreadMarker> {
    thread_markers_for(turns.iter().map(|turn| (turn.before_item, turn)))
}

/// The live thread can place a logical turn before its first record while
/// using the timestamps of the record that continues it within the same turn.
pub(crate) fn thread_markers_for<'a>(
    turns: impl IntoIterator<Item = (usize, &'a TurnTiming)>,
) -> Vec<ThreadMarker> {
    let mut origin = None;
    let mut previous_end = None;
    let mut markers = Vec::new();
    for (before_item, turn) in turns {
        let previous = std::mem::replace(&mut previous_end, turn.last_at.as_deref());
        let Some(next) = turn.first_at.as_deref() else { continue };
        let origin = *origin.get_or_insert(next);
        let Some(previous) = previous else { continue };
        let gap = minutes_between(previous, next);
        if gap < QUIET_GAP_MINUTES {
            continue;
        }
        let minutes_in = minutes_between(origin, next);
        let day = if same_calendar_day(origin, next) {
            None
        } else {
            day_label(next)
        };
        markers.push(ThreadMarker {
            before_item,
            at: next.to_owned(),
            minutes_in,
            note: Some(format!("waited {gap} min")),
            elapsed: elapsed_in_label(minutes_in),
            day,
        });
    }
    markers
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(before_item: usize, at: &str) -> TurnTiming {
        TurnTiming {
            before_item,
            first_at: Some(at.to_owned()),
            last_at: Some(at.to_owned()),
        }
    }

    // Electron's 959-minutes-is-not-a-duration.test.ts, a test per case.
    #[test]
    fn reads_minutes_only_while_minutes_are_readable() {
        assert_eq!(elapsed_in_label(0), "0 min in");
        assert_eq!(elapsed_in_label(45), "45 min in");
        assert_eq!(elapsed_in_label(89), "89 min in");
    }

    #[test]
    fn turns_hours_into_hours() {
        assert_eq!(elapsed_in_label(90), "1h 30m in");
        assert_eq!(elapsed_in_label(120), "2h in");
        assert_eq!(elapsed_in_label(305), "5h 5m in");
    }

    #[test]
    fn turns_colins_own_number_into_something_a_person_reads() {
        // The exact figure from Colin's screenshot (959-minutes-is-not-a-duration.test.ts).
        assert_eq!(elapsed_in_label(959), "15h 59m in");
        assert!(!elapsed_in_label(959).contains("959"));
    }

    #[test]
    fn counts_days_once_it_has_been_days() {
        assert_eq!(elapsed_in_label(1_440), "1d in");
        assert_eq!(elapsed_in_label(3_000), "2d 2h in");
    }

    #[test]
    fn names_the_day_when_a_turn_has_crossed_one_and_not_before() {
        let overnight = thread_markers(&[
            turn(0, "2026-09-21T08:00:00.000Z"),
            turn(2, "2026-09-23T08:00:00.000Z"),
        ]);
        assert_eq!(overnight.len(), 1);
        assert!(overnight[0].day.is_some(), "a turn on another day must say which");
        assert_eq!(overnight[0].elapsed, "2d in");

        let same_day = thread_markers(&[
            turn(0, "2026-09-22T08:00:00.000Z"),
            turn(2, "2026-09-22T09:30:00.000Z"),
        ]);
        assert_eq!(same_day.len(), 1);
        assert_eq!(same_day[0].day, None);
        assert_eq!(same_day[0].elapsed, "1h 30m in");
    }

    // apps/desktop/src/renderer/src/959-minutes-is-not-a-duration.test.ts:84–89
    // case: still says how long the silence was, which was never the broken part
    #[test]
    fn says_how_long_the_silence_was_and_skips_short_gaps() {
        // Electron's value (missionView.ts QUIET_GAP_MINUTES).
        assert_eq!(QUIET_GAP_MINUTES, 2);
        let markers = thread_markers(&[
            turn(0, "2026-09-22T08:00:00.000Z"),
            turn(2, "2026-09-22T08:05:00.000Z"),
        ]);
        assert_eq!(markers[0].note.as_deref(), Some("waited 5 min"));

        let short = thread_markers(&[
            turn(0, "2026-09-22T08:00:00.000Z"),
            turn(2, "2026-09-22T08:01:30.000Z"),
        ]);
        assert!(short.is_empty());
    }

    // case: is 12-hour, with no leading zero, and midnight and noon are 12
    #[test]
    fn clock_says_am_pm_and_uses_twelve_at_midnight_and_noon() {
        let at = |h, m, s| chrono::NaiveTime::from_hms_opt(h, m, s).unwrap();
        assert_eq!(clock(&at(17, 34, 0), false), "5:34 PM");
        assert_eq!(clock(&at(9, 5, 0), false), "9:05 AM");
        assert_eq!(clock(&at(0, 0, 0), false), "12:00 AM");
        assert_eq!(clock(&at(12, 0, 0), false), "12:00 PM");
        assert_eq!(clock(&at(23, 59, 7), true), "11:59:07 PM");
    }

    // case: says the time 12-hour, with its seconds, whatever the computer's own clock setting
    #[test]
    fn rail_clock_always_shows_am_pm_and_seconds() {
        for iso in [
            "2026-09-22T00:00:00.000Z",
            "2026-09-22T12:34:56.000Z",
            "2026-12-31T23:59:59.999Z",
        ] {
            let parsed = DateTime::parse_from_rfc3339(iso).unwrap().with_timezone(&Local);
            assert_eq!(clock_of(iso), parsed.format("%-I:%M:%S %p").to_string());
        }
    }

    // case: says nothing for a time that is not one
    #[test]
    fn rail_clock_says_nothing_for_an_invalid_time() {
        assert_eq!(clock_of("not a time"), "");
        assert_eq!(clock_time("not a time"), "--:--");
    }
}
