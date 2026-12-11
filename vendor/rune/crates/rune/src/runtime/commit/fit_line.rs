//! Fitting opt-in plain labels in their allocated width, without scheduling another frame.
use super::*;

fn dirty(taffy: &mut LayoutEngine, nodes: &[Node], i: usize) {
    // A shrink-to-fit row can already have an empty cache while its enclosing
    // column still retains the earlier intrinsic width. Invalidate the entire
    // path, rather than stopping at the first empty cache on it.
    for p in std::iter::successors(Some(i), |&p| nodes[p].parent) {
        taffy.mark_dirty_and_ancestors(nodes[p].taffy, std::iter::empty());
    }
}

/// A resize starts the same measurement as a fresh view, even from a retained shorter form.
pub(super) fn restore_primary(taffy: &mut LayoutEngine, nodes: &mut [Node]) {
    for i in 0..nodes.len() {
        let Some(t) = nodes[i].text.as_ref() else { continue };
        let Some(fit) = t.fit_line.as_ref() else { continue };
        if fit.primary != t.content {
            let primary = fit.primary.clone();
            nodes[i].text.as_mut().unwrap().replace_content(primary);
        }
        // A fresh view starts with the authored sentence, but its retained
        // Taffy slot can still remember the previous commit's shorter form.
        dirty(taffy, nodes, i);
    }
}

/// Run after layout has reserved fixed siblings and padding. A selected string's own
/// intrinsic width participates in the final reflow, not the width of the full sentence.
pub(super) fn choose(taffy: &mut LayoutEngine, nodes: &mut [Node], text: &mut TextSystem, scale: f32) -> bool {
    let mut changed = false;
    for i in 0..nodes.len() {
        let n = &mut nodes[i];
        let Some(t) = n.text.as_ref() else { continue };
        let Some(fit) = t.fit_line.as_deref() else { continue };
        let available = (taffy.box_layout(n.taffy).w - n.inset[0] - n.inset[2]).max(0.0) * scale;
        // ActivityCard allows one CSS pixel of measurement slop (ActivityCard.tsx:325).
        let measure = |text: &mut TextSystem, words: &str| {
            text.layout_keyed(None, words, &[], &[], &[], t.style, scale, None,
                parley::Alignment::Start, false, false, true).full_width()
        };
        let mut selected = fit.primary.as_str();
        if !fit.shorter.is_empty() && measure(text, selected) > available + scale {
            for shorter in &fit.shorter {
                selected = shorter;
                if measure(text, selected) <= available + scale { break; }
            }
        }
        let help = fit.whole_title.as_ref().map(|title| (title != selected).then(|| title.clone()));
        let replacement = (selected != t.content).then(|| selected.to_owned());
        if let Some(help) = help {
            n.cold_mut().help = help;
            n.cold_mut().help_cut = false;
        }
        if let Some(replacement) = replacement {
            n.text.as_mut().unwrap().replace_content(replacement);
            dirty(taffy, nodes, i);
            changed = true;
        }
    }
    changed
}
