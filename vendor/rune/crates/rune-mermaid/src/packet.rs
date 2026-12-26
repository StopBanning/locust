//! Packet diagrams (Mermaid 11.17.2, src/diagrams/packet/{parser,db,renderer,styles}.ts).
//! The numbered bits are a contiguous sequence, and a field crossing a row
//! boundary keeps its label on both pieces. No HTML is interpreted.

use rune::{Align, Color, TextStyle};

use super::canvas::{Canvas, Scene, measure_wrap, rounded_rect};
use super::parts::{Kind, Part};
use super::{DiagramStyle, MAX_ITEMS, Rejected};

// The default config is in Mermaid 11.17.2's config.schema.yaml, packet:
// bitWidth=32, bitsPerRow=32, rowHeight=32, paddingX/Y=5, showBits=true.
// db.ts:26–28 adds 10 to paddingY with the bit numbers.
const BIT_W: f32 = 32.0;
const BITS_PER_ROW: usize = 32;
const ROW_H: f32 = 32.0;
const PAD_X: f32 = 5.0;
const PAD_Y: f32 = 15.0;
const ROW_STEP: f32 = ROW_H + PAD_Y;
const WIDTH: f32 = BIT_W * BITS_PER_ROW as f32 + 2.0;
// The normal 40,000-unit source limit also bounds the repeated labels
// *after* row splitting, lest one label multiply into hundreds of copies.
const MAX_LABEL_UNITS: usize = 40_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Block {
    pub start: usize,
    pub end: usize,
    pub label: String,
}

#[derive(Debug)]
pub(crate) struct Packet {
    pub blocks: Vec<Block>,
    pub title: Option<String>,
}

fn int(s: &str) -> Option<usize> {
    let s = s.trim();
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) || (s.len() > 1 && s.starts_with('0')) {
        return None;
    }
    s.parse().ok()
}

// Langium's common value converter strips the surrounding quotes and
// converts escaped characters (mermaid.esm/chunk-W5JXREIF.mjs:24312–24347).
// SVG text nodes collapse whitespace; preserve all other characters,
// including markup-looking words, as *text*, not a clean_html operation.
fn quoted(s: &str) -> Option<String> {
    let mut chars = s.trim().chars();
    let quote = chars.next()?;
    if !matches!(quote, '\'' | '"') {
        return None;
    }
    let mut label = String::new();
    while let Some(ch) = chars.next() {
        if ch == quote {
            let tail = chars.as_str().trim();
            return (tail.is_empty() || tail.starts_with("%%")).then(|| words(&label));
        }
        if ch == '\\' {
            let ch = chars.next()?;
            label.push(match ch {
                'b' => '\u{0008}', 'f' => '\u{000c}', 'n' => '\n', 'r' => '\r',
                't' => '\t', 'v' => '\u{000b}', '0' => '\0', c => c,
            });
        } else {
            label.push(ch);
        }
    }
    None
}

fn words(s: &str) -> String {
    // A text node's whitespace is collapsed; non-whitespace control
    // characters are not emitted to the drawing or its SVG export.
    s.split_whitespace().collect::<Vec<_>>().join(" ").chars()
        .filter(|c| !c.is_control()).collect()
}

fn field(line: &str, next: usize) -> Option<Block> {
    let (extent, label) = line.split_once(':')?;
    let extent = extent.trim();
    let label = quoted(label)?;
    let (start, end) = if let Some(bits) = extent.strip_prefix('+') {
        let bits = int(bits)?;
        (next, next.checked_add(bits.checked_sub(1)?)?)
    } else if let Some((first, last)) = extent.split_once('-') {
        (int(first)?, int(last)?)
    } else {
        let bit = int(extent)?;
        (bit, bit)
    };
    // parser.ts:18–35: no gaps, overlap, backwards ranges or zero-bit fields.
    (start == next && end >= start && end.checked_add(1).is_some())
        .then_some(Block { start, end, label })
}

pub(crate) fn parse<'a>(
    src: &'a str, rest: &'a str, body: &[&'a str], title: Option<String>, rejected: &mut Option<Rejected<'a>>,
) -> Option<Packet> {
    // The generic front-matter cleaner does not implement Mermaid config.
    // Do not silently draw a requested nondefault packet layout as default.
    // This reader supports the default geometry and front matter title only.
    let mut in_front = false;
    let mut first = true;
    for raw in src.lines() {
        let l = raw.trim();
        if first && (l.is_empty() || l.starts_with("%%") && !l.starts_with("%%{")) { continue; }
        if first && l == "---" {
            first = false;
            in_front = true;
            continue;
        }
        first = false;
        if in_front && l == "---" {
            in_front = false;
            continue;
        }
        if l.starts_with("%%{") || (in_front && !l.is_empty() && !l.starts_with("title:")) {
            *rejected = Some(Rejected::Statement(l));
            return None;
        }
    }

    if src.encode_utf16().take(40_001).count() > 40_000 {
        *rejected = Some(Rejected::Limit(body.first().copied().unwrap_or(src)));
        return None;
    }
    let rest = rest.trim();
    let mut out = Packet { blocks: Vec::new(), title };
    let mut next = 0usize;
    let mut label_units = 0usize;
    let mut description = false;
    for &line in std::iter::once(&rest).filter(|l| !l.trim().is_empty()).chain(body.iter()) {
        if description {
            description = !line.ends_with('}');
            continue;
        }
        if line.starts_with("accTitle:") || line.starts_with("accDescr:") {
            continue;
        }
        if let Some(desc) = line.strip_prefix("accDescr").map(str::trim_start).filter(|d| d.starts_with('{')) {
            description = !desc.ends_with('}');
            continue;
        }
        if line == "title" || line.starts_with("title ") || line.starts_with("title\t") {
            let title = line[5..].split("%%").next().unwrap_or("").trim();
            out.title = Some(words(title)).filter(|s| !s.is_empty());
            continue;
        }
        let Some(block) = field(line, next) else {
            *rejected = Some(Rejected::Statement(line));
            return None;
        };
        // Count the actual drawn pieces, not only the input statements.
        // A single enormous range must fail before iterating through it.
        let pieces = block.end / BITS_PER_ROW - block.start / BITS_PER_ROW + 1;
        let units = block.label.encode_utf16().count();
        if pieces > MAX_ITEMS.saturating_sub(out.blocks.len())
            || units.saturating_mul(pieces) > MAX_LABEL_UNITS.saturating_sub(label_units)
        {
            *rejected = Some(Rejected::Limit(line));
            return None;
        }
        label_units += units * pieces;
        next = block.end + 1;
        let mut start = block.start;
        while start <= block.end {
            let end = block.end.min(start - start % BITS_PER_ROW + BITS_PER_ROW - 1);
            out.blocks.push(Block { start, end, label: block.label.clone() });
            start = end + 1;
        }
    }
    if description || out.blocks.is_empty() { return None; }
    Some(out)
}

fn font(paint: &DiagramStyle, size: f32) -> TextStyle {
    TextStyle { size, weight: 400.0, line_height: size * paint.font.line_height / paint.font.size.max(1.0), ..paint.font }
}

pub(crate) fn draw(packet: &Packet, paint: &DiagramStyle) -> Option<Scene> {
    let rows = packet.blocks.last()?.end / BITS_PER_ROW + 1;
    // renderer.ts:14–20: preserve the nominal SVG room even for a partial row.
    let height = ROW_STEP * (rows as f32 + 1.0) - if packet.title.is_some() { 0.0 } else { ROW_H };
    // styles.ts:5–15 gives the font sizes. Its own colours are one fixed set (black words, `#efefef` fields), and the
    // bit numbers and the title stand on the card itself: black on a dark card cannot be read. So the colours are the
    // ones every other kind here is drawn in.
    let (fill, border, ink) = (paint.node_fill, paint.node_border, paint.text);
    let mut c = Canvas::default();
    c.fill(rounded_rect(0.0, 0.0, WIDTH, height, 0.0), Color::TRANSPARENT);
    for block in &packet.blocks {
        let x = (block.start % BITS_PER_ROW) as f32 * BIT_W + 1.0;
        let y = (block.start / BITS_PER_ROW) as f32 * ROW_STEP + PAD_Y;
        let width = (block.end - block.start + 1) as f32 * BIT_W - PAD_X;
        c.part(Some(Part::Key(Kind::Node, format!("bit-{}", block.start))));
        // renderer.ts:44–64: plain one-point stroked, square field, its
        // label centred in the field. It does not wrap to a taller row.
        c.shape(rounded_rect(x, y, x + width, y + ROW_H, 0.0), fill, border, 1.0);
        let f = font(paint, 12.0);
        let m = measure_wrap(&block.label, f, f32::MAX);
        c.label(&m, [x + width / 2.0, y + ROW_H / 2.0], f, ink, Align::Center);

        // renderer.ts:69–90: a single bit number is centred, otherwise
        // start and end touch their respective edges, baseline y - 2.
        let f = font(paint, 10.0);
        for (bit, left) in [(block.start, true), (block.end, false)] {
            let single = block.start == block.end;
            if single && !left { break; }
            let m = measure_wrap(&bit.to_string(), f, f32::MAX);
            let left = if single { x + (width - m.size[0]) / 2.0 }
                else if left { x } else { x + width - m.size[0] };
            let top = y - 2.0 - (f.line_height - rune::text::line_descent(f));
            c.label_at(&m, [left, top], f, paint.muted, Align::Start);
        }
    }
    c.part(None);
    if let Some(title) = &packet.title {
        let f = font(paint, 14.0);
        let m = measure_wrap(title, f, f32::MAX);
        c.label(&m, [WIDTH / 2.0, height - ROW_STEP / 2.0], f, ink, Align::Center);
    }
    c.finish_fit(paint)
}

#[cfg(test)]
#[path = "packet_tests.rs"]
mod tests;
