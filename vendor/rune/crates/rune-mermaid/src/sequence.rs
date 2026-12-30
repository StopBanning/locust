//! Sequence diagrams: the parser for `sequenceDiagram` sources and their drawing.

use std::collections::HashMap;

use rune::Color;

pub(crate) use super::sequence_draw::draw;
use super::{MAX_DEPTH, MAX_ITEMS, clean, clean_quoted, parse_color_spec};

#[derive(Debug)]
pub(crate) struct Participant {
    #[cfg_attr(not(test), allow(dead_code, reason = "tests check parsing by id"))]
    pub id: String,
    pub label: String,
    pub kind: Kind,
    pub group: Option<usize>,
}

/// How a participant's head draws: `actor`, or a v11 `participant A@{ "type": "…" }`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Box,
    Actor,
    Boundary,
    Control,
    Entity,
    Database,
    Collections,
    Queue,
}

#[derive(Debug)]
pub(crate) struct ParticipantBox {
    pub title: String,
    pub color: Option<Color>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tip {
    None,
    Filled,
    Open,
    Cross,
}

#[derive(Debug)]
pub(crate) struct Message {
    pub from: usize,
    pub to: usize,
    pub text: String,
    pub dotted: bool,
    pub tip: Tip,
    pub both: bool,
    pub activate: bool,
    pub deactivate: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NotePos {
    Left(usize),
    Right(usize),
    Over(usize, usize),
}

#[derive(Debug)]
pub(crate) enum Event {
    Message(Message),
    Note(NotePos, String),
    Activate(usize),
    Deactivate(usize),
    /// `create`: the participant's head draws here instead of at the top.
    Create(usize),
    /// `destroy`: the participant's lifeline ends after its next message.
    Destroy(usize),
    /// `autonumber [start [step]]` from here on, or `autonumber off` (`None`).
    Number(Option<(u32, u32)>),
    /// A frame (`Some(kind)`) or a `rect` highlight band (`None`, with optional colour).
    Open { kind: Option<String>, label: String, fill: Option<Color> },
    Else(String),
    End,
}

#[derive(Debug)]
pub(crate) struct Sequence {
    pub title: Option<String>,
    pub participants: Vec<Participant>,
    pub boxes: Vec<ParticipantBox>,
    pub events: Vec<Event>,
    pub autonumber: bool,
}

/// A delimiter or potential boundary at its byte offset. Paired opening
/// delimiters jump to their closer; an unmatched mark keeps its ordinary role.
struct Mark {
    at: usize,
    ch: char,
    opens_quote: bool,
    closes_quote: bool,
    paired: Option<usize>,
}

fn quote_slot(ch: char) -> Option<usize> {
    match ch {
        '"' => Some(0),
        '\'' => Some(1),
        '`' => Some(2),
        _ => None,
    }
}

/// Split one physical line without touching message bytes. Only balanced
/// spans protect semicolons. Tokenize once, find quote and bracket pairs in
/// two passes, then skip paired spans on the way to each boundary.
fn sequence_statements(line: &str) -> Vec<&str> {
    let line = line.trim();
    if line.is_empty() || line.starts_with("%%") {
        return Vec::new();
    }
    if !line.contains(';') {
        return vec![line];
    }

    let mut marks = Vec::new();
    let (mut escaped, mut entity, mut previous) = (false, false, None);
    for (at, ch) in line.char_indices() {
        let before = previous.replace(ch);
        if escaped || ch == '\\' {
            escaped = !escaped;
            entity = false;
            continue;
        }
        let entity_end = ch == ';' && entity && before.is_some_and(|c: char| c.is_ascii_alphanumeric());
        entity = matches!(ch, '#' | '&') || (entity && ch.is_ascii_alphanumeric());
        let mark = matches!(ch, '"' | '\'' | '`' | '{' | '}' | '[' | ']' | '(' | ')' | ';')
            || (ch == '%' && line[at..].starts_with("%%"));
        if !mark || entity_end {
            continue;
        }
        // A word's apostrophe is not an opener; one between letters is not a
        // closer either (e.g. the contraction inside 'don't; split').
        let after_word = before.is_some_and(char::is_alphanumeric);
        marks.push(Mark {
            at,
            ch,
            opens_quote: ch != '\'' || !after_word,
            closes_quote: ch != '\'' || !after_word || !line[at + 1..].starts_with(char::is_alphanumeric),
            paired: None,
        });
    }
    let mut next_quote = [None; 3];
    for (i, mark) in marks.iter_mut().enumerate().rev() {
        if let Some(slot) = quote_slot(mark.ch) {
            if mark.opens_quote {
                mark.paired = next_quote[slot];
            }
            if mark.closes_quote {
                next_quote[slot] = Some(i);
            }
        }
    }

    // Heads let a closer find its nearest compatible opener without
    // rescanning the stack. Crossing an unmatched inner opener leaves it
    // literal, not in the way of an otherwise balanced outer span.
    let mut brackets = Vec::<(usize, usize, Option<usize>)>::new();
    let mut heads = [None; 3];
    let mut i = 0;
    while let Some(mark) = marks.get(i) {
        if let Some(close) = mark.paired {
            i = close + 1;
            continue;
        }
        if let Some((slot, opening)) = match mark.ch {
            '{' => Some((0, true)),
            '[' => Some((1, true)),
            '(' => Some((2, true)),
            '}' => Some((0, false)),
            ']' => Some((1, false)),
            ')' => Some((2, false)),
            _ => None,
        } {
            if opening {
                brackets.push((slot, i, heads[slot].replace(brackets.len())));
            } else if let Some(open) = heads[slot] {
                while brackets.len() > open {
                    let (slot, at, prior) = brackets.pop().unwrap();
                    heads[slot] = prior;
                    if brackets.len() == open {
                        marks[at].paired = Some(i);
                    }
                }
            }
        }
        i += 1;
    }

    let mut parts = Vec::new();
    let mut start = 0;
    let mut first = 0;
    i = 0;
    while let Some(mark) = marks.get(i) {
        if let Some(close) = mark.paired {
            i = close + 1;
            continue;
        }
        match mark.ch {
            '%' if mark.at == first => return parts,
            ';' => {
                let part = line[start..mark.at].trim();
                if !part.is_empty() {
                    parts.push(part);
                }
                start = mark.at + 1;
                first = line.len() - line[start..].trim_start().len();
            }
            _ => {}
        }
        i += 1;
    }
    let tail = line[start..].trim();
    if !tail.is_empty() {
        parts.push(tail);
    }
    parts
}

pub(crate) fn parse<'a>(header: &'a str, body: &[&'a str], rejected: &mut Option<crate::Rejected<'a>>) -> Option<Sequence> {
    let mut p = Parser {
        s: Sequence { title: None, participants: Vec::new(), boxes: Vec::new(), events: Vec::new(), autonumber: false },
        ids: HashMap::new(),
        depth: 0,
        active_box: None,
    };
    // An unreadable statement is skipped; one past the bounds leaves the whole diagram as source.
    for line in std::iter::once(header).chain(body.iter().copied()).flat_map(sequence_statements) {
        let (people, events) = (p.s.participants.len(), p.s.events.len());
        if p.line(line).is_none() {
            // Whatever the line added before it failed goes too.
            p.s.participants.truncate(people);
            p.s.events.truncate(events);
            p.ids.retain(|_, &mut i| i < people);
        }
        if p.s.participants.len() > 40 || p.s.events.len() > MAX_ITEMS || p.depth > MAX_DEPTH {
            *rejected = Some(crate::Rejected::Limit(line));
            return None;
        }
    }
    // Frames still open at the end close there.
    p.s.events.extend((0..p.depth).map(|_| Event::End));
    (!p.s.participants.is_empty()).then_some(p.s)
}

struct Parser {
    s: Sequence,
    ids: HashMap<String, usize>,
    depth: usize,
    active_box: Option<usize>,
}

const ARROWS: &[(&str, bool, Tip, bool)] = &[
    ("<<-->>", true, Tip::Filled, true),
    ("<<->>", false, Tip::Filled, true),
    ("-->>", true, Tip::Filled, false),
    ("->>", false, Tip::Filled, false),
    ("--x", true, Tip::Cross, false),
    ("-x", false, Tip::Cross, false),
    ("--)", true, Tip::Open, false),
    ("-)", false, Tip::Open, false),
    ("-->", true, Tip::None, false),
    ("->", false, Tip::None, false),
];

impl Parser {
    fn line(&mut self, l: &str) -> Option<()> {
        let l = l.trim();
        let (word, rest) = l.split_once(char::is_whitespace).map_or((l, ""), |(w, r)| (w, r.trim()));
        match word.trim_end_matches(':') {
            "participant" | "actor" => {
                self.declare(rest, word == "actor")?;
            }
            "create" => {
                let (kind, name) = rest.split_once(char::is_whitespace).map_or((rest, ""), |(w, r)| (w, r.trim()));
                let i = match kind {
                    "participant" | "actor" => self.declare(name, kind == "actor")?,
                    _ => return None,
                };
                self.s.events.push(Event::Create(i));
            }
            "destroy" => {
                let i = self.id(rest)?;
                self.s.events.push(Event::Destroy(i));
            }
            "title" => {
                let t = clean_quoted(l["title".len()..].trim().trim_start_matches(':'));
                if !t.is_empty() {
                    self.s.title = Some(t);
                }
            }
            "accTitle" | "accDescr" | "link" | "links" | "properties" | "details" => {}
            "autonumber" => {
                let mut nums = rest.split_whitespace().map(str::parse::<u32>);
                let on = match (rest, nums.next(), nums.next()) {
                    ("off", ..) => None,
                    (_, None, _) => Some((1, 1)),
                    (_, Some(Ok(start)), None) => Some((start, 1)),
                    (_, Some(Ok(start)), Some(Ok(step))) => Some((start, step)),
                    _ => return None,
                };
                self.s.autonumber |= on.is_some();
                self.s.events.push(Event::Number(on));
            }
            "activate" => {
                let i = self.id(rest)?;
                self.s.events.push(Event::Activate(i));
            }
            "deactivate" => {
                let i = self.id(rest)?;
                self.s.events.push(Event::Deactivate(i));
            }
            "Note" | "note" => self.note(rest)?,
            kind @ ("loop" | "alt" | "opt" | "par" | "critical" | "break") => {
                self.depth += 1;
                self.s.events.push(Event::Open { kind: Some(kind.to_owned()), label: clean(rest), fill: None });
            }
            "rect" => {
                self.depth += 1;
                self.s.events.push(Event::Open { kind: None, label: String::new(), fill: parse_color_spec(rest) });
            }
            "box" => {
                if self.active_box.is_some() {
                    return None;
                }
                let (color, title) = parse_box_header(rest);
                self.s.boxes.push(ParticipantBox { title, color });
                self.active_box = Some(self.s.boxes.len() - 1);
            }
            "else" | "and" | "option" => {
                if self.depth == 0 {
                    return None;
                }
                self.s.events.push(Event::Else(clean(rest)));
            }
            "end" => {
                if self.active_box.is_some() {
                    self.active_box = None;
                } else {
                    self.depth = self.depth.checked_sub(1)?;
                    self.s.events.push(Event::End);
                }
            }
            _ => self.message(l)?,
        }
        Some(())
    }

    fn declare(&mut self, rest: &str, actor: bool) -> Option<usize> {
        // `id@{ … } as Label`: the name after the metadata is the label (sequenceDb.ts addActor), then the metadata's
        // alias, then the id; the metadata's type decides the head, an actor's too.
        let (rest, meta, after) = match rest.split_once("@{") {
            Some((id, meta)) => match meta.split_once('}') {
                Some((meta, after)) => (id, meta, after),
                None => (id, meta, ""),
            },
            None => (rest, "", ""),
        };
        let kind = meta_value(meta, "type").map(|t| meta_kind(&t)).unwrap_or(if actor { Kind::Actor } else { Kind::Box });
        let (id, label) = match (rest.split_once(" as "), after.trim().strip_prefix("as").filter(|a| a.starts_with(char::is_whitespace))) {
            (Some((id, label)), _) => (id.trim(), clean_quoted(label)),
            (None, Some(label)) => (rest.trim(), clean_quoted(label)),
            (None, None) => (rest.trim(), meta_value(meta, "alias").unwrap_or_else(|| clean_quoted(rest))),
        };
        let i = self.id(id)?;
        let p = &mut self.s.participants[i];
        p.label = label;
        p.kind = kind;
        if p.group.is_none() {
            p.group = self.active_box;
        }
        Some(i)
    }

    fn id(&mut self, name: &str) -> Option<usize> {
        let name = name.trim().trim_matches('"');
        if name.is_empty() || name.contains([':', ',']) {
            return None;
        }
        if let Some(&i) = self.ids.get(name) {
            return Some(i);
        }
        self.s.participants.push(Participant { id: name.to_owned(), label: clean(name), kind: Kind::Box, group: self.active_box });
        self.ids.insert(name.to_owned(), self.s.participants.len() - 1);
        Some(self.s.participants.len() - 1)
    }

    fn note(&mut self, rest: &str) -> Option<()> {
        let (place, text) = rest.split_once(':')?;
        let place = place.trim();
        let lower = place.to_ascii_lowercase();
        let pos = if lower.starts_with("left of ") {
            NotePos::Left(self.id(&place["left of ".len()..])?)
        } else if lower.starts_with("right of ") {
            NotePos::Right(self.id(&place["right of ".len()..])?)
        } else if lower.starts_with("over ") {
            let who = &place["over ".len()..];
            match who.split_once(',') {
                Some((a, b)) => {
                    let (a, b) = (self.id(a)?, self.id(b)?);
                    NotePos::Over(a.min(b), a.max(b))
                }
                None => {
                    let a = self.id(who)?;
                    NotePos::Over(a, a)
                }
            }
        } else {
            return None;
        };
        self.s.events.push(Event::Note(pos, clean_quoted(text)));
        Some(())
    }

    fn message(&mut self, l: &str) -> Option<()> {
        let (lhs, text) = l.split_once(':').unwrap_or((l, ""));
        let (at, &(tok, dotted, tip, both)) = lhs
            .char_indices()
            .filter(|&(_, ch)| ch == '-' || ch == '<')
            .find_map(|(i, _)| ARROWS.iter().find(|a| lhs[i..].starts_with(a.0)).map(|a| (i, a)))?;
        let from = lhs[..at].trim();
        let rest = lhs[at + tok.len()..].trim_start();
        let (activate, deactivate, to) = match rest.as_bytes().first() {
            Some(b'+') => (true, false, &rest[1..]),
            Some(b'-') => (false, true, &rest[1..]),
            _ => (false, false, rest),
        };
        let (from, to) = (self.id(from)?, self.id(to)?);
        self.s.events.push(Event::Message(Message { from, to, text: clean(text), dotted, tip, both, activate, deactivate }));
        Some(())
    }
}

/// The value of `key` in a v11 `@{ "type": "database", "alias": "…" }`, quoted or bare.
fn meta_value(meta: &str, key: &str) -> Option<String> {
    let mut quoted = false;
    let pairs = meta.split(|c: char| {
        quoted ^= c == '"';
        c == ',' && !quoted
    });
    pairs.filter_map(|pair| pair.split_once(':')).find(|(k, _)| k.trim().trim_matches(['"', '\'']) == key).map(|(_, v)| clean_quoted(v.trim()))
}

/// The kind a v11 `@{ "type": "database" }` names; anything else is a plain box.
fn meta_kind(name: &str) -> Kind {
    match name.trim() {
        "actor" => Kind::Actor,
        "boundary" => Kind::Boundary,
        "control" => Kind::Control,
        "entity" => Kind::Entity,
        "database" => Kind::Database,
        "collections" => Kind::Collections,
        "queue" => Kind::Queue,
        _ => Kind::Box,
    }
}

fn parse_box_header(rest: &str) -> (Option<Color>, String) {
    let rest = rest.trim();
    if rest.is_empty() {
        return (None, String::new());
    }
    if let Some(after_paren) = rest.strip_prefix("rgb(").or_else(|| rest.strip_prefix("rgba("))
        && let Some(end) = after_paren.find(')')
    {
        let col_len = rest.len() - after_paren.len() + end + 1;
        return (parse_color_spec(&rest[..col_len]), clean_quoted(&rest[col_len..]));
    }
    let (first, tail) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    if first.eq_ignore_ascii_case("transparent") {
        return (None, clean_quoted(tail));
    }
    if let Some(c) = parse_color_spec(first) {
        return (Some(c), clean_quoted(tail));
    }
    (None, clean_quoted(rest))
}

#[cfg(test)]
#[path = "sequence_tests.rs"]
mod tests;
