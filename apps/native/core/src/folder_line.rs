//! A brief that names its folder: `Folder: /path/to/it` on the first line of a message pasted into a new conversation
//! (COLIN-ASKS row 74, a Rust-only addition: docs/KNOWN-DIFFERENCES.md "A pasted brief picks its folder").
//!
//! The person pastes the brief and reads it, so the folder it names is one they chose; the chip shows it before Send.
//! Only an absolute path (or one under `~/`) that is a folder on this machine counts, and only on the first line, so a
//! "Folder:" quoted further down a message never moves anything.
use std::path::{Path, PathBuf};

/// The word that starts the line.
const LEAD: &str = "folder:";

/// The folder a message's first line names, if it is one: `Folder: <path>`, any case, the path optionally in backticks
/// or quotes. Nothing for a relative path, a path with characters a person cannot see, or no such line.
pub fn named_folder(message: &str, home: Option<&Path>) -> Option<PathBuf> {
    let first = message.lines().find(|line| !line.trim().is_empty())?.trim();
    let head = first.get(..LEAD.len())?;
    if !head.eq_ignore_ascii_case(LEAD) {
        return None;
    }
    let raw = first[LEAD.len()..].trim().trim_matches(|c| matches!(c, '`' | '"' | '\''));
    if raw.is_empty() || raw.chars().any(|c| c.is_control() || crate::locust_link::unseen_char(c)) {
        return None;
    }
    let path = match raw.strip_prefix("~/") {
        Some(rest) => home?.join(rest),
        None => PathBuf::from(raw),
    };
    path.is_absolute().then_some(path)
}

#[cfg(test)]
#[path = "folder_line_tests.rs"]
mod tests;
