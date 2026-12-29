//! A PLUSH BOT IS SOFT LIT FUR, NOT A FLAT FILL (bot-avatars' fabric, as Electron's `Bot.tsx` draws it).
//!
//! Colin, 30 Nov, the white plush ghost side by side: Electron's is soft lit fur, the port's was "flat white with
//! dots". These measure the drawn pixels of the port's lit body; the numbers they compare against were read from
//! Electron's own canvases (the real bot-avatars 0.2.2, `drawBotAvatarFrame`, in a hidden window, sRGB).

use super::BotDrawSpec;
use super::bot_body::{BODY_OVERSCAN, BodyFrame, draw_bot_body};
use super::bot_material::{self, BodyKey, Outlines};
use crate::look::bot_stage::BotSnapshot;
use locust_core::bot_spec::{
    BotFace, Phosphor, body_color_of, hue_hex, outline_of, parse_svg_subpaths, part_pieces,
};

pub(super) fn snap(plush: bool) -> BotSnapshot {
    BotSnapshot {
        pose: locust_core::bot_rig::rest_pose(locust_core::bot_rig::BotAvatarState::Default),
        eyes: None,
        tone: Phosphor::Cyan,
        flash: None,
        flash_progress: 1.0,
        power_on: None,
        shut: 0.0,
        lag_y: 0.0,
        screen: false,
        plush,
        s_seconds: 0.0,
    }
}

pub(super) fn body(shape: &str, hue: &str, size: f32, plush: bool) -> BodyFrame {
    let snap = snap(plush);
    draw_bot_body(
        &BotDrawSpec {
            shape,
            face: BotFace::Eyes,
            hue,
            size,
            light_theme: false,
            presence: None,
            ring: false,
            snap: &snap,
        },
        2.0,
    )
}

/// The frame's pixel at body coordinates (a body at rest: no sway, no squash).
pub(super) fn at(frame: &BodyFrame, size: f32, x: f64, y: f64) -> [u8; 4] {
    let k = f64::from(frame.side) / (100.0 * f64::from(BODY_OVERSCAN));
    let origin = 50.0 * f64::from(BODY_OVERSCAN - 1.0);
    let _ = size;
    let px = (((x + origin) * k) as usize).min(frame.side as usize - 1);
    let py = (((y + origin) * k) as usize).min(frame.side as usize - 1);
    let i = (py * frame.side as usize + px) * 4;
    [
        frame.rgba[i],
        frame.rgba[i + 1],
        frame.rgba[i + 2],
        frame.rgba[i + 3],
    ]
}

pub(super) fn luminance(p: [u8; 4]) -> f64 {
    0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2])
}

/// The luminance percentiles (5th, 50th, 95th) of the opaque pixels in a band of body coordinates.
pub(super) fn band(frame: &BodyFrame, size: f32, x: (f64, f64), y: (f64, f64)) -> (f64, f64, f64) {
    let mut lum = Vec::new();
    let mut yy = y.0;
    while yy < y.1 {
        let mut xx = x.0;
        while xx < x.1 {
            let p = at(frame, size, xx, yy);
            if p[3] >= 250 {
                lum.push(luminance(p));
            }
            xx += 0.25;
        }
        yy += 0.25;
    }
    lum.sort_by(f64::total_cmp);
    let n = lum.len();
    assert!(n > 100, "the band holds the body ({n} pixels)");
    (lum[n / 20], lum[n / 2], lum[n * 19 / 20])
}

/// The luminance percentiles (5th, 50th, 95th) of the opaque pixels in a band given as fractions of the body's
/// drawn box (where its alpha passes a half): measured the same way on Electron's canvases.
pub(super) fn box_band(frame: &BodyFrame, fx: (f64, f64), fy: (f64, f64)) -> (f64, f64, f64) {
    let side = frame.side as usize;
    let (mut x0, mut y0, mut x1, mut y1) = (side, side, 0, 0);
    for y in 0..side {
        for x in 0..side {
            if frame.rgba[(y * side + x) * 4 + 3] > 128 {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
        }
    }
    let (w, h) = ((x1 - x0) as f64, (y1 - y0) as f64);
    let mut lum = Vec::new();
    for y in (y0 as f64 + fy.0 * h) as usize..(y0 as f64 + fy.1 * h) as usize {
        for x in (x0 as f64 + fx.0 * w) as usize..(x0 as f64 + fx.1 * w) as usize {
            let i = (y * side + x) * 4;
            if frame.rgba[i + 3] >= 250 {
                lum.push(luminance([
                    frame.rgba[i],
                    frame.rgba[i + 1],
                    frame.rgba[i + 2],
                    255,
                ]));
            }
        }
    }
    lum.sort_by(f64::total_cmp);
    let n = lum.len();
    assert!(n > 100, "the band holds the body ({n} pixels)");
    (lum[n / 20], lum[n / 2], lum[n * 19 / 20])
}

#[test]
fn the_white_plush_ghost_has_the_light_and_shadow_of_electrons_fur() {
    let ghost = body("ghost", "pearl", 160.0, true);
    // Below the screen, the middle three fifths: Electron's canvas reads 123 / 148 / 187 (5th / 50th / 95th).
    let (lo, mid, hi) = box_band(&ghost, (0.2, 0.8), (0.72, 0.86));
    assert!((lo - 123.0).abs() <= 12.0, "shadow {lo}");
    assert!((mid - 148.0).abs() <= 12.0, "middle {mid}");
    assert!((hi - 187.0).abs() <= 12.0, "light {hi}");
    // Not a flat fill: the fur spreads light and shadow across 40 levels or more.
    assert!(hi - lo >= 40.0, "spread {}", hi - lo);
}

#[test]
fn the_white_plastic_ghost_is_lit_as_electrons_is() {
    let ghost = body("ghost", "pearl", 160.0, false);
    // The same band on Electron's plastic canvas: 182 / 199 / 221.
    let (lo, mid, hi) = box_band(&ghost, (0.2, 0.8), (0.72, 0.86));
    assert!((lo - 182.0).abs() <= 6.0, "shadow {lo}");
    assert!((mid - 199.0).abs() <= 6.0, "middle {mid}");
    assert!((hi - 221.0).abs() <= 6.0, "light {hi}");
    // Control: plastic is smoother than fur, its spread narrower than the plush ghost's.
    let (plo, _, phi) = box_band(
        &body("ghost", "pearl", 160.0, true),
        (0.2, 0.8),
        (0.72, 0.86),
    );
    assert!(
        hi - lo < phi - plo,
        "plastic {} against plush {}",
        hi - lo,
        phi - plo
    );
}

#[test]
fn the_fur_frays_past_the_outline_where_plastic_stays_inside_it() {
    let plush = body("ghost", "pearl", 160.0, true);
    let plastic = body("ghost", "pearl", 160.0, false);
    // A ring just outside the ghost's dome, from its top round to its sides.
    let outline = parse_svg_subpaths(&outline_of("ghost").body);
    let alpha = bot_material::outline_alpha(&outline, 128);
    let form = bot_material::form_of(&alpha, 128, bot_material::HALF_DEPTH);
    let (mut frayed, mut leaked, mut ring) = (0, 0, 0);
    let mut y = 0.0;
    while y < 100.0 {
        let mut x = 0.0;
        while x < 100.0 {
            let d = form.sd_at(x, y);
            if (-1.6..=-0.6).contains(&d) {
                ring += 1;
                if at(&plush, 160.0, x, y)[3] > 20 {
                    frayed += 1;
                }
                if at(&plastic, 160.0, x, y)[3] > 20 {
                    leaked += 1;
                }
            }
            x += 0.5;
        }
        y += 0.5;
    }
    assert!(ring > 200, "the ring has room ({ring})");
    assert!(
        frayed * 4 > ring,
        "the pile reaches past the outline: {frayed} of {ring}"
    );
    // Control: plastic keeps to its outline, so the same ring is nearly empty.
    assert!(
        leaked * 20 < ring,
        "plastic stays inside: {leaked} of {ring}"
    );
}

#[test]
fn a_plush_bot_keeps_its_thin_parts_lit_as_plastic() {
    // The droid's antenna is a part: Electron draws parts as plastic behind a plush body, and they stay.
    let outline = outline_of("droid");
    let parts: Vec<Vec<[f64; 2]>> =
        part_pieces(outline.parts.as_deref().expect("the droid has parts"))
            .into_iter()
            .flat_map(parse_svg_subpaths)
            .collect();
    let body_polys = parse_svg_subpaths(&outline.body);
    let part_form = bot_material::form_of(&bot_material::outline_alpha(&parts, 128), 128, 3.0);
    let body_form = bot_material::form_of(
        &bot_material::outline_alpha(&body_polys, 128),
        128,
        bot_material::HALF_DEPTH,
    );
    let plush = body("droid", "indigo", 96.0, true);
    let (mut inside, mut kept) = (0, 0);
    let mut y = 0.0;
    while y < 100.0 {
        let mut x = 0.0;
        while x < 100.0 {
            // Well inside a part and well clear of the body and its pile.
            if part_form.sd_at(x, y) > 0.8 && body_form.sd_at(x, y) < -5.0 {
                inside += 1;
                if at(&plush, 96.0, x, y)[3] >= 128 {
                    kept += 1;
                }
            }
            x += 0.5;
        }
        y += 0.5;
    }
    assert!(
        inside > 10,
        "the droid's parts reach clear of its body ({inside})"
    );
    assert!(
        kept * 10 >= inside * 9,
        "the parts are drawn: {kept} of {inside}"
    );
    // Control: far from body and parts, the frame is empty.
    assert_eq!(at(&plush, 96.0, 2.0, 98.0)[3], 0);
}

#[test]
fn a_plush_bot_under_forty_points_wears_the_short_pile() {
    let snap_plush = snap(true);
    let spec = |size: f32| BotDrawSpec {
        shape: "ghost",
        face: BotFace::Eyes,
        hue: "pearl",
        size,
        light_theme: false,
        presence: None,
        ring: false,
        snap: &snap_plush,
    };
    let short = super::bot_body::body_key_for_tests(&spec(39.0), 2.0);
    let stock = super::bot_body::body_key_for_tests(&spec(40.0), 2.0);
    // case: Bot.tsx PLUSH_SHORT_BELOW (40): `shortPile = plush && (shownAt ?? size) < PLUSH_SHORT_BELOW`.
    assert!(short.short_pile);
    // Control: at 40 points, the library's own pile.
    assert!(!stock.short_pile);
    let snap_plastic = snap(false);
    let plastic = super::bot_body::body_key_for_tests(
        &BotDrawSpec {
            shape: "ghost",
            face: BotFace::Eyes,
            hue: "pearl",
            size: 20.0,
            light_theme: false,
            presence: None,
            ring: false,
            snap: &snap_plastic,
        },
        2.0,
    );
    // Control: plastic never wears a pile.
    assert!(!plastic.short_pile);
}

#[test]
fn the_short_pile_is_combed_closer_than_the_stock_pile() {
    // The same ghost at the same scale, lit with each pile: the short pile reaches less far past the outline.
    let outlines = || Outlines {
        body: parse_svg_subpaths(&outline_of("ghost").body),
        parts: Vec::new(),
        parts_depth: 0.4,
    };
    let color = body_color_of("ghost", hue_hex("pearl", false));
    let key = |short_pile| BodyKey {
        shape: "ghost".into(),
        color: color.clone(),
        plush: true,
        short_pile,
        dev: 128,
    };
    let short = bot_material::light_body(&key(true), &outlines());
    let stock = bot_material::light_body(&key(false), &outlines());
    let reach = |lit: &bot_material::LitBody| {
        lit.rgba
            .chunks(4)
            .filter(|p| p[3] > 0 && p[3] < 250)
            .count()
    };
    let (s, t) = (reach(&short), reach(&stock));
    assert!(
        s * 10 < t * 8,
        "short pile frays less: {s} pixels against {t}"
    );
    // Control: both are plush, so both fray some.
    assert!(s > 50);
}

#[test]
fn a_highlight_brighter_than_white_rolls_off_rather_than_clipping() {
    // bot-avatars' `Ae`: past three quarters, light eases towards white, so a fur glint at 1.5 still reads brighter
    // than one at 1.0 (about 254 against 244) instead of both clipping flat.
    let (at_one, at_one_and_a_half) = (bot_material::tone(1.0), bot_material::tone(1.5));
    assert!((at_one - 244.0).abs() <= 2.0, "1.0 tones to {at_one}");
    assert!(
        at_one_and_a_half > at_one + 6.0,
        "{at_one_and_a_half} against {at_one}"
    );
    assert!(bot_material::tone(2.5) <= 255.0);
    // Control: below three quarters there is no roll-off, plain sRGB (a half is 188).
    assert!((bot_material::tone(0.5) - 188.0).abs() <= 1.0);
}

#[test]
fn growing_fur_blurs_its_pile_without_a_new_list_for_every_row_and_column() {
    let outlines = Outlines {
        body: parse_svg_subpaths(&outline_of("cloud").body),
        parts: Vec::new(),
        parts_depth: 0.4,
    };
    let key = BodyKey {
        shape: "cloud".into(),
        color: body_color_of("cloud", hue_hex("pearl", false)),
        plush: true,
        short_pile: false,
        dev: 96,
    };
    let before = super::bot_fur::LINE_LISTS.with(|c| c.get());
    let lit = bot_material::light_body(&key, &outlines);
    let lists = super::bot_fur::LINE_LISTS.with(|c| c.get()) - before;
    assert!(lit.rgba.chunks(4).any(|p| p[3] > 0), "the fur was grown and lit");
    assert!(lists <= 2, "one plush body's blur made {lists} lists");
    // Drawn as it was with a new list for every row and column: the same pixels.
    super::bot_fur::PLAIN_LINES.with(|p| p.set(true));
    let plain = bot_material::light_body(&key, &outlines);
    super::bot_fur::PLAIN_LINES.with(|p| p.set(false));
    assert!(lit.rgba == plain.rgba, "the fur's pixels changed");
    let short = BodyKey { short_pile: true, dev: 60, ..key };
    let lit = bot_material::light_body(&short, &outlines);
    super::bot_fur::PLAIN_LINES.with(|p| p.set(true));
    let plain = bot_material::light_body(&short, &outlines);
    super::bot_fur::PLAIN_LINES.with(|p| p.set(false));
    assert!(lit.rgba == plain.rgba, "the short pile's pixels changed");
}
