//! Rects drawn under or over text: span backgrounds, underlines, strikethroughs, highlights
//! and link rings.

use super::*;

/// A rect drawn under or over text: span backgrounds and underlines (device px).
#[derive(Clone, Copy, Debug)]
pub struct Deco {
    pub rect: [f32; 4],
    pub color: Color,
    pub radius: f32,
}

/// Internal paint metadata: keep the public `Deco` literal unchanged.
pub(crate) struct PaintedDeco {
    pub deco: Deco,
    pub ring: Option<(Color, f32)>,
    pub byte: u32,
}

impl std::ops::Deref for PaintedDeco {
    type Target = Deco;
    fn deref(&self) -> &Deco { &self.deco }
}
impl std::ops::DerefMut for PaintedDeco {
    fn deref_mut(&mut self) -> &mut Deco { &mut self.deco }
}

pub(super) trait Decoration {
    fn new(deco: Deco, ring: Option<(Color, f32)>, byte: u32) -> Self;
    fn paint(&mut self) -> (&mut Deco, Option<(Color, f32)>);
    fn extend_to(&mut self, _byte: u32) {}
}
impl Decoration for Deco {
    fn new(deco: Deco, _: Option<(Color, f32)>, _: u32) -> Self { deco }
    fn paint(&mut self) -> (&mut Deco, Option<(Color, f32)>) { (self, None) }
}
impl Decoration for PaintedDeco {
    fn new(deco: Deco, ring: Option<(Color, f32)>, byte: u32) -> Self { Self { deco, ring, byte } }
    fn paint(&mut self) -> (&mut Deco, Option<(Color, f32)>) { (&mut self.deco, self.ring) }
    fn extend_to(&mut self, byte: u32) { self.byte = self.byte.max(byte); }
}

impl TextSystem {
    /// Backgrounds and underlines for `spans` (device px, layout top-left at `origin`). Touching
    /// runs with the same background merge into one rounded rect.
    pub fn decorations(&self, layout: &Layout<Ink>, spans: &[Span], scale: f32, origin: [f32; 2], out: &mut Vec<Deco>) {
        self.decorations_into(layout, spans, &[], scale, origin, out);
    }

    /// [`Self::decorations`], plus inset border `rings` (`(start_byte, end_byte, color, width_pt)`).
    pub(crate) fn decorations_with_rings(
        &self,
        layout: &Layout<Ink>,
        spans: &[Span],
        rings: &[(u32, u32, Color, f32)],
        scale: f32,
        origin: [f32; 2],
        out: &mut Vec<PaintedDeco>,
    ) {
        self.decorations_into(layout, spans, rings, scale, origin, out);
    }

    fn decorations_into<D: Decoration>(
        &self, layout: &Layout<Ink>, spans: &[Span], rings: &[(u32, u32, Color, f32)],
        scale: f32, origin: [f32; 2], out: &mut Vec<D>,
    ) {
        if spans.iter().all(|s| s.bg.is_none() && s.underline.is_none()) {
            return;
        }
        let mut last_bg = None;
        // Each background span's ring, the latest one sharing a byte with it, found once per
        // span by search rather than through every ring for every run. Empty or reversed rings
        // or spans can still touch, so those few are checked one by one as before.
        let ringed: Vec<usize> = (0..rings.len()).filter(|&j| rings[j].3 > 0.0).collect();
        let ring_index = (!ringed.is_empty() && !plain()).then(|| {
            LatestOver::new(ringed.iter().map(|&j| (rings[j].0, rings[j].1, j)))
        });
        let odd_rings: Vec<usize> = ringed.iter().copied().filter(|&j| rings[j].0 >= rings[j].1).collect();
        let mut ring_of: Vec<Option<Option<usize>>> = vec![None; if ring_index.is_some() { spans.len() } else { 0 }];
        let has_edges = spans.iter().any(|s| s.bg_inline_radius.is_some());
        let mut edges = Vec::new();
        for (line_index, line) in layout.lines().enumerate() {
            if has_edges {
                edges.clear();
                edges.extend(line.items().filter_map(|item| match item {
                    PositionedLayoutItem::InlineBox(b) if b.id & SPAN_EDGE_BOX != 0 => Some(b),
                    _ => None,
                }));
                edges.sort_unstable_by_key(|edge| edge.id);
            }
            let m = line.metrics();
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(gr) = item else { continue };
                let ink = gr.style().brush.0;
                if ink == 0 {
                    continue;
                }
                let Some(s) = spans.get(ink as usize - 1) else { continue };
                let x0 = origin[0] + gr.offset();
                let w = gr.advance();
                if let Some(bg) = s.bg {
                    let radius = s.bg_inline_radius.unwrap_or(4.0) * scale;
                    let touches = |j: &usize| {
                        let (ra, rb, _, _) = rings[*j];
                        ra < s.end && s.start < rb
                    };
                    let found = match &ring_index {
                        Some(index) => *ring_of[ink as usize - 1].get_or_insert_with(|| {
                            let latest = if s.start < s.end { index.latest_over(s.start, s.end) } else { ringed.iter().rev().copied().find(touches) };
                            step(odd_rings.len());
                            latest.into_iter().chain(odd_rings.iter().copied().filter(touches)).max()
                        }),
                        None => rings
                            .iter()
                            .enumerate()
                            .rev()
                            .inspect(|_| step(1))
                            .find(|&(_, &(ra, rb, _, rw))| rw > 0.0 && ra < s.end && s.start < rb)
                            .map(|(j, _)| j),
                    };
                    let ring = found.map(|j| (rings[j].2, rings[j].3 * scale));
                    let pad = if s.bg_inline_radius.is_some() { 0.0 } else { s.bg_pad * scale };
                    let fm = gr.run().font_metrics();
                    let base = origin[1] + m.baseline;
                    let (top, bot) = if let Some(pad) = s.bg_font_box_pad {
                        let pad = pad * scale;
                        let ascent = (fm.ascent + pad).round();
                        let descent = (fm.descent.abs() + pad).round();
                        (base.round() - ascent, base.round() + descent)
                    } else {
                        // Default: balance on cap height instead of the font's taller box.
                        let cap = fm.cap_height.unwrap_or(gr.run().font_size() * 0.7);
                        ((base - cap * 1.35).round(), (base + cap * 0.55).round())
                    };
                    let (mut l, mut r) = (x0 - pad, x0 + w + pad);
                    // A legacy inline-code background adds its padding in paint,
                    // not layout. At a wrap that padding must not protrude into
                    // the preceding column; keep the first line's edges unchanged.
                    if line_index > 0 && s.mono && s.bg_inline_radius.is_none() {
                        l = l.max(origin[0]);
                    }
                    if s.bg_inline_radius.is_some() {
                        let id = SPAN_EDGE_BOX | ((ink - 1) as u64) << 1;
                        let start = edges.partition_point(|edge| edge.id < id);
                        for edge in edges[start..].iter().take_while(|edge| edge.id & !1 == id) {
                            // The edge touches the first/last visual run. On a middle line
                            // neither edge exists, so the mark simply follows its words.
                            let x = origin[0] + edge.x;
                            if (l - x - edge.width).abs() < 0.5 { l = x; }
                            if (r - x).abs() < 0.5 { r = x + edge.width; }
                        }
                    }
                    let (l, r) = (l.round(), r.round());
                    let rect = [l, top, r - l, bot - top];
                    // Touching runs with the same background and ring on one line (a span split by
                    // style, or inline code and its padding spaces in the body font) share one rect,
                    // as tall as its widest run, so a thin run in another font doesn't poke out as a sliver.
                    let byte = (gr.run().text_range().end as u32).min(s.end).saturating_sub(1);
                    let merge = last_bg.is_some_and(|i: usize| {
                        let (d, old_ring) = out[i].paint();
                        d.color == bg && old_ring == ring
                            && (d.radius - radius).abs() < 1e-3
                            && d.rect[1] < bot
                            && top < d.rect[1] + d.rect[3]
                            && (d.rect[0] + d.rect[2] - rect[0] - 2.0 * pad).abs() < 1.5
                    });
                    if merge {
                        let painted = &mut out[last_bg.unwrap()];
                        let (d, _) = painted.paint();
                        if rect[2] > d.rect[2] {
                            (d.rect[1], d.rect[3]) = (rect[1], rect[3]);
                        }
                        d.rect[2] = rect[0] + rect[2] - d.rect[0];
                        painted.extend_to(byte);
                    } else {
                        last_bg = Some(out.len());
                        out.push(D::new(Deco { rect, color: bg, radius }, ring, byte));
                    }
                }
                if let Some(uc) = s.underline.filter(|c| c.a > 0.0) {
                    let y = (origin[1] + m.baseline + 2.0 * scale).round();
                    let (l, r) = underline_edges(&line, origin[0], gr.offset(), gr.offset() + w);
                    out.push(D::new(Deco { rect: [l, y, r - l, scale.max(1.0)], color: uc, radius: 0.0 }, None, 0));
                }
            }
        }
    }

    /// Strikethrough lines for `strikes` (`(start_byte, end_byte, color)`) in device px.
    pub(crate) fn strike_decorations(
        &self,
        layout: &Layout<Ink>,
        spans: &[Span],
        strikes: &[(u32, u32, Option<Color>)],
        default_color: Color,
        scale: f32,
        origin: [f32; 2],
        out: &mut Vec<PaintedDeco>,
    ) {
        if strikes.is_empty() {
            return;
        }
        // Spans in order and apart (as a text element's are) hold a stretch only in the last one
        // starting at or before it, found by search; others are scanned as before.
        let apart = !plain() && spans.windows(2).all(|w| w[0].start < w[0].end && w[0].end <= w[1].start)
            && spans.last().is_none_or(|s| s.start < s.end);
        for &(s_start, s_end, sc) in strikes {
            let (a, b) = (s_start as usize, s_end as usize);
            if a >= b {
                continue;
            }
            let span_color = sc.or_else(|| {
                if apart {
                    step(1);
                    let j = spans.partition_point(|sp| sp.start as usize <= a);
                    return j.checked_sub(1).map(|j| &spans[j]).filter(|sp| b <= sp.end as usize).and_then(|sp| sp.color);
                }
                spans
                    .iter()
                    .inspect(|_| step(1))
                    .find(|sp| (sp.start as usize) <= a && b <= (sp.end as usize) && sp.color.is_some())
                    .and_then(|sp| sp.color)
            });
            let color = span_color.unwrap_or(default_color);
            for (bb, line_idx) in range_boxes(layout, a, b, false) {
                let w = (bb.x1 - bb.x0) as f32;
                if w <= 0.0 {
                    continue;
                }
                let Some(line) = layout.get(line_idx) else { continue };
                let m = line.metrics();
                let mut strike_off = m.line_height * 0.25;
                let mut h = scale.round().max(1.0);
                for item in line.items() {
                    if let PositionedLayoutItem::GlyphRun(gr) = item {
                        let fm = gr.run().font_metrics();
                        strike_off = if fm.strikethrough_offset != 0.0 {
                            fm.strikethrough_offset
                        } else {
                            fm.ascent * 0.32
                        };
                        h = fm.strikethrough_size.max(scale).round().max(1.0);
                        break;
                    }
                }
                let x0 = origin[0] + bb.x0 as f32;
                let y = (origin[1] + m.baseline - strike_off).round();
                out.push(PaintedDeco::new(Deco { rect: [x0, y, w, h], color, radius: 0.0 }, None, 0));
            }
        }
    }

    /// Rounded background fills and rings for `highlights` in device px.
    pub(crate) fn highlight_decorations(
        &self,
        layout: &Layout<Ink>,
        highlights: &[TextHighlight],
        len: usize,
        scale: f32,
        origin: [f32; 2],
        out: &mut Vec<PaintedDeco>,
    ) {
        if highlights.is_empty() {
            return;
        }
        let radius = 4.0 * scale;
        for h in highlights {
            let (a, b) = ((h.start as usize).min(len), (h.end as usize).min(len));
            if a >= b || (h.bg.a <= 0.0 && h.ring.is_none()) {
                continue;
            }
            let pad = h.pad * scale;
            let ring = h.ring.map(|(c, rw)| (c, rw * scale));
            let mut last: Option<(usize, usize)> = None;
            for (bb, line_idx) in range_boxes(layout, a, b, false) {
                let w = (bb.x1 - bb.x0) as f32;
                if w <= 0.0 {
                    continue;
                }
                let x0 = origin[0] + bb.x0 as f32;
                let (mut top, mut bot) = ((origin[1] + bb.y0 as f32).round(), (origin[1] + bb.y1 as f32).round());
                if let Some(l) = layout.get(line_idx) {
                    let base = origin[1] + l.metrics().baseline;
                    let (mut asc, mut desc) = (0.0f32, 0.0f32);
                    for run in l.runs() {
                        let r = run.text_range();
                        if r.start < b && a < r.end {
                            let fm = run.font_metrics();
                            (asc, desc) = (asc.max(fm.ascent), desc.max(fm.descent.abs()));
                        }
                    }
                    if asc > 0.0 || desc > 0.0 {
                        top = (base - asc - 1.0 * scale).round();
                        bot = (base + desc + 1.0 * scale).round();
                    }
                }
                let rect = [x0 - pad, top, w + 2.0 * pad, (bot - top).max(0.0)];
                let merge = last.filter(|&(li, _)| li == line_idx).is_some_and(|(_, k)| {
                    let (d, _) = out[k].paint();
                    (d.rect[0] + d.rect[2] - rect[0] - 2.0 * pad).abs() < 1.0
                });
                if merge {
                    let (d, _) = out[last.unwrap().1].paint();
                    if rect[3] > d.rect[3] {
                        (d.rect[1], d.rect[3]) = (rect[1], rect[3]);
                    }
                    d.rect[2] = rect[0] + rect[2] - d.rect[0];
                } else {
                    last = Some((line_idx, out.len()));
                    out.push(PaintedDeco::new(Deco { rect, color: h.bg, radius }, ring, (b as u32).saturating_sub(1)));
                }
            }
        }
    }
}
