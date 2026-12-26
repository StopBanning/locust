//! Electron's `main/mission-history.test.ts`, a case to a test, for what the Rust port has: the folder id a mission
//! carries, a streamed reply read back whole, deleting a mission, and the two readings the record keeps per runtime
//! (which runtime is at its limit, and its latest usage window), and the counts `publicRecoveredMission` reports, read
//! where the native window shows them (the inspector's Events line). History damage and unavailable cases go through
//! the in-process list and its sidebar receipt instead of Electron's IPC envelope.

use crate::agent_accounts::usage_key;
use crate::ledger::{read_transcript, Item};
use crate::store::Store;
use crate::trash::{delete_mission, STILL_RUNNING};
use crate::usage_ledger::{limited_runtimes, limited_runtimes_from, reading_of_warning, usage_windows_from};
use crate::workspace_settings::workspace_id_for;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

const NOW: &str = "2026-08-31T15:00:00.000Z";

static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn temp() -> Temp {
    let p = std::env::temp_dir().join(format!(
        "locust-mission-history-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    Temp(p)
}

/// Electron's `recovered()` metadata, as the ledger's header record.
fn created() -> Value {
    json!({"schemaVersion": 27, "recordType": "mission.created", "metadata": {
        "missionId": "mission_1", "runId": "run_1", "prompt": "Inspect the workspace without changing it.",
        "runtime": "codex", "model": "account-default", "requestedRouteId": "codex",
        "resolvedRouteId": "codex-account:default", "cliVersion": "0.151.0-alpha.7.2", "workspaceId": "ws_test",
        "sandbox": "read-only", "executionPolicyVersion": 1, "createdAt": NOW}})
}

/// A mission's records: its header, then each event as a `mission.event`.
fn recovered(events: Vec<Value>) -> Vec<Value> {
    let mut records = vec![created()];
    records.extend(events.into_iter().map(|event| json!({"schemaVersion": 27, "recordType": "mission.event", "event": event})));
    records
}

fn fragment(sequence: u64, text: &str, last: bool, item_id: &str) -> Value {
    json!({"id": format!("event_{sequence}"), "runId": "run_1", "missionId": "mission_1", "sequence": sequence,
        "type": "message.delta", "occurredAt": NOW, "sourceAdapter": "cursor",
        "payload": {"itemId": item_id, "operation": "append", "text": text, "final": last, "evidence": {"redacted": true}}})
}

fn write(dir: &Path, id: &str, records: &[Value]) -> PathBuf {
    fs::create_dir_all(dir).unwrap();
    let path = dir.join(format!("{id}.jsonl"));
    fs::write(&path, records.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
    path
}

/// The replies the thread reads back, in order: (text, final).
fn replies(events: Vec<Value>) -> Vec<(String, bool)> {
    let root = temp();
    let path = write(&root.0, "mission_1", &recovered(events));
    read_transcript(path)
        .items
        .into_iter()
        .filter_map(|item| match item {
            Item::Assistant { text, r#final, .. } => Some((text, r#final)),
            _ => None,
        })
        .collect()
}

// ---- which folder a mission belongs to ----

#[test]
fn gives_the_same_folder_the_same_id_every_time_so_a_mission_can_be_matched_back_to_it() {
    assert_eq!(workspace_id_for(Path::new("C:/w/streaks")), workspace_id_for(Path::new("C:/w/streaks")));
    assert_ne!(workspace_id_for(Path::new("C:/w/streaks")), workspace_id_for(Path::new("C:/w/other")));
}

#[test]
fn does_not_put_the_path_itself_in_the_ledger() {
    let id = workspace_id_for(Path::new("C:/clients/acme-secret"));
    assert!(!id.contains("acme"), "{id}");
    assert_eq!(id.len(), 35, "{id}");
    assert!(id.starts_with("ws_") && id[3..].bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)), "{id}");
    // Electron's `ws_` + the first 32 hex of the path's sha256, so a mission recorded there matches its folder here.
    assert_eq!(workspace_id_for(Path::new("C:/w/streaks")), "ws_440c2e2387e1bfe8842b1e3d83cf9d03");
}

// ---- a long reply survives the history window ----

#[test]
fn keeps_every_character_of_a_reply_streamed_across_many_fragments() {
    let fragments: Vec<Value> = (0..1200).map(|i| fragment(i + 1, &format!("w{i} "), i == 1199, "msg_0")).collect();
    let whole: String = (0..1200).map(|i| format!("w{i} ")).collect();
    let read = replies(fragments);
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].0, whole);
    assert!(read[0].0.starts_with("w0 w1 "));
}

// case: keeps every character of a reply streamed across more fragments than the window holds
#[test]
fn keeps_every_character_of_a_reply_streamed_across_more_fragments_than_the_window_holds() {
    // Electron's window was 500 events and the reply 1200 fragments; here the thread and the inspector read up to
    // EVENT_WINDOW, so the reply is longer than that.
    let n = crate::ledger::EVENT_WINDOW as u64 + 500;
    let fragments: Vec<Value> = (0..n).map(|i| fragment(i + 1, &format!("w{i} "), i == n - 1, "msg_0")).collect();
    let whole: String = (0..n).map(|i| format!("w{i} ")).collect();
    let read = replies(fragments.clone());
    assert_eq!(read.len(), 1);
    assert!(read[0].0.starts_with("w0 w1 "), "the front is still there");
    assert_eq!(read[0].0, whole);
    // And where the window draws its inspector, the one reply is one event, whole.
    let (input, _) = inspected(fragments);
    assert_eq!(input.events.len(), 1);
    assert_eq!(input.events[0]["payload"]["text"], whole);
}

#[test]
fn marks_the_message_final_from_the_last_fragment_not_the_first() {
    let read = replies(vec![fragment(1, "a", false, "msg_0"), fragment(2, "b", false, "msg_0"), fragment(3, "c", true, "msg_0")]);
    assert_eq!(read, vec![("abc".to_owned(), true)]);
    // And a first fragment that says final does not make an unfinished message final.
    let read = replies(vec![fragment(1, "a", true, "msg_0"), fragment(2, "b", false, "msg_0")]);
    assert_eq!(read, vec![("ab".to_owned(), false)]);
}

#[test]
fn honours_a_replace_which_is_how_a_runtime_rewrites_what_it_already_said() {
    let mut rewrite = fragment(2, "final answer", true, "msg_0");
    rewrite["payload"]["operation"] = json!("replace");
    let read = replies(vec![fragment(1, "draft", false, "msg_0"), rewrite]);
    assert_eq!(read, vec![("final answer".to_owned(), true)]);
}

#[test]
fn keeps_two_messages_apart_and_in_the_order_they_were_said() {
    let read = replies(vec![
        fragment(1, "first ", false, "msg_0"),
        fragment(2, "one", true, "msg_0"),
        fragment(3, "second ", false, "msg_1"),
        fragment(4, "two", true, "msg_1"),
    ]);
    let texts: Vec<&str> = read.iter().map(|(t, _)| t.as_str()).collect();
    assert_eq!(texts, ["first one", "second two"]);
}

/// Electron's `event()`: a step that is not a reply.
fn step(sequence: u64) -> Value {
    json!({"id": format!("event_{sequence}"), "runId": "run_1", "missionId": "mission_1", "sequence": sequence,
        "type": "step.started", "occurredAt": NOW, "sourceAdapter": "codex",
        "payload": {"stepKind": "turn", "evidence": {"redacted": true}}})
}

/// What the app hands the inspector for a mission (`Session::inspector_inputs`), and the report it draws from it.
fn inspected(events: Vec<Value>) -> (crate::inspector::TurnInput, crate::inspector::RunReport) {
    let root = temp();
    write(&root.0, "mission_1", &recovered(events));
    let mut session = crate::ledger::Session::new(root.0.clone(), "mission_1".into());
    session.poll().expect("the record is read");
    let input = session.inspector_inputs().into_iter().next().expect("the mission is inspected");
    let report = crate::inspector::build_conversation_reports(std::slice::from_ref(&input), None).remove(0);
    (input, report)
}

// case: reports the true event count, and does not call joining truncation
#[test]
fn the_inspector_counts_every_recorded_event_and_joining_is_not_truncation() {
    let (input, report) = inspected((0..1200).map(|i| fragment(i + 1, "x", false, "msg_0")).collect());
    // What the ledger holds, unchanged: the footnote must not start lying in the other direction.
    assert_eq!(input.event_count, 1200);
    assert_eq!(report.event_count, 1200);
    // One message is one event, so nothing was dropped and nothing is said.
    assert_eq!(input.events.len(), 1);
    assert!(!input.events_truncated);
    assert_eq!(crate::inspector::events_line(&report), "1200 recorded");
}

// case: leaves a mission that never streamed exactly as it was
#[test]
fn a_mission_with_no_streamed_reply_reaches_the_inspector_as_recorded() {
    // Without Electron's evidence marker, which the ledger reader drops on every event as it decodes (not the join).
    let plain = |sequence: u64| {
        let mut event = step(sequence);
        event["payload"] = json!({"stepKind": "turn"});
        event
    };
    let (input, _) = inspected(vec![plain(1), plain(2)]);
    assert_eq!(input.events, vec![plain(1), plain(2)]);
    assert_eq!(input.event_count, 2);
    assert!(!input.events_truncated);
}

// case: passes small missions through untruncated with truthful counts
#[test]
fn a_mission_that_fits_the_window_is_drawn_whole_and_counted_truly() {
    let window = crate::ledger::EVENT_WINDOW as u64;
    let (input, report) = inspected((1..=window).map(step).collect());
    assert_eq!(input.events.len(), 3000);
    assert_eq!(report.event_count, 3000);
    assert!(!report.events_truncated);
    assert_eq!(report.integrity_issue_count, 0);
    assert_eq!(crate::inspector::events_line(&report), "3000 recorded");
}

// case: windows oversized missions to the first and latest events and says so
#[test]
fn a_mission_past_the_window_is_drawn_from_its_first_and_latest_events_and_says_so() {
    let window = crate::ledger::EVENT_WINDOW as u64;
    let (input, report) = inspected((1..=window + 1).map(step).collect());
    assert_eq!(input.events.len(), 3000);
    assert_eq!(input.events[0]["sequence"], 1);
    assert_eq!(input.events[1]["sequence"], 2);
    assert_eq!(input.events.last().unwrap()["sequence"], 3001);
    assert_eq!(report.event_count, 3001);
    assert!(report.events_truncated);
    assert_eq!(crate::inspector::events_line(&report), "3001 recorded \u{b7} window truncated for display");
}

// ---- deleting a mission ----

#[test]
fn refuses_to_delete_a_mission_that_is_still_running_and_names_the_remedy() {
    let root = temp();
    let path = write(&root.0, "mission_1", &recovered(vec![]));
    assert_eq!(
        delete_mission(&root.0, "mission_1", &["mission_1".to_owned()]),
        Err("That mission is still running. Stop it first, then delete it.".to_owned())
    );
    assert_eq!(STILL_RUNNING, "That mission is still running. Stop it first, then delete it.");
    // Refused means untouched: the file is never asked to go.
    assert!(path.is_file());
    assert!(!root.0.join(".trash").exists());
}

#[test]
fn deletes_a_finished_mission_and_says_when_there_was_nothing_to_delete() {
    let root = temp();
    let path = write(&root.0, "mission_1", &recovered(vec![]));
    assert_eq!(delete_mission(&root.0, "mission_1", &[]), Ok(true));
    assert!(!path.exists());
    assert_eq!(delete_mission(&root.0, "mission_9", &[]), Ok(false));
}

#[test]
fn refuses_an_id_that_could_name_any_other_file_before_touching_the_store() {
    let root = temp();
    let ledger = root.0.join("mission-ledger");
    fs::create_dir_all(&ledger).unwrap();
    let outside = write(&root.0, "escape", &recovered(vec![]));
    assert!(delete_mission(&ledger, "../escape", &[]).is_err());
    assert!(outside.is_file());
    assert!(!ledger.join(".trash").exists());
}

// ---- which runtimes the record still holds at their limit ----

fn at(minutes: i64) -> String {
    (chrono::DateTime::parse_from_rfc3339(NOW).unwrap() + chrono::Duration::minutes(minutes))
        .to_utc()
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn limit(runtime: &str, minutes: i64) -> Value {
    json!({"id": format!("limit-{runtime}-{minutes}"), "runId": "run_x", "missionId": "mission_x", "sequence": 1,
        "type": "route.limit_detected", "occurredAt": at(minutes), "sourceAdapter": runtime,
        "payload": {"kind": "quota-exhausted", "message": "You have hit your usage limit.", "evidence": {"redacted": true}}})
}

fn completed(runtime: &str, minutes: i64) -> Value {
    json!({"id": format!("done-{runtime}-{minutes}"), "runId": "run_x", "missionId": "mission_x", "sequence": 2,
        "type": "run.completed", "occurredAt": at(minutes), "sourceAdapter": runtime,
        "payload": {"process": {"exitCode": 0, "signal": null}, "evidence": {"redacted": true}}})
}

fn only(key: &str, said: &str) -> std::collections::HashMap<String, String> {
    [(key.to_owned(), said.to_owned())].into_iter().collect()
}

#[test]
fn reports_a_runtime_whose_last_word_was_its_limit_with_that_word() {
    assert_eq!(limited_runtimes_from(&[recovered(vec![limit("codex", 5)])]), only("codex", "You have hit your usage limit."));
    // The default account's route keys the runtime alone, as Electron's `accountUsageKey` does.
    assert_eq!(usage_key("codex", crate::agent_accounts::account_from_route("codex-account:default")), "codex");
}

#[test]
fn control_a_later_completed_run_on_that_runtime_clears_it() {
    assert!(limited_runtimes_from(&[recovered(vec![limit("codex", 5)]), recovered(vec![completed("codex", 9)])]).is_empty());
}

#[test]
fn decides_by_time_across_missions_not_by_file_order() {
    // The completed run is listed first but happened earlier.
    assert_eq!(
        limited_runtimes_from(&[recovered(vec![completed("codex", 1)]), recovered(vec![limit("codex", 3)])]),
        only("codex", "You have hit your usage limit.")
    );
    // And listed the other way round, the newer limit still wins over the earlier completion read after it.
    assert_eq!(
        limited_runtimes_from(&[recovered(vec![limit("codex", 3)]), recovered(vec![completed("codex", 1)])]),
        only("codex", "You have hit your usage limit.")
    );
}

#[test]
fn keeps_runtimes_apart_claude_finishing_says_nothing_about_codex() {
    assert_eq!(
        limited_runtimes_from(&[recovered(vec![limit("codex", 5), completed("claude", 9)])]),
        only("codex", "You have hit your usage limit.")
    );
}

#[test]
fn ignores_a_temporary_rate_limit_that_is_a_moment_not_the_account() {
    let mut temporary = limit("codex", 5);
    temporary["payload"] = json!({"kind": "temporary-rate-limit", "message": "slow down", "evidence": {"redacted": true}});
    assert!(limited_runtimes_from(&[recovered(vec![temporary])]).is_empty());
}

#[test]
fn rides_on_what_the_window_reads_from_the_record() {
    let root = temp();
    let store = Store::new(root.0.join("native"), root.0.join("electron")).unwrap();
    write(&store.root().join("mission-ledger"), "mission_1", &recovered(vec![limit("codex", 5)]));
    assert_eq!(limited_runtimes(&store), only("codex", "You have hit your usage limit."));
}

// ---- the latest usage window per runtime, from the ledger ----

fn window_event(runtime: &str, at: &str, said: &str) -> Value {
    json!({"id": format!("w-{at}"), "runId": "run_1", "missionId": "mission_1", "sequence": 1, "occurredAt": at,
        "sourceAdapter": runtime, "type": "adapter.diagnostic",
        "payload": {"code": format!("{runtime}.usage_window"), "level": "info", "terminal": false, "message": said, "evidence": {"redacted": true}}})
}

#[test]
fn keeps_the_newest_reading_per_runtime_and_ignores_everything_else() {
    let missions = [
        recovered(vec![
            window_event("claude", "2026-09-05T10:00:00.000Z", "5-hour window 20% used"),
            window_event("claude", "2026-09-05T11:00:00.000Z", "5-hour window 35% used"),
        ]),
        recovered(vec![window_event("codex", "2026-09-05T09:00:00.000Z", "primary 10% used")]),
    ];
    // 0.406: each carries when it was seen, from which run's event.
    let expected: std::collections::HashMap<String, String> = [
        ("claude".to_owned(), "5-hour window 35% used · from a run at 2026-09-05T11:00:00.000Z".to_owned()),
        ("codex".to_owned(), "primary 10% used · from a run at 2026-09-05T09:00:00.000Z".to_owned()),
    ]
    .into_iter()
    .collect();
    assert_eq!(usage_windows_from(&missions), expected);
    assert!(usage_windows_from(&[recovered(vec![])]).is_empty());
}

#[test]
fn reads_a_newer_usage_warning_back_as_the_reading() {
    let warning = json!({"id": "l-2026-09-27T14:11:40.000Z", "runId": "run_1", "missionId": "mission_1", "sequence": 2,
        "occurredAt": "2026-09-27T14:11:40.000Z", "sourceAdapter": "claude", "type": "route.limit_detected",
        "payload": {"kind": "temporary-rate-limit", "message": "You've used 79% of your 7-day window · resets 2026-09-28T07:00:00.000Z", "evidence": {"redacted": true}}});
    let missions = [recovered(vec![
        window_event("claude", "2026-09-27T01:23:19.233Z", "7-day window 66% used · resets 2026-09-28T07:00:00.000Z · 5-hour window 20% used"),
        warning,
    ])];
    assert_eq!(
        usage_windows_from(&missions),
        only("claude", "7-day window 79% used · resets 2026-09-28T07:00:00.000Z · from a run at 2026-09-27T14:11:40.000Z")
    );
    assert_eq!(reading_of_warning("Your 7-day window is running low"), None);
    assert_eq!(reading_of_warning("You've used 31% of your 5-hour window").as_deref(), Some("5-hour window 31% used"));
}

fn host_failure(sequence: u64, code: &str, message: &str, when: &str) -> Value {
    json!({"schemaVersion": 27, "recordType": "mission.host_failure", "ledgerSequence": sequence,
        "occurredAt": when, "failure": { "code": code, "message": message, "occurredAt": when }})
}

fn errors(snapshot: &crate::ledger::Snapshot) -> Vec<&str> {
    snapshot.items.iter().filter_map(|item| match item {
        Item::Note { level, text } if level == "error" => Some(text.as_str()),
        _ => None,
    }).collect()
}

// case: surfaces only the latest host failure and the mission-local issue count
// apps/desktop/src/main/mission-history.test.ts:176–189; restoredLiveRun in App.tsx:670–677.
#[test]
fn history_116_surfaces_only_the_latest_host_failure_and_the_mission_local_issue_count() {
    use std::io::Write;
    let root = temp();
    let store = Store::new(root.0.join("native"), root.0.join("electron")).unwrap();
    let dir = store.ledger_dir().unwrap();
    let _engine = crate::native::hooks::install(store, None);
    let mut header = created();
    header["ledgerSequence"] = json!(1);
    let path = write(&dir, "mission_1", &[
        header,
        host_failure(2, "runtime-start-failed", "first failure", NOW),
    ]);
    let mut session = crate::native::session(dir.clone(), "mission_1".into());
    assert_eq!(errors(&session.poll().expect("opens the first persisted failure")), ["first failure"]);
    let latest = host_failure(3, "runtime-transport-failed", "latest failure", NOW);
    let mut writer = fs::OpenOptions::new().append(true).open(path).unwrap();
    write!(writer, "{latest}\n{{\"schemaVersion\":").unwrap();
    drop(writer);
    let snapshot = session.poll().expect("reopens through the history reader");
    assert_eq!(errors(&snapshot), ["latest failure"]);
    assert!(!snapshot.running);
    assert!(snapshot.failed);
    let end = crate::ledger::RunEnd::Failed { message: "latest failure".into(), at_limit: false };
    assert_eq!(snapshot.run_end, Some(end.clone()));
    let input = session.inspector_inputs().into_iter().next().unwrap();
    assert_eq!(input.phase, "failed");
    assert_eq!(input.integrity_issue_count, 1);
    let report = crate::inspector::build_conversation_reports(&[input], None).remove(0);
    assert_eq!(report.integrity_issue_count, 1);
    let listed = crate::native::list_recent(10, true).unwrap();
    assert_eq!(listed.summaries[0].mission_id, "mission_1");
    assert_eq!(listed.summaries[0].run_end, Some(end.clone()));
    assert!(!listed.summaries[0].running);
    assert!(listed.summaries[0].failed);
    let direct = crate::ledger::try_list_recent(&dir, 10).unwrap();
    assert_eq!(direct[0].run_end, Some(end));
    assert!(direct[0].failed);
}

// apps/desktop/src/main/mission-history.test.ts:176–189; packages/mission-store/src/index.ts:1558–1565.
#[test]
fn fix_116_a_host_failure_with_two_different_timestamps_is_damage_not_the_latest_failure() {
    let root = temp();
    let mut header = created();
    header["ledgerSequence"] = json!(1);
    let accepted = host_failure(2, "runtime-start-failed", "first failure", NOW);
    let mut contradictory = host_failure(
        3, "runtime-transport-failed", "must not replace the first failure", "2026-08-31T15:02:00.000Z",
    );
    // Both values are valid timestamps. Only the envelope/payload mismatch invalidates the line.
    contradictory["occurredAt"] = json!("2026-08-31T15:01:00.000Z");
    let path = write(&root.0, "mission_1", &[header, accepted.clone(), contradictory]);

    let recovered = crate::ledger::read_ledger(&path).unwrap();
    assert!(!recovered.unreadable, "the good prefix is still readable");
    assert_eq!(recovered.issues, [crate::ledger::Issue::InvalidRecord],
        "an outer/inner timestamp mismatch counts as one invalid record");
    assert_eq!(&recovered.records[1..], &[accepted]);
    let mut pane = crate::ledger::Session::new(root.0.clone(), "mission_1".into());
    let snapshot = pane.poll().unwrap();
    assert_eq!(errors(&snapshot), ["first failure"]);
    assert_eq!(pane.inspector_inputs()[0].integrity_issue_count, 1);
}

// apps/desktop/src/main/mission-history.test.ts:176–189; mission-history.ts:297,801;
// packages/mission-store/src/index.ts:1565. A host failure is a new activity timestamp, not a file timestamp.
#[test]
fn fix_116_a_later_host_failure_moves_the_cached_history_row_to_its_recorded_time() {
    use std::io::Write;
    const OTHER: &str = "2026-08-31T15:01:00.000Z";
    const FAILED_AT: &str = "2026-08-31T15:02:00.000Z";
    let root = temp();
    let store = Store::new(root.0.join("native"), root.0.join("electron")).unwrap();
    let dir = store.ledger_dir().unwrap();
    let _engine = crate::native::hooks::install(store, None);

    let mut first = created();
    first["ledgerSequence"] = json!(1);
    let mut second = first.clone();
    second["metadata"]["missionId"] = json!("mission_2");
    second["metadata"]["runId"] = json!("run_2");
    second["metadata"]["createdAt"] = json!(OTHER);
    let path = write(&dir, "mission_1", &[first]);
    write(&dir, "mission_2", &[second]);
    let cached = crate::native::list_recent(10, true).unwrap();
    assert_eq!(cached.summaries[0].mission_id, "mission_2");
    assert_eq!(cached.summaries[1].updated, NOW);

    let failure = host_failure(2, "runtime-transport-failed", "receipt for the later failure", FAILED_AT);
    let mut fd = fs::OpenOptions::new().append(true).open(path).unwrap();
    writeln!(fd, "{failure}").unwrap();
    drop(fd);

    let updated = crate::native::list_recent(10, true).unwrap();
    let first = updated.summaries.iter().find(|row| row.mission_id == "mission_1").unwrap();
    assert_eq!(first.updated, FAILED_AT, "a host failure advances the cached row's activity time");
    assert!(first.failed);
    assert_eq!(updated.summaries[0].mission_id, "mission_1");
    assert_eq!(updated.summaries[1].updated, OTHER);
}

// case: returns mapped missions and the store-wide issue count
// apps/desktop/src/main/mission-history.test.ts:292–309; the native list keeps unreadable and incomplete separate.
#[test]
fn history_116_returns_mapped_missions_and_the_store_wide_issue_count() {
    let root = temp();
    let store = Store::new(root.0.join("native"), root.0.join("electron")).unwrap();
    let dir = store.ledger_dir().unwrap();
    let _engine = crate::native::hooks::install(store, None);
    write(&dir, "mission_1", &recovered(vec![]));
    fs::write(dir.join("mission_unreadable.jsonl"), "not a receipt\n").unwrap();
    let listed = crate::native::list_recent(1, true).expect("one corrupt file does not lose the list");
    let row = &listed.summaries[0];
    assert_eq!(listed.summaries.len(), 1);
    assert_eq!(row.mission_id, "mission_1");
    assert_eq!(row.runtime, "codex");
    assert!(!row.integrity_issues);
    assert_eq!(listed.damage, crate::native::ListDamage { unreadable: 1, incomplete: 0, folder_unreadable: false });
    assert_eq!(listed.damage.words().as_deref(), Some("1 file could not be read"));
}

// case: converts a ledger failure into a generic response without leaking the error
// apps/desktop/src/main/mission-history.test.ts:311–325; the native sidebar reads the equivalent damage receipt.
#[test]
fn history_116_converts_a_ledger_failure_into_a_generic_response_without_leaking_the_error() {
    let root = temp();
    let electron = root.0.join("private-ledger-path-sk-test");
    let store = Store::new(root.0.join("native"), electron.clone()).unwrap();
    let dir = store.ledger_dir().unwrap();
    fs::create_dir_all(&electron).unwrap();
    fs::create_dir_all(&dir).unwrap();
    fs::write(electron.join("mission-ledger"), "cannot enumerate the private ledger").unwrap();
    let _engine = crate::native::hooks::install(store, None);
    let listed = crate::native::list_recent(10, false).expect("folder failure is not an absent list");
    assert!(listed.summaries.is_empty());
    assert_eq!(listed.damage, crate::native::ListDamage { folder_unreadable: true, ..Default::default() });
    let words = listed.damage.words().expect("the sidebar says it could not read the records");
    assert_eq!(words, "the records could not be read");
    assert!(!words.contains("private-ledger-path"));
    assert!(!words.contains("sk-test"));
    assert!(dir.is_dir(), "the other source stayed available");
}

// case: apps/desktop/src/renderer/src/components/Inspector.tsx:91
#[test]
fn the_inspector_report_draws_the_streamed_tool_rail() {
    let mut tool = step(1);
    tool["type"] = json!("tool.started");
    tool["payload"] = json!({"name":"Read","itemId":"read","command":"src/lib.rs"});
    let (input, report) = inspected(vec![tool]);
    let eager = crate::signal_rail::build(&input.events, input.running);
    assert!(eager.iter().any(|row| row.name == "Read lib.rs"));
    assert_eq!(report.signal_rail, eager, "inspector reports carry the ordered rail");
}

// Thread.tsx:1972, 2050-2057 with App.tsx:669-676 and missionView.ts:4186-4197: only the host's word becomes the card.
#[test]
fn only_the_hosts_own_failure_is_carried_to_the_could_not_continue_card() {
    let root = temp();
    let ended = |message: &str| json!({"schemaVersion": 27, "recordType": "mission.event", "ledgerSequence": 2, "occurredAt": NOW,
        "event": {"id": "evt_end", "runId": "run_1", "missionId": "mission_1", "sequence": 1, "occurredAt": NOW, "sourceAdapter": "codex",
            "type": "run.failed", "payload": {"kind": "process-failed", "message": message, "process": {"exitCode": 1, "stderr": ""}}}});
    let read = |name: &str, records: Vec<Value>| {
        let dir = root.0.join(name);
        fs::create_dir_all(&dir).unwrap();
        let mut header = created();
        header["ledgerSequence"] = json!(1);
        write(&dir, "mission_1", &[vec![header], records].concat());
        crate::ledger::Session::new(dir, "mission_1".into()).poll().expect("the record reads")
    };
    let both = read("both", vec![ended("Codex stopped."), host_failure(3, "runtime-transport-failed", "The connection dropped.", NOW)]);
    assert_eq!(errors(&both), ["Codex stopped.", "The connection dropped."]);
    assert_eq!(both.host_card.as_deref(), Some("The connection dropped."));
    let agent = read("agent", vec![ended("Codex stopped.")]);
    assert_eq!((errors(&agent), agent.host_card.as_deref()), (vec!["Codex stopped."], None));
    // Said once: the host repeating the agent's own words adds neither a second line nor a card.
    let same = read("same", vec![ended("The connection dropped."), host_failure(3, "runtime-transport-failed", "The connection dropped.", NOW)]);
    assert_eq!((errors(&same), same.host_card.as_deref()), (vec!["The connection dropped."], None));
}
