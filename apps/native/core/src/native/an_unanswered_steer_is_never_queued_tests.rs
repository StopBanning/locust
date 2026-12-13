//! Review 13 Dec (E1): the drive loop hands a message offered mid-turn to the runtime (`give_offered`). One the runtime
//! asked about and heard nothing back on in time may still be taken, so its caller hears unknown, never no: a no puts a
//! person's message back in the queue, and one taken late would then be sent twice.
use super::*;
use crate::mid_turn::{Given, run_began, run_ended, steer_message, take_for};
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
    let caller = {
        let mission = mission.clone();
        std::thread::spawn(move || steer_message(&mission, "Stop at 100.", "person", "steer_1"))
    };
    let mut records = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(2);
    let answers = loop {
        let (offered, _) = take_for(&mission);
        if !offered.is_empty() {
            break give_offered(&mut Answers(steer), offered, &mut records);
        }
        assert!(Instant::now() < deadline, "the message reached the loop");
        std::thread::sleep(Duration::from_millis(5));
    };
    for (one, taken) in answers {
        one.answer(taken);
    }
    (caller.join().unwrap(), records, mission)
}

#[test]
fn a_message_the_runtime_heard_nothing_back_on_is_said_as_unknown_never_refused() {
    let (given, records, mission) = heard(Steer::Unanswered, "silent");
    assert_eq!(given, Given::Unknown);
    assert!(records.is_empty(), "nothing is recorded as given");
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
