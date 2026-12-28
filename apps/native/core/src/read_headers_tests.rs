//! A switch's read (round 34, Colin's ask 30): opening a conversation lists both ledger folders to find its chain, and
//! takes each ledger's header from the headers earlier readers read, so it opens only files no reader has seen.
//! Counted as headers read (`Session::heads`), never timed.
use super::torn_ledger_tests::Folder;
use super::*;
use serde_json::json;

/// Conversations in the folder besides the one opened: a history bigger than one conversation.
const OTHERS: usize = 40;

fn header(id: &str, parent: Option<&str>) -> Value {
    let mut metadata = json!({"missionId": id, "prompt": format!("Question for {id}"), "runtime": "claude",
        "model": "claude", "createdAt": "2026-12-07T10:00:00.000Z", "sandbox": "read-only"});
    if let Some(parent) = parent {
        metadata["continuesFrom"] = json!({"missionId": parent});
    }
    json!({"schemaVersion": 27, "recordType": "mission.created", "metadata": metadata})
}

fn finished(sequence: u64) -> Value {
    json!({"schemaVersion": 27, "recordType": "mission.event",
        "event": {"sequence": sequence, "type": "run.completed", "occurredAt": "2026-12-07T10:00:01.000Z", "payload": {}}})
}

fn ledger(records: &[Value]) -> String {
    records.iter().map(|record| format!("{record}\n")).collect()
}

/// `m_00`… `m_39` and `m_open`, each a finished turn.
fn folder() -> Folder {
    let folder = Folder::new();
    for at in 0..OTHERS {
        let id = format!("m_{at:02}");
        folder.write(&id, &ledger(&[header(&id, None), finished(1)]), false);
    }
    folder.write("m_open", &ledger(&[header("m_open", None), finished(1)]), false);
    folder
}

fn opened(folder: &Folder, id: &str) -> (Session, Snapshot) {
    let mut session = Session::new(folder.0.clone(), id.into());
    let snapshot = session.poll().expect("the conversation is read");
    (session, snapshot)
}

#[test]
fn the_first_conversation_opened_reads_every_header_once() {
    let folder = folder();
    let (session, snapshot) = opened(&folder, "m_open");
    assert_eq!(snapshot.tip, "m_open");
    assert_eq!(session.heads, OTHERS + 1, "nothing was read before it: every ledger's header, once");
}

#[test]
fn a_switch_to_another_conversation_opens_no_header_another_reader_read() {
    let folder = folder();
    let (_first, _) = opened(&folder, "m_open");
    let (second, snapshot) = opened(&folder, "m_07");
    assert_eq!(snapshot.tip, "m_07", "the conversation switched to is read whole");
    assert_eq!(second.heads, 0, "every header was read by the first reader: the switch opens none of them");
    let (third, _) = opened(&folder, "m_31");
    assert_eq!(third.heads, 0);
}

#[test]
fn a_switch_reads_the_header_of_a_ledger_written_since() {
    let folder = folder();
    let (_first, _) = opened(&folder, "m_open");
    // A follow-up written since: its header says what it continues, and the switch must find it to show the chain.
    folder.write("m_open_next", &ledger(&[header("m_open_next", Some("m_open")), finished(1)]), false);
    let (second, snapshot) = opened(&folder, "m_open");
    assert_eq!(snapshot.tip, "m_open_next", "the follow-up is the chain's tip");
    assert_eq!(second.heads, 1, "only the new ledger's header is read");
}

#[test]
fn a_ledger_that_grew_keeps_its_header_and_one_written_again_is_read_again() {
    let folder = folder();
    let (_first, _) = opened(&folder, "m_open");
    // m_03 grew (another record appended): its header is the same.
    folder.write("m_03", &ledger(&[header("m_03", None), finished(1), finished(2)]), false);
    // m_05 was written again shorter, now a follow-up of m_open: what its header says changed.
    folder.write("m_05", &ledger(&[header("m_05", Some("m_open"))]), false);
    let (second, snapshot) = opened(&folder, "m_open");
    assert_eq!(second.heads, 1, "the grown ledger's header is kept; the one written shorter is read again");
    assert_eq!(snapshot.tip, "m_05", "what the rewritten header says is what the chain follows");
}

#[test]
fn job225_header_memos_are_bounded_and_removed_files_leave_the_session_cache() {
    let folder = folder();
    let (mut session, _) = opened(&folder, "m_open");
    let path = folder.0.join("m_open.jsonl");
    read_headers::bounded_headers_for_test(&folder.0, &fs::metadata(path).unwrap(), metadata(&header("m_open", None)).unwrap());
    let gone = folder.0.join("m_07.jsonl");
    fs::remove_file(gone).unwrap();
    assert_eq!(session.chain().unwrap().last().unwrap().0, "m_open");
    assert_eq!(session.cached_headers(), OTHERS);
    assert!(!session.headers.contains_key(&folder.0.join("m_07.jsonl")));
}
