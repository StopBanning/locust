//! The pressed state and the hover fades the window's quiet controls share (Big Brother, 6 Dec, M1 and M2): the
//! sidebar's conversation row and its `⋯`, the header's icons, the send button, a segmented control's segments and
//! the under-box model chip. One rule each, so the five never drift apart.
//!
//! - A press lands on the down and lets go over `--lc-motion-press` (tokens.css:585) on `--lc-ease` (tokens.css:588).
//! - Where Electron presses a control (`transform: scale(…)` on `:active`), it shrinks as Electron's does: the send
//!   button (shell.css:8867-8869) and a segment (`.lc-button:active`, shell.css:706-708).
//! - Where Electron draws nothing on `:active` (the row, a header icon, the chip), the wash goes to Electron's one
//!   pressed wash, `--lc-lime-tint-strong` (`.lc-dialog__close:active`, shell.css:10790-10792): the kit's own pressed
//!   colour, `--lc-hover-surface-strong`, is a hundredth over the hover surface and drew nothing anyone could see.
//! - A hover wash, and every `group_*` style riding on its track (the row's `⋯`), fades on the control's own curve.

use super::controls::{over_to, Look};
use super::motion;
use rune::{Color, Curve, Easing, El};

/// The token a quiet control's pressed wash shows (shell.css:10790-10792).
const PRESSED_WASH: &str = "lime-tint-strong";

/// `--lc-ease` (tokens.css:588), the curve every transition here runs on.
pub(crate) fn ease(seconds: f32) -> Curve {
    Curve::tween(seconds, Easing::EASE)
}

/// How a control's hover wash comes and goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Fade {
    pub(crate) enter: f32,
    pub(crate) exit: f32,
}

impl Fade {
    /// `.lc-conv` (shell.css:20039), and its `⋯` with it (shell.css:11402).
    pub(crate) const CONVERSATION_ROW: Fade = Fade {
        enter: motion::CONVERSATION_ROW_HOVER_SECONDS,
        exit: motion::CONVERSATION_ROW_HOVER_SECONDS,
    };
    /// `.lc-headicon` (shell.css:15976).
    pub(crate) const HEAD_ICON: Fade = Fade {
        enter: motion::HEAD_ICON_HOVER_SECONDS,
        exit: motion::HEAD_ICON_HOVER_SECONDS,
    };
    /// `.lc-segmented > .lc-button` (shell.css:3624).
    pub(crate) const SEGMENT: Fade = Fade {
        enter: motion::SEGMENT_HOVER_SECONDS,
        exit: motion::SEGMENT_HOVER_SECONDS,
    };
    /// The under-box chips, which Electron does not fade (Big Brother's numbers).
    pub(crate) const COMPOSER_CHIP: Fade = Fade {
        enter: motion::COMPOSER_CHIP_HOVER_IN_SECONDS,
        exit: motion::COMPOSER_CHIP_HOVER_OUT_SECONDS,
    };
}

/// The hover track of `e` (its wash, its hover border, and the `group_*` styles of what it holds) on `fade`.
pub(crate) fn hover_fade(e: El, fade: Fade) -> El {
    e.hover_motion(ease(fade.enter), ease(fade.exit))
}

/// The pressed wash on `e`, drawn over a hover wash of `hover`: the two together show `--lc-lime-tint-strong`. Put it
/// on the element that takes the press (`on_press`).
pub(crate) fn pressed_wash(l: &Look, e: El, hover: Color) -> El {
    let_go(e.press(over_to(hover, l.c(PRESSED_WASH))))
}

/// The pressed shrink on `e` to `scale` of its size, as Electron's `:active { transform: scale(…) }`. Put it on the
/// element that takes the press.
pub(crate) fn pressed_scale(e: El, scale: f32) -> El {
    let_go(e.press_scale(scale))
}

/// Electron's .lc-iconbutton transitions background/color, not transform
/// (shell.css:248–269). Its callers choose the wash, glyph and dimensions.
pub(crate) fn css_icon_button(e: El) -> El {
    let hover = ease(motion::CONTROL_HOVER_SECONDS);
    e.hover_motion(hover, hover)
        .press_scale(motion::ICON_BUTTON_ACTIVE_SCALE)
        .press_motion(rune::Anim::INSTANT)
}

/// The press on `e` lands on the down and lets go over `--lc-motion-press`. `pressed_wash` and `pressed_scale` give
/// it; a control that gives its wash only some of the time keeps it all the time, so a press let go after the wash
/// went still lets go on it.
pub(crate) fn let_go(e: El) -> El {
    e.press_motion(ease(motion::PRESS_RELEASE_SECONDS))
}

/// An icon button from `controls::head_icon`, built with its fade and its press. The conversation header's own icons
/// are `controls::head_glyph`.
pub(crate) fn head_icon(l: &Look, button: rune_kit::IconButton) -> El {
    let hover = l.k.c.hover;
    pressed_wash(l, hover_fade(button.build(l.k), Fade::HEAD_ICON), hover)
}

#[cfg(test)]
#[path = "press_tests.rs"]
mod press_tests;
