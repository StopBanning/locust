//! The title bar rows of the 30 Nov redraw audit (`reference/redraw-audit/half-2.md`, "### TitleBar"), measured on the
//! title bar as drawn against Electron's stylesheet (`shell.css` beside this app; the rules read here are 3f8b2e0b2's
//! word for word, named by selector and their 3f8b2e0b2 line). TitleBar.tsx draws what needs you, then
//! `{runningCount} running` behind a pulsing dot whenever `runningCount > 0`.
use super::*;
use rune::{Env, Runtime};

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS_CSS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

/// What `prop` is in the last rule written exactly `selector { … }` that sets it.
fn css(selector: &str, prop: &str) -> String {
    let head = format!("\n{selector} {{");
    let mut before = SHELL_CSS.len();
    while let Some(at) = SHELL_CSS[..before].rfind(&head) {
        let rest = &SHELL_CSS[at + head.len()..];
        let mut body = rest[..rest.find('}').unwrap()].to_owned();
        while let Some(open) = body.find("/*") {
            let close = body[open..].find("*/").map_or(body.len(), |c| open + c + 2);
            body.replace_range(open..close, "");
        }
        if let Some(value) = body.split(';').map(str::trim).find_map(|d| d.strip_prefix(&format!("{prop}:"))) {
            return value.trim().to_owned();
        }
        before = at;
    }
    panic!("no {prop} in {selector}")
}

fn token(name: &str) -> String {
    let key = format!("--lc-{name}:");
    let at = TOKENS_CSS.find(&key).unwrap_or_else(|| panic!("no {key}"));
    TOKENS_CSS[at + key.len()..].split(';').next().unwrap().trim().to_owned()
}

fn var(value: &str) -> Option<&str> {
    value.strip_prefix("var(--lc-").and_then(|v| v.strip_suffix(')'))
}

fn length(value: &str) -> f32 {
    if let Some(name) = var(value) {
        return length(&token(name));
    }
    if value == "0" { 0.0 } else { value.strip_suffix("px").unwrap_or_else(|| panic!("{value}")).parse().unwrap() }
}

fn colour(value: &str) -> Color {
    if let Some(name) = var(value) {
        return colour(&token(name));
    }
    crate::look::parse_color(value).unwrap_or_else(|| panic!("{value} is not a colour"))
}

fn fonts() -> rune::text::TextSystem {
    rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"))
}

thread_local! {
    /// How many turns run, for the view (a view is a plain fn, and the bar's chip keeps its rect on the app's own state type).
    static RUNNING: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The title bar, dark, with two things waiting and `running` turns running.
fn bar(running: usize) -> Runtime<State> {
    let mut s = State::default();
    s.home.folder_path = Some("/work/tides".into());
    RUNNING.with(|r| r.set(running));
    let mut rt = Runtime::with_text(s, |s, _| title_bar_with_needs_you(s, &Palette::new(true), false, RUNNING.with(|r| r.get()), 2, true),
        (1000.0, 60.0), Env::new(true, 1.0), fonts());
    rt.frame(0.0);
    rt
}

fn info(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

fn right(r: [f32; 4]) -> f32 {
    r[0] + r[2]
}

fn close(a: f32, b: f32, what: &str) {
    assert!((a - b).abs() < 0.5, "{what}: {a:.3} against Electron's {b:.3}");
}

/// A text's laid-out width against the width its words measure: the layout keeps whole points, up to one under.
fn as_wide(a: f32, b: f32, what: &str) {
    assert!(a >= b - 1.0 && a < b + 0.5, "{what}: {a:.3} against Electron's {b:.3}");
}

fn mono(size: f32) -> rune::TextStyle {
    rune::TextStyle { size, weight: 400.0, ..crate::look::type_::BODY }.mono()
}

/// The instance an element's own box draws in: (fill, border), premultiplied.
fn painted(rt: &Runtime<State>, rect: [f32; 4]) -> Option<([f32; 4], [f32; 4])> {
    rt.instances.iter()
        .find(|i| (0..4).all(|k| (i.rect[k] - rect[k]).abs() < 0.75) && i.params[1] != rune::render::KIND_GLYPH)
        .map(|i| (i.fill, i.border))
}

fn near(a: [f32; 4], b: Color, what: &str) {
    let b = b.premul(1.0);
    assert!(a.iter().zip(b).all(|(x, y)| (x - y).abs() < 4e-3), "{what}: {a:?} against Electron's {b:?}");
}

// `.lc-needsyou` (shell.css:107 at 3f8b2e0b2): mono caption in `--lc-amber-text`, at the face's own weight; its
// `.lc-dot lc-tone-amber` (:470, :19019) a 6 dot in the same amber.
#[test]
fn what_needs_you_is_said_in_amber_mono_caption() {
    assert_eq!(css(".lc-needsyou", "font-family"), "var(--lc-font-mono)");
    let size = length(&css(".lc-needsyou", "font-size"));
    let ink = colour(&css(".lc-needsyou", "color"));
    let amber = colour(&css(".lc-tone-amber.lc-tone-amber", "color"));
    let dot = length(&css(".lc-dot", "width"));
    let rt = bar(1);
    let words = info(&rt, "titlebar-needs-you-words");
    assert_eq!(words.text.as_deref(), Some("2 need you"));
    assert_eq!(words.text_color, Some(ink));
    as_wide(words.rect[2], fonts().measure("2 need you", mono(size), 1.0).0, "11.5 mono at 400");
    let mark = info(&rt, "titlebar-needs-you-dot");
    assert_eq!((mark.rect[2], mark.rect[3], mark.fill), (dot, dot, amber));
}

// `.lc-needsyou` (shell.css:107 at 3f8b2e0b2): gap 6, padding 3 4, `margin: 0 calc(-1 * var(--lc-space-2))`, a 1
// transparent edge that turns `--lc-border-strong` under the pointer (:123) with no fill, radius 7; in
// `.lc-titlebar__right` (:83), 12 apart from what is running.
#[test]
fn what_needs_you_shows_an_edge_only_under_the_pointer() {
    let gap = length(&css(".lc-needsyou", "gap"));
    let pad: Vec<f32> = css(".lc-needsyou", "padding").split_whitespace().map(length).collect();
    let edge = css(".lc-needsyou", "border");
    let edge: Vec<&str> = edge.split_whitespace().collect();
    assert_eq!(edge[1..], ["solid", "transparent"]);
    let edge = length(edge[0]);
    let radius = length(&css(".lc-needsyou", "border-radius"));
    let margin = css(".lc-needsyou", "margin");
    assert_eq!(margin, "0 calc(-1 * var(--lc-space-2))");
    let out = length("var(--lc-space-2)");
    let hover = colour(&css(".lc-needsyou:hover", "border-color"));
    let apart = length(&css(".lc-titlebar__right", "gap"));
    let mut rt = bar(1);
    let chip = info(&rt, "titlebar-needs-you");
    let mark = info(&rt, "titlebar-needs-you-dot").rect;
    let words = info(&rt, "titlebar-needs-you-words").rect;
    let running = info(&rt, "titlebar-running").rect;
    assert_eq!(chip.radius, radius);
    close(mark[0] - chip.rect[0], edge + pad[1], "the edge and 4 before the dot");
    close(words[0] - right(mark), gap, "6 between");
    close(right(chip.rect) - right(words), edge + pad[1], "4 and the edge after the words");
    close(chip.rect[3], 2.0 * (edge + pad[0]) + words[3].max(mark[3]), "3 and the edge above and under");
    close(running[0] - right(chip.rect), apart - out, "12 apart, the chip drawn 4 out");
    let (fill, border) = painted(&rt, chip.rect).unwrap_or(([0.0; 4], [0.0; 4]));
    assert_eq!((fill[3], border[3]), (0.0, 0.0), "nothing drawn at rest");
    rt.pointer_move(chip.rect[0] + chip.rect[2] / 2.0, chip.rect[1] + chip.rect[3] / 2.0);
    for _ in 0..40 {
        rt.frame(1.0 / 60.0);
    }
    let (fill, border) = painted(&rt, info(&rt, "titlebar-needs-you").rect).expect("an edge under the pointer");
    near(border, hover, "the edge under the pointer");
    assert_eq!(fill[3], 0.0, "no fill under the pointer");
}

// `.lc-runstate` (shell.css:92 at 3f8b2e0b2) gap 6, mono caption, muted; `.lc-dot is-pulsing lc-tone-live`: 6,
// `--lc-text-primary` (:19011), `lcPulse 1.6s` (:478) from shell.css's keyframes (:7641), which come after tokens.css's
// (main.tsx imports tokens.css first) and so are the ones drawn: 1, 0.28 at half way, 1.
#[test]
fn the_running_dot_is_text_primary_and_pulses_down_to_0_28() {
    let gap = length(&css(".lc-runstate", "gap"));
    let size = length(&css(".lc-runstate", "font-size"));
    let words_ink = colour(&css(".lc-runstate", "color"));
    let live = colour(&css(".lc-tone-live.lc-tone-live", "color"));
    let dot = length(&css(".lc-dot", "width"));
    assert_eq!(css(".lc-dot.is-pulsing", "animation"), "lcPulse 1.6s infinite");
    let frames = &SHELL_CSS[SHELL_CSS.rfind("@keyframes lcPulse {").unwrap()..];
    let low: f32 = frames.split("50% { opacity: ").nth(1).unwrap().split(';').next().unwrap().parse().unwrap();
    assert_eq!(low, 0.28, "as read");
    let mut rt = bar(4);
    let mark = info(&rt, "titlebar-working-dot");
    let words = info(&rt, "titlebar-running-words");
    assert_eq!(words.text.as_deref(), Some("4 running"));
    assert_eq!(words.text_color, Some(words_ink));
    as_wide(words.rect[2], fonts().measure("4 running", mono(size), 1.0).0, "mono caption");
    assert_eq!((mark.rect[2], mark.rect[3], mark.fill), (dot, dot, live));
    close(words.rect[0] - right(mark.rect), gap, "6 between the dot and the words");
    let alpha = |rt: &Runtime<State>| painted(rt, info(rt, "titlebar-working-dot").rect).expect("the dot").0[3];
    assert!((alpha(&rt) - 1.0).abs() < 0.05, "starts whole: {}", alpha(&rt));
    for _ in 0..48 {
        rt.frame(1.0 / 60.0);
    }
    assert!((alpha(&rt) - low).abs() < 0.05, "half way through 1.6s: {}", alpha(&rt));
    for _ in 0..48 {
        rt.frame(1.0 / 60.0);
    }
    assert!((alpha(&rt) - 1.0).abs() < 0.05, "whole again at 1.6s: {}", alpha(&rt));
}

// TitleBar.tsx: nothing is said of running turns while none run (`runningCount > 0 &&`).
#[test]
fn nothing_running_says_nothing() {
    let rt = bar(0);
    assert!(rt.elements().iter().all(|e| e.key.as_deref() != Some("titlebar-running")
        && !e.text.as_deref().is_some_and(|t| t.ends_with("running"))));
}
