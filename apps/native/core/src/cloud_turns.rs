//! Cloud computer turns (`apps/desktop/src/main/cloud-turns.ts`,
//! `apps/desktop/src/shared/cloud-computer.ts`, and `applyHere`/`carriedPath`
//! from `apps/desktop/src/main/cloud-computer.ts`):
//! manages a conversation's copy on a repository's cloud computer, keeps its
//! change there until Apply / Discard / Pull Request, and carries only
//! `.locust/attachments/` files into the copy.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use chrono::{DateTime, Months, Utc};
use regex::Regex;
use serde_json::{Value, json};

use crate::cloud_tasks::{Ran, Runner, folder_on_github};
use crate::folder_commit::branch_from_subject;

pub const CLOUD_TASK_ROOT: &str = "/workspaces/.locust";
const MAX_TURNS: usize = 500;
const PREPARE_RECEIPT_FAILED: &str = "Locust could not save this cloud turn. Nothing was sent.";
pub(crate) const ALREADY_ADMITTED: &str = "That cloud turn was already recorded. It was not sent again.";
const READY_FOR: Duration = Duration::from_secs(10 * 60);
const CLOUD_IDLE_MS: i64 = 600_000;

fn version_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[0-9]+\.[0-9]+\.[0-9]+$").expect("version regex"))
}

fn task_id_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^t_[a-z0-9]{6,32}$").expect("task id regex"))
}

pub fn safe_branch_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 200
        && !name.starts_with('-')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'/' | b'-'))
}

pub fn cloud_task_dir(task_id: &str) -> Result<String, String> {
    if !task_id_re().is_match(task_id) {
        return Err("That is not a task Locust made.".into());
    }
    Ok(format!("{CLOUD_TASK_ROOT}/{task_id}"))
}

/// Under `.locust/attachments/` and nowhere else, with no step back out.
pub fn carried_path(path: &str) -> bool {
    const PREFIX: &str = ".locust/attachments/";
    if !path.starts_with(PREFIX) || path.contains('\\') {
        return false;
    }
    path[PREFIX.len()..]
        .split('/')
        .all(|part| !part.is_empty() && part != "." && part != "..")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CloudComputerState {
    Available,
    Starting,
    Stopped,
    Other,
}

pub fn cloud_state_of(state: &str) -> CloudComputerState {
    match state.to_ascii_lowercase().as_str() {
        "available" => CloudComputerState::Available,
        "shutdown" | "shuttingdown" | "archived" => CloudComputerState::Stopped,
        "starting" | "provisioning" | "queued" | "created" | "rebuilding" => {
            CloudComputerState::Starting
        }
        _ => CloudComputerState::Other,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CloudAgent {
    Claude,
    Codex,
}

impl CloudAgent {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CloudStartPhase {
    CloudMaking,
    CloudWaking,
    CloudInstalling,
    CloudBringing,
}

impl CloudStartPhase {
    /// Electron shared/start-phase.ts:27–34, used by the starting live line.
    pub fn label(self, runtime: &str) -> String {
        match self {
            Self::CloudMaking => "Making your cloud computer, about a minute".into(),
            Self::CloudWaking => "Waking your cloud computer, about a minute and a half".into(),
            Self::CloudInstalling => format!("Setting up {runtime} on your cloud computer"),
            Self::CloudBringing => "Bringing this folder to your cloud computer".into(),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::CloudMaking => "cloud-making",
            Self::CloudWaking => "cloud-waking",
            Self::CloudInstalling => "cloud-installing",
            Self::CloudBringing => "cloud-bringing",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Codespace {
    pub name: String,
    pub display_name: String,
    pub state: String,
    pub repository: String,
    pub last_used_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CloudChangeFile {
    pub path: String,
    pub added: u64,
    pub removed: u64,
    pub binary: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudChange {
    /// git's own bytes: a file in Latin-1 or Shift-JIS is brought home as it is.
    pub patch: Vec<u8>,
    pub files: Vec<CloudChangeFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CloudPullRequest {
    pub number: u64,
    pub url: String,
    pub into: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CloudTurnState {
    Working,
    There,
    Home,
    Pr,
    None,
    Carried,
    Discarded,
    Failed,
}

impl CloudTurnState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::There => "there",
            Self::Home => "home",
            Self::Pr => "pr",
            Self::None => "none",
            Self::Carried => "carried",
            Self::Discarded => "discarded",
            Self::Failed => "failed",
        }
    }

    fn from_str(s: &str) -> Self {
        match s {
            "working" => Self::Working,
            "there" => Self::There,
            "home" => Self::Home,
            "pr" => Self::Pr,
            "none" => Self::None,
            "carried" => Self::Carried,
            "discarded" => Self::Discarded,
            _ => Self::Failed,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CloudTurnOutcome {
    Home,
    Pr,
    Discarded,
}

impl CloudTurnOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Pr => "pr",
            Self::Discarded => "discarded",
        }
    }

    fn from_str(s: &str) -> Option<Self> {
        match s {
            "home" => Some(Self::Home),
            "pr" => Some(Self::Pr),
            "discarded" => Some(Self::Discarded),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PublicCloudTurn {
    pub mission_id: String,
    pub codespace: String,
    pub repo: String,
    pub branch: Option<String>,
    pub task_id: String,
    pub state: CloudTurnState,
    pub files: Option<Vec<CloudChangeFile>>,
    pub applied_at: Option<String>,
    pub problem: Option<String>,
    pub pull_request: Option<CloudPullRequest>,
    pub open_pull_request: Option<CloudPullRequest>,
    pub outcome: Option<CloudTurnOutcome>,
}

/// shared/cloud-computer.ts:74–76: a change sent to GitHub is not on this disk.
pub fn cloud_files_here(turn: Option<&PublicCloudTurn>) -> bool {
    turn.is_none_or(|turn| matches!(turn.state, CloudTurnState::Home | CloudTurnState::None)
        || (turn.state == CloudTurnState::Carried && turn.outcome == Some(CloudTurnOutcome::Home)))
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CloudSetup {
    pub repo: String,
    pub branch: Option<String>,
    pub permission: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CloudSignIn {
    pub computer: String,
    pub repo: String,
    pub agent: CloudAgent,
}

/// Public progress from the explicit sign-in operation, not a background UI refresh.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CloudSignInStep {
    Waking,
    Installing,
    Opening,
    Waiting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CloudAgentState {
    SignedIn,
    SignedOut,
}

impl CloudAgentState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SignedIn => "signed-in",
            Self::SignedOut => "signed-out",
        }
    }
}

pub struct CloudSignInHooks<'a> {
    pub open: &'a mut dyn FnMut(&str) -> Result<(), ()>,
    pub waiting: &'a mut dyn FnMut(),
    pub cancelled: &'a dyn Fn() -> bool,
}

pub struct CloudSignInInput<'a> {
    pub name: &'a str,
    pub agent: CloudAgent,
    pub version: Option<&'a str>,
    pub open: &'a mut dyn FnMut(&str) -> Result<(), ()>,
    pub step: &'a mut dyn FnMut(CloudSignInStep),
    pub cancelled: &'a dyn Fn() -> bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CloudPrepared {
    Ok {
        dir: String,
        codespace: String,
        bin: Option<String>,
    },
    Err {
        message: String,
        setup: Option<CloudSetup>,
        sign_in: Option<CloudSignIn>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettleTarget {
    Here,
    PullRequest,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PullRequestTarget {
    New {
        from: Option<String>,
        wanted: String,
    },
    Add {
        branch: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushedBranch {
    pub branch: String,
    pub into: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenedPullRequest {
    pub number: u64,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CarriedFile {
    pub path: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentInstalled {
    pub version: String,
    pub bin: String,
}

/// A cloud provider distinguishes permission from an ordinary failure: only permission opens the
/// cloud-setup recovery flow, never arbitrary text from a failed command.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CloudComputerError {
    Permission(String),
    /// The folder has no GitHub repository to copy (cloud-turns.ts:274-277): said, with nothing to try again.
    NotOnGitHub(String),
    Other(String),
}

impl CloudComputerError {
    /// Its words for the person, whichever it is.
    pub fn words(self) -> String {
        match self { Self::Permission(words) | Self::NotOnGitHub(words) | Self::Other(words) => words }
    }

    fn into_prepare(self, repo: &str, branch: Option<&str>) -> CloudPrepared {
        let (message, setup) = match self {
            Self::Permission(message) => (
                message,
                Some(CloudSetup {
                    repo: repo.to_owned(),
                    branch: branch.map(str::to_owned),
                    permission: true,
                }),
            ),
            Self::NotOnGitHub(message) | Self::Other(message) => (message, None),
        };
        CloudPrepared::Err { message, setup, sign_in: None }
    }
}

fn whole_agent_path(path: &str) -> bool {
    path.strip_prefix('/').is_some_and(|tail| {
        !tail.is_empty()
            && tail.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'/' | b'-')
            })
    })
}

pub trait CloudComputers {
    fn find(&self, repo: &str) -> Result<Option<Codespace>, CloudComputerError>;
    fn make(&self, repo: &str, branch: Option<&str>) -> Result<String, CloudComputerError>;
    fn when_ready(&self, name: &str) -> Result<(), String>;
    fn ensure_open_code(&self, name: &str, version: &str) -> Result<String, String>;
    fn ensure_agent(
        &self,
        name: &str,
        agent: CloudAgent,
        version: &str,
    ) -> Result<AgentInstalled, String>;
    fn agent_signed_in(&self, name: &str, agent: CloudAgent) -> Result<bool, String>;
    fn bring(&self, name: &str, repo: &str, folder: &Path, task_id: &str)
    -> Result<String, String>;
    fn counts(&self, name: &str, task_id: &str, base: &str)
    -> Result<Vec<CloudChangeFile>, String>;
    fn change(&self, name: &str, task_id: &str, base: &str) -> Result<CloudChange, String>;
    fn settle(&self, name: &str, task_id: &str, went: SettleTarget) -> Result<String, String>;
    fn discard(&self, name: &str, task_id: &str, base: &str) -> Result<(), String>;
    fn carry(&self, name: &str, task_id: &str, files: &[CarriedFile]) -> Result<(), String>;
    fn push_change(
        &self,
        name: &str,
        repo: &str,
        task_id: &str,
        base: &str,
        target: &PullRequestTarget,
        message: &str,
    ) -> Result<PushedBranch, String>;
    fn open_pull_request(
        &self,
        repo: &str,
        head: &str,
        base: &str,
        title: &str,
        body: &str,
    ) -> Result<OpenedPullRequest, String>;
    fn pull_request_open(&self, repo: &str, number: u64) -> Result<bool, String>;
    fn drop_branch(&self, repo: &str, branch: &str) -> Result<(), String>;
}

#[derive(Debug, Clone)]
pub struct PrepareInput<'a> {
    pub mission_id: &'a str,
    pub folder: &'a Path,
    pub follows: Option<&'a str>,
    pub open_code_version: Option<&'a str>,
    pub agent: Option<(CloudAgent, Option<&'a str>)>,
    pub set_up: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CloudTurnAction {
    Ok { turn: PublicCloudTurn },
    Err { message: String },
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CloudPullRequestAction {
    Ok { turn: PublicCloudTurn, added: bool },
    Err { message: String },
}

#[derive(Debug, Clone)]
struct StoredPr {
    number: u64,
    url: String,
    branch: String,
    into: String,
}

#[derive(Debug, Clone)]
struct StoredTask {
    task_id: String,
    codespace: String,
    repo: String,
    branch: Option<String>,
    folder: String,
    base: String,
    created_at: String,
    pull_request: Option<StoredPr>,
}

#[derive(Debug, Clone)]
struct StoredTurn {
    mission_id: String,
    task_id: String,
    began: Option<String>,
    state: CloudTurnState,
    files: Option<Vec<CloudChangeFile>>,
    applied_at: Option<String>,
    problem: Option<String>,
    pull_request: Option<CloudPullRequest>,
    outcome: Option<CloudTurnOutcome>,
    at: String,
}

#[derive(Debug, Clone, Default)]
struct CloudStore {
    tasks: BTreeMap<String, StoredTask>,
    turns: BTreeMap<String, StoredTurn>,
    usage: UsageMonths,
    use_since: Option<String>,
    agents: BTreeMap<String, BTreeMap<String, CloudAgentState>>,
}

type UsageSpan = (String, String);
type UsageMonths = BTreeMap<String, BTreeMap<String, Vec<UsageSpan>>>;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CloudUsage {
    pub hours: f64,
    pub words: String,
    pub by_computer: BTreeMap<String, f64>,
    pub since: Option<String>,
}

fn time(value: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(value).ok().map(|t| t.with_timezone(&Utc))
}

fn cloud_month(at: DateTime<Utc>) -> String {
    at.format("%Y-%m").to_string()
}

fn hours(spans: &[UsageSpan], now: DateTime<Utc>) -> f64 {
    let mut spans: Vec<_> = spans.iter().filter_map(|(from, to)| {
        let from = time(from)?.timestamp_millis();
        let to = time(to)?.timestamp_millis();
        (to >= from).then_some((from, to))
    }).collect();
    spans.sort_unstable();
    let until = now.timestamp_millis();
    let mut open: Option<(i64, i64)> = None;
    let mut counted = 0_i64;
    for (from, to) in spans {
        let end = to.saturating_add(CLOUD_IDLE_MS).min(until).max(from);
        if let Some((start, last)) = open {
            if from <= last {
                open = Some((start, last.max(end)));
                continue;
            }
            counted += last - start;
        }
        open = Some((from, end));
    }
    if let Some((from, to)) = open {
        counted += to - from;
    }
    counted as f64 / 3_600_000.0
}

pub fn hours_words(hours: f64) -> String {
    if hours < 0.1 {
        "a few minutes".into()
    } else if hours < 1.0 {
        format!("{} minutes", (hours * 60.0).round())
    } else if hours < 10.0 {
        format!("{:.1} hours", (hours * 10.0).round() / 10.0)
    } else {
        format!("{} hours", hours.round())
    }
}

/// Cloud Settings and setup use owned provider records, never arbitrary names.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CloudComputerReading {
    pub computer: Codespace,
    pub agents: BTreeMap<String, CloudAgentState>,
    pub hours_this_month: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CloudComputerListing {
    pub computers: Vec<CloudComputerReading>,
    pub usage: Option<CloudUsage>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CloudFolder {
    pub repo: String,
    pub branch: Option<String>,
    pub computer: Option<CloudComputerReading>,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CloudSetupStep {
    Making,
    Readying,
    Installing,
    SigningIn,
    Ready,
}

pub struct CloudComputerSetupInput<'a> {
    pub folder: &'a Path,
    pub reviewed_repo: &'a str,
    pub open_code_version: Option<&'a str>,
    pub agent: Option<(CloudAgent, Option<&'a str>)>,
    pub open: &'a mut dyn FnMut(&str) -> Result<(), ()>,
    pub step: &'a mut dyn FnMut(CloudSetupStep, bool),
    pub cancelled: &'a dyn Fn() -> bool,
}

/// Locust's recorded time, not GitHub's bill. Reading it never wakes a provider.
pub fn recorded_usage(file: &Path, now: DateTime<Utc>) -> Option<CloudUsage> {
    usage_from_store(&read_store_at(file), now)
}

fn usage_from_store(store: &CloudStore, now: DateTime<Utc>) -> Option<CloudUsage> {
    let month = cloud_month(now);
    let computers = store.usage.get(&month)?;
    if computers.is_empty() {
        return None;
    }
    let by_computer: BTreeMap<_, _> = computers.iter().map(|(name, spans)| {
        (name.clone(), hours(spans, now))
    }).collect();
    let hours = by_computer.values().sum();
    Some(CloudUsage {
        hours,
        words: hours_words(hours),
        by_computer,
        since: store.use_since.as_ref().filter(|s| time(s).is_some_and(|at| cloud_month(at) == month)).cloned(),
    })
}

#[derive(Debug, Clone)]
struct ReadyEntry {
    version: String,
    at: Instant,
    bin: Option<String>,
}

/// Applies a patch to `folder` via `--check --binary` then `--binary`, cleaning up the temp patch file.
pub fn apply_here(
    folder: &Path,
    patch: &[u8],
    git_run: &dyn Fn(&[&str], &Path) -> Result<Ran, String>,
) -> Result<(), String> {
    if patch.trim_ascii().is_empty() {
        return Ok(());
    }
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let patch_file =
        std::env::temp_dir().join(format!("locust-cloud-{}-{n}.patch", std::process::id()));
    fs::write(&patch_file, patch).map_err(|e| e.to_string())?;
    let path_str = patch_file.to_string_lossy().to_string();
    // The patch names files from the top of the repository. In a folder inside it, git leaves out the others without a
    // word, and the whole change would then be called home.
    let top = git_run(&["rev-parse", "--show-toplevel"], folder)
        .ok().filter(|ran| ran.code == 0).map(|ran| PathBuf::from(ran.stdout.trim())).filter(|top| top.is_dir());
    let folder = top.as_deref().unwrap_or(folder);
    let result = (|| {
        let check = git_run(&["apply", "--check", "--binary", &path_str], folder)?;
        if check.code != 0 {
            let why = last_word(&check);
            return Err(format!(
                "It no longer fits this folder: {why}. Show the change to take what you need by hand."
            ));
        }
        let applied = git_run(&["apply", "--binary", &path_str], folder)?;
        if applied.code != 0 {
            let why = last_word(&applied);
            return Err(format!("It could not be applied: {why}"));
        }
        Ok(())
    })();
    let _ = fs::remove_file(&patch_file);
    result
}

fn last_word(ran: &Ran) -> String {
    let combined = format!("{}\n{}", ran.stdout, ran.stderr);
    combined
        .lines()
        .map(str::trim)
        .filter(|part| {
            !part.is_empty() && !part.to_ascii_lowercase().starts_with("shell closed: exit status")
        })
        .last()
        .unwrap_or("It did not say why.")
        .chars()
        .take(300)
        .collect()
}

/// Freeze the inherited working ids before publishing a new owner; never
/// let its startup sweep mistake a just-admitted mission for a leftover.
pub(crate) fn recorded_working_ids(file: &Path) -> std::collections::BTreeSet<String> {
    read_store_at(file).turns.into_iter()
        .filter_map(|(id, turn)| (turn.state == CloudTurnState::Working).then_some(id)).collect()
}

pub(crate) fn has_working_turns(file: &Path) -> bool {
    read_store_at(file).turns.values().any(|turn| turn.state == CloudTurnState::Working)
}

// Admission cannot infer "new send" from an unreadable or malformed receipt
// file. The ordinary display projection may still fall back to no records.
fn read_for_admission(file: &Path) -> Result<CloudStore, String> {
    let text = match fs::read_to_string(file) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(CloudStore::default()),
        Err(_) => return Err(PREPARE_RECEIPT_FAILED.into()),
    };
    parse_admission(&text)
}

fn parse_admission(text:&str)->Result<CloudStore,String>{
    let value: Value = serde_json::from_str(text).map_err(|_| PREPARE_RECEIPT_FAILED.to_owned())?;
    if !value.is_object() || !value["turns"].is_object() || !value["tasks"].is_object() {
        return Err(PREPARE_RECEIPT_FAILED.into());
    }
    let parsed = store_from_json(&value);
    // Do not discard a receipt whose data could not be parsed.
    if parsed.turns.len() != value["turns"].as_object().unwrap().len()
        || parsed.tasks.len() != value["tasks"].as_object().unwrap().len()
        || parsed.turns.iter().any(|(id, turn)| id != &turn.mission_id || !parsed.tasks.contains_key(&turn.task_id))
    {
        return Err(PREPARE_RECEIPT_FAILED.into());
    }
    Ok(parsed)
}

// A display read that crosses the engine boundary must not report unknown
// as no computers/turns/usage. Read the exact checked receipt descriptor;
// leave the established admission and mutation parsers unchanged.
const VIEW_RECEIPT_FAILED:&str="Locust could not read the cloud computer's saved changes.";
fn read_for_view(file:&Path)->Result<CloudStore,String>{read_for_view_before_open(file,||{})}
fn read_for_view_before_open(file:&Path,before_open:impl FnOnce())->Result<CloudStore,String>{
    use std::io::Read;
    const LIMIT:u64=16*1024*1024;
    match fs::symlink_metadata(file){
        Err(error) if error.kind()==std::io::ErrorKind::NotFound=>return Ok(CloudStore::default()),
        Ok(meta) if meta.is_file()&&meta.len()<=LIMIT=>{},
        _=>return Err(VIEW_RECEIPT_FAILED.into()),
    }
    let directory=file.parent().ok_or(VIEW_RECEIPT_FAILED)?.canonicalize().map_err(|_|VIEW_RECEIPT_FAILED)?;
    let expected=directory.join(file.file_name().ok_or(VIEW_RECEIPT_FAILED)?);
    let mut options=fs::OpenOptions::new();options.read(true);
    #[cfg(unix)]{
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW|libc::O_NONBLOCK);
    }
    before_open();
    let opened=options.open(file).map_err(|_|VIEW_RECEIPT_FAILED)?;
    if !opened.metadata().map_err(|_|VIEW_RECEIPT_FAILED)?.is_file()
        || !crate::file_authority::opened_here(&opened,&expected,&[directory]).map_err(|_|VIEW_RECEIPT_FAILED)?
    {return Err(VIEW_RECEIPT_FAILED.into());}
    let mut text=String::new();
    opened.take(LIMIT+1).read_to_string(&mut text).map_err(|_|VIEW_RECEIPT_FAILED)?;
    if text.len() as u64>LIMIT{return Err(VIEW_RECEIPT_FAILED.into());}
    let value:Value=serde_json::from_str(&text).map_err(|_|VIEW_RECEIPT_FAILED)?;
    let parsed=parse_admission(&text).map_err(|_|VIEW_RECEIPT_FAILED)?;
    // Forgiving parser defaults are not affirmative display evidence.
    if parsed.tasks.iter().any(|(id,task)|id!=&task.task_id||!task_id_re().is_match(id)
        ||!safe_computer_identity(&task.codespace)||crate::cloud_tasks::github_repo_of(&format!("https://github.com/{}",task.repo)).as_ref()!=Some(&task.repo)||!Path::new(&task.folder).is_absolute())
        ||parsed.turns.iter().any(|(id,turn)|!crate::ledger::safe_id(id)
            ||value["turns"][id]["state"].as_str()!=Some(turn.state.as_str())
            ||value["turns"][id].get("files").is_some_and(|files|files.as_array().map(Vec::len)!=turn.files.as_ref().map(Vec::len)))
        ||value.get("use").is_some_and(|u|!u.is_object()||serde_json::to_value(&parsed.usage).ok().as_ref()!=Some(u))
    {return Err(VIEW_RECEIPT_FAILED.into());}
    Ok(parsed)
}

/// Browser authorization compares the persisted task's own source folder,
/// not a remote copy path or a folder supplied by the browser.
fn view_task<'a>(store:&'a CloudStore,id:&str,folder:&Path)->Result<Option<&'a StoredTask>,String>{
    let Some(turn)=store.turns.get(id)else{return Ok(None)};
    let task=store.tasks.get(&turn.task_id).ok_or(VIEW_RECEIPT_FAILED)?;
    let actual=Path::new(&task.folder).canonicalize().map_err(|_|VIEW_RECEIPT_FAILED)?;
    if actual!=folder{return Err("That cloud turn is not in this folder.".into());}
    Ok(Some(task))
}

pub(crate) fn view_has_turn(file:&Path,id:&str,folder:&Path)->Result<bool,String>{
    let store=read_for_view(file)?;
    Ok(view_task(&store,id,folder)?.is_some())
}

/// Only an admitted receipt is proof a previously sent mission cannot be
/// replayed. Corrupt records do not prove it is new.
pub(crate) fn recorded_admission(file: &Path, mission: &str) -> Result<bool, String> {
    read_for_admission(file).map(|store| store.turns.contains_key(mission))
}

fn read_store_at(file: &Path) -> CloudStore {
    let Ok(text) = fs::read_to_string(file) else {
        return CloudStore::default();
    };
    let Ok(val) = serde_json::from_str::<Value>(&text) else {
        return CloudStore::default();
    };
    store_from_json(&val)
}

/// `of`, read from the store file alone, for a reader with no cloud computer at hand: the turn's task and codespace
/// when it was sent to the cloud computer (the context menu leaves such a turn out, 0.761).
pub fn recorded_of(file: &Path, mission_id: &str) -> Option<(String, String)> {
    let store = read_store_at(file);
    let turn = store.turns.get(mission_id)?;
    let task = store.tasks.get(&turn.task_id)?;
    Some((task.task_id.clone(), task.codespace.clone()))
}

/// Admission-facing attribution, unlike the historical display projection.
/// An old Electron receipt proves where that earlier turn ran; it does not
/// transfer its copy or give the Native engine permission to launch on it.
pub(crate) fn checked_recorded_of(
    native: &Path, electron: &Path, mission_id: &str,
) -> Result<Option<(String, String)>, String> {
    const UNREADABLE: &str = "Locust could not tell where this cloud turn was recorded.";
    for file in [native, electron] {
        let store = read_for_admission(file).map_err(|_| UNREADABLE.to_owned())?;
        let Some(turn) = store.turns.get(mission_id) else { continue };
        let task = store.tasks.get(&turn.task_id).ok_or(UNREADABLE)?;
        if task.task_id != turn.task_id || !task_id_re().is_match(&task.task_id)
            || !safe_computer_identity(&task.codespace)
        {
            return Err(UNREADABLE.into());
        }
        return Ok(Some((task.task_id.clone(), task.codespace.clone())));
    }
    Ok(None)
}

pub(crate) fn recorded_state(file: &Path, mission_id: &str) -> Option<CloudTurnState> {
    let stored = read_store_at(file);
    let turn = stored.turns.get(mission_id)?;
    stored.tasks.get(&turn.task_id)?;
    Some(turn.state)
}

/// Read only the last known statuses. The Settings projection never probes a provider
/// or wakes a computer merely to display a previously recorded sign-in.
pub fn recorded_agent_states(file: &Path, name: &str) -> BTreeMap<String, CloudAgentState> {
    if !safe_computer_identity(name) {
        return BTreeMap::new();
    }
    read_store_at(file).agents.remove(name).unwrap_or_default()
}

fn safe_computer_identity(name: &str) -> bool {
    (8..=128).contains(&name.len()) && !name.starts_with('-')
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Retained, read-only attribution. No provider is needed to open an earlier conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudPlace {
    pub repository: String,
    pub branch: Option<String>,
    pub ended_note: Option<String>,
}

pub fn recorded_places(file: &Path) -> BTreeMap<String, CloudPlace> {
    use std::io::Read;
    const LIMIT: u64 = 4 * 1024 * 1024;
    let Some(held) = fs::metadata(file).ok().filter(|m| m.is_file() && m.len() <= LIMIT)
        .and_then(|_| fs::File::open(file).ok()) else { return BTreeMap::new() };
    let mut data = Vec::new();
    if held.take(LIMIT + 1).read_to_end(&mut data).is_err() || data.len() as u64 > LIMIT {
        return BTreeMap::new();
    }
    let Ok(store) = serde_json::from_slice::<Value>(&data) else { return BTreeMap::new() };
    let Some(tasks) = store["tasks"].as_object() else { return BTreeMap::new() };
    let Some(turns) = store["turns"].as_object() else { return BTreeMap::new() };
    turns.iter().filter_map(|(id, held)| {
        if !crate::ledger::safe_id(id) || held["missionId"].as_str().is_some_and(|inner| inner != id) {
            return None;
        }
        let task_id = held["taskId"].as_str()?;
        if !task_id_re().is_match(task_id) { return None; }
        let task = tasks.get(task_id)?;
        if task["codespace"].as_str()?.is_empty() { return None; }
        let (_, repository) = task["repo"].as_str()?.split_once('/')?;
        if repository.is_empty() || !repository.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)) {
            return None;
        }
        Some((id.clone(), CloudPlace {
            repository: repository.to_owned(),
            branch: task["branch"].as_str().filter(|b| safe_branch_name(b)).map(str::to_owned),
            ended_note: match held["state"].as_str() {
                Some("none") => Some("No files changed on your cloud computer".into()),
                Some("failed") => {
                    let words = "What it changed on your cloud computer could not be read.";
                    Some(match held["problem"].as_str().filter(|p| !p.trim().is_empty()) {
                        Some(problem) => {
                            let safe = crate::secrets::redact_secrets(problem);
                            format!("{words} {}", safe.chars().take(400).collect::<String>())
                        }
                        None => words.into(),
                    })
                }
                _ => None,
            },
        }))
    }).collect()
}

#[derive(Default)]
pub(crate) struct CloudTurnMemory {
    pub(crate) revision: std::sync::Arc<AtomicU64>,
    ready: std::sync::Arc<Mutex<HashMap<String, ReadyEntry>>>,
    store_lock: std::sync::Arc<Mutex<()>>,
}

pub struct CloudTurns<'a, C: CloudComputers> {
    file: PathBuf,
    computers: &'a C,
    git: Runner<'a>,
    git_run: Runner<'a>,
    on_change: Option<Box<dyn Fn(&PublicCloudTurn) + 'a>>,
    now: Box<dyn Fn() -> String + 'a>,
    ready: std::sync::Arc<Mutex<HashMap<String, ReadyEntry>>>,
    store_lock: std::sync::Arc<Mutex<()>>,
    revision: Option<std::sync::Arc<AtomicU64>>,
}

impl<'a, C: CloudComputers> CloudTurns<'a, C> {
    pub fn new(
        file: impl Into<PathBuf>,
        computers: &'a C,
        git: Runner<'a>,
        git_run: Runner<'a>,
    ) -> Self {
        Self {
            file: file.into(),
            computers,
            git,
            git_run,
            on_change: None,
            now: Box::new(|| Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
            ready: Default::default(),
            store_lock: Default::default(),
            revision: None,
        }
    }

    pub(crate) fn with_memory(mut self, memory: std::sync::Arc<CloudTurnMemory>) -> Self {
        self.ready = std::sync::Arc::clone(&memory.ready);
        self.store_lock = std::sync::Arc::clone(&memory.store_lock);
        self.revision = Some(std::sync::Arc::clone(&memory.revision));
        self
    }

    pub fn with_on_change(mut self, f: impl Fn(&PublicCloudTurn) + 'a) -> Self {
        self.on_change = Some(Box::new(f));
        self
    }

    pub fn with_now(mut self, now: impl Fn() -> String + 'a) -> Self {
        self.now = Box::new(now);
        self
    }

    fn read_store(&self) -> CloudStore {
        read_store_at(&self.file)
    }

    /// Count a stretch before telling its caller the remote step is done, even if the step was refused.
    fn on_computer<T>(&self, name: &str, work: impl FnOnce() -> T) -> T {
        let from = (self.now)();
        let result = work();
        self.note_use(name, &from, &(self.now)());
        result
    }

    fn note_use(&self, name: &str, from: &str, to: &str) {
        let Some((begin, end)) = time(from).zip(time(to)) else { return };
        if name.is_empty() || begin > end {
            return;
        }
        let month = cloud_month(begin);
        let _guard = self.store_lock.lock().unwrap_or_else(|e| e.into_inner());
        let Ok(mut store) = read_for_admission(&self.file) else { return };
        let newest = store.usage.keys().next_back().map_or(month.as_str(), |s| s.as_str().max(month.as_str()));
        let newest = newest.to_owned();
        let previous = time(&format!("{newest}-01T00:00:00Z"))
            .and_then(|at| at.checked_sub_months(Months::new(1))).map(cloud_month);
        if month != newest && previous.as_deref() != Some(&month) {
            return; // A late receipt must not evict newer months.
        }
        store.usage.retain(|key, _| key == &newest || previous.as_ref() == Some(key));
        let spans = store.usage.entry(month).or_default().entry(name.to_owned()).or_default();
        let iso = |at: DateTime<Utc>| at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        if let Some((last_from, last_to)) = spans.last_mut()
            && let Some((a, b)) = time(last_from).zip(time(last_to))
            && b.timestamp_millis().saturating_add(CLOUD_IDLE_MS) >= begin.timestamp_millis()
            && end.timestamp_millis().saturating_add(CLOUD_IDLE_MS) >= a.timestamp_millis()
        {
            *last_from = iso(a.min(begin));
            *last_to = iso(b.max(end));
        } else {
            spans.push((iso(begin), iso(end)));
        }
        if store.use_since.as_deref().and_then(time).is_none_or(|at| begin < at) {
            store.use_since = Some(iso(begin));
        }
        let _ = self.write_store(&store, false);
    }

    fn write_store(&self, store: &CloudStore, turn_change: bool) -> Result<(), String> {
        let mut turns: Vec<StoredTurn> = store.turns.values().cloned().collect();
        turns.sort_by(|a, b| a.at.cmp(&b.at));
        if turns.len() > MAX_TURNS {
            turns = turns.split_off(turns.len() - MAX_TURNS);
        }
        let kept_tasks: std::collections::HashSet<&str> =
            turns.iter().map(|t| t.task_id.as_str()).collect();
        let trimmed = CloudStore {
            tasks: store
                .tasks
                .iter()
                .filter(|(k, _)| kept_tasks.contains(k.as_str()))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
            turns: turns
                .into_iter()
                .map(|t| (t.mission_id.clone(), t))
                .collect(),
            usage: store.usage.clone(),
            use_since: store.use_since.clone(),
            agents: store.agents.clone(),
        };
        if let Some(parent) = self.file.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let body = serde_json::to_string_pretty(&store_to_json(&trimmed))
            .map_err(|e| e.to_string())?;
        static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
        let n = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let mut tmp = self.file.as_os_str().to_os_string();
        tmp.push(format!(".{}.{n}.tmp", std::process::id()));
        let tmp_path = PathBuf::from(tmp);
        fs::write(&tmp_path, body).map_err(|e| e.to_string())?;
        fs::rename(&tmp_path, &self.file).map_err(|e| {
            let _ = fs::remove_file(&tmp_path);
            e.to_string()
        })?;
        // The owner publishes only a durable turn receipt, never an attempted
        // write or a usage/sign-in-only write. The existing generation wakes
        // its window; no new poller, even for startup reconciliation.
        if turn_change && let Some(revision) = &self.revision {
            revision.fetch_add(1, Ordering::AcqRel);
            crate::engine_api::changed();
        }
        Ok(())
    }

    fn tell(&self, store: &CloudStore, mission_id: &str) {
        if let Some(cb) = &self.on_change
            && let Some(turn) = store.turns.get(mission_id)
            && let Some(shown) = public_turn(store, turn)
        {
            cb(&shown);
        }
    }

    pub fn of(&self, mission_id: &str) -> Option<(String, String)> {
        recorded_of(&self.file, mission_id)
    }

    fn remember_agent(
        &self, name: &str, agent: CloudAgent, state: CloudAgentState,
    ) -> Result<(), CloudComputerError> {
        if !safe_computer_identity(name) {
            return Err(CloudComputerError::Other("That cloud computer is not on GitHub any more.".into()));
        }
        let _guard = self.store_lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut stored = read_for_admission(&self.file).map_err(|_|
            CloudComputerError::Other("Locust could not save the cloud computer's sign-in status.".into()))?;
        stored.agents.entry(name.into()).or_default().insert(agent.as_str().into(), state);
        self.write_store(&stored, false).map_err(|_|
            CloudComputerError::Other("Locust could not save the cloud computer's sign-in status.".into()))
    }

    /// The provider's old readiness seam returns String. Only its exact, fixed
    /// permission sentence becomes a Permission; no arbitrary diagnostic can do so.
    /// Electron cloud-turns.ts:272,697–699 preserves the provider's safe reason.
    fn provider_step_error(subject: &str, fallback: &str, message: String) -> CloudComputerError {
        use crate::cloud_computer::{MISSING_PERMISSION, safe_provider_reason};
        if message == MISSING_PERMISSION {
            return CloudComputerError::Permission(MISSING_PERMISSION.into());
        }
        let known = [
            "Your cloud computer did not finish setting itself up. Try again in a minute.",
            "That is not a cloud computer Locust made for this repository.",
        ];
        if let Some(words) = known.into_iter().find(|words| *words == message) {
            return CloudComputerError::Other(words.into());
        }
        if let Some(tail) = message.strip_prefix(subject).and_then(|text| text.strip_prefix(": ")) {
            if let Some(reason) = safe_provider_reason(tail) {
                return CloudComputerError::Other(format!("{subject}: {reason}"));
            }
            if tail == "It did not say why." {
                return CloudComputerError::Other(format!("{subject}: It did not say why."));
            }
        }
        CloudComputerError::Other(fallback.into())
    }

    /// Explicit one-click sign-in. The callable ports are attached to this same provider
    /// by the future host; this service never opens a page by itself.
    pub fn sign_in_agent(
        &self,
        input: CloudSignInInput<'_>,
        list_owned: impl FnOnce(&C) -> Result<Vec<Codespace>, CloudComputerError>,
        open_sign_in: impl FnOnce(&C, &str, CloudAgent, &mut CloudSignInHooks<'_>) -> Result<(), CloudComputerError>,
    ) -> Result<(), CloudComputerError> {
        let CloudSignInInput { name, agent, version, open, step, cancelled } = input;
        let who = agent.display_name();
        let other = |words: String| CloudComputerError::Other(words);
        let version = version.filter(|v| version_re().is_match(v)).ok_or_else(|| other(format!(
            "Locust could not tell which {who} is installed here, so it cannot put the same one on your cloud computer."
        )))?;
        let refused = || other(format!("{who} could not be signed in on your cloud computer."));
        let stopped = || other(format!("Signing {who} in was stopped."));
        if cancelled() {
            return Err(stopped());
        }
        if !safe_computer_identity(name) {
            return Err(other("That cloud computer is not on GitHub any more.".into()));
        }
        let listed = list_owned(self.computers);
        if cancelled() {
            return Err(stopped());
        }
        let owned = listed?.into_iter().find(|space| space.name == name)
            .ok_or_else(|| other("That cloud computer is not on GitHub any more.".into()))?;
        if cloud_state_of(&owned.state) != CloudComputerState::Available {
            step(CloudSignInStep::Waking);
            if cancelled() {
                return Err(stopped());
            }
        }
        self.on_computer(name, || self.computers.when_ready(name))
            .map_err(|msg| Self::provider_step_error("GitHub refused", &format!("{who} could not be signed in on your cloud computer."), msg))?;
        if cancelled() {
            return Err(stopped());
        }
        step(CloudSignInStep::Installing);
        if cancelled() {
            return Err(stopped());
        }
        let installed = self.on_computer(name, || self.computers.ensure_agent(name, agent, version))
            .map_err(|msg| Self::provider_step_error(&format!("{who} could not be installed on your cloud computer"), &format!("{who} could not be signed in on your cloud computer."), msg))?;
        if installed.version != version || !whole_agent_path(&installed.bin) {
            return Err(refused());
        }
        if cancelled() {
            return Err(stopped());
        }
        let signed_in = || self.on_computer(name, || self.computers.agent_signed_in(name, agent))
            .map_err(|msg| Self::provider_step_error(&format!("Your cloud computer did not say whether {who} is signed in"), &format!("{who} could not be signed in on your cloud computer."), msg));
        let key = format!("{name}/{}", agent.as_str());
        let already_signed_in = signed_in()?;
        if cancelled() {
            return Err(stopped());
        }
        if !already_signed_in {
            // Do not leave a previously cached ready entry usable during a refused or aborted sign-in.
            self.ready.lock().unwrap_or_else(|e| e.into_inner()).remove(&key);
            if cancelled() {
                return Err(stopped());
            }
            step(CloudSignInStep::Opening);
            if cancelled() {
                return Err(stopped());
            }
            let mut waiting = || step(CloudSignInStep::Waiting);
            let mut hooks = CloudSignInHooks { open, waiting: &mut waiting, cancelled };
            self.on_computer(name, || open_sign_in(self.computers, name, agent, &mut hooks))?;
            if cancelled() {
                return Err(stopped());
            }
            let confirmed = signed_in()?;
            if cancelled() {
                return Err(stopped());
            }
            if !confirmed {
                self.remember_agent(name, agent, CloudAgentState::SignedOut)?;
                return Err(other(format!("{who} finished, but does not say it is signed in. Try again.")));
            }
        }
        self.remember_agent(name, agent, CloudAgentState::SignedIn)?;
        self.ready.lock().unwrap_or_else(|e| e.into_inner()).insert(key, ReadyEntry {
            version: version.into(), at: Instant::now(), bin: Some(installed.bin),
        });
        Ok(())
    }

    /// The provider validates ownership on explicit sign-out; an off-screen Settings
    /// read has no equivalent call.
    pub fn sign_out_agent(
        &self,
        name: &str,
        agent: CloudAgent,
        sign_out: impl FnOnce(&C, &str, CloudAgent) -> Result<(), CloudComputerError>,
    ) -> Result<(), CloudComputerError> {
        if !safe_computer_identity(name) {
            return Err(CloudComputerError::Other("That cloud computer is not on GitHub any more.".into()));
        }
        self.on_computer(name, || sign_out(self.computers, name, agent))?;
        let key = format!("{name}/{}", agent.as_str());
        self.ready.lock().unwrap_or_else(|e| e.into_inner()).remove(&key);
        self.remember_agent(name, agent, CloudAgentState::SignedOut)
    }

    /// Stop only the named owned computer; the agent's saved sign-in survives.
    /// Electron cloud-turns.ts:650–656 forgets only this computer's readiness.
    pub(crate) fn stop_computer(
        &self,
        name: &str,
        stop: impl FnOnce(&C, &str) -> Result<(), String>,
    ) -> Result<(), CloudComputerError> {
        if !safe_computer_identity(name) {
            return Err(CloudComputerError::Other("That cloud computer is not on GitHub any more.".into()));
        }
        stop(self.computers, name).map_err(|message|
            Self::provider_step_error("Your cloud computer did not stop", "Your cloud computer did not stop.", message))?;
        self.ready.lock().unwrap_or_else(|e| e.into_inner())
            .retain(|key, _| key != name && !key.strip_prefix(name).is_some_and(|rest| rest.starts_with('/')));
        Ok(())
    }

    /// The same provider's explicit removal callback must succeed first (Electron
    /// cloud-turns.ts:660–668). Keep historical turns and hours; forget only this
    /// machine's ready entries and saved sign-ins. No caller in the app yet.
    pub fn remove_computer(
        &self,
        name: &str,
        remove: impl FnOnce(&C, &str) -> Result<(), String>,
    ) -> Result<(), CloudComputerError> {
        if !safe_computer_identity(name) {
            return Err(CloudComputerError::Other("That cloud computer is not on GitHub any more.".into()));
        }
        remove(self.computers, name).map_err(|message|
            Self::provider_step_error("Your cloud computer was not deleted", "Your cloud computer was not deleted.", message))?;
        self.ready.lock().unwrap_or_else(|e| e.into_inner())
            .retain(|key, _| key != name && !key.strip_prefix(name).is_some_and(|rest| rest.starts_with('/')));
        let _guard = self.store_lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut store = read_for_admission(&self.file).map_err(|_|
            CloudComputerError::Other("Locust could not save the cloud computer's sign-in status.".into()))?;
        store.agents.remove(name);
        self.write_store(&store, false).map_err(|_|
            CloudComputerError::Other("Locust could not save the cloud computer's sign-in status.".into()))
    }

    pub fn prepare(
        &self,
        input: PrepareInput<'_>,
        say: &mut dyn FnMut(CloudStartPhase),
    ) -> CloudPrepared {
        self.prepare_scoped(input, say, |_| Ok(()), |_| Ok(()))
    }

    pub(crate) fn prepare_scoped<G>(
        &self,
        input: PrepareInput<'_>,
        say: &mut dyn FnMut(CloudStartPhase),
        hold_computer: impl FnOnce(&str) -> Result<G, String>,
        before_publish: impl FnOnce(&str) -> Result<(), String>,
    ) -> CloudPrepared {
        let receipt = match read_for_admission(&self.file) {
            Ok(store) if !store.turns.contains_key(input.mission_id) => store,
            Ok(_) => return CloudPrepared::Err { message: ALREADY_ADMITTED.into(), setup: None, sign_in: None },
            Err(message) => return CloudPrepared::Err { message, setup: None, sign_in: None },
        };
        let began = (self.now)();
        let (agent_rt, version_opt) = match input.agent {
            Some((rt, v)) => (Some(rt), v),
            None => (None, input.open_code_version),
        };
        let version = match version_opt {
            Some(v) if version_re().is_match(v) => v,
            _ => {
                let who = agent_rt.map(CloudAgent::display_name).unwrap_or("OpenCode");
                return CloudPrepared::Err {
                    message: format!(
                        "Locust could not tell which {who} is installed here, so it cannot put the same one on your cloud computer."
                    ),
                    setup: None,
                    sign_in: None,
                };
            }
        };

        let where_gh = folder_on_github(input.folder, self.git);
        let Some(repo) = where_gh.repo else {
            let name = input
                .folder
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("This folder");
            return CloudPrepared::Err {
                message: format!(
                    "{name} is not on GitHub. Your cloud computer works on a copy of a GitHub repository: push this folder to GitHub first, or open one that is."
                ),
                setup: None,
                sign_in: None,
            };
        };
        let branch = where_gh.branch;
        let folder_str = input.folder.to_string_lossy().to_string();

        let store = receipt;
        let earlier = input
            .follows
            .and_then(|f| store.turns.get(f))
            .and_then(|t| store.tasks.get(&t.task_id))
            .cloned();

        let mut space = match self.computers.find(&repo) {
            Ok(Some(s)) => s,
            Ok(None) => {
                if !input.set_up {
                    return CloudPrepared::Err {
                        message: "Your cloud computer for this repository is not set up yet."
                            .into(),
                        setup: Some(CloudSetup {
                            repo,
                            branch,
                            permission: false,
                        }),
                        sign_in: None,
                    };
                }
                say(CloudStartPhase::CloudMaking);
                let name = match self.computers.make(&repo, branch.as_deref()) {
                    Ok(n) => n,
                    Err(error) => return error.into_prepare(&repo, branch.as_deref()),
                };
                Codespace {
                    name,
                    display_name: String::new(),
                    state: "Starting".into(),
                    repository: repo.clone(),
                    last_used_at: None,
                }
            }
            Err(error) => return error.into_prepare(&repo, branch.as_deref()),
        };

        let _computer = match hold_computer(&space.name) {
            Ok(guard) => guard,
            Err(message) => return CloudPrepared::Err { message, setup: None, sign_in: None },
        };
        if cloud_state_of(&space.state) != CloudComputerState::Available
            && !space.display_name.is_empty()
        {
            say(CloudStartPhase::CloudWaking);
        }

        let key = match agent_rt {
            Some(rt) => format!("{}/{}", space.name, rt.as_str()),
            None => space.name.clone(),
        };
        let cached = self
            .ready
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
            .cloned();
        let needs_check = match &cached {
            None => true,
            Some(c) => {
                c.version != version
                    || c.at.elapsed() > READY_FOR
                    || cloud_state_of(&space.state) != CloudComputerState::Available
                    || (agent_rt.is_some() && c.bin.is_none())
            }
        };
        let bin = if needs_check {
            if let Err(msg) = self.on_computer(&space.name, || self.computers.when_ready(&space.name)) {
                self.ready.lock().unwrap_or_else(|e| e.into_inner()).clear();
                return CloudPrepared::Err {
                    message: msg,
                    setup: None,
                    sign_in: None,
                };
            }
            say(CloudStartPhase::CloudInstalling);
            let bin = if let Some(rt) = agent_rt {
                let installed = match self.on_computer(&space.name, || self.computers.ensure_agent(&space.name, rt, version)) {
                    Ok(i) => i,
                    Err(msg) => {
                        return CloudPrepared::Err {
                            message: msg,
                            setup: None,
                            sign_in: None,
                        };
                    }
                };
                if installed.version != version {
                    return CloudPrepared::Err {
                        message: format!("{} could not be installed on your cloud computer at version {version}.", rt.display_name()),
                        setup: None,
                        sign_in: None,
                    };
                }
                if !whole_agent_path(&installed.bin) {
                    return CloudPrepared::Err {
                        message: format!("That is not where Locust put {} there.", rt.display_name()),
                        setup: None,
                        sign_in: None,
                    };
                }
                let signed_in = match self.on_computer(&space.name, || self.computers.agent_signed_in(&space.name, rt)) {
                    Ok(s) => s,
                    Err(msg) => {
                        return CloudPrepared::Err {
                            message: msg,
                            setup: None,
                            sign_in: None,
                        };
                    }
                };
                let _ = self.remember_agent(&space.name, rt, if signed_in {
                    CloudAgentState::SignedIn
                } else {
                    CloudAgentState::SignedOut
                });
                if !signed_in {
                    return CloudPrepared::Err {
                        message: format!(
                            "{} is not signed in on your cloud computer yet.",
                            rt.display_name()
                        ),
                        setup: None,
                        sign_in: Some(CloudSignIn {
                            computer: space.name,
                            repo,
                            agent: rt,
                        }),
                    };
                }
                Some(installed.bin)
            } else {
                match self.on_computer(&space.name, || self.computers.ensure_open_code(&space.name, version)) {
                    Ok(installed) if installed == version => {}
                    result => {
                        let message = result.err().unwrap_or_else(|| {
                            format!("OpenCode could not be installed on your cloud computer at version {version}.")
                        });
                        return CloudPrepared::Err { message, setup: None, sign_in: None };
                    }
                }
                None
            };
            space.state = "Available".into();
            self.ready.lock().unwrap_or_else(|e| e.into_inner()).insert(
                key,
                ReadyEntry {
                    version: version.into(),
                    at: Instant::now(),
                    bin: bin.clone(),
                },
            );
            bin
        } else {
            cached.and_then(|c| c.bin)
        };

        let (task, new_task) = match earlier {
            Some(prev) if prev.codespace == space.name && prev.folder == folder_str => (prev, false),
            _ => {
                say(CloudStartPhase::CloudBringing);
                // Electron cloud-turns.ts:427 names each new copy with six
                // random bytes, not a process counter that resets on restart.
                let task_id = match self.fresh_task_id() {
                    Some(id) => id,
                    None => return CloudPrepared::Err {
                        message: "Locust could not name a new cloud copy. Send again.".into(),
                        setup: None, sign_in: None,
                    },
                };
                let base = match self.on_computer(&space.name, || self.computers.bring(&space.name, &repo, input.folder, &task_id)) {
                    Ok(b) => b,
                    Err(msg) => {
                        return CloudPrepared::Err {
                            message: msg,
                            setup: None,
                            sign_in: None,
                        };
                    }
                };
                (StoredTask {
                    task_id,
                    codespace: space.name.clone(),
                    repo,
                    branch,
                    folder: folder_str,
                    base,
                    created_at: (self.now)(),
                    pull_request: None,
                }, true)
            }
        };

        let dir = match cloud_task_dir(&task.task_id) {
            Ok(d) => d,
            Err(message) => return CloudPrepared::Err { message, setup: None, sign_in: None },
        };
        if let Err(message) = before_publish(&task.task_id) {
            return CloudPrepared::Err { message, setup: None, sign_in: None };
        }
        {
            let _guard = self.store_lock.lock().unwrap_or_else(|e| e.into_inner());
            let mut current = match read_for_admission(&self.file) {
                Ok(store) if !store.turns.contains_key(input.mission_id) => store,
                Ok(_) => return CloudPrepared::Err { message: ALREADY_ADMITTED.into(), setup: None, sign_in: None },
                Err(message) => return CloudPrepared::Err { message, setup: None, sign_in: None },
            };
            if new_task && current.tasks.contains_key(&task.task_id) {
                return CloudPrepared::Err {
                    message: "Locust could not name a new cloud copy. Send again.".into(),
                    setup: None, sign_in: None,
                };
            }
            current.tasks.insert(task.task_id.clone(), task.clone());
            current.turns.insert(
                input.mission_id.to_string(),
                StoredTurn {
                    mission_id: input.mission_id.to_string(),
                    task_id: task.task_id.clone(),
                    began: Some(began),
                    state: CloudTurnState::Working,
                    files: None,
                    applied_at: None,
                    problem: None,
                    pull_request: None,
                    outcome: None,
                    at: (self.now)(),
                },
            );
            if self.write_store(&current, true).is_err() {
                return CloudPrepared::Err { message: PREPARE_RECEIPT_FAILED.into(), setup: None, sign_in: None };
            }
            self.tell(&current, input.mission_id);
        }

        CloudPrepared::Ok {
            dir,
            codespace: space.name,
            bin,
        }
    }

    fn fresh_task_id(&self) -> Option<String> {
        for _ in 0..8 {
            let mut bytes = [0u8; 6];
            getrandom::fill(&mut bytes).ok()?;
            let n = u64::from_be_bytes([0, 0, bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5]]);
            let id = format!("t_{n:012x}");
            if !self.read_store().tasks.contains_key(&id) {
                return Some(id);
            }
        }
        None
    }

    pub fn settled(&self, mission_id: &str) -> bool {
        let Ok(store) = read_for_admission(&self.file) else { return false };
        let Some(turn) = store.turns.get(mission_id).cloned() else {
            return true;
        };
        let Some(task) = store.tasks.get(&turn.task_id).cloned() else {
            return false;
        };
        if turn.state != CloudTurnState::Working {
            return true;
        }
        if let Some(began) = &turn.began {
            self.note_use(&task.codespace, began, &(self.now)());
        }
        let next = match self.on_computer(&task.codespace, || {
            self.computers.counts(&task.codespace, &task.task_id, &task.base)
        }) {
            Ok(files) => StoredTurn {
                state: if files.is_empty() {
                    CloudTurnState::None
                } else {
                    CloudTurnState::There
                },
                files: Some(files),
                at: (self.now)(),
                ..turn
            },
            Err(msg) => StoredTurn {
                state: CloudTurnState::Failed,
                problem: Some(msg),
                at: (self.now)(),
                ..turn
            },
        };
        let _guard = self.store_lock.lock().unwrap_or_else(|e| e.into_inner());
        let Ok(mut current) = read_for_admission(&self.file) else { return false };
        if !current.turns.get(mission_id).is_some_and(|latest| latest.state == CloudTurnState::Working) {
            return current.turns.contains_key(mission_id);
        }
        let mut carried_ids = Vec::new();
        for other in current.turns.values_mut() {
            if other.task_id == task.task_id
                && other.mission_id != mission_id
                && other.state == CloudTurnState::There
            {
                other.state = CloudTurnState::Carried;
                carried_ids.push(other.mission_id.clone());
            }
        }
        current.turns.insert(mission_id.to_string(), next);
        if self.write_store(&current, true).is_err() {
            return false;
        }
        for other_id in &carried_ids {
            self.tell(&current, other_id);
        }
        self.tell(&current, mission_id);
        true
    }

    fn computer_reading(
        store: &CloudStore,
        computer: Codespace,
        usage: Option<&CloudUsage>,
    ) -> CloudComputerReading {
        let agents = store.agents.get(&computer.name).cloned().unwrap_or_default();
        let hours_this_month = usage.and_then(|u| u.by_computer.get(&computer.name).copied());
        CloudComputerReading { computer, agents, hours_this_month }
    }

    /// Electron cloud-turns.ts:626–647. Ask the owned provider once; pair it with a
    /// single local snapshot of hours and remembered sign-ins.
    pub fn computers(
        &self,
        list_owned: impl FnOnce(&C) -> Result<Vec<Codespace>, CloudComputerError>,
    ) -> Result<CloudComputerListing, CloudComputerError> {
        let computers = list_owned(self.computers)?;
        let store = self.read_store();
        let usage = time(&(self.now)()).and_then(|now| usage_from_store(&store, now));
        let computers = computers.into_iter()
            .map(|computer| Self::computer_reading(&store, computer, usage.as_ref()))
            .collect();
        Ok(CloudComputerListing { computers, usage })
    }

    fn github_folder(&self, folder: &Path) -> Result<(String, Option<String>), CloudComputerError> {
        let where_gh = folder_on_github(folder, self.git);
        let name = folder.file_name().and_then(|s| s.to_str()).unwrap_or("This folder");
        let repo = where_gh.repo.ok_or_else(|| CloudComputerError::NotOnGitHub(format!(
            "{name} is not on GitHub. Your cloud computer works on a copy of a GitHub repository: push this folder to GitHub first, or open one that is."
        )))?;
        Ok((repo, where_gh.branch))
    }

    /// Electron cloud-turns.ts:323–333. Inspection never provisions or starts a computer.
    pub fn for_folder(&self, folder: &Path) -> Result<CloudFolder, CloudComputerError> {
        let (repo, branch) = self.github_folder(folder)?;
        let computer = self.computers.find(&repo)?
            .map(|computer| Self::computer_reading(&self.read_store(), computer, None));
        Ok(CloudFolder { repo, branch, computer })
    }

    /// Electron cloud-turns.ts:335–367. This is the explicit setup action:
    /// callers must require confirmation before invoking it, never a refresh or poll.
    pub fn set_up(
        &self,
        input: CloudComputerSetupInput<'_>,
        open_sign_in: impl FnOnce(&C, &str, CloudAgent, &mut CloudSignInHooks<'_>) -> Result<(), CloudComputerError>,
    ) -> Result<CloudFolder, CloudComputerError> {
        self.set_up_scoped(input, open_sign_in, |_| Ok(()))
    }

    pub(crate) fn set_up_scoped<G>(
        &self,
        input: CloudComputerSetupInput<'_>,
        open_sign_in: impl FnOnce(&C, &str, CloudAgent, &mut CloudSignInHooks<'_>) -> Result<(), CloudComputerError>,
        hold_computer: impl FnOnce(&str) -> Result<G, CloudComputerError>,
    ) -> Result<CloudFolder, CloudComputerError> {
        let CloudComputerSetupInput { folder, reviewed_repo, open_code_version, agent, open, step, cancelled } = input;
        let (runtime, version) = agent.map_or((None, open_code_version), |(rt, v)| (Some(rt), v));
        let who = runtime.map_or("OpenCode", CloudAgent::display_name);
        let version = version.filter(|v| version_re().is_match(v)).ok_or_else(|| {
            CloudComputerError::Other(format!(
                "Locust could not tell which {who} is installed here, so it cannot put the same one on your cloud computer."
            ))
        })?;
        let check = || {
            if cancelled() {
                Err(CloudComputerError::Other("Setting up your cloud computer was stopped.".into()))
            } else {
                Ok(())
            }
        };
        check()?;
        let (repo, branch) = self.github_folder(folder)?;
        if !repo.eq_ignore_ascii_case(reviewed_repo) {
            return Err(CloudComputerError::Other("The repository changed since you reviewed it. Review it again before setting up your cloud computer.".into()));
        }
        let found = self.computers.find(&repo)?;
        check()?;
        let mut computer = match found {
            Some(computer) => computer,
            None => {
                step(CloudSetupStep::Making, false);
                check()?;
                let name = self.computers.make(&repo, branch.as_deref())?;
                Codespace {
                    name, display_name: String::new(), state: "Starting".into(),
                    repository: repo.clone(), last_used_at: None,
                }
            }
        };
        check()?;
        let _computer = hold_computer(&computer.name)?;
        check()?;
        step(CloudSetupStep::Readying, false);
        check()?;
        if let Some(agent) = runtime {
            let mut report_sign_in = |phase| match phase {
                CloudSignInStep::Waking => {}
                CloudSignInStep::Installing => step(CloudSetupStep::Installing, false),
                CloudSignInStep::Opening => step(CloudSetupStep::SigningIn, false),
                CloudSignInStep::Waiting => step(CloudSetupStep::SigningIn, true),
            };
            let owned = computer.clone();
            self.sign_in_agent(CloudSignInInput {
                name: &computer.name, agent, version: Some(version),
                open, step: &mut report_sign_in, cancelled,
            }, |_| Ok(vec![owned]), open_sign_in)?;
        } else {
            self.on_computer(&computer.name, || self.computers.when_ready(&computer.name))
                .map_err(|msg| Self::provider_step_error("GitHub refused", "Your cloud computer could not be readied.", msg))?;
            check()?;
            step(CloudSetupStep::Installing, false);
            check()?;
            let installed = self.on_computer(&computer.name, || self.computers.ensure_open_code(&computer.name, version))
                .map_err(|msg| Self::provider_step_error("OpenCode could not be installed on your cloud computer",
                    "OpenCode could not be installed on your cloud computer.", msg))?;
            check()?;
            if installed != version {
                return Err(CloudComputerError::Other("Your cloud computer did not install the same OpenCode version.".into()));
            }
            self.ready.lock().unwrap_or_else(|e| e.into_inner()).insert(computer.name.clone(), ReadyEntry {
                version: version.into(), at: Instant::now(), bin: None,
            });
        }
        check()?;
        computer.state = "Available".into();
        step(CloudSetupStep::Ready, false);
        let computer = Some(Self::computer_reading(&self.read_store(), computer, None));
        Ok(CloudFolder { repo, branch, computer })
    }

    /// Electron cloud-turns.ts:478–493. Reconcile only inherited working records;
    /// an unreachable copy is left for the next start, not charged or marked failed.
    pub fn settle_leftover(&self) {
        self.settle_leftover_until(&|| false);
    }

    pub fn settle_leftover_until(&self, cancelled: &dyn Fn() -> bool) {
        self.settle_leftover_scoped(cancelled, |_, _| Some(()));
    }

    pub(crate) fn settle_leftover_scoped<G>(
        &self,
        cancelled: &dyn Fn() -> bool,
        hold: impl Fn(&str, &str) -> Option<G>,
    ) {
        let stored = self.read_store();
        for turn in stored.turns.values().filter(|t| t.state == CloudTurnState::Working) {
            if cancelled() { break; }
            let Some(task) = stored.tasks.get(&turn.task_id) else { continue };
            let Some(_scope) = hold(&turn.mission_id, &turn.task_id) else { continue };
            if !self.read_store().turns.get(&turn.mission_id).is_some_and(|latest|
                latest.state == CloudTurnState::Working && latest.task_id == turn.task_id && latest.at == turn.at)
            {
                continue;
            }
            let Ok(files) = self.computers.counts(&task.codespace, &task.task_id, &task.base) else { continue };
            if cancelled() { break; }
            let _guard = self.store_lock.lock().unwrap_or_else(|e| e.into_inner());
            let mut current = self.read_store();
            let Some(latest) = current.turns.get_mut(&turn.mission_id) else { continue };
            if latest.state != CloudTurnState::Working || latest.task_id != turn.task_id || latest.at != turn.at {
                continue;
            }
            latest.state = if files.is_empty() { CloudTurnState::None } else { CloudTurnState::There };
            latest.files = Some(files);
            latest.at = (self.now)();
            // As `settled` does: the newest turn's change is the copy's whole change, so the earlier card stops
            // offering it.
            let mut carried_ids = Vec::new();
            for other in current.turns.values_mut() {
                if other.task_id == turn.task_id
                    && other.mission_id != turn.mission_id
                    && other.state == CloudTurnState::There
                {
                    other.state = CloudTurnState::Carried;
                    carried_ids.push(other.mission_id.clone());
                }
            }
            if self.write_store(&current, true).is_ok() {
                for other_id in &carried_ids {
                    self.tell(&current, other_id);
                }
                self.tell(&current, &turn.mission_id);
            }
        }
    }

    /// Electron cloud-turns.ts:507–516. The mission receipt determines the provider target.
    pub fn patch(&self, mission_id: &str) -> Option<String> {
        let stored = self.read_store();
        let task = stored.tasks.get(&stored.turns.get(mission_id)?.task_id)?;
        self.computers.change(&task.codespace, &task.task_id, &task.base).ok()
            .map(|change| String::from_utf8_lossy(&change.patch).into_owned())
    }

    pub fn turns(&self, mission_ids: &[&str]) -> Vec<PublicCloudTurn> {
        let store = self.read_store();
        mission_ids
            .iter()
            .filter_map(|id| {
                let turn = store.turns.get(*id)?;
                public_turn(&store, turn)
            })
            .collect()
    }

    pub(crate) fn turns_readable(&self,mission_ids:&[&str],folder:&Path)->Result<Vec<PublicCloudTurn>,String>{
        let store=read_for_view(&self.file)?;
        let mut result=Vec::new();
        for id in mission_ids {
            if view_task(&store,id,folder)?.is_some(){
                result.push(store.turns.get(*id).and_then(|turn|public_turn(&store,turn)).ok_or(VIEW_RECEIPT_FAILED)?);
            }
        }
        Ok(result)
    }

    pub(crate) fn patch_readable(&self,mission_id:&str,folder:&Path)->Result<Option<String>,String>{
        let store=read_for_view(&self.file)?;
        let Some(task)=view_task(&store,mission_id,folder)? else{return Ok(None)};
        Ok(self.computers.change(&task.codespace,&task.task_id,&task.base).ok()
            .map(|change|String::from_utf8_lossy(&change.patch).into_owned()))
    }

    pub(crate) fn computers_readable(&self,list_owned:impl FnOnce(&C)->Result<Vec<Codespace>,CloudComputerError>)->Result<CloudComputerListing,CloudComputerError>{
        let store=read_for_view(&self.file).map_err(CloudComputerError::Other)?;
        let computers=list_owned(self.computers)?;
        let usage=time(&(self.now)()).and_then(|now|usage_from_store(&store,now));
        Ok(CloudComputerListing{computers:computers.into_iter().map(|computer|Self::computer_reading(&store,computer,usage.as_ref())).collect(),usage})
    }

    pub(crate) fn folder_readable(&self,folder:&Path)->Result<CloudFolder,CloudComputerError>{
        let store=read_for_view(&self.file).map_err(CloudComputerError::Other)?;
        let (repo,branch)=self.github_folder(folder)?;
        let computer=self.computers.find(&repo)?.map(|computer|Self::computer_reading(&store,computer,None));
        Ok(CloudFolder{repo,branch,computer})
    }

    pub fn apply(&self, mission_id: &str) -> CloudTurnAction {
        let store = self.read_store();
        let Some(turn) = store.turns.get(mission_id).cloned() else {
            return CloudTurnAction::Err {
                message: "That change is not waiting on your cloud computer any more.".into(),
            };
        };
        let Some(task) = store.tasks.get(&turn.task_id).cloned() else {
            return CloudTurnAction::Err {
                message: "That change is not waiting on your cloud computer any more.".into(),
            };
        };
        if turn.state != CloudTurnState::There {
            return CloudTurnAction::Err {
                message: "That change is not waiting on your cloud computer any more.".into(),
            };
        }
        let found = match self.on_computer(&task.codespace, || {
            self.computers.change(&task.codespace, &task.task_id, &task.base)
        }) {
            Ok(c) => c,
            Err(message) => return CloudTurnAction::Err { message },
        };
        if turn.applied_at.is_none() {
            if let Err(message) = apply_here(Path::new(&task.folder), &found.patch, self.git_run) {
                return CloudTurnAction::Err { message };
            }
            // It is in the folder now: when the last step fails, the next press must not bring it in twice.
            self.note_turn(mission_id, |_, stored| stored.applied_at = Some((self.now)()));
        }
        let new_base = match self.on_computer(&task.codespace, || {
            self.computers.settle(&task.codespace, &task.task_id, SettleTarget::Here)
        }) {
            Ok(b) => b,
            Err(message) => return CloudTurnAction::Err { message },
        };

        let _guard = self.store_lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut current = self.read_store();
        let resolved_ids = resolve_carried(&mut current, &task.task_id, CloudTurnOutcome::Home);
        if let Some(stored_task) = current.tasks.get_mut(&task.task_id) {
            stored_task.base = new_base;
        }
        let now_str = (self.now)();
        current.turns.insert(
            mission_id.to_string(),
            StoredTurn {
                state: CloudTurnState::Home,
                files: Some(found.files),
                applied_at: Some(now_str.clone()),
                at: now_str,
                ..turn
            },
        );
        let _ = self.write_store(&current, true);
        for other_id in &resolved_ids {
            self.tell(&current, other_id);
        }
        self.tell(&current, mission_id);
        let shown = public_turn(&current, &current.turns[mission_id]).expect("turn exists");
        CloudTurnAction::Ok { turn: shown }
    }

    pub fn discard(&self, mission_id: &str) -> CloudTurnAction {
        let store = self.read_store();
        let Some(turn) = store.turns.get(mission_id).cloned() else {
            return CloudTurnAction::Err {
                message: "That change is not waiting on your cloud computer any more.".into(),
            };
        };
        let Some(task) = store.tasks.get(&turn.task_id).cloned() else {
            return CloudTurnAction::Err {
                message: "That change is not waiting on your cloud computer any more.".into(),
            };
        };
        if turn.state != CloudTurnState::There {
            return CloudTurnAction::Err {
                message: "That change is not waiting on your cloud computer any more.".into(),
            };
        }
        if let Err(message) = self.on_computer(&task.codespace, || {
            self.computers.discard(&task.codespace, &task.task_id, &task.base)
        }) {
            return CloudTurnAction::Err { message };
        }
        let _guard = self.store_lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut current = self.read_store();
        let resolved_ids =
            resolve_carried(&mut current, &task.task_id, CloudTurnOutcome::Discarded);
        current.turns.insert(
            mission_id.to_string(),
            StoredTurn {
                state: CloudTurnState::Discarded,
                at: (self.now)(),
                ..turn
            },
        );
        let _ = self.write_store(&current, true);
        for other_id in &resolved_ids {
            self.tell(&current, other_id);
        }
        self.tell(&current, mission_id);
        let shown = public_turn(&current, &current.turns[mission_id]).expect("turn exists");
        CloudTurnAction::Ok { turn: shown }
    }

    pub fn pull_request(&self, mission_id: &str, message: &str) -> CloudPullRequestAction {
        let store = self.read_store();
        let Some(turn) = store.turns.get(mission_id).cloned() else {
            return CloudPullRequestAction::Err {
                message: "That change is not waiting on your cloud computer any more.".into(),
            };
        };
        let Some(task) = store.tasks.get(&turn.task_id).cloned() else {
            return CloudPullRequestAction::Err {
                message: "That change is not waiting on your cloud computer any more.".into(),
            };
        };
        if turn.state != CloudTurnState::There {
            return CloudPullRequestAction::Err {
                message: "That change is not waiting on your cloud computer any more.".into(),
            };
        }
        let text = message.trim();
        let mut lines = text.split('\n');
        let subject = lines.next().unwrap_or("").trim();
        if subject.is_empty() {
            return CloudPullRequestAction::Err {
                message: "A pull request needs a title: the message's first line.".into(),
            };
        }
        let rest_body = lines.collect::<Vec<_>>().join("\n");
        let body = rest_body.trim();

        // Pushed and opened by an earlier press whose last step failed: only that step is left.
        let sent = turn.pull_request.as_ref().and_then(|sent| {
            task.pull_request.as_ref().filter(|pr| pr.number == sent.number).cloned()
        });
        let (request, added) = match sent {
            Some(pr) => (pr, false),
            None => match self.send_pull_request(&task, subject, body, text) {
                Ok(done) => done,
                Err(message) => return CloudPullRequestAction::Err { message },
            },
        };
        // GitHub has it now: when the last step fails, the next press must not open a second one.
        self.note_turn(mission_id, |stored_task, stored| {
            stored_task.pull_request = Some(request.clone());
            stored.pull_request = Some(CloudPullRequest {
                number: request.number,
                url: request.url.clone(),
                into: Some(request.into.clone()),
            });
        });

        let new_base = match self.on_computer(&task.codespace, || {
            self.computers.settle(&task.codespace, &task.task_id, SettleTarget::PullRequest)
        }) {
            Ok(b) => b,
            Err(message) => return CloudPullRequestAction::Err { message },
        };

        let _guard = self.store_lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut current = self.read_store();
        let resolved_ids = resolve_carried(&mut current, &task.task_id, CloudTurnOutcome::Pr);
        if let Some(stored_task) = current.tasks.get_mut(&task.task_id) {
            stored_task.base = new_base;
            stored_task.pull_request = Some(request.clone());
        }
        current.turns.insert(
            mission_id.to_string(),
            StoredTurn {
                state: CloudTurnState::Pr,
                pull_request: Some(CloudPullRequest {
                    number: request.number,
                    url: request.url,
                    into: Some(request.into),
                }),
                at: (self.now)(),
                ..turn
            },
        );
        let _ = self.write_store(&current, true);
        for other_id in &resolved_ids {
            self.tell(&current, other_id);
        }
        self.tell(&current, mission_id);
        let shown = public_turn(&current, &current.turns[mission_id]).expect("turn exists");
        CloudPullRequestAction::Ok { turn: shown, added }
    }

    /// Writes down what a press has already done, before its last step is tried.
    fn note_turn(&self, mission_id: &str, note: impl FnOnce(&mut StoredTask, &mut StoredTurn)) {
        let _guard = self.store_lock.lock().unwrap_or_else(|e| e.into_inner());
        let Ok(mut current) = read_for_admission(&self.file) else { return };
        let Some(turn) = current.turns.get_mut(mission_id) else { return };
        let Some(task) = current.tasks.get_mut(&turn.task_id) else { return };
        note(task, turn);
        let _ = self.write_store(&current, true);
    }

    /// Pushes the change and opens its pull request, or adds it to the conversation's open one (then `true`).
    fn send_pull_request(
        &self,
        task: &StoredTask,
        subject: &str,
        body: &str,
        text: &str,
    ) -> Result<(StoredPr, bool), String> {
        let open = match &task.pull_request {
            Some(pr) => self.computers.pull_request_open(&task.repo, pr.number)?.then(|| pr.clone()),
            None => None,
        };
        let from = task
            .branch
            .as_deref()
            .filter(|b| safe_branch_name(b))
            .map(str::to_string);
        let target = match &open {
            None => PullRequestTarget::New {
                from,
                wanted: branch_from_subject(subject),
            },
            Some(pr) => PullRequestTarget::Add {
                branch: pr.branch.clone(),
            },
        };
        let pushed = self.on_computer(&task.codespace, || self.computers.push_change(
            &task.codespace,
            &task.repo,
            &task.task_id,
            &task.base,
            &target,
            text,
        ))?;

        match open {
            Some(pr) => Ok((pr, true)),
            None => {
                let pr_body = if body.is_empty() { subject } else { body };
                match self.computers.open_pull_request(
                    &task.repo,
                    &pushed.branch,
                    &pushed.into,
                    subject,
                    pr_body,
                ) {
                    Ok(opened) => Ok((StoredPr {
                        number: opened.number,
                        url: opened.url,
                        branch: pushed.branch,
                        into: pushed.into,
                    }, false)),
                    Err(message) => {
                        let _ = self.computers.drop_branch(&task.repo, &pushed.branch);
                        Err(message)
                    }
                }
            }
        }
    }

    pub fn carry(&self, mission_id: &str, folder: &Path, files: &[&str]) -> Vec<CarryFailure> {
        let wanted: Vec<&str> = files.iter().copied().filter(|p| carried_path(p)).collect();
        if wanted.is_empty() { return Vec::new(); }
        let unavailable = || wanted.iter().map(|rel| CarryFailure::new(rel, "could not be sent")).collect();
        let store = self.read_store();
        let Some(turn) = store.turns.get(mission_id) else { return unavailable(); };
        let Some(task) = store.tasks.get(&turn.task_id) else { return unavailable(); };
        use std::io::Read;
        #[cfg(unix)]
        let Ok(root) = fs::File::open(folder) else {
            return wanted.iter().map(|rel| CarryFailure::new(rel, "could not be read")).collect();
        };
        let mut loaded = Vec::new();
        let mut failures = Vec::new();
        let mut room = crate::cloud_computer::MAX_CARRY_BYTES;
        for rel in wanted {
            #[cfg(unix)]
            let file = crate::page_preview::open_beneath(&root, Path::new(rel));
            #[cfg(not(unix))]
            let file = {
                let mut path = folder.to_path_buf();
                let safe = rel.split('/').all(|part| {
                    path.push(part);
                    fs::symlink_metadata(&path).is_ok_and(|meta| !meta.file_type().is_symlink())
                });
                if !safe {
                    failures.push(CarryFailure::new(rel, "could not be read"));
                    continue;
                }
                fs::File::open(path)
            };
            let read_failure = || CarryFailure::new(rel, "could not be read");
            let Ok(file) = file else { failures.push(read_failure()); continue; };
            let Ok(meta) = file.metadata() else { failures.push(read_failure()); continue; };
            if !meta.is_file() { failures.push(read_failure()); continue; }
            if meta.len() > room as u64 {
                failures.push(CarryFailure::new(rel, "is too large"));
                continue;
            }
            let mut bytes = Vec::new();
            if file.take(room as u64 + 1).read_to_end(&mut bytes).is_err() {
                failures.push(read_failure()); continue;
            }
            if bytes.len() > room { failures.push(CarryFailure::new(rel, "is too large")); continue; }
            room -= bytes.len();
            loaded.push(CarriedFile { path: rel.to_string(), bytes });
        }
        if !loaded.is_empty() && self.on_computer(&task.codespace, || {
            self.computers.carry(&task.codespace, &task.task_id, &loaded)
        }).is_err() {
            // One request, no retry. The provider did not confirm any of this batch.
            failures.extend(loaded.iter().map(|file| CarryFailure::new(&file.path, "was not confirmed by the cloud computer")));
        }
        failures
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CarryFailure {
    pub path: String,
    pub reason: &'static str,
}

impl CarryFailure {
    fn new(path: &str, reason: &'static str) -> Self { Self { path: path.to_owned(), reason } }
}

pub fn carry_warning(failures: &[CarryFailure]) -> Option<String> {
    if failures.is_empty() { return None; }
    let details = failures.iter().map(|f| {
        let name = f.path.rsplit('/').next().unwrap_or(&f.path);
        let name: String = name.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        format!("{name} {}", f.reason)
    }).collect::<Vec<_>>().join(", ");
    Some(format!("{} {} did not reach the cloud computer: {details}.", failures.len(),
        if failures.len()==1 {"file"} else {"files"}))
}

fn resolve_carried(
    store: &mut CloudStore,
    task_id: &str,
    outcome: CloudTurnOutcome,
) -> Vec<String> {
    let mut told = Vec::new();
    for other in store.turns.values_mut() {
        if other.task_id == task_id
            && other.state == CloudTurnState::Carried
            && other.outcome.is_none()
        {
            other.outcome = Some(outcome);
            told.push(other.mission_id.clone());
        }
    }
    told
}

fn public_turn(store: &CloudStore, turn: &StoredTurn) -> Option<PublicCloudTurn> {
    let task = store.tasks.get(&turn.task_id)?;
    let open_pull_request = if turn.state == CloudTurnState::There {
        task.pull_request.as_ref().map(|pr| CloudPullRequest {
            number: pr.number,
            url: pr.url.clone(),
            into: None,
        })
    } else {
        None
    };
    Some(PublicCloudTurn {
        mission_id: turn.mission_id.clone(),
        codespace: task.codespace.clone(),
        repo: task.repo.clone(),
        branch: task.branch.clone(),
        task_id: task.task_id.clone(),
        state: turn.state,
        files: turn.files.clone(),
        applied_at: turn.applied_at.clone(),
        problem: turn.problem.clone(),
        pull_request: turn.pull_request.clone(),
        open_pull_request,
        outcome: turn.outcome,
    })
}

fn store_to_json(store: &CloudStore) -> Value {
    let mut tasks = serde_json::Map::new();
    for (k, t) in &store.tasks {
        let mut obj = serde_json::Map::new();
        obj.insert("taskId".into(), json!(t.task_id));
        obj.insert("codespace".into(), json!(t.codespace));
        obj.insert("repo".into(), json!(t.repo));
        if let Some(b) = &t.branch {
            obj.insert("branch".into(), json!(b));
        }
        obj.insert("folder".into(), json!(t.folder));
        obj.insert("base".into(), json!(t.base));
        obj.insert("createdAt".into(), json!(t.created_at));
        if let Some(pr) = &t.pull_request {
            obj.insert(
                "pullRequest".into(),
                json!({
                    "number": pr.number,
                    "url": pr.url,
                    "branch": pr.branch,
                    "into": pr.into,
                }),
            );
        }
        tasks.insert(k.clone(), Value::Object(obj));
    }

    let mut turns = serde_json::Map::new();
    for (k, t) in &store.turns {
        let mut obj = serde_json::Map::new();
        obj.insert("missionId".into(), json!(t.mission_id));
        obj.insert("taskId".into(), json!(t.task_id));
        if let Some(b) = &t.began {
            obj.insert("began".into(), json!(b));
        }
        obj.insert("state".into(), json!(t.state.as_str()));
        if let Some(files) = &t.files {
            let arr: Vec<Value> = files
                .iter()
                .map(|f| {
                    let mut m = serde_json::Map::new();
                    m.insert("path".into(), json!(f.path));
                    m.insert("added".into(), json!(f.added));
                    m.insert("removed".into(), json!(f.removed));
                    if f.binary {
                        m.insert("binary".into(), json!(true));
                    }
                    Value::Object(m)
                })
                .collect();
            obj.insert("files".into(), Value::Array(arr));
        }
        if let Some(a) = &t.applied_at {
            obj.insert("appliedAt".into(), json!(a));
        }
        if let Some(p) = &t.problem {
            obj.insert("problem".into(), json!(p));
        }
        if let Some(pr) = &t.pull_request {
            let mut m = serde_json::Map::new();
            m.insert("number".into(), json!(pr.number));
            m.insert("url".into(), json!(pr.url));
            if let Some(into) = &pr.into {
                m.insert("into".into(), json!(into));
            }
            obj.insert("pullRequest".into(), Value::Object(m));
        }
        if let Some(o) = t.outcome {
            obj.insert("outcome".into(), json!(o.as_str()));
        }
        obj.insert("at".into(), json!(t.at));
        turns.insert(k.clone(), Value::Object(obj));
    }

    let mut out = json!({
        "tasks": Value::Object(tasks),
        "turns": Value::Object(turns),
        "use": store.usage,
    });
    if let Some(since) = &store.use_since {
        out["useSince"] = json!(since);
    }
    if !store.agents.is_empty() {
        let states: BTreeMap<_, BTreeMap<_, _>> = store.agents.iter().map(|(name, agents)| {
            (name, agents.iter().map(|(agent, state)| (agent, state.as_str())).collect())
        }).collect();
        out["agents"] = json!(states);
    }
    out
}

fn store_from_json(value: &Value) -> CloudStore {
    let mut store = CloudStore {
        usage: value.get("use").cloned().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default(),
        use_since: value.get("useSince").and_then(Value::as_str).map(str::to_owned),
        ..CloudStore::default()
    };
    if let Some(agents) = value.get("agents").and_then(Value::as_object) {
        for (name, statuses) in agents.iter().filter(|(name, _)| safe_computer_identity(name)) {
            let states: BTreeMap<_, _> = ["claude", "codex"].into_iter().filter_map(|agent| {
                let state = match statuses[agent].as_str()? {
                    "signed-in" => CloudAgentState::SignedIn,
                    "signed-out" => CloudAgentState::SignedOut,
                    _ => return None,
                };
                Some((agent.to_owned(), state))
            }).collect();
            if !states.is_empty() {
                store.agents.insert(name.clone(), states);
            }
        }
    }
    if let Some(tasks_obj) = value.get("tasks").and_then(Value::as_object) {
        for (k, v) in tasks_obj {
            let Some(obj) = v.as_object() else { continue };
            let pr = obj.get("pullRequest").and_then(Value::as_object).and_then(|p| {
                Some(StoredPr {
                    number: p.get("number")?.as_u64()?,
                    url: p.get("url")?.as_str()?.to_string(),
                    branch: p.get("branch")?.as_str()?.to_string(),
                    into: p.get("into")?.as_str()?.to_string(),
                })
            });
            store.tasks.insert(
                k.clone(),
                StoredTask {
                    task_id: obj.get("taskId").and_then(Value::as_str).unwrap_or(k).into(),
                    codespace: obj
                        .get("codespace")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .into(),
                    repo: obj
                        .get("repo")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .into(),
                    branch: obj
                        .get("branch")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    folder: obj
                        .get("folder")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .into(),
                    base: obj
                        .get("base")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .into(),
                    created_at: obj
                        .get("createdAt")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .into(),
                    pull_request: pr,
                },
            );
        }
    }
    if let Some(turns_obj) = value.get("turns").and_then(Value::as_object) {
        for (k, v) in turns_obj {
            let Some(obj) = v.as_object() else { continue };
            let files = obj.get("files").and_then(Value::as_array).map(|arr| {
                arr.iter()
                    .filter_map(|item| {
                        let m = item.as_object()?;
                        Some(CloudChangeFile {
                            path: m.get("path")?.as_str()?.to_string(),
                            added: m.get("added")?.as_u64()?,
                            removed: m.get("removed")?.as_u64()?,
                            binary: m.get("binary").and_then(Value::as_bool).unwrap_or(false),
                        })
                    })
                    .collect()
            });
            let pr = obj.get("pullRequest").and_then(Value::as_object).and_then(|p| {
                Some(CloudPullRequest {
                    number: p.get("number")?.as_u64()?,
                    url: p.get("url")?.as_str()?.to_string(),
                    into: p.get("into").and_then(Value::as_str).map(str::to_string),
                })
            });
            store.turns.insert(
                k.clone(),
                StoredTurn {
                    mission_id: obj
                        .get("missionId")
                        .and_then(Value::as_str)
                        .unwrap_or(k)
                        .into(),
                    task_id: obj
                        .get("taskId")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .into(),
                    began: obj.get("began").and_then(Value::as_str).map(str::to_string),
                    state: obj
                        .get("state")
                        .and_then(Value::as_str)
                        .map(CloudTurnState::from_str)
                        .unwrap_or(CloudTurnState::Failed),
                    files,
                    applied_at: obj
                        .get("appliedAt")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    problem: obj
                        .get("problem")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    pull_request: pr,
                    outcome: obj
                        .get("outcome")
                        .and_then(Value::as_str)
                        .and_then(CloudTurnOutcome::from_str),
                    at: obj
                        .get("at")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .into(),
                },
            );
        }
    }
    store
}

#[cfg(test)]
#[path = "cloud_turns_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "cloud_turn_sign_in_tests.rs"]
mod sign_in_tests;
