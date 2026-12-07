//! Big Brother M14: the message box's focus rim fades in rather than appearing at once. Electron's rim is the box's
//! `:focus-within` box-shadow (`0 0 0 1px var(--lc-focus-edge-box), 0 0 0 3px var(--lc-focus-glow)`, shell.css:8723-8741)
//! and the box transitions its box-shadow over `--lc-motion-hover` on `--lc-ease` (shell.css:8714; tokens.css:586 140 ms,
//! :588 `ease`), so Big Brother's ~100 ms is not used. In the real window, read from what it paints.
use super::*;
use super::composer_box_layout_tests::{element, state, window};

const STEP: f64 = 1.0 / 120.0;

/// The alpha of the ring `width` points wide that the window paints round the composer box, if it paints one.
fn rim(rt: &rune::Runtime<State>, width: f32) -> Option<f32> {
    let [lx, ly, lw, lh] = element(rt, "composer-box").rect;
    let (x, y) = (lx.round(), ly.round());
    let (w, h) = ((lx + lw).round() - x, (ly + lh).round() - y);
    rt.instances
        .iter()
        .find(|i| {
            i.params[0] == width && i.params[1] == rune::render::KIND_RECT && i.fill == [0.0; 4]
                && (i.rect[0] - (x - width)).abs() < 0.25 && (i.rect[1] - (y - width)).abs() < 0.25
                && (i.rect[2] - (w + 2.0 * width)).abs() < 0.25 && (i.rect[3] - (h + 2.0 * width)).abs() < 0.25
        })
        .map(|i| i.border[3])
}

// case: shell.css:8714 (`transition: box-shadow var(--lc-motion-hover) var(--lc-ease)`) over the `:focus-within` rim
// (shell.css:8723-8741): from the click into the box, the rim's alpha (its 1-point edge and its 3-point glow) rises
// frame by frame over the fade, never falls, and stands at its full colour at 140 ms.
#[test]
fn the_rim_alpha_rises_over_the_fade() {
    let mut rt = window(state(""));
    assert_eq!(rim(&rt, 1.0), None, "no rim before focus");
    let (x, y) = rt.find("composer").unwrap();
    // While the rim shows, the hover hairline does not (shell.css:8736-8740), so a 1-point ring read is the rim's.
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    // The frame that delivers the click (no time passes in it), as composer_box_outline_tests reads focus after one.
    rt.frame(0.0);
    assert!(element(&rt, "composer").focused, "the click puts the keys in the box");
    let tokens = crate::look::tokens(true);
    let (edge, glow) = (tokens.color("focus-edge-box").a, tokens.color("focus-glow").a);
    let mut seen: Vec<(f32, f32, f32)> = vec![];
    let mut t = 0.0;
    while t < 0.2 {
        rt.frame(STEP);
        t += STEP;
        seen.push((t as f32, rim(&rt, 1.0).unwrap_or(0.0), rim(&rt, 3.0).unwrap_or(0.0)));
    }
    let early = seen.iter().find(|(at, _, _)| *at >= 0.03).unwrap();
    assert!(early.1 > 0.0 && early.1 < edge * 0.6, "the edge is on its way in at 30 ms, not there at once: {seen:?}");
    assert!(early.2 > 0.0 && early.2 < glow * 0.6, "and the glow: {seen:?}");
    let rising = seen.iter().filter(|(_, e, _)| *e > 0.0 && *e < edge - 1e-3).count();
    assert!(rising >= 8, "the edge passes through the alphas in between: {seen:?}");
    assert!(seen.windows(2).all(|w| w[1].1 >= w[0].1 - 1e-4 && w[1].2 >= w[0].2 - 1e-4), "it only rises: {seen:?}");
    let full = seen.iter().find(|(_, e, g)| (*e - edge).abs() < 1e-3 && (*g - glow).abs() < 1e-3).expect("it reaches the full rim");
    assert!(full.0 >= 0.13 && full.0 <= 0.15, "at 140 ms, not {} s", full.0);
    assert_eq!(crate::look::motion::COMPOSER_FOCUS_FADE_SECONDS, 0.14);
}
