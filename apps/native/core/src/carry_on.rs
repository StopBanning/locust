//! CARRYING A CONVERSATION ON TO ANOTHER AGENT (shared/carry-on.ts, main/carry-on.ts, main/handoff.ts and
//! mission-store's checkpoint.ts).
//!
//! A turn whose plan ran out, whose provider failed before it did anything, or whose process died can be carried on
//! by another agent the person (or an app) picks. The new turn continues the conversation on the new agent, cold, with
//! a brief of the work so far: the task, the turns before it, the actions that never reported back (to be checked,
//! never redone blind), the actions that finished, and the previous agent's last words. The stopped turn is
//! reconciled first into a checkpoint derived from its ledger alone.
//!
//! A reply on another agent takes the same path with the person's words as the latest instruction.

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// runtimes.ts DISPLAY_NAMES: the agent's name in Locust's sentences.
pub fn display_name(runtime: &str) -> &str {
    match runtime {
        "codex" => "Codex CLI",
        "claude" => "Claude Code",
        "cursor" => "Cursor Agent",
        "gemini" => "Gemini CLI",
        "opencode" => "OpenCode",
        "copilot" => "Copilot CLI",
        "antigravity" => "Antigravity",
        "muse" => "Muse Code",
        "apple" => "Apple Intelligence",
        "kilo" => "Kilo",
        "acp" => "Your own agent",
        other => other,
    }
}

/// Why a stopped turn can be carried on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// Its account's usage ran out.
    Plan,
    /// Its provider, sign-in or network failed before it ran any tool.
    Provider,
    /// Its process or protocol failed.
    Process,
}

impl Reason {
    pub(crate) const fn word(self) -> &'static str {
        match self {
            Self::Plan => "plan",
            Self::Provider => "provider",
            Self::Process => "process",
        }
    }
}

fn kind(event: &Value) -> Option<&str> {
    event["payload"]["kind"].as_str()
}

/// planRanOut: the agent's limit (`quota-exhausted`), with no completion after it.
pub fn plan_ran_out(events: &[Value]) -> bool {
    let mut limited = false;
    for e in events {
        if (e["type"] == "route.limit_detected" || e["type"] == "run.failed") && kind(e) == Some("quota-exhausted")
            && !crate::ledger::codex_account_quota_meter(e)
        {
            limited = true;
        } else if e["type"] == "run.completed" {
            limited = false;
        }
    }
    limited
}

const PROVIDER_TROUBLE: [&str; 16] = [
    r"(?i)\bat capacity\b",
    r"(?i)\boverloaded\b",
    r"(?i)\btemporarily unavailable\b",
    r"(?i)\bservice unavailable\b",
    r"(?i)\bhttp\s*(?:500|502|503|504|529)\b",
    r"(?i)\binternal server error\b",
    r"(?i)\bbad gateway\b",
    r"(?i)\bgateway time-?out\b",
    r"(?i)\bstream disconnected before completion\b",
    r"\b(?:ECONNREFUSED|ECONNRESET|ENOTFOUND|ETIMEDOUT|EAI_AGAIN|ENETUNREACH)\b",
    r"(?i)\bfetch failed\b",
    r"(?i)\bsocket hang up\b",
    r"(?i)\bnetwork (?:error|is unreachable)\b",
    r"(?i)\bgetaddrinfo\b",
    r"(?i)\b(?:unable|failed) to connect\b",
    r"(?i)\bconnection (?:refused|reset|error|timed out)\b",
];

/// providerFailedFirst: failed on its provider, sign-in or network before it ran any tool at all.
pub fn provider_failed_first(events: &[Value]) -> bool {
    let mut failed: Option<&Value> = None;
    for e in events {
        if matches!(e["type"].as_str(), Some("tool.started" | "tool.completed" | "tool.failed")) {
            return false;
        }
        if e["type"] == "run.completed" {
            failed = None;
        } else if e["type"] == "run.failed" {
            failed = Some(&e["payload"]);
        }
    }
    let Some(p) = failed else { return false };
    match p["kind"].as_str() {
        Some("authentication-failed" | "temporary-rate-limit") => return true,
        Some("unknown" | "process-failed") => {}
        _ => return false,
    }
    let stderr_last = p["process"]["stderr"]
        .as_str()
        .and_then(|s| s.lines().map(str::trim).rfind(|l| !l.is_empty()))
        .unwrap_or("");
    let said = [p["message"].as_str().unwrap_or(""), stderr_last];
    said.iter().any(|t| PROVIDER_TROUBLE.iter().any(|p| crate::invariants::regex(p).is_match(t)))
}

/// carryOnReason: plan, provider before tools, or a crashed process; never a finished, stopped or refused turn.
pub fn carry_on_reason(events: &[Value]) -> Option<Reason> {
    let terminal = events
        .iter()
        .rev()
        .find(|e| matches!(e["type"].as_str(), Some("run.failed" | "run.completed" | "run.cancelled")));
    let message = terminal.and_then(|e| e["payload"]["message"].as_str()).unwrap_or("");
    // Some adapters describe a host permission refusal as process-failed. That is not a crashed process.
    let refused = terminal.and_then(kind) == Some("safety-blocked")
        || crate::invariants::regex(r"(?i)(?:refusal|refused to|request (?:was )?refused|safety|not allow|does not allow|denied|outside the folder)")
            .is_match(message);
    if terminal.is_some_and(|e| e["type"] == "run.completed" || e["type"] == "run.cancelled") || refused {
        return None;
    }
    if plan_ran_out(events) {
        return Some(Reason::Plan);
    }
    if provider_failed_first(events) {
        return Some(Reason::Provider);
    }
    (terminal.is_some_and(|e| e["type"] == "run.failed") && matches!(terminal.and_then(kind), Some("process-failed" | "protocol-mismatch")))
        .then_some(Reason::Process)
}

/// The phase a turn's ledger ended in, read from its last terminal event: `completed`, `cancelled` or `failed`, or None
/// while it has none.
pub fn phase_of(events: &[Value]) -> Option<&'static str> {
    events.iter().rev().find_map(|e| match e["type"].as_str() {
        Some("run.completed") => Some("completed"),
        Some("run.cancelled") => Some("cancelled"),
        Some("run.failed") => Some("failed"),
        _ => None,
    })
}

/// stoppedFor: why a turn that ended in `phase` can be carried on. A finished or stopped turn never is.
pub fn stopped_for(phase: Option<&str>, events: &[Value]) -> Option<Reason> {
    if matches!(phase, Some("completed" | "cancelled")) {
        return None;
    }
    carry_on_reason(events)
}

/// endedOnPlanLimit: stopped, not finished, and its events say the plan ran out.
pub fn ended_on_plan_limit(phase: Option<&str>, events: &[Value]) -> bool {
    stopped_for(phase, events) == Some(Reason::Plan)
}

/// carryOnRefusal: Approve each needs an agent that stops and asks; one that cannot is not carried to at all.
pub fn carry_on_refusal(mode: &str, to: &str) -> Option<String> {
    // Antigravity over `agy acp` (27 Nov 2026); an agy without it is refused Approve each where the command is made.
    if mode != "approve-each" || matches!(to, "codex" | "opencode" | "copilot" | "antigravity") {
        return None;
    }
    Some(format!("{} cannot ask before each action, so this turn was not carried on there.", display_name(to)))
}

/// carryOnPrompt: the carried-on turn's instruction, under the summary of what was done. Locust's words.
pub fn carry_on_prompt(from: &str, reason: Reason) -> String {
    let name = display_name(from);
    match reason {
        Reason::Process => format!(
            "{name} stopped because its process failed. Carry on from the recorded work. Reconcile any action without a confirmed result using receipts and idempotency keys before proceeding; never retry an irreversible action with an uncertain result."
        ),
        Reason::Provider => format!(
            "{name} stopped on an error from its provider before it did anything. Do the task from the start, the way the task asks."
        ),
        Reason::Plan => format!(
            "{name} ran out of its plan's usage before it finished. Carry on with the task from where it stopped: what it already did is above, so finish what is left, the way the task asks."
        ),
    }
}

/// A TURN CUT OFF WHEN LOCUST CLOSED (0.882): it started, recorded no ending, and nothing runs it now.
/// The caller says the turn is not running: a live turn looks the same in the record.
pub fn cut_off_mid_turn(phase: Option<&str>, events: &[Value]) -> bool {
    matches!(phase, None | Some("interrupted"))
        && events.iter().any(|e| e["type"] == "run.started")
        && !events.iter().any(|e| matches!(e["type"].as_str(), Some("run.completed" | "run.failed" | "run.cancelled")))
}

/// What a turn carried on after Locust closed under it is told: the process-failed words, for the same reason.
pub fn cut_off_prompt(from: &str) -> String {
    format!(
        "{} stopped when Locust closed while it was working. Carry on from the recorded work. Reconcile any action without a confirmed result using receipts and idempotency keys before proceeding; never retry an irreversible action with an uncertain result.",
        display_name(from)
    )
}

/// What an app's carry-on may add to the card's press (0.882).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CarryOnAlso {
    pub cut_off: bool,
    pub message: Option<String>,
    /// An explicitly selected added account for the carried turn.
    pub account: Option<String>,
}

/// The prompt and cut-off flag decided for a carry-on (main/carry-on.ts `carry`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CarryDecision {
    pub prompt: String,
    pub cut_off: bool,
    /// The name shared by the prompt, the card and the saved carry-on divider.
    pub(crate) reason: Option<Reason>,
}

/// Decide whether a turn may be carried on to `to_runtime` in `mode`, and what prompt it gets (main/carry-on.ts).
pub fn carry_decision(
    phase: Option<&str>,
    events: &[Value],
    from: &str,
    to_runtime: &str,
    mode: &str,
    also: &CarryOnAlso,
) -> Result<CarryDecision, String> {
    carry_decision_with_account(phase, events, from, to_runtime, mode, also, None)
}

pub(crate) fn carry_decision_with_account(
    phase: Option<&str>, events: &[Value], from: &str, to_runtime: &str, mode: &str, also: &CarryOnAlso, spent_account: Option<&str>,
) -> Result<CarryDecision, String> {
    let reason = stopped_for(phase, events);
    let cut_off = reason.is_none() && also.cut_off && cut_off_mid_turn(phase, events);
    let finished = reason.is_none()
        && !cut_off
        && also.message.is_some()
        && matches!(phase, Some("completed" | "cancelled"));
    if reason.is_none() && !cut_off && !finished {
        return Err(if matches!(phase, Some("completed" | "cancelled")) {
            "This turn finished, so there is nothing to carry on. To move the conversation to another agent, give a message for its next turn too.".into()
        } else {
            "This turn did not stop on its plan running out or its provider or process failing, so there is nothing to carry on.".into()
        });
    }
    // carry-on.ts `sameAccount`: a failed or a finished turn may move to another account of its agent too, not only one whose
    // plan ran out.
    let other_account = also.account.as_deref()
        .is_some_and(|id| crate::agent_accounts::is_account_id(id) && Some(id) != spent_account);
    if to_runtime == from && !cut_off && !other_account {
        let name = display_name(from);
        return Err(if finished {
            format!("{name} already runs this conversation: send it the message instead.")
        } else if reason == Some(Reason::Plan) {
            format!("{name} is the agent whose plan ran out.")
        } else {
            format!("{name} is the agent that just failed.")
        });
    }
    if let Some(refused) = carry_on_refusal(mode, to_runtime) {
        return Err(refused);
    }
    let said = if finished {
        None
    } else if let Some(r) = reason {
        Some(carry_on_prompt(from, r))
    } else {
        Some(cut_off_prompt(from))
    };
    let prompt = match (said, also.message.as_deref()) {
        (None, Some(msg)) => msg.to_owned(),
        (Some(s), None) => s,
        (Some(s), Some(msg)) => format!("{s}\n\n{msg}"),
        (None, None) => unreachable!("finished requires a message"),
    };
    Ok(CarryDecision { prompt, cut_off, reason })
}

/// howTurnEnded: how a turn that did not finish ended, in the brief's words.
pub fn how_turn_ended(events: &[Value]) -> Option<&'static str> {
    let end = events
        .iter()
        .rev()
        .find(|e| matches!(e["type"].as_str(), Some("run.completed" | "run.failed" | "run.cancelled")))?;
    match end["type"].as_str() {
        Some("run.completed") => None,
        Some("run.cancelled") => Some("the person stopped it"),
        _ => Some(match kind(end) {
            Some("quota-exhausted") => "its usage limit was reached",
            Some("temporary-rate-limit") => "its provider was turning requests away",
            _ => "it failed",
        }),
    }
}

/// The turn's last complete answer, its appends joined (checkpoint.ts assistantSummaryFor, unbounded).
pub fn latest_final(events: &[Value]) -> Option<String> {
    let mut buffers: Vec<(String, String)> = Vec::new();
    let mut latest = None;
    for e in events.iter().filter(|e| e["type"] == "message.delta") {
        let p = &e["payload"];
        let item = p["itemId"].as_str().unwrap_or_default();
        let piece = p["text"].as_str().unwrap_or_default();
        let at = match buffers.iter().position(|(i, _)| i == item) {
            Some(at) => at,
            None => {
                buffers.push((item.to_owned(), String::new()));
                buffers.len() - 1
            }
        };
        if p["operation"] == "replace" {
            buffers[at].1 = piece.to_owned();
        } else {
            buffers[at].1.push_str(piece);
        }
        if p["final"] == true {
            latest = Some(buffers[at].1.clone());
        }
    }
    latest
}

/// The agents the native engine can run on this computer: each whose program is found.
pub fn installed_runtimes() -> Vec<String> {
    [("claude", "claude"), ("codex", "codex"), ("cursor", "cursor-agent"), ("copilot", "copilot"), ("antigravity", "agy"), ("muse", "muse"), ("opencode", "opencode"), ("kilo", "kilo")]
        .iter()
        .filter(|(_, program)| crate::runtime::discovery::find_named(program).is_ok())
        .map(|(runtime, _)| (*runtime).to_owned())
        .collect()
}

/// CARRY_ON_ORDER: the agents Locust suggests, best first, when the person has picked none.
pub const CARRY_ON_ORDER: [&str; 7] = ["claude", "codex", "cursor", "copilot", "antigravity", "muse", "opencode"];

/// The person's pick in Settings (`planRunsOut`): the agent, its model, and whether to carry on without a press.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanRunsOut {
    pub runtime: String,
    pub model: Option<String>,
    pub automatic: bool,
}

/// parsedPlanRunsOut: only a known agent that can run a turn.
pub fn parse_plan_runs_out(value: &Value) -> Option<PlanRunsOut> {
    let runtime = value["runtime"].as_str()?;
    if !matches!(runtime, "codex" | "claude" | "cursor" | "opencode" | "copilot" | "antigravity" | "muse" | "kilo" | "acp") {
        return None;
    }
    let model = value["model"].as_str().filter(|m| !m.is_empty() && m.len() <= 200 && *m != "account-default").map(str::to_owned);
    Some(PlanRunsOut { runtime: runtime.to_owned(), model, automatic: value["automatic"] == true })
}

/// carryOnOffer: the agent the stopped turn's card offers, the person's pick when it can run, else the first in
/// `CARRY_ON_ORDER` that can.
pub fn carry_on_offer(from: &str, chosen: Option<&PlanRunsOut>, ready: &[String]) -> Option<(String, Option<String>)> {
    if let Some(c) = chosen
        && c.runtime != from
        && ready.contains(&c.runtime)
    {
        return Some((c.runtime.clone(), c.model.clone()));
    }
    CARRY_ON_ORDER.iter().find(|r| **r != from && ready.iter().any(|x| x == *r)).map(|r| ((*r).to_owned(), None))
}

/// The card's sentence for why a turn stopped (Thread.tsx).
pub fn stopped_sentence(from: &str, why: &str) -> String {
    let name = display_name(from);
    match why {
        "provider" => format!("{name} stopped on an error before it did anything, so another agent can do the task from the start."),
        "process" => format!("{name} stopped because its process failed. The next agent is told to reconcile unfinished actions before carrying on."),
        _ => format!("{name} ran out of its plan. What it did is kept, and the next agent is told what was done and what is left."),
    }
}

// ---- the checkpoint ------------------------------------------------------------------------------------------------

pub const MAX_CHECKPOINT_SUMMARY_LENGTH: usize = 4000;
pub const MAX_SETTLED_NAMES: usize = 40;
pub const MAX_UNSETTLED_ACTIONS: usize = 64;

/// actionNameOf: a finished action named by what it ran.
fn action_name(p: &Value) -> String {
    let (tool_kind, name) = (p["toolKind"].as_str().unwrap_or(""), p["name"].as_str().unwrap_or(""));
    let head = if name == tool_kind { name.to_owned() } else { format!("{tool_kind}: {name}") };
    let what = p["command"].as_str().or_else(|| p["title"].as_str()).map(|w| w.split_whitespace().collect::<Vec<_>>().join(" "));
    let full = match what {
        Some(w) if !w.is_empty() && w != name => format!("{head}: {w}"),
        _ => head,
    };
    // checkpoint.ts `.slice(0, 300)` counts UTF-16 units, as the reader does.
    crate::ledger_write::utf16_cut(&full, 300)
}

/// reconcileMission: the checkpoint a stopped turn gets, from its ledger alone. `incomplete` is a ledger that stopped
/// short of its end when read, which is never safe to resume from.
pub fn reconcile(metadata: &Value, events: &[Value], incomplete: bool, reason: &str, epoch: u64, created_at: &str) -> Value {
    let mut open: Vec<(String, Value)> = Vec::new();
    let mut settled: Vec<String> = Vec::new();
    let mut started: Vec<(String, String)> = Vec::new();
    for e in events {
        let p = &e["payload"];
        let item = p["itemId"].as_str().unwrap_or_default().to_owned();
        if e["type"] == "tool.started" {
            started.retain(|(i, _)| *i != item);
            started.push((item.clone(), action_name(p)));
            open.retain(|(i, _)| *i != item);
            open.push((
                item.clone(),
                json!({"itemId": item, "toolKind": p["toolKind"], "name": p["name"], "startedAt": e["occurredAt"], "startedAtSequence": e["sequence"]}),
            ));
            continue;
        }
        if e["type"] != "tool.completed" && e["type"] != "tool.failed" {
            continue;
        }
        open.retain(|(i, _)| *i != item);
        if !settled.contains(&item) {
            settled.push(item);
        }
    }
    let mut unsettled: Vec<Value> = open.into_iter().map(|(_, a)| a).collect();
    unsettled.sort_by_key(|a| a["startedAtSequence"].as_u64().unwrap_or(0));
    unsettled.truncate(MAX_UNSETTLED_ACTIONS);
    let (safety, why) = if incomplete {
        ("unsafe", "The mission ledger stopped short of its end during recovery, so the recorded history is incomplete.".to_owned())
    } else if unsettled.len() == 1 {
        ("approval-required", "One action started and never reported an outcome, so whether it took effect is unknown.".to_owned())
    } else if !unsettled.is_empty() {
        ("approval-required", format!("{} actions started and never reported an outcome, so whether they took effect is unknown.", unsettled.len()))
    } else {
        ("safe", "Every recorded action reported an outcome and the ledger was read to its end.".to_owned())
    };
    let names: Vec<String> = settled.iter().filter_map(|id| started.iter().find(|(i, _)| i == id).map(|(_, n)| n.clone())).collect();
    let names = names[names.len().saturating_sub(MAX_SETTLED_NAMES)..].to_vec();
    let mut digest = Sha256::new();
    for e in events {
        digest.update(format!(
            "{}\u{1f}{}\u{1f}{}\u{1f}",
            e["sequence"].as_u64().unwrap_or(0),
            e["id"].as_str().unwrap_or(""),
            e["type"].as_str().unwrap_or("")
        ));
    }
    // boundedSummary counts UTF-16 units, as the reader does: a reply full of emoji still gives a checkpoint it keeps.
    let summary = crate::ledger_write::utf16_cut(&latest_final(events).unwrap_or_default().replace('\0', ""), MAX_CHECKPOINT_SUMMARY_LENGTH);
    let mut checkpoint = json!({
        "schemaVersion": 1,
        "missionId": metadata["missionId"],
        "runId": metadata["runId"],
        "epoch": epoch,
        "reason": reason,
        "reconciledThroughSequence": events.last().and_then(|e| e["sequence"].as_u64()).unwrap_or(0),
        "settledActions": settled,
        "settledNames": names,
        "unsettledActions": unsettled,
        "resumeSafety": safety,
        "safetyReason": why,
        "transcriptDigest": format!("{:x}", digest.finalize()),
        "assistantSummary": summary,
        "createdAt": created_at
    });
    if let Some(thread) = events.iter().find_map(|e| e["runtimeThreadId"].as_str().or_else(|| e["payload"]["runtimeThreadId"].as_str())) {
        checkpoint["runtimeThreadId"] = json!(thread);
    }
    checkpoint
}

// ---- the brief -----------------------------------------------------------------------------------------------------

/// MAX_HANDOFF_PROMPT_LENGTH: the composer's bound.
pub const MAX_HANDOFF_PROMPT_LENGTH: usize = 8000;
pub(crate) const NOTICE_BUDGET: usize = 120;
const ASKED_CHARS: usize = 240;
const ANSWERED_CHARS: usize = 360;
/// The optional sections in the order they are kept: the first given up is the last here (OPTIONAL_SECTION_NAMES).
pub(crate) const KEEP_ORDER: [&str; 4] = ["unsettled", "settled", "summary", "earlier"];
/// Sections the person can opt to leave out of a manual runtime-switch briefing.
pub const DROPPABLE_SECTION_NAMES: [&str; 3] = ["earlier", "settled", "summary"];

/// Describe dropped handoff sections in the person's words (`leftOutInWords`).
pub fn left_out_in_words(names: &[String]) -> String {
    let words: Vec<String> = names
        .iter()
        .map(|name| match name.as_str() {
            "earlier" => "the earlier messages".to_owned(),
            "settled" => "the steps it finished".to_owned(),
            "summary" => "its last reply".to_owned(),
            "unsettled" => "the steps that never reported back".to_owned(),
            "task" => "part of the task".to_owned(),
            other => other.to_owned(),
        })
        .collect();
    if words.len() <= 1 {
        words.join("")
    } else {
        format!(
            "{} and {}",
            words[..words.len() - 1].join(", "),
            words.last().map(String::as_str).unwrap_or("")
        )
    }
}

/// One earlier turn of the conversation, oldest first.
#[derive(Debug, Clone, PartialEq)]
pub struct EarlierTurn {
    pub asked: String,
    pub answered: Option<String>,
}

/// The brief a carried-on (or switched) turn starts with.
#[derive(Debug, Clone, PartialEq)]
pub struct Briefing {
    pub prompt: String,
    /// Sections left out to fit the bound, in the order they were dropped.
    pub omitted: Vec<String>,
    /// The sections carried, in reading order, the person's next words left out (`kept`): the preview under the box
    /// reads these, so they are the sections actually in the prompt.
    pub kept: Vec<String>,
    pub task_clipped: bool,
    /// The sections the person chose to leave out (`leftOutByYou`), in reading order: only those that were there to
    /// leave out and may be left out.
    pub left_out_by_you: Vec<String>,
}

/// What the window sent as the person's choice, kept to the sections that may be left out, in their order
/// (`chosenLeaveOut`).
pub fn chosen_leave_out(value: &serde_json::Value) -> Vec<String> {
    let Some(sent) = value.as_array() else { return Vec::new() };
    DROPPABLE_SECTION_NAMES.iter().filter(|name| sent.iter().any(|s| s.as_str() == Some(**name))).map(|name| (*name).to_owned()).collect()
}

/// omissionNotice: the sections given up for room, named.
pub(crate) fn omission_notice<S: AsRef<str>>(omitted: &[S]) -> String {
    format!("(Some handoff detail did not fit and was left out: {}.)", omitted.iter().map(AsRef::as_ref).collect::<Vec<_>>().join(", "))
}

/// The person's own choice, named as such so it is never read as a gap in the record (`choiceNotice`).
pub fn choice_notice(left_out: &[String]) -> String {
    format!("(The person chose to leave out {}.)", left_out_in_words(left_out))
}

fn len(s: &str) -> usize {
    s.encode_utf16().count()
}

fn clipped(text: &str, limit: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= limit {
        return flat;
    }
    format!("{}\u{2026}", flat.chars().take(limit - 1).collect::<String>().trim_end())
}

fn bullets(lines: &[String]) -> String {
    lines.iter().map(|l| format!("- {l}")).collect::<Vec<_>>().join("\n")
}

/// handoff.ts `composeColdFollowUp`: a turn whose runtime could not resume the conversation is told what was said,
/// oldest first, newest kept when it does not all fit. `edited` is a rewind (0.498).
pub fn compose_cold_follow_up(earlier: &[EarlierTurn], next: &str, edited: bool) -> String {
    // A turn with no words of its own on record is not quoted as if it had some.
    let mut lines: Vec<String> = earlier
        .iter()
        .filter(|t| !t.asked.trim().is_empty())
        .map(|t| {
            let asked = clipped(&t.asked, ASKED_CHARS);
            match t.answered.as_deref().filter(|a| !a.trim().is_empty()) {
                None => format!("Asked: \"{asked}\" -- no reply was recorded."),
                Some(a) => format!("Asked: \"{asked}\" -- answered: \"{}\"", clipped(a, ANSWERED_CHARS)),
            }
        })
        .collect();
    let room = MAX_HANDOFF_PROMPT_LENGTH.saturating_sub(next.chars().count() + 400);
    while !lines.is_empty() && lines.join("\n").chars().count() > room {
        lines.remove(0);
    }
    if lines.is_empty() {
        return next.to_owned();
    }
    let opening = if edited {
        "The person went back to an earlier point in this conversation and changed their message there. What was said before that point, oldest first:"
    } else {
        "This conversation has earlier turns, but not in your session: it could not be resumed. What was said, oldest first:"
    };
    format!("{opening}\n\n{}\n\nThe person now asks:\n\n{next}", bullets(&lines))
}

struct Section {
    name: &'static str,
    text: String,
    shrink: Option<Box<dyn Fn(usize) -> Option<String>>>,
}

/// newestThatFit: the most recent items whose section fits `room`, at least one.
fn newest_that_fit(lines: &[String], room: usize, text: &dyn Fn(&[String], usize) -> String) -> Option<String> {
    (1..lines.len()).rev().map(|keep| text(&lines[lines.len() - keep..], lines.len() - keep)).find(|c| len(c) <= room)
}

fn earlier_text(kept: &[String], left: usize) -> String {
    let mut parts = Vec::new();
    if left > 0 {
        parts.push(format!("- ({left} earlier {} not listed here)", if left == 1 { "turn is" } else { "turns are" }));
    }
    parts.push(bullets(kept));
    format!("Earlier in this conversation, oldest first:\n{}", parts.join("\n"))
}

fn settled_text(shown: &[String], dropped: usize, unnamed: usize, capped: bool) -> String {
    let mut parts = Vec::new();
    if !shown.is_empty() {
        parts.push(bullets(shown));
    }
    let plural = |n: usize| if n == 1 { "action" } else { "actions" };
    if dropped > 0 {
        let n = dropped + if capped { unnamed } else { 0 };
        parts.push(format!("- and {n} earlier {}, not listed here", plural(n)));
    }
    if unnamed > 0 && !(dropped > 0 && capped) {
        parts.push(if capped {
            format!("- and {unnamed} earlier {}, not listed here", plural(unnamed))
        } else {
            format!("- {unnamed} {}{} whose details were not recorded", if shown.is_empty() { "" } else { "other " }, plural(unnamed))
        });
    }
    format!("These actions reported finishing before the stop:\n{}", parts.join("\n"))
}

/// A LONG CONVERSATION GOES TO ANOTHER MODEL BY FILE, NOT BY REFUSAL (Electron's `long-task-file.ts`, 0.513). Past
/// this a task is written whole to `.locust/attachments/`, quoted from in the brief, and handed over as a file.
pub const TASK_INLINE_LIMIT: usize = 2_500;
/// How much of a long task the brief quotes before naming its file.
const TASK_QUOTED_CHARS: usize = 1_200;

/// Where a long task would go, without writing it: for a preview of the brief (`longTaskFilePath`).
pub fn long_task_file_path(task: &str, mission: &str) -> Option<String> {
    if task.encode_utf16().count() <= TASK_INLINE_LIMIT {
        return None;
    }
    let id_ok = (1..=128).contains(&mission.len()) && mission.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    id_ok.then(|| format!("{}/conversation-{mission}.md", crate::attachments::ATTACHMENT_DIR))
}

/// Write a long task whole into the project's `.locust/attachments/`, kept out of git (`longTaskFile`). Answers its
/// project-relative path, or None when it fits inline or could not be written: the brief is then made as before.
pub fn long_task_file(task: &str, project: &std::path::Path, mission: &str) -> Option<String> {
    let path = long_task_file_path(task, mission)?;
    std::fs::create_dir_all(project.join(crate::attachments::ATTACHMENT_DIR)).ok()?;
    std::fs::write(project.join(&path), format!("{task}\n")).ok()?;
    crate::attachments_for_run::keep_out_of_git(project);
    Some(path)
}

fn file_task_excerpt(original: &str, units: usize) -> String {
    let prefix: Vec<u16> = original.encode_utf16().take(units).collect();
    String::from_utf16_lossy(&prefix).trim_end().to_owned()
}

/// A shorter quote is not a shorter task: the runtime still gets the entire file.
/// Give only that quote's space back, without taking space from the new ask or
/// changing which optional sections are charged first.
fn shorten_file_task_quote(task: &mut String, original: &str, needed: usize) -> Option<usize> {
    let excerpt = file_task_excerpt(original, TASK_QUOTED_CHARS);
    let quote = format!("\n\n{excerpt}…\n\n[That is only its start.");
    let at = task.find(&quote)? + 2;
    let quote_units = len(&excerpt);
    let room = quote_units.checked_sub(needed).filter(|room| *room > 0)?;
    let shorter = file_task_excerpt(original, room);
    let saved = quote_units.checked_sub(len(&shorter)).filter(|saved| *saved >= needed)?;
    task.replace_range(at..at + excerpt.len(), &shorter);
    Some(saved)
}

fn sections_for(original: &str, checkpoint: &Value, from: &str, next: Option<&str>, earlier: &[EarlierTurn], ended: Option<&str>, task_file: Option<&str>) -> Vec<Section> {
    let unsettled = checkpoint["unsettledActions"].as_array().cloned().unwrap_or_default();
    let next = next.map(str::trim).filter(|n| !n.is_empty());
    let clean = next.is_some() && unsettled.is_empty();
    // A long task by file: its start here, the whole of it in the file the brief is handed, so nothing is cut or refused.
    let quoted;
    let original = match task_file {
        None => original,
        Some(file) => {
            quoted = format!(
                "{}\u{2026}\n\n[That is only its start. The whole of it, as written, is in the file `{file}` you were handed above. Read that file before you do anything else.]",
                file_task_excerpt(original, TASK_QUOTED_CHARS)
            );
            quoted.as_str()
        }
    };
    let task = if clean {
        match ended {
            None => format!("You are taking over this conversation from another agent ({from}), which finished its last turn. The last thing it was asked was:\n\n{original}"),
            Some(how) => format!("You are taking over this conversation from another agent ({from}), whose last turn ended before it finished: {how}. The last thing it was asked was:\n\n{original}"),
        }
    } else {
        format!("You are continuing work that another agent ({from}) started and stopped partway through. The original task was:\n\n{original}")
    };
    let mut sections = vec![Section { name: "task", text: task, shrink: None }];
    if !earlier.is_empty() {
        let lines: Vec<String> = earlier
            .iter()
            .map(|t| {
                let asked = clipped(&t.asked, ASKED_CHARS);
                match t.answered.as_deref().filter(|a| !a.trim().is_empty()) {
                    None => format!("Asked: \"{asked}\" -- no reply was recorded."),
                    Some(a) => format!("Asked: \"{asked}\" -- answered: \"{}\"", clipped(a, ANSWERED_CHARS)),
                }
            })
            .collect();
        let shrink_lines = lines.clone();
        sections.push(Section {
            name: "earlier",
            text: earlier_text(&lines, 0),
            shrink: Some(Box::new(move |room| newest_that_fit(&shrink_lines, room, &earlier_text))),
        });
    }
    if !unsettled.is_empty() {
        let lines: Vec<String> = unsettled
            .iter()
            .map(|a| format!("{}: {}", a["toolKind"].as_str().unwrap_or(""), a["name"].as_str().unwrap_or("")))
            .collect();
        sections.push(Section {
            name: "unsettled",
            text: format!(
                "These actions STARTED and never reported back. Whether each took effect is unknown. Check the current state before you redo or build on any of them:\n{}",
                bullets(&lines)
            ),
            shrink: None,
        });
    }
    let settled = checkpoint["settledActions"].as_array().map(|a| a.len()).unwrap_or(0);
    if settled > 0 {
        let names: Vec<String> =
            checkpoint["settledNames"].as_array().into_iter().flatten().filter_map(|n| n.as_str().map(str::to_owned)).collect();
        let unnamed = settled - names.len().min(settled);
        let capped = names.len() >= MAX_SETTLED_NAMES;
        let shrink = (names.len() >= 2).then(|| {
            let names = names.clone();
            Box::new(move |room: usize| newest_that_fit(&names, room, &|shown: &[String], dropped| settled_text(shown, dropped, unnamed, capped)))
                as Box<dyn Fn(usize) -> Option<String>>
        });
        sections.push(Section { name: "settled", text: settled_text(&names, 0, unnamed, capped), shrink });
    }
    let summary = checkpoint["assistantSummary"].as_str().unwrap_or("").trim();
    if !summary.is_empty() {
        sections.push(Section { name: "summary", text: format!("What the previous agent said it had done:\n\n{summary}"), shrink: None });
    }
    if let Some(next) = next {
        sections.push(Section { name: "next", text: format!("The person now asks:\n\n{next}"), shrink: None });
    }
    sections
}

/// composeHandoffPrompt, without a long task's file or the person's own leave-outs.
/// None when even the task and the person's words cannot fit.
pub fn compose_handoff_prompt(original: &str, checkpoint: &Value, from: &str, next: Option<&str>, earlier: &[EarlierTurn], ended: Option<&str>) -> Option<Briefing> {
    compose_handoff_prompt_with(original, checkpoint, from, next, earlier, ended, &[])
}

/// Same as `compose_handoff_prompt`, omitting any droppable section names listed in `left_out_by_you`.
pub fn compose_handoff_prompt_with(
    original: &str,
    checkpoint: &Value,
    from: &str,
    next: Option<&str>,
    earlier: &[EarlierTurn],
    ended: Option<&str>,
    left_out_by_you: &[String],
) -> Option<Briefing> {
    compose_handoff_brief(original, checkpoint, from, next, earlier, ended, left_out_by_you, None)
}

/// The whole composer (`composeHandoffPrompt`): `task_file`, a long task's project-relative file, is quoted from and
/// never clipped, and room is kept for the line that hands it over, which the caller puts in front.
#[allow(clippy::too_many_arguments)]
pub fn compose_handoff_brief(
    original: &str,
    checkpoint: &Value,
    from: &str,
    next: Option<&str>,
    earlier: &[EarlierTurn],
    ended: Option<&str>,
    left_out_by_you: &[String],
    task_file: Option<&str>,
) -> Option<Briefing> {
    let mut sections = sections_for(original, checkpoint, from, next, earlier, ended, task_file);
    let chosen: Vec<String> = sections
        .iter()
        .filter(|s| DROPPABLE_SECTION_NAMES.contains(&s.name) && left_out_by_you.iter().any(|l| l == s.name))
        .map(|s| s.name.to_owned())
        .collect();
    sections.retain(|s| !chosen.iter().any(|c| c == s.name));
    // Said in the brief, as a gap that did not fit is: the new runtime is told it has less than the whole story.
    let chosen_notice = if chosen.is_empty() { String::new() } else { format!("\n\n{}", choice_notice(&chosen)) };
    let file_line = task_file.map_or(0, |file| len(&crate::attachments::with_attachments("x", &[file.to_owned()])));
    let budget = MAX_HANDOFF_PROMPT_LENGTH - if sections.len() > 1 { NOTICE_BUDGET } else { 0 } - file_line - len(&chosen_notice);
    let mandatory_cost = |sections: &[Section]| -> usize {
        sections
            .iter()
            .filter(|s| s.name == "task" || s.name == "next")
            .enumerate()
            .map(|(i, s)| len(&s.text) + if i == 0 { 0 } else { 2 })
            .sum()
    };
    let mut used = mandatory_cost(&sections);
    let mut task_clipped = false;
    if used > budget {
        // A long task gives up its end beside the person's new words; alone, half a task is a run on the wrong one.
        if !sections.iter().any(|s| s.name == "next") {
            return None;
        }
        let at = sections.iter().position(|s| s.name == "task")?;
        let over = used - budget;
        let task_len = len(&sections[at].text);
        let notice = |cut: usize| format!("\n\n[The original task continues for {cut} more characters that did not fit here. Ask the person if the part above is not enough.]");
        let room = task_len.checked_sub(over + len(&notice(task_len)))?;
        if room < 200 {
            return None;
        }
        let units: Vec<u16> = sections[at].text.encode_utf16().take(room).collect();
        let head = String::from_utf16_lossy(&units);
        sections[at].text = format!("{}{}", head.trim_end(), notice(task_len - room));
        task_clipped = true;
        used = mandatory_cost(&sections);
        if used > budget {
            return None;
        }
    }
    let mut kept: Vec<&'static str> = vec!["task", "next"];
    let mut omitted = Vec::new();
    for name in KEEP_ORDER {
        let Some(at) = sections.iter().position(|s| s.name == name) else { continue };
        let cost = len(&sections[at].text) + 2;
        // Handoff.ts:332–360,397–399 still owns priority. When the task has a
        // whole file, its preview is the only thing we shorten to fit a last reply.
        if name == "summary" && task_file.is_some() && !task_clipped && used + cost > budget
            && let Some(task) = sections.iter_mut().find(|section| section.name == "task")
            && let Some(saved) = shorten_file_task_quote(&mut task.text, original, used + cost - budget)
        {
            used -= saved;
        }
        if used + cost > budget {
            let smaller = sections[at].shrink.as_ref().and_then(|f| f(budget.saturating_sub(used + 2)));
            if let Some(smaller) = smaller {
                used += len(&smaller) + 2;
                sections[at].text = smaller;
                kept.push(name);
                continue;
            }
            omitted.push(name.to_owned());
            continue;
        }
        kept.push(name);
        used += cost;
    }
    let texts: Vec<&str> = sections.iter().filter(|s| kept.contains(&s.name)).map(|s| s.text.as_str()).collect();
    let kept_names: Vec<String> =
        sections.iter().filter(|s| kept.contains(&s.name) && s.name != "next").map(|s| s.name.to_owned()).collect();
    if texts.is_empty() {
        return None;
    }
    let mut prompt = texts.join("\n\n");
    if !omitted.is_empty() {
        prompt.push_str(&format!("\n\n{}", omission_notice(&omitted)));
    }
    prompt.push_str(&chosen_notice);
    Some(Briefing { prompt, omitted, kept: kept_names, task_clipped, left_out_by_you: chosen })
}

#[cfg(test)]
#[path = "carry_on_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "handoff_electron_tests.rs"]
mod handoff_electron_tests;

/// What a reply on another runtime would carry, as the send would compose it (Electron's HANDOFF_PREVIEW_CHANNEL).
#[derive(Clone, Debug, PartialEq)]
pub enum HandoffPreview {
    /// The reply goes to the same runtime: nothing to say.
    Same,
    /// The handoff as composed: its sections carried, in reading order, and those left out to fit, in the order dropped.
    Switch { kept: Vec<String>, omitted: Vec<String>, unsettled_count: usize, task_by_file: bool, task_clipped: bool },
    /// It would not be sent as it is, in the send's own words.
    Refused(String),
}

/// handoffPreviewLine: the preview under the box, in words, or None for a reply on the same runtime.
pub fn handoff_preview_line(preview: Option<&HandoffPreview>) -> Option<String> {
    let (kept, omitted, unsettled, by_file, clipped) = match preview? {
        HandoffPreview::Same => return None,
        HandoffPreview::Refused(message) => return Some(format!("Not sent as it is: {message}")),
        HandoffPreview::Switch { kept, omitted, unsettled_count, task_by_file, task_clipped } => (kept, omitted, *unsettled_count, *task_by_file, *task_clipped),
    };
    let words = |part: &str| -> Option<String> {
        Some(match part {
            "task" if by_file => "the task, as a file".into(),
            "task" if clipped => "the start of the task".into(),
            "task" => "the task".into(),
            "earlier" => "the earlier messages".into(),
            "settled" => "the steps it finished".into(),
            "summary" => "its last reply".into(),
            "unsettled" if unsettled == 0 => return None,
            "unsettled" => format!("{unsettled} step{} that never reported back", if unsettled == 1 { "" } else { "s" }),
            _ => return None,
        })
    };
    let listed = |parts: &[String]| -> String {
        let named: Vec<String> = parts.iter().filter_map(|p| words(p)).collect();
        match named.len() {
            0 => String::new(),
            1 => named[0].clone(),
            n => format!("{} and {}", named[..n - 1].join(", "), named[n - 1]),
        }
    };
    let mut line = format!("It carries {}.", listed(kept));
    let left = listed(omitted);
    if !left.is_empty() {
        line.push_str(&format!(" Left out to fit: {left}."));
    }
    Some(line)
}

#[cfg(test)]
#[path = "handoff_preview_tests.rs"]
mod handoff_preview_tests;

#[cfg(test)]
#[path = "long_task_file_tests.rs"]
mod long_task_file_tests;
