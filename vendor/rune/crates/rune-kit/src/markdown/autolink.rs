//! Bare GFM autolinks (`https://…`, `http://…`, `www.…`) found in inline text.

use super::*;

/// Scans `inl.text` outside inline code and existing links for bare GFM autolinks (`https://…`,
/// `http://…`, `www.…`) and wires them into `inl.links` and `inl.spans`.
pub(super) fn autolink_inline(inl: &mut Inline, image_ranges: &[(usize, usize)]) {
    if !inl.text.contains("://") && !inl.text.contains("www.") {
        return;
    }
    let mut excluded: Vec<(usize, usize)> = inl
        .spans
        .iter()
        .filter(|(_, _, st)| matches!(st, Style::Code | Style::CodePad | Style::Link))
        .map(|&(a, b, _)| (a, b))
        .chain(image_ranges.iter().copied())
        // A block trims its trailing space after an image's range was taken, so a range can end past the text.
        .map(|(a, b)| (a.min(inl.text.len()), b.min(inl.text.len())))
        .collect();
    excluded.sort_unstable_by_key(|&(a, _)| a);

    let mut found: Vec<(usize, usize, String)> = Vec::new();
    let mut cursor = 0;
    for (ex_a, ex_b) in excluded {
        if cursor < ex_a {
            scan_bare_urls(&inl.text, cursor, ex_a, &mut found);
        }
        cursor = cursor.max(ex_b);
    }
    if cursor < inl.text.len() {
        scan_bare_urls(&inl.text, cursor, inl.text.len(), &mut found);
    }
    if found.is_empty() {
        return;
    }
    let had_links = !inl.links.is_empty();
    for (start, end, dest) in found {
        inl.links.push((start, end, dest));
        inl.spans.push((start, end, Style::Link));
    }
    if had_links {
        inl.links.sort_by_key(|l| l.0);
        // Keep `Style::Link` spans in `inl.spans` ordered by start byte to match `inl.links`.
        let mut link_ranges: Vec<(usize, usize)> = inl.links.iter().map(|&(a, b, _)| (a, b)).collect();
        let mut k = 0;
        for sp in &mut inl.spans {
            if matches!(sp.2, Style::Link) {
                (sp.0, sp.1) = link_ranges[k];
                k += 1;
            }
        }
        let _ = &mut link_ranges;
    }
}

/// How many would-be links one word may start that turn out not to be links before the rest of
/// the word is passed over. Each reads to the end of the word, so a word made of nothing else
/// would be read once for each of them.
const FALSE_STARTS: usize = 16;

fn scan_bare_urls(text: &str, seg_start: usize, seg_end: usize, out: &mut Vec<(usize, usize, String)>) {
    let bytes = text.as_bytes();
    let mut i = seg_start;
    // The end of the word being read, and how many false starts it has had.
    let (mut word_end, mut false_starts) = (seg_start, 0);
    while i < seg_end {
        let rest = &text[i..seg_end];
        let (prefix_len, is_www) = if rest.get(..8).is_some_and(|s| s.eq_ignore_ascii_case("https://")) {
            (8, false)
        } else if rest.get(..7).is_some_and(|s| s.eq_ignore_ascii_case("http://")) {
            (7, false)
        } else if rest.starts_with("www.") {
            (4, true)
        } else {
            i += rest.chars().next().map_or(1, char::len_utf8);
            continue;
        };
        let valid_prev = i == 0
            || matches!(bytes[i - 1], b' ' | b'\t' | b'\n' | b'*' | b'_' | b'~' | b'[')
            || (bytes[i - 1] == b'(' && (i < 2 || bytes[i - 2] != b']'));
        if !valid_prev {
            i += prefix_len;
            continue;
        }
        if i >= word_end {
            let raw_len = rest
                .find(|c: char| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>'))
                .unwrap_or(rest.len());
            (word_end, false_starts) = (i + raw_len, 0);
        }
        let mut end = word_end;
        trim_gfm_autolink(text, i, prefix_len, &mut end);
        let matched = &text[i..end];
        if valid_autolink_domain(&matched[prefix_len..], is_www) {
            let dest = if is_www { format!("http://{matched}") } else { matched.to_owned() };
            out.push((i, end, dest));
            i = end;
        } else {
            false_starts += 1;
            i = if false_starts < FALSE_STARTS { i + prefix_len } else { word_end };
        }
    }
}

/// GFM 6.9 extended autolink path trailing-punctuation trimming. The brackets are counted once
/// and each step looks only at the bytes it trims, so a long run of closing marks trims in one pass.
fn trim_gfm_autolink(text: &str, start: usize, prefix_len: usize, end: &mut usize) {
    let body_start = start + prefix_len;
    let count = |b: u8| text.as_bytes().get(body_start..*end).map_or(0, |body| body.iter().filter(|&&x| x == b).count());
    let (mut parens, mut brackets) = (count(b'(') as isize - count(b')') as isize, count(b'[') as isize - count(b']') as isize);
    loop {
        let slice = &text[start..*end];
        if slice.len() <= prefix_len {
            break;
        }
        let Some(last) = slice.chars().next_back() else { break };
        if matches!(last, '?' | '!' | '.' | ',' | ':' | '*' | '_' | '~' | '\'' | '"') {
            *end -= last.len_utf8();
            continue;
        }
        if last == ')' {
            if parens < 0 {
                parens += 1;
                *end -= 1;
                continue;
            }
            break;
        }
        if last == ']' {
            if brackets < 0 {
                brackets += 1;
                *end -= 1;
                continue;
            }
            break;
        }
        if last == ';' {
            // `&name;` at the end goes with the `;`: the letters and digits straight before it, after an `&`.
            let before_semi = &slice.as_bytes()[..slice.len() - 1];
            let letters = before_semi.iter().rev().take_while(|b| b.is_ascii_alphanumeric()).count();
            let amp = before_semi.len() - letters;
            if letters > 0 && amp > 0 && before_semi[amp - 1] == b'&' && amp - 1 >= prefix_len {
                *end = start + amp - 1;
                continue;
            }
            *end -= 1;
            continue;
        }
        break;
    }
}

/// Validates the authority/domain portion of a bare URL after `https://`, `http://`, or `www.`.
fn valid_autolink_domain(after_prefix: &str, is_www: bool) -> bool {
    let host_end = after_prefix.find(['/', '?', '#']).unwrap_or(after_prefix.len());
    let mut host = &after_prefix[..host_end];
    if let Some((h, port)) = host.rsplit_once(':')
        && !port.is_empty()
        && port.bytes().all(|b| b.is_ascii_digit())
    {
        host = h;
    }
    if host.is_empty()
        || !host.as_bytes()[0].is_ascii_alphanumeric()
        || host.ends_with('.')
        || host.ends_with('-')
        || !host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    {
        return false;
    }
    if is_www && !host.contains('.') {
        return false;
    }
    let segments: Vec<&str> = host.split('.').collect();
    if segments.iter().any(|s| s.is_empty()) {
        return false;
    }
    // GFM 6.9: the last two domain segments must not contain underscores.
    if segments.len() >= 2 && segments[segments.len() - 2..].iter().any(|s| s.contains('_')) {
        return false;
    }
    true
}
