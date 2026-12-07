//! A reply link's look (COLIN-ASKS row 37, 6 Dec 2026): the reply's own ink, never the palette's green, underlined at
//! Electron's 45% (shell.css:16484 `.lc-link`) and full under the pointer (shell.css:16497 `.lc-link:hover`).
use super::*;

#[test]
fn a_reply_link_is_drawn_in_the_reply_ink_with_a_45_percent_underline() {
    for dark in [true, false] {
        let p = Palette::new(dark);
        assert_eq!(crate::reply_link_ink(&p), (p.text, p.text.alpha(0.45)), "dark={dark}");
    }
}

#[test]
fn a_reply_link_under_the_pointer_keeps_its_ink_and_draws_the_underline_full() {
    for dark in [true, false] {
        let p = Palette::new(dark);
        assert_eq!(reply_link_hover(&p), rune::LinkPaint::new().color(p.text).underline(p.text), "dark={dark}");
    }
}
