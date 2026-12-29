//! Native engine host for Scout (`main/index.ts` `createScout({...})` wiring).
//!
//! Connects `crate::scout::Scout` to the native `Store`, `engine_api::api()`, `people`,
//! `ledger`, `edit_check`, `gh`, and `git` without Electron or React.

use std::collections::{HashMap, HashSet};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant, SystemTime};

use chrono::{DateTime, FixedOffset, Local};
use serde_json::{Value, json};

use crate::approval::Mode;
use crate::connectors_off::FREE_MODELS_BEST_FIRST;
use crate::invariants::regex;
use crate::ledger::{self, Item};
use crate::native::{Origin, Send, SlotOrigin};
use crate::store::Store;

use super::comments::{
    CommentAnswer, CommentReadResult, CommentReader, CommentWatch, post_comment as run_post_comment,
};
use super::fix::{
    FixCheckResult, FixStartRequest, FixStarted, FixTurnEnd, FixTurnPhase, ScoutFixDeps,
    ScoutFixOutcome, ScoutFixes, FixApplyResult, default_fix_git, scout_fix_root,
};
use super::folder::folder_mark_of;
use super::github::{GhError, ScoutGithub, ScoutGithubUnread, read_scout_github};
use super::log::{local_log_time, scout_log_brief_in};
use super::scheduler::ScoutScheduler;
use super::store::{ScoutFiles, load_log_with, read_kept_with};
use super::types::{FailedTurn, FolderCheckResult, ScoutCard, ScoutState, WaitingCard};
use super::{AnswerResult, AskResult, BriefRuns, FixPrepareReq, Scout, ScoutDeps, ScoutRoute, ScoutTeammate};

pub const NO_WORKSPACE_MESSAGE: &str = "Choose the folder your teammates work in first. Locust was opened from its own install folder, and no teammate should work in there.";
const GH_TIMEOUT: Duration = Duration::from_secs(30);
const GIT_TIMEOUT: Duration = Duration::from_secs(10);
const CHECK_TAIL_LINES: usize = 25;
const CHECK_LINE_MAX_CHARS: usize = 300;
const BRIEF_MAX_MISSIONS: usize = 80;
const ANSWER_ERR_MAX_CHARS: usize = 200;
const SCOUT_NAMES: &[&str] = &["Scout", "Scout 2", "Scout 3", "Lookout"];

pub type GhHook = Arc<dyn Fn(&[&str], &Path) -> Result<String, GhError> + std::marker::Send + Sync>;
pub type GhInputHook =
    Arc<dyn Fn(&[&str], &Path, &str) -> Result<String, GhError> + std::marker::Send + Sync>;
type GitHook = Arc<dyn Fn(&[&str], &Path) -> Result<String, String> + std::marker::Send + Sync>;

static HOSTS: OnceLock<Mutex<HashMap<PathBuf, Vec<Weak<Scout>>>>> = OnceLock::new();

fn hosts() -> &'static Mutex<HashMap<PathBuf, Vec<Weak<Scout>>>> {
    HOSTS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn store_key(store: &Store) -> PathBuf {
    std::fs::canonicalize(store.root()).unwrap_or_else(|_| store.root().to_path_buf())
}

/// Registers a Scout instance for native turn-ending and diagnostic callbacks under `store`.
pub fn register_host(store: &Store, scout: &Arc<Scout>) {
    let key = store_key(store);
    let mut map = hosts().lock().unwrap_or_else(|e| e.into_inner());
    let list = map.entry(key).or_default();
    list.retain(|w| w.strong_count() > 0);
    if !list.iter().any(|w| {
        w.upgrade()
            .is_some_and(|existing| Arc::ptr_eq(&existing, scout))
    }) {
        list.push(Arc::downgrade(scout));
    }
}

/// Unregisters a Scout instance from `store`.
pub fn unregister_host(store: &Store, scout: &Arc<Scout>) {
    let key = store_key(store);
    let mut map = hosts().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(list) = map.get_mut(&key) {
        list.retain(|w| {
            w.upgrade()
                .is_some_and(|existing| !Arc::ptr_eq(&existing, scout))
        });
        if list.is_empty() {
            map.remove(&key);
        }
    }
}

fn active_hosts_at(root: &Path) -> Vec<Arc<Scout>> {
    let key = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let mut map = hosts().lock().unwrap_or_else(|e| e.into_inner());
    let Some(list) = map.get_mut(&key) else {
        return Vec::new();
    };
    let mut live = Vec::new();
    list.retain(|w| match w.upgrade() {
        Some(arc) => {
            live.push(arc);
            true
        }
        None => false,
    });
    if list.is_empty() {
        map.remove(&key);
    }
    live
}

/// Called by `native.rs` when any turn in `store` finishes cleanly, fails, or is stopped.
pub fn on_run_ended(store: &Store, mission_id: &str) {
    ended_at(store.root(), mission_id);
    crate::engine_process::announce_run_ended(store.root(), mission_id);
}

/// Receives an end on the window's feed. Do not announce it back to the engine.
pub(crate) fn ended_at(root: &Path, mission_id: &str) {
    for scout in active_hosts_at(root) {
        scout.on_run_ended(mission_id);
    }
}

pub(crate) fn reconcile_at(root: &Path) {
    for scout in active_hosts_at(root) {
        scout.reconcile_pending();
    }
}

pub(crate) fn refused_at(root: &Path, mission_id: &str, why: &str) {
    for scout in active_hosts_at(root) {
        scout.provider_refused(mission_id, why);
    }
}

/// Only these diagnostic codes are Scout provider refusals, not ordinary progress notices.
pub(crate) fn provider_refusal(payload: &Value) -> Option<&str> {
    let code = payload.get("code").and_then(Value::as_str).unwrap_or("");
    if code.is_empty()
        || !regex(r"^opencode\.runtime_error$|\.provider_busy\.runtime_error$").is_match(code)
    {
        return None;
    }
    Some(payload.get("detail")
        .or_else(|| payload.get("message"))
        .and_then(Value::as_str)
        .unwrap_or(code))
}

/// Called by `native.rs` once the provider refusal has reached the ledger.
pub fn on_diagnostic(store: &Store, mission_id: &str, payload: &Value) {
    if let Some(why) = provider_refusal(payload) {
        refused_at(store.root(), mission_id, why);
        crate::engine_process::announce_provider_refused(store.root(), mission_id, why);
    }
}

// The ledger reader keeps a complete prefix but does not decode every event. Apply the same
// event-shape check as the transcript before treating a terminal record as evidence of an answer.
fn look_records(path: &Path, mission_id: &str) -> Option<ledger::Recovered> {
    let recovered = ledger::read_ledger(path).ok()?;
    (!recovered.unreadable && recovered.records.first().is_some_and(|header| header["metadata"]["missionId"].as_str() == Some(mission_id)))
        .then_some(recovered)
}

fn look_events(recovered: &ledger::Recovered) -> impl DoubleEndedIterator<Item = &Value> {
    recovered.records.iter().filter_map(|record| {
        if record["recordType"] != "mission.event" { return None; }
        let event = record.get("event")?;
        event.get("sequence")?.as_u64()?;
        event.get("type")?.as_str()?;
        Some(event)
    })
}

fn parsed_acp_route_model(model: &str) -> Option<&str> {
    if !model.starts_with("acp_") {
        return None;
    }
    let (_, picked) = model.split_once("::")?;
    (!picked.is_empty()).then_some(picked)
}

/// Port of `free-routes.ts` `isFreeRoute`: true when `runtime` + `model` is a known free route.
pub fn is_free_route(runtime: &str, model: Option<&str>) -> bool {
    // Apple's model runs on this Mac and has no account to bill (free-routes.ts).
    if runtime == crate::runtime::apple::APPLE_RUNTIME {
        return true;
    }
    let Some(model) = model else {
        return false;
    };
    if runtime == "acp" {
        return parsed_acp_route_model(model)
            .is_some_and(|picked| regex(r"(?i)^opencode/[a-z0-9.-]+-free$").is_match(picked));
    }
    if runtime == "kilo" {
        return regex(r"(?i)(?:^|[-/:])free$").is_match(model);
    }
    runtime == "opencode" && regex(r"(?i)(?:^|[-/])free$").is_match(model)
}

fn clip_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        head
    } else {
        text.to_owned()
    }
}

fn clip_ellipsis(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let keep = max_chars.saturating_sub(1);
    let head: String = text.chars().take(keep).collect();
    format!("{head}…")
}

fn workspace_in(file: &Path) -> Option<PathBuf> {
    let file = std::fs::File::open(file).ok()?;
    let mut text = String::new();
    file.take(64 * 1024).read_to_string(&mut text).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    let path = PathBuf::from(value["path"].as_str()?);
    path.is_absolute().then_some(path).filter(|p| p.is_dir())
}

fn open_workspace_in(store: &Store) -> Option<PathBuf> {
    workspace_in(&store.root().join("workspace.json"))
        .or_else(|| workspace_in(&store.electron().join("workspace.json")))
}

fn run_cli_with_timeout(
    program: &str,
    args: &[&str],
    cwd: &Path,
    timeout: Duration,
    extra_env: &[(&str, &str)],
    stdin_bytes: Option<&[u8]>,
) -> Result<(Option<i32>, String, String), io::Error> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(cwd)
        .stdin(if stdin_bytes.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for &(k, v) in extra_env {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn()?;
    if let Some(bytes) = stdin_bytes
        && let Some(mut stdin_pipe) = child.stdin.take()
    {
        let owned = bytes.to_vec();
        std::thread::spawn(move || {
            let _ = stdin_pipe.write_all(&owned);
        });
    }
    let out_pipe = child.stdout.take();
    let err_pipe = child.stderr.take();
    let out_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(p) = out_pipe {
            let _ = p.take(4 * 1024 * 1024).read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });
    let err_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(p) = err_pipe {
            let _ = p.take(4 * 1024 * 1024).read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Ok(Some(st.code())),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        format!("{program} timed out"),
                    ));
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => break Err(e),
        }
    };
    let stdout = out_handle.join().unwrap_or_default();
    let stderr = err_handle.join().unwrap_or_default();
    status.map(|code| (code.flatten(), stdout, stderr))
}

fn default_gh(args: &[&str], cwd: &Path) -> Result<String, GhError> {
    match run_cli_with_timeout(
        &crate::github_account::real_gh_command(),
        args,
        cwd,
        GH_TIMEOUT,
        &[("GH_PROMPT_DISABLED", "1"), ("GH_NO_UPDATE_NOTIFIER", "1")],
        None,
    ) {
        Ok((Some(0), stdout, _)) => Ok(stdout),
        Ok((_, _stdout, stderr)) => Err(GhError::Failed(stderr)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Err(GhError::NotFound(e.to_string())),
        Err(e) => Err(GhError::Failed(e.to_string())),
    }
}

fn default_gh_input(args: &[&str], cwd: &Path, input: &str) -> Result<String, GhError> {
    match run_cli_with_timeout(
        &crate::github_account::real_gh_command(),
        args,
        cwd,
        GH_TIMEOUT,
        &[("GH_PROMPT_DISABLED", "1"), ("GH_NO_UPDATE_NOTIFIER", "1")],
        Some(input.as_bytes()),
    ) {
        Ok((Some(0), stdout, _)) => Ok(stdout),
        Ok((_, _stdout, stderr)) => Err(GhError::Failed(stderr)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Err(GhError::NotFound(e.to_string())),
        Err(e) => Err(GhError::Failed(e.to_string())),
    }
}

fn default_git(args: &[&str], cwd: &Path) -> Result<String, String> {
    let cwd=crate::child_paths::ordinary(cwd).map_err(|e|e.to_string())?;
    match run_cli_with_timeout("git", args, &cwd, GIT_TIMEOUT, &[crate::git_quiet::NO_OPTIONAL_LOCKS], None) {
        Ok((Some(0), stdout, _)) => Ok(stdout),
        Ok((_, _, stderr)) => Err(stderr),
        Err(e) => Err(e.to_string()),
    }
}

fn run_check_in(command: &str, cwd: &Path) -> (bool, Vec<String>) {
    let run = crate::edit_check::run_check_command(
        command,
        cwd,
        crate::edit_check::CHECK_TIMEOUT_MS,
    );
    let lines = if let Some(err) = &run.error {
        vec![err.clone()]
    } else if run.timed_out {
        vec!["The check ran past its time limit and was stopped.".to_owned()]
    } else {
        let all = crate::edit_check::comparable_lines(&run.output);
        let skip = all.len().saturating_sub(CHECK_TAIL_LINES);
        all.into_iter()
            .skip(skip)
            .map(|line| clip_ellipsis(&line, CHECK_LINE_MAX_CHARS))
            .collect()
    };
    let passed = run.error.is_none() && !run.timed_out && run.exit_code == Some(0);
    (passed, lines)
}

pub(super) struct HostFixDeps {
    pub(super) host: Weak<ScoutHostDeps>,
}

impl ScoutFixDeps for HostFixDeps {
    fn root(&self) -> PathBuf {
        if let Some(host) = self.host.upgrade()
            && let Some(over) = host
                .fix_root_override
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
        {
            return over;
        }
        scout_fix_root()
    }

    fn copies(&self) -> crate::routine_copy::RoutineCopies {
        let copies = crate::routine_copy::RoutineCopies::new(self.root());
        match self.host.upgrade() {
            Some(host) => copies.taking_turns_in(&host.store),
            None => copies,
        }
    }

    fn run_check(&self, command: &str, cwd: &Path) -> FixCheckResult {
        let (passed, lines) = run_check_in(command, cwd);
        FixCheckResult { passed, lines }
    }

    fn start(&self, input: FixStartRequest<'_>) -> Result<FixStarted, String> {
        let Some(host) = self.host.upgrade() else {
            return Err("Scout host is closed.".into());
        };
        let Some(folder) = host.workspace_folder() else {
            return Err(NO_WORKSPACE_MESSAGE.into());
        };
        let mate_name = host
            .teammate_name(input.teammate_id)
            .unwrap_or_else(|| "That teammate".into());
        let Some(entry) = host.teammate_entry(input.teammate_id) else {
            return Err(format!("{mate_name} has no model yet. Pick one on the Team screen."));
        };
        let route = &entry["route"];
        let Some(route_runtime) = route.get("runtime").and_then(Value::as_str) else {
            return Err(format!("{mate_name} has no model yet. Pick one on the Team screen."));
        };
        let route_model = route.get("model").and_then(Value::as_str);
        let route_account = route.get("account").and_then(Value::as_str).map(str::to_owned);
        let route_effort = route.get("effort").and_then(Value::as_str).map(str::to_owned);
        let model = route_model
            .filter(|&m| m != "account-default")
            .map(str::to_owned);
        let roster = crate::native::roster_in(&host.store).unwrap_or_default();
        let Some(mut teammate) = roster.into_iter().find(|m| m.id == input.teammate_id) else {
            return Err(format!("{mate_name} has no model yet. Pick one on the Team screen."));
        };
        teammate.runtime = Some(route_runtime.to_owned());
        teammate.model = model.clone();
        teammate.account = route_account.clone();
        let job = Send {
            teammate,
            conversation: input.follow_up_of.map(str::to_owned),
            prompt: input.prompt.to_owned(),
            model,
            effort: route_effort,
        };
        let origin = Origin {
            mode: Some(Mode::AcceptEdits),
            folder: Some(folder),
            started_by: Some(json!({ "kind": "scout" })),
            runtime: Some(route_runtime.to_owned()),
            account: Some(route_account),
            slot: Some(SlotOrigin {
                key: format!("scout-fix:{}", input.fix_id),
                cwd: Some(input.cwd.to_path_buf()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let started = crate::engine_api::api().send(job, origin)?;
        let _ = crate::people::record_owner(
            &host.store,
            &started.conversation_id,
            input.teammate_id,
        );
        Ok(FixStarted {
            mission_id: started.turn.unwrap_or_else(|| started.conversation_id.clone()),
            run_id: started.conversation_id,
        })
    }

    fn stop(&self, run_id: &str) {
        let _ = crate::engine_api::api().stop(run_id);
    }

    fn has_ended(&self, mission_id: &str) -> bool {
        self.host.upgrade().and_then(|host| host.mission_path(mission_id))
            .and_then(|path| look_records(&path, mission_id))
            .is_some_and(|recovered| ledger::RunEnd::latest(look_events(&recovered)).is_some())
    }

    fn end_of(&self, mission_id: &str) -> FixTurnEnd {
        let Some(host) = self.host.upgrade() else {
            return FixTurnEnd {
                phase: FixTurnPhase::Other,
                said: None,
                failed: None,
                asked: false,
            };
        };
        let Some(path) = host.mission_path(mission_id) else {
            return FixTurnEnd {
                phase: FixTurnPhase::Other,
                said: None,
                failed: None,
                asked: false,
            };
        };
        let transcript = ledger::read_transcript(&path);
        let stopped = transcript
            .items
            .iter()
            .any(|item| matches!(item, Item::Note { text, .. } if text == "Stopped"));
        let phase = if transcript.failed {
            FixTurnPhase::Failed
        } else if stopped {
            FixTurnPhase::Cancelled
        } else if !transcript.running {
            FixTurnPhase::Completed
        } else {
            FixTurnPhase::Other
        };
        let said = transcript
            .items
            .iter()
            .rev()
            .find_map(|item| match item {
                Item::Assistant { text, .. } if !text.trim().is_empty() => Some(text.trim()),
                _ => None,
            })
            .map(str::to_owned);
        let failed = transcript.items.iter().rev().find_map(|item| match item {
            Item::Note { level, text } if level == "error" && !text.trim().is_empty() => {
                Some(text.clone())
            }
            _ => None,
        });
        let asked = said
            .as_deref()
            .is_some_and(|s| crate::protocol_tags::parse_decision(s).is_some());
        FixTurnEnd {
            phase,
            said,
            failed,
            asked,
        }
    }

    fn git(&self, args: &[&str], cwd: &Path) -> Result<String, String> {
        if let Some(host) = self.host.upgrade()
            && let Some(hook) = host
                .git_hook
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
        {
            return hook(args, cwd);
        }
        default_fix_git(args, cwd)
    }

    fn now_ms(&self) -> i64 {
        self.host
            .upgrade()
            .map(|h| h.now().timestamp_millis())
            .unwrap_or_else(|| Local::now().timestamp_millis())
    }
}

/// Native `ScoutDeps` implementation backed by `Store`, `engine_api`, `people`, `ledger`,
/// `edit_check`, `gh`, and `git`.
pub struct ScoutHostDeps {
    store: Store,
    self_weak: OnceLock<Weak<Self>>,
    fixes: OnceLock<Arc<ScoutFixes>>,
    fix_root_override: Mutex<Option<PathBuf>>,
    folder_override: Mutex<Option<PathBuf>>,
    #[cfg(any(test, feature = "test-hooks"))]
    workspace_fallback_reads: AtomicU64,
    skew_ms: AtomicI64,
    gh_hook: Mutex<Option<GhHook>>,
    gh_input_hook: Mutex<Option<GhInputHook>>,
    git_hook: Mutex<Option<GitHook>>,
    comment_reader: CommentReader,
    state_seq: AtomicU64,
    latest_state: Mutex<Option<ScoutState>>,
    change_waker:Mutex<Option<Arc<dyn Fn()+std::marker::Send+Sync>>>,
    pending_notifications: Mutex<Vec<ScoutCard>>,
    #[cfg(any(test,feature="test-hooks"))]
    held_hook: Mutex<Option<Arc<dyn Fn(i64)->Result<Vec<super::log::ScoutHeldAlert>,String>+std::marker::Send+Sync>>>,
}

impl ScoutHostDeps {
    pub fn new(store: Store) -> Arc<Self> {
        let arc = Arc::new(Self {
            store,
            self_weak: OnceLock::new(),
            fixes: OnceLock::new(),
            fix_root_override: Mutex::new(None),
            folder_override: Mutex::new(None),
            #[cfg(any(test, feature = "test-hooks"))]
            workspace_fallback_reads: AtomicU64::new(0),
            skew_ms: AtomicI64::new(0),
            gh_hook: Mutex::new(None),
            gh_input_hook: Mutex::new(None),
            git_hook: Mutex::new(None),
            comment_reader: CommentReader::new(),
            state_seq: AtomicU64::new(0),
            latest_state: Mutex::new(None),
            change_waker:Mutex::new(None),
            pending_notifications: Mutex::new(Vec::new()),
            #[cfg(any(test,feature="test-hooks"))]
            held_hook: Mutex::new(None),
        });
        let _ = arc.self_weak.set(Arc::downgrade(&arc));
        arc
    }

    pub fn set_fix_root(&self, root: Option<PathBuf>) {
        *self
            .fix_root_override
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = root;
    }

    pub fn init_fixes(&self, scheduler: Option<Arc<dyn ScoutScheduler>>) -> Arc<ScoutFixes> {
        self.fixes
            .get_or_init(|| {
                let deps = Arc::new(HostFixDeps {
                    host: self.self_weak.get().cloned().unwrap_or_default(),
                });
                match scheduler {
                    Some(s) => ScoutFixes::with_scheduler(deps, s),
                    None => ScoutFixes::new(deps),
                }
            })
            .clone()
    }

    pub fn state_seq(&self) -> u64 {
        self.state_seq.load(Ordering::Acquire)
    }

    pub fn set_change_waker(&self,waker:Arc<dyn Fn()+std::marker::Send+Sync>){
        *self.change_waker.lock().unwrap_or_else(|e|e.into_inner())=Some(waker);
    }

    pub fn latest_state(&self) -> Option<ScoutState> {
        self.latest_state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn drain_notifications(&self) -> Vec<ScoutCard> {
        let mut queue = self
            .pending_notifications
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *queue)
    }

    #[cfg(any(test,feature="test-hooks"))]
    pub fn set_held_hook(&self,hook:Arc<dyn Fn(i64)->Result<Vec<super::log::ScoutHeldAlert>,String>+std::marker::Send+Sync>){
        *self.held_hook.lock().unwrap_or_else(|e|e.into_inner())=Some(hook);
    }

    pub fn has_workspace_folder(&self) -> bool {
        self.workspace_folder().is_some()
    }

    pub fn set_folder(&self, folder: Option<PathBuf>) {
        *self
            .folder_override
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = folder;
    }

    pub fn advance_clock_ms(&self, ms: i64) {
        self.skew_ms.fetch_add(ms, Ordering::Relaxed);
    }

    pub fn set_gh_hook(&self, hook: Option<GhHook>) {
        *self.gh_hook.lock().unwrap_or_else(|e| e.into_inner()) = hook;
    }

    pub fn set_gh_input_hook(&self, hook: Option<GhInputHook>) {
        *self.gh_input_hook.lock().unwrap_or_else(|e| e.into_inner()) = hook;
    }

    pub fn set_git_hook(&self, hook: Option<GitHook>) {
        *self.git_hook.lock().unwrap_or_else(|e| e.into_inner()) = hook;
    }

    /// Compare the window's explicit override without resolving a stored
    /// workspace. The real Scout action still resolves its fallback on its worker.
    pub fn workspace_folder_override(&self) -> Option<PathBuf> {
        self.folder_override.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    #[cfg(any(test, feature = "test-hooks"))]
    pub fn workspace_fallback_reads_for_test(&self) -> u64 {
        self.workspace_fallback_reads.load(Ordering::Relaxed)
    }

    pub fn workspace_folder(&self) -> Option<PathBuf> {
        if let Some(over) = self.workspace_folder_override() {
            return Some(over);
        }
        #[cfg(any(test, feature = "test-hooks"))]
        self.workspace_fallback_reads.fetch_add(1, Ordering::Relaxed);
        open_workspace_in(&self.store)
    }

    fn mission_path(&self, mission_id: &str) -> Option<PathBuf> {
        if !ledger::safe_id(mission_id) {
            return None;
        }
        if let Ok(dir) = self.store.ledger_dir() {
            let p = dir.join(format!("{mission_id}.jsonl"));
            if p.is_file() {
                return Some(p);
            }
        }
        let electron_p = self
            .store
            .electron()
            .join("mission-ledger")
            .join(format!("{mission_id}.jsonl"));
        electron_p.is_file().then_some(electron_p)
    }

    fn teammate_name(&self, teammate_id: &str) -> Option<String> {
        let team = crate::people::team(&self.store).ok()?;
        team["teammates"]
            .as_array()?
            .iter()
            .find(|t| t["teammateId"].as_str() == Some(teammate_id))
            .and_then(|t| t["name"].as_str())
            .map(str::to_owned)
    }

    fn teammate_entry(&self, teammate_id: &str) -> Option<Value> {
        let team = crate::people::team(&self.store).ok()?;
        team["teammates"]
            .as_array()?
            .iter()
            .find(|t| t["teammateId"].as_str() == Some(teammate_id))
            .cloned()
    }

    fn list_mission_files(&self) -> Vec<(String, SystemTime, PathBuf)> {
        let mut by_id: HashMap<String, (SystemTime, PathBuf)> = HashMap::new();
        let dirs = [
            self.store.electron().join("mission-ledger"),
            self.store.root().join("mission-ledger"),
        ];
        for dir in dirs {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                    continue;
                }
                let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                    continue;
                };
                if !ledger::safe_id(stem) {
                    continue;
                }
                let modified = entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .unwrap_or(SystemTime::UNIX_EPOCH);
                by_id.insert(stem.to_owned(), (modified, path));
            }
        }
        by_id
            .into_iter()
            .map(|(id, (mtime, path))| (id, mtime, path))
            .collect()
    }
}

impl ScoutHostDeps {
    // Electron index.ts seals each look, in an Ask-only slot. Accept the engine
    // sender here so tests can inspect the actual admission without a provider.
    pub(super) fn ask_through(
        &self,
        teammate_id: &str,
        prompt: &str,
        model: Option<&str>,
        send: impl FnOnce(Send, Origin) -> Result<crate::engine::Started, String>,
    ) -> AskResult {
        let Some(folder) = self.workspace_folder() else {
            return AskResult::Refused(NO_WORKSPACE_MESSAGE.into());
        };
        let Some(entry) = self.teammate_entry(teammate_id) else {
            return AskResult::Refused(
                "Scout has no model to read with. Pick one for it on the Team screen.".into(),
            );
        };
        let route = &entry["route"];
        let Some(route_runtime) = route.get("runtime").and_then(Value::as_str) else {
            return AskResult::Refused(
                "Scout has no model to read with. Pick one for it on the Team screen.".into(),
            );
        };
        let route_model = route
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or("account-default");
        let route_account = route.get("account").and_then(Value::as_str).map(str::to_owned);
        let route_effort = route.get("effort").and_then(Value::as_str).map(str::to_owned);

        let runtime = if model.is_some() {
            "opencode".to_owned()
        } else {
            route_runtime.to_owned()
        };
        let chosen = model.unwrap_or(route_model).to_owned();

        let roster = crate::native::roster_in(&self.store).unwrap_or_default();
        let Some(mut teammate) = roster.into_iter().find(|m| m.id == teammate_id) else {
            return AskResult::Refused(
                "Scout has no model to read with. Pick one for it on the Team screen.".into(),
            );
        };
        teammate.runtime = Some(runtime.clone());
        teammate.model = (chosen != "account-default").then(|| chosen.clone());
        teammate.account = if model.is_none() {
            route_account.clone()
        } else {
            None
        };

        let job = Send {
            teammate,
            conversation: None,
            prompt: prompt.to_owned(),
            model: (chosen != "account-default").then(|| chosen.clone()),
            effort: if model.is_none() { route_effort } else { None },
        };
        let origin = Origin {
            mode: Some(Mode::Ask),
            folder: Some(folder),
            started_by: Some(json!({ "kind": "scout" })),
            runtime: Some(runtime),
            account: if model.is_none() {
                route_account.map(Some)
            } else {
                Some(None)
            },
            slot: Some(SlotOrigin {
                key: format!("scout:{teammate_id}:{chosen}"),
                sealed: true,
                ..Default::default()
            }),
            ..Default::default()
        };
        match send(job, origin) {
            Ok(started) => AskResult::Started {
                mission_id: started.turn.unwrap_or_else(|| started.conversation_id.clone()),
                run_id: started.conversation_id,
            },
            Err(why) => {
                if why.contains("already running") {
                    AskResult::Refused("Scout is still reading its last look.".into())
                } else {
                    AskResult::Refused(why)
                }
            }
        }
    }
}

impl ScoutDeps for ScoutHostDeps {
    fn files(&self) -> ScoutFiles {
        ScoutFiles::Store(self.store.clone())
    }

    fn now(&self) -> DateTime<FixedOffset> {
        let now = Local::now().fixed_offset();
        let skew = self.skew_ms.load(Ordering::Relaxed);
        if skew == 0 {
            now
        } else {
            now + chrono::Duration::milliseconds(skew)
        }
    }

    fn log_time(&self, at: DateTime<FixedOffset>) -> DateTime<FixedOffset> {
        local_log_time(at)
    }

    fn github(&self) -> Result<Option<ScoutGithub>, ScoutGithubUnread> {
        let Some(folder) = self.workspace_folder() else {
            return Ok(None);
        };
        let hook = self
            .gh_hook
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let mut unread_why: Option<ScoutGithubUnread> = None;
        let gh_fn = |args: &[&str], cwd: &Path| -> Result<String, GhError> {
            match &hook {
                Some(cb) => cb(args, cwd),
                None => default_gh(args, cwd),
            }
        };
        let res = read_scout_github(
            &folder,
            gh_fn,
            Some("@me"),
            Some(&mut |why| {
                unread_why = Some(why);
            }),
        );
        if let Some(gh) = res {
            Ok(Some(gh))
        } else if let Some(why) = unread_why {
            Err(why)
        } else {
            Ok(None)
        }
    }

    fn waiting(&self) -> Result<Vec<WaitingCard>, String> {
        let list = crate::engine_api::api().waiting();
        Ok(list
            .into_iter()
            .map(|req| {
                let teammate_id = crate::people::owner_of(&self.store, &req.mission_id);
                let name = teammate_id
                    .as_deref()
                    .and_then(|id| self.teammate_name(id));
                WaitingCard {
                    approval_id: req.approval_id,
                    mission_id: req.mission_id,
                    summary: req.summary,
                    requested_at: req.requested_at,
                    teammate_id,
                    name,
                }
            })
            .collect())
    }

    fn failed_turn(&self, mission_id: &str) -> Result<Option<FailedTurn>, String> {
        let Some(path) = self.mission_path(mission_id) else {
            return Ok(None);
        };
        let transcript = ledger::read_transcript(&path);
        if !transcript.failed {
            return Ok(None);
        }
        let meta = ledger::read_metadata(&path);
        let owner = crate::people::owner_of(&self.store, mission_id);
        let name = owner.as_deref().and_then(|id| self.teammate_name(id));
        let why = transcript.items.iter().rev().find_map(|item| match item {
            Item::Note { level, text } if level == "error" && !text.trim().is_empty() => {
                Some(text.clone())
            }
            _ => None,
        });
        Ok(Some(FailedTurn {
            mission_id: mission_id.to_owned(),
            asked: meta.map(|m| m.prompt).unwrap_or_default(),
            teammate_id: owner,
            name,
            why,
        }))
    }

    fn continues_from(&self, mission_id: &str) -> Result<Option<String>, String> {
        let Some(path) = self.mission_path(mission_id) else {
            return Ok(None);
        };
        Ok(ledger::read_metadata(&path).and_then(|m| m.parent))
    }

    fn team(&self) -> Result<Vec<ScoutTeammate>, String> {
        let file = crate::people::team(&self.store)?;
        let rows = file["teammates"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        Ok(rows
            .iter()
            .filter_map(|row| {
                let teammate_id = row["teammateId"].as_str()?.to_owned();
                let name = row["name"].as_str()?.to_owned();
                let role = row["roleTitle"]
                    .as_str()
                    .or_else(|| row["role"].as_str())
                    .unwrap_or("Custom")
                    .to_owned();
                Some(ScoutTeammate {
                    teammate_id,
                    name,
                    role,
                })
            })
            .collect())
    }

    fn ask(&self, teammate_id: &str, prompt: &str, model: Option<&str>) -> AskResult {
        self.ask_through(teammate_id, prompt, model, |job, origin| {
            crate::engine_api::api().send(job, origin)
        })
    }

    fn stop(&self, run_id: &str) {
        let _ = crate::engine_api::api().stop(run_id);
    }

    fn next_free_model(&self, teammate_id: &str, tried: &[String]) -> Option<String> {
        let entry = self.teammate_entry(teammate_id)?;
        let route = entry.get("route")?;
        let runtime = route.get("runtime").and_then(Value::as_str)?;
        let model = route.get("model").and_then(Value::as_str);
        if !is_free_route(runtime, model) {
            return None;
        }
        FREE_MODELS_BEST_FIRST
            .iter()
            .find(|&&id| Some(id) != model && !tried.iter().any(|t| t == id))
            .map(|&id| id.to_owned())
    }

    fn look_status(&self, mission_id: &str) -> super::LookStatus {
        let Some(path) = self.mission_path(mission_id) else { return super::LookStatus::Unknown };
        let Some(recovered) = look_records(&path, mission_id) else { return super::LookStatus::Unknown };
        let events = || look_events(&recovered);
        if matches!(ledger::RunEnd::latest(events()), Some(ledger::RunEnd::Completed)) {
            return super::LookStatus::Ended;
        }
        if let Some(why) = events().rev().take_while(|e| e["type"] != "run.started").find_map(|e| {
            (e["type"] == "adapter.diagnostic").then(|| provider_refusal(&e["payload"])).flatten()
        }) {
            return super::LookStatus::Refused(why.to_owned());
        }
        if ledger::RunEnd::latest(events()).is_some() {
            super::LookStatus::Ended
        } else {
            super::LookStatus::Running
        }
    }

    fn answer_of(&self, mission_id: &str) -> AnswerResult {
        let Some(path) = self.mission_path(mission_id) else {
            return AnswerResult::Failed("Scout’s look left no record to read.".into());
        };
        let transcript = ledger::read_transcript(&path);
        let stopped = transcript
            .items
            .iter()
            .any(|item| matches!(item, Item::Note { text, .. } if text == "Stopped"));
        let completed = !transcript.failed && !transcript.running && !stopped;
        let last_text = transcript
            .items
            .iter()
            .rev()
            .find_map(|item| match item {
                Item::Assistant { text, .. } if !text.trim().is_empty() => Some(text.trim()),
                _ => None,
            })
            .map(str::to_owned);
        if completed && let Some(text) = last_text {
            return AnswerResult::Text(text);
        }
        if completed {
            return AnswerResult::Failed("Scout’s model said nothing.".into());
        }
        let why = transcript.items.iter().rev().find_map(|item| match item {
            Item::Note { level, text } if level == "error" && !text.trim().is_empty() => {
                Some(clip_chars(text, ANSWER_ERR_MAX_CHARS))
            }
            _ => None,
        });
        match why {
            Some(reason) => AnswerResult::Failed(format!("Scout’s model did not answer: {reason}")),
            None => AnswerResult::Failed("Scout’s model did not answer.".into()),
        }
    }

    fn make_teammate(&self, route: &ScoutRoute) -> Result<String, String> {
        let file = crate::people::team(&self.store)?;
        let rows = file["teammates"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        if let Some(before) = rows.iter().find(|mate| {
            mate["role"].as_str() == Some("Custom")
                && mate["roleTitle"].as_str() == Some("Keeps watch")
        }) && let Some(id) = before["teammateId"].as_str()
        {
            return Ok(id.to_owned());
        }
        let taken: HashSet<String> = rows
            .iter()
            .filter_map(|mate| mate["name"].as_str())
            .map(|n| n.to_lowercase())
            .collect();
        let name = SCOUT_NAMES
            .iter()
            .find(|&&candidate| !taken.contains(&candidate.to_lowercase()))
            .map(|&s| s.to_owned())
            .unwrap_or_else(|| format!("Scout {}", rows.len() + 1));

        let mut route_json = json!({
            "runtime": route.runtime,
            "model": route.model,
            "mode": "ask"
        });
        if let Some(account) = &route.account {
            route_json["account"] = json!(account);
        }
        crate::people::save_teammate_id(
            &self.store,
            json!({
                "name": name,
                "hue": "teal",
                "role": "Custom",
                "roleTitle": "Keeps watch",
                "route": route_json
            }),
        )
    }

    fn teammate_exists(&self, teammate_id: &str) -> Result<bool, String> {
        let file = crate::people::team(&self.store)?;
        let rows = file["teammates"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        Ok(rows
            .iter()
            .any(|mate| mate["teammateId"].as_str() == Some(teammate_id)))
    }

    fn folder_mark(&self) -> Option<String> {
        let folder = self.workspace_folder()?;
        let hook = self
            .git_hook
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        folder_mark_of(&folder, |args, cwd| match &hook {
            Some(cb) => cb(args, cwd),
            None => default_git(args, cwd),
        })
    }

    fn run_check(&self) -> Option<FolderCheckResult> {
        let folder = self.workspace_folder()?;
        let ws_id = crate::workspace_settings::workspace_id_for(&folder);
        let command = crate::edit_check::check_command_for(&self.store, Some(&ws_id))?;
        let (passed, lines) = run_check_in(&command, &folder);
        Some(FolderCheckResult {
            command,
            passed,
            lines,
        })
    }

    fn has_check_support(&self) -> bool {
        let Some(folder) = self.workspace_folder() else {
            return false;
        };
        let ws_id = crate::workspace_settings::workspace_id_for(&folder);
        crate::edit_check::check_command_for(&self.store, Some(&ws_id)).is_some()
    }

    fn workspace_id(&self) -> Option<String> {
        self.workspace_folder()
            .map(|folder| crate::workspace_settings::workspace_id_for(&folder))
    }

    fn folder_busy(&self) -> bool {
        !crate::engine_api::api().running().is_empty()
    }

    fn person_busy(&self) -> bool {
        for mission_id in crate::engine_api::api().running() {
            let Some(path) = self.mission_path(&mission_id) else {
                continue;
            };
            if let Some(meta) = ledger::read_metadata(&path)
                && meta.started_by_kind.is_none()
            {
                return true;
            }
        }
        false
    }

    fn brief_facts(&self, since: &str, looks: &[String]) -> Option<BriefRuns> {
        let from_dt = DateTime::parse_from_rfc3339(since).ok()?;
        let from_ts: SystemTime = from_dt.into();
        let own: HashSet<&str> = looks.iter().map(String::as_str).collect();
        let mut ended: Vec<(String, SystemTime, PathBuf)> = self
            .list_mission_files()
            .into_iter()
            .filter(|(id, mtime, _)| *mtime >= from_ts && !own.contains(id.as_str()))
            .collect();
        ended.sort_by(|a, b| b.1.cmp(&a.1));
        let more = ended.len() > BRIEF_MAX_MISSIONS;
        let mut finished = 0u32;
        let mut failed = 0u32;
        for (_, _, path) in ended.into_iter().take(BRIEF_MAX_MISSIONS) {
            let transcript = ledger::read_transcript(&path);
            let stopped = transcript
                .items
                .iter()
                .any(|item| matches!(item, Item::Note { text, .. } if text == "Stopped"));
            if transcript.failed {
                failed += 1;
            } else if !transcript.running && !stopped {
                finished += 1;
            }
        }
        Some(BriefRuns {
            finished,
            failed,
            more,
        })
    }

    fn changed(&self, state: &ScoutState) {
        *self
            .latest_state
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(state.clone());
        self.state_seq.fetch_add(1, Ordering::Release);
        if let Some(wake)=self.change_waker.lock().unwrap_or_else(|e|e.into_inner()).clone(){wake();}
        let _=crate::engine_api::api().alert_event(crate::phone_alert_owner::Event::ScoutState{
            quiet:state.settings.quiet.map(|q|[q.from,q.to]),
            cards:state.cards.iter().map(|c|c.card_id.clone()).collect(),
        });
    }

    fn raised(&self,cards:&[ScoutCard]){
        use crate::phone_alerts::{CardUrgency,NewScoutCard};
        use super::types::ScoutUrgency;
        let cards=cards.iter().map(|card|NewScoutCard{
            card_id:card.card_id.clone(),key:card.fact.key.clone(),
            urgency:match card.fact.urgency {ScoutUrgency::Now=>CardUrgency::Now,ScoutUrgency::Soon=>CardUrgency::Soon,ScoutUrgency::Later=>CardUrgency::Later}
        }).collect();
        let _=crate::engine_api::api().alert_event(crate::phone_alert_owner::Event::ScoutRaised{cards});
    }

    fn held_alerts(&self,since_ms:i64)->Vec<super::log::ScoutHeldAlert>{
        crate::engine_api::api().alert_held_since(since_ms)
    }
    fn held_alerts_checked(&self,since_ms:i64)->Result<Vec<super::log::ScoutHeldAlert>,String>{
        #[cfg(any(test,feature="test-hooks"))]
        if let Some(hook)=self.held_hook.lock().unwrap_or_else(|e|e.into_inner()).clone(){return hook(since_ms);}
        crate::engine_api::api().alert_held_since_checked(since_ms)
    }

    fn notify(&self, card: &ScoutCard) {
        self.pending_notifications
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(card.clone());
    }

    fn has_fixes(&self) -> bool {
        self.has_workspace_folder()
    }

    fn fix_prepare(&self, req: &FixPrepareReq) -> ScoutFixOutcome {
        let Some(folder) = self.workspace_folder() else {
            return ScoutFixOutcome::Unfixed {
                why: NO_WORKSPACE_MESSAGE.into(),
                mission_id: None,
            };
        };
        self.init_fixes(None)
            .prepare(&super::fix::FixPrepareInput {
                fix_id: req.fix_id.clone(),
                teammate_id: req.teammate_id.clone(),
                name: req.name.clone(),
                command: req.command.clone(),
                folder,
            })
    }

    fn fix_apply(&self, fix_id: &str) -> FixApplyResult {
        self.init_fixes(None).apply(fix_id)
    }

    fn fix_check_folder(&self,fix_id:&str,folder:&Path)->Result<(),String>{
        self.init_fixes(None).check_folder(fix_id,folder)
    }

    fn fix_ready_to_apply(&self,fix_id:&str,folder:&Path)->Result<(),String>{
        self.init_fixes(None).ready_to_apply(fix_id,folder)
    }

    fn fix_apply_in(&self,fix_id:&str,folder:&Path)->Result<FixApplyResult,String>{
        self.init_fixes(None).apply_in(fix_id,folder)
    }
    fn fix_discard(&self, fix_id: &str) {
        self.init_fixes(None).discard(fix_id);
    }

    fn fix_stop(&self, why: &str) {
        self.init_fixes(None).stop(why);
    }

    fn on_fix_run_ended(&self, mission_id: &str) {
        if let Some(fixes) = self.fixes.get() {
            fixes.on_run_ended(mission_id);
        }
    }

    fn reconcile_fix_ends(&self) {
        if let Some(fixes) = self.fixes.get() {
            fixes.reconcile_waiting();
        }
    }

    fn has_comments(&self) -> bool {
        self.has_workspace_folder()
    }

    fn read_comments(
        &self,
        watch: &CommentWatch,
        team: &[ScoutTeammate],
        at: &str,
    ) -> CommentReadResult {
        let Some(folder) = self.workspace_folder() else {
            return CommentReadResult {
                watch: watch.clone(),
                facts: Vec::new(),
            };
        };
        let hook = self
            .gh_hook
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        self.comment_reader.read(
            |args, cwd| match &hook {
                Some(cb) => cb(args, cwd),
                None => default_gh(args, cwd),
            },
            &folder,
            watch,
            team,
            at,
        )
    }

    fn last_teammate(&self) -> Option<String> {
        // Of the open project alone: a comment on it is no work for a teammate last seen in another one.
        let here = self.workspace_folder().map(|folder| crate::workspace_settings::workspace_id_for(&folder))?;
        let scout_id = read_kept_with(&self.files(), |p| std::fs::read_to_string(p), |_| {}).settings.teammate_id;
        let mut recent = self.list_mission_files();
        recent.sort_by(|a, b| b.1.cmp(&a.1));
        recent
            .into_iter()
            .filter_map(|(mission_id, _, path)| Some((crate::people::owner_of(&self.store, &mission_id)?, path)))
            .filter(|(owner, _)| Some(owner) != scout_id.as_ref())
            .take(BRIEF_MAX_MISSIONS)
            .find(|(_, path)| ledger::read_metadata(path).is_some_and(|m| m.workspace_id.as_deref() == Some(here.as_str())))
            .map(|(owner, _)| owner)
    }

    fn post_comment(&self, repository: &str, number: u64, message: &str) -> Result<String, String> {
        let Some(folder) = self.workspace_folder() else {
            return Err(NO_WORKSPACE_MESSAGE.to_owned());
        };
        let hook = self
            .gh_input_hook
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        run_post_comment(
            |args, cwd, input| match &hook {
                Some(cb) => cb(args, cwd, input),
                None => default_gh_input(args, cwd, input),
            },
            &folder,
            repository,
            number,
            message,
        )
    }

    fn comment_answer(&self, mission_id: &str) -> Option<CommentAnswer> {
        let Some(path) = self.mission_path(mission_id) else {
            return Some(CommentAnswer::Failed(
                "The teammate’s turn left no record to read.".to_owned(),
            ));
        };
        let transcript = ledger::read_transcript(&path);
        if transcript.running {
            return None;
        }
        let stopped = transcript
            .items
            .iter()
            .any(|item| matches!(item, Item::Note { text, .. } if text == "Stopped"));
        let completed = !transcript.failed && !stopped;
        let last_text = transcript
            .items
            .iter()
            .rev()
            .find_map(|item| match item {
                Item::Assistant { text, .. } if !text.trim().is_empty() => Some(text.trim()),
                _ => None,
            })
            .map(str::to_owned);
        if completed && let Some(text) = last_text {
            return Some(CommentAnswer::Text(text));
        }
        if completed {
            return Some(CommentAnswer::Failed(
                "The teammate did not leave an answer.".to_owned(),
            ));
        }
        let why = transcript.items.iter().rev().find_map(|item| match item {
            Item::Note { level, text } if level == "error" && !text.trim().is_empty() => {
                Some(clip_chars(text, ANSWER_ERR_MAX_CHARS))
            }
            _ => None,
        });
        let failed = why.unwrap_or_else(|| {
            if stopped {
                "Stopped.".to_owned()
            } else {
                "The turn ended without an answer.".to_owned()
            }
        });
        Some(CommentAnswer::Failed(failed))
    }
}

/// asking-scout.ts `asksScout`: whether a turn with this teammate is a question to Scout. The person's own turn and a
/// voice call are; a turn another app started through Locust's MCP door with its own work is not, and runs as any
/// teammate's turn does, in the mode and folder it was sent with (found 9 Nov 2026: a review handed to Scout's
/// OpenCode teammate ran sealed in Ask with every tool refused, while the door replied it ran in Auto).
pub fn asks_scout(teammate_id: &str, scout_teammate_id: Option<&str>, started_by: Option<&Value>) -> bool {
    if scout_teammate_id != Some(teammate_id) {
        return false;
    }
    !started_by.is_some_and(|by| by["kind"] == "mcp" && by["via"] != "voice")
}

/// When a person sends a turn to Scout's teammate (`askingScout` in `main/index.ts`), it runs
/// sealed in Ask on its own `scout-chat:<teammateId>` slot with `why_brief()` instructions.
/// A turn that is not a question to Scout (`asks_scout`) has none.
pub fn asking_scout_slot(store: &Store, teammate_id: &str, started_by: Option<&Value>) -> Option<SlotOrigin> {
    if let Some(scout) = active_hosts_at(store.root())
        .into_iter()
        .find(|s| s.teammate_id().as_deref() == Some(teammate_id))
    {
        if !asks_scout(teammate_id, Some(teammate_id), started_by) {
            return None;
        }
        return Some(SlotOrigin {
            key: format!("scout-chat:{teammate_id}"),
            instructions: Some(scout.why_brief()),
            sealed: true,
            ..Default::default()
        });
    }
    let files = ScoutFiles::Store(store.clone());
    let now = Local::now().fixed_offset();
    let kept = read_kept_with(&files, |p| std::fs::read_to_string(p), std::thread::sleep);
    if !asks_scout(teammate_id, kept.settings.teammate_id.as_deref(), started_by) {
        return None;
    }
    let (entries, _) = load_log_with(&files, |p| std::fs::read_to_string(p));
    let brief = scout_log_brief_in(&entries, &[], now, &local_log_time);
    Some(SlotOrigin {
        key: format!("scout-chat:{teammate_id}"),
        instructions: Some(brief),
        sealed: true,
        ..Default::default()
    })
}

/// Live native Scout host owning a `Scout` engine + `ScoutHostDeps` registration.
pub struct ScoutHost {
    store: Store,
    pub deps: Arc<ScoutHostDeps>,
    pub scout: Arc<Scout>,
}

impl ScoutHost {
    pub fn matches_store(&self,store:&Store)->bool{
        self.store.root()==store.root()&&self.store.electron()==store.electron()
    }
    pub fn start(store: Store) -> Self {
        let deps = ScoutHostDeps::new(store.clone());
        let scout = Scout::new(deps.clone());
        register_host(&store, &scout);
        Self { store, deps, scout }
    }

    pub fn start_with_scheduler(
        store: Store,
        scheduler: Arc<dyn ScoutScheduler>,
    ) -> Self {
        let deps = ScoutHostDeps::new(store.clone());
        deps.init_fixes(Some(scheduler.clone()));
        let scout = Scout::with_scheduler(deps.clone(), scheduler);
        register_host(&store, &scout);
        Self { store, deps, scout }
    }
}

impl Drop for ScoutHost {
    fn drop(&mut self) {
        self.scout.dispose();
        unregister_host(&self.store, &self.scout);
    }
}
