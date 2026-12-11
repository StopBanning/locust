//! The real application's focus callback and face poll, paired with Rune's visibility input.

use crate::{State, Teammate};
use rune::{Env, Runtime};

fn window() -> Runtime<State> {
    let mut s = State::default();
    s.layout_pref = "wide".into();
    s.browser.initialized = true;
    crate::apply_team(
        &mut s,
        ["tm_presence_wren", "tm_presence_sable"].into_iter().map(|id| Teammate {
            id: id.into(), name: id.into(), role: String::new(),
            runtime: Some("codex".into()), model: None, account: None, busy: true,
            runs_in: "ask".into(), folder: None,
        }).collect(),
    );
    let mut rt = Runtime::new(s, crate::view, (1100.0, 780.0), Env::new(true, 1.0));
    rt.poll = Some(crate::poll);
    rt
}

fn step(rt: &mut Runtime<State>, frames: usize) {
    for _ in 0..frames { rt.frame(1.0 / 60.0); }
}

fn poses(rt: &Runtime<State>) -> [String; 2] {
    ["roster-tm_presence_wren", "roster-tm_presence_sable"].map(|slot| {
        assert!(rt.presented(&format!("bot-{slot}")).is_some(), "the actual face is drawn");
        format!("{:?}", rt.state.bot_stage.drawn_pose(slot).expect("mounted live face"))
    })
}

// Electron a-face-rests-behind-other-windows.test.ts:151–168; windowPresence.ts:52–60.
// case: is away on blur, back on focus, and away while hidden, telling every watcher each time
#[test]
fn real_window_blur_focus_and_hide_reach_both_face_slots() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    let mut rt = window();
    rt.window_focus(true);
    step(&mut rt, 15);
    assert!(rt.state.window_focused);
    assert!(rt.state.bot_stage.wake_count() > 0, "moving faces have a wake");
    rt.window_focus(false);
    step(&mut rt, 1);
    assert!(!rt.state.window_focused, "the app root receives blur");
    let paused_wakes = rt.state.bot_stage.wake_count();
    let paused_pose = poses(&rt);
    step(&mut rt, 24);
    assert_eq!(rt.state.bot_stage.wake_count(), paused_wakes, "blur stops face wakes");
    assert_eq!(poses(&rt), paused_pose, "both faces hold their poses while blurred");

    rt.window_focus(true);
    step(&mut rt, 24);
    assert!(rt.state.window_focused, "the app root receives focus");
    assert!(rt.state.bot_stage.wake_count() > paused_wakes, "focus resumes wakes");
    for (resumed, held) in poses(&rt).into_iter().zip(paused_pose) {
        assert_ne!(resumed, held, "both faces resume after focus");
    }

    rt.set_live_visible(false);
    let hidden_wakes = rt.state.bot_stage.wake_count();
    let hidden_pose = poses(&rt);
    step(&mut rt, 24);
    assert_eq!(rt.state.bot_stage.wake_count(), hidden_wakes, "hidden key window schedules no face wakes");
    assert_eq!(poses(&rt), hidden_pose, "both faces hold while hidden");
    rt.set_live_visible(true);
    step(&mut rt, 24);
    assert!(rt.state.bot_stage.wake_count() > hidden_wakes, "show resumes the face clock");
    for (resumed, held) in poses(&rt).into_iter().zip(hidden_pose) {
        assert_ne!(resumed, held, "both faces resume after show");
    }
}

// Electron a-face-rests-behind-other-windows.test.ts:182–188; windowPresence.ts:33–51.
// case: reads the window as it is when first asked, so a focus change that came first is not missed
#[test]
fn first_mount_honors_a_focus_event_delivered_before_the_view_exists() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    let mut rt = window();
    rt.state.keychain_asking = true; // The visible startup note wraps the old app root.
    rt.window_focus(false);
    step(&mut rt, 1);
    assert!(!rt.state.window_focused, "a first blur reaches the root on mount");
    let first = poses(&rt);
    step(&mut rt, 24);
    assert_eq!(rt.state.bot_stage.wake_count(), 0, "a first background frame starts no face clock");
    assert_eq!(poses(&rt), first, "the faces already draw, but hold on their first pose");
}

// Electron a-face-rests-behind-other-windows.test.ts:200–204; windowPresence.ts:39–40,64–68.
// case: is in front where there is no window at all, as in a server render
#[test]
fn the_headless_draw_has_no_away_mark_without_a_native_window() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    let mut rt = window();
    step(&mut rt, 1);
    assert!(rt.state.window_focused, "the headless initial state defaults to in front");
    let first = poses(&rt);
    step(&mut rt, 24);
    assert!(rt.state.bot_stage.wake_count() > 0, "headless drawing isn't held as if blurred");
    for (moved, first) in poses(&rt).into_iter().zip(first) {
        assert_ne!(moved, first, "both headless faces can advance");
    }
}
