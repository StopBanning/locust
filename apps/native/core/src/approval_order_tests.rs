//! speed-3 row 6: a card answered while the words the agent said before asking still wait in the runtime's queue is
//! written after those words (streamed-event-batches.ts), not ahead of them. The scripted runtime below holds those
//! words when the run loop first looks, so the race is certain rather than a matter of timing: the loop used to write
//! the card at the top of its pass, before it took them.
use super::*;
use crate::approval::{Answer, Decision};
use crate::runtime::Event;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// A runtime that already holds its script: each `Some` is an event ready to take, each `None` a moment the agent is
/// quiet. It answers `next_event` and `ready_event` alike, at once.
struct Script(VecDeque<Option<Event>>);

impl Runtime for Script {
    fn start(&mut self, _turn: &Turn) -> io::Result<()> {
        Ok(())
    }
    fn next_event(&mut self) -> io::Result<Option<Event>> {
        Ok(self.0.pop_front().flatten())
    }
    fn stop(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn said(text: &str) -> Option<Event> {
    Some(Event { kind: "message.delta".into(), payload: json!({"itemId": "msg_1", "operation": "append", "text": text, "final": false}), thread: None })
}

/// The run's end, as a runtime ends a run that stopped early.
fn ended() -> Option<Event> {
    Some(crate::runtime::events::Normalizer::default().finish(false, ""))
}

/// A card for `mission`, raised and answered before the run loop looks.
fn answered_card(channel: &Arc<Channel>, mission: &str) {
    let asking = channel.clone();
    let mission_id = mission.to_owned();
    let asked = std::thread::spawn(move || {
        asking.ask_claude("run_order", &mission_id, "write-1", "Write", &json!({"file_path": "/tmp/hello.txt", "content": "hello\n"}), "/tmp", &|| false)
    });
    let deadline = Instant::now() + crate::load_waits::UNDER_LOAD;
    let card = loop {
        if let Some(card) = channel.waiting().into_iter().find(|r| r.mission_id == mission) {
            break card;
        }
        assert!(Instant::now() < deadline, "no card");
        std::thread::sleep(Duration::from_millis(2));
    };
    channel.decide(Answer::Decision { approval_id: card.approval_id, decision: Decision::ApproveOnce, reason: None }).unwrap();
    asked.join().unwrap().unwrap();
}

/// Runs `script` through the run loop with one card already answered, and gives the turn's record: what was said (or
/// "card" for the card's record, or the event's type).
fn run_with_an_answered_card(script: Vec<Option<Event>>) -> Vec<String> {
    let _rules = hooks::no_saved_rules();
    let root = std::env::temp_dir().join(format!("locust-approval-order-{}", crate::invariants::unique_nanos()));
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let store = Store::new(root.join("native"), root.join("electron")).unwrap();
    let mission = format!("mission_order_{}", crate::invariants::unique_nanos());
    let mut writer =
        LedgerWriter::create_runtime_with(&store, &mission, "Write hello.txt.", "haiku", "claude", "claude", &[], None, &json!({})).unwrap();
    let channel = Channel::new();
    answered_card(&channel, &mission);
    let mut runtime = Script(script.into());
    drive_runtime(&mut runtime, &mut writer, &Arc::new(AtomicBool::new(false)), &mut None, &channel, &mission, &store);
    std::fs::read_to_string(store.write_path(&mission).unwrap())
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter_map(|r| {
            if r["recordType"] == "mission.approval" {
                return Some("card".to_owned());
            }
            let kind = r["event"]["type"].as_str()?;
            Some(r["event"]["payload"]["text"].as_str().map_or_else(|| kind.to_owned(), str::to_owned))
        })
        .collect()
}

/// The first row that is, or says, `what`.
fn position(rows: &[String], what: &str) -> usize {
    rows.iter().position(|r| r.contains(what)).unwrap_or_else(|| panic!("no {what:?} in {rows:?}"))
}

#[test]
fn a_card_answered_while_the_words_before_it_still_wait_is_written_after_them() {
    // The words before the card are the runtime's already; the agent is quiet a moment, then says more and ends.
    let rows = run_with_an_answered_card(vec![said("Before"), said(" the write."), None, said(" After the write."), ended()]);
    let (before, more, card, after) =
        (position(&rows, "Before"), position(&rows, " the write."), position(&rows, "card"), position(&rows, " After the write."));
    assert!(before < card && more < card && card < after, "{rows:?}");
}

#[test]
fn a_card_answered_just_before_the_run_ends_stands_ahead_of_its_end() {
    // The run's end comes only after the answer, so the card is written ahead of it, after the words before it.
    let rows = run_with_an_answered_card(vec![said("Before the write."), ended()]);
    let (before, card, end) = (position(&rows, "Before the write."), position(&rows, "card"), position(&rows, "run.failed"));
    assert!(before < card && card < end, "{rows:?}");
}

/// A Claude runtime over an agent that says one line and then nothing.
fn quiet_claude() -> crate::runtime::claude::Claude {
    let mut command = std::process::Command::new("python3");
    command.args([
        "-c",
        r#"import json,sys,time
print(json.dumps({"type":"system","subtype":"init","session_id":"quiet"}),flush=True)
time.sleep(30)
"#,
    ]);
    crate::runtime::claude::Claude::spawn(&mut command).unwrap()
}

#[test]
fn a_runtime_gives_what_it_holds_without_waiting_and_waits_again_after() {
    let mut runtime = quiet_claude();
    // What the agent said reaches the runtime's reader.
    std::thread::sleep(Duration::from_millis(500));
    let start = Instant::now();
    let mut taken = 0;
    while runtime.ready_event().unwrap().is_some() {
        taken += 1;
        assert!(taken < 100, "the runtime kept giving events");
    }
    let took = start.elapsed();
    assert!(took < Duration::from_millis(40), "taking what was ready waited {took:?}");
    // Nothing is ready now: asking again does not wait for the agent either.
    let start = Instant::now();
    assert!(runtime.ready_event().unwrap().is_none());
    let took = start.elapsed();
    assert!(took < Duration::from_millis(40), "a runtime holding nothing waited {took:?}");
    // The run loop's own `next_event` still waits for the agent's next line, as before.
    let start = Instant::now();
    assert!(runtime.next_event().unwrap().is_none());
    let waited = start.elapsed();
    assert!(waited >= Duration::from_millis(45), "next_event waited only {waited:?} after a ready_event");
    let _ = runtime.stop();
}
