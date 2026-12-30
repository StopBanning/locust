//! Reply route, provenance, permissions, artifacts, receipt, and recovery inspector
//! (Electron `renderer/src/components/Inspector.tsx`, `shared/may-do.ts`, `renderer/src/status.ts`,
//! `renderer/src/cost.ts`, `renderer/src/missionView.ts`; PARITY row 26).

use crate::ledger::{Item, Status};
use serde_json::Value;
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MayDoRow {
    pub verdict: &'static str, // "allow" | "deny"
    pub wide: bool,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MayDo {
    pub rows: Vec<MayDoRow>,
    pub rest: String,
}

pub fn runtime_display_name(runtime: &str) -> &str {
    match runtime {
        "codex" => "Codex",
        "claude" => "Claude Code",
        "cursor" => "Cursor Agent",
        "opencode" => "OpenCode",
        "copilot" => "Copilot CLI",
        "muse" => "Muse Code",
        "apple" => "Apple Intelligence",
        "kilo" => "Kilo",
        "antigravity" => "Antigravity",
        "gemini" => "Gemini CLI",
        "acp" => "Custom agent",
        other => other,
    }
}

/// Exact port of `apps/desktop/src/renderer/src/status.ts` `sandboxPhrase`.
pub fn sandbox_phrase(sandbox: Option<&str>) -> &'static str {
    match sandbox {
        Some("full-access") => "may edit anything on this machine",
        Some("workspace-write") => "may edit the workspace",
        _ => "read-only",
    }
}

/// Exact port of `apps/desktop/src/renderer/src/status.ts` `accountPhrase`.
pub fn account_phrase(runtime: &str, model: &str, resolved_route_id: &str) -> String {
    if resolved_route_id == "antigravity:hub" {
        return "through the Antigravity app".into();
    }
    if model.to_ascii_lowercase().ends_with("-free") {
        return "none — a free model".into();
    }
    // runtimeDisplayName (shared/runtimes.ts): the agent's full name, "Codex CLI", not the inspector's short one.
    format!("your {} sign-in", crate::carry_on::display_name(runtime))
}

/// Exact port of `apps/desktop/src/renderer/src/status.ts` `shortMissionId`.
pub fn short_mission_id(mission_id: &str) -> String {
    let bare = mission_id.strip_prefix("mission_").unwrap_or(mission_id);
    bare.chars().take(8).collect()
}

/// Exact port of `apps/desktop/src/renderer/src/status.ts` `checkpointLabel`.
pub fn checkpoint_label(epoch: u64) -> String {
    format!("ck_{epoch}")
}

/// Exact port of `apps/desktop/src/renderer/src/status.ts` `ledgerVerificationLabel`.
pub fn ledger_verification_label(integrity_issue_count: usize) -> &'static str {
    if integrity_issue_count == 0 {
        "record readable"
    } else {
        "record incomplete"
    }
}

/// Exact port of `apps/desktop/src/renderer/src/components/Inspector.tsx` `noArtifactsLine`.
pub fn no_artifacts_line(sandbox: Option<&str>, running: bool, watched: bool) -> &'static str {
    if running {
        return "Files this reply changes appear here as it works.";
    }
    if sandbox == Some("read-only") {
        return "This reply could only read, so it changed no files.";
    }
    if watched {
        return "This reply changed no files.";
    }
    "No changed files were reported. A file a command wrote may not be listed here."
}

fn allow(text: impl Into<String>) -> MayDoRow {
    MayDoRow {
        verdict: "allow",
        wide: false,
        text: text.into(),
    }
}

fn allow_wide(text: impl Into<String>) -> MayDoRow {
    MayDoRow {
        verdict: "allow",
        wide: true,
        text: text.into(),
    }
}

fn deny(text: impl Into<String>) -> MayDoRow {
    MayDoRow {
        verdict: "deny",
        wide: false,
        text: text.into(),
    }
}

/// A turn in Codex Cloud works on a copy of the repository there, and nothing of Locust's limits it.
fn what_codex_cloud_may_do() -> MayDo {
    MayDo {
        rows: vec![allow("change its own copy of this repository, in Codex Cloud"), deny("changing the files in this folder")],
        rest: "Codex Cloud decides what else it may do. No card asks you there, and no rule of yours applies.".into(),
    }
}

/// Exact port of `apps/desktop/src/shared/may-do.ts` `whatItMayDo`.
pub fn what_it_may_do(runtime: &str, sandbox: &str, mode: Option<&str>) -> MayDo {
    let read = allow("read the files in this folder");
    let no_changes = deny("changing any file");
    let changes_here = allow("change files in this folder");
    let changes_anywhere =
        allow_wide("change files anywhere your account can reach, in this folder and outside it");
    let any_command = allow_wide("run any command your account can run, and reach any network");
    let no_commands = deny("running commands");
    let open_commands = allow_wide("run commands, which can reach anything your account can");
    let the_web = allow_wide("search the web and open web pages");
    let claude_skills = allow(
        "use this folder's skills, yours when Settings lends them, and the ones you kept from GitHub, with only the tools listed here",
    );
    let not_outside = deny("opening files outside this folder, other than by running a command");
    let web_only_in_auto = |rt: &str| {
        deny(format!(
            "searching the web or opening web pages, which {} allows here only in Auto",
            runtime_display_name(rt)
        ))
    };

    let rest = format!(
        "Anything not listed is left to {}'s own settings.",
        runtime_display_name(runtime)
    );
    let files = match sandbox {
        "read-only" => no_changes,
        "workspace-write" => changes_here.clone(),
        _ => changes_anywhere,
    };
    let rows_with = |own: Vec<MayDoRow>| -> MayDo {
        let mut rows = vec![read.clone(), files.clone()];
        rows.extend(own);
        MayDo {
            rows,
            rest: rest.clone(),
        }
    };
    let asks = mode == Some("approve-each") && sandbox == "workspace-write";

    match runtime {
        // Apple's on-device model has no tools at all: it reads only what the conversation says.
        "apple" => MayDo {
            rows: vec![
                deny("reading or changing your files"),
                no_commands,
                deny("searching the web or opening web pages"),
            ],
            rest: "It only talks: it reads what is said in this conversation, on this Mac, and nothing leaves it.".into(),
        },
        "codex" => {
            if sandbox == "full-access" {
                return rows_with(vec![any_command, the_web]);
            }
            if asks {
                return MayDo {
                    rows: vec![
                        read,
                        allow("change files in this folder, once you approve each change"),
                        allow("run commands in Codex's sandbox, asking you before any that does more than read"),
                        allow_wide("search the web and open web pages, without asking"),
                    ],
                    rest,
                };
            }
            let cmd = if sandbox == "read-only" {
                allow("run commands in Codex's sandbox, which lets them read and change nothing")
            } else {
                allow("run commands in Codex's sandbox, which keeps their changes in this folder")
            };
            let mut own = vec![cmd, the_web];
            if sandbox == "read-only" {
                own.push(deny(
                    "starting the MCP servers and plugins your Codex runs as programs on this computer, or its own browser and computer use",
                ));
            }
            rows_with(own)
        }
        "claude" => {
            if sandbox == "full-access" {
                return rows_with(vec![any_command, the_web]);
            }
            rows_with(vec![
                if sandbox == "read-only" {
                    no_commands
                } else {
                    open_commands
                },
                allow_wide("search the web and open web pages, once you approve each one"),
                claude_skills,
            ])
        }
        "opencode" => {
            if sandbox == "full-access" {
                return rows_with(vec![any_command]);
            }
            if asks {
                return MayDo {
                    rows: vec![
                        read,
                        allow("change files in this folder, once you approve each change"),
                        allow_wide("run commands and open web pages, once you approve each one"),
                        allow_wide("search the web"),
                        allow_wide("open files outside this folder, once you approve it"),
                        allow_wide("use tools from your own MCP servers, once you approve each one"),
                    ],
                    rest,
                };
            }
            if sandbox == "read-only" {
                return rows_with(vec![
                    no_commands,
                    the_web,
                    not_outside,
                    deny("using tools from your own MCP servers"),
                ]);
            }
            rows_with(vec![open_commands, the_web, not_outside])
        }
        "copilot" => {
            if sandbox == "full-access" {
                return rows_with(vec![any_command, the_web]);
            }
            if sandbox == "read-only" {
                return rows_with(vec![
                    no_commands,
                    the_web,
                    deny("starting the MCP servers in your Copilot settings"),
                ]);
            }
            rows_with(vec![open_commands, the_web, not_outside])
        }
        "acp" => MayDo {
            rows: vec![
                read,
                allow("change files and run commands when it asks and you approve; which actions it asks about is the agent's own choice"),
            ],
            rest,
        },
        "kilo" => {
            if sandbox == "full-access" {
                return rows_with(vec![any_command, the_web]);
            }
            if sandbox == "read-only" {
                return rows_with(vec![no_commands, the_web]);
            }
            rows_with(vec![open_commands, the_web, not_outside])
        }
        "muse" => {
            if sandbox == "read-only" {
                return rows_with(vec![no_commands]);
            }
            if sandbox == "full-access" {
                return rows_with(vec![any_command, the_web]);
            }
            MayDo {
                rows: vec![
                    read,
                    changes_here,
                    allow("run commands inside Muse's sandbox"),
                    the_web,
                ],
                rest,
            }
        }
        "cursor" => {
            if sandbox == "read-only" {
                return rows_with(vec![
                    web_only_in_auto(runtime),
                    deny("starting the MCP servers this folder names"),
                ]);
            }
            if sandbox == "full-access" {
                rows_with(vec![any_command, the_web])
            } else {
                rows_with(vec![web_only_in_auto(runtime)])
            }
        }
        "antigravity" => {
            if sandbox == "full-access" {
                rows_with(vec![any_command, the_web])
            } else {
                rows_with(vec![web_only_in_auto(runtime)])
            }
        }
        _ => rows_with(vec![]),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignalTone {
    Muted,
    Green,
    Blue,
    Violet,
    Amber,
    Red,
    Live,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignalRow {
    pub key: String,
    pub name: String,
    pub meta: String,
    pub tone: SignalTone,
}

pub fn build_signal_rail(events: &[Value], running: bool) -> Vec<SignalRow> {
    crate::signal_rail::build(events, running)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtifactRow {
    pub path: String,
    pub shown: String,
    pub status: Option<String>,
}

/// A file one of the turn's steps names, before the conversation's folder is known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedFile {
    pub path: String,
    /// The diff's own word (ADDED, MODIFIED, DELETED); none for a file named with no diff to show.
    pub status: Option<String>,
}

/// The files a turn's own entries name, in the order they are drawn (missionView.ts:6181-6206 `producedFiles` over
/// `activityEntries`): each file of a step's diff, else the path an edit was given. A failed edit with no diff made no
/// file, and one that named only its tool (`displayOnly`) names no file.
pub fn named_files(items: &[Item]) -> Vec<NamedFile> {
    let mut out = Vec::new();
    for item in items {
        let Item::Tool { status, detail, .. } = item else { continue };
        let files = crate::activity_entries::files(item);
        if !files.is_empty() {
            out.extend(files.into_iter().map(|entry| NamedFile {
                path: entry.file.path,
                status: Some(entry.file.status),
            }));
            continue;
        }
        if !crate::activity_summary::is_edit(item) || *status == Status::Failed {
            continue;
        }
        // The step's `command`: one path, or one a line (missionView.ts:490-505). A tool's raw input is not a path.
        let said = detail.arguments.trim();
        if serde_json::from_str::<Value>(said).is_ok_and(|v| v.is_object() || v.is_array()) {
            continue;
        }
        out.extend(said.lines().map(str::trim).filter(|path| !path.is_empty())
            .map(|path| NamedFile { path: path.to_owned(), status: None }));
    }
    out
}

/// The Artifacts tab's rows (missionView.ts:6181 `producedFiles`): each named file once, by its path in the folder, as
/// the first entry that names it says it.
pub fn produced_files(named: &[NamedFile], workspace_path: Option<&str>) -> Vec<ArtifactRow> {
    let mut seen = HashSet::new();
    named.iter()
        .filter(|file| seen.insert(crate::activity_entries::path_key(&file.path, workspace_path)))
        .map(|file| ArtifactRow {
            path: file.path.clone(),
            shown: crate::path_words::relative_path(&file.path, workspace_path),
            status: file.status.clone(),
        })
        .collect()
}

pub fn cost_label_and_line(events: &[Value], running: bool) -> (&'static str, String) {
    // Subscription receipts report API-equivalent dollars and token totals too.
    // State the actual billing before falling back to measured usage.
    if let Some(cost) = crate::relay::mission_cost_from_events(events)
        && (cost.plan || cost.usd.is_some() || cost.premium_requests.is_some())
        && let Some(line) = crate::benchmark::cost_line(Some(&cost))
    {
        return ("Cost", line);
    }
    let mut input_tokens: u64 = 0;
    let mut output_tokens: u64 = 0;
    for event in events {
        let usage = &event["payload"]["usage"];
        if usage.is_object() {
            if let Some(i) = usage["inputTokens"].as_u64() {
                input_tokens = input_tokens.max(i);
            }
            if let Some(o) = usage["outputTokens"].as_u64() {
                output_tokens = output_tokens.max(o);
            }
        }
    }
    if input_tokens > 0 || output_tokens > 0 {
        return (
            "Usage",
            format!("{input_tokens} in / {output_tokens} out tokens"),
        );
    }
    (
        "Usage",
        if running {
            "reported when the run ends".into()
        } else {
            "not reported by the runtime".into()
        },
    )
}

#[derive(Clone, Debug)]
pub struct TurnInput {
    pub mission_id: String,
    pub prompt: String,
    pub runtime: String,
    pub cli_version: Option<String>,
    pub model: String,
    pub resolved_route_id: String,
    pub sandbox: String,
    /// It works in Codex Cloud, where neither a mode nor a card of Locust's reaches.
    pub codex_cloud: bool,
    pub mode: Option<String>,
    pub continues_reason: Option<String>,
    pub started_by_kind: Option<String>,
    pub phase: String,
    pub running: bool,
    pub events: Vec<Value>,
    /// How many events the turn's record holds; `events` is the window, a streamed reply joined into one.
    pub event_count: usize,
    /// Whether the window dropped any of them. Joining a reply's fragments drops nothing, so it is not truncation.
    pub events_truncated: bool,
    /// Projected on ledger ingestion, so drawing never consults the timezone database.
    pub signal_rail: Vec<SignalRow>,
    /// The files the turn's entries name, projected with the rail: drawing never parses a diff.
    pub named_files: Vec<NamedFile>,
    pub checkpoints_count: usize,
    pub last_checkpoint_epoch: Option<u64>,
    pub integrity_issue_count: usize,
    pub recovery: Option<crate::recovery::Offer>,
}

#[derive(Clone, Debug)]
pub struct RunReport {
    pub mission_id: String,
    pub prompt: String,
    pub runtime: String,
    pub runtime_label: String,
    pub cli_version: Option<String>,
    pub model: String,
    pub account: String,
    pub resolved_route_id: String,
    pub sandbox: String,
    pub codex_cloud: bool,
    pub sandbox_label: &'static str,
    pub phase: String,
    pub running: bool,
    pub event_count: usize,
    pub events_truncated: bool,
    pub checkpoints_count: usize,
    pub last_checkpoint_epoch: Option<u64>,
    pub integrity_issue_count: usize,
    pub ledger_label: &'static str,
    pub cost_label: &'static str,
    pub cost_line: String,
    pub may_do: Option<MayDo>,
    pub signal_rail: Vec<SignalRow>,
    pub artifacts: Vec<ArtifactRow>,
    pub recovery_note: Option<String>,
}

/// The Details tab's Events line, in Thread.tsx's words: what the record holds, and whether the window left any out.
pub fn events_line(report: &RunReport) -> String {
    format!("{} recorded{}", report.event_count, if report.events_truncated { " \u{b7} window truncated for display" } else { "" })
}

/// The following turn's provenance, without its event payloads or derived detail.
pub(crate) struct NextTurn<'a> {
    pub mission_id: &'a str,
    pub runtime: &'a str,
    pub model: &'a str,
    pub continues_reason: Option<&'a str>,
    pub started_by_kind: Option<&'a str>,
}

pub fn build_run_report(
    input: &TurnInput,
    next_turn: Option<&TurnInput>,
    workspace_path: Option<&str>,
) -> RunReport {
    build_selected_report(input, next_turn.map(|next| NextTurn {
        mission_id: &next.mission_id,
        runtime: &next.runtime,
        model: &next.model,
        continues_reason: next.continues_reason.as_deref(),
        started_by_kind: next.started_by_kind.as_deref(),
    }), workspace_path)
}

pub(crate) fn build_selected_report(
    input: &TurnInput, next_turn: Option<NextTurn<'_>>, workspace_path: Option<&str>,
) -> RunReport {
    let runtime_label = if let Some(v) = input.cli_version.as_deref().filter(|s| !s.is_empty()) {
        format!("{} {v}", runtime_display_name(&input.runtime))
    } else {
        runtime_display_name(&input.runtime).to_owned()
    };
    let sandbox_opt = (!input.sandbox.is_empty()).then_some(input.sandbox.as_str());
    let may_do = (!input.runtime.is_empty() && !input.sandbox.is_empty()).then(|| if input.codex_cloud {
        what_codex_cloud_may_do()
    } else {
        what_it_may_do(&input.runtime, &input.sandbox, input.mode.as_deref())
    });
    let (cost_label, cost_line) = cost_label_and_line(&input.events, input.running);

    let recovery_note = if let Some(next) = next_turn {
        if next.continues_reason == Some("route-switch")
            || next.started_by_kind == Some("carry-on")
        {
            Some(format!(
                "Carried on to {} ({}) in {}.",
                runtime_display_name(next.runtime),
                next.model,
                short_mission_id(next.mission_id)
            ))
        } else {
            None
        }
    } else {
        match &input.recovery {
            Some(crate::recovery::Offer::Resume { epoch, note, .. }) => {
                Some(format!("Can resume from {} ({note}).", checkpoint_label(*epoch)))
            }
            Some(crate::recovery::Offer::Refused(reason)) => Some(reason.clone()),
            None => None,
        }
    };

    RunReport {
        mission_id: input.mission_id.clone(),
        prompt: input.prompt.clone(),
        runtime: input.runtime.clone(),
        runtime_label,
        cli_version: input.cli_version.clone(),
        model: input.model.clone(),
        account: account_phrase(&input.runtime, &input.model, &input.resolved_route_id),
        resolved_route_id: input.resolved_route_id.clone(),
        sandbox: input.sandbox.clone(),
        codex_cloud: input.codex_cloud,
        sandbox_label: if input.codex_cloud { "in Codex Cloud" } else { sandbox_phrase(sandbox_opt) },
        phase: input.phase.clone(),
        running: input.running,
        event_count: input.event_count,
        events_truncated: input.events_truncated,
        checkpoints_count: input.checkpoints_count,
        last_checkpoint_epoch: input.last_checkpoint_epoch,
        integrity_issue_count: input.integrity_issue_count,
        ledger_label: ledger_verification_label(input.integrity_issue_count),
        cost_label,
        cost_line,
        may_do,
        signal_rail: input.signal_rail.clone(),
        artifacts: produced_files(&input.named_files, workspace_path),
        recovery_note,
    }
}

pub fn build_conversation_reports(
    turns: &[TurnInput],
    workspace_path: Option<&str>,
) -> Vec<RunReport> {
    turns
        .iter()
        .enumerate()
        .map(|(i, turn)| build_run_report(turn, turns.get(i + 1), workspace_path))
        .collect()
}

#[cfg(test)]
#[path = "produced_files_tests.rs"]
mod produced_files_tests;

#[cfg(test)]
#[path = "may_do_given_tests.rs"]
mod may_do_given_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // case: speaks in Locust's words, not the plumbing's
    #[test]
    fn speaks_in_locusts_words_not_the_plumbings() {
        for sandbox in ["read-only", "workspace-write", "full-access"] {
            let may = what_it_may_do("cursor", sandbox, None);
            let joined: String = may
                .rows
                .iter()
                .map(|r| r.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            assert!(!joined.contains("host-selected"));
            assert!(!joined.contains("argv"));
            assert!(!joined.contains("app-server"));
            assert!(!joined.contains("workspace folder"));
        }
    }

    // case: says why its Artifacts are empty for THIS run, not that every empty one was read-only (0.362)
    #[test]
    fn says_why_artifacts_are_empty_for_this_run() {
        assert_eq!(
            no_artifacts_line(Some("workspace-write"), false, true),
            "This reply changed no files."
        );
        assert_eq!(
            no_artifacts_line(Some("full-access"), false, true),
            "This reply changed no files."
        );
        assert_eq!(
            no_artifacts_line(Some("workspace-write"), false, false),
            "No changed files were reported. A file a command wrote may not be listed here."
        );
        assert_eq!(
            no_artifacts_line(Some("read-only"), false, false),
            "This reply could only read, so it changed no files."
        );
        assert_eq!(
            no_artifacts_line(Some("workspace-write"), true, false),
            "Files this reply changes appear here as it works."
        );
    }

    // case: never denies what Auto allows
    #[test]
    fn never_denies_what_auto_allows() {
        let auto = what_it_may_do("cursor", "full-access", None);
        assert!(auto.rows.iter().all(|r| r.verdict != "deny"));
        assert!(auto
            .rows
            .iter()
            .any(|r| r.text.contains("anywhere your account can reach")));
    }

    // case: says what the header says, from the same function
    #[test]
    fn says_what_the_header_says_from_the_same_function() {
        assert_eq!(
            sandbox_phrase(Some("full-access")),
            "may edit anything on this machine"
        );
        assert_eq!(
            sandbox_phrase(Some("workspace-write")),
            "may edit the workspace"
        );
        assert_eq!(sandbox_phrase(Some("read-only")), "read-only");
    }

    // case: still denies what a workspace-write run cannot do
    #[test]
    fn still_denies_what_workspace_write_cannot_do() {
        let scoped = what_it_may_do("opencode", "workspace-write", None);
        assert!(scoped
            .rows
            .iter()
            .any(|r| r.verdict == "deny" && r.text.contains("opening files outside this folder")));
        assert!(scoped
            .rows
            .iter()
            .any(|r| r.verdict == "allow" && r.text.contains("change files in this folder")));
    }

    // case: says an OpenCode run may search the web, and no runtime is told a network rule it was not given
    #[test]
    fn says_opencode_may_search_the_web_and_no_runtime_has_false_network_rule() {
        let oc = what_it_may_do("opencode", "workspace-write", None);
        assert!(oc
            .rows
            .iter()
            .any(|r| r.text.contains("search the web and open web pages")));
        for runtime in [
            "codex",
            "claude",
            "cursor",
            "opencode",
            "copilot",
            "muse",
            "antigravity",
        ] {
            for sandbox in ["read-only", "workspace-write"] {
                let may = what_it_may_do(runtime, sandbox, None);
                assert!(may
                    .rows
                    .iter()
                    .all(|r| !r.text.contains("beyond the model's own")));
            }
        }
    }

    // case: leaves the rest to the runtime's own settings, by name
    #[test]
    fn leaves_the_rest_to_the_runtimes_own_settings_by_name() {
        let agy = what_it_may_do("antigravity", "workspace-write", None);
        assert_eq!(
            agy.rest,
            "Anything not listed is left to Antigravity's own settings."
        );
    }

    // case: says Approve each asks, rather than drawing Edit
    #[test]
    fn says_approve_each_asks_rather_than_drawing_edit() {
        let asking = what_it_may_do("opencode", "workspace-write", Some("approve-each"));
        assert!(asking
            .rows
            .iter()
            .any(|r| r.text.contains("once you approve each change")));
        assert!(asking
            .rows
            .iter()
            .all(|r| !r.text.contains("opening files outside this folder, other than")));
    }

    // case: still refuses every write for a read-only run
    #[test]
    fn still_refuses_every_write_for_read_only() {
        let ro = what_it_may_do("cursor", "read-only", None);
        assert!(ro
            .rows
            .iter()
            .any(|r| r.verdict == "deny" && r.text.contains("changing any file")));
    }

    #[test]
    fn builds_two_turn_report_with_route_provenance_and_recovery() {
        let t1 = TurnInput {
            mission_id: "mission_111122223333".into(),
            prompt: "First ask".into(),
            runtime: "codex".into(),
            cli_version: Some("0.153.0".into()),
            model: "gpt-6-astra".into(),
            resolved_route_id: "codex-account:default".into(),
            sandbox: "read-only".into(),
            codex_cloud: false,
            mode: Some("ask".into()),
            continues_reason: None,
            started_by_kind: None,
            phase: "failed".into(),
            running: false,
            events: vec![
                json!({"id":"e1","type":"run.started","sourceAdapter":"codex","occurredAt":"2026-11-12T10:00:00.000Z","payload":{}}),
                json!({"id":"e2","type":"run.failed","sourceAdapter":"codex","occurredAt":"2026-11-12T10:00:05.000Z","payload":{"message":"Quota reached"}}),
            ],
            event_count: 2,
            events_truncated: false,
            signal_rail: Vec::new(),
            named_files: Vec::new(),
            checkpoints_count: 1,
            last_checkpoint_epoch: Some(1),
            integrity_issue_count: 0,
            recovery: None,
        };
        let t2 = TurnInput {
            mission_id: "mission_444455556666".into(),
            prompt: "Carry on".into(),
            runtime: "claude".into(),
            cli_version: None,
            model: "claude-sonnet-4-6".into(),
            resolved_route_id: "claude-account:default".into(),
            sandbox: "workspace-write".into(),
            codex_cloud: false,
            mode: Some("accept-edits".into()),
            continues_reason: Some("route-switch".into()),
            started_by_kind: Some("carry-on".into()),
            phase: "completed".into(),
            running: false,
            events: vec![
                json!({"id":"e3","type":"run.started","sourceAdapter":"claude","occurredAt":"2026-11-12T10:01:00.000Z","payload":{}}),
                json!({"id":"e4","type":"run.completed","sourceAdapter":"claude","occurredAt":"2026-11-12T10:01:10.000Z","payload":{"usage":{"usd":0.0125}}}),
            ],
            event_count: 2,
            events_truncated: false,
            signal_rail: Vec::new(),
            named_files: Vec::new(),
            checkpoints_count: 1,
            last_checkpoint_epoch: Some(1),
            integrity_issue_count: 0,
            recovery: None,
        };

        // The same turn in Codex Cloud: what Locust's mode would allow here is not said of it.
        let cloud = build_conversation_reports(&[TurnInput { codex_cloud: true, sandbox: "workspace-write".into(), ..t1.clone() }], None);
        assert_eq!(cloud[0].sandbox_label, "in Codex Cloud");
        let may = cloud[0].may_do.as_ref().unwrap();
        assert_eq!(may.rows.iter().map(|r| (r.verdict, r.text.as_str())).collect::<Vec<_>>(), [
            ("allow", "change its own copy of this repository, in Codex Cloud"), ("deny", "changing the files in this folder")]);
        assert!(may.rest.starts_with("Codex Cloud decides what else it may do."), "{}", may.rest);

        let reports = build_conversation_reports(&[t1, t2], None);
        assert_eq!(reports.len(), 2);
        assert_eq!(reports[0].runtime_label, "Codex 0.153.0");
        assert!(reports[0]
            .recovery_note
            .as_deref()
            .unwrap()
            .contains("Carried on to Claude Code (claude-sonnet-4-6) in 44445555."));
        assert_eq!(reports[1].cost_label, "Cost");
        assert_eq!(reports[1].cost_line, "$0.01");
        assert_eq!(reports[1].ledger_label, "record readable");
    }
}
