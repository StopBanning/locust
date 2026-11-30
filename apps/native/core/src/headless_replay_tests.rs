// The headless replay's clock and live flag (`Session::with_headless_replay`), read by
// `locust-native --bench-headless --now <ms> --assume-live`: a scrubbed cut is drawn at the moment it was cut, not
// at the host's clock, and an unfinished tip there has no engine to keep it live.
use super::*;

// case: the start's label is read against the replay's clock, not the host's
#[test]
fn a_replay_clock_labels_the_start_from_the_replay_moment_not_the_host_clock() {
    let temp = Temp::new();
    let mut first = created("m1", "first ask");
    first["metadata"]["createdAt"] = json!("2020-06-15T12:00:00Z");
    write(&temp.path("m1"), &[first, event(1, "run.started", json!({})), event(2, "run.completed", json!({}))]);
    let at = chrono::DateTime::parse_from_rfc3339("2020-06-15T12:05:00Z").unwrap().with_timezone(&chrono::Utc);

    let replayed = Session::new(temp.0.clone(), "m1".into()).with_headless_replay(Some(at), false).poll().unwrap();
    let expected = crate::time_marker::started_label("2020-06-15T12:00:00Z", at.with_timezone(&chrono::Local).naive_local());
    assert_eq!(replayed.started_label, expected);
    let label = replayed.started_label.unwrap();
    assert!(!label.contains("2020") && !label.contains(','), "same day as the replay moment: the bare time, got {label}");

    // The host clock (years later) gives the dated label, so the two differ.
    let hosted = Session::new(temp.0.clone(), "m1".into()).poll().unwrap();
    assert!(hosted.started_label.unwrap().contains("2020"));
}

// case: an unfinished tip with no engine stays live only when the replay assumes it is
#[test]
fn assume_live_keeps_an_unfinished_tip_live_without_an_engine_and_false_does_not() {
    let temp = Temp::new();
    let path = temp.path("m1");
    write(&path, &[created("m1", "first ask"), event(1, "run.started", json!({})), delta(2, "half a reply", "replace", false)]);
    // Older than the quiet window, so neither freshness nor an engine keeps it running.
    set_modified(&path, ACTIVE_WINDOW + Duration::from_secs(60));

    let live = Session::new(temp.0.clone(), "m1".into()).with_headless_replay(None, true).poll().unwrap();
    assert!(live.running, "assume_live keeps the unfinished tip live");
    assert!(!live.interrupted);

    let stopped = Session::new(temp.0.clone(), "m1".into()).with_headless_replay(None, false).poll().unwrap();
    assert!(!stopped.running, "without assume_live a quiet tip with no engine is not live");
    assert!(stopped.interrupted);
}
