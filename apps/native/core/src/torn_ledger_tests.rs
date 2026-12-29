//! Electron's `main/torn-ledger.test.ts`, the reader half ("physical torn ledger: reader contract"): a ledger read
//! whole keeps exactly the records before its first bad one and names what was wrong (mission-store's
//! `readLedgerFile`). The records are written by hand here, as Electron's are, so a writer bug cannot cancel a
//! reader bug. The fixture is shared with the listing's tests (`torn_listing_tests`, `native/torn_words_tests`).
//!
//! The live `Tail` a running turn is followed with is not this reader: there a half-written last line is the record
//! still arriving. The last test here holds that apart.
use super::*;
use serde_json::json;
use std::sync::atomic::{AtomicU64, Ordering};

pub(crate) const NOW: &str = "2026-09-08T12:00:00.000Z";
pub(crate) const ID: &str = "mission_torn";

pub(crate) fn header() -> Value {
    json!({
        "schemaVersion": 27, "recordType": "mission.created", "ledgerSequence": 1, "occurredAt": NOW,
        "metadata": {
            "missionId": ID, "runId": "run_torn", "prompt": "Read the scratch file.", "runtime": "codex",
            "model": "account-default", "requestedRouteId": "codex", "resolvedRouteId": "codex-account:default",
            "cliVersion": "test", "workspaceId": "ws_test", "sandbox": "read-only", "executionPolicyVersion": 1,
            "createdAt": NOW
        }
    })
}

pub(crate) fn event(sequence: u64) -> Value {
    json!({
        "id": format!("event_{sequence}"), "runId": "run_torn", "missionId": ID, "sequence": sequence, "occurredAt": NOW,
        "sourceAdapter": "codex", "type": "message.delta",
        "payload": { "itemId": format!("answer_{sequence}"), "operation": "append", "text": format!("record {sequence}"),
            "final": false, "evidence": { "redacted": true } }
    })
}

pub(crate) fn record(sequence: u64) -> Value {
    json!({ "schemaVersion": 27, "recordType": "mission.event", "ledgerSequence": sequence + 1, "occurredAt": NOW,
        "event": event(sequence) })
}

pub(crate) fn line(value: &Value) -> String {
    format!("{value}\n")
}

pub(crate) fn clean() -> String {
    line(&header()) + &line(&record(1)) + &line(&record(2)) + &line(&record(3))
}

pub(crate) fn prefix() -> String {
    line(&header()) + &line(&record(1))
}

/// One of Electron's damaged shapes: the file's text, the issues it must raise, and how many events survive
/// (`None`: no conversation at all).
pub(crate) struct Shape {
    pub text: String,
    pub codes: Vec<Issue>,
    pub surviving: Option<usize>,
    pub oversized: bool,
}

pub(crate) fn shape(name: &str) -> Shape {
    use Issue::*;
    let with = |mut value: Value, key: &str, to: Value| {
        value[key] = to;
        value
    };
    let rest = line(&record(1)) + &line(&record(2)) + &line(&record(3));
    let (text, codes, surviving, oversized) = match name {
        "truncated final JSON" => (prefix() + r#"{"recordType":"mission.event","event":"#, vec![TruncatedTail], Some(1), false),
        "well-formed JSON with invalid record type" => (
            prefix() + &line(&with(record(2), "recordType", json!("not.a.record"))) + &line(&record(3)),
            vec![InvalidRecord],
            Some(1),
            false,
        ),
        "noncontiguous ledgerSequence" => (
            prefix() + &line(&with(record(2), "ledgerSequence", json!(4))) + &line(&record(3)),
            vec![InvalidRecord],
            Some(1),
            false,
        ),
        "malformed body followed by otherwise valid tail" => {
            (prefix() + "{broken\n" + &line(&record(2)) + &line(&record(3)), vec![InvalidRecord], Some(1), false)
        }
        "malformed header" => ("{broken\n".to_owned() + &rest, vec![InvalidRecord], None, false),
        "over MAX_LEDGER_BYTES" => (clean(), vec![FileTooLarge], None, true),
        "well-formed invalid header" => (line(&with(header(), "ledgerSequence", json!(2))) + &rest, vec![InvalidRecord], None, false),
        "truncated header" => (r#"{"schemaVersion":"#.to_owned(), vec![TruncatedTail, InvalidRecord], None, false),
        other => panic!("no shape {other}"),
    };
    Shape { text, codes, surviving, oversized }
}

pub(crate) const RECOVERING: [&str; 4] = [
    "truncated final JSON",
    "well-formed JSON with invalid record type",
    "noncontiguous ledgerSequence",
    "malformed body followed by otherwise valid tail",
];
pub(crate) const UNREADABLE: [&str; 4] = ["malformed header", "over MAX_LEDGER_BYTES", "well-formed invalid header", "truncated header"];

static SEQ: AtomicU64 = AtomicU64::new(0);

/// A folder of its own under the system temp folder, removed when dropped.
pub(crate) struct Folder(pub PathBuf);
impl Folder {
    pub fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "locust-torn-proof-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    /// Writes `<id>.jsonl` and checks it holds what was meant; an oversized one is grown to 64 MiB and a byte, as
    /// Electron's is (a number of its own, so a limit moved in the reader is caught).
    pub fn write(&self, id: &str, text: &str, oversized: bool) -> PathBuf {
        let path = self.0.join(format!("{id}.jsonl"));
        fs::write(&path, text).unwrap();
        if oversized {
            OpenOptions::new().write(true).open(&path).unwrap().set_len(64 * 1024 * 1024 + 1).unwrap();
            assert_eq!(fs::metadata(&path).unwrap().len(), 64 * 1024 * 1024 + 1);
        } else {
            assert_eq!(fs::read_to_string(&path).unwrap(), text);
        }
        path
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn events_of(records: &[Value]) -> Vec<Value> {
    records.iter().filter(|r| r["recordType"] == "mission.event").map(|r| r["event"].clone()).collect()
}

fn reads_as_electron_says(name: &str) {
    let shape = shape(name);
    let folder = Folder::new();
    let path = folder.write(ID, &shape.text, shape.oversized);
    let read = read_ledger(&path).unwrap();
    assert_eq!(read.issues, shape.codes, "{name}");
    let transcript = read_transcript(&path);
    assert_eq!(transcript.issues, shape.codes, "{name}: the turn read whole says the same");
    match shape.surviving {
        None => {
            assert!(read.unreadable, "{name}");
            assert!(read.records.is_empty(), "{name}");
            assert!(transcript.metadata.is_none(), "{name}: no conversation is made of it");
        }
        Some(surviving) => {
            assert!(!read.unreadable, "{name}");
            let wanted: Vec<Value> = (1..=surviving as u64).map(event).collect();
            assert_eq!(events_of(&read.records), wanted, "{name}: exactly the prefix");
            assert_eq!(read.records.len(), surviving + 1, "{name}: nothing after the first bad record");
            assert_eq!(read.records.last().unwrap()["ledgerSequence"], json!(surviving as u64 + 1), "{name}");
            assert_eq!(transcript.metadata.as_ref().map(|m| m.mission_id.as_str()), Some(ID), "{name}");
            assert!(transcript.peer_links.is_empty(), "{name}");
        }
    }
}

// case: clean control: all records survive with zero snapshot AND mission issues
#[test]
fn a_clean_ledger_keeps_every_record_and_says_nothing_is_wrong() {
    let folder = Folder::new();
    let path = folder.write(ID, &clean(), false);
    let read = read_ledger(&path).unwrap();
    assert_eq!(read.issues, []);
    assert!(!read.unreadable);
    assert_eq!(read.records[0], header());
    assert_eq!(metadata(&read.records[0]).map(|m| m.mission_id), Some(ID.to_owned()));
    assert_eq!(events_of(&read.records), (1..=3).map(event).collect::<Vec<_>>());
    assert_eq!(read.records.last().unwrap()["ledgerSequence"], json!(4));
    let transcript = read_transcript(&path);
    assert_eq!(transcript.issues, []);
    assert_eq!(transcript.error, None);
}

// case: $name: exact prefix and exact issue codes, including rejected tail
#[test]
fn truncated_final_json_keeps_the_prefix_and_says_truncated_tail() {
    reads_as_electron_says("truncated final JSON");
}

// case: $name: exact prefix and exact issue codes, including rejected tail
#[test]
fn an_invalid_record_type_ends_what_is_kept_though_a_good_record_follows() {
    reads_as_electron_says("well-formed JSON with invalid record type");
}

// case: $name: exact prefix and exact issue codes, including rejected tail
#[test]
fn a_noncontiguous_ledger_sequence_ends_what_is_kept() {
    reads_as_electron_says("noncontiguous ledgerSequence");
}

// case: $name: exact prefix and exact issue codes, including rejected tail
#[test]
fn a_malformed_body_line_ends_what_is_kept_though_a_valid_tail_follows() {
    reads_as_electron_says("malformed body followed by otherwise valid tail");
}

// case: $name: exact prefix and exact issue codes, including rejected tail
#[test]
fn a_malformed_header_keeps_no_conversation() {
    reads_as_electron_says("malformed header");
}

// case: $name: exact prefix and exact issue codes, including rejected tail
#[test]
fn a_ledger_over_max_ledger_bytes_is_not_read_and_says_file_too_large() {
    reads_as_electron_says("over MAX_LEDGER_BYTES");
}

// case: $name: exact prefix and exact issue codes, including rejected tail
#[test]
fn a_well_formed_header_out_of_sequence_keeps_no_conversation() {
    reads_as_electron_says("well-formed invalid header");
}

// case: $name: exact prefix and exact issue codes, including rejected tail
#[test]
fn a_truncated_header_says_both_truncated_tail_and_invalid_record() {
    reads_as_electron_says("truncated header");
}

/// mission-store's `MAX_RECORD_BYTES`: a record longer than it is not kept, and nothing after it is.
#[test]
fn a_record_past_max_record_bytes_ends_what_is_kept() {
    let mut big = record(2);
    big["event"]["payload"]["text"] = json!("x".repeat(512 * 1024));
    let folder = Folder::new();
    let path = folder.write(ID, &(prefix() + &line(&big) + &line(&record(3))), false);
    let read = read_ledger(&path).unwrap();
    assert_eq!(read.issues, [Issue::InvalidRecord]);
    assert_eq!(events_of(&read.records), [event(1)]);
    // One just under the limit is kept.
    let mut fits = record(2);
    let room = 512 * 1024 - line(&record(2)).len() - 16;
    fits["event"]["payload"]["text"] = json!(format!("record 2{}", " ".repeat(room)));
    let path = folder.write("mission_fits", &(prefix() + &line(&fits) + &line(&record(3))), false);
    let read = read_ledger(&path).unwrap();
    assert_eq!(read.issues, []);
    assert_eq!(read.records.len(), 4);
}

/// A running turn's file is followed by the live `Tail`, which waits for a half-written last line to be finished
/// and calls nothing torn; only a ledger read whole names the cut.
#[test]
fn the_live_tail_waits_for_a_half_written_last_line_and_calls_nothing_torn() {
    let folder = Folder::new();
    let whole = line(&record(2));
    let (half, other_half) = whole.split_at(whole.len() / 2);
    let path = folder.write(ID, &(prefix() + half), false);
    let mut tail = Tail::new(&path, 0);
    assert_eq!(tail.poll().len(), 2, "the header and the first record");
    assert_eq!(tail.error, None);
    std::io::Write::write_all(&mut OpenOptions::new().append(true).open(&path).unwrap(), other_half.as_bytes()).unwrap();
    let arrived = tail.poll();
    assert_eq!(tail.error, None);
    assert_eq!(arrived.len(), 1, "the record arrives whole once it is finished");
    assert_eq!(arrived[0]["event"]["sequence"], json!(2));
    // Read whole while it was half-written, the same file said what was cut.
    assert_eq!(recover((prefix() + half).as_bytes()).issues, [Issue::TruncatedTail]);
}

/// A record must share its header's schema version (mission-store's reader); one that does not ends what is kept.
#[test]
fn a_record_of_another_schema_version_ends_what_is_kept() {
    let mut other = record(2);
    other["schemaVersion"] = json!(26);
    let read = recover((prefix() + &line(&other) + &line(&record(3))).as_bytes());
    assert_eq!(read.issues, [Issue::InvalidRecord]);
    assert_eq!(events_of(&read.records), [event(1)]);
}

/// mission-store's `MissionLedgerIssueCode`s, spelled as Electron spells them.
#[test]
fn the_issue_codes_are_electrons() {
    let codes = [Issue::TruncatedTail, Issue::InvalidRecord, Issue::FileTooLarge].map(Issue::code);
    assert_eq!(codes, ["truncated-tail", "invalid-record", "file-too-large"]);
}

/// A turn a quit cut short is offered again only from a record that reads to its end: the window's own reader steps
/// over a bad line, and used to call the record readable and offer a resume that was then refused.
#[test]
fn a_record_with_a_bad_line_is_called_damaged_and_offers_no_resume() {
    let numbered = |mut value: Value, sequence: u64| {
        value["schemaVersion"] = json!(27);
        value["ledgerSequence"] = json!(sequence);
        value["occurredAt"] = json!(NOW);
        value
    };
    let point = numbered(json!({ "recordType": "mission.checkpoint", "checkpoint": { "epoch": 1, "reason": "shutdown",
        "resumeSafety": "safe", "safetyReason": "Every action settled.", "createdAt": NOW, "unsettledActions": [] } }), 3);
    let mut ending = event(2);
    ending["type"] = json!("run.cancelled");
    ending["payload"] = json!({});
    let ending = numbered(json!({ "recordType": "mission.event", "event": ending }), 4);
    let whole = prefix() + &line(&point) + &line(&ending);
    let folder = Folder::new();
    folder.write("mission_whole", &whole.replace(ID, "mission_whole"), false);
    let snapshot = Session::new(folder.0.clone(), "mission_whole".into()).poll().unwrap();
    assert!(!snapshot.damaged);
    assert!(matches!(snapshot.recovery, Some(crate::recovery::Offer::Resume { epoch: 1, .. })), "{:?}", snapshot.recovery);
    let path = folder.write(ID, &(whole + "{broken\n"), false);
    let snapshot = Session::new(folder.0.clone(), ID.into()).poll().unwrap();
    assert!(snapshot.damaged, "a line of it could not be read");
    assert!(matches!(snapshot.recovery, Some(crate::recovery::Offer::Refused(_))), "{:?}", snapshot.recovery);
    let read = read_transcript(&path);
    assert!(matches!(read.recovery, Some(crate::recovery::Offer::Refused(_))), "{:?}", read.recovery);
}

// Job259 D: an ordinary saved conversation can be cut off anywhere in its
// UTF-8 text, including in the middle of a multibyte letter and just before
// the line's final newline. Each cut must give precisely the complete prefix.
// Use the actual file reader and handoff's settled-history reader, not a
// synthetic parser oracle or a guessed maximum valid byte offset.
#[test]
fn job259_every_byte_cut_preserves_the_saved_prefix_without_handoff_or_write() {
    let mut reply = record(2);
    reply["event"]["payload"]["text"] = json!("A note about café, 東京 and ☕.");
    let mut ending = record(3);
    ending["event"]["type"] = json!("run.completed");
    ending["event"]["payload"] = json!({});
    let records = [header(), record(1), reply, ending];
    let lines: Vec<String> = records.iter().map(line).collect();
    let bytes = lines.concat().into_bytes();
    let mut ends = Vec::new();
    let mut end = 0;
    for text in lines {
        end += text.len();
        ends.push(end);
    }
    assert!(bytes.iter().any(|b| *b >= 128), "fixture has real multibyte text");
    let folder = Folder::new();
    let path = folder.0.join(format!("{ID}.jsonl"));
    for cut in 0..=bytes.len() {
        let before = &bytes[..cut];
        fs::write(&path, before).unwrap();
        let kept = ends.iter().filter(|&&end| end <= cut).count();
        let mut issues = Vec::new();
        if cut != 0 && !ends.contains(&cut) {
            issues.push(Issue::TruncatedTail);
        }
        if kept == 0 {
            issues.push(Issue::InvalidRecord);
        }
        let recovered = read_ledger(&path).unwrap();
        assert_eq!(recovered.records, records[..kept], "cut {cut}: exactly the newline-terminated records");
        assert_eq!(recovered.unreadable, kept == 0, "cut {cut}");
        assert_eq!(recovered.issues, issues, "cut {cut}");
        let transcript = read_transcript(&path);
        assert_eq!(transcript.issues, issues, "cut {cut}: the reopened transcript reports the same damage");
        assert_eq!(transcript.metadata.as_ref().map(|m| m.mission_id.as_str()), (kept > 0).then_some(ID), "cut {cut}");
        assert_eq!(read_settled_handoff(&path, ID).is_ok(), cut == bytes.len(), "cut {cut}: no handoff without a whole terminal receipt");
        assert_eq!(fs::read(&path).unwrap(), before, "cut {cut}: reopening does not change a saved byte");
    }
    assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 1, "the reader creates no side files at any cut");
}

// A cut final JSON line is one kind of damage; a line ended by an older
// writer after an interrupted write is another. Neither is a readable final
// record for a later writer. Use valid housekeeping inputs and a real local
// ledger for each test. A successful clean run first ensures the operation
// is not simply refused for an unrelated fixture reason.
fn append_honestly_after_damage(
    append: fn(&Path) -> io::Result<()>,
    closed_line: bool,
    warm_tail: bool,
) {
    let folder = Folder::new();
    let path = folder.write(ID, &prefix(), false);
    if warm_tail {
        crate::ledger_write::append_note(&path, "host.carry_on", "The fixture is readable.").unwrap();
    } else {
        let control = Folder::new();
        let control_path = control.write(ID, &prefix(), false);
        append(&control_path).unwrap();
        let read = read_ledger(&control_path).unwrap();
        assert!(read.issues.is_empty() && !read.unreadable);
        assert_eq!(read.records.len(), 3, "clean control really appended a record");
    }
    // Take the next ordinary reply line and lose its second half. The
    // physical newline may be absent or present, depending on how it was
    // left. These inputs are a normal interrupted local write.
    let next = line(&record(3));
    let mut suffix = next[..next.len() / 2].as_bytes().to_vec();
    if closed_line {
        suffix.push(b'\n');
    }
    std::io::Write::write_all(&mut OpenOptions::new().append(true).open(&path).unwrap(), &suffix).unwrap();
    let before = fs::read(&path).unwrap();
    let expected = read_ledger(&path).unwrap();
    assert!(!expected.unreadable);
    assert_eq!(expected.issues, if closed_line { vec![Issue::InvalidRecord] } else { vec![Issue::TruncatedTail] });
    let result = append(&path);
    // Even an unreachable new receipt would make the file grow and tell
    // the caller that its evidence was saved. Do not report that as Ok.
    assert_eq!(fs::read(&path).unwrap(), before, "an append must not write past a record the reader cannot keep");
    assert!(result.is_err(), "a saved receipt cannot truthfully be reported past a damaged line");
    assert_eq!(read_ledger(&path).unwrap(), expected);
}

fn job259_append_note(path: &Path) -> io::Result<()> {
    crate::ledger_write::append_note(path, "host.carry_on", "A fixture note about the previous turn.")
}
fn job259_append_peer(path: &Path) -> io::Result<()> {
    crate::ledger_write::append_peer_links(path, &[("posted", "fixture_message", "tm_fixture", NOW)])
}
fn job259_append_host_failure(path: &Path) -> io::Result<()> {
    crate::ledger_write::append_host_failure(path, "runtime-transport-failed", "The fixture stopped.", NOW)
}

#[test]
fn job259_note_refuses_a_closed_but_incomplete_line() {
    append_honestly_after_damage(job259_append_note, true, false);
}

#[test]
fn job259_peer_link_refuses_a_closed_but_incomplete_line() {
    append_honestly_after_damage(job259_append_peer, true, false);
}

#[test]
fn job259_warmed_tail_does_not_hide_damage_from_peer_link() {
    append_honestly_after_damage(job259_append_peer, true, true);
}

#[test]
fn job259_open_incomplete_line_refuses_all_three_housekeeping_writes() {
    for append in [job259_append_note as fn(&Path) -> io::Result<()>, job259_append_peer, job259_append_host_failure] {
        append_honestly_after_damage(append, false, false);
    }
}

#[test]
fn job259_host_failure_also_refuses_a_closed_incomplete_line() {
    append_honestly_after_damage(job259_append_host_failure, true, false);
}

#[test]
fn job259_edit_check_refuses_a_closed_but_incomplete_line() {
    fn append(path: &Path) -> io::Result<()> {
        crate::ledger_write::append_edit_check(path, &json!({
            "outcome":"passed", "command":"fixture check", "newLines":[],
            "unchanged":false, "first":true, "occurredAt":NOW
        }))
    }
    append_honestly_after_damage(append, true, false);
    append_honestly_after_damage(append, false, false);
}
