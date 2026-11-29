//! speed-3 row 3: a turning orb asks the window for one wake a beat (30 a second, on the window's own clock). It asked
//! a wake 33 ms on from every poll, so every frame something else drew (landing text, the band, the rail's dot, a
//! hover) started a chain of wakes of its own beside the orb's.
use super::*;
use crate::lane_running_window_measure_tests::{land_text, step, window};
use crate::look::orb::{frames_drawn, wakes_asked};
use rune::Runtime;

const TIMER_FRAME: f64 = 0.016_667;

/// Steps `secs` of window time as the host does (the next vsync while it animates, else the next wake, floored at a
/// frame interval after the last poll), landing a chunk of text every 100 ms when `text`, and moving the pointer over
/// the thread half way through: (orb wakes asked, orb frames drawn) a second.
fn run(rt: &mut Runtime<State>, secs: f64, text: bool) -> (f64, f64) {
    let (mut clock, mut animating) = (0.0, false);
    for _ in 0..30 {
        let at = rt.wake_deadline().map_or(clock + TIMER_FRAME, |w| w.max(clock + TIMER_FRAME));
        animating = step(rt, &mut clock, at).2;
    }
    let (start, wakes, drawn) = (clock, wakes_asked(), frames_drawn());
    let (mut next_text, mut hovered) = (start + 0.1, false);
    while clock - start < secs {
        let at = if animating { clock + 1.0 / 60.0 } else { rt.wake_deadline().map_or(clock + 0.25, |w| w.max(clock + TIMER_FRAME)) };
        if text && next_text <= at {
            rt.update(|s, _| land_text(s));
            next_text += 0.1;
        }
        if !hovered && clock - start > secs / 2.0 {
            rt.pointer_move(600.0, 400.0);
            hovered = true;
        }
        animating = step(rt, &mut clock, at).2;
    }
    let span = clock - start;
    ((wakes_asked() - wakes) as f64 / span, (frames_drawn() - drawn) as f64 / span)
}

#[test]
fn a_turning_orb_asks_one_wake_a_beat_while_text_lands() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    // State B: the running conversation open, its listed row running, text landing, a hover.
    let mut rt = window("m_1", true);
    let (wakes, drawn) = run(&mut rt, 10.0, true);
    println!("orb-wake state_b wakes_per_s={wakes:.1} orb_frames_per_s={drawn:.1}");
    assert!(wakes <= 31.0, "the orb asked {wakes:.1} wakes a second");
    assert!(drawn >= 29.0, "the orb drew {drawn:.1} frames a second");
}

#[test]
fn a_turning_orb_alone_still_turns_thirty_times_a_second() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    // Nothing else frames the window 30 times a second: the listed row is not running (no band, no rail dot) and the
    // window is not focused (no moving face). The live word's sweep still steps 20 times a second.
    let mut rt = window("m_1", true);
    rt.update(|s, _| {
        s.window_focused = false;
        s.recent.iter_mut().for_each(|r| r.state = "completed".into());
    });
    rt.frame(0.0);
    let (wakes, drawn) = run(&mut rt, 3.0, false);
    println!("orb-wake alone wakes_per_s={wakes:.1} orb_frames_per_s={drawn:.1}");
    assert!(wakes <= 31.0, "the orb asked {wakes:.1} wakes a second");
    assert!(drawn >= 29.0, "the orb drew {drawn:.1} frames a second with only its own wakes");
}
