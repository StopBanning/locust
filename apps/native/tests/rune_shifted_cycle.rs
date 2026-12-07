//! The vendored shifted-cycle primitive uses the same phase for offset and paint, and does not keep a removed loop awake.
use rune::{Cycle, Easing, Env, LoopSpec, Runtime, el};

#[test]
fn shifted_cycle_waits_for_its_delay_and_reduced_motion_stays_at_the_original_position() {
    let cycle = Cycle { period: 1.0, phase: 0.25, stops: &[(0.0, 0.35), (0.5, 1.0), (1.0, 0.35)], still: 0.7, fps: 30.0 };
    let motion = LoopSpec::shifted_cycle(cycle, &[(0.0, 0.0), (0.5, -2.0), (1.0, 0.0)], Easing::EASE_IN_OUT);
    let make = |reduced| {
        let mut rt = Runtime::new(
            motion, |motion, _| el().key("shifted").size(10.0, 10.0).fill(rune::Color::WHITE).looping(*motion),
            (80.0, 80.0), Env::new(true, 1.0),
        );
        rt.set_system_reduced_motion(reduced);
        rt.frame(0.0);
        rt
    };
    let pose = |rt: &Runtime<LoopSpec>| {
        let r = rt.elements().into_iter().find(|n| n.key.as_deref() == Some("shifted")).unwrap();
        (r.rect[1], rt.instances.last().unwrap().fill[3])
    };
    let mut rt = make(false);
    let (origin, opaque) = pose(&rt);
    assert!((opaque - 1.0).abs() < 0.01, "before the CSS delay no keyframe applies");
    for _ in 0..45 { rt.frame(1.0 / 60.0); }
    assert!((pose(&rt).0 - (origin - 2.0)).abs() < 0.01);
    let mut reduced = make(true);
    for _ in 0..45 { reduced.frame(1.0 / 60.0); }
    assert_eq!(pose(&reduced).0, origin);
    assert!((pose(&reduced).1 - 0.7).abs() < 0.01);
    assert!(reduced.wake_deadline().is_none());
}
