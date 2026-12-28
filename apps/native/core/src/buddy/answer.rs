//! Answering Claude Code from the bubble (spec 6.3): which asks may get buttons, and the exact replies its hooks take.
//!
//! An ask is everyday or risky. Everyday asks get Allow once and Deny; risky ones get only Open. Risky is the spec's
//! list (push, publish, delete, force, history, outside the folder, install or download) on top of Locust's own
//! judgement of commands (`command_plain`), and anything this cannot judge with confidence: unknown is risky. A command
//! too long to show whole is risky too, because the bubble shows the exact command and never a summary.
//!
//! The replies are only ever Allow once or Deny: never "Always", so no reply carries permission rules.

use crate::command_plain::plain_command;
use serde_json::{json, Value};
use std::path::{Component, Path};

/// The longest command the bubble shows whole, and so the longest that can be allowed from it.
pub const SHOWN_MAX: usize = 120;
/// The most options a question can have and still be answered from the bubble.
pub const OPTIONS_MAX: usize = 4;

#[derive(Debug, Clone, PartialEq)]
pub enum Buttons {
    /// Allow once and Deny.
    Approve,
    /// A single-choice question's options, in order.
    Choose { question: String, options: Vec<String> },
}

fn text<'a>(event: &'a Value, field: &str) -> Option<&'a str> {
    event.get(field)?.as_str()
}

fn input_text<'a>(event: &'a Value, field: &str) -> Option<&'a str> {
    event.get("tool_input")?.get(field)?.as_str()
}

/// The hook events the listener holds its reply for, so a press on the bubble can answer them: a permission ask, and
/// Claude's multiple-choice question (answered through `PreToolUse`, the hooks reference's "Tools that require user
/// interaction").
pub fn holdable(event: &Value) -> bool {
    match text(event, "hook_event_name") {
        Some("PermissionRequest") => true,
        Some("PreToolUse") => text(event, "tool_name") == Some("AskUserQuestion"),
        _ => false,
    }
}

/// The buttons a held ask gets, or `None` for Open only.
pub fn buttons_for(event: &Value) -> Option<Buttons> {
    let cwd = Path::new(text(event, "cwd").filter(|c| !c.is_empty())?);
    match (text(event, "hook_event_name")?, text(event, "tool_name")?) {
        ("PermissionRequest", "Bash") => everyday_command(input_text(event, "command")?, cwd).then_some(Buttons::Approve),
        ("PermissionRequest", "Edit" | "Write" | "MultiEdit" | "NotebookEdit") => {
            let file = input_text(event, "file_path").or_else(|| input_text(event, "notebook_path"))?;
            let file = Path::new(file);
            // A path the bubble cannot show whole is not one to allow from it.
            (inside(file, cwd) && !reaches_what_runs(file, cwd) && file.as_os_str().len() <= SHOWN_MAX).then_some(Buttons::Approve)
        }
        ("PreToolUse", "AskUserQuestion") => single_choice(event),
        _ => None,
    }
}

fn single_choice(event: &Value) -> Option<Buttons> {
    let [only] = event.get("tool_input")?.get("questions")?.as_array()?.as_slice() else { return None };
    if only.get("multiSelect").and_then(Value::as_bool).unwrap_or(false) {
        return None;
    }
    let question = only.get("question")?.as_str()?.to_owned();
    let options: Vec<String> = only.get("options")?.as_array()?.iter().map(|o| o.get("label").and_then(Value::as_str).map(str::to_owned)).collect::<Option<_>>()?;
    (2..=OPTIONS_MAX).contains(&options.len()).then_some(Buttons::Choose { question, options })
}

/// A path the person's change stays inside: absolute, under the conversation's folder, with no way back out of it.
fn inside(path: &Path, cwd: &Path) -> bool {
    path.is_absolute() && !path.components().any(|c| c == Component::ParentDir) && path.starts_with(cwd) && path != cwd
}

/// Names inside the folder that change what runs or what Claude may do, or that hold secrets: git's hooks and config,
/// Claude's settings and commands, MCP servers, CI, editor tasks, git hook managers, and `.env*` files. A change to one
/// is never allowed from the bubble, and neither is a command that names one.
const GUARDED_NAMES: &[&str] = &[".git", ".claude", ".mcp.json", ".github", ".gitlab-ci.yml", ".vscode", ".idea", ".husky", ".envrc"];

/// Whether `path`, judged from inside `cwd` (relative words as they stand), runs through a guarded name.
fn reaches_what_runs(path: &Path, cwd: &Path) -> bool {
    let rest = path.strip_prefix(cwd).unwrap_or(path);
    rest.components().any(|c| match c {
        Component::Normal(name) => name.to_str().is_none_or(|name| {
            // A Mac's and a Windows drive read `.Git` as `.git`.
            let name = name.to_lowercase();
            GUARDED_NAMES.contains(&name.as_str()) || name.starts_with(".env")
        }),
        _ => false,
    })
}

const RISKY_PROGRAMS: &[&str] = &[
    "rm", "rmdir", "sudo", "su", "doas", "chmod", "chown", "chgrp", "kill", "killall", "pkill", "curl", "wget", "ssh", "scp",
    "rsync", "sftp", "ftp", "nc", "dd", "mkfs", "diskutil", "shutdown", "reboot", "launchctl", "defaults", "osascript",
    "open", "gh", "npx", "bunx", "pnpx", "brew", "pip", "pip3", "pipx", "gem", "apt", "apt-get", "port", "uv", "sh", "bash",
    "zsh", "fish", "eval", "exec", "xargs", "find", "trash", "shred", "truncate", "security", "crontab", "docker", "kubectl",
    "wrangler", "vercel", "netlify", "fly", "heroku", "aws", "gcloud", "az", "terraform",
];
const RISKY_SUBCOMMANDS: &[(&str, &[&str])] = &[
    ("git", &["push", "reset", "rebase", "clean", "filter-branch", "update-ref", "reflog", "restore", "rm", "gc", "prune", "remote", "config", "submodule", "worktree", "switch", "checkout", "stash", "tag", "branch", "merge", "cherry-pick", "revert", "am", "apply", "pull", "fetch", "clone", "commit"]),
    ("npm", &["install", "i", "ci", "add", "publish", "uninstall", "remove", "rm", "update", "link", "exec", "x"]),
    ("pnpm", &["install", "i", "add", "publish", "remove", "update", "dlx", "exec"]),
    ("yarn", &["install", "add", "publish", "remove", "upgrade", "dlx"]),
    ("bun", &["install", "i", "add", "publish", "remove", "x"]),
    ("cargo", &["publish", "install", "uninstall", "yank", "login", "owner"]),
];

/// Every word of a command, split on spaces and the shell's joining marks.
fn words(command: &str) -> Vec<&str> {
    command.split(|c: char| c.is_whitespace() || "|;&()<>`".contains(c)).filter(|w| !w.is_empty()).collect()
}

fn program(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

fn everyday_command(command: &str, cwd: &Path) -> bool {
    let command = command.trim();
    if command.is_empty() || command.len() > SHOWN_MAX || command.contains(['\n', '\r', '$', '`', '\\']) {
        return false;
    }
    // Locust's own judgement first: it is silent (None) unless it can read every part, and silent is unknown.
    match plain_command(command) {
        Some(plain) if !plain.careful => {}
        _ => return false,
    }
    let all = words(command);
    // Every word that names a place must stay inside the folder: no home, no root, no way up.
    // A place can stand inside an option too: `--output=/a`, `-C/a`.
    let places = all.iter().flat_map(|w| {
        let value = w.split_once('=').map(|(_, value)| value);
        let glued = w.strip_prefix('-').filter(|rest| !rest.starts_with('-')).and_then(|rest| rest.get(1..));
        [Some(*w), value, glued].into_iter().flatten().filter(|place| !place.is_empty())
    });
    let leaves = places.into_iter().any(|w| {
        let w = w.trim_start_matches(|c| c == '=' || c == '\'' || c == '"');
        let word = Path::new(w);
        // PowerShell/Git Bash may name a DOS drive with forward slashes.
        // A drive-relative word has a prefix too, but is not an absolute
        // name we can prove lies under this cwd. Root-relative words were
        // already refused on every system.
        let names_root = w.starts_with('/') || word.has_root() ||
            matches!(word.components().next(), Some(Component::Prefix(_)));
        w.starts_with('~') || w.split('/').any(|part| part == "..") || (names_root && !inside(word, cwd)) || reaches_what_runs(word, cwd)
    });
    if leaves || all.iter().any(|w| w.starts_with("--force") || w.starts_with("--output") || *w == "--amend" || *w == "--fix" || *w == "-f" || *w == "--hard" || *w == "--delete") {
        return false;
    }
    // Each command in the chain: a risky program, or a risky subcommand of a known one.
    command.split(|c| "|;&".contains(c)).all(|part| {
        let part = words(part);
        let Some(first) = part.first().map(|w| program(w)) else { return true };
        if RISKY_PROGRAMS.contains(&first) {
            return false;
        }
        // Any later word, not only the first: an option's value (`git -c x=y push`, `npm --prefix web install`) would
        // otherwise stand in for the subcommand. A word that only looks like one (`git log --grep push`) is refused too.
        !RISKY_SUBCOMMANDS.iter().any(|(name, subs)| *name == first && part.iter().skip(1).any(|w| subs.contains(w)))
    })
}

/// Allow once, and nothing else.
pub fn allow_reply() -> String {
    json!({ "hookSpecificOutput": { "hookEventName": "PermissionRequest", "decision": { "behavior": "allow" } } }).to_string()
}

/// Deny, with the reason Claude is told, and Claude carries on.
pub fn deny_reply() -> String {
    json!({ "hookSpecificOutput": { "hookEventName": "PermissionRequest", "decision": {
        "behavior": "deny", "message": "The person denied this from Locust Buddy.", "interrupt": false
    } } })
    .to_string()
}

/// The answer to a held question: its questions echoed back, with the chosen option as the answer. `None` for an
/// option it never offered.
pub fn choice_reply(event: &Value, label: &str) -> Option<String> {
    let Buttons::Choose { question, options } = single_choice(event)? else { return None };
    if !options.iter().any(|o| o == label) {
        return None;
    }
    let questions = event.get("tool_input")?.get("questions")?.clone();
    Some(
        json!({ "hookSpecificOutput": { "hookEventName": "PreToolUse", "permissionDecision": "allow", "updatedInput": {
            "questions": questions, "answers": { question: label }
        } } })
        .to_string(),
    )
}

#[cfg(test)]
#[path = "only_everyday_asks_get_buttons_tests.rs"]
mod only_everyday_asks_get_buttons_tests;
