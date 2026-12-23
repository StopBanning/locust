//! Review 13 Dec (E1): the drive loop hands a message offered mid-turn to the runtime (`give_offered`). One the runtime
//! asked about and heard nothing back on in time may still be taken, so its caller hears unknown, never no: a no puts a
//! person's message back in the queue, and one taken late would then be sent twice.
use super::*;
use crate::mid_turn::{Given, run_began, run_ended, steer_message, steer_message_after_offer, take_for};
use crate::runtime::{Event, Steer};

/// A running turn whose runtime answers every steer the same way.
struct Answers(Steer);
impl Runtime for Answers {
    fn start(&mut self, _turn: &crate::runtime::Turn) -> io::Result<()> {
        Ok(())
    }
    fn next_event(&mut self) -> io::Result<Option<Event>> {
        Ok(None)
    }
    fn stop(&mut self) -> io::Result<()> {
        Ok(())
    }
    fn steer_outcome(&mut self, _text: &str) -> Steer {
        self.0
    }
}

/// What a caller of `steer_message` hears when the drive loop hands its message to a runtime that answers `steer`, the
/// records the loop keeps, and the mission (still running: the test ends it).
fn heard(steer: Steer, tag: &str) -> (Given, Vec<Event>, String) {
    let mission = format!("mission_unanswered_{tag}_{}", crate::invariants::unique_nanos());
    run_began(&mission, true);
    let (offered_tx, offered_rx) = std::sync::mpsc::channel();
    let (taken_tx, taken_rx) = std::sync::mpsc::channel();
    let caller = {
        let mission = mission.clone();
        std::thread::spawn(move || {
            steer_message_after_offer(&mission, "Stop at 100.", "person", "steer_1", || {
                offered_tx.send(()).unwrap();
                taken_rx.recv_timeout(Duration::from_secs(30)).expect("the drive loop took the offered message");
            })
        })
    };
    offered_rx.recv_timeout(Duration::from_secs(30)).expect("the message reached the loop");
    let mut records = Vec::new();
    let (offered, _) = take_for(&mission);
    assert!(!offered.is_empty(), "the message reached the loop");
    let answers = give_offered(&mut Answers(steer), offered, &mut records);
    for (one, taken) in answers {
        if let Some(taken) = taken {
            one.answer(taken);
        }
    }
    taken_tx.send(()).unwrap();
    (caller.join().unwrap(), records, mission)
}

#[test]
fn a_message_the_runtime_heard_nothing_back_on_is_said_as_unknown_never_refused() {
    let (given, records, mission) = heard(Steer::Unanswered, "silent");
    assert_eq!(given, Given::Unknown);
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
    // Never offered again blind: the same message id is not handed over a second time.
    assert_eq!(steer_message(&mission, "Stop at 100.", "person", "steer_1"), Given::Already);
    run_ended(&mission);
}

#[test]
fn a_taken_or_refused_message_is_answered_as_before() {
    let (given, records, mission) = heard(Steer::Taken, "taken");
    assert_eq!((given, records.len()), (Given::Steered, 1));
    run_ended(&mission);
    let (given, records, mission) = heard(Steer::Refused, "refused");
    assert_eq!((given, records.len()), (Given::Refused, 0));
    run_ended(&mission);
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
