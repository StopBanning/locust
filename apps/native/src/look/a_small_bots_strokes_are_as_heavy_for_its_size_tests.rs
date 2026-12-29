//! A SMALL BOT'S STROKES ARE AS HEAVY FOR ITS SIZE AS A BIG ONE'S (Bot.tsx: every mark is drawn on a canvas in the
//! face's own units, so its weight is the same share of the bot at any size).
//!
//! A bot of 32 points or less is drawn in a view box twice its size (`draw_size_for`) and shrunk, and rune takes a
//! stroke's width in the element's points, not the view box's units. Given in view-box units, every stroke but the
//! screen's came out twice as heavy at 32 points as at 33. Each mark is held to its 33-point weight, scaled to 32.

use super::a_bot_screen_is_lit_glass_tests::ops;
use super::*;

/// A face as the app draws it over its lit body, at `size` points, with `snap` and a ring if `ring`.
fn face_at(shape: &str, face: BotFace, size: f32, ring: bool, snap: &BotSnapshot) -> Shape {
    draw_bot_face_shape(&BotDrawSpec {
        shape,
        face,
        hue: "indigo",
        size,
        light_theme: false,
        presence: None,
        ring,
        snap,
    })
}

/// The heaviest stroke of `shape` whose colour `pick` takes.
fn heaviest(shape: &Shape, pick: impl Fn([f32; 4]) -> bool) -> f32 {
    ops(shape)
        .into_iter()
        .filter(|(stroke, _, c)| *stroke && pick(*c))
        .map(|(_, w, _)| w)
        .fold(0.0, f32::max)
}

/// `draw(size)`'s heaviest stroke `pick` takes, at 32 points, against the same at 33 scaled to 32 (or the floor
/// `floor` it never goes under).
fn assert_as_heavy(
    what: &str,
    floor: f32,
    draw: impl Fn(f32) -> Shape,
    pick: impl Fn([f32; 4]) -> bool,
) {
    let small = heaviest(&draw(32.0), &pick);
    let big = heaviest(&draw(33.0), &pick);
    assert!(big > 0.0, "{what}: no stroke at 33 points");
    let want = (big * 32.0 / 33.0).max(floor);
    assert!(
        (small - want).abs() <= 0.02 + want * 0.05,
        "{what}: {small} points at 32, want {want} (33: {big})"
    );
}

fn near(c: [f32; 4], rgb: [f32; 3]) -> bool {
    (0..3).all(|i| (c[i] - rgb[i]).abs() < 2.0)
}

#[test]
fn a_small_bots_waiting_ring_is_as_heavy_for_its_size_as_a_big_ones() {
    // case: the amber ring round a bot that waits on you, 0.045 of its size wide.
    let snap = still_snapshot(false, false);
    assert_as_heavy(
        "ring",
        0.9,
        |size| face_at("droid", BotFace::Eyes, size, true, &snap),
        |c| near(c, [245.0, 166.0, 35.0]),
    );
}

/// How wide and how tall each filled mark of `shape` is, as a share of the box it is drawn in.
fn marks(shape: &Shape, size: f32) -> Vec<[f32; 2]> {
    format!("{shape:?}").split("Fill { points: [").skip(1).map(|s| {
        let points: Vec<f32> = s.split_once("], color").unwrap().0.split([',', '[', ']']).map(str::trim)
            .filter(|p| !p.is_empty()).map(|p| p.parse().unwrap()).collect();
        std::array::from_fn(|axis| {
            let at = points.iter().skip(axis).step_by(2);
            (at.clone().copied().fold(f32::MIN, f32::max) - at.copied().fold(f32::MAX, f32::min)) / draw_size_for(size)
        })
    }).collect()
}

// bot-avatars' `ii`: `scale(sx, sy)` stands before the eye's stroke, so its pen is narrowed too. An open eye 12.6 wide
// and 14.8 tall at the sphere's front is 11.45 wide where it stands, 12.5 out on a sphere of 30.
#[test]
fn an_eye_is_narrowed_by_the_sphere_as_electrons_is_at_every_size() {
    let mut snap = still_snapshot(false, false);
    let of = |snap: &BotSnapshot, face, size| marks(&face_at("clover", face, size, false, snap), size);
    let scale = locust_core::bot_spec::outline_of("clover").face_scale as f32 / 100.0;
    let turned = 1.0 - (12.5_f32 / 30.0).powi(2);
    for (size, face) in [(20.0, BotFace::Eyes), (32.0, BotFace::Mouth), (33.0, BotFace::Eyes), (64.0, BotFace::Mouth)] {
        let eyes = of(&snap, face, size);
        for [wide, tall] in &eyes[..2] {
            assert!((wide / scale - 12.62 * turned.sqrt()).abs() < 0.1, "{size}: {} wide", wide / scale);
            assert!((tall / scale - 14.8).abs() < 0.15, "{size}: {} tall", tall / scale);
        }
    }
    // Shut, it is the library's line, 2.8 high.
    (snap.pose.blink_l, snap.pose.blink_r) = (1.0, 1.0);
    for size in [32.0, 33.0] {
        let [wide, tall] = of(&snap, BotFace::Eyes, size)[0];
        assert!((tall / scale - 2.8).abs() < 0.05 && (wide / scale - 13.6 * turned.sqrt()).abs() < 0.1, "{size}: {wide} {tall}");
    }
}

#[test]
fn a_small_bots_chest_mark_is_as_heavy_for_its_size_as_a_big_ones() {
    // case: Bot.tsx:1347 -- Prompt's `>_` is stroked h * 0.27 wide in the outline's units.
    let snap = still_snapshot(false, false);
    assert_as_heavy(
        "chest mark",
        0.75,
        |size| face_at("prompt", BotFace::Eyes, size, false, &snap),
        |_| true,
    );
}
