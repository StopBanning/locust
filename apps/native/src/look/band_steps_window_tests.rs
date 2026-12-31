//! speed-3 row 1: a working row's band and the live word's sweep stand on a grid of 50 ms steps of the window's clock.
//! The window holds one wake a step however many polls ask (`working_shimmer::next_step_wake`), and its poll reports a
//! change only when the step moved. Before, every poll asked a wake 50 ms on and reported a change, so each frame
//! between two steps (a hover, a landing reply) started a chain of wakes of its own, and a window with a running row
//! framed and rebuilt itself up to 60 times a second (row 0's measure: 40 to 60 commits a second, 21-33% of one core).
use super::*;
use crate::lane_running_window_measure_tests::{next_frame, step, window};
use crate::working_shimmer::{next_step_wake, on_step};
use rune::Runtime;

/// Frames the window as its host does, from `clock` for `secs` seconds of window time: (frames, commits).
fn run(rt: &mut Runtime<State>, clock: &mut f64, secs: f64, mut each: impl FnMut(&Runtime<State>)) -> (u32, u64) {
    let (start, commits, mut frames, mut animating) = (*clock, rt.stats.commits, 0, false);
    while *clock - start < secs {
        let at = next_frame(rt, *clock, animating);
        animating = step(rt, clock, at).2;
        frames += 1;
        each(rt);
    }
    (frames, rt.stats.commits - commits)
}

/// Frames the window until what its workers read at the start is in: each answer rebuilds it once, whenever it comes,
/// and on a busy computer that can be long after the first frames. Nothing new for 0.3 s of real time is at rest.
fn at_rest(rt: &mut Runtime<State>, clock: &mut f64) {
    let (deadline, mut still) = (std::time::Instant::now() + std::time::Duration::from_secs(30), 0);
    while still < 12 {
        assert!(std::time::Instant::now() < deadline, "the window kept rebuilding itself for 30 seconds");
        std::thread::sleep(std::time::Duration::from_millis(25));
        still = if run(rt, clock, 0.1, |_| {}).1 == 0 { still + 1 } else { 0 };
    }
}

/// The running row's actual glyph paint, sampled across every quad (not a per-letter tint).
fn title_colouring(rt: &Runtime<State>) -> Vec<[u8; 4]> {
    let ([x0, y0, w, h], _) = rt.presented("conversation-title-m_other").expect("the running row's title is drawn");
    let paint: Vec<_> = rt.instances
        .iter()
        .filter(|i| i.params[1] == rune::render::KIND_GLYPH
            && i.rect[0] >= x0 - 1.0 && i.rect[0] <= x0 + w + 1.0 && i.rect[1] >= y0 - 2.0 && i.rect[1] <= y0 + h + 2.0)
        .flat_map(|i| [0.125_f32, 0.3125, 0.5, 0.6875, 0.875].map(|x| {
            // glyph_band_paint.wgsl places a linear band in the quad's local x.
            // Quantize the resulting tint as before; sampling the constant base alone
            // would see no movement at all even when the actual highlight moves.
            let strength = (1.0 - (x - i.radii[0]).abs() * i.radii[1]).clamp(0.0, 1.0);
            std::array::from_fn(|c| {
                let ink = if i.radii[1] > 0.0 { i.fill[c] + (i.border[c] - i.fill[c]) * strength } else { i.fill[c] };
                (ink * 255.0).round() as u8
            })
        }))
        .collect();
    assert!(!paint.is_empty(), "the running title must contain painted glyphs");
    paint
}

/// The window not focused: a teammate's face moves only in a focused window, on a beat of its own (30 a second) that
/// frames the window without rebuilding it (speed-2 row 1). The status rail's green dot still pulses while a turn runs
/// (rail.rs, a Rune `Cycle` at 30 frames a second): its frames rebuild nothing either, but they are frames.
fn unfocused(mut rt: Runtime<State>) -> Runtime<State> {
    rt.update(|s, _| s.window_focused = false);
    rt.frame(0.0);
    rt
}

/// State A's frames and rebuilds over two seconds after half a second's start, with `extra` frames put in between two
/// steps first, as a hover's or a landing reply's come: no floor.
#[inline(never)]
fn after_extra_frames(extra: usize) -> (u32, u64) {
    let mut rt = unfocused(window("m_other", false));
    let mut clock = 0.0;
    at_rest(&mut rt, &mut clock);
    for _ in 0..extra {
        let wake = rt.wake_deadline().expect("the band asks for its next step");
        let at = (clock + 0.007).min(wake - 0.001).max(clock + 0.001);
        step(&mut rt, &mut clock, at);
        let at = next_frame(&rt, clock, false);
        step(&mut rt, &mut clock, at);
    }
    run(&mut rt, &mut clock, 2.0, |_| {})
}

#[test]
fn a_running_rows_band_frames_the_window_once_a_step_however_often_something_else_draws() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    let (frames, commits) = after_extra_frames(0);
    // The band's 20 steps a second are painted where they stand, with no rebuild of the window (perf pass, 11 Dec):
    // it once rebuilt the window at every step, 40 times in two seconds. That it still steps is
    // `the_band_steps_on_its_own_wake_at_each_50_ms_step`, read from the glyphs' paint.
    assert!(commits <= 2, "{commits} rebuilds in two seconds: the band's steps rebuilt the window");
    // Frames between steps (here three) start no chain of wakes of their own: the window frames as often after them
    // as it did with none. A wake asked from every poll took one extra frame to 60 frames a second, for good.
    let (frames_after, commits_after) = after_extra_frames(3);
    assert!(frames_after <= frames + 2, "{frames_after} frames in two seconds after three extra frames, {frames} with none: a wake chain came back");
    assert!(commits_after <= 2, "{commits_after} rebuilds in two seconds after three extra frames");

    focused_band_and_face();
}

// Keep this large window fixture in a separate stack frame. The earlier
// unfocused measurements have already dropped their fixtures when we call it.
#[inline(never)]
fn focused_band_and_face() {
    // Focused, Wren's face (Wren's row runs) frames the window on its own beat too; those frames rebuild nothing.
    let mut rt = window("m_other", false);
    let mut clock = 0.0;
    at_rest(&mut rt, &mut clock);
    let at = clock + 0.02;
    step(&mut rt, &mut clock, at);
    let (frames, commits) = run(&mut rt, &mut clock, 2.0, |_| {});
    assert!(u64::from(frames) > commits, "the face and the dot frame the focused window ({frames} frames)");
    assert!(commits <= 2, "{commits} rebuilds in two seconds of a focused window: the band's steps rebuilt it");
}

#[test]
fn a_frame_between_two_steps_rebuilds_nothing_for_the_band() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    let mut rt = unfocused(window("m_other", false));
    let mut clock = 0.0;
    at_rest(&mut rt, &mut clock);
    // Frame at the start of the step the band asked a wake for: the next step is 50 ms on.
    let at = rt.state.band_wake.expect("the band asked for a step") as f64 * crate::working_shimmer::FRAME_MS as f64 / 1000.0;
    step(&mut rt, &mut clock, at);
    let asked = rt.state.band_wake;
    let (commits, drawn) = (rt.stats.commits, title_colouring(&rt));
    let at = clock + 0.01;
    step(&mut rt, &mut clock, at);
    assert_eq!(rt.stats.commits, commits, "a frame inside a step polls, and the band has not moved");
    assert_eq!(title_colouring(&rt), drawn);
    assert_eq!(rt.state.band_wake, asked, "and asks no wake of its own: the step's one stands");
}

#[test]
fn the_band_still_moves_and_stands_still_under_less_motion() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    let mut rt = window("m_other", false);
    let mut clock = 0.0;
    let mut colourings = std::collections::HashSet::new();
    run(&mut rt, &mut clock, 2.0, |rt| {
        colourings.insert(title_colouring(rt));
    });
    assert!(colourings.len() >= 10, "the band passed through {} colourings of the title in two seconds", colourings.len());

    let mut still = window("m_other", false);
    still.set_system_reduced_motion(true);
    let mut clock = 0.0;
    still.frame(0.0);
    // Rune fades a colour change briefly under less motion: the title settles first.
    for _ in 0..20 {
        let at = clock + 0.05;
        step(&mut still, &mut clock, at);
    }
    let mut colourings = std::collections::HashSet::new();
    // No wake comes for a still band: the host frames every 50 ms here regardless, and nothing moves.
    for _ in 0..40 {
        let at = clock + 0.05;
        step(&mut still, &mut clock, at);
        colourings.insert(title_colouring(&still));
    }
    assert_eq!(colourings.len(), 1, "under less motion the title stands still");
}

#[test]
fn every_asker_in_a_step_shares_its_one_wake_on_the_windows_clock() {
    let mut asked = None;
    let first = next_step_wake(1.012, &mut asked).expect("the first poll of a step asks");
    assert!((first.as_secs_f64() - 0.038).abs() < 1e-9, "{first:?}: the next step, 1.05 s");
    assert_eq!(asked, Some(21));
    // Another poll in the same step, however soon or late: no wake of its own.
    assert_eq!(next_step_wake(1.03, &mut asked), None);
    assert_eq!(next_step_wake(1.0499, &mut asked), None);
    // At the step (to within the clock's arithmetic) the next one is asked.
    let next = next_step_wake(1.05 - 1e-9, &mut asked).expect("the step came: the next is asked");
    assert!((next.as_secs_f64() - 0.05).abs() < 1e-6, "{next:?}");
    assert_eq!(asked, Some(22));
    // The band stands at its step's start.
    assert_eq!(on_step(1.012), 1.0);
    assert_eq!(on_step(1.0499), 1.0);
    assert_eq!(on_step(1.05 - 1e-9), 1.05);
    assert_eq!(on_step(1.5), 1.5);
}


/// Lane check (28 Nov): the band steps on its own wake. Each change of the running row's title lands on the 50 ms grid
/// of the window's clock. With the wake at the call site removed the band still moved, but only on the frames the
/// status rail's pulsing dot asks for (30 a second), so most steps came late, unevenly, and no test noticed: the band
/// leaned on another element's wake to move at all.
#[test]
fn the_band_steps_on_its_own_wake_at_each_50_ms_step() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    let mut rt = unfocused(window("m_other", false));
    let mut clock = 0.0;
    at_rest(&mut rt, &mut clock);
    let (start, mut last, mut changes, mut animating) = (clock, title_colouring(&rt), Vec::new(), false);
    let mut held = 0;
    while clock - start < 2.0 {
        let (at, commits) = (next_frame(&rt, clock, animating), rt.stats.commits);
        // The host draws no two frames closer than a screen's: a step whose wake falls right after another frame (a
        // late answer's fade starts frames anywhere) is drawn at the next one it may draw. That step kept its wake.
        let waited = animating || rt.wake_deadline().is_some_and(|wake| at > wake + 1e-6);
        animating = step(&mut rt, &mut clock, at).2;
        let drawn = title_colouring(&rt);
        // A worker's late answer rebuilds the window whenever it comes, and draws the title anew: no step of the band,
        // which is painted where it stands.
        if drawn != last && rt.stats.commits == commits {
            if waited { held += 1 } else { changes.push(clock) }
        }
        last = drawn;
    }
    assert!(changes.len() + held >= 30, "the band stepped {} times in two seconds", changes.len() + held);
    assert!(changes.len() >= 15, "only {} of the band's steps were drawn on a wake of their own, {held} waited for the frame before", changes.len());
    let beat = crate::working_shimmer::FRAME_MS as f64 / 1000.0;
    for at in &changes {
        let off = (at / beat - (at / beat).round()).abs() * beat;
        assert!(off < 0.001, "a band step was drawn {:.1} ms off its 50 ms beat, at {at:.4} s: it moved on another element's wake", off * 1000.0);
    }
}

/// Perf pass (11 Dec): the live line's clock ("· 12s") rode on the band's rebuilds; with the band painted where it
/// stands, the clock asks for its own, when the second it shows turns and not between.
#[test]
fn the_live_clock_rebuilds_the_window_when_its_second_turns() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    let started = chrono::DateTime::parse_from_rfc3339("2026-09-04T21:47:00.000Z").unwrap().timestamp_millis();
    let mut rt = unfocused(window("m_1", true));
    rt.state.scene_live_now_ms = Some(started + 12_000);
    let mut clock = 0.0;
    at_rest(&mut rt, &mut clock);
    assert_eq!(rt.state.live_clock_shown, Some(12), "the poll read the clock the line shows");
    let commits = rt.stats.commits;
    rt.state.scene_live_now_ms = Some(started + 12_400);
    run(&mut rt, &mut clock, 0.5, |_| {});
    assert_eq!(rt.stats.commits, commits, "the clock still shows 12s and the sweep moved: nothing rebuilt");
    rt.state.scene_live_now_ms = Some(started + 12_600);
    run(&mut rt, &mut clock, 0.3, |_| {});
    assert_eq!(rt.state.live_clock_shown, Some(13));
    assert!(rt.stats.commits > commits, "the clock turned to 13s: the window rebuilt to show it");
}

/// Perf pass (11 Dec): words that read the clock in minutes ("3m ago", "resets in 2h") rode on the band's rebuilds
/// while a row worked. With the band painted where it stands they get one rebuild a minute, on the minute, while a
/// band is drawn.
#[test]
fn a_moving_window_rebuilds_once_when_the_minute_turns() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    // The window's clock starts on a minute of the wall. It is set once: the wake for the next minute is asked of it.
    crate::LABEL_WALL_BASE.with(|b| b.set(Some(60.0 * 29_000_000.0)));
    let mut rt = unfocused(window("m_other", false));
    let mut clock = 0.0;
    at_rest(&mut rt, &mut clock);
    let left = 60.0 - clock % 60.0;
    let left = if left < 1.0 { left + 60.0 } else { left };
    run(&mut rt, &mut clock, left - 0.6, |_| {});
    let (_, before) = run(&mut rt, &mut clock, 0.4, |_| {});
    assert_eq!(before, 0, "inside a minute the moving band rebuilds nothing");
    let (_, turning) = run(&mut rt, &mut clock, 1.0, |_| {});
    crate::LABEL_WALL_BASE.with(|b| b.set(None));
    assert_eq!(turning, 1, "the minute turned: one rebuild for the words that read it");
}
