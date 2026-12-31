//! Reading a Codex Cloud conversation back. `codex exec --cloud --json` tells what is said while its line holds, and
//! nothing afterwards: Codex's own view (`codex resume --cloud`) is the one place that shows what was said while no one
//! was listening. It is opened in a terminal nobody sees, so wide that Codex never folds a line, read, and closed.
//! Nothing is typed into it.
//!
//! While a task works, its view leaves out what the answer said before the view was opened, and draws what is being said
//! from the middle of a sentence. It has the whole answer only when opened after the end (0.180.0).

/// Wider than any paragraph Codex writes, so a line of the view is a line of the answer.
pub(crate) const COLUMNS: u16 = 4_000;
/// How long the view is held open: it draws a long conversation in about five seconds.
pub(crate) const SECONDS: u64 = 12;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Standing {
    Working,
    /// It ended while the view was open, which then shows the end of the answer without the rest: to be read again.
    JustEnded,
    Done,
    Failed(String),
    /// Idle, with neither an ending nor a failure drawn. The view says so before it has drawn anything too, so its words
    /// can be half of what was said.
    Quiet,
    /// The conversation was drawn, and the message asked about is not in it.
    NotThere,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Seen {
    /// What Codex said to the message asked about, oldest first. Whole only once the task is over.
    pub(crate) messages: Vec<String>,
    pub(crate) standing: Standing,
}

/// The letters and digits of a text: the live line has the markdown (`**`, backticks), the view has it drawn. A link's
/// address goes from both: the live line has it whole, the view from the repository's folder on.
fn plain(text: &str) -> String {
    let mut kept = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('(') {
        kept.push_str(&rest[..open]);
        rest = &rest[open + 1..];
        if let Some(end) = rest.find(|c: char| c == ')' || c.is_whitespace()) && rest[end..].starts_with(')') {
            rest = &rest[end + 1..];
        }
    }
    kept.push_str(rest);
    kept.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The same words, told by how they begin. Those without a letter or a digit ("?") are compared as they are.
pub(crate) fn same(a: &str, b: &str) -> bool {
    let (a_words, b_words) = (plain(a), plain(b));
    if a_words.is_empty() && b_words.is_empty() { return a.trim() == b.trim(); }
    const BEGINNING: usize = 80;
    a_words.chars().take(BEGINNING).eq(b_words.chars().take(BEGINNING))
}

/// The view's lines in the order Codex wrote them, without colours, and the states it announced. What it paints
/// at a place of its own (the message box, the footer) is not the conversation.
fn lines(drawn: &str) -> (Vec<String>, Vec<String>) {
    let mut out = Vec::new();
    let mut line = String::new();
    let mut painted = true;
    let mut states = Vec::new();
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
                        states.extend(said.split(':').find_map(|part| part.strip_prefix("state=")).map(str::to_owned));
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
    (out, states)
}

enum Block {
    Person(String),
    Codex(String),
    Trouble(String),
    Ended,
}

/// `  Worked for 4m 0s • Dec 27 at 9:44 PM`, which Codex draws under an answer that is over. Words that only begin that
/// way ("Worked for 5 years") are part of what was said.
fn ending(line: &str) -> bool {
    let Some(rest) = line.trim().strip_prefix("Worked for ") else { return false };
    let time = rest.split('•').next().unwrap_or_default();
    time.split_whitespace().next().is_some() && time.split_whitespace().all(|part| {
        let unit = part.trim_start_matches(|c: char| c.is_ascii_digit());
        unit.len() < part.len() && matches!(unit, "d" | "h" | "m" | "s" | "ms")
    })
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
        } else if ending(line) {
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

/// A table as it was written: the view draws it with lines between the rows. One whose cells cannot be told apart (an
/// empty one) stays as drawn.
fn tables(words: &str) -> String {
    let drawn_with = |line: &str, c: char| line.contains(c) && line.chars().all(|one| one == c || one == ' ');
    let cells = |line: &str| -> Vec<String> {
        line.trim().split("  ").map(str::trim).filter(|cell| !cell.is_empty()).map(|cell| cell.replace('|', "\\|")).collect()
    };
    let row = |cells: &[String]| format!("| {} |", cells.join(" | "));
    let lines: Vec<&str> = words.lines().collect();
    let mut out: Vec<String> = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let columns = lines.get(at + 1).filter(|line| drawn_with(line, '━')).map_or(0, |line| line.split_whitespace().count());
        let end = at + 2 + lines.iter().skip(at + 2).take_while(|line| !line.trim().is_empty()).count();
        let rows: Vec<Vec<String>> = if columns < 2 { Vec::new() } else {
            std::iter::once(lines[at]).chain(lines[at + 2..end].iter().copied().filter(|line| !drawn_with(line, '─'))).map(cells).collect()
        };
        if rows.is_empty() || rows.iter().any(|cells| cells.len() != columns) {
            out.push(lines[at].to_owned());
            at += 1;
            continue;
        }
        if out.last().is_some_and(|line| !line.trim().is_empty()) {
            out.push(String::new());
        }
        out.push(row(&rows[0]));
        out.push(format!("|{}", " --- |".repeat(columns)));
        out.extend(rows[1..].iter().map(|cells| row(cells)));
        at = end;
    }
    out.join("\n")
}

/// The messages before a turn's own that asked in the same words: those that were answered, and those that may not have
/// reached the cloud.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Before {
    pub answered: usize,
    pub maybe: usize,
}

/// What the view shows of the answer to `prompt`. Until one more than the answered ones is drawn, the newest of those is
/// not taken for it, unless it is known to be there (`taken`). One drawn after all that Locust sent was sent from Codex
/// itself. None when it drew no conversation: a question, a sign-in, an error.
pub(crate) fn look(drawn: &str, prompt: &str, before: Before, taken: bool) -> Option<Seen> {
    let (lines, states) = lines(drawn);
    let blocks = blocks(&lines);
    let asked: Vec<usize> = blocks.iter().enumerate()
        .filter(|(_, block)| matches!(block, Block::Person(words) if same(words, prompt))).map(|(at, _)| at).collect();
    if let Some(last) = asked.len().checked_sub(1) && (taken || last >= before.answered) {
        return answer(&blocks, &states, asked[last.min(before.answered + before.maybe)]);
    }
    blocks.iter().any(|block| matches!(block, Block::Codex(_) | Block::Ended))
        .then(|| Seen { messages: Vec::new(), standing: Standing::NotThere })
}

/// The answer to the newest message with these words.
#[cfg(test)]
pub(crate) fn read(drawn: &str, prompt: &str) -> Option<Seen> {
    look(drawn, prompt, Before { answered: 0, maybe: usize::MAX }, true).filter(|seen| seen.standing != Standing::NotThere)
}

/// The answer to the message drawn as block `from`.
fn answer(blocks: &[Block], states: &[String], from: usize) -> Option<Seen> {
    let rest = &blocks[from + 1..];
    let until = rest.iter().position(|block| matches!(block, Block::Person(_)));
    let mine = &rest[..until.unwrap_or(rest.len())];
    let mut messages = Vec::new();
    let mut standing = None;
    for block in mine {
        match block {
            // A step Codex took, drawn with its result under a corner: not something it said.
            Block::Codex(words) if words.lines().skip(1).any(|line| line.trim_start().starts_with('└')) => {}
            Block::Codex(words) => messages.push(tables(words.trim())),
            Block::Trouble(words) => standing = Some(Standing::Failed(words.split_whitespace().collect::<Vec<_>>().join(" "))),
            Block::Ended => standing = Some(Standing::Done),
            Block::Person(_) => {}
        }
    }
    let worked = states.iter().any(|state| state == "working");
    let standing = match (standing, until, states.last().map(String::as_str)) {
        // Someone went on from here in another app: this answer is over.
        (None, Some(_), _) => Standing::Done,
        (_, None, Some("working")) => Standing::Working,
        (_, None, _) if worked => Standing::JustEnded,
        (Some(standing), _, _) => standing,
        (None, None, Some("idle")) => Standing::Quiet,
        (None, None, _) => Standing::Working,
    };
    Some(Seen { messages, standing })
}

/// What was said that is not in the conversation yet, or None when the two do not meet anywhere and nothing can be
/// placed. Saved words are never changed. Both are in the order they were said, so each saved message is met once, from
/// the front: one that says the same as an earlier one is a message of its own.
pub(crate) fn missing(saved: &[String], seen: &[String]) -> Option<Vec<String>> {
    let mut at = 0;
    for kept in saved {
        if let Some(found) = seen[at..].iter().position(|one| same(one, kept)) { at += found + 1; }
    }
    (at > 0 || saved.is_empty() || seen.is_empty()).then(|| seen[at..].to_vec())
}

/// What the person sent, as the view draws it.
#[cfg(test)]
pub(crate) fn asked(drawn: &str) -> Vec<String> {
    blocks(&lines(drawn).0).into_iter().filter_map(|block| match block { Block::Person(words) => Some(words), _ => None }).collect()
}
