//! A flowchart's backtick string, reduced to inert text and Rune font spans.
use rune::Span;

use crate::{clean, clean_quoted};

const MAX_MARKDOWN_BYTES: usize = 16 * 1024;
const MAX_SPANS: usize = 128;

#[derive(Debug, Default)]
pub(crate) struct FlowLabel {
    pub text: String,
    pub spans: Vec<Span>,
}

impl FlowLabel {
    pub fn read(source: &str, markdown: bool) -> Self {
        Self::from_clean(source, clean(source), markdown)
    }

    pub fn quoted(source: &str, markdown: bool) -> Self {
        let s = source.trim();
        let inner = s
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .unwrap_or(s);
        Self::from_clean(inner, clean_quoted(source), markdown)
    }

    fn from_clean(source: &str, text: String, markdown: bool) -> Self {
        if markdown && is_string(source) && text.len() <= MAX_MARKDOWN_BYTES {
            marked(&text)
        } else {
            Self {
                text,
                spans: Vec::new(),
            }
        }
    }
}

pub(crate) fn is_string(source: &str) -> bool {
    source
        .trim()
        .strip_prefix('`')
        .and_then(|s| s.strip_suffix('`'))
        .is_some_and(|inner| inner.bytes().rev().take_while(|&b| b == b'\\').count() % 2 == 0)
}

#[derive(Clone, Copy)]
enum Style {
    Bold,
    Italic,
    Both,
    Code,
}

enum Kind {
    Open(usize),
    Close(usize, Style),
    Escape,
}

/// Match delimiters first so that a never-closed marker never disappears.
fn marked(s: &str) -> FlowLabel {
    let mut changes = Vec::new();
    let mut open: Vec<(usize, char, usize)> = Vec::new();
    let mut pairs = 0;
    let mut i = 0;
    while i < s.len() {
        let rest = &s[i..];
        let ch = rest.chars().next().expect("not empty");
        if ch == '\\' && rest[1..].starts_with(['*', '_', '`', '\\']) {
            changes.push((i, 1, Kind::Escape));
            i += 2;
        } else if ch == '`' {
            let count = rest.bytes().take_while(|&b| b == b'`').count();
            let mut end = i + count;
            while let Some(at) = s[end..].find('`') {
                end += at;
                let n = s[end..].bytes().take_while(|&b| b == b'`').count();
                if n == count {
                    if end > i + count {
                        changes.push((i, count, Kind::Open(pairs)));
                        changes.push((end, count, Kind::Close(pairs, Style::Code)));
                        pairs += 1;
                    }
                    break;
                }
                end += n;
            }
            i = if s.as_bytes().get(end) == Some(&b'`') {
                end + count
            } else {
                i + count
            };
        } else if ch == '*' || ch == '_' {
            let count = rest.bytes().take_while(|&b| b == ch as u8).count();
            let before = s[..i].chars().next_back();
            let after = s[i + count..].chars().next();
            let inside_word = ch == '_'
                && before.is_some_and(char::is_alphanumeric)
                && after.is_some_and(char::is_alphanumeric);
            if count <= 3 && !inside_word {
                let mut left = count;
                if before.is_some_and(|c| !c.is_whitespace()) {
                    while let Some(at) = open.iter().rposition(|&(start, marker, size)| {
                        marker == ch
                            && (size == left || (count == 3 && size < left))
                            && start + size < i
                    }) {
                        let (start, _, size) = open[at];
                        // Any intervening marker with no matching close stays in the text.
                        open.truncate(at);
                        let style = match size {
                            1 => Style::Italic,
                            2 => Style::Bold,
                            _ => Style::Both,
                        };
                        changes.push((start, size, Kind::Open(pairs)));
                        changes.push((i + count - left, size, Kind::Close(pairs, style)));
                        pairs += 1;
                        left -= size;
                    }
                }
                if left > 0
                    && after.is_some_and(|c| !c.is_whitespace())
                    && open.len() < crate::MAX_DEPTH
                {
                    open.push((i + count - left, ch, left));
                }
            }
            i += count;
        } else {
            i += ch.len_utf8();
        }
        // Keep the text engine's span count bounded, even in a single huge label.
        if pairs > MAX_SPANS {
            return FlowLabel {
                text: s.to_owned(),
                spans: Vec::new(),
            };
        }
    }

    changes.sort_unstable_by_key(|(at, _, _)| *at);
    let mut starts = vec![0; pairs];
    let mut text = String::with_capacity(s.len());
    let mut spans = Vec::with_capacity(pairs);
    let mut from = 0;
    for (at, width, kind) in changes {
        text.push_str(&s[from..at]);
        from = at + width;
        match kind {
            Kind::Open(id) => starts[id] = text.len(),
            Kind::Close(id, style) => {
                let span = Span::new(starts[id], text.len());
                spans.push(match style {
                    Style::Bold => span.bold(),
                    Style::Italic => span.italic(),
                    Style::Both => span.bold().italic(),
                    Style::Code => span.mono(),
                });
            }
            Kind::Escape => {}
        }
    }
    text.push_str(&s[from..]);
    FlowLabel { text, spans }
}
