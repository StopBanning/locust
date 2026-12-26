//! Hover on the switch and the button, drawn in a window and read from what it paints.
//!
//! Electron: `button.lc-switch:hover:not(:disabled):not(.is-on) { background: var(--lc-switch-off-hover) }`
//! (apps/desktop/src/renderer/src/shell.css:18926-18928) on `transition: background 160ms var(--lc-ease-out)`
//! (shell.css:18923); `.lc-button:hover:not(:disabled) { background: var(--lc-hover-surface); border-color:
//! var(--lc-hover-border) }` (shell.css:701-704) on a 140ms `ease` (shell.css:698); both show the hand
//! (`cursor: pointer`, shell.css:18922, 697) and a disabled one the arrow (shell.css:3782-3785, 710-713).
use super::*;
use rune::{Cursor, ElementInfo, Env, Runtime};

#[derive(Clone, Copy)]
struct S {
    dark: bool,
    on: bool,
    disabled: bool,
}

fn view(s: &S, _: &mut rune::Cx<S>) -> El {
    let l = Look::new(s.dark);
    col()
        .padding(20.0)
        .gap(12.0)
        .child(switch(&l, s.on, "Scout", s.disabled).key("switch").on_press(|s: &mut S| s.on = !s.on))
        .child(button(&l, "Save", Tone::Neutral, s.disabled).key("button").on_press(|_: &mut S| {}))
        .child(primary_button(&l, "Send", s.disabled).key("primary").on_press(|_: &mut S| {}))
        // What Electron paints under the pointer, drawn plainly to read back in the same blend.
        .child(row().key("switch-lit").w(32.0).h(18.0).radius(999.0).fill(l.c("switch-off-hover")))
        .child(row().key("button-edge").w(60.0).h(30.0).radius(l.t.px("radius-control")).fill(l.c("bg-control")).border(1.0, l.c("hover-border")))
        .child(row().key("button-rest-edge").w(60.0).h(30.0).radius(l.t.px("radius-control")).fill(l.c("bg-control")).border(1.0, l.c("border-control")))
        .child(chip(&l, "30 days", false).key("off-chip").on_press(|_: &mut S| {}))
        .child(chip(&l, "90 days", true).key("on-chip").on_press(|_: &mut S| {}))
        .child(ghost_button(&l, "Cancel").key("ghost").on_press(|_: &mut S| {}))
        .child(deny_button(&l, "Deny").key("deny").on_press(|_: &mut S| {}))
        .child(row().key("away").w(60.0).h(30.0))
}

fn window(s: S) -> Runtime<S> {
    let mut rt = Runtime::new(s, view, (300.0, 400.0), Env::new(s.dark, 1.0));
    rt.frame(0.0);
    rt
}

fn info(rt: &Runtime<S>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

/// The instance the element's own fill and border draw in: (fill, border), premultiplied.
fn paint(rt: &Runtime<S>, key: &str) -> ([f32; 4], [f32; 4]) {
    let r = info(rt, key).rect;
    rt.instances
        .iter()
        .find(|i| (0..4).all(|k| (i.rect[k] - r[k]).abs() < 0.75) && i.fill[3] > 0.0)
        .map(|i| (i.fill, i.border))
        .unwrap_or_else(|| panic!("{key} draws nothing"))
}

fn near(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 2e-3)
}

fn point_at(rt: &mut Runtime<S>, key: &str) {
    let e = info(rt, key);
    rt.pointer_move(e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0);
    rt.frame(1.0 / 60.0);
}

fn run(rt: &mut Runtime<S>, seconds: f32) {
    for _ in 0..(seconds * 60.0).round() as usize {
        rt.frame(1.0 / 60.0);
    }
}

#[test]
fn an_off_switch_lightens_to_switch_off_hover_under_the_pointer_in_both_themes() {
    for dark in [true, false] {
        let mut rt = window(S { dark, on: false, disabled: false });
        let rest = paint(&rt, "switch").0;
        point_at(&mut rt, "switch");
        run(&mut rt, 0.3);
        let (lit, want) = (paint(&rt, "switch").0, paint(&rt, "switch-lit").0);
        assert!(near(lit, want), "dark {dark}: {lit:?}, Electron's {want:?}");
        assert!(!near(lit, rest), "dark {dark}: it changed");
        assert_eq!(rt.cursor(), Cursor::Pointer, "dark {dark}: the hand");
        point_at(&mut rt, "away");
        run(&mut rt, 0.3);
        assert!(near(paint(&rt, "switch").0, rest), "dark {dark}: back to switch-off");
    }
}

#[test]
fn the_switch_eases_over_160ms() {
    let mut rt = window(S { dark: true, on: false, disabled: false });
    let rest = paint(&rt, "switch").0;
    let lit = paint(&rt, "switch-lit").0;
    point_at(&mut rt, "switch");
    let early = paint(&rt, "switch").0;
    assert!(early[3] < lit[3] - 1e-3 && !near(early, lit), "not there at once: {early:?}");
    run(&mut rt, 0.05);
    let mid = paint(&rt, "switch").0;
    assert!(mid[3] > rest[3] + 1e-3 && mid[3] < lit[3] - 1e-3, "on its way: {mid:?}");
    run(&mut rt, 0.15);
    assert!(near(paint(&rt, "switch").0, lit), "there by 160ms");
}

#[test]
fn an_on_switch_and_a_disabled_one_keep_their_fill() {
    for (on, disabled) in [(true, false), (false, true)] {
        let mut rt = window(S { dark: true, on, disabled });
        let rest = paint(&rt, "switch").0;
        point_at(&mut rt, "switch");
        run(&mut rt, 0.3);
        assert!(near(paint(&rt, "switch").0, rest), "on {on}, disabled {disabled}");
        let want = if disabled { Cursor::Default } else { Cursor::Pointer };
        assert_eq!(rt.cursor(), want, "on {on}, disabled {disabled}");
    }
}

#[test]
fn a_button_lifts_its_border_to_hover_border_under_the_pointer() {
    for dark in [true, false] {
        let mut rt = window(S { dark, on: false, disabled: false });
        let rest = paint(&rt, "button").1;
        assert!(near(rest, paint(&rt, "button-rest-edge").1), "dark {dark}: border-control at rest");
        point_at(&mut rt, "button");
        run(&mut rt, 0.3);
        let (lit, want) = (paint(&rt, "button").1, paint(&rt, "button-edge").1);
        assert!(near(lit, want), "dark {dark}: {lit:?}, Electron's hover-border {want:?}");
        assert!(info(&rt, "button").hover > 0.99, "dark {dark}: the hover surface too");
        assert_eq!(rt.cursor(), Cursor::Pointer, "dark {dark}: the hand");
        point_at(&mut rt, "away");
        run(&mut rt, 0.3);
        assert!(near(paint(&rt, "button").1, rest), "dark {dark}: back to border-control");
    }
}

#[test]
fn the_button_border_eases_over_140ms() {
    let mut rt = window(S { dark: true, on: false, disabled: false });
    let (rest, lit) = (paint(&rt, "button").1, paint(&rt, "button-edge").1);
    point_at(&mut rt, "button");
    run(&mut rt, 0.05);
    let mid = paint(&rt, "button").1;
    assert!(mid[3] > rest[3] + 1e-3 && mid[3] < lit[3] - 1e-3, "on its way: {mid:?}");
    run(&mut rt, 0.15);
    assert!(near(paint(&rt, "button").1, lit));
}

#[test]
fn a_disabled_button_keeps_its_border_and_shows_the_arrow() {
    let mut rt = window(S { dark: true, on: false, disabled: true });
    let rest = paint(&rt, "button").1;
    point_at(&mut rt, "button");
    run(&mut rt, 0.3);
    assert!(near(paint(&rt, "button").1, rest));
    assert_eq!(rt.cursor(), Cursor::Default);
    point_at(&mut rt, "primary");
    assert_eq!(rt.cursor(), Cursor::Default, "a disabled primary button too");
}

// Electron shell.css:11315–11336 and tokens.css:599–602; What's New uses the
// primary button (WhatsNew.tsx:116–118). Read both CSS times from the referee.
const SHELL_170: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS_170: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

fn seconds(name: &str) -> f32 {
    TOKENS_170.lines().find_map(|l| l.trim().strip_prefix(&format!("--lc-{name}: "))).unwrap()
        .strip_suffix("ms;").unwrap().parse::<f32>().unwrap() / 1000.0
}

#[test]
fn the_primary_button_eases_to_its_active_scale_and_back_without_a_spring() {
    let css = SHELL_170.split_once(".lc-primarybutton:active:not(:disabled) {").unwrap().1;
    let active = css.split_once("scale(").unwrap().1.split_once(')').unwrap().0.parse::<f32>().unwrap();
    assert!(SHELL_170.contains("transform var(--lc-motion-press) var(--lc-ease)"));
    let mut rt = window(S { dark: true, on: false, disabled: false });
    let (x, y) = rt.find("primary").unwrap();
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    let early = info(&rt, "primary").scale;
    assert!(active + 0.001 < early && early < 1.0, "CSS transitions toward active: {early}");
    run(&mut rt, seconds("motion-press"));
    assert!((info(&rt, "primary").scale - active).abs() < 0.0001);
    rt.pointer_up(x, y);
    run(&mut rt, seconds("motion-press") / 2.0);
    let mid = info(&rt, "primary").scale;
    assert!(active + 0.001 < mid && mid < 1.0, "CSS transitions back toward rest: {mid}");
    run(&mut rt, seconds("motion-press") / 2.0 + 1.0 / 60.0);
    assert_eq!(info(&rt, "primary").scale, 1.0);
}

#[test]
fn the_primary_button_hover_uses_the_background_transition_in_both_directions() {
    for dark in [false, true] {
        let mut rt = window(S { dark, on: false, disabled: false });
        let rest = paint(&rt, "primary").0;
        point_at(&mut rt, "primary");
        let early = paint(&rt, "primary").0;
        run(&mut rt, seconds("motion-hover"));
        let lit = paint(&rt, "primary").0;
        assert!(near(lit, Look::new(dark).c("primary-bg-hover").premul(1.0)));
        assert!(!near(early, rest) && !near(early, lit), "in flight on entry: {early:?}");
        point_at(&mut rt, "away");
        let early = paint(&rt, "primary").0;
        assert!(!near(early, rest) && !near(early, lit), "in flight on exit: {early:?}");
        run(&mut rt, seconds("motion-hover"));
        assert!(near(paint(&rt, "primary").0, rest));
    }
}

// Screens.tsx:1135–1160 mounts the retention pills. The selected .lc-chip.is-on
// comes after the equally specific :hover rule (shell.css:16033–16053).
#[test]
fn an_unselected_retention_chip_fades_and_a_selected_one_keeps_its_tint() {
    let css = SHELL_170;
    assert!(css.find(".lc-chip:hover {").unwrap() < css.find(".lc-chip.is-on {").unwrap());
    for dark in [false, true] {
        let mut rt = window(S { dark, on: false, disabled: false });
        let t = seconds("motion-hover");
        let selected = paint(&rt, "on-chip").0;
        point_at(&mut rt, "off-chip");
        let early = info(&rt, "off-chip").hover;
        assert!(early > 0.0 && early < 1.0, "the retention pill is still fading: {early}");
        run(&mut rt, t);
        assert!(near(paint(&rt, "off-chip").0, Look::new(dark).c("bg-selected").premul(1.0)));
        point_at(&mut rt, "on-chip");
        run(&mut rt, t);
        assert!(near(paint(&rt, "on-chip").0, selected), "is-on wins over hover");
        let (x, y) = rt.find("on-chip").unwrap();
        rt.pointer_down(x, y);
        rt.frame(1.0 / 60.0);
        assert_eq!(info(&rt, "on-chip").scale, 1.0, "Electron has no authored active transform for this class");
    }
}

#[test]
fn an_ordinary_button_does_not_tween_its_active_transform() {
    // .lc-button transitions background/border only, shell.css:686–708.
    let css = SHELL_170.split_once(".lc-button:active:not(:disabled) {").unwrap().1;
    let active = css.split_once("scale(").unwrap().1.split_once(')').unwrap().0.parse::<f32>().unwrap();
    let mut rt = window(S { dark: true, on: false, disabled: false });
    let (x, y) = rt.find("button").unwrap();
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.0);
    assert!((info(&rt, "button").scale - active).abs() < 0.0001);
    rt.pointer_move(x + 160.0, y);
    rt.pointer_up(x + 160.0, y);
    rt.frame(0.0);
    assert_eq!(info(&rt, "button").scale, 1.0);
}

// `.lc-ghostbutton:hover` lifts its border too (shell.css:11285–11288); `.lc-denybutton:hover` does not (:15260).
#[test]
fn the_ghost_button_lifts_its_border_and_the_deny_button_keeps_its_red_one() {
    for dark in [true, false] {
        let l = Look::new(dark);
        let mut rt = window(S { dark, on: false, disabled: false });
        for (key, rest, lit) in [("ghost", "border-strong", "hover-border"), ("deny", "red-border", "red-border")] {
            let edge = |rt: &Runtime<S>| {
                let r = info(rt, key).rect;
                rt.instances.iter().find(|i| (0..4).all(|k| (i.rect[k] - r[k]).abs() < 0.75) && i.border[3] > 0.0)
                    .unwrap_or_else(|| panic!("{key} has a border")).border
            };
            assert!(near(edge(&rt), l.c(rest).premul(1.0)), "dark {dark}: {key} at rest");
            point_at(&mut rt, key);
            run(&mut rt, 0.3);
            assert!(near(edge(&rt), l.c(lit).premul(1.0)), "dark {dark}: {key} under the pointer");
        }
    }
}

// .lc-ghostbutton (shell.css:11272–11288) and .lc-denybutton
// (:15248–15265) fade backgrounds, neither authors an active transform.
#[test]
fn the_ghost_and_deny_buttons_fade_their_wash_without_an_active_scale() {
    for dark in [false,true] {
        let l = Look::new(dark);
        let mut rt = window(S { dark, on: false, disabled: false });
        for (key, role) in [("ghost", "hover-surface-strong"), ("deny", "red-tint")] {
            point_at(&mut rt, key);
            run(&mut rt, seconds("motion-hover") / 4.0);
            let mid = info(&rt, key).hover;
            assert!(mid > 0.05 && mid < 0.95, "{key}: hover must be mid-transition: {mid}");
            run(&mut rt, seconds("motion-hover"));
            assert!(near(paint(&rt, key).0, l.c(role).premul(1.0)));
            let (x,y) = rt.find(key).unwrap();
            rt.pointer_down(x,y);
            run(&mut rt, seconds("motion-press"));
            assert_eq!(info(&rt,key).scale, 1.0, "{key} has no authored active transform");
            rt.pointer_move(295.0,395.0);
            rt.pointer_up(295.0,395.0);
            run(&mut rt, seconds("motion-hover"));
        }
    }
}

#[test]
fn switch_track_crossfades_both_ways_and_keeps_its_ring_and_checked_value() {
    use rune::accesskit::{Role, Toggled};
    let look = Look::new(true);
    let mut rt = window(S { dark: true, on: false, disabled: false });
    let draw = |rt: &Runtime<S>, on| {
        let switch = info(rt, "switch");
        let ink = info(rt, "switch-track-on-ink");
        // shell.css:18802–18819 and tokens.css:1007–1015.
        assert_eq!(switch.rect[2..], [32.0, 18.0]);
        assert_eq!(ink.rect, switch.rect);
        assert_eq!(ink.radius, switch.radius);
        let ring = rt.presented_pose("switch-track-ring").unwrap();
        assert!(ring.shadows().iter().any(|s| s.inset && s.spread == 0.5 && s.color == look.c("border-hairline")));
        let tree = rt.accessibility_tree();
        let (_, node) = tree.nodes.iter().find(|(_, n)| n.role() == Role::Switch && n.label() == Some("Scout")).unwrap();
        assert_eq!(node.toggled(), Some(if on { Toggled::True } else { Toggled::False }));
        ink.opacity
    };
    rt.settle_all();
    rt.frame(0.0);
    assert_eq!(draw(&rt, false), 0.0);
    for on in [true, false] {
        let (x, y) = rt.find("switch").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        rt.frame(0.08);
        let halfway = draw(&rt, on);
        assert!(halfway > 0.0 && halfway < 1.0, "{halfway}");
        rt.settle_all();
        rt.frame(0.0);
        assert_eq!(draw(&rt, on), if on { 1.0 } else { 0.0 });
    }
}

#[test]
fn job231_the_primary_has_the_transparent_layout_edge_and_point_38_disabled_ink(){
    for dark in [true,false] {
        let mut rt=window(S{dark,on:false,disabled:false});
        let button=info(&rt,"primary");
        let words=rt.elements().into_iter().find(|e|e.text.as_deref()==Some("Send")).unwrap();
        assert_eq!(button.border,Color::TRANSPARENT);
        assert_eq!(button.border_width,1.0);
        assert_eq!(button.rect[3],32.0);
        assert!((words.rect[0]-button.rect[0]-17.0).abs()<0.6,"the invisible edge is in the layout");
        rt.update(|s,_|s.disabled=true);rt.settle_all();rt.frame(0.016);
        assert!((info(&rt,"primary").opacity-0.38).abs()<0.001);
        assert!(!info(&rt,"primary").focusable);
    }
}

#[test]
fn job231_board_controls_grow_only_when_their_own_words_need_to_wrap(){
    let mut rt=Runtime::new((),|_,_|{
        let l=Look::new(true);
        // Rune fills the root with the window; measure the actual narrow
        // card nested inside it, not a nominal width applied to the root.
        row().child(col().key("board-card").w(125.0).gap(5.0)
            .child(primary_button_wrapped(&l,"A very long unbrokenlabelwhichmustwrap",false).key("board-primary"))
            .child(ghost_button_wrapped(&l,"A very long unbrokenlabelwhichmustwrap").key("board-ghost"))
            .child(primary_button_wrapped(&l,"OK",false).key("board-short")))
    },(300.0,500.0),Env::new(true,1.0));
    rt.frame(0.016);rt.settle_all();rt.frame(0.016);
    let find=|key:&str|rt.elements().into_iter().find(|e|e.key.as_deref()==Some(key)).unwrap();
    assert_eq!(find("board-card").rect[2],125.0);
    for key in ["board-primary","board-ghost"] {
        let b=find(key);
        assert!(b.rect[2]<=125.5&&b.rect[3]>32.5,"{key} {:?}",b.rect);
    }
    assert_eq!(find("board-short").rect[3],32.0);
}
