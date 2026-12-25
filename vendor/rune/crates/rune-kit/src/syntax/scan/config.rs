//! TOML and INI: sections, dotted/quoted keys, assignments and scalar values.
//! No parser or inference for an unnamed block; only the selected language.
use super::*;

pub(super) fn config(s: &[u8], mut i: usize, end: usize, lang: Lang, out: &mut Out) {
    use Syntax::*;
    let toml = lang == Lang::Toml;
    let mut line_start = true;
    let mut key = true;
    // A multiline TOML array (or inline table) is still a value on its next line.
    let mut nesting = 0usize;
    while i < end && !out.full {
        let start = i;
        let b = s[i];
        match b {
            b'\n' => { i += 1; line_start = true; key = nesting == 0; }
            b' ' | b'\t' | b'\r' => i += 1,
            b'#' if toml || line_start || start > 0 && s[start - 1].is_ascii_whitespace() => { i = line_end(s, i, end); out.push(start, i, Comment); }
            b';' if !toml && (line_start || start > 0 && s[start - 1].is_ascii_whitespace()) => { i = line_end(s, i, end); out.push(start, i, Comment); }
            b'[' if line_start && nesting == 0 => {
                let double = toml && at(s, i + 1, end) == b'[';
                i += 1 + usize::from(double);
                out.push(start, i, Punctuation);
                let name = i;
                while i < end && !matches!(s[i], b'\n' | b']') {
                    if toml && matches!(s[i], b'\"' | b'\'') { i = string_end(s, i, end, s[i], false); }
                    else { i += 1; }
                }
                out.push(name, i, Type);
                let close = i;
                if at(s, i, end) == b']' { i += 1; }
                if double && at(s, i, end) == b']' { i += 1; }
                out.push(close, i, Punctuation);
                line_start = false;
                key = false;
            }
            b'=' | b':' if key && (b == b'=' || !toml) => { i += 1; out.push(start, i, Punctuation); line_start = false; key = false; }
            b'"' | b'\'' => {
                i = if toml && at(s, i + 1, end) == b && at(s, i + 2, end) == b {
                    triple(s, i, end, b)
                } else if toml && b == b'\'' {
                    // TOML literal strings have no escape sequences.
                    i += 1;
                    while i < end && !matches!(s[i], b'\'' | b'\n') { i += 1; }
                    i + usize::from(at(s, i, end) == b'\'')
                } else { string_end(s, i, end, b, false) };
                out.push(start, i, if key { Property } else { String });
                line_start = false;
            }
            b'[' | b'{' if toml => { nesting += 1; i += 1; out.push(start, i, Punctuation); line_start = false; key = b == b'{'; }
            b']' | b'}' if toml => { nesting = nesting.saturating_sub(1); i += 1; out.push(start, i, Punctuation); line_start = false; key = false; }
            b',' | b'.' if toml && (b == b',' || key) => { i += 1; out.push(start, i, Punctuation); line_start = false; }
            _ => {
                // On the left, a key. On the right, bare Boolean/numeric/time
                // scalars in TOML, or INI's arbitrary unquoted text.
                while i < end && !matches!(s[i], b' ' | b'\t' | b'\r' | b'\n' | b'=' | b'"' | b'\'')
                    && !(toml && matches!(s[i], b'[' | b']' | b'{' | b'}' | b','))
                    && !(key && toml && s[i] == b'.')
                    && !(toml && s[i] == b'#')
                    && !(!toml && key && s[i] == b':')
                { i += 1; }
                // A token we could not identify is never allowed to stall the scanner.
                if i == start { i += utf8_len(s[i]); i = i.min(end); }
                let word = &s[start..i];
                let mut next = i;
                while matches!(at(s, next, end), b' ' | b'\t') { next += 1; }
                let is_key = key || (toml && nesting > 0 && at(s, next, end) == b'=');
                let num = word.strip_prefix(b"-").or_else(|| word.strip_prefix(b"+")).unwrap_or(word);
                let numeric = num.first().is_some_and(u8::is_ascii_digit) || is_word(num, &["inf", "nan"]);
                let boolean = is_word_ci(word, &["true", "false"]) || (!toml && is_word_ci(word, &["on", "off", "yes", "no"]));
                out.push(start, i, if is_key { Property } else if numeric || boolean { Number } else { String });
                line_start = false;
            }
        }
    }
}

fn triple(s: &[u8], i: usize, end: usize, q: u8) -> usize {
    let mut j = i + 3;
    while j < end {
        if q == b'"' && s[j] == b'\\' { j += 2; continue; }
        if s[j] == q && at(s, j + 1, end) == q && at(s, j + 2, end) == q { return j + 3; }
        j += 1;
    }
    end
}
