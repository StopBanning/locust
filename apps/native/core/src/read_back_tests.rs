//! Made-up damage in a conversation record read back from disk (round 48, part 6): a last line cut at every byte, an
//! event of a kind no reader knows, every older version of the record, and times that go backwards. Each record is
//! written by hand, as `torn_ledger_tests` writes its own, so a writer cannot hide a reader's fault, and each is read by
//! every reader the app has for it: the turn read whole (`read_transcript`), the conversation as the window follows it
//! (`Session`), the live tail (`Tail`), both history listings, the header alone and
//! the record saved as a file (Save the record). What holds for all of them:
//! nothing panics; whatever came before the damage is still shown, thinking included; and reading changes nothing in
//! the folder (the file's bytes, length and time, and no file added or taken away).
use crate::history_cache::HistoryCache;
use crate::ledger::{self, Item, Session, Tail};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

const ID: &str = "mission_read_back";
const MADE: &str = "2026-12-29T10:00:00.000Z";

struct Folder(PathBuf);
impl Folder {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "locust-read-back-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn write(&self, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(format!("{ID}.jsonl"));
        fs::write(&path, bytes).unwrap();
        path
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn header(version: u64) -> Value {
    json!({
        "schemaVersion": version, "recordType": "mission.created", "ledgerSequence": 1, "occurredAt": MADE,
        "metadata": {
            "missionId": ID, "runId": "run_read_back", "prompt": "Read the scratch file.", "runtime": "codex",
            "model": "account-default", "requestedRouteId": "codex", "resolvedRouteId": "codex-account:default",
            "cliVersion": "test", "workspaceId": "ws_test", "sandbox": "read-only", "executionPolicyVersion": 1,
            "createdAt": MADE
        }
    })
}

fn at(minute: i64) -> String {
    (chrono::DateTime::parse_from_rfc3339(MADE).unwrap() + chrono::Duration::minutes(minute))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// One turn as an agent records it: it starts, thinks, runs a command, answers in two pieces and ends.
fn turn() -> Vec<(&'static str, Value)> {
    vec![
        ("run.started", json!({})),
        ("step.started", json!({"itemId": "think_1", "stepKind": "reasoning"})),
        ("step.completed", json!({"itemId": "think_1", "stepKind": "reasoning", "message": "THINKING-KEPT about the file"})),
        ("tool.started", json!({"itemId": "tool_1", "name": "Bash", "input": {"command": "cat scratch.txt"}})),
        ("tool.completed", json!({"itemId": "tool_1", "name": "Bash", "output": "TOOL-OUTPUT"})),
        ("message.delta", json!({"itemId": "answer_1", "operation": "append", "text": "WORDS-ONE é ", "final": false})),
        ("message.delta", json!({"itemId": "answer_1", "operation": "append", "text": "WORDS-TWO", "final": true})),
        ("run.completed", json!({})),
    ]
}

fn record(version: u64, sequence: u64, when: &str, kind: &str, payload: &Value) -> Value {
    json!({
        "schemaVersion": version, "recordType": "mission.event", "ledgerSequence": sequence + 1, "occurredAt": when,
        "event": {
            "id": format!("event_{sequence}"), "runId": "run_read_back", "missionId": ID, "sequence": sequence,
            "occurredAt": when, "sourceAdapter": "codex", "type": kind, "payload": payload
        }
    })
}

/// The record's lines, each with its newline; `times` gives each event's minute after the record was made.
fn lines(version: u64, events: &[(&str, Value)], times: impl Fn(usize) -> i64) -> Vec<String> {
    let mut out = vec![format!("{}\n", header(version))];
    for (i, (kind, payload)) in events.iter().enumerate() {
        out.push(format!("{}\n", record(version, i as u64 + 1, &at(times(i)), kind, payload)));
    }
    out
}

/// What the folder holds, to the byte and the nanosecond.
fn folder_state(dir: &Path) -> BTreeMap<String, (Vec<u8>, Option<SystemTime>)> {
    fs::read_dir(dir)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            let meta = entry.metadata().unwrap();
            (entry.file_name().to_string_lossy().into_owned(), (fs::read(entry.path()).unwrap(), meta.modified().ok()))
        })
        .collect()
}

/// What each reader shows of the record.
struct Read {
    whole: ledger::Transcript,
    window: Vec<Item>,
    tail: usize,
    listed: Vec<ledger::Summary>,
    cached: Vec<ledger::Summary>,
    head: Option<ledger::Metadata>,
    /// The record saved as a file (Save the record), Markdown and raw JSON.
    export: String,
}

fn read_with_every_reader(folder: &Folder, path: &Path) -> Read {
    let before = folder_state(&folder.0);
    let whole = ledger::read_transcript(path);
    let mut session = Session::new(folder.0.clone(), ID.into());
    let window = session.poll().map(|s| s.items).unwrap_or_default();
    let window = session.poll().map(|s| s.items).unwrap_or(window);
    let mut tail = Tail::new(path, 0);
    let tail = tail.poll().len() + tail.poll().len();
    let listed = ledger::try_list_recent(&folder.0, 50).unwrap();
    let cache = HistoryCache::new();
    let cached = cache.list_recent_summaries(&folder.0, 50).unwrap();
    let cached = cache.list_recent_summaries(&folder.0, 50).map(|again| { assert_eq!(again, cached); again }).unwrap();
    let head = ledger::read_metadata(path);
    let export = crate::mission_export::recover_mission_from_path(path)
        .map(|mission| {
            let missions = [mission];
            let markdown = crate::mission_export::mission_record_markdown(&crate::mission_export::RecordSource {
                missions: &missions, teammate: Some("Tess"), folder: None, locust_version: "test",
                saved_at: "2026-12-29T12:00:00.000Z", missing_parent: None,
            });
            markdown + &crate::mission_export::raw_record_json(&missions, "test", "2026-12-29T12:00:00.000Z")
        })
        .unwrap_or_default();
    assert!(before == folder_state(&folder.0), "reading the record changed the folder");
    Read { whole, window, tail, listed, cached, head, export }
}

fn words(items: &[Item]) -> String {
    items
        .iter()
        .filter_map(|item| match item {
            Item::Assistant { text, .. } => Some(text.clone()),
            Item::Thought { text, .. } => Some(format!("[{text}]")),
            Item::Tool { name, detail, .. } => Some(format!("<{name}:{}>", detail.output)),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("|")
}

trait Shown {
    fn shown(&self) -> String;
}
impl Shown for Vec<Item> {
    fn shown(&self) -> String {
        words(self)
    }
}
/// The saved record: its Markdown and its raw JSON, where thinking is kept.
impl Shown for String {
    fn shown(&self) -> String {
        self.clone()
    }
}

/// What the turn shows once its first `kept` events are read: every word, thought and command of those events.
fn expect_shown(kept: usize, shown: &impl Shown, who: &str, case: &str) {
    let shown = shown.shown();
    let must = [(3, "THINKING-KEPT"), (5, "TOOL-OUTPUT"), (6, "WORDS-ONE é"), (7, "WORDS-TWO")];
    for (needs, marker) in must {
        if kept >= needs {
            assert!(shown.contains(marker), "{case}: {who} lost {marker:?} that came before the damage: {shown}");
        }
    }
}

#[test]
fn a_last_line_cut_at_any_byte_keeps_the_rest_of_the_conversation_and_changes_nothing() {
    let whole = lines(28, &turn(), |i| i as i64);
    let body: String = whole.concat();
    let last = whole.last().unwrap().len();
    let folder = Folder::new();
    for cut in 1..last {
        let bytes = &body.as_bytes()[..body.len() - cut];
        let path = folder.write(bytes);
        let case = format!("last line cut {cut} bytes short");
        let read = read_with_every_reader(&folder, &path);
        let kept = turn().len() - 1;
        expect_shown(kept, &read.whole.items, "the turn read whole", &case);
        expect_shown(kept, &read.window, "the window", &case);
        expect_shown(kept, &read.export, "the saved record", &case);
        assert_eq!(read.whole.issues, [ledger::Issue::TruncatedTail], "{case}");
        assert_eq!(read.tail, kept + 1, "{case}: the live tail holds the header and every whole record");
        assert_eq!(read.listed.len(), 1, "{case}: listed");
        assert_eq!(read.cached.len(), 1, "{case}: listed from the cache");
        assert!(read.head.is_some(), "{case}: header");
    }
}

#[test]
fn every_line_cut_in_the_middle_keeps_whatever_came_before_it() {
    let whole = lines(28, &turn(), |i| i as i64);
    let folder = Folder::new();
    for line in 1..whole.len() {
        let keep: String = whole[..line].concat();
        for cut in [1, whole[line].len() / 2, whole[line].len() - 1] {
            let mut bytes = keep.clone().into_bytes();
            bytes.extend_from_slice(&whole[line].as_bytes()[..cut]);
            let path = folder.write(&bytes);
            let case = format!("line {line} cut after {cut} bytes");
            let read = read_with_every_reader(&folder, &path);
            expect_shown(line - 1, &read.whole.items, "the turn read whole", &case);
            expect_shown(line - 1, &read.window, "the window", &case);
            expect_shown(line - 1, &read.export, "the saved record", &case);
            assert_eq!(read.listed.len(), 1, "{case}: listed");
            assert_eq!(read.cached.len(), 1, "{case}: listed from the cache");
        }
    }
}

#[test]
fn an_event_of_a_kind_no_reader_knows_leaves_the_rest_shown() {
    let unknown = [
        ("future.thing", json!({"itemId": "x", "text": "UNKNOWN-WORDS"})),
        ("future.thing", json!(null)),
        ("future.thing", json!([1, 2, 3])),
        ("message.delta", json!({"itemId": "answer_1", "operation": "rewrite", "text": "ODD-OPERATION"})),
        ("step.completed", json!({"itemId": "think_1", "stepKind": "something-new", "message": 7})),
        ("tool.completed", json!({"itemId": "tool_9", "name": {"deep": true}})),
    ];
    let folder = Folder::new();
    for (place, (kind, payload)) in [1usize, 3, 5, 7].into_iter().flat_map(|p| unknown.iter().map(move |u| (p, u))) {
        let mut events = turn();
        events.insert(place, (kind, payload.clone()));
        let path = folder.write(lines(28, &events, |i| i as i64).concat().as_bytes());
        let case = format!("{kind} {payload} at {place}");
        let read = read_with_every_reader(&folder, &path);
        for (who, shown) in [("the turn read whole", words(&read.whole.items)), ("the window", words(&read.window)),
            ("the saved record", read.export.clone())] {
            for marker in ["THINKING-KEPT", "TOOL-OUTPUT", "WORDS-ONE é", "WORDS-TWO"] {
                assert!(shown.contains(marker), "{case}: {who} lost {marker:?}: {shown}");
            }
        }
        assert!(read.whole.issues.is_empty(), "{case}: {:?}", read.whole.issues);
        assert_eq!(read.listed.first().map(|s| s.run_end.clone()), Some(Some(ledger::RunEnd::Completed)), "{case}");
        assert_eq!(read.cached.first().map(|s| s.run_end.clone()), Some(Some(ledger::RunEnd::Completed)), "{case}");
        assert_eq!(read.tail, events.len() + 1, "{case}");
    }
}

#[test]
fn a_record_of_every_older_version_is_read_by_every_reader() {
    let folder = Folder::new();
    for version in 1..=28 {
        let path = folder.write(lines(version, &turn(), |i| i as i64).concat().as_bytes());
        let case = format!("version {version}");
        let read = read_with_every_reader(&folder, &path);
        assert!(read.whole.issues.is_empty(), "{case}: {:?}", read.whole.issues);
        expect_shown(turn().len(), &read.whole.items, "the turn read whole", &case);
        expect_shown(turn().len(), &read.window, "the window", &case);
        expect_shown(turn().len(), &read.export, "the saved record", &case);
        assert_eq!(read.listed.len(), 1, "{case}: listed");
        assert_eq!(read.cached.len(), 1, "{case}: listed from the cache");
        assert_eq!(read.listed[0].run_end, Some(ledger::RunEnd::Completed), "{case}");
        assert_eq!(read.listed, read.cached, "{case}: both listings say the same");
        assert!(read.head.is_some(), "{case}: header");
    }
    // A version newer than this reader: nothing is made of it, nothing breaks and nothing is changed.
    let path = folder.write(lines(29, &turn(), |i| i as i64).concat().as_bytes());
    let read = read_with_every_reader(&folder, &path);
    assert!(read.whole.items.is_empty() && read.listed.is_empty() && read.cached.is_empty());
}

#[test]
fn times_that_go_backwards_are_read_without_a_crash_or_a_time_that_never_happened() {
    let orders: [(&str, fn(usize) -> i64); 4] = [
        ("every event earlier than the one before", |i| 60 - 7 * i as i64),
        ("every event before the record was made", |i| -1440 - i as i64),
        ("one event a day back in the middle", |i| if i == 3 { -1440 } else { i as i64 }),
        ("the thinking ends before it starts", |i| if i == 2 { -30 } else { i as i64 }),
    ];
    let folder = Folder::new();
    for (case, times) in orders {
        let path = folder.write(lines(28, &turn(), times).concat().as_bytes());
        let read = read_with_every_reader(&folder, &path);
        expect_shown(turn().len(), &read.whole.items, "the turn read whole", case);
        expect_shown(turn().len(), &read.window, "the window", case);
        expect_shown(turn().len(), &read.export, "the saved record", case);
        for items in [&read.whole.items, &read.window] {
            for item in items {
                if let Item::Thought { duration_ms: Some(ms), .. } = item {
                    assert!(*ms <= 2 * 24 * 3600 * 1000, "{case}: a thought said to take {ms} ms");
                }
                if let Item::Tool { detail, .. } = item {
                    assert!(!format!("{detail:?}").contains("18446744073"), "{case}: {detail:?}");
                }
            }
        }
        for summary in read.listed.iter().chain(&read.cached) {
            assert!(summary.updated.as_str() >= MADE, "{case}: last active {} before it was made", summary.updated);
        }
        assert_eq!(read.listed, read.cached, "{case}: both listings say the same");
    }
}


/// Five conversations whose records give their times in another form than the writer's own (an offset other than `Z`,
/// no milliseconds), and the order and last-active instants Electron gives them (`Date.parse`).
fn conversations_with_times_spelled_otherwise(folder: &Folder) -> [(&'static str, &'static str); 5] {
    let conversation = |id: &str, created: &str, last: &str| {
        let mut head = header(28);
        head["occurredAt"] = json!(created);
        head["metadata"]["missionId"] = json!(id);
        head["metadata"]["createdAt"] = json!(created);
        let mut text = format!("{head}\n");
        for (sequence, (kind, payload)) in
            [("run.started", json!({})), ("message.delta", json!({"itemId": "a", "operation": "append", "text": "hi", "final": true})), ("run.completed", json!({}))]
                .iter()
                .enumerate()
        {
            let mut line = record(28, sequence as u64 + 1, last, kind, payload);
            line["event"]["missionId"] = json!(id);
            text += &format!("{line}\n");
        }
        fs::write(folder.0.join(format!("{id}.jsonl")), text).unwrap();
    };
    conversation("mission_a", "2026-12-29T07:00:00.000Z", "2026-12-29T10:00:00.000+02:00");
    conversation("mission_b", "2026-12-29T07:30:00.000Z", "2026-12-29T09:00:00.000Z");
    conversation("mission_c", "2026-12-29T06:00:00.000Z", "2026-12-29T08:30:00Z");
    conversation("mission_d", "2026-12-29T06:00:00.000Z", "2026-12-29T08:30:00.500Z");
    conversation("mission_f", "2026-12-29T09:30:00.000Z", "2026-12-29T10:15:00.000+02:00");
    [
        ("mission_f", "2026-12-29T09:30:00.000Z"),
        ("mission_b", "2026-12-29T09:00:00.000Z"),
        ("mission_d", "2026-12-29T08:30:00.500Z"),
        ("mission_c", "2026-12-29T08:30:00Z"),
        ("mission_a", "2026-12-29T08:00:00.000Z"),
    ]
}

fn expect_ordered_by_instant(listed: &[ledger::Summary], expected: [(&str, &str); 5]) {
    let listed: Vec<(&str, &str)> = listed.iter().map(|s| (s.mission_id.as_str(), s.updated.as_str())).collect();
    let instant = |at: &str| chrono::DateTime::parse_from_rfc3339(at).unwrap().timestamp_millis();
    let order: Vec<&str> = listed.iter().map(|(id, _)| *id).collect();
    assert_eq!(order, expected.map(|(id, _)| id), "{listed:?}");
    for ((id, updated), (want_id, want)) in listed.iter().zip(expected) {
        assert_eq!((*id, instant(updated)), (want_id, instant(want)), "{id} last active at {updated}");
    }
}

/// A conversation whose records give their times in another form than the writer's own (an offset other than `Z`, no
/// milliseconds) is placed in the history by when it happened, as Electron orders it (`Date.parse`), not by how its
/// time is spelled; and it is never said to have been active before it was made.
#[test]
fn the_history_orders_conversations_by_when_they_happened_however_their_times_are_written() {
    let folder = Folder::new();
    let expected = conversations_with_times_spelled_otherwise(&folder);
    let before = folder_state(&folder.0);
    let listed = HistoryCache::new().list_recent_summaries(&folder.0, 50).unwrap();
    assert!(before == folder_state(&folder.0), "reading the history changed the folder");
    expect_ordered_by_instant(&listed, expected);
}

/// The same for the ledger's own listing, which the history cache is held to in tests.
#[test]
fn the_ledgers_own_listing_orders_conversations_by_when_they_happened_however_their_times_are_written() {
    let folder = Folder::new();
    let expected = conversations_with_times_spelled_otherwise(&folder);
    expect_ordered_by_instant(&ledger::try_list_recent(&folder.0, 50).unwrap(), expected);
}

/// The time a start failed at is held to the same rule: spelled with an offset it reads as the later word, though it
/// happened before the last thing the run said.
#[test]
fn a_failed_start_written_with_an_offset_does_not_move_its_conversation_up() {
    for (failed, updated) in [("2026-12-29T10:15:00.000+02:00", "2026-12-29T09:00:00.000Z"), ("2026-12-29T08:30:00.000-02:00", "2026-12-29T10:30:00.000Z")] {
        let folder = Folder::new();
        let mut head = header(28);
        head["occurredAt"] = json!("2026-12-29T07:00:00.000Z");
        head["metadata"]["createdAt"] = json!("2026-12-29T07:00:00.000Z");
        let said = record(28, 1, "2026-12-29T09:00:00.000Z", "run.started", &json!({}));
        let failure = json!({"schemaVersion": 28, "recordType": "mission.host_failure", "ledgerSequence": 3, "occurredAt": failed,
            "failure": {"code": "runtime-start-failed", "message": "It did not start.", "occurredAt": failed}});
        fs::write(folder.0.join(format!("{ID}.jsonl")), format!("{head}\n{said}\n{failure}\n")).unwrap();
        for listed in [ledger::try_list_recent(&folder.0, 50).unwrap(), HistoryCache::new().list_recent_summaries(&folder.0, 50).unwrap()] {
            let listed: Vec<&str> = listed.iter().map(|s| s.updated.as_str()).collect();
            assert_eq!(listed, [updated], "failed at {failed}");
        }
    }
}
