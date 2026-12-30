//! Claude Code stream-json -> ledger events. Ports createClaudeEventNormalizer (claude-events.ts).
use super::Event;
use crate::runtime::events::text;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}
fn identity(v: &Value, key: &str) -> String {
    s(v, key).replace('\0', "").chars().take(512).collect()
}
fn obj(v: &Value) -> bool {
    v.is_object()
}
fn from_subagent(v: &Value) -> bool {
    !s(v, "parent_tool_use_id").is_empty()
}

const INIT_KEYS: &[&str] = &[
    "session_id",
    "model",
    "permissionMode",
    "cwd",
    "claude_code_version",
    "output_style",
    "apiKeySource",
];
const CLAUDE_SIGNED_OUT: &str = "Claude Code is not signed in. Open a terminal, run claude, and sign in: with your Claude account, or with an Anthropic Console account to pay with an API key. Then send again. Locust never hands an API key from your environment to an agent; to use a Claude API key directly, add it in Settings, Your own models.";

pub fn summarize_init(value: &Value) -> Value {
    let mut summary = json!({});
    for key in INIT_KEYS {
        match &value[*key] {
            Value::String(s) => {
                summary[*key] = json!(s.replace('\0', "").chars().take(512).collect::<String>())
            }
            Value::Number(n) => summary[*key] = json!(n),
            Value::Bool(b) => summary[*key] = json!(b),
            _ => {}
        }
    }
    for (key, label) in [
        ("tools", "toolCount"),
        ("mcp_servers", "mcpServerCount"),
        ("slash_commands", "slashCommandCount"),
        ("agents", "agentCount"),
        ("skills", "skillCount"),
    ] {
        if let Some(arr) = value[key].as_array() {
            summary[label] = json!(arr.len());
        }
    }
    summary
}

pub fn limit_kind_for(status: &str) -> Option<&'static str> {
    let lower = status.to_ascii_lowercase();
    if lower == "allowed" || lower.is_empty() {
        None
    } else if lower.contains("allowed") {
        Some("temporary-rate-limit")
    } else {
        Some("quota-exhausted")
    }
}

pub fn resets_at_iso(value: &Value) -> Option<String> {
    let secs = value.as_f64().filter(|n| n.is_finite())?;
    let ms = secs * 1000.0;
    if !ms.is_finite() {
        return None;
    }
    chrono::DateTime::from_timestamp_millis(ms as i64)
        .map(|d| d.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}

fn window_name(key: &str) -> String {
    key.replace("five_hour", "5-hour")
        .replace("seven_day", "7-day")
        .replace('_', " ")
}

pub fn limit_sentence(info: &Value) -> String {
    let key = s(info, "rateLimitType");
    let windows = &info["unifiedWindows"];
    let own = if key.is_empty() {
        &Value::Null
    } else {
        &windows[key]
    };
    let utilization = info["utilization"]
        .as_f64()
        .or_else(|| own["utilization"].as_f64());
    let percent = utilization
        .filter(|n| n.is_finite())
        .map(|n| (n * 100.0).round() as i64);
    let when = resets_at_iso(&info["resetsAt"])
        .map(|r| format!(" · resets {r}"))
        .unwrap_or_default();
    let window = format!(
        "{} window",
        window_name(if key.is_empty() { "usage" } else { key })
    );
    if limit_kind_for(s(info, "status")) == Some("temporary-rate-limit") {
        match percent {
            None => format!("Your {window} is running low{when}"),
            Some(p) => format!("You've used {p}% of your {window}{when}"),
        }
    } else {
        match percent {
            None => format!("{window}{when}"),
            Some(p) => format!("{window} {p}% used{when}"),
        }
    }
}

pub fn usage_window_text(windows: &Value) -> Option<String> {
    let obj = windows.as_object()?;
    let mut parts: Vec<(i64, String)> = Vec::new();
    for (key, value) in obj {
        let Some(used) = value["utilization"].as_f64().filter(|n| n.is_finite()) else { continue };
        let used = (used * 100.0).round() as i64;
        let label = match key.as_str() {
            "five_hour" => "5-hour window".into(),
            "seven_day" => "7-day window".into(),
            other => format!("{other} window"),
        };
        let resets = resets_at_iso(&value["resetsAt"])
            .map(|r| format!(" · resets {r}"))
            .unwrap_or_default();
        parts.push((used, format!("{label} {used}% used{resets}")));
    }
    if parts.is_empty() {
        return None;
    }
    parts.sort_by_key(|a| std::cmp::Reverse(a.0));
    Some(
        parts
            .into_iter()
            .map(|(_, s)| s)
            .collect::<Vec<_>>()
            .join(" · "),
    )
}

pub fn own_window_text(info: &Value) -> Option<String> {
    let key = s(info, "rateLimitType");
    let utilization = info["utilization"].as_f64().filter(|n| n.is_finite())?;
    if key.is_empty() {
        return None;
    }
    let resets = resets_at_iso(&info["resetsAt"])
        .map(|r| format!(" · resets {r}"))
        .unwrap_or_default();
    Some(format!(
        "{} window {}% used{resets}",
        window_name(key),
        (utilization * 100.0).round() as i64
    ))
}

pub fn claude_tool_target(name: &str, input: &Value) -> Option<String> {
    if !obj(input) {
        return None;
    }
    let first = |keys: &[&str]| {
        keys.iter().find_map(|k| {
            input[*k]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        })
    };
    match name {
        "Bash" => first(&["command"]),
        "Glob" | "Grep" => first(&["pattern", "path"]),
        "Task" | "Agent" => first(&["description", "prompt"]),
        "WebFetch" | "WebSearch" => first(&["url", "query"]),
        "Skill" => first(&["skill"]),
        _ => first(&["file_path", "path", "notebook_path", "command", "pattern"]),
    }
}

pub fn claude_tool_title(name: &str, input: &Value) -> Option<String> {
    if name != "Bash" || !obj(input) {
        return None;
    }
    said(&input["description"])
}

/// codex-events.ts stringValue for a title: a string with something left in it once NUL is taken out, else nothing,
/// so a row with no sentence goes on showing its command.
pub(crate) fn said(v: &Value) -> Option<String> {
    let s = v.as_str()?.replace('\0', "");
    (!s.is_empty()).then_some(s)
}

/// claude-events.ts withoutThinkingEvidence: a thinking block or delta kept only as its type. None when nothing changed.
fn without_thinking_evidence(parsed: &Value) -> Option<Value> {
    let block = |v: &Value| -> Value {
        match v["type"].as_str() {
            Some(t @ ("thinking" | "thinking_delta" | "redacted_thinking" | "signature_delta")) if v.is_object() => json!({"type": t}),
            _ => v.clone(),
        }
    };
    if parsed["type"] == "stream_event" && parsed["event"].is_object() {
        let event = &parsed["event"];
        let has_block = event.get("content_block").is_some();
        let has_delta = event.get("delta").is_some();
        if has_block || has_delta {
            let mut out = parsed.clone();
            if has_block {
                out["event"]["content_block"] = block(&event["content_block"]);
            }
            if has_delta {
                out["event"]["delta"] = block(&event["delta"]);
            }
            return Some(out);
        }
    }
    if parsed["type"] == "assistant" && parsed["message"]["content"].is_array() {
        let mut out = parsed.clone();
        out["message"]["content"] = Value::Array(parsed["message"]["content"].as_array().into_iter().flatten().map(block).collect());
        return Some(out);
    }
    None
}

/// claude-events.ts CLAUDE_COMPACTED and CLAUDE_COMPACTED_ON_REQUEST.
pub const CLAUDE_COMPACTED: &str =
    "The conversation outgrew the model's context, so Claude Code summarized it and carried on from the summary.";
pub const CLAUDE_COMPACTED_ON_REQUEST: &str = "Claude Code summarized the conversation so far, as asked, and carries on from the summary.";

/// THINKING, TIMED AND KEPT (claude-events.ts, correcting 0.489): Claude Code's shown thinking is kept on its row,
/// scrubbed and bounded as Cursor's is (AGENTS.md); opaque redacted_thinking and signatures never are.
#[derive(Debug, Clone)]
struct ThinkingBlock {
    item_id: String,
    text: String,
    redacted: bool,
    completed: bool,
}

struct OpenTool {
    name: String,
    target: Option<String>,
    display_target: Option<String>,
    title: Option<String>,
    parent: Option<String>,
    /// A Bash call run in the background (`run_in_background`), which ends later than its result.
    background: bool,
}

/// claude-events.ts claudeToolBackgrounded.
pub fn claude_tool_backgrounded(name: &str, input: &Value) -> bool {
    name == "Bash" && input["run_in_background"] == true
}

/// claude-events.ts backgroundEnding: how background work ended, in the words its row uses. A stop after the run's own
/// result could only be the run ending.
pub fn background_ending(status: Option<&str>, after_result: bool) -> &'static str {
    match status {
        Some("completed") => "completed",
        Some("failed") => "failed",
        Some("stopped") | Some("killed") => {
            if after_result { "stopped-with-run" } else { "stopped" }
        }
        _ => "ended",
    }
}

/// claude-events.ts claudeShowsOutput: the tools whose printed output Claude Code shows under them.
fn claude_shows_output(name: Option<&str>) -> bool {
    match name {
        None => false,
        Some(n) if n.starts_with("mcp__") => true,
        Some(n) => matches!(n, "Bash" | "BashOutput" | "PowerShell" | "Grep" | "Glob" | "WebFetch" | "WebSearch" | "LS"),
    }
}

/// claude-events.ts claudeToolResultText: a tool_result's string content, or its text parts joined.
fn claude_tool_result_text(block: &Value) -> Option<String> {
    match &block["content"] {
        Value::String(t) => (!t.is_empty()).then(|| t.clone()),
        Value::Array(parts) => {
            let joined = parts
                .iter()
                .filter(|p| p["type"] == "text")
                .filter_map(|p| p["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n");
            (!joined.is_empty()).then_some(joined)
        }
        _ => None,
    }
}

/// claude-events.ts LOCUST_GUARD_SAID: how the command guard's refusals begin.
pub(crate) const LOCUST_GUARD_SAID: &str = "Locust stopped this command before it ran";

/// What Claude Code is told when a card's wait ran out (permission_bridge.rs), and how its call is known again here.
pub(crate) const NOBODY_ANSWERED: &str = "Nobody answered in 10 minutes.";

/// What Claude Code is told when a request was too large for a card (permission_bridge.rs): nobody was asked.
pub(crate) const TOO_LARGE_TO_ASK: &str = "Locust could not ask about this: it was too large to show, so it did not run. Do it in smaller parts.";

/// claude-events.ts claudeFilePatch: the change a file call made, from the record that answers it (`tool_use_result`):
/// its hunks written out, or, for a new or rewritten file, its text compared with what it was.
fn claude_file_patch(result: &Value) -> Option<Value> {
    let path = result["filePath"].as_str()?;
    let hunks: Vec<&Value> = result["structuredPatch"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|h| {
                    ["oldStart", "oldLines", "newStart", "newLines"].iter().all(|k| h[*k].as_f64().is_some_and(f64::is_finite))
                        && h["lines"].as_array().is_some_and(|l| l.iter().all(Value::is_string))
                })
                .collect()
        })
        .unwrap_or_default();
    let unified = if !hunks.is_empty() {
        let side = |prefix: &str| {
            if path.starts_with(['/', '\\']) || path.as_bytes().get(1) == Some(&b':') { path.to_owned() } else { format!("{prefix}{path}") }
        };
        let mut lines = vec![format!("--- {}", side("a/")), format!("+++ {}", side("b/"))];
        let n = |h: &Value, k: &str| super::events::num(h[k].as_f64().unwrap_or(0.0)).to_string();
        for h in hunks {
            lines.push(format!("@@ -{},{} +{},{} @@", n(h, "oldStart"), n(h, "oldLines"), n(h, "newStart"), n(h, "newLines")));
            lines.extend(h["lines"].as_array().into_iter().flatten().filter_map(|l| l.as_str().map(str::to_owned)));
        }
        lines.join("\n") + "\n"
    } else {
        let content = result["content"].as_str()?;
        let original = match &result["originalFile"] {
            Value::Null => None,
            Value::String(t) => Some(t.as_str()),
            _ => return None,
        };
        super::acp_events::unified_diff_text(path, original, content)?
    };
    super::cursor_events::tool_patch_from(&unified)
}

/// One task of Claude Code's to-do list.
#[derive(Debug, Clone)]
struct ClaudeTask {
    id: String,
    subject: String,
    status: String,
}

/// Claude Code's own plan and to-do tools, whose calls are the turn's steps (round 32, Colin's ask 50).
fn is_own_step_tool(name: &str) -> bool {
    matches!(name, "ExitPlanMode" | "TaskCreate" | "TaskUpdate")
}

/// The steps of a plan Claude Code wrote for ExitPlanMode: its numbered items, else its top-level bullets, else each
/// line that is not a heading. Markers are taken off; the words are kept as written.
pub fn plan_steps(plan: &str) -> Vec<String> {
    let indent = |l: &str| l.len() - l.trim_start().len();
    let numbered = |l: &str| -> Option<String> {
        if indent(l) > 3 {
            return None;
        }
        let t = l.trim_start();
        let digits = t.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 || digits > 3 {
            return None;
        }
        let rest = &t[digits..];
        let rest = rest.strip_prefix('.').or_else(|| rest.strip_prefix(')'))?;
        rest.starts_with(' ').then(|| rest.trim().to_owned())
    };
    let bullet = |l: &str| -> Option<String> {
        if indent(l) > 1 {
            return None;
        }
        let t = l.trim_start();
        ["- ", "* ", "+ "].iter().find_map(|m| t.strip_prefix(m)).map(|r| r.trim().to_owned())
    };
    let pick = |f: &dyn Fn(&str) -> Option<String>| plan.lines().filter_map(f).filter(|s| !s.is_empty()).take(100).collect::<Vec<_>>();
    let steps = pick(&numbered);
    if !steps.is_empty() {
        return steps;
    }
    let steps = pick(&bullet);
    if !steps.is_empty() {
        return steps;
    }
    plan.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).take(100).map(str::to_owned).collect()
}

#[derive(Default)]
pub struct ClaudeNormalizer {
    pub thread: Option<String>,
    pub ended: bool,
    count: usize,
    open_tools: HashMap<String, OpenTool>,
    /// Thinking blocks by their index in the streaming message, in the order they opened (indices into `thinking`).
    open_thinking: Vec<(i64, usize)>,
    /// The thinking blocks that can still be reached (claude-events.ts ThinkingBlock), by number: the open ones and the
    /// last 500 by message and index, so a whole block after its stream fills the open one and an echo after the stop
    /// adds no second row. A block neither open nor among those 500 is let go, as Electron's are.
    thinking: HashMap<usize, ThinkingBlock>,
    next_thinking: usize,
    thinking_by_message: HashMap<String, usize>,
    thinking_order: std::collections::VecDeque<String>,
    text_block_id: Option<String>,
    streaming_message_id: Option<String>,
    message_ordinal: usize,
    saw_result: bool,
    terminal_failure: Option<String>,
    terminal_failure_kind: Option<String>,
    /// The failed result's record, kept on the run's failure (claude-events.ts terminalFailureEvidence).
    terminal_failure_evidence: Option<Value>,
    synthetic_error: Option<String>,
    completed_usage: Option<Value>,
    resolved_model: Option<String>,
    /// The model the conversation's own (not a helper's) last complete message names: the per-turn truth. A resumed
    /// session's `modelUsage` adds up every model the session ever ran (measured 9 Dec 2026 on Claude Code 2.1.336:
    /// a haiku turn after a sonnet one reports both keys), so after any model change it cannot name this turn's.
    turn_model: Option<String>,
    /// The plan Claude Code wrote to its own plan file (`~/.claude/plans/<name>.md`) this turn. Since 2.1.336 it writes
    /// the plan there first and calls ExitPlanMode with an empty input (measured 9 Dec 2026), so the plan's steps come
    /// from the file's words when the call carries none. Read off the Write call's input, refused or not: no disk read.
    plan_file: Option<String>,
    /// The run's own plans folder when its config folder is not `~/.claude` (an account's home), from CLAUDE_CONFIG_DIR.
    plans_dir: Option<String>,
    limits: HashSet<String>,
    /// Background work by task id, and the call that started it (claude-events.ts backgroundTasks).
    background_tasks: HashMap<String, Option<String>>,
    /// A helper's type and its summary, by the call that launched it, for that call's end.
    subagent_kinds: HashMap<String, String>,
    subagent_summaries: HashMap<String, String>,
    /// Calls Claude Code refused before they ran (`permission_denied`), and why, for their result that follows.
    refused_calls: HashMap<String, String>,
    /// Calls Locust's command guard stopped (claude-events.ts guardedCalls, guardedCommands, 0.717), by call and by
    /// command, for the result's denials to say as the guard's, not the mode's.
    guarded_calls: HashMap<String, String>,
    /// Claude's own questions by their call, for the line that says one ran out.
    asked: HashMap<String, String>,
    /// Calls whose card nobody answered: already said, so the turn's list of refusals leaves them out.
    unanswered: HashSet<String>,
    guarded_commands: HashMap<String, String>,
    /// Calls of Claude Code's own plan and to-do tools (ExitPlanMode, TaskCreate, TaskUpdate), by id: they are the
    /// turn's steps, never tool rows, so their results close nothing (round 32, Colin's ask 50).
    own_step_calls: HashMap<String, String>,
    own_steps_shown: HashSet<String>,
    /// Claude Code's to-do list as TaskCreate / TaskUpdate keep it, in the order the tasks were made.
    tasks: Vec<ClaudeTask>,
    /// The next number Claude Code gives a task, and which task each TaskCreate call made, so the number its result
    /// names is the one an update uses.
    next_task: usize,
    task_made_by: HashMap<String, usize>,
    /// The teammate's latest model call: its message id, prompt tokens and output tokens (claude-events.ts lastCall),
    /// so the run can say how full the conversation is.
    last_call: Option<(Option<String>, f64, f64)>,
    /// The run was on the subscription's usage windows, and whether it spilled into extra usage.
    on_usage_windows: bool,
    used_extra_usage: bool,
    /// The latest list of the CLI's own commands it announced, until the host takes it.
    learned_commands: Option<Vec<crate::runtime_commands::CommandInfo>>,
    /// Records the process gave, for `recordCount`.
    records: usize,
    /// What the driver knows of the process when the run ends (RuntimeProcessCompletion); a normalizer fed records
    /// alone keeps the defaults.
    pub evidence: ProcessEvidence,
}

/// process-runner.ts RuntimeProcessCompletion, as far as the driver saw it.
#[derive(Debug, Clone, Default)]
pub struct ProcessEvidence {
    /// The exit code, once the driver has seen the process end.
    pub exit_code: Option<i32>,
    pub stderr: String,
    pub stderr_truncated: bool,
    pub oversized_records_dropped: usize,
    /// None until a driver says; a normalizer alone counts a cancellation as forced, as before.
    pub forced_termination_attempted: Option<bool>,
    pub termination_unconfirmed: bool,
    pub ended_after_result: bool,
    pub output_limit_exceeded: bool,
    pub input_delivery_failed: bool,
}

/// claude-events.ts promptTokensOf: input, cache-write and cache-read tokens together.
fn prompt_tokens_of(usage: &Value) -> Option<f64> {
    usage.as_object()?;
    let mut total = None;
    for key in ["input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens"] {
        if let Some(n) = usage[key].as_f64().filter(|n| n.is_finite() && *n >= 0.0) {
            total = Some(total.unwrap_or(0.0) + n);
        }
    }
    total
}

/// claude-events.ts outputTokensOf.
fn output_tokens_of(usage: &Value) -> Option<f64> {
    usage["output_tokens"].as_f64().filter(|n| n.is_finite() && *n >= 0.0)
}

/// Claude Code's own plan file: a Markdown file directly in a `.claude/plans` folder.
fn is_claude_plan_file(path: &str, plans_dir: Option<&str>) -> bool {
    let path = path.replace('\\', "/");
    path.ends_with(".md")
        && path.rsplit_once('/').is_some_and(|(folder, _)| {
            folder.ends_with("/.claude/plans") || plans_dir.is_some_and(|plans| folder == plans.replace('\\', "/").trim_end_matches('/'))
        })
}

impl ClaudeNormalizer {
    /// A reader for a run whose config folder is not `~/.claude`: its plan file is under `plans_dir`.
    pub(crate) fn with_plans_dir(plans_dir: Option<String>) -> Self {
        Self { plans_dir, ..Default::default() }
    }

    /// Claude Code's own plan and to-do calls in a complete message, as `plan.updated` (Codex's `turn/plan/updated`):
    /// ExitPlanMode's plan as its steps, TaskCreate / TaskUpdate as the to-do list they keep. Each call once.
    fn own_steps(&mut self, content: &[Value], evidence: &Value) -> Vec<Event> {
        let mut out = Vec::new();
        for block in content {
            let name = s(block, "name");
            if s(block, "type") == "tool_use" && name == "Write" && is_claude_plan_file(s(&block["input"], "file_path"), self.plans_dir.as_deref()) {
                let words = s(&block["input"], "content");
                if !words.trim().is_empty() {
                    self.plan_file = Some(words.to_owned());
                }
            }
            if s(block, "type") != "tool_use" || !is_own_step_tool(name) {
                continue;
            }
            let item_id = identity(block, "id");
            if item_id.is_empty() || !self.own_steps_shown.insert(item_id.clone()) {
                continue;
            }
            self.own_step_calls.insert(item_id.clone(), name.to_owned());
            let input = &block["input"];
            let plan: Vec<Value> = match name {
                "ExitPlanMode" => plan_steps(Some(s(input, "plan")).filter(|p| !p.trim().is_empty()).or(self.plan_file.as_deref()).unwrap_or("")).iter().map(|step| json!({"step": text(step, 16384), "status": "pending"})).collect(),
                _ => {
                    if name == "TaskCreate" {
                        let subject = s(input, "subject").trim();
                        if subject.is_empty() {
                            continue;
                        }
                        self.next_task = self.next_task.max(1);
                        self.tasks.push(ClaudeTask { id: self.next_task.to_string(), subject: subject.to_owned(), status: "pending".into() });
                        self.task_made_by.insert(item_id.clone(), self.tasks.len() - 1);
                        self.next_task += 1;
                    } else {
                        let id = match &input["taskId"] {
                            Value::String(id) => id.trim().to_owned(),
                            Value::Number(n) => n.to_string(),
                            _ => continue,
                        };
                        let Some(at) = self.tasks.iter().position(|t| t.id == id) else { continue };
                        match s(input, "status") {
                            "deleted" => {
                                self.tasks.remove(at);
                                self.task_made_by.retain(|_, i| *i != at);
                                self.task_made_by.values_mut().for_each(|i| if *i > at { *i -= 1 });
                            }
                            "" => {}
                            status => self.tasks[at].status = status.to_owned(),
                        }
                        if let Some(task) = self.tasks.get_mut(at).filter(|_| s(input, "status") != "deleted")
                            && !s(input, "subject").trim().is_empty()
                        {
                            task.subject = s(input, "subject").trim().to_owned();
                        }
                    }
                    self.tasks.iter().take(100).map(|t| json!({"step": text(&t.subject, 16384), "status": text(&t.status, 512)})).collect()
                }
            };
            if name == "ExitPlanMode" && plan.is_empty() {
                continue;
            }
            let mut payload = json!({"itemId": item_id, "plan": plan, "final": false, "evidence": evidence});
            // The plan Claude Code proposes is the turn's answer, even after it read files to write it (round 34,
            // row 50); a to-do list is work with states, and is never marked.
            if name == "ExitPlanMode" {
                payload["proposed"] = json!(true);
            }
            out.push(self.event("plan.updated", payload));
        }
        out
    }

    /// The number Claude Code gave the task a TaskCreate call made, from its result ("Task #N created successfully").
    fn number_task(&mut self, call: &str, said: &str) {
        let Some(&at) = self.task_made_by.get(call) else { return };
        let number = said.split('#').nth(1).map(|rest| rest.chars().take_while(char::is_ascii_digit).collect::<String>());
        if let Some(n) = number.and_then(|n| n.parse::<usize>().ok())
            && let Some(task) = self.tasks.get_mut(at)
        {
            task.id = n.to_string();
            self.next_task = self.next_task.max(n + 1);
        }
    }

    /// The commands Claude Code announced since this was last asked, for the host's `/` menu.
    pub fn take_commands(&mut self) -> Option<Vec<crate::runtime_commands::CommandInfo>> {
        self.learned_commands.take()
    }
    /// How many thinking blocks are kept, for tests of a long turn.
    #[cfg(test)]
    pub(crate) fn thinking_blocks(&self) -> usize {
        self.thinking.len()
    }

    fn remember_thinking(&mut self, key: String, block: usize) {
        if self.thinking_by_message.insert(key.clone(), block).is_none() {
            self.thinking_order.push_back(key);
        }
        if self.thinking_order.len() > 500
            && let Some(oldest) = self.thinking_order.pop_front()
        {
            self.thinking_by_message.remove(&oldest);
            self.let_go_of_thinking();
        }
    }

    /// Keeps a new thinking block and gives its number.
    fn keep_thinking(&mut self, block: ThinkingBlock) -> usize {
        let at = self.next_thinking;
        self.next_thinking += 1;
        self.thinking.insert(at, block);
        at
    }

    /// Lets go of the thinking blocks that are neither open nor among the last 500 by message.
    fn let_go_of_thinking(&mut self) {
        let reached: HashSet<usize> = self.open_thinking.iter().map(|(_, b)| *b).chain(self.thinking_by_message.values().copied()).collect();
        self.thinking.retain(|at, _| reached.contains(at));
    }

    fn open_thinking_at(&self, index: i64) -> Option<usize> {
        self.open_thinking.iter().find(|(i, _)| *i == index).map(|(_, b)| *b)
    }

    fn event(&mut self, kind: &str, payload: Value) -> Event {
        self.count += 1;
        Event {
            kind: kind.into(),
            payload,
            thread: self.thread.clone(),
        }
    }

    fn process(&self, success: bool, cancelled: bool) -> Value {
        let e = &self.evidence;
        let mut p = json!({
            "exitCode": match e.exit_code { Some(code) => json!(code), None if success => json!(0), None => Value::Null },
            "signal": null,
            "stderr": e.stderr,
            "stderrTruncated": e.stderr_truncated,
            "recordCount": self.records,
            "inputDeliveryFailed": e.input_delivery_failed,
            "outputLimitExceeded": e.output_limit_exceeded,
            "oversizedRecordsDropped": e.oversized_records_dropped,
            "forcedTerminationAttempted": e.forced_termination_attempted.unwrap_or(cancelled),
            "terminationUnconfirmed": e.termination_unconfirmed,
            "startedAt": crate::ledger_write::now(),
            "finishedAt": crate::ledger_write::now()
        });
        if e.ended_after_result {
            p["endedAfterResult"] = json!(true);
        }
        p
    }

    pub fn diagnostic(&mut self, code: &str, message: &str) -> Event {
        self.event(
            "adapter.diagnostic",
            json!({
                "level": "warning",
                "code": code,
                "message": text(message, 16384),
                "terminal": false,
                "evidence": {"runtimeEventType":"claude","redacted":true}
            }),
        )
    }

    /// The turn's `result` record has arrived.
    pub fn saw_result(&self) -> bool {
        self.saw_result
    }
    pub fn finish(&mut self, cancelled: bool, message: &str) -> Event {
        self.ended = true;
        if cancelled {
            let mut p = json!({"process": self.process(false, true)});
            if let Some(t) = &self.thread {
                p["runtimeThreadId"] = json!(t);
            }
            return self.event("run.cancelled", p);
        }
        if let Some(failure) = self.terminal_failure.clone() {
            let mut p = json!({
                "kind": self.terminal_failure_kind.clone().unwrap_or_else(|| "unknown".into()),
                "message": failure,
                "runtimeTerminal": "failed",
                "process": self.process(false, false)
            });
            if let Some(evidence) = &self.terminal_failure_evidence {
                p["evidence"] = evidence.clone();
            }
            if let Some(t) = &self.thread {
                p["runtimeThreadId"] = json!(t);
            }
            return self.event("run.failed", p);
        }
        // A result followed by a failed exit is not a success, unless the host ended it for what it left running
        // (endedAfterResult, 2026-10-09): the turn finished, and the record says so.
        let failed_exit = self.evidence.exit_code.is_some_and(|code| code != 0) && !self.evidence.ended_after_result;
        if !self.saw_result || failed_exit {
            let mut p = json!({
                "kind": "process-failed",
                "message": if self.evidence.output_limit_exceeded {
                    super::records::OUTPUT_LIMIT_MESSAGE.into()
                } else if self.saw_result {
                    format!("Claude Code exited with code {}.", self.evidence.exit_code.unwrap_or(-1))
                } else if message.is_empty() {
                    "Claude Code ended without a terminal result record.".into()
                } else {
                    text(message, 16384)
                },
                "runtimeTerminal": if self.saw_result { "completed" } else { "missing" },
                "process": self.process(false, false)
            });
            if let Some(t) = &self.thread {
                p["runtimeThreadId"] = json!(t);
            }
            return self.event("run.failed", p);
        }
        let mut p = json!({"process": self.process(true, false)});
        if let Some(t) = &self.thread {
            p["runtimeThreadId"] = json!(t);
        }
        if let Some(usage) = &self.completed_usage {
            let mut usage = usage.clone();
            if let Some((_, prompt, output)) = self.last_call {
                usage["contextTokens"] = super::events::num(prompt + output);
            }
            if self.on_usage_windows && !self.used_extra_usage {
                usage["billing"] = json!("subscription");
            }
            p["usage"] = usage;
        }
        if let Some(model) = &self.resolved_model {
            p["resolvedModel"] = json!(model);
        }
        self.event("run.completed", p)
    }

    pub fn accept(&mut self, parsed: &Value) -> Vec<Event> {
        if self.ended {
            return vec![];
        }
        self.records += 1;
        let type_name = s(parsed, "type");
        if type_name == super::records::MALFORMED_RECORD {
            let raw = super::events::malformed_raw(s(parsed, "line"));
            return vec![self.event(
                "adapter.diagnostic",
                json!({
                    "level": "warning",
                    "code": "claude.malformed_record",
                    "message": s(parsed, "why"),
                    "terminal": false,
                    "evidence": super::events::diagnostic_evidence(None, Some(&raw), "claude")
                }),
            )];
        }
        if type_name.is_empty() {
            return vec![];
        }
        // The record kept as evidence, with thinking cut to its type (claude-events.ts withoutThinkingEvidence).
        let safe = without_thinking_evidence(parsed);
        let (raw, changed) = super::events::evidence_raw(safe.as_ref().unwrap_or(parsed));
        let evidence = json!({"runtimeEventType": type_name, "raw": raw, "redacted": changed || safe.is_some()});

        if type_name == "tool_progress" {
            return vec![];
        }

        if type_name == "control_request" {
            // The approval channel answers on the wire; no ledger diagnostic here.
            return vec![];
        }

        if type_name == "rate_limit_event" {
            let info = if obj(&parsed["rate_limit_info"]) {
                &parsed["rate_limit_info"]
            } else {
                &Value::Null
            };
            let mut out = Vec::new();
            // Emit limit then reading in that order (0.413 sequence counting).
            if info["unifiedWindows"].as_object().is_some_and(|w| !w.is_empty()) {
                self.on_usage_windows = true;
            }
            if info["isUsingOverage"] == true {
                self.used_extra_usage = true;
            }
            if let Some(kind) = limit_kind_for(s(info, "status")) {
                let key = format!("{kind}:{}", limit_sentence(info));
                if self.limits.insert(key) {
                    out.push(self.event(
                        "route.limit_detected",
                        json!({
                            "kind": kind,
                            "message": text(&limit_sentence(info), 16384),
                            "evidence": evidence
                        }),
                    ));
                }
            }
            if let Some(window) =
                usage_window_text(&info["unifiedWindows"]).or_else(|| own_window_text(info))
            {
                out.push(self.event(
                    "adapter.diagnostic",
                    json!({
                        "code": "claude.usage_window",
                        "level": "info",
                        "terminal": false,
                        "message": text(&window, 16384),
                        "evidence": evidence
                    }),
                ));
            }
            return out;
        }

        if type_name == "system" {
            let subtype = s(parsed, "subtype");
            if subtype == "init" {
                self.thread = Some(identity(parsed, "session_id")).filter(|s| !s.is_empty());
                let summary = summarize_init(parsed);
                return vec![self.event(
                    "run.started",
                    json!({
                        "runtimeThreadId": self.thread.clone().unwrap_or_default(),
                        "evidence": {"runtimeEventType":"system","raw":summary,"redacted":true}
                    }),
                )];
            }
            if subtype == "task_started" || subtype == "task_progress" {
                let task_id = Some(identity(parsed, "task_id")).filter(|t| !t.is_empty()).unwrap_or_else(|| "task".into());
                let started_by = Some(identity(parsed, "tool_use_id")).filter(|t| !t.is_empty());
                let string_of = |k: &str| parsed[k].as_str().filter(|v| !v.is_empty()).map(str::to_owned);
                if parsed["is_backgrounded"] == true || self.background_tasks.contains_key(&task_id) {
                    let call_id = started_by.clone().or_else(|| self.background_tasks.get(&task_id).cloned().flatten());
                    self.background_tasks.insert(task_id.clone(), call_id.clone());
                    if let Some(id) = &call_id
                        && let Some(open) = self.open_tools.get_mut(id)
                    {
                        open.background = true;
                    }
                    if let (Some(id), Some(kind)) = (&call_id, string_of("subagent_type")) {
                        self.subagent_kinds.insert(id.clone(), kind);
                    }
                    let doing = [string_of("description"), string_of("last_tool_name").map(|t| format!("last tool {t}"))]
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>()
                        .join(" · ");
                    let mut p = json!({
                        "stepKind": "item",
                        "itemId": call_id.unwrap_or_else(|| format!("background:{task_id}")),
                        "itemType": "background",
                        "status": "running",
                        "evidence": evidence
                    });
                    if !doing.is_empty() {
                        p["message"] = json!(text(&doing, 16384));
                    }
                    return vec![self.event("step.started", p)];
                }
                let kind = string_of("subagent_type");
                let words: Vec<String> = [kind.clone(), string_of("description"), string_of("last_tool_name").map(|t| format!("last tool {t}"))]
                    .into_iter()
                    .flatten()
                    .collect();
                if let (Some(id), Some(k)) = (&started_by, &kind) {
                    self.subagent_kinds.insert(id.clone(), k.clone());
                }
                let mut p = json!({"stepKind":"item","itemId":format!("subagent:{task_id}"),"itemType":"subagent","evidence":evidence});
                if !words.is_empty() {
                    p["message"] = json!(text(&words.join(" · "), 16384));
                }
                return vec![self.event("step.started", p)];
            }
            if subtype == "task_notification" {
                let task_id = Some(identity(parsed, "task_id")).filter(|t| !t.is_empty()).unwrap_or_else(|| "task".into());
                let tool_use_id = Some(identity(parsed, "tool_use_id")).filter(|t| !t.is_empty());
                let summary = parsed["summary"].as_str().filter(|v| !v.is_empty()).map(str::to_owned);
                let status = parsed["status"].as_str().filter(|v| !v.is_empty());
                if self.background_tasks.contains_key(&task_id) {
                    let call_id = tool_use_id.or_else(|| self.background_tasks.get(&task_id).cloned().flatten());
                    self.background_tasks.remove(&task_id);
                    let ended = background_ending(status, self.saw_result);
                    let mut p = json!({
                        "stepKind": "item",
                        "itemId": call_id.unwrap_or_else(|| format!("background:{task_id}")),
                        "itemType": "background",
                        "status": ended,
                        "evidence": evidence
                    });
                    if let Some(said) = &summary {
                        p["message"] = json!(text(said, 16384));
                    }
                    return vec![self.event(if ended == "failed" { "step.failed" } else { "step.completed" }, p)];
                }
                if let (Some(id), Some(said)) = (&tool_use_id, &summary) {
                    self.subagent_summaries.insert(id.clone(), said.clone());
                }
                let mut p = json!({"stepKind":"item","itemId":format!("subagent:{task_id}"),"itemType":"subagent","evidence":evidence});
                if let Some(st) = status {
                    p["status"] = json!(st);
                }
                return vec![self.event(if status == Some("failed") { "step.failed" } else { "step.completed" }, p)];
            }
            if subtype == "task_updated" || subtype == "thinking_tokens" {
                return vec![];
            }
            if subtype == "permission_denied" {
                let call_id = identity(parsed, "tool_use_id");
                let why = parsed["decision_reason"].as_str().or_else(|| parsed["message"].as_str()).unwrap_or("");
                if !call_id.is_empty() {
                    self.refused_calls.insert(call_id, why.to_owned());
                }
                return vec![];
            }
            if subtype == "background_tasks_changed" {
                return vec![];
            }
            // The person's slash commands and skills, with descriptions: sent twice at the start of every run, 44 KB
            // each, and no part of the run's news, so never the ledger's (0.426): handed to the host for the `/` menu.
            if subtype == "commands_changed" {
                let listed = crate::runtime_commands::commands_from(&parsed["commands"]);
                if !listed.is_empty() {
                    self.learned_commands = Some(listed);
                }
                return vec![];
            }
            if subtype == "compact_boundary" {
                let manual = parsed["compact_metadata"]["trigger"] == "manual";
                return vec![self.event(
                    "adapter.diagnostic",
                    json!({
                        "code": "claude.context_compacted",
                        "level": "info",
                        "terminal": false,
                        "message": if manual { CLAUDE_COMPACTED_ON_REQUEST } else { CLAUDE_COMPACTED },
                        "evidence": evidence
                    }),
                )];
            }
            if subtype == "notification" {
                let text_v = s(parsed, "text");
                if text_v.is_empty() {
                    return vec![];
                }
                let immediate = s(parsed, "priority") == "immediate";
                let cleaned = regex_replace_ctrl(text_v);
                return vec![self.event(
                    "adapter.diagnostic",
                    json!({
                        "code": "claude.notification",
                        "level": if immediate { "warning" } else { "info" },
                        "terminal": false,
                        "message": text(&cleaned, 16384),
                        "evidence": evidence
                    }),
                )];
            }
            // Any other system record is the turn moving on: its status, as a step (claude-events.ts).
            let mut p = json!({"stepKind":"turn","evidence":evidence});
            if !subtype.is_empty() {
                p["status"] = json!(subtype);
            }
            if let Some(st) = parsed["status"].as_str().filter(|v| !v.is_empty()) {
                p["message"] = json!(st);
            }
            return vec![self.event("step.started", p)];
        }

        if type_name == "stream_event" {
            let inner = if obj(&parsed["event"]) {
                &parsed["event"]
            } else {
                &Value::Null
            };
            let inner_type = s(inner, "type");
            if inner_type == "message_start" {
                let message = &inner["message"];
                if let Some(prompt) = prompt_tokens_of(&message["usage"])
                    && !from_subagent(parsed)
                {
                    let id = Some(identity(message, "id")).filter(|s| !s.is_empty());
                    self.last_call = Some((id, prompt, output_tokens_of(&message["usage"]).unwrap_or(0.0)));
                }
                if !from_subagent(parsed) {
                    self.open_thinking.clear();
                    self.let_go_of_thinking();
                    self.message_ordinal += 1;
                    self.text_block_id = None;
                    self.streaming_message_id =
                        Some(identity(&inner["message"], "id")).filter(|s| !s.is_empty());
                }
                return vec![self.event(
                    "step.started",
                    json!({"stepKind":"turn","evidence":evidence}),
                )];
            }
            if inner_type == "message_delta" {
                // The call's final output count arrives here, at its end.
                if let Some(output) = output_tokens_of(&inner["usage"])
                    && !from_subagent(parsed)
                    && let Some(call) = self.last_call.as_mut()
                {
                    call.2 = call.2.max(output);
                }
                return vec![];
            }
            if inner_type == "content_block_start" {
                let block = &inner["content_block"];
                let block_type = s(block, "type");
                if (block_type == "thinking" || block_type == "redacted_thinking")
                    && !from_subagent(parsed)
                {
                    let index = inner["index"].as_i64().unwrap_or(0);
                    let item_id = format!("m{}_thinking_{}", self.message_ordinal, index);
                    let redacted = block_type == "redacted_thinking";
                    let shown = if redacted { String::new() } else { text(s(block, "thinking"), 16384) };
                    let at = self.keep_thinking(ThinkingBlock { item_id: item_id.clone(), text: shown, redacted, completed: false });
                    self.open_thinking.retain(|(i, _)| *i != index);
                    self.open_thinking.push((index, at));
                    if let Some(message) = self.streaming_message_id.clone() {
                        self.remember_thinking(format!("{message}:thinking_{index}"), at);
                    }
                    return vec![self.event(
                        "step.started",
                        json!({"stepKind":"reasoning","itemId":item_id,"evidence":evidence}),
                    )];
                }
                if block_type == "tool_use" {
                    let item_id = {
                        let id = identity(block, "id");
                        if id.is_empty() {
                            format!("block_{}", inner["index"].as_i64().unwrap_or(0))
                        } else {
                            id
                        }
                    };
                    let name = {
                        let n = identity(block, "name");
                        if n.is_empty() { "tool".into() } else { n }
                    };
                    if !from_subagent(parsed) && is_own_step_tool(&name) {
                        self.own_step_calls.insert(item_id, name);
                        return vec![];
                    }
                    let parent = if from_subagent(parsed) {
                        Some(identity(parsed, "parent_tool_use_id"))
                    } else {
                        None
                    };
                    self.open_tools.insert(
                        item_id.clone(),
                        OpenTool {
                            name: name.clone(),
                            target: None,
                            display_target: None,
                            title: None,
                            parent: parent.clone(),
                            background: false,
                        },
                    );
                    let mut payload = json!({
                        "itemId": item_id,
                        "toolKind": "tool_use",
                        "name": name,
                        "phase": "started",
                        "evidence": evidence
                    });
                    if let Some(p) = parent {
                        payload["parentItemId"] = json!(p);
                    }
                    return vec![self.event("tool.started", payload)];
                }
                return vec![];
            }
            if inner_type == "content_block_delta" {
                let delta = &inner["delta"];
                let delta_type = s(delta, "type");
                // Shown thinking joins its open block, scrubbed as it arrives and again whole (a key split between
                // deltas is whole only there); a helper's is its own, and redacted thinking has no words to keep.
                if delta_type == "thinking_delta" {
                    if !from_subagent(parsed)
                        && let Some(at) = self.open_thinking_at(inner["index"].as_i64().unwrap_or(0))
                        && let Some(block) = self.thinking.get_mut(&at)
                        && !block.redacted
                    {
                        let joined = format!("{}{}", block.text, super::events::redact_secrets(s(delta, "thinking")));
                        block.text = text(&joined, 16384);
                    }
                    return vec![];
                }
                if delta_type == "redacted_thinking_delta" {
                    return vec![];
                }
                let text_v = s(delta, "text");
                if text_v.is_empty() || from_subagent(parsed) {
                    return vec![];
                }
                let item_id = format!(
                    "m{}_block_{}",
                    self.message_ordinal,
                    inner["index"].as_i64().unwrap_or(0)
                );
                self.text_block_id = Some(item_id.clone());
                return vec![self.event(
                    "message.delta",
                    json!({
                        "itemId": item_id,
                        "operation": "append",
                        "text": text(text_v, 131072),
                        "final": false,
                        "evidence": evidence
                    }),
                )];
            }
            if inner_type == "content_block_stop" {
                let index = inner["index"].as_i64().unwrap_or(0);
                if from_subagent(parsed) {
                    return vec![];
                }
                if let Some(at) = self.open_thinking_at(index)
                    && let Some(block) = self.thinking.get_mut(&at)
                {
                    self.open_thinking.retain(|(i, _)| *i != index);
                    block.completed = true;
                    let said = text(block.text.trim(), 16384);
                    let mut payload = json!({"stepKind":"reasoning","itemId":block.item_id,"evidence":evidence});
                    if !said.is_empty() && !block.redacted {
                        payload["message"] = json!(said);
                    }
                    return vec![self.event("step.completed", payload)];
                }
                return vec![];
            }
            if inner_type == "message_stop" {
                if !from_subagent(parsed) {
                    self.open_thinking.clear();
                    self.let_go_of_thinking();
                }
                return vec![self.event(
                    "step.completed",
                    json!({"stepKind":"turn","evidence":evidence}),
                )];
            }
            return vec![];
        }

        if type_name == "assistant" {
            let message = &parsed["message"];
            let content = message["content"].as_array().cloned().unwrap_or_default();
            if message["model"].as_str() == Some("<synthetic>")
                && parsed["error"].as_str().is_some()
            {
                self.synthetic_error = parsed["error"].as_str().map(str::to_owned);
                return vec![];
            }
            if !from_subagent(parsed)
                && let Some(model) = message["model"].as_str().map(str::trim).filter(|m| !m.is_empty() && *m != "<synthetic>")
            {
                self.turn_model = Some(model.to_owned());
            }
            // The complete message states its call's usage too: the same call as the last `message_start` when the run
            // streams, the only word on it when it does not.
            if !from_subagent(parsed) {
                let id = Some(identity(message, "id")).filter(|s| !s.is_empty());
                let output = output_tokens_of(&message["usage"]);
                let prompt = prompt_tokens_of(&message["usage"]);
                match self.last_call.as_mut() {
                    Some(call) if id.is_some() && call.0 == id => {
                        if let Some(o) = output {
                            call.2 = call.2.max(o);
                        }
                    }
                    _ => {
                        if let Some(p) = prompt {
                            self.last_call = Some((id, p, output.unwrap_or(0.0)));
                        }
                    }
                }
            }
            // A helper's own calls are its row's children (claude-events.ts, helper visibility): this complete message is
            // the first and only word on each, so each opens here, named, under the Agent call that sent the helper.
            // Its words stay out; only its calls are kept.
            if from_subagent(parsed) {
                let parent = identity(parsed, "parent_tool_use_id");
                let mut opened = Vec::new();
                for block in &content {
                    if s(block, "type") != "tool_use" {
                        continue;
                    }
                    let item_id = identity(block, "id");
                    if item_id.is_empty() || self.open_tools.contains_key(&item_id) {
                        continue;
                    }
                    let name = Some(identity(block, "name")).filter(|n| !n.is_empty()).unwrap_or_else(|| "tool".into());
                    let target = claude_tool_target(&name, &block["input"]);
                    let title = claude_tool_title(&name, &block["input"]);
                    let display_target = target.is_none().then(|| crate::tool_fold::short_tool_argument(&name, &block["input"])).flatten();
                    self.open_tools.insert(
                        item_id.clone(),
                        OpenTool { name: name.clone(), target: target.clone(), display_target: display_target.clone(), title: title.clone(), parent: Some(parent.clone()), background: false },
                    );
                    let mut p = json!({
                        "itemId": item_id,
                        "toolKind": "tool_use",
                        "name": name,
                        "parentItemId": parent,
                        "phase": "started",
                        "evidence": evidence
                    });
                    if let Some(t) = &target {
                        p["command"] = json!(text(t, 16384));
                    } else if let Some(hint) = display_target {
                        p["displayTarget"] = json!(hint);
                    }
                    if let Some(t) = &title {
                        p["title"] = json!(text(t, 16384));
                    }
                    opened.push(self.event("tool.started", p));
                }
                return opened;
            }
            let mut restated = self.own_steps(&content, &evidence);
            for (index, block) in content.iter().enumerate() {
                let kind = s(block, "type");
                if kind != "thinking" && kind != "redacted_thinking" {
                    continue;
                }
                let message_id = Some(identity(message, "id")).filter(|id| !id.is_empty());
                let key = format!(
                    "{}:thinking_{index}",
                    message_id.clone().unwrap_or_else(|| format!("m{}", self.message_ordinal))
                );
                // Captures send the whole block BEFORE its content_block_stop: it fills the open block of this message,
                // whatever its index in this record.
                let open = (message_id == self.streaming_message_id)
                    .then(|| self.open_thinking.iter().map(|(_, b)| *b).find(|b| self.thinking.get(b).is_some_and(|t| !t.completed)))
                    .flatten()
                    .or_else(|| self.thinking_by_message.get(&key).copied());
                let said = if kind == "thinking" { text(s(block, "thinking").trim(), 16384) } else { String::new() };
                if let Some(at) = open
                    && self.thinking.contains_key(&at)
                {
                    self.remember_thinking(key, at);
                    let Some(held) = self.thinking.get_mut(&at) else { continue };
                    if held.completed {
                        // A whole echo after the stop must not add another row.
                        continue;
                    }
                    if kind == "redacted_thinking" {
                        held.redacted = true;
                        held.text.clear();
                        continue;
                    }
                    if held.redacted || said.is_empty() {
                        continue;
                    }
                    held.text = said;
                    continue;
                }
                let at = self.keep_thinking(ThinkingBlock {
                    item_id: key.clone(),
                    text: said.clone(),
                    redacted: kind == "redacted_thinking",
                    completed: true,
                });
                self.remember_thinking(key.clone(), at);
                restated.push(self.event("step.started", json!({"stepKind":"reasoning","itemId":key,"evidence":evidence})));
                let mut payload = json!({"stepKind":"reasoning","itemId":key,"evidence":evidence});
                if !said.is_empty() {
                    payload["message"] = json!(said);
                }
                restated.push(self.event("step.completed", payload));
            }
            for block in &content {
                if s(block, "type") != "tool_use" {
                    continue;
                }
                let item_id = identity(block, "id");
                if item_id.is_empty() {
                    continue;
                }
                let Some(open) = self.open_tools.get(&item_id) else {
                    continue;
                };
                if open.name == "AskUserQuestion" {
                    let asked: Vec<&str> = block["input"]["questions"].as_array().into_iter().flatten()
                        .filter_map(|q| q["question"].as_str()).map(str::trim).filter(|q| !q.is_empty()).collect();
                    self.asked.insert(item_id.clone(), text(&asked.join(" "), 2_000));
                }
                let target = claude_tool_target(&open.name, &block["input"]);
                let title = claude_tool_title(&open.name, &block["input"]);
                let display_target = target.is_none().then(|| crate::tool_fold::short_tool_argument(&open.name, &block["input"])).flatten();
                let background = claude_tool_backgrounded(&open.name, &block["input"]);
                // A helper's type is on its own call, so its row carries it however the launch and its notice are ordered.
                let helper_type = matches!(open.name.as_str(), "Agent" | "Task")
                    .then(|| block["input"]["subagent_type"].as_str().filter(|t| !t.is_empty()).map(str::to_owned))
                    .flatten();
                if let Some(kind) = &helper_type
                    && !self.subagent_kinds.contains_key(&item_id)
                {
                    self.subagent_kinds.insert(item_id.clone(), kind.clone());
                }
                if target.is_none() && title.is_none() && display_target.is_none() && !background {
                    continue;
                }
                let first_naming = open.target.is_none() && open.title.is_none()
                    && (open.display_target.is_none() || target.is_some() || title.is_some()
                        || display_target.as_ref().is_some_and(|hint| Some(hint) != open.display_target.as_ref()));
                if let Some(entry) = self.open_tools.get_mut(&item_id) {
                    if target.is_some() {
                        entry.target = target.clone();
                    }
                    if title.is_some() {
                        entry.title = title.clone();
                    }
                    if display_target.is_some() {
                        entry.display_target = display_target.clone();
                    }
                    entry.background |= background;
                }
                // Announced again only the first time the call can be named (claude-events.ts).
                if !first_naming {
                    continue;
                }
                let open = self
                    .open_tools
                    .get(&item_id)
                    // Invariant: tool existence checked before restating its input.
                    .expect("tool existence checked before restating its input");
                let mut payload = json!({
                    "itemId": item_id,
                    "toolKind": "tool_use",
                    "name": open.name,
                    "phase": "started",
                    "evidence": evidence
                });
                if let Some(t) = &target {
                    payload["command"] = json!(text(t, 16384));
                } else if let Some(hint) = display_target {
                    payload["displayTarget"] = json!(hint);
                }
                if let Some(t) = &title {
                    payload["title"] = json!(text(t, 16384));
                }
                if background {
                    payload["background"] = json!(true);
                }
                if let Some(kind) = &helper_type {
                    payload["status"] = json!(kind);
                }
                if let Some(p) = &open.parent {
                    payload["parentItemId"] = json!(p);
                }
                restated.push(self.event("tool.started", payload));
            }
            let text_joined = content
                .iter()
                .filter_map(|b| b["text"].as_str())
                .collect::<Vec<_>>()
                .join("");
            if text_joined.is_empty() {
                return restated;
            }
            let message_id = identity(message, "id");
            let streamed_here = self.text_block_id.is_some()
                && (message_id.is_empty()
                    || self
                        .streaming_message_id
                        .as_ref()
                        .is_none_or(|sid| sid == &message_id));
            let item_id = if streamed_here {
                self.text_block_id
                    .clone()
                    // Invariant: streamed_here requires text_block_id.is_some().
                    .expect("streamed_here requires text_block_id.is_some()")
            } else if !message_id.is_empty() {
                format!("{message_id}:text")
            } else {
                format!("m{}:text", self.message_ordinal)
            };
            restated.push(self.event(
                "message.delta",
                json!({
                    "itemId": item_id,
                    "operation": "replace",
                    "text": text(&text_joined, 131072),
                    "final": true,
                    "evidence": evidence
                }),
            ));
            return restated;
        }

        // A tool result too large to keep: the host dropped it and left a stand-in (records::stand_in), so the call it
        // answered is closed as having answered, with the size it answered in. It read "did not report", which
        // blamed the runtime for the host's cut (claude-events.ts, 0.492).
        if type_name == "locust.oversized" {
            if parsed["recordType"] != "user" {
                return vec![];
            }
            let kb = parsed["bytes"].as_f64().filter(|b| b.is_finite()).map(|b| (b / 1024.0).round() as i64);
            let ids: Vec<String> = parsed["callIds"]
                .as_array()
                .map(|ids| ids.iter().filter_map(|id| id.as_str().map(str::to_owned)).collect())
                .unwrap_or_default();
            let mut events = Vec::new();
            for item_id in ids {
                let Some(open) = self.open_tools.remove(&item_id) else { continue };
                let mut payload = json!({
                    "itemId": item_id,
                    "toolKind": "tool_use",
                    "name": open.name,
                    "phase": "completed",
                    "status": "result too large to keep",
                    "output": format!(
                        "The result was too large to keep{}. The teammate read it; Locust keeps results up to 256 KB.",
                        kb.map(|kb| format!(" ({kb} KB)")).unwrap_or_default()
                    ),
                    "evidence": evidence
                });
                if let Some(t) = &open.target {
                    payload["command"] = json!(text(t, 16384));
                } else if let Some(hint) = &open.display_target {
                    payload["displayTarget"] = json!(hint);
                }
                if let Some(t) = &open.title {
                    payload["title"] = json!(text(t, 16384));
                }
                if open.background {
                    payload["background"] = json!(true);
                }
                if let Some(p) = &open.parent {
                    payload["parentItemId"] = json!(p);
                }
                events.push(self.event("tool.completed", payload));
            }
            return events;
        }

        if type_name == "user" {
            let content = parsed["message"]["content"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            let mut events = Vec::new();
            for block in &content {
                if s(block, "type") != "tool_result" {
                    continue;
                }
                let item_id = identity(block, "tool_use_id");
                if item_id.is_empty() {
                    continue;
                }
                if let Some(name) = self.own_step_calls.remove(&item_id) {
                    if name == "TaskCreate" {
                        self.number_task(&item_id, claude_tool_result_text(block).as_deref().unwrap_or(""));
                    }
                    continue;
                }
                let open = self.open_tools.remove(&item_id);
                if open.is_none() && from_subagent(parsed) {
                    continue;
                }
                let failed = block["is_error"] == true;
                let mut refused_for = self.refused_calls.remove(&item_id);
                // Locust's own guard said no: refused, never run, in its words.
                if failed
                    && let Some(said) = claude_tool_result_text(block)
                    && let Some(at) = said.find(LOCUST_GUARD_SAID)
                {
                    let reason = said[at..].to_owned();
                    self.guarded_calls.insert(item_id.clone(), reason.clone());
                    if let Some(target) = open.as_ref().and_then(|o| o.target.clone()) {
                        self.guarded_commands.insert(target, reason.clone());
                    }
                    refused_for = Some(reason);
                }
                let asked = self.asked.remove(&item_id);
                let unasked = [NOBODY_ANSWERED, TOO_LARGE_TO_ASK].into_iter().find(|words| failed
                    && claude_tool_result_text(block).is_some_and(|said| said.trim().ends_with(words)));
                let (ran_out, too_large) = (unasked == Some(NOBODY_ANSWERED), unasked == Some(TOO_LARGE_TO_ASK));
                if let Some(words) = unasked {
                    refused_for = Some(words.to_owned());
                    self.unanswered.insert(item_id.clone());
                }
                let subagent_kind = self.subagent_kinds.remove(&item_id);
                let subagent_summary = self.subagent_summaries.remove(&item_id);
                let name = open.as_ref().map(|o| o.name.clone()).unwrap_or_else(|| "tool".into());
                let mut payload = json!({
                    "itemId": item_id,
                    "toolKind": "tool_use",
                    "name": name,
                    "phase": "completed",
                    "evidence": evidence
                });
                if let Some(o) = &open {
                    if let Some(t) = &o.target {
                        payload["command"] = json!(text(t, 16384));
                    } else if let Some(hint) = &o.display_target {
                        payload["displayTarget"] = json!(hint);
                    }
                    if let Some(t) = &o.title {
                        payload["title"] = json!(text(t, 16384));
                    }
                    if o.background {
                        payload["background"] = json!(true);
                    }
                    if let Some(p) = &o.parent {
                        payload["parentItemId"] = json!(p);
                    }
                }
                // Refused is not failed: it never ran, and the reason rides along.
                if let Some(why) = &refused_for {
                    payload["status"] = json!("refused");
                    if !why.is_empty() {
                        payload["output"] = json!(text(why, 16384));
                    }
                } else if failed {
                    payload["status"] = json!("error");
                } else if let Some(kind) = &subagent_kind {
                    payload["status"] = json!(kind);
                }
                // What a helper came back with, in its own words.
                if let Some(summary) = &subagent_summary {
                    payload["output"] = json!(text(summary, 16384));
                }
                if !failed
                    && refused_for.is_none()
                    && let Some(patch) = claude_file_patch(&parsed["tool_use_result"])
                {
                    payload["patch"] = patch;
                }
                if refused_for.is_none()
                    && subagent_summary.is_none()
                    && claude_shows_output(open.as_ref().map(|o| o.name.as_str()))
                    && let Some(printed) = claude_tool_result_text(block)
                {
                    payload["output"] = json!(text(&printed, 16384));
                }
                events.push(self.event(if failed { "tool.failed" } else { "tool.completed" }, payload));
                // The card is gone, or never came: the conversation says what was asked and why the answer was no.
                if ran_out || too_large {
                    let message = match asked.filter(|asked| ran_out && !asked.is_empty()) {
                        Some(question) => format!("Claude asked: {question} {NOBODY_ANSWERED} Send your answer as a message."),
                        None => {
                            let tool = named_tool(&name);
                            let what = match open.as_ref().and_then(|o| o.target.as_deref()) {
                                Some(target) => format!("{tool} `{}`", briefly_put(target)),
                                None => tool,
                            };
                            if too_large {
                                format!("Claude asked to use {what}. It was too large to show you, so Locust said no. Ask Claude to do it in smaller parts.")
                            } else {
                                format!("Claude asked to use {what}. Nobody answered in 10 minutes, so Locust said no. Ask Claude to try again.")
                            }
                        }
                    };
                    events.push(self.diagnostic("claude.permission_denied", &message));
                }
            }
            return events;
        }

        if type_name == "result" {
            self.saw_result = true;
            let mut usage = json!({});
            if let Some(n) = parsed["total_cost_usd"].as_f64().filter(|n| n.is_finite()) {
                usage["usd"] = super::events::num(n);
            }
            if obj(&parsed["usage"]) {
                for (from, to) in [
                    ("input_tokens", "inputTokens"),
                    ("output_tokens", "outputTokens"),
                    ("cache_read_input_tokens", "cacheReadTokens"),
                    ("cache_creation_input_tokens", "cacheWriteTokens"),
                ] {
                    if let Some(n) = parsed["usage"][from].as_f64().filter(|n| n.is_finite()) {
                        usage[to] = super::events::num(n);
                    }
                }
            }
            if let Some(model_usage) = parsed["modelUsage"].as_object() {
                // One entry: Electron's rule, unchanged. Several: the turn's own model and its entry, matched by key or
                // canonicalModel, where a message's dated id ("claude-haiku-4-5-20251001") matches its alias
                // ("claude-haiku-4-5").
                let names = |turn: &str, name: &str| {
                    !name.is_empty() && (turn == name || turn.strip_prefix(name).is_some_and(|rest| rest.starts_with('-')))
                };
                let turn_entry = self.turn_model.as_deref().and_then(|turn| {
                    model_usage.iter().find(|(key, entry)| names(turn, key) || names(turn, entry["canonicalModel"].as_str().unwrap_or("")))
                });
                if let Some(turn) = self.turn_model.as_ref().filter(|_| model_usage.len() > 1) {
                    let named = turn_entry
                        .map(|(key, entry)| entry["canonicalModel"].as_str().filter(|s| !s.is_empty()).unwrap_or(key))
                        .unwrap_or(turn);
                    self.resolved_model = Some(named.into());
                } else if model_usage.len() == 1 {
                    let (key, only) = model_usage
                        .iter()
                        .next()
                        // Invariant: model_usage length is exactly one in this branch.
                        .expect("model_usage length is exactly one in this branch");
                    let named = only["canonicalModel"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .unwrap_or(key);
                    if !named.is_empty() {
                        self.resolved_model = Some(named.into());
                    }
                }
                let turn_window = turn_entry
                    .and_then(|(_, entry)| entry["contextWindow"].as_f64())
                    .filter(|n| n.is_finite() && *n > 0.0);
                let mut widest: Option<f64> = None;
                for entry in model_usage.values() {
                    if let Some(w) = entry["contextWindow"]
                        .as_f64()
                        .filter(|n| n.is_finite() && *n > 0.0)
                    {
                        widest = Some(widest.map_or(w, |c| c.max(w)));
                    }
                }
                if let Some(w) = turn_window.or(widest) {
                    usage["contextWindow"] = super::events::num(w);
                }
            }
            if usage.as_object().is_some_and(|o| !o.is_empty()) {
                self.completed_usage = Some(usage);
            }
            let is_error = parsed["is_error"] == true;
            let subtype = s(parsed, "subtype");
            let reason = {
                let t = s(parsed, "terminal_reason");
                if t.is_empty() { subtype } else { t }
            };
            if is_error || (!subtype.is_empty() && subtype != "success") {
                self.terminal_failure_evidence = Some(evidence.clone());
                let said = s(parsed, "result");
                if self.synthetic_error.as_deref() == Some("authentication_failed")
                    || said.starts_with("Not logged in")
                    || said.contains("Please run /login")
                    || said.contains("Invalid API key")
                {
                    self.terminal_failure_kind = Some("authentication-failed".into());
                    self.terminal_failure = Some(CLAUDE_SIGNED_OUT.into());
                } else {
                    let msg = if said.is_empty() {
                        format!(
                            "Claude Code ended with {}.",
                            if reason.is_empty() {
                                "an error"
                            } else {
                                reason
                            }
                        )
                    } else {
                        said.into()
                    };
                    // A provider's JSON is said as a sentence; the record stays the evidence.
                    self.terminal_failure = Some(text(&crate::provider_error::provider_error_sentence(&msg, Some("claude")), 16384));
                }
            }
            let denials = parsed["permission_denials"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            if denials.is_empty() {
                return vec![];
            }
            // Each refusal as said, and whether it was Locust's guard that stopped it: by its call, else its command.
            let listed: Vec<(String, Option<String>, String)> = denials
                .iter()
                // ExitPlanMode is denied so nothing runs, and a question the person dismissed was theirs to dismiss.
                .filter(|d| obj(d) && !matches!(s(d, "tool_name"), "ExitPlanMode" | "AskUserQuestion"))
                // Said when it happened, with the true reason.
                .filter(|d| !self.unanswered.contains(&identity(d, "tool_use_id")))
                .map(|d| {
                    let tool = s(d, "tool_name");
                    let tool = if tool.is_empty() { "a tool" } else { tool };
                    let input = &d["tool_input"];
                    let detail = input["command"]
                        .as_str()
                        .or(input["file_path"].as_str())
                        .or(input["description"].as_str());
                    let raw_tool = tool.to_owned();
                    let call = identity(d, "tool_use_id");
                    let guarded = self
                        .guarded_calls
                        .get(&call)
                        .filter(|_| !call.is_empty())
                        .or_else(|| detail.and_then(|d| self.guarded_commands.get(d)))
                        .cloned();
                    let tool = named_tool(tool);
                    let said = match detail {
                        Some(d) => format!("{tool} `{}`", briefly_put(d)),
                        None => tool,
                    };
                    (said, guarded, raw_tool)
                })
                .collect();
            if listed.is_empty() {
                return vec![];
            }
            // Locust's guard is not the mode: said apart, in what it stopped and why (0.717).
            let (guarded, refused): (Vec<_>, Vec<_>) = listed.into_iter().partition(|(_, g, _)| g.is_some());
            let mut out = vec![];
            if !guarded.is_empty() {
                let guarded: Vec<(String, Option<String>)> = guarded.into_iter().map(|(said, g, _)| (said, g)).collect();
                let message = guarded_sentence(&guarded);
                out.push(self.diagnostic("claude.permission_denied", &message));
            }
            let why = why_refused(&refused.iter().map(|(_, _, tool)| tool.as_str()).collect::<Vec<_>>());
            let refused: Vec<String> = refused.into_iter().map(|(said, _, _)| said).collect();
            if !refused.is_empty() {
                let message = if refused.len() == 1 {
                    format!("Claude Code was not permitted to use {}, so it did not. {why}", refused[0])
                } else {
                    format!("Claude Code was not permitted to use {} tools, so it did not: {}. {why}", refused.len(), refused.join("; "))
                };
                out.push(self.diagnostic("claude.permission_denied", &message));
            }
            return out;
        }

        vec![self.diagnostic(
            "claude.unknown_event",
            &format!("Unhandled Claude record: {type_name}"),
        )]
    }
}

/// claude-events.ts REFUSAL_DETAIL_LIMIT: long enough for an ordinary command, short enough to stay one line.
pub const REFUSAL_DETAIL_LIMIT: usize = 96;

/// claude-events.ts brieflyPut: a refused command's first line, cut on a space near the end where there is one, so a
/// refusal is a sentence a person can act on and never a whole program. The command itself stays on its row.
pub fn briefly_put(detail: &str) -> String {
    let first = detail.split('\n').next().unwrap_or("").trim_end_matches('\r').trim();
    let said = if first.is_empty() { detail.trim() } else { first };
    if said.chars().count() <= REFUSAL_DETAIL_LIMIT {
        return said.to_owned();
    }
    let cut: String = said.chars().take(REFUSAL_DETAIL_LIMIT).collect();
    let kept = match cut.rfind(' ') {
        Some(space) if cut[..space].chars().count() > REFUSAL_DETAIL_LIMIT - 24 => &cut[..space],
        _ => cut.as_str(),
    };
    format!("{}...", kept.trim_end())
}

/// claude-events.ts namedTool: a connector's tool as the activity rows name it, `get_accounts on Robinhood`.
pub fn named_tool(name: &str) -> String {
    let Some(m) = crate::invariants::regex(r"^mcp__([A-Za-z0-9_]+?)__(.+)$").captures(name) else {
        return name.to_owned();
    };
    let server = m[1].strip_prefix("claude_ai_").unwrap_or(&m[1]).replace('_', " ");
    format!("{} on {server}", &m[2])
}

/// claude-events.ts whyRefused: why a printed run was refused, which is not one reason -- a connector's (with what the
/// person can do), a read reaching outside the folder (0.443), or a command's.
pub fn why_refused(tools: &[&str]) -> &'static str {
    if tools.iter().all(|t| t.starts_with("mcp__")) {
        return "Claude Code asks before using a connector, and this one was not allowed: either you said no when it asked, or it is not one of this teammate's connectors. Give this teammate the connector in its card, or run it in Auto.";
    }
    if tools.iter().all(|t| matches!(*t, "Read" | "Glob" | "Grep")) {
        return "Claude Code asks before reading outside this folder, and a printed run has no way to answer. Auto lets it read anywhere.";
    }
    "Claude Code asks for approval before running commands in this mode, and a printed run has no way to give it."
}

/// claude-events.ts guardedSentence (0.717, 0.718): what Locust's command guard stopped, said to the person as theirs --
/// what it would have ended, or whose the process it would have ended is -- never as the mode's.
pub(crate) fn guarded_sentence(stopped: &[(String, Option<String>)]) -> String {
    let still = "A teammate may end only what it started itself.";
    if let [(said, reason)] = stopped {
        let reason = reason.as_deref().unwrap_or("");
        let by_id = crate::invariants::regex(r"process (\d+) is (.+?), which (no teammate started|this run did not start), so it is (.+?)\.");
        if let Some(m) = by_id.captures(reason) {
            let whose = match &m[4] {
                "the person's own" => "yours",
                "the person's or another teammate's" => "yours or another teammate's",
                "another teammate's or the person's" => "another teammate's or yours",
                other => other,
            };
            let started = if &m[3] == "no teammate started" { "which no teammate started" } else { "which this teammate did not start" };
            return format!("Locust stopped {said} before it ran: process {} is {}, {started}, so it is {whose}. {still}", &m[1], &m[2]);
        }
        if let Some(m) = crate::invariants::regex(r"process (\d+) is (the agent this run is|Locust itself)").captures(reason) {
            let what = if &m[2] == "Locust itself" { "Locust itself" } else { "the agent this teammate runs on" };
            return format!("Locust stopped {said} before it ran: process {} is {what}. {still}", &m[1]);
        }
        let ended = match crate::invariants::regex(r"which ends every (.+?) on this computer, (.+?) too\.").captures(reason) {
            Some(m) => {
                let rest = m[2].strip_prefix("the person's own").map(|r| format!("your own{r}")).unwrap_or_else(|| m[2].to_owned());
                format!("every {} on this computer, {rest} too", &m[1])
            }
            None => "a program you, or another teammate, also run".to_owned(),
        };
        return format!("Locust stopped {said} before it ran: it would have ended {ended}. {still}");
    }
    let listed = stopped.iter().map(|(said, _)| said.as_str()).collect::<Vec<_>>().join("; ");
    format!(
        "Locust stopped {} commands before they ran: {listed}. Each would have ended a program that you, or another teammate, also run. {still}",
        stopped.len()
    )
}

fn regex_replace_ctrl(text_v: &str) -> String {
    let re = crate::invariants::regex(r"(?i)\s*·\s*ctrl\+o to see\s*$");
    re.replace(text_v, "").into_owned()
}

#[cfg(test)]
#[path = "tool_title_tests.rs"]
mod tool_title_tests;

#[cfg(test)]
#[path = "claude_own_tools_events_tests.rs"]
mod claude_own_tools_events_tests;

#[cfg(test)]
#[path = "proposed_plan_events_tests.rs"]
mod proposed_plan_events_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_is_allow_listed_and_starts_run() {
        let mut n = ClaudeNormalizer::default();
        let events = n.accept(&json!({
            "type":"system","subtype":"init","session_id":"sess-1",
            "tools":["Read"],"mcp_servers":[{"name":"Gmail"}],
            "model":"claude-opus-5","permissionMode":"default",
            "powershell_path":"C:/Windows/powershell.exe"
        }));
        assert_eq!(events[0].kind, "run.started");
        let raw = events[0].payload["evidence"]["raw"].to_string();
        assert!(!raw.contains("Gmail") && !raw.contains("powershell"));
        assert_eq!(n.thread.as_deref(), Some("sess-1"));
    }

    #[test]
    fn deltas_append_and_assistant_replaces() {
        let mut n = ClaudeNormalizer::default();
        n.accept(&json!({"type":"system","subtype":"init","session_id":"s"}));
        let d = n.accept(&json!({
            "type":"stream_event",
            "event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hi"}}
        }));
        assert_eq!(d[0].payload["operation"], "append");
        let r = n.accept(&json!({
            "type":"assistant",
            "message":{"content":[{"type":"text","text":"Hi"}]}
        }));
        assert_eq!(r[0].payload["operation"], "replace");
        assert_eq!(r[0].payload["final"], true);
    }

    #[test]
    fn thinking_is_a_step_that_keeps_its_shown_text_on_its_end() {
        let mut n = ClaudeNormalizer::default();
        n.accept(
            &json!({"type":"stream_event","event":{"type":"message_start","message":{"id":"m1"}}}),
        );
        let start = n.accept(&json!({
            "type":"stream_event",
            "event":{"type":"content_block_start","index":0,"content_block":{"type":"thinking"}}
        }));
        assert_eq!(start[0].kind, "step.started");
        assert_eq!(start[0].payload["stepKind"], "reasoning");
        let delta = n.accept(&json!({
            "type":"stream_event",
            "event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"SECRET_THOUGHT"}}
        }));
        assert!(delta.is_empty());
        let stop = n.accept(&json!({
            "type":"stream_event",
            "event":{"type":"content_block_stop","index":0}
        }));
        assert_eq!(stop[0].kind, "step.completed");
        // Shown thinking is kept on the closing step (1697b996), never on the opening one.
        assert!(!start[0].payload.to_string().contains("SECRET_THOUGHT"));
        assert_eq!(stop[0].payload["message"], "SECRET_THOUGHT");
    }

    #[test]
    fn tools_pair_and_limits_map() {
        let mut n = ClaudeNormalizer::default();
        n.accept(&json!({
            "type":"stream_event",
            "event":{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"toolu_1","name":"Read"}}
        }));
        n.accept(&json!({
            "type":"assistant",
            "message":{"content":[{"type":"tool_use","id":"toolu_1","name":"Read","input":{"file_path":"a.txt"}}]}
        }));
        let done = n.accept(&json!({
            "type":"user",
            "message":{"content":[{"type":"tool_result","tool_use_id":"toolu_1","is_error":false}]}
        }));
        assert_eq!(done[0].kind, "tool.completed");
        assert_eq!(done[0].payload["command"], "a.txt");
        assert_eq!(
            limit_kind_for("allowed_warning"),
            Some("temporary-rate-limit")
        );
        assert_eq!(limit_kind_for("allowed"), None);
        assert_eq!(limit_kind_for("rejected"), Some("quota-exhausted"));
    }

    #[test]
    fn result_and_cancel_finish() {
        let mut n = ClaudeNormalizer::default();
        n.accept(&json!({"type":"result","subtype":"success","is_error":false}));
        assert_eq!(n.finish(false, "").kind, "run.completed");
        let mut n = ClaudeNormalizer::default();
        assert_eq!(n.finish(true, "").kind, "run.cancelled");
        let mut n = ClaudeNormalizer::default();
        n.accept(&json!({"type":"result","subtype":"error_max_turns","is_error":true,"result":"too many"}));
        let failed = n.finish(false, "");
        assert_eq!(failed.kind, "run.failed");
        assert!(
            failed.payload["message"]
                .as_str()
                .unwrap()
                .contains("too many")
        );
    }
}

#[cfg(test)]
#[path = "a_long_command_tests.rs"]
mod a_long_command_tests;
#[cfg(test)]
#[path = "claude_events_case_tests.rs"]
mod claude_events_case_tests;
#[cfg(test)]
#[path = "claude_turn_model_tests.rs"]
mod claude_turn_model_tests;

#[cfg(test)]
#[path = "the_steps_show_tests.rs"]
mod the_steps_show_tests;
#[cfg(test)]
#[path = "refusal_is_readable_tests.rs"]
mod refusal_is_readable_tests;
#[cfg(test)]
#[path = "claude_edit_patch_tests.rs"]
mod claude_edit_patch_tests;
#[cfg(test)]
#[path = "claude_linger_tests.rs"]
mod claude_linger_tests;
