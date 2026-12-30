//! Treemaps (`treemap-beta`, `treemap`), as Mermaid 11.17.2 reads and draws them
//! (`@mermaid-js/parser`'s treemap grammar and value converter, `diagrams/treemap/utils.ts`,
//! `renderer.ts`; d3-hierarchy's squarified layout; MIT, Knut Sveidqvist and Mermaid's
//! contributors, and ISC, Mike Bostock): `"Section"` lines hold the deeper lines under them,
//! `"Leaf": value` lines are boxes sized by their value. A section's box has a 25-point header with
//! its name and its total; a leaf shows its name and value as large as its box allows. Boxes take
//! their section's colour; `classDef` and `:::class` set fill, stroke and text colour.

use rune::{Align, Color, TextStyle};

use super::canvas::{Canvas, Measured, Scene, measure_wrap, room};
use super::chart::{hue, soft, solid, strong};
use super::{DiagramStyle, MAX_DEPTH, MAX_ITEMS, NodeStyle, Rejected, parse_style_props};

#[derive(Debug)]
pub(crate) struct Treemap {
    pub title: Option<String>,
    /// Top-level items, each a tree.
    pub roots: Vec<Item>,
}

#[derive(Debug)]
pub(crate) struct Item {
    pub name: String,
    /// `None` for a section (its value is its leaves' sum).
    pub value: Option<f64>,
    pub style: NodeStyle,
    pub children: Vec<Item>,
}

/// A quoted name at the start of `s` (`"…"` or `'…'`, no escapes) and what follows it.
fn quoted(s: &str) -> Option<(&str, &str)> {
    let q = s.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let end = s[1..].find(q)? + 1;
    Some((&s[1..end], &s[end + 1..]))
}

/// `:::class` at the end of a row, or nothing.
fn class_of(s: &str) -> Option<Option<&str>> {
    let s = s.trim();
    if s.is_empty() {
        return Some(None);
    }
    let c = s.strip_prefix(":::")?;
    (c.starts_with(|ch: char| ch.is_ascii_alphabetic() || ch == '_') && c.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_')).then_some(Some(c))
}

/// A row: `(name, value, class)`. NUMBER2 is `[0-9_.,]+`, read with its commas dropped.
fn row(s: &str) -> Option<(&str, Option<f64>, Option<&str>)> {
    let (name, rest) = quoted(s)?;
    let r = rest.trim_start();
    if let Some(r) = r.strip_prefix(':').filter(|r| !r.starts_with(':')).or_else(|| r.strip_prefix(',')) {
        let r = r.trim_start();
        let end = r.find(|c: char| !(c.is_ascii_digit() || matches!(c, '_' | '.' | ','))).unwrap_or(r.len());
        if end == 0 {
            return None;
        }
        // JavaScript's parseFloat: the longest number at the start, NaN when there is none.
        let digits = r[..end].replace(',', "");
        let num = float_prefix(&digits);
        return Some((name, Some(num), class_of(&r[end..])?));
    }
    Some((name, None, class_of(r)?))
}

fn float_prefix(s: &str) -> f64 {
    let mut end = 0;
    let mut dot = false;
    for (i, c) in s.char_indices() {
        match c {
            '0'..='9' => end = i + 1,
            '.' if !dot => dot = true,
            _ => break,
        }
    }
    s[..end].parse().unwrap_or(f64::NAN)
}

pub(crate) fn parse<'a>(body: &[&'a str], indents: &[usize], rejected: &mut Option<Rejected<'a>>) -> Option<Treemap> {
    let mut title = None;
    let mut defs: std::collections::HashMap<&str, NodeStyle> = Default::default();
    let mut flat: Vec<(&'a str, usize, &str, Option<f64>, Option<&str>)> = Vec::new();
    let mut in_descr = false;
    for (&line, &indent) in body.iter().zip(indents) {
        if in_descr {
            in_descr = !line.contains('}');
            continue;
        }
        if let Some(t) = line.strip_prefix("title").filter(|r| r.is_empty() || r.starts_with([' ', '\t'])) {
            title = Some(t.trim().to_owned()).filter(|t| !t.is_empty());
            continue;
        }
        if line.starts_with("accTitle") || line.starts_with("accDescr") {
            in_descr = line.starts_with("accDescr") && line.contains('{') && !line.contains('}');
            continue;
        }
        if let Some(rest) = line.strip_prefix("classDef").filter(|r| r.starts_with([' ', '\t'])) {
            // valueConverter.ts classDefRegex: a name, then its styles up to `;`.
            let rest = rest.trim();
            let (name, props) = rest.split_once([' ', '\t']).unwrap_or((rest, ""));
            if name.len() >= 2 && name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                defs.insert(name, parse_style_props(props.split(';').next().unwrap_or("")));
                continue;
            }
        }
        match row(line) {
            Some((name, value, class)) => {
                if flat.len() >= MAX_ITEMS {
                    *rejected = Some(Rejected::Limit(line));
                    return None;
                }
                flat.push((line, indent, name, value, class));
            }
            None => *rejected = Some(Rejected::Statement(line)),
        }
    }
    // utils.ts buildHierarchy: each row goes under the nearest row above it that is less indented
    // and is a section.
    let mut roots: Vec<Item> = Vec::new();
    let mut stack: Vec<(usize, Vec<usize>)> = Vec::new();
    for &(line, indent, name, value, class) in &flat {
        while stack.last().is_some_and(|s| s.0 >= indent) {
            stack.pop();
        }
        let item = Item { name: name.to_owned(), value, style: class.and_then(|c| defs.get(c)).copied().unwrap_or_default(), children: Vec::new() };
        let path = match stack.last() {
            None => {
                roots.push(item);
                vec![roots.len() - 1]
            }
            Some((_, path)) => {
                let mut parent = &mut roots[path[0]];
                for &k in &path[1..] {
                    parent = &mut parent.children[k];
                }
                parent.children.push(item);
                let mut p = path.clone();
                p.push(parent.children.len() - 1);
                p
            }
        };
        if path.len() > MAX_DEPTH {
            *rejected = Some(Rejected::Limit(line));
            return None;
        }
        if value.is_none() {
            stack.push((indent, path));
        }
    }
    (!roots.is_empty()).then_some(Treemap { title, roots })
}

/// A node laid out: d3-hierarchy's `x0, y0, x1, y1`, its depth, value, and colour index.
struct Laid<'a> {
    item: Option<&'a Item>,
    depth: usize,
    value: f64,
    rect: [f32; 4],
    children: Vec<Laid<'a>>,
}

fn build(item: &Item, depth: usize) -> Laid<'_> {
    let mut children: Vec<Laid> = item.children.iter().map(|c| build(c, depth + 1)).collect();
    // hierarchy.sort: largest first (a stable sort, as Array.prototype.sort).
    children.sort_by(|a, b| b.value.partial_cmp(&a.value).unwrap_or(std::cmp::Ordering::Equal));
    let value = if children.is_empty() { item.value.filter(|v| v.is_finite()).unwrap_or(0.0) } else { children.iter().map(|c| c.value).sum() };
    Laid { item: Some(item), depth, value, rect: [0.0; 4], children }
}

/// The whole treemap laid out in `w` by `h`, under a root as Mermaid's `getRoot` makes one.
fn laid(t: &Treemap, w: f32, h: f32) -> Laid<'_> {
    let mut children: Vec<Laid> = t.roots.iter().map(|r| build(r, 1)).collect();
    children.sort_by(|a, b| b.value.partial_cmp(&a.value).unwrap_or(std::cmp::Ordering::Equal));
    let value = children.iter().map(|c| c.value).sum();
    let mut root = Laid { item: None, depth: 0, value, rect: [0.0, 0.0, w, h], children };
    position(&mut root, 0.0);
    root
}

const HEADER: f32 = 25.0;
const PAD: f32 = 10.0;
/// config.treemap.padding: between neighbouring boxes.
const INNER: f32 = 10.0;
const PHI: f64 = 1.618_033_988_749_895;

/// d3-hierarchy squarify: rows of children, each as near square as adding to the row keeps it.
fn squarify(nodes: &mut [Laid], value: f64, [mut x0, mut y0, x1, y1]: [f64; 4]) {
    let n = nodes.len();
    let (mut i0, mut i1) = (0, 0);
    let mut value = value;
    while i0 < n {
        let (dx, dy) = (x1 - x0, y1 - y0);
        let mut sum;
        loop {
            sum = nodes[i1].value;
            i1 += 1;
            if sum != 0.0 || i1 >= n {
                break;
            }
        }
        let (mut min, mut max) = (sum, sum);
        let alpha = (dy / dx).max(dx / dy) / (value * PHI);
        let mut beta = sum * sum * alpha;
        let mut min_ratio = (max / beta).max(beta / min);
        while i1 < n {
            let v = nodes[i1].value;
            sum += v;
            min = min.min(v);
            max = max.max(v);
            beta = sum * sum * alpha;
            let ratio = (max / beta).max(beta / min);
            if ratio > min_ratio {
                sum -= v;
                break;
            }
            min_ratio = ratio;
            i1 += 1;
        }
        let row = &mut nodes[i0..i1];
        if dx < dy {
            // dice: side by side across the top.
            let y = if value != 0.0 { y0 + dy * sum / value } else { y1 };
            let k = if sum != 0.0 { (x1 - x0) / sum } else { 0.0 };
            let mut x = x0;
            for c in row {
                c.rect = [x as f32, y0 as f32, (x + c.value * k) as f32, y as f32];
                x += c.value * k;
            }
            y0 = y;
        } else {
            // slice: one above another down the left.
            let x = if value != 0.0 { x0 + dx * sum / value } else { x1 };
            let k = if sum != 0.0 { (y1 - y0) / sum } else { 0.0 };
            let mut y = y0;
            for c in row {
                c.rect = [x0 as f32, y as f32, x as f32, (y + c.value * k) as f32];
                y += c.value * k;
            }
            x0 = x;
        }
        value -= sum;
        i0 = i1;
    }
}

/// d3-hierarchy treemap's positionNode, for `node` and below: its padding taken in, then its
/// children tiled in what is left.
fn position(node: &mut Laid, p: f32) {
    let [mut x0, mut y0, mut x1, mut y1] = node.rect;
    (x0, y0, x1, y1) = (x0 + p, y0 + p, x1 - p, y1 - p);
    if x1 < x0 {
        (x0, x1) = ((x0 + x1) / 2.0, (x0 + x1) / 2.0);
    }
    if y1 < y0 {
        (y0, y1) = ((y0 + y1) / 2.0, (y0 + y1) / 2.0);
    }
    node.rect = [x0, y0, x1, y1];
    if node.children.is_empty() {
        return;
    }
    let p = INNER / 2.0;
    let (mut x0, mut y0, mut x1, mut y1) = (x0 + PAD - p, y0 + HEADER + PAD - p, x1 - (PAD - p), y1 - (PAD - p));
    if x1 < x0 {
        (x0, x1) = ((x0 + x1) / 2.0, (x0 + x1) / 2.0);
    }
    if y1 < y0 {
        (y0, y1) = ((y0 + y1) / 2.0, (y0 + y1) / 2.0);
    }
    let value = node.value;
    squarify(&mut node.children, value, [x0 as f64, y0 as f64, x1 as f64, y1 as f64]);
    for c in &mut node.children {
        position(c, p);
    }
}

/// The value as d3-format's `,`: at most twelve significant digits, thousands grouped.
pub(crate) fn grouped(v: f64) -> String {
    let v: f64 = format!("{v:.11e}").parse().unwrap_or(v);
    let s = format!("{v}");
    let (sign, s) = s.strip_prefix('-').map_or(("", s.as_str()), |r| ("-", r));
    let (int, frac) = s.split_once('.').map_or((s, None), |(i, f)| (i, Some(f)));
    let mut out = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    format!("{sign}{out}{}", frac.map_or(String::new(), |f| format!(".{f}")))
}

pub(crate) fn draw(t: &Treemap, paint: &DiagramStyle) -> Option<Scene> {
    // Mermaid lays a treemap out 1000 by 400; here as wide as the card, in the same proportion.
    let w = room(paint).clamp(300.0, 1000.0);
    let h = (w * 0.4).round();
    let root = laid(t, w, h);
    // The root's header and padding are left out: renderer.ts hides the root section, and its
    // children are laid out inside its padding as Mermaid's are.
    let mut c = Canvas::default();
    // Colours by section name, in the order sections are first met breadth first (scaleOrdinal).
    let mut names: Vec<&str> = Vec::new();
    let mut queue: std::collections::VecDeque<&Laid> = root.children.iter().collect();
    while let Some(n) = queue.pop_front() {
        if !n.children.is_empty() {
            let name = n.item.map_or("", |i| i.name.as_str());
            if !names.contains(&name) {
                names.push(name);
            }
            queue.extend(n.children.iter());
        }
    }
    let colour = |name: &str| names.iter().position(|n| *n == name).map(hue);
    let leaves = count_leaves(&root);
    draw_node(&mut c, &root, None, &colour, (leaves > 20, w / 1000.0), paint);
    c.finish_fit(paint)
}

fn count_leaves(n: &Laid) -> usize {
    if n.children.is_empty() { 1 } else { n.children.iter().map(count_leaves).sum() }
}

fn draw_node(c: &mut Canvas, n: &Laid, parent: Option<&str>, colour: &dyn Fn(&str) -> Option<f32>, (complex, k): (bool, f32), paint: &DiagramStyle) {
    let [x0, y0, x1, y1] = n.rect;
    let item = n.item;
    let name = item.map_or("", |i| i.name.as_str());
    let style = item.map_or(NodeStyle::default(), |i| i.style);
    let rect = vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
    if !n.children.is_empty() {
        if n.depth > 0 {
            let h = colour(name).unwrap_or(0.0);
            let (fill, border, text) = styled(style, soft(paint, h), strong(paint, h).alpha(0.4), paint);
            c.fill(rect.clone(), fill);
            c.stroke(rect, true, 2.0, border);
            let font = TextStyle { weight: 600.0, size: 12.0, line_height: 14.0, ..paint.font };
            let vfont = TextStyle { size: 10.0, line_height: 12.0, ..paint.font };
            let value = (n.value != 0.0).then(|| measure_wrap(&grouped(n.value), vfont, f32::INFINITY));
            let mid = y0 + HEADER / 2.0;
            let mut room_left = x1 - x0 - 12.0;
            if let Some(v) = &value {
                c.label_at(v, [x1 - 10.0 - v.size[0], mid - v.size[1] / 2.0], vfont, text.alpha(0.8), Align::Start);
                room_left = x1 - x0 - 10.0 - v.size[0] - 6.0 - 4.0;
            }
            let m = fit_line(name, font, room_left);
            c.label_at(&m, [x0 + 6.0, mid - m.size[1] / 2.0], font, text, Align::Start);
        }
        for ch in &n.children {
            draw_node(c, ch, (n.depth > 0).then_some(name), colour, (complex, k), paint);
        }
        return;
    }
    // A leaf takes its section's colour; one with no section has none (scaleOrdinal's transparent),
    // so it keeps a plain outline here to be seen.
    let h = parent.and_then(colour);
    let (fill, border) = match h {
        Some(h) => (solid(paint, h).alpha(0.3), solid(paint, h)),
        None => (Color::TRANSPARENT, paint.node_border),
    };
    let (fill, border, text) = styled(style, fill, border, paint);
    c.fill(rect.clone(), fill);
    c.stroke(rect, true, if h.is_some() { 3.0 } else { 1.0 }, border);
    // renderer.ts: the label as large as fits (38, or 16 with more than 20 leaves), the value
    // under it at 0.6 of that; neither when the box is under 10 (8) points inside.
    let (base, vbase, lmin, vmin, pad, threshold, gap) = if complex { (16.0, 14.0, 4.0, 4.0, 2.0, 8.0, 1.0) } else { (38.0, 28.0, 8.0, 6.0, 4.0, 10.0, 2.0) };
    // Mermaid's chart is 1000 points wide: its type sizes in proportion to this one's width.
    let (base, vbase) = ((base * k).max(lmin), (vbase * k).max(vmin));
    let (aw, ah) = (x1 - x0 - 2.0 * pad, y1 - y0 - 2.0 * pad);
    if aw < threshold || ah < threshold || name.is_empty() {
        return;
    }
    let at_size = |s: f32| TextStyle { size: s, line_height: s * 1.2, weight: 600.0, ..paint.font };
    let w0 = measure_wrap(name, at_size(base), f32::INFINITY).size[0].max(1.0);
    let mut size = (base * aw / w0).min(base).floor().max(lmin);
    let value = item.and_then(|i| i.value).filter(|v| *v != 0.0 && v.is_finite()).map(grouped);
    let vsize = |s: f32| (s * 0.6).round().clamp(vmin, vbase);
    while value.is_some() && size > lmin && size * 1.2 + gap + vsize(size) * 1.2 > ah {
        size -= 1.0;
    }
    let lm = measure_wrap(name, at_size(size), f32::INFINITY);
    if lm.size[0] > aw + 0.5 || lm.size[1] > ah {
        return;
    }
    let cx = (x0 + x1) / 2.0;
    let vm = value.as_ref().map(|v| {
        let f = TextStyle { size: vsize(size), line_height: vsize(size) * 1.2, ..paint.font };
        (measure_wrap(v, f, f32::INFINITY), f)
    }).filter(|(m, _)| m.size[0] <= aw && lm.size[1] + gap + m.size[1] <= ah);
    let total = lm.size[1] + vm.as_ref().map_or(0.0, |(m, _)| gap + m.size[1]);
    let top = (y0 + y1) / 2.0 - total / 2.0;
    c.label_at(&lm, [cx - lm.size[0] / 2.0, top], at_size(size), text, Align::Start);
    if let Some((m, f)) = vm {
        c.label_at(&m, [cx - m.size[0] / 2.0, top + lm.size[1] + gap], f, text.alpha(0.85), Align::Start);
    }
}

/// The class's colours, made to sit in the theme as every kind's are, over the box's own.
fn styled(style: NodeStyle, fill: Color, border: Color, paint: &DiagramStyle) -> (Color, Color, Color) {
    let (f, b, t) = style.resolve(paint);
    (if style.fill.is_some() { f } else { fill }, if style.stroke.or(style.fill).is_some() { b } else { border }, t)
}

/// `s` on one line within `w`, cut with an ellipsis when it does not fit (renderer.ts trims a
/// section's name the same way).
fn fit_line(s: &str, font: TextStyle, w: f32) -> Measured {
    let m = measure_wrap(s, font, f32::INFINITY);
    if m.size[0] <= w {
        return m;
    }
    let chars: Vec<char> = s.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let t: String = chars[..mid].iter().collect::<String>() + "…";
        if measure_wrap(&t, font, f32::INFINITY).size[0] <= w { lo = mid } else { hi = mid - 1 }
    }
    if lo == 0 {
        return Measured::default();
    }
    measure_wrap(&(chars[..lo].iter().collect::<String>() + "…"), font, f32::INFINITY)
}

#[cfg(test)]
#[path = "treemap_tests.rs"]
mod tests;
