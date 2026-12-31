//! UML class and Rust struct/trait diagrams (`classDiagram`), laid out on [`super::layered_draw`].

use std::collections::HashMap;

use rune::Color;

use super::canvas::{Scene, measure_balanced};
use super::layered::Spacing;
use super::layered_draw::{ClusterSpec, Dir, DrawNode, Edge, Head, Line, NodeShape, class_box_marked, draw_layered, node_size};
use super::{DiagramStyle, EdgeStyle, Hover, MAX_ITEMS, NodeStyle, StyleSheet, clean, clean_quoted, statements};

#[derive(Debug)]
pub(crate) struct ClassNode {
    #[cfg_attr(not(test), allow(dead_code, reason = "tests check parsing by id"))]
    pub id: String,
    pub label: String,
    pub stereo: Option<String>,
    pub fields: Vec<String>,
    pub methods: Vec<String>,
    /// Each field's and each method's classifier, `$` or `*`.
    pub marks: [Vec<Option<char>>; 2],
    pub namespace: Option<usize>,
    pub style: NodeStyle,
}

#[derive(Debug)]
pub(crate) struct Namespace {
    pub title: String,
}

/// `note "text"`, or `note for Class "text"` joined to its class.
#[derive(Debug)]
pub(crate) struct Note {
    pub text: String,
    pub class: Option<usize>,
    pub namespace: Option<usize>,
}

#[derive(Debug)]
pub(crate) struct ClassDiagram {
    pub title: Option<String>,
    pub dir: Dir,
    pub classes: Vec<ClassNode>,
    pub edges: Vec<Edge>,
    pub namespaces: Vec<Namespace>,
    pub notes: Vec<Note>,
}

pub(crate) fn parse<'a>(header: &'a str, body: &[&'a str], rejected: &mut Option<crate::Rejected<'a>>) -> Option<ClassDiagram> {
    let mut p = Parser {
        d: ClassDiagram { title: None, dir: Dir::Down, classes: Vec::new(), edges: Vec::new(), namespaces: Vec::new(), notes: Vec::new() },
        ids: HashMap::new(),
        active_class: None,
        active_ns: None,
        styles: StyleSheet::default(),
        skipping: false,
        members: 0,
        over: false,
        notes: Vec::new(),
    };
    // A statement that doesn't read is skipped (with its `{ … }` body); one past the bounds leaves
    // the whole diagram as source.
    for line in std::iter::once(header).chain(body.iter().copied()) {
        for stmt in statements(line) {
            if p.skipping {
                p.skipping = stmt != "}";
            } else {
                let (classes, edges, notes) = (p.d.classes.len(), p.d.edges.len(), p.notes.len());
                if p.statement(stmt).is_none() {
                    p.notes.truncate(notes);
                    if p.over {
                        *rejected = Some(crate::Rejected::Limit(stmt));
                        return None;
                    }
                    // Whatever the statement added before it failed goes too.
                    p.d.classes.truncate(classes);
                    p.d.edges.truncate(edges);
                    p.ids.retain(|_, &mut i| i < classes);
                    p.skipping = stmt.ends_with('{');
                }
            }
        }
    }
    for (id, &idx) in &p.ids {
        p.d.classes[idx].style = p.styles.get(id);
    }
    // classDb.ts getData joins a note to its class wherever the class is declared; with no such class it stands alone.
    for (text, class, namespace) in p.notes {
        let class = class.and_then(|c| p.ids.get(&c).copied());
        p.d.notes.push(Note { text, class, namespace });
    }
    (!p.d.classes.is_empty() || !p.d.notes.is_empty()).then_some(p.d)
}

struct Parser {
    d: ClassDiagram,
    ids: HashMap<String, usize>,
    active_class: Option<usize>,
    active_ns: Option<usize>,
    styles: StyleSheet,
    /// Inside the body of a block that didn't read, until its `}`.
    skipping: bool,
    members: usize,
    /// Set once the source goes past [`MAX_ITEMS`] (or four times that in members).
    over: bool,
    /// Notes as read: text, the class named, the namespace open.
    notes: Vec<(String, Option<String>, Option<usize>)>,
}

impl Parser {
    fn budget(&mut self) -> Option<()> {
        self.over |= self.d.classes.len() + self.d.edges.len() + self.d.namespaces.len() + self.notes.len() * 2 >= MAX_ITEMS;
        (!self.over).then_some(())
    }

    fn statement(&mut self, s: &str) -> Option<()> {
        if let Some(idx) = self.active_class {
            if s == "}" {
                self.active_class = None;
                return Some(());
            }
            self.add_member(idx, s);
            return (!self.over).then_some(());
        }
        if s == "}" {
            self.active_ns.take()?;
            return Some(());
        }
        let word = s.split(|c: char| c.is_whitespace() || c == ':').next().unwrap_or("");
        match word {
            "title" => {
                let t = clean_quoted(s["title".len()..].trim());
                if !t.is_empty() {
                    self.d.title = Some(t);
                }
            }
            "direction" => {
                let d = Dir::parse(s["direction".len()..].trim())?;
                if self.d.edges.is_empty() {
                    self.d.dir = d;
                }
            }
            "namespace" => {
                if self.active_ns.is_some() {
                    return None;
                }
                let rest = s["namespace".len()..].trim().strip_suffix('{')?.trim();
                self.budget()?;
                self.d.namespaces.push(Namespace { title: clean_quoted(rest) });
                self.active_ns = Some(self.d.namespaces.len() - 1);
            }
            "class" => self.class_decl(s["class".len()..].trim())?,
            "note" => self.note(s["note".len()..].trim())?,
            "link" | "click" | "callback" | "accTitle" | "accDescr" => {}
            "classDef" => {
                let _ = self.styles.class_def(&s["classDef".len()..]);
            }
            "cssClass" => {
                let rest = s["cssClass".len()..].trim();
                if let Some((targets, cls)) = rest.rsplit_once(char::is_whitespace) {
                    let cls = cls.trim().trim_matches('"');
                    for id in targets.trim().trim_matches('"').split(',').map(str::trim) {
                        self.styles.add_class(id, cls);
                    }
                }
            }
            "style" => {
                let _ = self.styles.style(&s["style".len()..]);
            }
            _ if s.starts_with("<<") && s.contains(">>") => {
                let end = s.find(">>")?;
                let stereo = clean(&s[2..end]);
                let id = s[end + 2..].trim();
                let idx = self.ensure_class(id)?;
                self.d.classes[idx].stereo = Some(stereo);
            }
            _ => {
                if let Some(()) = self.try_relation(s) {
                    return Some(());
                }
                if let Some((lhs, member)) = s.split_once(':') {
                    let id = self.styles.strip_inline(lhs)?;
                    let idx = self.ensure_class(&id)?;
                    self.add_member(idx, member.trim());
                    return (!self.over).then_some(());
                }
                return None;
            }
        }
        Some(())
    }

    /// classDiagram.jison: `note for Class "text"` or `note "text"`.
    fn note(&mut self, rest: &str) -> Option<()> {
        let (class, text) = match rest.strip_prefix("for").filter(|r| r.starts_with(char::is_whitespace)) {
            Some(r) => {
                let r = r.trim();
                let at = r.find(char::is_whitespace)?;
                (Some(r[..at].trim_matches('`').to_owned()), r[at..].trim())
            }
            None => (None, rest),
        };
        let text = text.strip_prefix('"')?.strip_suffix('"')?;
        self.budget()?;
        self.notes.push((clean(text), class, self.active_ns));
        Some(())
    }

    fn class_decl(&mut self, rest: &str) -> Option<()> {
        let opens = rest.ends_with('{');
        let core = if opens { rest[..rest.len() - 1].trim() } else { rest };
        let (core, inline_stereo) = if let Some(at) = core.find("<<") {
            let end = core[at + 2..].find(">>")?;
            let st = clean(&core[at + 2..at + 2 + end]);
            (core[..at].trim(), Some(st))
        } else {
            (core, None)
        };
        let core = self.styles.strip_inline(core)?;
        let (id, label) = if backticked(&core).is_some() {
            (core.as_str(), None)
        } else if let Some(b) = core.find('[')
            && core.ends_with(']')
        {
            (core[..b].trim(), Some(clean_quoted(&core[b + 1..core.len() - 1])))
        } else if let Some((id, alias)) = core.split_once(" as ") {
            (id.trim(), Some(clean_quoted(alias)))
        } else {
            (core.as_str(), None)
        };
        // `class A,B` declares multiple empty classes on one line.
        if !opens && label.is_none() && id.contains(',') {
            for part in id.split(',').map(str::trim).filter(|p| !p.is_empty()) {
                let idx = self.ensure_class(part)?;
                if let Some(st) = &inline_stereo {
                    self.d.classes[idx].stereo = Some(st.clone());
                }
            }
            return Some(());
        }
        let idx = self.ensure_class(id)?;
        if let Some(l) = label {
            self.d.classes[idx].label = l;
        }
        if let Some(st) = inline_stereo {
            self.d.classes[idx].stereo = Some(st);
        }
        if opens {
            self.active_class = Some(idx);
        }
        Some(())
    }

    fn add_member(&mut self, idx: usize, raw: &str) {
        let t = raw.trim();
        if t.is_empty() {
            return;
        }
        if let Some(st) = t.strip_prefix("<<").and_then(|r| r.strip_suffix(">>")) {
            self.d.classes[idx].stereo = Some(clean(st));
            return;
        }
        self.members += 1;
        self.over |= self.members > MAX_ITEMS * 4;
        let (text, method, mark) = member(t);
        let class = &mut self.d.classes[idx];
        let k = usize::from(method);
        if method {
            class.methods.push(clean(&text));
        } else {
            class.fields.push(clean(&text));
        }
        class.marks[k].push(mark);
    }

    fn try_relation(&mut self, s: &str) -> Option<()> {
        let (lhs_rel, label_part) = match find_colon_outside_quotes(s) {
            Some(at) => (&s[..at], Some(clean_quoted(&s[at + 1..]))),
            None => (s, None),
        };
        let (pos, len, start_h, end_h, line) = find_rel(lhs_rel)?;
        let (left_id, left_card) = parse_side(lhs_rel[..pos].trim(), true)?;
        let (right_id, right_card) = parse_side(lhs_rel[pos + len..].trim(), false)?;
        let left_id = self.styles.strip_inline(&left_id)?;
        let right_id = self.styles.strip_inline(&right_id)?;
        let from = self.ensure_class(&left_id)?;
        let to = self.ensure_class(&right_id)?;
        self.budget()?;
        let mut parts = Vec::new();
        if let Some(lc) = left_card.filter(|c| !c.is_empty()) {
            parts.push(lc);
        }
        if let Some(lbl) = label_part.filter(|c| !c.is_empty()) {
            parts.push(lbl);
        }
        if let Some(rc) = right_card.filter(|c| !c.is_empty()) {
            parts.push(rc);
        }
        let label = (!parts.is_empty()).then(|| parts.join(" · "));
        // Inheritance `<|--` puts the base class at the top and the derived class below it.
        let (from, to, start, end) = if start_h == Head::OpenTriangle && end_h == Head::None {
            (from, to, start_h, end_h)
        } else if end_h == Head::OpenTriangle && start_h == Head::None {
            (to, from, Head::OpenTriangle, Head::None)
        } else {
            (from, to, start_h, end_h)
        };
        self.d.edges.push(Edge { from, to, label, label_spans: Vec::new(), line, start, end, minlen: 1, style: EdgeStyle::default(), on_cluster: [None; 2] });
        Some(())
    }

    fn ensure_class(&mut self, raw: &str) -> Option<usize> {
        let (id, generic) = match raw.find('~') {
            _ if backticked(raw).is_some() => (raw, None),
            Some(at) if raw.ends_with('~') && at > 0 && at + 1 < raw.len() => (&raw[..at], Some(&raw[at + 1..raw.len() - 1])),
            _ => (raw, None),
        };
        let id = match backticked(id) {
            Some(name) => name,
            None => id.trim().trim_matches('`'),
        };
        if backticked(raw).is_none() && !valid_class_id(id) {
            return None;
        }
        let ns = self.active_ns;
        if let Some(&idx) = self.ids.get(id) {
            if self.d.classes[idx].namespace.is_none() {
                self.d.classes[idx].namespace = ns;
            }
            if let Some(g) = generic {
                self.d.classes[idx].label = format!("{id}<{}>", generics(g));
            }
            return Some(idx);
        }
        self.budget()?;
        let label = match generic {
            Some(g) => format!("{id}<{}>", generics(g)),
            None => id.to_owned(),
        };
        self.d.classes.push(ClassNode {
            id: id.to_owned(),
            label,
            stereo: None,
            fields: Vec::new(),
            methods: Vec::new(),
            marks: [Vec::new(), Vec::new()],
            namespace: ns,
            style: NodeStyle::default(),
        });
        let idx = self.d.classes.len() - 1;
        self.ids.insert(id.to_owned(), idx);
        Some(idx)
    }
}

/// classDiagram.jison BQUOTE_STR: a name in backticks, which may hold spaces and signs.
fn backticked(s: &str) -> Option<&str> {
    let inner = s.trim().strip_prefix('`')?.strip_suffix('`')?;
    (!inner.trim().is_empty() && !inner.contains('`')).then_some(inner)
}

fn valid_class_id(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// A member as classTypes.ts ClassMember shows it: its text, whether it is a method (classDb.ts addMember: a `)` past
/// the start), and its classifier.
fn member(t: &str) -> (String, bool, Option<char>) {
    let classifier = |c: Option<char>| c.filter(|c| matches!(c, '$' | '*'));
    let vis = t.chars().next().filter(|c| matches!(c, '#' | '+' | '~' | '-'));
    let rest = &t[vis.map_or(0, char::len_utf8)..];
    let vis = vis.map(String::from).unwrap_or_default();
    if t.find(')').is_some_and(|at| at > 0)
        && let Some(close) = rest.rfind(')')
        && let Some(open) = rest[..close].rfind('(').filter(|&o| o > 0)
    {
        // `name(params)` then an optional space or classifier, then the return type, which may end in the classifier.
        let after = &rest[close + 1..];
        let mut mark = classifier(after.chars().next());
        let skip = after.chars().next().filter(|c| c.is_whitespace() || mark.is_some()).map_or(0, char::len_utf8);
        let mut ret = after[skip..].trim();
        if mark.is_none()
            && let Some(m) = classifier(ret.chars().next_back())
        {
            mark = Some(m);
            ret = &ret[..ret.len() - 1];
        }
        let mut text = format!("{vis}{}({})", generics(rest[..open].trim()), generics(rest[open + 1..close].trim()));
        if !ret.is_empty() {
            text = format!("{text} : {}", generics(ret));
        }
        return (text.trim().to_owned(), true, mark);
    }
    let mark = classifier(rest.chars().next_back());
    let id = &rest[..rest.len() - mark.map_or(0, char::len_utf8)];
    (format!("{vis}{}", generics(id.trim())).trim().to_owned(), t.find(')').is_some_and(|at| at > 0), mark)
}

/// common.ts parseGenericTypes: within each comma-separated piece (two neighbours with one tilde each read as one),
/// the outermost pair of tildes becomes `<`…`>`, then the next pair in, and so on; an odd tilde at the start stays.
fn generics(s: &str) -> String {
    let mut pieces: Vec<String> = Vec::new();
    let parts: Vec<&str> = s.split(',').collect();
    let tildes = |p: &str| p.matches('~').count();
    let mut i = 0;
    while i < parts.len() {
        let mut piece = parts[i].to_owned();
        if i + 1 < parts.len() && tildes(parts[i]) == 1 && tildes(parts[i + 1]) == 1 {
            piece = format!("{},{}", parts[i], parts[i + 1]);
            i += 1;
        }
        pieces.push(pair_tildes(&piece));
        i += 1;
    }
    pieces.join(",")
}

fn pair_tildes(s: &str) -> String {
    let n = s.matches('~').count();
    if n <= 1 {
        return s.to_owned();
    }
    let keep_first = n % 2 == 1 && s.starts_with('~');
    let mut chars: Vec<char> = s.chars().collect();
    let from = usize::from(keep_first);
    loop {
        let first = chars[from..].iter().position(|&c| c == '~').map(|p| p + from);
        let last = chars[from..].iter().rposition(|&c| c == '~').map(|p| p + from);
        match (first, last) {
            (Some(a), Some(b)) if a != b => {
                chars[a] = '<';
                chars[b] = '>';
            }
            _ => break,
        }
    }
    chars.into_iter().collect()
}

fn find_colon_outside_quotes(s: &str) -> Option<usize> {
    let mut quoted = false;
    for (i, ch) in s.char_indices() {
        if ch == '"' {
            quoted = !quoted;
        } else if ch == ':' && !quoted && s.as_bytes().get(i + 1) != Some(&b':') && i.checked_sub(1).and_then(|p| s.as_bytes().get(p)) != Some(&b':') {
            return Some(i);
        }
    }
    None
}

/// classDiagram.jison relation: an optional relation type, `--` or `..`, an optional relation type; each type is
/// `<|` or `|>` (extension), `*` (composition), `o` (aggregation, a word of its own), `<` or `>` (dependency) or `()`
/// (lollipop). Where the relation starts, how long it is, its two heads and its line.
fn find_rel(s: &str) -> Option<(usize, usize, Head, Head, Line)> {
    let b = s.as_bytes();
    // Inside `"…"` or a name in backticks nothing is a relation.
    let mut quoted = None;
    for i in 0..b.len() {
        if matches!(b[i], b'"' | b'`') && quoted.is_none_or(|q| q == b[i]) {
            quoted = if quoted.is_some() { None } else { Some(b[i]) };
            continue;
        }
        let line = match b.get(i..i + 2) {
            _ if quoted.is_some() => continue,
            Some(b"--") => Line::Solid,
            Some(b"..") => Line::Dotted,
            _ => continue,
        };
        let (start, before) = head_before(&s[..i]);
        let (end, after) = head_after(&s[i + 2..]);
        // A plain `--` inside a hyphenated identifier like `rune-kit` is no relation.
        let prev = s[..i].chars().next_back();
        let next = s[i + 2..].chars().next();
        if before + after == 0 && prev.is_some_and(|c| c.is_alphanumeric()) && next.is_some_and(|c| c.is_alphanumeric()) {
            continue;
        }
        return Some((i - before, before + 2 + after, start, end, line));
    }
    None
}

fn head_of(token: &str) -> Head {
    match token {
        "<|" | "|>" => Head::OpenTriangle,
        "*" => Head::DiamondFilled,
        "o" => Head::DiamondOpen,
        "<" | ">" => Head::Arrow,
        _ => Head::Circle,
    }
}

const TYPES: [&str; 7] = ["<|", "|>", "()", "*", "<", ">", "o"];

fn head_before(s: &str) -> (Head, usize) {
    for t in TYPES {
        if let Some(rest) = s.strip_suffix(t)
            && (t != "o" || rest.ends_with(char::is_whitespace))
        {
            return (head_of(t), t.len());
        }
    }
    (Head::None, 0)
}

fn head_after(s: &str) -> (Head, usize) {
    for t in TYPES {
        if let Some(rest) = s.strip_prefix(t)
            && (t != "o" || !rest.starts_with(|c: char| c.is_alphanumeric() || c == '_'))
        {
            return (head_of(t), t.len());
        }
    }
    (Head::None, 0)
}

fn parse_side(s: &str, left: bool) -> Option<(String, Option<String>)> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if left && s.ends_with('"') {
        let without_end = &s[..s.len() - 1];
        let q = without_end.rfind('"')?;
        let card = clean(&without_end[q + 1..]);
        return Some((without_end[..q].trim().to_owned(), Some(card)));
    }
    if !left && let Some(rest) = s.strip_prefix('"') {
        let q = rest.find('"')?;
        let card = clean(&rest[..q]);
        return Some((rest[q + 1..].trim().to_owned(), Some(card)));
    }
    Some((s.to_owned(), None))
}

const SPACING: Spacing = Spacing { node: 38.0, rank: 48.0, cluster: 16.0 };

pub(crate) fn draw(d: &ClassDiagram, paint: &DiagramStyle, hover: Option<(Hover, Color)>) -> Option<Scene> {
    let mut nodes: Vec<DrawNode> = d
        .classes
        .iter()
        .map(|c| class_box_marked(c.stereo.as_deref(), &c.label, [&c.fields, &c.methods], [&c.marks[0], &c.marks[1]], c.namespace, c.style, paint))
        .collect();
    let mut edges: Vec<Edge> = Vec::new();
    for (i, n) in d.notes.iter().enumerate() {
        let label = measure_balanced(&n.text, paint.font);
        let size = node_size(NodeShape::Note, label.size);
        nodes.push(DrawNode::Shape { shape: NodeShape::Note, label, size, cluster: n.namespace, style: NodeStyle::default() });
        // classDb.ts: from the note to its class, dotted, with no heads.
        if let Some(class) = n.class {
            let from = d.classes.len() + i;
            edges.push(Edge { from, to: class, label: None, label_spans: Vec::new(), line: Line::Dotted, start: Head::None, end: Head::None, minlen: 1, style: EdgeStyle::default(), on_cluster: [None; 2] });
        }
    }
    let all: Vec<Edge>;
    let edges = if edges.is_empty() {
        &d.edges
    } else {
        all = d.edges.iter().map(|e| Edge { label: e.label.clone(), label_spans: e.label_spans.clone(), style: e.style.clone(), ..*e }).chain(edges).collect();
        &all
    };
    let clusters: Vec<ClusterSpec> = d.namespaces.iter().map(|n| ClusterSpec { title: n.title.clone(), title_spans: Vec::new(), parent: None }).collect();
    draw_layered(d.dir, &nodes, edges, &clusters, &SPACING, paint, hover)
}

#[cfg(test)]
#[path = "class_tests.rs"]
mod tests;
