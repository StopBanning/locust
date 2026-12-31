//! Claude Code's own context estimate for the context ring's menu (Electron `main/claude-context.ts` and
//! `shared/context-breakdown.ts`, 0.806).
//!
//! The ring's menu shows what Claude Code's `/context` says fills the conversation, run with the turn's own flags after
//! the turn ends: free (0 turns, no model call), never while a turn runs, once per finished turn. MEASURED 2026-10-19 on
//! Claude Code 2.1.303: `/context` also lists "(deferred)" tools and the autocompact buffer, which are not in the window
//! -- with connectors on, "MCP tools (deferred)" read 200.7k while the whole conversation was 24k. Those never become a
//! bar or a sentence.
//!
//! This is the engine and the reader; `native.rs` feeds it each conversation's newest turn (its session, whether it or
//! any turn it continues is running or starting, a cloud turn left out) and keeps each Claude turn's launch as it
//! starts, and the window's ring menu draws what it reads.

use serde_json::{Map, Value, json};
use std::collections::{HashMap, VecDeque};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// One row of `/context`'s category table: an estimate from Claude Code itself, never one of our own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextCategory {
    pub name: String,
    pub tokens: u64,
}

impl ContextCategory {
    pub fn new(name: &str, tokens: u64) -> Self {
        Self { name: name.to_owned(), tokens }
    }
}

/// `ClaudeContextBreakdown`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaudeContextBreakdown {
    pub categories: Vec<ContextCategory>,
    pub used: u64,
    pub window: u64,
}

impl ClaudeContextBreakdown {
    // Same typed fields as Electron's context breakdown, on the private engine wire.
    pub(crate) fn wire_value(&self) -> Value {
        json!({"categories": self.categories.iter().map(|row| json!({"name": row.name, "tokens": row.tokens})).collect::<Vec<_>>(),
            "used": self.used, "window": self.window})
    }

    pub(crate) fn from_wire(value: &Value) -> Option<Self> {
        let categories = value["categories"].as_array()?.iter().map(|row| {
            Some(ContextCategory::new(row["name"].as_str()?, row["tokens"].as_u64()?))
        }).collect::<Option<Vec<_>>>()?;
        Some(Self { categories, used: value["used"].as_u64()?, window: value["window"].as_u64()? })
    }
}

/// `contextTokens`: 24.5k, 1.2m, 400.
pub fn context_tokens(tokens: u64) -> String {
    let (scale, unit) = if tokens >= 1_000_000 {
        (1_000_000.0, "m")
    } else if tokens >= 1_000 {
        (1_000.0, "k")
    } else {
        (1.0, "")
    };
    let tenths = (tokens as f64 / scale * 10.0).round() / 10.0;
    let figure = if tenths.fract() == 0.0 { format!("{}", tenths as u64) } else { format!("{tenths}") };
    format!("{figure}{unit}")
}

/// `inContext`: deferred tools load only when used, and the autocompact buffer is space held back.
pub fn in_context(row: &ContextCategory) -> bool {
    let name = row.name.to_lowercase();
    !name.trim_end().ends_with("(deferred)") && name != "autocompact buffer"
}

/// `contextCategories`: the four biggest rows in the window, then free space, which is useful even when small.
pub fn context_categories(breakdown: &ClaudeContextBreakdown) -> Vec<ContextCategory> {
    let free = breakdown.categories.iter().position(|row| row.name.to_lowercase() == "free space");
    let mut largest: Vec<ContextCategory> = breakdown
        .categories
        .iter()
        .enumerate()
        .filter(|(i, row)| Some(*i) != free && in_context(row))
        .map(|(_, row)| row.clone())
        .collect();
    // Stable, like Array.prototype.sort: equal rows keep their order.
    largest.sort_by(|a, b| b.tokens.cmp(&a.tokens));
    largest.truncate(4);
    if let Some(i) = free {
        largest.push(breakdown.categories[i].clone());
    }
    largest
}

/// `CONTEXT_ADVICE_SHARE`: below this share of the window a category is not worth a sentence.
pub const CONTEXT_ADVICE_SHARE: f64 = 0.1;

/// `contextAdvice`: point only at the largest category the person can change, once it matters.
pub fn context_advice(breakdown: &ClaudeContextBreakdown) -> Option<String> {
    const CONTROLLED: [&str; 5] = ["connectors", "messages", "skills", "memory files", "custom agents"];
    let mut controlled: Vec<(String, u64)> = Vec::new();
    for row in breakdown.categories.iter().filter(|row| in_context(row)) {
        let name = row.name.to_lowercase();
        let key = if name.starts_with("mcp ") { "connectors".to_owned() } else { name };
        if !CONTROLLED.contains(&key.as_str()) {
            continue;
        }
        match controlled.iter_mut().find(|(k, _)| *k == key) {
            Some((_, tokens)) => *tokens += row.tokens,
            None => controlled.push((key, row.tokens)),
        }
    }
    let threshold = breakdown.window as f64 * CONTEXT_ADVICE_SHARE;
    let mut big: Vec<(String, u64)> = controlled.into_iter().filter(|(_, tokens)| *tokens as f64 >= threshold).collect();
    big.sort_by(|a, b| b.1.cmp(&a.1));
    let (name, tokens) = big.into_iter().next()?;
    let amount = context_tokens(tokens);
    Some(match name.as_str() {
        "connectors" => format!("Your connectors take {amount}: untick ones this teammate does not need in Edit teammate."),
        "messages" => format!("Messages take {amount}. Compact this conversation to make room while keeping a summary."),
        "skills" => format!("Skills take {amount}. Review the project's skills and your Skills library for ones this teammate does not need."),
        "memory files" => format!("Memory files take {amount}. Shorten project instructions that repeat what is already in the conversation."),
        _ => format!("Custom agents take {amount}. Keep only the agent definitions this teammate needs."),
    })
}

fn token_count(value: &str) -> Option<u64> {
    let re = regex::Regex::new(r"(?i)^(\d[\d,]*(?:\.\d+)?)([km])?$").unwrap();
    let caps = re.captures(value.trim())?;
    let number: f64 = caps[1].replace(',', "").parse().ok()?;
    let scale = match caps.get(2).map(|m| m.as_str().to_lowercase()) {
        Some(ref u) if u == "m" => 1_000_000.0,
        Some(ref u) if u == "k" => 1_000.0,
        _ => 1.0,
    };
    let count = number * scale;
    (count.is_finite() && count >= 0.0).then(|| count.round() as u64)
}

/// `parseClaudeContext`: only the category table, never the per-tool tables after it. A missing row is not a zero.
///
/// Free means no turn and no model call. Not `total_cost_usd`: on a resumed session it is that session's earlier spend
/// (MEASURED 2026-10-19: 0.00107 with `num_turns` 0 and `duration_api_ms` 0).
pub fn parse_claude_context(json: &str) -> Option<ClaudeContextBreakdown> {
    let reply: Value = serde_json::from_str(json).ok()?;
    if reply.get("num_turns").and_then(Value::as_f64) != Some(0.0) {
        return None;
    }
    if reply.get("is_error") == Some(&Value::Bool(true)) {
        return None;
    }
    if reply.get("duration_api_ms").and_then(Value::as_f64).is_some_and(|ms| ms > 0.0) {
        return None;
    }
    let markdown = reply.get("result")?.as_str()?.replace('\r', "");
    let total = regex::Regex::new(r"(?i)\*\*Tokens:\*\*\s*([\d.,]+[km]?)\s*/\s*([\d.,]+[km]?)").unwrap();
    let caps = total.captures(&markdown)?;
    let used = token_count(&caps[1])?;
    let window = token_count(&caps[2])?;
    if window == 0 {
        return None;
    }
    let heading = regex::Regex::new(r"(?i)Estimated usage by category").unwrap();
    let mut parts = heading.split(&markdown);
    parts.next();
    let after = parts.next()?;
    let mut categories: Vec<ContextCategory> = Vec::new();
    let mut table = false;
    for line in after.split('\n') {
        if !line.trim().starts_with('|') {
            if table && !line.trim().is_empty() {
                break;
            }
            continue;
        }
        let pieces: Vec<&str> = line.split('|').collect();
        let cells: Vec<String> = if pieces.len() >= 2 {
            pieces[1..pieces.len() - 1].iter().map(|cell| cell.trim().replace("**", "")).collect()
        } else {
            Vec::new()
        };
        if !table {
            if cells.first().map(|c| c.to_lowercase()) != Some("category".to_owned()) {
                return None;
            }
            table = true;
            continue;
        }
        let Some(name) = cells.first() else { continue };
        let Some(tokens) = cells.get(1).and_then(|c| token_count(c)) else { continue };
        if name.is_empty() || name.chars().count() > 80 {
            continue;
        }
        if categories.len() >= 32 || categories.iter().any(|row| row.name.to_lowercase() == name.to_lowercase()) {
            return None;
        }
        categories.push(ContextCategory { name: name.clone(), tokens });
    }
    (!categories.is_empty()).then_some(ClaudeContextBreakdown { used, window, categories })
}

#[derive(Debug, Default)]
struct StopState {
    code: u8,
    finished: bool,
}

/// Why a `/context` run should stop: a starting turn, or its own time running out.
#[derive(Debug, Default)]
pub struct Stop {
    code: AtomicU8,
    state: Mutex<StopState>,
    wake: Condvar,
    #[cfg(test)]
    wakes: std::sync::atomic::AtomicUsize,
}

const RUNNING: u8 = 0;
const STOPPED: u8 = 1;
const TIMED_OUT: u8 = 2;

impl Stop {
    pub fn stop(&self) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if guard.code == RUNNING {
            guard.code = STOPPED;
            self.code.store(STOPPED, Ordering::SeqCst);
        }
        self.wake.notify_all();
    }
    fn finish(&self) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.finished = true;
        self.wake.notify_all();
    }
    fn wait_until_deadline(&self, deadline: Instant) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        while !guard.finished && guard.code == RUNNING {
            let Some(rem) = deadline.checked_duration_since(Instant::now()) else {
                break;
            };
            if rem.is_zero() {
                break;
            }
            #[cfg(test)]
            self.wakes.fetch_add(1, Ordering::SeqCst);
            let (next, _) = self.wake.wait_timeout(guard, rem).unwrap_or_else(|e| e.into_inner());
            guard = next;
        }
        if !guard.finished && guard.code == RUNNING {
            guard.code = TIMED_OUT;
            self.code.store(TIMED_OUT, Ordering::SeqCst);
            self.wake.notify_all();
        }
    }
    pub fn is_stopped(&self) -> bool {
        self.code.load(Ordering::SeqCst) != RUNNING
    }
    /// Stopped by its own time running out, not by a starting turn.
    pub fn timed_out(&self) -> bool {
        self.code.load(Ordering::SeqCst) == TIMED_OUT
    }
}

/// The `/context` process to run: Claude Code with the turn's own flags. Built only by Runtime's
/// `claude::context_command` (`ContextCommand::for_launch`), and kept here as the data a run needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextCommand {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    /// Variables the run is given beyond the app's own (an added account's).
    pub env: Vec<(String, String)>,
}

impl ContextCommand {
    /// `createClaudeContextCommand`: the launch's program, folder and `args` (its host paths already replaced) turned
    /// into the `/context` run by `claude::context_command`, which keeps the turn's tools and refuses a launch that is
    /// not Claude's, has slash commands off, or was cut short.
    pub fn for_launch(launch: &ClaudeContextLaunch, args: &[String], session_id: &str, env: &[(String, String)]) -> Result<Self, String> {
        let mut turn = std::process::Command::new(&launch.executable_path);
        turn.args(args).current_dir(&launch.cwd);
        for (key, value) in env {
            turn.env(key, value);
        }
        let built = crate::runtime::claude::context_command(&turn, session_id)?;
        Ok(Self {
            program: built.get_program().to_string_lossy().into_owned(),
            args: built.get_args().map(|a| a.to_string_lossy().into_owned()).collect(),
            cwd: built.get_current_dir().map(PathBuf::from).unwrap_or_else(|| PathBuf::from(&launch.cwd)),
            env: built
                .get_envs()
                .filter_map(|(k, v)| Some((k.to_string_lossy().into_owned(), v?.to_string_lossy().into_owned())))
                .collect(),
        })
    }
}

const MAX_REPLY_BYTES: usize = 1_048_576;
pub const NOT_AVAILABLE: &str = "Context was not available.";

/// `runClaudeContext`: the lines the process printed, or "Context was not available." when it failed, printed more than
/// a megabyte, or was stopped. Stopping kills the process.
pub fn run_claude_context(command: &ContextCommand, stop: &Stop) -> Result<String, String> {
    let mut line = std::process::Command::new(&command.program);
    line.args(&command.args)
        .current_dir(&command.cwd)
        .envs(command.env.iter().map(|(k, v)| (k, v)))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    let mut child = crate::runtime::process::spawn_when_free(&mut line).map_err(|_| NOT_AVAILABLE.to_owned())?;
    let mut stdout = child.stdout.take().ok_or_else(|| NOT_AVAILABLE.to_owned())?;
    // Told, never joined: something the process started may keep its output open after it is gone.
    let (tell, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut out = Vec::new();
        let mut chunk = [0u8; 8192];
        let mut over = false;
        loop {
            match stdout.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) if out.len() + n > MAX_REPLY_BYTES => over = true,
                Ok(n) if !over => out.extend_from_slice(&chunk[..n]),
                Ok(_) => {}
            }
        }
        let _ = tell.send((out, over));
    });
    let status = loop {
        if stop.is_stopped() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(NOT_AVAILABLE.to_owned());
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(_) => return Err(NOT_AVAILABLE.to_owned()),
        }
    };
    let (out, over) = loop {
        match told.recv_timeout(Duration::from_millis(10)) {
            Ok(read) => break read,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) if !stop.is_stopped() => {}
            Err(_) => return Err(NOT_AVAILABLE.to_owned()),
        }
    };
    if !status.success() || over || stop.is_stopped() {
        return Err(NOT_AVAILABLE.to_owned());
    }
    let text = String::from_utf8(out).map_err(|_| NOT_AVAILABLE.to_owned())?;
    Ok(text.lines().filter(|line| !line.trim().is_empty()).collect::<Vec<_>>().join("\n"))
}

/// `ClaudeContextLaunch`: the turn's own paths and flags. No environment, tokens or transcript.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaudeContextLaunch {
    pub cwd: String,
    pub executable_path: String,
    pub args: Vec<String>,
    /// "read-only", "workspace-write" or "full-access".
    pub sandbox: String,
    pub permission: Option<String>,
    pub browser: Option<String>,
    /// (name, dir).
    pub plugins: Vec<(String, String)>,
}

impl ClaudeContextLaunch {
    fn to_json(&self) -> Value {
        let mut o = Map::new();
        o.insert("cwd".into(), json!(self.cwd));
        o.insert("executablePath".into(), json!(self.executable_path));
        o.insert("args".into(), json!(self.args));
        o.insert("sandbox".into(), json!(self.sandbox));
        o.insert("plugins".into(), Value::Array(self.plugins.iter().map(|(name, dir)| json!({"name": name, "dir": dir})).collect()));
        if let Some(p) = &self.permission {
            o.insert("permission".into(), json!(p));
        }
        if let Some(b) = &self.browser {
            o.insert("browser".into(), json!(b));
        }
        Value::Object(o)
    }

    fn from_json(v: &Value) -> Option<Self> {
        let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
        Some(Self {
            cwd: s("cwd")?,
            executable_path: s("executablePath")?,
            args: v.get("args")?.as_array()?.iter().filter_map(|a| a.as_str().map(str::to_owned)).collect(),
            sandbox: s("sandbox")?,
            permission: s("permission"),
            browser: s("browser"),
            plugins: v
                .get("plugins")
                .and_then(Value::as_array)
                .map(|ps| ps.iter().filter_map(|p| Some((p.get("name")?.as_str()?.to_owned(), p.get("dir")?.as_str()?.to_owned()))).collect())
                .unwrap_or_default(),
        })
    }
}

/// `recordedClaudeContextLaunch`: a launch rebuilt from the turn's own recorded command (its program, flags, folder and
/// sandbox), for a turn whose launch was never kept -- older ledgers already hold the actual argv. Only resources
/// Locust itself made are recognized: a `--mcp-config` in a permission bridge's or browser's own folder (Electron's
/// `locust-permission-`/`locust-browser-`, this engine's `lcp-`/`lcb-`), and `--plugin-dir` copies named project,
/// personal or library. Anything else, or a missing command or folder, gives no launch.
pub fn recorded_claude_context_launch(command: Option<(&str, &[String])>, cwd: Option<&str>, sandbox: &str) -> Option<ClaudeContextLaunch> {
    let (executable_path, args) = command?;
    let cwd = cwd?;
    let name = |path: &Path| path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_owned();
    let parent = |path: &str| Path::new(path).parent().map(name).unwrap_or_default();
    // invariants::socket_dir names this engine's folders `<prefix>-<pid>-<hex>`.
    let own = |folder: &str, prefix: &str| {
        folder.strip_prefix(prefix).and_then(|rest| rest.split_once('-')).is_some_and(|(pid, hex)| {
            !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit()) && !hex.is_empty() && hex.bytes().all(|b| b.is_ascii_hexdigit())
        })
    };
    let (mut permission, mut browser) = (None, None);
    let mut plugins = Vec::new();
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--mcp-config" => {
                while let Some(path) = args.get(index + 1).filter(|next| !next.starts_with("--")) {
                    index += 1;
                    let folder = parent(path);
                    if folder.starts_with("locust-permission-") || own(&folder, "lcp-") {
                        permission = Some(path.clone());
                    } else if folder.starts_with("locust-browser-") || own(&folder, "lcb-") {
                        browser = Some(path.clone());
                    } else {
                        return None;
                    }
                }
            }
            "--plugin-dir" => {
                index += 1;
                let dir = args.get(index)?;
                let plugin = name(Path::new(dir));
                if !["project", "personal", "library"].contains(&plugin.as_str()) {
                    return None;
                }
                plugins.push((plugin, dir.clone()));
            }
            _ => {}
        }
        index += 1;
    }
    Some(ClaudeContextLaunch {
        cwd: cwd.to_owned(),
        executable_path: executable_path.to_owned(),
        args: args.to_vec(),
        sandbox: sandbox.to_owned(),
        permission,
        browser,
        plugins,
    })
}

/// `ClaudeContextTurn`: a conversation's latest turn, as the ledger knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaudeContextTurn {
    pub mission_id: String,
    pub session_id: String,
    pub busy: bool,
    pub account: Option<String>,
    pub fallback: Option<ClaudeContextLaunch>,
}

/// A `/context` command made ready from a launch, and what tidies up after it.
pub struct PreparedContext {
    pub command: ContextCommand,
    pub dispose: Box<dyn FnOnce() + Send>,
}

type Resolve = dyn Fn(&str) -> Option<ClaudeContextTurn> + Send + Sync;
type Prepare = dyn Fn(&ClaudeContextLaunch, &ClaudeContextTurn) -> Result<PreparedContext, String> + Send + Sync;
/// What runs `/context` and hands back its lines: `run_claude_context`, or a stand-in.
pub type Run = dyn Fn(&ContextCommand, &Stop) -> Result<String, String> + Send + Sync;

/// Something the host holds for one `/context` run (a permission bridge, a browser registration, skill copies) and lets
/// go of when it is dropped.
pub type Held = Box<dyn Send>;
/// A host resource made again for one run: its new config path, and what to drop when the run is done.
pub type MakeAgain<'a> = &'a (dyn Fn(&str, &str, &str) -> Result<(String, Held), String> + Sync);

/// The host resources a `/context` run needs again (`prepareClaudeContextLaunch`'s `resources`).
pub struct ContextResources<'a> {
    /// The account's variables, as discovery would give the turn.
    pub env: Vec<(String, String)>,
    /// (run id, conversation, folder) to a fresh permission bridge config.
    pub permission: MakeAgain<'a>,
    /// (run id, conversation, folder) to a fresh browser config.
    pub browser: MakeAgain<'a>,
    /// (own skills, auto) to fresh copies of the turn's skill plugins, by name and folder.
    pub skills: &'a (dyn Fn(bool, bool) -> Result<(Vec<(String, String)>, Held), String> + Sync),
}

/// `prepareClaudeContextLaunch`: recreate the host resources that have expired since the turn, never re-deciding its
/// tools, connector choice or mode, and build the `/context` run from the launch with their new paths in place of the
/// old. Whatever was made again is let go of by `dispose`, or at once when it fails.
pub fn prepare_claude_context_launch(launch: &ClaudeContextLaunch, turn: &ClaudeContextTurn, resources: &ContextResources) -> Result<PreparedContext, String> {
    let run_id = format!("context_{}", crate::invariants::unique_nanos());
    let mut held: Vec<Held> = Vec::new();
    let mut replacements: HashMap<String, String> = HashMap::new();
    if let Some(old) = &launch.permission {
        let (path, keep) = (resources.permission)(&run_id, &turn.mission_id, &launch.cwd)?;
        held.push(keep);
        replacements.insert(old.clone(), path);
    }
    if let Some(old) = &launch.browser {
        let (path, keep) = (resources.browser)(&run_id, &turn.mission_id, &launch.cwd)?;
        held.push(keep);
        replacements.insert(old.clone(), path);
    }
    if !launch.plugins.is_empty() {
        let own = launch.plugins.iter().any(|(name, _)| name == "personal");
        let (copies, keep) = (resources.skills)(own, launch.sandbox == "full-access")?;
        held.push(keep);
        for (name, dir) in &launch.plugins {
            let copy = copies.iter().find(|(candidate, _)| candidate == name).ok_or("The turn's skills are unavailable.")?;
            replacements.insert(dir.clone(), copy.1.clone());
        }
    }
    let args: Vec<String> = launch.args.iter().map(|arg| replacements.get(arg).cloned().unwrap_or_else(|| arg.clone())).collect();
    let command = ContextCommand::for_launch(launch, &args, &turn.session_id, &resources.env)?;
    Ok(PreparedContext { command, dispose: Box::new(move || drop(held)) })
}

/// What the reader is built from (`createClaudeContextReader`'s options).
pub struct ReaderOptions {
    /// Where each conversation's last launch is kept (paths and flags only).
    pub file: PathBuf,
    pub resolve: Arc<Resolve>,
    pub prepare: Arc<Prepare>,
    /// `runClaudeContext` unless a caller gives another.
    pub run: Option<Arc<Run>>,
    pub timeout: Duration,
}

type Answer = Option<ClaudeContextBreakdown>;

struct Pending {
    stop: Arc<Stop>,
    done: Arc<(Mutex<Option<Answer>>, Condvar)>,
}

#[derive(Default)]
struct Inner {
    cache: VecDeque<(String, Answer)>,
    pending: HashMap<String, Pending>,
    launches: Option<Vec<(String, ClaudeContextLaunch)>>,
}

/// `createClaudeContextReader`: no polling. One lazy, silent result per finished turn; a starting turn stops any
/// inspection first and waits for it.
pub struct ClaudeContextReader {
    options: ReaderOptions,
    inner: Mutex<Inner>,
    writes: Mutex<()>,
}

const CACHE_LIMIT: usize = 64;
const LAUNCH_LIMIT: usize = 128;

impl ClaudeContextReader {
    pub fn new(options: ReaderOptions) -> Self {
        Self { options, inner: Mutex::new(Inner::default()), writes: Mutex::new(()) }
    }

    fn load(&self, inner: &mut Inner) -> Result<(), String> {
        if inner.launches.is_some() {
            return Ok(());
        }
        let launches = match std::fs::read_to_string(&self.options.file) {
            Ok(text) => {
                // A damaged file is begun again: it holds only how recent turns were started.
                let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
                v.as_object()
                    .map(|o| o.iter().filter_map(|(k, l)| Some((k.clone(), ClaudeContextLaunch::from_json(l)?))).collect())
                    .unwrap_or_default()
            }
            Err(e) if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::InvalidData) => Vec::new(),
            Err(e) => return Err(e.to_string()),
        };
        inner.launches = Some(launches);
        Ok(())
    }

    /// `remember`: keep a turn's launch so `/context` can run with the same flags after it ends.
    pub fn remember(&self, mission_id: &str, launch: ClaudeContextLaunch) -> Result<(), String> {
        let _write = crate::invariants::gate(&self.writes);
        let saved = {
            let mut inner = self.inner.lock().unwrap();
            self.load(&mut inner)?;
            let launches = inner.launches.as_mut().unwrap();
            launches.retain(|(id, _)| id != mission_id);
            launches.push((mission_id.to_owned(), launch));
            while launches.len() > LAUNCH_LIMIT {
                launches.remove(0);
            }
            Value::Object(launches.iter().map(|(id, l)| (id.clone(), l.to_json())).collect())
        };
        write_private(&self.options.file, &saved.to_string())
    }

    fn cache_result(inner: &mut Inner, key: &str, answer: Answer) {
        inner.cache.retain(|(k, _)| k != key);
        inner.cache.push_back((key.to_owned(), answer));
        while inner.cache.len() > CACHE_LIMIT {
            inner.cache.pop_front();
        }
    }

    /// `read`: the breakdown for a conversation's last finished turn, or nothing while a turn runs or when `/context`
    /// failed. Blocks until it is known; a second ask for the same turn waits on the first.
    pub fn read(&self, mission_id: &str) -> Answer {
        let turn = (self.options.resolve)(mission_id)?;
        if turn.busy {
            return None;
        }
        let key = format!("{}:{}", turn.mission_id, turn.session_id);
        let (stop, done) = {
            let mut inner = self.inner.lock().unwrap();
            if let Some((_, answer)) = inner.cache.iter().find(|(k, _)| *k == key) {
                return answer.clone();
            }
            if let Some(held) = inner.pending.get(&key) {
                let done = held.done.clone();
                drop(inner);
                return wait(&done);
            }
            let pending = Pending { stop: Arc::new(Stop::default()), done: Arc::new((Mutex::new(None), Condvar::new())) };
            let handles = (pending.stop.clone(), pending.done.clone());
            inner.pending.insert(key.clone(), pending);
            handles
        };

        let mut prepared: Option<PreparedContext> = None;
        let deadline = Instant::now() + self.options.timeout;
        let answer = self.inspect(mission_id, &turn, &key, &stop, deadline, &mut prepared);
        if let Some(p) = prepared.take() {
            (p.dispose)();
        }
        {
            let mut inner = self.inner.lock().unwrap();
            if stop.timed_out() {
                Self::cache_result(&mut inner, &key, None);
            }
            inner.pending.remove(&key);
        }
        let (slot, ready) = &*done;
        *slot.lock().unwrap() = Some(answer.clone());
        ready.notify_all();
        answer
    }

    fn inspect(
        &self,
        mission_id: &str,
        turn: &ClaudeContextTurn,
        key: &str,
        stop: &Arc<Stop>,
        deadline: Instant,
        prepared: &mut Option<PreparedContext>,
    ) -> Answer {
        let failed = |this: &Self| {
            // A stop for a starting turn is not a failure to remember: the next finished turn reads again.
            if !stop.is_stopped() || stop.timed_out() {
                Self::cache_result(&mut this.inner.lock().unwrap(), key, None);
            }
            None
        };
        let launch = {
            drop(crate::invariants::gate(&self.writes));
            let mut inner = self.inner.lock().unwrap();
            if self.load(&mut inner).is_err() {
                drop(inner);
                return failed(self);
            }
            inner.launches.as_ref().unwrap().iter().find(|(id, _)| *id == turn.mission_id).map(|(_, l)| l.clone())
        };
        let Some(launch) = launch.or_else(|| turn.fallback.clone()) else { return None };
        match (self.options.prepare)(&launch, turn) {
            Ok(p) => *prepared = Some(p),
            Err(_) => return failed(self),
        }
        let still_finished = |this: &Self| {
            let current = (this.options.resolve)(mission_id);
            !stop.is_stopped() && current.is_some_and(|c| !c.busy && c.mission_id == turn.mission_id)
        };
        if !still_finished(self) {
            return None;
        }
        // The time limit, watched beside the run, so that a run that waits on its stop is ended by it too.
        let watch = {
            let stop = stop.clone();
            std::thread::spawn(move || stop.wait_until_deadline(deadline))
        };
        let command = &prepared.as_ref().unwrap().command;
        let raw = match &self.options.run {
            Some(run) => run(command, stop),
            None => run_claude_context(command, stop),
        };
        stop.finish();
        let _ = watch.join();
        let ran_out = stop.timed_out();
        let Ok(raw) = raw else { return failed(self) };
        if ran_out || !still_finished(self) {
            return None;
        }
        let answer = parse_claude_context(&raw);
        Self::cache_result(&mut self.inner.lock().unwrap(), key, answer.clone());
        answer
    }

    /// `beforeStart`: stop every inspection and wait for each to finish, before a turn starts.
    pub fn before_start(&self) {
        let waiting: Vec<Arc<(Mutex<Option<Answer>>, Condvar)>> = {
            let inner = self.inner.lock().unwrap();
            inner.pending.values().map(|p| {
                p.stop.stop();
                p.done.clone()
            }).collect()
        };
        for done in waiting {
            wait(&done);
        }
    }
}

fn wait(done: &(Mutex<Option<Answer>>, Condvar)) -> Answer {
    let (slot, ready) = done;
    let mut guard = slot.lock().unwrap();
    while guard.is_none() {
        guard = ready.wait(guard).unwrap();
    }
    guard.clone().unwrap()
}

/// Written beside itself and moved into place, readable by this user only.
fn write_private(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut tmp = path.as_os_str().to_os_string();
    tmp.push(format!(".{}.tmp", crate::invariants::unique_nanos()));
    let tmp = PathBuf::from(tmp);
    {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        use std::io::Write;
        let mut file = options.open(&tmp).map_err(|e| e.to_string())?;
        file.write_all(content.as_bytes()).map_err(|e| e.to_string())?;
    }
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

#[cfg(test)]
#[path = "claude_context_tests.rs"]
mod tests;
