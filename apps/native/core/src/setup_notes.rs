//! What a CLI says about its own setup, not about the work (missionView's SETUP_NOTES, 0.308). Codex opens every turn
//! with remarks on how it is configured ("Skill descriptions were shortened to fit the skills context budget", "Codex
//! is ignoring 1 unrecognized configuration setting ... (the path to your config.toml)"). They are about the CLI, so
//! no conversation carries them: its row in Settings says them, from its newest run that said any.
use serde_json::Value;
use std::collections::BTreeMap;

/// Whether a remark is one of these (missionView's `isSetupNote`).
pub fn is_setup_note(message: &str) -> bool {
    crate::invariants::regex(r"(?i)^(Codex is ignoring \d+ unrecognized configuration settings?\b|Skill descriptions were shortened to fit\b)")
        .is_match(message.trim())
}

/// A run's setup notes, each once, in the order said (missionView's `setupNotesOf`).
pub fn setup_notes_of<'a>(events: impl IntoIterator<Item = &'a Value>) -> Vec<String> {
    let mut notes: Vec<String> = Vec::new();
    for event in events {
        if event["type"] != "adapter.diagnostic" {
            continue;
        }
        let message = event["payload"]["message"].as_str().unwrap_or("").trim();
        if is_setup_note(message) && !notes.iter().any(|n| n == message) {
            notes.push(message.to_owned());
        }
    }
    notes
}

/// One run as the list holds it: its runtime, when it was made, and its events.
pub struct Run<'a> {
    pub runtime: &'a str,
    pub created_at: &'a str,
    pub events: &'a [Value],
}

/// Each runtime's setup notes from its newest run that said any (missionView's `latestSetupNotes`): what its row in
/// Settings shows.
pub fn latest_setup_notes<'a>(runs: impl IntoIterator<Item = Run<'a>>) -> BTreeMap<String, Vec<String>> {
    let mut newest: BTreeMap<String, (&str, Vec<String>)> = BTreeMap::new();
    for run in runs {
        let notes = setup_notes_of(run.events);
        if notes.is_empty() {
            continue;
        }
        if newest.get(run.runtime).is_none_or(|(at, _)| run.created_at > *at) {
            newest.insert(run.runtime.to_owned(), (run.created_at, notes));
        }
    }
    newest.into_iter().map(|(runtime, (_, notes))| (runtime, notes)).collect()
}

/// How far back a runtime's runs are looked through, newest first, and how much of each is read. A CLI makes these
/// remarks as its run opens and on every run, so older runs and the rest of a long one are not read for them.
const RUNS_BACK: usize = 60;
const OPENING_BYTES: u64 = 512 * 1024;

/// The setup notes in a ledger's opening records.
fn opening_notes(path: &std::path::Path) -> std::io::Result<Vec<String>> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)?.take(OPENING_BYTES).read_to_end(&mut bytes)?;
    // A line cut off by the limit, or still being written, is not JSON and is passed over.
    let events: Vec<Value> = bytes.split(|b| *b == b'\n')
        .filter_map(|line| std::str::from_utf8(line).ok())
        .filter(|line| line.contains("adapter.diagnostic"))
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .map(|mut record| record["event"].take())
        .collect();
    Ok(setup_notes_of(&events))
}

/// Cached extraction from the files in the existing recent-history index.
#[derive(Default)]
pub struct LedgerNotes {
    files: BTreeMap<std::path::PathBuf, (std::fs::Metadata, Vec<String>)>,
}

impl LedgerNotes {
    pub fn read(
        &mut self,
        store: &crate::store::Store,
        mut runs: Vec<(String, String, String)>,
    ) -> BTreeMap<String, Vec<String>> {
        let dirs = [store.root().join("mission-ledger"), store.electron().join("mission-ledger")];
        self.files.retain(|path, _| dirs.iter().any(|dir| path.parent() == Some(dir.as_path())));
        runs.sort_unstable_by(|first, second| second.2.cmp(&first.2).then_with(|| first.0.cmp(&second.0)));
        let mut found = BTreeMap::new();
        let mut looked: BTreeMap<String, usize> = BTreeMap::new();
        for (id, runtime, _) in runs {
            if found.contains_key(&runtime) || !crate::ledger::safe_id(&id) {
                continue;
            }
            let looked = looked.entry(runtime.clone()).or_default();
            if *looked >= RUNS_BACK {
                continue;
            }
            *looked += 1;
            let file = format!("{id}.jsonl");
            let Some((path, stamp)) = dirs.iter().find_map(|dir| {
                let path = dir.join(&file);
                let stamp = std::fs::metadata(&path).ok()?;
                stamp.is_file().then_some((path, stamp))
            }) else { continue };
            if self.files.get(&path).is_none_or(|(old, _)| {
                old.len() != stamp.len() || old.modified().ok() != stamp.modified().ok()
            }) {
                let Ok(notes) = opening_notes(&path) else { continue };
                self.files.insert(path.clone(), (stamp, notes));
            }
            let notes = &self.files[&path].1;
            if !notes.is_empty() {
                // This is the newest candidate for this runtime that said anything.
                found.insert(runtime, notes.clone());
            }
        }
        found
    }
}

/// The words a runtime's row says, at most three (Screens.tsx: "<name> says: <note>").
pub fn row_lines(display_name: &str, notes: &[String]) -> Vec<String> {
    notes.iter().take(3).map(|note| format!("{display_name} says: {note}")).collect()
}

#[cfg(test)]
#[path = "setup_notes_tests.rs"]
mod tests;
