//! The colours of code, one list for every place that shows it: replies, rooms, Quick Ask, the file viewer and diffs.
//!
//! They are Electron's (shell.css:1544-1561) but for two kinds, which Colin asked for on 23 Dec after Claude's diffs
//! (docs/KNOWN-DIFFERENCES.md): types have an orange of their own, where Electron draws them as keywords, and numbers
//! and constants are teal, where Electron has amber. Electron has no token for either, so their values are here, each
//! at least 4.5 to 1 on every ground code sits on, a diff's changed words included.
use super::{parse_color, tokens};
use rune::Color;
use rune_kit::syntax::{Syntax, SyntaxTheme};

const TYPE: [&str; 2] = ["#f0a875", "#8f3f0c"];
const CONSTANT: [&str; 2] = ["#74d3cf", "#075f5d"];

fn own([on_dark, on_light]: [&str; 2], dark: bool) -> Color {
    parse_color(if dark { on_dark } else { on_light }).expect("a code colour is a hex colour")
}

/// The colour of one kind of token; `None` is the plain colour of the code around it.
pub(crate) fn code_ink(dark: bool, kind: Syntax) -> Option<Color> {
    let t = tokens(dark);
    Some(match kind {
        Syntax::Keyword => t.color("violet-text"),
        Syntax::Type => own(TYPE, dark),
        Syntax::Number => own(CONSTANT, dark),
        Syntax::String | Syntax::Inserted => t.color("green-text"),
        Syntax::Function => t.color("blue-text"),
        Syntax::Parameter => t.color("text-primary"),
        Syntax::Comment | Syntax::Punctuation => t.color("text-muted"),
        Syntax::Deleted => t.color("red-text"),
        _ => return None,
    })
}

/// The same colours for a fenced block in Markdown, on `plain` words.
pub(crate) fn code_theme(dark: bool, plain: Color) -> SyntaxTheme {
    [
        Syntax::Keyword, Syntax::Type, Syntax::Number, Syntax::String, Syntax::Inserted, Syntax::Function,
        Syntax::Parameter, Syntax::Comment, Syntax::Punctuation, Syntax::Deleted, Syntax::Property,
    ]
    .into_iter()
    .fold(SyntaxTheme::neutral(dark), |theme, kind| theme.with(kind, code_ink(dark, kind).unwrap_or(plain)))
}

/// Reply source scopes from pinned Shiki (codeColors.ts:25–57,134–143;
/// shell.css:1549–1561). Use the existing markup scanner's source mode,
/// which distinguishes tag names and attributes without a second scan.
pub(crate) fn reply_scopes(language: Option<&str>, code: &str) -> Vec<rune_kit::syntax::Highlight> {
    use rune_kit::syntax::{Paint, Syntax};
    let is = |names: &[&str]| language.is_some_and(|lang| names.iter().any(|name| lang.eq_ignore_ascii_case(name)));
    if is(&["html", "htm", "xml", "svg"]) {
        // Replace the built-in cache entry with a source-scope entry in
        // the same bounded Rune Kit cache. A file view can ask for the
        // same text again on its next draw; do not scan it each time.
        return rune_kit::syntax::Highlighter::new(|language, code| {
            let mut spans = rune_kit::syntax::html_source(code);
            if language.is_some_and(|lang| ["xml", "svg"].iter().any(|name| lang.eq_ignore_ascii_case(name))) {
                // Attribute assignment is plain in XML, unlike HTML.
                spans.retain(|(r, p)| *p != Paint::Kind(Syntax::Keyword) || &code[r.clone()] != "=");
            }
            spans
        }).highlight(language, code).to_vec();
    }
    if is(&["diff", "patch"]) {
        // A diff's whole-line scopes need no semantic scan followed by an
        // ink pass. Reuse the bounded highlighter cache and its 32 KiB
        // line-end clipping, as for other sources.
        return rune_kit::syntax::Highlighter::new(|_, code| diff_source(code))
            .highlight(language, code).to_vec();
    }
    rune_kit::syntax::highlight(language, code).to_vec()
}

/// Pinned Shiki 4.4.3's diff grammar: whole added/deleted lines (including
/// file headers), except bare separators and context hunk ranges. Lines
/// describing metadata have no ink. Context-diff '<'/'>' and '#' use the
/// same observed deletion/addition/comment tones. Keep original UTF-8
/// offsets and omit CR/LF, never scan a second time.
fn diff_source(code: &str) -> Vec<rune_kit::syntax::Highlight> {
    use rune_kit::syntax::{Paint, Syntax};
    // Match Rune Kit scan.rs MAX_TOKENS while collecting, not only after
    // its Highlighter tidies the answer. The Highlighter also clips input.
    const MAX_SCOPES: usize = 8192;
    let mut spans = Vec::new();
    let mut at = 0;
    for line in code.split_inclusive('\n') {
        let body = line.strip_suffix('\n').unwrap_or(line);
        let body = body.strip_suffix('\r').unwrap_or(body);
        let bytes = body.as_bytes();
        let kind = match bytes.first().copied() {
            Some(b'+') => Some(Syntax::Inserted),
            Some(b'-') if bytes == b"---"
                || (bytes.len() >= 10 && bytes.starts_with(b"--- ") && bytes.ends_with(b" ----")) => None,
            Some(b'-') => Some(Syntax::Deleted),
            Some(b'>') if bytes.len() == 1 || bytes.get(1) == Some(&b' ') => Some(Syntax::Inserted),
            Some(b'<') if bytes.len() == 1 || bytes.get(1) == Some(&b' ') => Some(Syntax::Deleted),
            Some(b'*') if bytes.starts_with(b"*** ") && bytes.len() > 4
                && !(bytes.len() >= 10 && bytes.ends_with(b" ****")) => Some(Syntax::Deleted),
            Some(b'#') => Some(Syntax::Comment),
            _ => None,
        };
        if let Some(kind) = kind {
            spans.push((at..at + body.len(), Paint::Kind(kind)));
            if spans.len() == MAX_SCOPES { break; }
        }
        at += line.len();
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job239_diff_collection_stops_before_the_cache_has_to_trim_it() {
        // The public cache also caps spans, so test this producer before
        // that redundant safety net. It must not allocate every dense row.
        assert_eq!(diff_source(&"+\n".repeat(9000)).len(),8192);
    }

    fn contrast(a: Color, b: Color) -> f32 {
        let light = |c: Color| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
        let (x, y) = (light(a) + 0.05, light(b) + 0.05);
        x.max(y) / x.min(y)
    }

    // KNOWN-DIFFERENCES, 23 Dec.
    #[test]
    fn types_and_constants_have_colours_of_their_own_and_stay_readable_on_every_ground() {
        let changed = ["#1f3524", "#402121", "#2b5033", "#5c2c2f"];
        for dark in [true, false] {
            let t = tokens(dark);
            let mut grounds: Vec<Color> = ["bg-window", "bg-raised", "bg-bubble-user", "diff-surface", "diff-add-bg",
                "diff-del-bg", "diff-add-word", "diff-del-word"].iter().map(|name| t.color(name)).collect();
            if dark {
                grounds.extend(changed.iter().map(|hex| parse_color(hex).unwrap()));
            }
            let kinds = [Syntax::Keyword, Syntax::Type, Syntax::Number, Syntax::String, Syntax::Function];
            let inks: Vec<Color> = kinds.iter().map(|&kind| code_ink(dark, kind).unwrap()).collect();
            for (at, ink) in inks.iter().enumerate() {
                assert!(!inks[..at].contains(ink), "{:?} shares its colour, dark={dark}", kinds[at]);
            }
            for ink in [inks[1], inks[2]] {
                for &ground in &grounds {
                    assert!(contrast(ink, ground) >= 4.5, "{ink:?} on {ground:?}: {}, dark={dark}", contrast(ink, ground));
                }
            }
        }
    }
}
