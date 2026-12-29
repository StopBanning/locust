//! A face without a screen is bot-avatars' own (Bot.tsx 2212-2229): inked eyes and, where one was picked, a mouth, with
//! no plate behind them, in every place a face is drawn. A screen has no mouth, so what is under it changes nothing.
use super::*;

fn draw(shape: &str, face: BotFace, screen: bool, size: f32) -> String {
    let mut snap = still_snapshot(screen, false);
    if !screen {
        snap.eyes = None;
    }
    format!("{:?}", draw_bot_face_shape(&BotDrawSpec {
        shape, face, hue: "blue", size, light_theme: false, presence: None, ring: false, snap: &snap,
    }))
}

#[test]
fn a_face_without_a_screen_has_plain_eyes_and_the_mouth_it_was_given() {
    let plate = format!("{:?}", rgba8(14, 18, 26, 232));
    for shape in ["cat", "clover", "swarm", "triangle"] {
        for size in [20.0, 44.0, 64.0] {
            let eyes = draw(shape, BotFace::Eyes, false, size);
            let mouth = draw(shape, BotFace::Mouth, false, size);
            assert!(!eyes.contains(&plate) && !mouth.contains(&plate), "{shape} at {size} has the old dark plate");
            assert_eq!(mouth.matches("Fill {").count(), eyes.matches("Fill {").count() + 1, "{shape} at {size}: one mouth more");
        }
    }
}

#[test]
fn what_is_picked_under_a_screen_does_not_move_the_screen() {
    for shape in ["square", "cat", "prompt"] {
        assert_eq!(draw(shape, BotFace::Mouth, true, 64.0), draw(shape, BotFace::Eyes, true, 64.0), "{shape}");
    }
}

/// The library's own numbers for its smile (`ci` at `w = [1, 0, 0]`): read off its path for a still face.
#[test]
fn a_smile_is_the_librarys_shape() {
    let smile = mouth_outline([6.5, 1.9, 2.0 / 3.0, 3.53, 2.0 / 3.0, 3.53]);
    let far = |axis: usize, pick: fn(f64, f64) -> f64| smile.iter().map(|p| p[axis]).reduce(pick).unwrap();
    assert!((far(0, f64::max) + far(0, f64::min)).abs() < 1e-9, "as wide on both sides");
    assert!(far(0, f64::max) > 8.0 && far(0, f64::max) < 8.5, "its corners are round: {}", far(0, f64::max));
    let at_middle = |down: bool| smile.iter().filter(|p| p[0].abs() < 1.0).map(|p| p[1])
        .fold(if down { f64::MIN } else { f64::MAX }, |a, b| if down { a.max(b) } else { a.min(b) });
    assert!((at_middle(true) - at_middle(false) - 3.3).abs() < 0.4, "as thick in the middle as at its corners");
    assert!(at_middle(false) > 0.0, "and it hangs below them: a smile");
}

#[test]
fn the_buddys_waiting_ring_is_as_heavy_for_its_size_at_every_size() {
    let ring = |size: f32| {
        let stage = crate::look::bot_stage::BotStage::default();
        let snap = stage.snapshot_buddy("b", "tm_wren", locust_core::bot_rig::FaceActivity::Waiting, None,
            locust_core::bot_rig::BotMotionLevel::Subtle, false, false, true);
        let drawn = format!("{:?}", draw_buddy_shape(&BuddyDrawSpec { hue: "blue", size, light_theme: false, presence: None, ring: true, snap: &snap }));
        let first = drawn.split_once("Stroke {").unwrap().1;
        first.split_once(", width: ").unwrap().1.split(',').next().unwrap().parse::<f32>().unwrap()
    };
    for size in [30.0, 32.0, 34.0, 44.0, 64.0] {
        assert!((ring(size) - (size * 0.035).max(1.0)).abs() < 1e-4, "{size}: {}", ring(size));
    }
}
