//! WHAT AN APP SENT WHILE A TURN WAS WORKING, WAITING FOR IT TO END (Electron's main/app-message-queue.ts).
//!
//! An app's `send_message` to a busy conversation whose runtime cannot take a message mid-turn (mid_turn.rs) waits
//! here, and goes as the conversation's next turn when the turn it waited behind COMPLETES. The file is Electron's,
//! `app-queued-messages.json`, in the same shape, beside the store's other files.
//!
//! A row leaves the file BEFORE its turn is started. A start that fails puts it back held with the reason; a start
//! whose outcome is unknown puts it back held, never sent again on its own. The drain runs as a run ends
//! (`on_run_ended`, called where the engine runs the other run-end steps), whether or not a window is looking.

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const FILE: &str = "app-queued-messages.json";
const MAX_BYTES: u64 = 1024 * 1024;
const MAX_ROWS: usize = 200;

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

/// The queue in one folder. Changes are made one at a time, by one program; a damaged file is never overwritten.
#[derive(Clone, Debug)]
pub struct AppQueue {
    path: PathBuf,
}

static WRITING: Mutex<()> = Mutex::new(());

impl AppQueue {
    pub fn at(root: &Path) -> Self {
        Self {
            path: root.join(FILE),
        }
    }

    fn read(&self) -> Result<Vec<Row>, String> {
        let meta = match std::fs::metadata(&self.path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e.to_string()),
        };
        if meta.len() > MAX_BYTES {
            return Err("The app queue is too large.".into());
        }
        let text = std::fs::read_to_string(&self.path).map_err(|e| e.to_string())?;
        let v: Value = serde_json::from_str(&text)
            .map_err(|_| "The app queue file is damaged; it was kept.".to_string())?;
        if v["schemaVersion"] != 1 || !v["rows"].is_array() {
            return Err("The app queue file is damaged; it was kept.".into());
        }
        Ok(v["rows"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Row::from_json)
            .collect())
    }

    fn write(&self, rows: &[Row]) -> Result<(), String> {
        let text =
            json!({"schemaVersion": 1, "rows": rows.iter().map(Row::to_json).collect::<Vec<_>>()})
                .to_string();
        if text.len() as u64 > MAX_BYTES {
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
        let written = (|| {
            use std::io::Write;
            let mut file = std::fs::File::create(&temporary)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            std::fs::rename(&temporary, &self.path)
        })();
        let _ = std::fs::remove_file(&temporary);
        written.map_err(|e| e.to_string())
    }

    fn change<T>(&self, edit: impl FnOnce(&mut Vec<Row>) -> (bool, T)) -> Result<T, String> {
        let _one = crate::invariants::gate(&WRITING);
        // The engine takes a row while the window discards one: two programs, one file.
        let _alone = crate::shared_write::hold(self.path.parent().ok_or("no folder")?, FILE)?;
        let mut rows = self.read()?;
        let (changed, answer) = edit(&mut rows);
        if changed {
            self.write(&rows)?;
        }
        Ok(answer)
    }

    pub fn list(&self) -> Result<Vec<Row>, String> {
        let _one = crate::invariants::gate(&WRITING);
        self.read()
    }

    /// Queue one, or find it: (its place in its conversation, whether it was added).
    pub fn add(
        &self,
        conversation_id: &str,
        text: &str,
        message_id: &str,
        now: &str,
    ) -> Result<(usize, bool), String> {
        let place = |rows: &[Row], id: &str| {
            rows.iter()
                .filter(|r| r.conversation_id == conversation_id)
                .position(|r| r.id == id)
                .map_or(0, |p| p + 1)
        };
        self.change(|rows| {
            if let Some(existing) = rows
                .iter()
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
            rows.push(Row {
                id: id.clone(),
                conversation_id: conversation_id.to_owned(),
                text: text.to_owned(),
                message_id: message_id.to_owned(),
                queued_at: now.to_owned(),
                held: None,
            });
            (true, Ok((place(rows, &id), true)))
        })?
    }

    /// A conversation's first row that is not held, gone from the file once this returns.
    pub fn take(&self, conversation_id: &str) -> Result<Option<Row>, String> {
        self.change(|rows| {
            match rows
                .iter()
                .position(|r| r.conversation_id == conversation_id && r.held.is_none())
            {
                Some(at) => (true, Some(rows.remove(at))),
                None => (false, None),
            }
        })
    }

    /// A taken row back at the front, waiting again, or held with the reason.
    pub fn put_back(&self, row: Row, held: Option<String>) -> Result<(), String> {
        self.change(|rows| {
            rows.retain(|r| r.id != row.id);
            rows.insert(0, Row { held, ..row });
            (true, ())
        })
    }

    /// Hold every waiting row of a conversation, with the reason; how many.
    pub fn hold_all(&self, conversation_id: &str, held: &str) -> Result<usize, String> {
        self.change(|rows| {
            let mut count = 0;
            for row in rows
                .iter_mut()
                .filter(|r| r.conversation_id == conversation_id && r.held.is_none())
            {
                row.held = Some(held.to_owned());
                count += 1;
            }
            (count > 0, count)
        })
    }

    pub fn remove(&self, id: &str) -> Result<bool, String> {
        self.change(|rows| {
            let before = rows.len();
            rows.retain(|r| r.id != id);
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
