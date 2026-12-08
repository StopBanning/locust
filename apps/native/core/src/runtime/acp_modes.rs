//! "Your own agent"'s own modes (round 32, Colin's ask 50): the modes an ACP agent lists when a session opens
//! (`session/new`'s `modes.availableModes`, ACP session-modes: `{id, name, description?}` beside `currentModeId`),
//! offered in the mode menu in the agent's own words, and the one the person chose set with `session/set_mode`. A mode
//! whose own words say it plans or asks keeps Locust's read-only lock: the agent is refused anything but reading.
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// The most modes an agent is offered for, and the longest name and description kept: what a menu can show.
const MOST_MODES: usize = 12;
const LONGEST_NAME: usize = 60;
const LONGEST_DESCRIPTION: usize = 200;
const LONGEST_ID: usize = 256;
const FILE_NAME: &str = "acp-modes.json";
const SCHEMA_VERSION: u64 = 1;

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
    path: PathBuf,
    known: Map<String, Value>,
}

fn mode_json(mode: &AgentMode) -> Value {
    json!({"id": mode.id, "name": mode.name, "description": mode.description})
}

fn mode_of(value: &Value) -> Option<AgentMode> {
    offered(&json!({"modes": {"availableModes": [value]}})).into_iter().next()
}

impl AcpModesStore {
    pub fn new(root: &Path) -> Self {
        Self { path: root.join(FILE_NAME), known: Map::new() }
    }
    pub fn load(&mut self) {
        let read: Value = std::fs::read_to_string(&self.path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null);
        self.known = if read["schemaVersion"] == SCHEMA_VERSION { read["agents"].as_object().cloned().unwrap_or_default() } else { Map::new() };
    }
    /// The modes `agent` offered at its last session; a choice it no longer offers is forgotten.
    pub fn remember(&mut self, agent: &str, modes: &[AgentMode]) {
        if modes.is_empty() && !self.known.contains_key(agent) {
            return;
        }
        let chosen = self.chosen(agent).filter(|id| modes.iter().any(|m| &m.id == id));
        self.known.insert(agent.into(), json!({"offered": modes.iter().map(mode_json).collect::<Vec<_>>(), "chosen": chosen}));
        self.persist();
    }
    /// The person's choice of one of the modes `agent` offered; false, and nothing kept, for a mode it never offered.
    pub fn choose(&mut self, agent: &str, id: Option<&str>) -> bool {
        let Some(entry) = self.known.get_mut(agent) else { return id.is_none() };
        if let Some(id) = id
            && !entry["offered"].as_array().into_iter().flatten().any(|m| m["id"] == id)
        {
            return false;
        }
        entry["chosen"] = json!(id);
        self.persist();
        true
    }
    pub fn chosen(&self, agent: &str) -> Option<String> {
        self.known.get(agent)?["chosen"].as_str().map(str::to_owned)
    }
    pub fn offered_by(&self, agent: &str) -> Vec<AgentMode> {
        self.known.get(agent).and_then(|e| e["offered"].as_array()).into_iter().flatten().filter_map(mode_of).collect()
    }
    /// Written whole beside the file and moved over it, so a reader never sees half of one; a failure is dropped.
    fn persist(&self) {
        let body = json!({"schemaVersion": SCHEMA_VERSION, "agents": Value::Object(self.known.clone())});
        let Ok(body) = serde_json::to_string_pretty(&body) else { return };
        let temp = PathBuf::from(format!("{}.{}.tmp", self.path.display(), std::process::id()));
        if std::fs::write(&temp, body).is_ok() && std::fs::rename(&temp, &self.path).is_err() {
            let _ = std::fs::remove_file(&temp);
        }
    }
}

/// This app's store, in its own data folder, loaded the first time it is wanted.
fn shared() -> Option<&'static Mutex<AcpModesStore>> {
    static SHARED: OnceLock<Option<Mutex<AcpModesStore>>> = OnceLock::new();
    SHARED
        .get_or_init(|| {
            let store = crate::store::Store::local().ok()?;
            let root = store.check(store.root()).ok()?;
            let mut kept = AcpModesStore::new(&root);
            kept.load();
            Some(Mutex::new(kept))
        })
        .as_ref()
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
    let mut store = shared()?.lock().ok()?;
    Some(f(&mut store))
}

/// Keeps the modes `agent` offered at a session it just opened; never fails a turn.
pub fn remember_offered(agent: &str, modes: &[AgentMode]) {
    with_store(|store| store.remember(agent, modes));
}

/// The mode the person chose for `agent`, if it still offers it.
pub fn chosen_for(agent: &str) -> Option<String> {
    with_store(|store| store.chosen(agent)).flatten()
}

/// The person's choice from the mode menu (None: the agent's own default); false for a mode the agent never offered.
pub fn choose_for(agent: &str, id: Option<&str>) -> bool {
    with_store(|store| store.choose(agent, id)).unwrap_or(false)
}

/// The modes `agent` offered at its last session, for the mode menu.
pub fn offered_for(agent: &str) -> Vec<AgentMode> {
    with_store(|store| store.offered_by(agent)).unwrap_or_default()
}

#[cfg(test)]
#[path = "acp_modes_tests.rs"]
mod acp_modes_tests;
