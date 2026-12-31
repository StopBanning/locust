//! Radar charts (`radar-beta`), as Mermaid 11.17.2 reads and draws them (`@mermaid-js/parser`'s
//! radar grammar, `diagrams/radar/db.ts`, `renderer.ts`, `styles.ts`; MIT, Knut Sveidqvist and
//! Mermaid's contributors): axes from twelve o'clock clockwise, `ticks` rings (circles, or
//! polygons under `graticule polygon`), one closed curve per `curve` from `min` at the centre to
//! `max` (or the largest value) at the rim, and a legend at the top right.
//!
//! Statements: `axis id["Label"], …`, `curve id["Label"]{ 1, 2, … }` or `{ axisId: 1, … }` (the
//! braces may span lines), and the options `showLegend true|false`, `ticks n` (at most 32),
//! `max n`, `min n` and `graticule circle|polygon`, several to a line with commas.

use rune::{Align, TextStyle};

use super::canvas::{Canvas, Measured, Scene, arc, measure, rounded_rect};
use super::chart::{hue, small, solid};
use super::lex::{T, Toks, tokens};
use super::{DiagramStyle, MAX_ITEMS, Rejected};

#[derive(Debug)]
pub(crate) struct Radar {
    pub title: Option<String>,
    /// `(id, label)`.
    pub axes: Vec<(String, String)>,
    /// `(label, one value per axis)`; a curve with another count is listed but not drawn.
    pub curves: Vec<(String, Vec<f64>)>,
    pub show_legend: bool,
    pub ticks: usize,
    pub max: Option<f64>,
    pub min: f64,
    pub polygon: bool,
}

/// db.ts MAX_TICKS.
const MAX_TICKS: usize = 32;

enum Entries {
    Plain(Vec<f64>),
    /// `(axis id, value)`, put in axis order once every axis is known.
    ByAxis(Vec<(String, f64)>),
}

fn label(t: &mut Toks) -> Option<Option<String>> {
    if !t.eat('[') {
        return Some(None);
    }
    let Some(T::Str(s)) = t.next() else { return None };
    t.eat(']').then(|| Some(s.clone()))
}

fn entries(t: &mut Toks) -> Option<Entries> {
    let mut plain = Vec::new();
    let mut by_axis = Vec::new();
    loop {
        t.skip_eols();
        match t.next()? {
            T::Num(v) => plain.push(*v),
            T::Word(axis) => {
                t.eat(':');
                let T::Num(v) = t.next()? else { return None };
                by_axis.push((axis.to_string(), *v));
            }
            _ => return None,
        }
        if plain.len() + by_axis.len() > MAX_ITEMS {
            return None;
        }
        t.skip_eols();
        if t.eat('}') {
            break;
        }
        if !t.eat(',') {
            return None;
        }
    }
    match (plain.is_empty(), by_axis.is_empty()) {
        (false, true) => Some(Entries::Plain(plain)),
        (true, false) => Some(Entries::ByAxis(by_axis)),
        _ => None,
    }
}

pub(crate) fn parse<'a>(header: &'a str, body: &[&'a str], rejected: &mut Option<Rejected<'a>>) -> Option<Radar> {
    // The grammar takes `radar-beta`, `radar-beta:` or `radar-beta :`, then statements.
    let rest = header.trim_start_matches("radar-beta").trim_start();
    let rest = rest.strip_prefix(':').unwrap_or(rest);
    let lines: Vec<&'a str> = std::iter::once(rest).chain(body.iter().copied()).collect();
    let toks = tokens(&lines);
    let mut t = Toks { t: &toks, i: 0 };
    let mut r = Radar { title: None, axes: Vec::new(), curves: Vec::new(), show_legend: true, ticks: 5, max: None, min: 0.0, polygon: false };
    let mut pending: Vec<(String, Entries)> = Vec::new();
    loop {
        t.skip_eols();
        let start = t.i;
        let line = t.line();
        let Some(tok) = t.next() else { break };
        let read = (r.axes.len(), pending.len());
        let ok = match tok {
            T::Title(s) => {
                r.title = Some(s.to_string()).filter(|s| !s.is_empty());
                Some(())
            }
            T::Word("axis") => (|| {
                loop {
                    let id = t.word()?;
                    let l = label(&mut t)?;
                    r.axes.push((id.to_string(), l.unwrap_or_else(|| id.to_string())));
                    if !t.eat(',') {
                        return Some(());
                    }
                }
            })(),
            T::Word("curve") => (|| {
                loop {
                    let id = t.word()?;
                    let l = label(&mut t)?;
                    if !t.eat('{') {
                        return None;
                    }
                    pending.push((l.unwrap_or_else(|| id.to_string()), entries(&mut t)?));
                    if !t.eat(',') {
                        return Some(());
                    }
                }
            })(),
            T::Word(w @ ("showLegend" | "ticks" | "max" | "min" | "graticule")) => {
                let mut name = *w;
                (|| loop {
                    match (name, t.next()?) {
                        ("showLegend", T::Word(b @ ("true" | "false"))) => r.show_legend = *b == "true",
                        ("ticks", T::Num(n)) if n.fract() == 0.0 => r.ticks = (*n as usize).min(MAX_TICKS),
                        ("max", T::Num(n)) => r.max = Some(*n),
                        ("min", T::Num(n)) => r.min = *n,
                        ("graticule", T::Word(g @ ("circle" | "polygon"))) => r.polygon = *g == "polygon",
                        _ => return None,
                    }
                    if !t.eat(',') {
                        return Some(());
                    }
                    name = t.word()?;
                })()
            }
            _ => None,
        };
        // A statement ends at the end of its line (a curve's braces may run over several).
        let ended = ok.is_some() && matches!(t.peek(), None | Some(T::Eol));
        if r.axes.len() > MAX_ITEMS || pending.len() > MAX_ITEMS {
            *rejected = Some(Rejected::Limit(lines[line]));
            return None;
        }
        if !ended {
            *rejected = Some(Rejected::Statement(lines[line]));
            // What it had read before it went wrong goes with it.
            r.axes.truncate(read.0);
            pending.truncate(read.1);
            t.i = start;
            t.skip_line();
        }
    }
    for (label, e) in pending {
        let values = match e {
            Entries::Plain(v) => v,
            // db.ts computeCurveEntries: values in axis order, and every axis must have one.
            Entries::ByAxis(v) => {
                let mut out = Vec::with_capacity(r.axes.len());
                for (id, _) in &r.axes {
                    out.push(v.iter().find(|(a, _)| a == id)?.1);
                }
                out
            }
        };
        r.curves.push((label, values));
    }
    (!r.axes.is_empty()).then_some(r)
}

/// Mermaid's 300 at a 600-point chart, halved to sit in a reply.
const R: f32 = 150.0;
/// renderer.ts closedRoundCurve's default `curveTension`.
const TENSION: f32 = 0.17;

/// renderer.ts relativeRadius: clipped to `[min, max]`.
fn relative(v: f64, min: f64, max: f64) -> f32 {
    if !(max > min) {
        return 0.0;
    }
    // Halved, so that two very large ends do not add up to infinity.
    let share = (v.clamp(min, max) / 2.0 - min / 2.0) / (max / 2.0 - min / 2.0);
    (R as f64 * share) as f32
}

/// renderer.ts closedRoundCurve: a cubic from each point to the next, its handles a tension's
/// share of the neighbours' span.
fn round_curve(p: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let n = p.len();
    let mut out = vec![p[0]];
    for i in 0..n {
        let (p0, p1, p2, p3) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n], p[(i + 2) % n]);
        let c1 = [p1[0] + (p2[0] - p0[0]) * TENSION, p1[1] + (p2[1] - p0[1]) * TENSION];
        let c2 = [p2[0] - (p3[0] - p1[0]) * TENSION, p2[1] - (p3[1] - p1[1]) * TENSION];
        for s in 1..=12 {
            let t = s as f32 / 12.0;
            let u = 1.0 - t;
            let (b0, b1, b2, b3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            out.push([b0 * p1[0] + b1 * c1[0] + b2 * c2[0] + b3 * p2[0], b0 * p1[1] + b1 * c1[1] + b2 * c2[1] + b3 * p2[1]]);
        }
    }
    out.pop();
    out
}

fn angle(i: usize, n: usize) -> f32 {
    2.0 * std::f32::consts::PI * i as f32 / n as f32 - std::f32::consts::FRAC_PI_2
}

pub(crate) fn draw(r: &Radar, paint: &DiagramStyle) -> Option<Scene> {
    let n = r.axes.len();
    let mut c = Canvas::default();
    let grid_fill = paint.text.alpha(0.03);
    let grid_line = paint.surface_border;
    // The rings, innermost last so each is seen through the next.
    for k in (0..r.ticks).rev() {
        let rr = R * (k + 1) as f32 / r.ticks as f32;
        let ring = if r.polygon { (0..n).map(|j| [rr * angle(j, n).cos(), rr * angle(j, n).sin()]).collect() } else { arc([0.0, 0.0], rr, rr, 0.0, 360.0, 96) };
        c.fill(ring.clone(), grid_fill);
        c.stroke(ring, true, 1.0, grid_line);
    }
    let font = TextStyle { size: paint.font.size - 1.0, line_height: paint.font.line_height - 2.0, ..paint.font };
    for (i, (_, l)) in r.axes.iter().enumerate() {
        let (cos, sin) = (angle(i, n).cos(), angle(i, n).sin());
        c.stroke(vec![[0.0, 0.0], [R * cos, R * sin]], false, 1.5, paint.line);
        // Anchored by where it sits, so it reads away from the centre (axisLabelFactor 1.05, 4 points out).
        let m = measure(l, font);
        let at = [(R * 1.05 + 4.0) * cos, (R * 1.05 + 4.0) * sin];
        let x = if cos > 0.01 { at[0] } else if cos < -0.01 { at[0] - m.size[0] } else { at[0] - m.size[0] / 2.0 };
        let y = if sin > 0.01 { at[1] } else if sin < -0.01 { at[1] - m.size[1] } else { at[1] - m.size[1] / 2.0 };
        c.label_at(&m, [x, y], font, paint.muted, Align::Start);
    }
    let max = r.max.unwrap_or_else(|| r.curves.iter().flat_map(|c| c.1.iter().copied()).fold(f64::NEG_INFINITY, f64::max));
    for (i, (_, values)) in r.curves.iter().enumerate() {
        if values.len() != n {
            continue;
        }
        let pts: Vec<[f32; 2]> = values.iter().enumerate().map(|(j, &v)| {
            let d = relative(v, r.min, max);
            [d * angle(j, n).cos(), d * angle(j, n).sin()]
        }).collect();
        let outline = if r.polygon { pts } else { round_curve(&pts) };
        let col = solid(paint, hue(i));
        c.fill(outline.clone(), col.alpha(0.5));
        c.stroke(outline, true, 2.0, col);
    }
    if r.show_legend {
        let font = small(paint);
        // renderer.ts drawLegend: three quarters of the way to the top right corner, 20 points a row.
        let [x, y] = [(R + R / 6.0) * 0.75, -(R + R / 6.0) * 0.75];
        let row = font.line_height.max(12.0) + 4.0;
        for (i, (l, _)) in r.curves.iter().enumerate() {
            let top = y + i as f32 * row;
            let col = solid(paint, hue(i));
            let b = rounded_rect(x, top, x + 12.0, top + 12.0, 0.0);
            c.fill(b.clone(), col.alpha(0.5));
            c.stroke(b, true, 1.0, col);
            let m: Measured = measure(l, font);
            c.label_at(&m, [x + 16.0, top + 6.0 - m.size[1] / 2.0], font, paint.text, Align::Start);
        }
    }
    c.finish_fit(paint)
}

#[cfg(test)]
#[path = "radar_tests.rs"]
mod tests;
