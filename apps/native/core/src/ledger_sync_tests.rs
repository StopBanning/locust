//! The 13 Dec sweep's O72: every write of a running turn's ledger ended in a full drive flush (`File::sync_all`, which
//! on a Mac is `F_FULLFSYNC`), up to twenty a second while text streams and one per tool or step, inline in the run
//! loop, so the agent's output queued behind each flush. Text and ordinary progress now go to the file at once (the
//! window reads it as before) and reach the drive within about a second; everything a turn cannot lose -- its header,
//! how it ended, an answered card, a receipt, a peer link -- is still synced before its write returns.
//! These count syncs; they never time a write.
use super::*;
use crate::runtime::Event;
use std::time::{Duration, Instant};

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn writer(tag: &str) -> (Temp, LedgerWriter) {
    let root = std::env::temp_dir().join(format!("locust-ledger-sync-{tag}-{}", crate::invariants::unique_nanos()));
    std::fs::create_dir_all(root.join("native")).unwrap();
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let store = Store::new(root.join("native"), root.join("electron")).unwrap();
    let w = LedgerWriter::create_runtime(&store, &format!("mission_{tag}"), "Write it out.", "gpt-5.5", "codex", "codex", &[], None).unwrap();
    (Temp(root), w)
}

fn event(kind: &str, payload: Value) -> Event {
    Event { kind: kind.into(), payload, thread: None }
}

fn delta(i: usize) -> Event {
    event("message.delta", json!({"itemId": "answer", "operation": "append", "delta": format!("word {i} ")}))
}

fn tool(kind: &str, i: usize) -> Event {
    event(kind, json!({"itemId": format!("tool_{i}"), "toolKind": "command", "name": "shell", "command": "ls", "status": "done"}))
}

/// Synced by the time `write` returns: the sync count rose during it.
fn synced_by(w: &mut LedgerWriter, what: &str, write: impl FnOnce(&mut LedgerWriter)) {
    let path = w.path.clone();
    let before = counts::syncs(&path);
    write(w);
    assert!(counts::syncs(&path) > before, "{what} was not synced before its write returned");
}

/// O72: a streaming turn's text and progress -- a hundred 50 ms batches of text and forty tool rows -- costs about
/// one sync a second, not one a write.
#[test]
fn streamed_text_and_progress_are_synced_about_once_a_second_not_once_a_write() {
    let (_t, mut w) = writer("stream");
    let path = w.path.clone();
    w.append_all(&[event("run.started", json!({}))]).unwrap();
    let before = counts::syncs(&path);
    let started = Instant::now();
    for i in 0..100 {
        w.append_all(&[delta(2 * i), delta(2 * i + 1)]).unwrap();
        if i % 5 == 0 {
            w.append("tool.started", tool("tool.started", i).payload, None).unwrap();
            w.append_all(&[tool("tool.completed", i)]).unwrap();
        }
        if i % 25 == 0 {
            w.append_all(&[event("step.started", json!({"itemId": format!("step_{i}")})), event("plan.updated", json!({"steps": []}))]).unwrap();
        }
    }
    let seconds = started.elapsed().as_secs();
    let syncs = counts::syncs(&path) - before;
    assert!(syncs <= 1 + seconds, "{syncs} syncs in {seconds} s of streaming");
    // Every record is in the file, readable, in order, while the turn is still running.
    let transcript = crate::ledger::read_transcript(&path);
    assert_eq!(transcript.issues, vec![]);
    assert_eq!(transcript.event_count(), 1 + 200 + 40 + 8);
}

/// How a turn ends is synced before the write that records it returns, alone or at the end of a batch of text, on
/// every path a run writes it by.
#[test]
fn every_ending_is_synced_before_its_write_returns() {
    for end in ["run.completed", "run.failed", "run.cancelled"] {
        let (_t, mut w) = writer(&format!("end-{}", end.replace('.', "-")));
        w.append_all(&[event("run.started", json!({})), delta(0)]).unwrap();
        synced_by(&mut w, end, |w| {
            w.append(end, json!({}), None).unwrap();
        });
        let (_u, mut w) = writer(&format!("end-batch-{}", end.replace('.', "-")));
        w.append_all(&[delta(0), delta(1)]).unwrap();
        synced_by(&mut w, &format!("{end} after text"), |w| {
            w.append_all(&[delta(2), delta(3), event(end, json!({}))]).unwrap();
        });
    }
}

/// An answered card, a peer link, a receipt or any note, a limit reached and the run's start are synced at once too:
/// only text and ordinary progress wait.
#[test]
fn answers_links_receipts_and_notes_are_synced_before_their_write_returns() {
    let (_t, mut w) = writer("records");
    w.append_all(&[delta(0)]).unwrap();
    synced_by(&mut w, "an answered card", |w| {
        let answer = json!({"approvalId": "ap_1", "kind": "command", "asked": "Run it", "answer": "allowed", "by": "card",
            "askedAt": now(), "occurredAt": now()});
        w.append_approval(&answer).unwrap();
    });
    w.append_all(&[delta(1)]).unwrap();
    synced_by(&mut w, "a peer link", |w| {
        w.write_peer_link("received", "message_1", "teammate_1", &now()).unwrap();
    });
    w.append_all(&[delta(2)]).unwrap();
    synced_by(&mut w, "a receipt", |w| {
        w.append_all(&[event("adapter.diagnostic", json!({"level": "info", "code": "host.message_taken", "message": "Taken.",
            "terminal": false, "evidence": {"redacted": true}}))])
        .unwrap();
    });
    w.append_all(&[delta(3)]).unwrap();
    synced_by(&mut w, "a limit", |w| {
        w.append("route.limit_detected", json!({"kind": "quota-exhausted"}), None).unwrap();
    });
    synced_by(&mut w, "the run's start", |w| {
        w.append_all(&[event("run.started", json!({}))]).unwrap();
    });
}

/// The header is synced as the ledger is made.
#[test]
fn a_new_ledgers_header_is_synced_as_it_is_made() {
    let (_t, w) = writer("header");
    assert!(counts::syncs(&w.path) >= 1);
}

/// Text left with nothing after it still reaches the drive within about a second, with no other write to carry it.
#[test]
fn text_with_nothing_after_it_is_synced_within_about_a_second() {
    let (_t, mut w) = writer("quiet");
    let path = w.path.clone();
    w.append_all(&[event("run.started", json!({}))]).unwrap();
    let before = counts::syncs(&path);
    let wrote = Instant::now();
    w.append_all(&[delta(0)]).unwrap();
    while counts::syncs(&path) == before {
        assert!(wrote.elapsed() < Duration::from_secs(3), "text written and left was never synced");
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(w);
}

/// A writer that lets go of its ledger with text not yet synced syncs it as it goes.
#[test]
fn a_writer_syncs_what_waits_as_it_lets_go() {
    let (_t, mut w) = writer("drop");
    let path = w.path.clone();
    w.append_all(&[event("run.started", json!({}))]).unwrap();
    let before = counts::syncs(&path);
    w.append_all(&[delta(0), delta(1)]).unwrap();
    drop(w);
    assert!(counts::syncs(&path) > before, "text that waited was not synced as the writer let go");
}

fn said(w: &LedgerWriter) -> Vec<String> {
    std::fs::read_to_string(&w.path).unwrap().lines().map(|l| serde_json::from_str::<Value>(l).unwrap())
        .filter(|r| r["event"]["type"] == "message.delta")
        .map(|r| r["event"]["payload"]["text"].as_str().unwrap().to_owned()).collect()
}
fn words(item: &str, text: &str) -> Event {
    event("message.delta", json!({"itemId": item, "operation": "append", "text": text}))
}

/// A streamed answer brings a key's value in pieces, and no piece holds it whole.
#[test]
fn a_key_streamed_in_pieces_is_taken_out_and_no_other_word_is_lost() {
    let (_t, mut w) = writer("key-pieces");
    w.take_out(vec![crate::teammate_keys::RunKey { name: "WEATHER".into(), value: "zq81-long-value".into() }]);
    w.append_all(&[event("run.started", json!({}))]).unwrap();
    w.append_all(&[words("a", "It is zq8")]).unwrap();
    w.append_all(&[words("a", "1-long"), words("b", "zq is a word")]).unwrap();
    w.append_all(&[words("a", "-value, there. zq")]).unwrap();
    w.append_all(&[tool("tool.completed", 1)]).unwrap();
    let all = said(&w);
    assert!(!std::fs::read_to_string(&w.path).unwrap().contains("long"), "{all:?}");
    assert_eq!(all.concat(), "It is zq is a word[key WEATHER], there. zq");
}

/// Words held back at the very end are written before how the turn ended.
#[test]
fn words_held_back_are_written_before_the_ending() {
    let (_t, mut w) = writer("key-ending");
    w.take_out(vec![crate::teammate_keys::RunKey { name: "WEATHER".into(), value: "zq81-long-value".into() }]);
    w.append_all(&[event("run.started", json!({})), words("a", "Ends in zq8")]).unwrap();
    assert_eq!(said(&w), ["Ends in "]);
    w.append("run.completed", json!({}), None).unwrap();
    assert_eq!(said(&w).concat(), "Ends in zq8");
    let text = std::fs::read_to_string(&w.path).unwrap();
    assert!(text.lines().last().unwrap().contains("run.completed"), "{text}");
}

/// A drive that has gone away is not asked once a second for ever: the ledger is left after a while, and the next
/// write asks again.
#[test]
fn a_sync_that_keeps_failing_is_left_until_the_next_write() {
    use std::sync::atomic::Ordering::SeqCst;
    let (_t, w) = writer("failing");
    let file = std::fs::OpenOptions::new().append(true).open(&w.path).unwrap();
    let unsynced = Unsynced::default();
    unsynced.written.store(1, SeqCst);
    SYNC_FAILS.with(|fails| fails.set(true));
    let tries = (1..=1_000).find(|_| !unsynced.sync(&file, &w.path));
    SYNC_FAILS.with(|fails| fails.set(false));
    assert_eq!(tries, Some(30));
    // Written to again with the drive back, everything reaches it, and a later failure is given its full time again.
    unsynced.written.store(2, SeqCst);
    assert!(!unsynced.sync(&file, &w.path), "nothing waits");
    assert_eq!((unsynced.synced.load(SeqCst), unsynced.failed.load(SeqCst)), (2, 0));
}
