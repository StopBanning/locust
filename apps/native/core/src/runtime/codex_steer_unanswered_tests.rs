//! Review 13 Dec (E1): a steer Codex's app-server does not answer within its wait may still be taken at the turn's next
//! step, so it is said as unanswered, never as no (a no puts the message back in the queue, and one taken late would
//! then be sent twice). Its late answer is the reply to a request Locust made, never said as an unknown one.
use super::codex_stand_in::*;
use super::*;

/// A running turn on the stand-in, whose `turn/steer` takes `steer`'s steps; from then on a request waits `within`.
fn running(steer: Value, within: Duration) -> (Codex, Told) {
    let (mut codex, told) = stand_in(json!({"turn/start": [{"result": {"turn": {"id": "turn_1"}}}], "turn/steer": steer}));
    codex.start(&turn_in(Mode::AcceptEdits)).unwrap();
    codex.answer_within = within;
    (codex, told)
}

/// Short, so a steer that is never answered in time is known as one quickly.
const SHORT: Duration = Duration::from_millis(300);

#[test]
fn a_steer_the_server_does_not_answer_in_time_is_unanswered_not_refused() {
    let (mut codex, told) = running(json!([{"silent": true}]), SHORT);
    assert_eq!(codex.steer_outcome("Stop at 100."), Steer::Unanswered);
    assert_eq!(told.params_of("turn/steer").unwrap()["input"][0]["text"], "Stop at 100.", "it was asked");
}

#[test]
fn a_steer_the_server_refuses_is_still_refused_and_one_it_takes_still_taken() {
    // An answer that comes is waited for as the app waits for one, so a busy machine never makes it no answer.
    let (mut codex, _told) = running(json!([{"error": "no active turn"}]), STEER_ANSWER_WITHIN);
    assert_eq!(codex.steer_outcome("late"), Steer::Refused);
    let (mut codex, _told) = running(json!([{"result": {"turnId": "turn_1"}}]), STEER_ANSWER_WITHIN);
    assert_eq!(codex.steer_outcome("in time"), Steer::Taken);
}

#[test]
fn its_late_answer_is_not_said_as_an_unknown_response() {
    let (mut codex, _told) = running(json!([
        {"sleep": 0.8},
        {"result": {"turnId": "turn_1"}},
        {"send": {"jsonrpc": "2.0", "method": "turn/completed", "params": {"threadId": "thread_9", "turn": {"id": "turn_1", "status": "completed"}}}},
    ]), SHORT);
    assert_eq!(codex.steer_outcome("Stop at 100."), Steer::Unanswered);
    let events = to_the_end(&mut codex);
    assert_eq!(events.last().unwrap().kind, "run.completed");
    let unknown = events.iter().filter(|e| e.payload.to_string().contains(UNKNOWN_RESPONSE)).count();
    assert_eq!(unknown, 0, "{:?}", kinds(&events));
}
