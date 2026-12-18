//! What a switch does (round 34, Colin's ask 30: "switching conversations, there's like a hitching or loading"),
//! counted as the reads it asks, never timed. Opening a conversation from the sidebar reads that conversation. Before
//! round 34 its first read also counted as a new turn (the tip went from none to the conversation's own), so every
//! cold switch read the whole list again, rescanned every record in both folders for the model chip's usage, and
//! reloaded the rooms: the hitch right after the thread drew.
use super::*;
use std::sync::mpsc;

/// The conversations in Electron's folder; the list the window shows has all of them.
const IDS: [&str; 4] = ["m_first", "m_second", "m_third", "m_fourth"];

struct Seeded {
    root: PathBuf,
    _engine: native::hooks::Guard,
    state: State,
    read: mpsc::Receiver<()>,
}

impl Drop for Seeded {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.root); }
}

fn row(id: &str) -> ConversationRow {
    ConversationRow { id: id.into(), title: format!("Made-up {id}"), teammate: "Claude Code".into(),
        started_by: "ledger".into(), state: "completed".into(), updated: "2026-12-07T10:00:00.000Z".into() }
}

/// `IDS` on disk, each a finished turn with a question and an answer; `listed` of them in the window's list.
fn seeded(listed: &[&str]) -> Seeded {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!("locust-switch-work-{}-{}", std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)));
    let dir = root.join("electron/mission-ledger");
    std::fs::create_dir_all(&dir).unwrap();
    for (at, id) in IDS.iter().enumerate() {
        let when = format!("2026-12-07T10:0{at}:00.000Z");
        let lines = [
            serde_json::json!({"schemaVersion":27,"recordType":"mission.created","metadata":{
                "missionId":id,"prompt":format!("Question {at}"),"runtime":"claude","model":"claude","createdAt":when,"sandbox":"read-only"}}),
            serde_json::json!({"schemaVersion":27,"recordType":"mission.event",
                "event":{"sequence":1,"type":"agent.message","occurredAt":when,"payload":{"text":format!("Answer {at}")}}}),
            serde_json::json!({"schemaVersion":27,"recordType":"mission.event",
                "event":{"sequence":2,"type":"run.completed","occurredAt":when,"payload":{}}}),
        ];
        std::fs::write(dir.join(format!("{id}.jsonl")), lines.map(|line| format!("{line}\n")).concat()).unwrap();
    }
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let engine = native::hooks::install(store.clone(), None);
    let mut state = State::default();
    state.data = Some(store);
    state.recent = listed.iter().map(|id| row(id)).collect();
    for id in IDS {
        state.ledger_summaries.insert(id.into(), ledger::Summary { mission_id: id.into(), title: format!("Made-up {id}"), ..Default::default() });
    }
    let (send, read) = mpsc::channel();
    state.ledger_job.set_waker(Arc::new(move || { let _ = send.send(()); }));
    Seeded { root, _engine: engine, state, read }
}

/// The open conversation's next read, landed by the window's own tick.
fn land_read(f: &mut Seeded, now: f64) {
    let mut tx = Tx::default();
    ledger_tick(&mut f.state, now, &mut tx);
    // Not `is_pending()` here: a release build reads these small files before the next line runs, and a landed answer
    // is no longer pending (Linux CI, 8 Dec). The waker fires only for a read this tick asked, so it proves the ask.
    f.read.recv_timeout(Duration::from_secs(60)).expect("the conversation was read");
    ledger_tick(&mut f.state, now, &mut tx);
    assert!(!f.state.ledger_job.is_pending(), "the read landed");
}

/// What the window asked besides the conversation since it was last asked: the whole list, the usage scan over every
/// record, the rooms. A read is asked when it is still running or its answer waits to be taken (and is taken here).
fn other_reads(s: &State) -> Vec<&'static str> {
    [
        ("list", s.recents.is_pending() || s.recents.take().is_some()),
        ("usage", s.usage_readings_job.is_pending() || s.usage_readings_job.take().is_some()),
        ("rooms", s.rooms.load_job.is_pending() || s.rooms.load_job.take().is_some()),
    ]
    .into_iter().filter_map(|(read, asked)| asked.then_some(read)).collect()
}

fn shown(s: &State) -> Option<(&str, bool, usize)> {
    s.ledger.as_ref().map(|pane| (pane.conversation.conversation_id.as_deref().unwrap_or(""), pane.loading, pane.items.len()))
}

#[test]
fn a_switch_reads_the_conversation_and_nothing_else() {
    let mut f = seeded(&IDS);
    let mut tx = Tx::default();
    open_recent(&mut f.state, row("m_second"), &mut tx);
    assert_eq!(other_reads(&f.state), Vec::<&str>::new(), "the press itself reads nothing else");
    land_read(&mut f, 1.0);
    let (id, loading, items) = shown(&f.state).expect("the conversation is open");
    assert_eq!((id, loading), ("m_second", false), "the conversation is read and drawn");
    assert!(items > 0, "its thread is on screen");
    assert_eq!(f.state.ledger.as_ref().unwrap().snapshot.tip, "m_second");
    assert_eq!(other_reads(&f.state), Vec::<&str>::new(),
        "its first read is not a new turn: the list already lists it, so nothing else is read");
}

#[test]
fn switching_back_and_forth_reads_only_the_conversations() {
    let mut f = seeded(&IDS);
    let mut tx = Tx::default();
    for (at, id) in ["m_first", "m_fourth", "m_third"].into_iter().enumerate() {
        open_recent(&mut f.state, row(id), &mut tx);
        land_read(&mut f, 1.0 + at as f64);
        assert_eq!(shown(&f.state).map(|(id, loading, _)| (id, loading)), Some((id, false)));
        assert_eq!(other_reads(&f.state), Vec::<&str>::new(), "switch {at} to {id} read only {id}");
    }
}

#[test]
fn a_new_turn_in_the_open_conversation_still_reads_the_list() {
    let mut f = seeded(&IDS);
    let mut tx = Tx::default();
    open_recent(&mut f.state, row("m_third"), &mut tx);
    land_read(&mut f, 1.0);
    // The thread drawn ends at an earlier turn: the record's tip is a turn the thread had not shown yet.
    let pane = f.state.ledger.as_mut().unwrap();
    pane.snapshot.tip = "m_earlier".into();
    pane.due = 0.0;
    land_read(&mut f, 2.0);
    assert_eq!(f.state.ledger.as_ref().unwrap().snapshot.tip, "m_third");
    assert_eq!(other_reads(&f.state), ["list", "usage", "rooms"], "a turn the thread had not shown is read into the list");
}

#[test]
fn a_conversation_the_list_has_not_read_yet_is_read_into_it_on_its_first_read() {
    // A first send's conversation, or one written since the list was read: the list does not list it yet.
    let mut f = seeded(&["m_first", "m_second", "m_third"]);
    let mut tx = Tx::default();
    open_recent(&mut f.state, row("m_fourth"), &mut tx);
    land_read(&mut f, 1.0);
    assert_eq!(shown(&f.state).map(|(id, loading, _)| (id, loading)), Some(("m_fourth", false)));
    assert_eq!(other_reads(&f.state), ["list", "usage", "rooms"], "the list reads the conversation it lacks");
}

// case: App.tsx openLedgerRow — the opened conversation's first read replaces "Loading conversation…" in one render,
// with no fade of the loading words over the thread (seen 18 Dec on exec 3cd29e85e)
#[test]
fn the_first_read_of_an_opened_conversation_lands_at_once() {
    let mut f = seeded(&IDS);
    open_recent(&mut f.state, row("m_second"), &mut Tx::default());
    assert_eq!(shown(&f.state).map(|(_, loading, _)| loading), Some(true), "opened, still loading");
    ledger_tick(&mut f.state, 1.0, &mut Tx::default());
    f.read.recv_timeout(Duration::from_secs(60)).expect("the conversation was read");
    let mut landing = Tx::default();
    ledger_tick(&mut f.state, 1.0, &mut landing);
    assert_eq!(shown(&f.state).map(|(_, loading, _)| loading), Some(false), "the read landed");
    assert!(landing.settles(), "the thread faded in over the loading words instead of replacing them");
}
