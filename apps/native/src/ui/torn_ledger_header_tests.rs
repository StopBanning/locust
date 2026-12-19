//! Electron's `main/torn-ledger.test.ts`, "reader → history → preload → rendered Missions screen", as far as the
//! Conversations header: damaged records read from real files through `native::list_recent`, landed on the window's
//! state as `refresh_recent` lands them, and the header's line read from the drawn screen.
//!
//! Electron renders `MissionsScreen` with the window's folder (`readMissionHistory`'s `currentWorkspaceId`, the
//! test's temp root) while every record says `ws_test`, so its header reads "1 conversation, 0 in this folder" before
//! the damage words (Screens.tsx:386 at 3f8b2e0b2: the clause only when some conversation is elsewhere).
use super::*;
use crate::tests::TempDir;
use rune::{Env, Runtime};
use serde_json::{Value, json};

const ID: &str = "mission_torn";
const NOW: &str = "2026-09-08T12:00:00.000Z";

fn header() -> Value {
    json!({"schemaVersion": 27, "recordType": "mission.created", "ledgerSequence": 1, "occurredAt": NOW, "metadata": {
        "missionId": ID, "runId": "run_torn", "prompt": "Read the scratch file.", "runtime": "codex",
        "model": "account-default", "requestedRouteId": "codex", "resolvedRouteId": "codex-account:default",
        "cliVersion": "test", "workspaceId": "ws_test", "sandbox": "read-only", "executionPolicyVersion": 1,
        "createdAt": NOW}})
}

fn record(sequence: u64) -> Value {
    json!({"schemaVersion": 27, "recordType": "mission.event", "ledgerSequence": sequence + 1, "occurredAt": NOW,
        "event": {"id": format!("event_{sequence}"), "runId": "run_torn", "missionId": ID, "sequence": sequence,
            "occurredAt": NOW, "sourceAdapter": "codex", "type": "message.delta", "payload": {
                "itemId": format!("answer_{sequence}"), "operation": "append", "text": format!("record {sequence}"),
                "final": false, "evidence": {"redacted": true}}}})
}

fn line(value: &Value) -> String {
    format!("{value}\n")
}

fn clean() -> String {
    line(&header()) + &line(&record(1)) + &line(&record(2)) + &line(&record(3))
}

fn prefix() -> String {
    line(&header()) + &line(&record(1))
}

fn with(mut value: Value, key: &str, to: Value) -> Value {
    value[key] = to;
    value
}

/// torn-ledger.test.ts `shapes` whose body is damaged: the conversation is kept up to the bad record.
fn recovering() -> [(&'static str, String); 4] {
    [
        ("truncated final JSON", prefix() + r#"{"recordType":"mission.event","event":"#),
        ("well-formed JSON with invalid record type", prefix() + &line(&with(record(2), "recordType", json!("not.a.record"))) + &line(&record(3))),
        ("noncontiguous ledgerSequence", prefix() + &line(&with(record(2), "ledgerSequence", json!(4))) + &line(&record(3))),
        ("malformed body followed by otherwise valid tail", prefix() + "{broken\n" + &line(&record(2)) + &line(&record(3))),
    ]
}

/// torn-ledger.test.ts `shapes` that keep no conversation at all (the third is cut past `MAX_LEDGER_BYTES`).
fn unreadable() -> [(&'static str, String, bool); 4] {
    let rest = line(&record(1)) + &line(&record(2)) + &line(&record(3));
    [
        ("malformed header", "{broken\n".to_owned() + &rest, false),
        ("over MAX_LEDGER_BYTES", clean(), true),
        ("well-formed invalid header", line(&with(header(), "ledgerSequence", json!(2))) + &rest, false),
        ("truncated header", r#"{"schemaVersion":"#.to_owned(), false),
    ]
}

/// A data folder whose Electron records hold `files` (id, text, cut to past 64 MiB), and the folder the window has
/// open: a folder no record names, as Electron's test opens its temp root.
fn records(files: &[(&str, String, bool)]) -> (TempDir, locust_core::store::Store) {
    let dir = TempDir::new();
    let ledger = dir.0.join("electron/mission-ledger");
    std::fs::create_dir_all(&ledger).unwrap();
    std::fs::create_dir_all(dir.0.join("work")).unwrap();
    for (id, text, oversized) in files {
        let path = ledger.join(format!("{id}.jsonl"));
        std::fs::write(&path, text).unwrap();
        if *oversized {
            std::fs::OpenOptions::new().write(true).open(&path).unwrap().set_len(64 * 1024 * 1024 + 1).unwrap();
        }
    }
    let store = locust_core::store::Store::new(dir.0.join("native"), dir.0.join("electron")).unwrap();
    (dir, store)
}

/// The Conversations header as the window draws it over what `list_recent` read, with `folder` open.
fn header_line(store: locust_core::store::Store, folder: Option<&std::path::Path>) -> String {
    let _engine = native::hooks::install(store, None);
    let listed = native::list_recent(native::MAX_LISTED_MISSIONS, true).expect("the records are listed");
    let mut s = State::default();
    s.home.folder_path = folder.map(|f| f.to_string_lossy().into_owned());
    s.recent_total = listed.total;
    s.recent_damage = listed.damage;
    for summary in listed.summaries {
        let id = summary.mission_id.clone();
        s.recent.push(ConversationRow {
            id: id.clone(), teammate: "Codex".into(), title: summary.title.clone(), started_by: "ledger".into(),
            state: "completed".into(), updated: summary.updated.clone(),
        });
        s.ledger_summaries.insert(id, summary);
    }
    let mut rt = Runtime::new(s, |s, _| view(s, &Palette::new(true), false), (1160.0, 720.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("missions-meta"))
        .and_then(|e| e.text)
        .expect("the header's line is drawn")
}

fn work(dir: &TempDir) -> std::path::PathBuf {
    dir.0.join("work")
}

// case: invalid header beside a clean ledger: clean receipt survives and unreadable file is visible
#[test]
fn an_invalid_header_beside_a_clean_ledger_heads_the_list_with_one_conversation_none_here_and_one_unreadable_file() {
    let (dir, store) = records(&[(ID, "{broken\n".into(), false), ("mission_clean", clean().replace(ID, "mission_clean"), false)]);
    let said = header_line(store, Some(&work(&dir)));
    assert_eq!(said, "1 conversation, 0 in this folder · 1 file could not be read");
}

// case: clean control: zero issues across the boundary, and nothing said about the records on screen
#[test]
fn a_clean_ledger_heads_the_list_with_its_count_and_nothing_else() {
    let (dir, store) = records(&[(ID, clean(), false)]);
    assert_eq!(header_line(store, Some(&work(&dir))), "1 conversation, 0 in this folder");
}

// case: $name: issue becomes incomplete receipt wording
#[test]
fn each_damaged_body_heads_the_list_with_one_incomplete_receipt() {
    for (name, text) in recovering() {
        let (dir, store) = records(&[(ID, text, false)]);
        let said = header_line(store, Some(&work(&dir)));
        assert_eq!(said, "1 conversation, 0 in this folder · 1 with an incomplete receipt", "{name}");
    }
}

// case: $name: unreadable file count reaches the visible warning
#[test]
fn each_file_that_keeps_nothing_heads_the_list_with_no_conversations_and_one_unreadable_file() {
    for (name, text, oversized) in unreadable() {
        let (dir, store) = records(&[(ID, text, oversized)]);
        let said = header_line(store, Some(&work(&dir)));
        assert_eq!(said, "0 conversations · 1 file could not be read", "{name}");
    }
}

// case: directory failure: real file at mission-ledger path renders unavailable, not verified
#[test]
fn a_file_where_the_records_folder_should_be_heads_the_list_with_the_records_could_not_be_read() {
    let dir = TempDir::new();
    std::fs::create_dir_all(dir.0.join("electron")).unwrap();
    std::fs::create_dir_all(dir.0.join("work")).unwrap();
    let blocking = dir.0.join("electron/mission-ledger");
    std::fs::write(&blocking, "blocking file, not a directory").unwrap();
    let store = locust_core::store::Store::new(dir.0.join("native"), dir.0.join("electron")).unwrap();
    assert_eq!(header_line(store, Some(&work(&dir))), "0 conversations · the records could not be read");
    assert_eq!(std::fs::read_to_string(&blocking).unwrap(), "blocking file, not a directory");
}

// case: mixed damage: two recovered incomplete receipts and one unreadable file remain separate
#[test]
fn mixed_damage_heads_the_list_with_two_incomplete_receipts_and_one_unreadable_file_apart() {
    let (dir, store) = records(&[
        (ID, prefix() + "{broken\n", false),
        ("mission_second", (prefix() + "{broken\n").replace(ID, "mission_second"), false),
        ("mission_header", r#"{"schemaVersion":"#.into(), false),
    ]);
    let said = header_line(store, Some(&work(&dir)));
    assert_eq!(said, "2 conversations, 0 in this folder · 2 with an incomplete receipt · 1 file could not be read");
}

// case: does not call an older recoverable receipt unreadable when it falls off the page
#[test]
fn an_older_recovered_receipt_heads_the_list_as_incomplete_never_unreadable() {
    let mut files = vec![(ID.to_owned(), prefix() + "{broken\n", false)];
    for i in 0..20 {
        let id = format!("mission_new_{i}");
        files.push((id.clone(), clean().replace(ID, &id).replace(NOW, "2026-09-09T12:00:00.000Z"), false));
    }
    let files: Vec<(&str, String, bool)> = files.iter().map(|(id, text, big)| (id.as_str(), text.clone(), *big)).collect();
    let (dir, store) = records(&files);
    let said = header_line(store, Some(&work(&dir)));
    assert_eq!(said, "21 conversations, 0 in this folder · 1 with an incomplete receipt");
}

/// Screens.tsx:376-386: the clause counts the conversations whose newest turn ran in the open folder, and is said
/// only when some ran elsewhere; with no folder open there is nothing to set them against.
#[test]
fn the_folder_clause_counts_this_folders_conversations_and_is_said_only_when_some_ran_elsewhere() {
    let (dir, store) = records(&[(ID, clean(), false)]);
    let here = locust_core::people::workspace_id(&work(&dir));
    let mine = clean().replace(ID, "mission_here").replace("ws_test", &here);
    std::fs::write(dir.0.join("electron/mission-ledger/mission_here.jsonl"), mine).unwrap();
    let again = || locust_core::store::Store::new(dir.0.join("native"), dir.0.join("electron")).unwrap();
    assert_eq!(header_line(store, Some(&work(&dir))), "2 conversations, 1 in this folder");
    assert_eq!(header_line(again(), None), "2 conversations", "no folder open");
    std::fs::remove_file(dir.0.join("electron/mission-ledger").join(format!("{ID}.jsonl"))).unwrap();
    assert_eq!(header_line(again(), Some(&work(&dir))), "1 conversation", "every one here");
}
