//! What a reply draws in a frame with its code a tab away: a whole page (ReplyPage.tsx) and a diagram
//! (ReplyDiagram.tsx), which share one frame, bar, tabs and code in shell.css:23129-23228.
use super::*;
use crate::look::controls::Look;

/// The bar's words: `--lc-text-description` on the body's own line.
pub(super) fn words(l: &Look) -> rune::TextStyle {
    let size = l.t.px("text-description");
    rune::TextStyle { size, ..l.ty.body }.lh(size * type_::LEADING)
}

/// `.lc-replypage`: 10 above and below, the card's line and corners on the raised ground.
pub(super) fn frame(l: &Look, key: String) -> El {
    col().key(key).w_full().my(10.0)
        .radius(l.t.px("radius-card")).fill(l.c("bg-raised"))
        .border(1.0, l.c("border-card")).border_layout()
        .clip_rounded(l.t.px("radius-card"))
        .role("figure")
}

/// `.lc-replypage__bar`: 6 8 6 6, 10 between, a line under it.
pub(super) fn bar(l: &Look, key: String) -> El {
    row().key(key).w_full().center_y().gap(10.0)
        .pt(6.0).pr(8.0).pb(6.0).pl(6.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-card")).border_layout()
}

/// `.lc-replypage__tabs`: the track its two tabs stand in.
pub(super) fn track(l: &Look, key: String, label: &str) -> El {
    row().key(key).gap(2.0).padding(2.0)
        .radius(crate::look::shape::REPLY_DIAGRAM_TAB_TRACK).fill(l.c("bg-field"))
        .role("tablist").label(label)
}

/// `.lc-replypage__tab` and `.lc-replypage__action`: 3 and 10 around the word, lit under the pointer.
fn press(l: &Look, key: String, name: &'static str, on: bool, act: impl Fn(&mut State, &mut Tx) + Clone + 'static) -> El {
    row().key(key).label(name).focusable(true)
        .focus_ring(2.0, 1.0, l.c("text-secondary"))
        .cursor(rune::Cursor::Pointer).hover_group()
        .px(10.0).py(3.0)
        .radius(crate::look::shape::REPLY_ACTIONS_REPLY_MARKDOWN_DIAGRAM_MODE_TAB)
        .fill(if on { l.c("bg-control") } else { Color::TRANSPARENT })
        .child(text(name).font(words(l)).color(l.c(if on { "text-primary" } else { "text-secondary" })).group_color(l.c("text-primary")))
        .on_press_tx(act.clone())
        .on_key(crate::sidebar::enter_on_conversation_button(act))
}

pub(super) fn tab(l: &Look, key: String, name: &'static str, on: bool, act: impl Fn(&mut State, &mut Tx) + Clone + 'static) -> El {
    press(l, key, name, on, act).role("tab").focus_selected(on)
}

pub(super) fn action(l: &Look, key: String, name: &'static str, act: impl Fn(&mut State, &mut Tx) + Clone + 'static) -> El {
    press(l, key, name, false, act).role("button")
}

/// `.lc-replypage__code`: the source as `.lc-code` draws it, without the card this frame already is, 480 at most.
pub(super) fn code(l: &Look, key: String, source: &str, language: Option<&str>, p: &Palette) -> El {
    let body = col().key(key).w_full().fill(l.c("diff-surface")).child(
        col().key("scroll").w_full().max_h(480.0).scroll_xy().child(
            // The badge stands over the top right corner; a long line ends before it.
            // shell.css:16266,16306–16308: the 96pt code reserve is in
            // addition to the pre's own 12pt padding, not instead of it.
            col().px(12.0).py(10.0).pr(12.0 + if language.is_some() { 96.0 } else { 0.0 }).child(
                text(source.to_owned()).font(type_::REPLY_CODE).color(p.secondary).selectable(true).no_wrap(),
            ),
        ),
    );
    body.children(language.map(|language| {
        col().pin(None, Some(6.0), Some(8.0), None).px(6.0).py(1.0)
            .radius(crate::look::shape::CODE_LANGUAGE_CHIP_CORNER)
            .fill(l.c("bg-raised-2")).border(1.0, l.c("border-hairline")).border_layout()
            .child(text(language.to_uppercase()).font(type_::REPLY_CODE_BADGE).color(p.muted))
    }))
}
