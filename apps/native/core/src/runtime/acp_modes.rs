//! "Your own agent"'s own modes (round 32, Colin's ask 50): the modes an ACP agent lists when a session opens
//! (`session/new`'s `modes.availableModes`, ACP session-modes: `{id, name, description?}` beside `currentModeId`),
//! offered in the mode menu in the agent's own words, and the one the person chose set with `session/set_mode`. A mode
//! whose own words say it plans or asks keeps Locust's read-only lock: the agent is refused anything but reading.
use serde_json::{Map, Value, json};
#[cfg(any(test, feature = "test-hooks"))]
use std::path::Path;
use crate::store::Store;

/// The most modes an agent is offered for, and the longest name and description kept: what a menu can show.
const MOST_MODES: usize = 12;
const LONGEST_NAME: usize = 60;
const LONGEST_DESCRIPTION: usize = 200;
const LONGEST_ID: usize = 256;
const FILE_NAME: &str = "acp-modes.json";
const SCHEMA_VERSION: u64 = 1;
pub const WITHDRAWN_MODE: &str = "The agent no longer offers the mode chosen for it, so it was not started. Choose one of its modes again.";
pub const CHANGED_MODE: &str = "The agent's chosen mode no longer reads only. Nothing was started. Choose one of its modes again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChosenMode {
    pub id: String,
    pub read_only: bool,
}

fn held_choice(entry: &Value, offered: &[AgentMode]) -> Result<Option<ChosenMode>, String> {
    let id = match &entry["chosen"] {
        Value::Null => return Ok(None),
        Value::String(id) => id.clone(),
        _ => return Err("The saved agent modes could not be read.".into()),
    };
    let read_only = match &entry["chosenReadOnly"] {
        Value::Bool(value) => *value,
        // Old records did not store the classification. Use the old
        // offering before replacing it; an absent old choice is uncertain.
        Value::Null => offered.iter().find(|mode| mode.id == id).map_or(true, reads_only),
        _ => return Err("The saved agent modes could not be read.".into()),
    };
    Ok(Some(ChosenMode { id, read_only }))
}

fn choice_problem(offered: &[AgentMode], chosen: Option<&ChosenMode>) -> Option<&'static str> {
    let chosen = chosen?;
    match offered.iter().find(|mode| mode.id == chosen.id) {
        None => Some(WITHDRAWN_MODE),
        Some(mode) if chosen.read_only && !reads_only(mode) => Some(CHANGED_MODE),
        _ => None,
    }
}

/// One mode an agent offers, in its own words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentMode {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
}

fn clipped(text: &str, most: usize) -> String {
    let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.chars().count() <= most {
        return one_line;
    }
    let mut kept: String = one_line.chars().take(most.saturating_sub(1)).collect();
    kept.push('…');
    kept
}

/// The modes a `session/new` (or `session/load`) answer offers, each once, in the agent's order and words; a mode with
/// no id or no name is left out.
pub fn offered(session: &Value) -> Vec<AgentMode> {
    let mut seen = std::collections::HashSet::new();
    session["modes"]["availableModes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|mode| {
            let id = mode["id"].as_str().filter(|id| !id.trim().is_empty() && id.len() <= LONGEST_ID)?;
            let name = clipped(mode["name"].as_str()?, LONGEST_NAME);
            if name.is_empty() || !seen.insert(id.to_owned()) {
                return None;
            }
            let description = mode["description"].as_str().map(|d| clipped(d, LONGEST_DESCRIPTION)).filter(|d| !d.is_empty());
            Some(AgentMode { id: id.to_owned(), name, description })
        })
        .take(MOST_MODES)
        .collect()
}

/// Whether a mode's own words say it plans or asks rather than acts, so Locust keeps its read-only lock on it: any word
/// of its id, or the first word of its name ("Plan first", "Ask"), but not a name that only mentions asking ("Always
/// ask permission", which acts and asks first).
pub fn reads_only(mode: &AgentMode) -> bool {
    let says = |word: &str| matches!(word, "plan" | "planning" | "planner" | "ask" | "read" | "readonly");
    let id = mode.id.to_lowercase();
    let name = mode.name.to_lowercase();
    id.split(|c: char| !c.is_alphanumeric()).any(says) || name.split(|c: char| !c.is_alphanumeric()).find(|w| !w.is_empty()).is_some_and(says)
}

/// What Locust keeps of each agent's modes: what it offered last, and the one the person chose.
pub struct AcpModesStore {
    store: Store,
}

fn mode_json(mode: &AgentMode) -> Value {
    json!({"id": mode.id, "name": mode.name, "description": mode.description})
}

fn mode_of(value: &Value) -> Option<AgentMode> {
    offered(&json!({"modes": {"availableModes": [value]}})).into_iter().next()
}

impl AcpModesStore {
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn new(root: &Path) -> Self {
        Self { store: Store::new(root.to_owned(), root.join("electron")).expect("test folder") }
    }
    fn with_store(store: Store) -> Self { Self { store } }
    /// Read one atomic snapshot, without taking a writer's lock. NotFound is
    /// the agent's first launch; a bad or inaccessible file is not that.
    fn read(&self) -> Result<Map<String, Value>, String> {
        let path = self.store.check(&self.store.root().join(FILE_NAME)).map_err(|e| e.to_string())?;
        let body = match std::fs::read(path) {
            Ok(body) => body,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Map::new()),
            Err(e) => return Err(e.to_string()),
        };
        let read: Value = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
        if read["schemaVersion"] != SCHEMA_VERSION {
            return Err("The saved agent modes could not be read.".into());
        }
        read["agents"].as_object().cloned().ok_or_else(|| "The saved agent modes could not be read.".into())
    }
    /// Compatibility for old tests which explicitly reopen the file.
    #[cfg(test)]
    pub fn load(&mut self) { let _ = self.read(); }
    /// The modes the agent just offered, combined with the latest choice (which
    /// another process may have made while the session was opening).
    pub fn remember(&mut self, agent: &str, modes: &[AgentMode]) {
        let _ = self.remember_checked(agent, modes);
    }
    fn remember_checked(&mut self, agent: &str, modes: &[AgentMode]) -> Result<(), String> {
        let _gate = crate::shared_write::lock(&self.store, FILE_NAME)?;
        let mut known = self.read()?;
        if modes.is_empty() && !known.contains_key(agent) { return Ok(()); }
        // A withdrawn explicit choice is not an invitation to use the
        // agent's default (which may write). Hold it until the person chooses.
        let chosen = match known.get(agent) {
            Some(entry) => {
                let old: Vec<_> = entry["offered"].as_array().ok_or("The saved agent modes could not be read.")?.iter().filter_map(mode_of).collect();
                held_choice(entry, &old)?
            }
            None => None,
        };
        known.insert(agent.into(), json!({"offered": modes.iter().map(mode_json).collect::<Vec<_>>(),
            "chosen": chosen.as_ref().map(|choice| &choice.id), "chosenReadOnly": chosen.as_ref().map(|choice| choice.read_only)}));
        self.persist(known)
    }
    /// The person's choice of one of the modes currently offered. A stale menu
    /// cannot overwrite a newer offering, and a failed save is not success.
    pub fn choose(&mut self, agent: &str, id: Option<&str>) -> bool {
        self.choose_checked(agent, id, None).unwrap_or(false)
    }
    fn choose_checked(&mut self, agent: &str, id: Option<&str>, expected_read_only: Option<bool>) -> Result<bool, String> {
        let _gate = crate::shared_write::lock(&self.store, FILE_NAME)?;
        let mut known = self.read()?;
        let Some(entry) = known.get_mut(agent) else { return Ok(id.is_none()) };
        let offered = entry["offered"].as_array().ok_or("The saved agent modes could not be read.")?;
        // A stale default button may not clear the choice after new modes arrive.
        if id.map_or(!offered.is_empty(), |id| !offered.iter().any(|m| m["id"] == id)) {
            return Ok(false);
        }
        let chosen_mode = id.and_then(|id| offered.iter().find(|mode| mode["id"] == id)).and_then(mode_of);
        if id.is_some() && chosen_mode.is_none() { return Ok(false); }
        let read_only = chosen_mode.as_ref().map(reads_only);
        if expected_read_only.is_some() && read_only != expected_read_only { return Ok(false); }
        entry["chosen"] = json!(id);
        entry["chosenReadOnly"] = json!(read_only);
        self.persist(known)?;
        Ok(true)
    }
    fn checked_snapshot(&self, agent: &str) -> Result<(Vec<AgentMode>, Option<ChosenMode>), String> {
        let known = self.read()?;
        let Some(entry) = known.get(agent) else { return Ok(Default::default()); };
        let offered = entry["offered"].as_array().ok_or("The saved agent modes could not be read.")?
            .iter().filter_map(mode_of).collect::<Vec<_>>();
        let chosen = held_choice(entry, &offered)?;
        Ok((offered, chosen))
    }
    fn snapshot(&self, agent: &str) -> Result<(Vec<AgentMode>, Option<String>), String> {
        self.checked_snapshot(agent).map(|(offered, chosen)| (offered, chosen.map(|choice| choice.id)))
    }
    pub fn chosen(&self, agent: &str) -> Option<String> {
        self.snapshot(agent).ok()?.1
    }
    pub fn offered_by(&self, agent: &str) -> Vec<AgentMode> {
        self.snapshot(agent).map(|(m, _)| m).unwrap_or_default()
    }
    fn persist(&self, known: Map<String, Value>) -> Result<(), String> {
        self.store.save_json(FILE_NAME, &json!({"schemaVersion": SCHEMA_VERSION, "agents": known}))
    }
}

/// A fresh handle, not a first-loaded copy. It has no process-local mutable
/// state to overwrite what the other process just chose.
fn shared() -> Option<AcpModesStore> {
    Some(AcpModesStore::with_store(Store::local().ok()?))
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    static OWN: std::cell::RefCell<Option<AcpModesStore>> = const { std::cell::RefCell::new(None) };
}

/// Tests run side by side in one process, and this store is the process's: one test's offered modes showed in
/// another's menu (round 34 check). A test that writes it calls this first; this thread then reads and writes a
/// store of its own, in a fresh folder, and every other thread keeps the shared one.
#[cfg(any(test, feature = "test-hooks"))]
pub fn own_store_for_this_thread() {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!("locust-acp-modes-{}-{n}", std::process::id()));
    let _ = std::fs::create_dir_all(&root);
    OWN.with_borrow_mut(|own| *own = Some(AcpModesStore::new(&root)));
}

fn with_store<R>(f: impl FnOnce(&mut AcpModesStore) -> R) -> Option<R> {
    #[cfg(any(test, feature = "test-hooks"))]
    if OWN.with_borrow(Option::is_some) {
        return OWN.with_borrow_mut(|own| own.as_mut().map(f));
    }
    let mut store = shared()?;
    Some(f(&mut store))
}

/// Keeps the modes `agent` offered at a session it just opened; never fails a turn.
pub fn remember_offered(agent: &str, modes: &[AgentMode]) {
    with_store(|store| store.remember(agent, modes));
}

/// The agent's modes and choice read in a single snapshot, for the visible menu.
pub fn snapshot_for(agent: &str) -> (Vec<AgentMode>, Option<String>) {
    with_store(|s| s.snapshot(agent)).and_then(Result::ok).unwrap_or_default()
}

/// An unreadable mode file must not launch an agent in its own default mode,
/// which may be a writing mode. The runner refuses before starting the agent.
pub fn chosen_for_launch(agent: &str) -> Result<Option<String>, String> {
    checked_choice_for_launch(agent).map(|chosen| chosen.map(|choice| choice.id))
}

/// Carry the saved classification to the real session, whose offering can
/// have changed after this read, or before the agent next starts.
pub fn checked_choice_for_launch(agent: &str) -> Result<Option<ChosenMode>, String> {
    with_store(|s| s.checked_snapshot(agent))
        .ok_or_else(|| "The saved agent modes could not be read.".to_owned())?
        .map_err(|_| "The saved agent modes could not be read, so the agent was not started.".to_owned())
        .and_then(|(offered, chosen)| {
            if let Some(why) = choice_problem(&offered, chosen.as_ref()) {
                Err(why.to_owned())
            } else {
                Ok(chosen)
            }
        })
}

/// The menu's chosen ID and possible refusal are from the same held snapshot.
pub fn menu_snapshot(agent: &str) -> (Vec<AgentMode>, Option<String>, Option<&'static str>) {
    with_store(|s| s.checked_snapshot(agent)).and_then(Result::ok).map(|(offered, chosen)| {
        let problem = choice_problem(&offered, chosen.as_ref());
        (offered, chosen.map(|choice| choice.id), problem)
    }).unwrap_or_default()
}

/// The mode the person chose for `agent`, including a withdrawn choice awaiting a new pick.
pub fn chosen_for(agent: &str) -> Option<String> {
    with_store(|store| store.chosen(agent)).flatten()
}

/// The person's choice from the mode menu (None: the agent's own default); false for a mode the agent never offered.
pub fn choose_for(agent: &str, id: Option<&str>) -> bool {
    with_store(|store| store.choose(agent, id)).unwrap_or(false)
}

/// A pointer press offers the classification that was actually drawn.
pub fn choose_offered_mode(agent: &str, id: &str, read_only: bool) -> bool {
    with_store(|store| store.choose_checked(agent, Some(id), Some(read_only)).unwrap_or(false)).unwrap_or(false)
}

/// The modes `agent` offered at its last session, for the mode menu.
pub fn offered_for(agent: &str) -> Vec<AgentMode> {
    with_store(|store| store.offered_by(agent)).unwrap_or_default()
}

#[cfg(test)]
#[path = "acp_modes_tests.rs"]
mod acp_modes_tests;
