//! WHAT AN APP SENT WHILE A TURN WAS WORKING, WAITING FOR IT TO END (Electron's main/app-message-queue.ts).
//!
//! An app's `send_message` to a busy conversation whose runtime cannot take a message mid-turn (mid_turn.rs) waits
//! here, and goes as the conversation's next turn when the turn it waited behind COMPLETES. The file is Electron's,
//! `app-queued-messages.json`, in the same shape, beside the store's other files.
//!
//! A row stays in the file under a claim until the engine answers. An unanswered claim is held, never sent again
//! on its own. The drain runs as a run ends
//! (`on_run_ended`, called where the engine runs the other run-end steps), whether or not a window is looking.

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const FILE: &str = "app-queued-messages.json";
/// The most that may wait here. A file already this full, from before a claim was kept in it, still has to take its
/// claims and its reasons, or nothing in it could ever be sent: reading and those writes may go to twice this.
const MAX_BYTES: u64 = 1024 * 1024;
const MOST_BYTES: u64 = 2 * MAX_BYTES;
pub(crate) const MAX_ROWS: usize = 200;
pub(crate) const UNCONFIRMED: &str = "held — Locust could not tell whether it was sent; check the conversation before sending it again";
// A dispatch can add a UUID and a reason of up to 300 UTF-16 units,
// with up to six JSON bytes per unit. Reserve that space
// when adding messages, keeping the version-one file within its old limit.
const DISPATCH_SPACE: usize = 1_920;

/// One message an app queued behind a working turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    /// The conversation id the app gave, as it gave it.
    pub conversation_id: String,
    pub text: String,
    /// The app's id for it: the same id in the same conversation is the same message, queued once.
    pub message_id: String,
    pub queued_at: String,
    /// Waits for a person's decision instead of going on its own, with the reason.
    pub held: Option<String>,
}

impl Row {
    fn to_json(&self) -> Value {
        let mut v = json!({"id": self.id, "conversationId": self.conversation_id, "text": self.text, "messageId": self.message_id, "queuedAt": self.queued_at});
        if let Some(held) = &self.held {
            v["held"] = json!(held);
        }
        v
    }
    fn from_json(v: &Value) -> Option<Self> {
        let text = |key: &str, max: usize| {
            v[key]
                .as_str()
                .filter(|s| !s.is_empty() && s.chars().count() <= max)
                .map(str::to_owned)
        };
        Some(Self {
            id: text("id", 200)?,
            conversation_id: text("conversationId", 200)?,
            text: text("text", 8_000)?,
            message_id: text("messageId", 200)?,
            queued_at: text("queuedAt", 64)?,
            held: text("held", 500),
        })
    }
}

/// An additive version-one field. Older readers still see the row and its
/// hold; they also know to leave it out of automatic dispatch.
struct Entry {
    row: Row,
    claim_id: Option<String>,
}

impl Entry {
    fn from_json(value: &Value) -> Option<Self> {
        let mut row = Row::from_json(value)?;
        let claim_id = value["claimId"].as_str().map(str::to_owned);
        if value.get("claimId").is_some() {
            row.held.get_or_insert_with(|| UNCONFIRMED.into());
        }
        Some(Self { row, claim_id })
    }

    fn to_json(&self) -> Value {
        let mut value = self.row.to_json();
        if let Some(id) = &self.claim_id {
            value["claimId"] = json!(id);
        }
        value
    }

    /// Its message is on its way now: sent by this process, or by another Locust that is still running (the engine is one
    /// process and the window another). Neither waiting nor in doubt yet, so it is shown as neither.
    fn in_flight(&self, active: &std::collections::BTreeSet<String>) -> bool {
        self.claim_id.as_ref().is_some_and(|id| active.contains(id) || crate::process_identity::exact_mission_owner(id)
            .is_some_and(|owner| owner.pid != std::process::id() && !owner.gone_now()))
    }

    fn is_claimed_by(&self, claim: &Claim) -> bool {
        self.row.id == claim.row.id && self.claim_id.as_deref() == Some(claim.token.as_str())
    }
}

/// While the dispatch is live it owns the row. The durable hold becomes visible once the sender says the answer was
/// lost, or once its process is gone: the claim's id names that process, as a turn's id does.
pub struct Claim {
    token: String,
    row: Row,
}

/// What became of a claimed row.
enum Settled {
    Sent,
    /// Waiting again, or held with the reason.
    Back(Option<String>),
}

#[cfg(not(test))]
const SETTLE_AGAIN: std::time::Duration = std::time::Duration::from_secs(2);
#[cfg(test)]
const SETTLE_AGAIN: std::time::Duration = std::time::Duration::from_millis(5);

impl std::ops::Deref for Claim {
    type Target = Row;

    fn deref(&self) -> &Row {
        &self.row
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        crate::invariants::lock(&ACTIVE).remove(&self.token);
    }
}

/// The queue in one folder. Changes are made one at a time, by one program; a damaged file is never overwritten.
#[derive(Clone, Debug)]
pub struct AppQueue {
    path: PathBuf,
}

static WRITING: Mutex<()> = Mutex::new(());
static ACTIVE: Mutex<std::collections::BTreeSet<String>> = Mutex::new(std::collections::BTreeSet::new());

/// `unread` are the rows this Locust could not read. They stay in the file as they were: somebody's message is in there.
fn encode(rows: &[Entry], unread: &[Value]) -> String {
    let all: Vec<Value> = rows.iter().map(Entry::to_json).chain(unread.iter().cloned()).collect();
    json!({"schemaVersion": 1, "rows": all}).to_string()
}

impl AppQueue {
    pub fn at(root: &Path) -> Self {
        Self {
            path: root.join(FILE),
        }
    }

    #[cfg(test)]
    pub(crate) fn file_for_test(&self) -> &Path {
        &self.path
    }

    fn read(&self) -> Result<Vec<Entry>, String> {
        self.read_all().map(|(rows, _)| rows)
    }

    /// The rows, and those that could not be read, as they stand in the file.
    fn read_all(&self) -> Result<(Vec<Entry>, Vec<Value>), String> {
        let meta = match std::fs::metadata(&self.path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((Vec::new(), Vec::new())),
            Err(e) => return Err(e.to_string()),
        };
        if meta.len() > MOST_BYTES {
            return Err("The app queue is too large.".into());
        }
        let text = std::fs::read_to_string(&self.path).map_err(|e| e.to_string())?;
        let mut v: Value = serde_json::from_str(&text)
            .map_err(|_| "The app queue file is damaged; it was kept.".to_string())?;
        if v["schemaVersion"] != 1 {
            return Err("The app queue file is damaged; it was kept.".into());
        }
        let Value::Array(all) = v["rows"].take() else {
            return Err("The app queue file is damaged; it was kept.".into());
        };
        let (mut rows, mut unread) = (Vec::new(), Vec::new());
        for value in all {
            match Entry::from_json(&value) {
                Some(entry) => rows.push(entry),
                None => unread.push(value),
            }
        }
        Ok((rows, unread))
    }

    fn write(&self, rows: &[Entry], unread: &[Value]) -> Result<(), String> {
        let text = encode(rows, unread);
        if text.len() as u64 > MOST_BYTES {
            return Err("The app queue is too large.".into());
        }
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let temporary = self.path.with_extension(format!(
            "{}.{}.tmp",
            std::process::id(),
            crate::invariants::unique_nanos()
        ));
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&temporary)
            .map_err(|err| err.to_string())?;
        let written: std::io::Result<()> = (|| {
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            drop(file);
            std::fs::rename(&temporary, &self.path)?;
            #[cfg(unix)]
            if let Some(dir) = self.path.parent() {
                std::fs::File::open(dir)?.sync_all()?;
            }
            Ok(())
        })();
        let _ = std::fs::remove_file(&temporary);
        written.map_err(|e| e.to_string())
    }

    fn change<T>(&self, edit: impl FnOnce(&mut Vec<Entry>) -> (bool, T)) -> Result<T, String> {
        self.change_beside(|rows, _| edit(rows))
    }

    /// `change`, for one that has to know how much the rows this Locust cannot read take up.
    fn change_beside<T>(&self, edit: impl FnOnce(&mut Vec<Entry>, &[Value]) -> (bool, T)) -> Result<T, String> {
        let _one = crate::invariants::gate(&WRITING);
        // The engine takes a row while the window discards one: two programs, one file.
        let _alone = crate::shared_write::hold(self.path.parent().ok_or("no folder")?, FILE)?;
        let (mut rows, unread) = self.read_all()?;
        let (changed, answer) = edit(&mut rows, &unread);
        if changed {
            self.write(&rows, &unread)?;
        }
        Ok(answer)
    }

    pub fn list(&self) -> Result<Vec<Row>, String> {
        self.look().map(|(rows, _)| rows)
    }

    /// The rows a person sees, and whether another is on its way now.
    pub fn look(&self) -> Result<(Vec<Row>, bool), String> {
        let _one = crate::invariants::gate(&WRITING);
        let rows = self.read()?;
        let active = crate::invariants::lock(&ACTIVE);
        let (going, shown): (Vec<_>, Vec<_>) = rows.into_iter().partition(|entry| entry.in_flight(&active));
        Ok((shown.into_iter().map(|entry| entry.row).collect(), !going.is_empty()))
    }

    pub(crate) fn find(&self, conversation_id: &str, message_id: &str) -> Result<Option<(usize, Row)>, String> {
        let _one = crate::invariants::gate(&WRITING);
        Ok(self.read()?.into_iter()
            .map(|entry| entry.row)
            .filter(|row| row.conversation_id == conversation_id)
            .enumerate()
            .find_map(|(at, row)| (row.message_id == message_id).then_some((at + 1, row))))
    }

    /// Queue one, or find it: (its place in its conversation, whether it was added).
    pub fn add(
        &self,
        conversation_id: &str,
        text: &str,
        message_id: &str,
        now: &str,
    ) -> Result<(usize, bool), String> {
        let place = |rows: &[Entry], id: &str| {
            rows.iter()
                .map(|entry| &entry.row)
                .filter(|r| r.conversation_id == conversation_id)
                .position(|r| r.id == id)
                .map_or(0, |p| p + 1)
        };
        self.change_beside(|rows, unread| {
            if let Some(existing) = rows
                .iter()
                .map(|entry| &entry.row)
                .find(|r| r.conversation_id == conversation_id && r.message_id == message_id)
            {
                let id = existing.id.clone();
                return (false, Ok((place(rows, &id), false)));
            }
            if rows.len() >= MAX_ROWS {
                return (
                    false,
                    Err("Too many messages are waiting already.".to_string()),
                );
            }
            let id = format!(
                "aq_{}_{}",
                std::process::id(),
                crate::invariants::unique_nanos()
            );
            let row = Row {
                id: id.clone(),
                conversation_id: conversation_id.to_owned(),
                text: text.to_owned(),
                message_id: message_id.to_owned(),
                queued_at: now.to_owned(),
                held: None,
            };
            rows.push(Entry { row, claim_id: None });
            let reserving = rows.iter().filter(|entry| entry.row.held.is_none() || entry.claim_id.is_some()).count();
            if encode(rows, unread).len() + reserving * DISPATCH_SPACE > MAX_BYTES as usize {
                return (false, Err("The app queue is too large.".into()));
            }
            (true, Ok((place(rows, &id), true)))
        })?
    }

    /// Claim a conversation's first waiting row before dispatching it.
    pub fn take(&self, conversation_id: &str) -> Result<Option<Claim>, String> {
        let token = crate::process_identity::new_mission_id();
        self.change(|rows| {
            let Some(entry) = rows.iter_mut().find(|entry| {
                entry.row.conversation_id == conversation_id && entry.row.held.is_none()
            }) else { return (false, None) };
            let row = entry.row.clone();
            entry.claim_id = Some(token.clone());
            entry.row.held = Some(UNCONFIRMED.into());
            crate::invariants::lock(&ACTIVE).insert(token.clone());
            (true, Some(Claim { token, row }))
        })
    }

    /// A refusal releases the exact claim in place, waiting again on Busy
    /// or held with a reason if a person needs to act.
    pub fn put_back(&self, claim: Claim, held: Option<String>) -> Result<(), String> {
        self.settle(claim, Settled::Back(held.map(|why| crate::hand_off::head16(&why, 300).to_owned())))
    }

    /// Admission succeeded: remove only the row under this claim.
    pub fn accepted(&self, claim: Claim) -> Result<(), String> {
        self.settle(claim, Settled::Sent)
    }

    fn settle(&self, claim: Claim, how: Settled) -> Result<(), String> {
        let settled = self.write_settled(&claim, &how);
        if settled.is_err() {
            // A full disk, say. The row stays under its claim, which this process still owns, so no Locust shows it or
            // sends it: what became of it is written as soon as it can be.
            let queue = self.clone();
            let _ = std::thread::Builder::new().name("locust-app-queue-settle".into()).spawn(move || {
                while queue.write_settled(&claim, &how).is_err() {
                    std::thread::sleep(SETTLE_AGAIN);
                }
                let waits_again = matches!(how, Settled::Back(None));
                let conversation = claim.row.conversation_id.clone();
                drop(claim);
                if waits_again {
                    // The turn it waits for may have ended meanwhile.
                    on_run_ended(&conversation);
                }
            });
        }
        settled
    }

    fn write_settled(&self, claim: &Claim, how: &Settled) -> Result<(), String> {
        self.change(|rows| {
            let Some(at) = rows.iter().position(|entry| entry.is_claimed_by(claim)) else {
                return (false, ());
            };
            match how {
                Settled::Sent => drop(rows.remove(at)),
                Settled::Back(held) => {
                    rows[at].row.held.clone_from(held);
                    rows[at].claim_id = None;
                }
            }
            (true, ())
        })
    }

    /// Hold every waiting row of a conversation, with the reason; how many.
    pub fn hold_all(&self, conversation_id: &str, held: &str) -> Result<usize, String> {
        self.change(|rows| {
            let mut count = 0;
            for row in rows
                .iter_mut()
                .map(|entry| &mut entry.row)
                .filter(|r| r.conversation_id == conversation_id && r.held.is_none())
            {
                row.held = Some(held.to_owned());
                count += 1;
            }
            (count > 0, count)
        })
    }

    /// Discard one. False when it has left the queue, or is being sent at this moment and so cannot be called back.
    pub fn remove(&self, id: &str) -> Result<bool, String> {
        self.change(|rows| {
            let before = rows.len();
            let active = crate::invariants::lock(&ACTIVE);
            rows.retain(|entry| entry.row.id != id || entry.in_flight(&active));
            (rows.len() != before, rows.len() != before)
        })
    }
}

/// The door's drain, set by the live door when it opens: what runs as each run ends.
pub type Drain = Arc<dyn Fn(&str) + Send + Sync>;
static DRAIN: Mutex<Option<Drain>> = Mutex::new(None);

pub fn set_drain(drain: Drain) {
    *crate::invariants::lock(&DRAIN) = Some(drain);
}

/// A run ended: what apps queued behind it goes, on its own thread so the run's end never waits on a start.
pub fn on_run_ended(mission: &str) {
    let Some(drain) = crate::invariants::lock(&DRAIN).clone() else {
        return;
    };
    let mission = mission.to_owned();
    let _ = std::thread::Builder::new()
        .name("locust-app-queue".into())
        .spawn(move || drain(&mission));
}

#[cfg(test)]
#[path = "app_queue_tests.rs"]
mod tests;
