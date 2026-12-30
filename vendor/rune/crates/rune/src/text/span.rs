//! What an app styles a text element's byte ranges with: spans, links, highlights and pills.

use std::collections::BinaryHeap;

use super::*;

/// Brush carried through Parley: 0 is the element's own colour, n is `spans[n - 1]`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ink(pub u16);

/// A styled byte range of a text element (markdown inline code, bold, links).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Span {
    pub start: u32,
    pub end: u32,
    pub weight: Option<f32>,
    pub mono: bool,
    pub size: Option<f32>,
    pub color: Option<Color>,
    /// Rounded background behind the span's runs (inline code), padded by `bg_pad` points.
    pub bg: Option<Color>,
    pub bg_pad: f32,
    /// If set, paint around the run's font ascent/descent with this vertical padding,
    /// rather than the default cap-height decoration. Does not change text layout.
    pub bg_font_box_pad: Option<f32>,
    /// Inline background radius. When set, horizontal padding is reserved in layout at
    /// the two ends of the range, instead of overpainting its neighbours.
    pub bg_inline_radius: Option<f32>,
    pub underline: Option<Color>,
    /// The family's italic face, or a synthetic oblique when it has none.
    pub italic: bool,
    /// Extra horizontal tracking (points per character) without changing the font or line metrics.
    pub tracking: Option<f32>,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Span {
        Span { start: start as u32, end: end as u32, ..Default::default() }
    }

    pub fn weight(mut self, weight: f32) -> Span {
        self.weight = Some(weight);
        self
    }

    /// Weight 600.
    pub fn bold(mut self) -> Span {
        self.weight = Some(600.0);
        self
    }

    pub fn italic(mut self) -> Span {
        self.italic = true;
        self
    }

    pub fn mono(mut self) -> Span {
        self.mono = true;
        self
    }

    pub fn size(mut self, size: f32) -> Span {
        self.size = Some(size);
        self
    }

    pub fn tracking(mut self, points: f32) -> Span {
        self.tracking = points.is_finite().then_some(points);
        self
    }

    pub fn color(mut self, color: Color) -> Span {
        self.color = Some(color);
        self
    }

    /// A rounded `color` background padded by `pad` points, as inline code draws.
    pub fn bg(mut self, color: Color, pad: f32) -> Span {
        self.bg = Some(color);
        self.bg_pad = pad;
        self
    }

    /// Paint the span background around its font box with this vertical padding.
    pub fn bg_font_box(mut self, pad: f32) -> Span {
        self.bg_font_box_pad = pad.is_finite().then_some(pad.max(0.0));
        self
    }

    /// A breakable inline decoration, not an atomic pill. Keep the authored bytes and
    /// the paragraph's line height; reserve horizontal padding only at the span edges.
    pub fn inline_bg(mut self, color: Color, pad: f32, radius: f32) -> Span {
        if pad.is_finite() && radius.is_finite() {
            self = self.bg(color, pad.max(0.0)).bg_font_box(0.0);
            self.bg_inline_radius = Some(radius.max(0.0));
        }
        self
    }

    pub fn underline(mut self, color: Color) -> Span {
        self.underline = Some(color);
        self
    }
}

/// An atomic pill drawn as a chip: byte range `start..end` of the content, and its leading icon.
/// A `bare` one is an [`InlineIcon`](crate::InlineIcon): no chip, only the icon before the
/// word it keeps to its line.
#[derive(Clone, Debug)]
pub(crate) struct PillChip {
    pub start: u32,
    pub end: u32,
    pub icon: Option<&'static Icon>,
    pub bg: Option<Color>,
    pub fg: Option<Color>,
    pub bare: Option<Box<BareIcon>>,
    pub status: Option<crate::InlineStatusStyle>,
}

/// An inline icon's room and look in points (see [`InlineIcon`](crate::InlineIcon)).
#[derive(Clone, Debug)]
pub(crate) struct BareIcon {
    pub size: f32,
    pub gap: f32,
    pub radius: f32,
    pub image: Option<crate::Pixels>,
}

/// A pill chip's horizontal geometry in points for text of `size` points: the room before its
/// label (outer margin, padding, then any icon and its gap) and after it (padding, margin).
pub(crate) struct PillMetrics {
    pub margin: f32,
    pub pad: f32,
    pub icon: f32,
    pub icon_gap: f32,
}

impl PillMetrics {
    pub fn new(size: f32) -> Self {
        Self { margin: (size * 0.12).max(1.5), pad: (size * 0.36).max(3.0), icon: (size * 0.95).round(), icon_gap: (size * 0.22).max(2.0) }
    }

    /// Room before the label, inside the chip and out.
    pub fn lead(&self, icon: bool) -> f32 {
        self.margin + self.pad + if icon { self.icon + self.icon_gap } else { 0.0 }
    }

    pub fn trail(&self) -> f32 {
        self.pad + self.margin
    }
}

/// Tags the inline boxes around pill labels: the rest of the id is the pill's index shifted
/// left once, with the low bit set on the box after the label.
pub(super) const PILL_BOX: u64 = 1 << 62;
pub(super) const SPAN_EDGE_BOX: u64 = 1 << 61;
/// One inline box at the tail, with no text range of its own.
pub(super) const TAIL_RULE_BOX: u64 = 1 << 60;

/// Flattens overlapping [`Span`]s into non-overlapping elementary intervals so that Parley's
/// single `Brush(Ink)` index per glyph run carries the combined colour, background, underline,
/// weight, italic, and monospace attributes of all overlapping spans. Code takes no slant from the words around it.
#[doc(hidden)]
pub fn flatten_spans(spans: &[Span]) -> Vec<Span> {
    if spans.len() <= 1
        || spans
            .windows(2)
            .all(|w| w[0].start < w[0].end && w[0].end <= w[1].start)
    {
        return spans.iter().filter(|s| s.start < s.end).cloned().collect();
    }
    let live: Vec<usize> = (0..spans.len()).filter(|&i| spans[i].start < spans[i].end).collect();
    let mut bounds: Vec<u32> = live.iter().flat_map(|&i| [spans[i].start, spans[i].end]).collect();
    bounds.sort_unstable();
    bounds.dedup();
    let mut by_start = live.clone();
    by_start.sort_by_key(|&i| spans[i].start);
    let mut by_end = live;
    by_end.sort_by_key(|&i| spans[i].end);
    // Sweep the elementary intervals. Later spans win, so each attribute comes from the latest
    // covering span that sets it: a heap of span indices per attribute, its ended spans dropped
    // as they reach the top. Mono and italic only count. Every span goes in and out once, so
    // spans that all cover each other cost no more than spans side by side.
    let (mut weight, mut size, mut color, mut bg, mut underline) =
        (BinaryHeap::new(), BinaryHeap::new(), BinaryHeap::new(), BinaryHeap::new(), BinaryHeap::new());
    let (mut covering, mut mono, mut italic) = (0usize, 0usize, 0usize);
    let (mut next_start, mut next_end) = (0, 0);
    let mut out: Vec<Span> = Vec::with_capacity(bounds.len());
    for w in bounds.windows(2) {
        let (a, b) = (w[0], w[1]);
        step(1);
        while let Some(s) = by_end.get(next_end).map(|&i| &spans[i]).filter(|s| s.end <= a) {
            covering -= 1;
            mono -= s.mono as usize;
            italic -= s.italic as usize;
            next_end += 1;
            step(1);
        }
        while let Some(&i) = by_start.get(next_start).filter(|&&i| spans[i].start <= a) {
            let s = &spans[i];
            covering += 1;
            mono += s.mono as usize;
            italic += s.italic as usize;
            for (set, heap) in [
                (s.weight.is_some(), &mut weight),
                (s.size.is_some(), &mut size),
                (s.color.is_some(), &mut color),
                (s.bg.is_some(), &mut bg),
                (s.underline.is_some(), &mut underline),
            ] {
                if set {
                    heap.push(i);
                    step(1);
                }
            }
            next_start += 1;
            step(1);
        }
        let latest = |heap: &mut BinaryHeap<usize>| {
            while let Some(&i) = heap.peek() {
                if spans[i].end > a {
                    return Some(&spans[i]);
                }
                heap.pop();
                step(1);
            }
            None
        };
        let mut merged = (covering > 0).then(|| Span::new(a as usize, b as usize));
        if let Some(m) = merged.as_mut() {
            m.weight = latest(&mut weight).and_then(|s| s.weight);
            m.mono = mono > 0;
            m.size = latest(&mut size).and_then(|s| s.size);
            m.color = latest(&mut color).and_then(|s| s.color);
            if let Some(s) = latest(&mut bg) {
                m.bg = s.bg;
                m.bg_pad = s.bg_pad;
                m.bg_font_box_pad = s.bg_font_box_pad;
                m.bg_inline_radius = s.bg_inline_radius;
            }
            m.underline = latest(&mut underline).and_then(|s| s.underline);
            m.italic = italic > 0;
        }
        // Locust patch: code inside slanted words stays upright, as Electron's does. The code faces have no italic of
        // their own, and leaning the upright one runs a slash into the edge of its chip.
        if let Some(m) = merged.as_mut().filter(|m| m.mono) { m.italic = false; }
        if let Some(m) = merged {
            if let Some(last) = out.last_mut()
                && last.end == m.start
                && last.weight == m.weight
                && last.mono == m.mono
                && last.size == m.size
                && last.color == m.color
                && last.bg == m.bg
                && last.bg_pad == m.bg_pad
                && last.bg_font_box_pad == m.bg_font_box_pad
                && last.bg_inline_radius == m.bg_inline_radius
                && last.underline == m.underline
                && last.italic == m.italic
            {
                last.end = m.end;
            } else {
                out.push(m);
            }
        }
    }
    out
}

/// A pressable byte range of a text element: a link, an @mention, a file chip. Attach with
/// [`El::link`](crate::El::link) and handle with [`El::on_link`](crate::El::on_link). Its resting
/// look is whatever [`Span`]s cover it; [`LinkPaint`]s add the hover, pressed and focus looks.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub(crate) start: u32,
    pub(crate) end: u32,
    pub(crate) id: String,
    pub(crate) role: &'static str,
    pub(crate) label: Option<String>,
    pub(crate) hover: LinkPaint,
    pub(crate) pressed: Option<LinkPaint>,
    pub(crate) focused: Option<LinkPaint>,
    pub(crate) help: Option<String>,
}

impl Link {
    /// Bytes `range` of the text, reported to `on_link` as `id`. Its role is "link".
    pub fn new(range: std::ops::Range<usize>, id: impl Into<String>) -> Link {
        Link {
            start: range.start as u32,
            end: range.end as u32,
            id: id.into(),
            role: "link",
            label: None,
            hover: LinkPaint::default(),
            pressed: None,
            focused: None,
            help: None,
        }
    }
    /// Accessibility role, such as "button" for a file chip.
    pub fn role(mut self, role: &'static str) -> Self {
        self.role = role;
        self
    }
    /// Accessible name; the range's text by default.
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// The look while the pointer is over it.
    pub fn hover(mut self, paint: LinkPaint) -> Self {
        self.hover = paint;
        self
    }
    /// The look while it is held down; the hover look by default.
    pub fn pressed(mut self, paint: LinkPaint) -> Self {
        self.pressed = Some(paint);
        self
    }
    /// The look while it has keyboard focus; the hover look by default, or an underline in
    /// its text colour when that is empty.
    pub fn focused(mut self, paint: LinkPaint) -> Self {
        self.focused = Some(paint);
        self
    }
    /// A tooltip for this link alone, as [`El::help`](crate::El::help) is for an element:
    /// shown after the hover delay while the pointer rests on the link's glyphs, and hidden
    /// by a press, scroll, key or the pointer leaving them. An empty string sets none.
    pub fn help(mut self, text: impl Into<String>) -> Self {
        let text = text.into();
        self.help = (!text.is_empty()).then_some(text);
        self
    }
}

/// A link's look in one state, painted over its resting span style without reshaping. Unset
/// parts keep the span's own.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LinkPaint {
    pub(crate) color: Option<Color>,
    pub(crate) bg: Option<Color>,
    pub(crate) ring: Option<(Color, f32)>,
    pub(crate) underline: Option<Color>,
}

impl LinkPaint {
    pub fn new() -> LinkPaint {
        LinkPaint::default()
    }
    /// Glyph colour.
    pub fn color(mut self, c: Color) -> Self {
        self.color = Some(c);
        self
    }
    /// A rounded background behind each line of the range.
    pub fn bg(mut self, c: Color) -> Self {
        self.bg = Some(c);
        self
    }
    /// An inset `c` border ring `width` points wide inside the rounded background on each line.
    pub fn ring(mut self, c: Color, width: f32) -> Self {
        self.ring = (width > 0.0 && width.is_finite()).then_some((c, width));
        self
    }
    pub fn underline(mut self, c: Color) -> Self {
        self.underline = Some(c);
        self
    }
    pub(crate) fn is_empty(&self) -> bool {
        self.color.is_none() && self.bg.is_none() && self.ring.is_none() && self.underline.is_none()
    }
}

/// A paint-only highlight over `start..end` UTF-8 bytes of a [`text`](crate::text) element.
///
/// Drawn from the shaped layout's glyph boxes without splitting runs, so adding, moving or
/// clearing highlights never reshapes text or shifts line breaks.
#[derive(Clone, Debug, PartialEq)]
pub struct TextHighlight {
    pub(crate) start: u32,
    pub(crate) end: u32,
    pub(crate) bg: Color,
    pub(crate) fg: Option<Color>,
    pub(crate) ring: Option<(Color, f32)>,
    pub(crate) pad: f32,
    pub(crate) key: Option<String>,
}

impl TextHighlight {
    /// Bytes `range` of the text, painted with a rounded `bg` fill behind each line's glyphs.
    pub fn new(range: std::ops::Range<usize>, bg: Color) -> TextHighlight {
        TextHighlight {
            start: range.start.min(u32::MAX as usize) as u32,
            end: range.end.min(u32::MAX as usize) as u32,
            bg,
            fg: None,
            ring: None,
            pad: 1.5,
            key: None,
        }
    }
    /// Glyph colour over the highlighted range.
    pub fn color(mut self, c: Color) -> Self {
        self.fg = Some(c);
        self
    }
    /// Inset `c` border ring `width` points wide inside the rounded background on each line.
    pub fn ring(mut self, c: Color, width: f32) -> Self {
        self.ring = (width > 0.0 && width.is_finite()).then_some((c, width));
        self
    }
    /// Horizontal padding around each line's background, in points (`1.5` by default).
    pub fn pad(mut self, pad: f32) -> Self {
        self.pad = pad;
        self
    }
    /// Optional key for [`Tx::scroll_into_view`](crate::Tx::scroll_into_view),
    /// [`Cx::layout`](crate::Cx::layout) and [`Runtime::find`](crate::Runtime::find).
    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }
    /// The UTF-8 byte range of this highlight.
    pub fn range(&self) -> std::ops::Range<usize> {
        self.start as usize..self.end as usize
    }
    /// Returns this highlight with its UTF-8 byte range replaced by `range`.
    pub fn with_range(mut self, range: std::ops::Range<usize>) -> Self {
        self.start = range.start.min(u32::MAX as usize) as u32;
        self.end = range.end.min(u32::MAX as usize) as u32;
        self
    }
}
