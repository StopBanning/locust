//! Settings-only controls, ported from the pinned Electron shell.css.
use super::*;
use crate::look::controls::Look;
use rune::TextStyle;

pub(crate) fn setting_lede(l: &Look, key: &str, words: impl Into<String>) -> El {
    // shell.css:25730–25736: a 58ch measure and explicitly quieter secondary ink.
    let style = TextStyle { size: 12.0, line_height: 12.0 * 1.42, ..l.ty.body };
    let max = 58.0 * rune::text::advance("0", style);
    let words = text(words.into()).font(style).max_w(max).color(l.c("text-secondary")).wrap();
    if key.is_empty() { words } else { words.key(key.to_owned()) }
}

pub(crate) fn note(l: &Look, words: impl Into<String>) -> El {
    setting_lede(l, "", words)
}

pub(crate) fn line_words(l: &Look, heading: &str, lede: &str) -> El {
    col().gap(1.0).grow(1.0).shrink().min_w(0.0)
        .child(text(heading.to_owned()).role("heading").level(2).font(TextStyle {
            size: 13.0, weight: 500.0, tracking: 0.0, line_height: 13.0 * 1.55, ..l.ty.body
        }).color(l.c("text-primary")).wrap())
        .child(note(l, lede))
}

pub(crate) fn setting_row(key: &str, words: El, control: El) -> El {
    // shell.css:25747–25755: the horizontal line and its minimum.
    row().key(key.to_owned()).w_full().min_h(24.0).gap(24.0).center_y().child(words).child(control)
}

pub(crate) fn settings_box(l: &Look, key: &str, content: El) -> El {
    // shell.css:25606–25623. The inset edge does not take space in the line.
    col().key(key.to_owned()).w_full().max_w(680.0).px(16.0).py(14.0).radius(12.0)
        .fill(l.c("text-primary").alpha(0.035)).box_shadow(rune::Shadow {
            spread: 0.5, color: l.c("text-primary").alpha(0.07), inset: true, ..Default::default()
        }).child(content)
}

/// The chrome of a line joined to the next Settings section (shell.css:25628–25645).
/// In the middle it starts with the inset rule, and only the first row has top corners.
pub(crate) fn joined_box(l: &Look, key: &str, first: bool, top_pad: f32, content: El) -> El {
    let edge = l.c("text-primary").alpha(0.07);
    let side = |x| rune::Shadow { x: x, color: edge, inset: true, ..Default::default() };
    let mut view = col().key(key.to_owned()).w_full().max_w(680.0).px(16.0).pt(top_pad).pb(14.0)
        .corners(if first { [12.0, 12.0, 0.0, 0.0] } else { [0.0; 4] })
        .fill(l.c("text-primary").alpha(0.035)).box_shadow(side(0.5)).box_shadow(side(-0.5));
    if first {
        view = view.box_shadow(rune::Shadow { y: 0.5, color: edge, inset: true, ..Default::default() });
    } else {
        // CSS's 1px rule is paint, not a point of layout height.
        view = view.child(el().pin(Some(16.0), Some(0.0), Some(16.0), None).h(1.0).fill(l.c("text-primary").alpha(0.08)));
    }
    view.child(content)
}

pub(crate) fn segmented(l: &Look, key: &str, label: &str, choices: impl IntoIterator<Item = El>) -> El {
    // shell.css:3608–3618. A track, not three separately boxed buttons.
    row().key(key.to_owned()).role("radiogroup").label(label.to_owned()).center_y()
        .gap(2.0).padding(2.0).radius(9.0).clip_rounded(9.0).fill(l.c("segment-track"))
        .box_shadow(rune::Shadow { spread: 1.0, inset: true, color: l.c("border-hairline"), ..Default::default() })
        .children(choices)
}

pub(crate) fn segmented_choice(l: &Look, key: &str, words: &str, checked: bool) -> El {
    // shell.css:3624–3649, taking font size and side padding from .lc-button and tokens.css.
    let label = TextStyle { weight: 500.0, line_height: l.ty.body.size * 1.55, ..l.ty.body };
    let colour = if checked { "text-primary" } else { "text-muted" };
    let mut choice = row().key(key.to_owned()).role("radio").label(words.to_owned()).checked(checked)
        .focusable(true).focus_ring(1.0, 0.0, l.c("focus-ring")).min_w(34.0).h(24.0).px(l.t.px("space-5"))
        .center().radius(7.0).hover_group()
        .child(text(words.to_owned()).font(label).color(l.c(colour))
            .group_color(l.c(if checked { "text-primary" } else { "text-secondary" })));
    if checked {
        choice = choice.fill(l.c("segment-thumb"));
        for shadow in l.t.shadows("segment-thumb-shadow") {
            choice = choice.box_shadow(shadow);
        }
    } else {
        choice = choice.hover(l.c("hover-surface"));
    }
    choice
}
