//! The window's `.help` tooltip (Big Brother, 6 Dec, M6), in Electron's drawn tooltip's look: what it reads from the
//! CSS, and the real window's tooltip under the pointer, its delay, its fade, its look and its words, frame by frame.
//!
//! Electron: `.lc-promptrail__tip` (shell.css:822-835), `.lc-promptrail__line` (:837-846), `.lc-promptrail__keys`
//! (:848-852), with no transition; a control's words are its `title` (Sidebar.tsx:1135 for the place tested here).
//! The 100 ms fade is Big Brother's (M6) on `--lc-ease` (tokens.css:588); the delay is Rune's `help_delay`.
use super::*;
use crate::State;
use rune::{Env, FontSmoothing, Runtime};

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");
const SIDEBAR_TSX: &str = include_str!("../../../desktop/src/renderer/src/components/Sidebar.tsx");
const STEP: f64 = 1.0 / 60.0;
const PLACE: &str = "sidebar-place-conversations";

/// The declarations of the shell.css rule that opens with `selector {` at the start of a line.
fn rule(selector: &str) -> String {
    let body = &SHELL[SHELL.find(&format!("\n{selector} {{")).unwrap_or_else(|| panic!("shell.css has {selector}"))..];
    body[..body.find("\n}").unwrap()].to_owned()
}

fn window(dark: bool) -> Runtime<State> {
    let s = State { demo: true, appearance: Some(dark), layout_pref: "wide".into(), ..State::default() };
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    fonts.set_font_smoothing(FontSmoothing::On);
    let mut rt = Runtime::with_text(s, crate::view, (1215.0, 800.0), Env::new(dark, 1.0), fonts);
    run(&mut rt, 0.5);
    rt
}

fn run(rt: &mut Runtime<State>, seconds: f64) {
    for _ in 0..(seconds / STEP).round() as usize {
        rt.frame(STEP);
    }
}

/// Runs frames until the window asks for none, up to `seconds`; returns how long that took.
fn until_still(rt: &mut Runtime<State>, seconds: f64) -> f64 {
    let mut t = 0.0;
    while rt.frame(STEP) {
        t += STEP;
        assert!(t < seconds, "the window still asks for frames after {t:.3} s");
    }
    t
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("the window drew {key}"))
        .rect
}

fn hover(rt: &mut Runtime<State>, key: &str) {
    let r = rect(rt, key);
    rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
}

/// The premultiplied fill drawn exactly on the tooltip's box (x y w h, points at scale 1).
fn ground(rt: &Runtime<State>) -> [f32; 4] {
    let (_, b) = rt.help_tooltip().expect("a tooltip shows");
    rt.instances
        .iter()
        .find(|i| (0..4).all(|k| (i.rect[k] - b[k]).abs() < 0.75) && i.fill[3] > 0.0)
        .map(|i| i.fill)
        .expect("the tooltip draws its ground on its box")
}

/// The premultiplied edge drawn round the tooltip's box (the ground instance's border).
fn edge(rt: &Runtime<State>) -> [f32; 4] {
    let (_, b) = rt.help_tooltip().expect("a tooltip shows");
    rt.instances
        .iter()
        .find(|i| (0..4).all(|k| (i.rect[k] - b[k]).abs() < 0.75) && i.fill[3] > 0.0)
        .map(|i| i.border)
        .expect("the tooltip draws its ground on its box")
}

/// How far below the tooltip's box its own shadow reaches: the shadow layers it paints just before its ground (Rune
/// pushes a tooltip's shadows, then its ground, last of all), each a copy of the box moved by its offset and blurred.
fn shadow_reach(rt: &Runtime<State>) -> f32 {
    let (_, b) = rt.help_tooltip().expect("a tooltip shows");
    let at = rt
        .instances
        .iter()
        .rposition(|i| (0..4).all(|k| (i.rect[k] - b[k]).abs() < 0.75) && i.fill[3] > 0.0)
        .expect("the tooltip draws its ground on its box");
    rt.instances[..at]
        .iter()
        .rev()
        // A layer with no blur (light's `0 0 0 1px` edge) is painted as a plain rect round the box.
        .take_while(|i| {
            let overlaps = i.rect[0] < b[0] + b[2] && i.rect[0] + i.rect[2] > b[0] && i.rect[1] < b[1] + b[3] && i.rect[1] + i.rect[3] > b[1];
            overlaps && [rune::render::KIND_SHADOW, rune::render::KIND_RECT].contains(&i.params[1])
        })
        .filter(|i| i.params[1] == rune::render::KIND_SHADOW)
        .map(|i| i.rect[1] + i.rect[3] - (b[1] + b[3]))
        .fold(0.0, f32::max)
}

/// Whether `fill` is `c` premultiplied by `a`, in either of Rune's blend spaces, within `tol`.
fn painted_as(fill: [f32; 4], c: rune::Color, a: f32, tol: f32) -> bool {
    [c.premul(a), c.premul_srgb(a)].iter().any(|want| (0..4).all(|k| (fill[k] - want[k]).abs() < tol))
}

// case: shell.css:822-852. Each value the tooltip look takes is the prompt rail tip's: padding 6px 10px, max-width
// 240px, line height 1.35, ground, edge, corners and shadow by name, the shortcut muted; and the rule has no
// transition, so the fade is not Electron's.
#[test]
fn the_tooltip_look_is_electrons_prompt_rail_tip() {
    let tip = rule(".lc-promptrail__tip");
    assert!(tip.contains("padding: 6px 10px;") && PADDING == (10.0, 6.0), "{tip}");
    assert!(tip.contains("max-width: 240px;") && MAX_WIDTH == 240.0, "{tip}");
    assert!(tip.contains("border: 1px solid var(--lc-border-card);"), "{tip}");
    assert!(tip.contains("border-radius: var(--lc-radius-card);"), "{tip}");
    assert!(tip.contains("background: var(--lc-bg-raised);"), "{tip}");
    assert!(tip.contains("box-shadow: var(--lc-shadow-menu);"), "{tip}");
    assert!(!tip.contains("transition") && !tip.contains("animation"), "Electron fades nothing: {tip}");
    let line = rule(".lc-promptrail__line");
    assert!(line.contains("line-height: 1.35;") && LINE_HEIGHT == 1.35, "{line}");
    assert!(line.contains("font-size: var(--lc-text-description);") && line.contains("color: var(--lc-text-primary);"));
    let keys = rule(".lc-promptrail__keys");
    assert!(keys.contains("font-size: var(--lc-text-description);") && keys.contains("color: var(--lc-text-muted);"));
    assert!(TOKENS.contains("--lc-ease: ease;"));
    assert_eq!(motion::TOOLTIP_FADE_SECONDS, 0.1, "Big Brother's 100 ms (M6)");
}

// case: the real window's tooltip on the sidebar's Conversations place, in both themes. Nothing before Rune's delay;
// then it fades in over 100 ms on `ease` (part way at 50 ms, whole by 100 ms) on Electron's raised ground with the
// menu's shadow; and it says Electron's `title` for that place, shortcut and all.
#[test]
fn the_tooltip_waits_then_fades_in_over_100ms_in_electrons_look_and_words() {
    let title = "title={`All conversations (${windowKeys('Ctrl 1')})`}";
    assert!(SIDEBAR_TSX.contains(title), "Sidebar.tsx's words for the place");
    for dark in [true, false] {
        let l = Look::new(dark);
        let mut rt = window(dark);
        let delay = rt.help_delay;
        hover(&mut rt, PLACE);
        run(&mut rt, delay - 2.0 * STEP);
        assert!(rt.help_tooltip().is_none(), "dark {dark}: nothing before the delay");
        // The frame the delay is due on draws the tooltip, still clear.
        let mut t = 0.0;
        while rt.help_tooltip().is_none() {
            rt.frame(STEP);
            t += STEP;
            assert!(t < 0.1, "dark {dark}: the tooltip shows at the delay");
        }
        let first = rt.help_tooltip_opacity().unwrap();
        assert!(first < 0.2, "dark {dark}: it starts clear, not whole: {first}");
        let (words, b) = rt.help_tooltip().unwrap();
        let shortcut = crate::sidebar::window_keys("Ctrl 1");
        assert_eq!(words, format!("All conversations ({shortcut})"), "dark {dark}: Electron's title");
        assert!(b[2] <= MAX_WIDTH, "dark {dark}: no wider than 240: {b:?}");
        run(&mut rt, 0.05);
        let half = rt.help_tooltip_opacity().unwrap();
        assert!(half > 0.3 && half < 0.95, "dark {dark}: part way in at 50 ms: {half}");
        let fill = ground(&rt);
        assert!(painted_as(fill, l.c("bg-raised"), half, 0.02), "dark {dark}: the ground fades with it: {fill:?} at {half}");
        run(&mut rt, 0.06);
        assert_eq!(rt.help_tooltip_opacity(), Some(1.0), "dark {dark}: whole by 100 ms");
        let fill = ground(&rt);
        assert!(painted_as(fill, l.c("bg-raised"), 1.0, 0.01), "dark {dark}: --lc-bg-raised: {fill:?}");
        // shell.css:830 `border: 1px solid var(--lc-border-card)`, drawn by the window, not only named in the CSS.
        let ring = edge(&rt);
        assert!(painted_as(ring, l.c("border-card"), 1.0, 0.01), "dark {dark}: --lc-border-card edge: {ring:?}");
        // --lc-shadow-menu (tokens.css:575, :898), not a smaller one: its first layer drops 24 pt (dark) or 18 (light).
        let menu = l.t.shadows("shadow-menu")[0];
        let reach = shadow_reach(&rt);
        assert!(reach >= menu.y, "dark {dark}: --lc-shadow-menu reaches {} pt below its box, not {reach}", menu.y);
        assert!(!rt.frame(STEP), "dark {dark}: at rest once the fade is in");
        assert_eq!(rt.wake_deadline(), None, "dark {dark}: and no wake waits");
    }
}

// case: the window draws nothing at rest. Hovering asks for one wake at the delay, not frames; the fade asks for
// frames for 100 ms and then none; leaving hides it with no frame after.
#[test]
fn the_tooltip_asks_for_no_frame_once_its_fade_ends() {
    let mut rt = window(true);
    assert!(!rt.frame(STEP), "at rest before anything");
    hover(&mut rt, PLACE);
    until_still(&mut rt, 0.3);
    assert!(rt.help_tooltip().is_none(), "the wait draws no frames");
    let due = rt.wake_deadline().expect("one wake at the delay");
    let left = due - rt.clock;
    assert!(left > 0.0 && left <= rt.help_delay + 1e-6, "the wake is the delay's: {left:.3} s away");
    run(&mut rt, left + STEP);
    assert!(rt.help_tooltip().is_some());
    let fading = until_still(&mut rt, 0.5);
    assert!(fading <= motion::TOOLTIP_FADE_SECONDS as f64 + 2.0 * STEP, "frames only while it fades: {fading:.3} s");
    assert_eq!(rt.help_tooltip_opacity(), Some(1.0));
    assert!(!rt.frame(STEP));
    rt.pointer_move(600.0, 400.0);
    until_still(&mut rt, 0.5);
    assert!(rt.help_tooltip().is_none(), "gone once the pointer leaves");
    assert!(!rt.frame(STEP), "and at rest again");
}
