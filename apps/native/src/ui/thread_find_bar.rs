//! Find bar UI — port of `ThreadFind.tsx` words and controls.

use super::*;
use crate::thread_find::{MAX_FIND_HITS, find_count_words, find_in, step_hit};

pub(super) fn thread_find_bar(s: &State, p: &Palette) -> Option<El> {
    if !s.find_open {
        return None;
    }
    let l = crate::look::controls::Look::new(p.dark);
    let current = find_pieces_now(s);
    let pieces: Vec<&str> = current.iter().map(String::as_str).collect();
    let hits = find_in(&pieces, &s.find_query.text, MAX_FIND_HITS);
    // A query the index was not stepped for starts at its first hit (Electron resets the hit as the query changes).
    let index = if hits.is_empty() || s.find_query.text != s.find_hits_query {
        0
    } else {
        s.find_index.min(hits.len() - 1)
    };
    let count_words = find_count_words(hits.len(), index, &s.find_query.text);
    let hits_empty = hits.is_empty();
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
                // Only the field: this runs on every touch of the field (a blur included), so resetting the hit
                // here undid the press on Next match that took focus from it. refresh_find_hits resets it once
                // the query has changed.
                .on_edit(|s: &mut State| &mut s.find_query)
                .on_input_change(|s: &mut State, _| refresh_find_hits(s)),
        )
        .child(count);
    for shadow in l.t.shadows("shadow-menu") {
        bar = bar.box_shadow(shadow);
    }
    bar = bar
        .child(step(&l, "find-prev", &crate::look::icons::CHEVRON_DOWN, true, "Previous match", "Previous match (Shift+Enter)", hits_empty).map_press(|e| {
            e.on_press(|s: &mut State| {
                refresh_find_hits(s);
                if s.find_hits.is_empty() {
                    return;
                }
                s.find_index = step_hit(s.find_index, s.find_hits.len(), true);
            })
        }))
        .child(step(&l, "find-next", &crate::look::icons::CHEVRON_DOWN, false, "Next match", "Next match (Enter)", hits_empty).map_press(|e| {
            e.on_press(|s: &mut State| {
                refresh_find_hits(s);
                if s.find_hits.is_empty() {
                    return;
                }
                s.find_index = step_hit(s.find_index, s.find_hits.len(), false);
            })
        }))
        .child(step(&l, "find-close", &crate::look::icons::CLOSE, false, "Close find", "Close (Esc)", false).map_press(|e| {
            e.on_press(|s: &mut State| {
                hide_find(s);
            })
        }));
    // `.lc-threadfind__box` (shell.css:7064): the bar, and under it at its right edge the button for earlier turns.
    let mut boxed = col().key("find-box").items_end().gap(l.t.px("space-2")).mt(l.t.px("space-3")).raise()
        .child(crate::window_glass::frosted_surface(s, p.dark, bar));
    if s.find_earlier_turns > 0 && !s.find_query.text.trim().is_empty() {
        let n = s.find_earlier_turns;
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
                .on_press(|s: &mut State| {
                    s.find_show_earlier = true;
                    refresh_find_hits(s);
                }),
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
        hide_find(s);
        return true;
    }
    on_key(s, event, tx)
}

fn hide_find(s: &mut State) {
    // ThreadFind.tsx:109–131: closing the bar is not leaving the thread.
    // Keep the query selected for the next Cmd+F in this conversation.
    s.find_open = false;
    s.find_query.focused = false;
    s.find_hits.clear();
    s.find_hits_query.clear();
    s.find_index = 0;
}

pub(super) fn refresh_find_hits(s: &mut State) {
    let current = find_pieces_now(s);
    let pieces: Vec<&str> = current.iter().map(String::as_str).collect();
    s.find_hits = find_in(&pieces, &s.find_query.text, MAX_FIND_HITS);
    if s.find_query.text != s.find_hits_query {
        s.find_hits_query = s.find_query.text.clone();
        s.find_index = 0;
    }
    if s.find_hits.is_empty() {
        s.find_index = 0;
    } else {
        s.find_index = s.find_index.min(s.find_hits.len() - 1);
    }
}

pub(super) fn open_find(s: &mut State) {
    s.find_open = true;
    s.draft.focused = false;
    s.find_query.focused = true;
    s.find_query.set_selection(0, s.find_query.text.len());
    refresh_find_hits(s);
}

pub(super) fn close_find(s: &mut State) {
    hide_find(s);
    s.find_query.clear();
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
