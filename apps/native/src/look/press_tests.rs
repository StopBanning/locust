//! The shared pressed state and hover fades (`look::press`), on the builders the window draws with, in a window of
//! their own where nothing else moves: what each paints while the mouse is down, how fast that lets go, how the hover
//! wash comes and goes, and that the window asks for no frame once a fade is over.
//!
//! Electron: `tokens.css:585` (`--lc-motion-press: 120ms`), `:586` (`--lc-motion-hover: 140ms`), `:588`
//! (`--lc-ease: ease`); `shell.css:8867-8869` (`.lc-send:active` scale 0.94), `:706-708` (`.lc-button:active` scale
//! 0.98, which `.lc-segmented > .lc-button` inherits), `:10790-10792` (`.lc-dialog__close:active`, the one pressed
//! wash), `:15976` (`.lc-headicon` 140 ms), `:3624` (segments 140 ms). The under-box chips have no transition in
//! Electron (`:9104-9121`, `:25234-25254`): their 80 and 150 ms are Big Brother's (M2).
use super::*;
use crate::look::controls::{
    composer_route_chip, head_icon as head_icon_button, send_circle, Look, SendState,
};
use rune::{col, ElementInfo, Env, Runtime};

const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");
const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const STEP: f64 = 1.0 / 60.0;

#[derive(Clone, Copy)]
struct S {
    dark: bool,
    /// What the window's `on_hover_change` keeps for the chip, as `State::chip_hover` (thread_view.rs).
    chip_hover: bool,
}

fn view(s: &S, _: &mut rune::Cx<S>) -> El {
    let l = Look::new(s.dark);
    let segment = crate::settings_panel::components::segmented_choice(&l, "segment", "Wide", false)
        .on_press(|_: &mut S| {});
    let icon = head_icon(
        &l,
        head_icon_button(&crate::look::icons::ACTIVITY, "Activity", "Activity")
            .on_press(|_: &mut S| {}),
    )
    .key("head-icon");
    let chip = composer_route_chip(
        &l,
        None,
        "Model",
        None,
        "gpt-6",
        false,
        None,
        false,
        s.chip_hover,
        false,
    )
    .key("chip")
    .on_hover_change(|s: &mut S, over, _| s.chip_hover = over)
    .on_press(|_: &mut S| {});
    col()
        .padding(40.0)
        .gap(30.0)
        .child(
            send_circle(&l, SendState::Ready, "Send")
                .key("send")
                .on_press(|_: &mut S| {}),
        )
        .child(segment)
        .child(icon)
        .child(chip)
        .child(rune::row().key("away").w(60.0).h(30.0))
}

fn window(dark: bool) -> Runtime<S> {
    let mut rt = Runtime::new(
        S {
            dark,
            chip_hover: false,
        },
        view,
        (400.0, 500.0),
        Env::new(dark, 1.0),
    );
    rt.frame(0.0);
    for _ in 0..10 {
        rt.frame(STEP);
    }
    rt
}

fn info(rt: &Runtime<S>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("no {key}"))
}

fn centre(rt: &Runtime<S>, key: &str) -> (f32, f32) {
    let r = info(rt, key).rect;
    (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
}

/// Runs `seconds` of frames, a sixtieth at a time.
fn run(rt: &mut Runtime<S>, seconds: f64) {
    for _ in 0..(seconds / STEP).round() as usize {
        rt.frame(STEP);
    }
}

/// The premultiplied fills drawn on the element's rect, composited back to front (the chip's wash is a layer of its
/// own over the row), or nothing when none draws.
fn painted(rt: &Runtime<S>, key: &str) -> Option<[f32; 4]> {
    let r = info(rt, key).rect;
    rt.instances
        .iter()
        .filter(|i| (0..4).all(|k| (i.rect[k] - r[k]).abs() < 0.75) && i.fill[3] > 0.0)
        .map(|i| i.fill)
        .reduce(|under, over| std::array::from_fn(|k| over[k] + under[k] * (1.0 - over[3])))
}

/// The width the element's own instance draws at.
fn drawn_width(rt: &Runtime<S>, key: &str) -> f32 {
    let r = info(rt, key).rect;
    let (cx, cy) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.instances
        .iter()
        .filter(|i| {
            i.fill[3] > 0.0
                && ((i.rect[0] + i.rect[2] / 2.0) - cx).abs() < 0.5
                && ((i.rect[1] + i.rect[3] / 2.0) - cy).abs() < 0.5
        })
        .map(|i| i.rect[2])
        .fold(0.0, f32::max)
}

fn token_ms(name: &str) -> f32 {
    let line = TOKENS
        .lines()
        .find_map(|l| l.trim().strip_prefix(&format!("--lc-{name}: ")))
        .unwrap_or_else(|| panic!("{name}"));
    line.trim_end_matches(';')
        .strip_suffix("ms")
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("{name} is not ms"))
}

// case: tokens.css:585-588 (--lc-motion-press 120ms, --lc-motion-hover 140ms, --lc-ease); shell.css:20039, :15976,
// :3624 name --lc-motion-hover for the row, the header icon and a segment; shell.css:8867-8869 and :706-708 name the
// presses' scales.
#[test]
fn the_shared_times_and_scales_are_electrons() {
    assert_eq!(
        token_ms("motion-press") / 1000.0,
        motion::PRESS_RELEASE_SECONDS
    );
    assert_eq!(
        token_ms("motion-hover") / 1000.0,
        motion::CONVERSATION_ROW_HOVER_SECONDS
    );
    assert_eq!(
        token_ms("motion-hover") / 1000.0,
        motion::HEAD_ICON_HOVER_SECONDS
    );
    assert_eq!(
        token_ms("motion-hover") / 1000.0,
        motion::SEGMENT_HOVER_SECONDS
    );
    assert!(TOKENS.contains("--lc-ease: ease;"));
    let hover_transition = "transition: background var(--lc-motion-hover) var(--lc-ease), color var(--lc-motion-hover) var(--lc-ease)";
    for rule in [
        ".lc-conv {",
        ".lc-headicon {",
        ".lc-segmented > .lc-button {",
    ] {
        let body = &SHELL[SHELL
            .find(&format!("\n{rule}"))
            .unwrap_or_else(|| panic!("{rule}"))..];
        let body = &body[..body.find("\n}").unwrap()];
        assert!(
            body.contains(hover_transition),
            "{rule} fades its background on --lc-motion-hover"
        );
    }
    assert!(SHELL.contains(".lc-send:not(:disabled):active {\n  transform: scale(0.94);"));
    assert_eq!(motion::SEND_PRESS_SCALE, 0.94);
    assert!(SHELL.contains(".lc-button:active:not(:disabled) {\n  transform: scale(0.98);"));
    assert_eq!(motion::SEGMENT_PRESS_SCALE, 0.98);
    assert!(SHELL.contains(".lc-dialog__close:active {\n  background: var(--lc-lime-tint-strong);"));
}

// case: shell.css:10790-10792 (`.lc-dialog__close:active`, Electron's one pressed wash) beside tokens.css:684/725 and
// :905/928, where --lc-hover-surface-strong is a hundredth over --lc-hover-surface: the kit's pressed colour drew
// nothing anyone could see (Big Brother M1). Pressed must be a clear step over hover in both themes.
#[test]
fn the_pressed_wash_is_a_clear_step_over_the_hover_wash() {
    for dark in [true, false] {
        let l = Look::new(dark);
        let (hover, pressed) = (l.c("hover-surface"), l.c("lime-tint-strong"));
        assert!(
            pressed.a - hover.a >= 0.05,
            "dark {dark}: pressed {pressed:?} over hover {hover:?}"
        );
    }
}

// case: shell.css:15965-15983 (`.lc-headicon`, no `:active`) and :10790-10792; Big Brother M1. The header icon draws
// its pressed wash on the down, and the hover and press together show --lc-lime-tint-strong.
#[test]
fn a_header_icon_draws_its_pressed_wash_while_the_mouse_is_down_and_lets_go_over_120ms() {
    for dark in [true, false] {
        let mut rt = window(dark);
        let (x, y) = centre(&rt, "head-icon");
        rt.pointer_move(x, y);
        run(&mut rt, 0.3);
        let hovered = painted(&rt, "head-icon").expect("the hover wash");
        rt.pointer_down(x, y);
        rt.frame(STEP);
        let icon = info(&rt, "head-icon");
        assert!(
            icon.press > 0.99,
            "dark {dark}: lands on the down, {}",
            icon.press
        );
        let down = painted(&rt, "head-icon").unwrap();
        let want = Look::new(dark).c("lime-tint-strong");
        assert!(
            (down[3] - want.a).abs() < 2e-3,
            "dark {dark}: shows lime-tint-strong's {}, drew {down:?}",
            want.a
        );
        assert!(
            down[3] > hovered[3] + 0.05,
            "dark {dark}: a clear step over the hover"
        );
        rt.pointer_up(x, y);
        run(&mut rt, 0.06);
        let half = info(&rt, "head-icon").press;
        assert!(
            half > 0.05 && half < 0.95,
            "dark {dark}: on its way out at 60ms, {half}"
        );
        run(&mut rt, 0.08);
        assert_eq!(
            info(&rt, "head-icon").press,
            0.0,
            "dark {dark}: gone by 120ms"
        );
        assert!(
            (painted(&rt, "head-icon").unwrap()[3] - hovered[3]).abs() < 1e-3,
            "dark {dark}: the hover wash again"
        );
    }
}

// case: shell.css:8867-8869 (`.lc-send:not(:disabled):active { transform: scale(0.94) }`); tokens.css:585 for the
// release (Big Brother M1: out over ~120 ms; `.lc-send` names no transform transition).
#[test]
fn the_send_button_shrinks_to_94_percent_while_down_and_grows_back_over_120ms() {
    let mut rt = window(true);
    let rest = drawn_width(&rt, "send");
    let (x, y) = centre(&rt, "send");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(STEP);
    let down = drawn_width(&rt, "send");
    assert!(
        (down / rest - motion::SEND_PRESS_SCALE).abs() < 0.01,
        "{down} of {rest}"
    );
    rt.pointer_up(x, y);
    run(&mut rt, 0.03);
    let half = drawn_width(&rt, "send") / rest;
    assert!(
        half > motion::SEND_PRESS_SCALE + 0.005 && half < 0.995,
        "on its way back at 30ms: {half}"
    );
    run(&mut rt, 0.11);
    assert!(
        (drawn_width(&rt, "send") - rest).abs() < 0.01,
        "whole again by 120ms"
    );
}

// case: shell.css:706-708 (`.lc-button:active:not(:disabled) { transform: scale(0.98) }`), inherited by
// `.lc-segmented > .lc-button` (shell.css:3614-3625).
#[test]
fn a_segment_shrinks_to_98_percent_while_down_and_grows_back_over_120ms() {
    let mut rt = window(true);
    let (x, y) = centre(&rt, "segment");
    rt.pointer_move(x, y);
    run(&mut rt, 0.3);
    let rest = drawn_width(&rt, "segment");
    rt.pointer_down(x, y);
    rt.frame(STEP);
    let down = drawn_width(&rt, "segment");
    assert!(
        (down / rest - motion::SEGMENT_PRESS_SCALE).abs() < 0.005,
        "{down} of {rest}"
    );
    rt.pointer_up(x, y);
    run(&mut rt, 0.03);
    let half = drawn_width(&rt, "segment") / rest;
    assert!(
        half > motion::SEGMENT_PRESS_SCALE + 0.002 && half < 0.999,
        "on its way back at 30ms: {half}"
    );
    run(&mut rt, 0.11);
    assert!(
        (drawn_width(&rt, "segment") - rest).abs() < 0.01,
        "whole again by 120ms"
    );
}

// case: shell.css:3624 (`.lc-segmented > .lc-button` fades its background over --lc-motion-hover on --lc-ease).
#[test]
fn a_segment_fades_its_hover_in_and_out_over_140ms() {
    let mut rt = window(true);
    let (x, y) = centre(&rt, "segment");
    rt.pointer_move(x, y);
    run(&mut rt, 0.07);
    let half = info(&rt, "segment").hover;
    assert!(half > 0.05 && half < 0.95, "on its way at 70ms: {half}");
    run(&mut rt, 0.09);
    assert!(info(&rt, "segment").hover > 0.999, "full by 140ms");
    rt.pointer_move(5.0, 5.0);
    run(&mut rt, 0.07);
    let half = info(&rt, "segment").hover;
    assert!(half > 0.05 && half < 0.95, "on its way out at 70ms: {half}");
    run(&mut rt, 0.09);
    assert_eq!(info(&rt, "segment").hover, 0.0, "gone by 140ms");
}

// case: shell.css:15976 (`.lc-headicon` fades its background over --lc-motion-hover on --lc-ease), in and out.
#[test]
fn a_header_icon_fades_its_hover_in_and_out_over_140ms() {
    let mut rt = window(true);
    let (x, y) = centre(&rt, "head-icon");
    rt.pointer_move(x, y);
    run(&mut rt, 0.07);
    let half = info(&rt, "head-icon").hover;
    assert!(half > 0.05 && half < 0.95, "on its way at 70ms: {half}");
    run(&mut rt, 0.09);
    assert!(info(&rt, "head-icon").hover > 0.999, "full by 140ms");
    rt.pointer_move(5.0, 5.0);
    run(&mut rt, 0.07);
    let half = info(&rt, "head-icon").hover;
    assert!(half > 0.05 && half < 0.95, "on its way out at 70ms: {half}");
    run(&mut rt, 0.09);
    assert_eq!(info(&rt, "head-icon").hover, 0.0, "gone by 140ms");
}

// case: Big Brother M2 (no Electron transition: `.lc-control`, shell.css:9104-9121, and the under-box chips,
// shell.css:25234-25254): the model chip's wash is full at ~80 ms and gone ~150 ms after the pointer leaves.
#[test]
fn the_model_chip_fades_its_wash_in_over_80ms_and_out_over_150ms() {
    let mut rt = window(true);
    let (x, y) = centre(&rt, "chip");
    rt.pointer_move(x, y);
    run(&mut rt, 0.04);
    let half = info(&rt, "chip").hover;
    assert!(half > 0.05 && half < 0.95, "on its way at 40ms: {half}");
    run(&mut rt, 0.06);
    assert!(info(&rt, "chip").hover > 0.999, "full by 80ms");
    rt.pointer_move(5.0, 5.0);
    run(&mut rt, 0.1);
    let late = info(&rt, "chip").hover;
    assert!(
        late > 0.0 && late < 0.5,
        "still going out at 100ms, slower than it came in: {late}"
    );
    run(&mut rt, 0.07);
    assert_eq!(info(&rt, "chip").hover, 0.0, "gone by 150ms");
}

// case: shell.css:25247-25254 (the chip's --lc-chip-bg-hover) and :10790-10792; Big Brother M1. The chip draws its
// pressed wash on the down and lets go over 120 ms.
#[test]
fn the_model_chip_draws_its_pressed_wash_while_the_mouse_is_down() {
    let mut rt = window(false);
    let (x, y) = centre(&rt, "chip");
    rt.pointer_move(x, y);
    run(&mut rt, 0.3);
    let hovered = painted(&rt, "chip").expect("the hover wash");
    rt.pointer_down(x, y);
    rt.frame(STEP);
    assert!(info(&rt, "chip").press > 0.99);
    let down = painted(&rt, "chip").unwrap();
    assert!(
        (down[3] - Look::new(false).c("lime-tint-strong").a).abs() < 2e-3,
        "{down:?}"
    );
    assert!(down[3] > hovered[3] + 0.03);
    rt.pointer_up(x, y);
    run(&mut rt, 0.14);
    assert_eq!(info(&rt, "chip").press, 0.0, "gone by 120ms");
}

// case: the window draws nothing at rest (the lane's CPU rule); Rune's `Runtime::frame` returns whether anything is
// still moving, as stop_beam_ui_tests' idle composer reads it. After each fade and press ends, nothing asks to draw.
#[test]
fn once_every_fade_and_press_has_ended_the_window_asks_for_no_frame() {
    let mut rt = window(true);
    assert!(!rt.frame(STEP), "at rest before anything");
    // The send button has no hover of its own in the composer (shell.css:22249-22253 keeps its colours).
    for (key, hovers) in [
        ("send", false),
        ("segment", true),
        ("head-icon", true),
        ("chip", true),
    ] {
        let (x, y) = centre(&rt, key);
        rt.pointer_move(x, y);
        assert_eq!(
            rt.frame(STEP),
            hovers,
            "{key}: a hover fade asks for frames, and only one"
        );
        run(&mut rt, 0.2);
        assert!(!rt.frame(STEP), "{key}: at rest once the hover is in");
        rt.pointer_down(x, y);
        rt.frame(STEP);
        rt.pointer_up(x, y);
        assert!(rt.frame(STEP), "{key}: the release asks for frames");
        run(&mut rt, 0.2);
        assert!(!rt.frame(STEP), "{key}: at rest once the press has let go");
        let (ax, ay) = centre(&rt, "away");
        rt.pointer_move(ax, ay);
        assert_eq!(
            rt.frame(STEP),
            hovers,
            "{key}: the fade out asks for frames"
        );
        run(&mut rt, 0.2);
        assert!(!rt.frame(STEP), "{key}: at rest once the hover is out");
    }
}
