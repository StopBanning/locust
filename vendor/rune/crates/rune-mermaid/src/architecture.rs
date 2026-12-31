//! Architecture diagrams (`architecture-beta`), as Mermaid 11.17.2 reads them
//! (`@mermaid-js/parser`'s architecture grammar, `diagrams/architecture/architectureDb.ts`,
//! `architectureTypes.ts`, `svgDraw.ts`, `architectureIcons.ts`; MIT, Knut Sveidqvist and
//! Mermaid's contributors).
//!
//! Statements, one to a line: `group id(icon)[Title] in parent`, `service id(icon)[Title] in
//! group` (or `service id "text"[Title]`: the text in a blank icon), `junction id in group`,
//! edges `a:R -- L:b`, `a:R --> L:b`, `a:R <-[Title]-> L:b` and `a{group}:B -- T:b{group}`,
//! and `align row|column a b …`.
//!
//! Layout: Mermaid places every service on a grid by walking the edges from the first one, each
//! side naming where the next one sits (`a:R -- L:b` puts `b` right of `a`, `a:B -- T:b` below
//! it), then lets a force layout settle the rest. Here the walk is the same and the grid is the
//! layout: a place already taken pushes the newcomer further the same way, and each unconnected
//! part goes to the right of the last. A bend (`a:R -- T:b`) puts `b` right of `a` and below it,
//! so the line can enter its top. Groups are dashed frames round their members.
//!
//! The five built-in icons (cloud, database, disk, internet, server) draw as Mermaid's; any other
//! name (an icon pack Mermaid would need registered) draws Mermaid's `?`.

use std::collections::HashMap;

use rune::{Align, Color, TextStyle, oklch};

use super::canvas::{Canvas, Measured, Scene, arc, arrowhead, ellipse, measure_wrap, rounded_rect};
use super::chart::small;
use super::{DiagramStyle, MAX_DEPTH, MAX_ITEMS, Rejected};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Dir {
    L,
    R,
    T,
    B,
}

impl Dir {
    fn of(c: u8) -> Option<Dir> {
        Some(match c {
            b'L' => Dir::L,
            b'R' => Dir::R,
            b'T' => Dir::T,
            b'B' => Dir::B,
            _ => return None,
        })
    }
    /// The way out of a box through this side, on screen (y down).
    fn v(self) -> (i32, i32) {
        match self {
            Dir::L => (-1, 0),
            Dir::R => (1, 0),
            Dir::T => (0, -1),
            Dir::B => (0, 1),
        }
    }
    fn x(self) -> bool {
        matches!(self, Dir::L | Dir::R)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Icon {
    /// A built-in or other named icon.
    Named(String),
    /// `"text"` in a blank icon.
    Text(String),
    None,
}

#[derive(Debug)]
pub(crate) struct Node {
    /// The reader keeps ids in its own map; tests look nodes up by theirs.
    #[cfg(test)]
    pub id: String,
    pub icon: Icon,
    pub title: Option<String>,
    pub parent: Option<usize>,
    pub junction: bool,
}

#[derive(Debug)]
pub(crate) struct Group {
    pub icon: Option<String>,
    pub title: Option<String>,
    pub parent: Option<usize>,
}

#[derive(Debug)]
pub(crate) struct Edge {
    pub ends: [usize; 2],
    pub dirs: [Dir; 2],
    /// An arrowhead into each end.
    pub into: [bool; 2],
    /// The end leaves its group's frame, not its own box.
    pub group: [bool; 2],
    pub title: Option<String>,
}

#[derive(Debug)]
pub(crate) struct Architecture {
    pub title: Option<String>,
    pub nodes: Vec<Node>,
    pub groups: Vec<Group>,
    pub edges: Vec<Edge>,
}

/// A cursor over one line.
struct Line<'a> {
    s: &'a str,
    i: usize,
}

impl<'a> Line<'a> {
    fn ws(&mut self) {
        while self.s[self.i..].starts_with([' ', '\t']) {
            self.i += 1;
        }
    }
    fn eat(&mut self, p: &str) -> bool {
        self.ws();
        if self.s[self.i..].starts_with(p) {
            self.i += p.len();
            true
        } else {
            false
        }
    }
    /// ID: `[\w]([-\w]*\w)?`.
    fn id(&mut self) -> Option<&'a str> {
        self.ws();
        let b = self.s.as_bytes();
        let w = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
        let start = self.i;
        let (mut j, mut end) = (start, start);
        while j < b.len() && (w(b[j]) || b[j] == b'-') {
            if w(b[j]) {
                end = j + 1;
            } else if j == start {
                break;
            }
            j += 1;
        }
        (end > start).then(|| {
            self.i = end;
            &self.s[start..end]
        })
    }
    /// ARCH_ICON: `(name)`, `[\w-:]+` inside.
    fn icon(&mut self) -> Option<Option<&'a str>> {
        self.ws();
        let Some(r) = self.s[self.i..].strip_prefix('(') else { return Some(None) };
        let end = r.find(')')?;
        let name = &r[..end];
        if name.is_empty() || !name.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b':')) {
            return None;
        }
        self.i += end + 2;
        Some(Some(name))
    }
    /// ARCH_TITLE: `[…]`, or `["…"]` / `['…']` with its quotes dropped.
    fn title(&mut self) -> Option<Option<String>> {
        self.ws();
        let Some(r) = self.s[self.i..].strip_prefix('[') else { return Some(None) };
        let (t, len) = if let Some(q) = r.chars().next().filter(|c| matches!(c, '"' | '\'')) {
            let close = r[1..].find(q)? + 1;
            r[close + 1..].starts_with(']').then_some(())?;
            (r[1..close].replace(&format!("\\{q}"), &q.to_string()), close + 2)
        } else {
            let end = r.find(']')?;
            if r[..end].contains('[') {
                return None;
            }
            (r[..end].to_owned(), end + 1)
        };
        self.i += 1 + len;
        Some(Some(super::clean(&t)))
    }
    fn string(&mut self) -> Option<Option<String>> {
        self.ws();
        let r = &self.s[self.i..];
        let Some(q) = r.chars().next().filter(|c| matches!(c, '"' | '\'')) else { return Some(None) };
        let close = r[1..].find(q)? + 1;
        self.i += close + 1;
        Some(Some(super::clean(&r[1..close])))
    }
    fn done(&mut self) -> bool {
        self.ws();
        self.i == self.s.len()
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Id {
    Node(usize),
    Group(usize),
}

pub(crate) fn parse<'a>(body: &[&'a str], rejected: &mut Option<Rejected<'a>>) -> Option<Architecture> {
    let mut a = Architecture { title: None, nodes: Vec::new(), groups: Vec::new(), edges: Vec::new() };
    let mut ids: HashMap<String, Id> = HashMap::new();
    let mut in_descr = false;
    for &line in body {
        if in_descr {
            in_descr = !line.contains('}');
            continue;
        }
        if let Some(t) = line.strip_prefix("title").filter(|r| r.is_empty() || r.starts_with([' ', '\t'])) {
            a.title = Some(t.trim().to_owned()).filter(|t| !t.is_empty());
            continue;
        }
        if line.starts_with("accTitle") || line.starts_with("accDescr") {
            in_descr = line.starts_with("accDescr") && line.contains('{') && !line.contains('}');
            continue;
        }
        if a.nodes.len() + a.groups.len() + a.edges.len() >= MAX_ITEMS {
            *rejected = Some(Rejected::Limit(line));
            return None;
        }
        match statement(line, &mut a, &mut ids) {
            Some(()) => {}
            None => *rejected = Some(Rejected::Statement(line)),
        }
        if a.groups.iter().any(|g| depth(&a.groups, g.parent) >= MAX_DEPTH) {
            *rejected = Some(Rejected::Limit(line));
            return None;
        }
    }
    (!a.nodes.is_empty()).then_some(a)
}

fn depth(groups: &[Group], mut g: Option<usize>) -> usize {
    let mut d = 0;
    while let Some(i) = g {
        d += 1;
        g = groups[i].parent;
    }
    d
}

/// One statement, added to `a` when it reads and holds to architectureDb.ts's checks.
fn statement(line: &str, a: &mut Architecture, ids: &mut HashMap<String, Id>) -> Option<()> {
    let mut l = Line { s: line, i: 0 };
    let parent = |l: &mut Line, ids: &HashMap<String, Id>, own: &str| -> Option<Option<usize>> {
        let save = l.i;
        l.ws();
        if !(l.s[l.i..].starts_with("in") && l.s[l.i + 2..].starts_with([' ', '\t'])) {
            l.i = save;
            return Some(None);
        }
        l.i += 2;
        let p = l.id()?;
        // A parent must be a group made before, and not the item itself.
        match ids.get(p) {
            Some(Id::Group(g)) if p != own => Some(Some(*g)),
            _ => None,
        }
    };
    if l.eat("group ") || l.eat("group\t") {
        let id = l.id()?;
        let icon = l.icon()?;
        let title = l.title()?;
        let parent = parent(&mut l, ids, id)?;
        if !l.done() || ids.contains_key(id) {
            return None;
        }
        ids.insert(id.to_owned(), Id::Group(a.groups.len()));
        a.groups.push(Group { icon: icon.map(str::to_owned), title, parent });
        return Some(());
    }
    l.i = 0;
    if l.eat("service ") || l.eat("service\t") {
        let id = l.id()?;
        let icon = match l.string()? {
            Some(t) => Icon::Text(t),
            None => l.icon()?.map_or(Icon::None, |n| Icon::Named(n.to_owned())),
        };
        let title = l.title()?;
        let parent = parent(&mut l, ids, id)?;
        if !l.done() || ids.contains_key(id) {
            return None;
        }
        ids.insert(id.to_owned(), Id::Node(a.nodes.len()));
        a.nodes.push(Node {
            #[cfg(test)]
            id: id.to_owned(), icon, title, parent, junction: false });
        return Some(());
    }
    l.i = 0;
    if l.eat("junction ") || l.eat("junction\t") {
        let id = l.id()?;
        let parent = parent(&mut l, ids, id)?;
        if !l.done() || ids.contains_key(id) {
            return None;
        }
        ids.insert(id.to_owned(), Id::Node(a.nodes.len()));
        a.nodes.push(Node {
            #[cfg(test)]
            id: id.to_owned(), icon: Icon::None, title: None, parent, junction: true });
        return Some(());
    }
    l.i = 0;
    if l.eat("align ") || l.eat("align\t") {
        // A layout hint; this grid follows the edges, so it is read and left out.
        if !(l.eat("row") || l.eat("column")) {
            return None;
        }
        let mut seen = Vec::new();
        while !l.done() {
            let id = l.id()?;
            if !matches!(ids.get(id), Some(Id::Node(_))) || seen.contains(&id) {
                return None;
            }
            seen.push(id);
        }
        return (seen.len() >= 2).then_some(());
    }
    l.i = 0;
    edge(&mut l, a, ids)
}

fn edge(l: &mut Line, a: &mut Architecture, ids: &HashMap<String, Id>) -> Option<()> {
    let side = |l: &mut Line| -> Option<Dir> {
        l.ws();
        let d = Dir::of(*l.s.as_bytes().get(l.i)?)?;
        l.i += 1;
        Some(d)
    };
    let lhs = l.id()?;
    let lg = l.eat("{group}");
    if !l.eat(":") {
        return None;
    }
    let ld = side(l)?;
    let li = l.eat("<");
    let title = if l.eat("--") {
        None
    } else if l.eat("-") {
        let t = l.title()??;
        if !l.eat("-") {
            return None;
        }
        Some(t)
    } else {
        return None;
    };
    let ri = l.eat(">");
    let rd = side(l)?;
    if !l.eat(":") {
        return None;
    }
    let rhs = l.id()?;
    let rg = l.eat("{group}");
    if !l.done() {
        return None;
    }
    // Both ends must be services or junctions made before (a group's own id fails in Mermaid).
    let (Some(Id::Node(x)), Some(Id::Node(y))) = (ids.get(lhs), ids.get(rhs)) else { return None };
    let (px, py) = (a.nodes[*x].parent, a.nodes[*y].parent);
    // `{group}` must cross from one group to another.
    if (lg || rg) && px.is_some() && px == py {
        return None;
    }
    a.edges.push(Edge { ends: [*x, *y], dirs: [ld, rd], into: [li, ri], group: [lg, rg], title: title.filter(|t| !t.is_empty()) });
    Some(())
}

/// Where `rhs` goes from `lhs`, in grid cells (y down): through `lhs`'s side, and in at `rhs`'s.
fn shift(l: Dir, r: Dir) -> (i32, i32) {
    let (a, b) = (l.v(), r.v());
    let s = ((a.0 - b.0).signum(), (a.1 - b.1).signum());
    if s == (0, 0) { a } else { s }
}

/// Every node's grid cell: architectureDb.ts's walk over the edges from each node not yet
/// placed, the last edge of a kind from a node winning as there; a taken cell pushes the
/// newcomer further the same way; each part right of the last.
fn grid(a: &Architecture) -> Vec<(i32, i32)> {
    let n = a.nodes.len();
    let mut adj: Vec<Vec<((Dir, Dir), usize)>> = vec![Vec::new(); n];
    for e in &a.edges {
        for (from, to, dirs) in [(e.ends[0], e.ends[1], (e.dirs[0], e.dirs[1])), (e.ends[1], e.ends[0], (e.dirs[1], e.dirs[0]))] {
            if dirs.0 == dirs.1 && from == to {
                continue;
            }
            let list = &mut adj[from];
            match list.iter_mut().find(|(d, _)| *d == dirs) {
                Some(slot) => slot.1 = to,
                None => list.push((dirs, to)),
            }
        }
    }
    let mut at: Vec<Option<(i32, i32)>> = vec![None; n];
    let mut right = 0;
    for start in 0..n {
        if at[start].is_some() {
            continue;
        }
        let mut part: Vec<usize> = vec![start];
        let mut cells: HashMap<(i32, i32), usize> = HashMap::new();
        let place = |i: usize, mut c: (i32, i32), step: (i32, i32), at: &mut Vec<Option<(i32, i32)>>, cells: &mut HashMap<(i32, i32), usize>| {
            while cells.contains_key(&c) {
                c = (c.0 + step.0, c.1 + step.1);
            }
            cells.insert(c, i);
            at[i] = Some(c);
        };
        place(start, (0, 0), (1, 0), &mut at, &mut cells);
        let mut q = std::collections::VecDeque::from([start]);
        while let Some(i) = q.pop_front() {
            let here = at[i].unwrap_or((0, 0));
            for &((ld, rd), j) in &adj[i] {
                if at[j].is_some() {
                    continue;
                }
                let s = shift(ld, rd);
                place(j, (here.0 + s.0, here.1 + s.1), s, &mut at, &mut cells);
                part.push(j);
                q.push_back(j);
            }
        }
        let min_x = cells.keys().map(|c| c.0).min().unwrap_or(0);
        let max_x = cells.keys().map(|c| c.0).max().unwrap_or(0);
        let min_y = cells.keys().map(|c| c.1).min().unwrap_or(0);
        for &i in &part {
            let c = at[i].unwrap_or((0, 0));
            let c = (c.0 - min_x + right, c.1 - min_y);
            at[i] = Some(c);
        }
        right += max_x - min_x + 1;
    }
    at.into_iter().map(|c| c.unwrap_or((0, 0))).collect()
}

const ICON: f32 = 56.0;
const TITLE_W: f32 = 112.0;
const GAP_X: f32 = 56.0;
const GAP_Y: f32 = 48.0;
const FRAME: f32 = 14.0;

/// archIcon's blue, made to sit in the theme.
fn icon_blue(paint: &DiagramStyle) -> Color {
    if super::chart::dark(paint) { oklch(0.52, 0.12, 240.0) } else { oklch(0.56, 0.13, 240.0) }
}

/// Mermaid's built-in icon `name` in white on `box_` (80 units square scaled to fit), or `?`.
fn draw_icon(c: &mut Canvas, name: Option<&str>, [x, y]: [f32; 2], size: f32, paint: &DiagramStyle) {
    let blue = icon_blue(paint);
    c.fill(rounded_rect(x, y, x + size, y + size, 0.0), blue);
    let k = size / 80.0;
    let p = |px: f32, py: f32| [x + px * k, y + py * k];
    let w = (2.0 * k).max(1.0);
    let white = Color::WHITE;
    let ell = |cx: f32, cy: f32, rx: f32, ry: f32| ellipse(p(cx, cy), rx * k, ry * k);
    let lower = |cy: f32| -> Vec<[f32; 2]> { (0..=16).map(|i| { let a = std::f32::consts::PI * i as f32 / 16.0; p(40.0 - 20.0 * a.cos(), cy + 7.14 * a.sin()) }).collect() };
    match name {
        Some("database") => {
            c.stroke(ell(40.0, 22.14, 20.0, 7.14), true, w, white);
            for cy in [34.05, 45.95, 57.86] {
                c.stroke(lower(cy), false, w, white);
            }
            c.stroke(vec![p(20.0, 22.14), p(20.0, 57.86)], false, w, white);
            c.stroke(vec![p(60.0, 22.14), p(60.0, 57.86)], false, w, white);
        }
        Some("server") => {
            c.stroke(rounded_rect(x + 17.5 * k, y + 17.5 * k, x + 62.5 * k, y + 62.5 * k, 2.0 * k), true, w, white);
            for ly in [32.5, 47.5] {
                c.stroke(vec![p(17.5, ly), p(62.5, ly)], false, w, white);
            }
            for ly in [25.0, 40.0, 55.0] {
                c.stroke(vec![p(44.25, ly), p(55.25, ly)], false, w, white);
                for dx in [22.5, 27.5, 32.5] {
                    c.fill(ell(dx, ly, 0.9, 0.9), white);
                }
            }
        }
        Some("disk") => {
            c.stroke(rounded_rect(x + 20.0 * k, y + 15.0 * k, x + 60.0 * k, y + 65.0 * k, k), true, w, white);
            c.stroke(ell(40.0, 33.75, 14.0, 14.58), true, w, white);
            c.stroke(ell(40.0, 33.75, 4.0, 4.17), true, w, white);
            c.fill(vec![p(37.5, 42.5), p(32.7, 55.7), p(26.4, 52.5), p(35.4, 41.7)], white);
        }
        Some("internet") => {
            c.stroke(ell(40.0, 40.0, 22.5, 22.5), true, w, white);
            c.stroke(vec![p(40.0, 17.5), p(40.0, 62.5)], false, w, white);
            c.stroke(vec![p(17.5, 40.0), p(62.5, 40.0)], false, w, white);
            c.stroke(ell(40.0, 40.0, 11.0, 22.5), true, w, white);
            c.stroke(vec![p(19.75, 30.1), p(60.25, 30.1)], false, w, white);
            c.stroke(vec![p(19.75, 49.9), p(60.25, 49.9)], false, w, white);
        }
        Some("cloud") => {
            let mut pts = vec![p(20.0, 52.5), p(60.0, 52.5)];
            pts.extend((0..=8).map(|i| { let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / 8.0; p(60.0 + 5.0 * a.cos(), 47.5 - 5.0 * a.sin()) }).rev());
            pts.extend((0..=12).map(|i| { let a = std::f32::consts::PI * i as f32 / 12.0; p(50.0 + 12.0 * a.cos(), 41.0 - 12.0 * a.sin()) }));
            pts.extend((0..=10).map(|i| { let a = std::f32::consts::PI * 0.2 + std::f32::consts::PI * 0.8 * i as f32 / 10.0; p(34.0 + 11.0 * a.cos(), 42.0 - 11.0 * a.sin()) }));
            pts.extend((0..=8).map(|i| { let a = std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / 8.0; p(20.0 + 5.0 * a.cos(), 47.5 - 5.0 * a.sin()) }));
            c.stroke(pts, true, w, white);
        }
        Some("blank") => {}
        _ => {
            let font = TextStyle { size: (54.0 * k).max(8.0), line_height: (60.0 * k).max(9.0), weight: 400.0, ..paint.font };
            let m = measure_wrap("?", font, f32::INFINITY);
            c.label(&m, [x + size / 2.0, y + size / 2.0], font, white, Align::Center);
        }
    }
}

pub(crate) fn draw(a: &Architecture, paint: &DiagramStyle) -> Option<Scene> {
    let cells = grid(a);
    let titles: Vec<Option<Measured>> = a.nodes.iter().map(|n| n.title.as_ref().map(|t| measure_wrap(t, paint.font, TITLE_W))).collect();
    let title_h = titles.iter().flatten().map(|m| m.size[1]).fold(0.0, f32::max);
    let pitch = [TITLE_W.max(ICON) + GAP_X, ICON + 4.0 + title_h + GAP_Y];
    // Each node's icon box, and its whole box (with its title).
    let icon_at = |i: usize| {
        let (cx, cy) = cells[i];
        let x = cx as f32 * pitch[0] + (TITLE_W.max(ICON) - ICON) / 2.0;
        let y = cy as f32 * pitch[1];
        [x, y]
    };
    let whole = |i: usize| -> [f32; 4] {
        let [x, y] = icon_at(i);
        if a.nodes[i].junction {
            return [x + ICON / 2.0, y + ICON / 2.0, x + ICON / 2.0, y + ICON / 2.0];
        }
        let (tw, th) = titles[i].as_ref().map_or((0.0, 0.0), |m| (m.size[0], m.size[1] + 4.0));
        let cx = x + ICON / 2.0;
        [cx - (ICON / 2.0).max(tw / 2.0), y, cx + (ICON / 2.0).max(tw / 2.0), y + ICON + th]
    };
    // Group frames, innermost first: their members' boxes and inner frames, padded, with room for the name above.
    let label_font = small(paint);
    let mut frames: Vec<Option<[f32; 4]>> = vec![None; a.groups.len()];
    let mut order: Vec<usize> = (0..a.groups.len()).collect();
    order.sort_by_key(|&g| std::cmp::Reverse(depth(&a.groups, Some(g))));
    for &g in &order {
        let mut b: Option<[f32; 4]> = None;
        let mut add = |r: [f32; 4]| b = Some(b.map_or(r, |b| [b[0].min(r[0]), b[1].min(r[1]), b[2].max(r[2]), b[3].max(r[3])]));
        for (i, n) in a.nodes.iter().enumerate() {
            if n.parent == Some(g) {
                add(whole(i));
            }
        }
        for (h, inner) in a.groups.iter().enumerate() {
            if inner.parent == Some(g) {
                if let Some(r) = frames[h] {
                    add(r);
                }
            }
        }
        frames[g] = b.map(|b| [b[0] - FRAME, b[1] - FRAME - label_font.line_height - 4.0, b[2] + FRAME, b[3] + FRAME]);
    }
    let mut c = Canvas::default();
    let border = paint.node_border;
    for (g, frame) in a.groups.iter().zip(&frames) {
        let Some([x0, y0, x1, y1]) = *frame else { continue };
        let outline = [[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]];
        c.dashed(&outline, 1.0, border, 8.0, 8.0);
        let mut x = x0 + 6.0;
        let top = y0 + 4.0;
        if let Some(icon) = &g.icon {
            let s = label_font.line_height;
            draw_icon(&mut c, Some(icon), [x, top], s, paint);
            x += s + 4.0;
        }
        if let Some(t) = &g.title {
            let m = measure_wrap(t, label_font, f32::INFINITY);
            c.label_at(&m, [x, top + (label_font.line_height - m.size[1]) / 2.0], label_font, paint.text, Align::Start);
        }
    }
    // Where an edge meets an end: the middle of that side, below the title at the bottom; a
    // `{group}` end at its group's frame.
    let port = |i: usize, d: Dir, to_group: bool| -> [f32; 2] {
        let [x, y] = icon_at(i);
        let (cx, cy) = (x + ICON / 2.0, y + ICON / 2.0);
        if a.nodes[i].junction {
            return [cx, cy];
        }
        if let Some([x0, y0, x1, y1]) = to_group.then(|| a.nodes[i].parent.and_then(|g| frames[g])).flatten() {
            return match d {
                Dir::L => [x0, cy],
                Dir::R => [x1, cy],
                Dir::T => [cx, y0],
                Dir::B => [cx, y1],
            };
        }
        match d {
            Dir::L => [x, cy],
            Dir::R => [x + ICON, cy],
            Dir::T => [cx, y],
            Dir::B => [cx, whole(i)[3] + 2.0],
        }
    };
    let line = paint.line;
    let mut labels = Vec::new();
    for e in &a.edges {
        let (p, q) = (port(e.ends[0], e.dirs[0], e.group[0]), port(e.ends[1], e.dirs[1], e.group[1]));
        let pts = if (p[0] - q[0]).abs() < 0.5 || (p[1] - q[1]).abs() < 0.5 {
            vec![p, q]
        } else if e.dirs[0].x() != e.dirs[1].x() {
            // A bend: along the first end's side, then into the second.
            if e.dirs[0].x() { vec![p, [q[0], p[1]], q] } else { vec![p, [p[0], q[1]], q] }
        } else if e.dirs[0].x() {
            let mx = (p[0] + q[0]) / 2.0;
            vec![p, [mx, p[1]], [mx, q[1]], q]
        } else {
            let my = (p[1] + q[1]) / 2.0;
            vec![p, [p[0], my], [q[0], my], q]
        };
        let mut drawn = pts.clone();
        // An arrowhead sits on its end's side, pointing in.
        for (k, end, d) in [(0, p, e.dirs[0]), (1, q, e.dirs[1])] {
            if e.into[k] {
                let v = d.v();
                let inward = [-v.0 as f32, -v.1 as f32];
                c.fill(arrowhead(end, inward, 9.0, 8.0), line);
                let at = if k == 0 { 0 } else { drawn.len() - 1 };
                drawn[at] = [end[0] - inward[0] * 8.0, end[1] - inward[1] * 8.0];
            }
        }
        c.stroke(drawn, false, 1.5, line);
        if let Some(t) = &e.title {
            let longest = pts.windows(2).max_by(|a, b| super::canvas::dist(a[0], a[1]).total_cmp(&super::canvas::dist(b[0], b[1])))?;
            labels.push((measure_wrap(t, label_font, TITLE_W), super::canvas::lerp(longest[0], longest[1], 0.5)));
        }
    }
    for (i, n) in a.nodes.iter().enumerate() {
        if n.junction {
            continue;
        }
        let [x, y] = icon_at(i);
        match &n.icon {
            Icon::Named(name) => draw_icon(&mut c, Some(name), [x, y], ICON, paint),
            Icon::Text(t) => {
                draw_icon(&mut c, Some("blank"), [x, y], ICON, paint);
                let m = measure_wrap(t, label_font, ICON - 6.0);
                c.label(&m, [x + ICON / 2.0, y + ICON / 2.0], label_font, Color::WHITE, Align::Center);
            }
            // svgDraw.ts: no icon is a dashed outline, rounded at the top.
            Icon::None => {
                let r = 5.0 * ICON / 80.0;
                let mut outline = vec![[x, y + ICON]];
                outline.extend(arc([x + r, y + r], r, r, 180.0, 270.0, 6));
                outline.extend(arc([x + ICON - r, y + r], r, r, 270.0, 360.0, 6));
                outline.extend([[x + ICON, y + ICON], [x, y + ICON]]);
                c.dashed(&outline, 1.0, border, 8.0, 8.0);
            }
        }
        if let Some(m) = &titles[i] {
            c.label(m, [x + ICON / 2.0, y + ICON + 4.0 + m.size[1] / 2.0], paint.font, paint.text, Align::Center);
        }
    }
    for (m, at) in labels {
        let pad = 3.0;
        c.fill(rounded_rect(at[0] - m.size[0] / 2.0 - pad, at[1] - m.size[1] / 2.0 - pad / 2.0, at[0] + m.size[0] / 2.0 + pad, at[1] + m.size[1] / 2.0 + pad / 2.0, 3.0), paint.surface);
        c.label(&m, at, label_font, paint.muted, Align::Center);
    }
    c.finish_fit(paint)
}

#[cfg(test)]
#[path = "architecture_tests.rs"]
mod tests;
