//! `.lc-rerun` (shell.css:16494-16529 at 3f8b2e0b2): what a turn left to do, said once beside its one press. A square,
//! green-ruled note on the thread's own ground, never a card. Every offer under a turn is drawn here (Thread.tsx
//! :1940-2170), so they cannot come to look different from one another.
use super::*;
use crate::look::controls::{Look, Tone, button, button_with_icon, over_to};
use crate::look::shape::{
    THREAD_FAILURE_NOTE_GUTTER, THREAD_FAILURE_NOTE_INDENT, THREAD_FAILURE_NOTE_LEFT_PAD, THREAD_FAILURE_NOTE_RULE,
};

/// The rule and the room round it, for a note whose inside is its own.
pub(super) fn ruled(l: &Look, note: El) -> El {
    note.ml(THREAD_FAILURE_NOTE_INDENT).pl(THREAD_FAILURE_NOTE_LEFT_PAD).py(l.t.px("space-3")).gap(l.t.px("space-5"))
        .border_sides([0.0, 0.0, 0.0, THREAD_FAILURE_NOTE_RULE], l.c("green-border")).border_layout()
}

/// `.lc-rerun span`: the sentence, in the room the press leaves.
pub(super) fn said(l: &Look, sentence: impl Into<String>) -> El {
    text(sentence.into()).font(type_::BODY).color(l.c("text-muted")).grow(1.0).min_w(0.0).shrink().wrap().pretty_lines()
}

pub(super) fn view(l: &Look, sentence: Option<String>, press: El) -> El {
    ruled(l, row().center_y()).children(sentence.map(|sentence| said(l, sentence))).child(press)
}

/// `.lc-rerun .lc-button`: 28 high, lime.
pub(super) fn press(l: &Look, icon: Option<&'static rune::Icon>, label: &str, disabled: bool) -> El {
    let press = match icon {
        Some(icon) => button_with_icon(l, icon, label, Tone::Active, disabled),
        None => button(l, label, Tone::Active, disabled),
    }.h(28.0);
    if disabled { press } else {
        press.hover(over_to(l.c("lime-tint"), l.c("lime-tint-strong"))).hover_border(l.c("lime-border-strong"))
    }
}

/// A note that stands outside the scrolled turn, on the turn's own column.
pub(super) fn in_column(note: El, column_width: f32) -> El {
    col().w_full().max_w(column_width + 2.0 * THREAD_FAILURE_NOTE_GUTTER).px(THREAD_FAILURE_NOTE_GUTTER).child(note)
}

#[cfg(test)]
#[path = "rerun_note_tests.rs"]
mod rerun_note_tests;
