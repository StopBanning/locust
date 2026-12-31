//! Read-only readers for Locust's append-only mission ledgers.
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

pub const MAX_LINE: usize = 1024 * 1024;
pub const MAX_ASSISTANT: usize = 131_072;
pub const MAX_EVENTS: usize = 2000;
/// shared/event-window.ts: how many of a turn's events are drawn, live and read back alike (the record keeps them all).
/// A streamed reply is folded into ONE event as it arrives (messageFragments.ts), so the window counts things that
/// happened, not the pieces a reply came in.
pub const EVENT_WINDOW: usize = 3_000;
/// openingEventCount: a quarter is kept for the turn's opening plan and prose, the rest for its newest work.
pub const OPENING_EVENTS: usize = EVENT_WINDOW / 4;
/// The line at the top of a turn whose middle fell out of the window (shared/event-window.ts's TRIMMED_TURN_LINE).
pub const TRIMMED_TURN_LINE: &str = "This turn is long: some work between its opening and recent updates is kept in its record, not shown here.";
const MAX_JSON_DEPTH: usize = 6;
const MAX_JSON_ARRAY: usize = 32;
const MAX_JSON_KEYS: usize = 48;
// Fix 4: keep running conversations active until silent for 15 minutes instead of 120 seconds.
pub const ACTIVE_WINDOW: Duration = Duration::from_secs(15 * 60);
/// How often a Session re-lists the folder (for follow-up files) unless told otherwise.
pub const RESCAN: Duration = Duration::from_secs(2);
const HEAD: u64 = MAX_LINE as u64 + 1;
const TAIL: u64 = 2 * MAX_LINE as u64;
pub type Record = Value;

#[path = "ledger_search.rs"]
mod search;
pub use search::{SearchHit, search_file};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PeerLink {
    pub direction: String,
    pub message_id: String,
    pub peer_teammate_id: String,
    pub occurred_at: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Metadata {
    pub mission_id: String,
    pub run_id: Option<String>,
    pub prompt: String,
    pub runtime: String,
    pub model: String,
    /// Effort stamped by a native run; absent in older Electron headers.
    pub effort: Option<String>,
    pub created_at: String,
    pub parent: Option<String>,
    /// Display-only projection of checkpoint receipts, populated while folding the ledger.
    pub checkpoint_epoch: Option<u64>,
    pub checkpoint_unsettled: BTreeMap<u64, usize>,
    pub check_fix: Option<crate::edit_check::CheckFixStarter>,
    pub side: bool,
    pub cli_version: Option<String>,
    /// The folder the turn ran in, as mission.created's `workspaceId` (a folders.json id; "native" names none).
    pub workspace_id: Option<String>,
    pub resolved_route_id: String,
    pub sandbox: String,
    pub mode: Option<String>,
    pub continues_reason: Option<String>,
    /// An edit of an earlier message: an earlier version followed the same turn (`continuesFrom.edited`).
    pub edited: bool,
    /// The voice path within an MCP origin, used on the conversation's first turn.
    pub started_by_voice: bool,
    pub started_by_kind: Option<String>,
    pub started_by_hop: Option<usize>,
    /// The routine whose replay started it and which step (`startedBy.routineId`, `startedBy.step`).
    pub started_by_routine: Option<String>,
    pub started_by_step: Option<usize>,
    pub relay: Option<crate::relay::RelayOrigin>,
    pub omitted_briefing: Vec<String>,
    pub left_out_by_you: Vec<String>,
    pub carried_on_for: Option<String>,
    pub cwd: Option<String>,
    /// A cloud admission records its source workspace in command.cwd.
    /// That path is not authority for the copy's files without a carried receipt.
    pub cloud_computer: bool,
    /// It works in Codex Cloud, whether or not Locust is open.
    pub codex_cloud: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RunEnd {
    Completed,
    Failed { message: String, at_limit: bool },
    Cancelled,
}

impl RunEnd {
    pub(crate) fn with_host_failure(end: Option<Self>, message: Option<&str>) -> Option<Self> {
        match (end, message) {
            (None, Some(message)) => Some(Self::Failed { message: scrub(message), at_limit: false }),
            (Some(Self::Failed { at_limit, .. }), Some(message)) => {
                Some(Self::Failed { message: scrub(message), at_limit })
            }
            (end, _) => end,
        }
    }

    pub(crate) fn latest<'a>(events: impl DoubleEndedIterator<Item = &'a Value>) -> Option<Self> {
        for event in events.rev() {
            match event["type"].as_str() {
                Some("run.started") => return None,
                Some("run.completed") => return Some(Self::Completed),
                Some("run.cancelled") => return Some(Self::Cancelled),
                Some("run.failed") => {
                    let payload = &event["payload"];
                    return Some(Self::Failed {
                        message: string(payload, "message"),
                        at_limit: crate::connectors_off::failed_on_its_limit(payload),
                    });
                }
                _ => {}
            }
        }
        None
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    pub reported_model: Option<String>,
    pub parent: Option<String>,
    pub words: String,
    pub mission_id: String,
    pub window_send_id: Option<String>,
    pub title: String,
    pub runtime: String,
    pub model: String,
    /// Recorded workspace and mode, available before the full transcript is read.
    pub workspace_id: Option<String>,
    pub mode: Option<String>,
    /// Recorded effort available before a conversation's full transcript is read.
    pub effort: Option<String>,
    pub created_at: String,
    pub running: bool,
    pub failed: bool,
    pub run_end: Option<RunEnd>,
    /// An unanswered decision in this turn’s final reply, kept in light history.
    pub waiting_question: Option<String>,
    /// How many checkpoints its record holds (`checkpoints_in`).
    pub checkpoints: usize,
    /// The strict history reader recovered the turn with an integrity issue.
    pub integrity_issues: bool,
    /// Its last end was a stop (`run.cancelled`): not failed, and not a run that finished either.
    pub cancelled: bool,
    pub updated: String,
    pub started_by_kind: Option<String>,
    pub started_by_hop: Option<usize>,
    /// The routine whose replay started it and which step (`startedBy.routineId`, `startedBy.step`).
    pub started_by_routine: Option<String>,
    pub started_by_step: Option<usize>,
    pub relay: Option<crate::relay::RelayOrigin>,
    pub cost: Option<crate::benchmark::RunCost>,
    pub peer_links: Vec<PeerLink>,
    /// How it continues its parent (`follow-up` or `route-switch`), and whether that is an edit of an earlier message.
    pub continues_reason: Option<String>,
    pub edited: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Status {
    Running,
    Done,
    Failed,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Trace(crate::activity_trace::Trace),
    Handoff { from: Box<Metadata>, to: Box<Metadata> },
    User(String),
    /// Words given to the running turn without stopping it (missionView.ts@3dd0bca:1161 'said-mid-turn', from
    /// `host.steered`): the person's or an app's, drawn as their own bubble where they were given, not as a notice.
    SaidMidTurn {
        text: String,
        /// "person" or "app" (missionView.ts@3dd0bca:3848).
        from: String,
        app: Option<String>,
    },
    CarryOn {
        conversation_id: String,
        /// The agent that stopped, and why in carry-on.ts's word (plan, provider or process), for the card's sentence.
        from: String,
        why: String,
    },
    Assistant {
        item_id: String,
        text: String,
        r#final: bool,
    },
    Tool {
        name: String,
        status: Status,
        summary: String,
        detail: Box<ToolDetail>,
    },
    Plan {
        id: String,
        steps: Vec<PlanStep>,
        finished: bool,
        /// Its run failed or was cancelled (missionView.ts `stopped`): the card's unticked count is amber.
        stopped: bool,
        /// Claude Code proposed it with ExitPlanMode (`"proposed": true` on its `plan.updated`): it is the turn's
        /// answer, drawn as the plain numbered list even when the turn read files (round 34, row 50).
        proposed: bool,
    },
    Thought {
        id: String,
        text: String,
        duration_ms: Option<u64>,
    },
    Limit { kind: String, text: String },
    Note {
        level: String,
        text: String,
    },
    CheckFix {
        command: String,
        fix: u32,
        of: u32,
        prompt: String,
    },
    EditCheck {
        mission_id: String,
        command: String,
        outcome: crate::edit_check::EditCheckOutcome,
        new_lines: Vec<String>,
        unchanged: bool,
        first: bool,
        fix: Option<u32>,
    },
}

#[derive(Clone, Default, PartialEq)]
pub struct ToolDetail {
    /// The host read the file after the run: this patch is its net change.
    pub observed_edit: bool,
    /// The step's own typed display evidence, from its start/completion.
    pub recorded_step:Option<crate::steps_line::RecordedTool>,
    pub patch: Option<crate::activity_entries::Patch>,
    pub reported_by: String,
    pub id: String,
    pub parent: String,
    pub arguments: String,
    pub display_target: String,
    pub output: String,
    pub output_reported: bool,
    pub runtime_status: String,
    pub duration_ms: Option<u64>,
    pub exit_code: Option<i64>,
    pub helper: bool,
    pub helper_type: String,
    pub background: bool,
    pub finished: bool,
    pub progress: String,
    pub background_ended: String,
    pub children: Vec<Item>,
    /// A row the host added after the run had ended (its look at the disk, missionView.ts `activityBorn >= endAt`):
    /// no step the runtime took, so it is in no steps line, only in the turn's files at its foot.
    pub after_end: bool,
}

// The hint affects only the words on screen; the recorded activity trace has
// the same diagnostic representation as before this presentation field.
impl std::fmt::Debug for ToolDetail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolDetail")
            .field("observed_edit", &self.observed_edit)
            .field("patch", &self.patch)
            .field("reported_by", &self.reported_by)
            .field("id", &self.id)
            .field("parent", &self.parent)
            .field("arguments", &self.arguments)
            .field("output", &self.output)
            .field("output_reported", &self.output_reported)
            .field("runtime_status", &self.runtime_status)
            .field("duration_ms", &self.duration_ms)
            .field("exit_code", &self.exit_code)
            .field("helper", &self.helper)
            .field("helper_type", &self.helper_type)
            .field("background", &self.background)
            .field("finished", &self.finished)
            .field("progress", &self.progress)
            .field("background_ended", &self.background_ended)
            .field("children", &self.children)
            .field("after_end", &self.after_end)
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlanStep {
    pub text: String,
    pub state: String,
}

fn sensitive_key(key: &str) -> bool {
    crate::secrets::sensitive_key(key)
}

pub(crate) fn scrub(text: &str) -> String {
    let safe = crate::secrets::redacted_text(text);
    let (bounded, _) = capped(&safe, MAX_ASSISTANT);
    if bounded.len() < safe.len() {
        format!("{bounded}… [truncated]")
    } else {
        safe.into_owned()
    }
}

/// Cap and redact JSON before pretty-printing (codex-events.ts:sanitizeJson + SENSITIVE_KEY).
fn scrub_json(value: &Value, depth: usize) -> Value {
    if depth >= MAX_JSON_DEPTH {
        return Value::String("[depth limit]".into());
    }
    match value {
        Value::Null | Value::Bool(_) => value.clone(),
        Value::Number(n) => {
            if n.as_f64().is_some_and(|f| f.is_finite()) {
                value.clone()
            } else {
                Value::String(n.to_string())
            }
        }
        Value::String(s) => Value::String(crate::secrets::redact_secrets(s)),
        Value::Array(rows) => Value::Array(
            rows.iter()
                .take(MAX_JSON_ARRAY)
                .map(|row| scrub_json(row, depth + 1))
                .collect(),
        ),
        Value::Object(map) => {
            let mut out = serde_json::Map::new();
            for (key, child) in map.iter().take(MAX_JSON_KEYS) {
                let safe_key = if key.contains('\0') || key.len() > 512 {
                    format!(
                        "{}[truncated]",
                        key.replace('\0', "").chars().take(500).collect::<String>()
                    )
                } else {
                    key.clone()
                };
                if sensitive_key(key) {
                    out.insert(safe_key, Value::String("[redacted]".into()));
                } else {
                    out.insert(safe_key, scrub_json(child, depth + 1));
                }
            }
            Value::Object(out)
        }
    }
}

fn display_value(value: &Value) -> String {
    match value {
        Value::String(s) => scrub(s),
        other => scrub(&serde_json::to_string_pretty(&scrub_json(other, 0)).unwrap_or_default()),
    }
}

/// planKey: a step's words, spaced and cased alike, so the same step said again is the same step.
fn plan_key(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// lastPlanOf: the plan a turn ended with, or none. What the next turn's card starts from.
pub fn last_plan_of<'a>(events: impl DoubleEndedIterator<Item = &'a Value>) -> Vec<PlanStep> {
    events.rev().find(|e| e["type"] == "plan.updated").map(|e| read_plan(&e["payload"]["plan"])).unwrap_or_default()
}

/// The steps a turn worked on: any it showed as not yet done.
fn worked_steps<'a>(events: impl Iterator<Item = &'a Value>) -> std::collections::HashSet<String> {
    events
        .filter(|e| e["type"] == "plan.updated")
        .flat_map(|e| read_plan(&e["payload"]["plan"]))
        .filter(|step| step.state != "done")
        .map(|step| plan_key(&step.text))
        .collect()
}

/// thisTurnsSteps: the steps that belong to this turn: all of them, less those the turn before had already finished
/// and this one did not touch again. OpenCode sends its whole session's to-do list on every turn.
pub fn this_turns_steps(plan: &[PlanStep], carried: &[PlanStep], worked: &std::collections::HashSet<String>) -> Vec<PlanStep> {
    let finished_before: std::collections::HashSet<String> = carried.iter().filter(|s| s.state == "done").map(|s| plan_key(&s.text)).collect();
    if finished_before.is_empty() {
        return plan.to_vec();
    }
    plan.iter().filter(|s| !finished_before.contains(&plan_key(&s.text)) || worked.contains(&plan_key(&s.text))).cloned().collect()
}

pub fn read_plan(value: &Value) -> Vec<PlanStep> {
    value
        .as_array()
        .or_else(|| value.get("plan").and_then(Value::as_array))
        .map(|rows| {
            rows.iter()
                .take(256)
                .filter_map(|row| {
                    let text = row.as_str().or_else(|| {
                        ["step", "text", "title", "name", "content"]
                            .iter()
                            .find_map(|k| row.get(k).and_then(Value::as_str))
                    })?;
                    if text.is_empty() {
                        return None;
                    }
                    let status = string(row, "status").to_lowercase();
                    let state = if status.contains("complete") || status == "done" {
                        "done"
                    } else if status.contains("progress")
                        || status == "running"
                        || status == "active"
                    {
                        "running"
                    } else {
                        "pending"
                    };
                    Some(PlanStep {
                        text: scrub(text),
                        state: state.into(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// When a conversation last did something (missionView's `lastActivityAt`), the list's sort key: its newest event's
/// time, or when it was made for a run that has said nothing. Never earlier than when it was made: a runtime clock
/// behind the host's would otherwise sort a live run below where it was a moment ago.
pub fn last_activity_at<'a>(created_at: &str, events: impl DoubleEndedIterator<Item = &'a Value>) -> String {
    latest_moment(created_at, events.rev().find_map(|e| e.get("occurredAt").and_then(Value::as_str)))
}

/// The later of two times, compared as instants and written one way, so a list sorted by the words is sorted by when it
/// happened (Electron's `Date.parse`), whatever offset or precision a record spelled its time with.
pub(crate) fn latest_moment(first: &str, second: Option<&str>) -> String {
    let instant = |at: &str| chrono::DateTime::parse_from_rfc3339(at).ok();
    match [instant(first), second.and_then(instant)].into_iter().flatten().max() {
        Some(at) => at.with_timezone(&chrono::Utc).to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        None => second.filter(|second| *second > first).unwrap_or(first).to_owned(),
    }
}

pub fn duration_text(ms: u64) -> String {
    let seconds = (ms + 500) / 1000;
    if seconds < 60 {
        format!("{seconds}s")
    } else if seconds < 3600 {
        format!("{}m {:02}s", seconds / 60, seconds % 60)
    } else {
        format!("{}h {:02}m", seconds / 3600, seconds / 60 % 60)
    }
}

pub fn bounded_output(output: &str, all: bool) -> String {
    let trimmed = output.trim_end();
    let lines: Vec<_> = trimmed.split('\n').collect();
    if all || lines.len() <= 16 {
        return trimmed.into();
    }
    format!(
        "{}\n… {} more lines …\n{}",
        lines[..8].join("\n"),
        lines.len() - 16,
        lines[lines.len() - 8..].join("\n")
    )
}

// Ledger timestamps are RFC3339. Parse offsets and fractions without a date dependency.
fn timestamp(value: &Value) -> Option<i64> {
    let t = value.get("occurredAt")?.as_str()?;
    let n = |a: usize, b: usize| t.get(a..b)?.parse::<i64>().ok();
    let (mut y, m, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    y -= i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yy = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let days = era * 146097 + yy * 365 + yy / 4 - yy / 100 + doy - 719468;
    let rest = t.get(19..)?;
    let offset_at = rest.find(['Z', '+', '-'])?;
    let fraction = &rest[..offset_at];
    let millis = if fraction.is_empty() {
        0
    } else {
        format!("{:<03}", fraction.strip_prefix('.')?)
            .replace(' ', "0")
            .get(..3)?
            .parse::<i64>()
            .ok()?
    };
    let zone = &rest[offset_at..];
    let offset = if zone == "Z" {
        0
    } else {
        let h = zone.get(1..3)?.parse::<i64>().ok()?;
        let m = zone.get(4..6)?.parse::<i64>().ok()?;
        (h * 60 + m) * 60 * if zone.starts_with('-') { -1 } else { 1 }
    };
    Some(((days * 24 + n(11, 13)?) * 3600 + n(14, 16)? * 60 + n(17, 19)? - offset) * 1000 + millis)
}
fn took(event: &Value, p: &Value, start: Option<&i64>) -> Option<u64> {
    p.get("durationMs")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v >= 0.0)
        .map(|v| v as u64)
        .or_else(|| Some((timestamp(event)? - *start?).max(0) as u64))
}

/// What the thread says for a provider's diagnostic: its JSON said as a sentence, with nothing secret in it.
fn note_words(event: &Value) -> String {
    let runtime = string(event, "sourceAdapter");
    scrub(&crate::provider_error::provider_error_sentence(
        &string(&event["payload"], "message"), Some(runtime.as_str()).filter(|r| !r.is_empty())))
}

fn model_selection_failure(meta: &Metadata, message: &str, stderr: Option<&str>) -> Option<String> {
    crate::model_lists::model_selection_failure(&meta.runtime, &meta.model, message)
        .or_else(|| stderr.and_then(|words| crate::model_lists::model_selection_failure(&meta.runtime, &meta.model, words)))
        .map(|words| scrub(&words))
}

fn string(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

pub fn safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Local first-send correlation belongs to the history row, not the shared turn metadata type.
pub(crate) fn window_send_id(record: &Record) -> Option<String> {
    record["metadata"]["windowSendId"].as_str().filter(|id| safe_id(id)).map(str::to_owned)
}

pub fn metadata(record: &Record) -> Option<Metadata> {
    if record.get("recordType")?.as_str()? != "mission.created" {
        return None;
    }
    let m = record.get("metadata")?;
    let id = string(m, "missionId");
    if !safe_id(&id) {
        return None;
    }
    Some(Metadata {
        mission_id: id,
        run_id: m["runId"].as_str().filter(|id| safe_id(id)).map(str::to_owned),
        prompt: string(m, "prompt"),
        runtime: string(m, "runtime"),
        model: string(m, "model"),
        effort: m["effort"].as_str().filter(|effort| !effort.is_empty()).map(str::to_owned),
        created_at: string(m, "createdAt"),
        parent: m
            .get("continuesFrom")
            .map(|v| string(v, "missionId"))
            .filter(|id| safe_id(id)),
        checkpoint_epoch: m["continuesFrom"]["checkpointEpoch"].as_u64(),
        checkpoint_unsettled: BTreeMap::new(),
        check_fix: m
            .get("startedBy")
            .and_then(crate::edit_check::CheckFixStarter::from_json),
        side: m
            .get("startedBy")
            .and_then(|v| v.get("kind"))
            .and_then(Value::as_str)
            == Some("side"),
        cli_version: m
            .get("cliVersion")
            .and_then(Value::as_str)
            .map(str::to_owned),
        workspace_id: m["workspaceId"].as_str().filter(|id| !id.is_empty() && *id != "native").map(str::to_owned),
        resolved_route_id: string(m, "resolvedRouteId"),
        sandbox: string(m, "sandbox"),
        mode: m.get("mode").and_then(Value::as_str).map(str::to_owned),
        continues_reason: m
            .get("continuesFrom")
            .and_then(|v| v.get("reason"))
            .and_then(Value::as_str)
            .map(str::to_owned),
        edited: m.get("continuesFrom").and_then(|v| v.get("edited")) == Some(&Value::Bool(true)),
        started_by_voice: m["startedBy"]["kind"] == "mcp" && m["startedBy"]["via"] == "voice",
        started_by_kind: m
            .get("startedBy")
            .and_then(|v| v.get("kind"))
            .and_then(Value::as_str)
            .map(str::to_owned),
        started_by_hop: m
            .get("startedBy")
            .and_then(|v| {
                (v.get("kind").and_then(Value::as_str) == Some("relay"))
                    .then(|| v.get("hop").and_then(Value::as_u64))
                    .flatten()
            })
            .map(|h| h as usize),
        started_by_routine: m
            .get("startedBy")
            .filter(|v| v.get("kind").and_then(Value::as_str) == Some("routine"))
            .and_then(|v| v.get("routineId"))
            .and_then(Value::as_str)
            .map(str::to_owned),
        started_by_step: m
            .get("startedBy")
            .filter(|v| v.get("kind").and_then(Value::as_str) == Some("routine"))
            .and_then(|v| v.get("step"))
            .and_then(Value::as_u64)
            .map(|n| n as usize),
        relay: m
            .get("relay")
            .and_then(crate::relay::RelayOrigin::from_json),
        omitted_briefing: m
            .get("continuesFrom")
            .and_then(|v| v.get("leftOut"))
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default(),
        left_out_by_you: m
            .get("continuesFrom")
            .and_then(|v| v.get("leftOutByYou"))
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default(),
        carried_on_for: m
            .get("startedBy")
            .and_then(|v| {
                (v.get("kind").and_then(Value::as_str) == Some("carry-on"))
                    .then(|| v.get("for").and_then(Value::as_str))
                    .flatten()
            })
            .filter(|reason| matches!(*reason, "plan" | "provider" | "process"))
            .map(str::to_owned),
        codex_cloud: m.get("codexCloud") == Some(&Value::Bool(true)),
        cloud_computer: m.get("cloudComputer").is_some_and(|mark| mark != &Value::Bool(false)),
        cwd: m
            .get("command")
            .and_then(|c| c.get("cwd"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
    })
}

// Fix 8: return both the UTF-16-bounded slice and its UTF-16 unit count for incremental tracking.
fn capped(text: &str, limit: usize) -> (&str, usize) {
    let mut used = 0;
    let mut end = 0;
    for c in text.chars() {
        let len = c.len_utf16();
        if used + len > limit {
            break;
        }
        used += len;
        end += c.len_utf8();
    }
    (&text[..end], used)
}

fn one_line(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(240)
        .collect()
}

/// mission-store `validateMetadata`: checks that optional metadata fields present on a `mission.created` record
/// carry valid values rather than dropping or trusting malformed data.
pub fn validate_metadata_fields(m: &Value) -> Result<(), &'static str> {
    let text_ok = |v: &Value, max: usize| {
        v.as_str()
            .is_some_and(|s| !s.trim().is_empty() && s.encode_utf16().count() <= max && !s.contains('\0'))
    };
    if let Some(mode) = m.get("mode").filter(|v| !v.is_null())
        && !matches!(
            mode.as_str(),
            Some("ask" | "plan" | "accept-edits" | "approve-each" | "auto")
        )
    {
        return Err("Mission mode is invalid");
    }
    if let Some(sandbox) = m.get("sandbox").filter(|v| !v.is_null())
        && !matches!(sandbox.as_str(), Some("read-only" | "workspace-write" | "full-access"))
    {
        return Err("Mission execution policy is invalid");
    }
    if let Some(c) = m.get("continuesFrom").filter(|v| !v.is_null()) {
        if !c.is_object() {
            return Err("Mission continuation is invalid");
        }
        if !c.get("missionId").and_then(Value::as_str).is_some_and(safe_id) {
            return Err("Mission continuation is invalid");
        }
        if let Some(ep) = c.get("checkpointEpoch").filter(|v| !v.is_null())
            && !ep.as_u64().is_some_and(|n| n >= 1)
        {
            return Err("Mission continuation is invalid");
        }
        if let Some(reason) = c.get("reason").filter(|v| !v.is_null())
            && !matches!(reason.as_str(), Some("route-switch" | "follow-up" | "carry-on"))
        {
            return Err("Mission continuation is invalid");
        }
        if let Some(thread) = c.get("runtimeThreadId").filter(|v| !v.is_null())
            && !text_ok(thread, 2_048)
        {
            return Err("Mission continuation is invalid");
        }
        if let Some(edited) = c.get("edited").filter(|v| !v.is_null())
            && edited != &Value::Bool(true)
        {
            return Err("Mission continuation is invalid");
        }
        for key in ["leftOut", "leftOutByYou"] {
            if let Some(arr) = c.get(key).filter(|v| !v.is_null()) {
                let Some(items) = arr.as_array().filter(|a| a.len() <= 8) else {
                    return Err("Mission continuation is invalid");
                };
                if !items.iter().all(|item| text_ok(item, 40)) {
                    return Err("Mission continuation is invalid");
                }
            }
        }
    }
    if let Some(cmd) = m.get("command").filter(|v| !v.is_null()) {
        if !cmd.is_object() {
            return Err("Mission command is invalid");
        }
        if let Some(exe) = cmd.get("executablePath").filter(|v| !v.is_null())
            && !text_ok(exe, 1_024)
        {
            return Err("Mission command is invalid");
        }
        if let Some(args) = cmd.get("args").filter(|v| !v.is_null()) {
            let Some(items) = args.as_array().filter(|a| a.len() <= 128) else {
                return Err("Mission command is invalid");
            };
            if !items
                .iter()
                .all(|a| a.as_str().is_some_and(|s| s.encode_utf16().count() <= 1_024 && !s.contains('\0')))
            {
                return Err("Mission command is invalid");
            }
        }
    }
    if let Some(sb) = m.get("startedBy").filter(|v| !v.is_null()) {
        if !sb.is_object() {
            return Err("Mission starter is invalid");
        }
        let ok = match sb.get("kind").and_then(Value::as_str) {
            Some("relay") => sb.get("hop").and_then(Value::as_u64).is_some_and(|n| n >= 1),
            Some("resume") => sb.get("epoch").and_then(Value::as_u64).is_some_and(|n| n >= 1),
            Some("routine") => {
                sb.get("step").and_then(Value::as_u64).is_some_and(|n| n >= 1)
                    && sb.get("routineId").is_some_and(|r| text_ok(r, 200))
            }
            Some("terminal") => sb.get("exchange").and_then(Value::as_u64).is_some_and(|n| n >= 1),
            Some("side") => {
                sb.get("question").and_then(Value::as_u64).is_some_and(|n| n >= 1)
                    && sb.get("of").and_then(Value::as_str).is_some_and(safe_id)
            }
            Some("check-fix") => {
                let fix = sb.get("fix").and_then(Value::as_u64).filter(|&n| n >= 1);
                let of = fix.and_then(|f| sb.get("of").and_then(Value::as_u64).filter(|&n| n >= f && n <= 5));
                of.is_some() && sb.get("command").is_some_and(|c| text_ok(c, 500))
            }
            Some("mcp") => sb.get("folder").filter(|v| !v.is_null()).is_none_or(|f| text_ok(f, 1_024)),
            // mission-store: a carry-on names the agent it was carried from, one a turn can run on.
            Some("carry-on") => sb.get("from").and_then(Value::as_str).is_some_and(ledger_runtime),
            Some("scout" | "app") => true,
            // Starters only the native app writes (Electron has no rooms or tagging): a room's post, a tag's ask.
            Some("room") => {
                sb.get("roomId").and_then(Value::as_str).is_some_and(safe_id)
                    && sb.get("postId").and_then(Value::as_str).is_some_and(safe_id)
            }
            Some("tag") => true,
            // Electron main/index.ts:3493–3494,3543–3544 names these
            // hidden panel starts on its notification and keeps their ids
            // separately. Native also keeps that identity in the first
            // record, so a lost index cannot expose the internal prompt.
            Some("commit-draft" | "walkthrough" | "panel-once") => {
                sb.as_object().is_some_and(|fields| fields.len() == 1)
                    && m["panelSlot"] == true && m["mode"] == "ask" && m["sandbox"] == "read-only"
                    && m["continuesFrom"].is_null()
            }
            _ => false,
        };
        if !ok {
            return Err("Mission starter is invalid");
        }
    }
    Ok(())
}

/// An agent a turn is recorded as running on (the runtimes `LedgerWriter::create_runtime_with` writes).
fn ledger_runtime(runtime: &str) -> bool {
    matches!(
        runtime,
        "codex" | "claude" | "gemini" | "acp" | "opencode" | "kilo" | "cursor" | "copilot" | "antigravity" | "muse" | "apple"
    )
}

/// mission-store `parsedMetadata`'s version gates: a record claiming what no writer of its version could write was
/// hand-edited, and is refused rather than believed -- a v23 file saying Locust carried a turn on (v24), a v12 one naming
/// a routine (v13), an agent a version did not know. Each gate refuses only what the record actually claims.
fn written_by_its_version(version: u64, m: &Value) -> bool {
    let has = |key: &str| m.get(key).is_some_and(|v| !v.is_null());
    let kind = m["startedBy"]["kind"].as_str();
    let runtime = m["runtime"].as_str();
    let refused = (version == 1 && (runtime != Some("codex") || m["model"] != "account-default"))
        || (version < 3 && m["sandbox"] != "read-only")
        || (version < 4 && has("continuesFrom"))
        || (version < 6 && m["continuesFrom"]["reason"] == "follow-up")
        || (version < 10 && has("startedBy"))
        || (version < 11 && has("startedBy") && kind != Some("relay"))
        || (version < 12 && has("command"))
        || (version < 13 && kind == Some("routine"))
        || (version < 14 && m["sandbox"] == "full-access")
        || (version < 15 && has("mode"))
        || (version < 18 && kind == Some("terminal"))
        || (version < 19 && kind == Some("side"))
        || (version < 23 && kind == Some("mcp"))
        || (version < 24 && kind == Some("carry-on"))
        || (version < 26 && kind == Some("check-fix"))
        || (version < 27 && crate::panel_runs::is_hidden(kind))
        || (version < 25 && runtime == Some("acp"))
        || (version < 7 && runtime.is_some_and(|r| r != "codex" && r != "claude"))
        || (version < 16 && runtime == Some("muse"))
        || (version < 27 && runtime == Some("kilo"))
        || (version < 28 && runtime == Some("apple"));
    !refused
}

fn decode(line: &[u8]) -> Option<Record> {
    decode_value(serde_json::from_slice(line).ok()?)
}

/// The shape mission-store accepts before projecting the most recently appended host failure.
pub(crate) fn host_failure(record: &Value) -> Option<(&str, &str)> {
    if record["recordType"] != "mission.host_failure" {
        return None;
    }
    let failure = &record["failure"];
    let code = failure["code"].as_str()?;
    let message = failure["message"].as_str()?;
    let when = failure["occurredAt"].as_str()?;
    (matches!(code, "runtime-start-failed" | "runtime-transport-failed")
        && !message.trim().is_empty() && message.encode_utf16().count() <= 1_024
        && chrono::DateTime::parse_from_rfc3339(when).is_ok()
        && record["occurredAt"] == when)
        .then_some((message, when))
}

/// A Codex account-meter observation, not a runtime stopping on its quota.
pub(crate) fn codex_account_quota_meter(event: &Value) -> bool {
    event["type"] == "route.limit_detected"
        && event["sourceAdapter"] == "codex"
        && event["payload"]["kind"] == "quota-exhausted"
        && event["payload"]["evidence"]["runtimeEventType"] == "account/rateLimits/updated"
}

pub(crate) fn decode_value(mut value: Value) -> Option<Record> {
    let version = value.get("schemaVersion")?.as_u64()?;
    if !(1..=28).contains(&version) {
        return None;
    }
    match value.get("recordType")?.as_str()? {
        "mission.created" => {
            metadata(&value)?;
            if validate_metadata_fields(&value["metadata"]).is_err()
                || !written_by_its_version(version, &value["metadata"])
            {
                return None;
            }
        }
        "mission.event" => {
            let event = value.get_mut("event")?;
            event.get("sequence")?.as_u64()?;
            event.get("type")?.as_str()?;
            let is_start = event["type"] == "run.started";
            // Keep only the fixed method tag for Codex's meter, not raw provider evidence.
            let codex_meter = codex_account_quota_meter(event);
            if let Some(payload) = event.get_mut("payload").and_then(Value::as_object_mut) {
                // Retain only the runtime's scrubbed model name before discarding evidence.
                if is_start && let Some(model) = payload.get("evidence").and_then(|e| e.get("raw")).and_then(|r| r.get("model")).and_then(Value::as_str) {
                    payload.insert("reportedModel".into(), Value::String(scrub(model)));
                }
                payload.remove("evidence");
                if codex_meter { payload.insert("evidence".into(), serde_json::json!({"runtimeEventType":"account/rateLimits/updated","redacted":true})); }
                // Never interpret raw Codex reasoning or legacy exec reasoning items.
                payload.remove("content");
                payload.remove("raw");
                payload.remove("reasoning_content");
                payload.remove("item");
            }
        }
        "mission.host_failure" => {
            host_failure(&value)?;
        }
        "mission.checkpoint" => {
            let checkpoint = value.get("checkpoint")?;
            checkpoint.get("epoch")?.as_u64()?;
            checkpoint.get("reason")?.as_str()?;
            checkpoint.get("resumeSafety")?.as_str()?;
            checkpoint.get("safetyReason")?.as_str()?;
            checkpoint.get("unsettledActions")?.as_array()?;
        }
        "mission.edit_check" => {
            if version < 17 {
                return None;
            }
            let check = value.get("check")?;
            let command = check.get("command")?.as_str()?;
            if command.is_empty() || command.encode_utf16().count() > 500 {
                return None;
            }
            crate::edit_check::EditCheckOutcome::parse(check.get("outcome")?.as_str()?)?;
            check.get("newLines")?.as_array()?;
            check.get("unchanged")?.as_bool()?;
            check.get("first")?.as_bool()?;
            check.get("occurredAt")?.as_str()?;
        }
        "mission.peer" => {
            if version < 5 {
                return None;
            }
            let link = value.get("link")?;
            let dir = link.get("direction")?.as_str()?;
            if dir != "posted" && dir != "received" {
                return None;
            }
            if !link.get("messageId")?.as_str().is_some_and(safe_id) {
                return None;
            }
            if !link.get("peerTeammateId")?.as_str().is_some_and(safe_id) {
                return None;
            }
        }
        _ => return None,
    }
    Some(value)
}

#[derive(Clone, Default)]
struct Lines {
    pending: Vec<u8>,
    skipping: bool,
    // The live reader is deliberately tolerant; keep its evidence of a bad line for the inspector.
    invalid: bool,
}

impl Lines {
    fn feed(&mut self, bytes: &[u8], records: &mut Vec<Record>) {
        for &byte in bytes {
            if byte == b'\n' {
                if !self.skipping
                    && let Some(record) = decode(&self.pending)
                {
                    records.push(record);
                } else if self.skipping || !serde_json::from_slice::<Value>(&self.pending).is_ok_and(|record| {
                    // An approval receipt is read elsewhere; the thread omits it on purpose, not because it is torn.
                    record["recordType"] == "mission.approval"
                        && record["schemaVersion"].as_u64().is_some_and(|version| (1..=28).contains(&version))
                }) {
                    self.invalid = true;
                }
                self.pending.clear();
                self.skipping = false;
            } else if !self.skipping {
                if self.pending.len() == MAX_LINE {
                    // Skip oversized lines without allocating their full length.
                    self.pending.clear();
                    self.skipping = true;
                } else {
                    self.pending.push(byte);
                }
            }
        }
    }
}

/// A ledger may be replaced or rewritten between polls. Appends preserve the
/// identity; a same-size rewrite or shortening requires a fresh read.
#[derive(Clone, Debug, PartialEq, Eq)]
struct FileStamp {
    len: u64,
    modified: Option<SystemTime>,
    made: Option<SystemTime>,
    #[cfg(unix)]
    identity: (u64, u64),
}
impl FileStamp {
    fn of(metadata: &fs::Metadata) -> Self {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Self {
            len: metadata.len(),
            modified: metadata.modified().ok(),
            made: metadata.created().ok(),
            #[cfg(unix)]
            identity: (metadata.dev(), metadata.ino()),
        }
    }
    fn same_file(&self, other: &Self) -> bool {
        #[cfg(unix)]
        if self.identity != other.identity { return false; }
        self.made == other.made
    }
    fn preserves_prefix(&self, other: &Self) -> bool {
        self.same_file(other) && (other.len > self.len
            || (other.len == self.len && other.modified == self.modified))
    }
}

/// Offset includes bytes in the retained incomplete last line.
pub struct Tail {
    path: PathBuf,
    pub offset: u64,
    pub reset: bool,
    pub error: Option<io::ErrorKind>,
    pub modified: Option<SystemTime>,
    lines: Lines,
    marker: Vec<u8>,
    first: bool,
    stamp: Option<FileStamp>,
}

impl Tail {
    pub fn new(path: impl Into<PathBuf>, offset: u64) -> Self {
        Self {
            path: path.into(),
            offset,
            reset: false,
            error: None,
            modified: None,
            lines: Lines::default(),
            marker: Vec::new(),
            first: true,
            stamp: None,
        }
    }

    pub fn poll(&mut self) -> Vec<Record> {
        self.error = None;
        match self.read_new() {
            Ok(records) => records,
            Err(error) => {
                self.reset = false;
                self.error = Some(error.kind());
                Vec::new()
            }
        }
    }

    fn read_new(&mut self) -> io::Result<Vec<Record>> {
        // Production code never requests write, append, truncate, or create access.
        let mut file = OpenOptions::new().read(true).open(&self.path)?;
        let meta = file.metadata()?;
        let stamp = FileStamp::of(&meta);
        let modified = stamp.modified;

        // Fix 1: stage offset/lines/marker/reset locally and guard marker subtraction so polls commit atomically.
        let mut offset = self.offset;
        let mut marker = self.marker.clone();
        let mut reset = meta.len() < offset
            || self.stamp.as_ref().is_some_and(|old| !old.preserves_prefix(&stamp));
        if !reset && !marker.is_empty() {
            if offset < marker.len() as u64 {
                reset = true;
            } else {
                file.seek(SeekFrom::Start(offset - marker.len() as u64))?;
                let mut actual = vec![0; marker.len()];
                reset = file.read_exact(&mut actual).is_err() || actual != marker;
            }
        }
        if !reset && !self.first && meta.len() == offset {
            self.modified = modified;
            self.stamp = Some(stamp);
            self.reset = false;
            return Ok(Vec::new());
        }
        let mut lines = if reset { Lines::default() } else { self.lines.clone() };
        if reset {
            // The marker helps detect truncation followed by regrowth between polls.
            offset = 0;
            marker.clear();
        }

        if self.first && offset > 0 && !reset {
            // Fix 5 (Finding 7): recover an incomplete line preceding a non-zero initial offset instead of dropping its completion.
            let back = offset.min(MAX_LINE as u64) as usize;
            file.seek(SeekFrom::Start(offset - back as u64))?;
            let mut prefix = vec![0; back];
            file.read_exact(&mut prefix)?;
            if let Some(pos) = prefix.iter().rposition(|&b| b == b'\n') {
                lines.pending.extend_from_slice(&prefix[pos + 1..]);
            } else if (back as u64) == offset && back < MAX_LINE {
                lines.pending.extend_from_slice(&prefix);
            } else {
                lines.skipping = true;
            }
        }

        // Snapshot EOF so an active writer cannot keep this worker reading forever.
        let mut left = meta.len().saturating_sub(offset);
        let mut records = Vec::new();
        if left > 0 || reset || (self.first && offset > 0 && marker.is_empty()) {
            file.seek(SeekFrom::Start(offset))?;
            let mut buffer = [0; 8192];
            while left > 0 {
                let wanted = left.min(buffer.len() as u64) as usize;
                let n = file.read(&mut buffer[..wanted])?;
                if n == 0 {
                    break;
                }
                lines.feed(&buffer[..n], &mut records);
                offset += n as u64;
                left -= n as u64;
            }

            let count = offset.min(64) as usize;
            file.seek(SeekFrom::Start(offset - count as u64))?;
            marker = vec![0; count];
            file.read_exact(&mut marker)?;
        }

        self.modified = modified;
        self.stamp = Some(stamp);
        self.offset = offset;
        self.lines = lines;
        self.marker = marker;
        self.reset = reset;
        self.first = false;
        Ok(records)
    }
}

#[cfg(test)]
thread_local! {
    static REPLY_CLOSE_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// missionView: the diagnostics that may interrupt a thread before any work: the run itself in trouble, a runtime's
/// notification, a compaction.
/// a-limit-note-leaves-when-it-stops-being-true: a provider note saying the runtime "is trying again on its own" is
/// true only while the run waits on it. None when `text` is no such note; otherwise what the thread shows: the note
/// while nothing has come after it, nothing once the model answered or the run ended, and on a failure the provider's
/// words alone, unless the failure already quotes them.
fn retrying_note(ends: &[(u64, &Value)], last_reply_or_tool: Option<u64>, at: u64, code: &str, text: &str) -> Option<Option<String>> {
    let retrying = (code == "opencode.runtime_error" || code.ends_with(".provider_busy.runtime_error")) && text.contains("trying again on its own");
    if !retrying {
        return None;
    }
    let answered = last_reply_or_tool.is_some_and(|seq| seq > at);
    let next = ends.partition_point(|(seq, _)| *seq <= at);
    let ended = ends.get(next).map(|(_, event)| *event);
    let Some(end) = ended else {
        return Some((!answered).then(|| text.to_owned()));
    };
    if end["type"] != "run.failed" {
        return Some(None);
    }
    let said = crate::invariants::regex(r#"^(.*?answered\s+["\u{201C}](.*?)["\u{201D}])"#).captures(text);
    let Some(said) = said else { return Some(None) };
    let failure = end["payload"]["message"].as_str().unwrap_or_default();
    let words = said.get(2).map_or("", |m| m.as_str()).trim_end_matches('.');
    if !words.is_empty() && failure.contains(words) {
        return Some(None);
    }
    Some(Some(format!("{}.", &said[1])))
}

fn run_trouble(code: &str) -> bool {
    code.ends_with(".runtime_error") || code.ends_with(".notification") || code.ends_with(".context_compacted")
}

/// A notice's words, however its spacing and case came out (missionView's `noticeKey`).
pub fn notice_key(message: &str) -> String {
    message.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// A usage-window reading ("You've used 56% of your 7-day window"): not a limit reached, so said once a conversation.
pub fn is_usage_warning(message: &str) -> bool {
    crate::invariants::regex(r"^You've used \d{1,3}% of your .+ window|^Your .+ window is running low").is_match(message.trim())
}

/// The key a turn's usage warning is remembered by: one for every reading (Colin, 2026-09-23: "Once per convo").
const USAGE_WARNING_KEY: &str = "usage-window-warning";

/// What a turn said that a later turn must not say again (missionView's `foldNoticeKeys`).
fn said_keys(items: &[Item]) -> Vec<String> {
    let mut keys: Vec<String> = items
        .iter()
        .filter_map(|i| match i {
            Item::Trace(trace) => Some(trace.notices.iter().map(|n| notice_key(&n.message))),
            _ => None,
        })
        .flatten()
        .collect();
    if items.iter().any(|i| matches!(i, Item::Limit { kind, text } if kind == "temporary-rate-limit" && is_usage_warning(text))) {
        keys.push(USAGE_WARNING_KEY.to_owned());
    }
    keys
}

/// A turn's item with what an earlier turn of the conversation already said taken out: a runtime's remark at its
/// fold's foot, and a usage warning. A limit actually reached is never taken out.
fn not_said_before(item: Item, said: &HashSet<String>) -> Option<Item> {
    match item {
        Item::Trace(mut trace) => {
            trace.notices.retain(|n| !said.contains(&notice_key(&n.message)));
            Some(Item::Trace(trace))
        }
        Item::Limit { kind, text } if kind == "temporary-rate-limit" && is_usage_warning(&text) && said.contains(USAGE_WARNING_KEY) => None,
        other => Some(other),
    }
}

/// One message as a reply's fragments make it: where it is held, its text, whether it ended, how many pieces it took.
struct Message {
    at: u64,
    last: u64,
    text: String,
    r#final: Value,
    pieces: usize,
    closed: bool,
}

#[cfg(test)]
thread_local! {
    static FRAGMENT_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static PROJECTION_EVENT_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static REPLY_SCRUB_BYTES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static SNAPSHOT_ITEM_COPIES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static PERSON_TURN_INDEX_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
#[path = "ledger_fragment_work_tests.rs"]
mod ledger_fragment_work_tests;

/// messageFragments.ts `joinMessageFragments`: a reply's fragments, in order, joined into its messages. THE REPAIR for
/// records already on disk: an old Cursor appended its closing message, the one carrying the WHOLE text, like any
/// other fragment, so the reply said itself twice and the next reply was welded onto its end. A fragment that restates
/// exactly what its message has said so far (more than one character, over more than one piece: a long message can
/// arrive as two identical halves) is that message ENDING, and what follows starts a new one.
fn split_restated(parts: &BTreeMap<u64, Value>) -> Vec<Message> {
    let mut out: Vec<Message> = Vec::new();
    let mut open = false;
    for (&sequence, event) in parts {
        #[cfg(test)]
        FRAGMENT_VISITS.with(|count| count.set(count.get() + 1));
        let payload = event.get("payload").unwrap_or(&Value::Null);
        let text = payload.get("text").and_then(Value::as_str).unwrap_or("");
        let r#final = payload.get("final").cloned().unwrap_or(Value::Bool(false));
        let held = out.last_mut().filter(|_| open);
        let Some(held) = held else {
            out.push(Message { at: sequence, last: sequence, text: text.to_owned(), r#final, pieces: 1, closed: false });
            open = true;
            continue;
        };
        held.last = sequence;
        if payload.get("operation").and_then(Value::as_str) == Some("replace") {
            held.text = text.to_owned();
        } else if text.encode_utf16().count() > 1 && held.pieces > 1 && text == held.text {
            held.r#final = Value::Bool(true);
            held.closed = true;
            open = false;
            continue;
        } else {
            held.text.push_str(text);
        }
        held.r#final = r#final;
        held.pieces += 1;
    }
    out
}

#[derive(Clone, Copy, Debug)]
struct ReplyTail {
    sequence: u64,
    row: usize,
    plain_units: Option<usize>,
}

enum ReplyEdit {
    Append(String),
    Replace { text: String, added_words: bool },
}

#[derive(Clone, Debug, Default)]
pub struct Transcript {
    signal_rail: std::sync::OnceLock<Vec<crate::inspector::SignalRow>>,
    named_files: std::sync::OnceLock<Vec<crate::inspector::NamedFile>>,
    pub live: Option<crate::thread_view::LiveLine>,
    pub metadata: Option<Metadata>,
    window_send_id: Option<String>,
    pub items: Vec<Item>,
    pub running: bool,
    pub failed: bool,
    // mission-history.ts keeps the last appended failure, not a list of receipts.
    host_failure: Option<String>,
    /// The host's failure when nothing else in the turn says it (Thread.tsx `error`, App.tsx:669-676): its note is the
    /// card "The run could not continue". `run.failed`'s own words are a line (missionView.ts:4186-4197).
    host_card: Option<String>,
    pub error: Option<io::ErrorKind>,
    /// What `read_transcript` found wrong with the file (`recover`); a Session's live reading never fills it.
    pub issues: Vec<Issue>,
    // Sequence keys make out-of-order batches and duplicate records replay correctly.
    events: BTreeMap<u64, Value>,
    /// Set once an event was actually dropped from the window; a window that is merely full is not trimmed.
    pub trimmed: bool,
    /// Every event sequence the record holds, so the count is the record's (mission-history.ts `eventCount`), not the
    /// window's: a reply joined from 1200 fragments is one event drawn and 1200 recorded.
    recorded: std::collections::BTreeSet<u64>,
    /// A held reply's fragments (whole events) by sequence, so a replayed or late fragment folds in once and in order.
    fragments: HashMap<String, BTreeMap<u64, Value>>,
    /// Which held events carry each reply (each message's first fragment's sequence): more than one when an old record
    /// restated the reply and welded the next one on (`split_restated`).
    message_at: HashMap<String, Vec<u64>>,
    /// Owners of held fragment starts, for constant-time lookup at window eviction.
    message_owner: HashMap<u64, String>,
    /// The last message's open tail, if every held event still reflects its fragments.
    message_tail: HashMap<String, (u64, String, usize)>,
    /// Each message's last fragment's sequence, by the id the thread draws it under ("msg_0", "msg_0#2").
    message_end: HashMap<String, u64>,
    reply_tail: Option<ReplyTail>,
    checkpoints: Vec<Value>,
    pub peer_links: Vec<PeerLink>,
    pub cost: Option<crate::benchmark::RunCost>,
    pub edit_check: Option<Value>,
    pub recovery: Option<crate::recovery::Offer>,
    pub context: Option<crate::context_usage::Reading>,
    /// The phase the host sent while the run starts ("Reading the folder"); it takes the word "Starting"'s place.
    pub starting_label: Option<String>,
}

fn parse_peer_link(record: &Value) -> Option<PeerLink> {
    if record["recordType"] != "mission.peer" {
        return None;
    }
    let link = record.get("link")?;
    Some(PeerLink {
        direction: link.get("direction")?.as_str()?.to_owned(),
        message_id: link.get("messageId")?.as_str()?.to_owned(),
        peer_teammate_id: link.get("peerTeammateId")?.as_str()?.to_owned(),
        occurred_at: link
            .get("occurredAt")
            .and_then(Value::as_str)
            .or_else(|| record.get("occurredAt").and_then(Value::as_str))
            .unwrap_or_default()
            .to_owned(),
    })
}

impl Transcript {
    /// How the turn ended, or None while it has not.
    pub(crate) fn run_end(&self) -> Option<RunEnd> {
        RunEnd::latest(self.events.values())
    }

    /// The durable terminal receipt, not the transcript running display flag.
    pub fn recorded_end(&self) -> Option<RunEnd> {
        RunEnd::with_host_failure(self.run_end(), self.host_failure.as_deref())
    }

    /// A recorded stop is neither a failure nor a completed answer. The room
    /// uses the same terminal event already retained by this transcript.
    pub fn ended_cancelled(&self) -> bool {
        self.run_end() == Some(RunEnd::Cancelled)
    }

    pub fn signal_rail(&self) -> &[crate::inspector::SignalRow] {
        self.signal_rail.get_or_init(|| crate::signal_rail::build_from(self.events.values(), self.running))
    }

    /// The files this turn's items name, for the inspector's Artifacts tab.
    pub fn named_files(&self) -> &[crate::inspector::NamedFile] {
        self.named_files.get_or_init(|| crate::inspector::named_files(&self.items))
    }

    /// The live line, from the held events, the start's phase the host sent and whether the turn is in Plan mode.
    fn refresh_live(&mut self) {
        self.live = crate::thread_view::live_line_from_events(self.events.values(), self.running,
            self.metadata.as_ref().map(|m| m.created_at.as_str()).unwrap_or(""), false, self.starting_label.as_deref(),
            self.metadata.as_ref().is_some_and(|m| m.mode.as_deref() == Some("plan")));
    }

    /// The host's phase for a run that is starting ("Reading the folder"); the live line says it in place of "Starting".
    pub fn set_starting_label(&mut self, label: Option<String>) {
        self.starting_label = label;
        self.refresh_live();
    }

    /// The events this turn draws from: its opening and its newest, a reply folded into one.
    pub fn events_in_view(&self) -> impl DoubleEndedIterator<Item = &Value> {
        self.events.values()
    }

    /// liveEvents.ts withLiveEvents + messageFragments.ts withMessageDeltas: fold a reply's fragment into the event that
    /// carries it, then keep the window after EACH arrival, dropping the oldest events after the opening quarter.
    fn hold(&mut self, sequence: u64, event: &Value) {
        let payload = event.get("payload").unwrap_or(&Value::Null);
        let item_id = payload.get("itemId").and_then(Value::as_str).filter(|id| !id.is_empty());
        match item_id.filter(|_| event["type"] == "message.delta") {
            None => {
                if let Some(id) = self.message_owner.get(&sequence) {
                    self.message_tail.remove(id);
                }
                self.events.insert(sequence, event.clone());
            }
            Some(id) => {
                self.hold_fragment(id, sequence, event);
            }
        }
        while self.events.len() > EVENT_WINDOW {
            let Some(at) = self.events.keys().nth(OPENING_EVENTS).copied() else { break };
            if self.events.remove(&at).is_some()
                && let Some(id) = self.message_owner.remove(&at)
            {
                // A reply out of view that speaks again starts a new event.
                for start in self.message_at.remove(&id).unwrap_or_default() {
                    if self.message_owner.get(&start) == Some(&id) {
                        self.message_owner.remove(&start);
                    }
                }
                self.message_tail.remove(&id);
                self.fragments.remove(&id);
            }
            self.trimmed = true;
        }
    }

    fn hold_fragment(&mut self, id: &str, sequence: u64, event: &Value) {
        let parts = self.fragments.entry(id.to_owned()).or_default();
        let in_order = parts.last_key_value().is_some_and(|(&last, _)| last < sequence);
        if parts.insert(sequence, event.clone()).is_some() {
            self.message_tail.remove(id);
            return; // duplicate: keep the existing projection until the next genuine arrival
        }
        if in_order && self.append_open_fragment(id, sequence, event) {
            return;
        }
        self.rejoin_fragments(id);
    }

    fn append_open_fragment(&mut self, id: &str, sequence: u64, event: &Value) -> bool {
        let Some((at, key, pieces)) = self.message_tail.get_mut(id) else { return false };
        let Some(held) = self.events.get_mut(at) else { return false };
        let payload = event.get("payload").unwrap_or(&Value::Null);
        let text = payload.get("text").and_then(Value::as_str).unwrap_or("");
        let replace = payload.get("operation").and_then(Value::as_str) == Some("replace");
        let existing = held["payload"]["text"].as_str().unwrap_or("");
        if !replace && *pieces > 1 && text == existing && text.encode_utf16().count() > 1 {
            return false; // the full join performs the legacy restatement repair
        }
        #[cfg(test)]
        FRAGMENT_VISITS.with(|count| count.set(count.get() + 1));
        let words = &mut held["payload"]["text"];
        if replace {
            *words = Value::from(text);
        } else if let Value::String(existing) = words {
            existing.push_str(text);
        } else {
            *words = Value::from(text);
        }
        held["payload"]["operation"] = Value::from("replace");
        held["payload"]["final"] = payload.get("final").cloned().unwrap_or(Value::Bool(false));
        *pieces += 1;
        if let Some(end) = self.message_end.get_mut(key) {
            *end = sequence;
        }
        true
    }

    fn rejoin_fragments(&mut self, id: &str) {
        let parts = &self.fragments[id];
        self.message_tail.remove(id);
        for at in self.message_at.remove(id).unwrap_or_default() {
            self.events.remove(&at);
            if let Some(owner) = self.message_owner.remove(&at) {
                self.message_tail.remove(&owner);
            }
        }
        let mut starts = Vec::new();
        let mut collided = false;
        for (n, message) in split_restated(parts).into_iter().enumerate() {
            // The first keeps the id every other surface knows; one after a restatement is numbered.
            let key = if n == 0 { id.to_owned() } else { format!("{id}#{}", n + 1) };
            let first = &parts[&message.at];
            let held = if n == 0 && message.pieces == 1 {
                first.clone() // a reply that arrived whole is held as it came
            } else {
                let mut joined = first.clone();
                joined["payload"]["itemId"] = Value::from(key.as_str());
                joined["payload"]["operation"] = Value::from("replace");
                joined["payload"]["text"] = Value::from(message.text);
                joined["payload"]["final"] = message.r#final;
                joined
            };
            self.events.insert(message.at, held);
            if let Some(owner) = self.message_owner.insert(message.at, id.to_owned()) {
                self.message_tail.remove(&owner);
                collided = true;
            }
            self.message_end.insert(key.clone(), message.last);
            if !message.closed && !collided {
                self.message_tail.insert(id.to_owned(), (message.at, key, message.pieces));
            }
            starts.push(message.at);
        }
        self.message_at.insert(id.to_owned(), starts);
    }

    /// How many events the record holds, whatever the window draws (mission-history.ts `eventCount`).
    pub fn event_count(&self) -> usize {
        self.recorded.len()
    }

    pub fn apply(&mut self, records: Vec<Record>) {
        self.apply_batch(records);
    }

    // None means replay the turn. Some(None) means only the step fold needs rebuilding.
    fn append_reply(&mut self, records: &[Record]) -> Option<Option<ReplyEdit>> {
        let ReplyTail { sequence, row, plain_units } = *self.reply_tail.as_ref()?;
        let held = &self.events[&sequence]["payload"];
        let id = held["itemId"].as_str()?;
        let raw = held["text"].as_str()?;
        let mut previous = self.recorded.last().copied()?;
        let mut bytes = raw.len();
        let mut appended = true;
        let mut suffix = String::new();
        for record in records {
            let event = &record["event"];
            let payload = &event["payload"];
            let next = event["sequence"].as_u64()?;
            let text = payload["text"].as_str()?;
            let replace = payload["operation"] == "replace";
            if record["recordType"] != "mission.event" || event["type"] != "message.delta"
                || payload["itemId"] != id || payload["final"] == true || next <= previous
                || (!replace && text.len() == bytes)
            {
                return None;
            }
            previous = next;
            if replace {
                appended = false;
                bytes = 0;
                suffix.clear();
            }
            bytes += text.len();
            suffix.push_str(text);
        }
        let mut seam = raw.len().saturating_sub(crate::secrets::DISPLAY_SCRUB_SEAM_BYTES);
        while !raw.is_char_boundary(seam) {
            seam -= 1;
        }
        let plain_units = plain_units.filter(|_| appended).and_then(|used| {
            let mut joined = String::from(&raw[seam..]);
            joined.push_str(&suffix);
            let units = used + suffix.encode_utf16().count();
            (!suffix.contains('<') && !crate::secrets::display_scrub_may_match(&joined)
                && units <= MAX_ASSISTANT).then_some(units)
        });

        for record in records {
            let event = &record["event"];
            let next = event["sequence"].as_u64().expect("validated reply sequence");
            self.recorded.insert(next);
            self.hold(next, event);
        }
        self.reply_tail.as_mut().unwrap().plain_units = plain_units;
        if plain_units.is_some() {
            let Item::Assistant { text, .. } = &mut self.items[row] else { unreachable!() };
            text.push_str(&suffix);
            Some(Some(ReplyEdit::Append(suffix)))
        } else {
            // Scrub the joined answer when a match could cross a fragment seam.
            let held = self.events[&sequence]["payload"]["text"].as_str().unwrap_or_default();
            #[cfg(test)]
            REPLY_SCRUB_BYTES.set(REPLY_SCRUB_BYTES.get() + held.len());
            let safe = crate::secrets::redacted_text(held);
            let (visible, _) = capped(&safe, MAX_ASSISTANT);
            let item = &mut self.items[row];
            let shape = |item: &Item| {
                let Item::Assistant { text, .. } = item else { unreachable!() };
                (crate::steps_fold::says_nothing_on_screen(item, true),
                 crate::steps_fold::says_nothing_on_screen(item, false),
                 crate::protocol_tags::shown_text_shared(text).is_empty())
            };
            let before = shape(item);
            let Item::Assistant { text, .. } = item else { unreachable!() };
            let added_words = !before.0 && visible.len() > text.len() && visible.starts_with(text.as_str());
            *text = visible.to_owned();
            // The step projection only needs rebuilding when this row's visibility changes.
            Some((before == shape(item)).then(|| ReplyEdit::Replace {
                text: visible.to_owned(),
                added_words,
            }))
        }
    }

    fn apply_batch(&mut self, records: Vec<Record>) -> Option<ReplyEdit> {
        if records.is_empty() {
            return None;
        }
        if let Some(edit) = self.append_reply(&records) {
            return edit;
        }
        self.reply_tail = None;
        for record in records {
            if let Some((message, _)) = host_failure(&record) {
                self.host_failure = Some(scrub(message));
            } else if record["recordType"] == "mission.checkpoint" {
                self.checkpoints.push(record["checkpoint"].clone());
                self.checkpoints
                    .sort_by_key(|p| p["epoch"].as_u64().unwrap_or(0));
                self.checkpoints.dedup_by_key(|p| p["epoch"].as_u64());
                if self.checkpoints.len() > MAX_EVENTS {
                    self.checkpoints.remove(0);
                }
            } else if record["recordType"] == "mission.edit_check" {
                self.edit_check = Some(record["check"].clone());
            } else if let Some(link) = parse_peer_link(&record) {
                if !self
                    .peer_links
                    .iter()
                    .any(|p| p.direction == link.direction && p.message_id == link.message_id)
                {
                    self.peer_links.push(link);
                }
            } else if let Some(m) = metadata(&record) {
                self.window_send_id = window_send_id(&record);
                self.metadata = Some(m);
            } else if let Some(event) = record.get("event")
                && let Some(sequence) = event.get("sequence").and_then(Value::as_u64)
            {
                self.recorded.insert(sequence);
                self.hold(sequence, event);
            }
        }

        if let Some(m) = &mut self.metadata {
            m.checkpoint_unsettled = self.checkpoints.iter().filter_map(|p| {
                Some((p["epoch"].as_u64()?, p["unsettledActions"].as_array().map_or(0, Vec::len)))
            }).collect();
        }
        let mut items = Vec::new();
        if let Some(m) = &self.metadata {
            // A turn Locust sent back to fix a check -- its own, or a routine's -- is a line of Locust's, not a bubble.
            if let Some(cf) = crate::conversation_turns::fix_of_turn(m) {
                items.push(Item::CheckFix {
                    command: cf.command,
                    fix: cf.fix,
                    of: cf.of,
                    prompt: scrub(&m.prompt),
                });
            } else {
                // What the bubble says (a button's brief as what it asked for); the turn's start stays when it says nothing.
                let shown = crate::conversation_turns::turn_line(m).unwrap_or(std::borrow::Cow::Borrowed(crate::conversation_turns::shown_prompt(m)));
                items.push(Item::User(scrub(if crate::conversation_turns::is_reply_switch(m) { crate::conversation_turns::handoff_words(m).unwrap_or(&m.prompt) } else { &shown })));
            }
        }
        // Only unfinished replies can change. The sorted key also ensures an interleaved
        // reply with a later last fragment is not inspected again for every tool.
        let mut open_replies = std::collections::BTreeSet::<(u64, usize)>::new();
        let close_replies_before = |open: &mut std::collections::BTreeSet<(u64, usize)>,
                                    items: &mut [Item], before| {
            while open.first().is_some_and(|(last, _)| *last < before) {
                let (_, row) = open.pop_first().expect("a checked open reply");
                #[cfg(test)]
                REPLY_CLOSE_VISITS.set(REPLY_CLOSE_VISITS.get() + 1);
                if let Item::Assistant { r#final, .. } = &mut items[row] {
                    *r#final = true;
                }
            }
        };
        let mut quota_sentences = Vec::new();
        let mut first_failure = None;
        let mut attempt_edges = Vec::new();
        let mut attempt_ends = Vec::new();
        let mut last_reply_or_tool = None;
        for (&seq, event) in &self.events {
            match event["type"].as_str() {
                Some("route.limit_detected") if event["payload"]["kind"] == "quota-exhausted" => {
                    quota_sentences.push(event["payload"]["message"].as_str().unwrap_or(""));
                }
                Some("run.started" | "run.completed" | "run.cancelled" | "run.failed") => {
                    attempt_edges.push((seq, event));
                    if event["type"] != "run.started" {
                        attempt_ends.push((seq, event));
                    }
                    if event["type"] == "run.failed" && first_failure.is_none() {
                        first_failure = event.get("payload").or(Some(&Value::Null));
                    }
                }
                Some("message.delta" | "tool.started") => last_reply_or_tool = Some(seq),
                _ => {}
            }
        }
        // Fix 8: store (item_index, utf16_units) so streaming deltas count UTF-16 units incrementally.
        let mut messages = HashMap::<String, (usize, usize)>::new();
        let mut tools = HashMap::<String, usize>::new();
        let mut plans = HashMap::<String, usize>::new();
        let mut starts = HashMap::<String, i64>::new();
        self.running = self.metadata.is_some();
        self.failed = false;
        self.host_card = None;

        self.context = None;
        let mut carry = false;
        let mut finished = false;
        // The run has ended (completed, failed or cancelled) and not started again: a row born now is the host's.
        let mut ended = false;
        // missionView's workBegan: until the turn says or does anything, only trouble with the run itself reaches the
        // thread. OpenCode's "Aborted" when the person presses Stop is not that.
        let mut work_began = false;
        let mut receipts: Vec<Item> = Vec::new();
        let mut reply_tail = None;
        let message_end = &self.message_end;
        let last_piece = |id: &str| message_end.get(id).copied().unwrap_or(0);
        // Where Electron's buildThread puts each runtime remark: the foot's notices are read from the same walk.
        let places: HashMap<u64, crate::activity_trace::NoticePlace> =
            self.events.keys().copied().zip(crate::activity_trace::notice_places(self.events.values())).collect();
        for (sequence, event) in &self.events {
            #[cfg(test)]
            PROJECTION_EVENT_VISITS.set(PROJECTION_EVENT_VISITS.get() + 1);
            let kind = string(event, "type");
            let p = event.get("payload").unwrap_or(&Value::Null);
            let id = string(p, "itemId");
            if matches!(kind.as_str(), "message.delta" | "tool.started" | "tool.completed" | "tool.failed") {
                work_began = true;
            }
            match kind.as_str() {
                "message.delta" if !id.is_empty() => {
                    // A reply is held at its first piece; another one ended only if this one spoke after its last.
                    let this_last = last_piece(&id).max(*sequence);
                    let this_end = last_piece(&id);
                    if let Some(&(at, _)) = messages.get(&id) {
                        open_replies.remove(&(this_end, at));
                    }
                    close_replies_before(&mut open_replies, &mut items, this_last);
                    if Some(*sequence) == last_reply_or_tool && open_replies.is_empty()
                        && !messages.contains_key(&id) && p["final"] != true
                        && self.message_tail.get(&id).is_some_and(|(at, key, _)| at == sequence && key == &id)
                    {
                        reply_tail = Some((*sequence, id.clone()));
                    }
                    let (at, used) = messages.entry(id.clone()).or_insert_with(|| {
                        items.push(Item::Assistant {
                            item_id: id,
                            text: String::new(),
                            r#final: false,
                        });
                        (items.len() - 1, 0)
                    });
                    if let Some(Item::Assistant { text, r#final, .. }) = items.get_mut(*at) {
                        let raw = p["text"].as_str().unwrap_or_default();
                        #[cfg(test)]
                        REPLY_SCRUB_BYTES.set(REPLY_SCRUB_BYTES.get() + raw.len());
                        let piece = crate::secrets::redacted_text(raw);
                        if string(p, "operation") == "replace" {
                            let (slice, count) = capped(&piece, MAX_ASSISTANT);
                            text.clear();
                            text.push_str(slice);
                            *used = count;
                        } else {
                            let left = MAX_ASSISTANT.saturating_sub(*used);
                            let (slice, count) = capped(&piece, left);
                            text.push_str(slice);
                            *used += count;
                        }
                        *r#final = p.get("final").and_then(Value::as_bool).unwrap_or(false);
                        if !*r#final {
                            open_replies.insert((this_end, *at));
                        }

                    }
                }
                "step.started" | "step.completed" | "step.failed" => {
                    let reasoning = string(p, "stepKind") == "reasoning"
                        || string(p, "itemType").to_lowercase().contains("reasoning");
                    let step_key = format!("step:{id}");
                    if string(p, "itemType") == "background" {
                        if let Some(at) = tools.get(&id)
                            && let Some(Item::Tool { detail, .. }) = items.get_mut(*at)
                        {
                            detail.background = true;
                            if kind == "step.started" {
                                detail.progress = scrub(&string(p, "message"));
                                continue;
                            }
                            let state = string(p, "status");
                            detail.background_ended = if kind == "step.failed" {
                                "failed".into()
                            } else if matches!(
                                state.as_str(),
                                "completed" | "failed" | "stopped" | "stopped-with-run" | "ended"
                            ) {
                                state
                            } else {
                                "ended".into()
                            };
                            if detail.helper
                                && let Some(message) = p.get("message").and_then(Value::as_str)
                            {
                                detail.output = scrub(message);
                                detail.output_reported = true;
                            }
                        }
                    } else if kind == "step.started" {
                        if let Some(t) = timestamp(event) {
                            starts.entry(step_key).or_insert(t);
                        }
                    } else if reasoning {
                        // missionView.ts consumes only normalized message, never evidence/content.
                        let text = scrub(string(p, "message").trim());
                        let duration_ms = took(event, p, starts.get(&step_key));
                        starts.remove(&step_key);
                        if !text.is_empty() || duration_ms.is_some_and(|ms| ms >= 1000) {
                            items.push(Item::Thought {
                                id: format!("{id}:{sequence}"),
                                text,
                                duration_ms,
                            });
                        }
                    } else {
                        starts.remove(&step_key);
                    }
                }
                "tool.started" | "tool.completed" | "tool.failed" => {
                    if kind == "tool.started" {
                        close_replies_before(&mut open_replies, &mut items, *sequence);
                    }
                    let key = if id.is_empty() {
                        sequence.to_string()
                    } else {
                        id
                    };
                    if kind == "tool.started"
                        && let Some(t) = timestamp(event)
                    {
                        starts.entry(key.clone()).or_insert(t);
                    }
                    // A runtime row without a diff borrows the host's later observation.
                    // A row with its own diff stays intact as evidence of that step.
                    if kind == "tool.started" && p["toolKind"] == "observed_edit"
                        && string(p, "status").contains("reported by the runtime")
                    {
                        let path = crate::activity_entries::path_key(&string(p, "command"), None);
                        // Never a step that failed: it changed nothing, so the change is not its (Haiku, 6 Oct: two
                        // failed Edits before the one that landed kept their failure).
                        if let Some(at) = items.iter().position(|item| matches!(item,
                            Item::Tool { summary, detail, status, .. } if detail.patch.is_none() && *status != Status::Failed
                                && crate::activity_summary::is_edit(item)
                                && crate::activity_entries::path_key(summary, None) == path))
                        { tools.insert(key.clone(), at); }
                    }
                    let at = *tools.entry(key.clone()).or_insert_with(|| {
                        items.push(Item::Tool {
                            name: String::new(),
                            status: Status::Running,
                            summary: String::new(),
                            detail: Box::new(ToolDetail {
                                id: key.clone(),
                                after_end: ended,
                                ..ToolDetail::default()
                            }),
                        });
                        items.len() - 1
                    });
                    if let Some(Item::Tool {
                        name,
                        status,
                        summary,
                        detail,
                    }) = items.get_mut(at)
                    {
                        // The observed patch attached to an existing row
                        // is its net evidence, not a replacement start.
                        let attached_observation=p["toolKind"]=="observed_edit"&&detail.id!=key;
                        if kind=="tool.started"&&!attached_observation{
                            let candidate=scrub(&string(p,"name"));
                            detail.recorded_step=Some(crate::steps_line::RecordedTool::started(p,&candidate));
                        }else if kind!="tool.started"&&let Some(step)=&mut detail.recorded_step{
                            step.completed(p,kind=="tool.failed");
                        }
                        if p["toolKind"] == "observed_edit" { detail.observed_edit = true; }
                        if let Some(patch) = p.get("patch") {
                            detail.patch = Some(crate::activity_entries::Patch {
                                text: scrub(patch["text"].as_str().unwrap_or("")),
                                added: patch["added"].as_u64().unwrap_or(0) as usize,
                                removed: patch["removed"].as_u64().unwrap_or(0) as usize,
                                truncated: patch["truncated"].as_bool().unwrap_or(false),
                            });
                        }
                        if let Some(runtime) = event["sourceAdapter"].as_str() { detail.reported_by = runtime.into(); }
                        let candidate = string(p, "name");
                        if !candidate.is_empty() && (name.is_empty() || !detail.observed_edit) {
                            *name = scrub(&candidate);
                        }
                        detail.helper = detail.recorded_step.as_ref().map_or_else(||matches!(
                            name.to_lowercase().as_str(),
                            "task" | "agent" | "subagent" | "spawn_agent"
                        ) || name.to_lowercase().starts_with("subagent:"),|r|r.kind==crate::steps_line::Kind::Helper);
                        if let Some(parent) = p.get("parentItemId").and_then(Value::as_str) {
                            detail.parent = parent.into();
                        }
                        *status = if kind.ends_with("failed") {
                            Status::Failed
                        } else if kind.ends_with("completed") {
                            Status::Done
                        } else {
                            Status::Running
                        };
                        for field in ["arguments", "input", "command"] {
                            if let Some(value) = p.get(field) {
                                detail.arguments = display_value(value);
                            }
                        }
                        if let Some(target) = p["displayTarget"].as_str().and_then(|raw| crate::tool_fold::safe_display_target(name, raw)) {
                            detail.display_target = target;
                        }
                        if let Some(output) = p.get("output").and_then(Value::as_str) {
                            detail.output = scrub(output);
                            detail.output_reported = true;
                        }
                        if let Some(state) = p.get("status").and_then(Value::as_str) {
                            detail.runtime_status = state.into();
                        }
                        if let Some(code) = p.get("exitCode").and_then(Value::as_i64) {
                            detail.exit_code = Some(code);
                            if code != 0 { *status = Status::Failed; }
                        }
                        if let Some(v) = p.get("background").and_then(Value::as_bool) {
                            detail.background = v;
                        }
                        if let Some(v) = p.get("backgroundEnded").and_then(Value::as_str) {
                            detail.background_ended = v.into();
                        }
                        if detail.helper
                            && let Some(v) = p.get("status").and_then(Value::as_str)
                            && !matches!(
                                v,
                                "error"
                                    | "completed"
                                    | "failed"
                                    | "in_progress"
                                    | "started"
                                    | "cancelled"
                            )
                        {
                            detail.helper_type = scrub(v);
                        }
                        if kind != "tool.started" {
                            detail.duration_ms = took(event, p, starts.get(&key));
                            starts.remove(&key);
                        }
                        // Prefer title; never let a later command wipe an earlier title (missionView.ts:3557).
                        let title = string(p, "title");
                        if !title.is_empty() {
                            *summary = one_line(&scrub(&title));
                        } else if summary.is_empty() {
                            let command = string(p, "command");
                            if !command.is_empty() {
                                *summary = one_line(&scrub(&command));
                            }
                        }
                    }
                }
                "plan.updated" => {
                    let key = "plan".to_owned();
                    let at = *plans.entry(key.clone()).or_insert_with(|| {
                        items.push(Item::Plan {
                            id: key.clone(),
                            steps: Vec::new(),
                            finished: false, stopped: false, proposed: false,
                        });
                        items.len() - 1
                    });
                    items[at] = Item::Plan {
                        id: key,
                        steps: read_plan(&p["plan"]),
                        finished: false, stopped: false,
                        // The latest update decides: a to-do list that replaces a proposed plan is not proposed.
                        proposed: p["proposed"].as_bool().unwrap_or(false),
                    };
                }
                "adapter.diagnostic" => {
                    let level = string(p, "level");
                    let code = string(p, "code");
                    // About the CLI's own setup: its row in Settings says it (`setup_notes`), not the conversation.
                    if crate::setup_notes::is_setup_note(&string(p, "message")) {
                        continue;
                    }
                    // A MESSAGE GIVEN MID-TURN (missionView.ts@3dd0bca:3841-3851): what was said, where it was given;
                    // with no words it falls through as any other diagnostic.
                    if code == crate::mid_turn::STEERED_CODE
                        && let Some(said) = p["said"].as_str().filter(|said| !said.trim().is_empty())
                    {
                        items.push(Item::SaidMidTurn {
                            text: said.to_owned(),
                            from: if p["from"] == "app" { "app" } else { "person" }.into(),
                            app: p["app"].as_str().map(str::to_owned),
                        });
                        continue;
                    }
                    if let Some(shown) = retrying_note(&attempt_ends, last_reply_or_tool, *sequence, &code, &string(p, "message")) {
                        if let Some(text) = shown {
                            items.push(Item::Note { level, text: scrub(&text) });
                        }
                        continue;
                    }
                    if quota_sentences.iter().any(|said| crate::failure_words::same_sentence(
                        p["message"].as_str().unwrap_or(""), said)) { continue; }
                    if code.ends_with(".context_compacted") {
                        self.context = None;
                        // Electron main c29efbfd1 missionView.ts:3900–3906,3932–3938: this stays a diagnostic
                        // even before any work, and the same sentence is only drawn once.
                        let text = scrub(&string(p, "message"));
                        let key = notice_key(&text);
                        if !items.iter().any(|item| matches!(item, Item::Note { text, .. } if notice_key(text) == key)) {
                            items.push(Item::Note { level, text });
                        }
                    } else if code == crate::worktrees::CHECKPOINT_CODE {
                        // What the host saved on the teammate's branch is said when the turn is over: after its work
                        // and its answer, never above them (missionView's receipts, 0.439).
                        receipts.push(Item::Note {
                            level: if level == "info" { String::new() } else { level },
                            text: scrub(&string(p, "message")),
                        });
                    } else if code == "host.check_fix"
                        || code == "host.relay_ended"
                        || code == "host.named_project"
                        // Two teammates at work in one folder: the person is told, not only the record.
                        || code == "host.shared_workspace"
                        || code == crate::checkpoints::PRE_FLIGHT_NOTE
                        // A message given mid-turn whose answer never came, said where it was given (review 13 Dec, E1).
                        || code == crate::mid_turn::UNCONFIRMED_CODE
                    {
                        items.push(Item::Note {
                            level: if level == "info" { String::new() } else { level },
                            text: scrub(&string(p, "message")),
                        });
                    } else if ((level == "warning" || level == "error") && (work_began || run_trouble(&code)))
                        // missionView.ts:3909: a remark made once the work is under way is a row where it stands, a
                        // note as much as a warning; it is never also under the foot (`notice_places`).
                        || (!code.starts_with("host.") && places.get(sequence) == Some(&crate::activity_trace::NoticePlace::Thread))
                    {
                        // A provider's JSON is said as a sentence; the recorded event keeps its evidence (buildThread).
                        items.push(Item::Note { level, text: note_words(event) });
                    }
                }
                "route.limit_detected" => {
                    // Both the account meter and a failed runtime share the quota kind. Only a
                    // real quota failure of this attempt makes the meter its terminal receipt.
                    if codex_account_quota_meter(event) {
                        let next = attempt_edges.partition_point(|(at, _)| at <= sequence);
                        let terminal = attempt_edges.get(next).map(|(_, event)| *event);
                        if !terminal.is_some_and(|e| e["type"] == "run.failed" && crate::connectors_off::failed_on_its_limit(&e["payload"])) {
                            continue;
                        }
                    }
                    if !finished && p["kind"] != "temporary-rate-limit" {
                        carry = true;
                        // Typed readings can arrive while work is still under way (App.tsx:3288-3303).
                        self.running &= !legacy_limit_ends_run(p);
                    }
                    let runtime = string(event, "sourceAdapter");
                    let runtime = Some(runtime.as_str()).filter(|r| !r.is_empty());
                    let kind = string(p, "kind");
                    let said = if kind == "quota-exhausted" { crate::limits::said_with_its_moment(p).unwrap_or_default() } else { string(p, "message") };
                    let text = scrub(&crate::provider_error::provider_error_sentence(&said, runtime));
                    // A temporary warning that became the final failure is said by that error (buildThread's endedOn).
                    let ended_on = first_failure.map(|failed| {
                        crate::failure_words::failure_message(&string(failed, "message"), failed["process"]["stderr"].as_str(), runtime)
                    });
                    if kind == "temporary-rate-limit"
                        && ended_on.is_some_and(|said| crate::failure_words::same_sentence(&text, &said))
                    {
                        continue;
                    }
                    // One usage warning a run: the newest figure, where the first one stood (missionView, 2026-09-23).
                    let earlier = (kind == "temporary-rate-limit").then(|| items.iter_mut().find_map(|i| match i {
                        Item::Limit { kind, text } if kind == "temporary-rate-limit" => Some(text),
                        _ => None,
                    })).flatten();
                    if let Some(held) = earlier {
                        if !text.is_empty() {
                            *held = text;
                        }
                    } else if !text.is_empty() {
                        items.push(Item::Limit { kind, text });
                    }
                }
                "run.failed" => {
                    ended = true;
                    self.running = false;
                    self.failed = true;
                    finished = false;
                    carry |= carry_on_failure(p);
                    let message = string(p, "message");
                    // Said beside the host's own word on it (missionView.ts:4186-4197); the card stands under both.
                    if !message.trim().is_empty() {
                        // The failure card: the host's sentence and the runtime's own last word (failureMessage).
                        let runtime = self.metadata.as_ref().map(|m| m.runtime.as_str()).filter(|r| !r.is_empty());
                        let cwd = self.metadata.as_ref().and_then(|m| m.cwd.as_deref());
                        let stderr = p["process"]["stderr"].as_str();
                        let said = self.metadata.as_ref().and_then(|m| model_selection_failure(m, &message, stderr))
                            .unwrap_or_else(|| crate::failure_words::failure_message_in_cwd(&message, stderr, runtime, cwd));
                        if !crate::thread_view::error_already_shown(&items, &said) {
                            items.push(Item::Note { level: "error".into(), text: scrub(&said) });
                        }
                    }
                }
                // Fix 4: a later completion or restart clears an earlier completed/failed flag.
                "run.completed" | "run.cancelled" => {
                    ended = true;
                    carry = false;
                    finished = true;
                    if kind == "run.completed" {
                        self.context = crate::context_usage::Reading::from_usage(&p["usage"])
                            .or(self.context.take());
                    }
                    if kind == "run.cancelled" {
                        items.push(Item::Note {
                            level: String::new(),
                            text: "Stopped".into(),
                        });
                    }
                    self.running = false;
                    self.failed = false;
                }
                "run.started" => {
                    ended = false;
                    carry = false;
                    finished = false;
                    work_began = false;
                    self.running = true;
                    self.failed = false;
                }
                _ => {}
            }
        }
        if let Some(message) = &self.host_failure {
            // mission-store phaseFor: an event's terminal phase takes precedence, otherwise the host failure ends it.
            if RunEnd::latest(self.events.values()).is_none() {
                self.running = false;
                self.failed = true;
            }
            if self.failed && !crate::thread_view::error_already_shown(&items, message) {
                self.host_card = Some(message.clone());
                items.push(Item::Note { level: "error".into(), text: message.clone() });
            }
        }
        if carry
            && !self.running
            && !finished
            && let Some(m) = &self.metadata
        {
            let events: Vec<Value> = self.events.values().cloned().collect();
            let why = match crate::carry_on::carry_on_reason(&events) {
                Some(crate::carry_on::Reason::Provider) => "provider",
                Some(crate::carry_on::Reason::Process) => "process",
                _ => "plan",
            };
            items.push(Item::CarryOn {
                conversation_id: m.mission_id.clone(),
                from: m.runtime.clone(),
                why: why.into(),
            });
        }
        // Attach children in reverse order so nested helpers retain their own calls.
        for at in (0..items.len()).rev() {
            let parent = match &items[at] {
                Item::Tool { detail, .. } => detail.parent.clone(),
                _ => continue,
            };
            if parent.is_empty() {
                continue;
            }
            if let Some(to) = items.iter().position(
                |i| matches!(i, Item::Tool { detail, .. } if detail.id == parent && detail.helper),
            ) && to < at
            {
                let child = items.remove(at);
                if let Item::Tool { detail, .. } = &mut items[to] {
                    detail.children.insert(0, child);
                }
            }
        }
        // Orphaned parentItemId calls stay nowhere (missionView.ts:3281-3282).
        items
            .retain(|item| !matches!(item, Item::Tool { detail, .. } if !detail.parent.is_empty()));
        // buildThread puts WHAT before HOW, even when the plan arrived after a tool or reply.
        // Reorder only the projection; keep the person's prompt first and the ledger untouched.
        if let Some(at) = items.iter().position(|item| matches!(item, Item::Plan { .. })) {
            let plan = items.remove(at);
            let before_work = items.iter().position(|item| !matches!(item, Item::User(_) | Item::CheckFix { .. }))
                .unwrap_or(items.len());
            items.insert(before_work, plan);
        }
        fn qualify(item: &mut Item, mission: &str, finished: bool, stopped: bool) {
            match item {
                Item::Tool { detail, .. } => {
                    detail.finished = finished;
                    if !mission.is_empty() {
                        detail.id = format!("{mission}:{}", detail.id);
                    }
                    for child in &mut detail.children {
                        qualify(child, mission, finished, stopped);
                    }
                }
                Item::Plan {
                    id,
                    finished: ended,
                    stopped: short,
                    ..
                } => {
                    *ended = finished;
                    *short = finished && stopped;
                    if !mission.is_empty() {
                        *id = format!("{mission}:{id}");
                    }
                }
                Item::Thought { id, .. } if !mission.is_empty() => {
                    *id = format!("{mission}:{id}");
                }
                _ => {}
            }
        }
        // Without any work there is no fold to hold the runtime's remarks.
        // Promote them only once the turn ends; while it runs the live line stands for it.
        if !self.running && !items.iter().any(|i| matches!(i, Item::Tool { .. } | Item::Thought { .. })) {
            for (at, e) in self.events.iter().filter(|(_, e)| e["type"] == "adapter.diagnostic") {
                let code = string(&e["payload"], "code");
                // A provider's JSON is said as a sentence, as it is where it stands in the turn (buildThread).
                let runtime = string(e, "sourceAdapter");
                let raw = string(&e["payload"], "message");
                let text = scrub(&self.metadata.as_ref().filter(|_| self.failed).and_then(|m| model_selection_failure(m, &raw, None))
                    .unwrap_or_else(|| crate::provider_error::provider_error_sentence(&raw, Some(runtime.as_str()).filter(|r| !r.is_empty()))));
                // Decided where it stands in the turn, above: never promoted as it was.
                if retrying_note(&attempt_ends, last_reply_or_tool, *at, &code, &string(&e["payload"], "message")).is_some() {
                    continue;
                }
                // A compaction is placed where it stands, said once by noticeKey (missionView.ts:3900-3906); a
                // repeat it dropped is never promoted here.
                if code.starts_with("host.") || crate::activity_trace::kept_for_the_record(&code) || code.ends_with(".context_compacted")
                    || text.is_empty() || crate::setup_notes::is_setup_note(&text) { continue; }
                if !items.iter().any(|i| matches!(i, Item::Note { text: held, .. } | Item::Limit { text: held, .. } if crate::failure_words::same_sentence(held, &text))) {
                    items.push(Item::Note { level: string(&e["payload"], "level"), text });
                }
            }
        }
        let mission = self
            .metadata
            .as_ref()
            .map(|m| m.mission_id.as_str())
            .unwrap_or("");
        let phase = if self.running {
            "interrupted"
        } else if self.failed {
            "failed"
        } else if self
            .events
            .values()
            .rev()
            .find(|e| {
                matches!(
                    e["type"].as_str(),
                    Some("run.completed" | "run.failed" | "run.cancelled")
                )
            })
            .is_some_and(|e| e["type"] == "run.cancelled")
        {
            "cancelled"
        } else {
            "completed"
        };
        // A plan left unticked says so in amber only when its run stopped short (ThreadItems.tsx, 0.368).
        let stopped = matches!(phase, "failed" | "cancelled");
        for item in &mut items {
            qualify(item, mission, !self.running, stopped);
        }
        if !self.running && self.events.values().any(|e| e["type"] == "run.completed")
            && !items.iter().any(|i| matches!(i, Item::Assistant { text, .. } if !crate::peer_share::strip_share_blocks(text).trim().is_empty()) || matches!(i, Item::Tool { .. } | Item::Plan { .. } | Item::Thought { .. }))
            && !self.peer_links.iter().any(|p| p.direction == "posted")
            && !self.events.values().any(|e| string(&e["payload"], "code").ends_with(".context_compacted"))
        {
            items.push(Item::Note { level: "warning".into(), text: "This turn ended without a reply: the runtime finished and wrote nothing back. Nothing was changed. Sending it again usually works.".into() });
        }
        if let Some(ec) = &self.edit_check
            && let Some(outcome) = ec
                .get("outcome")
                .and_then(Value::as_str)
                .and_then(crate::edit_check::EditCheckOutcome::parse)
        {
            let new_lines = ec
                .get("newLines")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            items.push(Item::EditCheck {
                mission_id: mission.to_owned(),
                command: string(ec, "command"),
                outcome,
                new_lines,
                unchanged: ec.get("unchanged").and_then(Value::as_bool).unwrap_or(false),
                first: ec.get("first").and_then(Value::as_bool).unwrap_or(false),
                fix: self
                    .metadata
                    .as_ref()
                    .and_then(|m| m.check_fix.as_ref().map(|cf| cf.fix)),
            });
        }
        self.recovery =
            crate::recovery::offer(phase, &self.checkpoints, usize::from(self.error.is_some()) + self.issues.len());
        self.signal_rail.take();
        self.cost = crate::relay::mission_cost_from_borrowed_events(self.events.values());
        self.refresh_live();
        if self.trimmed {
            // missionView buildThread: the notice heads the turn's items, which draw below its prompt.
            let at = usize::from(matches!(items.first(), Some(Item::User(_) | Item::CheckFix { .. })));
            items.insert(at, Item::Note { level: "info".into(), text: TRIMMED_TURN_LINE.into() });
        }
        if items.iter().any(|i| matches!(i, Item::Tool { .. } | Item::Thought { .. })) {
            let mut trace = crate::activity_trace::activity_trace_from(&items, self.events.values(), crate::activity_trace::outcome_from(self.events.values(), self.running), self.metadata.as_ref().and_then(|m| match m.sandbox.as_str() { "read-only" => Some(false), "workspace-write" | "full-access" => Some(true), _ => None }), None, self.trimmed);
            trace.notices.retain(|n| !items.iter().any(|i| matches!(i, Item::Note { text, .. } if crate::failure_words::same_sentence(text, &n.message))));
            items.push(Item::Trace(trace));
        }
        items.extend(receipts);
        self.items = items;
        self.named_files.take();
        if self.running && let Some((sequence, id)) = reply_tail
            && let Some(row) = self.items.iter().position(|item| matches!(item,
                Item::Assistant { item_id, r#final: false, .. } if *item_id == id))
        {
            let raw = self.events[&sequence]["payload"]["text"].as_str().unwrap_or_default();
            let plain_units = (!raw.trim().is_empty() && !raw.contains('<')
                && !crate::secrets::display_scrub_may_match(raw)).then(|| {
                let (visible, units) = capped(raw, MAX_ASSISTANT);
                (visible.len() == raw.len()).then_some(units)
            }).flatten();
            self.reply_tail = Some(ReplyTail { sequence, row, plain_units });
        }
        None
    }
}

/// Older records without a limit kind used this event as their only record of a plan stopping.
fn legacy_limit_ends_run(payload: &Value) -> bool {
    payload["kind"].is_null()
}

fn carry_on_failure(payload: &Value) -> bool {
    let detail = ["detail", "message", "reason", "error"]
        .iter()
        .filter_map(|key| payload.get(key))
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    detail.contains("limit") || detail.contains("provider")
}

// Standalone snapshot API; the window uses Session to keep its byte offsets.
// A turn read whole keeps what mission-store's reader keeps: the records before the first bad one (`read_ledger`).
// The live `Tail` a Session follows is not this reader: there a half-written last line is the record still arriving.
pub fn read_transcript(path: impl AsRef<Path>) -> Transcript {
    let mut transcript = Transcript::default();
    match read_ledger(path.as_ref()) {
        Ok(read) => {
            // First what was wrong with it: whether the turn may be resumed is worked out as its records are applied.
            transcript.issues = read.issues;
            transcript.apply(read.records.into_iter().filter_map(decode_value).collect());
        }
        Err(error) => transcript.error = Some(error.kind()),
    }
    transcript
}

/// mission-store's `MAX_LEDGER_BYTES`: a ledger longer than this is not read at all (`file-too-large`).
pub const MAX_LEDGER_BYTES: u64 = 64 * 1024 * 1024;
/// mission-store's `MAX_RECORD_BYTES`: a longer record is not kept, and nothing after it is.
pub const MAX_RECORD_BYTES: usize = 512 * 1024;
/// Every record a mission ledger may hold after its header (mission-store's reader); any other type is a bad record.
const BODY_RECORDS: [&str; 6] =
    ["mission.event", "mission.host_failure", "mission.checkpoint", "mission.peer", "mission.edit_check", "mission.approval"];

/// What was wrong with a ledger read whole (mission-store's `MissionLedgerIssueCode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Issue {
    /// The last line had no end: it was being written, or the write was cut off.
    TruncatedTail,
    /// A header or record that is not a ledger's, and everything after it.
    InvalidRecord,
    /// A header whose schemaVersion this reader does not support.
    UnsupportedSchema,
    /// Past `MAX_LEDGER_BYTES`, so not read.
    FileTooLarge,
}

impl Issue {
    pub fn code(self) -> &'static str {
        match self {
            Issue::TruncatedTail => "truncated-tail",
            Issue::InvalidRecord => "invalid-record",
            Issue::UnsupportedSchema => "unsupported-schema",
            Issue::FileTooLarge => "file-too-large",
        }
    }
}

/// A ledger read whole, as mission-store's reader recovers it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recovered {
    /// The header and every record up to the first bad one, as written; empty when `unreadable`.
    pub records: Vec<Record>,
    pub issues: Vec<Issue>,
    /// No conversation at all: the header could not be read, or the file is too large to read.
    pub unreadable: bool,
}

/// Reads a whole ledger file, keeping exactly the prefix before its first bad record (`recover`).
pub fn read_ledger(path: &Path) -> io::Result<Recovered> {
    let file = OpenOptions::new().read(true).open(path)?;
    if file.metadata()?.len() > MAX_LEDGER_BYTES {
        return Ok(Recovered { records: Vec::new(), issues: vec![Issue::FileTooLarge], unreadable: true });
    }
    let mut bytes = Vec::new();
    file.take(MAX_LEDGER_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_LEDGER_BYTES {
        return Ok(Recovered { records: Vec::new(), issues: vec![Issue::FileTooLarge], unreadable: true });
    }
    Ok(recover(&bytes))
}

/// One read of a settled writer: do not hand off a recovered prefix or a terminal receipt for another run.
pub(crate) struct SettledHandoff {
    pub metadata: Value,
    pub events: Vec<Value>,
    pub checkpoints: usize,
}

pub(crate) fn read_ledger_for_handoff_start(path: &Path, mission: &str) -> Option<Value> {
    let records = head(path).ok()?;
    let record = records.first()?;
    (metadata(record)?.mission_id == mission)
        .then(|| record["metadata"].clone())
}

pub(crate) fn read_settled_handoff(path: &Path, mission: &str) -> io::Result<SettledHandoff> {
    let invalid = || io::Error::other("The handoff needs a whole ledger and the settled run's own terminal receipt.");
    let recovered = read_ledger(path)?;
    if recovered.unreadable || !recovered.issues.is_empty() {
        return Err(invalid());
    }
    let metadata = recovered.records.first().ok_or_else(invalid)?["metadata"].clone();
    if metadata["missionId"].as_str() != Some(mission) {
        return Err(invalid());
    }
    let expected_run = metadata["runId"].as_str().filter(|id| safe_id(id)).ok_or_else(invalid)?;
    let mut checkpoints = 0;
    let mut events = Vec::new();
    let mut sequence = 0;
    for record in recovered.records.into_iter().skip(1) {
        if record["recordType"] == "mission.checkpoint" {
            checkpoints += 1;
        } else if record["recordType"] == "mission.event" {
            let event = decode_value(record).and_then(|mut record| record.as_object_mut()?.remove("event"))
                .ok_or_else(invalid)?;
            let next = event["sequence"].as_u64().filter(|&n| n > sequence).ok_or_else(invalid)?;
            if event["missionId"].as_str() != Some(mission) || event["runId"].as_str() != Some(expected_run) {
                return Err(invalid());
            }
            sequence = next;
            events.push(event);
        }
    }
    if RunEnd::latest(events.iter()).is_none() {
        return Err(invalid());
    }
    Ok(SettledHandoff { metadata, events, checkpoints })
}

/// mission-store's `readLedgerFile`: a last line with no end is dropped (`truncated-tail`); the header must be the
/// first line, a `mission.created` at `ledgerSequence` 1 (or with no numbering at all); after it each record must parse, share the header's schema
/// version, be a ledger record type and carry the next `ledgerSequence`. The first that does not is `invalid-record`,
/// and it and every line after it are not kept, however good they look.
pub fn recover(bytes: &[u8]) -> Recovered {
    let mut issues = Vec::new();
    let mut lines: Vec<&[u8]> = bytes.split(|b| *b == b'\n').collect();
    // Split leaves what follows the last newline: empty for a whole file, the unfinished record otherwise.
    if lines.pop().is_some_and(|last| !last.is_empty()) {
        issues.push(Issue::TruncatedTail);
    }
    let unreadable = |mut issues: Vec<Issue>| {
        issues.push(Issue::InvalidRecord);
        Recovered { records: Vec::new(), issues, unreadable: true }
    };
    let Some((first, body)) = lines.split_first() else { return unreadable(issues) };
    // Every ledger a writer made numbers its records; one with no number at all was made by hand (a test's), and is
    // held to every rule but the numbering.
    let header = match recovery_header(first) {
        Ok(header) => header,
        Err(Issue::InvalidRecord) => return unreadable(issues),
        Err(issue) => {
            issues.push(issue);
            return Recovered { records: Vec::new(), issues, unreadable: true };
        }
    };
    let mut recovery = Recovery::new(&header);
    let mut records = vec![header];
    for line in body {
        let Some(record) = recovery.body(line) else {
            issues.push(Issue::InvalidRecord);
            break;
        };
        records.push(record);
    }
    Recovered { records, issues, unreadable: false }
}

fn recovery_header(line: &[u8]) -> Result<Record, Issue> {
    let header = serde_json::from_slice::<Value>(line).map_err(|_| Issue::InvalidRecord)?;
    if header["schemaVersion"].as_u64().is_some_and(|ver| !(1..=28).contains(&ver)) {
        return Err(Issue::UnsupportedSchema);
    }
    if (header.get("ledgerSequence").is_none() || header["ledgerSequence"].as_u64() == Some(1))
        && decode_value(header.clone()).is_some_and(|r| metadata(&r).is_some())
    {
        Ok(header)
    } else {
        Err(Issue::InvalidRecord)
    }
}

struct Recovery {
    version: Value,
    numbered: bool,
    mission: Value,
    expected: u64,
    checkpoints: u64,
    last_event: u64,
}

impl Recovery {
    fn new(header: &Record) -> Self {
        Self {
            version: header["schemaVersion"].clone(),
            numbered: header.get("ledgerSequence").is_some(),
            mission: header["metadata"].clone(),
            expected: 2,
            checkpoints: 0,
            last_event: 0,
        }
    }

    fn body(&mut self, line: &[u8]) -> Option<Record> {
        let record = (line.len() <= MAX_RECORD_BYTES).then(|| serde_json::from_slice::<Value>(line).ok()).flatten().filter(|r| {
            r.is_object()
                && r["schemaVersion"] == self.version
                && (!self.numbered || r["ledgerSequence"].as_u64() == Some(self.expected))
                && r["recordType"].as_str().is_some_and(|t| BODY_RECORDS.contains(&t))
                && (r["recordType"] != "mission.peer" || (self.version.as_u64().unwrap_or(0) >= 5 && decode_value(r.clone()).is_some()))
                && (r["recordType"] != "mission.host_failure" || host_failure(r).is_some())
                && (r["recordType"] != "mission.checkpoint"
                    || crate::checkpoint_reader::checkpoint_record_fits(r, &self.mission, self.checkpoints, self.last_event))
        })?;
        if record["recordType"] == "mission.checkpoint" {
            self.checkpoints += 1;
        } else if let Some(sequence) = record["event"]["sequence"].as_u64() {
            self.last_event = self.last_event.max(sequence);
        }
        self.expected += 1;
        Some(record)
    }
}

fn head_with_offset(path: &Path) -> io::Result<(Vec<Record>, u64, Lines)> {
    let mut file = OpenOptions::new().read(true).open(path)?.take(HEAD);
    let mut lines = Lines::default();
    let mut records = Vec::new();
    let mut read_bytes = 0u64;
    let mut bytes = [0; 8192];
    loop {
        let n = file.read(&mut bytes)?;
        if n == 0 {
            break;
        }
        read_bytes += n as u64;
        lines.feed(&bytes[..n], &mut records);
        if records.iter().any(|r| metadata(r).is_some()) {
            break;
        }
    }
    Ok((records, read_bytes, lines))
}

fn head(path: &Path) -> io::Result<Vec<Record>> {
    head_with_offset(path).map(|(records, _, _)| records)
}

/// Read just the mission's creation metadata from the ledger head without scanning all events.
pub fn read_metadata(path: &Path) -> Option<Metadata> {
    head(path).ok()?.iter().find_map(metadata)
}

// Fix 4: start reading tail bytes after `after` so a file already read in full by head() is never re-read.
fn end_after(path: &Path, after: u64, mut lines: Lines) -> io::Result<Vec<Record>> {
    let mut file = OpenOptions::new().read(true).open(path)?;
    let len = file.metadata()?.len();
    if len <= after {
        return Ok(Vec::new());
    }
    let start = len.saturating_sub(TAIL).max(after);
    if start > after {
        lines = Lines::default();
        file.seek(SeekFrom::Start(start - 1))?;
        let mut byte = [0];
        file.read_exact(&mut byte)?;
        lines.skipping = byte[0] != b'\n';
    }
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.take(TAIL).read_to_end(&mut bytes)?;
    let mut records = Vec::new();
    lines.feed(&bytes, &mut records);
    Ok(records)
}

fn fresh(modified: Option<SystemTime>, now: SystemTime) -> bool {
    modified.is_some_and(|m| now.duration_since(m).unwrap_or_default() < ACTIVE_WINDOW)
}

/// A conversation's title from what was sent (App.tsx `missionTitle`): what the person typed, not the attachment note
/// in front of it; its first line; a line that is only a path titled by its file; and NOT cut here, since the column
/// does the cutting (the-flat-sidebar-is-written-down).
pub fn mission_title(prompt: &str) -> String {
    let (text, _) = crate::attachments::split_attachments(prompt);
    let trimmed = text.trim().split('\n').next().unwrap_or_default().to_owned();
    crate::path_title::path_only_title(&trimmed).unwrap_or(trimmed)
}

/// The persisted-history title, shared by the cached and direct readers. An
/// older attachment-only record has no typed title (Electron App.tsx:794–814,
/// 8311); do not replace the empty result with the attachment name or preamble.
/// Preserve Native's existing fallback when there is no recorded prompt at all.
pub(crate) fn stored_mission_title(prompt: &str) -> String {
    if prompt.trim().is_empty() { "Untitled".into() } else { mission_title(prompt) }
}

// Convenience API when an unreadable directory need not be distinguished from an empty one.
#[cfg(any(test, feature = "test-hooks"))]
pub fn list_recent(dir: impl AsRef<Path>, limit: usize) -> Vec<Summary> {
    try_list_recent(dir.as_ref(), limit).unwrap_or_default()
}

/// How many checkpoints a record holds (`mission.checkpoints.length`), from however much of it was read: they are
/// numbered from one with none left out (`checkpoint_reader::checkpoint_record_fits`), so the newest says how many.
pub(crate) fn checkpoints_in(records: &[Record]) -> usize {
    records.iter().filter(|r| r["recordType"] == "mission.checkpoint")
        .filter_map(|r| r["checkpoint"]["epoch"].as_u64()).max().unwrap_or(0) as usize
}

pub fn try_list_recent(dir: &Path, limit: usize) -> io::Result<Vec<Summary>> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(dir)? {
        let Ok(entry) = entry else { continue };
        if !entry.file_type().is_ok_and(|t| t.is_file())
            || entry.path().extension().is_none_or(|e| e != "jsonl")
        {
            continue;
        }
        let path = entry.path();
        let Some(id) = path.file_stem().and_then(|v| v.to_str()) else {
            continue;
        };
        if !safe_id(id) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        paths.push((
            meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            path,
            meta.len(),
        ));
    }
    paths.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));

    // The `limit` newest files on disk, as the history cache picks them (`history_cache::read_history_at`), so the list and
    // the cache always agree. Electron reads every file to its cap and sorts by lastUpdatedAt; the two differ only for a
    // file whose time on disk is older than its last record (one copied in with its old time), since every update appends.
    let mut summaries = Vec::new();
    for (modified, path, len) in paths {
        if summaries.len() == limit {
            break;
        }
        let Ok((mut records, read_bytes, lines)) = head_with_offset(&path) else {
            continue;
        };
        let Some((header, m)) = records.iter().find_map(|record| metadata(record).map(|m| (record, m))) else {
            continue;
        };
        let window_send_id = window_send_id(header);
        if m.side || m.started_by_kind.as_deref() == Some("scout") {
            continue;
        }
        // Fix 4: at most HEAD + TAIL bytes; skip end_after entirely when head_with_offset already read the whole file.
        if read_bytes < len
            && let Ok(tail) = end_after(&path, read_bytes, lines)
        {
            records.extend(tail);
        }
        // Fix 4: replay run lifecycle events in sequence order so a later run.started clears earlier completed/failed state.
        let mut events = BTreeMap::new();
        let mut peer_links = Vec::new();
        for record in &records {
            if let Some(link) = parse_peer_link(record)
                && !peer_links
                    .iter()
                    .any(|p: &PeerLink| p.direction == link.direction && p.message_id == link.message_id)
            {
                peer_links.push(link);
            }
            if let Some(event) = record.get("event")
                && let Some(seq) = event.get("sequence").and_then(Value::as_u64)
            {
                events.insert(seq, event);
            }
        }
        let cost = crate::relay::mission_cost_from_events(
            &events.values().copied().cloned().collect::<Vec<_>>(),
        );
        let checkpoints = checkpoints_in(&records);
        let mut running = true;
        let mut failed = false;
        let mut cancelled = false;
        for event in events.values() {
            match event.get("type").and_then(Value::as_str) {
                Some("run.started") => {
                    running = true;
                    failed = false;
                    cancelled = false;
                }
                Some("route.limit_detected") if legacy_limit_ends_run(&event["payload"]) => {
                    running = false;
                }
                Some("run.failed") => {
                    running = false;
                    failed = true;
                    cancelled = false;
                }
                Some(kind @ ("run.completed" | "run.cancelled")) => {
                    running = false;
                    failed = false;
                    cancelled = kind == "run.cancelled";
                }
                _ => {}
            }
        }
        let host = records.iter().rev().find_map(host_failure);
        let updated = last_activity_at(&m.created_at, events.values().copied());
        let updated = if let Some((_, when)) = host { latest_moment(&updated, Some(when)) } else { updated };
        let title = stored_mission_title(&m.prompt);
        let run_end = RunEnd::with_host_failure(RunEnd::latest(events.values().copied()), host.map(|(message, _)| message));
        if host.is_some() && matches!(run_end, Some(RunEnd::Failed { .. })) {
            running = false;
            failed = true;
            cancelled = false;
        }
        let ordered_events = events.values().copied().cloned().collect::<Vec<_>>();
        let waiting_question = if run_end == Some(RunEnd::Completed) {
            crate::needs_you::open_question(&ordered_events)
        } else { None };
        summaries.push(Summary {
            reported_model: crate::model_alias::reported_model(&ordered_events, &m.model),
            parent: m.parent,
            words: m.prompt,
            mission_id: m.mission_id,
            window_send_id,
            title,
            runtime: m.runtime,
            model: m.model,
            workspace_id: m.workspace_id,
            mode: m.mode,
            effort: m.effort,
            created_at: m.created_at,
            running: running && fresh(Some(modified), SystemTime::now()),
            failed,
            run_end,
            waiting_question,
            checkpoints,
            integrity_issues: false,
            cancelled,
            updated,
            started_by_kind: m.started_by_kind,
            started_by_hop: m.started_by_hop,
            started_by_routine: m.started_by_routine,
            started_by_step: m.started_by_step,
            relay: m.relay,
            cost,
            peer_links,
            continues_reason: m.continues_reason,
            edited: m.edited,
        });
    }
    summaries.sort_by(|a, b| b.updated.cmp(&a.updated));
    summaries.truncate(limit);
    Ok(summaries)
}

struct Reader {
    id: String,
    tail: Tail,
    transcript: Transcript,
    drained: bool,
    edits: Option<Vec<crate::changes::File>>,
}

/// Only the newest run's recorded facts. The conversation's aggregate
/// cost is not evidence of what this one run spent.
#[derive(Clone,Debug,Default,PartialEq)]
pub struct TipReceiptFacts {
    pub events: usize,
    pub truncated: bool,
    pub cost: Option<crate::benchmark::RunCost>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub started_label: Option<String>,
    pub started_at: String,
    pub started_label_minute: i64,
    pub live: Option<crate::thread_view::LiveLine>,
    pub recovery: Option<crate::recovery::Offer>,
    /// Local time of the same checkpoint the recovery offer names, not the turn start.
    pub recovery_checkpoint_label: Option<String>,
    pub context: Option<crate::context_usage::Reading>,
    pub items: Vec<Item>,
    pub timings: Vec<crate::time_marker::TurnTiming>,
    pub peer_links: Vec<(String, PeerLink)>,
    pub peer_link_index: Option<HashMap<String, Vec<usize>>>,
    pub turn_metas: Vec<Metadata>,
    pub person_turn_indices: Option<Vec<usize>>,
    pub turn_edits: BTreeMap<String, Option<Vec<crate::changes::File>>>,
    pub cost: Option<crate::benchmark::RunCost>,
    pub tip: String,
    pub tip_receipt: Option<TipReceiptFacts>,
    /// The latest turn's own question, before folding or combining the thread. Outer None
    /// means there is no projected ledger tip (for example a synthetic or legacy transcript).
    pub tip_decision: Option<Option<crate::protocol_tags::DecisionRequest>>,
    pub running: bool,
    pub failed: bool,
    /// What the host said ended the tip (Thread.tsx `error`): the words of the note drawn as "The run could not continue".
    pub host_card: Option<String>,
    pub run_end: Option<RunEnd>,
    /// The agent rejected the latest turn's chosen model.
    pub model_selection_failure: Option<String>,
    /// The tip went quiet or lost its engine before recording an ending.
    pub interrupted: bool,
    /// The tip's record holds only its failure and the host's notes (`thread_view::runtime_never_started`).
    pub never_started: bool,
    /// The running tip's newest note whose code says the provider is turning requests away, as the thread says it.
    pub busy_note: Option<String>,
    /// The tip failed on its provider's side (`failure_words::offers_continue`): its card offers Continue.
    pub busy_continue: bool,
    /// The tip failed on its model's limit or on a down free model (`failure_words::offers_next_model`): its card offers the next free model.
    pub next_model: bool,
    /// The tip failed because its free model's provider is down (`failure_words::offers_next_model_down`).
    pub next_model_down: bool,
    /// The tip failed signed out (`failure_words::offers_sign_in`): its card offers its runtime's sign-in.
    pub sign_in: bool,
    /// Part of the tip's record could not be read: the same fact the inspector counts as an integrity issue.
    pub damaged: bool,
}

pub enum SnapshotUpdate {
    Full(Box<Snapshot>),
    Words(ReplyWords),
    Unchanged,
}

impl From<Snapshot> for SnapshotUpdate {
    fn from(snapshot: Snapshot) -> Self {
        Self::Full(Box::new(snapshot))
    }
}

pub struct ReplyWords {
    row: usize,
    edit: ReplyEdit,
    events: usize,
}

impl ReplyWords {
    /// Whether these rows still have the reply the words are for.
    pub fn fits(&self, items: &[Item]) -> bool {
        matches!(items.get(self.row), Some(Item::Assistant { .. }))
    }

    pub fn apply_to_items(&self, items: &mut [Item]) {
        let Item::Assistant { text, .. } = &mut items[self.row] else { unreachable!() };
        match &self.edit {
            ReplyEdit::Append(suffix) => text.push_str(suffix),
            ReplyEdit::Replace { text: words, .. } => text.clone_from(words),
        }
    }

    pub fn apply_to(&self, snapshot: &mut Snapshot) {
        self.apply_to_items(&mut snapshot.items);
        if let Some(receipt) = &mut snapshot.tip_receipt {
            receipt.events = self.events;
        }
    }

    pub fn added_words(&self) -> bool {
        match &self.edit {
            ReplyEdit::Append(suffix) => !suffix.is_empty(),
            ReplyEdit::Replace { added_words, .. } => *added_words,
        }
    }
}

enum PollChange {
    Full,
    Words(ReplyWords),
    Unchanged,
}

impl Snapshot {
    pub fn person_turns(&self) -> std::borrow::Cow<'_, [usize]> {
        match &self.person_turn_indices {
            Some(indices) => std::borrow::Cow::Borrowed(indices),
            None => std::borrow::Cow::Owned(person_turn_indices(&self.turn_metas)),
        }
    }

    /// Whether `next` differs from this only by more words of the reply still arriving, `shown` being the items on
    /// screen for this one: every other item, and every other fact but the tip's own receipt, is the same. The reply has
    /// words to show before and after, so where the steps around it are folded cannot have moved either.
    pub fn only_words_arrived(&self, shown: &[Item], next: &Snapshot) -> bool {
        // Named one by one, so a new fact has to be given its place here before this builds.
        let Snapshot {
            started_label, started_at, started_label_minute, live, recovery, recovery_checkpoint_label, context, items,
            timings, peer_links, peer_link_index, turn_metas, person_turn_indices: _, turn_edits, cost, tip, tip_receipt: _, tip_decision, running,
            failed, host_card, run_end, interrupted, never_started, busy_note, busy_continue, next_model, next_model_down,
            model_selection_failure, sign_in, damaged,
        } = next;
        if !self.running || !running || shown.len() != items.len()
            || self.started_label != *started_label || self.started_at != *started_at
            || self.started_label_minute != *started_label_minute || self.live != *live || self.recovery != *recovery
            || self.recovery_checkpoint_label != *recovery_checkpoint_label || self.context != *context
            || self.timings != *timings || self.peer_links != *peer_links || self.peer_link_index != *peer_link_index
            || self.turn_metas != *turn_metas || self.turn_edits != *turn_edits || self.cost != *cost || self.tip != *tip
            || self.tip_decision != *tip_decision || self.failed != *failed || self.host_card != *host_card
            || self.run_end != *run_end || self.model_selection_failure != *model_selection_failure
            || self.interrupted != *interrupted || self.never_started != *never_started
            || self.busy_note != *busy_note || self.busy_continue != *busy_continue || self.next_model != *next_model
            || self.next_model_down != *next_model_down || self.sign_in != *sign_in || self.damaged != *damaged
        {
            return false;
        }
        let mut other = shown.iter().zip(items).filter(|(was, now)| was != now);
        let Some((Item::Assistant { item_id: was_id, text: was, r#final: false },
            Item::Assistant { item_id: now_id, text: now, r#final: false })) = other.next() else { return false };
        let said = |text: &str| !crate::protocol_tags::shown_text_shared(text).trim().is_empty();
        other.next().is_none() && was_id == now_id && now.starts_with(was.as_str()) && said(was) && said(now)
    }

    /// App.tsx:10720–10724 (3f8b2e0b2): the marker labels the restored
    /// run, while the elapsed conversation clock still begins at the origin.
    pub fn started_marker_at(&self) -> &str {
        match self.turn_metas.last() {
            Some(m) if m.mission_id == self.tip => &m.created_at,
            // Older synthetic and single-record views already supply an instant.
            _ if self.tip.is_empty() || self.turn_metas.is_empty() => &self.started_at,
            _ => "",
        }
    }

    /// Thread.tsx:1404 uses conversationTurns (missionView.ts:5319–5343):
    /// a mid-turn handoff replaces the timed record, not the place where
    /// the person's turn starts. Keep the individual run clocks for receipts.
    pub fn thread_time_markers(&self) -> Vec<crate::time_marker::ThreadMarker> {
        let mut head = None;
        let turns = self.timings.iter().enumerate().filter_map(|(i, timing)| {
            let before = *head.get_or_insert(timing.before_item);
            let continues_inside_turn = self.timings.get(i + 1)
                .and_then(|next| next.before_item.checked_sub(1))
                .and_then(|at| self.items.get(at))
                .is_some_and(|item| matches!(item, Item::Handoff { .. }));
            if continues_inside_turn {
                None
            } else {
                head = None;
                Some((before, timing))
            }
        });
        crate::time_marker::thread_markers_for(turns)
    }

    /// Index the assembled projection, without cloning link text or changing event order.
    pub fn index_peer_links(&mut self) {
        let mut by_mission = HashMap::<String, Vec<usize>>::new();
        for (i, (mission, _)) in self.peer_links.iter().enumerate() {
            if let Some(indices) = by_mission.get_mut(mission) {
                indices.push(i);
            } else {
                by_mission.insert(mission.clone(), vec![i]);
            }
        }
        self.peer_link_index = Some(by_mission);
    }
}

pub fn person_turn_indices(metas: &[Metadata]) -> Vec<usize> {
    metas.iter().enumerate().filter_map(|(index, meta)| is_person_turn(meta).then_some(index)).collect()
}

fn is_person_turn(meta: &Metadata) -> bool {
    #[cfg(test)]
    PERSON_TURN_INDEX_VISITS.set(PERSON_TURN_INDEX_VISITS.get() + 1);
    crate::conversation_turns::fix_of_turn(meta).is_none()
}


/// Electron missionView.ts:3110–3122,4434–4443 uses the last message *the provider*
/// marked final in the current mission. The transcript marks additional messages
/// final for drawing (for example when a tool begins); those are not provider finals.
fn decision_from_record(turn: &Transcript) -> Option<crate::protocol_tags::DecisionRequest> {
    // Transcript::hold has already joined each item's deltas, carrying the
    // last fragment's provider flag and keeping its first place in the turn.
    let events = turn.events.values();
    let end = events.rev().find(|event| event["type"] == "message.delta" && event["payload"]["final"] == true)?;
    let id = end["payload"]["itemId"].as_str()?;
    let last = turn.items.iter().find_map(|item| match item {
        Item::Assistant { item_id, text, .. } if item_id == id => Some(text.as_str()),
        _ => None,
    })?;
    crate::protocol_tags::parse_decision(last)
}

/// Boundary of the assembled *non-tip* turns. The tip may replace the last
/// metadata row (a stitched handoff), so restore its old value as well as the
/// lengths. The settled vectors themselves stay in Session::last; appending a
/// record truncates just the old tip and reuses their allocation and contents.
#[derive(Default)]
struct ProjectionBoundary {
    items: usize,
    timings: usize,
    metas: usize,
    last_meta: Option<Metadata>,
    person_turns: usize,
    last_is_person: bool,
    links: usize,
    context: Option<crate::context_usage::Reading>,
    cost: Option<crate::benchmark::RunCost>,
}
impl ProjectionBoundary {
    fn capture(snapshot: &Snapshot) -> Self {
        Self {
            items: snapshot.items.len(), timings: snapshot.timings.len(),
            metas: snapshot.turn_metas.len(), last_meta: snapshot.turn_metas.last().cloned(),
            person_turns: snapshot.person_turn_indices.as_ref().map_or(0, Vec::len),
            last_is_person: snapshot.person_turn_indices.as_ref().and_then(|indices| indices.last().copied())
                == snapshot.turn_metas.len().checked_sub(1) && !snapshot.turn_metas.is_empty(),
            links: snapshot.peer_links.len(), context: snapshot.context.clone(), cost: snapshot.cost.clone(),
        }
    }
    fn restore(&self, snapshot: &mut Snapshot) {
        snapshot.items.truncate(self.items);
        snapshot.timings.truncate(self.timings);
        snapshot.turn_metas.truncate(self.metas);
        if let (Some(last), Some(old)) = (snapshot.turn_metas.last_mut(), &self.last_meta) {
            *last = old.clone();
        }
        if self.metas == 0 {
            snapshot.person_turn_indices = None;
        } else if let Some(indices) = &mut snapshot.person_turn_indices {
            indices.truncate(self.person_turns - usize::from(self.last_is_person));
            if self.last_is_person {
                indices.push(self.metas - 1);
            }
        }
        snapshot.peer_links.truncate(self.links);
        if let Some(index) = &mut snapshot.peer_link_index {
            index.remove(&snapshot.tip);
        }
        snapshot.turn_edits.remove(&snapshot.tip);
        snapshot.context.clone_from(&self.context);
        snapshot.cost.clone_from(&self.cost);
    }
}

#[derive(Default)]
struct ProjectionPrefix {
    len: usize,
    boundary: ProjectionBoundary,
    // These are the inputs to the next turn, never the tip's own contributions.
    by_id: HashMap<String, Metadata>,
    carried: Vec<PlanStep>,
    said: HashSet<String>,
}

/// An immutable receipt for checking a Session's files while the Session
/// itself stays with the drawn conversation. This holds only identities and
/// timestamps; no transcript, projection, header reader, or ledger handles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiskProbe {
    anchor: String,
    folder: Option<String>,
    files: Vec<(PathBuf, Option<FileStamp>)>,
    folders: Vec<PathBuf>,
    folders_seen: Vec<Option<SystemTime>>,
    scan_began: Option<SystemTime>,
}

fn file_changed_on_disk(path: &Path, seen: Option<&FileStamp>) -> bool {
    match fs::metadata(path) {
        Ok(meta) => seen.is_none_or(|old| *old != FileStamp::of(&meta)),
        // An unreadable stamp asks the existing Session to try reading
        // again; it never says that the conversation or its items are gone.
        Err(_) => true,
    }
}

fn folders_unchanged_at<P: AsRef<Path>>(folders: &[P], seen: &[Option<SystemTime>], began: SystemTime) -> bool {
    folders.len() == seen.len()
        && folders.iter().zip(seen).all(|(dir, seen)| {
            let now = fs::metadata(dir).and_then(|m| m.modified()).ok();
            now == *seen
                && seen.is_none_or(|at| {
                    let whole = at.duration_since(SystemTime::UNIX_EPOCH).is_ok_and(|d| d.subsec_nanos() == 0);
                    let granule = if whole { Duration::from_secs(2) } else { Duration::from_millis(100) };
                    began.duration_since(at).is_ok_and(|after| after >= granule)
                })
        })
}

impl DiskProbe {
    /// The same metadata check as Session::changed_on_disk, suitable for
    /// a worker. A definite change requests the Session's normal poll.
    pub fn changed_on_disk(&self) -> bool {
        self.files.iter().any(|(path, stamp)| file_changed_on_disk(path, stamp.as_ref()))
            || self.scan_began.is_some_and(|began| !folders_unchanged_at(&self.folders, &self.folders_seen, began))
    }
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    static INSPECTOR_INPUT_COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A follow-up is a NEW mission file although MCP returns the original conversation ID.
pub struct Session {
    dir: PathBuf,
    /// Further read-only folders listed with `dir` (the native engine's own ledger folder): a continuation file may
    /// live in a different folder from the conversation it continues.
    extra: Vec<PathBuf>,
    folder: Option<String>,
    checkpoints: Option<(crate::store::Store, PathBuf)>,
    anchor: String,
    replay_now: Option<chrono::DateTime<chrono::Utc>>,
    assume_live: bool,
    readers: Vec<Reader>,
    scanned: Option<Instant>,
    headers: HashMap<PathBuf, (FileStamp, Metadata)>,
    rescan: Duration,
    listed: bool,
    /// The last projection, including changes already sent as reply updates.
    last: Option<Snapshot>,
    tip_reply_row: Option<usize>,
    prefix: Option<ProjectionPrefix>,
    prepare_history: bool,
    history: Option<std::sync::Arc<crate::steps_fold::HistoryProjection>>,
    /// Each folder as the last scan found it (when it was last changed; None when it could not be read), and when
    /// that scan began: a folder changes when a file is made in it, so an ended tip's follow-up shows as a change.
    folders_seen: Vec<Option<SystemTime>>,
    scan_began: Option<SystemTime>,
    /// Folder scans made, and snapshots assembled, for tests.
    #[cfg(test)]
    scans: usize,
    #[cfg(test)]
    builds: usize,
    /// Individual turn projections made, independent of cheap tip status checks.
    #[cfg(test)]
    projected_turns: usize,
    /// Tip file polls, including unchanged live observations.
    #[cfg(test)]
    tip_reads: usize,
    /// Ledger headers this reader opened a file to read, for tests.
    #[cfg(test)]
    heads: usize,
}

/// Every ledger header a conversation's reader has read in this process, shared by all of them. A header is the first
/// record of its file and is never rewritten, so a later reader stats the folders and takes the header from here; it
/// opens only a file no reader has seen, or one made again or cut shorter since. Before round 34 each reader kept its
/// own, so opening a conversation the window had not read yet opened every ledger in both folders to find its chain.
mod read_headers {
    use super::{FileStamp, Metadata};
    use std::collections::{HashMap, VecDeque};
    use std::path::{Path, PathBuf};
    use std::sync::{LazyLock, Mutex};
    /// A header as read: the identity, length and write time of its file.
    struct Kept {
        stamp: FileStamp,
        metadata: Metadata,
    }

    // Typical 300-turn conversations and ordinary imported history fit. A panel can contain 200k words,
    // so the byte estimate also bounds the memo, rather than multiplying that size by the row limit.
    const MAX_HEADERS: usize = 16_384;
    const MAX_HEADER_BYTES: usize = 64 * 1024 * 1024;
    fn estimated_bytes(path: &Path, header: &Kept) -> usize {
        use std::mem::size_of;
        let m = &header.metadata;
        let strings = [&m.mission_id, &m.prompt, &m.runtime, &m.model, &m.created_at, &m.resolved_route_id, &m.sandbox]
            .into_iter().map(|s| s.capacity()).sum::<usize>();
        let optional = [&m.run_id,&m.effort,&m.parent,&m.cli_version,&m.workspace_id,&m.mode,&m.continues_reason,
            &m.started_by_kind,&m.started_by_routine,&m.carried_on_for,&m.cwd].into_iter()
            .filter_map(|s| s.as_ref()).map(|s| s.capacity()).sum::<usize>();
        let vector = |v: &Vec<String>| v.capacity() * size_of::<String>() + v.iter().map(|s| s.capacity()).sum::<usize>();
        let relay = m.relay.as_ref().map_or(0, |r| {
            r.root_mission_id.as_ref().map_or(0, String::capacity) + vector(&r.relayed_to) + vector(&r.answering)
                + r.last_mission_of.capacity() * size_of::<(String,String)>()
                + r.last_mission_of.iter().map(|(a,b)| a.capacity() + b.capacity()).sum::<usize>()
        });
        // Includes the two path copies and a conservative bucket/allocation allowance; this is a charged byte
        // budget, not a claim about an allocator's RSS. The checkpoint map is normally empty on headers.
        size_of::<Kept>() + 2 * (size_of::<PathBuf>() + path.as_os_str().len()) + 128 + strings + optional
            + vector(&m.omitted_briefing) + vector(&m.left_out_by_you) + relay
            + m.check_fix.as_ref().map_or(0, |f| f.command.capacity()) + m.checkpoint_unsettled.len() * 96
    }
    #[derive(Default)]
    struct Cache {
        entries: HashMap<PathBuf, Kept>,
        order: VecDeque<PathBuf>,
        bytes: usize,
    }
    impl Cache {
        fn keep(&mut self, path: &Path, header: Kept, limit: usize, byte_limit: usize) {
            if let Some(old) = self.entries.remove(path) {
                self.bytes -= estimated_bytes(path, &old);
                self.order.retain(|p| p != path);
            }
            let size = estimated_bytes(path, &header);
            if size > byte_limit { return; }
            while self.entries.len() >= limit || self.bytes.saturating_add(size) > byte_limit {
                let Some(old) = self.order.pop_front() else { return };
                if let Some(header) = self.entries.remove(&old) { self.bytes -= estimated_bytes(&old, &header); }
            }
            self.bytes += size;
            self.order.push_back(path.to_owned());
            self.entries.insert(path.to_owned(), header);
        }
    }
    static KEPT: LazyLock<Mutex<Cache>> = LazyLock::new(Default::default);

    /// The header read from `path` before, while it is the same file grown or as it was.
    pub(super) fn kept(path: &Path, now: &std::fs::Metadata) -> Option<Metadata> {
        let kept = KEPT.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        kept.entries.get(path)
            .filter(|kept| kept.stamp.preserves_prefix(&FileStamp::of(now)))
            .map(|kept| kept.metadata.clone())
    }

    pub(super) fn keep(path: &Path, now: &std::fs::Metadata, metadata: &Metadata) {
        let mut kept = KEPT.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        kept.keep(path, Kept { stamp: FileStamp::of(now), metadata: metadata.clone() }, MAX_HEADERS, MAX_HEADER_BYTES);
    }

    #[cfg(test)]
    pub(super) fn bounded_headers_for_test(path: &Path, now: &std::fs::Metadata, metadata: Metadata) {
        let mut cache = Cache::default();
        let make = || Kept { stamp: FileStamp::of(now), metadata: metadata.clone() };
        let a = path.join("a");
        let b = path.join("b");
        let c = path.join("c");
        cache.keep(&a, make(), 2, usize::MAX);
        cache.keep(&b, make(), 2, usize::MAX);
        // Re-reading a rewritten header replaces it, rather than creating a duplicate eviction receipt.
        cache.keep(&a, make(), 2, usize::MAX);
        assert_eq!(cache.order.len(), 2);
        cache.keep(&c, make(), 2, usize::MAX);
        assert_eq!(cache.entries.len(), 2);
        assert!(!cache.entries.contains_key(&b));
        assert_eq!(cache.entries.get(&a).unwrap().metadata.mission_id, metadata.mission_id);
        assert!(cache.entries.contains_key(&c));
        // A rewritten header may change its byte charge without reaching either limit. Keeping a stale
        // charge or duplicate order entry here would eventually evict unrelated live memo rows.
        let mut cache = Cache::default();
        cache.keep(&a, make(), 9, usize::MAX);
        let mut rewritten = make();
        rewritten.metadata.prompt = "A different recorded prompt".repeat(100);
        let changed_charge = estimated_bytes(&a, &rewritten);
        assert_ne!(cache.bytes, changed_charge);
        cache.keep(&a, rewritten, 9, usize::MAX);
        assert_eq!(cache.entries.len(), 1);
        assert_eq!(cache.order.len(), 1);
        assert_eq!(cache.bytes, changed_charge);
        let budget = estimated_bytes(&a, &make());
        let mut cache = Cache::default();
        cache.keep(&a, make(), 9, budget);
        cache.keep(&b, make(), 9, budget);
        assert!(!cache.entries.contains_key(&a));
        assert!(cache.entries.contains_key(&b));
        assert_eq!(cache.bytes, budget);
        let mut panel = make();
        panel.metadata.prompt = "a".repeat(200_000);
        assert!(estimated_bytes(&c, &panel) > budget);
        cache.keep(&c, panel, 9, budget);
        assert!(cache.entries.contains_key(&b));
        assert!(!cache.entries.contains_key(&c));
    }
}

impl Session {
    pub fn new(dir: PathBuf, mission_id: String) -> Self {
        Self {
            dir,
            extra: Vec::new(),
            folder: None,
            checkpoints: None,
            anchor: mission_id,
            replay_now: None,
            assume_live: false,
            readers: Vec::new(),
            scanned: None,
            headers: HashMap::new(),
            rescan: RESCAN,
            listed: false,
            last: None,
            tip_reply_row: None,
            prefix: None,
            prepare_history: false,
            history: None,
            folders_seen: Vec::new(),
            scan_began: None,
            #[cfg(test)]
            scans: 0,
            #[cfg(test)]
            builds: 0,
            #[cfg(test)]
            projected_turns: 0,
            #[cfg(test)]
            tip_reads: 0,
            #[cfg(test)]
            heads: 0,
        }
    }

    /// The window's reader also prepares the history's step projection on
    /// its worker. Non-window readers need not do that work.
    pub fn with_history_projection(mut self) -> Self {
        self.prepare_history = true;
        self
    }

    pub fn history_projection(&self) -> Option<std::sync::Arc<crate::steps_fold::HistoryProjection>> {
        self.history.clone()
    }

    /// Apply the clock and engine-presence assumption for an isolated headless replay.
    pub fn with_headless_replay(mut self, now: Option<chrono::DateTime<chrono::Utc>>, assume_live: bool) -> Self {
        self.replay_now = now;
        self.assume_live = assume_live;
        self
    }

    /// Also list `dir` when scanning. A folder that cannot be listed is skipped as long as another one can.
    pub fn also_read(mut self, dir: PathBuf) -> Self {
        if dir != self.dir && !self.extra.contains(&dir) {
            self.extra.push(dir);
        }
        self
    }

    /// The conversation's folder, for normalising tool-patch paths and finding host checkpoint diffs.
    pub fn with_folder(mut self, folder: Option<&str>) -> Self {
        self.folder = folder.filter(|f| !f.is_empty()).map(str::to_owned);
        self
    }

    /// Checkpoint store + workspace used as fallback diffs when event patches alone are incomplete.
    pub fn with_checkpoints(mut self, store: crate::store::Store, workspace: PathBuf) -> Self {
        self.checkpoints = Some((store, workspace));
        self
    }

    /// How long a running tip may go between folder scans (default RESCAN). A caller that
    /// is not looking (a hidden window) can ask for less. Ended tips are always re-scanned.
    pub fn set_rescan(&mut self, every: Duration) {
        self.rescan = every;
    }

    /// Whether the last folder scan could list the folder at all. When poll() fails, this
    /// tells "folder unreadable" from "folder fine, this conversation's file not there".
    pub fn dir_listed(&self) -> bool {
        self.listed
    }

    /// True once the newest file records its run as completed, failed or cancelled. Unlike
    /// Snapshot::running this does not turn false when the file merely goes quiet.
    pub fn tip_ended(&self) -> bool {
        self.readers
            .last()
            .is_some_and(|r| r.transcript.metadata.is_some() && !r.transcript.running)
    }

    /// Terminal state of the newest turn only; ancestor stops must not hold a later follow-up.
    pub fn tip_phase(&self) -> &'static str {
        let Some(reader) = self.readers.last() else {
            return "running";
        };
        let t = &reader.transcript;
        if t.running {
            "running"
        } else if t.failed {
            "failed"
        } else if t
            .items
            .iter()
            .any(|i| matches!(i, Item::Note { text, .. } if text == "Stopped"))
        {
            "cancelled"
        } else {
            "completed"
        }
    }

    /// How long the newest file has gone without being written, as of `now`.
    pub fn tip_quiet(&self, now: SystemTime) -> Option<Duration> {
        let modified = self.readers.last()?.tail.modified?;
        Some(now.duration_since(modified).unwrap_or_default())
    }

    /// Whether anything this reader follows changed since its last poll: a file written, cut short or replaced, or a
    /// folder changed, which is how a follow-up's new file shows. The window draws a conversation it kept in memory at
    /// once only when nothing did (main.rs `begin_ledger`); otherwise its first poll reads what changed. A reader that
    /// has read nothing yet has nothing to be behind.
    pub fn changed_on_disk(&self) -> bool {
        self.readers.iter().any(|r| file_changed_on_disk(&r.tail.path, r.tail.stamp.as_ref()))
            || (self.scan_began.is_some() && !self.folders_unchanged())
    }

    /// Capture the exact stamps this read owns, without accessing the disk.
    pub fn disk_probe(&self) -> DiskProbe {
        DiskProbe {
            anchor: self.anchor.clone(),
            folder: self.folder.clone(),
            files: self.readers.iter().map(|r| (r.tail.path.clone(), r.tail.stamp.clone())).collect(),
            folders: std::iter::once(&self.dir).chain(self.extra.iter()).cloned().collect(),
            folders_seen: self.folders_seen.clone(),
            scan_began: self.scan_began,
        }
    }

    /// A late probe for a reader's previous receipt (including on the same
    /// anchor after another poll) cannot order a read for today's pane.
    pub fn holds_disk_probe(&self, probe: &DiskProbe) -> bool {
        // No I/O, no new Session or history copy. Most receipts never get
        // this far because unchanged checks have no answer to take.
        &self.disk_probe() == probe
    }

    /// Exact window presses in the ledger turns this Session has already read.
    pub fn window_send_ids(&self) -> impl Iterator<Item = &str> {
        self.readers.iter().filter_map(|reader| reader.transcript.window_send_id.as_deref())
    }

    pub fn anchor(&self) -> &str {
        &self.anchor
    }

    /// The decision card needs event provenance, not the inspector's derived rows.
    pub fn last_inspectable_events(&self) -> impl Iterator<Item = &Value> {
        self.readers.iter().rev().find(|reader| reader.transcript.metadata.is_some())
            .into_iter().flat_map(|reader| reader.transcript.events.values())
    }

    /// The selected Inspector report's own admitted folder. Resolve against
    /// the record, not the newest turn (which may have another worktree).
    /// A stitched snapshot can omit metadata for older, carried-on missions.
    pub fn inspector_metadata(&self, mission: &str) -> Option<&Metadata> {
        self.readers.iter().filter_map(|reader| reader.transcript.metadata.as_ref())
            .find(|meta| meta.mission_id == mission)
    }

    #[cfg(any(test, feature = "test-hooks"))]
    pub fn take_inspector_input_count() -> usize {
        INSPECTOR_INPUT_COUNT.with(|count| count.replace(0))
    }

    /// Only the switcher's label is needed for an unselected turn. Borrow
    /// the metadata already in memory; no event copies or history reads.
    pub fn inspector_headers(&self) -> impl Iterator<Item = &Metadata> {
        self.readers.iter().filter_map(|reader| reader.transcript.metadata.as_ref())
    }

    /// Build just one detail, retaining the adjacent turn's provenance for
    /// a carry-on note. The index is in the same filtered sequence as the
    /// switcher's headers (including carried turns).
    pub fn inspector_report(&self, index: usize, workspace: Option<&str>) -> Option<crate::inspector::RunReport> {
        let mut turns = self.readers.iter().filter(|reader| reader.transcript.metadata.is_some()).skip(index);
        let input = Self::inspector_input(turns.next()?)?;
        let next = turns.next().and_then(|reader| reader.transcript.metadata.as_ref()).map(|m| crate::inspector::NextTurn {
            mission_id: &m.mission_id,
            runtime: &m.runtime,
            model: &m.model,
            continues_reason: m.continues_reason.as_deref(),
            started_by_kind: m.started_by_kind.as_deref(),
        });
        Some(crate::inspector::build_selected_report(&input, next, workspace))
    }

    pub fn inspector_inputs(&self) -> Vec<crate::inspector::TurnInput> {
        self.readers.iter().filter_map(Self::inspector_input).collect()
    }

    fn inspector_input(reader: &Reader) -> Option<crate::inspector::TurnInput> {
        let t = &reader.transcript;
        let m = t.metadata.as_ref()?;
        let phase = if t.running {
            "running"
        } else if t.failed {
            "failed"
        } else if t
            .items
            .iter()
            .any(|i| matches!(i, Item::Note { text, .. } if text == "Stopped"))
        {
            "cancelled"
        } else {
            "completed"
        };
        let last_checkpoint_epoch = t
            .checkpoints
            .iter()
            .filter_map(|p| p["epoch"].as_u64())
            .max();
        #[cfg(any(test, feature = "test-hooks"))]
        INSPECTOR_INPUT_COUNT.with(|count| count.set(count.get() + 1));
        Some(crate::inspector::TurnInput {
            mission_id: m.mission_id.clone(),
            prompt: m.prompt.clone(),
            runtime: m.runtime.clone(),
            cli_version: m.cli_version.clone(),
            model: m.model.clone(),
            resolved_route_id: m.resolved_route_id.clone(),
            sandbox: m.sandbox.clone(),
            codex_cloud: m.codex_cloud,
            mode: m.mode.clone(),
            continues_reason: m.continues_reason.clone(),
            started_by_kind: m.started_by_kind.clone(),
            phase: phase.to_owned(),
            running: t.running,
            events: t.events.values().cloned().collect(),
            event_count: t.event_count(),
            events_truncated: t.trimmed,
            signal_rail: t.signal_rail().to_vec(),
            named_files: t.named_files().to_vec(),
            checkpoints_count: t.checkpoints.len(),
            last_checkpoint_epoch,
            integrity_issue_count: usize::from(t.error.is_some())
                + usize::from(reader.tail.lines.invalid)
                + usize::from(!reader.tail.lines.pending.is_empty() || reader.tail.lines.skipping),
            recovery: t.recovery.clone(),
        })
    }

    #[cfg(any(test, feature = "test-hooks"))]
    pub fn cached_headers(&self) -> usize {
        self.headers.len()
    }

    #[cfg(any(test, feature = "test-hooks"))]
    pub fn rescan(&self) -> Duration {
        self.rescan
    }

    pub fn snapshot(&self) -> Option<&Snapshot> {
        self.last.as_ref()
    }

    fn copy_snapshot(&self) -> Snapshot {
        let last = self.last.as_ref().expect("a successful poll has a snapshot");
        #[cfg(test)]
        SNAPSHOT_ITEM_COPIES.set(SNAPSHOT_ITEM_COPIES.get() + last.items.len());
        last.clone()
    }

    pub fn poll(&mut self) -> io::Result<Snapshot> {
        self.advance()?;
        Ok(self.copy_snapshot())
    }

    /// Poll for a client that still holds the preceding snapshot.
    pub fn poll_update(&mut self, full: bool) -> io::Result<SnapshotUpdate> {
        let change = self.advance()?;
        Ok(match change {
            PollChange::Words(words) if !full => SnapshotUpdate::Words(words),
            PollChange::Unchanged if !full => SnapshotUpdate::Unchanged,
            _ => self.copy_snapshot().into(),
        })
    }

    fn advance(&mut self) -> io::Result<PollChange> {
        if !safe_id(&self.anchor) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let tip_finished = self
            .readers
            .last()
            .is_none_or(|r| !r.transcript.running && r.tail.offset > 0);
        // Whether this poll found anything the last snapshot does not hold: a file joined or left the chain, or a
        // reader read something new.
        let mut changed = self.last.is_none();
        let mut words = None;
        let prefix_len = self.prefix.as_ref().map_or(0, |prefix| prefix.len);
        let mut invalidate_prefix = false;
        // Stat each known reader once. Even while a running tip defers
        // periodic folder enumeration, replacing or shortening a known file
        // may change its continuation metadata and needs a new chain now.
        let mut stamps: Vec<_> = self.readers.iter().map(|reader|
            fs::metadata(&reader.tail.path).ok().map(|metadata| FileStamp::of(&metadata))
        ).collect();
        let known_file_changed_shape = self.readers.iter().zip(&stamps).any(|(reader, stamp)| {
            match (&reader.tail.stamp, stamp) {
                (Some(old), Some(now)) => !old.preserves_prefix(now),
                (Some(_), None) => true,
                _ => false,
            }
        });
        // A changed branch or path invalidates anything that depended on it.
        if known_file_changed_shape || self.scanned.is_none_or(|at| at.elapsed() >= self.rescan)
            || (tip_finished && !self.folders_unchanged())
        {
            let paths = self.chain()?;
            changed |= paths.len() != self.readers.len()
                || paths.iter().zip(&self.readers).any(|((id, path), r)| *id != r.id || *path != r.tail.path);
            invalidate_prefix = paths.len() <= prefix_len
                || paths.iter().zip(&self.readers).take(prefix_len).any(|((id, path), r)| *id != r.id || *path != r.tail.path);
            let mut old: HashMap<_, _> =
                self.readers.drain(..).map(|r| (r.id.clone(), r)).collect();
            for (id, path) in paths {
                self.readers.push(old.remove(&id).filter(|r| r.tail.path == path).unwrap_or_else(|| Reader {
                    id,
                    tail: Tail::new(path, 0),
                    transcript: Transcript::default(),
                    drained: false,
                    edits: None,
                }));
            }
            self.scanned = Some(Instant::now());
            // The new chain may have a different order or path.
            stamps.clear();
        }

        let count = self.readers.len();
        for (index, reader) in self.readers.iter_mut().enumerate() {
            let is_tip = index + 1 == count;
            if is_tip {
                reader.drained = false;
            }
            // An ancestor can receive a late diagnostic, checkpoint or receipt
            // even after a child joined. Stat drained readers, but read their
            // body again only when their stamp changed.
            let changed_ancestor = !is_tip && reader.drained && match stamps.get(index) {
                Some(stamp) => reader.tail.stamp != *stamp,
                None => fs::metadata(&reader.tail.path).map_or(true, |m| {
                    reader.tail.stamp.as_ref().is_none_or(|old| *old != FileStamp::of(&m))
                }),
            };
            if is_tip || !reader.drained || changed_ancestor
                || reader.tail.offset == 0 || !reader.tail.lines.pending.is_empty()
            {
                #[cfg(test)]
                if is_tip { self.tip_reads += 1; }
                let records = reader.tail.poll();
                if reader.tail.reset {
                    reader.transcript = Transcript::default();
                }
                reader.transcript.error = reader.tail.error;
                if let Some(kind) = reader.transcript.error {
                    // Some earlier readers may already have applied new records.
                    // A failed poll must never retain a stale projection on retry.
                    self.last = None;
                    self.prefix = None;
                    self.history = None;
                    return Err(kind.into());
                }
                let empty_poll = records.is_empty();
                let can_append = is_tip && !changed && !reader.tail.reset;
                if reader.tail.reset || !empty_poll {
                    reader.edits = None;
                    changed = true;
                    invalidate_prefix |= index < prefix_len;
                }
                let appended = reader.transcript.apply_batch(records);
                if can_append {
                    words = appended;
                }
                if !is_tip && reader.tail.offset > 0 && reader.tail.lines.pending.is_empty()
                    && (!reader.transcript.running || empty_poll)
                {
                    reader.drained = true;
                }
            }
            // A checkpoint is written outside the ledger after its ending.
            // Do not freeze the 'no diff yet' placeholder into a reused prefix.
            if index < prefix_len && reader.edits.is_none()
                && self.checkpoints.as_ref().is_none_or(|(s, w)| crate::checkpoints::turn_recorded(s, w, &reader.id))
            {
                changed = true;
                invalidate_prefix = true;
            }
        }
        let now = self.replay_now.unwrap_or_else(chrono::Utc::now);
        let minute = now.timestamp().div_euclid(60);
        // Even without records, quiet time / engine loss, start phase, a late
        // checkpoint, and the start's minute can change the visible snapshot.
        let mut running = false;
        if let Some(reader) = self.readers.last_mut() {
            running = reader.transcript.running
                && (self.assume_live || (fresh(reader.tail.modified, SystemTime::now()) && !crate::native::orphaned(&reader.id))
                    || (reader.transcript.metadata.as_ref().is_some_and(|m| m.codex_cloud)
                        && crate::native::codex_cloud_turn::followed_now().contains(&reader.id)));
            if running {
                let label = if crate::start_timing::reading_folder(&reader.tail.path) {
                    Some(crate::start_timing::start_phase_label(Some(crate::start_timing::Phase::ReadingFolder), ""))
                } else if crate::start_timing::first_setup(&reader.tail.path) {
                    reader.transcript.metadata.as_ref().and_then(|m| crate::start_timing::setting_up_label(&m.runtime))
                } else {
                    reader.transcript.metadata.as_ref().and_then(|m| crate::thread_view::launched_phase_label(&m.runtime))
                };
                if reader.transcript.starting_label != label {
                    reader.transcript.set_starting_label(label);
                    changed = true;
                    words = None;
                }
            }
            if !running && reader.edits.is_none()
                && self.checkpoints.as_ref().is_none_or(|(s, w)| crate::checkpoints::turn_recorded(s, w, &reader.id))
            {
                changed = true;
            }
        }
        // A live observation checks current status each time, but need not
        // assemble a snapshot or project any turn again.
        if !changed && !invalidate_prefix && let Some(last) = &self.last
            && last.started_label_minute == minute && last.running == running
        {
            if self.prepare_history && self.history.is_none() {
                self.history = Some(std::sync::Arc::new(crate::steps_fold::HistoryProjection::update(None, 0, &last.items)));
            }
            return Ok(PollChange::Unchanged);
        }
        if !invalidate_prefix && running && (!self.prepare_history || self.history.is_some())
            && let (Some(edit), Some(row), Some(last), Some(reader)) =
                (words, self.tip_reply_row, self.last.as_mut(), self.readers.last())
            && last.running && last.started_label_minute == minute
            && last.damaged == reader.tail.lines.invalid
        {
            let words = ReplyWords { row, edit, events: reader.transcript.event_count() };
            words.apply_to(last);
            #[cfg(test)]
            { self.projected_turns += 1; }
            return Ok(PollChange::Words(words));
        }
        #[cfg(test)]
        { self.builds += 1; }

        let (mut snapshot, mut prefix) = match (self.last.take(), self.prefix.take()) {
            (Some(mut last), Some(prefix)) if !invalidate_prefix && prefix.len < count => {
                prefix.boundary.restore(&mut last);
                (last, prefix)
            }
            _ => (Snapshot::default(), ProjectionPrefix::default()),
        };
        let history_prefix = snapshot.items.len();
        self.tip_reply_row = None;
        // A new child converts yesterday's tip into a settled ancestor. Its
        // CarryOn offer is no longer drawn, so project it once before the child.
        for index in prefix.len..count {
            #[cfg(test)]
            { self.projected_turns += 1; }
            let (earlier, rest) = self.readers.split_at_mut(index);
            let reader = &mut rest[0];
            let is_tip = index + 1 == count;
            if is_tip {
                prefix.len = index;
                prefix.boundary = ProjectionBoundary::capture(&snapshot);
            }
            let mut tip_id = None;
            if index == 0 {
                snapshot.started_at = reader.transcript.metadata.as_ref().map(|m| m.created_at.clone()).unwrap_or_default();
                snapshot.started_label_minute = now.timestamp().div_euclid(60);
            }
            let mut stitched = false;
            if let Some(m) = &reader.transcript.metadata {
                let old = prefix.by_id.insert(m.mission_id.clone(), m.clone());
                if is_tip {
                    tip_id = Some((m.mission_id.clone(), old));
                }
                // `conversation_turns(m)` ends with m's own turn, so only the seam is asked. Walking the conversation
                // back from every turn made each poll cost the square of its length (SOAK-NOTES row 5).
                stitched = crate::conversation_turns::stitched_handoff(m, &prefix.by_id).is_some();
                if stitched && let Some(from) = snapshot.turn_metas.last() {
                    let mut to = m.clone();
                    // Older native and Electron records leave the reason on the preceding turn.
                    // Only read that turn when this carry-on did not record a reason of its own.
                    if to.started_by_kind.as_deref() == Some("carry-on") && to.carried_on_for.is_none()
                        && let Some(prior) = earlier.last().filter(|r| r.transcript.metadata.as_ref()
                            .is_some_and(|p| Some(p.mission_id.as_str()) == to.parent.as_deref()))
                    {
                        let events: Vec<Value> = prior.transcript.events.values().cloned().collect();
                        to.carried_on_for = crate::carry_on::carry_on_reason(&events)
                            .map(|reason| reason.word().to_owned());
                    }
                    snapshot.items.push(Item::Handoff { from: Box::new(from.clone()), to: Box::new(to) });
                }
            }
            let before_item = snapshot.items.len();
            let first_at = reader
                .transcript
                .events
                .values()
                .next()
                .and_then(|e| e.get("occurredAt"))
                .and_then(Value::as_str)
                .map(str::to_owned);
            let last_at = reader
                .transcript
                .events
                .values()
                .next_back()
                .and_then(|e| e.get("occurredAt"))
                .and_then(Value::as_str)
                .map(str::to_owned);
            snapshot.timings.push(crate::time_marker::TurnTiming {
                before_item,
                first_at,
                last_at,
            });
            let before = &prefix.carried;
            let worked = worked_steps(reader.transcript.events.values());
            let turn_items: Vec<Item> =
                reader
                    .transcript
                    .items
                    .iter()
                    .filter(|item| (is_tip || !matches!(item, Item::CarryOn { .. })) && (!stitched || !matches!(item, Item::User(_))))
                    .filter_map(|item| match item {
                        Item::Plan { id, steps, finished, stopped, proposed } => {
                            let own = this_turns_steps(steps, before, &worked);
                            (!own.is_empty()).then(|| Item::Plan { id: id.clone(), steps: own, finished: *finished, stopped: *stopped, proposed: *proposed })
                        }
                        other => Some(other.clone()),
                    })
                    .filter_map(|item| not_said_before(item, &prefix.said))
                    .collect();
            if is_tip && let Some(tail) = &reader.transcript.reply_tail
                && let Item::Assistant { item_id, .. } = &reader.transcript.items[tail.row]
            {
                self.tip_reply_row = turn_items.iter().position(|item| matches!(item,
                    Item::Assistant { item_id: id, .. } if id == item_id)).map(|row| before_item + row);
            }
            if !is_tip {
                prefix.said.extend(said_keys(&turn_items));
                prefix.carried = last_plan_of(reader.transcript.events.values());
            }
            snapshot.items.extend(turn_items);
            if reader
                .transcript
                .events
                .values()
                .any(|e| string(&e["payload"], "code").ends_with(".context_compacted"))
            {
                snapshot.context = None;
            }
            snapshot.context = reader.transcript.context.clone().or(snapshot.context);
            if let Some(m) = &reader.transcript.metadata {
                let indices = snapshot.person_turn_indices.get_or_insert_with(Vec::new);
                let at = snapshot.turn_metas.len();
                let at = if stitched && at > 0 {
                    let mut shown = m.clone();
                    // The seam is at the handoff inside this turn, not above its original ask.
                    shown.continues_reason = None;
                    *snapshot.turn_metas.last_mut().unwrap() = shown;
                    if indices.last() == Some(&(at - 1)) {
                        indices.pop();
                    }
                    at - 1
                } else {
                    snapshot.turn_metas.push(m.clone());
                    at
                };
                if is_person_turn(m) {
                    indices.push(at);
                }
            }
            let links_begin = snapshot.peer_links.len();
            for link in &reader.transcript.peer_links {
                snapshot.peer_links.push((reader.id.clone(), link.clone()));
            }
            if links_begin < snapshot.peer_links.len() {
                snapshot.peer_link_index.get_or_insert_with(HashMap::new)
                    .insert(reader.id.clone(), (links_begin..snapshot.peer_links.len()).collect());
            }
            // What the conversation has cost so far: the turns before this one, and this one's receipt.
            snapshot.cost = crate::relay::conversation_cost([snapshot.cost.take()], reader.transcript.cost.clone());
            let turn_edits = if is_tip && running {
                reader.edits = None;
                None
            } else {
                // Kept only once the turn's checkpoint is on disk: it is written just after the turn's last record, and
                // a turn read as ended in between has no diff yet. Until then its notes wear no outcome, never a wrong one.
                let recorded = self.checkpoints.as_ref().is_none_or(|(s, w)| crate::checkpoints::turn_recorded(s, w, &reader.id));
                if reader.edits.is_none() && recorded {
                    // The collector may take the lease between the
                    // readiness probe and this reader. A failed read is
                    // still unknown, not a permanent empty checkpoint.
                    let cp=self.checkpoints.as_ref().map_or_else(||Ok(Vec::new()),|(s,w)|crate::checkpoints::turn_diffs(s,w,&reader.id));
                    if let Ok(cp)=cp{
                        let folder=self.folder.as_deref();
                        reader.edits=Some(crate::diff_notes::edited_files(
                            reader.transcript.events.values(),folder,&cp,
                        ));
                    }
                }
                reader.edits.clone()
            };
            snapshot.turn_edits.insert(reader.id.clone(), turn_edits);
            if !is_tip {
                continue;
            }
            if let Some((id, old)) = tip_id {
                if let Some(old) = old { prefix.by_id.insert(id, old); }
                else { prefix.by_id.remove(&id); }
            }
            snapshot.tip = reader.id.clone();
            snapshot.tip_receipt=Some(TipReceiptFacts{
                events:reader.transcript.event_count(),
                truncated:reader.transcript.trimmed,
                cost:reader.transcript.cost.clone(),
            });
            snapshot.running = running;
            // A task in Codex Cloud goes on by itself: Locust closing did not cut it off.
            snapshot.interrupted = !running && reader.transcript.running
                && !reader.transcript.metadata.as_ref().is_some_and(|m| m.codex_cloud);
            snapshot.live = if snapshot.running { reader.transcript.live.clone() } else { None };
            snapshot.failed = reader.transcript.failed;
            snapshot.host_card = reader.transcript.host_card.clone();
            if is_tip {
                snapshot.run_end = RunEnd::with_host_failure(
                    RunEnd::latest(reader.transcript.events.values()), reader.transcript.host_failure.as_deref(),
                );
                if let Some(RunEnd::Failed { message, .. }) = &snapshot.run_end
                    && let Some(meta) = &reader.transcript.metadata
                {
                    let stderr = reader.transcript.events.values().rev().find(|event| event["type"] == "run.failed")
                        .and_then(|event| event["payload"]["process"]["stderr"].as_str());
                    snapshot.model_selection_failure = model_selection_failure(meta, message, stderr);
                }
                snapshot.tip_decision = Some((!snapshot.running
                    && reader.transcript.metadata.as_ref().is_some_and(|m| !m.prompt.trim().is_empty()))
                    .then(|| decision_from_record(&reader.transcript))
                    .flatten());
            }
            snapshot.never_started = crate::thread_view::runtime_never_started(reader.transcript.events.values());
            // missionView.ts:3928,4524 — only an explicitly busy diagnostic, not another retry's identical words.
            snapshot.busy_note = snapshot.running.then(|| reader.transcript.events.values().rev().find_map(|event| {
                if event["type"] != "adapter.diagnostic"
                    || !event["payload"]["code"].as_str().is_some_and(|code| code.ends_with(".provider_busy.runtime_error")) {
                    return None;
                }
                let visible = note_words(event);
                reader.transcript.items.iter().any(|item| matches!(item, Item::Note { text, .. } if text == &visible)).then_some(visible)
            })).flatten();
            snapshot.busy_continue = crate::failure_words::offers_continue(reader.transcript.events.values(), snapshot.running);
            snapshot.next_model = crate::failure_words::offers_next_model(reader.transcript.events.values(), snapshot.running);
            snapshot.next_model_down = crate::failure_words::offers_next_model_down(reader.transcript.events.values(), snapshot.running);
            snapshot.sign_in = crate::failure_words::offers_sign_in(reader.transcript.events.values(), snapshot.running);
            // The live reader steps over a bad line and goes on, so the line is what says the record is damaged.
            snapshot.damaged = reader.transcript.error.is_some() || reader.tail.lines.invalid;
            snapshot.recovery = match reader.transcript.recovery.clone() {
                _ if snapshot.running => None,
                Some(crate::recovery::Offer::Resume { note, .. }) if snapshot.damaged => Some(crate::recovery::unvouched(&note)),
                offer => offer,
            };
            snapshot.recovery_checkpoint_label = match &snapshot.recovery {
                Some(crate::recovery::Offer::Resume { epoch, .. }) => {
                    crate::recovery::resume_point(&reader.transcript.checkpoints)
                        .filter(|point| point["epoch"].as_u64() == Some(*epoch))
                        .and_then(|point| point["createdAt"].as_str())
                        .and_then(|at| crate::time_marker::started_label(at, now.with_timezone(&chrono::Local).naive_local()))
                }
                _ => None,
            };
        }
        snapshot.started_label_minute = minute;
        snapshot.started_label = crate::time_marker::started_label(
            snapshot.started_marker_at(), now.with_timezone(&chrono::Local).naive_local(),
        );
        snapshot.peer_link_index.get_or_insert_with(HashMap::new);
        if self.prepare_history {
            self.history = Some(std::sync::Arc::new(crate::steps_fold::HistoryProjection::update(
                self.history.as_deref(), history_prefix, &snapshot.items,
            )));
        }
        self.prefix = Some(prefix);
        self.last = Some(snapshot);
        Ok(PollChange::Full)
    }

    /// The conversation's newest turn, read fresh from every folder this session lists (never a cached view).
    pub fn chain_tip(&mut self) -> io::Result<String> {
        if !safe_id(&self.anchor) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.headers.clear();
        self.chain()?
            .pop()
            .map(|(id, _)| id)
            .ok_or_else(|| io::ErrorKind::NotFound.into())
    }

    /// Every folder is as the last scan found it, and that scan began late enough after each folder's last change that a
    /// file made since could not share its timestamp: the granule a folder's time is kept in is taken as 2 s when the
    /// time is a whole second (HFS+, FAT, some network shares), else as 100 ms (a kernel's coarse clock).
    fn folders_unchanged(&self) -> bool {
        let Some(began) = self.scan_began else { return false };
        let folders: Vec<&PathBuf> = std::iter::once(&self.dir).chain(self.extra.iter()).collect();
        folders_unchanged_at(&folders, &self.folders_seen, began)
    }

    fn chain(&mut self) -> io::Result<Vec<(String, PathBuf)>> {
        self.listed = false;
        #[cfg(test)]
        {
            self.scans += 1;
        }
        // Taken before the folders are read, so a file made during the scan is either listed or changes the folder.
        self.scan_began = Some(SystemTime::now());
        self.folders_seen = std::iter::once(&self.dir)
            .chain(self.extra.iter())
            .map(|dir| fs::metadata(dir).and_then(|m| m.modified()).ok())
            .collect();
        let mut folders = Vec::new();
        let mut first_error = None;
        for dir in std::iter::once(&self.dir).chain(self.extra.iter()) {
            match fs::read_dir(dir) {
                Ok(entries) => {
                    self.listed = true;
                    folders.push(entries);
                }
                Err(error) => {
                    first_error.get_or_insert(error);
                }
            }
        }
        if !self.listed {
            return Err(first_error.unwrap_or_else(|| io::ErrorKind::NotFound.into()));
        }
        // Every ledger file with a header, in the order listed, and when it was last written.
        let mut found: Vec<(PathBuf, SystemTime)> = Vec::new();
        // Fix 3: skip unreadable directory entries instead of failing the whole session.
        for entry in folders.into_iter().flatten() {
            let Ok(entry) = entry else { continue };
            if !entry.file_type().is_ok_and(|t| t.is_file())
                || entry.path().extension().is_none_or(|e| e != "jsonl")
            {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            let path = entry.path();
            let stamp = FileStamp::of(&meta);
            let refresh = self
                .headers
                .get(&path)
                .is_none_or(|(cached, _)| !cached.preserves_prefix(&stamp));
            // Another conversation's reader read this header already: a switch opens no file it has seen (round 34).
            if refresh && let Some(m) = read_headers::kept(&path, &meta) {
                self.headers.insert(path.clone(), (stamp.clone(), m));
            } else if refresh && let Ok(records) = head(&path) {
                #[cfg(test)]
                {
                    self.heads += 1;
                }
                if let Some(m) = records.iter().find_map(metadata) {
                    read_headers::keep(&path, &meta, &m);
                    self.headers.insert(path.clone(), (stamp.clone(), m));
                } else {
                    self.headers.remove(&path);
                }
            }
            if let Some((kept_stamp, _)) = self.headers.get_mut(&path) {
                *kept_stamp = stamp;
                found.push((path, meta.modified().unwrap_or(SystemTime::UNIX_EPOCH)));
            }
        }
        // A retired file is not an active history item. The next scan can read its header again if restored.
        let present: HashSet<_> = found.iter().map(|(path, _)| path).collect();
        self.headers.retain(|path, _| present.contains(path));
        // Read from the cached headers in place: cloning each file's header, and looking for a turn's follow-ups among
        // every file, made a scan cost the files times the turns (SOAK-NOTES row 5). A later file with the same
        // mission id replaces an earlier one, as before.
        let mut all: HashMap<&str, (&Metadata, &PathBuf, SystemTime)> = HashMap::new();
        for (path, modified) in &found {
            let (_, m) = &self.headers[path];
            all.insert(m.mission_id.as_str(), (m, path, *modified));
        }
        let mut children: HashMap<&str, Vec<(&Metadata, &PathBuf, SystemTime)>> = HashMap::new();
        for v in all.values() {
            if let Some(parent) = v.0.parent.as_deref() {
                children.entry(parent).or_default().push(*v);
            }
        }
        if !all.contains_key(self.anchor.as_str()) {
            return Err(io::ErrorKind::NotFound.into());
        }

        // Fix 5: keep the exact ancestor path up to `self.anchor`, then walk only `self.anchor`'s own descendants.
        let mut result = Vec::new();
        let mut current = self.anchor.clone();
        let mut seen = HashSet::new();
        while seen.insert(current.clone()) {
            let Some((m, path, _)) = all.get(current.as_str()) else {
                break;
            };
            result.push((current.clone(), (*path).clone()));
            let Some(parent) = m.parent.as_ref() else {
                break;
            };
            if !all.contains_key(parent.as_str()) || seen.contains(parent) {
                break;
            }
            current = parent.clone();
        }
        result.reverse();

        let mut tip = self.anchor.clone();
        while let Some(next) = children
            .get(tip.as_str())
            .into_iter()
            .flatten()
            .filter(|v| !seen.contains(&v.0.mission_id))
            .max_by(|a, b| {
                a.2.cmp(&b.2)
                    .then_with(|| a.0.mission_id.cmp(&b.0.mission_id))
            })
        {
            tip = next.0.mission_id.clone();
            seen.insert(tip.clone());
            result.push((tip.clone(), next.1.to_path_buf()));
        }
        Ok(result)
    }
}

#[cfg(test)]
#[path = "mission_title_tests.rs"]
mod mission_title_tests;

#[cfg(test)]
#[path = "a_step_that_never_ran_tests.rs"]
mod a_step_that_never_ran_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};

    #[test]
    fn recent_history_learns_the_runtime_model_from_the_ledger() {
        let temp = Temp::new();
        let mut meta = created("alias", "x");
        meta["metadata"]["runtime"] = json!("claude");
        meta["metadata"]["model"] = json!("fable");
        let start = json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":1,"type":"run.started","payload":{"evidence":{"raw":{"model":"fable"}}}}});
        let end = json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":2,"type":"run.completed","payload":{"resolvedModel":"claude-fable-5-1"}}});
        fs::write(temp.path("alias"), format!("{meta}\n{start}\n{end}\n")).unwrap();
        let recent = list_recent(&temp.0, 10);
        assert_eq!(crate::model_alias::resolved_model_names(&recent).get("claude:fable").map(String::as_str), Some("claude-fable-5-1"));
        let mut start = start;
        start["event"]["payload"]["evidence"]["raw"]["model"] = json!("claude-fable-5-1");
        fs::write(temp.path("alias"), format!("{meta}\n{start}\n")).unwrap();
        let recent = list_recent(&temp.0, 10);
        assert_eq!(crate::model_alias::resolved_model_names(&recent).get("claude:fable").map(String::as_str), Some("claude-fable-5-1"));
    }

    static NEXT: AtomicU64 = AtomicU64::new(0);

    pub(super) struct Temp(pub(super) PathBuf);
    impl Temp {
        pub(super) fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "locust-ledger-test-{}-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos(),
                NEXT.fetch_add(1, Ordering::Relaxed),
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn path(&self, id: &str) -> PathBuf {
            self.0.join(format!("{id}.jsonl"))
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn created(id: &str, prompt: &str) -> Value {
        json!({
            "schemaVersion":27,
            "recordType":"mission.created",
            "metadata":{
                "missionId":id,
                "prompt":prompt,
                "runtime":"codex",
                "model":"sample",
                "createdAt":"2026-01-01T00:00:00Z"
            }
        })
    }

    mod reopened_handoff_tests { include!("reopened_handoff_tests.rs"); }
    mod plan_card_turns_tests { include!("plan_card_turns_tests.rs"); }
    mod conversation_cost_tests { include!("conversation_cost_tests.rs"); }
    mod notice_once_tests { include!("notice_once_tests.rs"); }
    mod headless_replay_tests { include!("headless_replay_tests.rs"); }
    mod proposed_plan_ledger_tests { include!("proposed_plan_ledger_tests.rs"); }
    mod reused_projection_tests { include!("ledger_reused_projection_tests.rs"); }
    mod streaming_projection_tests { include!("ledger_streaming_projection_tests.rs"); }

    fn synthetic_transcript(rows: Vec<Value>) -> Transcript {
        // Exercise the JSONL boundary, including raw-evidence removal.
        let jsonl = rows.iter().map(|r| format!("{r}\n")).collect::<String>();
        let mut records = Vec::new();
        Lines::default().feed(jsonl.as_bytes(), &mut records);
        let mut transcript = Transcript::default();
        transcript.apply(records);
        transcript
    }

    // Electron missionView.ts:3997–4022: a later reply or tool ends the caret, unless the reply resumes.
    #[test]
    fn streaming_reply_closure_does_not_revisit_the_drawn_prefix() {
        let tally = |past: usize| {
            let temp = Temp::new();
            let path = temp.path("stream");
            let mut rows = vec![created("stream", "Synthetic prompt")];
            for i in 1..=past {
                rows.push(event(i as u64, "tool.completed", json!({"itemId":format!("old-{i}"), "name":"Read"})));
            }
            write(&path, &rows);
            let mut session = Session::new(temp.0.clone(), "stream".into());
            session.poll().unwrap();
            let n = past as u64;
            let mut next = OpenOptions::new().append(true).open(&path).unwrap();
            for row in [
                event(n + 1, "message.delta", json!({"itemId":"first","text":"first"})),
                event(n + 2, "tool.started", json!({"itemId":"call","name":"Read"})),
                event(n + 3, "message.delta", json!({"itemId":"resumes","text":"left"})),
                event(n + 4, "message.delta", json!({"itemId":"other","text":"other"})),
                event(n + 5, "message.delta", json!({"itemId":"resumes","text":" right"})),

            ] {
                writeln!(next, "{row}").unwrap();
            }
            let partial = session.poll().unwrap();
            assert!(partial.items.iter().any(|item| matches!(item,
                Item::Assistant { text, r#final: false, .. } if text == "left right")));
            writeln!(next, "{}", event(n + 6, "message.delta",
                json!({"itemId":"close","text":"last"}))).unwrap();
            REPLY_CLOSE_VISITS.set(0);
            let snapshot = session.poll().unwrap();
            let replies = snapshot.items.iter().filter_map(|item| match item {
                Item::Assistant { text, r#final, .. } => Some((text.as_str(), *r#final)),
                _ => None,
            }).collect::<Vec<_>>();
            assert_eq!(replies, [("first", true), ("left right", true), ("other", true), ("last", false)]);
            REPLY_CLOSE_VISITS.get()
        };
        let small = tally(10);
        let large = tally(300);
        assert_eq!(small, large, "reply closure visits must not depend on previous items");
        assert_eq!(large, 3, "only the three replies made final are visited");
    }

    // Electron missionView.ts:3997–4022: a tool that starts after a reply switches off its caret.
    #[test]
    fn a_tool_start_on_its_own_closes_the_preceding_reply() {
        let temp = Temp::new();
        let path = temp.path("stream");
        write(
            &path,
            &[
                created("stream", "Synthetic prompt"),
                event(1, "run.started", json!({})),
                event(2, "message.delta", json!({"itemId":"first","text":"First reply"})),
            ],
        );
        let mut session = Session::new(temp.0.clone(), "stream".into());
        let current = session.poll().unwrap();
        assert!(current.items.iter().any(|item| matches!(
            item, Item::Assistant { text, r#final: false, .. } if text == "First reply"
        )));

        writeln!(
            OpenOptions::new().append(true).open(&path).unwrap(),
            "{}",
            event(3, "tool.started", json!({"itemId":"call","name":"Read"}))
        ).unwrap();
        let current = session.poll().unwrap();
        assert!(current.items.iter().any(|item| matches!(
            item, Item::Tool { detail, status: Status::Running, .. } if detail.id == "stream:call" && !detail.finished
        )));
        assert!(current.items.iter().any(|item| matches!(
            item, Item::Assistant { text, r#final: true, .. } if text == "First reply"
        )), "a tool start on its own closes the preceding reply");
    }

    #[test]
    fn rich_tool_preserves_arguments_output_and_clock() {
        let mut end = event(
            2,
            "tool.completed",
            json!({"itemId":"t","name":"Bash","output":"first\nlast","exitCode":0}),
        );
        end["event"]["occurredAt"] = json!("2026-01-02T00:00:03.250Z");
        let mut start = event(
            1,
            "tool.started",
            json!({"itemId":"t","name":"Bash","command":"synthetic-command","arguments":{"path":"fixture.txt"}}),
        );
        start["event"]["occurredAt"] = json!("2026-01-01T23:59:59.750Z");
        let t = synthetic_transcript(vec![start, end]);
        let Item::Tool { status, detail, .. } = &t.items[0] else {
            panic!("tool");
        };
        assert_eq!(*status, Status::Done);
        assert_eq!(detail.arguments, "synthetic-command");
        assert_eq!(detail.output, "first\nlast");
        assert_eq!(detail.duration_ms, Some(3500));
        assert_eq!(detail.exit_code, Some(0));
        let output = (1..=40)
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(
            bounded_output(&output, false),
            format!(
                "{}\n… 24 more lines …\n{}",
                (1..=8)
                    .map(|n| n.to_string())
                    .collect::<Vec<_>>()
                    .join("\n"),
                (33..=40)
                    .map(|n| n.to_string())
                    .collect::<Vec<_>>()
                    .join("\n")
            )
        );
        assert_eq!(bounded_output(&output, true), output);
    }

    #[test]
    fn rich_plan_updates_states_and_spellings() {
        let t = synthetic_transcript(vec![
            event(1, "plan.updated", json!({"itemId":"p","plan":["Old"]})),
            event(
                2,
                "plan.updated",
                json!({"itemId":"p","plan":{"plan":[{"content":"Read","status":"completed"},{"step":"Check","status":"in_progress"},{"title":"Report","status":"pending"}]}}),
            ),
        ]);
        assert_eq!(t.items.len(), 1);
        let Item::Plan { steps, .. } = &t.items[0] else {
            panic!("plan");
        };
        assert_eq!(
            steps.iter().map(|s| s.state.as_str()).collect::<Vec<_>>(),
            ["done", "running", "pending"]
        );
        assert_eq!(steps[0].text, "Read");
    }

    #[test]
    fn rich_helper_nests_calls_by_parent_not_adjacency() {
        let t = synthetic_transcript(vec![
            event(
                1,
                "tool.started",
                json!({"itemId":"h","name":"Agent","status":"Explore","command":"Inspect fixture"}),
            ),
            event(
                2,
                "tool.started",
                json!({"itemId":"own","name":"Read","command":"own.txt"}),
            ),
            event(
                3,
                "tool.started",
                json!({"itemId":"h2","parentItemId":"h","name":"Agent"}),
            ),
            event(
                4,
                "tool.started",
                json!({"itemId":"c","parentItemId":"h2","name":"Read","command":"fixture.txt"}),
            ),
            event(
                5,
                "tool.completed",
                json!({"itemId":"c","parentItemId":"h2","name":"Read","output":"Synthetic contents"}),
            ),
            event(
                6,
                "tool.completed",
                json!({"itemId":"h","name":"Agent","output":"Synthetic report"}),
            ),
        ]);
        assert_eq!(t.items.iter().filter(|i| !matches!(i, Item::Trace(_))).count(), 2);
        assert!(matches!(t.items.last(), Some(Item::Trace(_))));
        let Item::Tool { detail: h, .. } = &t.items[0] else {
            panic!("helper");
        };
        assert!(h.helper);
        assert_eq!(h.helper_type, "Explore");
        assert_eq!(h.output, "Synthetic report");
        assert_eq!(h.children.len(), 1);
        let Item::Tool { detail: h2, .. } = &h.children[0] else {
            panic!("nested helper");
        };
        let Item::Tool {
            detail: c, status, ..
        } = &h2.children[0]
        else {
            panic!("child");
        };
        assert_eq!(c.output, "Synthetic contents");
        assert_eq!(*status, Status::Done);
    }

    #[test]
    fn rich_reasoning_uses_only_normalized_public_message_and_duration() {
        let t = synthetic_transcript(vec![
            event(
                1,
                "step.started",
                json!({"itemId":"r","stepKind":"item","itemType":"reasoning"}),
            ),
            event(
                2,
                "step.completed",
                json!({"itemId":"r","stepKind":"item","itemType":"reasoning","message":"Synthetic public summary. password=synthetic-value", "durationMs":12500}),
            ),
        ]);
        let Item::Thought {
            text, duration_ms, ..
        } = &t.items[0]
        else {
            panic!("thought");
        };
        assert_eq!(text, "Synthetic public summary. password=[redacted]");
        assert_eq!(*duration_ms, Some(12500));
        assert_eq!(duration_text(12500), "13s");
        assert_eq!(duration_text(61500), "1m 02s");
        assert!(scrub(&"😀".repeat(MAX_ASSISTANT)).ends_with("[truncated]"));
    }

    #[test]
    fn helper_background_end_updates_original_row() {
        let t = synthetic_transcript(vec![
            event(
                1,
                "tool.started",
                json!({"itemId":"h","name":"Agent","background":true}),
            ),
            event(2, "tool.completed", json!({"itemId":"h","name":"Agent"})),
            event(
                3,
                "step.completed",
                json!({"itemId":"h","stepKind":"item","itemType":"background","status":"completed","message":"Synthetic final report"}),
            ),
        ]);
        assert_eq!(t.items.iter().filter(|i| !matches!(i, Item::Trace(_))).count(), 1);
        assert!(matches!(t.items.last(), Some(Item::Trace(_))));
        let Item::Tool { detail, .. } = &t.items[0] else {
            panic!("helper");
        };
        assert_eq!(detail.background_ended, "completed");
        assert_eq!(detail.output, "Synthetic final report");
    }

    #[test]
    fn hidden_reasoning_never_becomes_display_text() {
        let rows = vec![event(
            1,
            "step.completed",
            json!({"itemId":"hidden","stepKind":"reasoning",
            "content":"SYNTHETIC_HIDDEN_CONTENT","raw":"SYNTHETIC_HIDDEN_RAW",
            "item":{"type":"reasoning","text":"SYNTHETIC_LEGACY_TEXT","summary":["SYNTHETIC_LEGACY_SUMMARY"]},
            "evidence":{"raw":{"item":{"type":"reasoning","content":"SYNTHETIC_EVIDENCE"}}}}),
        )];
        let t = synthetic_transcript(rows.clone());
        assert!(t.items.is_empty());
        let decoded = decode(rows[0].to_string().as_bytes()).unwrap().to_string();
        assert!(!decoded.contains("SYNTHETIC_"));
        // Legacy exec has no message: a duration-only row has no drawer text.
        let t = synthetic_transcript(vec![event(
            2,
            "step.completed",
            json!({"stepKind":"reasoning","durationMs":2000,"content":"SYNTHETIC_HIDDEN"}),
        )]);
        assert!(
            matches!(&t.items[0],Item::Thought {text,duration_ms:Some(2000),..} if text.is_empty())
        );
    }

    #[test]
    fn before_any_work_only_trouble_with_the_run_reaches_the_thread() {
        let notes = |t: &Transcript| t.items.iter().filter(|i| matches!(i, Item::Note { level, .. } if level == "error")).count();
        // OpenCode's word when the person presses Stop, before the turn said anything: kept out of the thread.
        let mut stopped = Transcript::default();
        stopped.apply(vec![
            event(1, "run.started", json!({})),
            event(2, "adapter.diagnostic", json!({"level":"error","code":"opencode.provider_error","message":"OpenCode stopped: Aborted"})),
            event(3, "run.cancelled", json!({})),
        ]);
        assert_eq!(notes(&stopped), 0);
        // The run itself in trouble is said at once.
        let mut trouble = Transcript::default();
        trouble.apply(vec![
            event(1, "run.started", json!({})),
            event(2, "adapter.diagnostic", json!({"level":"error","code":"codex.runtime_error","message":"Reconnecting... 2/5"})),
        ]);
        assert_eq!(notes(&trouble), 1);
        // Once work began, a provider's error is the thread's news.
        let mut later = Transcript::default();
        later.apply(vec![
            event(1, "run.started", json!({})),
            event(2, "message.delta", json!({"itemId":"a","operation":"append","text":"Looking","final":false})),
            event(3, "adapter.diagnostic", json!({"level":"error","code":"opencode.provider_error","message":"Rate limited"})),
        ]);
        assert_eq!(notes(&later), 1);
    }

    #[test]
    fn display_strings_and_json_arguments_follow_ts_secret_rules() {
        let t = synthetic_transcript(vec![
            json!({"schemaVersion":27,"recordType":"mission.created","metadata":{"missionId":"sec","prompt":"Bearer eyJabc.eyJdef.ghi_signature_here","createdAt":"2026-01-01T00:00:00Z"}}),
            event(
                1,
                "adapter.diagnostic",
                json!({"level":"error","code":"codex.runtime_error","message":format!("token {}-{}", "sk", "abcdefghijklmnopqrstuvwxyz")}),
            ),
            event(
                2,
                "tool.started",
                json!({"itemId":"t","name":"Bash","arguments":{"passwd":"hunter2","password":"my secret phrase","path":"ok.txt"}}),
            ),
            event(
                3,
                "message.delta",
                json!({"itemId":"a","operation":"append","text":"AIzaSyAabcdefghijklmnopqrstuvwxyz012345","final":true}),
            ),
            event(
                4,
                "run.failed",
                json!({"message":"refresh failed password=visible-secret"}),
            ),
        ]);
        assert!(
            matches!(&t.items[0], Item::User(text) if text.contains("Bearer [redacted]") && !text.contains("eyJabc"))
        );
        assert!(
            matches!(&t.items[1], Item::Note { text, .. } if text.contains("[redacted]") && !text.contains(&format!("{}-abcdefghijklmnop", "sk")))
        );
        let Item::Tool { detail, .. } = &t.items[2] else {
            panic!("tool");
        };
        assert!(detail.arguments.contains("\"passwd\": \"[redacted]\""));
        assert!(detail.arguments.contains("\"password\": \"[redacted]\""));
        assert!(detail.arguments.contains("\"path\": \"ok.txt\""));
        assert!(!detail.arguments.contains("hunter2"));
        assert!(!detail.arguments.contains("my secret phrase"));
        assert!(
            matches!(&t.items[3], Item::Assistant { text, .. } if text.contains("[redacted]") && !text.contains("AIzaSyAabcdefghijklmnopqrstuvwxyz012345"))
        );
        assert!(
            matches!(t.items.iter().rev().find(|i| !matches!(i, Item::Trace(_))), Some(Item::Note { text, .. }) if text.contains("password=[redacted]"))
        );
    }

    #[test]
    fn tool_keeps_title_when_completion_only_has_command() {
        let t = synthetic_transcript(vec![
            event(
                1,
                "tool.started",
                json!({"itemId":"t","name":"Bash","title":"Check fixture","command":"printf one"}),
            ),
            event(
                2,
                "tool.completed",
                json!({"itemId":"t","name":"Bash","command":"printf two","output":"two"}),
            ),
        ]);
        let Item::Tool {
            summary, detail, ..
        } = &t.items[0]
        else {
            panic!("tool");
        };
        assert_eq!(summary, "Check fixture");
        assert_eq!(detail.arguments, "printf two");
    }

    #[test]
    fn orphaned_parent_item_id_children_are_dropped() {
        let t = synthetic_transcript(vec![
            event(
                1,
                "tool.started",
                json!({"itemId":"own","name":"Read","command":"own.txt"}),
            ),
            event(
                2,
                "tool.started",
                json!({"itemId":"orphan","parentItemId":"missing-helper","name":"Read","command":"secret.txt"}),
            ),
            event(
                3,
                "tool.completed",
                json!({"itemId":"orphan","parentItemId":"missing-helper","name":"Read","output":"should not show"}),
            ),
        ]);
        assert_eq!(t.items.iter().filter(|i| !matches!(i, Item::Trace(_))).count(), 1);
        assert!(matches!(t.items.last(), Some(Item::Trace(_))));
        assert!(
            matches!(&t.items[0], Item::Tool { detail, .. } if detail.id == "own" && detail.children.is_empty())
        );
    }

    #[test]
    fn step_start_times_clear_so_reused_ids_do_not_inherit_duration() {
        let mut first_start = event(
            1,
            "step.started",
            json!({"itemId":"r","stepKind":"reasoning"}),
        );
        first_start["event"]["occurredAt"] = json!("2026-01-01T00:00:00Z");
        let mut first_end = event(
            2,
            "step.completed",
            json!({"itemId":"r","stepKind":"reasoning","message":"First"}),
        );
        first_end["event"]["occurredAt"] = json!("2026-01-01T00:00:05Z");
        let mut second_start = event(
            3,
            "step.started",
            json!({"itemId":"r","stepKind":"reasoning"}),
        );
        second_start["event"]["occurredAt"] = json!("2026-01-01T00:00:10Z");
        let mut second_end = event(
            4,
            "step.completed",
            json!({"itemId":"r","stepKind":"reasoning","message":"Second"}),
        );
        second_end["event"]["occurredAt"] = json!("2026-01-01T00:00:11Z");
        let t = synthetic_transcript(vec![first_start, first_end, second_start, second_end]);
        let thoughts: Vec<_> = t
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Thought {
                    text, duration_ms, ..
                } => Some((text.as_str(), *duration_ms)),
                _ => None,
            })
            .collect();
        assert_eq!(thoughts, [("First", Some(5000)), ("Second", Some(1000))]);
    }

    #[test]
    fn event_map_is_bounded_and_json_is_capped_before_pretty_print() {
        let mut rows = vec![
            json!({"schemaVersion":27,"recordType":"mission.created","metadata":{"missionId":"bound","prompt":"Synthetic","createdAt":"2026-01-01T00:00:00Z"}}),
        ];
        for n in 0..(EVENT_WINDOW as u64 + 25) {
            rows.push(event(
                n,
                "adapter.diagnostic",
                json!({"level":"warning","message":format!("n{n}")}),
            ));
        }
        let t = synthetic_transcript(rows);
        // The window holds its opening quarter and its newest events; the 25 dropped are the oldest after the opening.
        assert_eq!(t.events.len(), EVENT_WINDOW);
        assert!(t.trimmed);
        let held: Vec<u64> = t.events.keys().copied().collect();
        let opening = OPENING_EVENTS as u64;
        let expected: Vec<u64> = (0..opening).chain(opening + 25..EVENT_WINDOW as u64 + 25).collect();
        assert_eq!(held, expected);
        let deep = {
            let mut v = json!("leaf");
            for _ in 0..12 {
                v = json!([v]);
            }
            v
        };
        let wide: Value = (0..80)
            .map(|n| (format!("k{n}"), json!(n)))
            .collect::<serde_json::Map<_, _>>()
            .into();
        let rendered = display_value(&json!({"nest": deep, "wide": wide, "passwd": "hunter2"}));
        assert!(rendered.contains("[depth limit]") || rendered.contains("[redacted]"));
        assert!(rendered.contains("[redacted]"));
        assert!(!rendered.contains("hunter2"));
        assert!(rendered.len() < 50_000);
    }

    fn event(seq: u64, kind: &str, payload: Value) -> Value {
        json!({
            "schemaVersion":27,
            "recordType":"mission.event",
            "event":{
                "sequence":seq,
                "occurredAt":"2026-01-01T00:00:01Z",
                "type":kind,
                "payload":payload
            }
        })
    }

    fn delta(seq: u64, text: &str, operation: &str, final_: bool) -> Value {
        event(
            seq,
            "message.delta",
            json!({
                "itemId":"answer",
                "operation":operation,
                "text":text,
                "final":final_
            }),
        )
    }

    fn write(path: &Path, records: &[Value]) {
        let text = records.iter().map(|r| format!("{r}\n")).collect::<String>();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn a_partial_line_completes_on_the_next_poll() {
        let temp = Temp::new();
        let path = temp.path("partial");
        write(&path, &[created("partial", "Synthetic prompt")]);
        let line = format!("{}\n", delta(1, "Synthetic answer", "append", true));
        let middle = line.len() / 2;
        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(&line.as_bytes()[..middle]).unwrap();

        let mut tail = Tail::new(&path, 0);
        assert_eq!(tail.poll().len(), 1);

        file.write_all(&line.as_bytes()[middle..]).unwrap();
        assert_eq!(tail.poll().len(), 1);
        assert!(tail.poll().is_empty());
    }

    #[test]
    fn a_turn_read_whole_stops_at_a_bad_line_or_a_two_megabyte_line() {
        // mission-store's reader (torn-ledger.test.ts): what follows a bad record is not kept, however good it looks.
        let temp = Temp::new();
        let bad: [&[u8]; 2] = [b"not json", &vec![b'x'; 2 * MAX_LINE]];
        for (i, line) in bad.into_iter().enumerate() {
            let path = temp.path(&format!("bad{i}"));
            write(&path, &[created(&format!("bad{i}"), "Synthetic prompt"), delta(1, "kept", "append", true)]);
            let mut file = OpenOptions::new().append(true).open(&path).unwrap();
            file.write_all(line).unwrap();
            file.write_all(b"\n").unwrap();
            writeln!(file, "{}", delta(2, " and not this", "append", true)).unwrap();

            let transcript = read_transcript(&path);
            assert_eq!(transcript.issues, [Issue::InvalidRecord]);
            assert_eq!(transcript.items.len(), 2);
            assert!(matches!(
                transcript.items.last(),
                Some(Item::Assistant { text, .. }) if text == "kept"
            ));
        }
    }

    #[test]
    fn deltas_follow_sequence_and_replace_semantics_without_duplication() {
        let temp = Temp::new();
        let path = temp.path("order");
        write(
            &path,
            &[
                created("order", "Synthetic prompt"),
                delta(4, "B", "append", true),
                delta(2, "A", "replace", false),
                delta(1, "discarded", "append", false),
            ],
        );
        let mut transcript = read_transcript(&path);
        assert!(matches!(
            transcript.items.last(),
            Some(Item::Assistant { text, r#final: true, .. }) if text == "AB"
        ));
        transcript.apply(vec![delta(4, "B", "append", true)]);
        assert!(matches!(
            transcript.items.last(),
            Some(Item::Assistant { text, .. }) if text == "AB"
        ));
    }

    #[test]
    fn running_and_finished_summaries_use_fifteen_minute_window_and_restarts() {
        let temp = Temp::new();
        write(&temp.path("live"), &[created("live", "Live")]);
        write(
            &temp.path("done"),
            &[
                created("done", "Done"),
                event(1, "run.completed", json!({})),
            ],
        );
        write(
            &temp.path("failed"),
            &[
                created("failed", "Failed"),
                event(1, "run.failed", json!({"message":"Synthetic failure"})),
            ],
        );
        write(
            &temp.path("restarted"),
            &[
                created("restarted", "Restarted"),
                event(1, "run.failed", json!({"message":"First failed"})),
                event(2, "run.started", json!({})),
            ],
        );
        write(
            &temp.path("recovered"),
            &[
                created("recovered", "Recovered"),
                event(1, "run.failed", json!({"message":"First failed"})),
                event(2, "run.completed", json!({})),
            ],
        );
        let list = list_recent(&temp.0, 10);
        assert!(
            list.iter()
                .find(|r| r.mission_id == "live")
                .unwrap()
                .running
        );
        assert!(
            !list
                .iter()
                .find(|r| r.mission_id == "done")
                .unwrap()
                .running
        );
        assert!(
            list.iter()
                .find(|r| r.mission_id == "failed")
                .unwrap()
                .failed
        );
        let restarted = list.iter().find(|r| r.mission_id == "restarted").unwrap();
        assert!(restarted.running && !restarted.failed);
        let recovered = list.iter().find(|r| r.mission_id == "recovered").unwrap();
        assert!(!recovered.running && !recovered.failed);

        let restarted_tx = read_transcript(temp.path("restarted"));
        assert!(restarted_tx.running && !restarted_tx.failed);
        let recovered_tx = read_transcript(temp.path("recovered"));
        assert!(!recovered_tx.running && !recovered_tx.failed);

        assert!(fresh(
            Some(SystemTime::now() - Duration::from_secs(121)),
            SystemTime::now(),
        ));
        assert!(!fresh(
            Some(SystemTime::now() - Duration::from_secs(15 * 60 + 1)),
            SystemTime::now(),
        ));
    }

    #[test]
    fn recent_order_is_mtime_order_and_titles_are_whole() {
        let temp = Temp::new();
        for (id, secs) in [("older", 10), ("newer", 20)] {
            let path = temp.path(id);
            write(&path, &[created(id, &"x".repeat(80))]);
            let file = OpenOptions::new().write(true).open(path).unwrap();
            file.set_times(
                fs::FileTimes::new()
                    .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(secs)),
            )
            .unwrap();
        }
        let list = list_recent(&temp.0, 1);
        assert_eq!(list.len(), 1);
        assert_eq!(list.first().unwrap().mission_id, "newer");
        // Not cut at 60 any more: the sidebar's column does the cutting (the-flat-sidebar-is-written-down).
        assert_eq!(list.first().unwrap().title, "x".repeat(80));
    }

    /// Electron's `a-path-only-message-is-titled-by-its-file.test.ts` case 3 (`App.tsx`'s
    /// `return pathOnlyTitle(trimmed) ?? trimmed`): a conversation whose first message is only a path is titled by
    /// the file, before the 60-character cut can take the file's name off the end.
    #[test]
    fn a_first_message_that_is_only_a_path_titles_the_conversation_by_its_file() {
        let temp = Temp::new();
        let path = temp.path("handoff");
        write(&path, &[created("handoff", "/Users/locust/work/locust-move/handoffs/HANDOFF-menu-bar-icon.md")]);
        let list = list_recent(&temp.0, 1);
        assert_eq!(list.first().unwrap().title, "HANDOFF-menu-bar-icon.md");
    }

    #[test]
    fn truncation_resets_tail_and_assistant_text_is_bounded() {
        let temp = Temp::new();
        let path = temp.path("reset");
        write(
            &path,
            &[created("reset", "Old"), delta(1, "old", "replace", true)],
        );
        let mut tail = Tail::new(&path, 0);
        tail.poll();

        write(&path, &[created("reset", "New")]);
        assert_eq!(tail.poll().len(), 1);
        assert!(tail.reset);

        // Fix 1: an offset smaller than the retained marker length must reset cleanly without underflow.
        tail.offset = 1;
        let records = tail.poll();
        assert_eq!(records.len(), 1);
        assert!(tail.reset);

        // Fix 1: a transient open error after reset must not lose the ability to recover on the next poll.
        let missing = temp.path("missing");
        let mut err_tail = Tail::new(&missing, 500);
        assert!(err_tail.poll().is_empty());
        assert_eq!(err_tail.error, Some(io::ErrorKind::NotFound));
        write(&missing, &[created("missing", "Recovered")]);
        assert_eq!(err_tail.poll().len(), 1);
        assert!(err_tail.reset);

        write(
            &path,
            &[
                created("reset", "New"),
                delta(1, &"x".repeat(MAX_ASSISTANT + 10), "replace", true),
            ],
        );
        let transcript = read_transcript(&path);
        assert!(matches!(
            transcript.items.last(),
            Some(Item::Assistant { text, .. }) if text.len() == MAX_ASSISTANT
        ));
    }

    // case: leads with the phase, swept, in the place of the word "starting" (the host's phase reaches the snapshot)
    #[test]
    fn a_launched_run_that_has_said_nothing_yet_reads_as_starting_its_runtime() {
        let temp = Temp::new();
        let mut first = created("m1", "Reply with one word");
        first["metadata"]["runtime"] = json!("opencode");
        write(&temp.path("m1"), &[first]);
        let snapshot = Session::new(temp.0.clone(), "m1".into()).poll().unwrap();
        assert!(snapshot.running);
        let live = snapshot.live.expect("a running turn has a live line");
        assert_eq!(crate::thread_view::sweep_text(&live.label), "Starting OpenCode\u{2026}");
        // Once the runtime speaks, the phase is gone.
        let mut started = created("m2", "Reply with one word");
        started["metadata"]["runtime"] = json!("codex");
        write(&temp.path("m2"), &[started, event(1, "run.started", json!({})), event(2, "step.started", json!({"stepKind": "reasoning", "itemId": "r"}))]);
        let live = Session::new(temp.0.clone(), "m2".into()).poll().unwrap().live.expect("still running");
        assert!(!live.label.contains("Starting Codex"), "{}", live.label);
        // A runtime Locust does not name keeps the word.
        let mut other = created("m3", "Reply with one word");
        other["metadata"]["runtime"] = json!("someone-else");
        write(&temp.path("m3"), &[other]);
        let live = Session::new(temp.0.clone(), "m3".into()).poll().unwrap().live.expect("running");
        assert_eq!(crate::thread_view::sweep_text(&live.label), "Starting\u{2026}");
    }

    #[test]
    fn reopened_mission_start_label_uses_the_shown_record_even_after_a_handoff() {
        let temp = Temp::new();
        let mut first = created("m1", "first ask");
        first["metadata"]["createdAt"] = json!("2025-01-01T09:15:00Z");
        write(&temp.path("m1"), &[first]);
        let mut handed = created("m2", "briefing text");
        handed["metadata"]["createdAt"] = json!("2026-09-02T23:25:00Z");
        handed["metadata"]["continuesFrom"] = json!({"missionId":"m1","reason":"route-switch"});
        write(&temp.path("m2"), &[handed]);
        let snapshot = Session::new(temp.0.clone(), "m2".into()).poll().unwrap();
        // The origin is still the first record, for readers of the whole conversation.
        assert_eq!(snapshot.started_at, "2025-01-01T09:15:00Z");
        // App.tsx:631–641,668–692,10720–10724 (3f8b2e0b2):
        // Started formats the reopened mission, not the first in the chain.
        assert_eq!(snapshot.started_label, crate::time_marker::started_label(
            "2026-09-02T23:25:00Z", chrono::Local::now().naive_local()));
    }

    #[test]
    fn the_session_stitches_a_midrun_handoff_but_preserves_a_reply_switch() {
        let temp = Temp::new();
        write(&temp.path("m1"), &[created("m1", "first ask"), delta(1, "first answer", "replace", true), event(2, "run.completed", json!({}))]);
        let mut second = created("m2", "second ask");
        second["metadata"]["continuesFrom"] = json!({"missionId":"m1","reason":"follow-up"});
        write(&temp.path("m2"), &[second, delta(1, "before handoff", "replace", true)]);
        let mut handed = created("m5", "briefing text");
        handed["metadata"]["continuesFrom"] = json!({"missionId":"m2","reason":"route-switch"});
        write(&temp.path("m5"), &[handed, delta(1, "after handoff", "replace", true)]);
        let snapshot = Session::new(temp.0.clone(), "m5".into()).poll().unwrap();
        let prompts = snapshot.items.iter().filter_map(|i| if let Item::User(s)=i {Some(s.as_str())}else{None}).collect::<Vec<_>>();
        assert_eq!(prompts, ["first ask", "second ask"]);
        assert_eq!(snapshot.turn_metas.iter().map(|m|m.mission_id.as_str()).collect::<Vec<_>>(), ["m1", "m5"]);
        assert_eq!(snapshot.items.iter().filter(|i|matches!(i,Item::Handoff{..})).count(),1);
        let mut reply = created("s2", "You are continuing a conversation another agent (Codex) started.\n\nThe person now asks:\n\nWhat was the word?");
        reply["metadata"]["continuesFrom"] = json!({"missionId":"m5","reason":"route-switch"});
        write(&temp.path("s2"), &[reply]);
        let snapshot = Session::new(temp.0.clone(), "s2".into()).poll().unwrap();
        let prompts = snapshot.items.iter().filter_map(|i| if let Item::User(s)=i {Some(s.as_str())}else{None}).collect::<Vec<_>>();
        assert_eq!(prompts, ["first ask", "second ask", "What was the word?"]);
    }

    #[test]
    fn continuation_sessions_include_all_prompts_and_newest_answers() {
        let temp = Temp::new();
        write(
            &temp.path("root"),
            &[
                created("root", "First synthetic prompt"),
                delta(1, "First answer", "replace", true),
                event(2, "run.completed", json!({})),
            ],
        );
        let mut child = created("child", "Second synthetic prompt");
        child["metadata"]["continuesFrom"] = json!({"missionId":"root","reason":"follow-up"});
        write(
            &temp.path("child"),
            &[child, delta(1, "Second answer", "replace", true)],
        );

        let mut session = Session::new(temp.0.clone(), "root".into());
        let snapshot = session.poll().unwrap();
        assert_eq!(snapshot.tip, "child");
        assert_eq!(
            snapshot
                .items
                .iter()
                .filter(|i| matches!(i, Item::User(_)))
                .count(),
            2,
        );
        assert!(snapshot.running);
    }

    #[test]
    fn nonzero_offset_recovers_partial_line_and_sessions_drain_parent_and_follow_anchor_branch() {
        let temp = Temp::new();
        let partial_path = temp.path("offset_partial");
        write(&partial_path, &[created("offset_partial", "Prompt")]);
        let line = format!("{}\n", delta(1, "Completed after offset", "replace", true));
        let half = line.len() / 2;
        let mut file = OpenOptions::new().append(true).open(&partial_path).unwrap();
        file.write_all(&line.as_bytes()[..half]).unwrap();
        let start_offset = file.metadata().unwrap().len();

        // Fix 5 (Finding 7): starting a Tail at EOF of a half-written line completes that line on the next write.
        let mut tail = Tail::new(&partial_path, start_offset);
        assert!(tail.poll().is_empty());
        file.write_all(&line.as_bytes()[half..]).unwrap();
        let records = tail.poll();
        assert_eq!(records.len(), 1);

        // Fix 5: when a parent finishes in the same scan window a child appears, parent tail records are still drained.
        let branch_dir = Temp::new();
        write(&branch_dir.path("root"), &[created("root", "Root prompt")]);
        let mut session = Session::new(branch_dir.0.clone(), "root".into());
        assert_eq!(session.poll().unwrap().items.len(), 1);

        write(
            &branch_dir.path("root"),
            &[
                created("root", "Root prompt"),
                delta(1, "Root final answer", "replace", true),
                event(2, "run.completed", json!({})),
            ],
        );
        let mut branch_a = created("branch_a", "Branch A prompt");
        branch_a["metadata"]["continuesFrom"] = json!({"missionId":"root"});
        write(
            &branch_dir.path("branch_a"),
            &[
                branch_a,
                delta(1, "Branch A answer", "replace", true),
                event(2, "run.completed", json!({})),
            ],
        );
        let mut branch_b = created("branch_b", "Branch B prompt");
        branch_b["metadata"]["continuesFrom"] = json!({"missionId":"root"});
        write(
            &branch_dir.path("branch_b"),
            &[branch_b, delta(1, "Branch B answer", "replace", true)],
        );
        let file_a = OpenOptions::new()
            .write(true)
            .open(branch_dir.path("branch_a"))
            .unwrap();
        file_a
            .set_times(
                fs::FileTimes::new().set_modified(SystemTime::now() - Duration::from_secs(30)),
            )
            .unwrap();
        let mut leaf_a = created("leaf_a", "Leaf A prompt");
        leaf_a["metadata"]["continuesFrom"] = json!({"missionId":"branch_a"});
        write(
            &branch_dir.path("leaf_a"),
            &[leaf_a, delta(1, "Leaf A answer", "replace", true)],
        );

        // Poll `session` (anchored at root, after advancing scan window) to verify root's final answer was drained.
        session.scanned = None;
        let root_snap = session.poll().unwrap();
        assert!(root_snap.items.iter().any(|i| matches!(
            i,
            Item::Assistant { text, .. } if text == "Root final answer"
        )));

        // Fix 5: opening `branch_a` must follow `root -> branch_a -> leaf_a`, not sibling `branch_b`.
        let mut anchored = Session::new(branch_dir.0.clone(), "branch_a".into());
        let snap = anchored.poll().unwrap();
        assert_eq!(snap.tip, "leaf_a");
        assert!(snap.items.iter().any(|i| matches!(
            i,
            Item::Assistant { text, .. } if text == "Branch A answer"
        )));
        assert!(snap.items.iter().any(|i| matches!(
            i,
            Item::Assistant { text, .. } if text == "Leaf A answer"
        )));
        assert!(!snap.items.iter().any(|i| matches!(
            i,
            Item::Assistant { text, .. } if text == "Branch B answer"
        )));
    }

    // apps/desktop/src/renderer/src/the-terminal-turns-are-drawn-as-yours.test.tsx:130–139;
    // App.tsx:571–575, 612, 627. Native clones metadata at the actual Session polling boundary.
    // case: keeps the flag on every copy of a turn the window makes, the one a reply carries included
    #[test]
    fn reopening_a_joined_terminal_reply_keeps_the_runtime_on_both_turn_copies() {
        use crate::conversation_turns::{in_terminal, TerminalSeam, terminal_seam_before};
        let dir = Temp::new();
        let mut entry = created("terminal_first", "Run it here.");
        entry["metadata"]["runtime"] = json!("claude");
        entry["metadata"]["startedBy"] = json!({"kind":"terminal","exchange":1});
        let mut reply = created("terminal_reply", "And verify it.");
        reply["metadata"]["runtime"] = json!("claude");
        reply["metadata"]["startedBy"] = json!({"kind":"terminal","exchange":2});
        reply["metadata"]["createdAt"] = json!("2026-01-01T00:00:01Z");
        reply["metadata"]["continuesFrom"] = json!({"missionId":"terminal_first","reason":"follow-up"});
        write(&dir.path("terminal_first"), &[entry, event(1, "run.completed", json!({}))]);
        write(&dir.path("terminal_reply"), &[reply, event(1, "run.completed", json!({}))]);
        for anchor in ["terminal_first", "terminal_reply"] {
            let snapshot = Session::new(dir.0.clone(), anchor.into()).poll().unwrap();
            assert_eq!(snapshot.tip, "terminal_reply");
            assert_eq!(snapshot.turn_metas.iter().map(in_terminal).collect::<Vec<_>>(),
                [Some("claude"), Some("claude")], "both earlier and continuing copies keep their terminal identity");
            let entering = in_terminal(&snapshot.turn_metas[0]);
            assert_eq!(terminal_seam_before(None, entering), Some(TerminalSeam::Into("claude".into())));
            assert_eq!(terminal_seam_before(entering, in_terminal(&snapshot.turn_metas[1])), None,
                "the copied reply does not insert a false Back in Locust seam");
        }
    }

    fn set_modified(path: &Path, ago: Duration) {
        let file = OpenOptions::new().write(true).open(path).unwrap();
        file.set_times(fs::FileTimes::new().set_modified(SystemTime::now() - ago))
            .unwrap();
    }

    #[test]
    fn a_turn_whose_engine_is_gone_reads_as_stopped_at_once() {
        // E5: the engine process that ran it died, so its ledger has no ending and was written just now.
        let mut child=crate::process_identity::tests::HeldPeer::new();
        let gone=child.mission();
        child.release();
        let temp=Temp::new();
        write(&temp.path(&gone), &[created(&gone, "Prompt"), delta(1, "Partial", "append", false)]);
        let snapshot = Session::new(temp.0.clone(), gone.clone()).poll().unwrap();
        assert!(!snapshot.running, "its engine is gone, so it is not running, though it was written just now");
        // A turn of an actual process that is still there reads as running.
        let child=crate::process_identity::tests::HeldPeer::new();
        let alive=child.mission();
        write(&temp.path(&alive), &[created(&alive, "Prompt"), delta(1, "Partial", "append", false)]);
        assert!(Session::new(temp.0.clone(), alive).poll().unwrap().running);
    }

    /// The window's Run it again (`runAgainOffer`) asks whether the tip ever reached its runtime.
    #[test]
    fn a_failed_run_that_never_reached_its_runtime_says_so_on_the_snapshot() {
        let temp = Temp::new();
        write(&temp.path("never"), &[created("never", "Check the migration."),
            event(1, "run.failed", json!({"message": "The CLI refused its arguments."}))]);
        let snapshot = Session::new(temp.0.clone(), "never".into()).poll().unwrap();
        assert!(snapshot.failed && snapshot.never_started && !snapshot.damaged);
        write(&temp.path("began"), &[created("began", "Check the migration."),
            event(1, "run.started", json!({"runtimeThreadId": "thread_1"})), event(2, "run.failed", json!({}))]);
        let snapshot = Session::new(temp.0.clone(), "began".into()).poll().unwrap();
        assert!(snapshot.failed && !snapshot.never_started);
    }

    #[test]
    fn a_quiet_tip_is_not_ended_until_the_ledger_says_so() {
        let temp = Temp::new();
        write(
            &temp.path("quiet"),
            &[
                created("quiet", "Prompt"),
                delta(1, "Partial", "append", false),
            ],
        );
        set_modified(&temp.path("quiet"), ACTIVE_WINDOW + Duration::from_secs(60));

        let mut session = Session::new(temp.0.clone(), "quiet".into());
        let snapshot = session.poll().unwrap();
        // Snapshot::running goes false after the 15-minute window; the run has not ended.
        assert!(!snapshot.running && !snapshot.failed);
        assert!(snapshot.interrupted);
        assert!(!session.tip_ended());
        assert!(session.tip_quiet(SystemTime::now()).unwrap() >= ACTIVE_WINDOW);

        write(
            &temp.path("quiet"),
            &[
                created("quiet", "Prompt"),
                delta(1, "Partial", "append", false),
                event(2, "run.completed", json!({})),
            ],
        );
        session.poll().unwrap();
        assert!(session.tip_ended());
        assert!(session.tip_quiet(SystemTime::now()).unwrap() < ACTIVE_WINDOW);

        // A failed run has ended too.
        write(
            &temp.path("failed"),
            &[
                created("failed", "Prompt"),
                event(1, "run.failed", json!({"message":"Synthetic failure"})),
            ],
        );
        let mut failed = Session::new(temp.0.clone(), "failed".into());
        assert!(failed.poll().unwrap().failed);
        assert!(failed.tip_ended());
    }

    #[test]
    fn a_failed_run_says_the_runtimes_own_last_word_and_a_providers_error_as_a_sentence() {
        let temp = Temp::new();
        write(
            &temp.path("shrug"),
            &[
                created("shrug", "Prompt"),
                event(1, "run.failed", json!({"message":"Codex invocation did not complete successfully","process":{"stderr":"Not inside a trusted directory.\n"}})),
            ],
        );
        let notes = |id: &str| -> Vec<String> {
            let snapshot = Session::new(temp.0.clone(), id.into()).poll().unwrap();
            snapshot.items.iter().filter_map(|i| match i { Item::Note { level, text } if level == "error" => Some(text.clone()), _ => None }).collect()
        };
        assert_eq!(notes("shrug"), vec!["Codex invocation did not complete successfully The runtime's own last word was: Not inside a trusted directory."]);
        // The mission's runtime names the provider (created() is a Codex mission).
        write(
            &temp.path("provider"),
            &[created("provider", "Prompt"), event(1, "run.failed", json!({"message":"{\"error\":{\"message\":\"Too many requests\"},\"status\":429}"}))],
        );
        assert_eq!(notes("provider"), vec!["OpenAI rate limited this request. Wait a while, or pick another model and send again."]);
        // A failure with no words draws no card, whatever stderr said.
        write(&temp.path("empty"), &[created("empty", "Prompt"), event(1, "run.failed", json!({"message":"  ","process":{"stderr":"boom"}}))]);
        assert!(notes("empty").is_empty());
    }

    #[test]
    fn set_rescan_defers_the_folder_scan_of_a_running_tip() {
        let temp = Temp::new();
        write(&temp.path("root"), &[created("root", "Root prompt")]);
        let mut session = Session::new(temp.0.clone(), "root".into());
        assert_eq!(session.rescan(), RESCAN);
        session.set_rescan(Duration::from_secs(3600));
        assert_eq!(session.poll().unwrap().tip, "root");

        let mut child = created("child", "Follow-up");
        child["metadata"]["continuesFrom"] = json!({"missionId":"root"});
        write(&temp.path("child"), &[child]);
        // Within the interval the running tip is not re-listed, so the child is unseen.
        assert_eq!(session.poll().unwrap().tip, "root");
        session.set_rescan(Duration::ZERO);
        assert_eq!(session.poll().unwrap().tip, "child");
    }

    // Open the real directory for a timestamp-only fixture edit. Win32
    // needs backup semantics for directory handles, plus WRITE_ATTRIBUTES
    // for SetFileTime. The same directory is changed, not a fake probe.
    fn mark_folder(dir:&Path, at:SystemTime) {
        #[cfg(windows)]
        let file={
            use std::os::windows::fs::OpenOptionsExt;
            fs::OpenOptions::new().read(true).access_mode(0x180)
                .custom_flags(0x02000000).open(dir).unwrap()
        };
        #[cfg(not(windows))]
        let file=fs::File::open(dir).unwrap();
        file.set_modified(at).unwrap();
        assert_eq!(fs::metadata(dir).unwrap().modified().unwrap(),at,"the fixture's actual directory stamp");
    }
    /// Sets a folder's last change back, as if its last file had been made a while ago.
    fn age_folder(dir: &Path, by: Duration) {
        // NTFS stamps are 100 ns; use a representable exact value here so
        // the positive timestamp assertion does not depend on rounding.
        let secs=(SystemTime::now()-by).duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs();
        mark_folder(dir,SystemTime::UNIX_EPOCH+Duration::from_secs(secs));
    }

    #[test]
    fn an_ended_conversation_left_open_is_not_scanned_or_rebuilt_again_until_its_folder_changes() {
        // SOAK-NOTES row 5: an idle poll of an open conversation read only what is new, not the whole conversation.
        let temp = Temp::new();
        write(&temp.path("root"), &[created("root", "Root prompt"), event(1, "run.completed", json!({}))]);
        age_folder(&temp.0, Duration::from_secs(10));
        let mut session = Session::new(temp.0.clone(), "root".into());
        let first = session.poll().unwrap();
        assert_eq!((first.tip.as_str(), first.running, session.scans), ("root", false, 1));
        for _ in 0..3 {
            assert_eq!(session.poll().unwrap(), first, "nothing new: the same snapshot");
        }
        assert_eq!(session.scans, 1, "an unchanged folder is not listed again for an ended tip");
        assert_eq!(session.builds, 1, "nor is the snapshot built again from every turn");

        // A follow-up is a new file: the folder changes, and the next poll finds it at once.
        let mut child = created("child", "Follow-up");
        child["metadata"]["continuesFrom"] = json!({"missionId":"root"});
        write(&temp.path("child"), &[child]);
        let next = session.poll().unwrap();
        assert_eq!((next.tip.as_str(), session.scans, session.builds), ("child", 2, 2));
        assert_ne!(next, first);
    }

    #[test]
    fn job216_disk_probe_matches_the_sessions_exact_file_and_folder_checks() {
        let temp = Temp::new();
        write(&temp.path("root"), &[created("root", "Question"), event(1, "run.completed", json!({}))]);
        age_folder(&temp.0, Duration::from_secs(10));
        let mut session = Session::new(temp.0.clone(), "root".into());
        session.poll().unwrap();
        let probe = session.disk_probe();
        assert!(session.holds_disk_probe(&probe));
        assert_eq!(probe.changed_on_disk(), session.changed_on_disk());
        assert!(!probe.changed_on_disk());
        // Append to the same record without changing its parent folder.
        let mut file = fs::OpenOptions::new().append(true).open(temp.path("root")).unwrap();
        writeln!(file, "{}", event(2, "message.delta", json!({"itemId":"late", "operation":"append", "text":"Later words.", "final":true}))).unwrap();
        drop(file);
        assert!(probe.changed_on_disk());
        assert!(session.changed_on_disk());
        session.poll().unwrap();
        assert!(!session.holds_disk_probe(&probe), "a refreshed Session has another exact receipt");
        let probe = session.disk_probe();
        assert_eq!(probe.changed_on_disk(), session.changed_on_disk());
        assert!(!probe.changed_on_disk());

        // The anchor is unchanged but a follow-up file changes its folder.
        let mut child = created("child", "Follow-up");
        child["metadata"]["continuesFrom"] = json!({"missionId":"root"});
        write(&temp.path("child"), &[child, event(1, "run.completed", json!({}))]);
        assert!(probe.changed_on_disk());
        assert!(session.changed_on_disk());
        age_folder(&temp.0, Duration::from_secs(5));
        session.poll().unwrap();
        let probe = session.disk_probe();
        assert!(session.holds_disk_probe(&probe));
        assert!(!probe.changed_on_disk());
        let folder_time = fs::metadata(&temp.0).unwrap().modified().unwrap();
        fs::remove_file(temp.path("root")).unwrap();
        // Hold the folder stamp unchanged: the missing-file clause itself,
        // not the new directory mtime, must cause the probe to ask again.
        mark_folder(&temp.0,folder_time);
        assert!(probe.changed_on_disk(), "a missing file asks for a real reread, never an empty snapshot");
        assert_eq!(probe.changed_on_disk(), session.changed_on_disk());
    }

    #[test]
    fn a_running_tip_is_read_again_on_every_poll() {
        // A running tip goes quiet or loses its engine with the clock alone:
        // read its file every time, even if no visible field needs rebuilding.
        let temp = Temp::new();
        write(&temp.path("root"), &[created("root", "Root prompt")]);
        age_folder(&temp.0, Duration::from_secs(10));
        let mut session = Session::new(temp.0.clone(), "root".into());
        assert!(session.poll().unwrap().running);
        assert!(session.poll().unwrap().running);
        assert_eq!(session.tip_reads, 2, "the active ledger was read on both observations");
        assert_eq!(session.builds, 1, "unchanged content needs no assembly");
    }

    #[test]
    fn a_folder_changed_within_its_timestamp_granule_of_the_scan_is_scanned_again() {
        // A file made in the same tick as the scan could leave the folder's time unchanged: such a scan is not trusted.
        let temp = Temp::new();
        write(&temp.path("root"), &[created("root", "Root prompt"), event(1, "run.completed", json!({}))]);
        let mut session = Session::new(temp.0.clone(), "root".into());
        session.poll().unwrap();
        session.poll().unwrap();
        assert_eq!(session.scans, 2, "the folder changed just before the scan, so it is listed again");
        // A whole-second time is read as a coarse clock: 1.5 s after it is still within its granule.
        let whole = SystemTime::UNIX_EPOCH + Duration::from_secs(SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs() - 60);
        mark_folder(&temp.0,whole);
        session.folders_seen = vec![Some(whole)];
        session.scan_began = Some(whole + Duration::from_millis(1500));
        assert!(!session.folders_unchanged());
        session.scan_began = Some(whole + Duration::from_millis(2000));
        assert!(session.folders_unchanged());
    }

    #[test]
    fn dir_listed_tells_a_missing_folder_from_a_missing_file() {
        let temp = Temp::new();
        let mut nowhere = Session::new(temp.0.join("nope"), "root".into());
        assert!(nowhere.poll().is_err());
        assert!(!nowhere.dir_listed());

        let mut absent = Session::new(temp.0.clone(), "root".into());
        assert_eq!(absent.poll().unwrap_err().kind(), io::ErrorKind::NotFound);
        assert!(absent.dir_listed());
    }

    /// Reads every REAL ledger on this computer and prints only counts, never text. Run by hand:
    /// `cargo test --release real_ledgers -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_ledgers_parse_without_printing_text() {
        assert_eq!(
            std::env::var("LOCUST_REAL_LEDGERS").ok().as_deref(),
            Some("1"),
            "set LOCUST_REAL_LEDGERS=1 to run this real test"
        );
        let root = crate::engine::default_data_folder()
            .expect("Real ledger test requires a data folder")
            .join("mission-ledger");
        let started = Instant::now();
        let (
            mut files,
            mut no_meta,
            mut errors,
            mut users,
            mut assistants,
            mut tools,
            mut plans,
            mut notes,
        ) = (0, 0, 0, 0, 0, 0, 0, 0);
        let (mut biggest, mut running) = (0usize, 0usize);
        for entry in fs::read_dir(&root).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }
            files += 1;
            let t = read_transcript(&path);
            if t.metadata.is_none() {
                no_meta += 1;
            }
            if t.error.is_some() {
                errors += 1;
            }
            if t.running {
                running += 1;
            }
            for item in &t.items {
                match item {
                    Item::User(_) => users += 1,
                    Item::Assistant { text, .. } => {
                        assistants += 1;
                        biggest = biggest.max(text.chars().count());
                    }
                    Item::Tool { .. } => tools += 1,
                    Item::Plan { .. } => plans += 1,
                    Item::Thought { .. } => notes += 1,
                    Item::Note { .. } | Item::Limit { .. } => notes += 1,
                    Item::Handoff { .. } | Item::SaidMidTurn { .. } | Item::Trace(_) | Item::CarryOn { .. } | Item::CheckFix { .. } | Item::EditCheck { .. } => {}
                }
            }
        }
        let recent = list_recent(&root, 50);
        eprintln!("files {files}, no metadata {no_meta}, read errors {errors}, running {running}");
        eprintln!(
            "items: user {users}, assistant {assistants}, tool {tools}, plan {plans}, note {notes}; longest answer {biggest} chars"
        );
        eprintln!(
            "recent list: {} rows, {} with a title, took {:?}",
            recent.len(),
            recent.iter().filter(|r| r.title != "Untitled").count(),
            started.elapsed()
        );
        assert!(biggest <= MAX_ASSISTANT);
    }
}

#[cfg(test)]
mod carry_tests {
    use super::*;
    use serde_json::json;
    fn transcript(events: Vec<(&str, Value)>) -> Transcript {
        let mut t = Transcript::default();
        let mut records = vec![
            json!({"recordType":"mission.created","metadata":{"missionId":"synthetic-turn","prompt":"Synthetic prompt"}}),
        ];
        records.extend(events.into_iter().enumerate().map(|(i, (kind, payload))| json!({"recordType":"mission.event","event":{"sequence": i, "type":kind,"payload":payload}})));
        t.apply(records);
        t
    }
    fn has_card(t: &Transcript) -> bool {
        t.items.iter().any(|i| matches!(i, Item::CarryOn { .. }))
    }
    #[test]
    fn carry_card_requires_limit_or_provider_failure_and_clears_when_finished_or_carried_on() {
        assert!(has_card(&transcript(vec![(
            "route.limit_detected",
            json!({})
        )])));
        assert!(has_card(&transcript(vec![(
            "run.failed",
            json!({"detail":"Plan limit reached"})
        )])));
        assert!(has_card(&transcript(vec![(
            "run.failed",
            json!({"detail":"Provider unavailable"})
        )])));
        assert!(!has_card(&transcript(vec![(
            "run.failed",
            json!({"detail":"Invalid folder"})
        )])));
        assert!(!has_card(&transcript(vec![("run.cancelled", json!({}))])));
        assert!(!has_card(&transcript(vec![
            ("route.limit_detected", json!({})),
            ("run.completed", json!({}))
        ])));
        assert!(!has_card(&transcript(vec![
            ("run.completed", json!({})),
            ("route.limit_detected", json!({}))
        ])));
        assert!(!has_card(&transcript(vec![
            ("run.cancelled", json!({})),
            ("route.limit_detected", json!({}))
        ])));
        assert!(!has_card(&transcript(vec![
            ("route.limit_detected", json!({})),
            ("run.started", json!({}))
        ])));

        // Non-object event or payload in direct Transcript::apply never panics.
        let mut malformed = Transcript::default();
        malformed.apply(vec![
            json!({"recordType":"mission.created","metadata":{"missionId":"safe","prompt":"Prompt"}}),
            json!({"recordType":"mission.event","event":["not-an-object"]}),
            json!({"recordType":"mission.event","event":{"sequence":1,"type":"message.delta","payload":"not-an-object"}}),
        ]);
        assert_eq!(malformed.items, vec![Item::User("Prompt".into())]);

        // Once a stopped turn is carried on into a child mission file, the parent's CarryOn card is hidden.
        let temp = tests::Temp::new();
        let parent_path = temp.0.join("turn_1.jsonl");
        let child_path = temp.0.join("turn_2.jsonl");
        std::fs::write(&parent_path, format!(
            "{}\n{}\n",
            json!({"schemaVersion":27,"recordType":"mission.created","metadata":{"missionId":"turn_1","prompt":"First","runtime":"claude","model":"opus","createdAt":"2026-01-01T00:00:00Z"}}),
            json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":1,"occurredAt":"2026-01-01T00:00:01Z","type":"route.limit_detected","payload":{"message":"Plan limit reached"}}}),
        )).unwrap();
        let mut session = Session::new(temp.0.clone(), "turn_1".into());
        let first = session.poll().unwrap();
        assert!(first.items.iter().any(
            |i| matches!(i, Item::CarryOn { conversation_id, .. } if conversation_id == "turn_1")
        ));
        assert!(!list_recent(&temp.0, 5)[0].running);

        std::fs::write(&child_path, format!(
            "{}\n{}\n",
            json!({"schemaVersion":27,"recordType":"mission.created","metadata":{"missionId":"turn_2","prompt":"Carry on","runtime":"codex","model":"gpt-6.1-sol","createdAt":"2026-01-01T00:00:02Z","continuesFrom":{"missionId":"turn_1","reason":"carry-on"}}}),
            json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":1,"occurredAt":"2026-01-01T00:00:03Z","type":"message.delta","payload":{"itemId":"m2","operation":"replace","text":"Continued answer","final":true}}}),
        )).unwrap();
        let second = session.poll().unwrap();
        assert_eq!(second.tip, "turn_2");
        assert!(
            !second
                .items
                .iter()
                .any(|i| matches!(i, Item::CarryOn { .. })),
            "carried-on turn must not keep its CarryOn card"
        );
    }
    #[test]
    fn cancelled_turn_says_stopped() {
        let t = transcript(vec![("run.cancelled", json!({}))]);
        assert!(
            t.items
                .iter()
                .any(|i| matches!(i, Item::Note { text, .. } if text == "Stopped"))
        );
    }
    #[test]
    fn job222_panel_starter_is_valid_only_for_its_own_read_only_slot() {
        for kind in ["commit-draft", "walkthrough", "panel-once"] {
            let metadata = json!({"startedBy":{"kind":kind},"panelSlot":true,"mode":"ask","sandbox":"read-only"});
            assert!(validate_metadata_fields(&metadata).is_ok());
            assert!(!written_by_its_version(26,&metadata));
            assert!(written_by_its_version(27,&metadata));
            for (key,value) in [("panelSlot",json!(false)),("mode",json!("accept-edits")),
                ("sandbox",json!("workspace-write")),("continuesFrom",json!({"missionId":"m_prior"})),
                ("startedBy",json!({"kind":kind,"unrelated":"not a panel field"})),
                ("startedBy",json!({"kind":"fixture-not-panel"}))] {
                let mut invalid=metadata.clone();
                invalid[key]=value;
                assert_eq!(validate_metadata_fields(&invalid),Err("Mission starter is invalid"),"{invalid}");
            }
        }
    }

    #[test]
    fn decode_and_recover_enforce_metadata_and_peer_version_gates() {
        let bad_meta = json!({"schemaVersion":10,"recordType":"mission.created","ledgerSequence":1,"occurredAt":"2026-08-31T16:00:00.000Z","metadata":{"missionId":"m1","prompt":"p","runtime":"codex","model":"account-default","createdAt":"2026-08-31T16:00:00.000Z","startedBy":{"kind":"relay","hop":0}}});
        assert!(decode_value(bad_meta).is_none());
        let v1_head = json!({"schemaVersion":1,"recordType":"mission.created","ledgerSequence":1,"occurredAt":"2026-08-31T16:00:00.000Z","metadata":{"missionId":"m1","prompt":"p","runtime":"codex","model":"account-default","sandbox":"read-only","createdAt":"2026-08-31T16:00:00.000Z"}});
        let v1_peer = json!({"schemaVersion":1,"recordType":"mission.peer","ledgerSequence":2,"occurredAt":"2026-08-31T16:00:00.000Z","link":{"direction":"received","messageId":"wm_1","peerTeammateId":"tm_1","occurredAt":"2026-08-31T16:00:00.000Z"}});
        let bytes = format!("{v1_head}\n{v1_peer}\n");
        let rec = recover(bytes.as_bytes());
        assert_eq!(rec.records.len(), 1);
        assert_eq!(rec.issues, vec![Issue::InvalidRecord]);
        let future = json!({"schemaVersion":99,"recordType":"mission.created","ledgerSequence":1,"metadata":{"missionId":"m2","prompt":"p","runtime":"codex","model":"account-default","createdAt":"2026-08-31T16:00:00.000Z"}});
        let fut = recover(format!("{future}\n").as_bytes());
        assert!(fut.unreadable);
        assert_eq!(fut.issues, vec![Issue::UnsupportedSchema]);
        let dir = std::env::temp_dir().join(format!("locust-recency-{}", crate::invariants::unique_nanos()));
        std::fs::create_dir_all(&dir).unwrap();
        let base = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_788_000_000);
        for (idx, (id, at)) in [("mission_a", "2026-08-31T10:00:00.000Z"), ("mission_b", "2026-08-31T12:00:00.000Z"), ("mission_c", "2026-08-31T11:00:00.000Z")].into_iter().enumerate() {
            let line = json!({"schemaVersion":27,"recordType":"mission.created","ledgerSequence":1,"occurredAt":at,"metadata":{"missionId":id,"prompt":"p","runtime":"codex","model":"account-default","createdAt":at}});
            let p = dir.join(format!("{id}.jsonl"));
            std::fs::write(&p, format!("{line}\n")).unwrap();
            std::fs::OpenOptions::new().write(true).open(&p).unwrap().set_modified(base + std::time::Duration::from_secs(idx as u64)).unwrap();
        }
        let ids: Vec<String> = try_list_recent(&dir, 2).unwrap().into_iter().map(|s| s.mission_id).collect();
        assert_eq!(ids, ["mission_b", "mission_c"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
#[path = "thought_folds_to_one_line_tests.rs"]
mod thought_folds_to_one_line_tests;

#[cfg(test)]
#[path = "a_turn_that_answered_in_a_block_is_not_silent_tests.rs"]
mod a_turn_that_answered_in_a_block_is_not_silent_tests;

#[cfg(test)]
#[path = "fall_off_tests.rs"]
mod fall_off_tests;

#[cfg(test)]
#[path = "torn_ledger_tests.rs"]
pub(crate) mod torn_ledger_tests;

#[cfg(test)]
#[path = "read_headers_tests.rs"]
mod read_headers_tests;

#[cfg(test)]
#[path = "saved_turn_last_tests.rs"]
mod saved_turn_last_tests;

#[cfg(test)]
#[path = "restated_reply_tests.rs"]
mod restated_reply_tests;

#[cfg(test)]
#[path = "mission_view_row_projection_sweep_tests.rs"]
mod mission_view_row_projection_sweep_tests;

#[cfg(test)]
#[allow(dead_code, reason = "Used by the eager projection regression break")]
fn clone_projection_event(event: &Value) -> Value {
    #[cfg(test)]
    PROJECTION_CLONES.set(PROJECTION_CLONES.get() + 1);
    event.clone()
}

#[cfg(test)]
thread_local! {
    static PROJECTION_CLONES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

// case: apps/desktop/src/renderer/src/missionView.ts:1827
#[test]
fn applying_a_streamed_tool_turn_borrows_projection_event_payloads() {
    let mut transcript = Transcript::default();
    PROJECTION_CLONES.set(0);
    transcript.apply((1..=32).map(|n| serde_json::json!({"event": {
        "sequence":n, "type":"tool.started", "occurredAt":"2026-08-31T16:00:00.000Z",
        "payload":{"itemId":format!("tool-{n}"), "name":"shell", "command":"pwd"}
    }})).collect());
    assert!(transcript.items.iter().any(|item| matches!(item, Item::Trace(_))));
    assert_eq!(PROJECTION_CLONES.get(), 0, "projection readers must borrow all 32 held payloads");
}

#[cfg(test)]
#[path = "only_words_arrived_tests.rs"]
mod only_words_arrived_tests;
