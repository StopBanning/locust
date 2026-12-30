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
    let mut already_ready = Script(vec![said("Already here."), None].into());
    let ready = already_ready.ready_event().unwrap().expect("a queued event must be delivered");
    assert_eq!(ready.payload["text"], "Already here.");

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

thread_local! {
    static AFTER_TERMINAL_APPROVAL_FLUSH: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        std::cell::RefCell::new(None);
    static AFTER_CLOSING_APPROVAL_ADMISSION: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        std::cell::RefCell::new(None);
}

pub(super) fn after_terminal_approval_flush() {
    let hook = AFTER_TERMINAL_APPROVAL_FLUSH.with(|slot| slot.borrow_mut().take());
    if let Some(hook) = hook {
        hook();
    }
}

pub(super) fn after_closing_approval_admission() {
    let hook = AFTER_CLOSING_APPROVAL_ADMISSION.with(|slot| slot.borrow_mut().take());
    if let Some(hook) = hook {
        hook();
    }
}

/// A real pending browser request, with a barrier after the channel inserted the card.
fn browser_card(channel: &Arc<Channel>, mission: &str, title: &str) -> (crate::approval::Request, std::thread::JoinHandle<Result<bool, String>>) {
    let (ready, registered) = std::sync::mpsc::channel();
    let asker = {
        let mission = mission.to_owned();
        let ch = channel.clone();
        let title = title.to_owned();
        std::thread::spawn(move || {
            let checks = std::cell::Cell::new(0);
            ch.ask_browser(&mission, &title, "queued browser action", &|| {
                let n = checks.get();
                checks.set(n + 1);
                // ask_by_run checks once before its insert; wait_answer checks again after it.
                if n == 1 {
                    ready.send(()).unwrap();
                }
                false
            })
        })
    };
    registered.recv_timeout(crate::load_waits::UNDER_LOAD).unwrap();
    let card = channel.waiting_for_mission(mission).into_iter().find(|r| r.summary == title).unwrap();
    (card, asker)
}

#[test]
fn an_answer_admitted_after_the_terminal_flush_is_written_before_release() {
    let root = std::env::temp_dir().join(format!("locust-approval-end-{}", crate::invariants::unique_nanos()));
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let store = Store::new(root.join("native"), root.join("electron")).unwrap();
    let mission = format!("mission_answer_end_{}", crate::invariants::unique_nanos());
    let mut writer = LedgerWriter::create_runtime_with(
        &store, &mission, "Open the document.", "haiku", "claude", "claude", &[], None, &json!({}),
    ).unwrap();
    let channel = Channel::new();
    let (card, asker) = browser_card(&channel, &mission, "Open the document");
    let accepted = channel.clone();
    let accepted_id = card.approval_id.clone();
    AFTER_TERMINAL_APPROVAL_FLUSH.with(|slot| slot.replace(Some(Box::new(move || {
        accepted.decide(Answer::Decision {
            approval_id: card.approval_id,
            decision: Decision::ApproveOnce,
            reason: None,
        }).unwrap();
    }))));
    drive_runtime(&mut Script(vec![ended()].into()), &mut writer,
        &Arc::new(AtomicBool::new(false)), &mut None, &channel, &mission, &store);
    assert!(asker.join().unwrap().unwrap(), "the pending browser call accepted the answer");
    let ledger = std::fs::read_to_string(store.write_path(&mission).unwrap()).unwrap();
    let cards = ledger.lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(|row| row["recordType"] == "mission.approval")
        .collect::<Vec<_>>();
    drop(writer); // the test cleanup follows the actual ledger writer release
    std::fs::remove_dir_all(root).unwrap();
    assert_eq!(cards.len(), 1, "accepted decision lost between final flush and release");
    assert_eq!(cards[0]["approval"]["approvalId"], accepted_id);
    assert_eq!(cards[0]["approval"]["answer"], "allowed");
    assert!(channel.take_recorded_for(&mission).is_empty(), "no accepted cards may remain once the run is closed");
}

#[test]
fn closing_a_turn_refuses_unanswered_cards_without_draining_other_missions() {
    let root = std::env::temp_dir().join(format!("locust-approval-close-{}", crate::invariants::unique_nanos()));
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let store = Store::new(root.join("native"), root.join("electron")).unwrap();
    let mission = format!("mission_close_{}", crate::invariants::unique_nanos());
    let mut writer = LedgerWriter::create_runtime_with(
        &store, &mission, "Open the document.", "haiku", "claude", "claude", &[], None, &json!({}),
    ).unwrap();
    let channel = Channel::new();
    let (card, asker) = browser_card(&channel, &mission, "Open the document");
    let (other_card, other_asker) = browser_card(&channel, "other_mission", "Look at the other document");
    let other_record = channel.decide(Answer::Decision {
        approval_id: other_card.approval_id,
        decision: Decision::ApproveOnce,
        reason: None,
    }).unwrap();
    assert!(other_asker.join().unwrap().unwrap());
    // A decision arriving at the boundary of closing and draining must already be refused, even if the drain is empty.
    let deciding = channel.clone();
    let (tried, result) = std::sync::mpsc::channel();
    AFTER_CLOSING_APPROVAL_ADMISSION.with(|slot| slot.replace(Some(Box::new(move || {
        tried.send(deciding.decide(Answer::Decision {
            approval_id: card.approval_id,
            decision: Decision::ApproveOnce,
            reason: None,
        })).unwrap();
    }))));
    release_and_flush_approvals(&mut writer, &channel, &mission);
    channel.release(&mission); // also let a planted missing-release break's waiter return
    assert!(!asker.join().unwrap().unwrap());
    assert!(result.try_recv().unwrap().is_err(), "a decision after release must not be admitted");
    let other = channel.take_recorded_for("other_mission");
    assert_eq!(other.len(), 1);
    assert_eq!(other[0].approval_id, other_record.approval_id);
    let ledger = std::fs::read_to_string(store.write_path(&mission).unwrap()).unwrap();
    assert!(!ledger.lines().map(|line| serde_json::from_str::<Value>(line).unwrap()).any(|row| row["recordType"] == "mission.approval"));
    drop(writer); // the test cleanup follows the actual ledger writer release
    std::fs::remove_dir_all(root).unwrap();
}
