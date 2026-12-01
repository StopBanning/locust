//! CSS-only parity: MathTex has no Electron colour/overflow cases. The seven existing named
//! math-in-a-reply cases remain in math_in_a_reply_tests.rs.

use super::*;

const INK_FORMULA: &str = "c_1 = y";

fn solid_ink(png: &[u8]) -> [u8; 3] {
    let rgba = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .expect("the reply's math PNG")
        .into_rgba8();
    let mut colours = HashMap::new();
    for px in rgba.pixels().filter(|px| px[3] == 255) {
        *colours.entry([px[0], px[1], px[2]]).or_insert(0) += 1;
    }
    colours.into_iter().max_by_key(|(_, n)| *n).expect("opaque glyph ink").0
}

fn only_ink(body: &str, dark: bool) -> [u8; 3] {
    // The actual preparation called by reply_actions.rs. Check the raster delivered to the image frame.
    let prepared = crate::markdown_prep::prepare_reply(body, dark);
    assert_eq!(prepared.math.len(), 1, "{body:?} should have one equation");
    solid_ink(prepared.math.values().next().unwrap())
}

fn css_rgb(actual: [u8; 3], expected: [u8; 3]) {
    // An 8-bit round trip through RaTeX may differ by one level. It must still be the same CSS ink.
    for (found, css) in actual.into_iter().zip(expected) {
        assert!(found.abs_diff(css) <= 1, "actual {actual:?}, expected CSS {expected:?}");
    }
}

#[test]
fn math_in_a_reply_uses_the_current_primary_text_ink_in_both_appearances() {
    // shell.css:22392–22402; tokens.css:255,842.
    for body in [format!("We have ${INK_FORMULA}$."), format!("$$\n{INK_FORMULA}\n$$")] {
        css_rgb(only_ink(&body, true), [0xf2, 0xef, 0xe9]);
        css_rgb(only_ink(&body, false), [0x1c, 0x1e, 0x1d]);
    }
}

#[test]
fn a_displayed_equation_in_a_quote_speaks_in_the_quotes_secondary_ink() {
    // shell.css:19106–19111,22422–22424; tokens.css:259,845.
    let body = format!("> $$\n> {INK_FORMULA}\n> $$");
    css_rgb(only_ink(&body, true), [0xc7, 0xc3, 0xbc]);
    css_rgb(only_ink(&body, false), [0x3a, 0x3e, 0x3d]);
}

#[test]
fn an_inline_equation_keeps_the_surrounding_ink_inside_a_nested_quote() {
    let body = format!("> > Take ${INK_FORMULA}$ for example.");
    css_rgb(only_ink(&body, true), [0xc7, 0xc3, 0xbc]);
    css_rgb(only_ink(&body, false), [0x3a, 0x3e, 0x3d]);
}

#[test]
fn the_same_tex_does_not_reuse_the_other_contexts_cached_pixels() {
    let body = format!("Take ${INK_FORMULA}$.\n\n> Take ${INK_FORMULA}$.");
    let prepared = crate::markdown_prep::prepare_reply(&body, false);
    assert_eq!(prepared.math.len(), 2, "one image per ink in the same reply");
    assert_eq!(prepared.inline_math.len(), 2, "both are still inline");
    let mut colours: Vec<_> = prepared.math.values().map(|png| solid_ink(png)).collect();
    colours.sort_unstable();
    css_rgb(colours[0], [0x1c, 0x1e, 0x1d]);
    css_rgb(colours[1], [0x3a, 0x3e, 0x3d]);
}
