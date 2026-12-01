//! The few 2D-canvas operations bot-avatars' lighting needs, on single-channel coverage buffers.
//!
//! Every canvas the library's fur draws on holds one colour (black or white) and varies only in alpha, so a canvas
//! here is a square of `f32` alphas. A stroke is the union of its segments' coverage, composited once at the
//! stroke's alpha, as a canvas `stroke(path)` does: crossing hairs of one stroke do not darken twice.
//!
//! Ported for `bot_material` and `bot_fur`; see `bot_material.rs` for bot-avatars' MIT notice.

/// A square canvas of straight alphas, 0 to 1, rows top first.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Alpha {
    pub side: usize,
    pub a: Vec<f32>,
}

/// How a stroke lands on what is there: `source-over` adds, `destination-out` removes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Blend {
    Over,
    Out,
}

/// The pieces of a `Path2D`: straight segments, as `moveTo`/`lineTo` and flattened curves make them.
#[derive(Clone, Debug, Default)]
pub(crate) struct Path {
    pub segments: Vec<[f32; 4]>,
    pen: Option<[f32; 2]>,
}

impl Path {
    pub fn move_to(&mut self, x: f64, y: f64) {
        self.pen = Some([x as f32, y as f32]);
    }

    pub fn line_to(&mut self, x: f64, y: f64) {
        let to = [x as f32, y as f32];
        if let Some(from) = self.pen {
            self.segments.push([from[0], from[1], to[0], to[1]]);
        }
        self.pen = Some(to);
    }

    /// A quadratic Bézier from the pen, flattened into a few lines (hairs are a pixel or two long).
    pub fn quad_to(&mut self, cx: f64, cy: f64, x: f64, y: f64) {
        let Some([px, py]) = self.pen else {
            self.move_to(x, y);
            return;
        };
        let (px, py) = (f64::from(px), f64::from(py));
        let reach = (cx - px).hypot(cy - py) + (x - cx).hypot(y - cy);
        let steps = (reach / 1.5).ceil().clamp(2.0, 8.0) as usize;
        for i in 1..=steps {
            let t = i as f64 / steps as f64;
            let u = 1.0 - t;
            self.line_to(
                u * u * px + 2.0 * u * t * cx + t * t * x,
                u * u * py + 2.0 * u * t * cy + t * t * y,
            );
        }
    }

    pub fn is_empty(&self) -> bool {
        self.segments.is_empty()
    }
}

impl Alpha {
    pub fn new(side: usize) -> Alpha {
        Alpha {
            side,
            a: vec![0.0; side * side],
        }
    }

    /// Strokes `path` `width` pixels wide with round caps and joins, at `alpha`, landing as `blend` says.
    pub fn stroke(
        &mut self,
        path: &Path,
        width: f64,
        alpha: f64,
        blend: Blend,
        cover: &mut Vec<f32>,
    ) {
        if path.is_empty() || alpha <= 0.0 || width <= 0.0 {
            return;
        }
        let side = self.side;
        cover.clear();
        cover.resize(side * side, 0.0);
        let half = (width * 0.5) as f32;
        let reach = half + 1.0;
        for &[x0, y0, x1, y1] in &path.segments {
            let left = (x0.min(x1) - reach).floor().max(0.0) as usize;
            let top = (y0.min(y1) - reach).floor().max(0.0) as usize;
            let right = ((x0.max(x1) + reach).ceil().max(0.0) as usize).min(side);
            let bottom = ((y0.max(y1) + reach).ceil().max(0.0) as usize).min(side);
            let (dx, dy) = (x1 - x0, y1 - y0);
            let length_sq = dx * dx + dy * dy;
            for y in top..bottom {
                let py = y as f32 + 0.5;
                for x in left..right {
                    let px = x as f32 + 0.5;
                    let t = if length_sq > 1e-12 {
                        (((px - x0) * dx + (py - y0) * dy) / length_sq).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let d = (px - (x0 + t * dx)).hypot(py - (y0 + t * dy));
                    // How much of a pixel the band [d - half, d + half] covers: right for hairs thinner than a pixel too.
                    let c = ((d + half).min(0.5) - (d - half).max(-0.5)).max(0.0);
                    let at = y * side + x;
                    if c > cover[at] {
                        cover[at] = c;
                    }
                }
            }
        }
        let alpha = alpha as f32;
        for (dst, &c) in self.a.iter_mut().zip(cover.iter()) {
            if c > 0.0 {
                let s = (c * alpha).min(1.0);
                *dst = match blend {
                    Blend::Over => s + *dst * (1.0 - s),
                    Blend::Out => *dst * (1.0 - s),
                };
            }
        }
    }

    /// Bilinear sample at canvas pixel coordinates (centres at +0.5); transparent outside.
    pub fn sample(&self, x: f32, y: f32) -> f32 {
        sample_plane(&self.a, self.side, x, y)
    }
}

/// Bilinear sample of one square plane at pixel coordinates (centres at +0.5); 0 outside.
pub(crate) fn sample_plane(plane: &[f32], side: usize, x: f32, y: f32) -> f32 {
    let fx = x - 0.5;
    let fy = y - 0.5;
    let x0 = fx.floor();
    let y0 = fy.floor();
    let tx = fx - x0;
    let ty = fy - y0;
    let at = |xi: f32, yi: f32| -> f32 {
        if xi < 0.0 || yi < 0.0 || xi >= side as f32 || yi >= side as f32 {
            0.0
        } else {
            plane[yi as usize * side + xi as usize]
        }
    };
    let top = at(x0, y0) * (1.0 - tx) + at(x0 + 1.0, y0) * tx;
    let bottom = at(x0, y0 + 1.0) * (1.0 - tx) + at(x0 + 1.0, y0 + 1.0) * tx;
    top * (1.0 - ty) + bottom * ty
}

/// The coverage of polygons filled with the non-zero rule, as `fill(path)` makes it, in a `side`-pixel square where
/// `to_px` places each point. Sampled 4 x 4 in every pixel.
pub(crate) fn fill_coverage(
    polys: &[Vec<[f64; 2]>],
    side: usize,
    to_px: impl Fn([f64; 2]) -> [f64; 2],
) -> Vec<f32> {
    const SUB: usize = 4;
    let edges: Vec<[f64; 4]> = polys
        .iter()
        .filter(|p| p.len() >= 3)
        .flat_map(|p| {
            let pts: Vec<[f64; 2]> = p.iter().map(|&q| to_px(q)).collect();
            (0..pts.len())
                .map(move |i| {
                    let a = pts[i];
                    let b = pts[(i + 1) % pts.len()];
                    [a[0], a[1], b[0], b[1]]
                })
                .collect::<Vec<_>>()
        })
        .collect();
    let mut out = vec![0.0_f32; side * side];
    let mut crossings: Vec<(f64, i32)> = Vec::new();
    let mut row = vec![0u16; side];
    for y in 0..side {
        row.iter_mut().for_each(|v| *v = 0);
        for sy in 0..SUB {
            let py = y as f64 + (sy as f64 + 0.5) / SUB as f64;
            crossings.clear();
            for &[x0, y0, x1, y1] in &edges {
                if (y0 <= py) != (y1 <= py) {
                    let x = x0 + (py - y0) / (y1 - y0) * (x1 - x0);
                    crossings.push((x, if y1 > y0 { 1 } else { -1 }));
                }
            }
            crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut winding = 0;
            for pair in 0..crossings.len() {
                let (x, dir) = crossings[pair];
                let was = winding;
                winding += dir;
                if was == 0 && winding != 0 {
                    // Entering: count sub-samples until the winding returns to zero.
                    let mut w = winding;
                    let mut end = x;
                    for &(nx, nd) in &crossings[pair + 1..] {
                        w += nd;
                        end = nx;
                        if w == 0 {
                            break;
                        }
                    }
                    for sx in 0..side * SUB {
                        let px = (sx as f64 + 0.5) / SUB as f64;
                        if px >= x && px < end {
                            row[sx / SUB] += 1;
                        }
                    }
                }
            }
        }
        for (x, &n) in row.iter().enumerate() {
            out[y * side + x] = f32::from(n) / (SUB * SUB) as f32;
        }
    }
    out
}
