//! Colin's 28 Nov look, with row 53: the sidebar is Electron's width. No Electron test pins it; tokens.css sets
//! `--lc-sidebar-width` and shell.css widens it under `[data-look='liquid']` so the set-in panel leaves the rows their
//! width. These read both from Electron's stylesheets and measure the drawn sidebar against them.
use super::*;

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS_CSS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

/// The first `--lc-sidebar-width: Npx` in `css` from `from` on, in points.
fn width_in(css: &str, from: &str) -> f32 {
    let at = css.find(from).unwrap_or_else(|| panic!("no {from}"));
    let rest = &css[at..];
    let decl = rest.find("--lc-sidebar-width:").expect("a sidebar width");
    let value = rest[decl + "--lc-sidebar-width:".len()..].split(';').next().unwrap().trim();
    value.strip_suffix("px").expect("in px").parse().unwrap()
}

fn standard() -> f32 {
    width_in(TOKENS_CSS, ":root")
}

fn liquid_css() -> f32 {
    width_in(SHELL_CSS, ":root[data-look='liquid']")
}

/// The sidebar as the window draws it, in Standard or in Liquid glass.
fn drawn_width(liquid: bool) -> f32 {
    let mut s = State::default();
    if liquid {
        s.mac_glass = true;
        s.settings_panel.look = LookChoice::Liquid;
        s.settings_panel.liquid_offered = true;
    }
    assert_eq!(super::liquid(&s), liquid);
    let mut rt = rune::Runtime::new(s, crate::view, (1300.0, 900.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let sidebar = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("sidebar")).expect("the sidebar");
    sidebar.rect[2]
}

// Measured against tokens.css `:root { --lc-sidebar-width: 268px }`.
#[test]
fn the_sidebar_is_electrons_width() {
    assert_eq!(standard(), 268.0, "Electron's own value, as read");
    assert_eq!(SIDEBAR_WIDTH, standard());
    assert_eq!(drawn_width(false), standard());
}

// Measured against shell.css `:root[data-look='liquid'] { --lc-sidebar-width: 276px }`: the panel's inset wider.
#[test]
fn in_liquid_glass_the_sidebar_is_electrons_wider_width() {
    assert_eq!(liquid_css(), 276.0, "Electron's own value, as read");
    assert_eq!(liquid_css() - standard(), GLASS_INSET, "the inset is what Liquid glass adds");
    assert_eq!(drawn_width(true), liquid_css());
}
