//! Whitelist normalization, ported from app-server-events.ts. Raw params never enter evidence.
use super::Event;
use crate::ledger_write::now;
use crate::secrets;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
/// codex-events.ts:redactSecrets via shared `secrets` module.
pub fn redact_secrets(value: &str) -> String {
    secrets::redact_secrets(value)
}

/// codex-events.ts limits on what evidence keeps.
const MAX_EVIDENCE_STRING_LENGTH: usize = 8_192;
const MAX_EVIDENCE_ARRAY_LENGTH: usize = 100;
const MAX_EVIDENCE_OBJECT_KEYS: usize = 100;
const MAX_EVIDENCE_DEPTH: usize = 8;
const MAX_EVIDENCE_KEY_LENGTH: usize = 512;

/// codex-events.ts redactText: evidence text without NUL, bounded to 8,192 UTF-16 units, secrets scrubbed.
pub fn redact_text(value: &str) -> String {
    let clean: String = value.chars().filter(|c| *c != '\0').collect();
    let bounded = if clean.encode_utf16().count() > MAX_EVIDENCE_STRING_LENGTH {
        let mut used = 0;
        let head: String = clean
            .chars()
            .take_while(|c| {
                used += c.len_utf16();
                used <= MAX_EVIDENCE_STRING_LENGTH
            })
            .collect();
        format!("{head}\u{2026}[truncated]")
    } else {
        clean
    };
    secrets::redact_secrets(&bounded)
}

fn sensitive_key(key: &str) -> bool {
    crate::invariants::regex(
        r"(?i)^(?:api[_-]?key|access[_-]?token|refresh[_-]?token|auth(?:orization)?|password|passwd|secret|cookie|set-cookie|credential|session[_-]?token)$",
    )
    .is_match(key)
}

/// codex-events.ts sanitizeJson: a record as evidence may keep it, secret keys and secrets in text redacted, deep or
/// wide parts cut, and `redacted` set when anything was.
fn sanitize_json(value: &Value, redacted: &mut bool, depth: usize, key: Option<&str>) -> Value {
    if key.is_some_and(sensitive_key) {
        *redacted = true;
        return json!("[redacted]");
    }
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) => value.clone(),
        Value::String(text) => {
            let clean = redact_text(text);
            if &clean != text {
                *redacted = true;
            }
            Value::String(clean)
        }
        _ if depth >= MAX_EVIDENCE_DEPTH => {
            *redacted = true;
            json!("[depth limit]")
        }
        Value::Array(items) => {
            if items.len() > MAX_EVIDENCE_ARRAY_LENGTH {
                *redacted = true;
            }
            Value::Array(items.iter().take(MAX_EVIDENCE_ARRAY_LENGTH).map(|v| sanitize_json(v, redacted, depth + 1, None)).collect())
        }
        Value::Object(map) => {
            if map.len() > MAX_EVIDENCE_OBJECT_KEYS {
                *redacted = true;
            }
            let mut out = serde_json::Map::new();
            for (k, v) in map.iter().take(MAX_EVIDENCE_OBJECT_KEYS) {
                let safe = if k.contains('\0') || k.encode_utf16().count() > MAX_EVIDENCE_KEY_LENGTH {
                    let plain: String = k.chars().filter(|c| *c != '\0').collect();
                    let mut used = 0;
                    let head: String = plain
                        .chars()
                        .take_while(|c| {
                            used += c.len_utf16();
                            used <= MAX_EVIDENCE_KEY_LENGTH - 12
                        })
                        .collect();
                    format!("{head}[truncated]")
                } else {
                    k.clone()
                };
                if &safe != k {
                    *redacted = true;
                }
                out.insert(safe, sanitize_json(v, redacted, depth + 1, Some(k)));
            }
            Value::Object(out)
        }
    }
}

/// codex-events.ts evidenceFor's `raw` and `redacted`: a reasoning item keeps only its id and status, then the record is
/// sanitized as above. Every reader that keeps a line's record as evidence uses this.
pub fn evidence_raw(parsed: &Value) -> (Value, bool) {
    let reasoning = parsed["item"].is_object() && parsed["item"]["type"] == "reasoning";
    let source = if reasoning {
        let mut item = serde_json::Map::new();
        item.insert("type".into(), json!("reasoning"));
        for key in ["id", "status"] {
            if let Some(v) = parsed["item"][key].as_str() {
                item.insert(key.into(), json!(v));
            }
        }
        json!({"type": parsed["type"], "item": item, "reasoning_content": "[redacted]"})
    } else {
        parsed.clone()
    };
    let mut redacted = false;
    let raw = sanitize_json(&source, &mut redacted, 0, None);
    (raw, redacted || reasoning)
}

/// codex-events.ts malformedEvidence: a line that did not parse, kept as scrubbed text.
pub fn malformed_raw(line: &str) -> (Value, bool) {
    let clean = redact_text(line);
    let changed = clean != line;
    (Value::String(clean), changed)
}

/// The evidence of a diagnostic: made while reading a record, it carries that record and its type, as Electron's
/// readers pass the record's own evidence; made from a line that did not parse, the line's text and no type; made
/// with nothing being read, the agent's name.
pub fn diagnostic_evidence(kind: Option<&str>, raw: Option<&(Value, bool)>, agent: &str) -> Value {
    match (raw, kind) {
        (Some((record, redacted)), Some(kind)) => json!({"runtimeEventType": kind, "raw": record, "redacted": redacted}),
        (Some((record, redacted)), None) => json!({"raw": record, "redacted": redacted}),
        (None, _) => json!({"runtimeEventType": agent, "redacted": true}),
    }
}

/// A count or a time as JavaScript writes it: a whole value as an integer (47, not 47.0), anything else as it is.
pub fn num(n: f64) -> Value {
    if n.is_finite() && n.fract() == 0.0 && n.abs() < 9_007_199_254_740_992.0 { json!(n as i64) } else { json!(n) }
}

/// The evidence a reader attaches to an event made from the line it is reading: the line's kind and, when it has one,
/// the record (`evidence_raw`).
pub fn evidence_of(runtime_event_type: &str, raw: Option<&(Value, bool)>) -> Value {
    match raw {
        Some((record, redacted)) => json!({"runtimeEventType": runtime_event_type, "raw": record, "redacted": redacted}),
        None => json!({"runtimeEventType": runtime_event_type, "redacted": true}),
    }
}

pub fn text(value: &str, limit: usize) -> String {
    let clean = secrets::redact_secrets(value);
    let chars: Vec<char> = clean.chars().collect();
    if clean.encode_utf16().count() <= limit {
        clean
    } else {
        let take = |input: Vec<char>, max: usize| {
            let mut used = 0;
            input
                .into_iter()
                .take_while(|c| {
                    used += c.len_utf16();
                    used <= max
                })
                .collect::<Vec<_>>()
        };
        // A bound too small to keep both ends keeps the start alone (it once subtracted past zero and panicked).
        if limit <= 4111 {
            return take(chars, limit).into_iter().collect();
        }
        let head = take(chars.clone(), limit - 4111)
            .into_iter()
            .collect::<String>();
        let tail = take(chars.into_iter().rev().collect(), 4096)
            .into_iter()
            .rev()
            .collect::<String>();
        format!("{head}\n…[truncated]…\n{tail}")
    }
}
fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}
fn identity(v: &Value, key: &str) -> String {
    s(v, key).replace('\0', "").chars().take(512).collect()
}
pub fn thread_id(p: &Value) -> Option<String> {
    p["threadId"]
        .as_str()
        .or(p["thread"]["id"].as_str())
        .or(p["turn"]["threadId"].as_str())
        .map(str::to_owned)
}
#[derive(Default)]
pub struct Normalizer {
    pub thread: Option<String>,
    pub turn: Option<String>,
    pub ended: bool,
    count: usize,
    limits: HashSet<String>,
    usage: HashMap<String, (Value, Value)>,
    own_started: bool,
    // The current call's context, never the session's cumulative token total.
    context: Option<(u64, u64)>,
    pub(super) reported_auto_compact: Option<u64>,
    window: Option<String>,
    compaction_items: usize,
    compaction_notices: usize,
    compactions: usize,
    /// Whether this turn carried a message of the person's (0.428): a compaction in a turn without one was asked for.
    asked: bool,
    /// The standing goal the server last said this thread holds (`thread/goal/updated`), none once it cleared it.
    pub goal: Option<super::goal::ThreadGoal>,
    /// A fresh thread holds none. A reopened thread learns from Get or the opening notice.
    goal_known: bool,
    /// The first thread-scoped goal notice on a resume or fork is a snapshot, not a mutation.
    goal_snapshot_pending: bool,
    /// This turn's plan item came whole (a Plan turn in Codex's own plan collaboration mode): the thread going idle
    /// after it ends the turn, since Codex 0.174.0 sends no `turn/completed` then (round 34 piece 0).
    planned: bool,
}

/// app-server-events.ts APP_SERVER_COMPACTED: the conversation outgrew the context inside a turn.
pub const APP_SERVER_COMPACTED: &str =
    "The conversation outgrew the model's context, so Codex summarized it and carried on from the summary.";
/// app-server-events.ts APP_SERVER_COMPACTED_ON_REQUEST: the turn was the compaction alone, /compact (0.428).
pub const APP_SERVER_COMPACTED_ON_REQUEST: &str =
    "Codex summarized the conversation so far, as asked, and carries on from the summary.";
/// app-server-events.ts CODEX_THREAD_IN_USE_SENTENCE (0.835): Codex lets one process write a thread at a time.
pub const CODEX_THREAD_IN_USE_SENTENCE: &str = "Codex has this conversation open somewhere else right now, most likely in the Codex app or a Codex in a terminal, and lets only one place write to it at a time. Close it there, then run it again.";
/// app-server-events.ts finish: what a run that ended without the server saying why reads.
pub const APP_SERVER_ENDED_EARLY: &str = "The runtime connection ended before the turn completed.";

/// app-server-events.ts codexSaid: what Codex said, or the sentence for a conversation it has open elsewhere.
pub fn codex_said(message: &str) -> String {
    if crate::invariants::regex(r"(?i)already has an active writer|thread-store conflict").is_match(message) {
        CODEX_THREAD_IN_USE_SENTENCE.into()
    } else {
        message.into()
    }
}
/// A goal as the ledger keeps it: the protocol's fields, its thread an identity, `tokenBudget` only when it has one.
fn goal_json(goal: &super::goal::ThreadGoal) -> Value {
    let mut out = json!({"threadId": identity(&json!({"id": goal.thread_id}), "id"), "objective": goal.objective,
        "status": goal.status.as_str(), "tokensUsed": goal.tokens_used, "timeUsedSeconds": goal.time_used_seconds,
        "createdAt": goal.created_at, "updatedAt": goal.updated_at});
    if let Some(budget) = goal.token_budget {
        out["tokenBudget"] = json!(budget);
    }
    out
}
impl Normalizer {
    fn event(&mut self, kind: &str, payload: Value) -> Event {
        self.count += 1;
        Event {
            kind: kind.into(),
            payload,
            thread: self.thread.clone(),
        }
    }
    fn process(&self, success: bool, cancelled: bool) -> Value {
        json!({"exitCode":if success {json!(0)} else {Value::Null},"signal":null,"stderr":"","stderrTruncated":false,
            "recordCount":self.count,"inputDeliveryFailed":false,"outputLimitExceeded":false,"oversizedRecordsDropped":0,
            "forcedTerminationAttempted":cancelled,"terminationUnconfirmed":!success && !cancelled,"startedAt":now(),"finishedAt":now()})
    }
    pub fn finish(&mut self, cancelled: bool, message: &str) -> Event {
        self.ended = true;
        // app-server-events.ts finish (L1): what the run knew about why it ended, classified; a default sentence when
        // it knew nothing. What was said stays in the process's stderr for whoever reads the evidence.
        let said = message.trim();
        let mut process = self.process(false, cancelled);
        process["stderr"] = json!(redact_text(said));
        let mut p = json!({"process":process});
        if let Some(t) = &self.thread {
            p["runtimeThreadId"] = json!(t);
        }
        if !cancelled {
            let kind = match crate::codex_failure::failure_kind(Some(said)) {
                _ if said.is_empty() => "process-failed",
                "unknown" => "process-failed",
                kind => kind,
            };
            p["kind"] = json!(kind);
            p["message"] = json!(text(&if said.is_empty() { APP_SERVER_ENDED_EARLY.into() } else { codex_said(said) }, 16384));
            p["runtimeTerminal"] = json!("missing");
        }
        self.event(
            if cancelled {
                "run.cancelled"
            } else {
                "run.failed"
            },
            p,
        )
    }
    /// app-server.ts `unparsable-line`: a line that is not JSON is said, scrubbed, and the run goes on
    /// (codex-events.ts `codex.malformed_json`, in its words).
    pub fn malformed(&mut self, line: &str) -> Event {
        let (raw, redacted) = malformed_raw(line);
        self.event("adapter.diagnostic", json!({"level":"warning","code":"codex.malformed_json","message":"Codex emitted a malformed JSONL record","terminal":false,"evidence":{"raw":raw,"redacted":redacted}}))
    }
    pub(super) fn begin_goal_tracking(&mut self, reopening: bool) {
        self.goal_known = !reopening;
        self.goal_snapshot_pending = reopening;
    }

    /// What the server said of this thread's standing goal. Reads and opening snapshots are
    /// learned without writing. Subsequent changes write once; usage ticks write nothing.
    pub fn goal_said(&mut self, said: super::goal::GoalEvent, method: &str, learning: bool) -> Option<Event> {
        use super::goal::GoalEvent;
        if self.thread.as_deref().is_some_and(|own| own != said.thread_id()) {
            return None;
        }
        let known = std::mem::replace(&mut self.goal_known, true);
        if learning {
            self.goal = match said {
                GoalEvent::Updated(goal) => Some(goal),
                GoalEvent::Cleared { .. } => None,
            };
            return None;
        }
        let before = self.goal.take();
        let evidence = json!({"runtimeEventType": method, "redacted": true});
        match said {
            GoalEvent::Updated(goal) => {
                let code = match &before {
                    Some(held) if held.objective == goal.objective && held.status == goal.status => None,
                    Some(held) if held.objective == goal.objective => Some("codex.goal_status"),
                    _ => Some("codex.goal_set"),
                };
                let objective = text(&goal.objective, 4096);
                let message = match code {
                    Some("codex.goal_set") => format!("Codex holds a standing goal: {objective}"),
                    _ => format!("Codex's standing goal {}: {objective}", super::goal::status_words(goal.status)),
                };
                let mut payload = goal_json(&goal);
                payload["objective"] = json!(objective);
                self.goal = Some(goal);
                let code = code?;
                Some(self.event("adapter.diagnostic", json!({"level":"info","code":code,"terminal":false,"message":message,"goal":payload,"evidence":evidence})))
            }
            GoalEvent::Cleared { .. } => {
                // A successful clear reply confirms an actual deletion, even
                // if our cache was empty. A following notice is still a duplicate.
                if known && before.is_none() && method != "thread/goal/clear" {
                    return None;
                }
                Some(self.event("adapter.diagnostic", json!({"level":"info","code":"codex.goal_cleared","terminal":false,"message":"Codex's standing goal was cleared.","evidence":evidence})))
            }
        }
    }
    pub fn diagnostic(&mut self, method: &str, message: &str) -> Event {
        self.event("adapter.diagnostic", json!({"level":"warning","code":"app.warning","message":text(message,16384),"terminal":false,"evidence":{"runtimeEventType":method,"redacted":true}}))
    }
    pub fn accept(&mut self, method: &str, p: &Value) -> Vec<Event> {
        if self.ended {
            return vec![];
        }
        let from = thread_id(p);
        if method == "thread/tokenUsage/updated" {
            if self.own_started && self.thread.is_some() && from == self.thread
                && self.turn.is_some() && p["turnId"].as_str() == self.turn.as_deref()
            {
                let usage = &p["tokenUsage"];
                self.context = usage["last"]["totalTokens"].as_u64()
                    .zip(usage["modelContextWindow"].as_u64().filter(|&n| n > 0));
            }
            let key = from.unwrap_or_default();
            let total = p["tokenUsage"]["total"].clone();
            let row = self.usage.entry(key).or_insert((Value::Null, Value::Null));
            if !self.own_started {
                row.0 = total;
            } else {
                if row.0.is_null() {
                    let mut before = json!({});
                    for field in [
                        "inputTokens",
                        "outputTokens",
                        "cachedInputTokens",
                        "cacheWriteInputTokens",
                    ] {
                        if let Some(n) = total[field].as_u64() {
                            before[field] = json!(n.saturating_sub(
                                p["tokenUsage"]["last"][field].as_u64().unwrap_or(0)
                            ));
                        }
                    }
                    row.0 = before;
                }
                row.1 = total;
            }
            return vec![];
        }
        if from.is_some() && self.thread.is_some() && from != self.thread {
            return vec![];
        }
        let evidence = json!({"runtimeEventType":method,"redacted":true});
        let event = match method {
            "thread/started" => {
                if self.thread.is_none() {
                    self.thread = from;
                }
                return vec![];
            }
            "turn/started" => {
                self.thread = self.thread.clone().or(from);
                self.turn = p["turn"]["id"].as_str().map(str::to_owned);
                self.own_started = true;
                self.planned = false;
                self.event("run.started",json!({"runtimeThreadId":self.thread.clone().unwrap_or_default(),"evidence":evidence}))
            }
            // A plan item's text streams as the reply does: in Codex's plan collaboration mode the plan is the answer, as
            // Electron's Plan turn answers with its plan as the agent message (codex-mission.ts:2991, PLAN FIRST).
            "item/agentMessage/delta" | "item/plan/delta" => {
                if p["delta"].as_str().is_none() || s(p, "itemId").is_empty() {
                    return vec![];
                }
                self.event("message.delta",json!({"itemId":identity(p,"itemId"),"operation":"append","text":text(s(p,"delta"),131072),"final":false,"evidence":evidence}))
            }
            "item/started" | "item/completed" => {
                let i = &p["item"];
                if !i.is_object() {
                    return vec![];
                }
                let kind = s(i, "type");
                let done = method == "item/completed";
                let id = if s(i, "id").is_empty() {
                    format!("item_{}", self.count + 1)
                } else {
                    identity(i, "id")
                };
                if kind == "userMessage" {
                    self.asked = true;
                }
                if kind == "plan" {
                    if !done {
                        return vec![];
                    }
                    self.planned = true;
                    return vec![self.event("message.delta",json!({"itemId":id,"operation":"replace","text":text(s(i,"text"),131072),"final":true,"evidence":evidence}))];
                }
                if [
                    "userMessage",
                    "enteredReviewMode",
                    "exitedReviewMode",
                ]
                .contains(&kind)
                {
                    return vec![];
                }
                if kind == "contextCompaction" {
                    if !done {
                        return vec![];
                    }
                    self.compaction_items += 1;
                    if self.compaction_items <= self.compactions {
                        return vec![];
                    }
                    self.compactions = self.compaction_items;
                    self.context = None;
                    let said = if self.asked { APP_SERVER_COMPACTED } else { APP_SERVER_COMPACTED_ON_REQUEST };
                    return vec![self.event("adapter.diagnostic",json!({"level":"info","code":"codex.context_compacted","terminal":false,"message":said,"evidence":evidence}))];
                }
                if kind == "agentMessage" {
                    if !done {
                        return vec![];
                    }
                    self.event("message.delta",json!({"itemId":id,"operation":"replace","text":text(s(i,"text"),131072),"final":true,"evidence":evidence}))
                } else if [
                    "commandExecution",
                    "fileChange",
                    "mcpToolCall",
                    "dynamicToolCall",
                    "webSearch",
                    "imageGeneration",
                    "collabAgentToolCall",
                ]
                .contains(&kind)
                {
                    let name = match kind {
                        "commandExecution" => "shell".into(),
                        "fileChange" => "apply_patch".into(),
                        "webSearch" => "web_search".into(),
                        "collabAgentToolCall" => identity(&json!({"name": format!("subagent:{}", s(i, "tool"))}), "name"),
                        _ => {
                            // A name is an identity the ledger caps at 512 (app-server-events.ts `identityValue`).
                            if !s(i, "server").is_empty() && !s(i, "tool").is_empty() {
                                identity(&json!({"name": format!("{}.{}", s(i, "server"), s(i, "tool"))}), "name")
                            } else if !s(i, "tool").is_empty() {
                                identity(i, "tool")
                            } else {
                                kind.into()
                            }
                        }
                    };
                    let mut payload = json!({"itemId":id,"toolKind":kind,"name":name,"phase":if done {"completed"} else {"started"},"evidence":evidence});
                    if let Some(command) = i["command"].as_str().or(i["query"].as_str()) {
                        payload["command"] = json!(text(command, 16384));
                    }
                    if payload.get("command").is_none()
                        && let Some(changes) = i["changes"].as_array()
                    {
                        let paths: Vec<_> = changes
                            .iter()
                            .filter_map(|v| v["path"].as_str())
                            .filter(|s| !s.is_empty())
                            .collect();
                        let command = if !paths.is_empty() && paths.len() == changes.len() {
                            paths.join("\n")
                        } else if changes.len() == 1 {
                            "1 file".into()
                        } else {
                            format!("{} files", changes.len())
                        };
                        payload["command"] = json!(text(&command, 16384));
                    }
                    if done {
                        if i["status"].is_string() {
                            payload["status"] = json!(identity(i, "status"));
                        } else if !i["status"].is_null() {
                            payload["status"] = i["status"].clone();
                        }
                        if !i["exitCode"].is_null() {
                            payload["exitCode"] = i["exitCode"].clone();
                        }
                        if let Some(output) = i["aggregatedOutput"].as_str() {
                            payload["output"] = json!(text(output, 16384));
                        }
                    }
                    let failed = done
                        && (i["status"].as_str().is_some_and(|v| v != "completed")
                            || i["exitCode"].as_i64().is_some_and(|v| v != 0));
                    self.event(
                        if !done {
                            "tool.started"
                        } else if failed {
                            "tool.failed"
                        } else {
                            "tool.completed"
                        },
                        payload,
                    )
                } else {
                    let mut payload =
                        json!({"stepKind":"item","itemId":id,"itemType":kind,"evidence":evidence});
                    if done
                        && kind == "reasoning"
                    {
                        // AGENTS.md: thinking an agent gives us goes in the thinking row and stays. Codex gives a summary,
                        // the thinking itself (`content`: models that show it), or both.
                        let thought = ["summary", "content"]
                            .iter()
                            .flat_map(|part| i[*part].as_array().into_iter().flatten())
                            .filter_map(Value::as_str)
                            .filter(|s| !s.trim().is_empty())
                            .collect::<Vec<_>>()
                            .join("\n\n");
                        if !thought.is_empty() {
                            payload["message"] = json!(text(&thought, 16384));
                        }
                    }
                    self.event(
                        if done {
                            "step.completed"
                        } else {
                            "step.started"
                        },
                        payload,
                    )
                }
            }
            // Codex 0.174.0, after a plan item: tokenUsage, rateLimits, then `thread/status/changed` idle and no
            // `turn/completed` (the Locust chat's recording, 7 Dec). The idle thread ends the turn as its completion would.
            "thread/status/changed" if self.planned && self.own_started && p["status"]["type"] == "idle" => {
                let turn = json!({"id": self.turn.clone().unwrap_or_default(), "status": "completed"});
                return self.accept("turn/completed", &json!({"threadId": self.thread, "turn": turn}));
            }
            "turn/plan/updated" => {
                // Whitelist plan entries; do not persist arbitrary nested provider data.
                let plan: Vec<Value> = p["plan"].as_array().into_iter().flatten().take(100).map(|v|json!({"step":text(s(v,"step"),16384),"status":text(s(v,"status"),16384)})).collect();
                self.event("plan.updated",json!({"itemId":if s(p,"turnId").is_empty(){"plan".into()}else{identity(p,"turnId")},"plan":plan,"final":false,"evidence":evidence}))
            }
            "turn/completed" => {
                let status = s(&p["turn"], "status");
                if status == "interrupted" {
                    return vec![self.finish(true, "")];
                }
                if status == "failed" {
                    return self.accept("error", &json!({"error":p["turn"]["error"]}));
                }
                self.ended = true;
                let mut payload =
                    json!({"runtimeThreadId":self.thread,"process":self.process(true,false)});
                let mut usage = json!({});
                for (field, to) in [
                    ("inputTokens", "inputTokens"),
                    ("outputTokens", "outputTokens"),
                    ("cachedInputTokens", "cacheReadTokens"),
                    ("cacheWriteInputTokens", "cacheWriteTokens"),
                ] {
                    let mut n = 0;
                    let mut seen = false;
                    for (before, total) in self.usage.values() {
                        if let Some(t) = total[field].as_u64() {
                            n += t.saturating_sub(before[field].as_u64().unwrap_or(0));
                            seen = true;
                        }
                    }
                    if seen {
                        usage[to] = json!(n);
                    }
                }
                if let Some((used, window)) = self.context {
                    usage["contextTokens"] = json!(used);
                    usage["contextWindow"] = json!(window);
                }
                if let Some(limit) = self.reported_auto_compact {
                    usage["autoCompactThreshold"] = json!(limit);
                }
                if usage.as_object().is_some_and(|v| !v.is_empty()) {
                    payload["usage"] = usage;
                }
                self.event("run.completed", payload)
            }
            "error" | "turn/failed" => {
                // codexSaid: a conversation Codex has open elsewhere is said in one sentence (0.835).
                // A provider's JSON is said as a sentence first (app-server-events.ts); the notification stays the evidence.
                let raw_message = p["error"]["message"].as_str().unwrap_or("The runtime reported an error.");
                let message = &codex_said(&crate::provider_error::provider_error_sentence(raw_message, Some("codex")));
                if p["willRetry"] == true {
                    // Said as one being retried, not a plain warning (app-server-events.ts:654-661).
                    let mut retrying = self.diagnostic(method, message);
                    retrying.payload["code"] = json!("app.retrying");
                    return vec![retrying];
                }
                let info = p["error"]["codexErrorInfo"]
                    .as_str()
                    .or_else(|| {
                        p["error"]["codexErrorInfo"]
                            .as_object()
                            .and_then(|v| v.keys().next().map(String::as_str))
                    })
                    .unwrap_or("");
                // codexErrorInfo by its v2 names, else the message's own words (app-server-events.ts, failureKind).
                let kind = crate::codex_failure::app_server_failure_kind(info, message);
                let mut out = vec![];
                if ["quota-exhausted", "temporary-rate-limit"].contains(&kind)
                    && self.limits.insert(kind.into())
                {
                    out.push(self.event(
                        "route.limit_detected",
                        json!({"kind":kind,"message":text(message,16384),"evidence":evidence}),
                    ));
                }
                self.ended = true;
                let mut failed_evidence = evidence.clone();
                failed_evidence["raw"] = evidence_raw(&p["error"]).0;
                out.push(self.event("run.failed",json!({"kind":kind,"message":text(message,16384),"evidence":failed_evidence,"runtimeThreadId":self.thread,"runtimeTerminal":"failed","process":self.process(false,false)})));
                return out;
            }
            "account/rateLimits/updated" => {
                let mut windows = vec![];
                if let Some(snapshot) = p["rateLimits"].as_object() {
                    for (label, v) in snapshot {
                        let used = v["usedPercent"]
                            .as_f64()
                            .or(v["used_percent"].as_f64())
                            .or(v["utilization"].as_f64().map(|n| n * 100.));
                        let Some(used) = used else { continue };
                        let minutes = v["windowDurationMins"]
                            .as_f64()
                            .or(v["windowMinutes"].as_f64())
                            .or(v["window_minutes"].as_f64());
                        let name = match minutes {
                            Some(n) if n == 10080. => "weekly".into(),
                            Some(n) if n >= 1440. => format!("{}-day", (n / 1440.).round()),
                            Some(n) if n >= 60. && n % 60. == 0. => format!("{}-hour", n / 60.),
                            Some(n) => format!("{n}-minute"),
                            None => label.clone(),
                        };
                        let reset = v["resetsAt"]
                            .as_i64()
                            .or(v["resets_at"].as_i64())
                            .filter(|n| *n >= 1_000_000_000)
                            .and_then(|n| chrono::DateTime::from_timestamp(n, 0));
                        windows.push((name, used, reset));
                    }
                }
                windows.sort_by(|a, b| b.1.total_cmp(&a.1));
                let mut out = vec![];
                if !windows.is_empty() {
                    let reading = windows
                        .iter()
                        .map(|(name, used, reset)| {
                            format!(
                                "{name} window {}% used{}",
                                used.round().clamp(0., 100.),
                                reset
                                    .map(|r| format!(
                                        " · resets {}",
                                        r.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
                                    ))
                                    .unwrap_or_default()
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(" · ");
                    if self.window.as_ref() != Some(&reading) {
                        self.window = Some(reading.clone());
                        out.push(self.event("adapter.diagnostic",json!({"level":"info","code":"codex.usage_window","terminal":false,"message":reading,"evidence":evidence})));
                    }
                    let (name, used, reset) = &windows[0];
                    if *used >= 90. {
                        let kind = if *used >= 100. {
                            "quota-exhausted"
                        } else {
                            "temporary-rate-limit"
                        };
                        if self.limits.insert(kind.into()) {
                            let until = reset
                                .map(|r| {
                                    format!(
                                        ", resets {}",
                                        crate::time_marker::clock(&r.with_timezone(&chrono::Local), false)
                                    )
                                })
                                .unwrap_or_default();
                            let message = if *used >= 100. {
                                format!("{name} limit reached{until}")
                            } else {
                                format!("{name} limit {}% used{until}", used.round())
                            };
                            let mut said = json!({"kind":kind,"message":message,"evidence":evidence});
                            // The message gives a clock time for a person; what lifts the limit needs the moment itself.
                            if let Some(at) = reset {
                                said["resetsAt"] = json!(at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
                            }
                            out.push(self.event("route.limit_detected", said));
                        }
                    }
                }
                return out;
            }
            "thread/goal/updated" | "thread/goal/cleared" => {
                let Some(said) = super::goal::from_notification(method, p) else {
                    return vec![];
                };
                if self.thread.as_deref() != Some(said.thread_id()) {
                    return vec![];
                }
                // Codex 0.172 sends a thread-scoped snapshot after resume or fork.
                // A turn-scoped update is a real change even if no snapshot came.
                let pending = std::mem::take(&mut self.goal_snapshot_pending);
                let learning = pending && p["turnId"].is_null();
                // An explicit Get has already read the baseline. A delayed
                // snapshot must not write a change or replace that result.
                if learning && self.goal_known {
                    return vec![];
                }
                return self.goal_said(said, method, learning).into_iter().collect();
            }
            "thread/compacted" => {
                self.compaction_notices += 1;
                if self.compaction_notices <= self.compactions {
                    return vec![];
                }
                self.compactions = self.compaction_notices;
                self.context = None;
                let said = if self.asked { APP_SERVER_COMPACTED } else { APP_SERVER_COMPACTED_ON_REQUEST };
                self.event("adapter.diagnostic",json!({"level":"info","code":"codex.context_compacted","terminal":false,"message":said,"evidence":evidence}))
            }
            "warning" | "guardianWarning" | "configWarning" => {
                // app-server-events.ts: a configWarning says its `summary` (or a legacy `message`) and then its
                // `details` on the next line; a warning or a guardianWarning says its `message`.
                let said = |key: &str| p[key].as_str().filter(|v| !v.is_empty());
                let config = method == "configWarning";
                let Some(raw) = (if config { said("summary").or(said("message")) } else { said("message") }) else {
                    return vec![];
                };
                if raw.starts_with("`--dangerously-bypass-hook-trust` is enabled.") {
                    return vec![];
                }
                let message = match said("details").filter(|_| config) {
                    Some(details) => format!("{raw}\n{details}"),
                    None => raw.to_owned(),
                };
                self.diagnostic(method, &message)
            }
            _ => return vec![],
        };
        vec![event]
    }
}

#[cfg(test)]
#[path = "a_long_json_key_tests.rs"]
mod a_long_json_key_tests;
#[cfg(test)]
#[path = "app_server_events_tests.rs"]
mod app_server_events_tests;
#[cfg(test)]
#[path = "codex_schema_fields_tests.rs"]
mod codex_schema_fields_tests;

#[cfg(test)]
#[path = "more_secrets_case_tests.rs"]
mod more_secrets_case_tests;

#[cfg(test)]
#[path = "codex_long_answer_tests.rs"]
mod codex_long_answer_tests;
