//! A bot's lit body, as bot-avatars 0.2.2 lights it: plastic or fabric (plush), drawn once into a cached picture.
//!
//! Ported from bot-avatars 0.2.2 (`dist/index.es.js`), the library Electron's `Bot.tsx` draws every bot with:
//!
//! > MIT License
//! >
//! > Copyright (c) 2026 Jakub Antalik
//! >
//! > Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
//! > documentation files (the "Software"), to deal in the Software without restriction, including without limitation
//! > the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to
//! > permit persons to whom the Software is furnished to do so, subject to the following conditions:
//! >
//! > The above copyright notice and this permission notice shall be included in all copies or substantial portions of
//! > the Software.
//! >
//! > THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO
//! > THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
//! > AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF
//! > CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS
//! > IN THE SOFTWARE.
//!
//! How the library lights a body, and what is kept of it here:
//!
//! 1. The outline is inflated into a height field (`Form`): a distance field from its edge, a Poisson bulge, and per
//!    pixel a normal and an ambient-occlusion term (`form_of`, the library's `Lc`).
//! 2. A 64 x 64 lit sphere (a matcap) is shaded for the body's colour and the light (`plastic_matcap` is `Dc`,
//!    `fabric_matcap` is `y1`), and every body pixel looks its normal up in it (`shade_front`, `zc`).
//! 3. Plush adds a procedural pile (`bot_fur`, the library's `Or`): a ragged mask, dark and light tints, glints.
//! 4. The front is laid over a fill of its own edge colours (`edge_rays`/`edge_gradient`, `va`/`Da`), as
//!    `drawBotAvatarFrame` composes it for a bot facing the viewer.
//!
//! The library re-lights whenever the head turns more than 1/48 of the way; here the front is lit once, facing the
//! viewer, and only moved and turned with the rig afterwards (KNOWN-DIFFERENCES). Electron always passes
//! `theme: 'dark'`, no `vivid`, no `shine`, no `sheen`, and the library's own defaults for the rest; only those paths
//! are ported.

use super::bot_fur::{self, Fur, FurParams};
use super::bot_paint::{fill_coverage, sample_plane};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// The margin round the 100-unit body box (`ot`), and the box with it (`Tt`).
pub(crate) const MARGIN: f64 = 3.0;
pub(crate) const SPAN: f64 = 100.0 + 2.0 * MARGIN;
/// The matcap's side (`jn`).
const MATCAP: usize = 64;
/// How far plush pile reaches past the box (`vo`), and the box with it (`Vn`).
pub(crate) const FUR_PAD: f64 = 20.0;
pub(crate) const FUR_SPAN: f64 = SPAN + 2.0 * FUR_PAD;
/// The library's half depth: 15 units at its default depth 0.65 (`V1 * depth`).
pub(crate) const HALF_DEPTH: f64 = 15.0 * 0.65;
/// A part's depth, of the body's, when its outline says none (`partsDepth ?? 0.4`).
pub(crate) const PARTS_DEPTH: f64 = 0.4;
/// Below this many points on screen a plush bot wears the short pile (Bot.tsx `PLUSH_SHORT_BELOW`).
pub(crate) const PLUSH_SHORT_BELOW: f32 = 40.0;
/// The front light of the short pile, degrees (Bot.tsx `SHORT_PILE_LIGHT_FRONT`); the library's own is 32.
const SHORT_PILE_LIGHT_FRONT: f64 = 72.0;
const DEFAULT_LIGHT_FRONT: f64 = 32.0;

/// The library's lighting settings for one shading (`Gr`), with `drawBotAvatarFrame`'s defaults.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Lighting {
    pub shadow: f64,
    pub highlight: f64,
    /// Where the light comes from, degrees clockwise from straight up.
    pub light: f64,
    pub rim: f64,
    pub spread: f64,
    /// How far the light swings toward the viewer, radians (`lightFront`).
    pub front: f64,
}

impl Lighting {
    pub fn fabric(short_pile: bool) -> Lighting {
        let front = if short_pile {
            SHORT_PILE_LIGHT_FRONT
        } else {
            DEFAULT_LIGHT_FRONT
        };
        Lighting {
            shadow: 1.15,
            highlight: 1.45,
            light: 295.0,
            rim: 0.6,
            spread: 1.6,
            front: front.to_radians(),
        }
    }

    pub fn plastic() -> Lighting {
        Lighting {
            shadow: 0.35,
            highlight: 1.3,
            light: 300.0,
            rim: 0.5,
            spread: 1.55,
            front: DEFAULT_LIGHT_FRONT.to_radians(),
        }
    }

    /// The light's direction on the picture (`lx`, `ly`): `sin` and `-cos` of its angle.
    pub fn dir(&self) -> (f64, f64) {
        let a = self.light.to_radians();
        (a.sin(), -a.cos())
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Colour.
// ---------------------------------------------------------------------------------------------------------------

fn srgb_to_linear(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(c: f64) -> f64 {
    if c <= 0.0031308 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// A linear colour as an sRGB byte value, 0 to 255 (`io`).
fn to_byte(c: f64) -> f64 {
    if c <= 0.0 {
        0.0
    } else if c >= 1.0 {
        255.0
    } else {
        255.0 * linear_to_srgb(c)
    }
}

/// `Ae`: a linear value to an sRGB byte, its top quarter rolled off rather than clipped.
pub(super) fn tone(c: f64) -> f64 {
    const RANGE: f64 = 2.5;
    let n = c.clamp(0.0, RANGE);
    // The library reads a 2048-entry table at the bucket's centre; the curve itself is this.
    let n = ((n * 2048.0 / RANGE).floor().min(2047.0) + 0.5) * RANGE / 2048.0;
    let o = if n <= 0.75 {
        n
    } else {
        0.75 + 0.25 * (1.0 - (-(n - 0.75) / 0.25).exp())
    };
    255.0 * linear_to_srgb(o)
}

/// A body colour (`#rrggbb`, `rgb()` or `hsl()`) as linear light (`Os`).
pub(crate) fn linear_of(css: &str) -> [f64; 3] {
    let rgb = locust_core::bot_spec::parse_css_rgb(css).unwrap_or([128.0, 128.0, 128.0]);
    rgb.map(|c| srgb_to_linear(c.round().clamp(0.0, 255.0) / 255.0))
}

fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = if x <= a {
        0.0
    } else if x >= b {
        1.0
    } else {
        (x - a) / (b - a)
    };
    t * t * (3.0 - 2.0 * t)
}

fn norm3(v: [f64; 3]) -> [f64; 3] {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let n = if n == 0.0 { 1.0 } else { n };
    [v[0] / n, v[1] / n, v[2] / n]
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// `$r`: `a` swung toward `b` by `angle`.
pub(crate) fn swing(a: [f64; 3], b: [f64; 3], angle: f64) -> [f64; 3] {
    let (s, c) = angle.sin_cos();
    norm3([
        a[0] * c + b[0] * s,
        a[1] * c + b[1] * s,
        a[2] * c + b[2] * s,
    ])
}

/// `Er`: the back light, tipped away from the viewer.
pub(crate) fn tipped_back(back: [f64; 3], view: [f64; 3]) -> [f64; 3] {
    norm3([
        0.94 * back[0] - 0.34 * view[0],
        0.94 * back[1] - 0.34 * view[1],
        0.94 * back[2] - 0.34 * view[2],
    ])
}

/// `ze`: the back light's direction on the picture, from the key light's.
pub(crate) fn back_dir(lx: f64, ly: f64) -> (f64, f64) {
    let o = -0.5 * lx;
    let s = -0.5 * ly - 0.87;
    let a = o.hypot(s);
    let a = if a == 0.0 { 1.0 } else { a };
    (o / a, s / a)
}

/// The light's vectors for a body facing the viewer, unrolled (`x1` at yaw, pitch and roll 0).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Light {
    pub l: [f64; 3],
    pub v: [f64; 3],
    pub h: [f64; 3],
    pub u: [f64; 3],
    pub w: [f64; 3],
    pub a: [f64; 3],
    pub b: [f64; 3],
    pub d: [f64; 3],
    pub k: [f64; 3],
}

impl Light {
    pub fn facing(lighting: &Lighting) -> Light {
        let (lx, ly) = lighting.dir();
        let tilt = 48.0_f64.to_radians();
        let l = norm3([tilt.cos() * lx, tilt.cos() * ly, tilt.sin()]);
        let v = [0.0, 0.0, 1.0];
        let h = norm3([l[0] + v[0], l[1] + v[1], l[2] + v[2]]);
        let u = norm3([lx, ly, 0.0]);
        let (c80, s80) = (80.0_f64.to_radians().cos(), 80.0_f64.to_radians().sin());
        let (ax, ay) = (c80 * lx - s80 * ly, s80 * lx + c80 * ly);
        let w = norm3([0.55 * ax, 0.55 * ay, 0.83]);
        let x = norm3([w[1], -w[0], 0.0]);
        let p = [
            w[1] * x[2] - w[2] * x[1],
            w[2] * x[0] - w[0] * x[2],
            w[0] * x[1] - w[1] * x[0],
        ];
        let (bx, by) = back_dir(lx, ly);
        Light {
            l,
            v,
            h,
            u,
            w,
            a: norm3(x),
            b: norm3(p),
            d: [0.0, 1.0, 0.0],
            k: norm3([bx, by, 0.0]),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The height field.
// ---------------------------------------------------------------------------------------------------------------

/// The body inflated from its outline (`Lc`), `n` x `n` over the box `SPAN` units across.
#[derive(Clone, Debug)]
pub(crate) struct Form {
    pub n: usize,
    /// Each pixel's matcap cell (`i00`) and where in it (`wx`, `wy`, of 255).
    pub cell: Vec<u16>,
    pub wx: Vec<u8>,
    pub wy: Vec<u8>,
    /// Ambient occlusion, 1 to 255; 0 off the body.
    pub ao: Vec<u8>,
    /// Signed distance to the edge, in body units: positive inside.
    pub sd: Vec<f32>,
    /// The bulge's height, in body units.
    pub h: Vec<f32>,
}

/// The height field's side for a body this many device pixels across (`Ar`).
pub(crate) fn form_side(dev: f64) -> usize {
    if dev <= 100.0 {
        64
    } else if dev <= 224.0 {
        96
    } else {
        128
    }
}

/// `pa`: the 1D squared distance transform (Felzenszwalb), with each sample's nearest seed.
fn distance_1d(
    f: &[f32],
    n: usize,
    d: &mut [f32],
    nearest: &mut [i32],
    v: &mut [i32],
    z: &mut [f32],
) {
    let mut k = 0usize;
    v[0] = 0;
    z[0] = -1e30;
    z[1] = 1e30;
    for q in 1..n {
        let mut s;
        loop {
            let p = v[k] as usize;
            s = ((f[q] + (q * q) as f32) - (f[p] + (p * p) as f32)) / (2.0 * (q as f32 - p as f32));
            if s > z[k] {
                break;
            }
            // The first seed's boundary is -inf, so this never underflows.
            k -= 1;
        }
        k += 1;
        v[k] = q as i32;
        z[k] = s;
        z[k + 1] = 1e30;
    }
    k = 0;
    for q in 0..n {
        while z[k + 1] < q as f32 {
            k += 1;
        }
        let p = v[k] as usize;
        let dq = q as f32 - p as f32;
        d[q] = dq * dq + f[p];
        nearest[q] = p as i32;
    }
}

/// `Oe`: the squared distance from every pixel to the nearest pixel whose `mask` equals `seed`, with that pixel.
fn distance_2d(mask: &[u8], seed: u8, n: usize, out: &mut [f32], mut nearest: Option<&mut [i32]>) {
    const FAR: f32 = 1e12;
    let mut f = vec![0.0_f32; n];
    let mut d = vec![0.0_f32; n];
    let mut idx = vec![0_i32; n];
    let mut v = vec![0_i32; n];
    let mut z = vec![0.0_f32; n + 1];
    let mut col_d = vec![0.0_f32; n * n];
    let mut col_i = vec![0_i32; n * n];
    for c in 0..n {
        for r in 0..n {
            f[r] = if mask[r * n + c] == seed { 0.0 } else { FAR };
        }
        distance_1d(&f, n, &mut d, &mut idx, &mut v, &mut z);
        for r in 0..n {
            col_d[r * n + c] = d[r];
            col_i[r * n + c] = idx[r];
        }
    }
    for r in 0..n {
        let row = r * n;
        f.copy_from_slice(&col_d[row..row + n]);
        distance_1d(&f, n, &mut d, &mut idx, &mut v, &mut z);
        for c in 0..n {
            out[row + c] = d[c];
            if let Some(nearest) = nearest.as_deref_mut() {
                let from = idx[c] as usize;
                nearest[row + c] = col_i[row + from] * n as i32 + from as i32;
            }
        }
    }
}

/// `pe`: a 1-4-6-4-1 blur across, then down, in place.
fn blur5(t: &mut [f32], n: usize, tmp: &mut [f32]) {
    for s in 0..n {
        let a = s * n;
        for e in 0..n {
            let r = e.saturating_sub(2);
            let i = e.saturating_sub(1);
            let l = (e + 1).min(n - 1);
            let h = (e + 2).min(n - 1);
            tmp[a + e] =
                (t[a + r] + 4.0 * t[a + i] + 6.0 * t[a + e] + 4.0 * t[a + l] + t[a + h]) * 0.0625;
        }
    }
    for s in 0..n {
        for a in 0..n {
            let e = a.saturating_sub(2);
            let r = a.saturating_sub(1);
            let i = (a + 1).min(n - 1);
            let l = (a + 2).min(n - 1);
            t[a * n + s] = (tmp[e * n + s]
                + 4.0 * tmp[r * n + s]
                + 6.0 * tmp[a * n + s]
                + 4.0 * tmp[i * n + s]
                + tmp[l * n + s])
                * 0.0625;
        }
    }
}

struct Level {
    n: usize,
    mask: Vec<u8>,
    phi: Vec<f32>,
}

/// `Ic`: the bulge, as the solution of a Poisson equation inside the outline (multigrid, coarse to fine).
fn bulge(alpha: &[u8], n: usize, unit: f64) -> Vec<f32> {
    let mut levels: Vec<Level> = Vec::new();
    let (mut e, mut r) = (n, 1usize);
    loop {
        let mut mask = vec![0u8; e * e];
        for l in 0..e {
            for h in 0..e {
                let mut d = 0u32;
                for u in 0..r {
                    for c in 0..r {
                        d += u32::from(alpha[(l * r + u) * n + h * r + c]);
                    }
                }
                mask[l * e + h] = u8::from(d >= 128 * (r * r) as u32);
            }
        }
        levels.push(Level {
            n: e,
            mask,
            phi: vec![0.0; e * e],
        });
        if r == 4 {
            break;
        }
        e >>= 1;
        r <<= 1;
        if !(r <= 4 && e % 2 == 0) {
            break;
        }
    }
    let relax = |level: &mut Level, step: f64, iterations: usize, omega: f32| {
        let (h, c) = (level.n, (step * step) as f32);
        for _ in 0..iterations {
            for b in 1..h - 1 {
                for y in 1..h - 1 {
                    let m = b * h + y;
                    if level.mask[m] == 0 {
                        continue;
                    }
                    let phi = &mut level.phi;
                    let a = (phi[m - 1] + phi[m + 1] + phi[m - h] + phi[m + h] + c) * 0.25;
                    phi[m] += omega * (a - phi[m]);
                }
            }
        }
    };
    for e in (0..levels.len()).rev() {
        if e + 1 < levels.len() {
            let (fine, coarse) = levels.split_at_mut(e + 1);
            let (r, h) = (&mut fine[e], &coarse[0]);
            let (d, u) = (r.n, h.n);
            for c in 0..d {
                let f = ((c as f64 + 0.5) / 2.0 - 0.5).clamp(0.0, (u - 1) as f64);
                let b = f as usize;
                let m = (b + 1).min(u - 1);
                let y = (f - b as f64) as f32;
                for mm in 0..d {
                    let a = c * d + mm;
                    if r.mask[a] == 0 {
                        continue;
                    }
                    let g = ((mm as f64 + 0.5) / 2.0 - 0.5).clamp(0.0, (u - 1) as f64);
                    let i = g as usize;
                    let x = (i + 1).min(u - 1);
                    let p = (g - i as f64) as f32;
                    r.phi[a] = (h.phi[b * u + i] * (1.0 - p) + h.phi[b * u + x] * p) * (1.0 - y)
                        + (h.phi[m * u + i] * (1.0 - p) + h.phi[m * u + x] * p) * y;
                }
            }
        }
        let level = &mut levels[e];
        let omega =
            (2.0 / (1.0 + (std::f64::consts::PI / level.n as f64).sin()) - 0.05).min(1.9) as f32;
        let step = unit * (1usize << e) as f64;
        relax(level, step, 4, 1.0);
        relax(
            level,
            step,
            if e == 2 {
                100
            } else if e == 1 {
                30
            } else {
                16
            },
            omega,
        );
        relax(level, step, 8, 1.0);
    }
    levels.swap_remove(0).phi
}

/// `mr`: the outline's coverage, 0 to 255, over the box at `n` pixels.
pub(crate) fn outline_alpha(polys: &[Vec<[f64; 2]>], n: usize) -> Vec<u8> {
    let a = SPAN / n as f64;
    fill_coverage(polys, n, |[x, y]| [(x + MARGIN) / a, (y + MARGIN) / a])
        .into_iter()
        .map(|c| (c * 255.0).round() as u8)
        .collect()
}

/// `Lc`: the height field for an outline drawn at `n` pixels, its bulge `half_depth` units high at most.
pub(crate) fn form_of(alpha: &[u8], n: usize, half_depth: f64) -> Form {
    let s = SPAN / n as f64;
    let count = n * n;
    let inside: Vec<u8> = alpha.iter().map(|&a| u8::from(a >= 128)).collect();
    let mut to_out = vec![0.0_f32; count];
    let mut to_in = vec![0.0_f32; count];
    let mut nearest_in = vec![0_i32; count];
    distance_2d(&inside, 0, n, &mut to_out, None);
    distance_2d(&inside, 1, n, &mut to_in, Some(&mut nearest_in));
    let mut sd = vec![0.0_f32; count];
    let mut tmp = vec![0.0_f32; count];
    for i in 0..count {
        let o = f64::from(alpha[i]) / 255.0;
        sd[i] = (s * if o > 0.0 && o < 1.0 {
            o - 0.5
        } else if inside[i] == 1 {
            f64::from(to_out[i]).sqrt() - 0.5
        } else {
            0.5 - f64::from(to_in[i]).sqrt()
        }) as f32;
    }
    blur5(&mut sd, n, &mut tmp);
    blur5(&mut sd, n, &mut tmp);
    let phi = bulge(alpha, n, s);
    let top = phi.iter().copied().fold(0.0_f32, f32::max) as f64;
    let f = 2.0 * top.sqrt();
    let b = (1.5 * half_depth + 0.32 * f).min(1.4 * f);
    let m = if top > 0.0 { b / top.sqrt() } else { 0.0 };
    let mut h: Vec<f32> = phi
        .iter()
        .map(|&u| {
            if u > 0.0 {
                (m * f64::from(u).sqrt()) as f32
            } else {
                0.0
            }
        })
        .collect();
    blur5(&mut h, n, &mut tmp);

    let mut form = Form {
        n,
        cell: vec![0; count],
        wx: vec![0; count],
        wy: vec![0; count],
        ao: vec![0; count],
        sd,
        h,
    };
    let steps: &[usize] = if n <= 64 {
        &[1, 2, 3, 5, 8]
    } else if n <= 96 {
        &[1, 2, 4, 7, 11]
    } else {
        &[1, 2, 4, 7, 11, 15]
    };
    const DX: [i32; 8] = [1, 1, 0, -1, -1, -1, 0, 1];
    const DY: [i32; 8] = [0, 1, 1, 1, 0, -1, -1, -1];
    const DIST: [f64; 8] = [
        1.0,
        std::f64::consts::SQRT_2,
        1.0,
        std::f64::consts::SQRT_2,
        1.0,
        std::f64::consts::SQRT_2,
        1.0,
        std::f64::consts::SQRT_2,
    ];
    let last = n - 1;
    let (y, sdf) = (&form.h, &form.sd);
    for row in 0..n {
        for col in 0..n {
            let at = row * n + col;
            let w = if inside[at] == 1 {
                at
            } else if to_in[at] <= 64.0 {
                nearest_in[at] as usize
            } else {
                continue;
            };
            let c = w % n;
            let r = w / n;
            let (t, e) = (c.saturating_sub(1), (c + 1).min(last));
            let (z, bb) = (r.saturating_sub(1), (r + 1).min(last));
            let mut nx = -f64::from(y[r * n + e] - y[r * n + t]) / (2.0 * s);
            let mut ny = -f64::from(y[bb * n + c] - y[z * n + c]) / (2.0 * s);
            let mut nz = 1.0;
            let len = (nx * nx + ny * ny + 1.0).sqrt();
            nx /= len;
            ny /= len;
            nz /= len;
            let depth = f64::from(sdf[w]).max(0.0);
            if depth < 2.0 {
                let mut gx = f64::from(sdf[r * n + e] - sdf[r * n + t]);
                let mut gy = f64::from(sdf[bb * n + c] - sdf[z * n + c]);
                let gl = gx.hypot(gy);
                let gl = if gl == 0.0 { 1.0 } else { gl };
                gx /= gl;
                gy /= gl;
                let k = 0.7 * (1.0 - depth / 2.0);
                nx += k * (-gx - nx);
                ny += k * (-gy - ny);
                nz += k * (0.0 - nz);
                let l = (nx * nx + ny * ny + nz * nz).sqrt();
                let l = if l == 0.0 { 1.0 } else { l };
                nx /= l;
                ny /= l;
            }
            let here = f64::from(y[w]);
            let mut horizon = 0.0;
            for dir in 0..8 {
                let mut slope = 0.0_f64;
                for &step in steps {
                    let fx = (c as i32 + DX[dir] * step as i32).clamp(0, last as i32) as usize;
                    let fy = (r as i32 + DY[dir] * step as i32).clamp(0, last as i32) as usize;
                    let rise = (f64::from(y[fy * n + fx]) - here) / (step as f64 * s * DIST[dir]);
                    slope = slope.max(rise);
                }
                horizon += slope / (1.0 + slope * slope).sqrt();
            }
            let edge = 1.0 - (depth / 3.0).min(1.0);
            let rim = 1.0 - 0.2 * edge * edge;
            let q = (1.0 - 0.9 * horizon / 8.0).powf(1.5) * rim;
            form.ao[at] = (255.0 * q.powf(1.0 / 2.2)).round().max(1.0) as u8;
            let u = (nx * 0.5 + 0.5) * (MATCAP - 1) as f64;
            let v = (ny * 0.5 + 0.5) * (MATCAP - 1) as f64;
            let g = (u as usize).min(MATCAP - 2);
            let nn = (v.max(0.0) as usize).min(MATCAP - 2);
            form.cell[at] = (nn * MATCAP + g) as u16;
            form.wx[at] = (255.0 * (u - g as f64).clamp(0.0, 1.0)).round() as u8;
            form.wy[at] = (255.0 * (v - nn as f64).clamp(0.0, 1.0)).round() as u8;
        }
    }
    form
}

/// `ys`: a bilinear read of a plane `n` across at fractional pixel coordinates, clamped to its edge.
pub(crate) fn read(plane: &[f32], n: usize, x: f64, y: f64) -> f64 {
    let a = (n - 1) as f64;
    let e = x.clamp(0.0, a);
    let r = y.clamp(0.0, a);
    let i = (e as usize).min(n - 2);
    let l = (r as usize).min(n - 2);
    let h = e - i as f64;
    let d = r - l as f64;
    let u = l * n + i;
    (f64::from(plane[u]) * (1.0 - h) + f64::from(plane[u + 1]) * h) * (1.0 - d)
        + (f64::from(plane[u + n]) * (1.0 - h) + f64::from(plane[u + n + 1]) * h) * d
}

impl Form {
    /// The plane's value at body coordinates (units, the box's 0 at 0).
    pub fn at(&self, plane: &[f32], x: f64, y: f64) -> f64 {
        let n = self.n as f64;
        read(
            plane,
            self.n,
            (x + MARGIN) / SPAN * n - 0.5,
            (y + MARGIN) / SPAN * n - 0.5,
        )
    }

    pub fn sd_at(&self, x: f64, y: f64) -> f64 {
        self.at(&self.sd, x, y)
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The matcaps.
// ---------------------------------------------------------------------------------------------------------------

/// `Z0`'s table, as the library reads it: `pow(i / 1024, e)` at the nearest lower step.
fn pow_step(x: f64, e: f64) -> f64 {
    let i = (x * 1024.0).floor().clamp(0.0, 1024.0);
    (i / 1024.0).powf(e)
}

/// The matcap's sphere: each cell's normal, or `None` past its rim.
fn sphere(row: usize, col: usize) -> Option<[f64; 3]> {
    let mut x = col as f64 / (MATCAP - 1) as f64 * 2.0 - 1.0;
    let mut y = row as f64 / (MATCAP - 1) as f64 * 2.0 - 1.0;
    let mut t = x * x + y * y;
    if t > 1.14 {
        return None;
    }
    if t > 1.0 {
        let k = 1.0 / t.sqrt();
        x *= k;
        y *= k;
        t = 1.0;
    }
    Some([x, y, (1.0 - t).sqrt()])
}

/// `Dc`: plastic's matcap, sRGB bytes as `f32`, three to a cell.
pub(crate) fn plastic_matcap(base: [f64; 3], light: &Light, lighting: &Lighting) -> Vec<f32> {
    let mut out = vec![0.0_f32; MATCAP * MATCAP * 3];
    let peak = base[0].max(base[1]).max(base[2]).max(0.05);
    let tint = [base[0] / peak, base[1] / peak, base[2] / peak];
    let ambient = (0.3 - 0.15 * lighting.shadow).max(0.03);
    let wrap = 0.15 + 0.14 * lighting.spread;
    let diffuse = 0.85;
    let sharp = (110.0 / lighting.spread.powf(1.3)).round().min(90.0);
    let broad = (8.0 / lighting.spread).round().max(2.0);
    let (p, k, ll, s) = (
        0.45 * lighting.highlight,
        0.1 * lighting.highlight,
        0.11 * lighting.highlight,
        0.3 * lighting.rim,
    );
    let ambient_rgb = [ambient * tint[0], ambient * tint[1], ambient * tint[2]];
    const COOL: [f64; 3] = [0.92, 0.96, 1.0];
    const WARM: [f64; 3] = [1.0, 0.98, 0.95];
    let notch = |a: f64, b: f64, x: f64| 1.0 - smooth(a - b, a + b, x);
    for row in 0..MATCAP {
        for col in 0..MATCAP {
            let Some(nrm) = sphere(row, col) else {
                continue;
            };
            let z = dot3(nrm, light.l);
            let b = dot3(nrm, light.v).max(0.0);
            let r = dot3(nrm, light.h).max(0.0);
            let y = ((z + wrap) / (1.0 + wrap)).clamp(0.0, 1.0);
            let et = 1.0 - b;
            let ht = et * et;
            let et3 = ht * et;
            let fresnel = et3 * ht;
            let spec = (p * pow_step(r, sharp) + k * pow_step(r, broad)) * (1.0 + 3.0 * fresnel);
            let refl = [
                2.0 * b * nrm[0] - light.v[0],
                2.0 * b * nrm[1] - light.v[1],
                2.0 * b * nrm[2] - light.v[2],
            ];
            let bt = 0.45 + 0.55 * smooth(-0.4, 0.6, dot3(refl, light.u));
            let g = dot3(refl, light.w);
            let mut window = 0.0;
            if g > 0.5 {
                let at = dot3(refl, light.a) / g;
                let d = dot3(refl, light.b) / g;
                window = notch(0.34, 0.12, at.abs()) * notch(0.12, 0.06, d.abs());
            }
            let rim = s * et3 * bt + ll * window;
            let at = (row * MATCAP + col) * 3;
            for ch in 0..3 {
                let c = base[ch] * (ambient_rgb[ch] + diffuse * y);
                out[at + ch] = tone(c + spec * WARM[ch] + rim * COOL[ch]) as f32;
            }
        }
    }
    out
}

/// `y1`: fabric's matcap, sRGB bytes as `f32`, three to a cell.
pub(crate) fn fabric_matcap(base: [f64; 3], light: &Light, lighting: &Lighting) -> Vec<f32> {
    let mut out = vec![0.0_f32; MATCAP * MATCAP * 3];
    let (a, e, r) = (light.v, light.u, light.d);
    let h = swing(e, a, lighting.front);
    let d = tipped_back(light.k, a);
    let u = (0.2 - 0.15 * lighting.shadow).max(0.03);
    let c = (0.24 - 0.13 * lighting.shadow).max(0.04);
    let f = (0.05 + 0.12 * lighting.spread).min(0.7);
    let b = 1.3;
    let m = 0.34 * (lighting.shadow / 0.35).min(1.6);
    let y = norm3([
        -0.55 * e[0] + 0.85 * a[0] + 0.15 * r[0],
        -0.55 * e[1] + 0.85 * a[1] + 0.15 * r[1],
        -0.55 * e[2] + 0.85 * a[2] + 0.15 * r[2],
    ]);
    // No sheen (`sheen ?? 0`) and the library's back softness of 1.
    let back_soft = 1.0;
    let (g, i_rim) = (0.0, 0.0);
    let x = 0.2;
    let peak = base[0].max(base[1]).max(base[2]).max(0.02);
    let k = [base[0] / peak, base[1] / peak, base[2] / peak];
    let lum = |v: [f64; 3]| 0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2];
    let (s_mix, o_mix) = (0.45, 0.25);
    let ff = k.map(|v| s_mix + (1.0 - s_mix) * v);
    let w = k.map(|v| o_mix + (1.0 - o_mix) * v);
    let power = 1.8;
    let t = base.map(|v| v.powf(power));
    let scale = lum(base) / lum(t).max(1e-4);
    let z = t.map(|v| v * scale);
    let bb = [
        k[0] * k[0] * base[0],
        k[1] * k[1] * base[1],
        k[2] * k[2] * base[2],
    ];
    for row in 0..MATCAP {
        for col in 0..MATCAP {
            let Some(nrm) = sphere(row, col) else {
                continue;
            };
            let ot = dot3(nrm, h);
            let gt = dot3(nrm, a).max(0.0);
            let p = dot3(nrm, r);
            let q = dot3(nrm, d);
            let v = 1.0 - gt;
            let bt = f + (0.45 - f) * v * v;
            let lit = ((ot + bt) / (1.0 + bt)).clamp(0.0, 1.0).powf(1.35);
            let n_fill = c * dot3(nrm, y).max(0.0);
            let dt = 1.0 - m * p.max(0.0) * (0.6 + 0.4 * v);
            let at = (u + b * lit + n_fill) * dt;
            let at_clamped = (1.0 - at).clamp(0.0, 1.0);
            let dd = (1.0 - (ot + 0.08) * (ot + 0.08) / 0.18).max(0.0);
            let ft = x * dd * dd * dt;
            let yt = ((ot + 0.2) / 0.8).clamp(0.0, 1.0);
            let sheen = g * v * v * yt;
            let wt = smooth(-0.3, 0.6, q);
            let pn = smooth(0.18 - 0.12 * back_soft, 0.62 + 0.18 * back_soft, v);
            let gn = i_rim * pn * pn.sqrt() * (0.3 + 0.7 * wt) * (1.0 - 0.7 * p.max(0.0));
            let fn_ = pn * pn * pn.sqrt() * (1.0 - 0.5 * back_soft);
            let mut rgb = [0.0; 3];
            for ch in 0..3 {
                rgb[ch] = (base[ch] + (z[ch] - base[ch]) * at_clamped * 0.9) * at
                    + ft * bb[ch]
                    + sheen * w[ch]
                    + gn * (k[ch] + (ff[ch] - k[ch]) * fn_);
            }
            let top = rgb[0].max(rgb[1]).max(rgb[2]);
            if top > 0.8 {
                let s = (0.8 + 0.2 * (1.0 - (-(top - 0.8) / 0.2).exp())) / top;
                rgb = rgb.map(|v| v * s);
            }
            let cell = (row * MATCAP + col) * 3;
            for ch in 0..3 {
                out[cell + ch] = to_byte(rgb[ch]) as f32;
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------
// The front.
// ---------------------------------------------------------------------------------------------------------------

/// The front, shaded: straight sRGB `[r, g, b, a]` bytes as `f32`, `n` x `n` over the box (`zc`).
pub(crate) fn shade_front(
    form: &Form,
    matcap: &[f32],
    lighting: &Lighting,
    fabric: bool,
) -> Vec<[f32; 4]> {
    let n = form.n;
    let k = if fabric {
        (0.3 + 0.8 * lighting.shadow).min(1.2)
    } else {
        (1.2 * lighting.shadow).min(1.3)
    };
    let ao_mul = |x: u8| (1.0 - k * (1.0 - f64::from(x) / 255.0)).max(0.0);
    let row = MATCAP * 3;
    let mut out = vec![[0.0_f32; 4]; n * n];
    for c in 0..n * n {
        let b = form.ao[c];
        if b == 0 {
            continue;
        }
        let y = form.cell[c] as usize * 3;
        let mx = f64::from(form.wx[c]) / 255.0;
        let my = f64::from(form.wy[c]) / 255.0;
        let tap = |o: usize| f64::from(matcap[y + o]);
        let mut m = if fabric {
            // `_c`: fabric's occlusion without the rim's darkening, then eased off where the matcap is bright.
            let depth = f64::from(form.sd[c]).max(0.0);
            let edge = 1.0 - (depth / 3.0).min(1.0);
            let rim = 1.0 - 0.2 * edge * edge;
            let soft = ((f64::from(b) / 255.0).powf(2.2) / rim).min(1.0);
            let ao = (255.0 * soft.powf(1.0 / 2.2)).round().max(1.0) as u8;
            let mut m = ao_mul(ao);
            let lum = (tap(1) * (1.0 - mx) + tap(4) * mx) * (1.0 - my)
                + (tap(row + 1) * (1.0 - mx) + tap(row + 4) * mx) * my;
            m = 1.0 - (1.0 - m) * (1.1 - 0.75 * (lum / 235.0).min(1.0));
            m
        } else {
            ao_mul(b)
        };
        m = m.max(0.0);
        let (g, i, x, p) = (
            (1.0 - mx) * (1.0 - my) * m,
            mx * (1.0 - my) * m,
            (1.0 - mx) * my * m,
            mx * my * m,
        );
        let px = &mut out[c];
        for (ch, v) in px.iter_mut().take(3).enumerate() {
            *v = (tap(ch) * g + tap(3 + ch) * i + tap(row + ch) * x + tap(row + 3 + ch) * p) as f32;
        }
        let kk = f64::from(form.sd[c]) / 5.0;
        px[3] = if kk >= 1.0 {
            255.0
        } else if kk <= 0.0 {
            0.0
        } else {
            (255.0 * kk * kk * (3.0 - 2.0 * kk)).round() as f32
        };
    }
    out
}

/// What slicing the bulge into layers gives (`qc`): each layer's height, scale, centre and how far in its edge is.
#[derive(Clone, Debug)]
pub(crate) struct Slices {
    pub z: Vec<f64>,
    pub scale: Vec<f64>,
    pub cx: Vec<f64>,
    pub cy: Vec<f64>,
    pub inset: Vec<f64>,
}

/// The number of layers the library slices a body into this many device pixels across.
pub(crate) fn slice_count(dev: f64) -> usize {
    if dev <= 100.0 {
        14
    } else if dev <= 224.0 {
        20
    } else {
        26
    }
}

pub(crate) fn slices_of(form: &Form, count: usize) -> Slices {
    let n = form.n;
    let (h, sd) = (&form.h, &form.sd);
    let top = h.iter().copied().fold(0.0_f32, f32::max) as f64;
    let u = SPAN / n as f64;
    let mut out = Slices {
        z: vec![0.0; count],
        scale: vec![0.0; count],
        cx: vec![0.0; count],
        cy: vec![0.0; count],
        inset: vec![0.0; count],
    };
    out.inset[0] = 1.2;
    let centre = |keep: &dyn Fn(usize) -> bool| -> (f64, f64, f64) {
        let (mut k, mut l, mut s) = (0.0, 0.0, 0.0);
        for row in 0..n {
            for col in 0..n {
                if keep(row * n + col) {
                    k += 1.0;
                    l += col as f64;
                    s += row as f64;
                }
            }
        }
        if k > 0.0 {
            (k, (l / k + 0.5) * u - MARGIN, (s / k + 0.5) * u - MARGIN)
        } else {
            (0.0, 50.0, 50.0)
        }
    };
    let (all, gx, gy) = centre(&|p| sd[p] >= 0.0);
    out.scale[0] = 1.0;
    out.cx[0] = gx;
    out.cy[0] = gy;
    for p in 1..count {
        let k = p as f64 / count as f64;
        out.z[p] = top * k;
        let level = top * k;
        let (s, ox, oy) = centre(&|t| sd[t] >= 0.0 && f64::from(h[t]) >= level);
        out.scale[p] = out.scale[p - 1].min(if all > 0.0 { (s / all).sqrt() } else { 1.0 });
        out.cx[p] = ox;
        out.cy[p] = oy;
        let band = top / (2.0 * count as f64);
        let (mut num, mut sum) = (0.0, 0.0);
        for t in 0..n * n {
            if sd[t] > 0.0 && (f64::from(h[t]) - level).abs() < band {
                sum += f64::from(sd[t]);
                num += 1.0;
            }
        }
        out.inset[p] = out.inset[p - 1].max(if num > 0.0 {
            sum / num
        } else {
            out.inset[p - 1]
        });
    }
    out
}

/// The edge rays (`va`): from the centre outward in `RAYS` directions, each sample's depth and front colour.
const RAYS: usize = 24;

pub(crate) struct EdgeRays {
    pub depth: Vec<Vec<f32>>,
    pub color: Vec<Vec<[f32; 3]>>,
}

pub(crate) fn edge_rays(front: &[[f32; 4]], form: &Form, centre: (f64, f64)) -> EdgeRays {
    let n = form.n;
    let to_px = |v: f64| (v + MARGIN) / SPAN * n as f64 - 0.5;
    let mut rays = EdgeRays {
        depth: Vec::with_capacity(RAYS),
        color: Vec::with_capacity(RAYS),
    };
    for ray in 0..RAYS {
        let a = ray as f64 / RAYS as f64 * std::f64::consts::TAU;
        let (sin, cos) = a.sin_cos();
        let (mut depth, mut color) = (Vec::new(), Vec::new());
        let mut m = 0.0;
        while m < 80.0 {
            let (x, y) = (centre.0 + cos * m, centre.1 + sin * m);
            let d = read(&form.sd, n, to_px(x), to_px(y));
            if d < 0.0 {
                break;
            }
            let (gx, gy) = (to_px(x).round(), to_px(y).round());
            if gx < 0.0 || gy < 0.0 || gx >= n as f64 || gy >= n as f64 {
                break;
            }
            let px = front[gy as usize * n + gx as usize];
            depth.push(d as f32);
            color.push([px[0], px[1], px[2]]);
            m += 0.5;
        }
        rays.depth.push(depth);
        rays.color.push(color);
    }
    rays
}

/// `Da`: each ray's colour at `inset` units in from the edge, darkened by `dark`: the stops of a conic gradient round
/// the centre, starting to the right and turning clockwise (Chromium's `createConicGradient(0, cx, cy)`).
pub(crate) fn edge_gradient(rays: &EdgeRays, inset: &[f64], dark: &[f64]) -> [[f32; 3]; RAYS] {
    let mut stops = [[0.0_f32; 3]; RAYS];
    for (d, stop) in stops.iter_mut().enumerate() {
        let (depth, color) = (&rays.depth[d], &rays.color[d]);
        let f = inset[d.min(inset.len() - 1)];
        let b = 1.0 - dark[d.min(dark.len() - 1)];
        let mut m = 0;
        for (y, &dep) in depth.iter().enumerate() {
            if f64::from(dep) >= f {
                m = y;
            }
        }
        *stop = color
            .get(m)
            .map_or([0.0; 3], |c| c.map(|v| (f64::from(v) * b).floor() as f32));
    }
    stops
}

/// The conic gradient's colour toward `angle` (radians, clockwise from the right).
fn conic_at(stops: &[[f32; 3]; RAYS], angle: f64) -> [f32; 3] {
    let t = angle.rem_euclid(std::f64::consts::TAU) / std::f64::consts::TAU * RAYS as f64;
    let i = (t.floor() as usize).min(RAYS - 1);
    let f = (t - i as f64) as f32;
    let (a, b) = (stops[i], stops[(i + 1) % RAYS]);
    [
        a[0] + (b[0] - a[0]) * f,
        a[1] + (b[1] - a[1]) * f,
        a[2] + (b[2] - a[2]) * f,
    ]
}

/// `I1`: the brightest colour on any ray, rounded to fours.
fn brightest(rays: &EdgeRays) -> [f64; 3] {
    let mut best = (-1.0, [0.0; 3]);
    for ray in &rays.color {
        for c in ray {
            let l = 0.2126 * f64::from(c[0]) + 0.7152 * f64::from(c[1]) + 0.0722 * f64::from(c[2]);
            if l > best.0 {
                best = (l, c.map(f64::from));
            }
        }
    }
    best.1.map(|v| ((v / 4.0).round() * 4.0).min(255.0))
}

/// The body colour as sRGB bytes, and its brightest channel.
fn bytes_of(base: [f64; 3]) -> ([f64; 3], f64) {
    let i = base.map(to_byte);
    (i, i[0].max(i[1]).max(i[2]).max(1.0))
}

/// `S1`: the haze's colour: the brightest edge colour drawn toward a pale tint of the body.
fn haze_color(rays: &EdgeRays, base: [f64; 3], rim: f64) -> [f32; 3] {
    let e = brightest(rays);
    let (i, l) = bytes_of(base);
    let h = (0.75 * rim).min(0.85);
    let d = 0.45;
    [0, 1, 2].map(|c| (e[c] + (255.0 + (255.0 * i[c] / l - 255.0) * d - e[c]) * h).round() as f32)
}

/// `A1`: the pile's shadow colour, and how strongly it is laid on.
fn shadow_tint(base: [f64; 3]) -> ([f32; 3], f32) {
    let u = base.map(|v| to_byte(v) / 255.0);
    let c = u[0].max(u[1]).max(u[2]).max(1e-3);
    let f = 0.2126 * u[0] + 0.7152 * u[1] + 0.0722 * u[2];
    let b = u[0].min(u[1]).min(u[2]) / c;
    let m = 0.28 + 0.42 * f * f * b;
    let y = |x: f64| (255.0 * m * x * (x / c).powf(3.2)).round();
    let rgb = [y(u[0]), y(u[1]), y(u[2])];
    let i = (0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]) / 255.0 / f.max(1e-3);
    let alpha = ((1.0 - bot_fur::LR) / (1.0 - i).max(0.05)).sqrt().min(1.0);
    (rgb.map(|v| v as f32), alpha as f32)
}

/// `C1` and `w1`'s tint: white drawn `p` of the way toward the body's hue at full brightness.
fn pale_tint(base: [f64; 3], p: f64) -> [f32; 3] {
    let (i, l) = bytes_of(base);
    [0, 1, 2].map(|c| (255.0 + (255.0 * i[c] / l - 255.0) * p).round() as f32)
}

// ---------------------------------------------------------------------------------------------------------------
// The lit body: composed once, then cached.
// ---------------------------------------------------------------------------------------------------------------

/// Which body, lit how: everything the picture depends on.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct BodyKey {
    pub shape: String,
    pub color: String,
    pub plush: bool,
    pub short_pile: bool,
    /// Device pixels across the 100-unit body, rounded.
    pub dev: u32,
}

/// A lit front: straight sRGB RGBA over the box `FUR_SPAN` units across (the body box with the pile's pad round it),
/// `side` pixels square. Body unit `u` sits at pixel `(u + MARGIN + FUR_PAD) * side / FUR_SPAN`.
#[derive(Debug)]
pub(crate) struct LitBody {
    pub side: usize,
    pub rgba: Vec<u8>,
    /// The average colour of the body's edge, for the sides a turning head shows.
    pub edge: [f32; 3],
    /// How far each pixel is from the nearest one with any alpha, in pixels (`clear_reach`), worked out on first use.
    pub clear: std::sync::OnceLock<Vec<f32>>,
}

/// The most a chamfer distance overstates the true one.
pub const CHAMFER_OVER: f32 = 1.09;

impl LitBody {
    /// Each pixel's distance to the nearest pixel the body covers at all (0 on the body), by a two-pass chamfer. It
    /// never reads short of the true distance by more than ~8% over (1, √2 steps overstate a diagonal-ish run): a
    /// caller that skips work by it divides by `CHAMFER_OVER` first.
    pub fn clear_reach(&self) -> &[f32] {
        self.clear.get_or_init(|| {
            let n = self.side;
            let mut d: Vec<f32> = (0..n * n).map(|i| if self.rgba[i * 4 + 3] > 0 { 0.0 } else { f32::INFINITY }).collect();
            const D1: f32 = 1.0;
            const D2: f32 = std::f32::consts::SQRT_2;
            for y in 0..n {
                for x in 0..n {
                    let mut v = d[y * n + x];
                    if x > 0 { v = v.min(d[y * n + x - 1] + D1); }
                    if y > 0 {
                        v = v.min(d[(y - 1) * n + x] + D1);
                        if x > 0 { v = v.min(d[(y - 1) * n + x - 1] + D2); }
                        if x + 1 < n { v = v.min(d[(y - 1) * n + x + 1] + D2); }
                    }
                    d[y * n + x] = v;
                }
            }
            for y in (0..n).rev() {
                for x in (0..n).rev() {
                    let mut v = d[y * n + x];
                    if x + 1 < n { v = v.min(d[y * n + x + 1] + D1); }
                    if y + 1 < n {
                        v = v.min(d[(y + 1) * n + x] + D1);
                        if x + 1 < n { v = v.min(d[(y + 1) * n + x + 1] + D2); }
                        if x > 0 { v = v.min(d[(y + 1) * n + x - 1] + D2); }
                    }
                    d[y * n + x] = v;
                }
            }
            d
        })
    }

    /// Body units per pixel.
    pub fn unit(&self) -> f64 {
        FUR_SPAN / self.side as f64
    }
}

/// A premultiplied working canvas over the fur box, in linear-free sRGB byte space (as a 2D canvas composites).
struct Board {
    side: usize,
    px: Vec<[f32; 4]>,
}

impl Board {
    fn new(side: usize) -> Board {
        Board {
            side,
            px: vec![[0.0; 4]; side * side],
        }
    }

    /// Body coordinates of pixel `(x, y)`'s centre.
    fn body(&self, x: usize, y: usize) -> (f64, f64) {
        let u = FUR_SPAN / self.side as f64;
        (
            (x as f64 + 0.5) * u - MARGIN - FUR_PAD,
            (y as f64 + 0.5) * u - MARGIN - FUR_PAD,
        )
    }

    fn over(&mut self, at: usize, rgb: [f32; 3], a: f32) {
        let d = &mut self.px[at];
        let k = 1.0 - a;
        *d = [
            rgb[0] * a + d[0] * k,
            rgb[1] * a + d[1] * k,
            rgb[2] * a + d[2] * k,
            a + d[3] * k,
        ];
    }

    /// `source-atop`: `rgb` at `a`, only where something is already drawn.
    fn atop(&mut self, at: usize, rgb: [f32; 3], a: f32) {
        let d = &mut self.px[at];
        let (da, k) = (d[3], 1.0 - a);
        *d = [
            rgb[0] * a * da + d[0] * k,
            rgb[1] * a * da + d[1] * k,
            rgb[2] * a * da + d[2] * k,
            da,
        ];
    }

    fn into_lit(self, edge: [f32; 3]) -> LitBody {
        let mut rgba = Vec::with_capacity(self.side * self.side * 4);
        for p in &self.px {
            let a = p[3].clamp(0.0, 1.0);
            let un = |c: f32| {
                if a > 1e-4 {
                    (c / a).clamp(0.0, 255.0).round() as u8
                } else {
                    0
                }
            };
            rgba.extend_from_slice(&[un(p[0]), un(p[1]), un(p[2]), (a * 255.0).round() as u8]);
        }
        LitBody {
            side: self.side,
            rgba,
            edge,
            clear: std::sync::OnceLock::new(),
        }
    }
}

/// Samples a straight-RGBA picture `n` across over the body box (`MARGIN` round 0..100) at body coordinates.
fn sample_front(front: &[[f32; 4]], n: usize, x: f64, y: f64) -> [f32; 4] {
    let fx = (x + MARGIN) / SPAN * n as f64 - 0.5;
    let fy = (y + MARGIN) / SPAN * n as f64 - 0.5;
    let (x0, y0) = (fx.floor(), fy.floor());
    let (tx, ty) = ((fx - x0) as f32, (fy - y0) as f32);
    let mut acc = [0.0_f32; 4];
    for (dx, dy, w) in [
        (0.0, 0.0, (1.0 - tx) * (1.0 - ty)),
        (1.0, 0.0, tx * (1.0 - ty)),
        (0.0, 1.0, (1.0 - tx) * ty),
        (1.0, 1.0, tx * ty),
    ] {
        let (xi, yi) = (x0 + dx, y0 + dy);
        if xi < 0.0 || yi < 0.0 || xi >= n as f64 || yi >= n as f64 || w <= 0.0 {
            continue;
        }
        let p = front[yi as usize * n + xi as usize];
        // Premultiplied, as a canvas smooths an image it scales.
        let a = p[3] / 255.0;
        acc[0] += p[0] * a * w;
        acc[1] += p[1] * a * w;
        acc[2] += p[2] * a * w;
        acc[3] += a * w;
    }
    acc
}

/// Samples a fur canvas (over the fur box) at body coordinates.
fn sample_fur(canvas: &super::bot_paint::Alpha, x: f64, y: f64) -> f32 {
    let k = canvas.side as f64 / FUR_SPAN;
    canvas.sample(
        ((x + MARGIN + FUR_PAD) * k) as f32,
        ((y + MARGIN + FUR_PAD) * k) as f32,
    )
}

/// Samples a canvas laid over the body box (the fur's mask and haze) at body coordinates.
fn sample_box(plane: &[f32], side: usize, x: f64, y: f64) -> f32 {
    let k = side as f64 / SPAN;
    sample_plane(
        plane,
        side,
        ((x + MARGIN) * k) as f32,
        ((y + MARGIN) * k) as f32,
    )
}

/// One outline, lit: its height field, shaded front, slices and edge colours.
struct Lit {
    form: Form,
    front: Vec<[f32; 4]>,
    slices: Slices,
    rays: EdgeRays,
}

fn light_outline(
    polys: &[Vec<[f64; 2]>],
    dev: f64,
    half_depth: f64,
    base: [f64; 3],
    lighting: &Lighting,
    fabric: bool,
) -> Lit {
    let n = form_side(dev);
    let form = form_of(&outline_alpha(polys, n), n, half_depth);
    let light = Light::facing(lighting);
    let matcap = if fabric {
        fabric_matcap(base, &light, lighting)
    } else {
        plastic_matcap(base, &light, lighting)
    };
    let front = shade_front(&form, &matcap, lighting, fabric);
    let slices = slices_of(&form, slice_count(dev));
    let rays = edge_rays(&front, &form, (slices.cx[0], slices.cy[0]));
    Lit {
        form,
        front,
        slices,
        rays,
    }
}

/// `ve` for a body facing the viewer: how far toward `(gx, gy)` the slices reach, and which slice reaches furthest.
fn furthest_slice(s: &Slices, gx: f64, gy: f64, reach: f64) -> usize {
    let h = gx * s.cx[0] + gy * s.cy[0];
    let (mut best, mut k) = (reach, 0);
    for b in 1..s.scale.len() {
        let m = gx * s.cx[b] + gy * s.cy[b] + s.scale[b] * (reach - h);
        if m > best {
            best = m;
            k = b;
        }
    }
    k
}

/// The edge points (`J0`): every pixel within two pixels of the edge, as body `(x, y, depth)`.
fn edge_points(form: &Form) -> Vec<[f64; 3]> {
    let a = SPAN / form.n as f64;
    let mut out = Vec::new();
    for r in 0..form.n {
        for l in 0..form.n {
            let d = f64::from(form.sd[r * form.n + l]);
            if d >= 0.0 && d < 2.0 * a {
                out.push([
                    (l as f64 + 0.5) * a - MARGIN,
                    (r as f64 + 0.5) * a - MARGIN,
                    d,
                ]);
            }
        }
    }
    out
}

/// Plastic, facing the viewer: the outline filled with its edge colours, the shaded front over it, and from 256
/// device pixels a thin rim of light along the lit side (`$1`, `!u` paths).
fn compose_plastic(
    board: &mut Board,
    polys: &[Vec<[f64; 2]>],
    lit: &Lit,
    lighting: &Lighting,
    dev: f64,
) {
    let side = board.side;
    let stops = edge_gradient(&lit.rays, &[lit.slices.inset[0]], &[0.0]);
    let k = side as f64 / FUR_SPAN;
    let cover = fill_coverage(polys, side, |[x, y]| {
        [(x + MARGIN + FUR_PAD) * k, (y + MARGIN + FUR_PAD) * k]
    });
    let (cx, cy) = (lit.slices.cx[0], lit.slices.cy[0]);
    for y in 0..side {
        for x in 0..side {
            let at = y * side + x;
            let c = cover[at];
            if c <= 0.0 {
                continue;
            }
            let (bx, by) = board.body(x, y);
            board.over(at, conic_at(&stops, (by - cy).atan2(bx - cx)), c);
            let f = sample_front(&lit.front, lit.form.n, bx, by);
            if f[3] > 0.0 {
                let d = &mut board.px[at];
                let kk = 1.0 - f[3];
                *d = [
                    f[0] + d[0] * kk,
                    f[1] + d[1] * kk,
                    f[2] + d[2] * kk,
                    f[3] + d[3] * kk,
                ];
            }
        }
    }
    if dev >= 256.0 && lighting.rim > 0.0 && lighting.highlight > 0.0 {
        rim_light(board, polys, lighting);
    }
}

/// The rim of light: the outline stroked 1.3 units wide in a pale blue, strong on the lit side and gone by three
/// quarters of the way across, laid only over the body.
fn rim_light(board: &mut Board, polys: &[Vec<[f64; 2]>], lighting: &Lighting) {
    let side = board.side;
    let k = side as f64 / FUR_SPAN;
    let mut path = super::bot_paint::Path::default();
    for poly in polys {
        let Some(first) = poly.first() else { continue };
        let px = |p: [f64; 2]| ((p[0] + MARGIN + FUR_PAD) * k, (p[1] + MARGIN + FUR_PAD) * k);
        let (x0, y0) = px(*first);
        path.move_to(x0, y0);
        for &p in poly.iter().skip(1).chain(std::iter::once(first)) {
            let (x, y) = px(p);
            path.line_to(x, y);
        }
    }
    let mut stroke = super::bot_paint::Alpha::new(side);
    let mut cover = Vec::new();
    stroke.stroke(
        &path,
        1.3 * k,
        1.0,
        super::bot_paint::Blend::Over,
        &mut cover,
    );
    let light = Light::facing(lighting);
    let bl = light.l[0].hypot(light.l[1]);
    let b = if bl < 0.05 {
        (0.0, -1.0)
    } else {
        (light.l[0] / bl, light.l[1] / bl)
    };
    let strength = (0.3 * lighting.rim * lighting.highlight.min(1.4)).min(0.5);
    let (sx, sy) = (50.0 + b.0 * 50.0, 50.0 + b.1 * 50.0);
    let (dx, dy) = (-b.0 * 100.0, -b.1 * 100.0);
    let len_sq = dx * dx + dy * dy;
    for y in 0..side {
        for x in 0..side {
            let at = y * side + x;
            let c = stroke.a[at];
            if c <= 0.0 {
                continue;
            }
            let (bx, by) = board.body(x, y);
            let t = (((bx - sx) * dx + (by - sy) * dy) / len_sq).clamp(0.0, 1.0);
            let a = if t <= 0.45 {
                1.0 - 0.65 * t / 0.45
            } else if t <= 0.75 {
                0.35 * (0.75 - t) / 0.3
            } else {
                0.0
            };
            board.atop(
                at,
                [235.0, 244.0, 255.0],
                (f64::from(c) * strength * a) as f32,
            );
        }
    }
}

/// Fabric, facing the viewer: the edge-coloured fill under the shaded front, cut to the pile's ragged mask (with
/// its haze where the mask frays), then the pile's shadow, light and back light laid over (`$1`, `u` paths).
fn compose_fabric(
    board: &mut Board,
    lit: &Lit,
    fur: &Fur,
    base: [f64; 3],
    lighting: &Lighting,
    dev: f64,
) {
    let side = board.side;
    let form = &lit.form;
    // Sprite 3: the fill at the fur's inset, cut to the soft edge of the body (`Rc`).
    let inset3 = [lit.slices.inset[0].max(bot_fur::INSET)];
    let fill3 = edge_gradient(&lit.rays, &inset3, &[0.0]);
    // Sprite 0: the same fill at each direction's furthest slice's inset (`P1`), behind the tinted haze.
    let points = edge_points(form);
    let mut inset0 = [0.0; RAYS];
    for (f, inset) in inset0.iter_mut().enumerate() {
        let a = f as f64 / RAYS as f64 * std::f64::consts::TAU;
        let (gy, gx) = a.sin_cos();
        let reach = points
            .iter()
            .map(|p| p[0] * gx + p[1] * gy + p[2])
            .fold(-1e12, f64::max);
        *inset = lit.slices.inset[furthest_slice(&lit.slices, gx, gy, reach)].max(bot_fur::INSET);
    }
    let fill0 = edge_gradient(&lit.rays, &inset0, &[0.0]);
    let haze_rgb = haze_color(&lit.rays, base, lighting.rim);
    let (cx, cy) = (lit.slices.cx[0], lit.slices.cy[0]);
    let (shadow_rgb, shadow_alpha) = shadow_tint(base);
    let light_rgb = pale_tint(base, 0.6);
    let lum = (0.2126 * base[0] + 0.7152 * base[1] + 0.0722 * base[2]).powf(1.0 / 2.2);
    let light_alpha = (0.25 + 0.75 * lum) as f32;
    let back_on = dev >= 160.0;
    let rim = (1.1 * lighting.rim).min(1.0);
    let back_rgb = pale_tint(base, 0.65);
    let back_soft_rgb = pale_tint(base, 0.7);
    // The library's back softness of 1: all of the back light from the soft layer, 15% of it from the hard one.
    let (back_a, back_soft_a) = ((rim * 0.15) as f32, rim as f32);
    let in_box =
        |x: f64, y: f64| x >= -MARGIN && y >= -MARGIN && x < SPAN - MARGIN && y < SPAN - MARGIN;
    for y in 0..side {
        for x in 0..side {
            let at = y * side + x;
            let (bx, by) = board.body(x, y);
            let angle = (by - cy).atan2(bx - cx);
            // The front: sprite 3 under the shaded image.
            if in_box(bx, by) {
                let c = ((form.sd_at(bx, by) + 0.2) / 0.6).clamp(0.0, 1.0);
                let soft = (c * c * (3.0 - 2.0 * c)) as f32;
                if soft > 0.0 {
                    board.over(at, conic_at(&fill3, angle), soft);
                }
                let f = sample_front(&lit.front, form.n, bx, by);
                if f[3] > 0.0 {
                    let d = &mut board.px[at];
                    let kk = 1.0 - f[3];
                    *d = [
                        f[0] + d[0] * kk,
                        f[1] + d[1] * kk,
                        f[2] + d[2] * kk,
                        f[3] + d[3] * kk,
                    ];
                }
            }
            // `destination-atop` sprite 0: what is drawn survives where the mask is, sprite 0 shows where it is not.
            let (mask, haze) = if in_box(bx, by) {
                (
                    sample_box(&fur.mask, fur.size, bx, by),
                    sample_box(&fur.haze, fur.size, bx, by),
                )
            } else {
                (0.0, 0.0)
            };
            let fill = conic_at(&fill0, angle);
            let s = [0, 1, 2].map(|c| (haze_rgb[c] * haze + fill[c] * (1.0 - haze)) * mask);
            let d = board.px[at];
            let keep = mask;
            let show = 1.0 - d[3];
            board.px[at] = [
                d[0] * keep + s[0] * show,
                d[1] * keep + s[1] * show,
                d[2] * keep + s[2] * show,
                d[3] * keep + mask * show,
            ];
            if board.px[at][3] <= 0.0 {
                continue;
            }
            // The pile, laid over what is drawn.
            board.atop(at, shadow_rgb, sample_fur(&fur.dark, bx, by) * shadow_alpha);
            board.atop(at, light_rgb, sample_fur(&fur.light, bx, by) * light_alpha);
            if back_on {
                let hard = sample_fur(&fur.back, bx, by) * back_a;
                let soft = sample_fur(&fur.back_soft, bx, by) * back_soft_a;
                // `w1` composes its two back layers on their own canvas first, then lays that on at full strength.
                let a = hard + soft * (1.0 - hard);
                if a > 0.0 {
                    let rgb = [0, 1, 2]
                        .map(|c| (back_rgb[c] * hard * (1.0 - soft) + back_soft_rgb[c] * soft) / a);
                    board.atop(at, rgb, a);
                }
            }
        }
    }
}

fn edge_average(rays: &EdgeRays, inset: f64) -> [f32; 3] {
    let stops = edge_gradient(rays, &[inset], &[0.0]);
    let sum = stops
        .iter()
        .fold([0.0_f32; 3], |a, c| [a[0] + c[0], a[1] + c[1], a[2] + c[2]]);
    sum.map(|v| v / RAYS as f32)
}

/// The outlines a body is lit from: its own, and its thin parts (always plastic, `partsDepth` deep), in body units.
pub(crate) struct Outlines {
    pub body: Vec<Vec<[f64; 2]>>,
    pub parts: Vec<Vec<Vec<[f64; 2]>>>,
    pub parts_depth: f64,
}

/// Lights `outlines` in `base` (a CSS colour) for a body `key.dev` device pixels across.
pub(crate) fn light_body(key: &BodyKey, outlines: &Outlines) -> LitBody {
    let dev = f64::from(key.dev.max(8));
    let base = linear_of(&key.color);
    let side = (dev * FUR_SPAN / 100.0).ceil() as usize;
    let mut board = Board::new(side);
    let plastic = Lighting::plastic();
    // Thin parts first, behind: plastic always (`shading: wt ? z : "plastic"`), their own height field.
    for part in &outlines.parts {
        let lit = light_outline(
            part,
            dev,
            HALF_DEPTH * outlines.parts_depth,
            base,
            &plastic,
            false,
        );
        compose_plastic(&mut board, part, &lit, &plastic, dev);
    }
    let edge = if key.plush {
        let lighting = Lighting::fabric(key.short_pile);
        let lit = light_outline(&outlines.body, dev, HALF_DEPTH, base, &lighting, true);
        let params = if key.short_pile {
            FurParams::SHORT_PILE
        } else {
            FurParams::STOCK
        };
        let (lx, ly) = lighting.dir();
        let fur = bot_fur::grow(
            &lit.form,
            bot_fur::size_for(dev),
            lx,
            ly,
            lighting.front,
            &params,
        );
        // The pile is composed on a canvas of its own (the library's `D`), then laid over the parts.
        let mut pile = Board::new(side);
        compose_fabric(&mut pile, &lit, &fur, base, &lighting, dev);
        for (dst, src) in board.px.iter_mut().zip(&pile.px) {
            let k = 1.0 - src[3];
            *dst = [
                src[0] + dst[0] * k,
                src[1] + dst[1] * k,
                src[2] + dst[2] * k,
                src[3] + dst[3] * k,
            ];
        }
        edge_average(&lit.rays, bot_fur::INSET)
    } else {
        let lit = light_outline(&outlines.body, dev, HALF_DEPTH, base, &plastic, false);
        compose_plastic(&mut board, &outlines.body, &lit, &plastic, dev);
        edge_average(&lit.rays, lit.slices.inset[0])
    };
    board.into_lit(edge)
}

/// The most lit bodies kept: a sidebar of teammates at two sizes, the cover's cast and the buddy, with room to spare.
const CACHE_LIMIT: usize = 48;

struct Cache {
    bodies: HashMap<BodyKey, (Arc<LitBody>, u64)>,
    clock: u64,
}

fn cache() -> &'static Mutex<Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    CACHE.get_or_init(|| {
        Mutex::new(Cache {
            bodies: HashMap::new(),
            clock: 0,
        })
    })
}

/// The lit body for `key`, lit on first use and kept (the least recently used goes past `CACHE_LIMIT`).
pub(crate) fn lit_body(key: &BodyKey, outlines: impl FnOnce() -> Outlines) -> Arc<LitBody> {
    {
        let mut c = cache()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        c.clock += 1;
        let now = c.clock;
        if let Some(entry) = c.bodies.get_mut(key) {
            entry.1 = now;
            return entry.0.clone();
        }
    }
    let body = Arc::new(light_body(key, &outlines()));
    let mut c = cache()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if c.bodies.len() >= CACHE_LIMIT
        && let Some(oldest) = c
            .bodies
            .iter()
            .min_by_key(|(_, (_, t))| *t)
            .map(|(k, _)| k.clone())
    {
        c.bodies.remove(&oldest);
    }
    let now = c.clock;
    c.bodies.insert(key.clone(), (body.clone(), now));
    body
}

/// How many lit bodies are kept, and their bytes.
#[cfg(test)]
pub(crate) fn cache_usage() -> (usize, usize) {
    let c = cache()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    (
        c.bodies.len(),
        c.bodies.values().map(|(b, _)| b.rgba.len()).sum(),
    )
}
