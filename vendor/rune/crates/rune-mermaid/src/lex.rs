//! Tokens for the diagram kinds Mermaid reads with its Langium grammars (`@mermaid-js/parser`:
//! radar, architecture): words, quoted strings, numbers and punctuation, each with the index of
//! the source line it came from, so a statement that does not read can be named and skipped.

/// One token and the body line it is on.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Tok<'a> {
    pub line: usize,
    pub kind: T<'a>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum T<'a> {
    /// `[\w]([-\w]*\w)?` (ASCII word characters, as JavaScript's `\w`).
    Word(&'a str),
    /// A `"…"` or `'…'` string, without its quotes, `\x` read as `x`.
    Str(String),
    /// `0`, `12`, `1.5` (no sign, no exponent).
    Num(f64),
    /// `title …` at the start of a statement: the rest of the line.
    Title(&'a str),
    /// Any other character: `[`, `]`, `{`, `}`, `,`, `:`, `(`, `)`, `<`, `>`, `-`.
    P(char),
    /// The end of a line.
    Eol,
}

fn word_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// The tokens of `lines`, with a [`T::Eol`] after each. `accTitle: …` and `accDescr: …` lines and
/// `accDescr { … }` blocks, and `%%` comments, are left out.
pub(crate) fn tokens<'a>(lines: &[&'a str]) -> Vec<Tok<'a>> {
    let mut out = Vec::new();
    let mut in_descr = false;
    for (line, &text) in lines.iter().enumerate() {
        let b = text.as_bytes();
        let mut i = 0;
        let mut first = true;
        while i < b.len() {
            if in_descr {
                match text[i..].find('}') {
                    Some(j) => {
                        i += j + 1;
                        in_descr = false;
                        continue;
                    }
                    None => break,
                }
            }
            let c = b[i];
            if c == b' ' || c == b'\t' {
                i += 1;
                continue;
            }
            let rest = &text[i..];
            if rest.starts_with("%%") {
                break;
            }
            if first {
                first = false;
                let keyword = |k: &str| rest.strip_prefix(k).filter(|r| r.is_empty() || r.starts_with([' ', '\t', ':', '{']));
                if let Some(r) = keyword("title").filter(|r| !r.starts_with([':', '{'])) {
                    out.push(Tok { line, kind: T::Title(r.split("%%").next().unwrap_or("").trim()) });
                    break;
                }
                if keyword("accTitle").is_some_and(|r| r.trim_start().starts_with(':')) {
                    break;
                }
                if let Some(r) = keyword("accDescr") {
                    let r = r.trim_start();
                    if r.starts_with(':') {
                        break;
                    }
                    if let Some(after) = r.strip_prefix('{') {
                        match after.find('}') {
                            Some(j) => {
                                i = text.len() - after.len() + j + 1;
                                continue;
                            }
                            None => {
                                in_descr = true;
                                break;
                            }
                        }
                    }
                }
            }
            if c == b'"' || c == b'\'' {
                let mut s = String::new();
                let mut j = i + 1;
                let mut closed = false;
                while j < b.len() {
                    match b[j] {
                        b'\\' if j + 1 < b.len() => {
                            let ch = text[j + 1..].chars().next().unwrap_or('\\');
                            s.push(ch);
                            j += 1 + ch.len_utf8();
                        }
                        q if q == c => {
                            closed = true;
                            j += 1;
                            break;
                        }
                        _ => {
                            let ch = text[j..].chars().next().unwrap_or(' ');
                            s.push(ch);
                            j += ch.len_utf8();
                        }
                    }
                }
                if closed {
                    out.push(Tok { line, kind: T::Str(s) });
                    i = j;
                } else {
                    out.push(Tok { line, kind: T::P(c as char) });
                    i += 1;
                }
                continue;
            }
            if c.is_ascii_digit() {
                let mut j = i;
                while j < b.len() && b[j].is_ascii_digit() {
                    j += 1;
                }
                if j + 1 < b.len() && b[j] == b'.' && b[j + 1].is_ascii_digit() {
                    j += 1;
                    while j < b.len() && b[j].is_ascii_digit() {
                        j += 1;
                    }
                }
                // A number runs into a word (`2x`): the whole is a word, as Langium's longest match.
                if j < b.len() && (word_char(b[j]) || b[j] == b'-') {
                    let w = word_end(b, i);
                    out.push(Tok { line, kind: T::Word(&text[i..w]) });
                    i = w;
                } else {
                    out.push(Tok { line, kind: T::Num(text[i..j].parse().unwrap_or(0.0)) });
                    i = j;
                }
                continue;
            }
            if word_char(c) {
                let w = word_end(b, i);
                out.push(Tok { line, kind: T::Word(&text[i..w]) });
                i = w;
                continue;
            }
            let ch = rest.chars().next().unwrap_or(' ');
            out.push(Tok { line, kind: T::P(ch) });
            i += ch.len_utf8();
        }
        out.push(Tok { line, kind: T::Eol });
    }
    out
}

/// The end of the word starting at `i`: word characters and inner `-`, never a trailing `-`.
fn word_end(b: &[u8], i: usize) -> usize {
    let mut j = i;
    let mut end = i;
    while j < b.len() && (word_char(b[j]) || b[j] == b'-') {
        if word_char(b[j]) {
            end = j + 1;
        }
        j += 1;
    }
    end
}

/// A cursor over tokens.
pub(crate) struct Toks<'t, 'a> {
    pub t: &'t [Tok<'a>],
    pub i: usize,
}

impl<'t, 'a> Toks<'t, 'a> {
    pub fn peek(&self) -> Option<&'t T<'a>> {
        self.t.get(self.i).map(|t| &t.kind)
    }
    pub fn next(&mut self) -> Option<&'t T<'a>> {
        let t = self.peek();
        self.i += 1;
        t
    }
    pub fn line(&self) -> usize {
        self.t.get(self.i).or(self.t.last()).map_or(0, |t| t.line)
    }
    pub fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(&T::P(c)) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    pub fn word(&mut self) -> Option<&'a str> {
        match self.peek() {
            Some(T::Word(w)) => {
                self.i += 1;
                Some(w)
            }
            _ => None,
        }
    }
    pub fn skip_eols(&mut self) {
        while self.peek() == Some(&T::Eol) {
            self.i += 1;
        }
    }
    /// Past the end of the current line.
    pub fn skip_line(&mut self) {
        while let Some(t) = self.next() {
            if *t == T::Eol {
                break;
            }
        }
    }
}

#[cfg(test)]
#[path = "lex_tests.rs"]
mod tests;
