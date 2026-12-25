//! What Colin decided for the words of a conversation on 24 Dec 2026, stated once for the tests ("it looked too small";
//! docs/KNOWN-DIFFERENCES.md): every reading size is one over Electron's `--lc-text-prose`, on a 1.4 line where Electron's
//! `.lc-agentline p` is on 1.7, and the person's own message is set the same as the reply under it. Electron's sizes are
//! read from its stylesheet, never from the constants under test.

const TOKENS_CSS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

pub const LEADING: f32 = 1.4;
/// Inline code's chip: 4 at each side and 1 above and below, with no border.
pub const CHIP_PAD: [f32; 2] = [4.0, 1.0];

/// The reading size at Settings' "Reply text size": `large`, `largest`, or anything else for the standard one.
pub fn px(reply_size: &str) -> f32 {
    let block = match reply_size {
        "large" | "largest" => TOKENS_CSS.split_once(&format!(":root[data-replysize='{reply_size}'] {{")).expect("a reply size block").1,
        _ => TOKENS_CSS,
    };
    let electron = block.split_once("--lc-text-prose:").expect("the prose size").1.split_once("px;").expect("in pixels").0;
    electron.trim().parse::<f32>().expect("a number") + 1.0
}

/// One line of a paragraph at that size.
pub fn line(reply_size: &str) -> f32 {
    px(reply_size) * LEADING
}

/// The chip behind inline code: a light wash of the text's own colour, so it sits on any ground, Liquid glass included.
pub fn chip(dark: bool) -> rune::Color {
    crate::look::tokens(dark).color("text-primary").alpha(if dark { 0.09 } else { 0.06 })
}

#[test]
fn the_reading_sizes_are_one_over_electrons_on_a_tighter_line() {
    use super::type_::{prose, STEP_LINE};
    assert_eq!(["standard", "large", "largest"].map(px), [16.0, 18.0, 20.0]);
    for size in ["", "standard", "large", "largest", "huge"] {
        assert_eq!((prose(size).size, prose(size).weight), (px(size), 400.0), "{size}");
        assert!((prose(size).line_px() - line(size)).abs() < 1e-3, "{size}");
    }
    // The grey line between two paragraphs is a point under them, on a line of the same height.
    assert_eq!((STEP_LINE.size, STEP_LINE.weight), (px("standard") - 1.0, 400.0));
    assert!((STEP_LINE.line_px() - line("standard")).abs() < 1e-3);
}
