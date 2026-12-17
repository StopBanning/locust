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

// Electron a-face-rests-behind-other-windows.test.ts:170–180;
// windowPresence.ts:29–43 and shell.css:496–510 pause rather than remove the animation.
// case: marks the root while it is away, which is what holds every CSS animation
#[test]
fn the_real_window_root_holds_wall_and_scrubbable_loops_then_rebases_on_return() {
    fn view(s: &State, cx: &mut rune::Cx<State>) -> rune::El {
        let wall = rune::Cycle { period: 2.0, phase: 0.0, stops: &[(0.0, 0.4), (0.5, 1.0), (1.0, 0.4)], still: 1.0, fps: 30.0 };
        // Add visible probes without replacing the application's real root focus handler.
        crate::view(s, cx)
            .child(rune::el().key("wall-clock").size(20.0, 20.0).absolute(50.0, 120.0)
                .fill(rune::Color::WHITE).cycle(wall))
            .child(rune::el().key("scrub-clock").size(20.0, 20.0).absolute(80.0, 120.0)
                .fill(rune::Color::WHITE).time_scale(0.5)
                .looping(rune::LoopSpec::slide(2.0, [0.0, 0.0], [0.0, 1.0]).easing(rune::Easing::LINEAR)))
            .child(rune::text(s.status.clone()).key("streamed-change").absolute(50.0, 170.0))
    }
    let _engine = locust_core::native::hooks::no_saved_rules();
    let make = || {
        let mut s = State::default();
        s.browser.initialized = true;
        Runtime::new(s, view, (1100.0, 780.0), Env::new(true, 1.0))
    };
    let mut rt = make();
    let mut always_front = make();
    for rt in [&mut rt, &mut always_front] {
        rt.window_focus(true);
        rt.frame(0.0);
        step(rt, 24);
    }
    fn probes(rt: &Runtime<State>) -> (f32, f32) {
        (rt.presented("wall-clock").expect("wall sample").1,
         rt.presented("scrub-clock").expect("scrubbable translation").0[1])
    }
    let held = probes(&rt);
    assert!(!rt.ambient_away());
    rt.window_focus(false);
    rt.update(|s, _| s.status = "streamed while away".into());
    step(&mut rt, 47);
    assert!(rt.ambient_away() && !rt.state.window_focused, "the installed root receives blur and holds");
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("streamed-change")
        && e.text.as_deref() == Some("streamed while away")), "updates can paint while ambient animation holds");
    let blurred = probes(&rt);
    assert!((blurred.0 - held.0).abs() < 0.0001, "wall opacity holds on a data redraw");
    assert!((blurred.1 - held.1).abs() < 0.05, "the scaled slide holds on a data redraw");
    assert_eq!(rt.wake_deadline(), None, "no ambient frame scheduled while away");
    // Hidden while key: a focus receipt alone cannot unpause until the drawable returns.
    rt.set_live_visible(false);
    rt.window_focus(true);
    step(&mut rt, 19);
    assert!(rt.ambient_away() && rt.state.window_focused, "key but occluded is still away");
    assert_eq!(probes(&rt), blurred, "occluded samples remain parked even when key");
    rt.set_live_visible(true);
    rt.frame(0.0);
    assert!(!rt.ambient_away(), "the focus and visibility edges are both clear");
    assert!((probes(&rt).0 - blurred.0).abs() < 0.0001, "the return frame does not skip the wall phase");
    assert!((probes(&rt).1 - blurred.1).abs() < 0.05, "the return frame does not skip the scaled slide phase");
    step(&mut rt, 12);
    step(&mut always_front, 12);
    let (wall, slide) = probes(&rt);
    let (control_wall, control_slide) = probes(&always_front);
    assert!((wall - control_wall).abs() < 0.0001 && (slide - control_slide).abs() < 0.05,
        "on return both clocks traverse only the time spent present");
    assert!((wall - held.0).abs() > 0.01 && (slide - held.1).abs() > 0.05);
    assert!(!always_front.ambient_away(), "the epoch belongs to this window alone");
}
