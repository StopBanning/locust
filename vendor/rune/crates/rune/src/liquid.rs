//! A filtered, single liquid surface. The motion and filter graph follow liquid-gooey 0.2.1:
//! LiquidItem.tsx:121–125,171–187; observer.ts:444–484,1003–1006,1162–1169,1229–1238;
//! filter.tsx:4–7,52–79,98–115,146–162. Horizontal movement needs no rotated texture.
//! Copyright (c) 2026 Jakub (liquid-gooey, MIT); see liquid-LICENSE.

use crate::{Color, Pixels, Shadow};

/// Tune a horizontal liquid surface. Filter dimensions, like an SVG filter's, are in points
/// and do not stretch with its source mask. The element's layout remains the target box.
/// The filled rounded rectangle and its outer shadows are rasterized as one surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiquidMove {
    pub springiness: f32,
    pub wobble: f32,
    pub stretch: f32,
    pub blur: f32,
    pub contrast: f32,
}

#[derive(Clone, PartialEq)]
pub(crate) struct Raster {
    pub rect: [f32; 4],
    pub radius: [f32; 2],
    pub scale: f32,
    pub fill: Color,
    pub shadows: Vec<Shadow>,
    pub tuning: LiquidMove,
}

pub(crate) struct Surface {
    centre: f64,
    velocity: f64,
    target: f64,
    last: f64,
    last_raster: Option<Raster>,
    pub pixels: Pixels,
    pub region: [f32; 4],
}

impl Surface {
    pub fn new(centre: f32, now: f64) -> Self {
        Self { centre: centre as f64, velocity: 0.0, target: centre as f64, last: now, last_raster: None,
            pixels: Pixels::new(), region: [0.0; 4] }
    }

    pub fn step(&mut self, target: f32, scale: f32, tuning: LiquidMove, now: f64, frame_dt: f64, still: bool) -> (f32, [f32; 2], bool) {
        let target = target as f64;
        let dt = (now - self.last).clamp(0.0, 0.25);
        self.last = now;
        if still {
            self.centre = target;
            self.velocity = 0.0;
        } else if dt > 0.0 {
            let stiffness = 380.0 * 10_f64.powf(tuning.springiness.clamp(0.0, 1.0) as f64 - 0.5);
            let damping = 18.0 * (stiffness / 380.0).sqrt()
                * (1.0 - 1.1 * tuning.wobble.clamp(0.0, 1.0) as f64).max(0.12) / 0.45;
            // An idle host may first paint a new pointer target seconds after the
            // last frame. The slept interval belongs to the old target, not the drag.
            let fresh = if target == self.target { dt } else { frame_dt.clamp(0.0, dt) };
            let old = self.target;
            self.integrate(old, stiffness, damping, dt - fresh);
            self.integrate(target, stiffness, damping, fresh);
        }
        self.target = target;
        let speed = self.velocity.abs() / f64::from(scale);
        let moving = speed >= 1.0 || (self.centre - target).abs() >= f64::from(scale) * 0.05;
        if !moving {
            self.centre = target;
            self.velocity = 0.0;
        }
        let stretch = if speed > 2.0 { (speed * 0.0006).min(0.5 * tuning.stretch.clamp(0.0, 1.0) as f64) } else { 0.0 };
        let rounded = |v: f64| (v * 1000.0).round() as f32 / 1000.0;
        (self.centre as f32, [rounded(1.0 + stretch), rounded(1.0 / (1.0 + stretch * 0.65))], moving)
    }

    fn integrate(&mut self, target: f64, stiffness: f64, damping: f64, dt: f64) {
        if dt <= 0.0 { return; }
        let steps = (dt * 60.0).ceil() as u32;
        let h = dt / steps as f64;
        for _ in 0..steps {
            self.velocity += (stiffness * (target - self.centre) - damping * self.velocity) * h;
            self.centre += self.velocity * h;
        }
    }

    pub fn raster(&mut self, args: Raster) {
        // Integer translations do not change the pixel mask. Reuse the atlas slot both
        // at rest and while the parent moves by whole device pixels.
        let base = [args.rect[0].floor(), args.rect[1].floor()];
        let mut args = args;
        args.rect[0] -= base[0];
        args.rect[1] -= base[1];
        if self.last_raster.as_ref() == Some(&args) {
            let [_, _, w, h] = self.region;
            let margin = margin(&args);
            self.region = [base[0] - margin, base[1] - margin, w, h];
            return;
        }
        let margin = margin(&args);
        let [cx, cy, w, h] = args.rect;
        let width = (w + margin * 2.0 + 2.0).ceil() as usize;
        let height = (h + margin * 2.0 + 2.0).ceil() as usize;
        self.region = [base[0] - margin, base[1] - margin, width as f32, height as f32];
        // Small control surfaces share the existing 1024px streaming atlas.
        if width > 512 || height > 512 {
            self.pixels.set(0, 0, Vec::new());
            self.last_raster = Some(args);
            return;
        }
        let mut mask = vec![0.0; width * height];
        let [rx, ry] = [args.radius[0].min(w / 2.0), args.radius[1].min(h / 2.0)];
        for (i, a) in mask.iter_mut().enumerate() {
            let x = (i % width) as f32 - margin - cx;
            let y = (i / width) as f32 - margin - cy;
            // Integrate the transformed round rect's coverage at subpixels, like the
            // SVG SourceGraphic, before sending its alpha through the filter graph.
            let mut covered = 0;
            for xx in 0..4 {
                let dx = (x + (xx as f32 + 0.5) * 0.25).abs();
                if dx >= w / 2.0 { continue; }
                for yy in 0..4 {
                    let dy = (y + (yy as f32 + 0.5) * 0.25).abs();
                    if dy < h / 2.0 && ((dx - w / 2.0 + rx).max(0.0) / rx.max(0.001)).powi(2)
                        + ((dy - h / 2.0 + ry).max(0.0) / ry.max(0.001)).powi(2) <= 1.0 {
                        covered += 1;
                    }
                }
            }
            *a = covered as f32 / 16.0 * args.fill.a;
        }
        let mut shape = gaussian(&mask, width, args.tuning.blur * args.scale);
        let intercept = ((0.5 - args.tuning.contrast * (5.0 / 12.0)) * 100.0).round() / 100.0;
        for a in &mut shape { *a = (*a * args.tuning.contrast + intercept).clamp(0.0, 1.0); }
        // SourceGraphic atop goo has the goo alpha; the two have identical RGB for a
        // solid-colour source. The shadows consume this new silhouette, not the old box.
        let mut out = vec![[0.0; 4]; shape.len()];
        for shadow in args.shadows.iter().filter(|s| !s.inset && s.spread != 0.0 && s.color.a > 0.0).rev() {
            let spread = (shadow.spread * args.scale).abs().floor() as usize;
            let scaled = morphology(&shape, width, spread, shadow.spread > 0.0);
            let blurred = gaussian(&scaled, width, shadow.blur * args.scale / 2.0);
            composite_shadow(&mut out, &blurred, width, shadow, args.scale, false);
        }
        let fill = srgb(args.fill);
        for (px, a) in out.iter_mut().zip(shape) { over(px, fill, a, false); }
        // Gooey.tsx:123–130 uses CSS drop-shadow for zero-spread shadows, in list
        // order. Unlike box-shadow, the third argument there is sigma. Each pass
        // sees the alpha of ALL prior passes, including the actual goo surface.
        for shadow in args.shadows.iter().filter(|s| !s.inset && s.spread == 0.0 && s.color.a > 0.0) {
            let alpha: Vec<_> = out.iter().map(|p| p[3]).collect();
            let blurred = gaussian(&alpha, width, shadow.blur * args.scale);
            composite_shadow(&mut out, &blurred, width, shadow, args.scale, true);
        }
        let mut rgba = Vec::with_capacity(out.len() * 4);
        let byte = |a: f32| (a.clamp(0.0, 1.0) * 255.0).round() as u8;
        for px in out {
            for c in &px[..3] { rgba.push(byte(*c / px[3].max(f32::EPSILON))); }
            rgba.push(byte(px[3]));
        }
        self.pixels.set(width as u32, height as u32, rgba);
        self.last_raster = Some(args);
    }
}

fn margin(args: &Raster) -> f32 {
    let support = args.shadows.iter().filter(|s| !s.inset).map(|s| {
        s.x.abs().max(s.y.abs()) + s.spread.abs() + s.blur * if s.spread == 0.0 { 3.0 } else { 1.5 }
    }).sum::<f32>();
    ((3.0 * args.tuning.blur + support) * args.scale + 2.0).ceil()
}

fn srgb(color: Color) -> [f32; 3] {
    // Gooey.tsx:173 sets the graph's interpolation space to sRGB.
    [color.r, color.g, color.b].map(crate::color::srgb_encode)
}

fn over(dst: &mut [f32; 4], source: [f32; 3], a: f32, behind: bool) {
    let (ink, prior) = if behind { (a * (1.0 - dst[3]), 1.0) } else { (a, 1.0 - a) };
    for (d, s) in dst.iter_mut().zip([source[0], source[1], source[2], 1.0]) {
        *d = ink * s + prior * *d;
    }
}

fn composite_shadow(out: &mut [[f32; 4]], alpha: &[f32], width: usize, shadow: &Shadow, scale: f32, behind: bool) {
    let color = srgb(shadow.color);
    for (i, px) in out.iter_mut().enumerate() {
        let x = (i % width) as f32 - shadow.x * scale;
        let y = (i / width) as f32 - shadow.y * scale;
        let [u, v] = [x - x.floor(), y - y.floor()];
        let (x, y) = (x.floor() as i32, y.floor() as i32);
        let top = sample(alpha, width, x, y) * (1.0 - u) + sample(alpha, width, x + 1, y) * u;
        let bottom = sample(alpha, width, x, y + 1) * (1.0 - u) + sample(alpha, width, x + 1, y + 1) * u;
        over(px, color, (top * (1.0 - v) + bottom * v) * shadow.color.a, behind);
    }
}

fn sample(values: &[f32], width: usize, x: i32, y: i32) -> f32 {
    if x < 0 || y < 0 || x as usize >= width { return 0.0; }
    values.get(y as usize * width + x as usize).copied().unwrap_or(0.0)
}

fn gaussian(values: &[f32], width: usize, sigma: f32) -> Vec<f32> {
    if sigma <= 0.0 { return values.to_vec(); }
    let radius = (sigma * 3.0).ceil() as i32;
    let mut weights: Vec<_> = (-radius..=radius).map(|r| (-0.5 * (r as f32 / sigma).powi(2)).exp()).collect();
    let sum = weights.iter().sum::<f32>();
    weights.iter_mut().for_each(|w| *w /= sum);
    let mut out = values.to_vec();
    let mut tmp = vec![0.0; values.len()];
    for axis in [0, 1] {
        for (i, a) in tmp.iter_mut().enumerate() {
            let (x, y) = ((i % width) as i32, (i / width) as i32);
            *a = (-radius..=radius).zip(&weights).map(|(r, weight)| {
                sample(&out, width, x + if axis == 0 { r } else { 0 }, y + if axis == 1 { r } else { 0 }) * weight
            }).sum();
        }
        std::mem::swap(&mut out, &mut tmp);
    }
    out
}

fn morphology(values: &[f32], width: usize, n: usize, dilate: bool) -> Vec<f32> {
    let bin: Vec<_> = values.iter().map(|a| (a * 60.0 - 29.5).clamp(0.0, 1.0)).collect();
    let n = n as i32;
    (0..values.len()).map(|i| {
        let (x, y) = ((i % width) as i32, (i / width) as i32);
        let mut a = if dilate { 0.0_f32 } else { 1.0 };
        for dx in -n..=n {
            for dy in -n..=n {
                let s = sample(&bin, width, x + dx, y + dy);
                a = if dilate { a.max(s) } else { a.min(s) };
            }
        }
        a
    }).collect()
}
