//! a-daily-routine-keeps-its-time.test.ts: a flat 24 hours drifted an hour across a clock change (QA-2026-09-29
//! round 2, R7). `nextRunAfter` is `schedule::next` here.
//!
//! Like Electron's, these cases mean something only where this process follows America/New_York: the schedule reads the
//! local clock, and a test cannot move the zone of a test binary whose other tests read it at the same time. Electron
//! returns early elsewhere; so do these. Run them with `TZ=America/New_York` for the check to bite.
use super::*;
use chrono::{DateTime, Local, TimeZone, Utc};

fn in_new_york() -> bool {
    let winter = Utc.with_ymd_and_hms(2026, 1, 15, 12, 0, 0).unwrap();
    let summer = Utc.with_ymd_and_hms(2026, 3, 8, 12, 0, 0).unwrap();
    Local.from_utc_datetime(&winter.naive_utc()).offset().local_minus_utc() == -5 * 3600
        && Local.from_utc_datetime(&summer.naive_utc()).offset().local_minus_utc() == -4 * 3600
}

fn moment(s: &str) -> DateTime<Local> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Local)
}

fn still_runs_at_nine(test_name: &str, last_run_at: &str, now: &str, next: &str) {
    if !in_new_york() {
        #[cfg(unix)]
        {
            const CHILD: &str = "LOCUST_DAILY_DST_NEW_YORK_CHILD";
            assert!(
                std::env::var_os(CHILD).is_none(),
                "TZ=America/New_York did not take effect in child process"
            );
            let module = module_path!().split_once("::").unwrap().1;
            let full = format!("{module}::{test_name}");
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", &full, "--nocapture"])
                .env("TZ", "America/New_York")
                .env(CHILD, "1")
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(out.status.success(), "{stdout}\n{stderr}");
            assert!(stdout.contains("1 passed"), "child did not execute {full}:\n{stdout}\n{stderr}");
            return;
        }
        #[cfg(not(unix))]
        return;
    }
    let daily = json!({"kind": "daily", "at": "09:00"});
    let got = schedule::next(&daily, moment(last_run_at), moment(now)).map(|d| d.with_timezone(&Utc));
    assert_eq!(got, Some(moment(next).with_timezone(&Utc)));
}

// case: still runs at 09:00 the next day (spring forward, New York)
#[test]
fn still_runs_at_0900_the_next_day_spring_forward_new_york() {
    still_runs_at_nine(
        "still_runs_at_0900_the_next_day_spring_forward_new_york",
        "2026-03-07T09:00:00-05:00",
        "2026-03-07T12:00:00-05:00",
        "2026-03-08T09:00:00-04:00",
    );
}

// case: still runs at 09:00 the next day (fall back, New York)
#[test]
fn still_runs_at_0900_the_next_day_fall_back_new_york() {
    still_runs_at_nine(
        "still_runs_at_0900_the_next_day_fall_back_new_york",
        "2026-10-31T09:00:00-04:00",
        "2026-10-31T12:00:00-04:00",
        "2026-11-01T09:00:00-05:00",
    );
}
