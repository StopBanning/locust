//! Switching back to a conversation draws it at once (Colin, 6 Dec 2026: "with switching conversations, there's like a
//! hitching or loading conversation with the Rust version"). Every switch used to start a new reader with no items,
//! so the thread said "Loading conversation…" while the whole record was read again: about 90 ms for a 165 KB record and
//! 180 ms for a 4.7 MB one on the headless bench (head 31eabd4be).
//!
//! Electron reads a conversation once: `openMission` (App.tsx:7546) shows a run it has already drawn straight from
//! `runs`, and only a conversation it has not read goes through `readTurnsOf`. Here the conversation being left is
//! parked with its items and its reader (`park_ledger`), and opening it again takes it back out (`unpark_ledger`).
use super::*;
use std::path::PathBuf;

struct Dirs(PathBuf);
impl Drop for Dirs {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn window() -> (Dirs, native::hooks::Guard, State) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!("locust-parked-{}-{}", std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let hook = native::hooks::install(store.clone(), None);
    let mut s = State::default();
    s.data = Some(store);
    (Dirs(root), hook, s)
}

fn mate(folder: Option<&str>) -> Teammate {
    Teammate { id: "tm_wren".into(), name: "Wren".into(), role: "Code & Migrations".into(), runtime: Some("claude".into()), model: None,
        account: None, busy: false, runs_in: "ask".into(), folder: folder.map(str::to_owned) }
}

fn open(s: &mut State, id: &str, folder: Option<&str>) {
    begin_ledger(s, id.into(), format!("{id}'s question"), mate(folder), None, &mut Tx::default());
}

/// As the reader's first answer leaves the pane: the thread read, nothing loading.
fn read(s: &mut State, words: &str) {
    let pane = s.ledger.as_mut().expect("an open conversation");
    pane.items = vec![ledger::Item::User(words.into())];
    pane.loading = false;
}

fn shown(s: &State) -> (Option<&str>, bool, Vec<ledger::Item>) {
    let pane = s.ledger.as_ref().expect("an open conversation");
    (pane.conversation.conversation_id.as_deref(), pane.loading, pane.items.clone())
}

#[test]
fn a_conversation_switched_away_from_and_back_to_is_drawn_at_once_not_loaded_again() {
    let (_dirs, _hook, mut s) = window();
    open(&mut s, "m_a", None);
    assert!(shown(&s).1, "a conversation never read is loading");
    read(&mut s, "Fix the cart");
    open(&mut s, "m_b", None);
    assert_eq!(s.status, "Loading conversation\u{2026}", "the other one was never read");
    open(&mut s, "m_a", None);
    let (id, loading, items) = shown(&s);
    assert_eq!(id, Some("m_a"));
    assert!(!loading, "opened again, it is not loading");
    assert_eq!(items, vec![ledger::Item::User("Fix the cart".into())], "its thread is on screen at once");
    assert_eq!(s.status, "Ready", "a finished conversation says Ready, not Working…");
    assert!(s.parked_ledgers.is_empty(), "the one shown is taken out; the unread one is not kept: {}", s.parked_ledgers.len());
}

#[test]
fn leaving_for_home_keeps_the_conversation_and_its_reader_for_the_way_back() {
    let (dirs, _hook, mut s) = window();
    open(&mut s, "m_a", None);
    read(&mut s, "Fix the cart");
    s.ledger.as_mut().unwrap().worker = Some(ledger::Session::new(dirs.0.join("electron/mission-ledger"), "m_a".into()));
    leave_ledger(&mut s);
    assert!(s.ledger.is_none());
    assert_eq!(s.parked_ledgers.len(), 1);
    assert!(s.parked_ledgers[0].worker.is_some(), "its reader is kept, so the way back reads only what is new");
    open(&mut s, "m_a", None);
    assert_eq!(shown(&s).2, vec![ledger::Item::User("Fix the cart".into())]);
    assert!(s.ledger.as_ref().unwrap().worker.is_some());
}

#[test]
fn at_most_twenty_conversations_are_kept_and_the_oldest_goes_first() {
    let (_dirs, _hook, mut s) = window();
    for n in 0..22 {
        open(&mut s, &format!("m_{n}"), None);
        read(&mut s, &format!("question {n}"));
    }
    open(&mut s, "m_last", None);
    let kept: Vec<_> = s.parked_ledgers.iter().filter_map(|p| p.conversation.conversation_id.clone()).collect();
    assert_eq!(kept, (2..22).map(|n| format!("m_{n}")).collect::<Vec<_>>());
    open(&mut s, "m_0", None);
    assert!(shown(&s).1, "a conversation no longer kept is read again");
}

#[test]
fn a_conversation_kept_for_another_folder_is_read_again() {
    let (_dirs, _hook, mut s) = window();
    open(&mut s, "m_a", Some("/projects/shop"));
    read(&mut s, "Fix the cart");
    open(&mut s, "m_b", None);
    open(&mut s, "m_a", Some("/projects/blog"));
    let (_, loading, items) = shown(&s);
    assert!(loading && items.is_empty(), "its reader was set up for the other folder");
}

#[test]
fn a_deleted_conversation_is_not_kept() {
    let (_dirs, _hook, mut s) = window();
    let store = s.data.clone().unwrap();
    let dir = store.ledger_dir().unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("m_a.jsonl"), "{}\n").unwrap();
    open(&mut s, "m_a", None);
    read(&mut s, "Fix the cart");
    open(&mut s, "m_b", None);
    assert_eq!(s.parked_ledgers.len(), 1);
    sidebar::delete_conversation(&mut s, &store, &["m_a".into()]).expect("moved to the Trash");
    assert!(s.parked_ledgers.is_empty(), "a deleted conversation never comes back from memory");
}

fn listed(s: &mut State, id: &str) -> ConversationRow {
    let at = "2026-12-06T12:00:00Z";
    s.ledger_summaries.insert(id.into(), ledger::Summary {
        mission_id: id.into(), title: format!("Conversation {id}"), runtime: "codex".into(), created_at: at.into(),
        updated: at.into(), started_by_kind: Some("native".into()), ..Default::default()
    });
    ConversationRow { id: id.into(), title: format!("Conversation {id}"), teammate: "Codex".into(),
        started_by: "native".into(), state: "completed".into(), updated: at.into() }
}

#[test]
fn a_sidebar_click_back_to_a_conversation_draws_it_at_once_with_its_reader() {
    // The sidebar's own path (`open_recent`), as Colin switches: A, then B, then A again.
    let (dirs, _hook, mut s) = window();
    let (a, b) = (listed(&mut s, "m_a"), listed(&mut s, "m_b"));
    open_recent(&mut s, a.clone(), &mut Tx::default());
    read(&mut s, "Fix the cart");
    s.ledger.as_mut().unwrap().worker = Some(ledger::Session::new(dirs.0.join("electron/mission-ledger"), "m_a".into()));
    open_recent(&mut s, b, &mut Tx::default());
    assert!(shown(&s).1, "B was never read");
    open_recent(&mut s, a, &mut Tx::default());
    let (id, loading, items) = shown(&s);
    assert_eq!((id, loading), (Some("m_a"), false));
    assert_eq!(items, vec![ledger::Item::User("Fix the cart".into())]);
    assert!(s.ledger.as_ref().unwrap().worker.is_some(), "the reader it had is the one it reads with now");
}

// A conversation kept in memory is drawn at once only when its record is as its reader left it
// (`ledger::Session::changed_on_disk`). When the record changed while it was away (a turn finished, a follow-up was made,
// the file was written again), the thread it had stays on screen and its first poll reads what changed:
// window_drive_tests::the_decision_card_keeps_the_finished_turns_patch_evidence reopens one whose record was written
// again and must show the card the new record asks for.

/// One event line of a record, as the ledger writes it.
fn event(id: &str, seq: u64, kind: &str, payload: serde_json::Value) -> String {
    serde_json::json!({
        "schemaVersion": 27, "recordType": "mission.event", "ledgerSequence": seq + 1, "occurredAt": "2026-12-06T12:00:00.000Z",
        "event": { "id": format!("run_{id}:{seq}"), "runId": format!("run_{id}"), "missionId": id, "sequence": seq,
            "occurredAt": "2026-12-06T12:00:00.000Z", "sourceAdapter": "codex", "type": kind, "payload": payload },
    })
    .to_string()
}

/// A conversation's record as the ledger writes it: its turn started and, when `finished`, ended; `from` makes it a
/// follow-up of that one. The file and its folder were last written long before any reader looks at them.
fn record(dir: &std::path::Path, id: &str, from: Option<&str>, finished: bool) {
    let at = "2026-12-06T12:00:00.000Z";
    let mut meta = serde_json::json!({
        "missionId": id, "runId": format!("run_{id}"), "prompt": format!("{id}'s question"), "runtime": "codex",
        "model": "gpt-test", "requestedRouteId": "codex", "resolvedRouteId": "codex:default", "cliVersion": "0.160.0",
        "workspaceId": "ws_test", "sandbox": "workspace-write", "mode": "approve-each", "executionPolicyVersion": 1,
        "createdAt": at,
    });
    if let Some(from) = from {
        meta["continuesFrom"] = serde_json::json!({ "missionId": from, "reason": "follow-up" });
    }
    let mut lines = vec![
        serde_json::json!({ "schemaVersion": 27, "recordType": "mission.created", "ledgerSequence": 1, "occurredAt": at, "metadata": meta })
            .to_string(),
        event(id, 1, "run.started", serde_json::json!({ "runtimeThreadId": "thread_1" })),
    ];
    if finished {
        lines.push(event(id, 2, "run.completed", serde_json::json!({ "runtimeThreadId": "thread_1" })));
    }
    let path = dir.join(format!("{id}.jsonl"));
    std::fs::write(&path, lines.join("\n") + "\n").unwrap();
    backdate(&path, 0);
    backdate(dir, 0);
}

/// Sets when a file or folder was last changed to a fixed time long ago, `later` seconds on.
fn backdate(path: &std::path::Path, later: u64) {
    let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_790_000_000 + later);
    std::fs::File::open(path).unwrap().set_times(std::fs::FileTimes::new().set_modified(at)).unwrap();
}

fn ledger_folder(dirs: &Dirs) -> PathBuf {
    dirs.0.join("electron/mission-ledger")
}

/// The reader's own poll, as the window's ledger job runs it, and its answer put on screen.
fn poll(s: &mut State) {
    let pane = s.ledger.as_mut().expect("an open conversation");
    let snapshot = pane.worker.as_mut().expect("its reader").poll().expect("the record reads");
    pane.items = snapshot.items.clone();
    pane.snapshot = snapshot;
    pane.loading = false;
}

/// Opens `m_a` from its record (its turn `finished` or not), reads it, and leaves it for `m_b`; gives the thread it showed.
fn read_and_leave(s: &mut State, dirs: &Dirs, finished: bool) -> Vec<ledger::Item> {
    record(&ledger_folder(dirs), "m_a", None, finished);
    open(s, "m_a", None);
    poll(s);
    let thread = shown(s).2;
    assert!(!thread.is_empty(), "the record has a thread");
    open(s, "m_b", None);
    thread
}

#[test]
fn a_kept_conversation_whose_record_is_as_its_reader_left_it_is_drawn_at_once() {
    let (dirs, _hook, mut s) = window();
    let thread = read_and_leave(&mut s, &dirs, true);
    open(&mut s, "m_a", None);
    let (_, loading, items) = shown(&s);
    assert!(!loading, "nothing changed on disk, so nothing is read again");
    assert_eq!(items, thread);
    assert_eq!(s.status, "Ready");
}

#[test]
fn a_kept_conversation_whose_record_grew_while_it_was_away_is_read_again_with_its_thread_on_screen() {
    let (dirs, _hook, mut s) = window();
    // Left while its turn went on; the turn answered and ended while it was away.
    let thread = read_and_leave(&mut s, &dirs, false);
    let done = [
        event("m_a", 2, "message.delta", serde_json::json!({ "itemId": "msg_1", "operation": "append", "text": "Done while you were away.", "final": true })),
        event("m_a", 3, "run.completed", serde_json::json!({ "runtimeThreadId": "thread_1" })),
    ];
    let mut file = std::fs::OpenOptions::new().append(true).open(ledger_folder(&dirs).join("m_a.jsonl")).unwrap();
    std::io::Write::write_all(&mut file, (done.join("\n") + "\n").as_bytes()).unwrap();
    drop(file);
    open(&mut s, "m_a", None);
    let (_, loading, items) = shown(&s);
    assert!(loading, "its record changed: the first poll reads what changed");
    assert_eq!(items, thread, "the thread it had stays on screen meanwhile");
    poll(&mut s);
    let read = shown(&s).2;
    assert!(read.len() > thread.len(), "the poll brings the answer written while it was away: {read:?}");
}

#[test]
fn a_follow_up_made_while_the_conversation_was_away_is_read_on_the_way_back() {
    let (dirs, _hook, mut s) = window();
    let thread = read_and_leave(&mut s, &dirs, true);
    // A follow-up is a new file: the folder it is made in changes (to a time after the reader's scan saw it).
    let folder = ledger_folder(&dirs);
    record(&folder, "m_a2", Some("m_a"), true);
    backdate(&folder, 100);
    open(&mut s, "m_a", None);
    let (_, loading, items) = shown(&s);
    assert!(loading, "a follow-up was made: the first poll reads it");
    assert_eq!(items, thread);
}

#[test]
fn a_kept_conversation_whose_reader_was_lost_is_read_again() {
    let (dirs, _hook, mut s) = window();
    record(&ledger_folder(&dirs), "m_a", None, true);
    open(&mut s, "m_a", None);
    poll(&mut s);
    let thread = shown(&s).2;
    // A poll in flight when the conversation is left takes its reader with it (`leave_ledger` cancels the job).
    s.ledger.as_mut().unwrap().worker = None;
    open(&mut s, "m_b", None);
    open(&mut s, "m_a", None);
    let (_, loading, items) = shown(&s);
    assert!(loading, "a new reader has read nothing yet");
    assert_eq!(items, thread);
    assert!(s.ledger.as_ref().unwrap().worker.is_some());
}

/// The window's own poll, run twice: the first notices what changed, the second starts the read it asked for.
fn window_polls(s: &mut State, now: f64) {
    super::poll(s, now, &mut Tx::default());
    super::poll(s, now + 0.3, &mut Tx::default());
}

// case: Electron's ledger reader re-reads a record it watches when the file changes. A finished conversation left open
// is read again when its record is written after its last read: a relay's "Stopped after 2 automatic replies." lands
// after the last run let go (CI 6 Dec 2026, relay_stops_at_hop_cap_and_exchange_strip_stop_ends_live_run timed out
// with the pane still showing only the first share).
#[test]
fn a_finished_open_conversation_is_read_again_when_its_record_is_written_after_its_last_read() {
    let (dirs, _hook, mut s) = window();
    record(&ledger_folder(&dirs), "m_a", None, true);
    open(&mut s, "m_a", None);
    poll(&mut s);
    s.ledger.as_mut().unwrap().due = f64::INFINITY;
    window_polls(&mut s, 10.0);
    assert!(!s.ledger_job.is_pending(), "a finished conversation whose record is as it was read is not read again");

    let path = ledger_folder(&dirs).join("m_a.jsonl");
    locust_core::ledger_write::append_note_with_level(&path, "info", "host.relay_ended", "Stopped after 2 automatic replies.")
        .unwrap();
    window_polls(&mut s, 20.0);
    assert!(s.ledger_job.is_pending(), "the record changed on disk after its last read, so the open thread reads it again");
}

// case: the idle check costs a stat of the record's files at most once a second (locust-cpu-budget: a window at rest
// does next to nothing): a change made just after a check is read at the next check, not on every poll before it.
#[test]
fn an_idle_open_conversation_checks_its_record_at_most_once_a_second() {
    let (dirs, _hook, mut s) = window();
    record(&ledger_folder(&dirs), "m_a", None, true);
    open(&mut s, "m_a", None);
    poll(&mut s);
    s.ledger.as_mut().unwrap().due = f64::INFINITY;
    super::poll(&mut s, 10.0, &mut Tx::default());
    let path = ledger_folder(&dirs).join("m_a.jsonl");
    locust_core::ledger_write::append_note_with_level(&path, "info", "host.relay_ended", "Stopped after 2 automatic replies.")
        .unwrap();
    for now in [10.3, 10.6, 10.9] {
        super::poll(&mut s, now, &mut Tx::default());
        assert!(!s.ledger_job.is_pending(), "checked again {:.1} s after the last check", now - 10.0);
    }
    window_polls(&mut s, 11.0);
    assert!(s.ledger_job.is_pending(), "the next check, a second on, sees the change and reads it");
}
