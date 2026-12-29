//! Plush pile for a lit body: bot-avatars 0.2.2's procedural fur (`Or`), grown once for a body and size.
//!
//! Ported from bot-avatars 0.2.2; its MIT notice is at the top of `bot_material.rs`. The library grows the pile over
//! many idle callbacks; here it is grown in one go, in the same order, with the same seeded random numbers, so the
//! same hairs land in the same places. Only what a body facing the viewer shows is kept: the ragged mask, its haze,
//! and the shadow, light and back-light tints. The glint (drawn only with `shine`) and the core (drawn only while the
//! head turns) are not grown.

use super::bot_material::{
    FUR_PAD, FUR_SPAN, Form, MARGIN, SPAN, back_dir, read, swing, tipped_back,
};
use super::bot_paint::{Alpha, Blend, Path};

/// How far in the pile's fill is taken (`qe`).
pub(crate) const INSET: f64 = 3.0;
/// The shadow tint's floor (`Lr`).
pub(crate) const LR: f64 = 0.36;

/// The pile's look (the library's `fur` option).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FurParams {
    pub length: f64,
    pub density: f64,
    pub fuzz: f64,
    pub clumps: f64,
    pub curl: f64,
    pub gravity: f64,
}

impl FurParams {
    /// The library's own (`bs`).
    pub const STOCK: FurParams = FurParams {
        length: 1.0,
        density: 1.6,
        fuzz: 0.9,
        clumps: 0.4,
        curl: 0.7,
        gravity: 0.9,
    };
    /// Bot.tsx `SHORT_PILE`: shorter and combed, for a bot under 40 points on screen.
    pub const SHORT_PILE: FurParams = FurParams {
        length: 0.45,
        density: 1.0,
        fuzz: 0.2,
        clumps: 0.2,
        curl: 0.4,
        gravity: 0.6,
    };
}

/// The pile, grown: the mask and haze over the body box (`size` square), the tints over the fur box.
pub(crate) struct Fur {
    pub size: usize,
    pub mask: Vec<f32>,
    pub haze: Vec<f32>,
    pub dark: Alpha,
    pub light: Alpha,
    pub back: Alpha,
    pub back_soft: Alpha,
}

/// The pile's resolution for a body this many device pixels across (`Tr` of the sprite's side).
pub(crate) fn size_for(dev: f64) -> usize {
    let side = (SPAN * dev / 100.0).ceil();
    if side <= 200.0 {
        192
    } else if side <= 360.0 {
        320
    } else {
        512
    }
}

// The library's constants, by its names.
const XC: f64 = 3.2;
const KE: f64 = 1.0 / 2.56;
const KC: f64 = 0.6;
const KA: f64 = 0.07;
const SA: f64 = 0.14;
const IA: f64 = 0.3;
const GC: f64 = 0.6;
const BC: f64 = 0.35;
const JC: f64 = 0.3;
const TA: f64 = 0.3;
const ZC: f64 = 1.26;
const VC: f64 = 1.6;
const NC: f64 = 0.045;
const UC: f64 = 0.22;
const JC2: f64 = 1.1;
const FA: f64 = 1.625;
const T1: f64 = 0.5;
const N1: f64 = 0.9;
const F0: f64 = 0.7;
const O1: f64 = 0.15;
const S1: f64 = 1.3;
const E1: f64 = 0.8;
const A1: f64 = 0.3;
const R1: f64 = 0.8;
const C1: f64 = 0.7;
const IE: f64 = 1.2;
const JO: f64 = 128.0;
const QO: f64 = 0.25;
const FIELD: usize = 112;

fn se() -> f64 {
    1.0 / (2.0 / 3.0 * (1.0_f64 / 3.0).sqrt())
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

/// `Y0`: a hash of two integers to 0..1.
fn hash2(t: f64, n: f64) -> f64 {
    let mut o = (t * 374_761_393.0 + n * 668_265_263.0) as i64 as i32 as u32;
    o = (o ^ (o >> 13)).wrapping_mul(1_274_126_177);
    f64::from(o ^ (o >> 16)) / 4_294_967_296.0
}

/// `d1`: a hash of three integers to 0..1.
fn hash3(t: f64, n: f64, o: f64) -> f64 {
    let mut s = (t * 374_761_393.0 + n * 668_265_263.0 + o * 1_274_126_177.0) as i64 as i32 as u32;
    s = (s ^ (s >> 13)).wrapping_mul(1_274_126_177);
    f64::from(s ^ (s >> 16)) / 4_294_967_296.0
}

/// `zs`: smooth value noise on a grid `t` units apart, seeded by `n`.
#[derive(Clone, Copy)]
struct Noise2 {
    cell: f64,
    seed: f64,
}

impl Noise2 {
    fn at(&self, x: f64, y: f64) -> f64 {
        let (a, e) = (x / self.cell, y / self.cell);
        let (r, i) = (a.floor(), e.floor());
        let (l, h) = (a - r, e - i);
        let (d, u) = (l * l * (3.0 - 2.0 * l), h * h * (3.0 - 2.0 * h));
        let c = |m: f64, n: f64| hash2(m + self.seed * 131.0, n - self.seed * 71.0);
        let (f, b, m, y) = (c(r, i), c(r + 1.0, i), c(r, i + 1.0), c(r + 1.0, i + 1.0));
        (f + (b - f) * d) * (1.0 - u) + (m + (y - m) * d) * u
    }
}

/// `p1`: smooth value noise in three dimensions.
#[derive(Clone, Copy)]
struct Noise3 {
    cell: f64,
    seed: f64,
}

impl Noise3 {
    fn at(&self, x: f64, y: f64, z: f64) -> f64 {
        let (e, r, i) = (x / self.cell, y / self.cell, z / self.cell);
        let (l, h, d) = (e.floor(), r.floor(), i.floor());
        let (u, c, f) = (e - l, r - h, i - d);
        let (b, m, y) = (
            u * u * (3.0 - 2.0 * u),
            c * c * (3.0 - 2.0 * c),
            f * f * (3.0 - 2.0 * f),
        );
        let k = |a: f64, b: f64, c: f64| {
            hash3(
                a + self.seed * 131.0,
                b - self.seed * 71.0,
                c + self.seed * 17.0,
            )
        };
        let lerp = |a: f64, b: f64, t: f64| a + (b - a) * t;
        let g = lerp(k(l, h, d), k(l + 1.0, h, d), b);
        let ii = lerp(k(l, h + 1.0, d), k(l + 1.0, h + 1.0, d), b);
        let x2 = lerp(k(l, h, d + 1.0), k(l + 1.0, h, d + 1.0), b);
        let p = lerp(k(l, h + 1.0, d + 1.0), k(l + 1.0, h + 1.0, d + 1.0), b);
        lerp(lerp(g, ii, m), lerp(x2, p, m), y)
    }
}

/// `u1`: the library's seeded random numbers.
struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(1_831_565_813);
        let n = self.0;
        let mut o = (n ^ (n >> 15)).wrapping_mul(1 | n);
        o = o.wrapping_add((o ^ (o >> 7)).wrapping_mul(61 | o)) ^ o;
        f64::from(o ^ (o >> 14)) / 4_294_967_296.0
    }
}

fn norm3(v: [f64; 3]) -> [f64; 3] {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let n = if n == 0.0 { 1.0 } else { n };
    [v[0] / n, v[1] / n, v[2] / n]
}

/// A plane over the fur box sampled at body coordinates (`bn`).
fn field(plane: &[f32], x: f64, y: f64, c: f64, wt: f64) -> f64 {
    read(plane, FIELD, (x + c) / wt - 0.5, (y + c) / wt - 0.5)
}

/// `Tn`: a hair's thickness along it.
fn taper(w: f64) -> f64 {
    (if w < 0.25 { 4.0 * w } else { 1.0 }) * (1.0 - 0.5 * w)
}

/// One hair seeded on the body (the library's 16 floats per strand).
#[derive(Clone, Copy, Default)]
struct Strand {
    x: f64,
    y: f64,
    dx: f64,
    dy: f64,
    len: f64,
    half: f64,
    base: f64,
    curl: f64,
    t: [f64; 3],
}

// Lists made for one row or column of the pile's blur, for the test that counts what growing fur costs.
#[cfg(test)]
thread_local! {
    pub(crate) static LINE_LISTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    // Clears the line before each row and column, as a new list for each did, so a test can show both blur the same.
    pub(crate) static PLAIN_LINES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Grows the pile for `form`, `o` pixels across the body box, lit from `(lx, ly)` with `front` toward the viewer.
pub(crate) fn grow(form: &Form, o: usize, lx: f64, ly: f64, front: f64, fur: &FurParams) -> Fur {
    let l = form.n;
    let h = o as f64 / SPAN;
    let u = |x: f64, y: f64| form.sd_at(x, y);
    let ft = |x: f64, y: f64| form.at(&form.h, x, y);
    let c = MARGIN + FUR_PAD;
    let f = (o as f64 * FUR_SPAN / SPAN).round() as usize;
    let mut rng = Rng((l as u32).wrapping_mul(7919).wrapping_add(17));
    let (nw, nc, n_dollar) = (
        Noise2 {
            cell: 3.4,
            seed: 21.0,
        },
        Noise2 {
            cell: 22.0,
            seed: 9.0,
        },
        Noise2 {
            cell: 13.0,
            seed: 57.0,
        },
    );
    let FurParams {
        length: t_len,
        density: e_den,
        fuzz: z_fuzz,
        clumps: b_clump,
        curl: r_curl,
        gravity: y_grav,
    } = *fur;
    let et = lx.hypot(ly);
    let et = if et == 0.0 { 1.0 } else { et };
    let (ht, et_) = (lx / et, ly / et);
    let pt = [ht, et_, 0.0];
    let ot = [0.0, 0.0, 1.0];
    let gt = [0.0, 1.0, 0.0];
    let p = swing(pt, ot, front);
    let (bx, by) = back_dir(lx, ly);
    let q = tipped_back([bx, by, 0.0], ot);
    let v = norm3([p[0], p[1], p[2] + 1.0]);
    let bt = norm3([
        -0.55 * pt[0] + 0.85 * ot[0] + 0.15 * gt[0],
        -0.55 * pt[1] + 0.85 * ot[1] + 0.15 * gt[1],
        -0.55 * pt[2] + 0.85 * ot[2] + 0.15 * gt[2],
    ]);
    let (p0, pa) = (0.5_f64.cos(), 0.5_f64.sin());

    // Where the hair parts: just above the top of the head.
    let mut g_top = 12.0;
    let mut w = -MARGIN;
    while w < 60.0 {
        if u(50.0, w) > 0.5 {
            g_top = w + 1.0;
            break;
        }
        w += 0.5;
    }
    g_top -= 18.0;
    let n_mid = 50.0;
    let dt = |x: f64, y: f64| -> (f64, f64) {
        let v = u(x - 0.8, y) - u(x + 0.8, y);
        let j = u(x, y - 0.8) - u(x, y + 0.8);
        let z = v.hypot(j);
        let z = if z == 0.0 { 1.0 } else { z };
        (v / z, j / z)
    };
    // `at`: which way the hair lies.
    let at = |x: f64, y: f64| -> (f64, f64) {
        let (mut k, mut vv) = (x - n_mid, y - g_top);
        let j = k.hypot(vv);
        let j = if j == 0.0 { 1.0 } else { j };
        k /= j;
        vv /= j;
        let z = y_grav * (1.0 - 0.6 * (-j / 8.0).exp());
        let mut st = k * (1.0 - 0.8 * z);
        let mut jj = vv * (1.0 - 0.8 * z) + z;
        let xt = u(x, y);
        if xt < 5.0 {
            let (qt, vt) = dt(x, y);
            let it = (-vt).max(0.0);
            let mt = qt * (1.0 - y_grav * it);
            let yt = vt * (1.0 - y_grav * it) + 1.2 * y_grav;
            let ct = (1.0 - xt / 5.0).clamp(0.0, 1.0) * 0.75;
            st = st * (1.0 - ct) + mt * ct * 1.6;
            jj = jj * (1.0 - ct) + yt * ct * 1.6;
        }
        let mt =
            (nw.at(x, y) - 0.5) * (0.5 + 1.6 * r_curl) + (n_dollar.at(x, y) - 0.5) * (0.6 + r_curl);
        let (s, co) = mt.sin_cos();
        let (qx, rt) = (st * co - jj * s, st * s + jj * co);
        let g = qx.hypot(rt);
        let g = if g == 0.0 { 1.0 } else { g };
        (qx / g, rt / g)
    };
    // `Yt`: the slope of the bulge, as a direction down it and how steep.
    let slope = |x: f64, y: f64| -> [f64; 3] {
        let vv = (ft(x + 0.6, y) - ft(x - 0.6, y)) / 1.2;
        let j = (ft(x, y + 0.6) - ft(x, y - 0.6)) / (2.0 * 0.6);
        let z = vv.hypot(j);
        [
            if z > 1e-6 { -vv / z } else { 0.0 },
            if z > 1e-6 { -j / z } else { 0.0 },
            z / (1.0 + z * z).sqrt(),
        ]
    };

    // The fields, 112 x 112 over the fur box.
    let wt = FUR_SPAN / FIELD as f64;
    let cells = FIELD * FIELD;
    let mut pn = vec![0.0_f32; cells];
    let mut gn = vec![0.0_f32; cells];
    let mut fnn = vec![0.0_f32; cells];
    let mut sn = vec![0.0_f32; cells];
    let mut rn = vec![0.0_f32; cells];
    let mut mn = vec![0.0_f32; cells];
    let mut jt = vec![0.0_f32; cells];
    let mut qt_f = vec![0.0_f32; cells];
    let mut dt_f = vec![0.0_f32; cells];
    let mut jt2 = vec![0.0_f32; cells];
    let mut wn = vec![0.0_f32; cells];
    let mut un = vec![0.0_f32; cells];
    let mut no = vec![0.0_f32; cells];
    for k in 0..FIELD {
        for j in 0..FIELD {
            let vi = k * FIELD + j;
            let z = (j as f64 + 0.5) * wt - c;
            let st = (k as f64 + 0.5) * wt - c;
            let (mut jj, mut xt) = at(z, st);
            let [mt, ut, it] = slope(z, st);
            let qq = it * (0.25 + 0.5 * (1.0 - y_grav)) * (1.0 - y_grav * (-ut).max(0.0));
            jj = jj * (1.0 - qq) + mt * qq;
            xt = xt * (1.0 - qq) + (ut + 0.35 * y_grav) * qq;
            let rt = jj.hypot(xt);
            let rt = if rt == 0.0 { 1.0 } else { rt };
            jj /= rt;
            xt /= rt;
            pn[vi] = jj as f32;
            gn[vi] = xt as f32;
            fnn[vi] = it as f32;
            let (mut g, mut qn, mut vt) = (mt * it, ut * it, (1.0 - it * it).max(0.0).sqrt());
            let it2 = u(z, st);
            if it2 < 2.0 {
                let (xx, kt) = dt(z, st);
                let b = if it2 >= 0.0 {
                    0.7 * (1.0 - it2 / 2.0)
                } else {
                    (0.7 - 0.2 * it2).min(1.0)
                };
                g += b * (xx - g);
                qn += b * (kt - qn);
                vt -= b * vt;
                let cn = (g * g + qn * qn + vt * vt).sqrt();
                let cn = if cn == 0.0 { 1.0 } else { cn };
                g /= cn;
                qn /= cn;
                vt /= cn;
            }
            sn[vi] = g as f32;
            rn[vi] = qn as f32;
            mn[vi] = vt as f32;
            jt[vi] = smooth(-3.5, -1.5, it2) as f32;
            no[vi] = nc.at(z, st) as f32;
            wn[vi] = if it2 > 0.0 { ft(z, st) as f32 } else { 0.0 };
            let m = (g * g + qn * qn).sqrt();
            let (yt, ct) = if m > 1e-4 {
                (g / m, qn / m)
            } else {
                (0.0, 0.0)
            };
            let stt = jj * yt + xt * ct;
            let lt = (1.0 - vt.max(0.0)) * stt;
            let mut rr = p0 * (jj - lt * yt) + pa * m * yt;
            let mut dd = p0 * (xt - lt * ct) + pa * m * ct;
            let hh = smooth(-0.5, 1.5, it2);
            rr = jj + (rr - jj) * hh;
            dd = xt + (dd - xt) * hh;
            let ut2 = (rr * rr + dd * dd).sqrt();
            let ut2s = if ut2 == 0.0 { 1.0 } else { ut2 };
            qt_f[vi] = (rr / ut2s) as f32;
            dt_f[vi] = (dd / ut2s) as f32;
            jt2[vi] = (1.0 + (ut2.min(1.0) - 1.0) * hh) as f32;
        }
    }
    {
        let mut tmp = vec![0.0_f32; cells];
        let mut hb = wn.clone();
        for _ in 0..3 {
            for vrow in 0..FIELD {
                for z in 0..FIELD {
                    let mut st = 0.0;
                    for j in -2_i32..=2 {
                        st += hb[vrow * FIELD + (z as i32 + j).clamp(0, FIELD as i32 - 1) as usize];
                    }
                    tmp[vrow * FIELD + z] = st / 5.0;
                }
            }
            for vrow in 0..FIELD {
                for z in 0..FIELD {
                    let mut st = 0.0;
                    for j in -2_i32..=2 {
                        st +=
                            tmp[(vrow as i32 + j).clamp(0, FIELD as i32 - 1) as usize * FIELD + z];
                    }
                    hb[vrow * FIELD + z] = st / 5.0;
                }
            }
        }
        for k in 0..FIELD {
            for j in 0..FIELD {
                let vi = k * FIELD + j;
                let z = smooth(
                    0.2,
                    2.0,
                    u((j as f64 + 0.5) * wt - c, (k as f64 + 0.5) * wt - c),
                );
                let st = smooth(0.3, 3.5, f64::from(hb[vi] - wn[vi])) * z;
                let jj = smooth(0.15, 0.85, f64::from(rn[vi])) * (1.0 - f64::from(mn[vi]));
                un[vi] = ((st + 0.45 * jj).min(1.0) * f64::from(jt[vi])) as f32;
            }
        }
    }
    let bn = |plane: &[f32], x: f64, y: f64| field(plane, x, y, c, wt);
    let dir_of = |a: &[f32], b: &[f32], x: f64, y: f64| -> (f64, f64) {
        let (k, vv) = (bn(a, x, y), bn(b, x, y));
        let j = (k * k + vv * vv).sqrt();
        if j > 1e-4 {
            (k / j, vv / j)
        } else {
            (0.0, 1.0)
        }
    };
    let mo = |x: f64, y: f64| dir_of(&qt_f, &dt_f, x, y);
    let qn_dir = |x: f64, y: f64| dir_of(&pn, &gn, x, y);

    let qn = f >> 1;
    let mo_k = qn as f64 / FUR_SPAN;
    let mut dn = vec![0.0_f32; qn * qn];
    let mut zo = vec![0.0_f32; qn * qn];
    let en =
        |plane: &[f32], x: f64, y: f64| read(plane, qn, (x + c) * mo_k - 0.5, (y + c) * mo_k - 0.5);
    let sn_noise = Noise2 {
        cell: 0.7 + 0.35 * t_len,
        seed: 61.0,
    };
    let vn_noise = Noise2 {
        cell: 2.2 + 0.6 * t_len,
        seed: 67.0,
    };
    let an_amp = (0.2 + 0.5 * z_fuzz) * t_len.min(1.8);
    let xo = |dn: &[f32], x: f64, y: f64| -> f64 {
        let k = 0.3 * en(dn, x, y).clamp(-1.6, 1.6) / 1.6
            + 0.25 * (sn_noise.at(x, y) - 0.5) * 2.4
            + 0.45 * (vn_noise.at(x, y) - 0.5) * 2.4;
        an_amp * k.clamp(-1.0, 1.0)
    };
    let x_w = (0.8 + 0.45 * t_len) * (0.65 + 0.4 * b_clump);
    let nt = 1.5 + 1.6 * t_len;
    let ct = 0.32 * x_w * (0.15 + 0.85 * b_clump);
    let mut uu = vec![(-0.25 * ct) as f32; f * f];
    let mut tt = vec![-1_i32; f * f];
    let nn = (0.6 * x_w * nt / XC / KE).sqrt();
    let wcells = (FUR_SPAN / nn).ceil() as usize;
    let mut strands: Vec<Strand> = Vec::with_capacity(wcells * wcells / 2);
    let tn = 0.45 - 0.2 * y_grav;
    let an3 = Noise3 {
        cell: 1.6 * nt,
        seed: 79.0,
    };
    let in_noise = Noise2 {
        cell: 9.0,
        seed: 73.0,
    };
    let cn_amp = 1.5 * ct * (0.25 + b_clump);

    // Seed the hairs.
    for wrow in 0..wcells {
        for hcol in 0..wcells {
            let k = (hcol as f64 + rng.next()) * nn - c;
            let vv = (wrow as f64 + rng.next()) * nn - c;
            let (j, z, st, jj, xt, mt, ut) = (
                rng.next(),
                rng.next(),
                rng.next(),
                rng.next(),
                rng.next(),
                rng.next(),
                rng.next(),
            );
            let (mut it, mut qq, mut rt) = (bn(&sn, k, vv), bn(&rn, k, vv), bn(&mn, k, vv));
            let g = (it * it + qq * qq + rt * rt).sqrt();
            let g = if g == 0.0 { 1.0 } else { g };
            it /= g;
            qq /= g;
            rt /= g;
            let (qt, vt) = qn_dir(k, vv);
            let a = (j - 0.5) * (0.2 + 0.45 * r_curl);
            let (s, co) = a.sin_cos();
            let (cx, sy) = (qt * co - vt * s, qt * s + vt * co);
            let lt = cx * it + sy * qq;
            let (mut rx, mut ry, mut rz) = (cx - lt * it, sy - lt * qq, -lt * rt);
            let mut ul = (rx * rx + ry * ry + rz * rz).sqrt();
            if ul < 0.05 {
                rx = rt * it;
                ry = rt * qq;
                rz = rt * rt - 1.0;
                ul = (rx * rx + ry * ry + rz * rz).sqrt();
                if ul == 0.0 {
                    ul = 1.0;
                }
            }
            rx /= ul;
            ry /= ul;
            rz /= ul;
            let (mut xt3, mut kt3) = (qq * rz - rt * ry, rt * rx - it * rz);
            let cn = tn + 0.2 * z;
            let (rn_s, kn_c) = cn.sin_cos();
            let go = 0.8 + 0.45 * in_noise.at(k, vv);
            let bo = x_w * go * (0.8 + 0.4 * st);
            let eo = nt * go * (0.75 + 0.5 * jj);
            let mut hn = (rx * kn_c + it * rn_s) * eo * h;
            let mut wn2 = (ry * kn_c + qq * rn_s) * eo * h;
            let mut xn = hn.hypot(wn2);
            if xn < 1.5 {
                hn = cx;
                wn2 = sy;
                xn = 1.5;
            } else {
                hn /= xn;
                wn2 /= xn;
            }
            let mut yn = -xt3 * wn2 + kt3 * hn;
            if yn < 0.0 {
                xt3 = -xt3;
                kt3 = -kt3;
                yn = -yn;
            }
            let _ = (xt3, kt3);
            let jn = (0.5 * bo * h * yn.max(0.15)).max(0.6);
            let ao = xn / (eo * h) * (jn / (0.5 * bo * h));
            let ln = an3.at(k, vv, ft(k, vv));
            if xt > KE / KE.max(ao) * (1.0 - KC * b_clump * (1.0 - smooth(0.25, 0.65, ln))) {
                continue;
            }
            strands.push(Strand {
                x: (k + c) * h,
                y: (vv + c) * h,
                dx: hn,
                dy: wn2,
                len: xn,
                half: jn,
                base: 0.1 * ct * mt + cn_amp * ln,
                curl: (ut - 0.5) * 1.2 * r_curl,
                t: [rx, ry, rz],
            });
        }
    }
    // Lay each hair into the pile's height, keeping the highest.
    let se = se();
    for (idx, s) in strands.iter().enumerate() {
        let rt = s.half * (1.0 + s.curl.abs()) + 1.0;
        let (gx, gy) = (s.x + s.dx * s.len, s.y + s.dy * s.len);
        let x0 = (s.x.min(gx) - rt).floor().max(0.0) as usize;
        let x1 = ((s.x.max(gx) + rt).ceil() as usize).min(f - 1);
        let y0 = (s.y.min(gy) - rt).floor().max(0.0) as usize;
        let y1 = ((s.y.max(gy) + rt).ceil() as usize).min(f - 1);
        let (ct_inv, st_inv) = (1.0 / s.len, 1.0 / s.half);
        for ly in y0..=y1 {
            let ry = ly as f64 + 0.5 - s.y;
            for lx2 in x0..=x1 {
                let ux = lx2 as f64 + 0.5 - s.x;
                let along = (ux * s.dx + ry * s.dy) * ct_inv;
                if along <= 0.0 || along >= 1.0 {
                    continue;
                }
                let kt = se * along.sqrt() * (1.0 - along);
                let across = (ry * s.dx - ux * s.dy) * st_inv - s.curl * along * along;
                if across >= kt || across <= -kt {
                    continue;
                }
                let cn = across / kt;
                let kn = s.base + ct * taper(along) * (1.0 - cn * cn);
                let at = ly * f + lx2;
                if kn > f64::from(uu[at]) {
                    uu[at] = kn as f32;
                    tt[at] = idx as i32;
                }
            }
        }
    }
    // The pile's height, blurred wide (`_n`) and a little (`U`).
    let zt = (0.3 * x_w * h).round().max(1.0) as usize;
    // One list for the line being blurred, made once and written whole for every row and column.
    #[cfg(test)]
    LINE_LISTS.with(|c| c.set(c.get() + 1));
    let mut ln = vec![0.0_f32; f];
    let mut box_blur = |src: &[f32], dst: &mut [f32], radius: usize, line: usize, along_rows: bool| {
        #[cfg(test)]
        if PLAIN_LINES.with(|p| p.get()) {
            ln.fill(0.0);
        }
        let (base, step) = if along_rows { (line * f, 1) } else { (line, f) };
        for i in 0..f {
            ln[i] = src[base + i * step];
        }
        let at = |i: i64| ln[i.clamp(0, f as i64 - 1) as usize];
        let st = 1.0 / (2 * radius + 1) as f32;
        let r = radius as i64;
        let mut sum = 0.0;
        for i in -r..=r {
            sum += at(i);
        }
        for i in 0..f {
            dst[base + i * step] = sum * st;
            sum += at(i as i64 + r + 1) - at(i as i64 - r);
        }
    };
    let mut wide = vec![0.0_f32; f * f];
    for line in 0..f {
        box_blur(&uu, &mut wide, zt, line, true);
    }
    for _ in 0..1 {
        let copy = wide.clone();
        for line in 0..f {
            box_blur(&copy, &mut wide, zt, line, true);
        }
    }
    for _ in 0..2 {
        let copy = wide.clone();
        for line in 0..f {
            box_blur(&copy, &mut wide, zt, line, false);
        }
    }
    {
        let copy = uu.clone();
        for line in 0..f {
            box_blur(&copy, &mut uu, 1, line, true);
        }
        let copy = uu.clone();
        for line in 0..f {
            box_blur(&copy, &mut uu, 1, line, false);
        }
    }

    // `Cs`: the light on the surface under a hair at `(x, y)` lying `(kx, ky)`, its sheen turned `j` off it.
    #[derive(Default, Clone, Copy)]
    struct Shade {
        glint: f64,
        back: f64,
        lit: f64,
        back_soft: f64,
        n: [f64; 3],
        facing: f64,
        hollow: f64,
        on: f64,
        noise: f64,
    }
    let shade_at = |x: f64, y: f64, kx: f64, ky: f64, j: f64| -> Shade {
        let zz = ((x + c) / wt - 0.5).clamp(0.0, (FIELD - 1) as f64);
        let st = ((y + c) / wt - 0.5).clamp(0.0, (FIELD - 1) as f64);
        let jj = (zz as usize).min(FIELD - 2);
        let xt = (st as usize).min(FIELD - 2);
        let (mt, ut) = (zz - jj as f64, st - xt as f64);
        let it = xt * FIELD + jj;
        let (w00, w10, w01, w11) = (
            (1.0 - mt) * (1.0 - ut),
            mt * (1.0 - ut),
            (1.0 - mt) * ut,
            mt * ut,
        );
        let vt = |hn: &[f32]| {
            f64::from(hn[it]) * w00
                + f64::from(hn[it + 1]) * w10
                + f64::from(hn[it + FIELD]) * w01
                + f64::from(hn[it + FIELD + 1]) * w11
        };
        let (mut ix, mut iy, mut iz) = (vt(&sn), vt(&rn), vt(&mn));
        let cn = (ix * ix + iy * iy + iz * iz).sqrt();
        let cn = if cn == 0.0 { 1.0 } else { cn };
        ix /= cn;
        iy /= cn;
        iz /= cn;
        let facing = ix * p[0] + iy * p[1] + iz * p[2];
        let mut out = Shade {
            n: [ix, iy, iz],
            facing,
            hollow: vt(&un),
            on: vt(&jt),
            noise: vt(&no),
            ..Shade::default()
        };
        if out.on <= 0.0 {
            out.lit = 0.7;
            return out;
        }
        let rt2 = smooth(-0.2, 0.5, facing);
        let d = kx * ix + ky * iy;
        let (mut hx, mut hy, mut hz) = (kx - d * ix, ky - d * iy, -d * iz);
        let kt = (hx * hx + hy * hy + hz * hz).sqrt();
        if kt > 1e-3 {
            hx /= kt;
            hy /= kt;
            hz /= kt;
        } else {
            hx = 0.0;
            hy = 0.0;
            hz = 1.0;
        }
        let (sj, cj) = j.sin_cos();
        hx = hx * cj + ix * sj;
        hy = hy * cj + iy * sj;
        hz = hz * cj + iz * sj;
        let kn = hx * v[0] + hy * v[1] + hz * v[2];
        let rnv = ix * v[0] + iy * v[1] + iz * v[2];
        let go = kn - 0.12 * rnv;
        let bo = kn + 0.2 * rnv;
        let eo = (1.0 - go * go).max(0.0);
        let hn = eo * eo;
        let wn = hn * hn;
        let xn = wn * wn;
        let yn = xn * xn;
        let jn = (1.0 - bo * bo).max(0.0);
        let ao = jn * jn;
        out.glint = rt2
            * (0.85 * yn * yn * wn + 0.15 * ao * ao)
            * (0.4 + 0.6 * (1.0 - smooth(0.35, 0.85, facing)))
            * out.on;
        let ln = (1.0 - hz * hz).max(0.0).sqrt();
        let dq = ix * q[0] + iy * q[1] + iz * q[2];
        out.back = smooth(-0.3, 0.6, dq)
            * (1.0 - iz).powf(1.6)
            * (0.4 + 0.6 * ln)
            * (1.0 - 0.6 * iy.max(0.0))
            * out.on;
        out.back_soft =
            smooth(-0.5, 0.75, dq) * (1.0 - iz).powf(0.85) * (1.0 - 0.6 * iy.max(0.0)) * out.on;
        out.lit = rt2 * out.on + 0.7 * (1.0 - out.on);
        out
    };

    // Grain: a speckle per pixel, for the hairs' own light and dark.
    let mut ds = vec![0.0_f32; f * f];
    for wrow in 0..f {
        for k in 0..f {
            let vv = hash2((k + 911) as f64, (wrow + 37) as f64);
            ds[wrow * f + k] = (vv * vv * vv) as f32;
        }
    }
    let ko = (1.0_f64 / 7.0 - 1.0 / 16.0).sqrt();
    let ws = ((0.35 + 0.4 * t_len) * h).round().max(1.0) as usize;
    let mut ns: Vec<Vec<f64>> = Vec::with_capacity(2 * ws + 1);
    let mut rs = vec![0.0_f64; 2 * ws + 1];
    let mut xs = vec![0.0_f64; 2 * ws + 1];
    for wlen in 0..=2 * ws {
        let mut hrow = vec![0.0_f64; wlen + 1];
        let (mut k, mut vsum) = (0.0, 0.0);
        for (j, hv) in hrow.iter_mut().enumerate() {
            let z = if wlen > 0 {
                j as f64 / wlen as f64
            } else {
                0.0
            };
            let st = if z <= F0 { 1.0 } else { (1.0 - z) / (1.0 - F0) };
            *hv = 1.0 - T1 * z;
            k += *hv * st * QO;
            vsum += *hv * *hv * (st / 7.0 - QO * QO * st * st);
        }
        ns.push(hrow);
        rs[wlen] = k;
        xs[wlen] = vsum.max(1e-6).sqrt();
    }
    let oe =
        0.12 * (if o >= 512 {
            1.0
        } else if o >= 320 {
            0.75
        } else {
            0.4
        }) * (0.55 + 0.35 * e_den).min(1.4);
    let y0 = (1.5 * x_w * h).max(1.0);
    let kt = (y0.round() as usize).clamp(1, 5);
    let mut sx = vec![0_i64; kt];
    let mut sy = vec![0_i64; kt];
    let mut sfn = vec![0.0_f64; kt];
    for wi in 0..kt {
        let hh = (wi + 1) as f64 / kt as f64 * y0;
        sx[wi] = (ht * hh).round() as i64;
        sy[wi] = (et_ * hh).round() as i64;
        sfn[wi] = (sx[wi] as f64).hypot(sy[wi] as f64) / h;
    }
    let pow_step = |x: f64, e: f64| ((x * 1024.0).floor().clamp(0.0, 1024.0) / 1024.0).powf(e);
    let fo = |w: f64| -> f64 {
        let hh = (w + IA) / (1.0 + IA);
        if hh <= 0.0 {
            0.0
        } else if hh >= 1.0 {
            1.0
        } else {
            pow_step(hh, 1.35)
        }
    };
    let so = if o >= 512 {
        1.0
    } else if o >= 320 {
        0.8
    } else {
        0.55
    };
    // `Ro`: where along its hair a pixel is, and which way the hair runs there.
    let ro = |w: usize, hrow: usize, x: f64, y: f64, j: i32| -> [f64; 4] {
        if j < 0 {
            let (a, b) = mo(x, y);
            return [a, b, 0.5, 0.0];
        }
        let s = &strands[j as usize];
        let it = w as f64 + 0.5 - s.x;
        let qq = hrow as f64 + 0.5 - s.y;
        let rt = ((it * s.dx + qq * s.dy) / s.len).clamp(5e-3, 0.995);
        let gt = rt.sqrt();
        let qt = se * gt * (1.0 - rt);
        let vt = se * (0.5 * (1.0 - rt) / gt - gt);
        let itt = (((qq * s.dx - it * s.dy) / s.half - s.curl * rt * rt) / qt).clamp(-1.0, 1.0);
        let mt = (itt * vt + 2.0 * s.curl * rt).clamp(-1.2, 1.2);
        let yt = s.len * s.dx - mt * s.half * s.dy;
        let ct = s.len * s.dy + mt * s.half * s.dx;
        let st = (yt * yt + ct * ct).sqrt();
        let st = if st == 0.0 { 1.0 } else { st };
        [yt / st, ct / st, rt, taper(rt) * (1.0 - itt * itt)]
    };
    let field_lerp = |plane: &[f32], x: f64, y: f64| -> f64 {
        let mt = ((x + c) / wt - 0.5).clamp(0.0, (FIELD - 1) as f64);
        let ut = ((y + c) / wt - 0.5).clamp(0.0, (FIELD - 1) as f64);
        let it = (mt as usize).min(FIELD - 2);
        let qq = (ut as usize).min(FIELD - 2);
        let (rt, gt) = (mt - it as f64, ut - qq as f64);
        let at = qq * FIELD + it;
        (f64::from(plane[at]) * (1.0 - rt) + f64::from(plane[at + 1]) * rt) * (1.0 - gt)
            + (f64::from(plane[at + FIELD]) * (1.0 - rt) + f64::from(plane[at + FIELD + 1]) * rt)
                * gt
    };
    // `Io`: each pixel's grain, summed along its hair.
    let mut io = vec![0.0_f32; f * f];
    for k in 0..f {
        let vy = (k as f64 + 0.5) / h - c;
        for j in 0..f {
            let zi = k * f + j;
            let sx2 = (j as f64 + 0.5) / h - c;
            let [jd, xd, _, _] = ro(j, k, sx2, vy, tt[zi]);
            let vt = field_lerp(&fnn, sx2, vy);
            let it = field_lerp(&jt2, sx2, vy);
            let mt =
                2 * (((ws as f64) * (0.5 + 0.5 * vt) * it / p0).round().max(1.0) as usize).min(ws);
            let yt = &ns[mt];
            let (mut ctot, mut stot) = (0.0, 0.0);
            for (step, &weight) in yt.iter().enumerate().take(mt + 1) {
                let hx = (j as f64 - jd * step as f64).round();
                let uy = (k as f64 - xd * step as f64).round();
                if hx < 0.0 || uy < 0.0 || hx >= f as f64 || uy >= f as f64 {
                    ctot += rs[mt] / (mt + 1) as f64;
                    continue;
                }
                let xt = f64::from(ds[uy as usize * f + hx as usize]);
                let kk = xt * 53.7;
                let bt2 = mt as f64 * (F0 + (1.0 - F0) * (kk - kk.floor()));
                if step as f64 <= bt2 {
                    ctot += xt * weight;
                    stot += xt * weight * step as f64 / if bt2 == 0.0 { 1.0 } else { bt2 };
                }
            }
            let lt = (ctot - rs[mt]) / xs[mt];
            let rt = if ctot > 1e-4 { stot / ctot } else { 0.5 };
            io[zi] = (lt + N1 * lt.clamp(0.0, 2.5) * (rt - 0.45)) as f32;
        }
    }

    // Shade each pixel of the pile.
    let mut dark = Alpha::new(f);
    let mut light = Alpha::new(f);
    let mut back = Alpha::new(f);
    let mut back_soft = Alpha::new(f);
    for jrow in 0..f {
        let xt = (jrow as f64 + 0.5) / h - c;
        for mcol in 0..f {
            let ut = (mcol as f64 + 0.5) / h - c;
            let it = jrow * f + mcol;
            let qi = tt[it];
            let [gtx, qty, vt, itw] = ro(mcol, jrow, ut, xt, qi);
            let sh = shade_at(ut, xt, gtx, qty, 0.25 + 0.2 * itw);
            let [mt, yt, ct3] = sh.n;
            let st = sh.facing;
            let lt_i = if mcol > 0 { it - 1 } else { it };
            let rt_i = if mcol < f - 1 { it + 1 } else { it };
            let up = if jrow > 0 { it - f } else { it };
            let down = if jrow < f - 1 { it + f } else { it };
            let ux = f64::from(uu[rt_i] - uu[lt_i]) * h / ((rt_i - lt_i).max(1)) as f64;
            let xy = f64::from(uu[down] - uu[up]) * h * f as f64 / ((down - up).max(1)) as f64;
            let ktn = (mt * mt + yt * yt).sqrt();
            let (mut bt1, mut cn1, mut kn1, mut rn1, mut go1) = (1.0, 0.0, 0.0, 1.0, 0.0);
            if ktn > 1e-3 {
                bt1 = -yt / ktn;
                cn1 = mt / ktn;
                kn1 = -ct3 * mt / ktn;
                rn1 = -ct3 * yt / ktn;
                go1 = ktn;
            }
            let bo = (ux * bt1 + xy * cn1).clamp(-1.5, 1.5);
            let eo = (ux * kn1 + xy * rn1).clamp(-1.5, 1.5);
            let mut hn = mt - bo * bt1 - eo * kn1;
            let mut wn2 = yt - bo * cn1 - eo * rn1;
            let mut xn = ct3 - eo * go1;
            let yn = (hn * hn + wn2 * wn2 + xn * xn).sqrt();
            let yn = if yn == 0.0 { 1.0 } else { yn };
            hn /= yn;
            wn2 /= yn;
            xn /= yn;
            let mut jn = 1.0;
            if qi >= 0 {
                let t3 = strands[qi as usize].t;
                let lo = [
                    0.9 * t3[0] + 0.44 * mt,
                    0.9 * t3[1] + 0.44 * yt,
                    0.9 * t3[2] + 0.44 * ct3,
                ];
                let ll = (lo[0] * lo[0] + lo[1] * lo[1] + lo[2] * lo[2]).sqrt();
                let us =
                    (lo[0] * p[0] + lo[1] * p[1] + lo[2] * p[2]) / if ll == 0.0 { 1.0 } else { ll };
                jn = 1.0 - TA + TA * ((1.0 - us * us).max(0.0).sqrt() / 0.85).min(1.2);
            }
            let ao = hn * p[0] + wn2 * p[1] + xn * p[2];
            let ln = f64::from(uu[it]);
            let mut hnn = 1.0;
            if st > -0.25 {
                let r0 = st.clamp(0.05, 0.97);
                let ko2 = r0 / (1.0 - r0 * r0).sqrt();
                let mut fo2 = 0.0_f64;
                for lo in 0..kt {
                    let go = mcol as i64 + sx[lo];
                    let bo2 = jrow as i64 + sy[lo];
                    if go < 0 || bo2 < 0 || go >= f as i64 || bo2 >= f as i64 {
                        break;
                    }
                    let us = f64::from(uu[bo2 as usize * f + go as usize]) - ln - sfn[lo] * ko2;
                    fo2 = fo2.max(us);
                }
                hnn = 1.0 - GC * smooth(0.0, 0.35 * ct, fo2);
            }
            let mut hs = 1.0 - BC * smooth(0.0, 0.6 * ct, f64::from(wide[it]) - ln);
            if qi >= 0 {
                hs *= 1.0 - JC * (1.0 - smooth(0.0, 0.35, vt));
            }
            let oo = KA + SA * (hn * bt[0] + wn2 * bt[1] + xn * bt[2]).max(0.0);
            let po = KA + SA * (mt * bt[0] + yt * bt[1] + ct3 * bt[2]).max(0.0);
            let mut n = hs * (oo + fo(ao) * hnn * jn) * ZC / (po + fo(st));
            if qi >= 0 {
                n *= (1.0 + 0.15 * vt * vt) * (1.0 + 0.08 * (hash2(f64::from(qi), 5.0) - 0.5));
            }
            let ho = sh.hollow;
            n *= 1.0 - UC * ho * (0.6 + 0.4 * smooth(0.0, 0.6 * ct, f64::from(wide[it]) - ln));
            n = 1.0 + (n - 1.0) * so;
            let co = sh.on;
            let wo = (po + fo(st)) / JC2;
            let yo = (if wo >= 1.0 {
                1.0
            } else {
                pow_step(wo, 1.0 / 2.2)
            }) * co
                + 0.75 * (1.0 - co);
            let mut qo = n.min(2.4).sqrt();
            if qo > 1.0 {
                qo = 1.0 + (qo - 1.0) / (1.0 + 2.5 * yo * (qo - 1.0));
            }
            let is = f64::from(io[it]);
            let mut c0 = 0.0;
            if st > 0.0 {
                let r0 = p[0] - st * mt;
                let k0 = p[1] - st * yt;
                let fo3 = (1.0 - st * st).sqrt();
                let lo = if fo3 > 1e-3 {
                    O1 * h * (fo3 / st.max(0.2)).min(3.0) / fo3
                } else {
                    0.0
                };
                let go = (mcol as f64 + r0 * lo).clamp(0.0, f as f64 - 1.001);
                let bo3 = (jrow as f64 + k0 * lo).clamp(0.0, f as f64 - 1.001);
                let (gi, bi) = (go as usize, bo3 as usize);
                let (w0, qe) = (go - gi as f64, bo3 - bi as f64);
                let x0 = bi * f + gi;
                let tc = (f64::from(io[x0]) * (1.0 - w0) + f64::from(io[x0 + 1]) * w0) * (1.0 - qe)
                    + (f64::from(io[x0 + f]) * (1.0 - w0) + f64::from(io[x0 + f + 1]) * w0) * qe;
                c0 = (tc - is.max(0.0)).max(0.0) * smooth(0.0, 0.3, st);
            }
            let mut ts = qo
                * (1.0 + oe * (is * (0.45 + 0.55 * sh.lit) * (0.75 + 0.5 * vt) - S1 * c0))
                + 0.04 * (sh.noise - 0.5)
                + NC * so * co;
            let edge = (ut + c)
                .min(FUR_SPAN - c - ut)
                .min(xt + c)
                .min(FUR_SPAN - c - xt);
            let he = if edge >= 8.0 {
                1.0
            } else if edge <= 0.0 {
                0.0
            } else {
                (edge / 8.0) * (edge / 8.0) * (3.0 - 2.0 * edge / 8.0)
            };
            ts = 1.0 + (ts - 1.0) * he;
            let byte = |v: f64| ((255.0 * v.min(1.0)).round() / 255.0) as f32;
            if ts < 1.0 {
                dark.a[it] = byte((1.0 - ts) * yo / (yo - LR).max(0.4));
            } else {
                light.a[it] =
                    byte(VC * (FA - 1.0) * yo / (FA - yo) * (ts - 1.0) * (1.0 - 0.7 * ho));
            }
            let xo2 = (4.0 * (qo - 1.0)).clamp(-2.0, 2.0);
            let (on, dn2) = (mcol >> 1, jrow >> 1);
            if on < qn && dn2 < qn {
                let r0 = dn2 * qn + on;
                dn[r0] += (0.25 * ln) as f32;
                zo[r0] += (0.25 * xo2) as f32;
            }
            back.a[it] = byte(sh.back * (0.5 + 0.4 * is).clamp(0.0, 1.6));
            let fs = (0.85 + 0.15 * is + 0.12 * xo2).clamp(0.55, 1.3);
            back_soft.a[it] = byte(0.85 * sh.back_soft * fs);
        }
    }
    {
        let count = (qn * qn) as f64;
        let (sum, sq) = dn.iter().fold((0.0_f64, 0.0_f64), |(s, q), &v| {
            (s + f64::from(v), q + f64::from(v) * f64::from(v))
        });
        let mean = sum / count;
        let sd = (sq / count - mean * mean).max(1e-9).sqrt();
        for v in &mut dn {
            *v = ((f64::from(*v) - mean) / sd).clamp(-2.5, 2.5) as f32;
        }
    }

    // Hairs drawn over the pile: long guard hairs, and from 320 pixels shorter crowded ones.
    let to_fur = |x: f64| (x + MARGIN + FUR_PAD) * h;
    let is_area = FUR_SPAN * FUR_SPAN;
    let ks = if o >= 512 {
        1.0
    } else if o >= 320 {
        0.45
    } else {
        0.0
    };
    struct Layer {
        count: f64,
        len: f64,
        vary: f64,
        end_on: f64,
        width: f64,
        spread: f64,
        alpha: f64,
        deep: f64,
        lift: f64,
        light: f64,
        dark: f64,
        bend: f64,
        clump: (usize, usize),
        clump_w: f64,
        shadow: f64,
        shadow_w: f64,
        over: f64,
        crowd: bool,
        short: f64,
    }
    let layers = [
        Layer {
            count: 0.12,
            len: 1.2,
            vary: 1.0,
            end_on: 0.6,
            width: 0.09,
            spread: 30.0,
            alpha: 0.4,
            deep: 1.0,
            lift: 0.25,
            light: 0.46,
            dark: 0.34,
            bend: 0.93,
            clump: (1, 0),
            clump_w: 0.0,
            shadow: 0.0,
            shadow_w: 1.0,
            over: 0.0,
            crowd: false,
            short: 0.0,
        },
        Layer {
            count: 0.4 * ks,
            len: 0.9,
            vary: 1.2,
            end_on: 0.35,
            width: 0.13,
            spread: 100.0,
            alpha: 0.26,
            deep: 0.2,
            lift: 0.18,
            light: 0.55,
            dark: 0.06,
            bend: 1.2,
            clump: (1, (1.0 + 2.0 * b_clump).round() as usize),
            clump_w: 0.08 + 0.07 * b_clump,
            shadow: 0.25,
            shadow_w: 2.0,
            over: 0.25,
            crowd: true,
            short: 1.0,
        },
    ];
    const TONES: usize = 16;
    const TO: usize = 6;
    let vr = |w: f64| {
        ((w.clamp(-1.0, 1.0) + 1.0) / 2.0 * (TONES - 1) as f64)
            .round()
            .clamp(0.0, (TONES - 1) as f64) as usize
    };
    let g0 = |w: f64| ((w * TO as f64) as usize).min(TO - 1);
    let mut cover = Vec::new();
    for layer in &layers {
        if layer.count <= 0.0 {
            continue;
        }
        let hh = layer.clump.0 as f64 + 0.5 * layer.clump.1 as f64;
        let crowd = if layer.crowd { 2.0 } else { 1.0 };
        let batches = ((is_area * layer.count * e_den * crowd * (0.5 + 0.5 * hh) / 9000.0).ceil()
            as usize)
            .max(1);
        for batch in 0..batches {
            let mut tones: Vec<Path> = (0..TONES).map(|_| Path::default()).collect();
            let mut backs: Vec<Path> = (0..TO).map(|_| Path::default()).collect();
            let mut shadows: Vec<Path> = (0..3).map(|_| Path::default()).collect();
            let mut over = Path::default();
            let per = (is_area * layer.count * e_den * crowd / batches as f64).round() as usize;
            for qi in 0..per {
                let rt = rng.next() * FUR_SPAN - c;
                let gt2 = rng.next() * FUR_SPAN - c;
                let (qt, vt, it, mt, yt, ct2) = (
                    rng.next(),
                    rng.next(),
                    rng.next(),
                    rng.next(),
                    rng.next(),
                    rng.next(),
                );
                let room = (rt + c)
                    .min(FUR_SPAN - c - rt)
                    .min(gt2 + c)
                    .min(FUR_SPAN - c - gt2);
                if ct2 * 8.0 > room
                    || (layer.crowd
                        && ct2
                            > (if u(rt, gt2) > 0.0 {
                                0.5 / bn(&mn, rt, gt2).max(0.25)
                            } else {
                                0.5
                            }))
                {
                    continue;
                }
                let (stx, lty) = mo(rt, gt2);
                let rt2 = bn(&fnn, rt, gt2);
                let dollar = bn(&jt2, rt, gt2) / p0;
                let ht2 = (vt - 0.5) * (0.6 + 0.8 * r_curl) * (1.0 - 0.5 * rt2);
                let (s, co) = ht2.sin_cos();
                let (kt2, bt2) = (stx * co - lty * s, stx * s + lty * co);
                let cn = if it < 0.1 { 1.35 + 0.6 * mt } else { 1.0 };
                let kn = (layer.len + layer.vary * mt * mt)
                    * h
                    * t_len
                    * cn
                    * dollar
                    * (1.0 - layer.end_on + 1.25 * layer.end_on * rt2);
                let sh = shade_at(
                    rt,
                    gt2,
                    kt2,
                    bt2,
                    0.1 + 0.5 * hash2(qi as f64, (7 + batch) as f64),
                );
                let mut rn2 = 0.22 * en(&dn, rt, gt2) + 0.3 * en(&zo, rt, gt2);
                let go = qt < layer.light * (0.4 + 0.6 * sh.lit);
                if go {
                    rn2 += 0.2 + 0.28 * yt;
                } else if qt < layer.light + layer.dark {
                    rn2 -= 0.2 + 0.28 * yt;
                }
                rn2 += layer.lift;
                rn2 += 0.45 * (sh.lit - 0.5) - 0.35 * sh.hollow;
                if rn2 > 0.0 {
                    rn2 *= 0.3 + 0.7 * sh.lit;
                }
                let bo = 0.15 * (1.0 - sh.lit);
                let (eo, hn) = (to_fur(rt), to_fur(gt2));
                let wn2 = (rng.next() - 0.5) * layer.bend * r_curl * kn;
                let xn = if yt < 0.3 {
                    -0.6 * wn2
                } else {
                    wn2 * (0.6 + 0.8 * rng.next())
                };
                let yn = layer.clump.0 + (rng.next() * (layer.clump.1 + 1) as f64) as usize;
                let jn = layer.clump_w * h * t_len.min(1.5);
                let mut xs4 = [0.0_f64; 5];
                let mut ys4 = [0.0_f64; 5];
                for ao in 0..yn {
                    let ln = if yn > 1 { rng.next() - 0.5 } else { 0.0 };
                    let hnn = if yn > 1 { 0.7 + 0.3 * rng.next() } else { 1.0 };
                    let hs = if yn > 1 {
                        (rng.next() - 0.5) * 0.3
                    } else {
                        0.0
                    };
                    let oo = eo - bt2 * ln * jn;
                    let po = hn + kt2 * ln * jn;
                    let nlen = kn * hnn;
                    let ho = wn2 + hs * nlen;
                    let co2 = xn + hs * nlen - ln * jn * 0.7;
                    let (wo, yo) = (
                        oo + kt2 * nlen * 0.33 - bt2 * ho,
                        po + bt2 * nlen * 0.33 + kt2 * ho,
                    );
                    let (qo, is2) = (
                        oo + kt2 * nlen * 0.67 - bt2 * co2,
                        po + bt2 * nlen * 0.67 + kt2 * co2,
                    );
                    let (c0, ts) = (
                        oo + kt2 * nlen - bt2 * (xn - ln * jn * 0.75),
                        po + bt2 * nlen + kt2 * (xn - ln * jn * 0.75),
                    );
                    let nn2 = if nlen < 4.0 {
                        2
                    } else if nlen < 10.0 {
                        3
                    } else {
                        4
                    };
                    for on in 0..=nn2 {
                        let dn2 = on as f64 / nn2 as f64;
                        let a0 = 1.0 - dn2;
                        let (fs, r0, k0, f1) = (
                            a0 * a0 * a0,
                            3.0 * a0 * a0 * dn2,
                            3.0 * a0 * dn2 * dn2,
                            dn2 * dn2 * dn2,
                        );
                        xs4[on] = fs * oo + r0 * wo + k0 * qo + f1 * c0;
                        ys4[on] = fs * po + r0 * yo + k0 * is2 + f1 * ts;
                    }
                    let he = rn2
                        + if yn > 1 {
                            (rng.next() - 0.5) * 0.25
                        } else {
                            0.0
                        };
                    let gn2 = 0.3 + 0.15 * sh.lit;
                    for on in 0..nn2 {
                        let path = &mut tones[vr(he - 0.3 - bo * (1.0 - on as f64 / nn2 as f64)
                            + gn2 * (on as f64 + 0.5) / nn2 as f64)];
                        path.move_to(xs4[on], ys4[on]);
                        path.line_to(xs4[on + 1], ys4[on + 1]);
                    }
                    if go && layer.over > 0.0 {
                        over.move_to(xs4[1], ys4[1]);
                        for on in 2..=nn2 {
                            over.line_to(xs4[on], ys4[on]);
                        }
                    }
                    if ao == 0 && layer.shadow > 0.0 && sh.lit > 0.25 && rn2 > -0.2 {
                        let on = layer.shadow * h * t_len.min(1.0);
                        let path = &mut shadows[(((sh.lit - 0.25) * 4.0) as usize).min(2)];
                        for a in 1..=nn2 {
                            let fs = a as f64 / nn2 as f64;
                            let (r0, k0) = (-ht * on * fs, -et_ * on * fs + 0.3 * on * fs);
                            if a == 1 {
                                path.move_to(xs4[0], ys4[0]);
                            }
                            path.line_to(xs4[a] + r0, ys4[a] + k0);
                        }
                    }
                    let mid = nn2 >> 1;
                    if sh.back > 0.1 {
                        let path = &mut backs[g0(sh.back)];
                        path.move_to(xs4[mid], ys4[mid]);
                        for d2 in mid + 1..=nn2 {
                            path.line_to(xs4[d2], ys4[d2]);
                        }
                    }
                }
            }
            let ut2 = t_len.min(1.0).powf(layer.short);
            let width = (layer.width * h * (0.5 + 0.5 * ut2)).max(0.45);
            if layer.over > 0.0 {
                dark.stroke(&over, width, layer.over * ut2, Blend::Out, &mut cover);
            }
            if layer.shadow > 0.0 {
                for (qn2, path) in shadows.iter().enumerate() {
                    dark.stroke(
                        path,
                        width * layer.shadow_w,
                        0.03 * (qn2 + 1) as f64 * ut2,
                        Blend::Over,
                        &mut cover,
                    );
                }
            }
            for (qn2, path) in tones.iter().enumerate() {
                let rt = JO + (qn2 as f64 / (TONES - 1) as f64 * 2.0 - 1.0) * layer.spread;
                if rt < JO {
                    dark.stroke(
                        path,
                        width,
                        layer.alpha * ut2 * layer.deep * (1.0 - rt / JO),
                        Blend::Over,
                        &mut cover,
                    );
                } else {
                    light.stroke(
                        path,
                        width,
                        layer.alpha * ut2 * (rt - JO) / (255.0 - JO),
                        Blend::Over,
                        &mut cover,
                    );
                }
            }
            for (qn2, path) in backs.iter().enumerate() {
                back.stroke(
                    path,
                    width,
                    0.8 * (qn2 as f64 + 0.5) / TO as f64,
                    Blend::Over,
                    &mut cover,
                );
            }
        }
    }

    // Stray hairs at the edge (`Qs`), each with its back light.
    let mut strays = Path::default();
    let mut stray_backs: Vec<Path> = (0..TO).map(|_| Path::default()).collect();
    let ls = SPAN / l as f64;
    let edge_cells: Vec<usize> = (0..l * l)
        .filter(|&k| form.sd[k] > -1.6 && form.sd[k] < 2.2)
        .collect();
    if !edge_cells.is_empty() {
        let total = (edge_cells.len() as f64
            * ls
            * ls
            * 24.0
            * (0.3 + 1.4 * z_fuzz)
            * e_den.sqrt()
            * (0.5 + 0.5 * (o as f64 / 512.0).min(1.0))
            * (1.0 - 0.55 * ks))
            .round() as usize;
        for _ in 0..total {
            let vi = edge_cells[(rng.next() * edge_cells.len() as f64) as usize];
            let j = ((vi % l) as f64 + rng.next()) * ls - MARGIN;
            let z = ((vi / l) as f64 + rng.next()) * ls - MARGIN;
            let st = u(j, z);
            if !(-1.2..=1.8).contains(&st) {
                continue;
            }
            let jj = st + xo(&dn, j, z);
            if !(-0.2..=1.2).contains(&jj) {
                continue;
            }
            let (xt, mt) = at(j, z);
            let (ut, it) = dt(j, z);
            let qa = (rng.next() - 0.5) * 1.1;
            let (s, co) = qa.sin_cos();
            let (mut qt, mut vt) = (xt * co - mt * s, xt * s + mt * co);
            let itr = rng.next();
            let mt2 = 1.0 + 0.5 * y_grav * it.max(0.0) - 0.35 * y_grav * (-it).max(0.0);
            let mut yt = (0.3 + 1.5 * itr * itr * itr) * h * t_len * (0.5 + z_fuzz) * mt2;
            let (cx, sy2) = ((j + MARGIN) * h, (z + MARGIN) * h);
            let mut lt = (rng.next() - 0.5) * 1.17 * r_curl * yt;
            if it < -0.3 && rng.next() < 0.06 * (0.3 + z_fuzz) {
                qt = ut * 0.8 + (rng.next() - 0.5) * 0.6;
                vt = it * 0.8;
                yt *= 1.2;
                lt = (if rng.next() < 0.5 { -1.0 } else { 1.0 }) * (0.25 + 0.3 * y_grav) * yt;
            }
            let (rt, dl) = (cx + qt * yt * 0.5 - vt * lt, sy2 + vt * yt * 0.5 + qt * lt);
            let (hx, uy) = (cx + qt * yt, sy2 + vt * yt + y_grav * yt * 0.25);
            strays.move_to(cx, sy2);
            strays.quad_to(rt, dl, hx, uy);
            let sh = shade_at(j, z, qt, vt, 0.3);
            if sh.back > 0.08 {
                let path = &mut stray_backs[g0(sh.back)];
                path.move_to(cx, sy2);
                path.quad_to(rt, dl, hx, uy);
            }
        }
    }
    // Tufts along the edge (`ce`), with their light and back light.
    let mut tufts = Path::default();
    let mut tuft_tones: Vec<Path> = (0..3).map(|_| Path::default()).collect();
    let mut tuft_backs: Vec<Path> = (0..TO).map(|_| Path::default()).collect();
    if !edge_cells.is_empty() {
        let area = edge_cells.len() as f64 * ls * ls;
        let hh = area / 3.8;
        let k = (hh / (0.45 + 0.3 * t_len) * (0.3 + 0.8 * z_fuzz) * e_den.sqrt() * (1.0 + 0.6 * ks))
            .round() as usize;
        let (mut placed, mut tries) = (0, 0);
        while placed < k && tries < 6 * k {
            tries += 1;
            let zi = edge_cells[(rng.next() * edge_cells.len() as f64) as usize];
            let st = ((zi % l) as f64 + rng.next()) * ls - MARGIN;
            let jy = ((zi / l) as f64 + rng.next()) * ls - MARGIN;
            let (xt, mt, ut, it) = (rng.next(), rng.next(), rng.next(), rng.next());
            let qd = u(st, jy);
            if !(-0.5..=1.6).contains(&qd) {
                continue;
            }
            let rt = qd + xo(&dn, st, jy);
            if !(0.0..=0.9).contains(&rt) || en(&dn, st, jy) < -0.4 + 0.8 * it {
                continue;
            }
            placed += 1;
            let (gt3, qt3) = at(st, jy);
            let (vt3, it3) = dt(st, jy);
            let m = (xt - 0.5) * 0.8 * (0.5 + r_curl);
            let (s, co) = m.sin_cos();
            let (mut sx3, mut ly3) = (0.75 * vt3 + 0.25 * gt3, 0.75 * it3 + 0.25 * qt3);
            let (mut rx3, mut dy3) = (
                0.55 * gt3 + 0.45 * vt3,
                0.55 * qt3 + 0.45 * it3 + 0.35 * y_grav,
            );
            let ht3 = sx3.hypot(ly3);
            let ht3 = if ht3 == 0.0 { 1.0 } else { ht3 };
            let ut3 = rx3.hypot(dy3);
            let ut3 = if ut3 == 0.0 { 1.0 } else { ut3 };
            (sx3, ly3) = ((sx3 * co - ly3 * s) / ht3, (sx3 * s + ly3 * co) / ht3);
            (rx3, dy3) = ((rx3 * co - dy3 * s) / ut3, (rx3 * s + dy3 * co) / ut3);
            let xt3 = 1.0 + 0.5 * y_grav * it3.max(0.0) - 0.35 * y_grav * (-it3).max(0.0);
            let kt3 = (0.5 + 1.1 * mt * mt) * h * t_len * (0.5 + z_fuzz) * xt3;
            let bt3 = (0.3 + 0.35 * ut) * h * t_len.min(1.5);
            let (cn, kn) = ((st + MARGIN) * h, (jy + MARGIN) * h);
            let (rn3, go3) = (cn + sx3 * kt3 * 0.5, kn + ly3 * kt3 * 0.5);
            let (bo3, eo3) = (
                cn + (sx3 * 0.4 + rx3 * 0.6) * kt3,
                kn + (ly3 * 0.4 + dy3 * 0.6) * kt3,
            );
            let (hn3, wn3) = (-ly3, sx3);
            let sh = shade_at(st, jy, rx3, dy3, 0.4);
            let back_path = if sh.back > 0.08 {
                Some(g0(sh.back))
            } else {
                None
            };
            let tone = ((sh.lit * 3.0) as usize).min(2);
            let count = 4 + (rng.next() * 5.0) as usize;
            for _ in 0..count {
                let ln = rng.next() - 0.5;
                let hn = 0.7 + 0.3 * rng.next();
                let hs = (rng.next() - 0.5) * 0.35;
                let (oo, po) = (cn + hn3 * ln * bt3, kn + wn3 * ln * bt3);
                let (n1, ho) = (rn3 + hn3 * ln * bt3 * 0.6, go3 + wn3 * ln * bt3 * 0.6);
                let co2 = oo + (bo3 + hn3 * (ln * 0.25 + hs) * bt3 - oo) * hn;
                let wo = po + (eo3 + wn3 * (ln * 0.25 + hs) * bt3 - po) * hn;
                tufts.move_to(oo, po);
                tufts.quad_to(n1, ho, co2, wo);
                let (yo, qo) = (
                    0.25 * oo + 0.5 * n1 + 0.25 * co2,
                    0.25 * po + 0.5 * ho + 0.25 * wo,
                );
                tuft_tones[tone].move_to(yo, qo);
                tuft_tones[tone].quad_to(0.5 * (n1 + co2), 0.5 * (ho + wo), co2, wo);
                if let Some(b) = back_path {
                    tuft_backs[b].move_to(yo, qo);
                    tuft_backs[b].quad_to(0.5 * (n1 + co2), 0.5 * (ho + wo), co2, wo);
                }
            }
        }
    }
    // The edge hairs on the tints: the canvases are offset by the pad (`setTransform(1,0,0,1,vo*h,vo*h)`).
    let pad = FUR_PAD * h;
    let shifted = |path: &Path| -> Path {
        let mut out = Path::default();
        out.segments = path
            .segments
            .iter()
            .map(|s| {
                [
                    s[0] + pad as f32,
                    s[1] + pad as f32,
                    s[2] + pad as f32,
                    s[3] + pad as f32,
                ]
            })
            .collect();
        out
    };
    let tuft_w = (0.11 * h).max(0.4);
    for (hi, path) in tuft_tones.iter().enumerate() {
        let p2 = shifted(path);
        dark.stroke(&p2, tuft_w, 0.6, Blend::Out, &mut cover);
        light.stroke(
            &p2,
            tuft_w,
            0.08 + 0.11 * hi as f64,
            Blend::Over,
            &mut cover,
        );
    }
    for (hi, path) in tuft_backs.iter().enumerate() {
        back.stroke(
            &shifted(path),
            tuft_w,
            (hi as f64 + 0.5) / TO as f64,
            Blend::Over,
            &mut cover,
        );
    }
    let stray_w = (0.08 * h).max(0.35);
    let strays_on_tints = shifted(&strays);
    light.stroke(
        &strays_on_tints,
        stray_w,
        0.5 * ((140.0 - JO) / (255.0 - JO)),
        Blend::Over,
        &mut cover,
    );
    for (hi, path) in stray_backs.iter().enumerate() {
        back.stroke(
            &shifted(path),
            stray_w,
            (hi as f64 + 0.5) / TO as f64,
            Blend::Over,
            &mut cover,
        );
    }
    dark.stroke(&strays_on_tints, stray_w, 0.7, Blend::Out, &mut cover);

    // The mask, its frayed edge and haze, over the body box.
    let b0 = 0.5 + 1.2 * z_fuzz;
    let nr = b0 + an_amp;
    let ur = E1 * (1.0 - 0.6 * ks);
    let qr = A1 * (1.0 + 1.2 * ks);
    let js = (R1 * t_len * h).round().max(1.0) as i64;
    let a0 = (js + 1) as f64;
    let jr = ko * (1.0 + (js * (2 * js + 1)) as f64 / (3.0 * a0)).sqrt() / a0;
    let ne = (FUR_PAD * h).round();
    let mut mask = Alpha::new(o);
    let mut haze = vec![0.0_f32; o * o];
    for zrow in 0..o {
        let st = (zrow as f64 + 0.5) / h - MARGIN;
        for jcol in 0..o {
            let xt = (jcol as f64 + 0.5) / h - MARGIN;
            let mi = zrow * o + jcol;
            let ut = u(xt, st);
            if ut >= an_amp + IE {
                mask.a[mi] = 1.0;
                continue;
            }
            let it = if ut <= -nr { ut } else { ut + xo(&dn, xt, st) };
            if it >= 0.0 {
                mask.a[mi] = 1.0;
                continue;
            }
            let qv = (-it / (2.0 * b0)).min(1.0);
            let rt = bn(&sn, xt, st) * q[0] + bn(&rn, xt, st) * q[1];
            haze[mi] =
                ((255.0 * C1 * qv * qv * (3.0 - 2.0 * qv) * (0.45 + 0.55 * smooth(-0.3, 0.6, rt)))
                    .round()
                    / 255.0) as f32;
            if it <= -b0 {
                continue;
            }
            let gt3 = 1.0 + it / b0;
            let qt3 = gt3 * gt3 * (3.0 - 2.0 * gt3);
            let (vt, itd) = qn_dir(xt, st);
            let mut sum = 0.0;
            for ci in -js..=js {
                let sx3 = (jcol as f64 + ne + vt * ci as f64).round();
                let ly3 = (zrow as f64 + ne + itd * ci as f64).round();
                let g = if sx3 < 0.0 || ly3 < 0.0 || sx3 >= f as f64 || ly3 >= f as f64 {
                    QO
                } else {
                    f64::from(ds[ly3 as usize * f + sx3 as usize])
                };
                sum += g * (1.0 - (ci as f64).abs() / a0);
            }
            let yt = (sum / a0 - QO) / jr;
            mask.a[mi] = ((255.0 * (qt3 * (ur + qr * yt)).clamp(0.0, 1.0)).round() / 255.0) as f32;
        }
    }
    mask.stroke(&strays, stray_w, 0.45, Blend::Over, &mut cover);
    mask.stroke(&tufts, tuft_w, 0.8, Blend::Over, &mut cover);

    Fur {
        size: o,
        mask: mask.a,
        haze,
        dark,
        light,
        back,
        back_soft,
    }
}
