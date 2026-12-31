//! M2: the native engine behind the window. No Electron, no MCP door, no Node.
//!
//! * `roster` reads Electron's `teammates.json` READ-ONLY (shape from `apps/desktop/src/main/teammate-store.ts`).
//! * `send` starts or continues a Codex/Claude turn: a new native ledger (`ledger_write`), the runtime,
//!   all on a thread of its own. Approvals raise a card the window answers. The window tails the ledger file.
//! * `stop` asks the turn this process started to interrupt; the runtime records it as cancelled.
//!
//! Every write goes through `store::Store`, which refuses Electron's data folder. Nothing here opens a credential.
use crate::{
    approval::{Answer, Channel, Decision, Mode, Request as ApprovalRequest},
    engine::{self, Started, Teammate},
    ledger::{self, Tail},
    ledger_write::{Continuation, LedgerWriter},
    runtime::{
        Runtime, Turn, antigravity::Antigravity, claude::Claude, codex::Codex, copilot::Copilot,
        cursor::Cursor, events::Normalizer, kilo::Kilo, muse::Muse, opencode::OpenCode,
    },
    store::Store,
};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    io,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// Which engine the window is using. Shown in the status line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Door,
    Native,
}
impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Door => "Engine: Locust door",
            Kind::Native => "Engine: native",
        }
    }
}

/// `runs_in` of a teammate native cannot run yet; the window words it "runs in Locust for now".
pub const IN_LOCUST: &str = "in-locust";

/// Native is the engine by default, whether or not Electron is up: a double-clicked app has no environment, and this
/// is the Locust the person runs. Only `LOCUST_NATIVE_ENGINE=0` hands the window to Electron's engine (through `choose`).
pub fn forced() -> bool {
    native_by_default(std::env::var_os("LOCUST_NATIVE_ENGINE").as_deref())
}

/// `forced`'s reading of `LOCUST_NATIVE_ENGINE`: anything but exactly "0" (unset, empty, "1", a typo) means native.
fn native_by_default(value: Option<&std::ffi::OsStr>) -> bool {
    value.is_none_or(|v| v != "0")
}

/// Item 1, as a pure decision: native unless `LOCUST_NATIVE_ENGINE=0` (`forced` is false only then); with it, the
/// door while it answers, and native only when the door is unreachable (a door that answered and refused is not down).
/// When native has nothing either, the door's own words are shown.
pub fn choose(
    forced: bool,
    door: impl FnOnce() -> Result<Vec<Teammate>, String>,
    native: impl FnOnce() -> Result<Vec<Teammate>, String>,
) -> Result<(Kind, Vec<Teammate>), String> {
    if forced {
        return native().map(|team| (Kind::Native, team));
    }
    match door() {
        Ok(team) => Ok((Kind::Door, team)),
        Err(words) if door_unreachable(&words) => {
            native().map(|team| (Kind::Native, team)).map_err(|_| words)
        }
        Err(words) => Err(words),
    }
}

/// The door could not be reached at all (not: it answered and refused).
pub fn door_unreachable(words: &str) -> bool {
    words == engine::NOT_ON
        || words == engine::DOWN
        || words.starts_with("Locust's data folder could not be found")
}

/// Can native run this teammate? Named Codex and Claude Code accounts run natively with their own login home;
/// the person's own OpenCode API routes still say they run in Locust for now (own-models.ts).
pub fn supported(t: &Teammate) -> bool {
    if t.account.is_some() && !matches!(t.runtime.as_deref(), Some("codex" | "claude")) {
        return false;
    }
    matches!(
        t.runtime.as_deref(),
        Some("codex")
            | Some("claude")
            | Some("acp")
            | Some("opencode")
            | Some("kilo")
            | Some("cursor")
            | Some("copilot")
            | Some("antigravity")
            | Some("muse")
            | Some("apple")
    ) && t.runs_in != IN_LOCUST
}

/// The OpenCode CLI a run's command starts: the version discovery named, else 2 for the ACP protocol.
fn opencode_cli_version(command: &std::process::Command) -> Option<String> {
    command
        .get_envs()
        .find(|(k, _)| *k == "LOCUST_NATIVE_OPENCODE_VERSION")
        .and_then(|(_, v)| v.map(|v| v.to_string_lossy().into_owned()))
        .or_else(|| crate::runtime::opencode::uses_acp(command).then(|| "2.0.0".to_owned()))
}

/// Electron's `setsItselfUp` for this start (codex-mission.ts:1762, index.ts:2960): OpenCode 1 before its first-start
/// install has run here. In tests, only what the test says (`hooks::SETS_ITSELF_UP`).
fn turn_sets_itself_up(runtime: &str, command: &std::process::Command) -> bool {
    #[cfg(any(test, feature = "test-hooks"))]
    {
        let _ = command;
        crate::invariants::lock(&hooks::SETS_ITSELF_UP).is_some_and(|says| says(runtime))
    }
    #[cfg(not(any(test, feature = "test-hooks")))]
    {
        crate::start_timing::sets_itself_up(runtime, opencode_cli_version(command).as_deref(), || {
            crate::opencode_first_start::shared().will_set_up()
        })
    }
}

// ---- test hooks: one place, compiled only into tests (and the window's tests, through the test-hooks feature) -------------------------------------------------------------
#[cfg(any(test, feature = "test-hooks"))]
pub mod hooks {
    use super::*;
    /// The two independent receipts awaited by the mounted relay witness.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn relay_owner_receipt(store: &Store, teammate: &str) -> Option<String> {
        crate::people::hub_of(store, teammate).filter(|id|
            crate::people::owner_of(store, id).as_deref() == Some(teammate))
    }
    pub static LOCK: Mutex<()> = Mutex::new(());
    pub static STATE: Mutex<(Option<Store>, Option<(PathBuf, Vec<String>)>)> =
        Mutex::new((None, None));
    /// While set, a turn whose end is recorded is held before the engine lets go of it, as its disk observation and
    /// share can hold it (the-next-turn-is-not-refused-while-the-last-winds-down).
    pub static HOLD_WIND_DOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    /// The turns that have reached that hold: every record their end writes before the wind-down is on disk, so a
    /// test reading their ledger now reads what the window will keep reading.
    pub static AT_WIND_DOWN: Mutex<Vec<String>> = Mutex::new(Vec::new());
    /// Fired once, after a turn has left `running_ids` and before its ending says whether it carries the turn on
    /// (a-plan-that-runs-out-is-carried-on.test.ts: carry on runs before the limit toast).
    pub static BEFORE_CARRY_ON: Mutex<Option<Box<dyn FnOnce(&str) + std::marker::Send>>> = Mutex::new(None);
    /// Fired once when `record_disk_observation` is about to take the after-snapshot (`qa-0365-concurrency.test.ts`).
    pub static ON_AFTER_DISK: Mutex<Option<Box<dyn FnOnce() + std::marker::Send>>> = Mutex::new(None);
    #[cfg(test)]
    pub(super) static ON_BEFORE_CHECKPOINT: Mutex<Option<Box<dyn FnOnce() + std::marker::Send>>> = Mutex::new(None);
    /// Fired once on the turn's thread after the start is timed as starting the runtime, before the runtime is run.
    #[cfg(test)]
    pub(crate) static ON_BEFORE_RUNTIME: Mutex<Option<Box<dyn FnOnce() + std::marker::Send>>> = Mutex::new(None);
    /// Held by the account admission witness after environment selection, before a run is registered.
    pub static ON_ACCOUNT_START: Mutex<Option<Box<dyn FnOnce() + std::marker::Send>>> = Mutex::new(None);
    /// Held after registration and durable ownership, before launching a
    /// fixture runtime: the pending outside Send now has its exact address.
    pub static ON_REGISTERED_START: Mutex<Option<Box<dyn FnOnce(&str) + std::marker::Send>>> = Mutex::new(None);
    /// Test-only cut between the running list and named account registration release.
    #[cfg(test)]
    pub(super) static BEFORE_ACCOUNT_RELEASE: Mutex<Option<Box<dyn FnOnce() + std::marker::Send>>> = Mutex::new(None);
    /// Fired once with the new turn's ledger, after its record is made and before the messages it was shown are linked.
    #[cfg(test)]
    pub(super) static BEFORE_PEER_LINKS: Mutex<Option<Box<dyn FnOnce(&Path) + std::marker::Send>>> = Mutex::new(None);
    /// While set, a hooked OpenCode run carries the OpenCode 1 config its own command would have (the fake's argv still
    /// stands in for OpenCode's).
    #[cfg(test)]
    pub(super) static OPENCODE_ONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    /// Fired once with what the relay is handed when a turn's shares are posted, and the turn's ledger, just before.
    #[cfg(test)]
    pub(super) static ON_SHARED: Mutex<Option<SharedHook>> = Mutex::new(None);
    #[cfg(test)]
    pub(super) type SharedHook = Box<dyn FnOnce(&crate::relay::SharingMission, &[crate::relay::RelayedMessage], &Path) + std::marker::Send>;
    /// Fired once with a turn's command, once its config and folder are set and before it is launched.
    #[cfg(test)]
    pub(super) static AFTER_COMMAND: Mutex<Option<Box<dyn FnOnce(&Command) + std::marker::Send>>> = Mutex::new(None);
    /// Which runtimes set themselves up on their first start, while set (Electron's injected `setsItselfUp`). Unset,
    /// none does: a test never reads this machine's OpenCode folder.
    pub static SETS_ITSELF_UP: Mutex<Option<fn(&str) -> bool>> = Mutex::new(None);
    /// What a start's readiness is asked through while a test holds the engine. None: the fake stands in for the
    /// runtime, and nothing is asked.
    pub static READINESS: Mutex<Option<Arc<crate::agents::StartReadiness>>> = Mutex::new(None);
    /// What a `/context` run answers while set, in place of Claude Code (Electron's `LOCUST_CONTEXT_FIXTURE_PATH`).
    pub static CLAUDE_CONTEXT_RUN: Mutex<Option<Arc<crate::claude_context::Run>>> = Mutex::new(None);
    /// Serialises tests that point the engine at a temporary store and a fake `codex`.
    pub struct Guard {
        _lock: std::sync::MutexGuard<'static, ()>,
    }
    pub fn install(store: Store, command: Option<(PathBuf, Vec<String>)>) -> Guard {
        let guard = Guard {
            _lock: LOCK.lock().unwrap_or_else(|e| e.into_inner()),
        };
        // Whatever the last holder left still ending is done before this test's state is set.
        settle_turn_threads();
        clear_poison();
        super::reset_relay_state();
        super::reset_shutdown_receipt();
        super::CLOSING.store(false, std::sync::atomic::Ordering::SeqCst);
        #[cfg(test)]
        OPENCODE_ONE.store(false, std::sync::atomic::Ordering::SeqCst);
        #[cfg(test)]
        {
            *crate::invariants::lock(&AFTER_COMMAND) = None;
            *crate::invariants::lock(&BEFORE_ACCOUNT_RELEASE) = None;
        }
        *crate::invariants::lock(&ON_ACCOUNT_START) = None;
        *crate::invariants::lock(&ON_REGISTERED_START) = None;
        crate::runtime::opencode_config::FAIL_V2_GUARD.with(|f| f.set(false));
        *crate::invariants::lock(&STATE) = (Some(store), command);
        *crate::invariants::lock(&SETS_ITSELF_UP) = None;
        *crate::invariants::lock(&READINESS) = None;
        *crate::invariants::lock(&ON_AFTER_DISK) = None;
        *crate::invariants::lock(&BEFORE_CARRY_ON) = None;
        *crate::invariants::lock(&CLAUDE_CONTEXT_RUN) = None;
        guard
    }
    impl Drop for Guard {
        fn drop(&mut self) {
            // Tests that use the engine hold LOCK one at a time, so every turn still running is this test's: stop it
            // and wait for its ending, so no turn outlives its test into the next one.
            super::with_running(|m| m.values().for_each(|f| f.store(true, std::sync::atomic::Ordering::Relaxed)));
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
            while super::with_running(|m| !m.is_empty()) && std::time::Instant::now() < deadline {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            // A turn leaves the running list before its thread has done its ending: the relay's hand-off and its
            // cap, the rooms, Scout, carry-on. Wait for that too, stopping any turn the ending starts, or it acts on
            // the next test's store and makes a relay in the next test's state.
            settle_turn_threads();
            clear_poison();
            super::reset_relay_state();
            super::CLOSING.store(false, std::sync::atomic::Ordering::SeqCst);
            crate::runtime::opencode_config::FAIL_V2_GUARD.with(|f| f.set(false));
            *crate::invariants::lock(&STATE) = (None, None);
            *crate::invariants::lock(&SETS_ITSELF_UP) = None;
            *crate::invariants::lock(&READINESS) = None;
            *crate::invariants::lock(&ON_AFTER_DISK) = None;
            *crate::invariants::lock(&BEFORE_CARRY_ON) = None;
            *crate::invariants::lock(&ON_ACCOUNT_START) = None;
            *crate::invariants::lock(&ON_REGISTERED_START) = None;
        }
    }
    /// An empty saved-rules store for a test that asks for approval and expects a card. It holds LOCK as `install` does,
    /// so a rules test's saved allow can never answer this test's request: on 24 Nov a rules test's "git status" allow,
    /// read through the shared hook, left approval_declined_tests waiting forever for its card in a whole-package run.
    pub struct NoSavedRules {
        _guard: Guard,
        root: PathBuf,
    }
    impl Drop for NoSavedRules {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
    pub fn no_saved_rules() -> NoSavedRules {
        let root = std::env::temp_dir().join(format!("locust-no-rules-{}", crate::invariants::unique_nanos()));
        std::fs::create_dir_all(root.join("electron")).unwrap();
        let store = Store::new(root.join("native"), root.join("electron")).unwrap();
        NoSavedRules { _guard: install(store, None), root }
    }
    /// Every turn thread, its ending included, is gone: turns still running are told to stop, again each time, since an
    /// ending can start another (a relay's next hop). Bounded, as the load limit bounds a test's waits; past it the
    /// count is said rather than hidden, and the guard goes on.
    fn settle_turn_threads() {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while super::TURN_THREADS.load(std::sync::atomic::Ordering::SeqCst) > 0 {
            super::with_running(|m| m.values().for_each(|f| f.store(true, std::sync::atomic::Ordering::Relaxed)));
            if std::time::Instant::now() >= deadline {
                eprintln!(
                    "{} turn thread(s) still ending after 60 s; the next test may see them",
                    super::TURN_THREADS.load(std::sync::atomic::Ordering::SeqCst)
                );
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    /// A test that failed while holding one of the engine's locks leaves it poisoned. Outside tests that is a bug and
    /// stops the program (`invariants::lock`); between tests it must not turn one failure into a second panic during
    /// cleanup, which aborts the whole test binary and hides every other result (found 14 Nov: one stuck relay test
    /// took the core suite down with it). The state is reset right after, so nothing half-written survives.
    fn clear_poison() {
        super::RELAY.clear_poison();
        super::ACTIVE_TEAMMATES.clear_poison();
        super::STEER_CAPABLE.clear_poison();
        super::STEER_QUEUES.clear_poison();
        super::RELAY_NOTICES.clear_poison();
        super::RELAY_STARTING.clear_poison();
        super::ROOM_NOTICES.clear_poison();
        STATE.clear_poison();
        READINESS.clear_poison();
    }
}

/// Native's own data folder, or None when it cannot be determined.
pub fn store() -> Option<Store> {
    #[cfg(any(test, feature = "test-hooks"))]
    if let Some(store) = crate::invariants::lock(&hooks::STATE).0.clone() {
        return Some(store);
    }
    Store::local().ok()
}

fn electron_dir() -> Option<PathBuf> {
    store()
        .map(|s| s.electron().to_path_buf())
        .or_else(engine::default_data_folder)
}

/// Electron's ledger folder: only ever read.
pub fn electron_ledger_dir() -> Option<PathBuf> {
    electron_dir().map(|d| d.join("mission-ledger"))
}

fn acp_launch_profile() -> io::Result<PathBuf> {
    store()
        .filter(|s| s.root().join(crate::acp_agents::ACP_AGENTS_FILE).is_file())
        .map(|s| s.root().to_path_buf())
        .or_else(electron_dir)
        .ok_or_else(|| io::Error::other("Locust profile not found"))
}

/// Preflight the destinations whose availability comes from an executable/configured transport rather than
/// the generic dispatch. Merely build their already guarded commands; nothing is spawned while the source is live.
fn preflight_handoff_command(runtime: &str, folder: Option<&Path>, mode: Mode, model: Option<&str>, effort: Option<&str>) -> Result<(), String> {
    if !matches!(runtime, "acp" | "antigravity") { return Ok(()); }
    let folder = folder.filter(|path| path.is_dir()).ok_or("The live conversation's folder could not be found.")?;
    let command = if runtime == "acp" {
        acp_launch_profile().and_then(|profile| crate::runtime::acp::command(&profile, folder, model))
    } else {
        crate::runtime::antigravity::command(folder, mode, model, effort, None, &[], None)
    }.map_err(|error| error.to_string())?;
    let executable = Path::new(command.get_program());
    let found = executable.metadata().map_err(|_| "The destination's configured program could not be found.")?;
    #[cfg(unix)]
    let can_execute = {
        use std::os::unix::fs::PermissionsExt;
        found.permissions().mode() & 0o111 != 0
    };
    #[cfg(not(unix))]
    let can_execute = true;
    if !found.is_file() || !can_execute {
        return Err("The destination's configured program cannot be run.".into());
    }
    Ok(())
}

fn command_for_turn(
    runtime: &str,
    folder: &Path,
    model: Option<&str>,
    mode: Mode,
    resume: Option<&str>,
    prompt: &str,
    effort: Option<&str>,
    session_id: Option<&str>,
    references: &[&str],
    skills: Option<&str>,
    sealed: bool,
    kilo_home: Option<&Path>,
) -> io::Result<Command> {
    #[cfg(any(test, feature = "test-hooks"))]
    {
        let hooked = crate::invariants::lock(&hooks::STATE).1.clone();
        if let Some((program, args)) = hooked {
            if runtime == "opencode"
                && args.iter().any(|a| a == "acp")
                && crate::runtime::opencode_config::FAIL_V2_GUARD.with(std::cell::Cell::get)
            {
                let store = store()
                    .ok_or_else(|| io::Error::other("Native data folder could not be determined"))?;
                let mut probe_cmd = Command::new(&program);
                crate::runtime::opencode_config::configure_with_seal(&mut probe_cmd, mode, &store, true, sealed)?;
            }
            let mut c = Command::new(program);
            c.args(args);
            #[cfg(test)]
            if runtime == "opencode" && hooks::OPENCODE_ONE.load(Ordering::SeqCst) {
                let store = store().ok_or_else(|| io::Error::other("Native data folder could not be determined"))?;
                crate::runtime::opencode_config::configure_with_seal(&mut c, mode, &store, false, sealed)?;
            }
            return Ok(c);
        }
    }
    match runtime {
        "claude" => crate::runtime::claude::bare_command(folder),
        "cursor" => crate::runtime::cursor::command(folder, mode, model, resume, skills),
        "copilot" => crate::runtime::copilot::command(
            folder, prompt, mode, model, effort, resume, session_id, references, skills,
        ),
        "antigravity" => crate::runtime::antigravity::command(folder, mode, model, effort, resume, references, skills),
        "muse" => crate::runtime::muse::command(folder, mode, model, effort, resume),
        "apple" => crate::runtime::apple::command(mode),
        "acp" => crate::runtime::acp::command(&acp_launch_profile()?, folder, model),
        "opencode" => {
            let store = store()
                .ok_or_else(|| io::Error::other("Native data folder could not be determined"))?;
            let mut c = crate::runtime::opencode::command_with_seal(folder, mode, &store, sealed)?;
            // OpenCode 1's config gets the reference folders a read-only run may read (openCodeModeEnv).
            let config = c
                .get_envs()
                .find(|(k, _)| *k == "OPENCODE_CONFIG_CONTENT")
                .and_then(|(_, v)| v.and_then(|v| v.to_str()).and_then(|v| serde_json::from_str::<Value>(v).ok()));
            if let Some(config) = config.filter(|c| !sealed && c["permission"].is_object() && (!references.is_empty() || skills.is_some())) {
                // The person's own skill paths go beside the run's folder (opencode-skill-paths.ts, 0.816); settings
                // OpenCode could not read refuse the run before it starts, naming the file.
                let person = match skills {
                    Some(_) => crate::opencode_skill_paths::for_this_process(folder).map_err(io::Error::other)?,
                    None => Vec::new(),
                };
                let config = crate::runtime::opencode_config::with_references(config, mode, references);
                c.env("OPENCODE_CONFIG_CONTENT", crate::runtime::opencode_config::with_skills(config, skills, &person).to_string());
            }
            Ok(c)
        }
        "kilo" => {
            let store = store()
                .ok_or_else(|| io::Error::other("Native data folder could not be determined"))?;
            let home = kilo_home
                .ok_or_else(|| io::Error::other("Kilo run requires an isolated home folder"))?;
            crate::runtime::kilo::command(folder, &store, home)
        }
        _ => crate::runtime::codex::command(),
    }
}

// ---- the roster: teammates.json, read-only -----------------------------------------------------------------------
#[cfg(any(test, feature = "test-hooks"))]
const MAX_FILE_BYTES: u64 = 1_000_000;
const MAX_TEAMMATES: usize = 64;
pub(crate) const HUES: [&str; 11] = [
    "lime", "blue", "violet", "clay", "teal", "butter", "rose", "slate", "pearl", "indigo", "coral",
];
pub(crate) const ROLES: [&str; 7] = [
    "Code & Migrations",
    "Research & Briefs",
    "Ops & Scheduling",
    "Docs & QA",
    "Data & Reporting",
    "Chief of Staff",
    "Custom",
];
// shared/runtimes.ts DISPLAY_NAMES (isMissionRuntime)
const RUNTIMES: [&str; 11] = [
    "codex",
    "claude",
    "cursor",
    "gemini",
    "opencode",
    "copilot",
    "antigravity",
    "muse",
    "kilo",
    "acp",
    "apple",
];
const MODES: [&str; 5] = ["ask", "accept-edits", "approve-each", "plan", "auto"];

fn control(c: char) -> bool {
    matches!(c, '\u{0}'..='\u{1f}' | '\u{7f}')
}
/// teammate-store.ts: safeId
pub(crate) fn safe_id(v: &Value) -> Option<&str> {
    let s = v.as_str()?;
    (!s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
    .then_some(s)
}
/// teammate-store.ts: validName (length counted in UTF-16 units, as JavaScript counts it)
pub(crate) fn valid_name(v: &Value) -> Option<String> {
    let t = v.as_str()?.trim();
    let n = t.encode_utf16().count();
    (n > 0 && n <= 40 && !t.chars().any(control)).then(|| t.to_owned())
}
/// teammate-store.ts: validRoleTitle
pub(crate) fn valid_role_title(v: &Value) -> Option<String> {
    let t = v.as_str()?.trim();
    let n = t.encode_utf16().count();
    (n > 0 && n <= 60 && !t.chars().any(control)).then(|| t.to_owned())
}
/// teammate-store.ts: isTeammateFolder (absolute on either platform, bounded)
pub(crate) fn teammate_folder(v: &Value) -> Option<String> {
    let s = v.as_str()?;
    let windows = {
        let b = s.as_bytes();
        (b.len() >= 3
            && b[0].is_ascii_alphabetic()
            && b[1] == b':'
            && (b[2] == b'\\' || b[2] == b'/'))
            || s.starts_with("\\\\")
    };
    (!s.trim().is_empty() && s.len() <= 4096 && (s.starts_with('/') || windows))
        .then(|| s.to_owned())
}

struct Route {
    runtime: String,
    model: String,
    mode: String,
    account: Option<String>,
}
/// teammate-store.ts: isTeammateRoute. A malformed route reads as no route.
/// Whether a teammate's saved agent can be read; one that cannot is refused on every save.
pub fn route_reads(route: &Value) -> bool {
    route_of(route).is_some()
}

fn route_of(v: &Value) -> Option<Route> {
    let runtime = v["runtime"].as_str().filter(|r| RUNTIMES.contains(r))?;
    let model = v["model"]
        .as_str()
        .filter(|m| !m.is_empty() && m.encode_utf16().count() <= 200)?;
    let mode = v["mode"].as_str().filter(|m| MODES.contains(m))?;
    let account = match &v["account"] {
        Value::Null => None,
        Value::String(a) => {
            if !matches!(runtime, "codex" | "claude") || !crate::agent_accounts::is_account_id(a) {
                return None;
            }
            Some(a.clone())
        }
        _ => return None,
    };
    if !v["effort"].is_null()
        && !v["effort"]
            .as_str()
            .is_some_and(|e| !e.is_empty() && e.len() <= 40)
    {
        return None;
    }
    Some(Route {
        runtime: runtime.into(),
        model: model.into(),
        mode: mode.into(),
        account,
    })
}

/// teammate-store.ts: parsedFile / parsedTeammate, for the fields the window shows. The file is untrusted: a bad record
/// is dropped (the rest of the roster stays usable); a file that does not parse, or has another schema, is unreadable.
pub fn parse_roster(text: &str) -> Result<Vec<Teammate>, String> {
    const UNREADABLE: &str = "Locust's teammates.json could not be read.";
    let file: Value = serde_json::from_str(text).map_err(|_| UNREADABLE.to_string())?;
    if !file.is_object() || file["schemaVersion"] != 1 {
        return Err(UNREADABLE.into());
    }
    let mut out: Vec<Teammate> = Vec::new();
    for entry in file["teammates"]
        .as_array()
        .into_iter()
        .flatten()
        .take(MAX_TEAMMATES)
    {
        let (Some(id), Some(name)) = (safe_id(&entry["teammateId"]), valid_name(&entry["name"]))
        else {
            continue;
        };
        let role = entry["role"].as_str().filter(|r| ROLES.contains(r));
        let hue = entry["hue"].as_str().filter(|h| HUES.contains(h));
        let created = entry["createdAt"]
            .as_str()
            .is_some_and(|c| chrono::DateTime::parse_from_rfc3339(c).is_ok());
        let (Some(role), Some(_), true) = (role, hue, created) else {
            continue;
        };
        if out.iter().any(|t| t.id == id) {
            continue;
        }
        let title = if role == "Custom" {
            valid_role_title(&entry["roleTitle"])
        } else {
            None
        };
        let route = route_of(&entry["route"]);
        let (runtime, model, runs_in, account) = match &route {
            Some(r)
                if matches!(
                    r.runtime.as_str(),
                    "codex"
                        | "claude"
                        | "acp"
                        | "opencode"
                        | "kilo"
                        | "cursor"
                        | "copilot"
                        | "antigravity"
                        | "muse"
                        | "apple"
                ) =>
            {
                (
                    Some(r.runtime.clone()),
                    Some(r.model.clone()),
                    r.mode.clone(),
                    r.account.clone(),
                )
            }
            Some(r) => (
                Some(r.runtime.clone()),
                Some(r.model.clone()),
                IN_LOCUST.to_string(),
                None,
            ),
            // No agent chosen yet, as every ready-made teammate starts: its turn names the one it runs on.
            None => (None, None, String::new(), None),
        };
        out.push(Teammate {
            id: id.into(),
            name,
            role: title.unwrap_or_else(|| role.to_string()),
            runtime,
            model: model.filter(|m| m != "account-default"),
            account,
            busy: false,
            runs_in,
            folder: teammate_folder(&entry["folder"]),
        });
    }
    // Dropped, but never silently (LIVE2 #16).
    crate::roster_dropped::say(file["teammates"].as_array().map_or(0, |a| a.len().min(MAX_TEAMMATES)), out.len());
    Ok(out)
}

/// Electron's roster. The file is opened for reading only; a missing file is an empty roster, as in Electron.
#[cfg(any(test, feature = "test-hooks"))]
pub fn roster(electron: &Path) -> Result<Vec<Teammate>, String> {
    use std::io::Read;
    let path = electron.join("teammates.json");
    let file = match std::fs::File::open(&path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err("Locust's teammates.json could not be read.".into()),
    };
    let mut text = String::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(|_| "Locust's teammates.json could not be read.".to_string())?;
    if text.len() as u64 > MAX_FILE_BYTES {
        return Err("Locust's teammates.json could not be read.".into());
    }
    parse_roster(&text)
}

/// What a teammate's face is drawn from (teammate-store.ts: `hue` and `avatar`): the hue the person chose, the three
/// seeded parts when the record keeps them, the bot they picked (including optional screen flag), and any pet rig
/// (`codex-buddy`) they picked.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FaceLook {
    pub hue: String,
    /// headwear, accessory, mouth (avatar.ts AvatarSpec), when the record has a valid avatar.
    pub parts: Option<[u8; 3]>,
    /// The picked bot's shape and face (`eyes` or `mouth`).
    pub bot: Option<(String, String)>,
    /// Explicit screen preference (`true` / `false`) stored on `avatar.bot.screen`.
    pub bot_screen: Option<bool>,
    /// Picked pet rig (`avatar.pet`), e.g. Codex Buddy (`codex-buddy`).
    pub pet: Option<crate::bot_spec::PetRef>,
}

/// Each valid teammate's look, by id, from the same file `parse_roster` reads. Records it drops are left out.
pub fn parse_looks(text: &str) -> std::collections::HashMap<String, FaceLook> {
    let mut out = std::collections::HashMap::new();
    let Ok(file) = serde_json::from_str::<Value>(text) else { return out };
    let kept: Vec<String> = parse_roster(text).map(|r| r.into_iter().map(|t| t.id).collect()).unwrap_or_default();
    for entry in file["teammates"].as_array().into_iter().flatten().take(MAX_TEAMMATES) {
        let (Some(id), Some(hue)) = (safe_id(&entry["teammateId"]), entry["hue"].as_str().filter(|h| HUES.contains(h)))
        else {
            continue;
        };
        if !kept.iter().any(|k| k == id) || out.contains_key(id) {
            continue;
        }
        // One reading of a saved look for the whole app, the editor's too (teammate-store.ts:446): a look that is not one
        // falls back to the teammate's own seeded face, never to some of its parts.
        let avatar = crate::look_picker::avatar_from_json(&entry["avatar"]);
        out.insert(
            id.to_owned(),
            FaceLook {
                hue: hue.to_owned(),
                parts: avatar.as_ref().map(|a| [a.headwear, a.accessory, a.mouth]),
                bot_screen: avatar.as_ref().and_then(|a| a.bot.as_ref()?.screen),
                bot: avatar.as_ref().and_then(|a| a.bot.as_ref().map(|bot| (bot.shape.clone(), bot.face.as_str().to_owned()))),
                pet: avatar.and_then(|a| a.pet),
            },
        );
    }
    out
}

/// The looks of the teammates in this computer's roster (see `load_roster`).
pub fn load_looks() -> std::collections::HashMap<String, FaceLook> {
    Store::local()
        .ok()
        .and_then(|store| crate::people::team(&store).ok())
        .map(|file| parse_looks(&file.to_string()))
        .unwrap_or_default()
}

pub fn load_roster() -> Result<Vec<Teammate>, String> {
    let store = Store::local().map_err(|e| e.to_string())?;
    roster_in(&store)
}

/// The roster in one data folder.
pub fn roster_in(store: &Store) -> Result<Vec<Teammate>, String> {
    parse_roster(&crate::people::team(store)?.to_string())
}

/// The folder a `workspace.json` names, when it is a folder that exists.
fn workspace_in(file: &Path) -> Option<PathBuf> {
    let path = PathBuf::from(crate::workspace_launch::read_remembered_workspace(file)?);
    path.is_absolute().then_some(path).filter(|p| p.is_dir())
}

/// The project a conversation belongs to: the folder an app started it in, else the one its record names, else (a
/// record from before that was kept) the one that is open now.
fn project_it_worked_in(store: &Store, metadata: &Value) -> Option<PathBuf> {
    crate::door_tools::conversation_folder(&metadata["startedBy"]).map(PathBuf::from)
        .or_else(|| {
            let recorded = metadata["workspaceId"].as_str().filter(|id| *id != "native")?;
            known_folder_of(store, store.electron(), recorded).ok()?.map(PathBuf::from).filter(|folder| folder.is_dir())
        })
        .or_else(|| workspace_folder(store.electron()))
}

/// The folder Locust has open: the native app's own choice (its `workspace.json`), else the one Electron last had open
/// (read only).
fn workspace_folder(electron: &Path) -> Option<PathBuf> {
    store().and_then(|s| workspace_in(&s.root().join("workspace.json"))).or_else(|| workspace_in(&electron.join("workspace.json")))
}

/// Opens a folder in the native app (Home's Choose folder, a project named in a message): its own `workspace.json`,
/// in Electron's shape. Electron's is never written.
pub fn set_open_folder(store: &Store, path: &Path) -> Result<(), String> {
    let mut gate = crate::shared_write::lock(store, "workspace.json")?;
    write_open_folder(store,path,&mut gate).map(|_|())
}
pub use crate::shared_write::SAVED_ELSEWHERE;
/// Local window chooser: obtain BOTH mutation gates without waiting before
/// changing the registry or open-folder receipt. Worker roads keep the
/// existing blocking calls. The order here is workspace then registry;
/// those workers do not hold either gate when taking the other.
pub fn try_switch_open_folder(store: &Store, path: &Path, now: &str) -> Result<crate::folders::KnownFolder, String> {
    let mut gate = crate::shared_write::try_lock(store, "workspace.json")?;
    let entry = crate::folders::try_use_known_folder(store, path, now)?;
    write_open_folder(store, Path::new(&entry.path), &mut gate)?;
    Ok(entry)
}
/// The workspace JSON keeps Electron's exact shape. Its existing native
/// shared lock file carries the revision of the chooser, under that lock.
/// An atomic rewrite with identical path bytes is still a different choice.
#[derive(Clone,PartialEq,Eq)]
pub struct OpenFolderReceipt {
    bytes:Vec<u8>,
    revision:Option<String>,
}
fn write_open_folder(store:&Store,path:&Path,gate:&mut std::fs::File)->Result<OpenFolderReceipt,String>{
    use std::io::{Seek,SeekFrom,Write};
    let revision=uuid_v4().map_err(|e|e.to_string())?;
    // Change the revision before changing the path. If its write fails,
    // nothing moves; a failed path write invalidates old receipts safely.
    gate.seek(SeekFrom::Start(0)).map_err(|e|e.to_string())?;
    gate.write_all(revision.as_bytes()).map_err(|e|e.to_string())?;
    gate.set_len(revision.len() as u64).map_err(|e|e.to_string())?;
    gate.sync_all().map_err(|e|e.to_string())?;
    let value=crate::workspace_launch::remembered_workspace_record(&path.to_string_lossy());
    store.save_json("workspace.json",&value)?;
    Ok(OpenFolderReceipt{bytes:value.to_string().into_bytes(),revision:Some(revision)})
}
fn read_open_folder_receipt(store:&Store,gate:&mut std::fs::File)->Result<Option<OpenFolderReceipt>,String>{
    use std::io::{Read,Seek,SeekFrom};
    gate.seek(SeekFrom::Start(0)).map_err(|e|e.to_string())?;
    let mut revision=String::new();
    gate.take(64).read_to_string(&mut revision).map_err(|e|e.to_string())?;
    // An empty file comes from a Native version before the revision. A
    // damaged revision is not permission to treat an older choice as new.
    let revision=if revision.is_empty(){None}else{
        if revision.len()!=36 || !revision.bytes().enumerate().all(|(i,b)|
            if matches!(i,8|13|18|23){b==b'-'}else{b.is_ascii_hexdigit()}){
            return Err("The folder choice could not be read.".into());
        }
        Some(revision)
    };
    let path=store.check(&store.root().join("workspace.json")).map_err(|e|e.to_string())?;
    let file=match std::fs::File::open(path) {
        Ok(file)=>file,
        Err(e) if e.kind()==std::io::ErrorKind::NotFound && revision.is_none()=>return Ok(None),
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Err("The remembered folder could not be read.".into()),
        Err(e)=>return Err(e.to_string()),
    };
    let mut bytes=Vec::new();
    file.take(64*1024+1).read_to_end(&mut bytes).map_err(|e|e.to_string())?;
    if bytes.len()>64*1024 {return Err("The remembered folder could not be read.".into());}
    Ok(Some(OpenFolderReceipt {bytes,revision}))
}
/// A named project's admission may outlive a different folder choice.
/// Called from the named-folder worker, never from a draw.
pub fn open_folder_receipt(store: &Store)->Result<Option<OpenFolderReceipt>,String>{
    let mut gate=crate::shared_write::lock(store,"workspace.json")?;
    read_open_folder_receipt(store,&mut gate)
}
/// Compare and write under the same mutation gate as the ordinary chooser,
/// and return our own exact installed choice before releasing that gate.
pub fn set_open_folder_if_receipt(store:&Store,before:&Option<OpenFolderReceipt>,path:&Path)->Result<Option<OpenFolderReceipt>,String>{
    let mut gate=crate::shared_write::lock(store,"workspace.json")?;
    if read_open_folder_receipt(store,&mut gate)?!=*before {return Ok(None);}
    write_open_folder(store,path,&mut gate).map(Some)
}

/// Where a turn of this teammate runs, and the project it belongs to when that is the teammate's own copy: a teammate
/// set to `worktree` (Antigravity aside, as in Electron) works in `.locust/worktrees/<id>` on its own branch. When the
/// copy cannot be made, the turn is refused, saying why.
fn own_branch_folder(store: &Store, teammate: &Teammate, runtime: &str, folder: PathBuf) -> Result<(PathBuf, Option<PathBuf>), String> {
    let wants = crate::people::team(store)
        .ok()
        .and_then(|team| team["teammates"].as_array().and_then(|all| all.iter().find(|t| t["teammateId"] == teammate.id.as_str()).map(|t| t["worktree"] == true)))
        .unwrap_or(false);
    if !wants || runtime == "antigravity" {
        return Ok((folder, None));
    }
    match crate::worktrees::Manager::new(&folder).ensure(&teammate.id, &teammate.name, None) {
        Ok(tree) => Ok((tree, Some(folder))),
        Err(why) => {
            let mut chars = why.chars();
            let lowered = chars.next().map(|c| c.to_lowercase().collect::<String>() + chars.as_str()).unwrap_or_default();
            Err(format!("{} is set to work on its own branch, but {lowered}", teammate.name))
        }
    }
}

/// Snapshots the folder after a write-capable turn and records `observed_edit` events (or a shared-folder notice).
/// Answers the paths the turn changed, nothing when it changed none or the folder could not be read.
fn record_disk_observation(
    store: &Store,
    mission_id: &str,
    folder: &Path,
    disk_before: Option<crate::disk_observation::WorkspaceSnapshot>,
    checkpoint: Option<&crate::checkpoints::Turn>,
    keys: &[crate::teammate_keys::RunKey],
) -> Vec<String> {
    let Some(before) = disk_before else { return Vec::new() };
    #[cfg(any(test, feature = "test-hooks"))]
    {
        let hook = crate::invariants::lock(&hooks::ON_AFTER_DISK).take();
        if let Some(hook) = hook {
            hook();
        }
    }
    let before_lookup = |rel: &str| checkpoint.and_then(|c| c.before_text(store, rel));
    let host = crate::disk_observation::DefaultDiskHost::with_before_text(&before_lookup);
    let Some(after) = crate::disk_observation::snapshot_workspace(folder, &host) else {
        return Vec::new();
    };
    let changed = crate::disk_observation::changed_files(&before, &after, folder, &host);
    if changed.is_empty() {
        return Vec::new();
    }
    let Ok(path) = store.write_path(mission_id) else {
        return Vec::new();
    };
    let existing_events = turn_events(mission_id, &path);
    let shared = checkpoint.is_some_and(crate::checkpoints::Turn::is_shared);
    // Diffed before the ledger's turn is taken, so its other writers never wait behind git (O240).
    let patches = (!shared).then(|| {
        let mut found = crate::disk_observation::observed_patches(folder, &after, &changed, &host, Some(&before));
        // The turn's own writer, which takes key values out, is gone by now: a key the turn wrote into a file is not
        // to be read out of its record.
        for patch in found.values_mut() {
            *patch = crate::teammate_keys::scrub_key_values(patch, keys);
        }
        found
    });
    let _ = crate::ledger_write::append_events(&path, |run, mission, adapter, next_seq, at| {
        if shared {
            vec![crate::disk_observation::shared_tree_notice(
                run, mission, adapter, next_seq, at, &changed,
            )]
        } else {
            let unreported: std::collections::BTreeSet<String> =
                crate::disk_observation::unreported_paths(&changed, &existing_events)
                    .into_iter()
                    .collect();
            let reported: std::collections::BTreeSet<String> = changed
                .iter()
                .filter(|p| !unreported.contains(*p))
                .cloned()
                .collect();
            let patches = patches.unwrap_or_default();
            crate::disk_observation::observed_edit_events(
                run, mission, adapter, next_seq, &changed, at, &patches, &reported,
            )
        }
    });
    changed
}

/// The run's own events, in sequence, as `turn_records` gives them, from one pass over its ledger (O74: two before).
fn turn_events(mission: &str, path: &Path) -> Vec<Value> {
    let Some(found) = find_ledger(mission) else { return Vec::new() };
    crate::ledger_write::counts::note_whole_read(path);
    let records = Tail::new(&found, 0).poll();
    if !records.iter().any(|r| r["recordType"] == "mission.created") {
        return Vec::new();
    }
    let mut events: Vec<Value> = records.into_iter().filter_map(|mut r| r.as_object_mut().and_then(|r| r.remove("event"))).collect();
    events.sort_by_key(|e| e["sequence"].as_u64().unwrap_or(0));
    events.dedup_by_key(|e| e["sequence"].as_u64());
    events
}

/// Commit a turn in a teammate's own copy on its branch, and record the receipt in the turn's stream: what was saved,
/// what was left out for being too big, or why nothing could be saved (the files then stay in the copy).
/// `read` is the transcript the turn's end already read (only records that are not events, a peer link or a check
/// result, were written since); how the run ended comes from the ledger's known tail, read whole only when the
/// reader stops short of its end (O74).
#[allow(clippy::too_many_arguments)]
fn checkpoint_turn(store: &Store, mission: &str, root: &Path, teammate: &Teammate, prompt: &str, runtime: &str, model: Option<&str>, read: Option<&ledger::Transcript>) {
    use crate::worktrees::{CHECKPOINT_CODE, Manager, checkpoint_message, checkpoint_sentence, turn_outcome_of};
    let Ok(path) = store.write_path(mission) else { return };
    let read_here;
    let transcript = match read {
        Some(transcript) => transcript,
        None => {
            crate::ledger_write::counts::note_whole_read(&path);
            read_here = ledger::read_transcript(path.clone());
            &read_here
        }
    };
    let outcome = match crate::ledger_write::run_end_of(&path) {
        Ok(Some(end)) => turn_outcome_of(&end.into_iter().collect::<Vec<_>>()),
        _ => {
            crate::ledger_write::counts::note_whole_read(&path);
            crate::ledger_write::counts::note_whole_read(&path);
            let event_types: Vec<String> = std::fs::read_to_string(&path)
                .ok()
                .map(|text| {
                    text.lines()
                        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                        .filter_map(|v| v.get("event").and_then(|e| e.get("type")).and_then(Value::as_str).map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            let kind_refs: Vec<&str> = event_types.iter().map(String::as_str).collect();
            turn_outcome_of(&kind_refs)
        }
    };
    let answer = transcript.items.iter().filter_map(|i| match i {
        ledger::Item::Assistant { text, .. } => Some(text.as_str()),
        _ => None,
    }).next_back();
    let message = checkpoint_message(prompt, answer, &teammate.id, &teammate.name, mission, runtime, model, outcome);
    let result = Manager::new(root).checkpoint(&teammate.id, &message);
    if let Some(sentence) = checkpoint_sentence(&result) {
        let level = if result.is_err() { "warning" } else { "info" };
        if let Err(error) = crate::ledger_write::append_note_with_level(&path, level, CHECKPOINT_CODE, &sentence) {
            eprintln!("The turn's receipt was not recorded: {error}");
        }
    }
}

/// Looks up a known folder path by workspace ID in native's `folders.json`, falling back read-only to Electron's.
fn known_folder_of(store: &Store, electron: &Path, id: &str) -> Result<Option<String>, String> {
    if let Some(path) = crate::folders::path_of(store, id)? {
        return Ok(Some(path));
    }
    let electron_file = electron.join(crate::folders::FOLDERS_FILE);
    if let Ok(text) = std::fs::read_to_string(&electron_file)
        && let Ok(val) = serde_json::from_str::<Value>(&text)
        && let Some(arr) = val.get("folders").and_then(|v| v.as_array())
    {
        for entry in arr {
            if entry.get("id").and_then(|v| v.as_str()) == Some(id)
                && let Some(path) = entry.get("path").and_then(|v| v.as_str())
                && Path::new(path).is_absolute()
            {
                return Ok(Some(path.to_owned()));
            }
        }
    }
    Ok(None)
}

/// Where a conversation's next turn runs, decided once for the runner (resolve_run_folder) and the window (the folder
/// chip and the title), so the window never names a folder the runner would not use.
#[derive(Clone, Debug, PartialEq)]
pub enum RunFolder {
    /// The turn runs here.
    Here(PathBuf),
    /// The conversation ran in this folder and it is not there any more: the turn is refused.
    Gone(String),
    /// The conversation ran in a folder Locust does not know: the turn is refused.
    Unknown,
}

impl RunFolder {
    /// The runner's own words when it refuses, which the window's chip shows as its hover.
    pub fn refusal(&self) -> Option<String> {
        match self {
            RunFolder::Here(_) => None,
            RunFolder::Gone(path) => Some(format!("This conversation ran in {path}, and that folder is not there any more.")),
            RunFolder::Unknown => Some("Locust does not know which folder this conversation ran in, so it will not continue it somewhere else. Start a new conversation instead.".into()),
        }
    }
}

/// The choice itself: the folder a new turn would use (`named`, else folder_for), unless the conversation's last turn
/// recorded another (`recorded`, its mission.created `workspaceId`; "native" names none): then that folder, refused
/// when unknown or gone. Err only when there is no folder to work in at all (folder_for's words).
pub fn run_folder_choice(
    store: &Store,
    electron: &Path,
    teammate: &Teammate,
    named: Option<PathBuf>,
    recorded: Option<&str>,
) -> Result<RunFolder, String> {
    let current = match named {
        Some(named) => Ok(named),
        None => folder_for(teammate, electron),
    };
    if let Some(earlier_ws) = recorded
        // "native" is the placeholder a record written without its folder carries (older Rust builds, the terminal's
        // records): it names no folder, so it is never a reason to refuse; the turn runs where it is asked to.
        && earlier_ws != "native"
        && current.as_ref().map_or(true, |current| earlier_ws != crate::workspace_settings::workspace_id_for(current))
    {
        let Some(path) = known_folder_of(store, electron, earlier_ws)? else {
            return Ok(RunFolder::Unknown);
        };
        if !Path::new(&path).is_dir() {
            return Ok(RunFolder::Gone(path));
        }
        return Ok(RunFolder::Here(PathBuf::from(path)));
    }
    current.map(RunFolder::Here)
}

/// Resolves the working folder for a turn: continuing turns run in the conversation's own folder rather than the
/// window's current folder, and refuse when that folder is unknown or missing.
fn resolve_run_folder_claimed(
    store: &Store,
    electron: &Path,
    teammate: &Teammate,
    runtime_name: &str,
    origin: &Origin,
    continues_mission_id: Option<&str>,
) -> Result<((PathBuf, Option<PathBuf>), Vec<crate::shared_write::Locked>), String> {
    if let Some(slot_cwd) = origin.slot.as_ref().and_then(|s| s.cwd.clone()) {
        let mut folders = vec![slot_cwd.as_path()];
        if let Some(project) = origin.folder.as_deref() { folders.push(project); }
        let lease = crate::restored_folders::hold_run_folders(store, &folders)?;
        return Ok(((slot_cwd, None), lease));
    }
    let recorded = continues_mission_id.and_then(turn_records).and_then(|earlier| earlier.metadata["workspaceId"].as_str().map(str::to_owned));
    let run_folder = match run_folder_choice(store, electron, teammate, origin.folder.clone(), recorded.as_deref())? {
        RunFolder::Here(folder) => folder,
        refused => return Err(refused.refusal().unwrap_or_default()),
    };
    let mut lease = crate::restored_folders::hold_run_folders(store, &[run_folder.as_path()])?;
    if origin.slot.is_none() {
        let _ = crate::folders::use_folder(store, &run_folder, &chrono::Utc::now().to_rfc3339());
    }
    let chosen = own_branch_folder(store, teammate, runtime_name, run_folder)?;
    if chosen.1.is_some() {
        lease.extend(crate::restored_folders::hold_run_folders(store, &[chosen.0.as_path()])?);
    }
    Ok((chosen, lease))
}

#[cfg(test)]
fn resolve_run_folder(
    store: &Store, electron: &Path, teammate: &Teammate, runtime_name: &str, origin: &Origin,
    continues_mission_id: Option<&str>,
) -> Result<(PathBuf, Option<PathBuf>), String> {
    resolve_run_folder_claimed(store, electron, teammate, runtime_name, origin, continues_mission_id).map(|(chosen, _)| chosen)
}

/// The person's own folder for a run that works in a copy of it (a comparison's column, a Scout fix). The run is filed
/// under that folder, never under the copy (codex-mission.ts:1788-1804: `slot.cwd` moves only where it runs): the copy
/// goes away, and a conversation filed under it could not be carried on after Keep.
fn slot_project_folder(store: &Store, electron: &Path, teammate: &Teammate, origin: &Origin, continues: Option<&str>) -> Option<PathBuf> {
    origin.slot.as_ref()?.cwd.as_ref()?;
    let named = origin.folder.clone()?;
    let recorded = continues.and_then(turn_records).and_then(|earlier| earlier.metadata["workspaceId"].as_str().map(str::to_owned));
    let project = match run_folder_choice(store, electron, teammate, Some(named.clone()), recorded.as_deref()) {
        Ok(RunFolder::Here(folder)) => folder,
        _ => named,
    };
    // Known from here on, so the conversation carries on there from any other folder.
    let _ = crate::folders::learn(store, &[(crate::workspace_settings::workspace_id_for(&project), project.to_string_lossy().into_owned())]);
    Some(project)
}

/// Conversation cwd: the teammate's own folder, and only that when it has one: with its drive unplugged, the turn is
/// refused, never run in whatever project is open (index.ts "a silent fallback … would be worse"). Else Electron's last workspace, else ~/Documents/Locust.
/// Worktree paths (Electron `terminalFolder` when `worktree: true`) are not resolved here yet.
pub fn folder_for(teammate: &Teammate, electron: &Path) -> Result<PathBuf, String> {
    if let Some(own) = teammate.folder.as_deref().filter(|own| !own.trim().is_empty()) {
        return Some(Path::new(own)).filter(|own| own.is_absolute() && own.is_dir()).and_then(|own| own.canonicalize().ok()).ok_or_else(|| {
            format!("{} works in {own}, and that folder is not there. Connect its drive or put it back, or choose another folder for {}.", teammate.name, teammate.name)
        });
    }
    let candidates = [
        workspace_folder(electron),
        crate::home_folder::path().map(|h| h.join("Documents").join("Locust")),
    ];
    candidates
        .into_iter()
        .flatten()
        .find(|p| p.is_absolute() && p.is_dir())
        .and_then(|p| p.canonicalize().ok())
        .ok_or_else(|| {
            "No folder to work in. Open Locust once and choose a project folder.".to_string()
        })
}

// ---- recents: both folders, native ones marked -------------------------------------------------------------------
pub struct Listed {
    pub summaries: Vec<ledger::Summary>,
    pub native: HashSet<String>,
    /// How many conversations the records keep, said only when that is more than are listed (`totalMissions`).
    pub total: Option<usize>,
    /// What the records say about their own damage (mission-history's `unreadableCount`, the listed ones' issues).
    pub damage: ListDamage,
}

/// The records' damage under the list (Screens.tsx `ledgerDamageWords`): two facts, never merged into one number.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListDamage {
    /// Listed conversations kept up to a bad record.
    pub incomplete: usize,
    /// Files no conversation could be read from, counted over every file, not only the listed ones.
    pub unreadable: usize,
    /// A records folder that is there but could not be listed (`HISTORY_UNAVAILABLE`).
    pub folder_unreadable: bool,
}

impl ListDamage {
    /// Screens.tsx's words for it, or nothing when the records are whole.
    pub fn words(&self) -> Option<String> {
        if self.folder_unreadable {
            return Some("the records could not be read".into());
        }
        let mut parts = Vec::new();
        if self.incomplete > 0 {
            parts.push(format!("{} with an incomplete receipt", self.incomplete));
        }
        if self.unreadable > 0 {
            parts.push(format!("{} {} could not be read", self.unreadable, if self.unreadable == 1 { "file" } else { "files" }));
        }
        (!parts.is_empty()).then(|| parts.join(" · "))
    }
}

/// The most conversations the window lists, newest first (mission-history.ts `MAX_LISTED_MISSIONS`): far past the old
/// 300, and a history longer than this says how much of it is listed.
pub const MAX_LISTED_MISSIONS: usize = 2_000;

/// How many conversations the window's first list holds (round 34, Colin's asks 19 and 30: "one screen's worth, about
/// 30"): read before the rest, so a big history shows its newest conversations first.
pub const FIRST_LISTED_MISSIONS: usize = 30;

/// What a list capped at `listed` says of a history of `total` (Screens.tsx), or nothing when all of it is listed.
pub fn listed_words(listed: usize, total: Option<usize>) -> Option<String> {
    let total = total.filter(|t| *t > listed)?;
    let thousands = |n: usize| {
        let digits = n.to_string();
        let mut out = String::new();
        for (i, c) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i) % 3 == 0 {
                out.push(',');
            }
            out.push(c);
        }
        out
    };
    Some(format!("Only the newest {} of {} turns are listed", thousands(listed), thousands(total)))
}
/// Newest first, each conversation once, the first `limit`; and the records' whole count (`whole`, asked only when
/// the list is full) when that is more than are listed.
pub(crate) fn capped(mut all: Vec<ledger::Summary>, limit: usize, whole: impl FnOnce() -> usize) -> (Vec<ledger::Summary>, Option<usize>) {
    all.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| a.mission_id.cmp(&b.mission_id)));
    all.dedup_by(|a, b| a.mission_id == b.mission_id);
    let total = (all.len() >= limit).then(whole);
    all.truncate(limit);
    let total = total.filter(|t| *t > all.len());
    (all, total)
}

/// Electron's read-only list merged with the native one, newest first. None when neither folder could be listed.
pub fn list_recent(limit: usize, native_engine: bool) -> Option<Listed> {
    list(limit, native_engine, false)
}

/// The window's first list: `list_recent` over only the newest `FIRST_LISTED_MISSIONS` ledgers of both folders
/// together (`HistoryCache::read_first_tracked`), so a big history lists its newest conversations before the rest is
/// read. It says no total and no damage: both are counted over every file, when the whole list is read right after.
pub fn list_first(native_engine: bool) -> Option<Listed> {
    list(FIRST_LISTED_MISSIONS, native_engine, true)
}

fn list(limit: usize, native_engine: bool, first: bool) -> Option<Listed> {
    let native_dir = store().and_then(|s| s.ledger_dir().ok());
    let electron = electron_ledger_dir();
    let mut damage = ListDamage::default();
    let mut incomplete = HashSet::new();
    let mut cut_tail_only = HashSet::new();
    // A folder not there is empty; one there that cannot be listed is said, not taken for empty.
    let (theirs, ours) = if first {
        let dirs: Vec<&Path> = [electron.as_deref(), native_dir.as_deref()].into_iter().flatten().collect();
        let mut lists = crate::history_cache::global().read_first_tracked(&dirs, limit).0.into_iter();
        let mut next = || match lists.next()? {
            Ok(rows) => Some(rows.into_iter().map(|row| row.summary).collect::<Vec<_>>()),
            Err(error) => {
                damage.folder_unreadable |= error.kind() != std::io::ErrorKind::NotFound;
                None
            }
        };
        let theirs = electron.is_some().then(&mut next).flatten();
        let ours = native_dir.is_some().then(&mut next).flatten();
        (theirs, ours)
    } else {
        let mut read = |dir: &Path| match crate::history_cache::global().list_recent_with_damage(dir, limit) {
            Ok((summaries, found)) => {
                damage.unreadable += found.unreadable;
                incomplete.extend(found.incomplete);
                cut_tail_only.extend(found.cut_tail_only);
                Some(summaries)
            }
            Err(error) => {
                damage.folder_unreadable |= error.kind() != std::io::ErrorKind::NotFound;
                None
            }
        };
        (electron.as_ref().and_then(|d| read(d)), native_dir.as_ref().and_then(|d| read(d)))
    };
    // A run whose answer belongs to an Electron panel (a commit message, a walkthrough) is never a conversation.
    let mut panel_runs = electron_dir().map(|d| crate::panel_runs::PanelRuns::of_electron(&d).ids()).unwrap_or_default();
    if let Some(store) = store() {
        panel_runs.extend(crate::panel_runs::PanelRuns::of_electron(store.root()).ids());
    }
    let visible = |s: &ledger::Summary| !panel_runs.contains(&s.mission_id)
        && !crate::panel_runs::is_hidden(s.started_by_kind.as_deref());
    let theirs = theirs.map(|t| t.into_iter().filter(&visible).collect::<Vec<_>>());
    let mut ours = ours.map(|t| t.into_iter().filter(&visible).collect::<Vec<_>>());
    // A native folder not made yet is simply empty; only the native engine reads that as "nothing to show".
    if ours.is_none() && native_engine && native_dir.as_ref().is_some_and(|d| !d.exists()) {
        ours = Some(Vec::new());
    }
    // A records folder there that could not be listed is said ("the records could not be read"), never None's fallback.
    if theirs.is_none() && ours.is_none() && !damage.folder_unreadable {
        return None;
    }
    let native: HashSet<String> = ours
        .iter()
        .flatten()
        .map(|m| m.mission_id.clone())
        .collect();
    let all: Vec<ledger::Summary> = theirs
        .into_iter()
        .flatten()
        .chain(ours.into_iter().flatten())
        .collect();
    let (mut all, total) = capped(all, limit, || {
        // A first list is not the whole history: its count comes with the whole list.
        if first {
            return 0;
        }
        let mut ids: HashSet<String> = HashSet::new();
        for dir in [electron_ledger_dir(), native_dir.clone()].into_iter().flatten() {
            ids.extend(crate::history_cache::global().mission_ids(&dir).unwrap_or_default());
        }
        ids.retain(|id| !panel_runs.contains(id));
        ids.len()
    });
    // A native turn whose process is gone (Locust quit or crashed before its last record) is not running, whatever the
    // file's age says.
    // One in Codex Cloud works on without it, however long ago it last said something.
    let in_the_cloud = codex_cloud_turn::followed_now();
    for summary in &mut all {
        if summary.run_end.is_none() && in_the_cloud.contains(&summary.mission_id) {
            summary.running = true;
        } else if summary.running && orphaned(&summary.mission_id) {
            summary.running = false;
        }
    }
    // A turn this window is writing has a last line with no end only for the moment of a write: the record arriving.
    damage.incomplete = all
        .iter()
        .filter(|s| incomplete.contains(&s.mission_id) && !(cut_tail_only.contains(&s.mission_id) && owns(&s.mission_id)))
        .count();
    Some(Listed {
        summaries: all,
        native,
        total,
        damage,
    })
}

/// A Session over both folders (Electron's read-only, then native's), for any conversation.
pub fn session(dir: PathBuf, id: String) -> ledger::Session {
    let session = ledger::Session::new(dir, id);
    match store().and_then(|s| s.ledger_dir().ok()) {
        Some(native) => session.also_read(native),
        None => session,
    }
}

/// Like `session`, also attaching the conversation's folder and checkpoint store so finished turns carry per-turn diffs.
pub fn session_for(dir: PathBuf, id: String, folder: Option<&str>) -> ledger::Session {
    let mut s = session(dir, id).with_folder(folder);
    if let Some(ws) = folder.filter(|f| !f.is_empty()).map(PathBuf::from)
        && let Some(st) = store()
    {
        s = s.with_checkpoints(st, ws);
    }
    s
}

// ---- resume point: which Codex thread a follow-up reopens ---------------------------------------------------------
/// App.tsx coldStart (0.496): whether a turn started cold is the host's to say. It did when it is the person's reply on
/// the same agent and its follow-up names no session to resume (`followsUp.runtimeThreadId` absent): the turn before
/// failed before its runtime started, the mode changed since, or its session was not there. An edit starts cold too
/// but says its own note; a switch to another agent or account draws its divider; a turn Locust or a teammate started
/// (carry-on, a fix, a relay's hop, a side question, a comparison's column) is not the person's reply.
pub fn started_cold(metadata: &Value) -> bool {
    let link = &metadata["continuesFrom"];
    link["missionId"].as_str().is_some_and(|m| !m.is_empty())
        && link["reason"] == "follow-up"
        && link["runtimeThreadId"].as_str().is_none_or(str::is_empty)
        && link["edited"] != true
        && metadata["startedBy"].is_null()
        && metadata["relay"].is_null()
}

/// [`started_cold`] of a turn, from its first record alone (`mission.created`), so the window can ask it once per tip.
pub fn turn_started_cold(mission: &str) -> bool {
    use std::io::{BufRead, Read};
    let Some(file) = find_ledger(mission).and_then(|path| std::fs::File::open(path).ok()) else { return false };
    let mut first = String::new();
    if std::io::BufReader::new(file.take(1 << 20)).read_line(&mut first).is_err() {
        return false;
    }
    serde_json::from_str::<Value>(&first)
        .ok()
        .filter(|record| record["recordType"] == "mission.created")
        .is_some_and(|record| started_cold(&record["metadata"]))
}

pub fn find_ledger(id: &str) -> Option<PathBuf> {
    if !ledger::safe_id(id) {
        return None;
    }
    let native = store().and_then(|s| s.ledger_dir().ok());
    [native, electron_ledger_dir()]
        .into_iter()
        .flatten()
        .map(|d| d.join(format!("{id}.jsonl")))
        .find(|p| p.is_file())
}

/// The conversation's newest turn right now: the chain walked from `conversation` over Electron's folder (read-only)
/// and native's. A conversation that cannot be found is an error, never a guess.
pub fn real_tip(conversation: &str) -> Result<String, String> {
    let dir = electron_ledger_dir()
        .or_else(|| store().and_then(|s| s.ledger_dir().ok()))
        .ok_or("The conversation's ledger could not be found.")?;
    session(dir, conversation.to_owned())
        .chain_tip()
        .map_err(|_| "The conversation's ledger could not be found.".to_string())
}

/// Read the setting off the drawing thread, and only for a writable native turn on a supporting agent.
pub fn auto_compact_for_menu(
    store: &Store, tip: &str, runtime: &str,
) -> Option<crate::auto_compact::Preference> {
    use crate::auto_compact::{self, Level, Preference};
    if !auto_compact::editable(store, tip, runtime) || auto_compact::cloud(store, tip) {
        return None;
    }
    if runtime == "claude" {
        let program = crate::runtime::discovery::find_named("claude").ok()?;
        if !auto_compact::claude_supports(&program) {
            return None;
        }
    }
    let (reported_auto, reading) = auto_compact::measurements(store, tip);
    Some(Preference { level: auto_compact::saved(store, tip).unwrap_or(Level::Auto), reported_auto, reading })
}

/// The menu may have been drawn before a turn began, or a different turn became the tip.
pub(crate) fn choose_auto_compact(
    store: &Store, conversation: &str, tip: &str, runtime: &str, window: Option<u64>,
    level: crate::auto_compact::Level,
) -> Result<(), String> {
    if crate::auto_compact::tip(store, conversation).as_deref() != Some(tip)
        || crate::auto_compact::cloud(store, tip)
        || turn_header(tip).is_none_or(|header| context_busy(tip, &header))
    {
        return Err("The conversation has changed. Open Context again.".into());
    }
    crate::auto_compact::choose(store, tip, runtime, window, level)
}

pub struct Prior {
    pub cloud: bool,
    pub runtime: String,
    pub account: Option<String>,
    /// Its newest turn is still running (written to within the last 15 minutes, no terminal record).
    pub running: bool,
    /// The stored `runtimeThreadId`, when the session is still resumable.
    pub thread: Option<String>,
    /// The mode its header recorded; None for a header that names none (never read as a change of mode).
    pub mode: Option<String>,
    /// The CLI version its header recorded (`cliVersion`).
    pub cli_version: Option<String>,
    /// The command arguments its header recorded (`command.args`).
    pub command_args: Option<Vec<String>>,
    /// Its session compacted during the turn (brief_sessions::compacted_during): it holds a summary, not the brief.
    pub compacted: bool,
}

/// codex-mission.ts: OpenCode follow-up guard against loading a foreign permission history across a V1/V2
/// protocol switch or from an imported/non-ACP session.
pub fn opencode_follow_up_needs_fresh_session(
    prior_mode: Option<&str>,
    prior_cli_version: Option<&str>,
    prior_command_args: Option<&[String]>,
    current_is_acp: bool,
) -> bool {
    let prior_is_acp = prior_cli_version.is_some_and(crate::runtime::opencode::version_uses_acp);
    let protocol_changed = prior_is_acp != current_is_acp;
    let unverified_acp_session = current_is_acp
        && (prior_mode.is_none()
            || prior_command_args
                .is_none_or(|args| args.last().map(String::as_str) != Some("acp")));
    protocol_changed || unverified_acp_session
}
/// One `/context` reader per store (index.ts's `claudeContextReader`): each conversation's last Claude launch is kept in
/// the store, and a read is one lazy, silent `/context` run after the turn has ended.
static CLAUDE_CONTEXT: Mutex<Option<(PathBuf, Arc<crate::claude_context::ClaudeContextReader>)>> = Mutex::new(None);

/// Turns starting that continue a conversation, before they are running (codex-mission.ts `contextStarting`): each by
/// the conversation it was sent on, the key `RUNNING` takes once it registers.
static CONTEXT_STARTING: Mutex<Vec<(u64, String)>> = Mutex::new(Vec::new());

/// One turn starting on a conversation, held until the start returns, by which time it is running or has failed.
struct ContextStarting(u64);
impl ContextStarting {
    fn on(conversation: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let key = NEXT.fetch_add(1, Ordering::SeqCst);
        crate::invariants::lock(&CONTEXT_STARTING).push((key, conversation.to_owned()));
        Self(key)
    }
}
impl Drop for ContextStarting {
    fn drop(&mut self) {
        crate::invariants::lock(&CONTEXT_STARTING).retain(|(key, _)| *key != self.0);
    }
}

/// A turn's `mission.created` metadata, read from the top of its ledger only.
pub fn turn_header(id: &str) -> Option<Value> {
    use std::io::BufRead;
    let file = std::fs::File::open(find_ledger(id)?).ok()?;
    std::io::BufReader::new(file)
        .lines()
        .take(64)
        .map_while(Result::ok)
        .filter_map(|line| serde_json::from_str::<Value>(&line).ok())
        .find(|record| record["recordType"] == "mission.created")
        .map(|record| record["metadata"].clone())
}

/// index.ts's ancestors: the newest turn and every turn it continues, newest first, at most 512.
fn context_ancestors(tip: &str, header: &Value) -> Vec<String> {
    let mut ancestors = vec![tip.to_owned()];
    let mut prior = header["continuesFrom"]["missionId"].as_str().map(str::to_owned);
    while let Some(id) = prior.take() {
        if ancestors.contains(&id) || ancestors.len() >= 512 {
            break;
        }
        prior = turn_header(&id).and_then(|h| h["continuesFrom"]["missionId"].as_str().map(str::to_owned));
        ancestors.push(id);
    }
    ancestors
}

/// codex-mission.ts `contextBusy(ancestors)`: a turn running in this process, or starting before it has a ledger row,
/// on the newest turn or any turn it continues. The ancestors are walked only while something runs or starts.
fn context_busy(tip: &str, header: &Value) -> bool {
    let mut live: Vec<String> = crate::invariants::lock(&CONTEXT_STARTING).iter().map(|(_, id)| id.clone()).collect();
    live.extend(with_running(|m| m.keys().cloned().collect::<Vec<_>>()));
    !live.is_empty() && context_ancestors(tip, header).iter().any(|id| live.contains(id))
}

/// A turn sent to the cloud computer (cloud-turns.ts `of`, 0.761): its session is on the codespace, not here.
fn cloud_turn(mission: &str) -> bool {
    let Some(store) = store() else { return false };
    [store.root(), store.electron()]
        .iter()
        .any(|dir| crate::cloud_turns::recorded_of(&dir.join("cloud-turns.json"), mission).is_some())
}

/// index.ts's `resolve` for the `/context` reader: the conversation's newest turn and its Claude session; busy while it
/// or any turn it continues is running or starting; and, for a turn whose launch was never kept, the launch its
/// recorded command gives (`recordedClaudeContextLaunch`). Nothing for another agent or a cloud turn.
fn claude_context_turn(conversation: &str) -> Option<crate::claude_context::ClaudeContextTurn> {
    let tip = real_tip(conversation).ok()?;
    let prior = prior_of(&tip).ok()?;
    if prior.runtime != "claude" || cloud_turn(&tip) {
        return None;
    }
    let session_id = prior.thread.clone()?;
    let header = turn_header(&tip)?;
    let busy = prior.running || context_busy(&tip, &header);
    let command = &header["command"];
    let args: Option<Vec<String>> = command["args"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect());
    let recorded = command["executablePath"].as_str().zip(args.as_deref());
    let cwd = header["cwd"].as_str().or_else(|| command["cwd"].as_str()).filter(|c| !c.is_empty());
    let sandbox = header["sandbox"].as_str().filter(|s| matches!(*s, "read-only" | "workspace-write" | "full-access"));
    let fallback = sandbox.and_then(|sandbox| crate::claude_context::recorded_claude_context_launch(recorded, cwd, sandbox));
    Some(crate::claude_context::ClaudeContextTurn { mission_id: tip, session_id, busy, account: prior.account, fallback })
}

fn claude_context_reader() -> Option<Arc<crate::claude_context::ClaudeContextReader>> {
    use crate::claude_context::{ClaudeContextReader, ClaudeContextTurn, ContextResources, ReaderOptions, prepare_claude_context_launch};
    let store = store()?;
    let mut held = crate::invariants::lock(&CLAUDE_CONTEXT);
    if let Some((root, reader)) = held.as_ref()
        && root == store.root()
    {
        return Some(reader.clone());
    }
    let resolve = claude_context_turn;
    let prepare_store = store.clone();
    let prepare = move |launch: &crate::claude_context::ClaudeContextLaunch, turn: &ClaudeContextTurn| {
        let store = &prepare_store;
        let env = account_launch_env(store, "claude", turn.account.as_deref())?.into_iter().map(|(k, v)| (k.to_owned(), v)).collect();
        let permission = |run: &str, mission: &str, cwd: &str| -> Result<(String, crate::claude_context::Held), String> {
            let bridge = crate::runtime::permission_bridge::Bridge::prepare(approvals_channel(), mission, run, cwd, Arc::new(AtomicBool::new(false)))
                .map_err(|e| e.to_string())?;
            Ok((bridge.config().to_owned(), Box::new(bridge)))
        };
        let browser = |_run: &str, mission: &str, cwd: &str| -> Result<(String, crate::claude_context::Held), String> {
            let mut unused = std::process::Command::new("claude");
            let registration = crate::browser_tools::Registration::prepare(&mut unused, "claude", mission, "context-inspection", Path::new(cwd), approvals_channel(), Arc::new(AtomicBool::new(false)))?
                .ok_or("The browser is unavailable.")?;
            let config = registration.claude_config().ok_or("The browser is unavailable.")?.to_owned();
            Ok((config, Box::new(registration)))
        };
        let skills = |own: bool, auto: bool| -> Result<(Vec<(String, String)>, crate::claude_context::Held), String> {
            struct Copies(Vec<PathBuf>);
            impl Drop for Copies {
                fn drop(&mut self) {
                    crate::skills::remove_copies(&self.0);
                }
            }
            let home = crate::home_folder::path();
            let plugins = crate::skills::prepare_claude(&store.root().join("claude-skills"), Path::new(&launch.cwd), own, home.as_deref(), auto, &crate::skills::sources_for_store(store, ""));
            let copies = Copies(crate::skills::copies_of(&plugins, None));
            Ok((plugins.iter().map(|p| (p.name.to_owned(), p.dir.to_string_lossy().into_owned())).collect(), Box::new(copies)))
        };
        prepare_claude_context_launch(launch, turn, &ContextResources { env, permission: &permission, browser: &browser, skills: &skills })
    };
    #[cfg(any(test, feature = "test-hooks"))]
    let run: Option<Arc<crate::claude_context::Run>> = Some(Arc::new(|command: &crate::claude_context::ContextCommand, stop: &crate::claude_context::Stop| {
        let stand_in = crate::invariants::lock(&hooks::CLAUDE_CONTEXT_RUN).clone();
        match stand_in {
            Some(run) => run(command, stop),
            None => crate::claude_context::run_claude_context(command, stop),
        }
    }));
    #[cfg(not(any(test, feature = "test-hooks")))]
    let run = None;
    let reader = Arc::new(ClaudeContextReader::new(ReaderOptions {
        file: store.root().join("claude-context-launches.json"),
        resolve: Arc::new(resolve),
        prepare: Arc::new(prepare),
        run,
        timeout: std::time::Duration::from_secs(10),
    }));
    *held = Some((store.root().to_path_buf(), reader.clone()));
    Some(reader)
}

/// The context ring's breakdown (`readContextBreakdown`): Claude Code's own `/context` estimate for the conversation's
/// last finished turn, or nothing while a turn runs, for another agent, or when it could not be read. Blocks until
/// known, so the window asks off its thread.
pub fn read_claude_context(conversation: &str) -> Option<crate::claude_context::ClaudeContextBreakdown> {
    if !ledger::safe_id(conversation) {
        return None;
    }
    claude_context_reader()?.read(conversation)
}

/// Ports codex-mission.ts `runtimeThreadIdOf` and `resumableThreadOf`: the last runtimeThreadId in the mission's events;
/// nothing after a failure that ended the session or a moved folder; else the one its own `continuesFrom` carried.
/// Running as the list and the reader read it: not once the process that ran it is gone (`orphaned`), so a follow-up
/// after a crash goes ahead instead of waiting out the file's quiet window.
pub fn prior_of(tip: &str) -> Result<Prior, String> {
    let path = find_ledger(tip).ok_or("The conversation's ledger could not be found.")?;
    let records = Tail::new(&path, 0).poll();
    let fresh = std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|m| std::time::SystemTime::now().duration_since(m).ok())
        .is_none_or(|age| age < ledger::ACTIVE_WINDOW);
    prior_from_records(&records, fresh && !orphaned(tip))
}

pub fn prior_from_records(records: &[Value], fresh: bool) -> Result<Prior, String> {
    let meta = records
        .iter()
        .find(|r| r["recordType"] == "mission.created")
        .map(|r| &r["metadata"])
        .ok_or("The conversation's ledger could not be read.")?;
    let runtime = meta["runtime"].as_str().unwrap_or_default().to_owned();
    let account = meta["resolvedRouteId"]
        .as_str()
        .and_then(crate::agent_accounts::account_from_route)
        .map(str::to_owned);
    let hub_antigravity =
        runtime == "antigravity" && meta["resolvedRouteId"].as_str() == Some("antigravity:hub");
    let mut held: Option<String> = None;
    let mut ended = false;
    let mut moved = false;
    for event in records.iter().filter_map(|r| r.get("event")) {
        let payload = &event["payload"];
        if event["type"] == "run.failed"
            && (payload["sessionEnded"] == true
                || (runtime == "antigravity"
                    && payload["message"]
                        .as_str()
                        .is_some_and(|m| m.to_ascii_lowercase().contains("trajectory not found"))))
        {
            held = None;
            ended = true;
            continue;
        }
        if event["type"] == "adapter.diagnostic" && payload["code"] == "host.folder_moved" {
            moved = true;
        }
        if let Some(t) = payload["runtimeThreadId"]
            .as_str()
            .filter(|t| !t.is_empty())
        {
            held = Some(t.to_owned());
        }
    }
    let thread = if moved || ended || hub_antigravity {
        None
    } else {
        held.or_else(|| {
            meta["continuesFrom"]["runtimeThreadId"]
                .as_str()
                .filter(|t| !t.is_empty() && t.len() <= 2048)
                .map(str::to_owned)
        })
    };
    let mut transcript = ledger::Transcript::default();
    transcript.apply(records.to_vec());
    let cli_version = meta["cliVersion"].as_str().map(str::to_owned);
    let command_args = meta["command"]["args"].as_array().map(|arr| {
        arr.iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect::<Vec<_>>()
    });
    Ok(Prior {
        cloud: meta["cloudComputer"] == true,
        runtime,
        account,
        running: transcript.running && fresh,
        thread,
        mode: meta["mode"].as_str().map(str::to_owned),
        cli_version,
        command_args,
        compacted: crate::brief_sessions::compacted_during(&records.iter().filter_map(|r| r.get("event").cloned()).collect::<Vec<_>>()),
    })
}

pub mod live_handoff;

// ---- running turns, stop ------------------------------------------------------------------------------------------
static RUNNING: Mutex<Option<HashMap<String, Arc<AtomicBool>>>> = Mutex::new(None);

/// Turn threads alive, their ending included (test builds): the hook guard waits for none (`hooks::settle_turn_threads`).
/// `RUNNING` cannot say this: a turn leaves it before its ending runs.
#[cfg(any(test, feature = "test-hooks"))]
static TURN_THREADS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// One turn thread counted in `TURN_THREADS`, from before it is spawned until the thread is done (or never started).
#[cfg(any(test, feature = "test-hooks"))]
struct TurnThread;
#[cfg(any(test, feature = "test-hooks"))]
impl TurnThread {
    fn begin() -> Self {
        TURN_THREADS.fetch_add(1, Ordering::SeqCst);
        TurnThread
    }
}
#[cfg(any(test, feature = "test-hooks"))]
impl Drop for TurnThread {
    fn drop(&mut self) {
        TURN_THREADS.fetch_sub(1, Ordering::SeqCst);
    }
}
static RUNNING_ACCOUNTS: Mutex<Option<HashMap<String, (crate::agent_accounts::Agent, String)>>> =
    Mutex::new(None);

fn with_running<T>(f: impl FnOnce(&mut HashMap<String, Arc<AtomicBool>>) -> T) -> T {
    let mut guard = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(HashMap::new))
}

fn with_running_accounts<T>(
    f: impl FnOnce(&mut HashMap<String, (crate::agent_accounts::Agent, String)>) -> T,
) -> T {
    let mut guard = RUNNING_ACCOUNTS.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(HashMap::new))
}

// Electron codex-mission.ts:3829 protects every account during admission; active runs
// protect only the account they have selected. The transition has no unprotected interval.
static STARTING_ACCOUNTS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
struct StartingAccount;
impl StartingAccount {
    fn begin() -> Self {
        let _gate = crate::agent_accounts::admission();
        STARTING_ACCOUNTS.fetch_add(1, Ordering::SeqCst);
        Self
    }
}
impl Drop for StartingAccount {
    fn drop(&mut self) { STARTING_ACCOUNTS.fetch_sub(1, Ordering::SeqCst); }
}

pub fn account_in_use(agent: crate::agent_accounts::Agent, account_id: &str) -> bool {
    STARTING_ACCOUNTS.load(Ordering::SeqCst) > 0
        || with_running_accounts(|m| m.values().any(|(a, id)| *a == agent && id == account_id))
}

/// Account commands share the engine lifetime. A request that races the owner's
/// creation with quit cannot start a sign-in after the owner was disposed.
pub(crate) fn account_command(change: crate::agent_accounts::Change) -> Result<crate::agent_accounts::Snapshot, String> {
    let store = store().ok_or("Locust's store is not available.")?;
    if CLOSING.load(Ordering::SeqCst) {
        return Err("Locust is closing. No account was changed.".into());
    }
    let accounts = accounts_for(&store);
    if CLOSING.load(Ordering::SeqCst) {
        accounts.dispose();
        return Err("Locust is closing. No account was changed.".into());
    }
    accounts.request(change)
}

pub fn accounts_for(store: &Store) -> Arc<crate::agent_accounts::Accounts> {
    let login = Arc::new(
        |agent: crate::agent_accounts::Agent,
         home: &Path,
         env: &[(&'static str, String)],
         done: Box<dyn FnOnce(bool) + std::marker::Send>| {
            let program = crate::runtime::find_executable(agent.as_str()).map_err(|e| e.to_string())?;
            crate::agent_accounts::start_login(&program, agent, home, env, done)
        },
    );
    crate::agent_accounts::shared(
        store.root(),
        login,
        Box::new(|| crate::org_policy::feature_refusal(Some(&crate::org_policy::current()), "accounts")),
        Box::new(account_in_use),
    )
}

/// Keep this descriptor until the selected account's actual process is over.
/// Shared by the engine, window panel runs, and detached-start preparation.
pub(crate) fn account_use_lease(
    store: &Store,
    runtime: &str,
    account: Option<&str>,
) -> Result<Option<crate::agent_accounts::Lease>, String> {
    if account.is_none() { return Ok(None); }
    if crate::agent_accounts::Agent::parse(runtime).is_none() {
        return Err(crate::agent_accounts::NOT_SUPPORTED.into());
    }
    accounts_for(store).lease_for_launch(runtime, account)
}

pub fn account_launch_env(
    store: &Store,
    runtime: &str,
    account: Option<&str>,
) -> Result<Vec<(&'static str, String)>, String> {
    let Some(account) = account else {
        return Ok(Vec::new());
    };
    if crate::agent_accounts::Agent::parse(runtime).is_none() {
        return Err(crate::agent_accounts::NOT_SUPPORTED.into());
    }
    accounts_for(store).launch_env(runtime, Some(account))
}

// Protected by the same RUNNING lock whenever a flag is inserted or removed.
// Aliases of a cloud mission share the exact flag, so shutdown must not stop
// either its mission id or its conversation anchor.
static CLOUD_RUN_FLAGS: Mutex<Option<HashSet<usize>>> = Mutex::new(None);

struct Registered(Vec<String>, Option<String>, Option<(String, String)>);
impl Drop for Registered {
    fn drop(&mut self) {
        with_running(|m| {
            let mut cloud = crate::invariants::lock(&CLOUD_RUN_FLAGS);
            self.0.iter().for_each(|k| {
                if let Some(flag) = m.remove(k) {
                    if let Some(cloud) = cloud.as_mut() { cloud.remove(&(Arc::as_ptr(&flag) as usize)); }
                }
            });
            if let Some((_, mission)) = &self.2 { live_handoff::unregistered(mission); }
        });
        if let Some(id) = &self.1 {
            #[cfg(test)]
            {
                let hook = crate::invariants::lock(&hooks::BEFORE_ACCOUNT_RELEASE).take();
                if let Some(hook) = hook { hook(); }
            }
            with_running_accounts(|m| drop(m.remove(id)));
        }
        if let Some((teammate_id, mission_id)) = &self.2 {
            let mut active = crate::invariants::lock(&ACTIVE_TEAMMATES);
            active.retain(|(t, m, _)| !(t == teammate_id && m == mission_id));
            if let Some(capable) = crate::invariants::lock(&STEER_CAPABLE).as_mut() {
                capable.remove(mission_id);
            }
            if let Some(queues) = crate::invariants::lock(&STEER_QUEUES).as_mut() {
                queues.remove(mission_id);
            }
        }
    }
}

/// Reserve the ordinary native slot: both transports compete for the same
/// mission/anchor and pool, before a cloud computer is prepared.
#[allow(clippy::too_many_arguments)]
fn register_turn(id: &str, anchor: &str, teammate: &Teammate, folder: &Path,
    runtime_name: &str, effective_account: Option<&str>, side_slot: Option<&str>,
    compare_slot: Option<&str>, flag: &Arc<AtomicBool>, handoff: Option<&live_handoff::Reservation>, cloud: bool,
    // The turn this one continues, when the conversation was named by another of its turns: held as well, or a second
    // start that names it otherwise finds nothing running.
    tip: Option<&str>) -> Result<Registered, String> {
    let tip = tip.filter(|tip| *tip != anchor && side_slot.is_none() && compare_slot.is_none());
    with_running(|m| {
        // Shutdown sets CLOSING before taking this same run-register
        // lock to capture its stop/checkpoint set. A slow admission may
        // not register a new turn behind that final receipt.
        if CLOSING.load(Ordering::SeqCst){return Err(SHUTTING_DOWN.into());}
        if let Some(slot) = side_slot {
            if m.contains_key(slot) {
                return Err("A side question is already running in this conversation.".to_owned());
            }
        } else if let Some(slot) = compare_slot {
            if m.contains_key(slot) {
                return Err("A turn is already running in this conversation.".to_owned());
            }
        } else if m.contains_key(anchor) || tip.is_some_and(|tip| m.contains_key(tip)) || live_handoff::blocks(anchor, handoff) {
            return Err("A turn is already running in this conversation.".to_owned());
        }
        if live_turns(m) >= MAX_LIVE_TURNS {
            return Err(too_many_live());
        }
        let mut keys = Vec::new();
        let register_teammate = side_slot.is_none() && compare_slot.is_none();
        if let Some(slot) = side_slot {
            m.insert(slot.to_owned(), flag.clone());
            keys.push(slot.to_owned());
        } else if let Some(slot) = compare_slot {
            m.insert(slot.to_owned(), flag.clone());
            keys.push(slot.to_owned());
        } else {
            m.insert(anchor.to_owned(), flag.clone());
            keys.push(anchor.to_owned());
            if let Some(tip) = tip {
                m.insert(tip.to_owned(), flag.clone());
                keys.push(tip.to_owned());
            }
        }
        m.insert(id.to_owned(), flag.clone());
        keys.push(id.to_owned());
        let account_key = if let (Some(agent), Some(acc)) = (
            crate::agent_accounts::Agent::parse(runtime_name),
            effective_account,
        ) {
            with_running_accounts(|am| am.insert(id.to_owned(), (agent, acc.to_owned())));
            Some(id.to_owned())
        } else {
            None
        };
        let teammate_key = if register_teammate {
            live_handoff::registered(id, anchor);
            crate::invariants::lock(&ACTIVE_TEAMMATES).push((
                teammate.id.clone(),
                id.to_owned(),
                folder.to_path_buf(),
            ));
            Some((teammate.id.clone(), id.to_owned()))
        } else {
            None
        };
        if cloud { crate::invariants::lock(&CLOUD_RUN_FLAGS).get_or_insert_with(HashSet::new).insert(Arc::as_ptr(flag) as usize); }
        Ok(Registered(keys, account_key, teammate_key))
    })
}

/// Every turn (and conversation anchor) this process is running now.
/// shared/live-missions.ts MAX_LIVE_MISSIONS: past this many turns at once the screen stalls, so the ninth is refused.
pub const MAX_LIVE_TURNS: usize = 8;

/// codex-mission.ts, the pool's refusal, in Electron's words.
pub fn too_many_live() -> String {
    format!("Up to {MAX_LIVE_TURNS} missions can run at once. Wait for one to finish or stop it first.")
}

/// Turns running in this process: each registers under its conversation and its own id, sharing one stop flag.
fn live_turns(m: &HashMap<String, Arc<AtomicBool>>) -> usize {
    m.values().map(Arc::as_ptr).collect::<std::collections::HashSet<_>>().len()
}

/// A native turn id names the process that ran it (`mission_native_<pid>_<nanos>`, with its Windows birth suffix). It is orphaned when that process is
/// this one and no longer runs it, or another process that is gone, unless this one took it up again (a cloud task
/// Locust went back to). Ids of any other shape are never orphaned here.
pub fn orphaned(mission_id: &str) -> bool {
    let Some(owner)=crate::process_identity::exact_mission_owner(mission_id) else{return false;};
    if owns(mission_id){return false;}
    owner.pid==std::process::id()||owner.gone_now()
}

/// Starts doing admission work before their run has an address. This is
/// distinct from the account gate (which cloud starts do not enter).
/// Update and read it under RUNNING's lock so a quit look cannot see a gap
/// between the pending start and the admitted turn.
static STARTING_TURNS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
struct StartingTurn;
impl StartingTurn {
    fn begin()->Result<Self,String>{
        with_running(|_|{
            if CLOSING.load(Ordering::SeqCst){return Err(SHUTTING_DOWN.into());}
            STARTING_TURNS.fetch_add(1,Ordering::SeqCst);
            Ok(Self)
        })
    }
}
impl Drop for StartingTurn{
    fn drop(&mut self){with_running(|_|{STARTING_TURNS.fetch_sub(1,Ordering::SeqCst);});}
}
pub const QUIT_ADMISSION_UNKNOWN:&str="Locust could not check whether every teammate is still working.";
pub(crate) fn running_for_quit()->Result<Vec<String>,String>{
    with_running(|m|{
        // A named registered turn is already enough to ask. But a missing
        // run address while another process's Send is in admission is not
        // a known idle answer.
        if m.is_empty() && STARTING_TURNS.load(Ordering::SeqCst)>0{
            return Err(QUIT_ADMISSION_UNKNOWN.into());
        }
        Ok(m.keys().cloned().collect())
    })
}

pub fn running_ids() -> Vec<String> {
    with_running(|m| m.keys().cloned().collect())
}

/// The same run-register look names the stop aliases and each turn itself.
/// Browser history's liveMissionIds is the latter, never its old anchor.
pub(crate) fn running_with_live_mission_ids() -> (Vec<String>, Vec<String>) {
    with_running(|m| (m.keys().cloned().collect(), running_turn_ids(m)))
}

/// The folder Locust has open: Electron's last workspace, read only.
pub fn open_folder() -> Option<PathBuf> {
    workspace_folder(store()?.electron())
}

/// Did this process start a turn in this conversation that is still running? (Stop shows only for those.)
pub fn owns(conversation: &str) -> bool {
    with_running(|m| m.contains_key(conversation) || live_handoff::blocks(conversation, None))
}

/// What a press of Stop means for a run that may not have a name yet (Electron's `stopPress`).
pub use crate::stop_press::{StopPress, StoppableRun, is_stoppable, stop_press};

fn request_stop(flag: Arc<AtomicBool>) -> String {
    flag.store(true, Ordering::Relaxed);
    "Stop requested".to_string()
}
pub fn stop(conversation: &str) -> Result<String, String> {
    with_running(|m| m.get(conversation).cloned()).map(request_stop)
        .ok_or_else(|| "This window did not start that turn, so it will not stop it.".to_string())
}

pub const STOP_MISSION_NOT_ACTIVE: &str = "That mission is no longer active.";

/// Browser cancel names an exact run, not an anchor. Check and take its flag
/// together: an older run's mission id may be a NEW run's conversation key.
pub fn stop_mission(mission: &str) -> Result<String, String> {
    with_running(|m| {
        running_turn_ids(m).iter().any(|id| id == mission)
            .then(|| m.get(mission).cloned()).flatten()
    }).map(request_stop).ok_or_else(|| STOP_MISSION_NOT_ACTIVE.into())
}

static SHUTDOWN: std::sync::LazyLock<Mutex<Arc<crate::quit_receipt::QuitReceipt>>> =
    std::sync::LazyLock::new(|| Mutex::new(Arc::new(crate::quit_receipt::QuitReceipt::new())));
const SHUTDOWN_RECEIPT_WAIT: Duration = Duration::from_secs(25);

/// Set once the window closes (codex-mission.ts:4031 `disposed`): no start after it, whatever asks for one.
static CLOSING: AtomicBool = AtomicBool::new(false);
/// codex-mission.ts:1866-1870's words for a start after the shutdown began.
const SHUTTING_DOWN: &str = "The mission service is shutting down.";

/// What the last quit could not write (bounded-shutdown.ts `failed`): Electron leaves with exit code 1 when its flush
/// throws, rather than as a clean exit. Cleared as each quit begins.
static SHUTDOWN_FAILURES: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// After `wait_for_shutdown`: what the quit could not write to disk, if anything, said as one line each. The app leaves
/// with a failure, not a clean exit, when there is any (index.ts: `failed` calls `app.exit(1)`).
pub fn shutdown_failed() -> Option<String> {
    let failures = crate::invariants::lock(&SHUTDOWN_FAILURES);
    (!failures.is_empty()).then(|| failures.join("\n"))
}

/// On window close: ask every turn to stop, at once and without waiting. A background thread watches for each turn to
/// write its terminal record (the runtime's own watchdog kills an unresponsive server after five seconds). The UI
/// thread never waits here; `wait_for_shutdown` runs after the window is gone.
pub fn shutdown_in_background() {
    start_shutdown(Duration::from_secs(8), true);
}

/// Synthetic successive quits use new receipts; the process's production
/// shutdown entry above remains single-shot.
pub fn shutdown_in_background_for(limit: Duration) {
    #[cfg(test)]
    reset_shutdown_receipt();
    start_shutdown(limit, false);
}

#[cfg(any(test, feature = "test-hooks"))]
fn reset_shutdown_receipt() {
    let mut held = crate::invariants::lock(&SHUTDOWN);
    if held.asked() {
        let _ = held.wait(SHUTDOWN_RECEIPT_WAIT);
    }
    *held = Arc::new(crate::quit_receipt::QuitReceipt::new());
}

fn start_shutdown(limit: Duration, stop_chat: bool) {
    let receipt = crate::invariants::lock(&SHUTDOWN).clone();
    receipt.ask("native-shutdown", || {
        // Dispose probes only in the process that owns them; admission closes
        // before the worker waits on any turn or transport.
        CLOSING.store(true, Ordering::SeqCst);
        #[cfg(unix)]
        crate::cloud_service::close_owner();
        crate::invariants::lock(&SHUTDOWN_FAILURES).clear();
        // codex-mission.ts dispose names the turns before asking them to stop,
        // since each leaves the running list as it settles.
        let cut_short = with_running(|m| {
            let cloud = crate::invariants::lock(&CLOUD_RUN_FLAGS);
            let mut local = HashMap::new();
            for (key, flag) in m.iter() {
                if !cloud.as_ref().is_some_and(|cloud| cloud.contains(&(Arc::as_ptr(flag) as usize))) {
                    flag.store(true, Ordering::Release);
                    local.insert(key.clone(), flag.clone());
                }
            }
            running_turn_ids(&local)
        });
        move || {
            // No login is owned by the window in split mode. Cancel the
            // already-registered owner only; do not create one just to quit.
            let accounts_closed = if let Some(accounts) = store().and_then(|store| crate::agent_accounts::registered(store.root())) {
                accounts.dispose();
                accounts.wait_for_closed_changes(Duration::from_secs(2))
            } else { true };
            #[cfg(not(test))]
            crate::agents::dispose_probes();
            let deadline = Instant::now() + limit;
            while with_running(|m| !m.is_empty()) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(25));
            }
            let still_running = with_running(|m| !m.is_empty());
            checkpoint_cut_short(&cut_short);
            if stop_chat { crate::chat_host::stop_local(); }
            if let Some(why) = shutdown_failed() { return Err(why); }
            if !accounts_closed {
                return Err("Locust could not finish closing its account sign-ins. The update was not installed.".into());
            }
            if still_running {
                return Err("Locust stopped waiting before every turn could write its ending. The update was not installed.".into());
            }
            Ok(())
        }
    });
}

/// Legacy callers can wait without making a receipt disappear for the real quit.
pub fn wait_for_shutdown() {
    let receipt = crate::invariants::lock(&SHUTDOWN).clone();
    if receipt.asked() {
        let _ = receipt.wait(SHUTDOWN_RECEIPT_WAIT);
    }
}

/// The final, cached disposition of this process's only actual quit.
pub(crate) fn shutdown_receipt() -> Result<(), String> {
    let receipt = crate::invariants::lock(&SHUTDOWN).clone();
    receipt.wait(SHUTDOWN_RECEIPT_WAIT)
}

/// Each running turn's own id, oldest first: of the keys that share one stop flag (its conversation's anchor, a slot,
/// and the turn itself), the newest id this process gave a turn (`new_id`). With none of its own, the turn is one this
/// process went back to after a restart, under the id it had. Keys of any other shape are never a turn this process
/// could have records for.
fn running_turn_ids(m: &HashMap<String, Arc<AtomicBool>>) -> Vec<String> {
    let pid=std::process::id();
    let current=crate::process_identity::observe(pid);
    let unix=crate::process_identity::self_unix_birth();
    let mut newest: HashMap<*const AtomicBool, ((bool, u128), &String)> = HashMap::new();
    for (key, flag) in m {
        let Some(owner)=crate::process_identity::exact_mission_owner(key) else{continue;};
        let own=owner.pid==pid&&!owner.gone(current,unix);
        let rank=(own,owner.nanos);
        let held = newest.entry(Arc::as_ptr(flag)).or_insert((rank, key));
        if rank > held.0 {
            *held = (rank, key);
        }
    }
    let mut turns: Vec<(u128, String)> = newest.into_values().map(|((_, nanos), key)| (nanos, key.clone())).collect();
    turns.sort();
    turns.into_iter().map(|(_, id)| id).collect()
}

/// codex-mission.ts `dispose`: each turn the quit cut short is reconciled with reason "shutdown", AFTER its own records
/// have landed (it has left the running list), so the checkpoint describes the finished ledger rather than racing it. A
/// turn still running at the deadline gets none. Best effort: one that cannot be written is said in the log and the quit
/// goes on to the next.
fn checkpoint_cut_short(turns: &[String]) {
    for id in turns {
        if owns(id) {
            continue;
        }
        if let Err(why) = checkpoint_on_quit(id) {
            eprintln!("The checkpoint for {id} was not written as Locust closed: {why}");
        }
    }
}

fn checkpoint_on_quit(id: &str) -> Result<(), String> {
    let store = store().ok_or("Native data folder could not be determined.")?;
    let turn = turn_records(id).ok_or("its records could not be read")?;
    // Native writes only its own ledgers; Electron's are read.
    if !store.ledger_dir().is_ok_and(|dir| turn.path.starts_with(dir)) {
        return Err("its ledger is not native's own".into());
    }
    let epoch = turn.checkpoints as u64 + 1;
    let checkpoint = crate::carry_on::reconcile(&turn.metadata, &turn.events, turn.incomplete, "shutdown", epoch, &crate::ledger_write::now());
    // A turn whose records could not be found or are not native's is not one native writes; a write that failed is.
    crate::ledger_write::append_checkpoint(&turn.path, &checkpoint).map_err(|e| {
        let why = e.to_string();
        crate::invariants::lock(&SHUTDOWN_FAILURES).push(format!("The checkpoint for {id} was not written as Locust closed: {why}"));
        why
    })
}

/// The registry key of the turn the window may stop right now: the newest turn of what it shows, or the
/// conversation itself, but only when THIS process started it. Ownership is the registry, not a flag the window keeps
/// (which is cleared whenever the view changes).
pub fn owned_key(tip: Option<&str>, conversation: Option<&str>) -> Option<String> {
    [tip, conversation]
        .into_iter()
        .flatten()
        .find(|k| !k.is_empty() && owns(k))
        .map(str::to_owned)
}

// ---- approvals: one channel for the process; the window decides, the turn loop appends --------
static APPROVALS: Mutex<Option<std::sync::Arc<Channel>>> = Mutex::new(None);

pub fn approvals_channel() -> std::sync::Arc<Channel> {
    let mut guard = crate::invariants::lock(&APPROVALS);
    guard.get_or_insert_with(Channel::new).clone()
}

/// Cards waiting on the person right now.
pub fn waiting_approvals() -> Vec<ApprovalRequest> {
    approvals_channel().waiting()
}

/// Cards waiting for one mission (or conversation tip): the door says a turn waits on the person.
pub fn waiting_approvals_for(mission_id: &str) -> Vec<ApprovalRequest> {
    approvals_channel().waiting_for_mission(mission_id)
}

/// Answer a card from the window. Refused after the turn ended.
/// A question card's answers, to the channel that holds it.
pub fn answer_approval(approval_id: &str, answers: Vec<(String, Vec<String>)>) -> Result<(), String> {
    approvals_channel().decide(Answer::Answers { approval_id: approval_id.into(), answers }).map(|_| ())
}

pub fn decide_approval(
    approval_id: &str,
    decision: Decision,
    reason: Option<String>,
) -> Result<(), String> {
    approvals_channel()
        .decide(Answer::Decision {
            approval_id: approval_id.into(),
            decision,
            reason,
        })
        .map(|_| ())
}

// ---- send --------------------------------------------------------------------------------------------------------
pub struct Send {
    /// Who the turn is for; `nobody` for a conversation that has no teammate.
    pub teammate: Teammate,
    /// The conversation being continued (its anchor id). The newest turn is never taken from the window: it is read
    /// from disk, in both folders, when sending.
    pub conversation: Option<String>,
    pub prompt: String,
    pub model: Option<String>,
    pub effort: Option<String>,
}

/// A CONVERSATION WITH NO TEAMMATE (Electron 0.878; Colin, 17 Nov: "Can we make it so you can interact with
/// conversations?"). One the person started without a teammate, or whose teammate was removed, is continued on its own
/// agent and model, belonging to nobody: no owner is recorded, no teammate's instructions, skills, keys or memory go
/// into its brief, and no allow rule can be saved for one. The organization's policy and spending cap still hold.
pub fn nobody(runtime: Option<String>, model: Option<String>) -> Teammate {
    Teammate {
        id: String::new(),
        name: "This conversation".into(),
        role: String::new(),
        runtime,
        model,
        account: None,
        busy: false,
        runs_in: String::new(),
        folder: None,
    }
}

/// A turn for `nobody`: the empty id no roster entry can have.
pub fn is_nobody(teammate: &Teammate) -> bool {
    teammate.id.is_empty()
}

/// A random version-4 UUID from the OS's random source: what Copilot accepts for `--session-id`.
pub fn uuid_v4() -> io::Result<String> {
    let mut b = [0u8; 16];
    crate::secure_random::fill(&mut b)?;
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &h[0..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..32]
    ))
}

fn new_id() -> String {crate::process_identity::new_mission_id()}

/// A Claude Code command with the command guard and without any ticked connectors or session fork.
pub fn claude_args(
    mode: Mode,
    bridge: Option<&str>,
    browser: Option<&str>,
    guard_settings: &str,
    model: Option<&str>,
    effort: Option<&str>,
    resume: Option<&str>,
    references: &[&str],
    skills: &[&str],
) -> Result<Vec<String>, String> {
    claude_args_for_turn(crate::runtime::claude::PrintOptions {
        mode,
        bridge,
        browser,
        guard_settings: Some(guard_settings),
        model,
        effort,
        resume,
        references,
        skills,
        ..Default::default()
    }, false)
}

/// Load account connectors when the teammate has a tick, then apply the turn's approval policy to their allow rules.
pub(crate) fn claude_args_for_turn(
    mut options: crate::runtime::claude::PrintOptions<'_>,
    ask_every_connector: bool,
) -> Result<Vec<String>, String> {
    options.account_connectors = !options.connectors.is_empty();
    options.connectors =
        crate::runtime::claude::claude_connector_rules(options.mode, ask_every_connector, options.connectors);
    crate::runtime::claude::print_args(&options)
}

/// A reply on another agent: the brief that starts it, the link it records, and the stopped turn's checkpoint.
struct RouteSwitch {
    prompt: String,
    link: Value,
    checkpoint: Value,
    /// What the composed handoff carries, for the preview under the box (`handoff_preview`).
    kept: Vec<String>,
    omitted: Vec<String>,
    task_clipped: bool,
    /// A long task handed over by file (`.locust/attachments/conversation-<id>.md`).
    task_by_file: bool,
    /// The stopped turn's ledger, when it is the native engine's own (the checkpoint is appended there).
    native_prior: Option<PathBuf>,
}

/// One turn's records, read whole: its metadata, its events in order, its checkpoints, and whether every line read.
pub struct TurnRecords {
    pub path: PathBuf,
    pub metadata: Value,
    pub events: Vec<Value>,
    pub checkpoints: usize,
    pub incomplete: bool,
}

pub fn turn_records(mission: &str) -> Option<TurnRecords> {
    let path = find_ledger(mission)?;
    let text = std::fs::read_to_string(&path).ok()?;
    let lines = text.lines().filter(|l| !l.trim().is_empty()).count();
    let records = Tail::new(&path, 0).poll();
    let metadata = records.iter().find(|r| r["recordType"] == "mission.created")?["metadata"].clone();
    let mut events: Vec<Value> = records.iter().filter_map(|r| r.get("event").cloned()).collect();
    events.sort_by_key(|e| e["sequence"].as_u64().unwrap_or(0));
    events.dedup_by_key(|e| e["sequence"].as_u64());
    let checkpoints = records.iter().filter(|r| r["recordType"] == "mission.checkpoint").count();
    // An answered approval is a line of its own kind that this reader has no use for. Counted as damage, a turn with one
    // refused every switch to another agent.
    // An event the reader cannot place is damage all the same: it may be the only word of a file that was changed.
    let damaged = |line: &str| !serde_json::from_str::<Value>(line).is_ok_and(|record| match record["recordType"].as_str() {
        Some("mission.event") => crate::ledger::decode_value(record.clone()).is_some(),
        kind => kind.is_some(),
    });
    // The reader also leaves out a line that is too long for it, and a last one whose end was never written.
    let incomplete = records.len() < lines && (!text.ends_with('\n')
        || text.lines().any(|line| !line.trim().is_empty() && (line.len() > ledger::MAX_LINE || damaged(line))));
    Some(TurnRecords { incomplete, path, metadata, events, checkpoints })
}

/// earlierTurnsOf: the turns before this one, oldest first, up to four.
/// A conversation up to and including this turn, oldest first, as a cold brief quotes it (Electron
/// `[...earlierTurnsOf(prior), { asked, answered: latestFinal }]`).
pub fn turns_through(mission: &str) -> Vec<crate::carry_on::EarlierTurn> {
    let Some(turn) = turn_records(mission) else { return Vec::new() };
    let mut turns = earlier_turns(&turn.metadata);
    turns.push(crate::carry_on::EarlierTurn {
        asked: turn.metadata["prompt"].as_str().unwrap_or_default().to_owned(),
        answered: crate::carry_on::latest_final(&turn.events),
    });
    turns
}

/// What a reply that cannot resume is told (codex-mission.ts `coldEarlier`): the conversation through its newest turn,
/// except that newest turn when it went unanswered and this reply is the same words again (Send again, 0.496).
/// The first turn of the conversation `mission` is in, walked back through each turn's `continuesFrom` (codex-mission.ts
/// `firstTurnOf`): a link to a turn not in the ledger ends the walk there.
fn first_turn_of(mission: &str) -> String {
    let mut first = mission.to_owned();
    let mut seen = HashSet::new();
    while seen.insert(first.clone()) {
        let Some(earlier) = turn_records(&first).and_then(|t| t.metadata["continuesFrom"]["missionId"].as_str().map(str::to_owned)) else { break };
        first = earlier;
    }
    first
}

fn cold_earlier(tip: &str, prompt: &str) -> Vec<crate::carry_on::EarlierTurn> {
    let Some(turn) = turn_records(tip) else { return Vec::new() };
    let mut turns = earlier_turns(&turn.metadata);
    let asked = turn.metadata["prompt"].as_str().unwrap_or_default();
    let answered = crate::carry_on::latest_final(&turn.events);
    let again = answered.as_deref().unwrap_or_default().trim().is_empty() && asked.trim() == prompt.trim();
    if !again {
        turns.push(crate::carry_on::EarlierTurn { asked: asked.to_owned(), answered });
    }
    turns
}

fn earlier_turns(metadata: &Value) -> Vec<crate::carry_on::EarlierTurn> {
    let mut turns = Vec::new();
    let mut from = metadata["continuesFrom"]["missionId"].as_str().map(str::to_owned);
    let mut seen = HashSet::new();
    while let Some(id) = from.take() {
        if turns.len() >= 4 || !seen.insert(id.clone()) {
            break;
        }
        let Some(earlier) = turn_records(&id) else { break };
        turns.insert(
            0,
            crate::carry_on::EarlierTurn {
                asked: earlier.metadata["prompt"].as_str().unwrap_or_default().to_owned(),
                answered: crate::carry_on::latest_final(&earlier.events),
            },
        );
        from = earlier.metadata["continuesFrom"]["missionId"].as_str().map(str::to_owned);
    }
    turns
}

/// `write`: a send writes a long task's file; a preview only names where it would go (`longTaskFilePath`).
fn route_switch(store: &Store, tip: &str, reply: &str, left_out_by_you: &[String], write: bool) -> Result<RouteSwitch, String> {
    let prior = turn_records(tip).ok_or("That conversation cannot be continued: its earlier mission is not in the ledger.")?;
    route_switch_from(store, tip, prior, Some(reply), left_out_by_you, None, write)
}

fn route_switch_from(store: &Store, tip: &str, prior: TurnRecords, reply: Option<&str>, left_out_by_you: &[String], source_folder: Option<&Path>, write: bool) -> Result<RouteSwitch, String> {
    let earlier = earlier_turns(&prior.metadata);
    route_switch_from_earlier(store, tip, prior, reply, left_out_by_you, source_folder, write, &earlier)
}

/// The browser has already read a whole, checked chain from its own
/// profile. Compose the same preview as Send without consulting a second
/// process's current folder or writing any attachments/checkpoints.
pub(crate) fn desk_handoff_preview(store:&Store,tip:&str,prior:TurnRecords,runtime:&str,reply:&str,leave:&[String],earlier:&[crate::carry_on::EarlierTurn])->Value {
    let from=prior.metadata["runtime"].as_str().unwrap_or_default().to_owned();
    if from==runtime{return json!({"kind":"same"});}
    match route_switch_from_earlier(store,tip,prior,Some(reply),leave,None,false,earlier){
        Ok(sw)=>{
            let mut out=json!({"kind":"switch","fromRuntime":from,"kept":sw.kept,"omitted":sw.omitted,
                "unsettledCount":sw.checkpoint["unsettledActions"].as_array().map_or(0,Vec::len),
                "taskByFile":sw.task_by_file,"taskClipped":sw.task_clipped});
            if let Some(leave)=sw.link.get("leftOutByYou"){out["leftOutByYou"]=leave.clone();}
            out
        }
        Err(message)=>json!({"kind":"refused","message":message}),
    }
}

fn route_switch_from_earlier(store: &Store, tip: &str, prior: TurnRecords, reply: Option<&str>, left_out_by_you: &[String], source_folder: Option<&Path>, write: bool, earlier:&[crate::carry_on::EarlierTurn]) -> Result<RouteSwitch, String> {
    let epoch = prior.checkpoints as u64 + 1;
    let checkpoint = crate::carry_on::reconcile(&prior.metadata, &prior.events, prior.incomplete, "route-switch", epoch, &crate::ledger_write::now());
    if checkpoint["resumeSafety"] == "unsafe" {
        return Err(format!(
            "That conversation cannot be continued safely on another runtime: {}",
            checkpoint["safetyReason"].as_str().unwrap_or_default()
        ));
    }
    let from = prior.metadata["runtime"].as_str().unwrap_or_default();
    let original = prior.metadata["prompt"].as_str().unwrap_or_default();
    // A long task goes by file (long-task-file.ts, 0.513), into the project the conversation worked in.
    let task_file = if write {
        source_folder.map(Path::to_path_buf)
            .or_else(|| project_it_worked_in(store, &prior.metadata))
            .and_then(|project| crate::carry_on::long_task_file(original, &project, tip))
    } else {
        crate::carry_on::long_task_file_path(original, tip)
    };
    let briefing = crate::carry_on::compose_handoff_brief(
        original,
        &checkpoint,
        crate::carry_on::display_name(from),
        reply,
        earlier,
        crate::carry_on::how_turn_ended(&prior.events),
        left_out_by_you,
        task_file.as_deref(),
    )
    .ok_or("That conversation is too long to carry to another runtime with this reply.")?;
    // The file rides as an attachment, in front of the brief, like any other file the run is handed.
    let prompt = match &task_file {
        Some(file) => crate::attachments::with_attachments(&briefing.prompt, std::slice::from_ref(file)),
        None => briefing.prompt,
    };
    let mut link = json!({"missionId": tip, "checkpointEpoch": epoch, "reason": "route-switch"});
    if !briefing.omitted.is_empty() {
        link["leftOut"] = json!(briefing.omitted);
    }
    if !briefing.left_out_by_you.is_empty() {
        link["leftOutByYou"] = json!(briefing.left_out_by_you);
    }
    let native_prior = store.ledger_dir().ok().filter(|dir| prior.path.starts_with(dir)).map(|_| prior.path.clone());
    Ok(RouteSwitch { prompt, link, checkpoint, native_prior, kept: briefing.kept, omitted: briefing.omitted, task_clipped: briefing.task_clipped, task_by_file: task_file.is_some() })
}

/// What a reply on `runtime` in this conversation would carry, composed as the send composes it (Electron's
/// HANDOFF_PREVIEW_CHANNEL). Reads only: nothing is written or started.
pub fn handoff_preview(conversation: &str, runtime: &str, reply: &str, left_out_by_you: &[String]) -> crate::carry_on::HandoffPreview {
    use crate::carry_on::HandoffPreview;
    let Some(store) = store() else { return HandoffPreview::Same };
    let Ok(tip) = real_tip(conversation) else { return HandoffPreview::Same };
    let Some(prior) = turn_records(&tip) else { return HandoffPreview::Same };
    if prior.metadata["runtime"].as_str().unwrap_or_default() == runtime {
        return HandoffPreview::Same;
    }
    match route_switch(&store, &tip, reply, left_out_by_you, false) {
        Ok(sw) => HandoffPreview::Switch {
            unsettled_count: sw.checkpoint["unsettledActions"].as_array().map_or(0, Vec::len),
            kept: sw.kept,
            omitted: sw.omitted,
            task_by_file: sw.task_by_file,
            task_clipped: sw.task_clipped,
        },
        Err(message) => HandoffPreview::Refused(message),
    }
}

/// Turns remembered as carried on; the oldest go first (carry-on.ts:92, 98).
const CARRIED_REMEMBERED: usize = 500;
/// Turns already carried on, so a second press while the first is starting is refused rather than run twice.
static CARRIED: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn remember_carried(mission: &str) {
    let mut carried = crate::invariants::lock(&CARRIED);
    carried.retain(|m| m != mission);
    carried.push(mission.to_owned());
    if carried.len() > CARRIED_REMEMBERED {
        let drop_n = carried.len() - CARRIED_REMEMBERED;
        carried.drain(..drop_n);
    }
}

/// Turns that have left `RUNNING` and whose ending has not yet said whether it carries them on (main/index.ts run-end:
/// 'carry on' before 'attention', 0.774), so the window tells of none of them too early.
static UNSAID: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// One turn in `UNSAID`, from before it leaves `RUNNING` until its ending has said whether it carries on.
struct Unsaid(String);
impl Unsaid {
    fn begin(mission: &str) -> Self {
        crate::invariants::lock(&UNSAID).push(mission.to_owned());
        Unsaid(mission.to_owned())
    }
}
impl Drop for Unsaid {
    fn drop(&mut self) {
        crate::invariants::lock(&UNSAID).retain(|m| m != &self.0);
    }
}

/// index.ts:2733–2747: carry on is decided before attention and
/// before the linked chats see the ending. Keep this ordering together
/// with the gate that owns the exact ended mission.
fn settle_end_before_chat(unsaid: Unsaid, carry: impl FnOnce()) {
    let mission = unsaid.0.clone();
    carry();
    drop(unsaid);
    crate::chat_host::on_run_ended(&mission);
}

/// main/index.ts's 'attention' step, after 'carry on': whether the window may tell of a turn that has left
/// `running_ids` (its limit, its question, its finish). `None` while its ending has not yet said whether it carries on;
/// `Some(false)` once it was carried on, so nothing says it stopped and is waiting (`carryOn.carried`); `Some(true)`
/// otherwise.
pub fn may_tell_of_end(mission: &str) -> Option<bool> {
    if crate::invariants::lock(&UNSAID).iter().any(|m| m == mission) {
        return None;
    }
    Some(!crate::invariants::lock(&CARRIED).iter().any(|m| m == mission))
}

/// Attention is decided in the process that ends and carries turns, not the window's local statics.
pub(crate) fn end_attention_state() -> (Vec<String>, Vec<String>) {
    let unsaid = crate::invariants::lock(&UNSAID);
    let carried = crate::invariants::lock(&CARRIED);
    (unsaid.clone(), carried.clone())
}

/// main/carry-on.ts `carry`: carry a turn that stopped on its plan, its provider or its process on to another agent.
/// The new turn continues the conversation in the stopped turn's mode (and an app's folder), told what was done.
/// Returns the new turn's id, the folder it works in and the mode it runs in.
pub fn carry(mission: &str, runtime: &str, model: Option<&str>) -> Result<(String, Option<String>, String), String> {
    carry_with(mission, runtime, model, &crate::carry_on::CarryOnAlso::default())
}

/// mission-mode.ts `parsedMissionMode`: the mode a start, a handoff or a resume asks for, read the one way every path
/// reads it. A mode Locust knows travels as itself; anything else (missing, malformed) is read-only Ask, so a bad request
/// never widens what a run may touch.
pub fn requested_mode(value: Option<&str>) -> Mode {
    value.and_then(Mode::parse).unwrap_or(Mode::Ask)
}

/// main/carry-on.ts `carry` with an app's extras (0.882): picking up a turn Locust closed under (on its own agent too),
/// or moving a finished conversation to another agent with a message (or appending a message to a stopped carry-on).
/// On its own agent, a turn Locust's quit cut short whose card offers Resume is resumed from its checkpoint
/// (codex-mission.ts `resume`, `resume_from_checkpoint`).
pub fn carry_with(
    mission: &str,
    runtime: &str,
    model: Option<&str>,
    also: &crate::carry_on::CarryOnAlso,
) -> Result<(String, Option<String>, String), String> {
    if crate::invariants::lock(&CARRIED).iter().any(|m| m == mission) {
        return Err("This turn was already carried on.".into());
    }
    let store = store().ok_or("Native data folder could not be determined.")?;
    let prior = turn_records(mission).ok_or("This conversation is not in the record any more, so it cannot be carried on.")?;
    let from = prior.metadata["runtime"].as_str().unwrap_or_default().to_owned();
    // carry-on.ts modeOf: a turn recorded before modes were is read by its sandbox; a recorded mode is read the one way a
    // start, a handoff and a resume read it, so one Locust does not know is Ask, never the teammate's own.
    let mode = match &prior.metadata["mode"] {
        Value::Null if prior.metadata["sandbox"] == "read-only" => Mode::Ask,
        Value::Null => Mode::AcceptEdits,
        recorded => requested_mode(recorded.as_str()),
    }
    .as_str()
    .to_owned();
    // The card's Resume (ResumeCard.tsx): the turn's own agent and nothing to add, where the record offers it.
    let spent_account = prior.metadata["resolvedRouteId"].as_str().and_then(crate::agent_accounts::account_from_route);
    let resuming = also.message.is_none() && also.account.is_none() && runtime == from && resume_offered(&prior);
    let decision = if resuming {
        None
    } else {
        Some(crate::carry_on::carry_decision_with_account(
            crate::carry_on::phase_of(&prior.events),
            &prior.events,
            &from,
            runtime,
            &mode,
            also,
            spent_account,
        )?)
    };
    if let Some(id) = &also.account {
        let added = accounts_for(&store).list()?.into_iter().find(|a| a.id == *id && a.agent.as_str() == runtime);
        if added.is_none_or(|a| a.state != crate::agent_accounts::AccountState::Ready) {
            return Err("Choose a signed-in account of this agent. Nothing was started.".into());
        }
        if crate::limits::limited_runtimes(&store).contains_key(&crate::agent_accounts::usage_key(runtime, Some(id))) {
            return Err("That account is at its limit. Nothing was started.".into());
        }
    }
    let owner = crate::people::owner_of(&store, mission).ok_or("This conversation no longer has a teammate, so it cannot be carried on.")?;
    let mut teammate = roster_in(&store)?
        .into_iter()
        .find(|t| t.id == owner)
        .ok_or("This conversation no longer has a teammate, so it cannot be carried on.")?;
    // A conversation an app sent to a folder is carried on there, checked again: it may be gone.
    let mut folder = None;
    if let Some(was) = crate::door_tools::conversation_folder(&prior.metadata["startedBy"]) {
        folder = Some(crate::door::check_folder(&store, &was).map_err(|why| format!("This conversation worked in {was}: {why}"))?);
    }
    remember_carried(mission);
    let Some(decision) = decision else {
        let started = resume_from_checkpoint(&store, mission, &prior, teammate, folder.clone(), &mode, model);
        if started.is_err() {
            crate::invariants::lock(&CARRIED).retain(|m| m != mission);
        }
        return started.map(|id| (id, folder.map(|f| f.to_string_lossy().into_owned()), mode));
    };
    teammate.model = model.map(str::to_owned);
    teammate.account = also.account.clone();
    let mut started_by = json!({"kind": "carry-on", "from": from});
    if let Some(reason) = decision.reason {
        started_by["for"] = json!(reason.word());
    }
    if let Some(f) = &folder {
        started_by["folder"] = json!(f.to_string_lossy());
    }
    let job = Send {
        teammate,
        conversation: Some(mission.to_owned()),
        prompt: decision.prompt,
        model: model.map(str::to_owned),
        effort: None,
    };
    let origin = Origin {
        mode: Some(requested_mode(Some(&mode))),
        folder: folder.clone(),
        started_by: Some(started_by),
        runtime: Some(runtime.to_owned()),
        account: Some(also.account.clone()),
        allow_cut_off: decision.cut_off,
        ..Default::default()
    };
    let started = send_from(job, origin).and_then(|s| real_tip(&s.conversation_id));
    match started {
        Ok(id) => Ok((id, folder.map(|f| f.to_string_lossy().into_owned()), mode)),
        Err(why) => {
            crate::invariants::lock(&CARRIED).retain(|m| m != mission);
            Err(why)
        }
    }
}

/// recovery.ts `resumeOffer`, read from the turn's own record as the card reads it: a turn Locust's quit cut short (or
/// that stopped with no ending) whose newest checkpoint the record can vouch for.
fn resume_offered(prior: &TurnRecords) -> bool {
    matches!(ledger::read_transcript(&prior.path).recovery, Some(crate::recovery::Offer::Resume { .. }))
}

/// codex-mission.ts `resume`, on the agent the turn ran on: the turn is reconciled again ("manual"), and its next turn
/// continues the conversation as a follow-up, handed the brief composed from that checkpoint (what was done, what never
/// reported back and must be verified, how it ended), never the cut-short prompt again as if nothing had happened.
/// Returns the new turn's id.
fn resume_from_checkpoint(
    store: &Store,
    mission: &str,
    prior: &TurnRecords,
    mut teammate: Teammate,
    folder: Option<PathBuf>,
    mode: &str,
    model: Option<&str>,
) -> Result<String, String> {
    if owns(mission) {
        return Err("That mission is still running, so there is nothing to resume.".into());
    }
    // A later turn already continues it: a resume would answer the wrong turn.
    if real_tip(mission).ok().as_deref() != Some(mission) {
        return Err("A later turn continues this conversation, so this one is not resumed.".into());
    }
    let from = prior.metadata["runtime"].as_str().unwrap_or_default();
    let epoch = prior.checkpoints as u64 + 1;
    let checkpoint = crate::carry_on::reconcile(&prior.metadata, &prior.events, prior.incomplete, "manual", epoch, &crate::ledger_write::now());
    if checkpoint["resumeSafety"] == "unsafe" {
        return Err(format!("This mission cannot be resumed: {}", checkpoint["safetyReason"].as_str().unwrap_or_default()));
    }
    let original = prior.metadata["prompt"].as_str().unwrap_or_default();
    // A long task goes by file (long-task-file.ts, 0.513), into the project the conversation worked in.
    let task_file = project_it_worked_in(store, &prior.metadata)
        .and_then(|project| crate::carry_on::long_task_file(original, &project, mission));
    let briefing = crate::carry_on::compose_handoff_brief(
        original,
        &checkpoint,
        crate::carry_on::display_name(from),
        None,
        &[],
        crate::carry_on::how_turn_ended(&prior.events),
        &[],
        task_file.as_deref(),
    )
    .ok_or("The original request is too long to carry into a resumed run.")?;
    let prompt = match &task_file {
        Some(file) => crate::attachments::with_attachments(&briefing.prompt, std::slice::from_ref(file)),
        None => briefing.prompt,
    };
    // Native writes only its own ledgers; Electron's are read.
    if store.ledger_dir().is_ok_and(|dir| prior.path.starts_with(dir)) {
        crate::ledger_write::append_checkpoint(&prior.path, &checkpoint)
            .map_err(|_| "The mission could not be reconciled, so nothing was resumed.".to_string())?;
    }
    // The route it ran on: its model and its account, so the follow-up resumes that session.
    let account = prior.metadata["resolvedRouteId"].as_str().and_then(crate::agent_accounts::account_from_route).map(str::to_owned);
    let model = model
        .map(str::to_owned)
        .or_else(|| prior.metadata["model"].as_str().filter(|m| !m.is_empty() && *m != "account-default").map(str::to_owned));
    teammate.model = model.clone();
    teammate.account = account.clone();
    let job = Send { teammate, conversation: Some(mission.to_owned()), prompt, model, effort: None };
    let origin = Origin {
        mode: Some(requested_mode(Some(mode))),
        folder,
        started_by: Some(json!({"kind": "resume", "epoch": epoch})),
        runtime: Some(from.to_owned()),
        account: Some(account),
        ..Default::default()
    };
    send_from(job, origin)
        .and_then(|s| real_tip(&s.conversation_id))
        .map_err(|why| format!("The mission could not be resumed. {why}"))
}

/// A browser Resume has an explicit route, source and the host's chosen
/// project. The owner rechecks the source; a wire client cannot make the
/// ordinary carry API stand in for this operation.
#[derive(Clone,Debug,serde::Serialize,serde::Deserialize)]
pub struct ResumeRequest{
    pub mission:String,pub runtime:String,pub mode:String,
    pub model:Option<String>,pub effort:Option<String>,pub account:Option<String>,
    pub folder:PathBuf,
}
struct ResumePrepared{anchor:String,mission:String,link:Value,omitted:Vec<String>}
static RESUMING:Mutex<Vec<(PathBuf,String)>>=Mutex::new(Vec::new());
struct ResumeClaim((PathBuf,String));
impl Drop for ResumeClaim{
    fn drop(&mut self){crate::invariants::lock(&RESUMING).retain(|m|m!=&self.0);}
}
pub const RESUME_UNKNOWN: &str = "Resume not confirmed. Check the conversation before trying again.";
const RESUME_ADMISSION: &str = "host.resume_admission";
/// What the claim says in the record. An exported conversation prints it, so it is a sentence.
const RESUME_ASKED: &str = "A resume of this run was asked for.";
const RESUME_REFUSED: &str = "That resume was refused, so nothing was started.";

pub fn resume_answer_unknown(why: &str) -> bool {
    why == RESUME_UNKNOWN || crate::desk_actions::unknown(why)
}

pub fn resume_recorded(request:ResumeRequest)->Result<Value,String>{
    resume_request(request, false)
}
/// The desktop card can request its composer's mode, including Auto, via the
/// ordinary Send policy. Browser Resume remains unable to request Auto.
pub fn resume_window(request:ResumeRequest)->Result<Value,String>{
    resume_request(request, true)
}
fn resume_request(request:ResumeRequest, desktop:bool)->Result<Value,String>{
    let store=store().ok_or("Native data folder could not be determined.")?;
    resume_recorded_from(&store,request,desktop,&|m|owns(m),|job,origin,prepared|send_inner_with_place(job,origin,None,None,Some(prepared),false))
}
#[cfg(test)]
fn resume_recorded_with(store:&Store,request:ResumeRequest,active:&dyn Fn(&str)->bool,
    start:impl FnOnce(Send,Origin,&ResumePrepared)->Result<Started,String>)->Result<Value,String>{
    resume_recorded_from(store,request,false,active,start)
}
fn resume_recorded_from(store:&Store,request:ResumeRequest,desktop:bool,active:&dyn Fn(&str)->bool,
    start:impl FnOnce(Send,Origin,&ResumePrepared)->Result<Started,String>)->Result<Value,String>{
    let error=|code:&str,message:&str|json!({"ok":false,"error":{"code":code,"message":message}});
    let refused=|message:&str|error("HANDOFF_REFUSED",message);
    if !ledger::safe_id(&request.mission){return Ok(error("RUN_NOT_ACTIVE","That mission id is not one this app wrote."));}
    let mission=&request.mission;
    let mode=requested_mode(Some(&request.mode));
    if mode==Mode::Auto && !desktop{return Err(crate::desk::WINDOW_ONLY_SAYS.into());}
    // A source may have been removed or carried elsewhere since the
    // browser showed it. Reuse the existing local conversation authority.
    if !desktop {
        if let Err(why)=crate::desk_actions::desk_queue_destination(store,&request.folder,mission){return Ok(refused(&why));}
    }
    let anchor=crate::desk_actions::conversation_root(store,mission)?;
    if active(mission)||active(&anchor){return Ok(refused("That mission is still running, so there is nothing to resume."));}
    if crate::auto_compact::tip(store,&anchor).as_deref()!=Some(mission.as_str()){
        return Ok(refused("A later turn continues this conversation, so this one is not resumed."));
    }
    let _claim={
        let key=(store.root().to_owned(),mission.clone());
        let mut claims=crate::invariants::lock(&RESUMING);
        if claims.contains(&key){return Ok(refused("That mission is already being resumed."));}
        claims.push(key.clone());ResumeClaim(key)
    };
    if crate::auto_compact::tip(store,&anchor).as_deref()!=Some(mission.as_str())||active(&anchor)||active(mission){
        return Ok(refused("A later turn continues this conversation, so this one is not resumed."));
    }
    // Even an in-process owner in a second Locust must see the same
    // admission note. Native's normal shared engine holds engine.lock, but
    // tooling can open the profile without it. Serialize just check/write.
    let ledger_dir=store.ledger_dir().map_err(|_|"The mission could not be reconciled, so nothing was resumed.")?;
    let disk_claim=match crate::shared_write::try_lock_at(store,&ledger_dir,&format!("resume-{mission}")){
        Ok(lock)=>lock,Err(why)=>return Ok(refused(&why)),
    };
    let (path,record)=match crate::desk_actions::recorded_ledger(store,mission){
        Ok(r)=>r,Err(_)=>return Ok(refused("That mission could not be read back from the local ledger, so there is nothing to continue from.")),
    };
    // Electron's data folder is read-only. A typed service must be able
    // to vouch for the checkpoint it names in its response.
    if !store.ledger_dir().is_ok_and(|d|path.starts_with(d)){
        return Ok(refused("The mission could not be reconciled, so nothing was resumed."));
    }
    // A prior launch that did not have a definite answer is never repeated,
    // even on reconnect or from another window. A known refusal can be retried.
    let previous=record.records.iter().rev().filter_map(|r|r.get("event")).find(|event|event["payload"]["code"]==RESUME_ADMISSION);
    if previous.is_some_and(|event|event["payload"]["message"]!=RESUME_REFUSED) {return Err(RESUME_UNKNOWN.into());}
    if desktop && !matches!(ledger::read_transcript(&path).recovery, Some(crate::recovery::Offer::Resume{..})) {
        return Ok(refused("This mission cannot be resumed from here."));
    }
    let metadata=record.records.first().and_then(|r|r.get("metadata")).ok_or("The mission could not be reconciled, so nothing was resumed.")?;
    let route=recorded_turn_route(metadata).ok_or("The conversation's route could not be read.")?;
    let switching=route.runtime!=request.runtime||route.account!=request.account;
    let epoch=record.records.iter().filter_map(|r|r["checkpoint"]["epoch"].as_u64()).max().unwrap_or(0)+1;
    let events=record.records.iter().filter_map(|r|r.get("event").cloned()).collect::<Vec<_>>();
    let reason=if switching{"route-switch"}else{"manual"};
    let checkpoint=crate::carry_on::reconcile(metadata,&events,false,reason,epoch,&crate::ledger_write::now());
    if checkpoint["resumeSafety"]=="unsafe"{
        return Ok(refused(&format!("This mission cannot be resumed: {}",checkpoint["safetyReason"].as_str().unwrap_or_default())));
    }
    let owners=crate::people::presentation_owners(store)?.0;
    let mut teammate=match owners.get(mission){
        Some(id)=>roster_in(store)?.into_iter().find(|t|t.id==*id).ok_or("That teammate is no longer in the team.")?,
        None=>nobody(None,None),
    };
    let workspace=metadata["workspaceId"].as_str().filter(|s|!s.is_empty()&&*s!="native");
    if !desktop && workspace.is_none(){return Ok(refused("The conversation's folder could not be read."));}
    // Desktop uses the ordinary recorded-folder resolver; no new folder is
    // invented when a conversation belongs to a different workspace.
    let named=(!request.folder.as_os_str().is_empty()).then_some(request.folder.clone());
    let folder=match run_folder_choice(store,store.electron(),&teammate,named,workspace)?{
        RunFolder::Here(path)=>path.canonicalize().map_err(|_|"The conversation's folder could not be read.")?,
        why=>return Ok(refused(&why.refusal().unwrap_or_default())),
    };
    // The exact requested route (missing model/effort/account is the
    // requested default, not the old account). Ordinary Send then applies
    // its own policy, spend, mode and account admission checks.
    teammate.runtime=Some(request.runtime.clone());teammate.model=request.model.clone();teammate.account=request.account.clone();
    let original=metadata["prompt"].as_str().unwrap_or_default();
    let file=crate::carry_on::long_task_file(original,&folder,mission);
    let Some(brief)=crate::carry_on::compose_handoff_brief(original,&checkpoint,crate::carry_on::display_name(&route.runtime),
        None,&[],crate::carry_on::how_turn_ended(&events),&[],file.as_deref())else{return Ok(refused("The original request is too long to carry into a resumed run."));};
    let prompt=match &file{Some(file)=>crate::attachments::with_attachments(&brief.prompt,std::slice::from_ref(file)),None=>brief.prompt};
    if crate::ledger_write::append_checkpoint(&path,&checkpoint).is_err(){
        return Ok(refused("The mission could not be reconciled, so nothing was resumed."));
    }
    let prepared=ResumePrepared{anchor:anchor.clone(),mission:mission.clone(),link:json!({"missionId":mission,"checkpointEpoch":epoch,"reason":if switching{"route-switch"}else{"follow-up"}}),omitted:brief.omitted};
    let job=Send{teammate,conversation:Some(anchor.clone()),prompt,model:request.model,effort:request.effort};
    let expected_runtime=request.runtime.clone();
    let origin=Origin{mode:Some(mode),folder:Some(folder),started_by:Some(json!({"kind":"resume","epoch":epoch})),
        runtime:Some(request.runtime),account:Some(request.account),..Default::default()};
    // Claim the launch durably before entering the ordinary admission. A
    // crash or ambiguous receipt cannot release this claim by elapsed time.
    if crate::ledger_write::append_note_with_level(&path,"info",RESUME_ADMISSION,RESUME_ASKED).is_err(){
        return Ok(refused("The mission could not be reconciled, so nothing was resumed."));
    }
    drop(disk_claim);
    let started=match start(job,origin,&prepared){
        Ok(started)=>started,
        Err(why) if resume_answer_unknown(&why)=>return Err(RESUME_UNKNOWN.into()),
        Err(why)=>{
            if crate::ledger_write::append_note_with_level(&path,"info",RESUME_ADMISSION,RESUME_REFUSED).is_err(){return Err(RESUME_UNKNOWN.into());}
            return Ok(error(crate::desk_actions::start_error_code(&why),&format!("The mission could not be resumed. {why}")));
        }
    };
    crate::desk_actions::resume_receipt(store,started,&anchor,mission,epoch,switching)
        .filter(|receipt|receipt["data"]["runtime"]==expected_runtime)
        .ok_or(RESUME_UNKNOWN.into())
}

/// main/carry-on.ts onRunEnded: when the person picked an agent in Settings and turned on Without asking, a turn
/// that stopped on its plan, provider or process is carried on to it at once; when that cannot be, the stopped turn
/// says why in its own thread.
pub fn carry_on_without_asking(store: &Store, mission: &str) {
    let Some(chosen) = crate::people::team(store)
        .ok()
        .and_then(|team| crate::carry_on::parse_plan_runs_out(&team["settings"]["planRunsOut"]))
        .filter(|c| c.automatic)
    else {
        return;
    };
    let Some(prior) = turn_records(mission) else { return };
    let reason = crate::carry_on::stopped_for(crate::carry_on::phase_of(&prior.events), &prior.events);
    let Some(reason) = reason else { return };
    let name = crate::carry_on::display_name(&chosen.runtime).to_owned();
    let native_ledger = store.ledger_dir().ok().is_some_and(|dir| prior.path.starts_with(dir));
    let note = |message: String| {
        if native_ledger && let Err(error) = crate::ledger_write::append_note(&prior.path, "host.carry_on", &message) {
            eprintln!("The carry-on note was not kept: {error}");
        }
    };
    if prior.metadata["runtime"].as_str() == Some(chosen.runtime.as_str()) {
        note(match reason {
            crate::carry_on::Reason::Plan => format!("{name} is the agent picked to carry on when a plan runs out, and its own plan ran out, so nothing was carried on."),
            crate::carry_on::Reason::Process => format!("{name} is the agent picked to carry on, and its own process failed, so nothing was carried on."),
            crate::carry_on::Reason::Provider => format!("{name} is the agent picked to carry on, and it is the one whose provider failed, so nothing was carried on."),
        });
        return;
    }
    if let Err(why) = carry(mission, &chosen.runtime, chosen.model.as_deref()) {
        note(format!("Locust could not carry this on with {name}: {why}"));
    }
}

/// createSpendRefusal for a teammate's own limit, with no organization cap. Reads both ledgers, so it runs only for a
/// teammate that has a limit. A limit that cannot be checked lets the turn start and says so in the log, as Electron's
/// `spendRefusalFor` does: only an organization's cap closes the gate on an unreadable record (`org_spend_gate`).
fn spend_gate(store: &Store, owners: &Value, teammate: &Teammate, limit: f64) -> Result<(), String> {
    let now = chrono::Local::now();
    // Electron's `note('spend-limit', ...)`: the line goes to locust-errors.log, the log a tester sends back.
    let unchecked = |why: &str| crate::diagnostic_log::note(store.root(), "spend-limit", &format!("could not check {}'s monthly limit: {why}", teammate.id));
    let Some(month) = crate::spend::month_of(&now.to_rfc3339()) else {
        unchecked("The current month could not be read.");
        return Ok(());
    };
    let turns = match crate::usage_ledger::usage_turns_owned(store, owners, false) {
        Ok(turns) => turns,
        Err(_) => {
            unchecked("The spending record could not be read.");
            return Ok(());
        }
    };
    let spent = crate::spend::spent_by(&turns, &month, |conversation| owners[conversation] == teammate.id.as_str());
    if crate::spend::limit_reached(Some(&spent), limit) {
        return Err(crate::spend::limit_refusal(&teammate.name, Some(&spent), limit, now));
    }
    Ok(())
}

/// createSpendRefusal under an organization's cap: the effective limit is the cap or a lower personal amount; an
/// owned turn counts its teammate's receipts, an unowned one the whole month's; and a record that cannot be read
/// closes the gate.
fn org_spend_gate(store: &Store, policy: &crate::org_policy::PolicyState, owners: &Value, teammate: &Teammate, owned: bool, personal: Option<f64>) -> Result<(), String> {
    let Some(limit) = crate::org_policy::monthly_limit(Some(policy), personal) else { return Ok(()) };
    let unreadable = || crate::org_policy::policy_refusal(policy, "monthlyLimitUsd", "The monthly spending limit could not be checked. Ask your administrator to restore access to the spending record.");
    let now = chrono::Local::now();
    let month = crate::spend::month_of(&now.to_rfc3339()).ok_or_else(unreadable)?;
    let turns = crate::usage_ledger::usage_turns_owned(store, owners, true).map_err(|_| unreadable())?;
    let spent = if owned {
        crate::spend::spent_by(&turns, &month, |conversation| owners[conversation] == teammate.id.as_str())
    } else {
        // Unowned work uses the whole month's receipts: dropping an owner cannot escape the cap.
        crate::spend::spent_by(&turns, &month, |_| true)
    };
    if crate::spend::limit_reached(Some(&spent), limit) {
        let who = if owned { teammate.name.as_str() } else { "Locust" };
        return Err(crate::org_policy::policy_refusal(policy, "monthlyLimitUsd", &format!("{who} has reached this month's effective limit of {limit:.2} USD. It starts again next month.")));
    }
    Ok(())
}

/// codex-mission.ts AUTO_OFF_REFUSAL.
pub const AUTO_OFF_REFUSAL: &str = "Auto mode is switched off for this workspace. Turn it on in Settings to let a run work outside the workspace folder. Nothing was recorded.";

/// A comparison column or judge slot (`codex-mission.ts`: `slot`), holding its own run slot, folder, and sealing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SlotOrigin {
    pub key: String,
    pub cwd: Option<PathBuf>,
    pub instructions: Option<String>,
    /// Candidate skill for a tune column, handed only to that column's run.
    pub skill: Option<crate::tune::TuneSkill>,
    /// Electron seals only Scout's runs (index.ts 8681, 10103): no brief, no skills, no browser, OpenCode refuses every
    /// tool (`OPENCODE_SEALED_CONFIG`), and Codex starts with no shell/apps/web_search/MCP/connectors (`sealed_config`).
    pub sealed: bool,
}

/// Started again from an edited earlier message (0.498): the new turn continues the turn BEFORE the edited one, cold (its
/// session also holds every turn after it, which are being set aside), and says it is an edit in its `continuesFrom`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rewind {
    /// The conversation's newest turn, which the new branch replaces as the current one. It must not be running.
    pub tip: String,
    /// The turn before the edited one; None when the first message was edited, which starts a new conversation.
    pub before: Option<String>,
    /// The turns the edit sets aside (0.512): what they sent and nobody read is never delivered.
    pub set_aside: Vec<String>,
}

/// What started a turn, when it was not the person in the window: another app through the door. A mode and folder it
/// named (already checked), and the `startedBy` the ledger records.
#[derive(Default, Clone)]
pub struct Origin {
    /// The direct-person send may use a command the chosen runtime actually listed (Electron's asCommand).
    pub as_runtime_command: bool,
    pub mode: Option<Mode>,
    pub folder: Option<PathBuf>,
    /// A fresh local message selected this named checkout from the shown project.
    pub named_project_from: Option<PathBuf>,
    pub started_by: Option<Value>,
    /// The window's unique send marker, for its live start phase. The first
    /// send also writes it in its ledger so an early list refresh can match it.
    pub window_send_id: Option<String>,
    pub issue: Option<crate::github_issues::StartedIssue>,
    /// A follow-up's runtime and model, kept from the conversation rather than the teammate's saved route.
    pub runtime: Option<String>,
    /// An explicit account pick (`Some(None)` = machine sign-in, `Some(Some(id))` = named account, `None` = follow teammate/default).
    pub account: Option<Option<String>>,
    /// The references the composer names for this turn (ids in `references.rs`); None keeps the conversation's.
    pub reference_ids: Option<Vec<String>>,
    /// A comparison column or judge slot.
    pub slot: Option<SlotOrigin>,
    /// Workroom message ids a relayed turn was started to answer, quoted even if marked delivered.
    pub include_messages: Vec<String>,
    /// Serialized `RelayOrigin` recorded in `mission.created["metadata"]["relay"]`.
    pub relay: Option<Value>,
    /// Handoff sections the person opted to omit when switching runtimes.
    pub left_out_by_you: Vec<String>,
    /// Earlier posts and finished answers in a room, for a turn posted to a room.
    pub room_history: Option<crate::room_history::RoomHistory>,
    /// Picking up a turn Locust closed under (0.882): not live in this process, so its fresh ledger mtime does not block.
    pub allow_cut_off: bool,
    pub cloud_queue: bool,
    pub cloud_after: Option<String>,
    /// The person chose Cloud for a new conversation with a Codex model: it works in Codex Cloud, never here.
    pub codex_cloud: bool,
    /// The files the person picked for this message, by the names the composer holds. Only these may be copied from
    /// outside the project for a turn on another computer.
    pub picked_files: Vec<String>,
    /// The turn is an edited earlier message, started again from the turn before it.
    pub rewind: Option<Rewind>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct RelayNotice {
    pub mission_id: String,
    pub message: String,
    pub level: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct RelayStarting {
    pub teammate_id: String,
    pub name: String,
    pub answering: String,
    pub hop: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RelayLiveState {
    pub notices: Vec<RelayNotice>,
    pub starting: Option<RelayStarting>,
}

/// Everything `RelayLiveState` is picked from, for a window whose engine is another process: it carries the lot with its
/// other reads, and picks what is on screen itself.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct RelayLiveAll {
    pub notices: Vec<RelayNotice>,
    pub starting: Vec<RelayStarting>,
}

impl RelayLiveAll {
    /// What of it belongs to these conversations' turns.
    pub fn of(&self, mission_ids: &[String]) -> RelayLiveState {
        RelayLiveState {
            notices: self.notices.iter().filter(|n| mission_ids.contains(&n.mission_id)).cloned().collect(),
            starting: self.starting.iter().rev().find(|s| mission_ids.contains(&s.answering)).cloned(),
        }
    }
}

pub fn relay_live_all() -> RelayLiveAll {
    let notices = crate::invariants::lock(&RELAY_NOTICES).clone();
    let starting = crate::invariants::lock(&RELAY_STARTING).clone();
    RelayLiveAll { notices, starting }
}

static ACTIVE_TEAMMATES: Mutex<Vec<(String, String, PathBuf)>> = Mutex::new(Vec::new());
static STEER_CAPABLE: Mutex<Option<std::collections::HashSet<String>>> = Mutex::new(None);
static STEER_QUEUES: Mutex<Option<HashMap<String, Vec<String>>>> = Mutex::new(None);
static RELAY_NOTICES: Mutex<Vec<RelayNotice>> = Mutex::new(Vec::new());
// A failed write cannot reliably add its own ledger item. The engine owns
// these short-lived receipts and includes them in the existing reads answer.
static LEDGER_FAILURES: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

pub(crate) fn ledger_failures() -> std::collections::BTreeMap<String, String> {
    crate::invariants::lock(&LEDGER_FAILURES).iter().cloned().collect()
}

fn push_ledger_failure(mission: &str, reason: &str) {
    let sentence = crate::ledger_failure::sentence(Some(reason));
    {
        let mut saved = crate::invariants::lock(&LEDGER_FAILURES);
        saved.retain(|(id, _)| id != mission);
        if saved.len() >= 32 { saved.remove(0); }
        saved.push((mission.to_owned(), sentence));
    }
    for line in crate::ledger_failure::lines(Some(reason), None, false) {
        push_relay_notice(mission, &line, "warning");
    }
}
static RELAY_STARTING: Mutex<Vec<RelayStarting>> = Mutex::new(Vec::new());
static ROOM_NOTICES: Mutex<Vec<crate::room_tasks::RoomNotice>> = Mutex::new(Vec::new());
static RELAY: Mutex<Option<Arc<crate::relay::Relay<NativeRelayHost>>>> = Mutex::new(None);
static EDIT_CHECK: std::sync::OnceLock<crate::edit_check::EditCheck> = std::sync::OnceLock::new();
static CHECK_FIX: std::sync::OnceLock<crate::edit_check::CheckFix> = std::sync::OnceLock::new();

pub(crate) fn push_room_notice(notice: crate::room_tasks::RoomNotice) {
    let mut list = crate::invariants::lock(&ROOM_NOTICES);
    if list.len() >= 128 {
        list.remove(0);
    }
    list.push(notice);
}

/// What finished replies did to memory, for the Memory screen's notice (memory-reader.ts `memory-changed`), oldest
/// first, until the window takes them.
static MEMORY_CHANGES: Mutex<Vec<crate::people::MemoryChanged>> = Mutex::new(Vec::new());

pub fn push_memory_changed(update: crate::people::MemoryChanged) {
    if update.is_empty() {
        return;
    }
    let mut list = crate::invariants::lock(&MEMORY_CHANGES);
    if list.len() >= 32 {
        list.remove(0);
    }
    list.push(update);
}

pub fn take_memory_changes() -> Vec<crate::people::MemoryChanged> {
    std::mem::take(&mut *crate::invariants::lock(&MEMORY_CHANGES))
}

pub fn take_room_notices() -> Vec<crate::room_tasks::RoomNotice> {
    std::mem::take(&mut *crate::invariants::lock(&ROOM_NOTICES))
}

pub(crate) fn is_room_teammate_busy_error(msg: &str) -> bool {
    msg.ends_with(" is already active in another run.")
}

#[cfg(any(test, feature = "test-hooks"))]
pub(crate) fn reset_relay_state() {
    *crate::invariants::lock(&RELAY) = None;
    crate::invariants::lock(&ACTIVE_TEAMMATES).clear();
    *crate::invariants::lock(&STEER_CAPABLE) = None;
    *crate::invariants::lock(&STEER_QUEUES) = None;
    crate::mid_turn::reset();
    crate::invariants::lock(&RELAY_NOTICES).clear();
    crate::invariants::lock(&RELAY_STARTING).clear();
    crate::invariants::lock(&ROOM_NOTICES).clear();
}

/// App.tsx's notice for a run whose teammate messages could not be read, word for word.
pub(crate) const WORKROOM_UNREADABLE: &str = "Messages from teammates could not be read for this mission. Whatever was waiting is still waiting.";

fn keep_started_owner(store: &Store, mission: &str, who: &str, was_rostered: bool, epoch: Option<u64>, route: Option<&Value>) {
    let id = mission.to_owned();
    crate::people::record_started_owner(store, mission, who, was_rostered, epoch, route, move || {
        push_relay_notice(&id, "The conversation's teammate could not be recorded. Choose a teammate for this conversation to keep it with them.", "warning");
    });
}

fn push_relay_notice(mission_id: &str, message: &str, level: &str) {
    let mut notices = crate::invariants::lock(&RELAY_NOTICES);
    notices.push(RelayNotice {
        mission_id: mission_id.to_owned(),
        message: message.to_owned(),
        level: level.to_owned(),
    });
    if notices.len() > 200 {
        let extra = notices.len() - 200;
        notices.drain(..extra);
    }
}

/// What the engine holds for a relay, said in one line, for a test whose wait on a relay gave up: the turns running,
/// the teammates active in a relayed run, the relay's notices and the runs it is starting, and the hooked store's team.
#[cfg(any(test, feature = "test-hooks"))]
pub fn relay_debug() -> String {
    let running = crate::engine_api::api().running();
    let active = crate::invariants::lock(&ACTIVE_TEAMMATES).clone();
    let notices = crate::invariants::lock(&RELAY_NOTICES).clone();
    let starting = crate::invariants::lock(&RELAY_STARTING).clone();
    let relay_made = crate::invariants::lock(&RELAY).is_some();
    let team = store().and_then(|s| std::fs::read_to_string(s.root().join("teammates.json")).ok());
    format!(
        "running={running:?} active={active:?} notices={notices:?} starting={starting:?} relay_made={relay_made} store={:?} team={team:?}",
        store().map(|s| s.root().to_path_buf())
    )
}

pub fn relay_live_state(mission_ids: &[String]) -> RelayLiveState {
    relay_live_all().of(mission_ids)
}

fn relay() -> Arc<crate::relay::Relay<NativeRelayHost>> {
    let mut slot = crate::invariants::lock(&RELAY);
    if let Some(existing) = slot.as_ref() {
        return existing.clone();
    }
    let created = Arc::new(crate::relay::Relay::new(NativeRelayHost));
    *slot = Some(created.clone());
    created
}

struct NativeRelayHost;

impl NativeRelayHost {
    fn project_of_exchange(&self, store: &Store, relay: &crate::relay::RelayOrigin) -> Option<PathBuf> {
        let (_, first) = relay.last_mission_of.first()?;
        let recorded = turn_records(first)?.metadata["workspaceId"].as_str().filter(|id| *id != "native")?.to_owned();
        known_folder_of(store, store.electron(), &recorded).ok()?.map(PathBuf::from).filter(|p| p.is_dir())
    }
}

/// The turn's actual route, not today's profile. Imported Electron headers may keep the account only in the route id.
pub(crate) fn recorded_turn_route(metadata: &Value) -> Option<crate::relay::TurnRoute> {
    let text = |key: &str| metadata[key].as_str().filter(|s| !s.is_empty());
    Some(crate::relay::TurnRoute {
        runtime: text("runtime")?.to_owned(),
        model: text("model").filter(|m| *m != "account-default").map(str::to_owned),
        effort: text("effort").map(str::to_owned),
        account: text("account")
            .or_else(|| text("resolvedRouteId").and_then(crate::agent_accounts::account_from_route))
            .map(str::to_owned),
        mode: text("mode").map(str::to_owned).unwrap_or_else(|| {
            if metadata["sandbox"] == "workspace-write" { "accept-edits".into() } else { "ask".into() }
        }),
    })
}

impl crate::relay::RelayHost for NativeRelayHost {
    fn enabled(&self) -> bool {
        let Some(store) = store() else { return true };
        // A settings file that cannot be read is off (relay.ts onShared: `enabled()` throwing reads as false).
        crate::workspace_settings::load(&store).map(|s| s.relay).unwrap_or(false)
    }

    fn exchange_of(&self, mission_id: &str) -> Option<String> {
        let store = store()?;
        let rooms = crate::room_store::list(&store).ok()?;
        crate::room_store::exchange_of_room_post(&rooms, mission_id)
    }

    fn hop_cap(&self) -> usize {
        let Some(store) = store() else {
            return crate::relay::MAX_RELAY_HOPS;
        };
        crate::workspace_settings::load(&store)
            .map(|s| s.relay_hop_cap as usize)
            .unwrap_or(crate::relay::MAX_RELAY_HOPS)
    }

    fn peer_context_for(&self, teammate_id: &str) -> Option<crate::relay::PeerRosterEntry> {
        let store = store()?;
        crate::people::peer_roster_entry(&store, teammate_id)
    }

    /// A roster that cannot be read says why, rather than reading as "no longer on the roster" (relay.ts onShared).
    fn peer_context_read(&self, teammate_id: &str) -> Result<Option<crate::relay::PeerRosterEntry>, String> {
        let Some(store) = store() else { return Ok(None) };
        crate::people::team(&store)?;
        Ok(crate::people::peer_roster_entry(&store, teammate_id))
    }

    fn final_reply_of(&self, mission_id: &str) -> Option<String> {
        let rec = turn_records(mission_id)?;
        crate::carry_on::latest_final(&rec.events)
    }

    fn how_ended(&self, mission_id: &str) -> Option<String> {
        let rec = turn_records(mission_id)?;
        crate::carry_on::how_turn_ended(&rec.events).map(str::to_owned)
    }

    fn post_returned_answer(
        &self,
        from_teammate_id: &str,
        from_name: &str,
        from_mission_id: &str,
        to_teammate_id: &str,
        to_name: &str,
        text: &str,
    ) -> Option<String> {
        let store = store()?;
        let from = crate::workroom::Party {
            teammate_id: from_teammate_id.to_owned(),
            name: from_name.to_owned(),
        };
        let to = crate::workroom::Party {
            teammate_id: to_teammate_id.to_owned(),
            name: to_name.to_owned(),
        };
        let msg = crate::workroom::Workroom::for_store(&store)
            .post(&from, from_mission_id, &to, text, None)
            .ok()?;
        if let Ok(path) = store.write_path(from_mission_id)
            && path.is_file()
        {
            let _ = crate::ledger_write::append_peer_links(
                &path,
                &[("posted", &msg.message_id, &msg.to.teammate_id, &msg.posted_at)],
            );
        }
        Some(msg.message_id)
    }

    fn cursor_holds_read_only(&self) -> bool {
        #[cfg(target_os = "windows")]
        {
            false
        }
        #[cfg(not(target_os = "windows"))]
        {
            true
        }
    }

    fn route_of(&self, mission_id: &str) -> Option<crate::relay::TurnRoute> {
        recorded_turn_route(&turn_records(mission_id)?.metadata)
    }

    fn out_of_plan(&self, runtime: &str, account: Option<&str>) -> Option<String> {
        let store = store()?;
        let key = crate::agent_accounts::usage_key(runtime, account);
        crate::usage_ledger::limited_runtimes(&store).get(&key).cloned()
    }

    fn start(&self, req: crate::relay::StartRequest) -> Result<crate::relay::StartResult, String> {
        let store = store().ok_or_else(|| "Native data folder could not be determined.".to_owned())?;
        if with_running(|m| live_turns(m)) >= MAX_LIVE_TURNS {
            return Ok(crate::relay::StartResult::Busy { pool: true });
        }
        if crate::invariants::lock(&ACTIVE_TEAMMATES)
            .iter()
            .any(|(t, _, _)| t == &req.peer.teammate_id)
        {
            return Ok(crate::relay::StartResult::Busy { pool: false });
        }
        let roster = roster_in(&store)?;
        let mut tm = roster
            .into_iter()
            .find(|t| t.id == req.peer.teammate_id)
            .ok_or_else(|| format!("{} is no longer on the roster.", req.peer.name))?;
        tm.runtime = Some(req.runtime.clone());
        tm.model = req.model.clone();
        tm.account = req.account.clone();
        // Where the one who answers works, not where the message came from (index.ts:3975-4005): its own folder, which
        // folder_for reads and refuses when it is gone. Without one, the project the exchange began in, never a
        // sender's private copy of it.
        let folder = if tm.folder.is_some() { None } else { self.project_of_exchange(&store, &req.relay).or_else(open_folder) };
        let job = Send {
            teammate: tm,
            conversation: req.follow_up_of,
            prompt: req.prompt,
            model: req.model,
            effort: req.effort,
        };
        let origin = Origin {
            mode: Mode::parse(&req.mode),
            folder,
            started_by: Some(json!({"kind": "relay", "hop": req.relay.hop})),
            runtime: Some(req.runtime),
            account: Some(req.account),
            include_messages: req.relay.answering.clone(),
            relay: Some(req.relay.to_json()),
            ..Default::default()
        };
        match crate::engine_api::api().send(job, origin) {
            Ok(started) => {
                let mission_id = real_tip(&started.conversation_id).unwrap_or(started.conversation_id);
                Ok(crate::relay::StartResult::Started {
                    run_id: format!("run_{mission_id}"),
                    mission_id,
                })
            }
            Err(msg) => {
                if msg == too_many_live() {
                    Ok(crate::relay::StartResult::Busy { pool: true })
                } else if msg.contains("already running") {
                    Ok(crate::relay::StartResult::Busy { pool: false })
                } else {
                    Ok(crate::relay::StartResult::Refused { message: msg })
                }
            }
        }
    }

    fn assign_owner(&self, teammate_id: &str, mission_id: &str) {
        if let Some(store) = store() {
            // Reuse the epoch written at admission, never a newer snapshot
            // after someone has changed the owner.
            let epoch = turn_header(mission_id).and_then(|h| h["ownerRepairEpoch"].as_u64());
            keep_started_owner(&store, mission_id, teammate_id, true, epoch, None);
        }
    }

    fn hub_of(&self, teammate_id: &str) -> Option<String> {
        let store = store()?;
        crate::people::hub_of(&store, teammate_id)
    }

    fn remember_hub(&self, teammate_id: &str, mission_id: &str, began: bool) {
        let Some(store) = store() else { return };
        let _ = crate::people::remember_hub(&store, teammate_id, mission_id);
        if began && let Some(entry) = self.peer_context_for(teammate_id) {
            let _ = crate::people::set_mission_title(&store, mission_id, &format!("{}'s replies", entry.name));
        }
    }

    fn still_waiting(&self, teammate_id: &str) -> Option<bool> {
        let store = store()?;
        crate::workroom::Workroom::for_store(&store)
            .unread(teammate_id, 1, &[])
            .ok()
            .map(|u| !u.messages.is_empty())
    }

    fn may_interrupt(&self) -> bool {
        let Some(store) = store() else { return false };
        crate::workspace_settings::load(&store).map(|s| s.interrupt).unwrap_or(false)
    }

    fn stop_work_of(&self, teammate_id: &str) -> bool {
        let missions: Vec<String> = crate::invariants::lock(&ACTIVE_TEAMMATES)
            .iter()
            .filter(|(t, _, _)| t == teammate_id)
            .map(|(_, m, _)| m.clone())
            .collect();
        // A cloud task is given the person's words alone: stopping it would end it for a message it never reads.
        let missions = missions.into_iter().filter(|m| !turn_header(m).is_some_and(|meta| codex_cloud_turn::marked(&meta)));
        let mut any = false;
        for m in missions {
            if stop(&m).is_ok() {
                any = true;
            }
        }
        any
    }

    fn steer_work_of(&self, teammate_id: &str, text: &str) -> bool {
        let missions: Vec<String> = crate::invariants::lock(&ACTIVE_TEAMMATES)
            .iter()
            .filter(|(t, _, _)| t == teammate_id)
            .map(|(_, m, _)| m.clone())
            .collect();
        let capable = crate::invariants::lock(&STEER_CAPABLE);
        let target = missions.into_iter().find(|m| capable.as_ref().is_some_and(|s| s.contains(m)));
        drop(capable);
        let Some(mission_id) = target else {
            return false;
        };
        let mut queues = crate::invariants::lock(&STEER_QUEUES);
        queues
            .get_or_insert_with(HashMap::new)
            .entry(mission_id)
            .or_default()
            .push(text.to_owned());
        true
    }

    fn notify(&self, update: crate::relay::RelayUpdate) {
        match update {
            crate::relay::RelayUpdate::Notice {
                mission_id,
                message,
                level,
                ..
            } => {
                let lvl = match level {
                    crate::relay::RelayNoticeLevel::Info => "info",
                    crate::relay::RelayNoticeLevel::Warning => "warning",
                };
                push_relay_notice(&mission_id, &message, lvl);
            }
            crate::relay::RelayUpdate::Starting {
                teammate_id,
                name,
                answering,
                hop,
            } => {
                let mut list = crate::invariants::lock(&RELAY_STARTING);
                list.retain(|s| s.teammate_id != teammate_id);
                list.push(RelayStarting {
                    teammate_id,
                    name,
                    answering,
                    hop,
                });
            }
            crate::relay::RelayUpdate::StartSettled { teammate_id } => {
                crate::invariants::lock(&RELAY_STARTING).retain(|s| s.teammate_id != teammate_id);
            }
            crate::relay::RelayUpdate::MissionStarted { .. } => {
                // Relay has assigned the owner and saved the hub before sending MissionStarted (Electron relay.ts).
                if let Some(store) = store() {
                    crate::engine_api::conversation_started(store.root());
                }
            }
        }
    }

    fn note(&self, mission_id: &str, message: &str) {
        let Some(store) = store() else { return };
        if let Ok(path) = store.write_path(mission_id)
            && path.is_file()
        {
            let _ = crate::ledger_write::append_note_with_level(&path, "info", "host.relay_ended", message);
        }
    }
}

fn edit_check() -> &'static crate::edit_check::EditCheck {
    EDIT_CHECK.get_or_init(crate::edit_check::EditCheck::new)
}

fn check_fix() -> &'static crate::edit_check::CheckFix {
    CHECK_FIX.get_or_init(crate::edit_check::CheckFix::new)
}

pub fn running_checks() -> Vec<(String, String)> {
    edit_check().running_checks()
}

/// codex-mission.ts MAX_PROMPT_LENGTH, counted as Electron counts a string's length (UTF-16 units).
pub const MAX_PROMPT_LENGTH: usize = 8_000;

/// codex-mission.ts INVALID_PROMPT's words.
pub const INVALID_PROMPT: &str = "Enter a mission between 1 and 8,000 characters.";

/// codex-mission.ts:3182 and :3187: the turn's own record, then the person, when the messages a turn was shown cannot
/// be linked in its ledger.
const PEER_LINKS_NOT_RECORDED: &str = "The messages this mission was shown could not be recorded in the local ledger.";
const PEER_LINKS_REFUSED: &str = "The messages this mission was shown could not be recorded in the durable local ledger.";

/// codex-mission.ts validPrompt: some words, at most MAX_PROMPT_LENGTH, and no NUL.
fn valid_prompt(prompt: &str) -> bool {
    prompt_within(prompt, MAX_PROMPT_LENGTH)
}

/// The most a commit draft or a walkthrough is asked with: up to 40,000 characters of changes and the list of files.
/// Electron cuts the changes at 40,000 and then refuses its own request over 8,000 (codex-mission.ts:1805), so a
/// change of any size could not be drafted there.
pub(crate) const MAX_PANEL_PROMPT_LENGTH: usize = 200_000;
const PANEL_PROMPT_TOO_LONG: &str = "There are too many changed files to read at once.";

fn prompt_within(prompt: &str, longest: usize) -> bool {
    !prompt.trim().is_empty() && prompt.encode_utf16().count() <= longest && !prompt.contains('\0')
}

/// codex-mission.ts notReadyRefusal: which kind of not ready, as discovery found it.
pub fn not_ready_refusal(runtime: &str, found: Option<&crate::agents::Found>) -> String {
    let name = crate::failure_words::runtime_display_name(runtime);
    let Some(found) = found.filter(|f| f.installed) else {
        return format!("{name} is not installed on this machine. Install it, then retry discovery.");
    };
    match found.status {
        crate::agents::Probe::AuthRequired => format!("{name} is signed out. Sign in to it, then retry discovery."),
        crate::agents::Probe::Offline => format!("{name} could not be reached just now: it did not answer when Locust checked on it, which usually means its own service is down. Try again in a minute, or pick another model."),
        // codex-mission.ts readiness 'unknown' (Antigravity's silent `agy models`): not "install or sign in" (LIVE2 #19).
        status @ (crate::agents::Probe::Unknown | crate::agents::Probe::ProbeFailed)
            if status == crate::agents::Probe::Unknown || runtime == "antigravity" =>
        {
            format!("{name} did not answer in time when Locust checked whether it was ready, so nothing was sent. Try again in a moment.")
        }
        _ => format!("{name} is not ready. Install or sign in to it, then retry discovery."),
    }
}

/// What discovery says of the runtime a turn is about to start on (index.ts discoverForStart): the held answer while
/// it is fresh, that runtime asked alone once it is stale. None when nothing is asked: a test's fake runtime.
fn found_for_start(runtime: &str) -> Option<Vec<crate::agents::Found>> {
    #[cfg(any(test, feature = "test-hooks"))]
    {
        if let Some(readiness) = crate::invariants::lock(&hooks::READINESS).clone() {
            return Some(crate::agents::waits_for_its_own_check(Some(runtime), readiness.for_start(Some(runtime)), |_| None));
        }
        if crate::invariants::lock(&hooks::STATE).0.is_some() {
            return None;
        }
    }
    Some(crate::agents::discover_for_start(Some(runtime)))
}

/// codex-mission.ts start: a runtime that is not available, ready and with a program to run is refused in words before
/// anything is recorded. Your own agent is found by its command line, never by discovery; an added account's sign-in is
/// its own folder's, which this does not ask.
pub(crate) fn start_readiness_refusal(runtime: &str, account: Option<&str>) -> Option<String> {
    if runtime == "acp" || account.is_some() {
        return None;
    }
    let found = found_for_start(runtime)?;
    let chosen = found.iter().find(|entry| entry.id == runtime);
    if chosen.is_some_and(|c| c.installed && c.ready) {
        return None;
    }
    Some(not_ready_refusal(runtime, chosen))
}

/// Start (or continue) a turn the person asked for in the window.
pub fn send(job: Send) -> Result<Started, String> {
    send_from(job, Origin { as_runtime_command: true, ..Origin::default() })
}

thread_local! {
    #[cfg(test)]
    static CURSOR_CATALOG: std::cell::RefCell<Option<Vec<Value>>> = const { std::cell::RefCell::new(None) };
}

/// The models Cursor's effort variants are looked up in: this computer's catalog, or a test's own on its thread.
fn cursor_catalog() -> Vec<Value> {
    #[cfg(test)]
    if let Some(models) = CURSOR_CATALOG.with(|c| c.borrow().clone()) {
        return models;
    }
    crate::models::local()
}

#[cfg(test)]
pub(crate) fn use_cursor_catalog_on_this_thread(models: Option<Vec<Value>>) {
    CURSOR_CATALOG.with(|c| *c.borrow_mut() = models);
}

/// Use the account this turn names, or a ready default only for a new conversation (Electron 0.876).
/// Called before the plan and organization checks, so they see the account that would actually run.
fn account_at_start(
    job: &Send, origin: &Origin, own_agent: bool, for_new: impl FnOnce(&str) -> Option<String>,
) -> Option<String> {
    if let Some(explicit) = &origin.account {
        return explicit.clone();
    }
    if own_agent && job.teammate.account.is_some() {
        return job.teammate.account.clone();
    }
    if job.conversation.is_none()
        && origin.rewind.is_none()
        && crate::side_question::parse_started_by(origin.started_by.as_ref()).is_none()
    {
        let runtime = job.teammate.runtime.as_deref().unwrap_or("codex");
        if crate::agent_accounts::Agent::parse(runtime).is_some() {
            return for_new(runtime);
        }
    }
    None
}

fn route_id_at_start(runtime: &str, model: Option<&str>, account: Option<&str>) -> String {
    format!("{runtime}:{}-account:{}", model.unwrap_or("account-default"), account.unwrap_or("default"))
}

/// Start (or continue) a Codex/Claude turn natively. Returns once the ledger exists and the turn is running on its own thread;
/// the window follows the ledger file. Approvals raise cards answered through `decide_approval`.
/// Never retried: a failure after the ledger exists is recorded in it, not tried again.
pub fn send_from(job: Send, origin: Origin) -> Result<Started, String> {
    send_inner(job, origin, None)
}

fn send_inner(job: Send, origin: Origin, handoff: Option<&mut live_handoff::Reservation>) -> Result<Started, String> {
    send_inner_with_place(job, origin, handoff, None, None, false)
}

/// An explicitly addressed cloud send never falls through to the local
/// engine. This entry crosses exactly the normal route, policy, spend and
/// live-turn gates. Its remote branch shares the registered native run slot
/// and only creates a ledger after cloud preparation has succeeded.
/// The enabled switch is checked before anything is read.
pub fn send_cloud(job: Send, origin: Origin) -> Result<Started, crate::cloud_turn_dispatch::CloudDispatchError> {
    use crate::cloud_turn_dispatch::CloudDispatchError;
    if !cfg!(unix) || !std::env::var_os("LOCUST_NATIVE_CLOUD").is_some_and(|value| value == "1") {
        return Err(CloudDispatchError::RuntimeStartFailed { message: crate::cloud_service::OFF_REASON.into() });
    }
    let mut cloud_error = None;
    send_inner_with_place(job, origin, None, Some(&mut cloud_error), None, false)
        .map_err(|message| cloud_error.unwrap_or(CloudDispatchError::RuntimeStartFailed { message }))
}

#[cfg(unix)]
#[path = "native/cloud_native.rs"]
mod cloud_native;
#[path = "native/codex_cloud_turn.rs"]
pub(crate) mod codex_cloud_turn;
/// Whether a Codex Cloud task can be a conversation here: Locust has to be able to read it back.
pub use codex_cloud_turn::CAN_FOLLOW as CODEX_CLOUD_CHATS;

fn send_inner_with_place(mut job: Send, mut origin: Origin, mut handoff: Option<&mut live_handoff::Reservation>, cloud_error: Option<&mut Option<crate::cloud_turn_dispatch::CloudDispatchError>>, checkpoint_resume:Option<&ResumePrepared>, panel_prompt: bool) -> Result<Started, String> {
    let cloud = cloud_error.is_some();
    if CLOSING.load(Ordering::SeqCst) {
        return Err(SHUTTING_DOWN.into());
    }
    // codex-mission.ts validPrompt: refused before anything is read, started or recorded.
    let is_panel = origin.slot.is_some()
        && crate::panel_runs::is_hidden(origin.started_by.as_ref().and_then(|v| v["kind"].as_str()));
    if is_panel && panel_prompt {
        if !prompt_within(&job.prompt, MAX_PANEL_PROMPT_LENGTH) { return Err(PANEL_PROMPT_TOO_LONG.into()); }
    } else if !valid_prompt(&job.prompt) {
        return Err(INVALID_PROMPT.into());
    }
    // The authoritative quit read must see admission even while the
    // account gate, folders or runtime preparation have not answered.
    let _starting_turn=StartingTurn::begin()?;
    // A cloud-computer turn uses the account signed in there, not this
    // computer's account admission or profile folder.
    let account_starting = (!cloud).then(StartingAccount::begin);
    // Where the seconds before "started" go (start_timing): the send reached the host now.
    let clock = crate::start_timing::Clock::sent();
    let own_agent = origin.runtime.is_none() || origin.runtime == job.teammate.runtime;
    if let Some(runtime) = &origin.runtime {
        job.teammate.runtime = Some(runtime.clone());
    }
    let store = store().ok_or("Native data folder could not be determined.")?;
    let saved = crate::people::team(&store)?;
    let explicit = origin.runtime.is_some() || job.model.is_some();
    // The window sends no route pick on an ordinary reply. Read the newest turn before consulting the profile or
    // the policy. Neither a named override nor a rewind/side request is an ordinary reply.
    let conversation_route = if !explicit && origin.started_by.is_none() && origin.rewind.is_none() && origin.slot.is_none() {
        job.conversation.as_deref().map(|conversation| {
            let tip = real_tip(conversation)?;
            turn_records(&tip)
                .and_then(|record| recorded_turn_route(&record.metadata))
                .map(|route| (tip, route))
                .ok_or_else(|| "The conversation's route could not be read. Pick a route to continue.".to_owned())
        }).transpose()?
    } else {
        None
    };
    // An edited message goes on with what the box shows, the route of the turn it replaces; and a pick that names no
    // account (another level, another model of the same agent) leaves the conversation on the account it is on.
    let shown_route = if conversation_route.is_none() && !cloud && origin.started_by.is_none() && origin.slot.is_none() {
        match (&origin.rewind, &job.conversation) {
            (Some(rewind), _) => Some(rewind.tip.clone()),
            (None, Some(conversation)) => real_tip(conversation).ok(),
            (None, None) => None,
        }
        .and_then(|tip| recorded_turn_route(&turn_records(&tip)?.metadata))
    } else {
        None
    };
    if explicit
        && origin.account.is_none()
        && let Some(route) = &shown_route
        && job.teammate.runtime.as_deref().unwrap_or("codex") == route.runtime
    {
        origin.account = Some(route.account.clone());
    }
    let shown_route = conversation_route.as_ref().map(|(_, route)| route.clone()).or(shown_route.filter(|_| !explicit));
    // ROUTE AUTHORITY AT THE MOMENT OF START (route-at-start.ts): the window's copy of a teammate is not their choice.
    // A turn that names its own route (a pick in the box for this conversation, or the conversation's own route on a
    // follow-up) is that route; any other starts on the route the host keeps for the teammate, its effort and account
    // included; a teammate with none keeps what was asked, or the defaults.
    if let Some(route) = &shown_route {
        job.teammate.runtime = Some(route.runtime.clone());
        job.teammate.model = route.model.clone();
        job.teammate.account = route.account.clone();
        if job.effort.is_none() {
            job.effort = route.effort.clone();
        }
        if origin.account.is_none() {
            origin.account = Some(route.account.clone());
        }
    } else if !explicit {
        let kept = crate::route_at_start::saved_route_in(&saved, &job.teammate.id);
        let resolved = crate::route_at_start::route_at_start(
            &crate::route_at_start::StartRouteInput {
                runtime: job.teammate.runtime.clone(),
                model: job.model.clone().or_else(|| job.teammate.model.clone()),
                effort: job.effort.clone(),
                // No picker override: the route is applied only when nothing was picked for this turn (below).
                ..Default::default()
            },
            Some((job.teammate.id.as_str(), kept.as_ref())),
        );
        if kept.is_some() {
            job.teammate.runtime = Some(resolved.runtime);
            job.teammate.model = resolved.model;
            job.teammate.account = resolved.account;
            job.effort = resolved.effort;
        }
    }
    // An explicit route's missing effort means the runtime's default, not the teammate's saved level.
    if !explicit && shown_route.is_none()
        && let Some(entry) = saved["teammates"]
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["teammateId"] == job.teammate.id))
        && job.effort.is_none()
        && own_agent
    {
        job.effort = entry["route"]["effort"].as_str().map(str::to_owned);
    }
    // App.tsx runEffortFor: the run is sent the level its chip shows (run_effort), the model's default when nobody chose.
    job.effort = crate::run_effort::run_effort_at_start(
        job.teammate.runtime.as_deref().unwrap_or("codex"),
        job.model.as_deref().or(job.teammate.model.as_deref()),
        job.effort.as_deref(),
    );

    if !cloud && !supported(&job.teammate) {
        return Err(format!("{} runs in Locust for now.", job.teammate.name));
    }
    // codex-mission.ts:1746: only the unpicked, new conversation's default
    // lookup may fall back to this computer's sign-in on a read failure.
    // A specific named account still needs its lease and validated home below.
    let effective_account = account_at_start(&job, &origin, own_agent, |runtime| {
        // Do not choose a local default account for a cloud send. An explicit
        // route account still crosses the organization's account policy.
        if cloud { None } else { accounts_for(&store).for_new(runtime).ok().flatten() }
    });
    // Asking Scout always runs in Ask mode (read-only) and sealed against tools/connectors,
    // with its 14-day look log brief passed via slot.instructions, before policy evaluation. An app's own work sent
    // through the door is not asking Scout (asks_scout).
    if origin.slot.is_none()
        && let Some(slot) = crate::scout::host::asking_scout_slot(&store, &job.teammate.id, origin.started_by.as_ref())
    {
        origin.mode = Some(Mode::Ask);
        origin.slot = Some(slot);
    }
    // organization-policy.ts: every turn crosses the organization's policy before anything is discovered, started or
    // recorded. A broken policy file refuses every turn.
    let policy = crate::org_policy::current();
    {
        let runtime = job.teammate.runtime.as_deref().unwrap_or("codex");
        let mode = origin.mode.unwrap_or_else(|| requested_mode(Some(&job.teammate.runs_in)));
        let model = job.model.as_deref().or(job.teammate.model.as_deref());
        if let Some(why) = crate::org_policy::turn_refusal(
            Some(&policy),
            runtime,
            model,
            mode.as_str(),
            cloud,
            effective_account.is_some(),
        ) {
            return Err(why);
        }
    }
    // free-routes.ts (codex-mission.ts, antigravity-mission.ts): a window a test drive opened spends nothing, whichever
    // way the run was asked for. Refused before anything is recorded or spawned, on the model the run would be given.
    {
        let runtime = job.teammate.runtime.as_deref().unwrap_or("codex");
        let model = job.model.as_deref().or(job.teammate.model.as_deref()).filter(|m| !m.is_empty() && *m != "account-default");
        let model = if runtime == "kilo" { Some(crate::runtime::kilo::model_for_run(model)) } else { model.map(str::to_owned) };
        if crate::model_lists::free_routes_only_now() && !crate::scout::host::is_free_route(runtime, model.as_deref()) {
            return Err(crate::model_lists::FREE_ONLY_REFUSAL.into());
        }
    }
    // organization-spend.ts: a teammate with a monthly limit that this month's spending has reached does not start, and
    // the organization's cap holds over any personal amount, for a turn with no teammate in the roster too.
    let in_roster = saved["teammates"].as_array().and_then(|rows| rows.iter().find(|r| r["teammateId"] == job.teammate.id));
    let personal = in_roster.and_then(|entry| entry["monthlyLimitUsd"].as_f64()).filter(|l| crate::spend::is_monthly_limit(*l));
    if policy.policy.contains_key("monthlyLimitUsd") {
        org_spend_gate(&store, &policy, &saved["missionOwners"], &job.teammate, in_roster.is_some(), personal)?;
    } else if let Some(limit) = personal {
        spend_gate(&store, &saved["missionOwners"], &job.teammate, limit)?;
    }
    let side_req = crate::side_question::parse_started_by(origin.started_by.as_ref());
    let is_side = side_req.is_some();
    let is_slot = origin.slot.is_some();
    let sealed = origin.slot.as_ref().is_some_and(|s| s.sealed);
    // One turn at a time per conversation (or slot): refused before anything is read or created.
    if let Some(slot) = &origin.slot {
        if owns(&slot.key) {
            return Err("A turn is already running in this conversation.".into());
        }
    } else if !is_side && let Some(anchor) = job.conversation.as_deref() {
        if with_running(|m| live_handoff::blocks(anchor, handoff.as_deref()) || handoff.is_none() && m.contains_key(anchor)) {
            return Err("A turn is already running in this conversation.".into());
        }
    }
    // An edit replaces the conversation's newest turn: that one must not be running either.
    if let Some(rewind) = &origin.rewind
        && with_running(|m| m.contains_key(&rewind.tip) || live_handoff::blocks(&rewind.tip, None))
    {
        return Err("A turn is still running in that conversation. Wait for it or stop it first.".into());
    }
    // And no more than eight at once (checked again where the turn registers, so two sends cannot both slip in).
    if handoff.is_none() && with_running(|m| live_turns(m)) >= MAX_LIVE_TURNS {
        return Err(too_many_live());
    }
    let is_room = origin
        .started_by
        .as_ref()
        .and_then(|v| v["kind"].as_str())
        == Some("room");
    if is_room
        && crate::invariants::lock(&ACTIVE_TEAMMATES)
            .iter()
            .any(|(t, _, _)| t == &job.teammate.id)
    {
        return Err(format!("{} is already active in another run.", job.teammate.name));
    }
    let runtime_name = job.teammate.runtime.as_deref().unwrap_or("codex");
    let mode = origin.mode.unwrap_or_else(|| requested_mode(Some(&job.teammate.runs_in)));
    // codex-mission.ts AUTO_OFF_REFUSAL: Auto runs only where the person turned it on in Settings.
    if mode == Mode::Auto && !crate::workspace_settings::load(&store).map(|s| s.auto_mode).unwrap_or(false) {
        return Err(AUTO_OFF_REFUSAL.into());
    }
    // codex-mission.ts targetRefusal (0.878): Apple's on-device model has no tools, so a mode with them is refused
    // before anything is asked, written or, for a hand-off, stopped.
    if runtime_name == crate::runtime::apple::APPLE_RUNTIME
        && let Some(why) = crate::runtime::apple::refuse_mode(mode)
    {
        return Err(why.into());
    }
    if cloud {
        // codex-mission.ts:1950–1962. A cloud request is addressed to
        // this separate transport, never to a local account or CLI.
        if !matches!(runtime_name, "codex" | "claude" | "opencode") {
            return Err("Your cloud computer runs OpenCode, Claude Code and Codex teammates for now. Pick one of their models, or turn Cloud off.".into());
        }
        if is_side {
            return Err("A question on the side is asked on this computer, not on your cloud computer.".into());
        }
        if job.model.as_deref().or(job.teammate.model.as_deref()).is_some_and(|model| model.starts_with("own-")) {
            return Err("A model of your own answers from this computer, so it cannot go to your cloud computer. Pick an OpenCode model, or turn Cloud off.".into());
        }
        if effective_account.is_some() { return Err("Added accounts run on this computer. Choose This PC's sign-in for a cloud turn.".into()); }
        #[cfg(unix)]
        if let Some(error) = cloud_error {
            return cloud_native::send(job, origin, store, mode, clock, effective_account, conversation_route.as_ref().map(|(tip, _)| tip.as_str()))
                .map_err(|failure| { *error = Some(failure); "Cloud start was refused.".into() });
        }
        return Err("Cloud is not available in this window.".into());
    }
    if codex_cloud_turn::wanted(&job, &origin, runtime_name) {
        return codex_cloud_turn::send(job, origin, store, mode, clock, effective_account, conversation_route.as_ref().map(|(tip, _)| tip.as_str()));
    }
    // codex-mission.ts: whether the runtime is ready is asked before anything is recorded or started, and a start on
    // one that is not says which kind of not ready.
    clock.track(origin.window_send_id.as_deref(), runtime_name);
    clock.mark(crate::start_timing::Phase::Looking);
    // First, and for an added account too: it is the same program, and its files are being written over.
    if crate::agent_updates::being_replaced(&store, runtime_name) {
        return Err(format!(
            "{} is updating to its newest version. Try again in a moment.",
            crate::failure_words::runtime_display_name(runtime_name)
        ));
    }
    if let Some(why) = start_readiness_refusal(runtime_name, effective_account.as_deref()) {
        return Err(why);
    }
    // The route as the person asked for it (index.ts rememberRoute): the model and level before Cursor folds the level
    // into its model's id.
    let asked_route = {
        let mut route = json!({
            "runtime": runtime_name,
            "model": job.model.as_deref().or(job.teammate.model.as_deref()).filter(|m| !m.is_empty()).unwrap_or("account-default"),
            "mode": mode.as_str(),
        });
        if let Some(effort) = &job.effort {
            route["effort"] = json!(effort);
        }
        if let Some(account) = &effective_account {
            route["account"] = json!(account);
        }
        route
    };
    let model = job
        .model
        .clone()
        .or_else(|| job.teammate.model.clone())
        .filter(|m| !m.is_empty() && m != "account-default");
    let model = if runtime_name == "kilo" {
        Some(crate::runtime::kilo::model_for_run(model.as_deref()))
    } else {
        model
    };
    // status.ts startRoute (run_effort::start_route): what the runtime is handed for the level. Cursor takes it inside the
    // model id (a level the family's variants name becomes that variant; one they do not is dropped, never refused), a
    // model listing no levels is sent none, OpenCode only a level its model lists. Cursor's family is read from this
    // computer's catalog as before; every other runtime's from the catalogue as read, so a start never waits on a read.
    let model = if job.effort.is_some() {
        let catalog = if runtime_name == "cursor" && model.is_some() { cursor_catalog() } else { crate::run_effort::catalog_as_read() };
        let (sent, effort) = crate::run_effort::start_route(&catalog, runtime_name, model.as_deref(), job.effort.as_deref());
        job.effort = effort;
        sent
    } else {
        model
    };
    // codex-mission.ts: the variant an effort picked crosses the organization's model list too, so a family the policy
    // allows cannot reach a variant it does not (`family-low` allowed, `high` asked for, `family-high` refused).
    if runtime_name == "cursor"
        && let Some(why) = crate::org_policy::turn_refusal(
            Some(&policy),
            runtime_name,
            model.as_deref(),
            mode.as_str(),
            false,
            effective_account.is_some(),
        )
    {
        return Err(why);
    }
    // codex-mission.ts: options that cannot be turned into a command are refused before the mission is written, so no
    // record is left of a run that never existed. Cursor takes no effort level beyond its model's variants.
    if runtime_name == "cursor"
        && let Some(why) = crate::runtime::cursor::refusal(mode, job.effort.as_deref())
    {
        return Err(why.into());
    }
    let account_lease = account_use_lease(&store, runtime_name, effective_account.as_deref())?;
    let launch_env = account_launch_env(&store, runtime_name, effective_account.as_deref())?;
    #[cfg(any(test,feature="test-hooks"))]
    {
        let hook = crate::invariants::lock(&hooks::ON_ACCOUNT_START).take();
        if let Some(hook) = hook { hook(); }
    }
    if handoff.is_some() {
        preflight_handoff_command(runtime_name, origin.folder.as_deref(), mode, model.as_deref(), job.effort.as_deref())?;
    }
    let electron = store.electron().to_path_buf();
    // A reply on ANOTHER agent or account (codex-mission.ts, the route switch): the conversation is reconciled, and a
    // brief of what was done starts the new agent/account cold, with the reply as the latest word.
    let mut switched: Option<RouteSwitch> = None;
    let mut side_prompt: Option<String> = None;
    // A cold start (an edit started again from the turn before it, or a reply that cannot resume): what was said up to
    // there, and whether it is an edit.
    let mut cold: Option<(Vec<crate::carry_on::EarlierTurn>, bool)> = None;
    let mut rewind_link: Option<Value> = None;
    // A2.5: whether the session a reply resumes compacted during its last turn.
    let mut resumed_compacted = false;
    let (mut continues, mut resume, continues_folder_mission) = if let Some(ticket) = handoff.as_deref_mut() {
        let prior = ticket.stop_and_read(&store)?;
        let tip = prior.metadata["missionId"].as_str().ok_or(live_handoff::NOT_ACTIVE)?.to_owned();
        switched = Some(route_switch_from(&store, &tip, prior, None, &origin.left_out_by_you, origin.folder.as_deref(), true)?);
        (None, None, Some(tip))
    } else if let Some(prepared)=checkpoint_resume {
        // Explicit Resume is a new session briefed from the actual
        // checkpoint, even on the same runtime (codex-mission.ts:3792–3808).
        // Do not enter ordinary follow-up or route-switch reconciliation.
        if real_tip(&prepared.anchor).ok().as_deref()!=Some(prepared.mission.as_str())||owns(&prepared.mission){
            return Err("A later turn continues this conversation, so this one is not resumed.".into());
        }
        rewind_link=Some(prepared.link.clone());
        (None,None,Some(prepared.mission.clone()))
    } else if let Some(side) = &side_req {
        let prepared = crate::side_question::prepare(&side.of, runtime_name, mode, &job.prompt)?;
        side_prompt = Some(prepared.runtime_prompt);
        (None, Some(prepared.resume_thread), Some(side.of.clone()))
    } else if let Some(rewind) = &origin.rewind {
        // Cold, on whichever agent is chosen: resuming the session of the turn before would hand the model the very
        // turns being set aside. The first message edited has nothing before it: a new conversation.
        if let Some(before) = rewind.before.as_deref() {
            if owns(before) || turn_records(before).is_none() {
                return Err("That conversation cannot be continued: its earlier mission is not in the ledger.".into());
            }
            cold = Some((turns_through(before), true));
            rewind_link = Some(json!({"missionId": before, "checkpointEpoch": 1, "reason": "follow-up", "edited": true}));
        }
        let folder_mission = rewind.before.clone().unwrap_or_else(|| rewind.tip.clone());
        (None, None, Some(folder_mission))
    } else {
        match job.conversation.as_deref() {
        None => (None, None, None),
        Some(conversation) => {
            let tip = real_tip(conversation)?;
            if conversation_route.as_ref().is_some_and(|(routed_tip, _)| routed_tip != &tip) {
                return Err("The conversation moved on before this reply could start. Send it again.".into());
            }
            let tip_owned = tip.clone();
            let tip = tip.as_str();
            if owns(tip) {
                // In the words every queue waits on and tries again after.
                return Err("A turn is already running in this conversation.".into());
            }
            let prior = prior_of(tip)?;
            if prior.running && !origin.allow_cut_off {
                return Err(
                    "A turn is still running in that conversation. Wait for it or stop it first."
                        .into(),
                );
            }
            // A session on the cloud computer is not a session on this
            // machine. Electron codex-mission.ts:2209–2216 clears the resume
            // id on either direction of that switch. The native ledger's
            // mark permits this even with cloud features switched off; a turn
            // Electron sent there has no mark, only its cloud receipt.
            let was_cloud = prior.cloud
                || (prior.runtime == runtime_name && prior.thread.is_some() && cloud_turn(tip));
            if was_cloud {
                if prior.cloud && origin.started_by.is_some() {
                    return Err("Choose where to continue this cloud conversation before sending another turn.".into());
                }
                cold = Some((cold_earlier(tip, &job.prompt), false));
                (Some(Continuation { mission_id: tip.to_owned(), thread: None }), None, Some(tip_owned))
            } else if prior.runtime != runtime_name || prior.account != effective_account {
                switched = Some(route_switch(&store, tip, &job.prompt, &origin.left_out_by_you, true)?);
                (None, None, Some(tip_owned))
            } else {
                // codex-mission.ts: a reply on the same agent resumes its session, unless the mode changed since (a
                // resumed session keeps the tools it was built with, so the mode on screen would not be the one that
                // runs), OpenCode switched protocols or the prior ACP session was imported/unverified, or there is no
                // session to resume (a turn that failed before its runtime started). Then it starts cold, still in
                // this conversation, told what was said so far.
                let mode_changed = prior.mode.as_deref().is_some_and(|m| m != mode.as_str());
                let opencode_fresh = if runtime_name == "opencode" && !mode_changed && prior.thread.is_some() {
                    let current_is_acp = {
                        #[cfg(any(test, feature = "test-hooks"))]
                        {
                            if let Some((_, args)) = crate::invariants::lock(&hooks::STATE).1.as_ref() {
                                args.iter().any(|a| a == "acp")
                            } else {
                                crate::runtime::opencode::is_installed_v2()
                            }
                        }
                        #[cfg(not(any(test, feature = "test-hooks")))]
                        {
                            crate::runtime::opencode::is_installed_v2()
                        }
                    };
                    opencode_follow_up_needs_fresh_session(
                        prior.mode.as_deref(),
                        prior.cli_version.as_deref(),
                        prior.command_args.as_deref(),
                        current_is_acp,
                    )
                } else {
                    false
                };
                let thread = if mode_changed || opencode_fresh { None } else { prior.thread };
                resumed_compacted = prior.compacted;
                if thread.is_none() {
                    cold = Some((cold_earlier(tip, &job.prompt), false));
                }
                (
                    Some(Continuation {
                        mission_id: tip.to_owned(),
                        thread: thread.clone(),
                    }),
                    thread,
                    Some(tip_owned),
                )
            }
        }
    }
    };
    // A teammate set to work on its own branch runs in its own copy of the project, and each of its turns is
    // committed there with a receipt (worktrees.rs; Electron's peer.repositoryRoot).
    // A comparison slot with its own `cwd` already has its own copy or worktree.
    let ((folder, repository_root), restore_folder_lease) = resolve_run_folder_claimed(
        &store,
        &electron,
        &job.teammate,
        runtime_name,
        &origin,
        continues_folder_mission.as_deref(),
    )?;
    // Cursor reads connector rules from the folder, not the run: beside a live Edit run holding them, an Ask or Plan
    // turn there could use the person's connectors, so it is not started (codex-mission.ts:2540-2547, 0.825).
    if runtime_name == "cursor" && mode.sandbox() == "read-only" && crate::cursor_config::connectors_held_in(store.root(), &folder) {
        return Err(CURSOR_CONNECTORS_HELD.into());
    }
    // main/index.ts:10117–10119: only a valid, explicitly supplied issue
    // in the teammate's own copy gets an issue branch. A named app folder,
    // shared project, or comparison copy is not that peer.repositoryRoot.
    // Reuse the guarded local git runner; a refused checkout is not a
    // refused start. Do this before constructing the command or records.
    if repository_root.is_some()
        && !origin.started_by.as_ref().is_some_and(|by| by["kind"] == "mcp" && by["folder"].as_str().is_some())
        && let Some(issue) = origin.issue.as_ref().and_then(|issue| crate::github_issues::StartedIssue::from_json(&issue.to_json()))
    {
        let _ = crate::github_issues::checkout_issue_branch(
            &|args, cwd| crate::worktrees::run_git(args, cwd, Duration::from_secs(30)).map_err(|error| error.message),
            &folder, issue.number, &issue.title,
        );
    }
    let checkpoint_prompt = job.prompt.clone();
    // A switch starts the new agent with the brief, not the bare reply, and records the brief as the turn's words.
    if handoff.is_none() && let Some(switch) = &switched {
        job.prompt = switch.prompt.clone();
    }
    // M16 (attachments-for-run.ts): the files the message attached, placed where this run reads them when it runs
    // anywhere but the project folder. Only what is sent changes; the record keeps the project's paths.
    // The project is the folder the person has open (codex-mission.ts runFolder): a teammate's own copy reads from its
    // repository, a column's copy from the folder it copied, and a teammate with a folder of its own from the open one.
    let project_folder = repository_root
        .clone()
        .or_else(|| origin.slot.as_ref().and_then(|s| s.cwd.as_ref()).and_then(|_| origin.folder.clone()))
        // A switch of agent wrote a long task into the conversation's own project, so it is looked for there.
        .or_else(|| continues_folder_mission.as_deref().filter(|_| switched.is_some()).and_then(turn_header)
            .and_then(|record| project_it_worked_in(&store, &record)))
        .or_else(|| workspace_folder(&electron));
    let as_sent = switched.as_ref().map_or(job.prompt.as_str(), |carry| carry.prompt.as_str());
    let sent_words = crate::attachments_for_run::attachments_for_run(as_sent, project_folder.as_deref().unwrap_or(&folder), &folder);
    // The references this turn may read without its mode changing (referenceAccess), named in its prompt and handed
    // to the agents that take a folder.
    let folder_text = folder.to_string_lossy().into_owned();
    // The conversation it continues: the prior turn, or (for a switch) the turn it was briefed from.
    let previous: Option<String> = continues
        .as_ref()
        .map(|c| c.mission_id.clone())
        .or_else(|| switched.as_ref().and_then(|s| s.link["missionId"].as_str().map(str::to_owned)))
        .or_else(|| rewind_link.as_ref().and_then(|l| l["missionId"].as_str().map(str::to_owned)));
    // A CONVERSATION WITH A KILO TEAMMATE KEEPS ONE KILO FOLDER (codex-mission.ts, 0.845). Kilo keeps its sessions in its
    // data folder, and every turn had the one folder, so a follow-up's session/load could not tell one conversation's
    // sessions from another's -- and a folder that never held the session answered "Internal error: OpenCode service
    // failure". A conversation's turns now share a folder in the profile, named for its first turn. One whose folder was
    // not there (begun before this, or on another computer) starts afresh, told what was said before. A first turn's
    // folder is named for it once it has its id, below.
    let mut kilo_home: Option<PathBuf> = None;
    if runtime_name == "kilo"
        && let Some(earlier) = previous.as_deref()
    {
        let (home, made) = crate::runtime::kilo::conversation_home(&store, &first_turn_of(earlier)).map_err(|e| e.to_string())?;
        if made && resume.is_some() {
            if origin.rewind.is_none() {
                cold = Some((cold_earlier(earlier, &job.prompt), false));
            }
            resume = None;
            // The record says this followed that, without claiming a resume that did not happen.
            if let Some(continuation) = continues.as_mut() {
                continuation.thread = None;
            }
        }
        kilo_home = Some(home);
    }
    let (attached, reference_lease) = crate::references::select_and_lease(&store, previous.as_deref(), origin.reference_ids.as_deref())?;
    let shared: Vec<String> = attached
        .iter()
        .filter(|item| crate::references::access(runtime_name, mode.as_str(), &item.path, Some(&folder_text), false).0)
        .map(|item| item.path.clone())
        .collect();
    let child_references = shared.iter().map(|path| crate::child_paths::text(Path::new(path)))
        .collect::<io::Result<Vec<_>>>().map_err(|e| e.to_string())?;
    let references: Vec<&str> = child_references.iter().map(String::as_str).collect();
    let mut delivered: Vec<crate::workroom::Message> = Vec::new();
    // codex-mission.ts `peerDeliveryFailed`: the workroom could not be read, so the run went on shown nothing.
    let mut workroom_unreadable = false;
    // What this turn's session will hold once it is sent (A2.5); none for a bare command, a side question or a
    // sealed run, whose next turn is then briefed whole.
    let mut brief_record: Option<crate::brief_sessions::BriefRecord> = None;
    // A command the person typed goes to the runtime bare (0.426): a CLI reads a slash command only at the very start of
    // what it is given, and a brief before it made `/compact` just words. Only the person's own message counts: never
    // words an app, a routine, a relay, a room or a comparison started, and never a reply on another agent (a brief of
    // the earlier turns starts that one cold, and there is no session of its own to act on).
    let typed_command = origin.as_runtime_command && !is_side
        && switched.is_none()
        && origin.started_by.is_none()
        && origin.relay.is_none()
        && origin.slot.is_none()
        && crate::runtime_commands::for_store(&store).is_command(Some(runtime_name), &job.prompt);
    let command_name = if typed_command { crate::runtime_commands::command_named(&job.prompt) } else { None };
    let runtime_prompt = if let Some(side_text) = side_prompt {
        let refs = crate::references::section(&references);
        if refs.is_empty() {
            side_text
        } else {
            format!("{side_text}\n\n{refs}")
        }
    } else if typed_command {
        // Claude Code is sent the command itself. OpenCode takes it by name and only what follows as its message; Codex's
        // `review` and `compact` go as requests of their own (the name and message are not a turn), and `init` is a turn
        // carrying Locust's words for it.
        let named = command_name.as_deref().filter(|_| matches!(runtime_name, "opencode" | "codex"));
        match named {
            None => job.prompt.trim().to_owned(),
            Some(name) => {
                let after = crate::runtime_commands::after_name(&job.prompt, name);
                if runtime_name == "codex" && name == "init" {
                    [crate::runtime_commands::CODEX_INIT_PROMPT, after.as_str()].iter().filter(|p| !p.is_empty()).copied().collect::<Vec<_>>().join("\n\n")
                } else {
                    after
                }
            }
        }
    } else if runtime_name == crate::runtime::apple::APPLE_RUNTIME {
        // Apple's on-device model gets a brief of its own, short and without the tag rules (runtime::apple::brief); a
        // cold follow-up is still told what was said.
        let words = match &cold {
            Some((earlier, edited)) => crate::carry_on::compose_cold_follow_up(earlier, &sent_words, *edited),
            None => sent_words.clone(),
        };
        let own = origin.slot.as_ref().and_then(|s| s.instructions.clone()).or_else(|| {
            crate::people::team(&store).ok().and_then(|file| {
                file["teammates"].as_array()?.iter().find(|t| t["teammateId"] == job.teammate.id.as_str())?["instructions"]
                    .as_str()
                    .map(str::to_owned)
            })
        });
        // A conversation with no teammate is Locust's own (codex-mission.ts `peer?.self.name ?? 'Locust'`).
        let name = if is_nobody(&job.teammate) { "Locust" } else { job.teammate.name.as_str() };
        crate::runtime::apple::brief(name, &job.teammate.role, own.as_deref(), &words)
    } else if sealed {
        let refs = crate::references::section(&references);
        let mut out = match origin
            .slot
            .as_ref()
            .and_then(|s| s.instructions.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(inst) => format!("{inst}\n\n{sent_words}"),
            None => sent_words.clone(),
        };
        if !refs.is_empty() {
            out = format!("{out}\n\n{refs}");
        }
        out
    } else {
        let slot_inst = origin.slot.as_ref().and_then(|s| s.instructions.as_deref());
        // What teammates left for this one, quoted into its brief (peer-exchange.ts prepare). A workroom that cannot be
        // read is left out: the run goes on without it, and the messages wait.
        let unread = crate::workroom::Workroom::for_store(&store).unread(&job.teammate.id, crate::briefing::MAX_INBOUND_MESSAGES, &origin.include_messages);
        workroom_unreadable = unread.is_err();
        let (waiting, remaining) = unread.map(|u| (u.messages, u.remaining)).unwrap_or_default();
        // A cold start is told what was said before (an edit: before the point it went back to).
        let words = match &cold {
            Some((earlier, edited)) => crate::carry_on::compose_cold_follow_up(earlier, &sent_words, *edited),
            None => sent_words.clone(),
        };
        // A conversation's group briefs every turn after the folder's own and before the teammate's.
        let group_brief = crate::groups::group_brief_for_tip(&store, previous.as_deref());
        // A run in its own copy (worktree or comparison slot copy) stands apart from the project folder and is never
        // told the project folder's name or path (a-run-in-its-own-copy-is-not-told-the-project-folder).
        let own_folder = if repository_root.is_some() || origin.slot.as_ref().and_then(|s| s.cwd.as_ref()).is_some() {
            Some(folder.as_path())
        } else {
            None
        };
        let brief_folder = repository_root.as_deref().unwrap_or(&folder);
        // The whole memory list where the run stands, so the brief can name the file for what it does not paste.
        crate::people::write_brief_memory_file(&store, brief_folder, own_folder);
        // A2.5: a turn that resumes a session which did not compact is sent only what that session was not given.
        let resumed = continues.as_ref().filter(|c| c.thread.is_some() && resume.is_some());
        let earlier_brief = resumed
            .filter(|_| !resumed_compacted)
            .and_then(|c| crate::brief_sessions::BriefSessions::for_store(&store).after(&c.mission_id));
        let plan = crate::brief_sessions::brief_plan(resumed.is_some(), resumed_compacted, earlier_brief.as_ref());
        clock.mark(crate::start_timing::Phase::Briefing);
        // The memories are chosen by what was asked (peer-exchange.ts:246-257): the closest in meaning when this
        // machine's recall answers in time (memory_recall.rs), those that share its words otherwise. A relayed run is
        // asked by the messages it was started to answer, never by the relay's own rules.
        let answering: Option<Vec<_>> = (!origin.include_messages.is_empty())
            .then(|| waiting.iter().filter(|m| origin.include_messages.contains(&m.message_id)).cloned().collect());
        let asked = crate::peer_exchange::asked_in(&words, answering.as_deref());
        let recalled = crate::people::recall_for_brief(&store, brief_folder, &asked);
        let (brief, quoted, given) = crate::people::turn_brief_held_in(
            &store,
            &job.teammate.id,
            brief_folder,
            &words,
            slot_inst,
            group_brief
                .as_ref()
                .map(|g| (g.group_name.as_str(), g.instructions.as_str())),
            Some(runtime_name),
            &waiting,
            remaining,
            origin.room_history.as_ref(),
            own_folder,
            plan.already_given.as_ref(),
            Some(mode),
            &asked,
            recalled.as_ref(),
        )?;
        brief_record = Some(crate::brief_sessions::BriefRecord {
            given: crate::brief_sessions::brief_held(&given),
            turns: plan.turns,
        });
        delivered = quoted;
        // A1.4: which memories this teammate was given, so one nobody is given in a month can say so.
        if let Err(error) = crate::people::note_brief_given_by(&store, brief_folder, own_folder, &asked, recalled.as_ref()) {
            eprintln!("Which memories were briefed was not noted: {error}");
        }
        format!("{brief}\n\n{}", crate::references::section(&references))
    };
    // A follow-up to a turn the person undid starts with what Undo put back (undone-note.ts, 0.784): the session it
    // resumes still remembers writing those files. Not a side question, and not a sealed run.
    let runtime_prompt = match continues.as_ref().filter(|_| !is_side && !sealed && !typed_command).and_then(|c| crate::checkpoints::undone(&store, &folder, &c.mission_id)).and_then(|r| crate::undone_note::undone_note(&r)) {
        Some(told) => format!("{told}\n\n{runtime_prompt}"),
        None => runtime_prompt,
    };
    // codex-mission.ts: a Plan run is told to plan, last, so it is the instruction closest to the answer; the sandbox is
    // checked as well as the mode. A read-only OpenCode run without Locust's git tool is told it has no shell (A2.20),
    // below, once its command says whether it has the tool. Never after a command the person typed, which goes to the
    // runtime alone.
    let runtime_prompt = match crate::briefing::plan_section_for(runtime_name, mode).filter(|_| !typed_command) {
        Some(plan) => format!("{runtime_prompt}\n\n{plan}"),
        None => runtime_prompt,
    };
    let id = new_id();
    // Best effort: a record that is not written costs the next turn a full brief, and nothing else.
    if let Some(record) = &brief_record
        && let Err(error) = crate::brief_sessions::BriefSessions::for_store(&store)
            .record_in_place_of(&id, continues.as_ref().filter(|_| !is_side).map(|c| c.mission_id.as_str()), record)
    {
        eprintln!("What this session was told was not recorded: {error}");
    }
    // Copilot needs a host session id on first turn so a failure before `result` can still resume.
    let session_id = if runtime_name == "copilot" && resume.is_none() {
        // Copilot takes only a UUID for a new session ("The value is not a valid UUID"), as the host mints one.
        Some(uuid_v4().map_err(|e| format!("Could not make a Copilot session id: {e}"))?)
    } else {
        None
    };
    // The run's skills (claude-skills.ts, run-skills.ts): Claude Code's plugins, or one folder for the agents that
    // read one. Copied for this run alone, and removed when it ends. Sealed runs get no teammate skills.
    let home = crate::home_folder::path();
    let (claude_plugins, run_skills): (Vec<crate::skills::Plugin>, _) = if sealed {
        (Vec::new(), None)
    } else {
        let mut skill_sources = crate::skills::sources_for_store(&store, &job.teammate.id);
        skill_sources.candidate = origin.slot.as_ref().and_then(|s| s.skill.clone());
        let own_skills = saved["settings"]["claudeOwnSkills"] == true;
        let cp = if runtime_name == "claude" {
            crate::skills::prepare_claude(&store.root().join("claude-skills"), &folder, own_skills, home.as_deref(), mode == Mode::Auto, &skill_sources)
        } else {
            Vec::new()
        };
        let rs = if matches!(runtime_name, "codex" | "opencode" | "copilot" | "antigravity" | "cursor") {
            crate::skills::prepare_run(&store.root().join("run-skills"), &skill_sources)
        } else {
            None
        };
        (cp, rs)
    };
    // The copies and the Codex root go when this start ends, run or refused: the guard is made before the setup below
    // that can still refuse (a ledger that cannot be written, a command that cannot be built) and moved into the worker,
    // which lets it go when the run ends. Without it a refused start left the run's skills on disk.
    struct SkillCopies {
        copies: Vec<PathBuf>,
        mission: String,
    }
    impl Drop for SkillCopies {
        fn drop(&mut self) {
            crate::skills::remove_copies(&self.copies);
            crate::skills::forget_roots(&self.mission);
        }
    }
    let skill_copies = SkillCopies { copies: crate::skills::copies_of(&claude_plugins, run_skills.as_ref()), mission: id.clone() };
    let claude_skill_dirs: Vec<String> = claude_plugins.iter().map(|p| crate::child_paths::text(&p.dir))
        .collect::<io::Result<_>>().map_err(|e| e.to_string())?;
    let claude_skills: Vec<&str> = claude_skill_dirs.iter().map(String::as_str).collect();
    let run_dir = run_skills.as_ref().map(|r| r.dir.to_string_lossy().into_owned());
    let run_skills_dir = run_skills.as_ref().map(|r| r.skills_dir.to_string_lossy().into_owned());
    if runtime_name == "codex"
        && let Some(dir) = &run_skills_dir
    {
        crate::skills::set_roots(&id, vec![dir.clone()]);
    }
    // OpenCode reads the skills folder itself; Copilot, Cursor and Antigravity read the folder around it.
    let agent_skills = match runtime_name {
        "opencode" => run_skills_dir.as_deref(),
        "copilot" | "cursor" | "antigravity" => run_dir.as_deref(),
        _ => None,
    }.map(|path| crate::child_paths::text(Path::new(path))).transpose().map_err(|e| e.to_string())?;
    // A panel never continues this Kilo session. Unlike a conversation's
    // durable home, its one-shot directory is ours to remove. Take its
    // guard before any later refusal and move it into the actual worker.
    struct PanelKiloHome(PathBuf);
    impl Drop for PanelKiloHome {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let panel_kilo_home = if is_panel && runtime_name == "kilo" {
        let home = std::env::temp_dir().join(format!("locust-kilo-{id}"));
        // Exclusive creation: never take ownership of a pre-existing path.
        std::fs::create_dir(&home).map_err(|e| e.to_string())?;
        Some(PanelKiloHome(home))
    } else { None };
    let kilo_home = match (kilo_home, panel_kilo_home.as_ref()) {
        (_, Some(home)) => Some(home.0.clone()),
        (None, None) if runtime_name == "kilo" => Some(crate::runtime::kilo::conversation_home(&store, &id).map_err(|e| e.to_string())?.0),
        (held, None) => held,
    };
    // The conversation counts as busy for `/context` from here until this start returns, running or refused
    // (codex-mission.ts `contextStarting`): before the turn registers and writes its ledger row, no read starts.
    let _context_starting = job.conversation.as_deref().map(ContextStarting::on);
    // A Claude turn starting stops any `/context` read first, and waits for it (codex-mission.ts `beforeStart`).
    if runtime_name == "claude"
        && let Some(reader) = claude_context_reader()
    {
        reader.before_start();
    }
    let mut command = command_for_turn(
        runtime_name,
        &folder,
        model.as_deref(),
        mode,
        resume.as_deref(),
        &runtime_prompt,
        job.effort.as_deref(),
        session_id.as_deref(),
        &references,
        agent_skills.as_deref(),
        sealed,
        kilo_home.as_deref(),
    )
    .map_err(|e| e.to_string())?;
    // Kilo's own config and data are the conversation's folder, never the person's, whatever built the command.
    if let Some(home) = &kilo_home {
        for (key, value) in crate::runtime::kilo::isolation_env(home) {
            command.env(key, value);
        }
    }
    // openCodeModeEnv: a worktree run reaches its parent repository's `.git`; a run with no shell gets Locust's git tool,
    // and OpenCode's own instructions tell every agent of the run to use it (0.818, codex-mission.ts:2548-2551).
    let mut git_tool_given = false;
    if runtime_name == "opencode" {
        // OpenCode 2 is started from a configuration of its own, which has no place for the tool yet: it is told that it
        // has no shell instead, as Electron does.
        let takes_it = !crate::runtime::opencode::uses_acp(&command);
        let told_of_it = (mode.sandbox() == "read-only" && !sealed && takes_it).then(|| opencode_git_tool_file(&store)).flatten();
        let git_reads = told_of_it
            .as_ref()
            .and(std::env::current_exe().ok())
            .map(|exe| vec![exe.to_string_lossy().into_owned(), "--git-reads".to_owned()]);
        let root = repository_root.as_deref().map(crate::child_paths::text).transpose().map_err(|e| e.to_string())?;
        let at = crate::child_paths::text(&folder).map_err(|e| e.to_string())?;
        crate::runtime::opencode_config::rewrite_config(&mut command, |config| {
            let config = crate::runtime::opencode_config::for_run(config, mode, sealed, root.as_deref(), git_reads.as_deref(), &at);
            match told_of_it.as_deref().filter(|_| config["mcp"]["locust_git"].is_object()) {
                Some(file) => {
                    git_tool_given = true;
                    crate::runtime::opencode_config::with_instructions(config, file)
                }
                None => config,
            }
        });
    }
    // A read-only OpenCode run without the git tool is told in its prompt that it has no shell (codex-mission.ts:3054-3057),
    // never after a command the person typed. OpenCode keeps its own plan mode, so this is still what comes last.
    let runtime_prompt = if runtime_name == "opencode" && mode.sandbox() == "read-only" && !typed_command && !git_tool_given {
        format!("{runtime_prompt}\n\n{}", crate::briefing::opencode_read_only_section())
    } else {
        runtime_prompt
    };
    // Codex's own plan mode, with today's brief kept for a server that refuses it, and OpenCode's plan agent, with
    // today's brief kept for OpenCode 2, which runs Locust's own agent instead (round 32, Colin's ask 50).
    let plan_fallback = (matches!(runtime_name, "codex" | "opencode") && mode == Mode::Plan && !typed_command)
        .then(|| crate::briefing::told_to_plan(&runtime_prompt));
    command.current_dir(&folder);
    #[cfg(test)]
    if let Some(hook) = crate::invariants::lock(&hooks::AFTER_COMMAND).take() {
        hook(&command);
    }
    for (key, value) in &launch_env {
        command.env(key, value);
    }
    // A model of your own runs as an OpenCode provider declared in the run's environment (own-models.ts).
    if runtime_name == "opencode"
        && let Some(own) = model.as_deref().filter(|m| crate::own_models::is_own_route_model(m))
    {
        crate::own_models::add_provider_env(&mut command, &store, own)?;
    }
    // A teammate's own keys (teammate_keys, 0.833): environment variables of its run, on an agent measured to pass them
    // to its commands, never in a sealed run, whose prompt holds other people's words. None kept: no keychain is asked.
    let run_keys = if !sealed && crate::teammate_keys::reaches(runtime_name) { crate::teammate_keys::for_store(&store).run_keys(&job.teammate.id) } else { Vec::new() };
    for key in &run_keys {
        command.env(&key.name, &key.value);
    }
    let codex_home = launch_env
        .iter()
        .find(|(k, _)| *k == "CODEX_HOME")
        .map(|(_, v)| PathBuf::from(v));
    // A side question on OpenCode 2 (ACP, no fork) gets a fresh session told the conversation so far: resuming would
    // add to the conversation's own session.
    let (resume, runtime_prompt) = match &side_req {
        Some(side) if runtime_name == "opencode" && crate::runtime::opencode::uses_acp(&command) => {
            (None, crate::side_question::fresh_session_prompt(&side.of, &runtime_prompt))
        }
        _ => (resume, runtime_prompt),
    };
    // One runtime process per runtime session (session_lock.rs; codex-mission.ts:3062): a resumed session is locked
    // before anything is recorded or spawned. Held by the other app, the send is refused and never queued; held by this
    // app, it gets the busy words its queues wait on. Let go when the turn is no longer this window's, or dropped with
    // a start that fails before then.
    let (session_lock, lock_notes) =
        match crate::session_lock::at_start(&crate::session_lock::app_seams(store.root()), runtime_name, resume.as_deref(), is_side, &id) {
            crate::session_lock::Start::Go { held, notes } => (held, notes),
            crate::session_lock::Start::Refused(words) => return Err(words),
        };
    // No teammate ends the person's browser, Copilot too (0.721): the guard as a plugin, before the browser's config.
    if runtime_name == "copilot" {
        let plugin = crate::runtime::permission_bridge::bridge_executable()
            .and_then(|exe| crate::command_guard::write_copilot_plugin(&store.root().join("guard"), &exe))
            .map_err(|e| format!("Locust's command guard could not be set up: {e}"))?;
        let child_plugin=crate::child_paths::text(Path::new(&plugin)).map_err(|e|e.to_string())?;
        command.args(["--plugin-dir", &child_plugin]);
    }
    let anchor = if is_side || is_slot || origin.rewind.is_some() {
        id.clone()
    } else {
        job.conversation.clone().unwrap_or_else(|| id.clone())
    };
    let side_slot = side_req.as_ref().map(|s| format!("side:{}", s.of));
    let compare_slot = origin.slot.as_ref().map(|s| s.key.clone());
    let continued = continues_folder_mission.clone().filter(|_| {
        job.conversation.is_some() && !is_side && !is_slot && origin.rewind.is_none() && checkpoint_resume.is_none() && handoff.is_none()
    });
    let flag = Arc::new(AtomicBool::new(false));
    let registered = register_turn(&id, &anchor, &job.teammate, &folder, runtime_name, effective_account.as_deref(),
        side_slot.as_deref(), compare_slot.as_deref(), &flag, handoff.as_deref(), false, continued.as_deref())?;
    // Another start may have come and gone between the reading of the newest turn and its reservation here.
    if let (Some(conversation), Some(tip)) = (job.conversation.as_deref(), continued.as_deref())
        && real_tip(conversation)? != tip
    {
        return Err("A turn is already running in this conversation.".into());
    }
    // Now the ordinary anchor is reserved: a competing start cannot slip
    // between the final exact-tip read and the new ledger's admission.
    if let Some(prepared)=checkpoint_resume{
        if real_tip(&prepared.anchor).ok().as_deref()!=Some(prepared.mission.as_str()){
            return Err("A later turn continues this conversation, so this one is not resumed.".into());
        }
    }
    drop(account_starting);
    let channel = approvals_channel();
    // Claude Code asks through the bridge in every mode but Auto, as Electron's host has it: a connector, a web fetch
    // or a command outside Accept edits' reach becomes a card instead of a refusal nobody sees.
    let bridge = if runtime_name == "claude" && mode != Mode::Auto {
        #[cfg(not(windows))]
        let plans = (mode == Mode::Plan).then(|| crate::runtime::permission_bridge::claude_plans_dir(&launch_env)).flatten();
        #[cfg(windows)]
        let plans = if mode == Mode::Plan {
            Some(crate::runtime::permission_bridge::claude_plans_dir_for_home(&launch_env, home.as_deref())
                .ok_or("Claude Code's plans folder could not be determined. Nothing was started.")?)
        } else { None };
        Some(
            crate::runtime::permission_bridge::Bridge::prepare_in(
                channel.clone(),
                &id,
                &format!("run_{id}"),
                &folder.to_string_lossy(),
                flag.clone(),
                plans,
            )
            .map_err(|e| e.to_string())?,
        )
    } else {
        None
    };
    let browser_registration = if sealed {
        None
    } else {
        crate::browser_tools::Registration::prepare(&mut command, runtime_name, &id, &job.teammate.id, &folder, channel.clone(), flag.clone())?
    };
    if runtime_name == "claude" {
        crate::runtime::claude::set_run_env(&mut command);
        let guard = crate::runtime::permission_bridge::bridge_executable()
            .and_then(|exe| crate::command_guard::write_claude_settings(&store.root().join("guard"), &exe))
            .map_err(|e| format!("Locust's command guard could not be set up: {e}"))?;
        let child_guard=crate::child_paths::text(Path::new(&guard)).map_err(|e|e.to_string())?;
        let connectors: Vec<&str> = in_roster
            .filter(|_| !sealed)
            .and_then(|entry| entry["connectors"].as_array())
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let ask_every_connector = std::env::var("LOCUST_ASK_CONNECTORS").as_deref() == Ok("1")
            || crate::workspace_settings::parse_settings(&saved["settings"]).ask_connectors;
        command.args(claude_args_for_turn(
            crate::runtime::claude::PrintOptions {
                mode,
                bridge: bridge.as_ref().map(|b| b.config()),
                browser: browser_registration.as_ref().and_then(|r| r.claude_config()),
                guard_settings: Some(&child_guard),
                model: model.as_deref(),
                effort: job.effort.as_deref(),
                resume: resume.as_deref(),
                fork: is_side,
                references: &references,
                skills: &claude_skills,
                connectors: &connectors,
                ..Default::default()
            },
            ask_every_connector,
        )?);
    }
    // This command is built again even when it reopens a runtime session. Read the conversation's choice here,
    // not from a previous child process or from the teammate's defaults.
    let auto_compact = if !sealed && !is_side && !is_slot {
        previous.as_deref().or(job.conversation.as_deref())
            .and_then(|tip| crate::auto_compact::saved(&store, tip))
    } else {
        None
    };
    if runtime_name == "claude" && let Some(level) = auto_compact {
        if crate::auto_compact::claude_supports(Path::new(command.get_program())) {
            command.args(crate::auto_compact::claude_flags(level));
        }
    } else if runtime_name == "codex" {
        crate::auto_compact::codex_flag(&mut command, auto_compact);
    }
    if runtime_name=="copilot" && let Some(why)=crate::runtime::copilot::command_length_refusal(&command) {
        return Err(why);
    }
    let args: Vec<String> = command
        .get_args()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    // The launch kept for `/context` after the turn (codex-mission.ts `claudeContext.remember`): paths and flags only.
    if runtime_name == "claude"
        && let Some(reader) = claude_context_reader()
    {
        let launch = crate::claude_context::ClaudeContextLaunch {
            cwd: folder.to_string_lossy().into_owned(),
            executable_path: command.get_program().to_string_lossy().into_owned(),
            args: args.clone(),
            sandbox: mode.sandbox().to_owned(),
            permission: bridge.as_ref().map(|b| b.config().to_owned()),
            browser: browser_registration.as_ref().and_then(|r| r.claude_config()).map(str::to_owned),
            plugins: claude_plugins.iter().map(|p| (p.name.to_owned(), p.dir.to_string_lossy().into_owned())).collect(),
        };
        if let Err(error) = reader.remember(&id, launch) {
            eprintln!("The Claude launch for the context menu was not kept: {error}");
        }
    }
    // The mode and sandbox the turn really runs in, where it stands, and who started it, as Electron records them.
    let filed_under = slot_project_folder(&store, &electron, &job.teammate, &origin, continues_folder_mission.as_deref());
    let turn_workspace_id = crate::workspace_settings::workspace_id_for(repository_root.as_deref().or(filed_under.as_deref()).unwrap_or(&folder));
    let resolved_route_id = route_id_at_start(runtime_name, model.as_deref(), effective_account.as_deref());
    let mut extra = json!({
        "mode": mode.as_str(),
        "sandbox": mode.sandbox(),
        "workspaceId": turn_workspace_id,
        "resolvedRouteId": resolved_route_id,
        // The browser's start response must distinguish an empty workroom
        // from its unreadable one (codex-mission.ts:3521–3522). The actual
        // preparation knows; a later read cannot reconstruct the answer.
        "peerDeliveryFailed": workroom_unreadable,
        "receivedPeerCount": delivered.len(),
    });
    let owner_epoch = crate::people::owner_removal_epoch(&saved);
    if !is_nobody(&job.teammate) {
        extra["ownerRepairEpoch"] = json!(owner_epoch);
    }
    if !sealed && !is_side && !is_slot {
        extra[crate::auto_compact::SETTING] = crate::auto_compact::snapshot(auto_compact);
    }
    // A column/panel's ledger exists before the comparison store can
    // remember its admission. Mark it at the admission itself; never offer
    // it as a normal conversation queue while that other receipt is pending.
    if is_slot { extra["panelSlot"] = json!(true); }
    if runtime_name == "opencode" {
        if let Some(version) = opencode_cli_version(&command) {
            extra["cliVersion"] = json!(version);
        }
    }
    if let Some(effort) = &job.effort {
        extra["effort"] = json!(effort);
    }
    if let Some(acc) = &effective_account {
        extra["account"] = json!(acc);
    }
    if let Some(by) = &origin.started_by {
        extra["startedBy"] = by.clone();
        // A room start's member belongs in the first record, before the
        // separately persisted roster ownership or room receipt can land.
        if by["kind"] == "room" {
            extra["roomMemberId"] = json!(job.teammate.id);
        }
    }
    if let Some(relay_val) = &origin.relay {
        extra["relay"] = relay_val.clone();
    }
    if let Some(link) = &rewind_link {
        extra["continuesFrom"] = link.clone();
    }
    if let Some(prepared)=checkpoint_resume{
        extra["resumeOmittedBriefing"]=json!(prepared.omitted);
    }
    if let Some(switch) = &switched {
        extra["continuesFrom"] = switch.link.clone();
        // The browser's start receipt (codex-mission.ts:2148–2155) says
        // exactly what was unsettled at the switch, not what a later read sees.
        if let Some(actions)=switch.checkpoint["unsettledActions"].as_array() { extra["switchUnsettledCount"] = json!(actions.len()); }
        // The stopped turn's checkpoint, written into its own ledger when that ledger is the native engine's;
        // Electron's ledgers are only read.
        if let Some(path) = &switch.native_prior {
            crate::ledger_write::append_checkpoint(path, &switch.checkpoint)
                .map_err(|_| "That conversation could not be reconciled, so it cannot be continued on another runtime.".to_string())?;
        }
    }
    if let Some(marker)=origin.window_send_id.as_deref().filter(|id|crate::ledger::safe_id(id))
        && (origin.slot.is_none() || job.conversation.is_none() || marker.starts_with("compare_send_"))
    {
        extra["windowSendId"]=json!(marker);
    }
    // The hidden receipt must exist BEFORE the ledger can be listed.
    // An unreadable native list refuses the run, rather than exposing it.
    if is_panel { crate::panel_runs::hide_before_start(&store, &id)?; }
    let record_command = if is_panel && panel_prompt {
        LedgerWriter::create_for_panel_command
    } else {
        LedgerWriter::create_for_command
    };
    let mut writer = record_command(
        &store,
        &id,
        &job.prompt,
        model.as_deref().unwrap_or("account-default"),
        runtime_name,
        &command,
        continues.as_ref(),
        &extra,
    )
    // The record is made before the runtime starts, so nothing ran: said as ledgerFailure.ts says it, the host's own
    // reason quoted and Locust named as the one that would not start work it could not record.
    .map_err(|e| crate::ledger_failure::sentence(Some(&format!("{e}."))))?;
    // Whatever the run says or does that holds a key's value has it taken out before it is written.
    let observed_keys = run_keys.clone();
    writer.take_out(run_keys);
    // The session lock's notes, first in the turn's record (codex-mission.ts:1243): a takeover, or a turn run unlocked.
    for (code, message) in &lock_notes {
        let _ = writer.append("adapter.diagnostic", crate::session_lock::note_payload(code, message), None);
    }
    // An edit partway through sets turns aside: what they posted to a teammate and nobody read is never delivered
    // (0.512). Editing the first message keeps the old conversation as it was, so nothing of it is retired.
    if let Some(rewind) = origin.rewind.as_ref().filter(|r| r.before.is_some())
        && let Err(error) = crate::edit_earlier::retire_set_aside_messages(&crate::workroom::Workroom::for_store(&store), &rewind.set_aside)
    {
        // Left waiting on a failure: a stale message delivered is recoverable, a workroom broken is not.
        eprintln!("The messages the set-aside turns sent were not retired: {error}");
    }
    #[cfg(test)]
    {
        let hook = crate::invariants::lock(&hooks::BEFORE_PEER_LINKS).take();
        if let Some(hook) = hook {
            hook(&writer.path);
        }
    }
    // Recorded before the runtime starts: a turn must not run on messages its own record cannot name
    // (codex-mission.ts:3174-3189). Its record says why, as far as it still can, and the messages wait for a turn
    // that can record them.
    for msg in &delivered {
        if writer.write_peer_link("received", &msg.message_id, &msg.from.teammate_id, &msg.posted_at).is_err() {
            let path = writer.path.clone();
            drop(writer);
            let _ = crate::ledger_write::append_host_failure(&path, "runtime-start-failed", PEER_LINKS_NOT_RECORDED, &crate::ledger_write::now());
            return Err(PEER_LINKS_REFUSED.to_owned());
        }
    }
    // What the brief quoted is delivered once the runtime has begun (codex-mission.ts), never before: a run refused at
    // once, or one that only says why it could not start, leaves the messages waiting for the next real turn.
    if !delivered.is_empty() {
        let ids: Vec<String> = delivered.iter().map(|m| m.message_id.clone()).collect();
        let (delivery_store, delivery_mission) = (store.clone(), id.clone());
        writer.when_began(Box::new(move || {
            if let Err(error) = crate::workroom::Workroom::for_store(&delivery_store).mark_delivered(&ids, &delivery_mission) {
                eprintln!("The teammate messages were not marked delivered, so they will be shown again: {error}");
            }
        }));
    }
    // The first word from the runtime dates the end of the start.
    let began_clock = clock.clone();
    writer.when_began(Box::new(move || began_clock.began()));
    // A turn for nobody stays nobody's: no owner, and no teammate a card's allow rule could be saved for.
    if !is_nobody(&job.teammate) {
        channel.register_teammate(&id, &job.teammate.id);
        // A start remembers its own route, not a relay hop, comparison or side question.
        // Both receipts use the same gate; a busy teammate file must not delay the turn's launch.
        let own_start = origin.relay.is_none() && origin.slot.is_none() && !is_side;
        keep_started_owner(&store, &id, &job.teammate.id, in_roster.is_some(), owner_epoch, own_start.then_some(&asked_route));
    }
    #[cfg(any(test,feature="test-hooks"))]
    {
        let hook=crate::invariants::lock(&hooks::ON_REGISTERED_START).take();
        if let Some(hook)=hook{hook(&id);}
    }
    // The conversation keeps these references for its next turns (bind), with the folder this turn stood in.
    if let Err(error) = reference_lease.bind(&id, previous.as_deref(), Some(&folder_text)) {
        eprintln!("The conversation's references were not kept: {error}");
    }
    // The references have been held since their prompt paths were selected, above.
    let turn = Turn {
        prompt: runtime_prompt,
        folder,
        model,
        effort: job.effort,
        resume,
        mode,
        approvals: Some(channel.clone()),
        mission_id: id.clone(),
        run_id: format!("run_{id}"),
    };
    let runtime_owned = runtime_name.to_owned();
    // Codex's `review` and `compact` and every OpenCode command go to the runtime as the command itself.
    let slash_command = command_name.clone().filter(|name| match runtime_name {
        "opencode" => true,
        "codex" => matches!(name.as_str(), "review" | "compact"),
        _ => false,
    });
    // Only a turn the person sent from the chat box is carried on without a press: never one an app started, nor a
    // turn Locust carried on itself, so one empty plan cannot start a chain of them.
    let person_sent = origin.started_by.is_none();
    let memory_store = store.clone();
    let memory_who = job.teammate.id.clone();
    let memory_name = job.teammate.name.clone();
    let memory_folder = turn.folder.clone();
    let memory_id = id.clone();
    let memory_prompt = job.prompt.clone();
    let check_teammate = job.teammate.clone();
    let check_account = effective_account.clone();
    let check_mode = mode;
    let check_runtime = runtime_owned.clone();
    let check_model = turn.model.clone();
    let check_effort = turn.effort.clone();
    let checkpoint_root = repository_root;
    let check_started_by_kind = origin
        .started_by
        .as_ref()
        .and_then(|v| v.get("kind"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let check_started_by_fix = origin
        .started_by
        .as_ref()
        .and_then(|v| v.get("fix"))
        .and_then(Value::as_u64)
        .map(|n| n as u32);
    let check_apart = matches!(
        check_started_by_kind.as_deref(),
        Some("relay" | "side" | "compare" | "judge" | "scout")
    );
    let relay_origin = origin.relay.as_ref().and_then(crate::relay::RelayOrigin::from_json);
    let relay_started_by = origin
        .started_by
        .as_ref()
        .and_then(crate::relay::MissionStarter::from_json);
    let relay_teammate = crate::people::peer_roster_entry(&store, &job.teammate.id);
    let unreadable_workroom_of = workroom_unreadable.then(|| id.clone());
    // Publish the phase before handing the turn back to the window, and keep it through both folder reads.
    let reads_folder = check_mode.sandbox() != "read-only";
    let reading_folder = reads_folder.then(|| crate::start_timing::ReadingFolder::begin(&memory_store, &memory_id)).flatten();
    // A runtime that sets itself up on this start says so once it is being started, for as long as it says nothing.
    let sets_itself_up = turn_sets_itself_up(runtime_name, &command);
    let first_setup = sets_itself_up
        .then(|| crate::start_timing::FirstSetup::begin(&memory_store, &memory_id))
        .flatten();
    clock.first_setup(sets_itself_up);
    clock.admitted(&memory_id);
    clock.show(if reads_folder { crate::start_timing::Phase::ReadingFolder } else { crate::start_timing::Phase::StartingRuntime });
    let issue_store = origin.as_runtime_command.then(|| store.clone());
    // index.ts:10292–10302: only a fresh local admission says where the
    // message moved. The engine's own writer records it, never a second
    // process appending to a live ledger.
    let named_project_note = (!cloud && job.conversation.is_none() && origin.rewind.is_none()
        && origin.slot.is_none() && origin.started_by.is_none() && origin.as_runtime_command)
        .then(|| origin.named_project_from.as_ref().zip(origin.folder.as_ref())).flatten()
        .map(|(from,to)|format!("Working in {}, the project your message names, instead of {}.",
            crate::folders::folder_name(&to.to_string_lossy()), crate::folders::folder_name(&from.to_string_lossy())));
    // Counted before the spawn, so a test's guard can never look between the spawn and the count.
    #[cfg(any(test, feature = "test-hooks"))]
    let counted = TurnThread::begin();
    std::thread::Builder::new()
        .name("native-turn".into())
        .spawn(move || {
            let _restore_folder_lease = restore_folder_lease;
            // Dropped last of all, when the closure's whole ending is done.
            #[cfg(any(test, feature = "test-hooks"))]
            let _counted = counted;
            if let Some(note)=named_project_note {
                if let Err(error)=writer.append("adapter.diagnostic",json!({"level":"info","code":"host.named_project","message":note}),None){
                    push_ledger_failure(&memory_id,&error.to_string());
                }
            }
            // The folder as it is before the run, read with git while the checkpoint below reads it, not after it
            // (O240); both are done before the runtime starts. Not for Cursor: its guard below writes the folder's
            // .cursor/cli.json first, and the folder is read after that, as it always was.
            let reads_disk_early = check_mode.sandbox() != "read-only" && runtime_owned != "cursor";
            let disk_before_reading = reads_disk_early.then(|| {
                let folder = memory_folder.clone();
                std::thread::Builder::new().name("turn-start-snapshot".into()).spawn(move || {
                    crate::disk_observation::snapshot_workspace(&folder, &crate::disk_observation::DefaultDiskHost::new())
                })
            });
            // Keep ownership through the final memory write so shutdown/continuation cannot race it.
            let memory_completion = registered;
            let account_user = account_lease;
            let _reference_lease = reference_lease;
            let _browser_registration = browser_registration;
            let panic_channel = channel.clone();
            // The run's end in order, each step on its own (run-end.ts): memory first and once, then the relay.
            let mut run_end = crate::run_end::RunEnd::new(memory_id.clone(), |line| eprintln!("{line}"));
            let turn_body = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            #[cfg(test)]
            {
                let hook = crate::invariants::lock(&hooks::ON_BEFORE_CHECKPOINT).take();
                if let Some(hook) = hook {
                    hook();
                }
            }
            if reads_folder {
                clock.mark(crate::start_timing::Phase::ReadingFolder);
            }
            let checkpoint = reads_folder.then(|| crate::checkpoints::Turn::begin(&memory_store, &memory_folder));
            if let Some(why) = checkpoint.as_ref().and_then(crate::checkpoints::Turn::refusal) {
                let _ = writer.append("adapter.diagnostic", json!({
                    "level": "info", "code": crate::checkpoints::PRE_FLIGHT_NOTE, "message": why,
                    "terminal": false, "evidence": {"redacted": true}
                }), None);
            }
            let cursor_guard = crate::cursor_config::CursorRunGuard::begin(memory_store.root(), &runtime_owned, &memory_folder, check_mode, check_model.as_deref());
            let disk_before = match disk_before_reading {
                None if check_mode.sandbox() == "read-only" => None,
                Some(Ok(reading)) => reading.join().ok().flatten(),
                // Cursor's, or no thread to read it on: read it here, as before.
                None | Some(Err(_)) => crate::disk_observation::snapshot_workspace(
                    &memory_folder,
                    &crate::disk_observation::DefaultDiskHost::new(),
                ),
            };
            drop(reading_folder);
            clock.mark(crate::start_timing::Phase::StartingRuntime);
            let timing_runtime = crate::engine::runtime_name(&runtime_owned).to_owned();
            #[cfg(test)]
            {
                let hook = crate::invariants::lock(&hooks::ON_BEFORE_RUNTIME).take();
                if let Some(hook) = hook {
                    hook();
                }
            }
            run_turn(
                writer,
                command,
                turn,
                flag,
                Registered(Vec::new(), None, None),
                runtime_owned,
                channel,
                bridge,
                store,
                is_side,
                sealed,
                codex_home,
                slash_command,
                plan_fallback,
            );
            // The provider process has ended. The ordinary registration still
            // guards the concluding ledger and relay work as before.
            drop(account_user);
            drop(first_setup);
            cursor_guard.end();
            // The run's process has exited: leave ACTIVE before taking the after-snapshot or firing the relay,
            // so a relayed reply or a run started while the disk is still being read is not marked as sharing the folder.
            if let Some(checkpoint) = &checkpoint {
                checkpoint.leave_active();
            }
            // The run's skill copies go with it.
            drop(skill_copies);
            let changed = record_disk_observation(&memory_store, &memory_id, &memory_folder, disk_before, checkpoint.as_ref(), &observed_keys);
            // Where the seconds before "started" went: one host note after the run's own events.
            if let Ok(path) = memory_store.write_path(&memory_id) {
                let timing = clock.timing();
                let _ = crate::ledger_write::append_events(&path, |run, mission, adapter, next_seq, at| {
                    crate::start_timing::note(run, mission, adapter, next_seq, at, &timing_runtime, &timing).into_iter().collect()
                });
            }
            // A2.9: kept for the overlap note in another teammate's next brief here (recent_edits).
            if !memory_who.is_empty() {
                crate::recent_edits::record(&memory_folder.to_string_lossy(), &memory_who, &memory_name, &changed);
            }
            let (edited, seen_changes) = match checkpoint.map(|c| c.finish_reporting_changes(&memory_store, &memory_id)) {
                Some(Ok((edited, seen))) => (Some(edited), seen),
                Some(Err(error)) => {
                    eprintln!("Undo checkpoint was not kept: {error}");
                    (None, None)
                }
                None => (None, None),
            };
            // What a share carries as seen by the host: nothing for a read-only run, which cannot have changed files.
            let observed = if check_mode.sandbox() == "read-only" { None } else { seen_changes };
            let mut completed = false;
            let mut posted_relayed = Vec::new();
            // Read once, and kept for the own-branch receipt below (O74).
            let mut ended_transcript = None;
            if let Ok(path) = memory_store.write_path(&memory_id) {
                crate::ledger_write::counts::note_whole_read(&path);
                let transcript = ledger::read_transcript(&path);
                completed = !transcript.failed
                    && !transcript.running
                    && !transcript.items.iter().any(
                        |item| matches!(item, ledger::Item::Note { text, .. } if text == "Stopped"),
                    );
                if completed && !is_side && !sealed && !is_panel {
                    let reply = transcript
                        .items
                        .iter()
                        .filter_map(|item| match item {
                            ledger::Item::Assistant { text, .. } => Some(text.as_str()),
                            _ => None,
                        })
                        .next_back()
                        .unwrap_or("")
                        .to_owned();
                    run_end.remember(|| {
                        let (said, changed) = crate::people::record_reply_changes(&memory_store, &memory_who, &memory_folder, &reply, Some(&memory_id), Some(&memory_prompt))?;
                        for (line, level) in said {
                            push_relay_notice(&memory_id, &line, level);
                        }
                        push_memory_changed(changed);
                        Ok(())
                    });
                    // What the reply shares with a teammate goes to the workroom, to wait for that teammate's next run,
                    // and may automatically start or steer the recipient through the relay.
                    let (posted, relayed, notices) = crate::people::share_reply_for_relay(
                        &memory_store,
                        &memory_who,
                        &memory_id,
                        &reply,
                        observed.as_deref(),
                    );
                    if !posted.is_empty() {
                        let links: Vec<(&str, &str, &str, &str)> = posted
                            .iter()
                            .map(|msg| {
                                (
                                    "posted",
                                    msg.message_id.as_str(),
                                    msg.to.teammate_id.as_str(),
                                    msg.posted_at.as_str(),
                                )
                            })
                            .collect();
                        if let Err(error) = crate::ledger_write::append_peer_links(&path, &links) {
                            eprintln!("Teammate share links were not recorded: {error}");
                        }
                    }
                    posted_relayed = relayed;
                    for said in notices {
                        push_relay_notice(&memory_id, &said, "warning");
                        eprintln!("{said}");
                    }
                }
                ended_transcript = Some(transcript);
            }
            // Run the post-edit check and record its result before releasing the turn slot, so a reader
            // waiting on the slot sees the check, then release the slot so a fix turn can start.
            let checked_turn = crate::edit_check::CheckedTurn {
                mission_id: memory_id.clone(),
                workspace_id: Some(turn_workspace_id.clone()),
                teammate_id: Some(check_teammate.id.clone()),
                completed,
                apart: check_apart,
                started_by_kind: check_started_by_kind.clone(),
                started_by_fix: check_started_by_fix,
                sent_by_person: person_sent,
            };
            let check_result = if edited == Some(true) && check_mode.sandbox() != "read-only" {
                edit_check()
                    .after(
                        &memory_folder,
                        Some(&memory_id),
                        Some(&turn_workspace_id),
                        |ws| crate::edit_check::check_command_for(&memory_store, ws),
                        |_| {},
                        |cmd, cwd| {
                            crate::edit_check::run_check_command(
                                cmd,
                                cwd,
                                crate::edit_check::CHECK_TIMEOUT_MS,
                            )
                        },
                    )
                    .map(|result| {
                        if let Ok(path) = memory_store.write_path(&memory_id) {
                            let rec = crate::edit_check::edit_check_record_json(
                                &result,
                                &crate::ledger_write::now(),
                            );
                            if let Err(error) = crate::ledger_write::append_edit_check(&path, &rec)
                            {
                                eprintln!("Edit check was not recorded: {error}");
                            }
                        }
                        result
                    })
            } else {
                None
            };
            // A turn in the teammate's own copy is committed to its branch, however it ended, with a receipt.
            // A side question, and any turn with a slot of its own (a comparison's column, a judge, a scout chat), never
            // commits to a teammate's branch, with a folder of its own or without (Electron codex-mission.ts
            // `mission.slot === undefined`).
            if !is_side && !is_slot && let Some(root) = &checkpoint_root {
                checkpoint_turn(&memory_store, &memory_id, root, &check_teammate, &checkpoint_prompt, &check_runtime, check_model.as_deref(), ended_transcript.as_ref());
            }
            (posted_relayed, checked_turn, check_result, edited)
            }));
            let (posted_relayed, checked_turn, check_result, edited, panicked) = match turn_body {
                Ok((posted_relayed, checked_turn, check_result, edited)) => {
                    (posted_relayed, Some(checked_turn), check_result, edited, false)
                }
                Err(_) => {
                    panic_channel.release(&memory_id);
                    // A turn that panicked before writing its own end must not stay running forever
                    // or be retried: record run.failed saying its outcome is unknown.
                    if let Ok(path) = memory_store.write_path(&memory_id)
                        && ledger::read_transcript(&path).running
                    {
                        let event = Normalizer::default().finish(
                            false,
                            "This turn stopped unexpectedly before it finished; its outcome is unknown.",
                        );
                        if let Err(refused) = crate::ledger_write::append_events(
                            &path,
                            |run, mission, adapter, sequence, at| {
                                vec![json!({
                                    "id": format!("{run}:app:{sequence}"),
                                    "runId": run,
                                    "missionId": mission,
                                    "sequence": sequence,
                                    "occurredAt": at,
                                    "sourceAdapter": adapter,
                                    "type": event.kind,
                                    "payload": event.payload,
                                })]
                            },
                        ) {
                            push_ledger_failure(&memory_id, &format!("{refused}."));
                        }
                    }
                    (Vec::new(), None, None, None, true)
                }
            };
            // The turn is no longer this window's: a carry-on or check-fix may now continue its conversation,
            // and the relay may hand off posted messages or return unanswered questions.
            #[cfg(any(test, feature = "test-hooks"))]
            {
                if hooks::HOLD_WIND_DOWN.load(Ordering::Relaxed) {
                    crate::invariants::lock(&hooks::AT_WIND_DOWN).push(memory_id.clone());
                }
                while hooks::HOLD_WIND_DOWN.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            // The one-shot panel's process has really exited (or the
            // turn caught its failure). Remove only its own home BEFORE
            // releasing the run slot and answering the panel.
            drop(panel_kilo_home);
            // Released as the turn stops being this window's (codex-mission.ts clearActive), before anything its ending
            // starts: a queued message, a carry-on or a check-fix resumes the same session.
            drop(session_lock);
            // Said before the turn leaves `RUNNING`, so the window never sees it ended and not yet carried on.
            let unsaid = Unsaid::begin(&memory_id);
            drop(memory_completion);
            let switching = live_handoff::writer_finished(&memory_id);
            if !posted_relayed.is_empty()
                && let Some(peer) = relay_teammate.clone()
            {
                let sharing = crate::relay::SharingMission {
                    run_id: format!("run_{memory_id}"),
                    mission_id: memory_id.clone(),
                    runtime: check_runtime.clone(),
                    sandbox: check_mode.sandbox().to_owned(),
                    model: check_model.clone(),
                    peer,
                    relay: relay_origin.clone(),
                    started_by: relay_started_by.clone(),
                };
                // Memory was applied where the reply was read, before the turn's slot was released.
                run_end.shared(|| Ok(()), || {
                    #[cfg(test)]
                    if let Some(hook) = crate::invariants::lock(&hooks::ON_SHARED).take()
                        && let Ok(ledger) = memory_store.write_path(&memory_id)
                    {
                        hook(&sharing, &posted_relayed, &ledger);
                    }
                    relay().on_shared(&sharing, &posted_relayed);
                    Ok(())
                });
            }
            if !is_side && !is_panel {
                let ended = crate::relay::EndedMission { mission_id: memory_id.clone(), peer: relay_teammate, relay: relay_origin };
                run_end.ended(
                    || Ok(()),
                    || {
                        relay().on_run_ended(&ended);
                        Ok(())
                    },
                    vec![(
                        "room tasks",
                        Box::new(|| {
                            crate::rooms::on_run_ended(&memory_store, &memory_id);
                            Ok(())
                        }),
                    )],
                );
            } else {
                // A side question releases the same pool slot as any turn.
                // Only the slot is news to relay and rooms: its mission,
                // owner and private reply must not be handed to either.
                run_end.ended(
                    || Ok(()),
                    || {
                        relay().on_slot_released();
                        Ok(())
                    },
                    vec![(
                        "room tasks",
                        Box::new(|| {
                            crate::rooms::on_slot_released(&memory_store);
                            Ok(())
                        }),
                    )],
                );
            }
            // After the relay's and rooms' own endings, before Scout's (main/index.ts run-end steps).
            crate::approval_record_note::on_run_ended(&memory_store, &memory_id);
            if !is_panel {
                crate::scout::host::on_run_ended(&memory_store, &memory_id);
                // Last of the hosts' steps: the queued message belongs to a conversation.
                if !switching { crate::app_queue::on_run_ended(&memory_id); }
            }
            #[cfg(any(test, feature = "test-hooks"))]
            {
                let hold = crate::invariants::lock(&hooks::BEFORE_CARRY_ON).take();
                if let Some(hold) = hold {
                    hold(&memory_id);
                }
            }
            if is_panel {
                // The final reply goes only to the panel which asked.
                drop(unsaid);
            } else {
                settle_end_before_chat(unsaid, || {
                    if person_sent && !switching && !panicked {
                        carry_on_without_asking(&memory_store, &memory_id);
                    }
                });
            }
            if let Some(checked_turn) = checked_turn {
                if let Some(result) = check_result {
                    run_check_fix(
                        &memory_store,
                        &checked_turn,
                        crate::edit_check::CheckFixResultOrNoEdits::Result(result),
                        &check_teammate,
                        &memory_folder,
                        check_mode,
                        &check_runtime,
                        check_model.as_deref(),
                        check_effort.as_deref(),
                        check_account.as_deref(),
                    );
                } else if check_started_by_kind.as_deref() == Some("check-fix")
                    && edited == Some(false)
                {
                    run_check_fix(
                        &memory_store,
                        &checked_turn,
                        crate::edit_check::CheckFixResultOrNoEdits::NoEdits,
                        &check_teammate,
                        &memory_folder,
                        check_mode,
                        &check_runtime,
                        check_model.as_deref(),
                        check_effort.as_deref(),
                        check_account.as_deref(),
                    );
                }
            }
        })
        .map_err(|e| format!("Could not start the turn: {e}"))?;
    // The receipt's `peerDeliveryFailed`, said beside the turn as Electron's window says it (App.tsx peerNotices).
    if let Some(turn) = unreadable_workroom_of {
        push_relay_notice(&turn, WORKROOM_UNREADABLE, "warning");
    }
    if let Some(issue_store) = issue_store {
        // main/index.ts:10283–10290 remembers an issue only for a successful start
        // response, using the new run id rather than the conversation's anchor.
        let _ = crate::github_issues::remember_admitted(&issue_store, &id, origin.issue.as_ref(), previous.as_deref());
    }
    if let Some(ticket) = handoff {
        ticket.successor = Some(id.clone());
    }
    Ok(Started {
        conversation_id: anchor,
        mode: mode.as_str().into(),
        turn: Some(id),
    })
}

/// How a failing check is sent back: where, how and on what the checked turn ran, its account too, whatever the
/// teammate is set to.
fn check_fix_origin(started_by: Value, mode: Mode, folder: &Path, runtime: &str, account: Option<&str>) -> Origin {
    Origin {
        mode: Some(mode),
        folder: Some(folder.to_path_buf()),
        started_by: Some(started_by),
        runtime: Some(runtime.to_owned()),
        account: Some(account.map(str::to_owned)),
        ..Default::default()
    }
}

#[allow(clippy::too_many_arguments)]
fn run_check_fix(
    store: &Store,
    turn: &crate::edit_check::CheckedTurn,
    result: crate::edit_check::CheckFixResultOrNoEdits,
    teammate: &Teammate,
    folder: &Path,
    mode: Mode,
    runtime: &str,
    model: Option<&str>,
    effort: Option<&str>,
    account: Option<&str>,
) {
    check_fix().on_checked(
        turn,
        result,
        |ws| crate::edit_check::most_fixes_for(store, ws),
        |t| {
            owns(&t.mission_id)
                || real_tip(&t.mission_id).ok().as_deref() != Some(t.mission_id.as_str())
        },
        |_| {
            if teammate.name.trim().is_empty() {
                "the teammate".into()
            } else {
                teammate.name.clone()
            }
        },
        |req| {
            let mut tm = teammate.clone();
            tm.runtime = Some(runtime.to_owned());
            tm.model = model.map(str::to_owned);
            let job = Send {
                teammate: tm,
                prompt: req.prompt,
                conversation: Some(req.follow_up_of),
                model: model.map(str::to_owned),
                effort: effort.map(str::to_owned),
            };
            let origin = check_fix_origin(req.started_by.to_json(), mode, folder, runtime, account);
            match crate::engine_api::api().send(job, origin) {
                Ok(started) => {
                    let tip = real_tip(&started.conversation_id)
                        .unwrap_or(started.conversation_id);
                    crate::edit_check::FixStartOutcome::Ok { mission_id: tip }
                }
                Err(message) => {
                    if message.contains("already running") {
                        crate::edit_check::FixStartOutcome::Busy
                    } else {
                        crate::edit_check::FixStartOutcome::Error { message }
                    }
                }
            }
        },
        |mission_id, message, level| {
            if let Ok(path) = store.write_path(mission_id) {
                let _ = crate::ledger_write::append_note_with_level(
                    &path,
                    level,
                    "host.check_fix",
                    message,
                );
            }
        },
    );
}

/// One short read-only panel run, using the SAME admission and ledger
/// as messages (Electron main/index.ts:3465–3554). A panel is not a
/// teammate conversation; it has its own slot, and spends like unowned
/// work. Blocks only the engine's request worker.
pub fn run_recorded_panel(mission: &str, folder: &Path, prompt: &str, kind: &str) -> Result<String, String> {
    if !matches!(kind, "commit-draft" | "walkthrough") || !ledger::safe_id(mission) {
        return Err("That conversation is not in the record.".into());
    }
    let store = store().ok_or("Native data folder could not be determined.")?;
    let recorded = crate::desk_actions::recorded(&store, mission)
        .map_err(|_| "That conversation is not in the record.")?;
    let route = recorded_turn_route(&recorded).ok_or("That conversation is not in the record.")?;
    let mut teammate = nobody(Some(route.runtime), route.model);
    teammate.account = route.account;
    run_panel(&teammate, folder, prompt, kind, mission, route.effort)
}

/// Kept for core tooling and its stand-ins. The app supplies its actual
/// recorded turn through run_recorded_panel instead.
pub fn run_once(teammate: &Teammate, folder: &Path, prompt: &str) -> Result<String, String> {
    run_panel(teammate, folder, prompt, "panel-once", &teammate.id, None)
}

fn run_panel(teammate: &Teammate, folder: &Path, prompt: &str, kind: &str, of: &str,
    effort: Option<String>) -> Result<String, String> {
    let store = store().ok_or("Native data folder could not be determined.")?;
    let runtime = teammate.runtime.clone().unwrap_or_else(|| "codex".into());
    let model = teammate.model.clone().filter(|m| !m.is_empty() && m != "account-default");
    let slot = format!("{kind}:{of}");
    let started = send_inner_with_place(Send {
        teammate: nobody(Some(runtime.clone()), model.clone()),
        conversation: None, prompt: prompt.to_owned(), model, effort,
    }, Origin {
        mode: Some(Mode::Ask), runtime: Some(runtime), account: Some(teammate.account.clone()),
        folder: Some(folder.to_owned()), slot: Some(SlotOrigin { key: slot, cwd: Some(folder.to_owned()), ..Default::default() }),
        started_by: Some(json!({"kind":kind})), ..Default::default()
    }, None, None, None, true).map_err(|why| {
        if why == "A turn is already running in this conversation." {
            if kind == "walkthrough" {"It is being walked through already.".into()} else {"A message is being written already.".into()}
        } else { why }
    })?;
    let id = started.turn.ok_or("The panel run's start was not confirmed.")?;
    // Electron waits at most 180 seconds for a draft, 240 for a
    // walkthrough, then stops the exact run, never tries a second one.
    let timeout = if kind == "walkthrough" { 240 } else { 180 };
    let timed_out = Arc::new(AtomicBool::new(false));
    let done = TurnDeadline::new();
    let watcher = {
        let (flag, done) = (timed_out.clone(), done.clone());
        std::thread::spawn(move || done.wait_and_flag(Duration::from_secs(timeout), &flag))
    };
    while owns(&id) && !timed_out.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(100));
    }
    done.finish();
    let _ = watcher.join();
    if timed_out.load(Ordering::Relaxed) && owns(&id) {
        let _ = stop_mission(&id);
        return Err(if kind == "walkthrough" {"It took too long."} else {"It took too long to write."}.into());
    }
    let recorded = crate::desk_actions::recorded(&store, &id)
        .map_err(|_| "It did not answer.")?;
    if !crate::panel_runs::is_hidden(recorded["startedBy"]["kind"].as_str()) {
        return Err("The panel run could not be read.".into());
    }
    let records = turn_records(&id).ok_or("It did not answer.")?;
    crate::carry_on::latest_final(&records.events).filter(|t| !t.trim().is_empty())
        .ok_or_else(|| "It did not answer.".to_owned())
}

/// Wakes a `run_once` timeout watcher as soon as the turn finishes instead of polling every 200 ms.
#[derive(Default)]
struct TurnDeadline {
    done: Mutex<bool>,
    wake: std::sync::Condvar,
    #[cfg(test)]
    wakes: std::sync::atomic::AtomicUsize,
}

impl TurnDeadline {
    fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    fn finish(&self) {
        *crate::invariants::lock(&self.done) = true;
        self.wake.notify_all();
    }

    fn wait_and_flag(&self, timeout: Duration, flag: &AtomicBool) {
        let deadline = Instant::now() + timeout;
        let mut done = crate::invariants::lock(&self.done);
        while !*done {
            let Some(rem) = deadline.checked_duration_since(Instant::now()) else {
                break;
            };
            if rem.is_zero() {
                break;
            }
            #[cfg(test)]
            self.wakes.fetch_add(1, Ordering::SeqCst);
            let (guard, _) = self.wake.wait_timeout(done, rem).unwrap_or_else(|e| e.into_inner());
            done = guard;
        }
        if !*done {
            flag.store(true, Ordering::Relaxed);
        }
    }
}

fn terminal(kind: &str) -> bool {
    matches!(kind, "run.completed" | "run.failed" | "run.cancelled")
}

/// codex-mission.ts:3243's words for a run stopped before its launch.
const STOPPED_BEFORE_LAUNCH: &str = "The Codex mission was stopped before launch.";
/// codex-mission.ts:2546: a Cursor turn in Ask or Plan refused beside a live Edit run holding connector rules (0.825).
const CURSOR_CONNECTORS_HELD: &str = "A Cursor teammate in Edit is working in this folder, and until its turn ends Cursor lets any turn here use your connectors. Your message has not been sent; send it again when that turn ends.";

/// opencode-git-reads.ts writeOpenCodeGitReads: the file in OpenCode's `instructions` that tells a read-only run about
/// Locust's git tool, in the data folder. None when it could not be written: the run then goes without the tool and is
/// told in its prompt that its shell is off.
fn opencode_git_tool_file(store: &Store) -> Option<String> {
    let file = store.root().join("opencode-git-tool.md");
    std::fs::write(&file, format!("{}\n", crate::briefing::OPENCODE_GIT_TOOL_RULE)).ok()?;
    Some(file.to_string_lossy().into_owned())
}

fn record_failure(writer: &mut LedgerWriter, cancelled: bool, error: &io::Error) {
    let event = Normalizer::default().finish(cancelled, &error.to_string());
    // codex-mission.ts:3516-3526 and 879-891: a failure that cannot itself be recorded is said beside the turn, in
    // ledgerFailure.ts's words, as a record refused mid-run is.
    if let Err(refused) = writer.append(&event.kind, json!(event.payload), event.thread.as_deref()) {
        push_ledger_failure(&writer.mission, &format!("{refused}."));
    }
}

/// Every card answered is written to the turn's ledger; an answer the ledger refused is remembered, to be written (or
/// said) when the run ends (approval-record-note.ts, `unwrittenAnswers.remember` in main/index.ts recordAnswer).
fn flush_approvals(writer: &mut LedgerWriter, channel: &Channel, mission_id: &str) {
    write_approvals(writer, mission_id, channel.take_recorded_for(mission_id));
}

/// Electron records every admitted answer in answerApproval (main/index.ts:2467-2470, 2499-2527).
/// Our runtime writes those answers in order, but the last flush can race with a person answering a still-waiting
/// card. Close admission first (release and decide use the same lock), then write all accepted answers still owed.
/// A refused write takes the existing unwritten-answers run-end path. No channel lock is held across disk writes.
fn release_and_flush_approvals(writer: &mut LedgerWriter, channel: &Channel, mission_id: &str) {
    channel.release(mission_id);
    #[cfg(test)]
    approval_order_tests::after_closing_approval_admission();
    flush_approvals(writer, channel, mission_id);
}

/// An approval flush in a run that streams (streamed-event-batches.ts): the text that came before the cards is written
/// first, so their records stand after it. `drive_runtime` takes what the runtime already holds into `text` first.
fn flush_approvals_after_text(
    ledger: &RunLedger,
    disk: &mut LedgerDisk,
    mission_id: &str,
    text: &mut crate::long_answer_batch::StreamBatcher,
    recorded: Vec<crate::approval::Recorded>,
) -> io::Result<()> {
    if recorded.is_empty() {
        return Ok(());
    }
    let flushed = text.flush_on(disk);
    write_approvals(&mut ledger.writer(), mission_id, recorded);
    flushed
}

/// The run's ledger writer, shared by the run loop and its write in flight: the loop writes through it only once
/// nothing is on the disk.
struct RunLedger<'w>(Mutex<&'w mut LedgerWriter>);

impl<'w> RunLedger<'w> {
    fn writer(&self) -> std::sync::MutexGuard<'_, &'w mut LedgerWriter> {
        crate::invariants::lock(&self.0)
    }
}

/// The run's one write in flight (streamed-event-batches.ts `writer`): a thread of the run's own writes each batch it
/// is handed, as one append, while the run loop reads on.
struct LedgerDisk {
    to: std::sync::mpsc::Sender<Vec<crate::runtime::Event>>,
    back: std::sync::mpsc::Receiver<io::Result<()>>,
}

impl crate::long_answer_batch::Disk for LedgerDisk {
    fn begin(&mut self, batch: Vec<crate::runtime::Event>) {
        // A writer that is gone answers the next look with its failure.
        let _ = self.to.send(batch);
    }
    fn landed(&mut self, wait: bool) -> Option<io::Result<()>> {
        let gone = || io::Error::other("Mission ledger is unavailable");
        if wait {
            return Some(self.back.recv().unwrap_or_else(|_| Err(gone())));
        }
        match self.back.try_recv() {
            Ok(written) => Some(written),
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Err(gone())),
        }
    }
}

/// A streamed batch, in one write, on disk before the window can read it (long_answer_batch.rs).
fn write_text(writer: &mut LedgerWriter, batch: Vec<crate::runtime::Event>) -> io::Result<()> {
    crate::long_answer_batch::persist_event_updates(writer, &batch, |_| Ok(()), |_| {})
}

fn write_approvals(writer: &mut LedgerWriter, mission_id: &str, recorded: Vec<crate::approval::Recorded>) {
    for recorded in recorded {
        let approval = recorded.to_json();
        let written = match crate::approval_record_note::refused_for_test() {
            Some(why) => Err(why),
            None => writer.append_approval(&approval).map_err(|e| e.to_string()),
        };
        if let Err(why) = written {
            crate::invariants::lock(&crate::approval_record_note::UNWRITTEN).remember(mission_id, approval, &why);
        }
    }
}

/// mid_turn.rs: each message offered to the running turn is handed over, and recorded where it was given once taken.
/// Returns the callers to answer, yes or no, once the records are written. A message the runtime asked about and heard
/// nothing back on in time may still be taken, so its caller is never told no (which would queue it as well): its
/// receipt says so, and it is let go unanswered (`None`) once that is written, so the caller hears unknown and finds the
/// receipt (`mid_turn::steer_message`, the door's send_message; review 13 Dec, E1).
fn give_offered(
    runtime: &mut dyn Runtime,
    offered: Vec<crate::mid_turn::Offered>,
    records: &mut Vec<crate::runtime::Event>,
) -> Vec<(crate::mid_turn::Offered, Option<bool>)> {
    use crate::mid_turn::{steered_payload, unconfirmed_payload};
    use crate::runtime::Steer;
    let mut answers = Vec::new();
    for one in offered {
        let (payload, taken) = match runtime.steer_outcome(&one.text) {
            Steer::Taken => (Some(steered_payload(&one.text, &one.from, &one.message_id)), Some(true)),
            Steer::Refused => (None, Some(false)),
            Steer::Unanswered => (Some(unconfirmed_payload(&one.text, &one.from, &one.message_id)), None),
        };
        if let Some(payload) = payload {
            records.push(crate::runtime::Event { kind: "adapter.diagnostic".into(), payload, thread: None });
        }
        answers.push((one, taken));
    }
    answers
}

/// index.ts `onDeniedSaying`: a denial the person explained reaches the run as its next input, in their words; a run
/// that cannot take one just then is said so. Codex's app-server steers its own (runtime::codex).
fn pass_on_denials(runtime: &mut dyn Runtime, channel: &Channel, mission_id: &str) {
    for denied in channel.take_denied_saying_for_mission(mission_id) {
        if !runtime.steer(&format!("I declined that. {}", denied.reason)) {
            push_relay_notice(
                mission_id,
                "Your reason was not passed on: the run could not take a message just then. Say it in your next message.",
                "warning",
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_turn(
    mut writer: LedgerWriter,
    mut command: Command,
    turn: Turn,
    flag: Arc<AtomicBool>,
    registered: Registered,
    runtime_name: String,
    channel: std::sync::Arc<Channel>,
    _bridge: Option<crate::runtime::permission_bridge::Bridge>,
    store: Store,
    fork: bool,
    sealed: bool,
    codex_home: Option<PathBuf>,
    slash: Option<String>,
    plan_fallback: Option<String>,
) {
    let mut registered = Some(registered);
    let mission_id = turn.mission_id.clone();
    let finish = |writer: &mut LedgerWriter,
                  registered: &mut Option<Registered>,
                  channel: &Channel,
                  mission_id: &str| {
        release_and_flush_approvals(writer, channel, mission_id);
        drop(registered.take());
    };
    // codex-mission.ts:3192-3208 and 3243: a run stopped before its runtime is launched (while the folder was read,
    // or as the window closed) is not launched, and its record says so.
    if flag.load(Ordering::Relaxed) {
        record_failure(&mut writer, true, &io::Error::other(STOPPED_BEFORE_LAUNCH));
        return finish(&mut writer, &mut registered, &channel, &mission_id);
    }
    if runtime_name == "acp" {
        let chosen = match crate::runtime::acp_modes::checked_choice_for_launch("acp") {
            Ok(chosen) => chosen,
            Err(why) => {
                record_failure(&mut writer, false, &io::Error::other(why));
                return finish(&mut writer, &mut registered, &channel, &mission_id);
            }
        };
        let mut runtime = match crate::runtime::acp::Acp::spawn(&mut command) {
            Ok(r) => r.with_cancel(flag.clone()).with_agent_choice(chosen),
            Err(e) => {
                record_failure(&mut writer, false, &e);
                return finish(&mut writer, &mut registered, &channel, &mission_id);
            }
        };
        let started = runtime.start(&turn);
        // A genuine session offering supersedes the old one even when the
        // chosen mode is refused. A startup failure before that answer does
        // not replace a chosen read-only mode with the agent's default.
        if let Some(modes) = runtime.observed_modes() {
            crate::runtime::acp_modes::remember_offered("acp", modes);
        }
        if let Err(e) = started {
            record_failure(&mut writer, flag.load(Ordering::Relaxed), &e);
            return finish(&mut writer, &mut registered, &channel, &mission_id);
        }
        drive_runtime(
            &mut runtime,
            &mut writer,
            &flag,
            &mut registered,
            &channel,
            &mission_id,
            &store,
        );
        return;
    }
    if runtime_name == "opencode" {
        let mut runtime = match OpenCode::spawn(&mut command) {
            Ok(r) => r.with_cancel(flag.clone()).with_fork(fork).with_command(slash.clone()).with_plan_fallback(plan_fallback.clone()),
            Err(e) => {
                record_failure(&mut writer, false, &e);
                return finish(&mut writer, &mut registered, &channel, &mission_id);
            }
        };
        if let Err(e) = runtime.start(&turn) {
            record_failure(&mut writer, flag.load(Ordering::Relaxed), &e);
            return finish(&mut writer, &mut registered, &channel, &mission_id);
        }
        drive_runtime(
            &mut runtime,
            &mut writer,
            &flag,
            &mut registered,
            &channel,
            &mission_id,
            &store,
        );
        return;
    }
    if runtime_name == "kilo" {
        let mut runtime = match Kilo::spawn(&mut command) {
            Ok(r) => r.with_cancel(flag.clone()),
            Err(e) => {
                record_failure(&mut writer, false, &e);
                return finish(&mut writer, &mut registered, &channel, &mission_id);
            }
        };
        if let Err(e) = runtime.start(&turn) {
            record_failure(&mut writer, flag.load(Ordering::Relaxed), &e);
            return finish(&mut writer, &mut registered, &channel, &mission_id);
        }
        drive_runtime(
            &mut runtime,
            &mut writer,
            &flag,
            &mut registered,
            &channel,
            &mission_id,
            &store,
        );
        return;
    }
    if runtime_name == "claude" {
        let mut runtime = match Claude::launch(&mut command, &flag) {
            Ok(r) => r,
            Err(e) => {
                record_failure(&mut writer, flag.load(Ordering::Relaxed), &e);
                return finish(&mut writer, &mut registered, &channel, &mission_id);
            }
        };
        if let Err(e) = runtime.start(&turn) {
            let cancelled = flag.load(Ordering::Relaxed);
            if cancelled {
                let _ = runtime.stop();
            }
            record_failure(&mut writer, cancelled, &e);
            return finish(&mut writer, &mut registered, &channel, &mission_id);
        }
        drive_runtime(
            &mut runtime,
            &mut writer,
            &flag,
            &mut registered,
            &channel,
            &mission_id,
            &store,
        );
        return;
    }
    if runtime_name == "cursor" {
        let mut runtime = match Cursor::spawn(&mut command) {
            Ok(r) => r.with_cancel(flag.clone()),
            Err(e) => {
                record_failure(&mut writer, false, &e);
                return finish(&mut writer, &mut registered, &channel, &mission_id);
            }
        };
        if let Err(e) = runtime.start(&turn) {
            let cancelled = flag.load(Ordering::Relaxed);
            if cancelled {
                let _ = runtime.stop();
            }
            record_failure(&mut writer, cancelled, &e);
            return finish(&mut writer, &mut registered, &channel, &mission_id);
        }
        // A read Cursor is refused is explained where it happens (`explainADeniedRead`): its tools say only
        // "permission denied", and the rule in `.cursorignore` that hides the folder is named beside the failure.
        let mut explained = crate::cursor_ignore::ExplainsDeniedReads::new(&mut runtime, &turn.folder, crate::home_folder::path());
        drive_runtime(
            &mut explained,
            &mut writer,
            &flag,
            &mut registered,
            &channel,
            &mission_id,
            &store,
        );
        return;
    }
    if runtime_name == "copilot" {
        let mut runtime = match Copilot::spawn(&mut command) {
            Ok(r) => r.with_cancel(flag.clone()),
            Err(e) => {
                record_failure(&mut writer, false, &e);
                return finish(&mut writer, &mut registered, &channel, &mission_id);
            }
        };
        if let Err(e) = runtime.start(&turn) {
            let cancelled = flag.load(Ordering::Relaxed);
            if cancelled {
                let _ = runtime.stop();
            }
            record_failure(&mut writer, cancelled, &e);
            return finish(&mut writer, &mut registered, &channel, &mission_id);
        }
        drive_runtime(
            &mut runtime,
            &mut writer,
            &flag,
            &mut registered,
            &channel,
            &mission_id,
            &store,
        );
        return;
    }
    if runtime_name == "antigravity" {
        let mut runtime = match Antigravity::spawn(&mut command) {
            Ok(r) => r.with_cancel(flag.clone()),
            Err(e) => {
                record_failure(&mut writer, false, &e);
                return finish(&mut writer, &mut registered, &channel, &mission_id);
            }
        };
        if let Err(e) = runtime.start(&turn) {
            let cancelled = flag.load(Ordering::Relaxed);
            if cancelled {
                let _ = runtime.stop();
            }
            record_failure(&mut writer, cancelled, &e);
            return finish(&mut writer, &mut registered, &channel, &mission_id);
        }
        drive_runtime(
            &mut runtime,
            &mut writer,
            &flag,
            &mut registered,
            &channel,
            &mission_id,
            &store,
        );
        return;
    }
    if runtime_name == "apple" {
        let mut runtime = match crate::runtime::apple::Apple::spawn(&mut command) {
            Ok(r) => r.with_cancel(flag.clone()),
            Err(e) => {
                record_failure(&mut writer, false, &e);
                return finish(&mut writer, &mut registered, &channel, &mission_id);
            }
        };
        if let Err(e) = runtime.start(&turn) {
            let cancelled = flag.load(Ordering::Relaxed);
            if cancelled {
                let _ = runtime.stop();
            }
            record_failure(&mut writer, cancelled, &e);
            return finish(&mut writer, &mut registered, &channel, &mission_id);
        }
        drive_runtime(&mut runtime, &mut writer, &flag, &mut registered, &channel, &mission_id, &store);
        return;
    }
    if runtime_name == "muse" {
        #[cfg(any(test, feature = "test-hooks"))]
        let using_hook = crate::invariants::lock(&hooks::STATE).1.is_some();
        #[cfg(not(any(test, feature = "test-hooks")))]
        let using_hook = false;
        let prompt_file = if using_hook {
            None
        } else {
            match crate::runtime::muse::prepare_prompt_file(&mut command, &turn.prompt, &store) {
                Ok(p) => Some(p),
                Err(e) => {
                    record_failure(&mut writer, false, &e);
                    return finish(&mut writer, &mut registered, &channel, &mission_id);
                }
            }
        };
        let mut runtime = match Muse::spawn_with_prompt_file(&mut command, prompt_file) {
            Ok(r) => r.with_cancel(flag.clone()),
            Err(e) => {
                record_failure(&mut writer, false, &e);
                return finish(&mut writer, &mut registered, &channel, &mission_id);
            }
        };
        if let Err(e) = runtime.start(&turn) {
            let cancelled = flag.load(Ordering::Relaxed);
            if cancelled {
                let _ = runtime.stop();
            }
            record_failure(&mut writer, cancelled, &e);
            return finish(&mut writer, &mut registered, &channel, &mission_id);
        }
        drive_runtime(
            &mut runtime,
            &mut writer,
            &flag,
            &mut registered,
            &channel,
            &mission_id,
            &store,
        );
        return;
    }
    // No teammate ends the person's browser, Codex too (0.720): the guard as a hook in this thread's config.
    let guard = crate::command_guard::codex_config_for_home(&turn.folder, codex_home.as_deref());
    let mut runtime = match Codex::spawn(&mut command) {
        Ok(r) => r
            .with_cancel(flag.clone())
            .with_thread_config(guard)
            .with_fork(fork)
            .with_sealed(sealed)
            .with_command(slash.clone())
            .with_name(crate::conversation_names::for_agent(&store, &mission_id, turn_header))
            .with_plan_fallback(plan_fallback),
        Err(e) => {
            record_failure(&mut writer, false, &e);
            return finish(&mut writer, &mut registered, &channel, &mission_id);
        }
    };
    if let Err(e) = runtime.start(&turn) {
        let cancelled = flag.load(Ordering::Relaxed);
        if cancelled {
            let _ = runtime.stop();
        }
        let failure = runtime.start_failure(cancelled, &e);
        let _ = writer.append(&failure.kind, failure.payload, failure.thread.as_deref());
        return finish(&mut writer, &mut registered, &channel, &mission_id);
    }
    drive_runtime(
        &mut runtime,
        &mut writer,
        &flag,
        &mut registered,
        &channel,
        &mission_id,
        &store,
    );
}

fn drive_runtime(
    runtime: &mut dyn Runtime,
    writer: &mut LedgerWriter,
    flag: &Arc<AtomicBool>,
    registered: &mut Option<Registered>,
    channel: &Channel,
    mission_id: &str,
    store: &Store,
) {
    let pipe = Pipe { max_waiting: MAX_WAITING_EVENTS, before_append: &|_| {} };
    drive_runtime_with(runtime, writer, flag, registered, channel, mission_id, store, pipe);
}

/// How many events may wait for the disk before the run loop stops reading (codex-mission.ts:436-442,
/// `MAX_WAITING_EVENTS`): past it the loop waits for the append in flight, and the runtime's records back up into its
/// own bounded queue, as they always did.
pub(crate) const MAX_WAITING_EVENTS: usize = 1_000;

/// How the run loop's writes go: how many events may wait for the disk (codex-mission.ts `maxWaitingEvents`, which
/// Electron's tests lower), and what sees each append just before it is written (where a test holds one, as Electron's
/// fake ledger does).
pub(crate) struct Pipe<'a> {
    pub(crate) max_waiting: usize,
    pub(crate) before_append: &'a (dyn Fn(&[crate::runtime::Event]) + Sync),
}

#[allow(clippy::too_many_arguments)]
fn drive_runtime_with(
    runtime: &mut dyn Runtime,
    writer: &mut LedgerWriter,
    flag: &Arc<AtomicBool>,
    registered: &mut Option<Registered>,
    channel: &Channel,
    mission_id: &str,
    store: &Store,
    pipe: Pipe,
) {
    let _ = drive_runtime_controlled(runtime, writer, flag, registered, channel, mission_id, store, pipe, None);
}

/// Cloud runs distinguish an orderly disconnect from the person's Stop.
/// A normalized terminal alone cannot settle the remote copy: the driver
/// must also confirm that its own raw provider turn ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DriveEnd { DurableTerminal, Unknown, Detached }

#[allow(clippy::too_many_arguments)]
fn drive_runtime_controlled(
    runtime: &mut dyn Runtime,
    writer: &mut LedgerWriter,
    flag: &Arc<AtomicBool>,
    registered: &mut Option<Registered>,
    channel: &Channel,
    mission_id: &str,
    store: &Store,
    pipe: Pipe,
    closing: Option<&AtomicBool>,
) -> DriveEnd {
    let ledger = RunLedger(Mutex::new(writer));
    std::thread::scope(|scope| {
        let (to, batches) = std::sync::mpsc::channel::<Vec<crate::runtime::Event>>();
        let (landed, back) = std::sync::mpsc::channel();
        let ledger = &ledger;
        let before_append = pipe.before_append;
        scope.spawn(move || {
            for batch in batches {
                before_append(&batch);
                let written = write_text(&mut ledger.writer(), batch);
                if landed.send(written).is_err() {
                    break;
                }
            }
        });
        let mut disk = LedgerDisk { to, back };
        drive_loop(runtime, ledger, &mut disk, flag, registered, channel, mission_id, store, pipe.max_waiting, closing)
    })
}

/// The run loop (codex-mission.ts `consume`): reads the runtime's events, and writes them through `disk`, one append in
/// flight while it reads on, waiting for the disk only when `max_waiting` events wait for it.
#[allow(clippy::too_many_arguments)]
fn drive_loop(
    runtime: &mut dyn Runtime,
    ledger: &RunLedger,
    disk: &mut LedgerDisk,
    flag: &Arc<AtomicBool>,
    registered: &mut Option<Registered>,
    channel: &Channel,
    mission_id: &str,
    store: &Store,
    max_waiting: usize,
    closing: Option<&AtomicBool>,
) -> DriveEnd {
    if runtime.can_steer() {
        crate::invariants::lock(&STEER_CAPABLE)
            .get_or_insert_with(std::collections::HashSet::new)
            .insert(mission_id.to_owned());
    }
    // A person's or an app's message mid-turn (mid_turn.rs): only where it reaches the running turn.
    crate::mid_turn::run_began(mission_id, runtime.steers_mid_turn());
    let finish_steer = || {
        if let Some(capable) = crate::invariants::lock(&STEER_CAPABLE).as_mut() {
            capable.remove(mission_id);
        }
        if let Some(queues) = crate::invariants::lock(&STEER_QUEUES).as_mut() {
            queues.remove(mission_id);
        }
        crate::mid_turn::run_ended(mission_id);
    };
    let mut stopped = false;
    // Text is held up to 50 ms and written in one go; anything else is written at once, ahead of itself, or with the
    // next append if one is on the disk.
    let mut text = crate::long_answer_batch::StreamBatcher::default();
    // Cards answered and not yet written: each waits until the runtime holds nothing the agent said before it.
    let mut held: Vec<crate::approval::Recorded> = Vec::new();
    // The last pass, with an append on the disk, found nothing ready in the runtime.
    let mut quiet = false;
    loop {
        // An orderly cloud quit keeps the last known events and does not
        // send turn/interrupt or invent a provider terminal event.
        if closing.is_some_and(|closing| closing.load(Ordering::Acquire)) {
            let _ = text.flush_on(disk);
            finish_steer();
            release_and_flush_approvals(&mut ledger.writer(), channel, mission_id);
            drop(registered.take());
            return DriveEnd::Detached;
        }
        // A card is next (codex-mission.ts:2312-2315, flushBeforeApproval): what the agent said before asking is on disk
        // before the card shows, not after the window it is held for, which a card waiting on a person holds open.
        let mut late = if runtime.asks_next() {
            text.flush_on(disk)
        } else {
            text.tick_on(std::time::Instant::now(), disk)
        };
        // A card answered (streamed-event-batches.ts): its record stands after everything the agent said before asking.
        // What the runtime already holds comes first, one event a pass and without waiting for more; the cards are
        // written once it holds nothing, or ahead of the run's end, which only comes after the answer (speed-3 row 6: a
        // card answered at once was written while the words before it still waited in the runtime's queue).
        held.extend(channel.take_recorded_for(mission_id));
        // A denial's reason reaches the runtime before it is read on (index.ts `onDeniedSaying`): an agent that ends its
        // turn as soon as it hears no would otherwise be read ending before the reason was given, and take none.
        pass_on_denials(runtime, channel, mission_id);
        let mut ahead = None;
        if late.is_ok() && !held.is_empty() {
            match runtime.ready_event() {
                Ok(Some(event)) if !terminal(&event.kind) => ahead = Some(Ok(Some(event))),
                outcome => {
                    late = flush_approvals_after_text(ledger, disk, mission_id, &mut text, std::mem::take(&mut held));
                    if !matches!(outcome, Ok(None)) {
                        ahead = Some(outcome);
                    }
                }
            }
        }
        if let Err(error) = &late {
            // Tried, and said when the ledger still refuses them (approval_record_note).
            write_approvals(&mut ledger.writer(), mission_id, std::mem::take(&mut held));
            push_ledger_failure(mission_id, &format!("{error}."));
            pass_on_denials(runtime, channel, mission_id);
            finish_steer();
            release_and_flush_approvals(&mut ledger.writer(), channel, mission_id);
            drop(registered.take());
            return DriveEnd::Unknown;
        }
        pass_on_denials(runtime, channel, mission_id);
        // Closing Locust raises every turn's flag too, after `closing`: that is not the person's Stop, which ends a cloud
        // task where it runs.
        if !stopped && flag.load(Ordering::Acquire) && !closing.is_some_and(|closing| closing.load(Ordering::Acquire)) {
            stopped = true;
            let _ = runtime.stop();
        }
        let mut written = Ok(());
        if !stopped {
            let queued = crate::invariants::lock(&STEER_QUEUES)
                .as_mut()
                .and_then(|q| q.remove(mission_id));
            if let Some(msgs) = queued {
                for msg in msgs {
                    let _ = runtime.steer(&msg);
                }
            }
            // mid_turn.rs: each message handed over, recorded where it was given once taken, and answered either way.
            let (offered, notes) = crate::mid_turn::take_for(mission_id);
            let mut records: Vec<crate::runtime::Event> = notes
                .into_iter()
                .map(|payload| crate::runtime::Event { kind: "adapter.diagnostic".into(), payload, thread: None })
                .collect();
            let answers = give_offered(runtime, offered, &mut records);
            if !records.is_empty() {
                written = text.push_on(records, std::time::Instant::now(), disk);
            }
            for (one, taken) in answers {
                // None: asked and not answered in time; let go now its receipt is written, so its caller hears unknown.
                if let Some(taken) = taken {
                    one.answer(taken);
                }
            }
        }
        let event = match ahead {
            Some(event) => event,
            // While an append is on the disk the loop reads on what the runtime already holds (codex-mission.ts
            // 0.603), a pass at a time; when it holds nothing, the loop waits for the disk, not the agent, so what was
            // written lands before the run waits for more. That wait comes a pass after one that found nothing, so a
            // card answered meanwhile has had its pass first.
            None if text.busy() => {
                if quiet {
                    std::thread::sleep(Duration::from_millis(1));
                }
                let ready = runtime.ready_event();
                quiet = matches!(ready, Ok(None));
                ready
            }
            None => runtime.next_event(),
        };
        // Claude Code's own commands, announced at the start of the run, kept once outside the mission's record.
        if let Some(listed) = runtime.learned_commands() {
            crate::runtime_commands::keep_learned("claude", &listed);
        }
        match event {
            Ok(Some(event)) => {
                // A Scout refusal is visible to a reconnecting window before it is announced.
                let scout_diagnostic = (event.kind == "adapter.diagnostic"
                    && crate::scout::host::provider_refusal(&event.payload).is_some()).then(|| event.payload.clone());
                let done = terminal(&event.kind);
                let now = std::time::Instant::now();
                let written = written.and_then(|()| text.push_on(vec![event], now, disk)).and_then(|()| {
                    // The run's end, and the bound (codex-mission.ts:1233): everything waiting lands before more is read.
                    if done || scout_diagnostic.is_some() || text.pending_count() >= max_waiting { text.flush_on(disk) } else { Ok(()) }
                });
                if written.is_ok() && let Some(payload) = scout_diagnostic {
                    crate::scout::host::on_diagnostic(store, mission_id, &payload);
                }
                // A record that cannot be written stops the run (returning drops the runtime, which ends its process),
                // and the thread says so in ledgerFailure.ts's words: the run was stopped, never held.
                if let Err(error) = &written {
                    push_ledger_failure(mission_id, &format!("{error}."));
                }
                if written.is_err() || done {
                    let mut writer = ledger.writer();
                    write_approvals(&mut writer, mission_id, std::mem::take(&mut held));
                    flush_approvals(&mut writer, channel, mission_id);
                    drop(writer);
                    #[cfg(test)]
                    approval_order_tests::after_terminal_approval_flush();
                    pass_on_denials(runtime, channel, mission_id);
                    finish_steer();
                    release_and_flush_approvals(&mut ledger.writer(), channel, mission_id);
                    drop(registered.take());
                    return if done && written.is_ok() { DriveEnd::DurableTerminal } else { DriveEnd::Unknown };
                }
            }
            Ok(None) => {
                if let Err(error) = written.and_then(|()| text.settle(disk, false)) {
                    push_ledger_failure(mission_id, &format!("{error}."));
                    let mut writer = ledger.writer();
                    write_approvals(&mut writer, mission_id, std::mem::take(&mut held));
                    flush_approvals(&mut writer, channel, mission_id);
                    drop(writer);
                    pass_on_denials(runtime, channel, mission_id);
                    finish_steer();
                    release_and_flush_approvals(&mut ledger.writer(), channel, mission_id);
                    drop(registered.take());
                    return DriveEnd::Unknown;
                }
            }
            Err(e) => {
                let _ = text.flush_on(disk);
                let mut writer = ledger.writer();
                record_failure(&mut writer, stopped, &e);
                flush_approvals(&mut writer, channel, mission_id);
                drop(writer);
                pass_on_denials(runtime, channel, mission_id);
                finish_steer();
                release_and_flush_approvals(&mut ledger.writer(), channel, mission_id);
                drop(registered.take());
                return DriveEnd::Unknown;
            }
        }
    }
}

/// Path to the persisted Claude Code background runs file inside the native data folder.
pub fn background_runs_path(store: &Store) -> PathBuf {
    store.root().join("claude-background.json")
}

/// Host adapter connecting `claude_background::BackgroundRuns` to Locust's native store,
/// Claude CLI runner, and terminal catch-up. Cloned for the window's `claude agents` thread (O52).
#[derive(Clone)]
pub struct NativeBackgroundHost {
    store: Store,
    program: Option<String>,
    prefix_args: Vec<String>,
    extra_env: Vec<(String, String)>,
    /// Which run each turn was given to since this began, whether or not the list of runs could be saved.
    given: Arc<Mutex<HashMap<String, (String, Option<String>)>>>,
}

impl NativeBackgroundHost {
    /// Where Claude Code kept the record of a run on this account: the home it was started with.
    fn claude_home(&self, account: Option<&str>) -> Result<PathBuf, String> {
        if let Some(account) = account {
            let home = accounts_for(&self.store).home_for(account);
            if !crate::agent_accounts::is_account_id(account) || !home.is_dir() {
                return Err("The account used by this run was removed. Its record was not read from another account.".into());
            }
            return Ok(home);
        }
        if let Some((_, home)) = self.extra_env.iter().find(|(key, _)| key == "CLAUDE_CONFIG_DIR") {
            return Ok(PathBuf::from(home));
        }
        // A stand-in for Claude Code keeps nothing in the person's own home.
        if self.program.is_some() {
            return Ok(self.store.root().to_path_buf());
        }
        crate::session_import::SessionPlaces::from_env()
            .map(|places| places.claude_home)
            .ok_or_else(|| "Claude Code's record could not be found on this computer.".to_owned())
    }

    #[cfg(test)]
    pub(crate) fn forget_given(&self) {
        crate::invariants::lock(&self.given).clear();
    }

    /// One look for a run that continues a conversation; None when its turn is not in the record yet.
    fn continued(
        &self, run: &crate::claude_background::BackgroundRun, conversation: &str, reader: &crate::runtime_terminal::TranscriptReader,
    ) -> Result<Option<String>, String> {
        let own = run.session_id.as_deref();
        let route = format!("claude-account:{}", run.account.as_deref().unwrap_or("default"));
        let facts = crate::runtime_terminal::CatchUpFacts { store: &self.store, live: running_ids(), reader };
        let caught = crate::runtime_terminal::catch_up_session(conversation, &facts, own, Some(&route))?;
        if caught.imported > 0 {
            return Ok(Some(caught.latest));
        }
        // The window's own look at the terminal may have brought it in first: then it is the conversation's newest turn.
        let tip = real_tip(conversation)?;
        let (meta, rows) = crate::runtime_terminal::mission(&tip)?;
        let at = |said: &str| chrono::DateTime::parse_from_rfc3339(said).ok();
        let since = at(&run.started_at).map(|started| started - chrono::Duration::seconds(60));
        let start_of = |said: &str| said.trim().chars().take(200).collect::<String>();
        let this = meta["startedBy"]["kind"] == "terminal"
            && own.is_none_or(|own| crate::runtime_terminal::session(&rows).as_deref() == Some(own))
            && meta["createdAt"].as_str().and_then(at).is_some_and(|made| since.is_some_and(|since| made >= since))
            && meta["prompt"].as_str().is_some_and(|prompt| start_of(prompt) == start_of(&run.prompt))
            // The same words asked twice in a minute: that answer is the first one's.
            && crate::invariants::lock(&self.given).get(&tip).is_none_or(|(id, account)| *id == run.id && *account == run.account)
            && !crate::claude_background::brought_in_by_another(&background_runs_path(&self.store), run, &tip);
        Ok(this.then_some(tip))
    }

    /// One look for a run that began a conversation of its own: its whole session becomes one, its teammate's.
    fn begun(&self, run: &crate::claude_background::BackgroundRun, session: &str, claude_home: &Path) -> Result<String, String> {
        use crate::session_import::{ImportRuntime, ImportableSession, SessionPlaces, import_session_on};
        // Only Claude Code's home is looked in for a Claude session.
        let places = SessionPlaces { claude_home: claude_home.to_path_buf(), codex_home: claude_home.to_path_buf(), cursor_home: None };
        let session = ImportableSession {
            runtime: ImportRuntime::Claude,
            session_id: session.to_owned(),
            title: run.prompt.chars().take(80).collect(),
            cwd: run.folder.clone(),
            folder_name: Path::new(&run.folder).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            updated_at: run.started_at.clone(),
            bytes: 0,
            open_now: false,
            folder_missing: false,
        };
        let done = import_session_on(&self.store, &places, &session, run.account.as_deref())?;
        if let Some(teammate) = &run.teammate_id {
            let _ = crate::people::assign_mission(&self.store, teammate, &done.mission_id);
        }
        Ok(done.mission_id)
    }

    fn background_command(&self, cwd: &Path, account: Option<&str>)
        -> Result<Command, crate::claude_background::ClaudeCliOutput>
    {
        let mut cmd = if let Some(ref prog) = self.program {
            let mut c = Command::new(prog);
            c.args(&self.prefix_args);
            c
        } else {
            match crate::runtime::claude::bare_command(cwd) {
                Ok(c) => c,
                Err(e) => {
                    return Err(crate::claude_background::ClaudeCliOutput {
                        code: 127,
                        stdout: String::new(),
                        stderr: format!(
                            "Claude Code is not installed or not signed in on this computer: {e}"
                        ),
                    });
                }
            }
        };
        if let Some(account_id) = account {
            // The chosen account is an authority boundary, not a preference:
            // when it is gone, do not launch on this computer's sign-in instead.
            let env_pairs = match account_launch_env(&self.store, "claude", Some(account_id)) {
                Ok(pairs) => pairs,
                Err(message) => return Err(crate::claude_background::ClaudeCliOutput {
                    code: 1, stdout: String::new(), stderr: message,
                }),
            };
            for (k, v) in env_pairs { cmd.env(k, v); }
        }
        for (k, v) in &self.extra_env {
            cmd.env(k, v);
        }
        Ok(cmd)
    }
}

impl crate::claude_background::BackgroundHost for NativeBackgroundHost {
    fn account_use_lease(&self, account: Option<&str>) -> Result<Option<crate::agent_accounts::Lease>, String> {
        account_use_lease(&self.store, "claude", account)
    }

    fn run_claude(&self, args: &[String], cwd: &Path, account: Option<&str>) -> crate::claude_background::ClaudeCliOutput {
        match self.background_command(cwd, account) {
            Ok(cmd) => crate::runtime::claude::run_background_cli(cmd, cwd, args),
            Err(output) => output,
        }
    }

    fn start_claude(&self, args: &[String], cwd: &Path, account: Option<&str>)
        -> Result<crate::claude_background::ClaudeCliOutput, String>
    {
        self.start_observation(args, cwd, account).map(|answer| answer.output)
    }

    fn start_observation(&self, args: &[String], cwd: &Path, account: Option<&str>)
        -> Result<crate::claude_background::BackgroundLaunchAnswer, String>
    {
        // Building the command or failing to spawn it means Claude never
        // received the request. After spawn, only an actual normal exit status
        // establishes the CLI's returned refusal; a signal or lost wait does not.
        use crate::claude_background::{BackgroundLaunchAnswer, ClaudeCliOutput};
        let mut cmd = self.background_command(cwd, account).map_err(|out| out.stderr)?;
        crate::runtime::claude::prepare_background_command(&mut cmd, cwd, args);
        cmd.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
        let child = crate::runtime::process::spawn_when_free(&mut cmd).map_err(|e| e.to_string())?;
        Ok(match child.wait_with_output() {
            Ok(out) => BackgroundLaunchAnswer {
                returned: out.status.code().is_some(),
                output: ClaudeCliOutput {
                    code: out.status.code().unwrap_or(1),
                    stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
                    stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
                },
            },
            Err(err) => BackgroundLaunchAnswer {
                returned: false,
                output: ClaudeCliOutput { code: 127, stdout: String::new(), stderr: err.to_string() },
            },
        })
    }

    fn auto_compact_flags(&self, conversation: &str) -> Option<[String; 2]> {
        use crate::auto_compact;
        let tip = auto_compact::tip(&self.store, conversation)?;
        let level = auto_compact::saved(&self.store, &tip)?;
        let program = match &self.program {
            Some(path) => PathBuf::from(path),
            None => crate::runtime::discovery::find_named("claude").ok()?,
        };
        auto_compact::claude_supports(&program).then(|| auto_compact::claude_flags(level))
    }

    fn session_of(&self, conversation: &str, account: Option<&str>) -> Option<String> {
        let newest = real_tip(conversation).unwrap_or_else(|_| conversation.to_string());
        let (meta, rows) = crate::runtime_terminal::mission(&newest).ok()?;
        // A session belongs to the account it was made on: another one has no record of it to go on from.
        if meta["runtime"].as_str() != Some("claude")
            || meta["resolvedRouteId"].as_str().and_then(crate::agent_accounts::account_from_route) != account
        {
            return None;
        }
        crate::runtime_terminal::session(&rows)
    }

    fn bring_in(
        &self,
        run: &crate::claude_background::BackgroundRun,
    ) -> crate::claude_background::BringInOutcome {
        use crate::claude_background::BringInOutcome::{BroughtIn, Refused};
        // `claude agents` can say "done" a moment before the last lines of the transcript are written.
        const LOOKS: usize = 5;
        #[cfg(not(any(test, feature = "test-hooks")))]
        const APART: Duration = Duration::from_millis(1_500);
        #[cfg(any(test, feature = "test-hooks"))]
        const APART: Duration = Duration::from_millis(10);
        let claude_home = match self.claude_home(run.account.as_deref()) {
            Ok(home) => home,
            Err(why) => return Refused(why),
        };
        let reader = crate::runtime_terminal::TranscriptReader::new(Some(claude_home.clone()), None);
        let mut why = String::new();
        for look in 0..LOOKS {
            if look > 0 {
                std::thread::sleep(APART);
            }
            let found = match (&run.conversation, &run.session_id) {
                (Some(conversation), _) => self.continued(run, conversation, &reader),
                (None, Some(session)) => self.begun(run, session, &claude_home).map(Some),
                (None, None) => return Refused("Claude Code never said which session it was.".into()),
            };
            match found {
                Ok(Some(mission)) => {
                    crate::invariants::lock(&self.given).insert(mission.clone(), (run.id.clone(), run.account.clone()));
                    return BroughtIn(mission);
                }
                Ok(None) => why = "Its turn was not found in Claude Code's record of the conversation.".into(),
                Err(said) => why = said,
            }
        }
        Refused(why)
    }
}

/// Creates a `BackgroundRuns` manager backed by `store`'s `claude-background.json` and real Claude CLI.
pub fn background_runs_for(
    store: &Store,
) -> crate::claude_background::BackgroundRuns<NativeBackgroundHost> {
    crate::claude_background::BackgroundRuns::new(
        background_runs_path(store),
        NativeBackgroundHost {
            store: store.clone(),
            program: None,
            prefix_args: Vec::new(),
            extra_env: Vec::new(),
            given: Arc::default(),
        },
    )
}

/// Same as `background_runs_for`, with an explicit executable and prefix args (used by tests with fake scripts).
pub fn background_runs_for_with_program(
    store: &Store,
    program: &str,
    prefix_args: Vec<String>,
    extra_env: Vec<(String, String)>,
) -> crate::claude_background::BackgroundRuns<NativeBackgroundHost> {
    crate::claude_background::BackgroundRuns::new(
        background_runs_path(store),
        NativeBackgroundHost {
            store: store.clone(),
            program: Some(program.to_string()),
            prefix_args,
            extra_env,
            given: Arc::default(),
        },
    )
}

#[cfg(test)]
mod tests;
#[cfg(test)]
#[path = "native/cloud_start_tests.rs"]
mod cloud_start_tests;

#[cfg(all(test,unix))]
#[path = "native/cloud_opencode_tests.rs"]
mod cloud_opencode_tests;

#[cfg(test)]
#[path = "long_history_tests.rs"]
mod long_history_tests;

#[cfg(test)]
#[path = "torn_words_tests.rs"]
mod torn_words_tests;

#[cfg(test)]
#[path = "last_activity_tests.rs"]
mod last_activity_tests;

#[cfg(test)]
#[path = "cold_start_tests.rs"]
mod cold_start_tests;

#[cfg(test)]
#[path = "approval_order_tests.rs"]
mod approval_order_tests;

#[cfg(all(test, unix))]
mod auto_compact_launch_tests;

#[cfg(test)]
#[path = "carry_reply_129_core_tests.rs"]
mod carry_reply_129_core_tests;

#[cfg(test)]
#[path = "native/quit_admission_tests.rs"]
mod quit_admission_tests;

#[cfg(test)]
#[path = "native/desk_stop_tests.rs"]
mod desk_stop_tests;

#[cfg(test)]
mod job222_resume_tests{
    use super::*;
    struct Fixture{root:PathBuf,store:Store,folder:PathBuf}
    impl Fixture{
        fn new()->Self{
            let root=std::env::temp_dir().join(format!("locust-resume-{}",crate::invariants::unique_nanos()));
            let folder=root.join("project");std::fs::create_dir_all(&folder).unwrap();
            let folder=folder.canonicalize().unwrap();
            let store=Store::with_codex(root.join("native"),root.join("electron"),vec![]).unwrap();
            let mut writer=LedgerWriter::create_runtime_with(&store,"m_resume_source","Original task","old-model","fixture","codex",&[],None,
                &json!({"workspaceId":crate::people::workspace_id(&folder),"cwd":folder,"mode":"accept-edits","sandbox":"workspace-write"})).unwrap();
            writer.append("message.delta",json!({"itemId":"last","operation":"append","text":"Already inspected the report.","final":true,
                "evidence":{"runtimeEventType":"fixture","redacted":true}}),None).unwrap();
            writer.append("run.cancelled",json!({"reason":"stopped","evidence":{"runtimeEventType":"fixture","redacted":true}}),None).unwrap();
            // A previous checkpoint shows why epoch 1 cannot be invented.
            let path=store.ledger_dir().unwrap().join("m_resume_source.jsonl");
            let read=crate::ledger::read_ledger(&path).unwrap();
            let metadata=&read.records[0]["metadata"];
            let events=read.records.iter().filter_map(|r|r.get("event").cloned()).collect::<Vec<_>>();
            let checkpoint=crate::carry_on::reconcile(metadata,&events,false,"manual",1,&crate::ledger_write::now());
            crate::ledger_write::append_checkpoint(&path,&checkpoint).unwrap();
            Self{root,store,folder}
        }
        fn request(&self,runtime:&str)->ResumeRequest{
            ResumeRequest{mission:"m_resume_source".into(),runtime:runtime.into(),mode:"plan".into(),model:Some("asked-model".into()),effort:Some("high".into()),account:None,folder:self.folder.clone()}
        }
        fn start(&self,job:Send,origin:Origin,prepared:&ResumePrepared)->Result<Started,String>{
            let runtime=origin.runtime.clone().unwrap();
            let mode=origin.mode.unwrap();
            assert_eq!(job.model.as_deref(),Some("asked-model"));
            assert_eq!(job.effort.as_deref(),Some("high"));
            assert_eq!(mode,Mode::Plan);
            assert_eq!(origin.account,Some(None));
            assert_eq!(origin.folder.as_deref(),Some(self.folder.as_path()));
            assert_eq!(job.conversation.as_deref(),Some("m_resume_source"));
            assert!(job.prompt.contains("Original task"));assert!(job.prompt.contains("Already inspected the report."));
            assert_eq!(prepared.link["checkpointEpoch"],2);
            assert_eq!(prepared.link["reason"],if runtime=="codex"{"follow-up"}else{"route-switch"});
            let (_,old)=crate::desk_actions::recorded_ledger(&self.store,"m_resume_source").unwrap();
            assert!(old.records.iter().any(|r|r["checkpoint"]["epoch"]==2),"the source checkpoint is already durable");
            let mission="m_resume_new";
            let model=job.model.as_deref().unwrap();
            let _writer=LedgerWriter::create_runtime_with(&self.store,mission,&job.prompt,model,"fixture",&runtime,&[],None,
                &json!({"mode":mode.as_str(),"sandbox":mode.sandbox(),"effort":job.effort,
                    "continuesFrom":prepared.link,"startedBy":origin.started_by,"resumeOmittedBriefing":prepared.omitted,
                    "peerDeliveryFailed":false,"receivedPeerCount":0})).unwrap();
            Ok(Started{conversation_id:"m_resume_source".into(),mode:mode.as_str().into(),turn:Some(mission.into())})
        }
    }
    impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.root);}}
    #[test]
    fn job222_resume_uses_requested_route_and_durable_checkpoint_not_carry(){
        for runtime in ["codex","claude"]{
            let f=Fixture::new();
            let value=resume_recorded_with(&f.store,f.request(runtime),&|_|false,|job,origin,prepared|f.start(job,origin,prepared)).unwrap();
            assert_eq!(value["ok"],true,"{value}");
            let d=&value["data"];
            assert_eq!(d["runId"],"run_m_resume_new");assert_eq!(d["missionId"],"m_resume_new");
            assert_eq!(d["runtime"],runtime);assert_eq!(d["mode"],"plan");assert_eq!(d["model"],"asked-model");
            assert_eq!(d["sandbox"],"read-only");
            assert_eq!(d["continuesFrom"],json!({"missionId":"m_resume_source","checkpointEpoch":2}));
            assert_eq!(d["resumeSafety"],"safe");assert_eq!(d["unsettledCount"],0);
            assert!(d["omittedBriefing"].is_array());assert_eq!(d["peerMessages"],json!([]));assert_eq!(d["peerDeliveryFailed"],false);
            assert!(d.get("followsUp").is_none()&&d.get("switchedFrom").is_none());
            assert_eq!(resume_recorded_with(&f.store,f.request(runtime),&|_|false,|_,_,_|panic!("old source must not start again")).unwrap()["ok"],false);
        }
    }
    #[test]
    fn job222_resume_production_admission_writes_epoch_and_requested_effort_before_fake_runtime(){
        let f=Fixture::new();
        let fake=(PathBuf::from("python3"),vec![
            concat!(env!("CARGO_MANIFEST_DIR"),"/../scripts/fixtures/m1-app-server.py").into(),"success".into()]);
        let _guard=hooks::install(f.store.clone(),Some(fake));
        // A real ordinary admission, not the test's fabricated receipt.
        let value=resume_recorded(f.request("codex")).unwrap();
        assert_eq!(value["ok"],true,"{value}");
        let id=value["data"]["missionId"].as_str().unwrap();
        let meta=crate::ledger::read_metadata(&f.store.ledger_dir().unwrap().join(format!("{id}.jsonl"))).unwrap();
        assert_eq!(meta.mode.as_deref(),Some("plan"));
        assert_eq!(meta.effort.as_deref(),Some("high"));
        assert_eq!(meta.checkpoint_epoch,Some(2));
        assert_eq!(meta.parent.as_deref(),Some("m_resume_source"));
        assert_eq!(meta.continues_reason.as_deref(),Some("follow-up"));
        assert_eq!(value["data"]["continuesFrom"],json!({"missionId":"m_resume_source","checkpointEpoch":2}));
        let deadline=std::time::Instant::now()+crate::load_waits::UNDER_LOAD;
        while owns(id){
            assert!(std::time::Instant::now()<deadline,"fake Resume did not end");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    #[test]
    fn job222_resume_preserves_a_known_start_refusal_and_unknown_answer(){
        let f=Fixture::new();
        let refused=resume_recorded_with(&f.store,f.request("codex"),&|_|false,|_,_,_|Err(too_many_live())).unwrap();
        assert_eq!(refused["error"]["code"],"RUN_ALREADY_ACTIVE");
        assert!(refused["error"]["message"].as_str().unwrap().starts_with("The mission could not be resumed."));
        let result=resume_recorded_with(&f.store,f.request("codex"),&|_|false,|_,_,_|Err("Locust's engine did not answer: fixture lost receipt".into()));
        assert!(result.unwrap_err().contains("Resume not confirmed"));
    }
    #[test]
    fn job222_resume_wrong_successor_epoch_is_unconfirmed_not_success(){
        let f=Fixture::new();
        let result=resume_recorded_with(&f.store,f.request("codex"),&|_|false,|job,origin,prepared|{
            let mut wrong=ResumePrepared{anchor:prepared.anchor.clone(),mission:prepared.mission.clone(),link:prepared.link.clone(),omitted:prepared.omitted.clone()};
            let mode=origin.mode.unwrap();let runtime=origin.runtime.clone().unwrap();
            wrong.link["checkpointEpoch"]=json!(1); // the successor does not name the checkpoint just written
            let _writer=LedgerWriter::create_runtime_with(&f.store,"m_resume_new",&job.prompt,job.model.as_deref().unwrap(),"fixture",&runtime,&[],None,
                &json!({"mode":mode.as_str(),"sandbox":mode.sandbox(),"continuesFrom":wrong.link,
                    "startedBy":origin.started_by,"resumeOmittedBriefing":wrong.omitted,"peerDeliveryFailed":false,"receivedPeerCount":0})).unwrap();
            Ok(Started{conversation_id:"m_resume_source".into(),mode:mode.as_str().into(),turn:Some("m_resume_new".into())})
        });
        assert!(result.unwrap_err().contains("Resume not confirmed"));
    }
    #[test]
    fn job229_resume_another_profile_owner_cannot_claim_the_same_source() {
        let f=Fixture::new();
        let dir=f.store.ledger_dir().unwrap();
        let existing=crate::shared_write::try_lock_at(&f.store,&dir,"resume-m_resume_source").unwrap();
        let path=f.store.write_path("m_resume_source").unwrap();
        let before=std::fs::read(&path).unwrap();
        let value=resume_recorded_with(&f.store,f.request("claude"),&|_|false,|_,_,_|panic!("second owner started")).unwrap();
        assert_eq!(value["ok"],false);
        assert_eq!(std::fs::read(&path).unwrap(),before);
        drop(existing);
        let value=resume_recorded_with(&f.store,f.request("claude"),&|_|false,|job,origin,prepared| {
            let not_held=crate::shared_write::try_lock_at(&f.store,&dir,"resume-m_resume_source").expect("no lock across admission");
            drop(not_held);
            f.start(job,origin,prepared)
        }).unwrap();
        assert_eq!(value["ok"],true);
    }
    #[test]
    fn job229_resume_window_uses_the_recorded_project_even_if_the_window_moved() {
        let f=Fixture::new();
        crate::folders::use_folder(&f.store,&f.folder,&crate::ledger_write::now()).unwrap();
        let other=f.root.join("other");std::fs::create_dir(&other).unwrap();
        let path=f.store.write_path("m_resume_source").unwrap();
        let old=crate::ledger::read_ledger(&path).unwrap();
        let events=old.records.iter().filter_map(|r|r.get("event").cloned()).collect::<Vec<_>>();
        let cp=crate::carry_on::reconcile(&old.records[0]["metadata"],&events,false,"shutdown",2,&crate::ledger_write::now());
        crate::ledger_write::append_checkpoint(&path,&cp).unwrap();
        let mut request=f.request("claude");request.folder=other;request.mode="auto".into();
        let result=resume_recorded_from(&f.store,request,true,&|_|false,|job,origin,prepared|{
            assert_eq!(origin.folder.as_deref(),Some(f.folder.as_path()));
            assert_eq!(origin.mode,Some(Mode::Auto)); // ordinary admission still checks the Auto setting
            assert_eq!(prepared.link["reason"],"route-switch");
            assert_eq!(job.conversation.as_deref(),Some("m_resume_source"));
            Err("fixture admission refused".into())
        }).unwrap();
        assert_eq!(result["error"]["message"],"The mission could not be resumed. fixture admission refused");
    }
    #[test]
    fn job229_resume_window_rechecks_offer_before_checkpoint_and_launch() {
        let f=Fixture::new(); // deliberately stopped, never interrupted by quit
        let path=f.store.write_path("m_resume_source").unwrap();
        let before=std::fs::read(&path).unwrap();
        let result=resume_recorded_from(&f.store,f.request("claude"),true,&|_|false,|_,_,_|panic!("a disabled recovery card was bypassed")).unwrap();
        assert_eq!(result["ok"],false);
        assert_eq!(std::fs::read(path).unwrap(),before);
    }
    #[test]
    fn job229_resume_known_refusal_releases_the_durable_claim() {
        let f=Fixture::new();
        let first=resume_recorded_with(&f.store,f.request("claude"),&|_|false,|_,_,_|Err("fixture refusal".into())).unwrap();
        assert_eq!(first["ok"],false);
        let mut began=false;
        let second=resume_recorded_with(&f.store,f.request("claude"),&|_|false,|_,_,_|{began=true;Err("fixture refusal again".into())}).unwrap();
        assert!(began,"the first answer was a definite refusal, not an unknown start");
        assert_eq!(second["error"]["message"],"The mission could not be resumed. fixture refusal again");
        // An exported conversation prints every host note, so each is a sentence.
        let (path,_)=crate::desk_actions::recorded_ledger(&f.store,"m_resume_source").unwrap();
        let said:Vec<_>=crate::ledger::read_ledger(&path).unwrap().records.iter()
            .filter(|r|r["event"]["payload"]["code"]==RESUME_ADMISSION).map(|r|r["event"]["payload"]["message"].clone()).collect();
        assert_eq!(said,[RESUME_ASKED,RESUME_REFUSED,RESUME_ASKED,RESUME_REFUSED]);
    }
    #[test]
    fn job229_resume_lost_answer_keeps_a_durable_claim_and_never_restarts() {
        let f=Fixture::new();
        let result=resume_recorded_with(&f.store,f.request("claude"),&|_|false,|_,_,_|Err("Locust's engine did not answer: fixture lost receipt".into()));
        assert_eq!(result.unwrap_err(),RESUME_UNKNOWN);
        let (path,_)=crate::desk_actions::recorded_ledger(&f.store,"m_resume_source").unwrap();
        let before=std::fs::read(&path).unwrap();
        let result=resume_recorded_with(&f.store,f.request("claude"),&|_|false,|_,_,_|panic!("the lost Resume was admitted twice"));
        assert_eq!(result.unwrap_err(),RESUME_UNKNOWN);
        assert_eq!(std::fs::read(path).unwrap(),before);
    }
    #[test]
    fn job229_resume_receipt_cannot_claim_a_runtime_other_than_the_one_chosen() {
        let f=Fixture::new();
        let result=resume_recorded_with(&f.store,f.request("claude"),&|_|false,|job,origin,prepared|{
            let _writer=LedgerWriter::create_runtime_with(&f.store,"m_resume_new",&job.prompt,job.model.as_deref().unwrap(),"fixture","codex",&[],None,
                &json!({"mode":"plan","sandbox":"read-only","continuesFrom":prepared.link,"startedBy":origin.started_by,
                    "resumeOmittedBriefing":prepared.omitted,"peerDeliveryFailed":false,"receivedPeerCount":0})).unwrap();
            Ok(Started{conversation_id:"m_resume_source".into(),mode:"plan".into(),turn:Some("m_resume_new".into())})
        });
        assert_eq!(result.unwrap_err(),RESUME_UNKNOWN);
    }
    #[test]
    fn job229_resume_other_agent_receipt_must_name_a_switch_not_follow_up() {
        let f=Fixture::new();
        let result=resume_recorded_with(&f.store,f.request("claude"),&|_|false,|job,origin,prepared|{
            assert_eq!(prepared.link["reason"],"route-switch");
            let mut link=prepared.link.clone();link["reason"]=json!("follow-up");
            let _writer=LedgerWriter::create_runtime_with(&f.store,"m_resume_new",&job.prompt,job.model.as_deref().unwrap(),"fixture","claude",&[],None,
                &json!({"mode":"plan","sandbox":"read-only","continuesFrom":link,"startedBy":origin.started_by,
                    "resumeOmittedBriefing":prepared.omitted,"peerDeliveryFailed":false,"receivedPeerCount":0})).unwrap();
            Ok(Started{conversation_id:"m_resume_source".into(),mode:"plan".into(),turn:Some("m_resume_new".into())})
        });
        assert_eq!(result.unwrap_err(),RESUME_UNKNOWN);
    }
    #[test]
    fn job222_resume_refuses_active_source_and_auto_before_checkpoint_or_launch(){
        let f=Fixture::new();
        let path=f.store.ledger_dir().unwrap().join("m_resume_source.jsonl");
        let before=std::fs::read(&path).unwrap();
        let result=resume_recorded_with(&f.store,f.request("codex"),&|_|true,|_,_,_|panic!("active run")).unwrap();
        assert_eq!(result["ok"],false);
        assert!(result["error"]["message"].as_str().unwrap().contains("still running"));
        let mut request=f.request("codex");request.mode="auto".into();
        assert!(resume_recorded_with(&f.store,request,&|_|false,|_,_,_|panic!("Auto from browser")).is_err());
        assert_eq!(std::fs::read(&path).unwrap(),before);
    }
}

#[cfg(test)]
#[test]
fn a_dropped_event_makes_a_handoff_record_incomplete() {
    let _store = hooks::no_saved_rules();
    let store = store().unwrap();
    let id = "m_dropped_event";
    let writer = LedgerWriter::create_runtime_with(
        &store, id, "Update the file", "fixture", "fixture", "codex", &[], None, &json!({}),
    ).unwrap();
    drop(writer);
    let path = find_ledger(id).unwrap();
    let header: Value = serde_json::from_str(
        std::fs::read_to_string(&path).unwrap().lines().next().unwrap(),
    ).unwrap();
    let broken = json!({
        "schemaVersion": header["schemaVersion"],
        "ledgerSequence": 2,
        "recordType": "mission.event",
        "event": {"type": "tool.started", "payload": {"itemId": "edit"}},
    });
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new().append(true).open(path).unwrap();
    writeln!(file, "{broken}").unwrap();
    let turn = turn_records(id).unwrap();
    assert!(turn.incomplete, "the reader dropped a tool event from the history");
}
