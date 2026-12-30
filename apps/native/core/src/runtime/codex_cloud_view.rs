//! Reading a Codex Cloud conversation back. `codex exec --cloud --json` tells what is said while its line holds, and
//! nothing afterwards: Codex's own view (`codex resume --cloud`) is the one place that shows what was said while no one
//! was listening. It is opened in a terminal nobody sees, so wide that Codex never folds a line, read, and closed.
//! Nothing is typed into it.

/// Wider than any paragraph Codex writes, so a line of the view is a line of the answer.
pub(crate) const COLUMNS: u16 = 4_000;
/// How long the view is held open: it draws a long conversation in about five seconds.
pub(crate) const SECONDS: u64 = 12;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Standing {
    Working,
    Done,
    Failed(String),
    /// Idle, with neither an ending nor a failure drawn.
    Quiet,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Seen {
    /// What Codex said to the message asked about, oldest first.
    pub(crate) messages: Vec<String>,
    pub(crate) standing: Standing,
}

/// The letters and digits of a text: the live line has the markdown (`**`, backticks), the view has it drawn.
fn plain(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The same words, told by how they begin: a link is drawn with its address, so the ends may differ.
fn same(a: &str, b: &str) -> bool {
    let (a, b) = (plain(a), plain(b));
    const BEGINNING: usize = 80;
    let (a_start, b_start): (String, String) = (a.chars().take(BEGINNING).collect(), b.chars().take(BEGINNING).collect());
    !a.is_empty() && a_start == b_start
}

/// The view's lines in the order Codex wrote them, without colours, and the last state it announced. What it paints
/// at a place of its own (the message box, the footer) is not the conversation.
fn lines(drawn: &str) -> (Vec<String>, Option<String>) {
    let mut out = Vec::new();
    let mut line = String::new();
    let mut painted = true;
    let mut state = None;
    let mut chars = drawn.chars().peekable();
    let mut end = |line: &mut String, painted: bool| {
        let said = std::mem::take(line);
        if !painted {
            out.push(said.trim_end().to_owned());
        }
    };
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                Some(']') => {
                    let mut words = String::new();
                    while let Some(c) = chars.next() {
                        if c == '\u{7}' {
                            break;
                        }
                        if c == '\u{1b}' {
                            chars.next();
                            break;
                        }
                        words.push(c);
                    }
                    if let Some(said) = words.strip_prefix("7501;") {
                        state = said.split(':').find_map(|part| part.strip_prefix("state=")).map(str::to_owned);
                    }
                }
                Some('[') => {
                    for c in chars.by_ref() {
                        if ('\u{40}'..='\u{7e}').contains(&c) {
                            if matches!(c, 'H' | 'f') {
                                end(&mut line, painted);
                                painted = true;
                            }
                            break;
                        }
                    }
                }
                _ => {}
            },
            '\n' => {
                end(&mut line, painted);
                painted = false;
            }
            c if c < ' ' => {}
            c => line.push(c),
        }
    }
    end(&mut line, painted);
    (out, state)
}

enum Block {
    Person(String),
    Codex(String),
    Trouble(String),
    Ended,
}

fn blocks(lines: &[String]) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    for line in lines {
        if let Some(words) = line.strip_prefix("› ") {
            out.push(Block::Person(words.to_owned()));
        } else if let Some(words) = line.strip_prefix("• ") {
            out.push(Block::Codex(words.to_owned()));
        } else if let Some(words) = line.strip_prefix("■ ") {
            out.push(Block::Trouble(words.to_owned()));
        } else if line.trim_start().strip_prefix("Worked for ").is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit())) {
            out.push(Block::Ended);
        } else {
            match out.last_mut() {
                Some(Block::Person(said) | Block::Codex(said) | Block::Trouble(said)) => {
                    said.push('\n');
                    said.push_str(line.strip_prefix("  ").unwrap_or(line));
                }
                _ => {}
            }
        }
    }
    out
}

/// What the view shows of the answer to `prompt`. None when it drew no conversation: a question, a sign-in, an error.
pub(crate) fn read(drawn: &str, prompt: &str) -> Option<Seen> {
    let (lines, state) = lines(drawn);
    let blocks = blocks(&lines);
    let asked = |block: &Block| matches!(block, Block::Person(words) if same(words, prompt));
    // The newest message with these words; the same words may have been sent before.
    let from = blocks.iter().rposition(asked)?;
    let rest = &blocks[from + 1..];
    let until = rest.iter().position(|block| matches!(block, Block::Person(_)));
    let mine = &rest[..until.unwrap_or(rest.len())];
    let mut messages = Vec::new();
    let mut standing = None;
    for block in mine {
        match block {
            // A step Codex took, drawn with its result under a corner: not something it said.
            Block::Codex(words) if words.lines().skip(1).any(|line| line.trim_start().starts_with('└')) => {}
            Block::Codex(words) => messages.push(words.trim().to_owned()),
            Block::Trouble(words) => standing = Some(Standing::Failed(words.split_whitespace().collect::<Vec<_>>().join(" "))),
            Block::Ended => standing = Some(Standing::Done),
            Block::Person(_) => {}
        }
    }
    let standing = match (standing, until, state.as_deref()) {
        // Someone went on from here in another app: this answer is over.
        (None, Some(_), _) => Standing::Done,
        (Some(standing), _, _) => standing,
        (None, None, Some("idle")) => Standing::Quiet,
        (None, None, _) => Standing::Working,
    };
    Some(Seen { messages, standing })
}

/// What was said that is not in the conversation yet, or None when the two do not meet anywhere and nothing can be
/// placed. Saved words are never changed.
pub(crate) fn missing(saved: &[String], seen: &[String]) -> Option<Vec<String>> {
    let Some(last) = saved.last() else { return Some(seen.to_vec()) };
    let at = seen.iter().rposition(|one| same(one, last))
        .or_else(|| seen.iter().rposition(|one| saved.iter().any(|kept| same(one, kept))));
    match at {
        Some(at) => Some(seen[at + 1..].iter().filter(|one| !saved.iter().any(|kept| same(one, kept))).cloned().collect()),
        None if seen.is_empty() => Some(Vec::new()),
        None => None,
    }
}

/// What the person sent, as the view draws it.
#[cfg(test)]
pub(crate) fn asked(drawn: &str) -> Vec<String> {
    blocks(&lines(drawn).0).into_iter().filter_map(|block| match block { Block::Person(words) => Some(words), _ => None }).collect()
}
