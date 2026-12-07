//! The window's tooltips (`El::help`), drawn as Electron draws its one tooltip, the prompt rail's
//! `.lc-promptrail__tip` (shell.css:822-835, its line at :837-846 and its keys at :848-852) (Big Brother, 6 Dec, M6).
//!
//! - Ground `--lc-bg-raised`, a 1px `--lc-border-card` edge, `--lc-radius-card` corners and `--lc-shadow-menu`
//!   (shell.css:830-833); padding 6px 10px (:829); at most 240px wide (:828).
//! - Words in `--lc-text-primary` at `--lc-text-description`, line height 1.35 (:839-841); a shortcut in
//!   `--lc-text-muted` at the same size (:850-851), on no keycap.
//! - The words are each control's own Electron `title` (shortcut included, as `All conversations (⌃1)`), so they
//!   stay what each call site says.
//! - Electron draws no fade (the rail's tip has no transition) and leaves a `title`'s delay to the system: the fade
//!   is Big Brother's 100 ms on `--lc-ease` (tokens.css:588), and the delay stays Rune's `help_delay`.
//!
//! On a Mac this look replaces AppKit's own tooltips, which is what Rune shows when a view sets none.

use super::controls::Look;
use super::motion;
use rune::{Color, Easing, HelpLook, TextStyle};

/// `.lc-promptrail__tip { padding: 6px 10px }` (shell.css:829): across, then down.
pub(crate) const PADDING: (f32, f32) = (10.0, 6.0);
/// `.lc-promptrail__tip { max-width: 240px }` (shell.css:828).
pub(crate) const MAX_WIDTH: f32 = 240.0;
/// `.lc-promptrail__line { line-height: 1.35 }` (shell.css:840), of the type's size.
pub(crate) const LINE_HEIGHT: f32 = 1.35;

/// The tooltip look for a dark or light window.
pub(crate) fn look(dark: bool) -> HelpLook {
    let l = Look::new(dark);
    let size = l.t.px("text-description");
    let words = TextStyle::new(size, 400.0).lh(size * LINE_HEIGHT);
    HelpLook::system(dark)
        .fill(l.c("bg-raised"))
        .ink(l.c("text-primary"))
        .ring(1.0, l.c("border-card"))
        .radius(l.t.px("radius-card"))
        .padding(PADDING.0, PADDING.1)
        .font(words)
        .max_width(Some(MAX_WIDTH))
        .shadows(l.t.shadows("shadow-menu"))
        .keycaps(Color::TRANSPARENT, l.c("text-muted"), words, false)
        .fade_in(motion::TOOLTIP_FADE_SECONDS, Easing::EASE)
}

#[cfg(test)]
#[path = "tooltip_tests.rs"]
mod tooltip_tests;
