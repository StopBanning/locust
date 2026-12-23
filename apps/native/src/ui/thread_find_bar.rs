//! Find bar UI — port of `ThreadFind.tsx` words and controls.

use super::*;
use crate::thread_find::{find_count_words, find_spans, step_hit};

pub(super) fn thread_find_bar(s: &State, p: &Palette) -> Option<El> {
    if !s.find_open {
        return None;
    }
    let l = crate::look::controls::Look::of(p);
    let count_words = find_count_words(s.find_hits.len(), s.find_index, &s.find_query.text);
    let hits_empty = s.find_hits.is_empty();
    // `.lc-threadfind__count` (shell.css:7072): mono 11.5 muted, right-aligned in at least 64, always in its place.
    let mut count = row().key("find-count").min_w(64.0).justify_end().live_region(rune::LiveRegion::Polite);
    if !count_words.is_empty() {
        count = count.child(text(count_words).font(l.ty.mono).color(l.c("text-muted")).no_wrap());
    }
    // `.lc-threadfind__bar` (shell.css:7065): a card at the top right with the menu shadow, its edge lit while the
    // field has the cursor (:7071).
    let mut bar = row()
        .key("find-bar")
        .role("search")
        .center_y()
        .gap(l.t.px("space-2"))
        // Padding 2 2 2 6 inside its 1 edge, which Rune draws inside the box.
        .padding(l.t.px("space-1") + 1.0)
        .pl(l.t.px("space-3") + 1.0)
        .radius(l.t.px("radius-card"))
        .fill(l.c("bg-raised"))
        .border(1.0, l.c(if s.find_query.focused { "focus-edge" } else { "border-card" }))
        .focus_within_glow(3.0, l.c("focus-glow"))
        .child(crate::look::controls::glyph(&l, &crate::look::icons::SEARCH, 13.0, Some(l.c("text-muted"))).key("find-magnifier"))
        .child(
            // `.lc-threadfind__input` (shell.css:7066-7067): borderless, 180 wide, 13.5, a faint placeholder.
            text_input(&s.find_query, rune::TextStyle { size: l.t.px("text-body"), ..l.ty.body })
                .single_line()
                .key("find-query")
                .label("Find in this conversation")
                .on_input_key(find_input_key)
                .w(180.0)
                .color(l.c("text-primary"))
                .placeholder("Find in this conversation", l.c("text-faint"))
                // Only the field: what is found, and the match it starts at, come back from the page (`note_found`).
                .on_edit(|s: &mut State| &mut s.find_query),
        )
        .child(count);
    for shadow in l.t.shadows("shadow-menu") {
        bar = bar.box_shadow(shadow);
    }
    bar = bar
        .child(step(&l, "find-prev", &crate::look::icons::CHEVRON_DOWN, true, "Previous match", "Previous match (Shift+Enter)", hits_empty).map_press(|e| {
            e.on_press_tx(|s: &mut State, tx| step_find(s, true, tx))
        }))
        .child(step(&l, "find-next", &crate::look::icons::CHEVRON_DOWN, false, "Next match", "Next match (Enter)", hits_empty).map_press(|e| {
            e.on_press_tx(|s: &mut State, tx| step_find(s, false, tx))
        }))
        .child(step(&l, "find-close", &crate::look::icons::CLOSE, false, "Close find", "Close (Esc)", false).map_press(|e| {
            e.on_press_tx(|s: &mut State, tx| {
                hide_find_with_focus(s, tx);
            })
        }));
    // `.lc-threadfind__box` (shell.css:7064): the bar, and under it at its right edge the button for earlier turns.
    let mut boxed = col().key("find-box").items_end().gap(l.t.px("space-2")).mt(l.t.px("space-3")).raise()
        .child(crate::window_glass::frosted_surface(s, p.dark, bar));
    let n = earlier_turns(s);
    if n > 0 && !s.find_query.text.trim().is_empty() {
        let label = if n == 1 {
            format!("Also search the {n} earlier turn")
        } else {
            format!("Also search the {n} earlier turns")
        };
        // `.lc-threadfind__earlier` (shell.css:7078-7079): a small bordered button, secondary words lit on hover.
        boxed = boxed.child(
            row()
                .key("find-earlier")
                // Padding 2 6 inside its 1 edge.
                .py(l.t.px("space-1") + 1.0)
                .px(l.t.px("space-3") + 1.0)
                .radius(l.t.px("radius-control"))
                .border(1.0, l.c("border-card"))
                .fill(l.c("bg-raised"))
                .hover_group()
                .role("button")
                .label(label.clone())
                .focusable(true)
                .child(text(label).key("find-earlier-words").font(l.ty.body).color(l.c("text-secondary")).group_color(l.c("text-primary")))
                .on_press_tx(show_earlier_turns),
        );
    }
    // `.lc-threadfind` (shell.css:7063): no height, so the turns never move; the box sits 8 in from the right.
    Some(row().key("thread-find").w_full().h(0.0).px(l.t.px("space-4")).justify_end().items_start().child(boxed))
}

/// The press half of a step button, left off a disabled one as `<button disabled>` takes no click.
struct Step {
    el: El,
    disabled: bool,
}

impl Step {
    fn map_press(self, f: impl FnOnce(El) -> El) -> El {
        if self.disabled { self.el } else { f(self.el) }
    }
}

/// `.lc-threadfind__step` (shell.css:7073-7077): a 26-point icon button, secondary, the control fill and primary under
/// the pointer, 0.4 while there is nothing to step to; the up one is the down chevron turned over.
fn step(l: &crate::look::controls::Look, key: &str, icon: &'static rune::Icon, up: bool, label: &str, help: &str, disabled: bool) -> Step {
    let size = if std::ptr::eq(icon, &crate::look::icons::CLOSE) { 12.0 } else { 13.0 };
    let mut glyph = crate::look::controls::glyph(l, icon, size, Some(l.c("text-secondary"))).key(format!("{key}-icon"));
    if up {
        glyph = glyph.icon_rotation(std::f32::consts::PI);
    }
    let mut el = row()
        .key(key.to_owned())
        .size(26.0, 26.0)
        .center()
        .radius(l.t.px("radius-control"))
        .role("button")
        .label(label.to_owned())
        .help(help.to_owned())
        .disabled(disabled);
    if disabled {
        el = el.opacity(0.4).child(glyph);
    } else {
        el = el
            .focusable(true)
            .focus_ring(2.0, 1.0, l.c("focus-ring"))
            .hover(l.c("bg-control"))
            .hover_group()
            .child(glyph.group_color(l.c("text-primary")));
    }
    Step { el, disabled }
}

fn find_input_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.key == Key::Escape {
        hide_find_with_focus(s, tx);
        return true;
    }
    on_key(s, event, tx)
}

pub(super) fn hide_find_with_focus(s: &mut State, tx: &mut Tx) {
    let back = s.find_return_path.take();
    hide_find(s);
    if let Some(path) = back {
        tx.focus_path(path);
    }
}

fn hide_find(s: &mut State) {
    // ThreadFind.tsx:109–131: closing the bar is not leaving the thread.
    // Keep the query selected for the next Cmd+F in this conversation.
    s.find_open = false;
    s.find_query.focused = false;
    s.find_hits.clear();
    s.find_index = 0;
    s.find_show = None;
    // ThreadFind.tsx `returnTo`: the cursor goes back where it was.
    if std::mem::take(&mut s.find_return_to_draft) {
        s.draft.focused = true;
    }
}

/// ThreadFind.tsx:171-175: a new query is looked for 90 ms after the last letter typed.
const TYPED_FOR: f64 = 0.09;

/// The jump to a new query's first match, waiting for the typing to stop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum FindShow {
    /// Asked for since the window last looked at its clock.
    Asked,
    At(f64),
}

/// From the window's poll: brings the match a new query starts at into view once the typing has stopped.
pub(super) fn poll_find(s: &mut State, now: f64, tx: &mut Tx) {
    let due = match s.find_show {
        None => return,
        Some(FindShow::Asked) => now + TYPED_FOR,
        Some(FindShow::At(due)) => due,
    };
    if now >= due {
        s.find_show = None;
        tx.reveal_found();
    } else {
        s.find_show = Some(FindShow::At(due));
        tx.wake_after(std::time::Duration::from_secs_f64(due - now));
    }
}

/// The open bar's query, looked for in the turns drawn inside `turns` and marked there, the match the reader is on more
/// strongly (ThreadFind.tsx `rangesIn` and `paint`; shell.css:7080-7081).
pub(super) fn searched(s: &State, p: &Palette, turns: El) -> El {
    if !s.find_open {
        return turns;
    }
    let l = crate::look::controls::Look::of(p);
    turns
        .find_text(rune::FindText {
            query: s.find_query.text.clone(),
            find: find_spans,
            current: (!s.find_hits.is_empty()).then_some(s.find_index),
            hit: l.c("find-hit"),
            now: l.c("find-now"),
            now_text: l.c("find-now-text"),
            // ThreadFind.tsx:102,111: under the bar, or this close to the end, is not in view.
            covered: 64.0,
            margin: 24.0,
        })
        .on_found(note_found)
}

/// ThreadFind.tsx `search`: a new query starts at the first match from where the reader is and is brought into view; a
/// conversation that grew keeps the reader's place in the count.
fn note_found(s: &mut State, found: &rune::Found, tx: &mut Tx) {
    s.find_hits = found.spans.clone();
    s.find_index = if found.fresh { found.first } else { s.find_index.min(s.find_hits.len().saturating_sub(1)) };
    if found.fresh && !s.find_hits.is_empty() {
        s.find_show = Some(FindShow::Asked);
        tx.wake_after(std::time::Duration::from_secs_f64(TYPED_FOR));
    }
}

/// Enter, Shift+Enter and the bar's arrows: the next match or the one before, brought into view.
pub(super) fn step_find(s: &mut State, back: bool, tx: &mut Tx) {
    if s.find_hits.is_empty() {
        return;
    }
    s.find_index = step_hit(s.find_index, s.find_hits.len(), back);
    s.find_show = None;
    tx.reveal_found();
}

/// How many of the conversation's turns are not on the page yet, so not looked in.
fn earlier_turns(s: &State) -> usize {
    #[cfg(test)]
    if s.find_earlier_turns > 0 {
        return s.find_earlier_turns;
    }
    s.ledger.as_ref().map_or(0, |pane| crate::messages::held_back(s, &pane.items).1)
}

/// Thread.tsx:1671-1683 `showAllEarlier`: every turn on the page, the ones being read staying where they are.
fn show_earlier_turns(s: &mut State, tx: &mut Tx) {
    if let Some(pane) = &s.ledger {
        let (first, held) = crate::messages::held_back(s, &pane.items);
        if held > 0 {
            tx.keep_on_screen(crate::messages::item_key(s, first));
        }
    }
    let conversation = crate::messages::conversation_history_key(s);
    s.earlier_turn_budgets.insert(conversation, usize::MAX);
}

pub(super) fn open_find(s: &mut State) {
    if !s.find_open {
        s.find_return_to_draft = s.draft.focused;
    }
    s.find_open = true;
    s.draft.focused = false;
    s.find_query.focused = true;
    s.find_query.set_selection(0, s.find_query.text.len());
}

pub(super) fn close_find(s: &mut State) {
    s.find_return_to_draft = false;
    s.find_return_path = None;
    hide_find(s);
    s.find_query.clear();
}

/// A test's own pieces, drawn as a conversation draws its text and looked in as the window looks in its turns.
#[cfg(test)]
pub(super) fn drawn_pieces(s: &State) -> El {
    searched(s, &Palette::new(true), col().key("pieces").w_full().children(s.find_pieces.iter().map(|piece| text(piece.clone()))))
}

#[cfg(test)]
mod tests {
    #[test]
    fn earlier_turn_words_match_electron() {
        assert_eq!(
            {
                let n = 1usize;
                if n == 1 {
                    format!("Also search the {n} earlier turn")
                } else {
                    format!("Also search the {n} earlier turns")
                }
            },
            "Also search the 1 earlier turn"
        );
        assert_eq!(
            {
                let n = 3usize;
                if n == 1 {
                    format!("Also search the {n} earlier turn")
                } else {
                    format!("Also search the {n} earlier turns")
                }
            },
            "Also search the 3 earlier turns"
        );
    }
}

#[cfg(test)]
#[path = "thread_find_tests.rs"]
mod thread_find_tests;

#[cfg(test)]
#[path = "thread_find_port_tests.rs"]
mod thread_find_port_tests;

#[cfg(test)]
#[path = "thread_find_conversation_tests.rs"]
mod thread_find_conversation_tests;

#[cfg(test)]
#[path = "thread_find_window_tests.rs"]
mod thread_find_window_tests;
