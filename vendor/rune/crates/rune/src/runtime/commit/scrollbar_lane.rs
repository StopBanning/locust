//! Opt-in inline space for a vertical scrollbar. Measure at width zero first: content that
//! fits at the full width must not acquire a lane because it wrapped in a stale, narrower one.
use super::*;
use taffy::CoreStyle;

fn opts_in(n: &Node) -> bool {
    n.scroll_edges.scrollbar_lane > 0.0 && n.scroll.is_some() && n.scroll_axes == crate::el::ScrollAxes::Y
}

fn set(layout: &mut LayoutEngine, nodes: &[Node], i: usize, width: f32) {
    let n = &nodes[i];
    let mut style = layout.style(n.taffy).clone();
    style.set_scrollbar_width(width);
    layout.set_style_and_mark_ancestors(
        n.taffy, style,
        std::iter::successors(n.parent, |&p| nodes[p].parent).map(|p| nodes[p].taffy),
    );
}

pub(super) fn clear(layout: &mut LayoutEngine, nodes: &[Node]) -> bool {
    let mut any = false;
    for (i, n) in nodes.iter().enumerate().filter(|(_, n)| opts_in(n)) {
        any = true;
        if layout.style(n.taffy).scrollbar_width() != 0.0 {
            set(layout, nodes, i, 0.0);
        }
    }
    any
}

pub(super) fn reserve(layout: &mut LayoutEngine, nodes: &[Node]) -> bool {
    let mut changed = false;
    for n in nodes {
        let Some(i) = n.parent else { continue };
        let parent = &nodes[i];
        if !opts_in(parent) || layout.style(parent.taffy).scrollbar_width() != 0.0 {
            continue;
        }
        let view = layout.box_layout(parent.taffy);
        let content = layout.box_layout(n.taffy);
        if content.y + content.h > view.h {
            set(layout, nodes, i, parent.scroll_edges.scrollbar_lane);
            changed = true;
        }
    }
    changed
}
