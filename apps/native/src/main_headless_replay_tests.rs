//! main.rs's headless replay path: `begin_ledger` opening the `--bench-conversation` hands the parsed `--now` and
//! `--assume-live` to the conversation's Session (`with_headless_replay`). BENCH_REPLAY is set once per process and
//! the data folders come from the environment, so the opening runs in a child copy of this test binary with made-up
//! folders under the test's temp dir: no other test sees either.

use super::*;
use std::path::PathBuf;

fn temp() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "locust-headless-replay-{}-{}",
        std::process::id(),
        locust_core::native::uuid_v4().unwrap()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

const CREATED_AT: &str = "2020-06-15T12:00:00Z";
const REPLAY_NOW: &str = "2020-06-15T12:05:00Z";

// case: the replay's clock and live flag reach the opened conversation
#[test]
fn the_headless_replay_opening_passes_the_parsed_clock_and_live_flag_to_the_session() {
    let dir = temp();
    let (home, native, electron) = (dir.join("home"), dir.join("native"), dir.join("electron"));
    let ledger = electron.join("mission-ledger");
    for d in [&home, &native, &ledger] {
        std::fs::create_dir_all(d).unwrap();
    }
    // An unfinished turn, quiet for an hour, with no engine: only `--assume-live` keeps it running.
    let records = [
        serde_json::json!({"schemaVersion":27,"recordType":"mission.created","metadata":{
            "missionId":"mission_replayed","prompt":"first ask","runtime":"codex","model":"sample","createdAt":CREATED_AT}}),
        serde_json::json!({"schemaVersion":27,"recordType":"mission.event","event":{
            "sequence":1,"occurredAt":CREATED_AT,"type":"run.started","payload":{}}}),
    ];
    let path = ledger.join("mission_replayed.jsonl");
    std::fs::write(&path, records.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
    std::fs::OpenOptions::new().write(true).open(&path).unwrap()
        .set_times(std::fs::FileTimes::new().set_modified(SystemTime::now() - Duration::from_secs(3600)))
        .unwrap();

    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["main_headless_replay_tests::headless_replay_opening_in_a_child", "--exact", "--ignored", "--nocapture", "--test-threads=1"])
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .env("LOCUST_NATIVE_DATA", &native)
        .env("LOCUST_ELECTRON_DATA", &electron)
        .output()
        .unwrap();
    let words = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "{words}");

    let at = chrono::DateTime::parse_from_rfc3339(REPLAY_NOW).unwrap().with_timezone(&chrono::Local).naive_local();
    let expected = locust_core::time_marker::started_label(CREATED_AT, at).unwrap();
    assert!(words.contains("running=true\n"), "--assume-live reaches the session: {words}");
    assert!(words.contains(&format!("started_label={expected}\n")), "--now reaches the session ({expected}): {words}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Only ever run by the test above, in its own process.
#[test]
#[ignore = "run by the_headless_replay_opening_passes_the_parsed_clock_and_live_flag_to_the_session in a child process"]
fn headless_replay_opening_in_a_child() {
    let (_, _, options) = parse_bench(
        &["--bench-headless", "out.json", "--bench-conversation", "mission_replayed", "--now", "1592222700000", "--assume-live"]
            .map(String::from),
        true,
    )
    .unwrap();
    assert_eq!(options.now.unwrap().to_rfc3339(), chrono::DateTime::parse_from_rfc3339(REPLAY_NOW).unwrap().to_rfc3339());
    assert!(BENCH_REPLAY.set(options).is_ok());

    let mut s = State::default();
    let header = Teammate {
        id: "t1".into(),
        name: "Replay".into(),
        role: String::new(),
        runtime: None,
        model: None,
        account: None,
        busy: false,
        runs_in: String::new(),
        folder: None,
    };
    begin_ledger(&mut s, "mission_replayed".into(), "first ask".into(), header, None, &mut Tx::default());
    let mut worker = s.ledger.as_mut().and_then(|pane| pane.worker.take()).expect("the opened pane has its session");
    let snapshot = worker.poll().unwrap();
    println!("running={}", snapshot.running);
    println!("started_label={}", snapshot.started_label.unwrap_or_default());
}
