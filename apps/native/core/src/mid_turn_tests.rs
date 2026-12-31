//! The run's mailbox for a message given mid-turn: certain answers, one id once, nothing left behind a run's end.
use super::*;

fn mission(tag: &str) -> String {
    format!("mission_mid_{tag}_{}", crate::invariants::unique_nanos())
}

// case: a run that does not take one mid-turn refuses at once
#[test]
fn a_run_that_does_not_take_one_refuses_at_once() {
    let m = mission("acp");
    run_began(&m, false);
    assert_eq!(steer_message(&m, "Hello", "app", "id1"), Given::Refused);
    run_ended(&m);
    assert_eq!(
        steer_message("mission_never", "Hello", "app", "id1"),
        Given::Refused
    );
}

// case: the drive loop's yes is the answer, and the same id is never given twice
#[test]
fn the_loops_yes_is_the_answer_and_one_id_is_given_once() {
    let m = mission("yes");
    run_began(&m, true);
    let loop_side = {
        let m = m.clone();
        std::thread::spawn(move || {
            loop {
                let (offered, _) = take_for(&m);
                if let Some(one) = offered.into_iter().next() {
                    assert_eq!(one.text, "Stop at 100.");
                    one.answer(true);
                    return;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        })
    };
    assert_eq!(
        steer_message(&m, "Stop at 100.", "person", "id1"),
        Given::Steered
    );
    loop_side.join().unwrap();
    assert_eq!(
        steer_message(&m, "Stop at 100.", "person", "id1"),
        Given::Already
    );
    run_ended(&m);
}

// case: a message the loop never reached is taken back and refused, so it can be queued safely
#[test]
fn a_message_the_loop_never_reached_is_taken_back() {
    let m = mission("unreached");
    run_began(&m, true);
    assert_eq!(steer_message(&m, "Hello", "app", "id1"), Given::Refused);
    // Taken back: nothing waits for the loop, and the id may be offered again.
    assert!(take_for(&m).0.is_empty());
    run_ended(&m);
}

// case: a run that ends with a message waiting answers it no
#[test]
fn a_run_that_ends_answers_what_waits_no() {
    let m = mission("ended");
    run_began(&m, true);
    let started = std::time::Instant::now();
    assert_eq!(
        steer_message_after_offer(&m, "Hello", "app", "id1", || run_ended(&m)),
        Given::Refused
    );
    assert!(
        started.elapsed() < Duration::from_millis(2_500),
        "run_ended should wake waiting offers promptly rather than waiting for REACH_WAIT ({:?})",
        started.elapsed()
    );
    assert!(take_for(&m).0.is_empty());
}

// case: the records say who sent what, under the id
#[test]
fn the_records_say_who_sent_what() {
    let given = steered_payload("Stop at 100.", "person", "id1");
    assert_eq!(given["code"], STEERED_CODE);
    assert_eq!(given["said"], "Stop at 100.");
    assert_eq!(given["from"], "person");
    assert_eq!(given["terminal"], false);
    assert!(steered_before(
        &[json!({"type": "adapter.diagnostic", "payload": given})],
        "id1"
    ));
    let queued = queued_payload("Then the docs.", "id2", 2);
    assert_eq!(
        (queued["code"].as_str(), queued["position"].as_u64()),
        (Some(QUEUED_CODE), Some(2))
    );
}
