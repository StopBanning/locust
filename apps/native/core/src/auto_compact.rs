//! A native conversation's auto-compact preference is a setting in its event stream.
//! A single fsynced row is both the change and its receipt; no second settings file can get out of sync.
use crate::{ledger, ledger_write, store::Store};
use serde_json::{Value, json};
use std::process::Command;

pub struct Preference {
    pub level: Level,
    pub reported_auto: Option<u64>,
    pub reading: Option<crate::context_usage::Reading>,
}

pub(crate) fn tip(store: &Store, conversation: &str) -> Option<String> {
    if !ledger::safe_id(conversation) {
        return None;
    }
    ledger::Session::new(store.electron().join("mission-ledger"), conversation.to_owned())
        .also_read(store.ledger_dir().ok()?)
        .chain_tip()
        .ok()
}

pub(crate) fn cloud(store: &Store, tip: &str) -> bool {
    [store.root(), store.electron()]
        .iter()
        .any(|dir| crate::cloud_turns::recorded_of(&dir.join("cloud-turns.json"), tip).is_some())
        || crate::native::turn_records(tip).is_some_and(|turn| crate::native::codex_cloud_turn::marked(&turn.metadata))
}

pub(crate) const SETTING: &str = "autoCompactSetting";
const CHANGED: &str = "context.auto_compact_changed";
const LEVELS: [u64; 5] = [1_000_000, 500_000, 400_000, 300_000, 100_000];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Level {
    Auto,
    Tokens(u64),
}

impl Level {
    pub(crate) fn from_payload(payload: &Value) -> Option<Self> {
        match payload.get("tokens")? {
            Value::Null => Some(Self::Auto),
            n => n.as_u64().filter(|n| LEVELS.contains(n)).map(Self::Tokens),
        }
    }

    /// The optional number in Auto's label comes from the runtime, not from the model window.
    pub fn threshold(self, reported_auto: Option<u64>) -> Option<u64> {
        match self {
            Self::Auto => reported_auto,
            Self::Tokens(n) => Some(n),
        }
    }
}

/// The screenshot's descending choices and the CLI's supported minimum; no guessed window.
pub fn levels(window: Option<u64>) -> impl Iterator<Item = Level> {
    std::iter::once(Level::Auto).chain(
        LEVELS
            .into_iter()
            .filter(move |n| window.is_some_and(|window| *n <= window))
            .map(Level::Tokens),
    )
}

pub fn supported(runtime: &str) -> bool {
    matches!(runtime, "claude" | "codex")
}

/// Claude versions before the verified floor must still be able to launch old conversations.
pub(crate) fn claude_supports(program: &std::path::Path) -> bool {
    use crate::runtime::version;
    version::probe(program, "Claude Code")
        .ok()
        .and_then(|text| version::parse(&text))
        .is_some_and(|version| version::at_least(&version.version, "2.1.334"))
}

pub(crate) fn claude_flags(level: Level) -> [String; 2] {
    [
        "--autocompact".into(),
        match level {
            Level::Auto => "auto".into(),
            Level::Tokens(n) => n.to_string(),
        },
    ]
}

/// The app-server command is per turn, whether it will start a thread or resume an existing one.
pub(crate) fn codex_flag(command: &mut Command, saved: Option<Level>) {
    if let Some(Level::Tokens(n)) = saved {
        command.args(["-c".to_owned(), format!("model_auto_compact_token_limit={n}")]);
    }
}

fn read_prefix(store: &Store, tip: &str) -> Option<ledger::Recovered> {
    let path = store.write_path(tip).ok()?;
    let read = ledger::read_ledger(&path).ok()?;
    (!read.unreadable && read.records.first().is_some_and(|r| r["metadata"]["missionId"] == tip)).then_some(read)
}

fn records(store: &Store, tip: &str) -> Option<ledger::Recovered> {
    read_prefix(store, tip).filter(|read| read.issues.is_empty())
}

pub(crate) fn snapshot(level: Option<Level>) -> Value {
    match level {
        None => json!({}),
        Some(Level::Auto) => json!({"tokens":null}),
        Some(Level::Tokens(n)) => json!({"tokens":n}),
    }
}

/// Read the newest explicit choice along the native conversation chain. An Auto reset is a choice, not a missing value.
pub fn saved(store: &Store, tip: &str) -> Option<Level> {
    let mut seen = std::collections::HashSet::new();
    let mut tip = tip.to_owned();
    while seen.len() < 512 && seen.insert(tip.clone()) {
        let read = read_prefix(store, &tip)?;
        if let Some(level) = read
            .records
            .iter()
            .rev()
            .map(|r| &r["event"])
            .filter(|e| e["type"] == CHANGED)
            .find_map(|e| Level::from_payload(&e["payload"]))
        {
            return Some(level);
        }
        let metadata = &read.records.first()?["metadata"];
        if let Some(persisted) = metadata.get(SETTING) {
            return Level::from_payload(persisted);
        }
        tip = metadata["continuesFrom"]["missionId"].as_str()?.to_owned();
    }
    None
}

/// Measurements must belong to the tip, not to a prior model or a reading invalidated by a compaction.
pub(crate) fn measurements(store: &Store, tip: &str) -> (Option<u64>, Option<crate::context_usage::Reading>) {
    let Some(read) = records(store, tip) else {
        return (None, None);
    };
    for event in read.records.iter().rev().filter_map(|r| r.get("event")) {
        let payload = &event["payload"];
        if event["type"] == "run.completed" {
            let usage = &payload["usage"];
            return (
                usage["autoCompactThreshold"].as_u64().filter(|&n| n >= 100_000),
                crate::context_usage::Reading::from_usage(usage),
            );
        }
        if payload["code"]
            .as_str()
            .is_some_and(|code| code.ends_with(".context_compacted"))
        {
            break;
        }
    }
    (None, None)
}

/// The native ledger and its writer must have settled. Electron's records are never writable from here.
pub fn editable(store: &Store, tip: &str, runtime: &str) -> bool {
    supported(runtime)
        && records(store, tip).is_some_and(|read| {
            read.records[0]["metadata"]["runtime"] == runtime
                && ledger::RunEnd::latest(read.records.iter().filter_map(|r| r.get("event"))).is_some()
        })
}

pub(crate) fn choose(store: &Store, tip: &str, runtime: &str, window: Option<u64>, level: Level) -> Result<(), String> {
    static CHOICES: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _choice = crate::invariants::gate(&CHOICES);
    if !levels(window).any(|choice| choice == level) || !editable(store, tip, runtime) {
        return Err("That auto-compact level is no longer available for this conversation.".into());
    }
    if saved(store, tip) == Some(level) {
        return Ok(());
    }
    let path = store.write_path(tip).map_err(|e| e.to_string())?;
    ledger_write::append_events(&path, |run, mission, adapter, sequence, at| {
        vec![json!({
            "id": format!("{run}:auto-compact:{sequence}"), "runId": run, "missionId": mission,
            "sequence": sequence, "occurredAt": at, "sourceAdapter": adapter, "type": CHANGED,
            "payload": snapshot(Some(level))
        })]
    })
    .map_err(|e| format!("Could not keep this conversation's auto-compact level: {e}"))
}

#[cfg(test)]
#[path = "auto_compact_tests.rs"]
mod tests;
