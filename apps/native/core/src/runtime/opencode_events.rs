//! OpenCode 1 run records; shared error facts and sentences from opencode-error.ts.
use super::{Event, acp_events::AcpNormalizer, events::text};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
#[derive(Clone, Debug, Default)]
pub struct ErrorFacts {
    pub message: Option<String>,
    pub status: Option<i64>,
    pub kind: Option<String>,
    pub name: Option<String>,
    /// Whether OpenCode said trying again could work (`data.isRetryable`, opencode-error.ts `retryable`).
    pub retryable: Option<bool>,
}
impl ErrorFacts {
    pub fn of(v: &Value) -> Option<Self> {
        let e = v.get("error")?.as_object()?;
        let d = e.get("data").unwrap_or(&Value::Null);
        let name = e.get("name").and_then(Value::as_str).map(str::to_owned);
        let mut kind = d["type"].as_str().map(str::to_owned).or(name.clone());
        if let Some(body) = d["responseBody"].as_str()
            && let Ok(inner) = serde_json::from_str::<Value>(body)
            && let Some(k) = inner["error"]["type"].as_str()
        {
            kind = Some(k.into());
        }
        Some(Self {
            message: d["message"]
                .as_str()
                .or_else(|| e.get("message").and_then(Value::as_str))
                .map(str::to_owned),
            status: d["statusCode"].as_i64(),
            kind,
            name,
            retryable: d["isRetryable"].as_bool(),
        })
    }
    pub fn session_ended(&self) -> bool {
        self.message
            .as_ref()
            .is_some_and(|s| s.to_lowercase().contains("encrypted_content"))
    }
    pub fn limit(&self) -> Option<&'static str> {
        if self.kind.as_deref() == Some("FreeUsageLimitError") {
            Some("quota-exhausted")
        } else if self.status == Some(429) {
            Some("temporary-rate-limit")
        } else {
            None
        }
    }
    pub fn sentence(&self, free: bool) -> String {
        let quoted = self.message.as_deref().map(str::trim);
        let suffix = quoted.map(|s| format!(": {s}")).unwrap_or_default();
        if self.kind.as_deref() == Some("FreeUsageLimitError") {
            return "The free model has no usage left right now, so OpenCode stopped. Pick another model, or try the free one again later.".into();
        }
        if self.session_ended() {
            return "OpenCode could not continue this session, so the run stopped. Nothing was lost from the conversation; the next message starts a fresh session.".into();
        }
        if self.status == Some(429) {
            return format!("OpenCode was rate limited by the provider and stopped{suffix}");
        }
        if matches!(self.status, Some(401 | 403)) {
            if free {
                return format!(
                    "OpenCode's service refused the free model, so OpenCode stopped{}. Free models need no sign-in, so this is on OpenCode's side: pick another model, or try this one again later.",
                    quoted
                        .map(|s| format!(": {}", s.trim_end_matches('.')))
                        .unwrap_or_default()
                );
            }
            return format!(
                "OpenCode was refused by the provider and stopped{suffix}. Its sign-in may have expired — `opencode auth login` in a terminal."
            );
        }
        if let Some(s) = quoted.filter(|s| !s.is_empty()) {
            return format!("OpenCode stopped: {s}");
        }
        "OpenCode reported an error and stopped, without saying what it was.".into()
    }
}
/// The line the thread draws for a compaction (OPENCODE_COMPACTED): never the summary or the note to the model.
/// Said when the host stopped a run whose output outran it (opencode-events.ts, opencode-serve-run.ts `lose`).
pub const OUTPUT_LIMIT_MESSAGE: &str = "OpenCode sent output faster than Locust could record it, so the run was stopped rather than leave a gap in its record. Sending it again usually works.";
pub const COMPACTED: &str = "The conversation outgrew the model's context, so OpenCode summarized it and carried on from the summary.";
/// One step's counts, as `step_finish` reports them.
#[derive(Debug, Clone, Copy, Default)]
pub struct StepTokens {
    pub input: f64,
    pub output: f64,
    pub reasoning: f64,
    pub cache_read: f64,
    pub cache_write: f64,
}

/// opencode-events.ts listedStepCost (0.810): one step at its listed price, by OpenCode's own sum for its models --
/// input, output and reasoning at the input and output prices, each cache at its own, at the dearest tier whose size
/// the step's context (its input with both caches) passed, else the older over-200k price where a list gives that.
/// Locust adds it up because OpenCode, told a price in a provider's config, keeps the base and drops the tiers.
pub fn listed_step_cost(price: &Value, tokens: StepTokens) -> f64 {
    let context = tokens.input + tokens.cache_read + tokens.cache_write;
    let tier = price["tiers"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|one| one["tier"]["type"] == "context" && one["tier"]["size"].as_f64().is_some_and(|size| context > size))
        .max_by(|a, b| a["tier"]["size"].as_f64().unwrap_or(0.0).total_cmp(&b["tier"]["size"].as_f64().unwrap_or(0.0)));
    let rate = tier.unwrap_or(if price["context_over_200k"].is_object() && context > 200_000.0 {
        &price["context_over_200k"]
    } else {
        price
    });
    let at = |key: &str| rate[key].as_f64().unwrap_or(0.0);
    (tokens.input * at("input")
        + tokens.output * at("output")
        + tokens.reasoning * at("output")
        + tokens.cache_read * at("cache_read")
        + tokens.cache_write * at("cache_write"))
        / 1_000_000.0
}

/// The listed price a run's OpenCode config gives `model` (`provider/model`): what Your own models declared for it
/// (own_models::with_opencode_providers). None for any model it does not price.
pub fn listed_price(config: &Value, model: &str) -> Option<Value> {
    let (provider, id) = model.split_once('/')?;
    let cost = &config["provider"][provider]["models"][id]["cost"];
    (cost["input"].is_number() && cost["output"].is_number()).then(|| cost.clone())
}

pub struct Normalizer {
    pub base: AcpNormalizer,
    /// The model's listed price, for a model of the person's own that its provider lists: each step is priced from it.
    /// None: OpenCode's own figure.
    price: Option<Value>,
    /// The record being read: its type and its sanitized copy, for each event's evidence (opencode-events.ts passes
    /// `evidenceFor(record, parsed, type)`); cleared at finish.
    current: Option<(String, (Value, bool))>,
    free: bool,
    step: bool,
    saw_stop: bool,
    /// The last step ended because the model reached the most it may write.
    hit_length: bool,
    index: usize,
    usage: [f64; 6],
    saw_tokens: bool,
    error: Option<ErrorFacts>,
    overflow: u8,
    parts: HashMap<String, (String, String, bool)>,
    step_messages: Vec<String>,
    step_tools: bool,
    /// The thinking part being written, as its row's id.
    thinking: Option<String>,
    finished: Option<(Vec<String>, bool)>,
    changed: bool,
    retries: HashMap<String, usize>,
    unknown: HashSet<String>,
}
impl Normalizer {
    pub fn with_price(mut self, price: Option<Value>) -> Self {
        self.price = price;
        self
    }
    pub fn new(model: Option<&str>) -> Self {
        Self {
            base: AcpNormalizer::default(),
            price: None,
            current: None,
            free: model.is_some_and(|s| {
                s.to_lowercase().ends_with("-free") || s.to_lowercase().ends_with("/free")
            }),
            step: false,
            saw_stop: false,
            hit_length: false,
            index: 0,
            usage: [0.; 6],
            saw_tokens: false,
            error: None,
            overflow: 0,
            parts: HashMap::new(),
            step_messages: vec![],
            step_tools: false,
            thinking: None,
            finished: None,
            changed: false,
            retries: HashMap::new(),
            unknown: HashSet::new(),
        }
    }
    fn emit(&self, k: &str, mut p: Value) -> Event {
        if p.get("evidence").is_none() && !matches!(k, "run.completed" | "run.failed" | "run.cancelled")
            && let Some((kind, raw)) = &self.current
        {
            p["evidence"] = super::events::evidence_of(kind, Some(raw));
        }
        self.base.event(k, p)
    }
    fn diagnostic(&self, level: &str, code: &str, message: &str) -> Event {
        self.emit(
            "adapter.diagnostic",
            json!({"level":level,"code":code,"message":text(message,16384),"terminal":false}),
        )
    }
    fn close_partials(&mut self) -> Vec<Event> {
        let mut items = vec![];
        for (id, said, closed) in self.parts.values_mut() {
            if !*closed && !said.is_empty() {
                *closed = true;
                items.push((id.clone(), said.clone()));
            }
        }
        items.into_iter().map(|(id,said)|self.emit("message.delta",json!({"itemId":id,"operation":"replace","text":text(&said,131072),"final":true}))).collect()
    }
    pub fn accept(&mut self, v: &Value) -> Vec<Event> {
        if self.base.ended {
            return vec![];
        }
        self.base.records += 1;
        self.current = Some((v["type"].as_str().unwrap_or("").to_owned(), super::events::evidence_raw(v)));
        if self.base.thread.is_none() {
            self.base.thread = v["sessionID"].as_str().map(|s| text(s, 2048));
        }
        let kind = v["type"].as_str().unwrap_or("");
        let p = &v["part"];
        let mut out = if matches!(kind, "tool_use" | "step_finish") {
            self.close_partials()
        } else {
            vec![]
        };
        match kind {
            "step_start" => {
                self.step_messages.clear();
                self.step_tools = false;
                self.finished = None;
                if !self.step {
                    self.step = true;
                    out.push(self.emit("step.started", json!({"stepKind":"turn"})));
                }
            }
            "step_finish" => {
                let t = &p["tokens"];
                let values = [
                    t["input"].as_f64(),
                    t["output"].as_f64(),
                    t["reasoning"].as_f64(),
                    t["cache"]["read"].as_f64(),
                    t["cache"]["write"].as_f64(),
                    p["cost"].as_f64(),
                ];
                let mut values = values;
                if let Some(price) = &self.price {
                    let counted = |n: Option<f64>| n.filter(|n| n.is_finite() && *n >= 0.).unwrap_or(0.);
                    values[5] = Some(listed_step_cost(
                        price,
                        StepTokens {
                            input: counted(values[0]),
                            output: counted(values[1]),
                            reasoning: counted(values[2]),
                            cache_read: counted(values[3]),
                            cache_write: counted(values[4]),
                        },
                    ));
                }
                for (i, n) in values.iter().enumerate() {
                    if let Some(n) = n.filter(|n| n.is_finite() && *n >= 0.) {
                        self.usage[i] += n;
                        if i < 2 {
                            self.saw_tokens = true;
                        }
                    }
                }
                self.hit_length = p["reason"] == "length";
                if p["reason"] == "stop" {
                    self.saw_stop = true;
                    if self.overflow == 2 {
                        self.overflow = 3;
                    }
                }
                self.finished = Some((std::mem::take(&mut self.step_messages), self.step_tools));
                self.step_tools = false;
                if self.step {
                    self.step = false;
                    out.push(self.emit("step.completed", json!({"stepKind":"turn"})));
                }
            }
            // AGENTS.md: thinking an agent gives us goes in the thinking row and stays in the conversation.
            "reasoning_start" | "reasoning" => {
                let item = format!("reasoning_{}", p["id"].as_str().unwrap_or("part"));
                // The words are the row's own; its evidence names the record without a second copy of them.
                let evidence = super::events::evidence_of("reasoning", None);
                if self.thinking.as_deref() != Some(item.as_str()) {
                    self.thinking = Some(item.clone());
                    out.push(self.emit("step.started", json!({"stepKind":"reasoning","itemId":item,"evidence":evidence})));
                }
                if kind == "reasoning" {
                    self.thinking = None;
                    let mut done = json!({"stepKind":"reasoning","itemId":item,"evidence":evidence});
                    if let Some(said) = p["text"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                        done["message"] = json!(text(said, 16384));
                    }
                    if let (Some(from), Some(to)) = (p["time"]["start"].as_f64(), p["time"]["end"].as_f64()) && to >= from {
                        done["durationMs"] = json!((to - from).round() as i64);
                    }
                    out.push(self.emit("step.completed", done));
                }
            }
            "text_partial" | "text" => {
                if p["synthetic"] == true {
                    if kind == "text" && p["metadata"]["compaction_continue"] == true {
                        if let Some((messages, false)) = self.finished.take() {
                            for id in messages {
                                out.push(self.emit("message.delta",json!({"itemId":id,"operation":"replace","text":"","final":true})));
                            }
                        }
                        self.saw_stop = false;
                        if self.overflow == 1 {
                            self.overflow = 2;
                        }
                        out.push(self.diagnostic("info","opencode.context_compacted",COMPACTED));
                    }
                    return out;
                }
                let Some(said) = p["text"].as_str().filter(|s| !s.is_empty()) else {
                    return out;
                };
                let part_id = p["id"].as_str();
                if kind == "text_partial" {
                    let Some(pid) = part_id else {
                        return out;
                    };
                    if !self.parts.contains_key(pid) {
                        let id = format!("msg_{}", self.index);
                        self.index += 1;
                        self.step_messages.push(id.clone());
                        self.parts.insert(pid.into(), (id, String::new(), false));
                    }
                    let held = self
                        .parts
                        .get_mut(pid)
                        // Invariant: part inserted immediately above when absent.
                        .expect("part inserted immediately above when absent");
                    if held.2 {
                        return out;
                    }
                    let grew = said.starts_with(&held.1);
                    let delta = if grew { &said[held.1.len()..] } else { said };
                    let id = held.0.clone();
                    held.1 = said.into();
                    if !delta.is_empty() {
                        out.push(self.emit("message.delta",json!({"itemId":id,"operation":if grew{"append"}else{"replace"},"text":text(delta,131072),"final":false})));
                    }
                } else {
                    let held = part_id.and_then(|id| self.parts.remove(id));
                    let id = held.map(|p| p.0).unwrap_or_else(|| {
                        let id = format!("msg_{}", self.index);
                        self.index += 1;
                        self.step_messages.push(id.clone());
                        id
                    });
                    out.push(self.emit("message.delta",json!({"itemId":id,"operation":"replace","text":text(said,131072),"final":true})));
                }
            }
            "tool_use" => {
                self.step_tools = true;
                let state = &p["state"];
                let input = &state["input"];
                let meta = &state["metadata"];
                let tool = p["tool"].as_str().unwrap_or("tool");
                let id = p["callID"]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("tool_{}", self.base.records));
                if matches!(tool.to_lowercase().as_str(), "todowrite" | "todo_write")
                    && input["todos"].as_array().is_some_and(|a| !a.is_empty())
                {
                    // Invariant: branch requires todos.is_array().
                    let plan:Vec<_>=input["todos"].as_array().expect("branch requires todos.is_array()").iter().take(100).map(|t|json!({"content":text(t["content"].as_str().unwrap_or(""),16384),"status":text(t["status"].as_str().unwrap_or(""),512),"priority":text(t["priority"].as_str().unwrap_or(""),512)})).collect();
                    out.push(self.emit(
                        "plan.updated",
                        json!({"itemId":id,"plan":plan,"final":false}),
                    ));
                    return out;
                }
                let target = [
                    &input["filePath"],
                    &input["command"],
                    &input["pattern"],
                    &input["description"],
                    &input["prompt"],
                    &meta["filepath"],
                ]
                .into_iter()
                .find_map(Value::as_str);
                let mut common = json!({"itemId":id,"toolKind":tool,"name":tool});
                if let Some(t) = target.filter(|t| !t.is_empty()) {
                    common["command"] = json!(text(t, 16384));
                } else if let Some(hint) = crate::tool_fold::short_tool_argument(tool, input) {
                    common["displayTarget"] = json!(hint);
                }
                if let Some(title) = opencode_tool_title(&tool, input) {
                    common["title"] = json!(text(&title, 16384));
                }
                let mut start = common.clone();
                start["phase"] = json!("started");
                out.push(self.emit("tool.started", start));
                let status = state["status"].as_str().unwrap_or("unknown");
                let failed = status != "completed";
                if failed {
                    let error = state["error"].as_str().unwrap_or("");
                    common["status"] = json!(if status == "error"
                        && error.to_lowercase().contains("rejected permission")
                    {
                        if error.contains("declined this in Locust")
                            || error.contains("The person declined this, and said:")
                        {
                            "declined"
                        } else {
                            "refused"
                        }
                    } else {
                        status
                    });
                }
                if !failed
                    && matches!(
                        tool.to_lowercase().as_str(),
                        "bash" | "edit" | "write" | "patch" | "multiedit"
                    )
                {
                    self.changed = true;
                }
                if let Some(diff) = meta["diff"].as_str() {
                    common["patch"] = patch(diff);
                } else if tool == "write"
                    && meta["exists"] == false
                    && let (Some(path), Some(content)) = (
                        input["filePath"].as_str().or(meta["filepath"].as_str()),
                        input["content"].as_str(),
                    )
                {
                    // opencode-events.ts newFilePatch: always `b/` before the path, one `+` line per line of content.
                    let mut lines: Vec<&str> = content.split('\n').collect();
                    if lines.len() > 1 && lines.last() == Some(&"") {
                        lines.pop();
                    }
                    let body = lines.iter().map(|l| format!("+{l}")).collect::<Vec<_>>().join("\n");
                    common["patch"] = patch(&format!("--- /dev/null\n+++ b/{path}\n@@ -0,0 +1,{} @@\n{body}\n", lines.len()));
                }
                if let (Some(start), Some(end)) = (
                    state["time"]["start"].as_f64(),
                    state["time"]["end"].as_f64(),
                ) && end >= start
                {
                    common["durationMs"] = super::events::num(end - start);
                }
                common["phase"] = json!("completed");
                out.push(self.emit(
                    if failed {
                        "tool.failed"
                    } else {
                        "tool.completed"
                    },
                    common,
                ));
            }
            "locust.retry" => {
                let said = v["message"].as_str().unwrap_or("");
                if self.retries.insert(format!("served:{said}"), 1).is_none() {
                    out.push(self.diagnostic("warning","opencode.provider_busy.runtime_error",&format!("The model's provider answered \"{said}\", and OpenCode is trying again on its own. To go on now, press Stop and pick another model.")));
                }
            }
            "error" => {
                if let Some(f) = ErrorFacts::of(v) {
                    if f.name.as_deref() == Some("ContextOverflowError") {
                        self.overflow = 1;
                        out.push(self.diagnostic("info","opencode.context_overflow","The request was longer than the model accepts, so OpenCode is summarizing the conversation to try again."));
                    } else {
                        self.overflow = 0;
                        out.push(self.diagnostic(
                            "error",
                            "opencode.provider_error",
                            &f.sentence(self.free),
                        ));
                    }
                    self.error = Some(f);
                }
            }
            "locust.stderr" => {}
            _ => {
                if self.unknown.insert(kind.into()) && !kind.is_empty() {
                    out.push(self.diagnostic(
                        "info",
                        "opencode.unknown_event",
                        &format!("Unhandled OpenCode record: {kind}"),
                    ));
                }
            }
        }
        out
    }
    pub fn finish(
        &mut self,
        cancelled: bool,
        code: Option<i32>,
        stderr: &str,
        output_limit: bool,
    ) -> Vec<Event> {
        self.current = None;
        if self.base.ended {
            return vec![];
        }
        self.base.ended = true;
        let mut p = json!({"process":{"exitCode":code,"signal":null,"stderr":text(stderr,16384),"stderrTruncated":false,"recordCount":self.base.records,"inputDeliveryFailed":false,"outputLimitExceeded":output_limit,"oversizedRecordsDropped":0,"forcedTerminationAttempted":cancelled,"terminationUnconfirmed":false,"startedAt":self.base.started_at,"finishedAt":crate::ledger_write::now()}});
        if let Some(id) = &self.base.thread {
            p["runtimeThreadId"] = json!(id);
        }
        if cancelled {
            return vec![self.emit("run.cancelled", p)];
        }
        let refused = crate::invariants::regex(
            r"(?i)permission requested:\s*external_directory\s*\(([^)]*)\)",
        )
        .captures(stderr)
        .and_then(|m| m.get(1))
        .map(|m| {
            m.as_str()
                .trim()
                .trim_end_matches(['*', '/', '\\'])
                .to_owned()
        });
        let blocked =
            crate::invariants::regex(r"(?i)permission requested:\s*(bash|edit|write|patch)\b")
                .captures(stderr)
                .and_then(|m| m.get(1))
                .map(|m| m.as_str().to_lowercase());
        let recovered = self.overflow == 3
            && code == Some(1)
            && refused.is_none()
            && blocked.is_none()
            && !output_limit;
        if !self.saw_stop || (code != Some(0) && !recovered) {
            let message = if let Some(path) = refused {
                format!(
                    "OpenCode asked for {path}, which is outside the folder this run may use, and stopped."
                )
            } else if let Some(tool) = blocked {
                format!(
                    "The mode this run is in does not allow {tool}, so OpenCode stopped when it tried to use it.{}",
                    if self.changed {
                        " What it did before that still stands: look at the folder."
                    } else {
                        " Nothing was changed."
                    }
                )
            } else if output_limit {
                OUTPUT_LIMIT_MESSAGE.into()
            } else if let Some(f) = &self.error {
                f.sentence(self.free)
            } else if self.saw_stop {
                format!(
                    "OpenCode exited with code {}.",
                    code.map(|c| c.to_string()).unwrap_or("null".into())
                )
            } else if self.hit_length {
                "The model reached its length limit, so the answer above may be cut short.".into()
            } else {
                "OpenCode ended without a step that reported it had stopped.".into()
            };
            p["kind"] = json!("process-failed");
            p["message"] = json!(text(&message, 16384));
            p["runtimeTerminal"] = json!(if self.saw_stop {
                "completed"
            } else {
                "missing"
            });
            if self.error.as_ref().is_some_and(ErrorFacts::session_ended) {
                p["sessionEnded"] = json!(true);
            }
            // Only the failure, as opencode-events.ts `finish`: a free model running out is not the account's limit.
            return vec![self.emit("run.failed", p)];
        }
        if self.saw_tokens {
            let mut u =
                json!({"inputTokens":super::events::num(self.usage[0]),"outputTokens":super::events::num(self.usage[1]+self.usage[2])});
            for (k, i) in [("cacheReadTokens", 3), ("cacheWriteTokens", 4), ("usd", 5)] {
                if self.usage[i] > 0. {
                    u[k] = super::events::num(self.usage[i]);
                }
            }
            p["usage"] = u;
        }
        vec![self.emit("run.completed", p)]
    }
}
pub fn patch(diff: &str) -> Value {
    let (mut added, mut removed) = (0, 0);
    let (mut old, mut new) = (0usize, 0usize);
    let hunk = crate::invariants::regex(r"^@@ -\d+(?:,(\d+))? \+\d+(?:,(\d+))? @@");
    for line in diff.lines() {
        if let Some(m) = hunk.captures(line) {
            old = m
                .get(1)
                .map(|m| m.as_str().parse().unwrap_or(1))
                .unwrap_or(1);
            new = m
                .get(2)
                .map(|m| m.as_str().parse().unwrap_or(1))
                .unwrap_or(1);
            continue;
        }
        if line.starts_with('+') && new > 0 {
            added += 1;
            new -= 1;
        } else if line.starts_with('-') && old > 0 {
            removed += 1;
            old -= 1;
        } else if line.starts_with(' ') && old > 0 && new > 0 {
            old -= 1;
            new -= 1;
        }
    }
    json!({"text":text(diff,65536),"added":added,"removed":removed,"truncated":diff.encode_utf16().count()>65536})
}

/// opencode-events.ts openCodeToolTitle: a command's own description, for bash or shell alone; a file tool's row is
/// already its path and `task` has used the description as its text since before this.
pub fn opencode_tool_title(tool: &str, input: &Value) -> Option<String> {
    if !matches!(tool.to_lowercase().as_str(), "bash" | "shell") {
        return None;
    }
    super::claude_events::said(&input["description"])
}

#[cfg(test)]
#[path = "a_refusal_is_not_a_crash_tests.rs"]
mod a_refusal_is_not_a_crash_tests;
#[cfg(test)]
#[path = "a_free_model_refused_tests.rs"]
mod a_free_model_refused_tests;

#[cfg(test)]
#[path = "opencode_not_rerun_tests.rs"]
mod opencode_not_rerun_tests;

#[cfg(test)]
#[path = "a_model_of_your_own_is_priced_step_by_step_tests.rs"]
mod a_model_of_your_own_is_priced_step_by_step_tests;

#[cfg(test)]
#[path = "qa_0365_opencode_worktree_tests.rs"]
mod qa_0365_opencode_worktree_tests;

#[cfg(test)]
#[path = "opencode_reply_streams_tests.rs"]
mod opencode_reply_streams_tests;

#[cfg(test)]
#[path = "opencode_session_ended_tests.rs"]
mod opencode_session_ended_tests;
#[cfg(test)]
#[path = "opencode_error_tests.rs"]
mod opencode_error_tests;
#[cfg(test)]
#[path = "opencode_events_case_tests.rs"]
mod opencode_events_case_tests;
#[cfg(test)]
#[path = "opencode_free_limit_tests.rs"]
mod opencode_free_limit_tests;
