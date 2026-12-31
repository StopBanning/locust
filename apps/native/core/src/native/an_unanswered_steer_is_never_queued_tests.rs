//! Review 13 Dec (E1): the drive loop hands a message offered mid-turn to the runtime (`give_offered`). One the runtime
//! asked about and heard nothing back on in time may still be taken, so its caller hears unknown, never no: a no puts a
//! person's message back in the queue, and one taken late would then be sent twice.
use super::*;
use crate::mid_turn::{Given, steer_message};
use crate::runtime::{Event, Steer};

/// A running turn whose runtime answers every steer the same way.
struct Answers {
    steer: Steer,
    events: std::sync::mpsc::Receiver<Event>,
}
impl Runtime for Answers {
    fn start(&mut self, _turn: &crate::runtime::Turn) -> io::Result<()> {
        Ok(())
    }
    fn next_event(&mut self) -> io::Result<Option<Event>> {
        match self.events.recv_timeout(Duration::from_millis(5)) {
            Ok(ev) => Ok(Some(ev)),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Ok(None),
        }
    }
    fn stop(&mut self) -> io::Result<()> {
        Ok(())
    }
    fn steers_mid_turn(&self) -> bool {
        true
    }
    fn steer_outcome(&mut self, _text: &str) -> Steer {
        self.steer
    }
}

/// A live turn driven by the real `drive_runtime_with` loop.
struct LiveSteer {
    _temp: Temp,
    path: PathBuf,
    mission: String,
    events_tx: Option<std::sync::mpsc::Sender<Event>>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl LiveSteer {
    fn finish(mut self) -> Vec<Event> {
        if let Some(tx) = self.events_tx.take() {
            let _ = tx.send(Event { kind: "run.completed".into(), payload: json!({}), thread: None });
        }
        if let Some(handle) = self.handle.take() {
            handle.join().unwrap();
        }
        records(&self.path)
            .into_iter()
            .filter_map(|r| r.get("event").cloned())
            .filter(|e| e["type"] != "run.completed")
            .map(|e| Event {
                kind: e["type"].as_str().unwrap_or_default().to_owned(),
                payload: e["payload"].clone(),
                thread: None,
            })
            .collect()
    }
}

impl Drop for LiveSteer {
    fn drop(&mut self) {
        if let Some(tx) = self.events_tx.take() {
            let _ = tx.send(Event { kind: "run.completed".into(), payload: json!({}), thread: None });
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// What a caller of `steer_message` hears when the real drive loop hands its message to a runtime that answers `steer`.
fn heard(steer: Steer, tag: &str) -> (Given, LiveSteer) {
    let temp = Temp::new();
    let store = temp.store();
    let mission = format!("mission_unanswered_{tag}_{}", crate::invariants::unique_nanos());
    let mut writer =
        LedgerWriter::create_runtime(&store, &mission, "Count.", "account-default", "codex", "codex", &[], None).unwrap();
    let path = writer.path.clone();
    let (events_tx, events_rx) = std::sync::mpsc::channel();
    let mission_for_thread = mission.clone();
    let handle = std::thread::spawn(move || {
        let mut runtime = Answers { steer, events: events_rx };
        let flag = Arc::new(AtomicBool::new(false));
        let mut registered = Some(Registered(Vec::new(), None, None));
        let pipe = Pipe { max_waiting: MAX_WAITING_EVENTS, before_append: &|_| {} };
        drive_runtime_with(&mut runtime, &mut writer, &flag, &mut registered, &Channel::new(), &mission_for_thread, &store, pipe);
    });
    wait("the drive loop to begin", || crate::mid_turn::running(&mission));
    let given = steer_message(&mission, "Stop at 100.", "person", "steer_1");
    (given, LiveSteer { _temp: temp, path, mission, events_tx: Some(events_tx), handle: Some(handle) })
}

#[test]
fn a_message_the_runtime_heard_nothing_back_on_is_said_as_unknown_never_refused() {
    let (given, live) = heard(Steer::Unanswered, "silent");
    assert_eq!(given, Given::Unknown);
    // Never offered again blind: the same message id is not handed over a second time.
    assert_eq!(steer_message(&live.mission, "Stop at 100.", "person", "steer_1"), Given::Already);
    let records = live.finish();
    // Never recorded as given: its receipt says it was asked of the turn with no answer, so no reader queues it too.
    assert_eq!(records.len(), 1, "one receipt");
    let receipt = &records[0].payload;
    assert_eq!(records[0].kind, "adapter.diagnostic");
    assert_eq!(receipt["code"], crate::mid_turn::UNCONFIRMED_CODE);
    assert_ne!(receipt["code"], crate::mid_turn::STEERED_CODE);
    assert_eq!((receipt["messageId"].as_str(), receipt["said"].as_str()), (Some("steer_1"), Some("Stop at 100.")));
    let events = vec![json!({"type": "adapter.diagnostic", "payload": receipt})];
    assert!(crate::mid_turn::unconfirmed_before(&events, "steer_1"));
    assert!(!crate::mid_turn::steered_before(&events, "steer_1"));
    assert!(!crate::mid_turn::unconfirmed_before(&events, "steer_2"), "only its own message");
}

#[test]
fn a_taken_or_refused_message_is_answered_as_before() {
    let (given, live) = heard(Steer::Taken, "taken");
    let records = live.finish();
    assert_eq!((given, records.len()), (Given::Steered, 1));
    let (given, live) = heard(Steer::Refused, "refused");
    let records = live.finish();
    assert_eq!((given, records.len()), (Given::Refused, 0));
}

#[test]
fn its_receipt_is_said_in_the_thread_where_it_was_given_never_as_taken() {
    let at = |sequence: u64, kind: &str, payload: Value| {
        json!({"schemaVersion": 27, "recordType": "mission.event", "event": {
            "sequence": sequence, "occurredAt": "2026-12-13T00:00:00.000Z", "type": kind, "sourceAdapter": "codex", "payload": payload
        }})
    };
    let mut t = crate::ledger::Transcript::default();
    t.apply(vec![
        at(1, "run.started", json!({"runtimeThreadId": "t1", "evidence": {"redacted": true}})),
        at(2, "adapter.diagnostic", crate::mid_turn::unconfirmed_payload("Stop at 100.", "person", "steer_1")),
    ]);
    let notes: Vec<&String> = t
        .items
        .iter()
        .filter_map(|item| match item {
            crate::ledger::Item::Note { text, .. } => Some(text),
            _ => None,
        })
        .collect();
    assert_eq!(notes.len(), 1, "{:?}", t.items);
    assert!(notes[0].starts_with("You sent this while it was working;"), "{}", notes[0]);
    assert!(notes[0].contains("did not say in time whether it took it"), "{}", notes[0]);
    assert!(notes[0].ends_with("\"Stop at 100.\""), "{}", notes[0]);
    assert!(!t.items.iter().any(|item| matches!(item, crate::ledger::Item::SaidMidTurn { .. })), "never shown as taken");
}
