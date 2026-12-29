//! Native ```` ```mermaid ```` diagrams inside [`crate::Markdown`], backed by [`rune_mermaid`].
//!
//! Covers flowcharts (`graph`/`flowchart` in `TD`/`TB`/`BT`/`LR`/`RL` with subgraphs, all node
//! shapes including `@{ shape: … }`, link styles and `style`/`classDef`/`linkStyle` tints),
//! sequence diagrams (`sequenceDiagram` with semicolon-separated statements, participants and their v11 types, actors, `box`
//! groups, `rect` bands, activations, notes, frames, `create`/`destroy` and `autonumber`), state
//! diagrams (`stateDiagram`/`stateDiagram-v2` with `[*]`, composite states and `--` regions,
//! notes, `<<choice>>` and `<<fork>>`/`<<join>>`), class diagrams (`classDiagram`/`classDiagram-v2` with fields,
//! methods, stereotypes, namespaces and UML relations), entity-relationship diagrams
//! (`erDiagram` with attribute tables and crow's-foot cardinalities), gantt charts (`gantt` with
//! sections, durations, `after`/`until` links and `excludes`), pie charts (`pie`, with
//! `showData`), mindmaps (`mindmap`), timelines (`timeline`), user journeys (`journey`), git
//! graphs (`gitGraph` with branches, merges, cherry-picks, tags and commit types), quadrant
//! charts (`quadrantChart`), XY charts (`xychart-beta` bars and lines, upright or horizontal),
//! sankey diagrams (`sankey-beta`), block diagrams (`block-beta` with columns, spans, groups and
//! block arrows), requirement diagrams (`requirementDiagram`) and C4 diagrams (`C4Context`,
//! `C4Container`, `C4Component`, `C4Dynamic` and `C4Deployment`). Lines that don't read are
//! skipped and the rest draws; an unknown diagram type, or a source where nothing reads, returns
//! `None`, and [`crate::Markdown`] falls back to the code block.

use std::{cell::RefCell, collections::VecDeque};

use rune::{Color, El};

use crate::markdown::{DiagramPaint, MarkdownStyle};

pub use rune_mermaid::{DiagramStyle, Hover, may_draw, supported, unreadable_reason};

/// `src` drawn as a diagram card with `style`'s diagram colours, or `None` when it is outside
/// the supported subset.
pub fn render(src: &str, style: &MarkdownStyle) -> Option<El> {
    diagram(src, &style.diagram, false, false)
}

/// `streaming`: the reply is still arriving, so what's new since the last build comes in on its
/// own; `open`: `src` is the complete lines of a fence still arriving, so the diagram only grows
/// ([`rune_mermaid::render_streaming`]) until the fence closes and it settles
/// ([`rune_mermaid::render_streamed`]).
pub(crate) fn diagram(src: &str, paint: &DiagramPaint, streaming: bool, open: bool) -> Option<El> {
    let style = style(paint);
    let hover = match (paint.hover.a > 0.0, paint.hover_neighbours) {
        (false, _) => Hover::Off,
        (true, false) => Hover::Edges,
        (true, true) => Hover::Neighbours,
    };
    // A drawing says nothing to a screen reader: it reads the diagram's kind, then its source.
    let figure = |card: El| card.role("figure").label(kind(src)).description(src.trim());
    if !streaming {
        // A finished diagram the window drew last frame is mounted again as it was. The 64 kept below are a store across
        // replies; on their own, a reply with more diagrams than that lost each one just before it was drawn again.
        let look = rune::memo::digest(&(src, &style, hover, paint.hover, rune::text::font_epoch()));
        if !draws(look, || kept_closed(src, &style, hover, paint.hover).is_some()) {
            return None;
        }
        return Some(rune::memo::cached(look, || kept_closed(src, &style, hover, paint.hover).map(figure).unwrap_or_else(rune::el)));
    }
    let card = if open {
        rune_mermaid::render_streaming(src, &style, hover, paint.hover)
    } else {
        rune_mermaid::render_streamed(src, &style, hover, paint.hover)
    }?;
    Some(figure(card))
}

/// Whether the finished diagram `look` names draws, asking `draw` the first time. A diagram that doesn't draw leaves its
/// fence as code, so the answer is known before a kept drawing is mounted in its place.
fn draws(look: (u64, u64), draw: impl FnOnce() -> bool) -> bool {
    if let Some(known) = DRAWS.with_borrow(|d| d.get(&look).copied()) {
        return known;
    }
    let drawn = draw();
    DRAWS.with_borrow_mut(|d| {
        if d.len() >= KNOWN_DRAWS {
            d.clear();
        }
        d.insert(look, drawn);
    });
    drawn
}

/// How many finished diagrams [`draws`] remembers the answer for, a few bytes each.
const KNOWN_DRAWS: usize = 4096;

// Electron's diagrams.ts:13–34 keeps the latest 64 drawings. Here the result is a Rune element tree,
// not an SVG, and it depends on the drawing style and the fonts used to measure its labels. Keep just the
// still artwork: the enclosing reply's tab, source text, accessibility description and motion belong to its view.
const KEPT_CLOSED: usize = 64;

struct HeldDiagram {
    source: String,
    style: DiagramStyle,
    hover: Hover,
    glow: Color,
    font_epoch: u64,
    card: Option<El>,
}

#[derive(Default)]
struct ClosedDiagrams {
    drawn: VecDeque<HeldDiagram>,
    #[cfg(feature = "test-mermaid-cache")]
    builds: usize,
}

thread_local! {
    static CLOSED: RefCell<ClosedDiagrams> = RefCell::new(ClosedDiagrams::default());
    static DRAWS: RefCell<std::collections::HashMap<(u64, u64), bool>> = RefCell::new(std::collections::HashMap::new());
}

fn kept_closed(source: &str, style: &DiagramStyle, hover: Hover, glow: Color) -> Option<El> {
    let font_epoch = rune::text::font_epoch();
    if let Some(card) = CLOSED.with_borrow_mut(|cache| {
        let at = cache.drawn.iter().position(|held| {
            held.source == source && held.style == *style && held.hover == hover
                && held.glow == glow && held.font_epoch == font_epoch
        })?;
        let held = cache.drawn.remove(at)?;
        let card = held.card.clone();
        cache.drawn.push_back(held);
        Some(card)
    }) {
        return card;
    }

    let card = rune_mermaid::render_with_hover(source, style, hover, glow);
    CLOSED.with_borrow_mut(|cache| {
        if cache.drawn.len() >= KEPT_CLOSED {
            cache.drawn.pop_front();
        }
        cache.drawn.push_back(HeldDiagram { source: source.to_owned(), style: *style, hover, glow, font_epoch, card: card.clone() });
        #[cfg(feature = "test-mermaid-cache")]
        {
            cache.builds += 1;
        }
    });
    card
}

#[cfg(feature = "test-mermaid-cache")]
#[doc(hidden)]
pub fn closed_diagram_cache_builds() -> usize {
    CLOSED.with_borrow(|cache| cache.builds)
}

/// What a diagram's first word says it is, as a reader names it.
fn kind(src: &str) -> &'static str {
    let first = src.split_whitespace().find(|w| !w.starts_with("%%")).unwrap_or("");
    match first.trim_end_matches("-beta").trim_end_matches("-v2") {
        "graph" | "flowchart" => "Flowchart",
        "sequenceDiagram" => "Sequence diagram",
        "stateDiagram" => "State diagram",
        "classDiagram" => "Class diagram",
        "erDiagram" => "Entity relationship diagram",
        "gantt" => "Gantt chart",
        "pie" => "Pie chart",
        "mindmap" => "Mind map",
        "timeline" => "Timeline",
        "journey" => "User journey",
        "gitGraph" => "Git graph",
        "quadrantChart" => "Quadrant chart",
        "xychart" => "XY chart",
        "sankey" => "Sankey diagram",
        "block" => "Block diagram",
        "requirementDiagram" => "Requirement diagram",
        c if c.starts_with("C4") => "C4 diagram",
        _ => "Diagram",
    }
}

/// `paint` as `rune_mermaid`'s style.
fn style(paint: &DiagramPaint) -> DiagramStyle {
    let mut s = DiagramStyle::neutral(false).min_scale(paint.min_scale);
    s.text = paint.text;
    s.muted = paint.muted;
    s.surface = paint.surface;
    s.surface_border = paint.surface_border;
    s.node_fill = paint.node_fill;
    s.node_border = paint.node_border;
    s.line = paint.line;
    s.cluster_fill = paint.cluster_fill;
    s.note_fill = paint.note_fill;
    s.note_border = paint.note_border;
    s.font = paint.font;
    s.max_width = paint.max_width;
    s
}
