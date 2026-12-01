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

#[test]
fn a_small_bots_shut_eyes_are_as_heavy_for_their_size_as_a_big_ones() {
    // case: an eye shut past 0.22 of open is drawn as a line, 2.2 units of the face wide.
    let mut snap = still_snapshot(false, false);
    snap.shut = 1.0;
    let white = |c: [f32; 4]| near(c, [255.0, 255.0, 255.0]) && c[3] > 0.99;
    assert_as_heavy(
        "shut eye",
        0.8,
        |size| face_at("droid", BotFace::Eyes, size, false, &snap),
        white,
    );
}

#[test]
fn a_small_bots_smile_is_as_heavy_for_its_size_as_a_big_ones() {
    // case: a mouth face's smile, 1.4 units of the face wide as its eyes are open.
    let snap = still_snapshot(false, false);
    let white = |c: [f32; 4]| near(c, [255.0, 255.0, 255.0]) && c[3] > 0.99;
    assert_as_heavy(
        "smile",
        0.8,
        |size| face_at("droid", BotFace::Mouth, size, false, &snap),
        white,
    );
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
