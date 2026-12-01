//! A BOT'S SCREEN IS LIT GLASS (Bot.tsx `withGlyphEyes`: `visor`, `drawGlyph`, `PHOSPHOR`).
//!
//! Colin's side by side, 30 Nov: the port's screen was teal glass with a highlight bar and small dim eyes; Electron's
//! is a dark glass of the body's own hue with bright, heavy, softly glowing eyes. These read the drawing the port
//! makes; the numbers they hold it to were measured on Electron's own canvas (160 points at 2x: each eye 20 x 58
//! pixels, its core `hsl(190, 100%, 80%)`).

use super::*;
use locust_core::bot_spec::hue_of;

fn screen_face(shape: &str, hue: &str, size: f32) -> Shape {
    let snap = still_snapshot(true, false);
    draw_bot_face_shape(&BotDrawSpec {
        shape,
        face: BotFace::Eyes,
        hue,
        size,
        light_theme: false,
        presence: None,
        ring: false,
        snap: &snap,
    })
}

/// Every op of a shape's debug form: (is a stroke, its width, its straight sRGB colour 0 to 255 and alpha 0 to 1).
fn ops(shape: &Shape) -> Vec<(bool, f32, [f32; 4])> {
    let text = format!("{shape:?}");
    let number = |s: &str, key: &str| -> f32 {
        let at = s.find(key).unwrap_or_else(|| panic!("{key} in {s}")) + key.len();
        s[at..]
            .split([',', ' ', '}'])
            .find(|t| !t.is_empty())
            .unwrap()
            .parse()
            .unwrap()
    };
    text.split("Stroke {")
        .flat_map(|chunk| chunk.split("Fill {").enumerate().map(|(i, c)| (i == 0, c)))
        .filter(|(_, c)| c.contains("color: Color {"))
        .map(|(stroke, c)| {
            let colour = &c[c.find("color: Color {").unwrap() + "color: Color".len()..];
            let channel = |key| rune::color::srgb_encode(number(colour, key)) * 255.0;
            let width = if stroke { number(c, "width: ") } else { 0.0 };
            (
                stroke,
                width,
                [
                    channel("r: "),
                    channel("g: "),
                    channel("b: "),
                    number(colour, "a: "),
                ],
            )
        })
        .collect()
}

/// The width of the eyes' lit strokes: the opaque ones in the screen's own cyan.
fn eye_width(shape: &Shape) -> f32 {
    let lit = phosphor_rgb(Phosphor::Cyan).map(f32::from);
    ops(shape)
        .into_iter()
        .filter(|(stroke, _, c)| {
            *stroke && c[3] > 0.99 && (0..3).all(|i| (c[i] - lit[i]).abs() < 1.0)
        })
        .map(|(_, w, _)| w)
        .fold(0.0, f32::max)
}

#[test]
fn a_screens_eyes_are_as_heavy_and_as_bright_as_electrons() {
    // case: Electron's canvas, the pearl ghost at 160 points and 2x: each eye 20 pixels across, so 10 points.
    let w = eye_width(&screen_face("ghost", "pearl", 160.0));
    assert!((w - 10.0).abs() <= 0.6, "the eye stroke is {w} points");
    // Its colour is PHOSPHOR's cyan lit, hsl(190, 100%, 80%): (153, 238, 255).
    assert_eq!(phosphor_rgb(Phosphor::Cyan), [153, 238, 255]);
    // Control: the pets' and the buddy's ink is the older, lighter weight.
    assert!(GlyphInk::older(Phosphor::Cyan).weight < FRONT_RIM * 0.75);
}

#[test]
fn a_small_bots_eyes_are_as_heavy_for_its_size_as_a_big_ones() {
    // At 32 points a bot is drawn at twice its size (`draw_size_for`), but rune strokes in the element's points.
    let small = eye_width(&screen_face("circle", "blue", 32.0));
    let big = eye_width(&screen_face("circle", "blue", 64.0));
    assert!(
        (small / big - 0.5).abs() < 0.05,
        "32 points: {small}, 64 points: {big}"
    );
    // Control: above the supersampling size, weight follows size alone.
    let bigger = eye_width(&screen_face("circle", "blue", 128.0));
    assert!(
        (bigger / big - 2.0).abs() < 0.1,
        "128 points: {bigger}, 64 points: {big}"
    );
}

#[test]
fn a_screens_glow_falls_off_as_a_canvas_blur_does() {
    let glow = phosphor_glow(Phosphor::Cyan);
    let rings = glow_rings(10.0, glow, 5.0);
    // Laid inner to outer, each a band wider and fainter: together, a Gaussian's tail from the stroke's edge.
    for pair in rings.windows(2) {
        assert!(pair[1].0 > pair[0].0, "{rings:?}");
        assert!(pair[1].1.a <= pair[0].1.a, "{rings:?}");
    }
    let stacked = 1.0
        - rings
            .iter()
            .map(|(_, c)| 1.0 - f64::from(c.a))
            .product::<f64>();
    // Right at the edge the glow is about half its 0.85: half the blur lies inside the stroke.
    assert!((stacked - 0.85 * 0.5).abs() < 0.12, "at the edge {stacked}");
    // Control: three blurs out, nothing.
    assert_eq!(
        rings
            .iter()
            .filter(|(w, _)| *w > 10.0 + 2.0 * 5.0 * 3.01)
            .count(),
        0
    );
}

#[test]
fn a_screens_glass_is_its_body_hue_dark_below_and_lit_above_with_no_bar() {
    let shape = screen_face("ghost", "pearl", 160.0);
    let body_hue = hue_of(&body_color_of("ghost", hue_hex("pearl", false))) as f32;
    let hsl = |c: [f32; 4]| {
        let [r, g, b] = [c[0] / 255.0, c[1] / 255.0, c[2] / 255.0];
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let l = (max + min) / 2.0;
        let d = max - min;
        let h = if d < 1e-6 {
            0.0
        } else if max == r {
            60.0 * ((g - b) / d).rem_euclid(6.0)
        } else if max == g {
            60.0 * ((b - r) / d + 2.0)
        } else {
            60.0 * ((r - g) / d + 4.0)
        };
        (h, l)
    };
    // The glass: the opaque fills dark enough to be it (the body's own fills are not in a face drawing).
    let glass: Vec<(f32, f32)> = ops(&shape)
        .into_iter()
        .filter(|(s, _, c)| !s && c[3] > 0.99)
        .map(|(_, _, c)| hsl(c))
        .filter(|(_, l)| *l < 0.3)
        .collect();
    assert!(
        glass.len() >= 10,
        "the glass is laid in bands: {}",
        glass.len()
    );
    for (h, _) in &glass {
        let off = (h - body_hue)
            .rem_euclid(360.0)
            .min((body_hue - h).rem_euclid(360.0));
        assert!(off < 12.0, "a band of hue {h} on a body of hue {body_hue}");
    }
    let darkest = glass.iter().map(|g| g.1).fold(1.0, f32::min);
    let lightest = glass.iter().map(|g| g.1).fold(0.0, f32::max);
    // hsl(h, 50%, 8%) at its foot; hsl(h, 42%, 17%) at its top, with the sheen's 0.13 white over it.
    assert!((darkest - 0.085).abs() < 0.02, "the foot is {darkest}");
    assert!(lightest > 0.2 && lightest < 0.3, "the top is {lightest}");
    // Control: no highlight bar, the old glare's translucent white fill.
    let glare = format!("{:?}", rgba8(255, 255, 255, 26));
    assert!(
        !format!("{shape:?}").contains(&glare),
        "the old glare bar is drawn"
    );
}
