//! A MESSAGE GIVEN MID-TURN (Electron's main/mid-turn.ts).
//!
//! A teammate's running turn can be handed another message without stopping it, the way Claude Code and Codex take
//! one typed while they work. Only a runtime that takes it at the turn's NEXT STEP does (`Runtime::steers_mid_turn`:
//! Codex app-server's `turn/steer`, Claude Code's open stream-json input). ACP agents keep a steer for their next prompt
//! once the turn ends, which is the queue's behaviour inside the runtime, so they stay on the queue.
//!
//! The run's own drive loop hands the message over (`drive_runtime` owns the runtime), so a caller leaves it here and
//! waits for the loop's answer. A no is certain: the loop says the runtime refused it, or a message the loop never
//! reached is taken back out before the caller is told no. A runtime that asked and heard nothing back in time leaves
//! the loop no answer to give, and its caller hears unknown; the turn's record keeps a receipt that says so
//! (`unconfirmed_payload`), so no reader of it takes the message for one the turn never reached. A message is never
//! both given and queued.
//!
//! What was given is recorded in the run's own events as a host diagnostic, `host.steered`, the way the host records
//! its other notes; an app's message that waits for the turn to end, as `host.queued_message`. No new record type.

use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

/// The diagnostic code a message given mid-turn is recorded under (mid-turn.ts STEERED_CODE).
pub const STEERED_CODE: &str = "host.steered";
/// The diagnostic code an app's message waiting behind the turn is recorded under (mid-turn.ts QUEUED_CODE).
pub const QUEUED_CODE: &str = "host.queued_message";
/// The diagnostic code a message asked of the running turn, with no answer in time, is recorded under
/// (`unconfirmed_payload`; review 13 Dec, E1).
pub const UNCONFIRMED_CODE: &str = "host.steer_unconfirmed";
/// The most of a message kept in its record; the runtime is given all of it.
const RECORDED_TEXT_LIMIT: usize = 8_000;
/// How long a caller waits for the drive loop to reach the message before taking it back.
const REACH_WAIT: Duration = Duration::from_secs(3);
/// How long a caller waits once the loop has taken it: the runtime's own answer (Codex's `turn/steer` is a request).
const ANSWER_WAIT: Duration = Duration::from_secs(30);

/// What became of a message offered to a running turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Given {
    /// The running turn took it.
    Steered,
    /// This id was given to this run already; nothing was sent again.
    Already,
    /// Nothing was handed over: not running, not a runtime that takes one, or the runtime said no.
    Refused,
    /// The engine may have had it and its answer was lost: reconciled from the run's record by the message id
    /// (`steered_before`), never offered again blind.
    Unknown,
}

impl Given {
    pub fn word(self) -> &'static str {
        match self {
            Given::Steered => "steered",
            Given::Already => "already",
            Given::Refused => "refused",
            Given::Unknown => "unknown",
        }
    }
    pub fn from_word(word: &str) -> Self {
        match word {
            "steered" => Given::Steered,
            "already" => Given::Already,
            "refused" => Given::Refused,
            _ => Given::Unknown,
        }
    }
}

/// One message waiting for the drive loop.
pub struct Offered {
    pub text: String,
    /// "person" or "app".
    pub from: String,
    pub message_id: String,
    reply: Sender<bool>,
}

#[derive(Default)]
struct Runs {
    /// Every run whose drive loop is going.
    running: HashSet<String>,
    /// Runs whose runtime takes a message at its next step.
    mid_turn: HashSet<String>,
    /// What waits for each run's drive loop.
    offered: HashMap<String, Vec<Offered>>,
    /// Message ids each run was given, so a retry is never given twice.
    given: HashMap<String, HashSet<String>>,
    /// Host notes for each run's record, written by its drive loop.
    notes: HashMap<String, Vec<Value>>,
}

static RUNS: Mutex<Option<Runs>> = Mutex::new(None);

fn with<T>(work: impl FnOnce(&mut Runs) -> T) -> T {
    work(crate::invariants::lock(&RUNS).get_or_insert_with(Runs::default))
}

/// A run began: whether it takes a message at its next step. Public for the window's tests, which stand a run up.
pub fn run_began(mission: &str, mid_turn: bool) {
    with(|runs| {
        runs.running.insert(mission.to_owned());
        if mid_turn {
            runs.mid_turn.insert(mission.to_owned());
        }
    });
}

/// A run ended: nothing more is taken, and whatever its loop never reached is answered no -- certainly not given.
pub fn run_ended(mission: &str) {
    let left = with(|runs| {
        runs.running.remove(mission);
        runs.mid_turn.remove(mission);
        runs.given.remove(mission);
        runs.notes.remove(mission);
        runs.offered.remove(mission).unwrap_or_default()
    });
    for offered in left {
        let _ = offered.reply.send(false);
    }
}

/// The runs whose turn takes a message at its next step now: what the window asks before it offers Send now
/// (codex-mission.ts@3dd0bca:439 `steerKindOf` is 'next-step').
pub fn taking() -> Vec<String> {
    let mut missions: Vec<String> = with(|runs| runs.mid_turn.iter().cloned().collect());
    missions.sort();
    missions
}

/// Whether this run's turn takes a message at its next step now.
pub fn takes_mid_turn(mission: &str) -> bool {
    with(|runs| runs.mid_turn.contains(mission))
}

/// For tests: whether this run's drive loop is going.
#[cfg(test)]
pub(crate) fn running(mission: &str) -> bool {
    with(|runs| runs.running.contains(mission))
}

/// For the drive loop: what waits to be handed to this run, and its notes for the record.
pub fn take_for(mission: &str) -> (Vec<Offered>, Vec<Value>) {
    with(|runs| {
        (
            runs.offered.remove(mission).unwrap_or_default(),
            runs.notes.remove(mission).unwrap_or_default(),
        )
    })
}

impl Offered {
    /// The loop's answer: true when the runtime took it.
    pub fn answer(self, taken: bool) {
        let _ = self.reply.send(taken);
    }
}

/// Offer a message to a running turn and wait for its answer (see the module note: the answer is certain).
pub fn steer_message(mission: &str, text: &str, from: &str, message_id: &str) -> Given {
    steer_message_after_offer(mission, text, from, message_id, || {})
}

/// The callback observes the offer after the shared register has been released.
/// Tests can let the drive loop take it before the real caller starts waiting.
pub(crate) fn steer_message_after_offer(
    mission: &str, text: &str, from: &str, message_id: &str, after_offer: impl FnOnce(),
) -> Given {
    if text.trim().is_empty() || message_id.is_empty() {
        return Given::Refused;
    }
    let (reply, answer): (Sender<bool>, Receiver<bool>) = channel();
    let queued = with(|runs| {
        if !runs.mid_turn.contains(mission) {
            return Err(Given::Refused);
        }
        let ids = runs.given.entry(mission.to_owned()).or_default();
        if !ids.insert(message_id.to_owned()) {
            return Err(Given::Already);
        }
        runs.offered
            .entry(mission.to_owned())
            .or_default()
            .push(Offered {
                text: text.to_owned(),
                from: from.to_owned(),
                message_id: message_id.to_owned(),
                reply,
            });
        Ok(())
    });
    if let Err(given) = queued {
        return given;
    }
    after_offer();
    let forget = || {
        with(|runs| {
            if let Some(ids) = runs.given.get_mut(mission) {
                ids.remove(message_id);
            }
        })
    };
    match answer.recv_timeout(REACH_WAIT) {
        Ok(true) => return Given::Steered,
        Ok(false) => {
            forget();
            return Given::Refused;
        }
        Err(_) => {}
    }
    // Not reached yet: taken back if it is still waiting, so it is certainly not given.
    let withdrawn = with(|runs| {
        let Some(list) = runs.offered.get_mut(mission) else {
            return false;
        };
        let before = list.len();
        list.retain(|o| o.message_id != message_id);
        before != list.len()
    });
    if withdrawn {
        forget();
        return Given::Refused;
    }
    // The loop has it: its answer comes once the runtime's does.
    match answer.recv_timeout(ANSWER_WAIT) {
        Ok(true) => Given::Steered,
        Ok(false) => {
            forget();
            Given::Refused
        }
        // The loop holds it and has not answered: it may yet be given, so it is never queued too. Said as unknown.
        Err(_) => Given::Unknown,
    }
}

/// Leave a host note for a running turn's record; dropped if the run has ended.
pub fn note_in_run(mission: &str, payload: Value) -> bool {
    with(|runs| {
        if !runs.running.contains(mission) {
            return false;
        }
        runs.notes
            .entry(mission.to_owned())
            .or_default()
            .push(payload);
        true
    })
}

fn bounded(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= RECORDED_TEXT_LIMIT {
        trimmed.to_owned()
    } else {
        format!(
            "{}…",
            trimmed
                .chars()
                .take(RECORDED_TEXT_LIMIT)
                .collect::<String>()
        )
    }
}

fn who(from: &str) -> &'static str {
    if from == "person" { "You" } else { "An app" }
}

/// The record of a message given to the running turn (mid-turn.ts `steeredNote`).
pub fn steered_payload(text: &str, from: &str, message_id: &str) -> Value {
    let said = bounded(text);
    json!({
        "level": "info",
        "code": STEERED_CODE,
        "message": format!("{} sent this while it was working; it was given to the running turn without stopping it: \"{said}\"", who(from)),
        "terminal": false,
        "evidence": {"redacted": true},
        "said": said,
        "from": if from == "person" { "person" } else { "app" },
        "messageId": message_id,
    })
}

/// The record of a message the running turn was asked to take, with no answer in time (review 13 Dec, E1). It may yet be
/// taken at the turn's next step, so it is never queued as well: the thread says so, and a caller that heard unknown
/// reads it as unconfirmed, after the turn has ended too (the door's send_message).
pub fn unconfirmed_payload(text: &str, from: &str, message_id: &str) -> Value {
    let said = bounded(text);
    json!({
        "level": "info",
        "code": UNCONFIRMED_CODE,
        "message": format!("{} sent this while it was working; it was handed to the running turn, which did not say in time whether it took it, so it was not queued as well. Check the reply before sending it again: \"{said}\"", who(from)),
        "terminal": false,
        "evidence": {"redacted": true},
        "said": said,
        "from": if from == "person" { "person" } else { "app" },
        "messageId": message_id,
    })
}

/// The record of an app's message that waits for the turn to end (mid-turn.ts `queuedNote`).
pub fn queued_payload(text: &str, message_id: &str, position: usize) -> Value {
    let said = bounded(text);
    json!({
        "level": "info",
        "code": QUEUED_CODE,
        "message": format!("An app sent this while it was working; it waits and goes as the next turn when this one finishes: \"{said}\""),
        "terminal": false,
        "evidence": {"redacted": true},
        "said": said,
        "from": "app",
        "messageId": message_id,
        "position": position,
    })
}

/// Whether a run's record already holds a message given under this id (mid-turn.ts `steeredBefore`).
pub fn steered_before(events: &[Value], message_id: &str) -> bool {
    events.iter().any(|e| {
        e["type"] == "adapter.diagnostic"
            && e["payload"]["code"] == STEERED_CODE
            && e["payload"]["messageId"] == message_id
    })
}

/// Whether the turn's record holds message `message_id` as asked of the turn with no answer (`unconfirmed_payload`).
pub fn unconfirmed_before(events: &[Value], message_id: &str) -> bool {
    events.iter().any(|e| {
        e["type"] == "adapter.diagnostic"
            && e["payload"]["code"] == UNCONFIRMED_CODE
            && e["payload"]["messageId"] == message_id
    })
}

#[cfg(any(test, feature = "test-hooks"))]
pub(crate) fn reset() {
    let left = crate::invariants::lock(&RUNS).take();
    if let Some(runs) = left {
        for offered in runs.offered.into_values().flatten() {
            let _ = offered.reply.send(false);
        }
    }
}

#[cfg(test)]
#[path = "mid_turn_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "a_message_sent_while_it_works_tests.rs"]
mod a_message_sent_while_it_works_tests;
