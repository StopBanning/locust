//! TerminalToggle.tsx at 3f8b2e0b2, drawn: the toggle as `.lc-headicon` (shell.css:15856-15889 at that commit, written
//! beside each value: the repository's copy has moved) paints it, laid out and read back. Electron's cases for its name,
//! pressed state and refusal are in head_icons_tests.rs and terminal_first_tests.rs; these measure what its rule decides.
use super::*;
use serde_json::Value;

thread_local! {
    static DARK: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

fn drawn(s: &State, _: &mut rune::Cx<State>) -> El {
    row().padding(20.).child(crate::terminal_panel::toggle(s, &Palette::new(DARK.with(|d| d.get()))))
}

fn toggle(dark: bool, open: bool) -> rune::Runtime<State> {
    let mut s = State::default();
    s.terminal.open = open;
    DARK.with(|d| d.set(dark));
    let mut rt = rune::Runtime::new(s, drawn, (200.0, 100.0), rune::Env::new(dark, 1.0));
    rt.frame(0.0);
    rt
}

fn info(rt: &rune::Runtime<State>) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some("terminal-toggle")).expect("the toggle")
}

/// A token written as `rgba(r, g, b, a)` in tokens.css, as Rune holds it.
fn rgba(r: f32, g: f32, b: f32, a: f32) -> Color {
    let d = rune::color::srgb_decode;
    Color { r: d(r / 255.0), g: d(g / 255.0), b: d(b / 255.0), a }
}

fn near(got: [f32; 4], want: Color) -> bool {
    let w = want.premul(1.0);
    (0..4).all(|k| (got[k] - w[k]).abs() < 3e-3)
}

/// The glyph's painted ink, straight, from the paint inside the toggle that is not its ground.
fn ink(rt: &rune::Runtime<State>) -> [f32; 3] {
    let t = info(rt).rect;
    let glyph = rt
        .instances
        .iter()
        .filter(|i| i.rect[0] > t[0] + 1.0 && i.rect[1] > t[1] + 1.0 && i.rect[0] + i.rect[2] < t[0] + t[2] - 1.0 && i.fill[3] > 0.0)
        .max_by(|a, b| a.fill[3].total_cmp(&b.fill[3]))
        .expect("the glyph paints");
    let f = glyph.fill;
    [f[0] / f[3], f[1] / f[3], f[2] / f[3]]
}

fn same_ink(got: [f32; 3], want: Color) -> bool {
    (got[0] - want.r).abs() < 0.02 && (got[1] - want.g).abs() < 0.02 && (got[2] - want.b).abs() < 0.02
}

/// The paint that covers the toggle's own square, if any.
fn ground(rt: &rune::Runtime<State>) -> Option<[f32; 4]> {
    let t = info(rt).rect;
    rt.instances.iter().find(|i| (0..4).all(|k| (i.rect[k] - t[k]).abs() < 0.75) && i.fill[3] > 0.0).map(|i| i.fill)
}

fn settle(rt: &mut rune::Runtime<State>) {
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
}

fn node<'a>(tree: &'a Value, key: &str) -> Option<&'a Value> {
    if tree["key"] == key {
        return Some(tree);
    }
    tree["children"].as_array()?.iter().find_map(|c| node(c, key))
}

struct Back;
impl Drop for Back {
    fn drop(&mut self) {
        locust_core::org_policy::use_policy_on_this_thread(None);
    }
}

/// `.lc-headicon { width: 30px; height: 30px; border-radius: var(--lc-radius-control) }` (shell.css:15856-15869;
/// tokens.css:583 `7px`) around `<Icon name="terminal" size={15} />` (TerminalToggle.tsx:16), the glyph in the middle.
#[test]
fn the_toggle_is_thirty_square_with_a_fifteen_glyph_in_the_middle_and_the_control_radius() {
    let _back = Back;
    locust_core::org_policy::use_policy_on_this_thread(None);
    let rt = toggle(true, false);
    let t = info(&rt);
    assert!((t.rect[2] - 30.0).abs() < 0.01 && (t.rect[3] - 30.0).abs() < 0.01, "{:?}", t.rect);
    assert!((t.radius - 7.0).abs() < 1e-3, "radius {}", t.radius);
    let glyph = rt.elements().into_iter().find(|e| e.parent.is_some() && (e.rect[2] - 15.0).abs() < 0.01 && (e.rect[3] - 15.0).abs() < 0.01).expect("a 15 glyph");
    assert!((glyph.rect[0] + 7.5 - (t.rect[0] + 15.0)).abs() < 0.5 && (glyph.rect[1] + 7.5 - (t.rect[1] + 15.0)).abs() < 0.5, "centred");
}

/// `.lc-headicon { background: transparent; color: var(--lc-text-muted) }` and `:hover:not(:disabled) { background:
/// var(--lc-hover-surface); color: var(--lc-text-primary) }` (shell.css:15864-15874; tokens.css:260 `#8b9190`, :846
/// `#5f6563`, :698 `rgba(255, 255, 255, 0.06)`, :919 `rgba(28, 30, 29, 0.05)`, :255 `#f2efe9`, :842 `#1c1e1d`).
#[test]
fn at_rest_it_is_bare_in_muted_ink_and_under_the_pointer_the_hover_surface_in_primary() {
    let _back = Back;
    locust_core::org_policy::use_policy_on_this_thread(None);
    for (dark, muted, primary, hover) in [
        (true, "#8b9190", "#f2efe9", rgba(255.0, 255.0, 255.0, 0.06)),
        (false, "#5f6563", "#1c1e1d", rgba(28.0, 30.0, 29.0, 0.05)),
    ] {
        let mut rt = toggle(dark, false);
        assert!(ground(&rt).is_none(), "dark {dark}: no ground at rest");
        assert!(same_ink(ink(&rt), color(muted)), "dark {dark}: muted at rest, {:?}", ink(&rt));
        let t = info(&rt).rect;
        rt.pointer_move(t[0] + 15.0, t[1] + 15.0);
        settle(&mut rt);
        let lit = ground(&rt).unwrap_or_else(|| panic!("dark {dark}: nothing under the pointer"));
        assert!(near(lit, hover), "dark {dark}: {lit:?}");
        assert!(same_ink(ink(&rt), color(primary)), "dark {dark}: primary under the pointer, {:?}", ink(&rt));
    }
}

/// `.lc-headicon.is-active { background: var(--lc-hover-surface-strong); color: var(--lc-text-primary) }`
/// (shell.css:15876-15879; tokens.css:739 `rgba(255, 255, 255, 0.07)`, :942 `rgba(28, 30, 29, 0.07)`).
#[test]
fn open_it_has_the_strong_hover_surface_in_primary_ink() {
    let _back = Back;
    locust_core::org_policy::use_policy_on_this_thread(None);
    for (dark, primary, strong) in [(true, "#f2efe9", rgba(255.0, 255.0, 255.0, 0.07)), (false, "#1c1e1d", rgba(28.0, 30.0, 29.0, 0.07))] {
        let rt = toggle(dark, true);
        let g = ground(&rt).unwrap_or_else(|| panic!("dark {dark}: open, it has a ground"));
        assert!(near(g, strong), "dark {dark}: {g:?}");
        assert!(same_ink(ink(&rt), color(primary)), "dark {dark}: {:?}", ink(&rt));
    }
}

/// `.lc-headicon:disabled { opacity: 0.4; cursor: default }` (shell.css:15881-15884) with `disabled={refusal !==
/// undefined}` (TerminalToggle.tsx:13): refused, it is at 40%, takes no focus, and a press does nothing.
#[test]
fn refused_it_is_at_forty_percent_takes_no_focus_and_a_press_does_nothing() {
    let _back = Back;
    locust_core::org_policy::use_policy_on_this_thread(Some(locust_core::org_policy::PolicyState {
        path: "/test/policy.json".into(),
        present: true,
        policy: [("terminal".to_string(), serde_json::json!(false))].into_iter().collect(),
        error: None,
    }));
    let mut rt = toggle(true, false);
    let t = info(&rt);
    assert!((t.opacity - 0.4).abs() < 1e-3, "opacity {}", t.opacity);
    assert!(!t.focusable, "no focus");
    rt.pointer_move(t.rect[0] + 15.0, t.rect[1] + 15.0);
    rt.pointer_down(t.rect[0] + 15.0, t.rect[1] + 15.0);
    rt.pointer_up(t.rect[0] + 15.0, t.rect[1] + 15.0);
    settle(&mut rt);
    assert!(!rt.state.terminal.open);
    assert!(ground(&rt).is_none(), "no hover surface on a refused toggle");
}

/// `.lc-headicon:focus-visible { outline: 2px solid var(--lc-border-strong); outline-offset: 1px }`
/// (shell.css:15886-15889; tokens.css:238 `rgba(255, 255, 255, 0.11)`): from the keyboard, a 2-point ring 1 out.
#[test]
fn keyboard_focus_draws_a_two_point_ring_in_the_strong_border_one_out() {
    let _back = Back;
    locust_core::org_policy::use_policy_on_this_thread(None);
    let mut rt = toggle(true, false);
    rt.key(KeyEvent { key: Key::Tab, mods: rune::Mods::default() });
    settle(&mut rt);
    let t = info(&rt);
    assert!(t.focused && t.focus_visible, "Tab focuses it");
    let want = rgba(255.0, 255.0, 255.0, 0.11).premul(1.0);
    let ring = rt.instances.iter().find(|i| (i.params[0] - 2.0).abs() < 0.01 && (0..4).all(|k| (i.border[k] - want[k]).abs() < 3e-3));
    let ring = ring.unwrap_or_else(|| panic!("no 2-point ring in the strong border around {:?}", t.rect));
    // The ring's outer edge is 1 + 2 out from the toggle's edge.
    assert!((t.rect[0] - ring.rect[0] - 3.0).abs() < 0.5 && (ring.rect[2] - t.rect[2] - 6.0).abs() < 0.5, "ring {:?} around {:?}", ring.rect, t.rect);
}

/// `aria-keyshortcuts="Control+`"` (TerminalToggle.tsx:12): a reader is told the shortcut, not only the hover.
#[test]
fn a_reader_is_told_control_backquote() {
    let _back = Back;
    locust_core::org_policy::use_policy_on_this_thread(None);
    let rt = toggle(true, false);
    let tree = rt.accessibility_json();
    let n = node(&tree, "terminal-toggle").expect("in the tree");
    assert_eq!(n["shortcut"].as_str(), Some("Control+`"));
}

/// TerminalToggle.tsx:15 `onClick={onToggle}`: a press opens the terminal, and another hides it.
#[test]
fn a_press_opens_the_terminal_and_another_hides_it() {
    let _back = Back;
    locust_core::org_policy::use_policy_on_this_thread(None);
    let mut rt = toggle(true, false);
    let t = info(&rt).rect;
    for want in [true, false] {
        rt.pointer_move(t[0] + 15.0, t[1] + 15.0);
        rt.pointer_down(t[0] + 15.0, t[1] + 15.0);
        rt.pointer_up(t[0] + 15.0, t[1] + 15.0);
        settle(&mut rt);
        assert_eq!(rt.state.terminal.open, want);
    }
    rt.state.terminal.tabs.clear();
}
