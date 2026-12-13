//! Small word rules of the thread: a thought's headline (missionView.ts `thoughtHeadline`) and a helper's one-line
//! summary as words (ActivityCard.tsx `plainSummary`, `helperResult`).
use regex::Regex;
use std::sync::OnceLock;

fn re(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("a fixed pattern"))
}

/// A thought's headline, when its summary leads with one: Codex writes "**Inspecting the config**" and then the
/// paragraph. The thread's line and the disclosure's body must agree on what counts as a headline.
pub fn thought_headline(text: &str) -> Option<String> {
    split_thought_headline(text).map(|(headline, _)| headline.to_owned())
}

/// Find the headline and everything after it (missionView.ts:2213–2216; ActivityCard.tsx:1162–1164).
/// A JavaScript regex without the Unicode flag counts UTF-16 units, not UTF-8 bytes.
pub fn split_thought_headline(text: &str) -> Option<(&str, &str)> {
    let (raw, body) = text.trim_start().strip_prefix("**")?.split_once("**")?;
    let headline = raw.trim();
    ((2..=80).contains(&raw.encode_utf16().count()) && !raw.contains(['*', '\n']) && !headline.is_empty())
        .then(|| (headline, body.trim_start()))
}

/// A helper's one-line summary as words: Markdown marks go, the words and code spans' contents stay.
pub fn plain_summary(text: &str) -> String {
    static HEAD: OnceLock<Regex> = OnceLock::new();
    static BOLD: OnceLock<Regex> = OnceLock::new();
    static UNDER: OnceLock<Regex> = OnceLock::new();
    static CODE: OnceLock<Regex> = OnceLock::new();
    static STAR: OnceLock<Regex> = OnceLock::new();
    static SPACE: OnceLock<Regex> = OnceLock::new();
    let t = re(&HEAD, r"^\s*#{1,6}\s+").replace(text, "");
    let t = re(&BOLD, r"\*\*([^*\n]+)\*\*").replace_all(&t, "$1");
    let t = re(&UNDER, r"__([^_\n]+)__").replace_all(&t, "$1");
    let t = re(&CODE, r"`([^`\n]+)`").replace_all(&t, "$1");
    // Single-star emphasis; the closing star must be followed by a space, a closing mark or the end (no lookahead in
    // `regex`, so the follower is captured and put back).
    let t = re(&STAR, r"(^|[\s(])\*([^*\s][^*\n]*?)\*($|[\s).,!?:;])").replace_all(&t, "$1$2$3");
    re(&SPACE, r"\s+").replace_all(&t, " ").trim().to_owned()
}

/// What a helper row says once it is settled and succeeded, without a background run: "reported back · …".
pub fn helper_reported_back(summary: Option<&str>) -> String {
    match summary {
        None => "reported back".into(),
        Some(s) => format!("reported back \u{b7} {}", plain_summary(s)),
    }
}
