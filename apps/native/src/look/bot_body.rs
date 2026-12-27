//! A bot's lit body on screen: `draw_bot_body` resamples the cached front (`bot_material`) to the rig's pose each
//! frame it moves, and `lit_bot` lays it under the face (`draw_bot_face_shape`).
//!
//! Wiring, for the views that draw faces: a still face shows `static_bot_body` under `draw_bot_face_shape`; a live
//! face keeps one `rune::Pixels` per slot and calls `paint_bot_body` beside `LiveShape::set`.

use super::bot_material::{self, BodyKey, LitBody, Outlines};
use super::{BotDrawSpec, ViewTransform, draw_size_for, still_snapshot};
use locust_core::bot_spec::{
    BOT_SHAPES, BotFace, body_color_of, hue_hex, outline_of, parse_svg_subpaths, part_pieces,
};
use crate::look::bot_stage::BotSnapshot;
use std::sync::Arc;

/// `ViewTransform::unmap` with its turn worked out once for a frame: the pose is the same for every pixel, so the
/// sines and cosines are too, and a pixel costs a few multiplies.
struct Unmap {
    cos_r: f64,
    sin_r: f64,
    /// `1 / (yaw_scale * sx)` and `1 / (pitch_scale * sy)`.
    kx: f64,
    ky: f64,
    /// Where the body's centre lands, in view units.
    ox: f64,
    oy: f64,
    /// How far one unit of depth shifts a layer (`yaw.sin()`, `pitch.sin()`).
    dx: f64,
    dy: f64,
}

impl Unmap {
    #[cfg(test)]
    fn at(&self, nx: f64, ny: f64, depth_z: f64) -> (f64, f64) {
        let rx = nx - self.ox - self.dx * depth_z;
        let ry = ny - self.oy - self.dy * depth_z;
        (50.0 + (rx * self.cos_r + ry * self.sin_r) * self.kx, 50.0 + (-rx * self.sin_r + ry * self.cos_r) * self.ky)
    }

    // The same subtraction and multiply order as at. The first subtraction
    // is shared across all depth layers and rows, not reassociated into an
    // affine increment (which would round differently).
    #[inline]
    fn at_relative(&self, x: f64, y: f64, shift: [f64; 2]) -> (f64, f64) {
        let rx = x - shift[0];
        let ry = y - shift[1];
        (50.0 + (rx * self.cos_r + ry * self.sin_r) * self.kx, 50.0 + (-rx * self.sin_r + ry * self.cos_r) * self.ky)
    }
}

impl ViewTransform {
    fn unmapper(&self) -> Unmap {
        let yaw_scale = self.pose.yaw.cos().clamp(0.45, 1.0);
        let pitch_scale = self.pose.pitch.cos().clamp(0.55, 1.0);
        let (sin_r, cos_r) = self.pose.roll.sin_cos();
        let sx = if self.pose.sx.abs() < 1e-6 { 1e-6 } else { self.pose.sx };
        let sy = if self.pose.sy.abs() < 1e-6 { 1e-6 } else { self.pose.sy };
        Unmap {
            cos_r,
            sin_r,
            kx: 1.0 / (yaw_scale * sx),
            ky: 1.0 / (pitch_scale * sy),
            ox: 50.0 + self.pose.x * 1.1,
            oy: 50.0 + self.pose.y * 1.1 + self.y_shift_100,
            dx: self.pose.yaw.sin(),
            dy: self.pose.pitch.sin(),
        }
    }

    /// The body point that `map` puts at view point `(nx, ny)` (in 0..100 view units) for a layer `depth_z` deep.
    #[cfg(test)]
    fn unmap(&self, nx: f64, ny: f64, depth_z: f64) -> (f64, f64) {
        let yaw_scale = self.pose.yaw.cos().clamp(0.45, 1.0);
        let pitch_scale = self.pose.pitch.cos().clamp(0.55, 1.0);
        let (sin_r, cos_r) = self.pose.roll.sin_cos();
        let rx = nx - 50.0 - self.pose.x * 1.1 - self.pose.yaw.sin() * depth_z;
        let ry = ny - 50.0 - self.pose.y * 1.1 - self.y_shift_100 - self.pose.pitch.sin() * depth_z;
        let x0 = rx * cos_r + ry * sin_r;
        let y0 = -rx * sin_r + ry * cos_r;
        let sx = if self.pose.sx.abs() < 1e-6 {
            1e-6
        } else {
            self.pose.sx
        };
        let sy = if self.pose.sy.abs() < 1e-6 {
            1e-6
        } else {
            self.pose.sy
        };
        (50.0 + x0 / yaw_scale / sx, 50.0 + y0 / pitch_scale / sy)
    }
}

/// How much wider than its face's box a lit body's picture is, centred on it: room for the pile and the rig's sway
/// (Electron's canvas is the bot's size times `BOT_AVATAR_OVERSCAN`, 1.5).
pub const BODY_OVERSCAN: f32 = 1.5;

/// One frame of a bot's lit body: straight-alpha sRGB RGBA, `side` pixels square, covering `BODY_OVERSCAN` times the
/// face's box and centred on it. Lay it under `draw_bot_face_shape` (see `lit_bot`).
#[derive(Clone, PartialEq)]
pub struct BodyFrame {
    pub side: u32,
    pub rgba: Vec<u8>,
}

impl std::fmt::Debug for BodyFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "BodyFrame({}x{})", self.side, self.side)
    }
}

/// The view transform `draw_bot_shape` uses for `spec`.
fn view_of(spec: &BotDrawSpec<'_>) -> ViewTransform {
    let draw_size = draw_size_for(spec.size);
    let pose = spec.snap.pose;
    let hop_lift = if spec.snap.hop { 3.5 } else { 0.0 };
    ViewTransform {
        draw_size,
        scale: draw_size / 100.0,
        pose,
        y_shift_100: -(pose.breath * 0.8 + hop_lift),
    }
}

/// Which lit body `spec` wears at `scale` device pixels a point, and the outlines it is lit from.
fn body_key(spec: &BotDrawSpec<'_>, scale: f32) -> (BodyKey, impl FnOnce() -> Outlines + use<>) {
    let shape_key = if BOT_SHAPES.contains(&spec.shape) {
        spec.shape
    } else {
        "circle"
    };
    let outline = outline_of(shape_key);
    let color = body_color_of(shape_key, hue_hex(spec.hue, spec.light_theme));
    let dev = (draw_size_for(spec.size) * scale.max(0.5)).round() as u32;
    let key = BodyKey {
        shape: shape_key.to_owned(),
        color,
        plush: spec.snap.plush,
        short_pile: spec.snap.plush && spec.size < bot_material::PLUSH_SHORT_BELOW,
        dev,
    };
    let outlines = move || Outlines {
        body: parse_svg_subpaths(&outline.body),
        parts: outline
            .parts
            .as_deref()
            .map(|p| {
                part_pieces(p)
                    .into_iter()
                    .map(parse_svg_subpaths)
                    .filter(|polys| !polys.is_empty())
                    .collect()
            })
            .unwrap_or_default(),
        parts_depth: outline.parts_depth.unwrap_or(bot_material::PARTS_DEPTH),
    };
    (key, outlines)
}

/// The lit body `spec` wears at `scale`, lit on first use and cached (`bot_material::lit_body`).
fn lit_body_for(spec: &BotDrawSpec<'_>, scale: f32) -> Arc<LitBody> {
    let (key, outlines) = body_key(spec, scale);
    bot_material::lit_body(&key, outlines)
}

// How many lit samples have been taken, for the tests that count the work a body costs.
#[cfg(test)]
thread_local! {
    /// Samples taken on this thread: per thread, so tests drawing bodies at the same time do not add to another's count.
    pub(crate) static SAMPLES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    // The coarse and side samples that avoided working out unused RGB.
    static ALPHA_SAMPLES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// `sample_lit` for a whole frame: the same taps, weights and sums in the same order (so the same bits), with the
/// texture's scale worked out once and the four bounds checks done once for a tap square wholly inside.
struct LitSampler<'a> {
    lit: &'a LitBody,
    k: f64,
    side: f64,
}

impl<'a> LitSampler<'a> {
    fn new(lit: &'a LitBody) -> Self {
        Self { lit, k: 1.0 / lit.unit(), side: lit.side as f64 }
    }

    #[inline]
    fn at(&self, x: f64, y: f64) -> [f32; 4] {
        #[cfg(test)]
        SAMPLES.with(|n| n.set(n.get() + 1));
        let fx = (x + bot_material::MARGIN + bot_material::FUR_PAD) * self.k - 0.5;
        let fy = (y + bot_material::MARGIN + bot_material::FUR_PAD) * self.k - 0.5;
        let (x0, y0) = (fx.floor(), fy.floor());
        if !(x0 >= 0.0 && y0 >= 0.0 && x0 + 1.0 < self.side && y0 + 1.0 < self.side) {
            #[cfg(test)]
            SAMPLES.with(|n| n.set(n.get() - 1));
            return sample_lit(self.lit, x, y);
        }
        let (tx, ty) = ((fx - x0) as f32, (fy - y0) as f32);
        let n = self.lit.side;
        let at = (y0 as usize * n + x0 as usize) * 4;
        let rgba = &self.lit.rgba[at..at + n * 4 + 8];
        let mut acc = [0.0_f32; 4];
        for (o, w) in [(0, (1.0 - tx) * (1.0 - ty)), (4, tx * (1.0 - ty)), (n * 4, (1.0 - tx) * ty), (n * 4 + 4, tx * ty)] {
            if w <= 0.0 {
                continue;
            }
            let a = f32::from(rgba[o + 3]) / 255.0 * w;
            acc[0] += f32::from(rgba[o]) * a;
            acc[1] += f32::from(rgba[o + 1]) * a;
            acc[2] += f32::from(rgba[o + 2]) * a;
            acc[3] += a;
        }
        acc
    }

    // Coarse visibility and the extruded sides use only alpha. Do not
    // collect RGB and throw it away. This keeps the exact same alpha taps,
    // f32 weights, division and sum order, including the edge fallback.
    #[inline]
    fn alpha_at(&self, x: f64, y: f64) -> f32 {
        #[cfg(test)]
        SAMPLES.with(|n| n.set(n.get() + 1));
        #[cfg(test)]
        ALPHA_SAMPLES.with(|n| n.set(n.get() + 1));
        let fx = (x + bot_material::MARGIN + bot_material::FUR_PAD) * self.k - 0.5;
        let fy = (y + bot_material::MARGIN + bot_material::FUR_PAD) * self.k - 0.5;
        let (x0, y0) = (fx.floor(), fy.floor());
        let (tx, ty) = ((fx - x0) as f32, (fy - y0) as f32);
        let n = self.lit.side;
        let mut acc = 0.0_f32;
        if x0 >= 0.0 && y0 >= 0.0 && x0 + 1.0 < self.side && y0 + 1.0 < self.side {
            let at = (y0 as usize * n + x0 as usize) * 4;
            let rgba = &self.lit.rgba[at..at + n * 4 + 8];
            for (o, w) in [(0, (1.0 - tx) * (1.0 - ty)), (4, tx * (1.0 - ty)), (n * 4, (1.0 - tx) * ty), (n * 4 + 4, tx * ty)] {
                if w <= 0.0 { continue; }
                acc += f32::from(rgba[o + 3]) / 255.0 * w;
            }
        } else {
            for (dx, dy, w) in [
                (0.0, 0.0, (1.0 - tx) * (1.0 - ty)),
                (1.0, 0.0, tx * (1.0 - ty)),
                (0.0, 1.0, (1.0 - tx) * ty),
                (1.0, 1.0, tx * ty),
            ] {
                let (xi, yi) = (x0 + dx, y0 + dy);
                if w <= 0.0 || xi < 0.0 || yi < 0.0 || xi >= self.side || yi >= self.side { continue; }
                let at = (yi as usize * n + xi as usize) * 4;
                acc += f32::from(self.lit.rgba[at + 3]) / 255.0 * w;
            }
        }
        acc
    }
}

/// A premultiplied bilinear read of a lit body at body coordinates.
fn sample_lit(lit: &LitBody, x: f64, y: f64) -> [f32; 4] {
    #[cfg(test)]
    SAMPLES.with(|n| n.set(n.get() + 1));
    let k = 1.0 / lit.unit();
    let fx = (x + bot_material::MARGIN + bot_material::FUR_PAD) * k - 0.5;
    let fy = (y + bot_material::MARGIN + bot_material::FUR_PAD) * k - 0.5;
    let (x0, y0) = (fx.floor(), fy.floor());
    let (tx, ty) = ((fx - x0) as f32, (fy - y0) as f32);
    let side = lit.side as f64;
    let mut acc = [0.0_f32; 4];
    for (dx, dy, w) in [
        (0.0, 0.0, (1.0 - tx) * (1.0 - ty)),
        (1.0, 0.0, tx * (1.0 - ty)),
        (0.0, 1.0, (1.0 - tx) * ty),
        (1.0, 1.0, tx * ty),
    ] {
        let (xi, yi) = (x0 + dx, y0 + dy);
        if w <= 0.0 || xi < 0.0 || yi < 0.0 || xi >= side || yi >= side {
            continue;
        }
        let at = (yi as usize * lit.side + xi as usize) * 4;
        let a = f32::from(lit.rgba[at + 3]) / 255.0 * w;
        acc[0] += f32::from(lit.rgba[at]) * a;
        acc[1] += f32::from(lit.rgba[at + 1]) * a;
        acc[2] += f32::from(lit.rgba[at + 2]) * a;
        acc[3] += a;
    }
    acc
}

/// The depth of a lit body's sides, in units (the vector body's `draw_extruded_poly` depth), and its layers.
const SIDE_DEPTH: f64 = 4.2;
const SIDE_LAYERS: usize = 7;

/// `spec`'s lit body at this frame's pose, `scale` device pixels a point: the cached front moved, squashed and
/// turned with the rig, with its sides showing behind it as the head turns. Lit once per body, size and colour;
/// this only resamples it, so a resting face that is not redrawn costs nothing.
pub fn draw_bot_body(spec: &BotDrawSpec<'_>, scale: f32) -> BodyFrame {
    let lit = lit_body_for(spec, scale);
    let vt = view_of(spec);
    warp_body(&lit, &vt, scale, true)
}

/// `body_key`'s key alone, for tests.
#[cfg(test)]
pub(super) fn body_key_for_tests(spec: &BotDrawSpec<'_>, scale: f32) -> BodyKey {
    body_key(spec, scale).0
}

/// A lit front at `pose` without its sides, for tests.
#[cfg(test)]
pub(super) fn warp_front_only_for_tests(
    lit: &LitBody,
    pose: &locust_core::bot_rig::BotAvatarPose,
    size: f32,
    scale: f32,
) -> BodyFrame {
    let draw_size = draw_size_for(size);
    let vt = ViewTransform {
        draw_size,
        scale: draw_size / 100.0,
        pose: *pose,
        y_shift_100: -(pose.breath * 0.8),
    };
    warp_body(lit, &vt, scale, false)
}

fn warp_body(lit: &LitBody, vt: &ViewTransform, scale: f32, sides: bool) -> BodyFrame {
    warp_body_within(lit, vt, scale, sides, true)
}

/// How far apart the coarse pass looks for the body, in device pixels, and how far past what it finds the fine pass
/// reaches: the body is one round blob, so nothing it has lies more than a step past a point the coarse pass saw.
const FIND_STEP: usize = 4;

fn warp_body_within(lit: &LitBody, vt: &ViewTransform, scale: f32, sides: bool, only_the_body: bool) -> BodyFrame {
    #[cfg(test)]
    if !only_the_body { return warp_body_referee(lit, vt, scale, sides, false); }
    debug_assert!(only_the_body); // the runtime always uses the covered region
    let side = (vt.draw_size * scale.max(0.5) * BODY_OVERSCAN).ceil() as usize;
    let k = f64::from(vt.draw_size * scale.max(0.5)) / 100.0;
    let origin = -50.0 * f64::from(BODY_OVERSCAN - 1.0);
    let turned =
        sides && vt.pose.yaw.sin().abs().max(vt.pose.pitch.sin().abs()) * SIDE_DEPTH > 0.05;
    let um = vt.unmapper();
    let fast = LitSampler::new(lit);
    // The division and pixel-centre origin are constant down a column.
    // Keep their exact arithmetic: never step by an accumulated delta.
    let xs: Vec<f64> = (0..side).map(|x| (x as f64 + 0.5) / k + origin - um.ox).collect();
    let front = [um.dx * 0.0, um.dy * 0.0];
    let back = [um.dx * -SIDE_DEPTH, um.dy * -SIDE_DEPTH];
    // Exactly the old depth and shading expressions, once per layer.
    let layers: [([f64; 2], [f32; 3]); SIDE_LAYERS] = std::array::from_fn(|i| {
        let frac = (i + 1) as f64 / SIDE_LAYERS as f64;
        let depth = -frac * SIDE_DEPTH;
        let shade = 1.0 - (0.25 + 0.4 * frac) as f32;
        ([um.dx * depth, um.dy * depth], lit.edge.map(|c| c * shade))
    });
    // A layer `frac` deep samples the lit front `frac` of the way along one fixed offset from where the front layer
    // does: a pixel further from the body than that offset (and a pixel's worth for the bilinear taps) has no side.
    let depth_shift = [
        SIDE_DEPTH * um.kx * (um.dx * um.cos_r + um.dy * um.sin_r),
        SIDE_DEPTH * um.ky * (-um.dx * um.sin_r + um.dy * um.cos_r),
    ];
    let side_reach = (depth_shift[0].hypot(depth_shift[1]) / lit.unit()) as f32 + 2.0;
    let clear = if turned && only_the_body { lit.clear_reach() } else { &[] };
    let lit_k = 1.0 / lit.unit();
    let lit_at = |bx: f64, by: f64| -> f32 {
        let fx = ((bx + bot_material::MARGIN + bot_material::FUR_PAD) * lit_k).round();
        let fy = ((by + bot_material::MARGIN + bot_material::FUR_PAD) * lit_k).round();
        if fx < 0.0 || fy < 0.0 || fx >= lit.side as f64 || fy >= lit.side as f64 {
            return f32::INFINITY;
        }
        clear[fy as usize * lit.side + fx as usize] / bot_material::CHAMFER_OVER
    };
    let mut rgba = vec![0u8; side * side * 4];
    // Most of the overscanned square is empty ground: a coarse pass finds where the body (and its sides, turned) can
    // land, and only that box is sampled. Every pixel it skips is one the full pass leaves transparent too.
    let (mut x0, mut y0, mut x1, mut y1) = (0, 0, side, side);
    if only_the_body {
        let seen = |ox: usize, oy: usize| {
            let y = (oy as f64 + 0.5) / k + origin - um.oy;
            let (bx, by) = um.at_relative(xs[ox], y, front);
            fast.alpha_at(bx, by) > 0.0
                || (turned && {
                    let (sx, sy) = um.at_relative(xs[ox], y, back);
                    fast.alpha_at(sx, sy) > 0.0
                })
        };
        let (mut lo_x, mut lo_y, mut hi_x, mut hi_y) = (usize::MAX, usize::MAX, 0, 0);
        for oy in (0..side).step_by(FIND_STEP) {
            for ox in (0..side).step_by(FIND_STEP) {
                if seen(ox, oy) {
                    (lo_x, lo_y, hi_x, hi_y) = (lo_x.min(ox), lo_y.min(oy), hi_x.max(ox), hi_y.max(oy));
                }
            }
        }
        if lo_x == usize::MAX {
            return BodyFrame { side: side as u32, rgba };
        }
        let reach = FIND_STEP * 2;
        (x0, y0, x1, y1) = (lo_x.saturating_sub(reach), lo_y.saturating_sub(reach), (hi_x + reach + 1).min(side), (hi_y + reach + 1).min(side));
    }
    for oy in y0..y1 {
        let y = (oy as f64 + 0.5) / k + origin - um.oy;
        for (ox, &x) in xs.iter().enumerate().take(x1).skip(x0) {
            let (bx, by) = um.at_relative(x, y, front);
            let mut acc = fast.at(bx, by);
            if turned && acc[3] < 0.999 && (acc[3] > 0.0 || !only_the_body || lit_at(bx, by) <= side_reach) {
                for &(shift, edge) in &layers {
                    let (sx, sy) = um.at_relative(x, y, shift);
                    let a = fast.alpha_at(sx, sy);
                    if a <= 0.0 {
                        continue;
                    }
                    let under = 1.0 - acc[3];
                    for ch in 0..3 {
                        acc[ch] += edge[ch] * a * under;
                    }
                    acc[3] += a * under;
                    if acc[3] >= 0.999 {
                        break;
                    }
                }
            }
            let a = acc[3].clamp(0.0, 1.0);
            if a <= 1e-4 {
                continue;
            }
            let at = (oy * side + ox) * 4;
            rgba[at] = (acc[0] / a).clamp(0.0, 255.0).round() as u8;
            rgba[at + 1] = (acc[1] / a).clamp(0.0, 255.0).round() as u8;
            rgba[at + 2] = (acc[2] / a).clamp(0.0, 255.0).round() as u8;
            rgba[at + 3] = (a * 255.0).round() as u8;
        }
    }
    BodyFrame {
        side: side as u32,
        rgba,
    }
}


// Frozen pre-243 rendering road. The old full-square witness also uses it.
#[cfg(test)]
fn warp_body_referee(lit: &LitBody, vt: &ViewTransform, scale: f32, sides: bool, only_the_body: bool) -> BodyFrame {
    let side = (vt.draw_size * scale.max(0.5) * BODY_OVERSCAN).ceil() as usize;
    let k = f64::from(vt.draw_size * scale.max(0.5)) / 100.0;
    let origin = -50.0 * f64::from(BODY_OVERSCAN - 1.0);
    let turned =
        sides && vt.pose.yaw.sin().abs().max(vt.pose.pitch.sin().abs()) * SIDE_DEPTH > 0.05;
    let um = vt.unmapper();
    let fast = LitSampler::new(lit);
    let sample = |bx: f64, by: f64| if only_the_body { fast.at(bx, by) } else { sample_lit(lit, bx, by) };
    // A layer `frac` deep samples the lit front `frac` of the way along one fixed offset from where the front layer
    // does: a pixel further from the body than that offset (and a pixel's worth for the bilinear taps) has no side.
    let depth_shift = [
        SIDE_DEPTH * um.kx * (um.dx * um.cos_r + um.dy * um.sin_r),
        SIDE_DEPTH * um.ky * (-um.dx * um.sin_r + um.dy * um.cos_r),
    ];
    let side_reach = (depth_shift[0].hypot(depth_shift[1]) / lit.unit()) as f32 + 2.0;
    let clear = if turned && only_the_body { lit.clear_reach() } else { &[] };
    let lit_k = 1.0 / lit.unit();
    let lit_at = |bx: f64, by: f64| -> f32 {
        let fx = ((bx + bot_material::MARGIN + bot_material::FUR_PAD) * lit_k).round();
        let fy = ((by + bot_material::MARGIN + bot_material::FUR_PAD) * lit_k).round();
        if fx < 0.0 || fy < 0.0 || fx >= lit.side as f64 || fy >= lit.side as f64 {
            return f32::INFINITY;
        }
        clear[fy as usize * lit.side + fx as usize] / bot_material::CHAMFER_OVER
    };
    let mut rgba = vec![0u8; side * side * 4];
    // Most of the overscanned square is empty ground: a coarse pass finds where the body (and its sides, turned) can
    // land, and only that box is sampled. Every pixel it skips is one the full pass leaves transparent too.
    let (mut x0, mut y0, mut x1, mut y1) = (0, 0, side, side);
    if only_the_body {
        let seen = |ox: usize, oy: usize| {
            let (nx, ny) = ((ox as f64 + 0.5) / k + origin, (oy as f64 + 0.5) / k + origin);
            let (bx, by) = um.at(nx, ny, 0.0);
            sample(bx, by)[3] > 0.0
                || (turned && {
                    let (sx, sy) = um.at(nx, ny, -SIDE_DEPTH);
                    sample(sx, sy)[3] > 0.0
                })
        };
        let (mut lo_x, mut lo_y, mut hi_x, mut hi_y) = (usize::MAX, usize::MAX, 0, 0);
        for oy in (0..side).step_by(FIND_STEP) {
            for ox in (0..side).step_by(FIND_STEP) {
                if seen(ox, oy) {
                    (lo_x, lo_y, hi_x, hi_y) = (lo_x.min(ox), lo_y.min(oy), hi_x.max(ox), hi_y.max(oy));
                }
            }
        }
        if lo_x == usize::MAX {
            return BodyFrame { side: side as u32, rgba };
        }
        let reach = FIND_STEP * 2;
        (x0, y0, x1, y1) = (lo_x.saturating_sub(reach), lo_y.saturating_sub(reach), (hi_x + reach + 1).min(side), (hi_y + reach + 1).min(side));
    }
    for oy in y0..y1 {
        let ny = (oy as f64 + 0.5) / k + origin;
        for ox in x0..x1 {
            let nx = (ox as f64 + 0.5) / k + origin;
            let (bx, by) = um.at(nx, ny, 0.0);
            let mut acc = sample(bx, by);
            if turned && acc[3] < 0.999 && (acc[3] > 0.0 || !only_the_body || lit_at(bx, by) <= side_reach) {
                for layer in 1..=SIDE_LAYERS {
                    let frac = layer as f64 / SIDE_LAYERS as f64;
                    let (sx, sy) = um.at(nx, ny, -frac * SIDE_DEPTH);
                    let a = sample(sx, sy)[3];
                    if a <= 0.0 {
                        continue;
                    }
                    let shade = 1.0 - (0.25 + 0.4 * frac) as f32;
                    let under = 1.0 - acc[3];
                    for ch in 0..3 {
                        acc[ch] += lit.edge[ch] * shade * a * under;
                    }
                    acc[3] += a * under;
                    if acc[3] >= 0.999 {
                        break;
                    }
                }
            }
            let a = acc[3].clamp(0.0, 1.0);
            if a <= 1e-4 {
                continue;
            }
            let at = (oy * side + ox) * 4;
            rgba[at] = (acc[0] / a).clamp(0.0, 255.0).round() as u8;
            rgba[at + 1] = (acc[1] / a).clamp(0.0, 255.0).round() as u8;
            rgba[at + 2] = (acc[2] / a).clamp(0.0, 255.0).round() as u8;
            rgba[at + 3] = (a * 255.0).round() as u8;
        }
    }
    BodyFrame {
        side: side as u32,
        rgba,
    }
}

/// Paints `spec`'s lit body at this frame's pose into `pixels` (a live face's, redrawn with its shape).
pub fn paint_bot_body(pixels: &rune::Pixels, spec: &BotDrawSpec<'_>, scale: f32) {
    let frame = draw_bot_body(spec, scale);
    pixels.set(frame.side, frame.side, frame.rgba);
}

/// How many still faces' pictures are kept.
const STILL_LIMIT: usize = 64;

/// The pictures by body, each with the moment it was last asked for, and the count those moments come from.
type Still = (u64, std::collections::HashMap<BodyKey, (u64, rune::Pixels)>);
static STILL: std::sync::OnceLock<std::sync::Mutex<Still>> = std::sync::OnceLock::new();

#[cfg(test)]
pub(crate) fn kept_still_bodies() -> usize {
    STILL.get().map_or(0, |kept| kept.lock().unwrap_or_else(std::sync::PoisonError::into_inner).1.len())
}

/// A still face's lit body (`static_bot_shape`'s), drawn once per body, size and scale and then shared, so a view
/// that is rebuilt hands the same picture back and nothing is uploaded again. Past `STILL_LIMIT` the least recently
/// used goes, alone: a face on screen is not painted and uploaded again because another one came.
pub fn static_bot_body(
    shape: &str,
    hue: &str,
    size: f32,
    plush: bool,
    light_theme: bool,
    scale: f32,
) -> rune::Pixels {
    let snap = still_snapshot(false, plush);
    let spec = BotDrawSpec {
        shape,
        face: BotFace::Eyes,
        hue,
        size,
        light_theme,
        presence: None,
        ring: false,
        snap: &snap,
    };
    let (key, _) = body_key(&spec, scale);
    let mut kept = STILL
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (clock, still) = &mut *kept;
    *clock += 1;
    if let Some((used, pixels)) = still.get_mut(&key) {
        *used = *clock;
        return pixels.clone();
    }
    let pixels = rune::Pixels::new();
    paint_bot_body(&pixels, &spec, scale);
    if still.len() >= STILL_LIMIT
        && let Some(oldest) = still.iter().min_by_key(|(_, (used, _))| *used).map(|(key, _)| key.clone())
    {
        still.remove(&oldest);
    }
    still.insert(key, (*clock, pixels.clone()));
    pixels
}

/// Device pixels a point that views light their bodies at: they are not told the window's scale, and a Retina
/// display is two.
pub const BODY_SCALE: f32 = 2.0;

/// What a body's picture is warped for (`view_of`): the pose's place, turn, squash and breath, and a hop. A face whose
/// eyes alone moved (a blink, a glance) keeps the picture it has.
pub fn body_pose_key(spec: &BotDrawSpec<'_>) -> [u64; 9] {
    let p = spec.snap.pose;
    [
        p.x,
        p.y,
        p.yaw,
        p.pitch,
        p.roll,
        p.sx,
        p.sy,
        p.breath,
        f64::from(u8::from(spec.snap.hop)),
    ]
    .map(f64::to_bits)
}

/// Where a placed body's picture goes this frame (`turned_body`): it is painted for the head's turn alone, and its
/// place, squash and tilt are the GPU's (`lit_bot_placed`), exactly as `ViewTransform::map` lays a body out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BodyPlace {
    /// The shift of the body's centre, in points.
    pub dx: f32,
    pub dy: f32,
    /// The pose's own stretch (the turn's foreshortening is in the picture).
    pub sx: f32,
    pub sy: f32,
    /// The tilt, in radians, about the body's centre.
    pub roll: f32,
}

/// How far the head may turn (yaw or pitch, radians) before its body is painted again: the picture's foreshortening
/// and the sides it shows are off by at most half this, under a tenth of a point at the buddy's size.
pub const TURN_STEP: f64 = 0.03;

/// The turn a placed body's picture is painted for, in `TURN_STEP`s, and its finish.
pub fn turn_key(spec: &BotDrawSpec<'_>) -> (i64, i64, bool) {
    let p = spec.snap.pose;
    ((p.yaw / TURN_STEP).round() as i64, (p.pitch / TURN_STEP).round() as i64, spec.snap.plush)
}

/// `spec`'s pose with nothing but the head's turn: what a placed body's picture is painted at.
pub fn turn_only(spec: &BotDrawSpec<'_>) -> BotSnapshot {
    let p = spec.snap.pose;
    let mut snap = spec.snap.clone();
    snap.pose = locust_core::bot_rig::BotAvatarPose {
        yaw: p.yaw,
        pitch: p.pitch,
        ..locust_core::bot_rig::rest_pose(locust_core::bot_rig::BotAvatarState::Default)
    };
    snap.pose.w = p.w;
    snap.hop = false;
    snap
}

/// Where `spec`'s body lands this frame, for a picture painted at `turn_only` (`ViewTransform::map`: stretch, turn,
/// tilt, then shift; a view unit is a hundredth of the face's size).
pub fn body_place(spec: &BotDrawSpec<'_>) -> BodyPlace {
    let vt = view_of(spec);
    let p = vt.pose;
    let unit = spec.size / 100.0;
    BodyPlace {
        dx: (p.x * 1.1) as f32 * unit,
        dy: (p.y * 1.1 + vt.y_shift_100) as f32 * unit,
        sx: p.sx as f32,
        sy: p.sy as f32,
        roll: p.roll as f32,
    }
}

/// How far the body's tilt may drift before its picture is painted again, in radians. The cover's bots tilt a few
/// degrees all the time and the Rune has no live rotation, so the tilt is painted into the picture at this step; the
/// picture is off by at most half of it, 0.005 rad, which is a quarter of a point at the corner of a cover bot's body.
pub const ROLL_STEP: f64 = 0.01;

/// What a cover bot's picture is painted for, in steps: the head's turn, the body's tilt and its finish.
pub fn rolled_key(spec: &BotDrawSpec<'_>) -> (i64, i64, i64, bool) {
    let (yaw, pitch, _) = turn_key(spec);
    (yaw, pitch, (spec.snap.pose.roll / ROLL_STEP).round() as i64, spec.snap.plush)
}

/// `turn_only`, tilted to the step `rolled_key` names.
pub fn rolled_only(spec: &BotDrawSpec<'_>) -> BotSnapshot {
    let mut snap = turn_only(spec);
    snap.pose.roll = (spec.snap.pose.roll / ROLL_STEP).round() * ROLL_STEP;
    snap
}

/// Where a rolled picture lands this frame, as the `[x, y, width, height]` `live_rect` binds: the shift and stretch of
/// `body_place`, the tilt being in the picture already.
pub fn rolled_rect(spec: &BotDrawSpec<'_>) -> [f32; 4] {
    let place = body_place(spec);
    let wide = spec.size * BODY_OVERSCAN;
    let (w, h) = (wide * place.sx, wide * place.sy);
    [(spec.size - w) * 0.5 + place.dx, (spec.size - h) * 0.5 + place.dy, w, h]
}

/// `lit_bot` with the body's picture placed by a live rect (`rolled_rect`): the poll moves it each step with no
/// rebuild and no repaint.
pub fn lit_bot_rolled(body: &rune::Pixels, rect: &rune::Live<[f32; 4]>, face: rune::El, size: f32) -> rune::El {
    let wide = size * BODY_OVERSCAN;
    let over = (wide - size) * 0.5;
    rune::el()
        .size(size, size)
        .child(
            rune::el()
                .key("lit-body")
                .absolute(-over, -over)
                .size(wide, wide)
                .pixels(body)
                .live_rect(rect)
                .a11y_hidden(),
        )
        .child(face.absolute(0.0, 0.0))
}

/// `lit_bot` with the body's picture placed by the GPU (`body_place`): shifted, stretched about its centre and tilted,
/// at once each frame, so a moving body costs no repaint.
pub fn lit_bot_placed(body: &rune::Pixels, place: BodyPlace, face: rune::El, size: f32) -> rune::El {
    let wide = size * BODY_OVERSCAN;
    let (w, h) = (wide * place.sx, wide * place.sy);
    rune::el()
        .size(size, size)
        .child(
            rune::el()
                .key("lit-body")
                .absolute((size - w) * 0.5 + place.dx, (size - h) * 0.5 + place.dy)
                .size(w, h)
                .pixels(body)
                .rotate(place.roll)
                .instant_changes()
                .a11y_hidden(),
        )
        .child(face.absolute(0.0, 0.0))
}

/// A face drawn over its lit body: the body's picture behind, `BODY_OVERSCAN` times the face's `size`, centred; the
/// face (`draw_bot_face_shape` in a canvas, live or not) in front.
pub fn lit_bot(body: &rune::Pixels, face: rune::El, size: f32) -> rune::El {
    let wide = size * BODY_OVERSCAN;
    let over = (wide - size) * 0.5;
    rune::el()
        .size(size, size)
        .child(
            rune::el()
                .absolute(-over, -over)
                .size(wide, wide)
                .pixels(body)
                .a11y_hidden(),
        )
        .child(face.absolute(0.0, 0.0))
}

#[cfg(test)]
#[path = "the_body_is_sampled_only_where_it_lands_tests.rs"]
mod the_body_is_sampled_only_where_it_lands_tests;
