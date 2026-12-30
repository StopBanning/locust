//! speed-3 row 4: while Home's cover lights, the cover asks the window for one wake each frame step of the cover's clock
//! (the faces' 30 a second), however many polls ask. It asked a wake 36 ms on from every poll, so every frame something
//! else drew started a chain of its own. The lighting keeps the window animating while it plays (the host frames it at
//! every vsync), so what is counted is the wakes the cover asks.
use super::home_lockup_tests::home;
use super::*;
use crate::look::lockup::Lighting;

const TIMER_FRAME: f64 = 0.016_667;
/// The cover's clock at the window clock's zero.
const BASE: f64 = 1000.0;

/// One frame at window time `at`, with the cover's clock on the window's.
fn frame_at(rt: &mut rune::Runtime<State>, clock: &mut f64, at: f64) -> bool {
    COVER_CLOCK.with(|cover| cover.set(Some(BASE + at)));
    let animating = rt.frame(at - *clock);
    *clock = at;
    animating
}

#[test]
fn a_lighting_cover_asks_one_wake_a_frame_step() {
    let mut rt = home("subtle", false, (1215.0, 1600.0));
    // Where `home` left the window's clock: twelve frames of 50 ms.
    let mut clock = 0.0;
    for _ in 0..12 {
        clock += 0.05;
    }
    let lit_at = clock;
    COVER_CLOCK.with(|cover| cover.set(Some(BASE + clock)));
    rt.update(|s, _| {
        s.window_focused = false;
        s.home.cover_lit_at = Some(BASE + lit_at);
        s.home.cover_lighting_kind = Some(Lighting::Power);
    });
    let at = clock;
    frame_at(&mut rt, &mut clock, at);
    let seconds = Lighting::Power.seconds();
    // A burst: twenty frames in 0.2 s, as a hover draws them.
    for _ in 0..20 {
        let at = clock + 0.01;
        frame_at(&mut rt, &mut clock, at);
    }
    let (start, wakes, mut drawn, mut animating) = (clock, COVER_FRAME_WAKES.with(std::cell::Cell::get), std::collections::HashSet::new(), false);
    while clock < lit_at + seconds - 0.05 {
        let at = if animating {
            clock + 1.0 / 60.0
        } else {
            match rt.wake_deadline() {
                Some(wake) => wake.max(clock + TIMER_FRAME),
                None => break,
            }
        };
        animating = frame_at(&mut rt, &mut clock, at);
        drawn.insert(rt.state.home.cover_power_frame.map(|(_, n)| n));
    }
    let span = clock - start;
    let asked = (COVER_FRAME_WAKES.with(std::cell::Cell::get) - wakes) as f64 / span;
    let steps_per_second = drawn.len() as f64 / span;
    println!("cover-wake wakes_per_s={asked:.1} lighting_frames_per_s={steps_per_second:.1} span={span:.2}");
    assert!(asked <= 31.0, "the cover asked {asked:.1} frame wakes a second while it lit");
    assert!(asked >= 25.0, "the cover still asks for its next frame each step: {asked:.1} a second");
    assert!(steps_per_second >= 28.0, "the lighting still plays at 30 a second: {steps_per_second:.1}");
    COVER_CLOCK.with(|cover| cover.set(None));
}

#[test]
fn lighting_steps_keep_the_rebuilt_picture_without_rebuilding_home() {
    fn picture_bits(i: &rune::render::Instance) -> ([[u32; 4]; 7], [u32; 4]) {
        (
            [i.rect, i.radii, i.fill, i.border, i.params, i.uv, i.clip].map(|lane| lane.map(f32::to_bits)),
            i.fade,
        )
    }

    fn rebuild_lighting(s: &mut State, now: f64, tx: &mut Tx) -> bool {
        let previous = s.home.cover_power_frame;
        crate::poll(s, now, tx) || s.home.cover_power_frame != previous
    }

    for (kind, size) in [(Lighting::Power, (1215.0, 1600.0)), (Lighting::Relight, (1050.0, 800.0))] {
        COVER_CLOCK.with(|clock| clock.set(Some(BASE)));
        let mut live = home("subtle", false, size);
        COVER_STATIC_LIGHTING.with(|reference| reference.set(true));
        let mut rebuilt = home("subtle", false, size);
        rebuilt.poll = Some(rebuild_lighting);
        for rt in [&mut live, &mut rebuilt] {
            let lit_at = BASE + rt.clock;
            rt.update(move |s, _| {
                // Hold the bots and their beats so only a lighting step asks to draw.
                s.window_focused = false;
                s.home.cover_lit_at = Some(lit_at);
                s.home.cover_lighting_kind = Some(kind);
            });
        }
        let (mut live_clock, mut rebuilt_clock) = (live.clock, rebuilt.clock);
        let start = live_clock;
        COVER_STATIC_LIGHTING.with(|reference| reference.set(false));
        frame_at(&mut live, &mut live_clock, start);
        COVER_STATIC_LIGHTING.with(|reference| reference.set(true));
        frame_at(&mut rebuilt, &mut rebuilt_clock, start);
        let (mut built_at, mut rebuilt_builds) = (Vec::new(), 0);
        let samples = 24u32;
        // Losing the focus just above rebuilds Home once by itself.
        for step in 0..=samples {
            let at = start + f64::from(step + 1) / 30.0;
            COVER_STATIC_LIGHTING.with(|reference| reference.set(false));
            HOME_BUILDS.with(|n| n.set(0));
            frame_at(&mut live, &mut live_clock, at);
            if step > 0 && HOME_BUILDS.with(std::cell::Cell::get) > 0 { built_at.push(step); }
            COVER_STATIC_LIGHTING.with(|reference| reference.set(true));
            HOME_BUILDS.with(|n| n.set(0));
            frame_at(&mut rebuilt, &mut rebuilt_clock, at);
            rebuilt_builds += HOME_BUILDS.with(std::cell::Cell::get);
            assert_eq!(live.instances.len(), rebuilt.instances.len(), "{kind:?} at {at}");
            for (i, (actual, expected)) in live.instances.iter().zip(&rebuilt.instances).enumerate() {
                assert_eq!(picture_bits(actual), picture_bits(expected), "{kind:?} at {at}, instance {i}");
            }
        }
        assert!(built_at.is_empty(), "{kind:?}: Home was built again at steps {built_at:?}");
        assert!(rebuilt_builds >= samples as usize, "{kind:?} reference builds");
    }
    COVER_STATIC_LIGHTING.with(|reference| reference.set(false));
    COVER_CLOCK.with(|clock| clock.set(None));
}
