//! The 13 Dec sweep's O88: a writer that appends after a ledger's last record read the whole ledger three times to do
//! it (every byte, the reader's whole check, then every line parsed again), all inside ONE gate for every ledger the
//! app has. So a note on one conversation waited for another conversation's end-of-turn housekeeping on a 4 MB file.
//! Each ledger now has its own queue, and its tail is known from the last time it was read, checked only past there.
//! These count the work; they never time it.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A finished turn's ledger with `events` of the run's own records in it.
fn ledger(tag: &str, events: usize) -> (Temp, PathBuf) {
    let root = std::env::temp_dir().join(format!("locust-ledger-tail-{tag}-{}", crate::invariants::unique_nanos()));
    std::fs::create_dir_all(root.join("native")).unwrap();
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let store = Store::new(root.join("native"), root.join("electron")).unwrap();
    let mut w = LedgerWriter::create_runtime(&store, &format!("mission_{tag}"), "Do the work.", "gpt-5.5", "codex", "codex", &[], None).unwrap();
    let mut batch = vec![crate::runtime::Event { kind: "run.started".into(), payload: json!({}), thread: None }];
    for i in 0..events {
        batch.push(crate::runtime::Event {
            kind: "message.delta".into(),
            payload: json!({"itemId": "answer", "operation": "append", "delta": format!("word {i} of a long answer ")}),
            thread: None,
        });
    }
    batch.push(crate::runtime::Event { kind: "run.completed".into(), payload: json!({}), thread: None });
    w.append_all(&batch).unwrap();
    let path = w.path.clone();
    drop(w);
    (Temp(root), path)
}

fn records(path: &std::path::Path) -> Vec<Value> {
    std::fs::read_to_string(path).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
}

fn observed(p: &std::path::Path, code: &str) -> io::Result<()> {
    let code = code.to_owned();
    append_events(p, move |run, mission, adapter, next, at| {
        vec![json!({"id": format!("{run}:observed:{next}"), "runId": run, "missionId": mission, "sequence": next,
            "occurredAt": at, "sourceAdapter": adapter, "type": "adapter.diagnostic",
            "payload": {"level": "info", "code": code, "message": "Seen.", "terminal": false, "evidence": {"redacted": true}}})]
    })
}

/// Every kind of out-of-band append a turn's end makes, once each, as O74 counts them (8 to 10 a turn).
fn housekeeping(path: &std::path::Path) {
    observed(path, "host.observed").unwrap();
    observed(path, "host.start-timing").unwrap();
    append_peer_links(path, &[("posted", "message_1", "teammate_1", &now())]).unwrap();
    append_edit_check(path, &json!({"outcome": "passed", "command": "npm test", "newLines": [], "unchanged": false, "first": true, "occurredAt": now()})).unwrap();
    append_note(path, crate::worktrees::CHECKPOINT_CODE, "Saved on the branch.").unwrap();
    append_note_with_level(path, "info", "host.carry_on", "Carried on.").unwrap();
    append_host_failure(path, "runtime-transport-failed", "The connection dropped.", &now()).unwrap();
    append_note(path, "host.relay_ended", "The relay ended.").unwrap();
}

/// The record is whole after them: one ledgerSequence each, in order, and every event its own sequence.
fn assert_whole(path: &std::path::Path) {
    let all = records(path);
    let ledger: Vec<u64> = all.iter().map(|r| r["ledgerSequence"].as_u64().unwrap()).collect();
    assert_eq!(ledger, (1..=all.len() as u64).collect::<Vec<_>>());
    let events: Vec<u64> = all.iter().filter_map(|r| r.get("event")).map(|e| e["sequence"].as_u64().unwrap()).collect();
    assert_eq!(events, (1..=events.len() as u64).collect::<Vec<_>>());
    let read = crate::ledger::read_ledger(path).unwrap();
    assert!(!read.unreadable && read.issues.is_empty(), "{:?}", read.issues);
}

/// O88: eight appends at a turn's end on a ledger of 2,000 records read it whole at most once between them (the
/// first, when nothing is known of its tail yet), not two or three times each.
#[test]
fn a_turns_end_reads_its_ledger_whole_at_most_once_however_many_records_it_appends() {
    let (_t, path) = ledger("once", 2_000);
    let before = counts::whole_reads(&path);
    housekeeping(&path);
    let passes = counts::whole_reads(&path) - before;
    assert!(passes <= 1, "eight appends made {passes} passes over the whole ledger");
    assert_whole(&path);
    // A second round knows the tail already: no pass at all.
    let before = counts::whole_reads(&path);
    housekeeping(&path);
    assert_eq!(counts::whole_reads(&path) - before, 0);
    assert_whole(&path);
}

/// O88: one conversation's append never waits for another conversation's. An append held between reading its tail
/// and writing (as a 4 MB ledger's three passes held it) lets an append on another ledger finish meanwhile.
#[test]
fn an_append_on_one_ledger_does_not_wait_for_an_append_on_another() {
    let (_a, first) = ledger("held", 10);
    let (_b, second) = ledger("other", 10);
    let held_done = Arc::new(AtomicBool::new(false));
    let paused = counts::TAIL_PAUSES.load(Ordering::SeqCst);
    let held = {
        let (first, held_done) = (first.clone(), held_done.clone());
        std::thread::spawn(move || {
            PAUSE_AFTER_TAIL.with(|pause| pause.set(3_000));
            append_note(&first, "host.relay_ended", "Held.").unwrap();
            held_done.store(true, Ordering::SeqCst);
        })
    };
    // The held append is inside its turn, between its tail and its write.
    let deadline = Instant::now() + Duration::from_secs(20);
    while counts::TAIL_PAUSES.load(Ordering::SeqCst) == paused {
        assert!(Instant::now() < deadline, "the held append never reached its tail");
        std::thread::sleep(Duration::from_millis(1));
    }
    append_note(&second, "host.relay_ended", "Not held.").unwrap();
    let finished_while_held = !held_done.load(Ordering::SeqCst);
    held.join().unwrap();
    assert!(finished_while_held, "the other ledger's append waited for the held one");
    assert_whole(&first);
    assert_whole(&second);
}

/// Two writers on the SAME ledger still go one at a time: with every one pausing between its tail and its write,
/// none takes another's ledgerSequence (the gate's reason, B4), whichever ledger path spelling they were given.
#[cfg(unix)]
#[test]
fn writers_on_one_ledger_still_go_one_at_a_time_however_its_path_is_spelt() {
    let (_t, path) = ledger("same", 10);
    // Through the folder above and back, and through a link to the folder: one file, three spellings.
    let folder = path.parent().unwrap();
    let around = folder.join("..").join(folder.file_name().unwrap()).join(path.file_name().unwrap());
    let link = folder.parent().unwrap().join("linked-ledgers");
    std::os::unix::fs::symlink(folder, &link).unwrap();
    let linked = link.join(path.file_name().unwrap());
    let spellings = [path.clone(), around, linked];
    let threads: Vec<_> = (0..6)
        .map(|i| {
            let p = spellings[i % 3].clone();
            std::thread::spawn(move || {
                PAUSE_AFTER_TAIL.with(|pause| pause.set(20));
                append_note(&p, "host.relay_ended", &format!("Note {i}.")).unwrap();
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    assert_whole(&path);
    assert_eq!(records(&path).len(), 12 + 1 + 6);
}

fn raw_append(path: &std::path::Path, bytes: &[u8]) {
    std::fs::OpenOptions::new().append(true).open(path).unwrap().write_all(bytes).unwrap();
}

fn line(value: Value) -> Vec<u8> {
    let mut bytes = serde_json::to_vec(&value).unwrap();
    bytes.push(b'\n');
    bytes
}

/// What another writer may leave past the tail a writer already knows: each written as the next record, by hand,
/// after the tail is known. Good ones are read and appended after; any the reader stops at is refused exactly as the
/// reader refuses it, never written past.
fn written_by_another(path: &std::path::Path, next: u64, case: &str) -> Vec<u8> {
    let header = &records(path)[0];
    let schema = header["schemaVersion"].clone();
    let meta = &header["metadata"];
    let last_event = records(path).iter().rev().find_map(|r| r["event"]["sequence"].as_u64()).unwrap_or(0);
    let event = json!({"id": format!("{}:x:{}", meta["runId"].as_str().unwrap(), last_event + 1), "runId": meta["runId"],
        "missionId": meta["missionId"], "sequence": last_event + 1, "occurredAt": now(), "sourceAdapter": "codex",
        "type": "adapter.diagnostic", "payload": {"level": "info", "code": "host.other", "message": "Other.", "terminal": false, "evidence": {"redacted": true}}});
    let peer = |direction: &str| json!({"schemaVersion": schema, "recordType": "mission.peer", "ledgerSequence": next, "occurredAt": now(),
        "link": {"direction": direction, "messageId": "message_9", "peerTeammateId": "teammate_9", "occurredAt": now()}});
    let at = now();
    match case {
        "event" => line(json!({"schemaVersion": schema, "recordType": "mission.event", "ledgerSequence": next, "occurredAt": now(), "event": event})),
        "peer" => line(peer("received")),
        "edit check" => line(json!({"schemaVersion": schema, "recordType": "mission.edit_check", "ledgerSequence": next, "occurredAt": now(),
            "check": {"outcome": "passed", "command": "npm test", "newLines": [], "unchanged": false, "first": true, "occurredAt": now()}})),
        "host failure" => line(json!({"schemaVersion": schema, "recordType": "mission.host_failure", "ledgerSequence": next, "occurredAt": at,
            "failure": {"code": "runtime-start-failed", "message": "Could not start.", "occurredAt": at}})),
        "approval" => line(json!({"schemaVersion": schema, "recordType": "mission.approval", "ledgerSequence": next, "occurredAt": now(),
            "approval": {"approvalId": "ap_1", "kind": "command", "asked": "Run it", "answer": "allowed", "by": "card", "askedAt": now(), "occurredAt": now()}})),
        "checkpoint" => {
            let events: Vec<Value> = records(path).into_iter().filter_map(|r| r.get("event").cloned()).collect();
            let checkpoint = crate::carry_on::reconcile(meta, &events, false, "manual", 1, &now());
            line(json!({"schemaVersion": schema, "recordType": "mission.checkpoint", "ledgerSequence": next, "occurredAt": checkpoint["createdAt"], "checkpoint": checkpoint}))
        }
        // Each of these the reader stops at.
        "skipped sequence" => line(json!({"schemaVersion": schema, "recordType": "mission.event", "ledgerSequence": next + 1, "occurredAt": now(), "event": event})),
        "repeated sequence" => line(json!({"schemaVersion": schema, "recordType": "mission.event", "ledgerSequence": next - 1, "occurredAt": now(), "event": event})),
        "other schema" => line(json!({"schemaVersion": 3, "recordType": "mission.event", "ledgerSequence": next, "occurredAt": now(), "event": event})),
        "unknown record" => line(json!({"schemaVersion": schema, "recordType": "mission.gossip", "ledgerSequence": next, "occurredAt": now()})),
        "bad peer" => line(peer("sideways")),
        "bad host failure" => line(json!({"schemaVersion": schema, "recordType": "mission.host_failure", "ledgerSequence": next, "occurredAt": now(),
            "failure": {"code": "runtime-sulked", "message": "No.", "occurredAt": now()}})),
        "bad checkpoint" => line(json!({"schemaVersion": schema, "recordType": "mission.checkpoint", "ledgerSequence": next, "occurredAt": now(), "checkpoint": {"epoch": 7}})),
        "not json" => b"{\"schemaVersion\": \n".to_vec(),
        "empty line" => b"\n".to_vec(),
        "array" => b"[1, 2]\n".to_vec(),
        "too long" => line(json!({"schemaVersion": schema, "recordType": "mission.event", "ledgerSequence": next, "occurredAt": now(),
            "event": {"payload": {"note": "x".repeat(crate::ledger::MAX_RECORD_BYTES)}}})),
        "cut off" => {
            let mut bytes = line(json!({"schemaVersion": schema, "recordType": "mission.event", "ledgerSequence": next, "occurredAt": now(), "event": event}));
            bytes.pop();
            bytes
        }
        other => panic!("no case {other}"),
    }
}

const GOOD: [&str; 6] = ["event", "peer", "edit check", "host failure", "approval", "checkpoint"];
const BAD: [&str; 12] = ["skipped sequence", "repeated sequence", "other schema", "unknown record", "bad peer", "bad host failure",
    "bad checkpoint", "not json", "empty line", "array", "too long", "cut off"];

/// O88's tail is checked past where it was last known as the reader checks a whole file: a record another writer put
/// there that the reader keeps is appended after; one it stops at refuses every writer that refuses a broken ledger
/// (the run's events, host failures, checkpoints), in their own words, and nothing is written past it.
#[test]
fn a_tail_known_from_before_is_checked_past_there_as_the_reader_checks_it_whole() {
    for case in GOOD.into_iter().chain(BAD) {
        let (_t, path) = ledger(&format!("past-{}", case.replace(' ', "-")), 50);
        // The tail is known now.
        observed(&path, "host.first").unwrap();
        let next = records(&path).len() as u64 + 1;
        raw_append(&path, &written_by_another(&path, next, case));
        let read = crate::ledger::read_ledger(&path).unwrap();
        let reader_keeps = !read.unreadable && read.issues.is_empty();
        assert_eq!(reader_keeps, GOOD.contains(&case), "{case}: the reader's own verdict is not what the case means");
        let size = std::fs::metadata(&path).unwrap().len();
        let written = observed(&path, "host.after");
        if reader_keeps {
            written.unwrap_or_else(|e| panic!("{case}: refused a ledger the reader keeps: {e}"));
            assert_whole(&path);
            let last = records(&path).pop().unwrap();
            assert_eq!(last["event"]["payload"]["code"], "host.after", "{case}");
        } else {
            assert_eq!(written.unwrap_err().to_string(), "Mission ledger is unavailable", "{case}");
            assert_eq!(std::fs::metadata(&path).unwrap().len(), size, "{case}: written past a record the reader stops at");
            let error = append_host_failure(&path, "runtime-start-failed", "Could not start.", &now()).unwrap_err();
            assert_eq!(error.to_string(), "Mission ledger is unavailable", "{case}");
            assert_eq!(std::fs::metadata(&path).unwrap().len(), size, "{case}");
        }
    }
}

/// A ledger replaced by another file under the same name is read afresh, never taken for the one whose tail is known.
#[test]
fn a_ledger_replaced_under_its_name_is_read_afresh() {
    let (_t, path) = ledger("replaced", 20);
    observed(&path, "host.first").unwrap();
    let (_u, other) = ledger("replacement", 5);
    std::fs::rename(&other, &path).unwrap();
    observed(&path, "host.after").unwrap();
    assert_whole(&path);
    let all = records(&path);
    assert_eq!(all.len(), 1 + 7 + 1);
    assert_eq!(all[0]["metadata"]["missionId"], "mission_replacement");
}

/// O74: a turn's writer hands on what the reader would know at the end of what it wrote. A record it wrote that the
/// reader stops at (a peer link in a direction nobody defined) is never handed on as a whole ledger: the next writer
/// that refuses a broken ledger refuses it, and nothing is written past it.
#[test]
fn a_ledger_its_own_writer_broke_is_never_written_past() {
    let root = std::env::temp_dir().join(format!("locust-ledger-tail-broke-{}", crate::invariants::unique_nanos()));
    let _t = Temp(root.clone());
    std::fs::create_dir_all(root.join("native")).unwrap();
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let store = Store::new(root.join("native"), root.join("electron")).unwrap();
    let mut w = LedgerWriter::create_runtime(&store, "mission_broke", "Do it.", "gpt-5.5", "codex", "codex", &[], None).unwrap();
    w.append("run.started", json!({}), None).unwrap();
    w.write_peer_link("sideways", "message_1", "teammate_1", &now()).unwrap();
    w.append("run.completed", json!({}), None).unwrap();
    let path = w.path.clone();
    drop(w);
    assert!(!crate::ledger::read_ledger(&path).unwrap().issues.is_empty(), "the reader keeps a link in no direction");
    let size = std::fs::metadata(&path).unwrap().len();
    assert_eq!(observed(&path, "host.after").unwrap_err().to_string(), "Mission ledger is unavailable");
    assert_eq!(std::fs::metadata(&path).unwrap().len(), size);
}

/// O74: a writer whose ledger was written beside it hands nothing on; the next writer reads the ledger whole, and
/// refuses it when the reader stops at what was written beside.
#[test]
fn a_ledger_written_beside_its_writer_is_read_whole_after_it() {
    let root = std::env::temp_dir().join(format!("locust-ledger-tail-beside-{}", crate::invariants::unique_nanos()));
    let _t = Temp(root.clone());
    std::fs::create_dir_all(root.join("native")).unwrap();
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let store = Store::new(root.join("native"), root.join("electron")).unwrap();
    let mut w = LedgerWriter::create_runtime(&store, "mission_beside", "Do it.", "gpt-5.5", "codex", "codex", &[], None).unwrap();
    w.append("run.started", json!({}), None).unwrap();
    w.append("run.completed", json!({}), None).unwrap();
    let path = w.path.clone();
    raw_append(&path, b"{\"not\": \"a record\"}\n");
    drop(w);
    let size = std::fs::metadata(&path).unwrap().len();
    assert_eq!(observed(&path, "host.after").unwrap_err().to_string(), "Mission ledger is unavailable");
    assert_eq!(std::fs::metadata(&path).unwrap().len(), size);
}

/// Screens.tsx:592-594 `mission.checkpoints.length`: the list's count of a turn's checkpoints, the same from the light
/// listing and from the history cache, and none for a turn that made none.
#[test]
fn both_history_lists_count_a_turns_checkpoints() {
    for count in [0, 1, 2] {
        let (_t, path) = ledger(&format!("checkpoints-{count}"), 3);
        for epoch in 1..=count {
            let read = records(&path);
            let events: Vec<Value> = read.iter().filter_map(|r| r.get("event").cloned()).collect();
            let checkpoint = crate::carry_on::reconcile(&read[0]["metadata"], &events, false, "manual", epoch, &now());
            raw_append(&path, &line(json!({"schemaVersion": read[0]["schemaVersion"], "recordType": "mission.checkpoint",
                "ledgerSequence": read.len() + 1, "occurredAt": checkpoint["createdAt"], "checkpoint": checkpoint})));
        }
        assert!(crate::ledger::read_ledger(&path).unwrap().issues.is_empty(), "{count}: the reader keeps them all");
        let folder = path.parent().unwrap();
        let light = crate::ledger::try_list_recent(folder, 10).unwrap();
        let cached = crate::history_cache::HistoryCache::new().list_recent_summaries(folder, 10).unwrap();
        assert_eq!((light.len(), cached.len()), (1, 1));
        assert_eq!((light[0].checkpoints, cached[0].checkpoints), (count as usize, count as usize));
    }
}

#[test]
fn job242_a_ledgers_live_tail_is_not_forgotten_when_other_tails_arrive() {
    let (warm, hot) = ledger("hot-242", 2000);
    observed(&hot, "host.observed").unwrap();
    let before = counts::whole_reads(&hot);
    let store = Store::new(warm.0.join("native"), warm.0.join("electron")).unwrap();
    for index in 0..KNOWN_LEDGERS+2 {
        let mut w = LedgerWriter::create_runtime(&store, &format!("mission_242_cold_{index}"), "Other conversation.",
            "fixture", "codex", "codex", &[], None).unwrap();
        w.append("run.started", json!({}), None).unwrap();
        let path = w.path.clone();
        drop(w);
        observed(&path, "host.observed").unwrap();
        // A read of an unchanged tail must itself count as use; there is no
        // write refreshing the active cache key until the final append.
        assert!(known_tail(&hot).unwrap().is_some());
        assert_eq!(counts::whole_reads(&hot), before, "whole hot ledger read at cold tail {index}");
    }
    observed(&hot, "host.start-timing").unwrap();
    assert_eq!(counts::whole_reads(&hot), before);
    assert_whole(&hot);
}

/// A record the reader would stop at, or one that takes the ledger past what is read at all, is refused before a byte
/// of it is written: the turn already there stays readable.
#[test]
fn a_record_the_reader_would_refuse_is_never_written() {
    let (_t, path) = ledger("limit", 10);
    append_note(&path, "host.relay_ended", "Before.").unwrap();
    let before = std::fs::read(&path).unwrap();
    let error = append_note(&path, "host.relay_ended", &"x".repeat(crate::ledger::MAX_RECORD_BYTES)).unwrap_err();
    assert_eq!(error.to_string(), "The mission ledger is at its size limit.");
    assert_eq!(std::fs::read(&path).unwrap(), before, "nothing was written");
    append_note(&path, "host.relay_ended", "After.").unwrap();
    assert_whole(&path);
}

// F205: the check command's limit is the writer's UTF-16 limit, including on the
// reader that supplies the result card after reopening the conversation.
#[test]
fn job254_f205_a_non_latin_check_is_kept_whole_and_read_back() {
    let (_temp, path) = ledger("unicode-check", 1);
    let command = format!("check {}", "測".repeat(494));
    assert_eq!(command.encode_utf16().count(), 500);
    assert!(command.len() > 500);
    let check = json!({"outcome":"passed", "command":command, "newLines":["OK"],
        "unchanged":false, "first":true, "occurredAt":now()});
    append_edit_check(&path, &check).unwrap();
    assert_whole(&path);
    let read = crate::ledger::read_transcript(&path);
    assert!(read.items.iter().any(|item| matches!(item,
        crate::ledger::Item::EditCheck { command, outcome: crate::edit_check::EditCheckOutcome::Passed, .. }
        if command == check["command"].as_str().unwrap())),
        "the reopened conversation lost its check card");
    let mut too_long = check;
    too_long["command"] = json!(format!("{}x", too_long["command"].as_str().unwrap()));
    assert!(append_edit_check(&path, &too_long).is_err());
}
