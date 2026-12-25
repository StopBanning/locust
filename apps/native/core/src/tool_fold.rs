//! Folding a run of plain tool calls into one row (Electron `missionView.ts` `foldPlainToolRuns`, `foldedToolsText`,
//! from grok-build's `group_tool_verbs`). A turn that read eleven files drew eleven rows of equal weight, and the one
//! edit among them looked exactly like the ten reads.
//!
//! The rule is narrow on purpose: a row folds only if it is a plain tool call, settled and not failed. A command, a
//! file change, a helper, anything still running and anything that failed keeps its own row, so the fold never hides
//! work that changed something or went wrong. A single row is left alone. A folded row names what it covers and counts
//! what it does not show: a list never stops without saying so.

use crate::ledger::{Item, Status};

/// How many names a folded row shows before it counts the rest.
pub const FOLDED_TOOL_NAMES_SHOWN: usize = 3;

/// A row of activity: one item as it was, or a run folded into one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    One(usize),
    Folded { items: Vec<usize>, names: Vec<String>, verb: Option<String> },
}

const IMAGE_EXTENSIONS: [&str; 8] = [".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp", ".avif", ".ico"];

fn is_image_path(path: &str) -> bool {
    let lower = path.trim().to_lowercase();
    IMAGE_EXTENSIONS.iter().any(|ext| lower.ends_with(ext))
}

/// Project a display-only hint. Unknown argument objects never enter the ledger wholesale.
pub fn short_tool_argument(name: &str, arguments: &serde_json::Value) -> Option<String> {
    arguments.as_object()?.iter().find_map(|(key, value)| {
        let acronym = crate::invariants::regex(r"([A-Z])([A-Z][a-z])").replace_all(key, "$1 $2");
        let split = crate::invariants::regex(r"([a-z0-9])([A-Z])").replace_all(&acronym, "$1 $2").to_ascii_lowercase();
        if crate::secrets::sensitive_key(key) || split.split(|c: char| !c.is_ascii_alphanumeric()).any(|word| matches!(word.trim_end_matches('s'),
            "apikey" | "authtoken" | "privatekey" | "clientsecret" | "instruction" | "snippet" | "replacement" | "newstring" | "oldstring" | "diff"
            | "prompt" | "bodie" | "body" | "content" | "text" | "input" | "output" | "message" | "description"
            | "patch" | "code" | "script" | "password" | "passphrase" | "secret" | "token" | "key"
            | "auth" | "authorization" | "credential" | "cookie" | "header" | "bearer"
        )) {
            return None;
        }
        safe_display_target(name, value.as_str()?)
    })
}

pub(crate) fn safe_display_target(name: &str, raw: &str) -> Option<String> {
    let target = raw.trim();
    if target.is_empty() || target.eq_ignore_ascii_case(name.trim())
        || target.starts_with("[redacted") || target.encode_utf16().take(201).count() > 200
        || raw.chars().any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
        || crate::invariants::regex(r"(?i)\b[a-z][a-z0-9+.-]*://[^\s/]+@").is_match(target)
    {
        return None;
    }
    let safe = crate::ledger::scrub(target);
    (safe == target).then_some(safe)
}

pub fn shown_name(name: &str, summary: &str, arguments: &str) -> String {
    shown_name_with_target(name, summary, arguments, "")
}

/// Row label selection, not command/file interpretation. A runtime's actual target takes precedence.
pub fn shown_name_with_target(name: &str, summary: &str, arguments: &str, display_target: &str) -> String {
    let useful = |raw: &str| !raw.trim().is_empty() && !raw.trim().eq_ignore_ascii_case(name.trim());
    let argument = || {
        let raw = arguments.trim();
        if matches!(raw.chars().next(), Some('{' | '[')) {
            let parsed = serde_json::from_str(raw).ok()?;
            short_tool_argument(name, &parsed)
        } else {
            safe_display_target(name, arguments)
        }
    };
    let shell = crate::mission_export::is_shell_tool(name, None)
        || matches!(name.to_ascii_lowercase().as_str(), "exec_command" | "commandexecution" | "command_execution");
    // Older shell records already use this scalar field for the actual
    // command. Do not truncate it or promote a structured argument into it.
    let recorded_shell = shell && useful(arguments)
        && !(matches!(arguments.trim_start().chars().next(), Some('{' | '['))
            && serde_json::from_str::<serde_json::Value>(arguments).is_ok());
    let raw = if useful(summary) { Some(summary.trim().to_owned()) }
        else if recorded_shell { Some(arguments.trim().to_owned()) }
        else { safe_display_target(name, display_target).or_else(argument) };
    if let Some(skill) = crate::signal_rail::skill_called(name, raw.as_deref().unwrap_or("")) {
        return crate::signal_rail::skill_words(&skill, false);
    }
    if let Some(raw) = raw {
        return raw;
    }
    if name.eq_ignore_ascii_case("manage_task") {
        return "Checked on a command".into();
    }
    match tool_kind(name).as_str() {
        "read" => "Read a file".into(),
        "search" => "Searched".into(),
        "websearch" => "Searched the web".into(),
        "fetch" => "Opened a page".into(),
        _ if shell => "Ran a command".into(),
        _ if crate::mission_export::edit_tool_name(name) || name.eq_ignore_ascii_case("file_change") => "Changed a file".into(),
        _ => {
            let spaced = crate::invariants::regex(r"([a-z0-9])([A-Z])").replace_all(name, "$1 $2").to_lowercase();
            let words = spaced.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
            if words.is_empty() || words == "tool" { "Used a tool".into() } else { format!("Used {words}") }
        }
    }
}

/// The kind of a tool by its name, as `railToolName` reads it: read, search, web search, open a page, or the name.
pub fn tool_kind(name: &str) -> String {
    let spaced = crate::invariants::regex(r"([a-z0-9])([A-Z])").replace_all(name, "$1 $2").to_lowercase();
    let words: Vec<&str> = spaced.split(|c: char| !c.is_ascii_lowercase()).filter(|w| !w.is_empty()).collect();
    let has = |w: &str| words.contains(&w);
    if has("websearch") || (has("web") && has("search")) {
        "websearch".into()
    } else if words.iter().any(|w| matches!(*w, "search" | "grep" | "find" | "glob")) {
        "search".into()
    } else if words.iter().any(|w| matches!(*w, "read" | "view" | "cat" | "open")) {
        "read".into()
    } else if words.iter().any(|w| matches!(*w, "fetch" | "browse")) {
        "fetch".into()
    } else {
        name.trim().to_lowercase()
    }
}

fn foldable(item: &Item) -> Option<String> {
    let Item::Tool { name, status, summary, detail } = item else { return None };
    let plain = *status == Status::Done
        && !detail.helper
        && detail.recorded_step.as_ref().map_or_else(||{
            !crate::mission_export::is_shell_tool(name, None)
                && !matches!(name.to_lowercase().as_str(), "exec_command" | "commandexecution" | "command_execution")
                && name != "file_change"
                && !crate::mission_export::edit_tool_name(name)
        }, |step|step.kind==crate::steps_line::Kind::Tool);
    let shown = shown_name_with_target(name, summary, &detail.arguments, &detail.display_target);
    let recorded = if summary.trim().is_empty() { &detail.arguments } else { summary };
    (plain && !is_image_path(recorded)).then_some(shown)
}

/// Fold runs of two or more consecutive plain tool calls; everything else keeps its own row, in order.
pub fn fold_plain_tool_runs(items: &[Item]) -> Vec<Row> {
    let mut out = Vec::new();
    let mut index = 0;
    while index < items.len() {
        if foldable(&items[index]).is_none() {
            out.push(Row::One(index));
            index += 1;
            continue;
        }
        let mut end = index + 1;
        while end < items.len() && foldable(&items[end]).is_some() {
            end += 1;
        }
        if end - index < 2 {
            out.push(Row::One(index));
        } else {
            let names: Vec<String> = items[index..end].iter().filter_map(foldable).filter(|n| !n.is_empty()).collect();
            let kinds: std::collections::BTreeSet<String> = items[index..end]
                .iter()
                .filter_map(|i| match i {
                    Item::Tool { name, .. } => Some(tool_kind(name)),
                    _ => None,
                })
                .collect();
            let verb = (kinds.len() == 1).then(|| kinds.into_iter().next().unwrap_or_default());
            out.push(Row::Folded { items: (index..end).collect(), names, verb });
        }
        index = end;
    }
    out
}

/// What a folded row did, in Activity's own words: "Read 3 files", "Searched 2 times"; a tool with no word of its own
/// is counted (`foldedToolsLead`).
pub fn folded_tools_lead(count: usize, verb: Option<&str>) -> String {
    match verb {
        Some("read") => format!("Read {count} files"),
        Some("search") => format!("Searched {count} times"),
        Some("websearch") => format!("Searched the web {count} times"),
        Some("fetch") => format!("Opened a page {count} times"),
        _ => format!("{count} tool calls"),
    }
}

/// The names a folded row shows, and how many it does not (`foldedToolsNames`).
pub fn folded_tools_names(names: &[String]) -> String {
    let shown = names.iter().take(FOLDED_TOOL_NAMES_SHOWN).cloned().collect::<Vec<_>>().join(", ");
    let rest = names.len().saturating_sub(FOLDED_TOOL_NAMES_SHOWN);
    if rest > 0 { format!("{shown} \u{2026} {rest} more") } else { shown }
}

/// The whole row's words (`foldedToolsText`).
pub fn folded_tools_text(names: &[String], verb: Option<&str>) -> String {
    format!("{} \u{2014} {}", folded_tools_lead(names.len(), verb), folded_tools_names(names))
}

#[cfg(test)]
#[path = "tool_fold_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "a_read_row_names_the_file_tests.rs"]
mod a_read_row_names_the_file_tests;

#[cfg(test)]
#[path = "reasoning_kept_tests.rs"]
mod reasoning_kept_tests;
