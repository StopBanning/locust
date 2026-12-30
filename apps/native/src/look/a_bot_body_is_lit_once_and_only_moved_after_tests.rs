//! A BOT'S BODY IS LIT ONCE AND ONLY MOVED AFTER (Home at rest under 1% of a core).
//!
//! bot-avatars re-lights a body whenever its head turns; the port lights each body once per shape, colour, finish
//! and size (`bot_material::lit_body`), and a moving face only resamples that picture to its pose.

use super::a_plush_bot_is_soft_lit_fur_not_a_flat_fill_tests::{at, band, body, luminance, snap};
use super::bot_body::{BODY_OVERSCAN, draw_bot_body, kept_still_bodies, static_bot_body};
use super::bot_material::{self, BodyKey, Outlines};
use super::{BotDrawSpec, draw_bot_face_shape, draw_bot_shape};
use locust_core::bot_spec::{BotFace, outline_of, parse_svg_subpaths};
use std::sync::Arc;

#[test]
fn the_same_body_at_the_same_size_is_lit_once_and_handed_back() {
    let key = BodyKey {
        shape: "pebble".into(),
        color: "#a9d93f".into(),
        plush: false,
        short_pile: false,
        dev: 77,
    };
    let outlines = || Outlines {
        body: parse_svg_subpaths(&outline_of("pebble").body),
        parts: Vec::new(),
        parts_depth: 0.4,
    };
    let first = bot_material::lit_body(&key, outlines);
    let mut lit_again = false;
    let second = bot_material::lit_body(&key, || {
        lit_again = true;
        outlines()
    });
    assert!(Arc::ptr_eq(&first, &second));
    assert!(
        !lit_again,
        "the outlines were not even read the second time"
    );
    // Control: another size is another picture.
    let bigger = bot_material::lit_body(&BodyKey { dev: 78, ..key }, outlines);
    assert!(!Arc::ptr_eq(&first, &bigger));
}

#[test]
fn a_still_face_shares_one_picture_across_rebuilds() {
    let a = static_bot_body("blob", "teal", 40.0, false, false, 2.0);
    let b = static_bot_body("blob", "teal", 40.0, false, false, 2.0);
    assert_eq!(
        format!("{a:?}"),
        format!("{b:?}"),
        "the same pixels, the same generation: nothing to upload again"
    );
    // Control: another hue is another picture.
    let c = static_bot_body("blob", "rose", 40.0, false, false, 2.0);
    assert_ne!(format!("{a:?}"), format!("{c:?}"));
}

/// The pictures are the whole program's, 64 of them, and all of them used to go when one more came: a face on screen was
/// painted again, and twice in one frame when they went between its two places.
#[test]
fn a_still_face_in_use_keeps_its_picture_however_many_others_come() {
    let shown = || format!("{:?}", static_bot_body("blob", "teal", 41.0, false, false, 1.0));
    let other = |n: u32| format!("{:?}", static_bot_body("circle", "rose", 8.0 + n as f32, false, false, 1.0));
    let (first, unused) = (shown(), other(0));
    for n in 1..80 {
        other(n);
        assert_eq!(shown(), first, "after {n} others");
    }
    assert_eq!(kept_still_bodies(), 64);
    // Control: the one nobody asked for again made room, and is painted anew.
    assert_ne!(other(0), unused);
}

#[test]
fn a_moving_body_is_the_same_picture_moved() {
    let still = body("circle", "blue", 96.0, false);
    let snap_moved = {
        let mut s = snap(false);
        s.pose.x = 5.0;
        s
    };
    let moved = draw_bot_body(
        &BotDrawSpec {
            shape: "circle",
            face: BotFace::Eyes,
            hue: "blue",
            size: 96.0,
            light_theme: false,
            presence: None,
            ring: false,
            snap: &snap_moved,
        },
        2.0,
    );
    // The rig's x of 5 is 5.5 view units across (`ViewTransform::map`): each pixel is where its neighbour was.
    for (x, y) in [(30.0, 40.0), (50.0, 50.0), (70.0, 62.0)] {
        let a = at(&still, 96.0, x, y);
        let b = at(&moved, 96.0, x + 5.5, y);
        for c in 0..4 {
            assert!(
                a[c].abs_diff(b[c]) <= 6,
                "({x}, {y}) channel {c}: {a:?} against {b:?}"
            );
        }
    }
    // Control: just past the still circle's right edge, only the moved one is drawn.
    assert_eq!(at(&still, 96.0, 97.0, 50.0)[3], 0);
    assert!(at(&moved, 96.0, 97.0, 50.0)[3] > 128);
}

#[test]
fn a_turning_head_shows_its_side_in_the_bodys_own_shade() {
    let snap_turned = {
        let mut s = snap(false);
        s.pose.yaw = 0.5;
        s
    };
    let turned = draw_bot_body(
        &BotDrawSpec {
            shape: "square",
            face: BotFace::Eyes,
            hue: "clay",
            size: 96.0,
            light_theme: false,
            presence: None,
            ring: false,
            snap: &snap_turned,
        },
        2.0,
    );
    let facing = body("square", "clay", 96.0, false);
    // The square's front, turned, is narrower; its side shows behind it on the far side (yaw > 0 pushes depth left).
    let filled = |f: &super::bot_body::BodyFrame| {
        (0..100)
            .filter(|&y| f64::from(y) > 30.0 && f64::from(y) < 70.0)
            .filter(|&y| at(f, 96.0, 12.0, f64::from(y))[3] > 128)
            .count()
    };
    let front_only = {
        // The same turn with no depth to show: the front alone.
        let lit = bot_material::lit_body(
            &super::bot_body::body_key_for_tests(
                &BotDrawSpec {
                    shape: "square",
                    face: BotFace::Eyes,
                    hue: "clay",
                    size: 96.0,
                    light_theme: false,
                    presence: None,
                    ring: false,
                    snap: &snap_turned,
                },
                2.0,
            ),
            || unreachable!("lit already"),
        );
        super::bot_body::warp_front_only_for_tests(&lit, &snap_turned.pose, 96.0, 2.0)
    };
    assert!(
        filled(&turned) > filled(&front_only),
        "the side fills past the turned front: {} against {}",
        filled(&turned),
        filled(&front_only)
    );
    // Control: facing the viewer, no side shows past the front.
    let rest = snap(false).pose;
    let lit = bot_material::lit_body(
        &super::bot_body::body_key_for_tests(
            &BotDrawSpec {
                shape: "square",
                face: BotFace::Eyes,
                hue: "clay",
                size: 96.0,
                light_theme: false,
                presence: None,
                ring: false,
                snap: &snap(false),
            },
            2.0,
        ),
        || unreachable!("lit already"),
    );
    assert_eq!(
        filled(&facing),
        filled(&super::bot_body::warp_front_only_for_tests(
            &lit, &rest, 96.0, 2.0
        ))
    );
}

#[test]
fn a_small_bot_is_lit_at_twice_its_size() {
    // case: a-small-bot-is-drawn-at-twice-its-size.test.tsx "is drawn at twice the size, inside a box of its own size"
    let small = body("ghost", "pearl", 16.0, false);
    assert_eq!(small.side, (16.0 * 2.0 * 2.0 * BODY_OVERSCAN).ceil() as u32);
    // case: a-small-bot-is-drawn-at-twice-its-size.test.tsx "is drawn as it is once the box has pixels to spare"
    let big = body("ghost", "pearl", 33.0, false);
    assert_eq!(big.side, (33.0 * 2.0 * BODY_OVERSCAN).ceil() as u32);
}

#[test]
fn plastic_is_lit_from_the_upper_left() {
    let ball = body("circle", "blue", 160.0, false);
    let (_, upper_left, _) = band(&ball, 160.0, (22.0, 38.0), (22.0, 38.0));
    let (_, lower_right, _) = band(&ball, 160.0, (62.0, 78.0), (62.0, 78.0));
    assert!(
        upper_left > lower_right + 35.0,
        "{upper_left} against {lower_right}"
    );
    // Control: the left and right of the middle row are lit nearly alike against that.
    let (_, left, _) = band(&ball, 160.0, (14.0, 22.0), (46.0, 54.0));
    let (_, right, _) = band(&ball, 160.0, (78.0, 86.0), (46.0, 54.0));
    assert!(left > right, "{left} against {right}");
}

#[test]
fn a_lit_bodys_face_is_drawn_without_the_vector_body() {
    let snap = snap(false);
    let spec = BotDrawSpec {
        shape: "droid",
        face: BotFace::Eyes,
        hue: "indigo",
        size: 64.0,
        light_theme: false,
        presence: None,
        ring: false,
        snap: &snap,
    };
    let whole = format!("{:?}", draw_bot_shape(&spec));
    let face = format!("{:?}", draw_bot_face_shape(&spec));
    let fills = |s: &str| s.matches("Fill").count();
    // The droid's body and parts are seven layers and a front each; the face draws none of them.
    assert!(
        fills(&face) + 8 <= fills(&whole),
        "{} fills against {}",
        fills(&face),
        fills(&whole)
    );
    // Control: the face is still there, its two eyes.
    assert!(fills(&face) >= 2);
}

#[test]
fn the_cache_reports_what_it_holds() {
    let _ = body("hexagon", "blue", 40.0, false);
    let (count, bytes) = bot_material::cache_usage();
    assert!(count >= 1);
    // A 40-point hexagon at 2x is lit over the fur box: (40 x 2 x 1.46)^2 pixels of four bytes.
    assert!(bytes >= 117 * 117 * 4);
    // Control: luminance of a transparent pixel is nothing.
    assert_eq!(luminance([0, 0, 0, 0]), 0.0);
}

/// SVG paths read into polygons while `draw` runs on this thread.
fn outlines_read(draw: impl FnOnce()) -> usize {
    let before = locust_core::bot_spec::svg_parses();
    draw();
    locust_core::bot_spec::svg_parses() - before
}

#[test]
fn drawing_the_same_bot_again_reads_no_outline_from_its_text() {
    let snap = snap(false);
    for shape in locust_core::bot_spec::BOT_SHAPES {
        let spec = BotDrawSpec {
            shape,
            face: BotFace::Eyes,
            hue: "pearl",
            size: 40.0,
            light_theme: false,
            presence: None,
            ring: true,
            snap: &snap,
        };
        let first = outlines_read(|| {
            draw_bot_shape(&spec);
        });
        let again = outlines_read(|| {
            for _ in 0..30 {
                draw_bot_shape(&spec);
                draw_bot_face_shape(&spec);
            }
        });
        assert!(again <= first, "{shape}: sixty more redraws read outlines {again} times (the first {first})");
    }
}
