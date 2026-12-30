//! Entity-relationship diagrams (`erDiagram`), laid out on [`super::layered_draw`]: entities as
//! attribute tables, relationships in crow's-foot notation.

use std::collections::HashMap;

use rune::{Color, TextStyle};

use super::canvas::{Measured, Scene, measure_wrap};
use super::layered::Spacing;
use super::layered_draw::{ClusterSpec, Dir, DrawNode, ENTITY_PAD, Edge, Head, Line, draw_layered, entity_row_h};
use super::{DiagramStyle, EdgeStyle, Hover, MAX_ITEMS, NodeStyle, StyleSheet, clean, clean_quoted, statements};

#[derive(Debug)]
pub(crate) struct Entity {
    #[cfg_attr(not(test), allow(dead_code, reason = "tests check parsing by id"))]
    pub id: String,
    pub label: String,
    pub attrs: Vec<Attr>,
    pub style: NodeStyle,
    /// The innermost subgraph it was given to.
    pub cluster: Option<usize>,
}

/// `subgraph id [title] … end`: erDb.ts addSubGraph.
#[derive(Debug)]
pub(crate) struct Subgraph {
    pub title: String,
    pub parent: Option<usize>,
}

/// `type name PK, FK "comment"`.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Attr {
    pub ty: String,
    pub name: String,
    pub keys: String,
    pub comment: String,
}

#[derive(Debug)]
pub(crate) struct ErDiagram {
    pub title: Option<String>,
    pub dir: Dir,
    pub entities: Vec<Entity>,
    pub edges: Vec<Edge>,
    pub subgraphs: Vec<Subgraph>,
}

/// A subgraph still open: what its own statements named, and the subgraphs closed inside it.
struct Frame {
    id: String,
    title: String,
    named: Vec<usize>,
    inner: Vec<usize>,
}

pub(crate) fn parse<'a>(header: &'a str, body: &[&'a str], rejected: &mut Option<crate::Rejected<'a>>) -> Option<ErDiagram> {
    let mut p = Parser {
        d: ErDiagram { title: None, dir: Dir::Down, entities: Vec::new(), edges: Vec::new(), subgraphs: Vec::new() },
        ids: HashMap::new(),
        frames: Vec::new(),
        sub_ids: HashMap::new(),
        open: None,
        skipping: false,
        styles: StyleSheet::default(),
        attrs: 0,
        over: false,
    };
    for line in std::iter::once(header).chain(body.iter().copied()) {
        for stmt in statements(line) {
            if p.skipping {
                p.skipping = stmt != "}";
                continue;
            }
            let (entities, edges) = (p.d.entities.len(), p.d.edges.len());
            if p.statement(stmt).is_none() {
                if p.over {
                    *rejected = Some(crate::Rejected::Limit(stmt));
                    return None;
                }
                p.d.entities.truncate(entities);
                p.d.edges.truncate(edges);
                p.ids.retain(|_, &mut i| i < entities);
                for f in &mut p.frames {
                    f.named.retain(|&i| i < entities);
                }
                p.skipping = stmt.ends_with('{');
            }
        }
    }
    // Subgraphs left open close at the end.
    while p.close().is_some() {}
    for (id, &idx) in &p.ids {
        p.d.entities[idx].style = p.styles.get(id);
    }
    p.d.drop_empty_subgraphs();
    (!p.d.entities.is_empty()).then_some(p.d)
}

impl ErDiagram {
    /// Whether subgraph `sg` is `inner` or holds it.
    fn holds(&self, sg: usize, inner: Option<usize>) -> bool {
        std::iter::successors(inner, |&s| self.subgraphs[s].parent).take(self.subgraphs.len() + 1).any(|s| s == sg)
    }

    /// Subgraphs that hold no entity, however deep, frame nothing and are left out.
    fn drop_empty_subgraphs(&mut self) {
        let keep: Vec<bool> = (0..self.subgraphs.len()).map(|sg| self.entities.iter().any(|e| self.holds(sg, e.cluster))).collect();
        let mut new = vec![None; keep.len()];
        let mut n = 0;
        for (i, &k) in keep.iter().enumerate() {
            if k {
                new[i] = Some(n);
                n += 1;
            }
        }
        // A kept subgraph's parent holds an entity too, so it is kept.
        let mut i = 0;
        self.subgraphs.retain(|_| {
            i += 1;
            keep[i - 1]
        });
        for s in &mut self.subgraphs {
            s.parent = s.parent.and_then(|p| new[p]);
        }
        for e in &mut self.entities {
            e.cluster = e.cluster.and_then(|c| new[c]);
        }
        for e in &mut self.edges {
            for end in &mut e.on_cluster {
                *end = end.and_then(|c| new[c]);
            }
        }
    }
}

struct Parser {
    d: ErDiagram,
    ids: HashMap<String, usize>,
    /// The entity whose `{ … }` attribute block is open.
    open: Option<usize>,
    /// Inside the body of a block that didn't read, until its `}`.
    skipping: bool,
    styles: StyleSheet,
    attrs: usize,
    over: bool,
    /// Subgraphs open, innermost last.
    frames: Vec<Frame>,
    /// Closed subgraphs by id: erDb.ts addRelationship takes a name that is one as that subgraph.
    sub_ids: HashMap<String, usize>,
}

impl Parser {
    fn budget(&mut self) -> Option<()> {
        self.over |= self.d.entities.len() + self.d.edges.len() + self.d.subgraphs.len() + self.frames.len() >= MAX_ITEMS || self.attrs > MAX_ITEMS * 4;
        (!self.over).then_some(())
    }

    /// `subgraph id [title]`, `subgraph "Name"` or `subgraph words` (erDiagram.jison subgraphHeader).
    fn open_subgraph(&mut self, rest: &str) -> Option<()> {
        let rest = rest.trim();
        let (id, title) = match rest.find('[') {
            Some(at) if at > 0 && rest.ends_with(']') => (clean_quoted(&rest[..at]), clean_quoted(&rest[at + 1..rest.len() - 1])),
            _ => (clean_quoted(rest), clean_quoted(rest)),
        };
        if id.is_empty() {
            return None;
        }
        self.budget()?;
        self.frames.push(Frame { id, title, named: Vec::new(), inner: Vec::new() });
        Some(())
    }

    /// `end`: the subgraph takes each entity its statements named that no subgraph closed before it took
    /// (erDb.ts makeUniq), and the subgraphs closed inside it.
    fn close(&mut self) -> Option<()> {
        let f = self.frames.pop()?;
        let sg = self.d.subgraphs.len();
        for &i in &f.named {
            if self.d.entities[i].cluster.is_none() {
                self.d.entities[i].cluster = Some(sg);
            }
        }
        for &i in &f.inner {
            self.d.subgraphs[i].parent = Some(sg);
        }
        if let Some(outer) = self.frames.last_mut() {
            outer.inner.push(sg);
        }
        self.sub_ids.entry(f.id.clone()).or_insert(sg);
        self.d.subgraphs.push(Subgraph { title: f.title, parent: None });
        Some(())
    }

    /// A relationship's end that names a closed subgraph: the subgraph, and its first and last entity.
    fn subgraph_end(&self, raw: &str) -> Option<(usize, usize, usize)> {
        let sg = *self.sub_ids.get(&clean_quoted(raw.trim()))?;
        let mut members = (0..self.d.entities.len()).filter(|&i| self.d.holds(sg, self.d.entities[i].cluster));
        let first = members.next()?;
        Some((sg, first, members.last().unwrap_or(first)))
    }

    fn statement(&mut self, s: &str) -> Option<()> {
        if let Some(idx) = self.open {
            if s == "}" {
                self.open = None;
                return Some(());
            }
            let attr = parse_attr(s)?;
            self.attrs += 1;
            self.budget()?;
            self.d.entities[idx].attrs.push(attr);
            return Some(());
        }
        let word = s.split(|c: char| c.is_whitespace() || c == ':').next().unwrap_or("");
        match word {
            "subgraph" => return self.open_subgraph(&s["subgraph".len()..]),
            "end" if s == "end" => return self.close(),
            "title" => {
                let t = clean_quoted(s["title".len()..].trim());
                if !t.is_empty() {
                    self.d.title = Some(t);
                }
                return Some(());
            }
            "direction" => {
                let dir = Dir::parse(s["direction".len()..].trim())?;
                // erDiagram.jison: a direction inside a subgraph is that subgraph's; one layout direction here.
                if self.frames.is_empty() {
                    self.d.dir = dir;
                }
                return Some(());
            }
            "accTitle" | "accDescr" => return Some(()),
            "classDef" => {
                self.styles.class_def(&s["classDef".len()..])?;
                return Some(());
            }
            "class" => {
                let (ids, cls) = s["class".len()..].trim().rsplit_once(char::is_whitespace)?;
                for id in ids.split(',').map(str::trim) {
                    self.styles.add_class(id, cls.trim());
                }
                return Some(());
            }
            "style" => {
                self.styles.style(&s["style".len()..])?;
                return Some(());
            }
            _ => {}
        }
        if self.relation(s).is_some() {
            return Some(());
        }
        // `NAME`, `NAME["Alias"]`, `"Name with spaces"`, optionally opening `{ … }`.
        let (head, block) = match s.find('{') {
            Some(at) => (s[..at].trim(), Some(s[at + 1..].trim())),
            None => (s, None),
        };
        let idx = self.entity(head)?;
        match block {
            None => {}
            Some("") => self.open = Some(idx),
            Some(rest) => {
                // `NAME { string id }` on one line.
                let inner = rest.strip_suffix('}')?.trim();
                if !inner.is_empty() {
                    let attr = parse_attr(inner)?;
                    self.attrs += 1;
                    self.budget()?;
                    self.d.entities[idx].attrs.push(attr);
                }
            }
        }
        Some(())
    }

    fn relation(&mut self, s: &str) -> Option<()> {
        let (lhs, label) = match colon_outside_quotes(s) {
            Some(at) => (s[..at].trim(), Some(clean_quoted(&s[at + 1..]))),
            None => (s.trim(), None),
        };
        let (a, start, line, end, b) = symbolic(lhs).or_else(|| worded(lhs))?;
        // A subgraph end leaves from its last entity and arrives at its first, and stops on its border unless the
        // other end is inside it.
        let (sa, sb) = (self.subgraph_end(a), self.subgraph_end(b));
        let from = match sa {
            Some((_, _, last)) => last,
            None => self.entity(a)?,
        };
        let to = match sb {
            Some((_, first, _)) => first,
            None => self.entity(b)?,
        };
        self.budget()?;
        let inside = |sg: usize, other: Option<(usize, usize, usize)>, v: usize| match other {
            Some((o, _, _)) => self.d.holds(sg, Some(o)),
            None => self.d.holds(sg, self.d.entities[v].cluster),
        };
        let on_cluster = [sa.filter(|&(sg, ..)| !inside(sg, sb, to)).map(|s| s.0), sb.filter(|&(sg, ..)| !inside(sg, sa, from)).map(|s| s.0)];
        let label = label.filter(|l| !l.is_empty());
        self.d.edges.push(Edge { from, to, label, label_spans: Vec::new(), line, start, end, minlen: 1, style: EdgeStyle::default(), on_cluster });
        Some(())
    }

    fn entity(&mut self, raw: &str) -> Option<usize> {
        let (raw, class) = match raw.split_once(":::") {
            Some((id, cls)) => (id.trim(), Some(cls.trim())),
            None => (raw.trim(), None),
        };
        let (id, alias) = match raw.find('[') {
            Some(at) if raw.ends_with(']') && at > 0 => (raw[..at].trim(), Some(clean_quoted(&raw[at + 1..raw.len() - 1]))),
            _ => (raw, None),
        };
        let id = match id.strip_prefix('"').and_then(|r| r.strip_suffix('"')) {
            Some(q) if !q.is_empty() && !q.contains('"') => q,
            _ if valid_id(id) => id,
            _ => return None,
        };
        if let Some(cls) = class {
            self.styles.add_class(id, cls);
        }
        let idx = match self.ids.get(id) {
            Some(&i) => i,
            None => {
                self.budget()?;
                self.d.entities.push(Entity { id: id.to_owned(), label: clean(id), attrs: Vec::new(), style: NodeStyle::default(), cluster: None });
                self.ids.insert(id.to_owned(), self.d.entities.len() - 1);
                self.d.entities.len() - 1
            }
        };
        if let Some(f) = self.frames.last_mut() {
            f.named.push(idx);
        }
        if let Some(a) = alias.filter(|a| !a.is_empty()) {
            self.d.entities[idx].label = a;
        }
        Some(idx)
    }
}

fn valid_id(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '*'))
}

/// `A ||--o{ B`: two marks either side of `--` (identifying) or `..` (not).
fn symbolic(s: &str) -> Option<(&str, Head, Line, Head, &str)> {
    let b = s.as_bytes();
    for i in 2..b.len().saturating_sub(3) {
        let line = match &b[i..i + 2] {
            b"--" => Line::Solid,
            b".." => Line::Dotted,
            _ => continue,
        };
        // erDiagram.jison lexes each mark as a token of its own, so either side takes any of them; a mark
        // that begins or ends in `o` is a word of its own there, not the end or start of a name.
        let (Some(left), Some(right)) = (mark(&b[i - 2..i]), mark(&b[i + 2..i + 4])) else { continue };
        if b[i - 2] == b'o' && i > 2 && !b[i - 3].is_ascii_whitespace() || b[i + 3] == b'o' && b.get(i + 4).is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_') {
            continue;
        }
        let (a, z) = (s[..i - 2].trim(), s[i + 4..].trim());
        if a.is_empty() || z.is_empty() {
            return None;
        }
        return Some((a, left, line, right, z));
    }
    None
}

fn mark(m: &[u8]) -> Option<Head> {
    Some(match m {
        b"||" => Head::OnlyOne,
        b"|o" | b"o|" => Head::ZeroOrOne,
        b"}|" | b"|{" => Head::OneOrMore,
        b"}o" | b"o{" => Head::ZeroOrMore,
        _ => return None,
    })
}

/// `CAR only one to zero or more DRIVER`, with `optionally to` for a dotted line.
fn worded(s: &str) -> Option<(&str, Head, Line, Head, &str)> {
    let (a, rest) = first_token(s)?;
    let (rest, z) = last_token(rest)?;
    let words = rest.trim();
    let (left, line, right) = if let Some((l, r)) = words.split_once(" optionally to ") {
        (l, Line::Dotted, r)
    } else {
        let (l, r) = words.split_once(" to ")?;
        (l, Line::Solid, r)
    };
    Some((a, card(left.trim())?, line, card(right.trim())?, z))
}

fn card(s: &str) -> Option<Head> {
    Some(match s.to_ascii_lowercase().as_str() {
        "only one" | "1" | "one" | "exactly one" => Head::OnlyOne,
        "zero or one" | "one or zero" => Head::ZeroOrOne,
        "one or more" | "one or many" | "many(1)" | "1+" => Head::OneOrMore,
        "zero or more" | "zero or many" | "many(0)" | "0+" | "many" => Head::ZeroOrMore,
        _ => return None,
    })
}

fn first_token(s: &str) -> Option<(&str, &str)> {
    let s = s.trim();
    if let Some(rest) = s.strip_prefix('"') {
        let end = rest.find('"')? + 2;
        return Some((&s[..end], &s[end..]));
    }
    let end = s.find(char::is_whitespace)?;
    Some((&s[..end], &s[end..]))
}

fn last_token(s: &str) -> Option<(&str, &str)> {
    let s = s.trim();
    if let Some(rest) = s.strip_suffix('"') {
        let start = rest.rfind('"')?;
        return Some((&s[..start], &s[start..]));
    }
    let (at, gap) = s.char_indices().rev().find(|(_, c)| c.is_whitespace())?;
    let start = at + gap.len_utf8();
    Some((&s[..start], &s[start..]))
}

fn colon_outside_quotes(s: &str) -> Option<usize> {
    let mut quoted = false;
    for (i, ch) in s.char_indices() {
        match ch {
            '"' => quoted = !quoted,
            ':' if !quoted && !s[i..].starts_with(":::") && !s[..i].ends_with(':') => return Some(i),
            _ => {}
        }
    }
    None
}

/// `type name [PK|FK|UK[, …]] ["comment"]`.
fn parse_attr(s: &str) -> Option<Attr> {
    let (body, comment) = match s.find('"') {
        Some(at) => (s[..at].trim(), clean_quoted(&s[at..])),
        None => (s.trim(), String::new()),
    };
    let mut words = body.split_whitespace();
    let ty = words.next()?;
    let name = words.next()?;
    let mut keys = Vec::new();
    for w in words.flat_map(|w| w.split(',')).map(str::trim).filter(|w| !w.is_empty()) {
        match w {
            "PK" | "FK" | "UK" => keys.push(w),
            _ => return None,
        }
    }
    Some(Attr { ty: generics(ty), name: name.to_owned(), keys: keys.join(", "), comment })
}

/// `list~string~` as `list<string>`.
fn generics(s: &str) -> String {
    let mut open = false;
    s.chars()
        .map(|c| match c {
            '~' => {
                open = !open;
                if open { '<' } else { '>' }
            }
            c => c,
        })
        .collect()
}

const SPACING: Spacing = Spacing { node: 40.0, rank: 52.0, cluster: 16.0 };

pub(crate) fn draw(d: &ErDiagram, paint: &DiagramStyle, hover: Option<(Hover, Color)>) -> Option<Scene> {
    let head_font = TextStyle { weight: 600.0, ..paint.font };
    let row_font = TextStyle { size: paint.font.size - 1.0, line_height: paint.font.line_height - 2.0, ..paint.font };
    let nodes: Vec<DrawNode> = d
        .entities
        .iter()
        .map(|e| {
            let name = measure_wrap(&e.label, head_font, 220.0);
            let rows: Vec<Vec<Measured>> = e
                .attrs
                .iter()
                .map(|a| [&a.ty, &a.name, &a.keys, &a.comment].iter().map(|t| measure_wrap(t, row_font, 180.0)).collect())
                .collect();
            // A column nobody fills takes no room.
            let mut cols = vec![0.0f32; 4];
            for row in &rows {
                for (w, m) in cols.iter_mut().zip(row) {
                    if !m.text.is_empty() {
                        *w = w.max(m.size[0] + ENTITY_PAD[0] * 2.0);
                    }
                }
            }
            let table: f32 = cols.iter().sum();
            let w = table.max(name.size[0] + 28.0).max(90.0);
            // The last filled column takes up any slack.
            if let Some(last) = cols.iter_mut().rev().find(|w| **w > 0.0) {
                *last += w - table;
            }
            let h = name.size[1] + ENTITY_PAD[1] * 2.0 + rows.iter().map(|r| entity_row_h(r)).sum::<f32>();
            DrawNode::Entity { name, rows, cols, size: [w, h.max(36.0)], cluster: e.cluster, style: e.style }
        })
        .collect();
    let clusters: Vec<ClusterSpec> = d.subgraphs.iter().map(|s| ClusterSpec { title: s.title.clone(), title_spans: Vec::new(), parent: s.parent }).collect();
    draw_layered(d.dir, &nodes, &d.edges, &clusters, &SPACING, paint, hover)
}

#[cfg(test)]
#[path = "er_tests.rs"]
mod tests;
