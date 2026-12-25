//! EACH RUNTIME'S OWN SLASH COMMANDS, IN THE `/` MENU (0.426, main/runtime-commands.ts).
//!
//! Claude Code lists every command it has, its own and the person's (`.claude/commands`, skills), with a description,
//! in the `commands_changed` records it sends at the start of a run. Locust used to drop that list; it is kept here,
//! once, outside every mission's record, and read by the composer's `/` menu. A message that starts with one of them
//! is sent as the command itself (`native::send_from`). OpenCode's list comes from its server (0.427); Codex never
//! lists its own, so its three are fixed here (0.428).
//!
//! Left out on purpose: the ones that change the person's own Claude Code setup outside the conversation. Model and
//! effort are the teammate's, set in Locust; config, mcp, output-style, agents and fast would rewrite settings.
use crate::store::Store;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Mutex;

/// The file, in the native data folder (Electron keeps `runtime-commands.json` in its own).
pub const FILE: &str = "runtime-commands.json";

/// Claude Code's commands that would change the person's own setup (HIDDEN_COMMANDS.claude).
pub const HIDDEN_CLAUDE: &[&str] = &[
    "model", "effort", "fast", "config", "mcp", "output-style", "agents", "login", "logout", "permissions", "hooks", "statusline",
    "theme", "vim", "terminal-setup", "privacy-settings", "upgrade", "install-github-app", "ide", "keybindings", "exit", "resume",
    "sandbox", "plugin", "add-dir", "memory", "auto-mode-setup",
];

/// The runtimes whose commands Locust can list and send (OpenCode's are all prompt templates, so none is hidden).
pub const COMMAND_RUNTIMES: [&str; 2] = ["claude", "opencode"];

/// What `/init` asks Codex to do: Locust's words, to the same end as its terminal's.
pub const CODEX_INIT_PROMPT: &str = "Create an AGENTS.md file at the root of this repository: a short guide for coding agents working here. Look at the project first. Cover how it is laid out, how to build, test and run it, the conventions its code follows, and anything a newcomer would likely get wrong. Keep it concise and specific to this repository. If an AGENTS.md already exists, improve it rather than replacing it.";

/// One of a runtime's own slash commands, as the CLI names and describes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandInfo {
    pub name: String,
    pub description: String,
    pub argument_hint: String,
}

impl CommandInfo {
    fn new(name: &str, description: &str, argument_hint: &str) -> Self {
        Self { name: name.into(), description: description.into(), argument_hint: argument_hint.into() }
    }
    fn to_json(&self) -> Value {
        json!({"name": self.name, "description": self.description, "argumentHint": self.argument_hint})
    }
}

/// Codex's own commands (0.428), which Codex never lists: its terminal draws them and sends each as a request of its
/// own. Only the ones that do work in a conversation are here.
pub fn codex_commands() -> Vec<CommandInfo> {
    vec![
        CommandInfo::new("review", "Review your current changes and find issues", "[what to review]"),
        CommandInfo::new("compact", "Summarize the conversation to prevent hitting the context limit", ""),
        CommandInfo::new("init", "Create an AGENTS.md file with instructions for Codex", ""),
    ]
}

fn name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, ':' | '.' | '_' | '-')
}

fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphanumeric()) && name.chars().count() <= 64 && name.chars().all(name_char)
}

/// The command a message names, when it starts with `/name` (and the name ends at a space or the end).
pub fn command_named(prompt: &str) -> Option<String> {
    let rest = prompt.trim_start().strip_prefix('/')?;
    let run: String = rest.chars().take_while(|c| name_char(*c)).collect();
    if !valid_name(&run) {
        return None;
    }
    match rest[run.len()..].chars().next() {
        None => Some(run),
        Some(c) if c.is_whitespace() => Some(run),
        Some(_) => None,
    }
}

/// What follows the command's name, trimmed: what a runtime is sent as the command's own message.
pub fn after_name(prompt: &str, name: &str) -> String {
    let trimmed = prompt.trim_start();
    trimmed.get(name.len() + 1..).unwrap_or("").trim().to_owned()
}

/// The list as a CLI sent it, bounded: at most 400, names a command could have, text cut short.
pub fn commands_from(value: &Value) -> Vec<CommandInfo> {
    let Some(rows) = value.as_array() else {
        return Vec::new();
    };
    let text = |field: &Value, max: usize| -> String {
        let Some(raw) = field.as_str() else {
            return String::new();
        };
        raw.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(max).collect()
    };
    rows.iter()
        .take(400)
        .filter_map(|entry| {
            let name = entry.as_object()?.get("name")?.as_str()?.trim();
            let name = name.strip_prefix('/').unwrap_or(name);
            valid_name(name).then(|| CommandInfo {
                name: name.to_owned(),
                description: text(&entry["description"], 240),
                argument_hint: text(&entry["argumentHint"], 80),
            })
        })
        .collect()
}

fn visible(runtime: &str, commands: &[CommandInfo]) -> Vec<CommandInfo> {
    commands.iter().filter(|c| !(runtime == "claude" && HIDDEN_CLAUDE.contains(&c.name.as_str()))).cloned().collect()
}

/// Writes of the file go one at a time: a run thread learning a list and a window reading it never see half of it.
static WRITING: Mutex<()> = Mutex::new(());

/// The kept lists, in a store.
pub struct RuntimeCommands<'a> {
    store: &'a Store,
}

pub fn for_store(store: &Store) -> RuntimeCommands<'_> {
    RuntimeCommands { store }
}

impl RuntimeCommands<'_> {
    /// None yet, or unreadable: the menu offers Locust's own until the next Claude run lists them.
    fn held(&self) -> BTreeMap<String, Vec<CommandInfo>> {
        let mut held = BTreeMap::new();
        // The native file once one was written; until then what Electron's app kept (read only, as its ledgers are).
        let Ok(body) = std::fs::read_to_string(self.store.root().join(FILE)).or_else(|_| std::fs::read_to_string(self.store.electron().join(FILE))) else {
            return held;
        };
        let Ok(parsed) = serde_json::from_str::<Value>(&body) else {
            return held;
        };
        for runtime in COMMAND_RUNTIMES {
            let Some(kept) = parsed["byRuntime"][runtime].as_array() else {
                continue;
            };
            let rows = kept
                .iter()
                .filter_map(|entry| {
                    let name = entry.as_object()?.get("name")?.as_str()?;
                    let string = |key: &str| entry[key].as_str().unwrap_or("").to_owned();
                    Some(CommandInfo { name: name.to_owned(), description: string("description"), argument_hint: string("argumentHint") })
                })
                .collect();
            held.insert(runtime.to_owned(), rows);
        }
        held
    }

    /// What a runtime's list holds, hidden ones and all, as it was kept (a test's way to say the same list again).
    #[cfg(test)]
    pub fn held_for_test(&self, runtime: &str) -> Vec<CommandInfo> {
        self.held().get(runtime).cloned().unwrap_or_default()
    }

    /// What each runtime offers, the hidden ones left out; Codex's three are always there.
    pub fn list(&self) -> BTreeMap<String, Vec<CommandInfo>> {
        let mut out: BTreeMap<String, Vec<CommandInfo>> =
            self.held().into_iter().map(|(runtime, commands)| (runtime.clone(), visible(&runtime, &commands))).collect();
        out.insert("codex".into(), codex_commands());
        out
    }

    /// A browser may read the already kept commands. No CLI is started by this read,
    /// and a damaged native file cannot masquerade as an empty list or Electron's older one.
    pub(crate) fn list_checked(&self) -> Result<BTreeMap<String, Vec<CommandInfo>>, String> {
        let file = crate::desk_reads::profile_json(self.store, FILE)?;
        let mut out = BTreeMap::new();
        if let Some(file) = file {
            if file["schemaVersion"] != 1 || !file["byRuntime"].is_object() {
                return Err("The saved commands could not be read.".into());
            }
            for runtime in COMMAND_RUNTIMES {
                if let Some(rows) = file["byRuntime"].get(runtime) {
                    if !rows.is_array() { return Err("The saved commands could not be read.".into()); }
                    out.insert(runtime.to_owned(), visible(runtime, &commands_from(rows)));
                }
            }
        }
        out.insert("codex".into(), codex_commands());
        Ok(out)
    }

    /// Take a runtime's list as its CLI sent it; true when it changed.
    pub fn set(&self, runtime: &str, commands: &[CommandInfo]) -> Result<bool, String> {
        if !COMMAND_RUNTIMES.contains(&runtime) {
            return Err(format!("{runtime} lists no commands of its own."));
        }
        let _writing = crate::invariants::gate(&WRITING);
        let mut held = self.held();
        if held.get(runtime).map(Vec::as_slice).unwrap_or(&[]) == commands {
            return Ok(false);
        }
        held.insert(runtime.to_owned(), commands.to_vec());
        let by_runtime: serde_json::Map<String, Value> =
            held.iter().map(|(k, v)| (k.clone(), Value::Array(v.iter().map(CommandInfo::to_json).collect()))).collect();
        self.store.save_json(FILE, &json!({"schemaVersion": 1, "byRuntime": by_runtime}))?;
        drop(_writing);
        // index.ts:3058–3061, 6931: a changed durable list tells the open window at once.
        list_changed();
        crate::engine_process::announce_runtime_commands_changed(self.store.root());
        crate::engine_api::changed();
        Ok(true)
    }

    /// Claude Code's commands before any run, read from Claude Code itself (`claude` as Locust starts it, in `folder`)
    /// and kept as a run's list is; `on_models` is told the models its answer lists. A list that changed moves
    /// `list_changes` (index.ts `runtime-commands-changed`), so the window reads the lists again.
    pub fn learn_claude(
        &self,
        claude: std::process::Command,
        folder: &std::path::Path,
        wait: crate::runtime::claude_commands::Wait,
        on_models: &mut dyn FnMut(Vec<Value>),
    ) -> Result<Vec<CommandInfo>, String> {
        let listed = crate::runtime::claude_commands::read_commands(claude, folder, wait, on_models)?;
        self.set("claude", &listed)?;
        Ok(listed)
    }

    /// OpenCode's commands, read from a server `opencode` starts (opencode::command's for the folder; `v2` for
    /// OpenCode 2, which lists none) and kept as Claude Code's are. On the shelf: the window's `/` menu refresh will
    /// call it, as Electron's `refreshListedCommands('opencode')` does when the window asks for the lists.
    pub fn learn_opencode(&self, opencode: std::process::Command, v2: bool) -> Result<Vec<CommandInfo>, String> {
        let listed = crate::runtime::opencode_commands::read_commands(opencode, v2, crate::runtime::opencode_commands::TIMEOUT)?;
        self.set("opencode", &listed)?;
        Ok(listed)
    }

    /// Whether a message is one of this runtime's commands, and so is sent as it is.
    pub fn is_command(&self, runtime: Option<&str>, prompt: &str) -> bool {
        let Some(name) = command_named(prompt) else {
            return false;
        };
        match runtime {
            Some("codex") => codex_commands().iter().any(|c| c.name == name),
            Some(runtime) if COMMAND_RUNTIMES.contains(&runtime) => {
                visible(runtime, self.held().get(runtime).map(Vec::as_slice).unwrap_or(&[])).iter().any(|c| c.name == name)
            }
            _ => false,
        }
    }
}

/// Claude Code was asked for its lists this session (index.ts:6910-6915, `commandsAsked`).
static CLAUDE_ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Moves when this process saves a changed list, or receives an invalidation from the shared engine.
static LIST_CHANGES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The feed's receipt, and a changed local write, use the same epoch. The existing window poll
/// already rereads when this moves; no new timer or work in the resting window.
pub(crate) fn list_changed() {
    LIST_CHANGES.fetch_add(1, std::sync::atomic::Ordering::Release);
}

/// The list revision this window has heard.
pub fn list_changes() -> u64 {
    LIST_CHANGES.load(std::sync::atomic::Ordering::SeqCst)
}

/// The lists the window shows, as it reads them (index.ts:6934-6939, the window's runtime-commands read): the first
/// read with Claude Code ready here asks it for its own in the background (`refreshListedCommands('claude')`), and with
/// them the models its picker lists, so both are there for the window's next read.
pub fn read_for_window(
    store: &Store,
    folder: &std::path::Path,
    claude_ready: bool,
    opencode_ready: Option<&str>,
    wake: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
) -> BTreeMap<String, Vec<CommandInfo>> {
    let (asking, at) = (store.clone(), folder.to_path_buf());
    let claude_wake = wake.clone();
    ask_claude_once_with(claude_ready, move || {
        let learned = crate::runtime::claude::bare_command(&at)
            .map_err(|e| e.to_string())
            .and_then(|claude| learn_claude_for_window(&asking, claude, &at, crate::runtime::claude_commands::Wait::default()));
        if let Err(why) = learned {
            crate::diagnostic_log::note(asking.root(), "runtime-commands", &format!("could not list claude's commands: {why}"));
        }
        if let Some(wake) = claude_wake {wake();}
    });
    if let Some(version) = opencode_ready {
        let (asking, at) = (store.clone(),folder.to_path_buf());
        opencode_asks().ask(version.to_owned(), move || {
            let keep=refresh_opencode(&asking,&at,
                || crate::agents::discover_for_start(Some("opencode")).into_iter().find(|agent|agent.id=="opencode"),
                || crate::runtime::discovery::find_named("opencode").map_err(|why|why.to_string()),
                |store,folder,path,version|{
                    let command=crate::runtime::opencode::command_for_version(path,version,folder,
                        crate::approval::Mode::Ask,store,false).map_err(|why|why.to_string())?;
                    for_store(store).learn_opencode(command,false).map(|_|())
                });
            if let Some(wake)=wake {wake();}
            keep
        });
    }
    for_store(store).list()
}

/// The session owns one active request. A later discovered version is
/// queued behind an outstanding list, never racing a V1 save with a V2 clear.
type OpenCodeAsk = Box<dyn FnOnce() -> bool + Send>;
#[derive(Default)]
struct OpenCodeRequests {
    asked: Option<String>,
    active: Option<String>,
    next: Option<(String, OpenCodeAsk)>,
}
#[derive(Default)]
struct OpenCodeAsks(Mutex<OpenCodeRequests>);
fn opencode_asks()->&'static std::sync::Arc<OpenCodeAsks>{
    static ASK:std::sync::OnceLock<std::sync::Arc<OpenCodeAsks>>=std::sync::OnceLock::new();
    ASK.get_or_init(Default::default)
}
impl OpenCodeAsks {
    fn ask(self:&std::sync::Arc<Self>,version:String,run:impl FnOnce()->bool+Send+'static)->bool{
        let mut state=crate::invariants::lock(&self.0);
        if state.active.as_deref()==Some(version.as_str()){state.next=None;return false;}
        if state.next.as_ref().is_some_and(|(v,_)|v==&version){return false;}
        if state.active.is_some(){
            state.next=Some((version,Box::new(run)));
            return true;
        }
        if state.asked.as_deref()==Some(version.as_str()){return false;}
        state.active=Some(version.clone());
        drop(state);
        let owner=self.clone();
        std::thread::spawn(move||{
            let mut job:(String,OpenCodeAsk)=(version,Box::new(run));
            loop {
                let (version,run)=job;
                let keep=std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).unwrap_or(false);
                let mut state=crate::invariants::lock(&owner.0);
                state.asked=keep.then_some(version);
                match state.next.take(){
                    Some(next)=>{
                        state.active=Some(next.0.clone());
                        job=next;
                    }
                    None=>{state.active=None;break;}
                }
            }
        });
        true
    }
}

/// index.ts:6915–6932. Discovery is checked again before using the
/// executable. Unknown/unready remains eligible for the next reading.
/// V2 has no command server: remove an old V1 list without starting one.
fn refresh_opencode(
    store:&Store,folder:&std::path::Path,
    discover:impl FnOnce()->Option<crate::agents::Found>,
    executable:impl FnOnce()->Result<std::path::PathBuf,String>,
    learn:impl FnOnce(&Store,&std::path::Path,std::path::PathBuf,&str)->Result<(),String>
)->bool {
    let Some(found)=discover().filter(|agent|agent.id=="opencode"&&agent.installed&&agent.ready) else{return false;};
    let Some(version)=found.version.as_deref() else{return false;};
    let Ok(path)=executable() else{return false;};
    if crate::runtime::opencode::version_uses_acp(version){
        if let Err(why)=for_store(store).set("opencode",&[]){
            crate::diagnostic_log::note(store.root(),"runtime-commands",&format!("could not clear opencode's commands: {why}"));
        }
        return false;
    }
    if crate::runtime::opencode::version_major(version)!=Some(1){return false;}
    if let Err(why)=learn(store,folder,path,version){
        crate::diagnostic_log::note(store.root(),"runtime-commands",&format!("could not list opencode's commands: {why}"));
    }
    true
}

/// refreshListedCommands's gate (index.ts:6912-6920): once a session, and not before Claude Code is ready, when it is
/// asked again the next time. True when it asked; `ask` runs on a thread of its own, as Electron's does not wait for it.
pub fn ask_claude_once_with(ready: bool, ask: impl FnOnce() + Send + 'static) -> bool {
    if !ready || CLAUDE_ASKED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return false;
    }
    std::thread::spawn(ask);
    true
}

/// readClaudeCommands with `onModels: adoptClaudeListed` (index.ts:6929): Claude Code's commands kept as a run's are,
/// and the models its own picker lists held for the catalog (models::adopt_claude_listed).
pub fn learn_claude_for_window(
    store: &Store,
    claude: std::process::Command,
    folder: &std::path::Path,
    wait: crate::runtime::claude_commands::Wait,
) -> Result<Vec<CommandInfo>, String> {
    for_store(store).learn_claude(claude, folder, wait, &mut |models| {
        crate::models::adopt_claude_listed(models);
    })
}

/// Under test: Claude Code not yet asked this session, as a fresh window finds it, once the guard goes.
#[cfg(any(test, feature = "test-hooks"))]
pub struct AskedAgain;

#[cfg(any(test, feature = "test-hooks"))]
impl Drop for AskedAgain {
    fn drop(&mut self) {
        CLAUDE_ASKED.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

/// A list a run learned, kept in the engine's store. A store that cannot be written is not the run's trouble.
pub fn keep_learned(runtime: &str, commands: &[CommandInfo]) -> bool {
    let Some(store) = crate::native::store() else {
        return false;
    };
    for_store(&store).set(runtime, commands).unwrap_or(false)
}

#[cfg(test)]
#[path = "runtime_commands_tests.rs"]
mod tests;
