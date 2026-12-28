//! The About you note and the lines teammates suggest for it (shared/about-you.ts): what a stored value may hold.

use serde_json::{Value, json};

use crate::people::bounded;

/// `MAX_ABOUT_YOU` (shared/about-you.ts:17). The box and the store share it, so nothing typed is cut after "Saved".
pub const MAX_NOTE: usize = 1500;
/// `MAX_ABOUT_YOU_SUGGESTIONS` (shared/about-you.ts:63).
pub const MAX_SUGGESTIONS: usize = 10;
/// `MAX_ABOUT_YOU_SUGGESTION` (shared/about-you.ts:64).
const MAX_SUGGESTION: usize = 300;

/// `parsedAboutYou`: trimmed and capped; nothing for an empty note or a value that is no text.
pub fn note(value: &Value) -> Option<String> {
    let text = bounded(value.as_str()?, MAX_NOTE);
    (!text.is_empty()).then_some(text)
}

/// `parsedAboutYouSuggestions`: only the entries that read whole, the newest ten.
pub fn suggestions(value: &Value) -> Vec<Value> {
    let id_reads = |id: &str| {
        id.strip_prefix("ays_").is_some_and(|rest| {
            (1..=64).contains(&rest.len()) && rest.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    };
    let mut kept: Vec<Value> = value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let id = entry["id"].as_str().filter(|id| id_reads(id))?;
            let text = bounded(entry["text"].as_str()?, MAX_SUGGESTION);
            let by = entry["by"].as_str()?;
            let at = entry["at"].as_str().filter(|at| chrono::DateTime::parse_from_rfc3339(at).is_ok())?;
            (!text.is_empty()).then(|| json!({"id": id, "text": text, "by": bounded(by, 80), "at": at}))
        })
        .collect();
    kept.drain(..kept.len().saturating_sub(MAX_SUGGESTIONS));
    kept
}

/// `withSuggestion`: the note with a suggested line added at its end, within the note's limit.
pub fn with_suggestion(note: &str, line: &str) -> String {
    let (base, line) = (note.trim(), line.trim());
    bounded(&if base.is_empty() { line.to_owned() } else { format!("{base}\n{line}") }, MAX_NOTE)
}

#[cfg(test)]
mod tests {
    use super::*;

    // case: keep only well-formed entries, the newest ten
    #[test]
    fn stored_suggestions_keep_only_well_formed_entries_and_the_newest_ten() {
        let at = "2026-09-28T01:00:00.000Z";
        let mut rows: Vec<Value> = (0..12).map(|i| json!({"id": format!("ays_{i}"), "text": format!("line {i}"), "by": "Ada", "at": at})).collect();
        rows.push(json!({"id": "bad", "text": "x", "by": "Ada", "at": at}));
        rows.push(json!({"id": "ays_when", "text": "x", "by": "Ada", "at": "now"}));
        rows.push(json!({"id": "ays_blank", "text": "  ", "by": "Ada", "at": at}));
        rows.push(json!({"id": "ays_who", "text": "x", "at": at}));
        let kept = suggestions(&json!(rows));
        assert_eq!(kept.iter().map(|row| row["text"].as_str().unwrap()).collect::<Vec<_>>(), (2..12).map(|i| format!("line {i}")).collect::<Vec<_>>());
        let long = suggestions(&json!([{"id": "ays_long", "text": "x".repeat(400), "by": "Ada", "at": at}]));
        assert_eq!(long[0]["text"].as_str().unwrap().len(), 300);
        assert!(suggestions(&json!("not a list")).is_empty());
    }

    // case: add a line at the end of the note, or make it the note
    #[test]
    fn a_suggested_line_goes_at_the_end_of_the_note_or_becomes_it() {
        assert_eq!(with_suggestion("Keep it short.", "Diffs, not prose."), "Keep it short.\nDiffs, not prose.");
        assert_eq!(with_suggestion("", "Diffs, not prose."), "Diffs, not prose.");
        assert_eq!(with_suggestion(&"x".repeat(1495), "Diffs, not prose.").len(), 1500);
    }

    // case: is trimmed, capped, and absent when empty or malformed
    #[test]
    fn the_note_is_trimmed_capped_and_absent_when_empty_or_malformed() {
        assert_eq!(note(&json!("  Keep answers short.  ")).as_deref(), Some("Keep answers short."));
        assert_eq!(note(&json!("   ")), None);
        assert_eq!(note(&json!(42)), None);
        assert_eq!(note(&json!("x".repeat(1550))).unwrap().len(), 1500);
    }
}
