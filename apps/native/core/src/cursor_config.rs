//! A Cursor run leaves the person's own Cursor as it found it (Electron's `main/cursor-default-model.ts`).
//!
//! `cursor-agent --model X` does not choose a model for one run: it saves X as the person's Cursor default in
//! `~/.cursor/cli-config.json`. Only the three model fields are touched (`model`, `selectedModel`,
//! `modelSelectionHistory`). The file also holds the person's Cursor sign-in: it is read and written back whole, never
//! looked at, copied or logged, and the kept copy holds the three model fields alone.
//!
//! Put back only when the default is still the model the run chose; if the person switched models meanwhile, theirs
//! stands. With runs overlapping, the state before the FIRST is what the LAST puts back. What was kept is also written
//! to `kept_file`, so a Locust that quit mid-run puts it back on its next start (`recover`).

use serde_json::{Map, Value};
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

const FIELDS: [&str; 3] = ["model", "selectedModel", "modelSelectionHistory"];

#[derive(Clone)]
struct Kept {
    fields: Map<String, Value>,
    /// Every model named while runs overlapped: Cursor may have saved any of them last.
    run_models: Vec<String>,
}

impl Kept {
    fn to_json(&self) -> String {
        let mut o = Map::new();
        o.insert("fields".into(), Value::Object(self.fields.clone()));
        o.insert("runModel".into(), self.run_models.last().cloned().map_or(Value::Null, Value::String));
        o.insert("runModels".into(), Value::Array(self.run_models.iter().cloned().map(Value::String).collect()));
        Value::Object(o).to_string()
    }
}

/// The model id a run names, without its bracketed options: `composer-2.5[fast=true]` is `composer-2.5`.
pub fn base_model_id(model: &str) -> String {
    match model.find('[') {
        Some(i) => model[..i].trim().to_owned(),
        None => model.trim().to_owned(),
    }
}

/// Whether the id Cursor saved is the model a run named. Cursor saves the BASE id with the rest as parameters
/// (measured: `composer-2.5-fast` was saved as `composer-2.5` with `fast=true`).
pub fn named_model(run_model: &str, saved_id: Option<&str>) -> bool {
    let Some(saved) = saved_id else { return false };
    let ran = base_model_id(run_model).to_lowercase();
    let saved = saved.to_lowercase();
    ran == saved || ran.starts_with(&format!("{saved}-")) || saved.starts_with(&format!("{ran}-"))
}

fn id_of(value: Option<&Value>) -> Option<String> {
    value?.get("modelId")?.as_str().map(str::to_owned)
}

fn read(path: &PathBuf) -> Option<(String, Map<String, Value>)> {
    let text = fs::read_to_string(path).ok()?;
    match serde_json::from_str::<Value>(&text).ok()? {
        Value::Object(map) => Some((text, map)),
        _ => None,
    }
}

fn fields_of(config: &Map<String, Value>) -> Map<String, Value> {
    let mut out = Map::new();
    for f in FIELDS {
        if let Some(v) = config.get(f) {
            out.insert(f.into(), v.clone());
        }
    }
    out
}

#[derive(Default)]
struct State {
    active: usize,
    kept: Option<Kept>,
}

pub struct CursorDefaultModel {
    file: PathBuf,
    kept_file: PathBuf,
    state: Mutex<State>,
}

impl CursorDefaultModel {
    pub fn new(file: PathBuf, kept_file: PathBuf) -> Self {
        Self { file, kept_file, state: Mutex::new(State::default()) }
    }

    /// Before a Cursor run that names `run_model`.
    pub fn before(&self, run_model: &str) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if s.active == 0 {
            // What an earlier run could not put back is the person's own choice, not what the file says now.
            self.finish_earlier();
            s.kept = read(&self.file).map(|(_, c)| Kept { fields: fields_of(&c), run_models: vec![run_model.to_owned()] });
        } else if let Some(k) = s.kept.as_mut() {
            // Whichever run Cursor saved last is what the default will show when the last ends.
            if !k.run_models.iter().any(|m| m == run_model) {
                k.run_models.push(run_model.to_owned());
            }
        }
        if let Some(k) = &s.kept {
            let _ = fs::write(&self.kept_file, k.to_json());
        }
        s.active += 1;
    }

    /// After it ends, however it ended.
    pub fn after(&self) {
        let record = {
            let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
            s.active = s.active.saturating_sub(1);
            if s.active > 0 {
                return;
            }
            s.kept.take()
        };
        if record.is_some_and(|k| self.put_back(&k)) {
            let _ = fs::remove_file(&self.kept_file);
        }
    }

    /// At start: finish what a Locust that quit mid-run could not.
    pub fn recover(&self) {
        let s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if s.active == 0 {
            self.finish_earlier();
        }
    }

    fn finish_earlier(&self) {
        let Ok(text) = fs::read_to_string(&self.kept_file) else { return };
        let record = serde_json::from_str::<Value>(&text).ok().and_then(|v| {
            let mut run_models: Vec<String> = v.get("runModels").and_then(Value::as_array).into_iter().flatten()
                .filter_map(Value::as_str).map(str::to_owned).collect();
            if run_models.is_empty() {
                run_models.push(v.get("runModel")?.as_str()?.to_owned());
            }
            let fields = v.get("fields").and_then(Value::as_object).cloned().unwrap_or_default();
            Some(Kept { fields, run_models })
        });
        // Kept while Cursor's settings cannot be read: the next start tries again.
        if record.is_none_or(|k| self.put_back(&k)) {
            let _ = fs::remove_file(&self.kept_file);
        }
    }

    /// False when it could not be done or known, so the record is kept.
    fn put_back(&self, record: &Kept) -> bool {
        let Some((text, config)) = read(&self.file) else { return !self.file.exists() };
        let current = fields_of(&config);
        let same = |f: &str| current.get(f).unwrap_or(&Value::Null) == record.fields.get(f).unwrap_or(&Value::Null);
        if FIELDS.iter().all(|f| same(f)) {
            return true;
        }
        let saved = [id_of(current.get("model")), id_of(current.get("selectedModel"))];
        let named = record.run_models.iter().any(|ran| saved.iter().any(|id| named_model(ran, id.as_deref())));
        if !named {
            return true; // the person chose another model themselves: theirs stands
        }
        let mut restored = config.clone();
        for f in FIELDS {
            match record.fields.get(f) {
                Some(v) => {
                    restored.insert(f.into(), v.clone());
                }
                None => {
                    restored.shift_remove(f);
                }
            }
        }
        // Written the way Cursor writes it: its own indent, no final newline unless the file had one.
        let indent = text
            .strip_prefix("{\n")
            .or_else(|| text.strip_prefix("{\r\n"))
            .map(|r| r.chars().take_while(|c| *c == ' ').count())
            .unwrap_or(0);
        let mut body = if indent == 0 {
            Value::Object(restored).to_string()
        } else {
            serde_json::to_string_pretty(&Value::Object(restored))
                .unwrap_or_default()
                .lines()
                .map(|l| {
                    let lead = l.chars().take_while(|c| *c == ' ').count();
                    format!("{}{}", " ".repeat(lead / 2 * indent), &l[lead..])
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        if text.ends_with('\n') {
            body.push('\n');
        }
        // The file a link leads to, with the permissions it had: it holds the person's sign-in.
        let file = fs::canonicalize(&self.file).unwrap_or_else(|_| self.file.clone());
        let tmp = file.with_extension(format!("json.locust-{}.tmp", std::process::id()));
        let done = fs::metadata(&file)
            .and_then(|was| {
                fs::write(&tmp, "")?;
                #[cfg(unix)]
                fs::set_permissions(&tmp, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
                fs::write(&tmp, &body)?;
                fs::set_permissions(&tmp, was.permissions())?;
                fs::rename(&tmp, &file)
            })
            .is_ok();
        if !done {
            let _ = fs::remove_file(&tmp);
        }
        done
    }
}

fn home_cursor_cli_config() -> Option<PathBuf> {
    crate::home_folder::path().map(|h| h.join(".cursor").join("cli-config.json"))
}

fn shared_default_model(store_root: &std::path::Path) -> Option<&'static CursorDefaultModel> {
    static GUARD: std::sync::OnceLock<CursorDefaultModel> = std::sync::OnceLock::new();
    let cli_config = home_cursor_cli_config()?;
    Some(GUARD.get_or_init(|| {
        CursorDefaultModel::new(cli_config, store_root.join("cursor-default-model.json"))
    }))
}

fn shared_connector_keeper(store_root: &std::path::Path) -> &'static crate::cursor_config_allow::CursorConnectorKeeper {
    static KEEPER: std::sync::OnceLock<crate::cursor_config_allow::CursorConnectorKeeper> =
        std::sync::OnceLock::new();
    KEEPER.get_or_init(|| {
        crate::cursor_config_allow::CursorConnectorKeeper::new(
            std::sync::Arc::new(crate::cursor_config_allow::FsAllowIo),
            Some(std::sync::Arc::new(crate::cursor_config_allow::FileHoldStore(
                store_root.join("cursor-connector-holds.json"),
            ))),
        )
    })
}

fn shared_connector_cache() -> &'static crate::cursor_config_allow::CursorConnectorCache {
    static CACHE: std::sync::OnceLock<crate::cursor_config_allow::CursorConnectorCache> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(|| {
        let now: crate::cursor_config_allow::Clock = std::sync::Arc::new(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0)
        });
        crate::cursor_config_allow::CursorConnectorCache::new(
            std::sync::Arc::new(crate::cursor_config_allow::run_cursor_mcp_list),
            now,
        )
    })
}

/// The connectors this machine's Cursor CLI can call, named for a Cursor teammate's brief (peer-exchange.ts
/// `readyConnectors`, `cursorReadyConnectors`): the same held reading as the connector rules, so a run pays for one
/// `mcp list` at most every five minutes. None when there are none or the CLI cannot say. A test build never runs the
/// CLI: it answers what the test set on its own thread.
pub fn ready_connectors() -> Option<String> {
    #[cfg(test)]
    return READY_FOR_TEST.with(|held| held.borrow().clone());
    #[cfg(not(test))]
    {
        if cfg!(feature = "test-hooks") {
            return None;
        }
        shared_connector_cache().ready_connectors()
    }
}

/// Whether a live Edit run holds Cursor's connector rules in `workspace`'s `.cursor/cli.json` (index.ts
/// `connectorsHeldIn`). Cursor reads them from the folder, not the run, so while one does, any Cursor turn there may use
/// the person's connectors (codex-mission.ts:2540-2547, 0.825).
pub fn connectors_held_in(store_root: &std::path::Path, workspace: &std::path::Path) -> bool {
    #[cfg(test)]
    if HELD_FOR_TEST.with(|held| held.borrow().as_deref() == Some(workspace)) {
        return true;
    }
    shared_connector_keeper(store_root).holds(workspace)
}

#[cfg(test)]
thread_local! {
    /// What `ready_connectors` answers on this test's thread.
    pub static READY_FOR_TEST: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
    /// The folder where a live Edit run holds Cursor's connector rules, on this test's thread.
    pub static HELD_FOR_TEST: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// Recover any Cursor default-model or connector-rule state left behind by an earlier Locust that quit mid-run,
/// and warm Cursor's connector list in the background so the first turn does not wait.
/// codex-mission.ts: Cursor's connector rules are added only for an edit run (`effectiveSandbox === 'workspace-write'`):
/// Auto already allows everything, and Ask and Plan must ask before a connector.
pub fn adds_connector_rules(runtime: &str, mode: crate::approval::Mode) -> bool {
    runtime == "cursor" && crate::runtime::cursor::sandbox_for(mode) == "workspace-write"
}

pub fn recover_on_startup(store_root: &std::path::Path) {
    if cfg!(any(test, feature = "test-hooks")) {
        return;
    }
    if let Some(guard) = shared_default_model(store_root) {
        guard.recover();
    }
    shared_connector_keeper(store_root).recover();
    warm_aside(|| crate::runtime::discovery::find_named("cursor-agent").is_ok(), || shared_connector_cache().warm());
}

/// Whether this computer has Cursor's CLI and, when it has, its connector list warmed, on a thread of their own: the
/// window's setup calls `recover_on_startup` before the window exists, and the lookup can wait on npm (a PATH miss asks
/// `npm config get prefix` for npm's bin folder, as long as npm takes to start), so the first frame waited with it
/// (round 33, Colin's ask 49: a one-second npm put a second on `--startup-times`' setup). The first Cursor turn needs
/// neither done: its connector list is read then if it is not held yet. None when no thread could be started, and then
/// nothing is warmed.
fn warm_aside(
    installed: impl FnOnce() -> bool + Send + 'static,
    warm: impl FnOnce() + Send + 'static,
) -> Option<std::thread::JoinHandle<()>> {
    std::thread::Builder::new()
        .name("cursor-warm".into())
        .spawn(move || {
            if installed() {
                warm();
            }
        })
        .ok()
}

/// Per-run guard for Cursor turns: saves/restores `~/.cursor/cli-config.json`'s default model and merges/releases
/// `Mcp(<server>:*)` connector allow rules in `<workspace>/.cursor/cli.json` outside Auto.
pub struct CursorRunGuard {
    model_guard: Option<&'static CursorDefaultModel>,
    connector_grant: Option<crate::cursor_config_allow::CursorConnectorGrant>,
}

impl CursorRunGuard {
    pub fn begin(
        store_root: &std::path::Path,
        runtime: &str,
        workspace: &std::path::Path,
        mode: crate::approval::Mode,
        model: Option<&str>,
    ) -> Self {
        // Never in any test build (the app's tests turn on test-hooks): a test must not touch the real ~/.cursor.
        if cfg!(any(test, feature = "test-hooks")) || runtime != "cursor" {
            return Self { model_guard: None, connector_grant: None };
        }
        let model_guard = model
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .and_then(|m| {
                let g = shared_default_model(store_root)?;
                g.before(m);
                Some(g)
            });
        let connector_grant = if adds_connector_rules(runtime, mode) {
            let names = shared_connector_cache().configured_connector_names();
            let refs: Vec<&str> = names.iter().map(String::as_str).collect();
            Some(shared_connector_keeper(store_root).allow(workspace, &refs))
        } else {
            None
        };
        Self { model_guard, connector_grant }
    }

    pub fn end(mut self) {
        self.finish();
    }

    fn finish(&mut self) {
        if let Some(g) = self.model_guard.take() {
            g.after();
        }
        if let Some(grant) = self.connector_grant.take() {
            grant.release();
        }
    }
}

impl Drop for CursorRunGuard {
    fn drop(&mut self) {
        self.finish();
    }
}

#[cfg(test)]
#[path = "cursor_config_tests.rs"]
mod tests;
