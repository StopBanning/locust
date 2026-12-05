//! Score soft breaks for a plain paragraph, the CSS text-wrap: pretty strategy. Unlike
//! balance, this leaves a healthy last line alone and does not score its unused space.
use super::{Ink, Layout};
use parley::BreakReason;

const WINDOW: usize = 4;
const MIN_CANDIDATES_WITH_SENTINELS: usize = 5;
const ORPHAN_PENALTY: f32 = 10_000.0;
const END_PENALTY_MULTIPLIER: f32 = 4.0;

#[derive(Clone, Copy)]
struct Point {
    byte: usize,
    at: f32,
    with_trailing_space: f32,
}

#[derive(Clone, Copy)]
struct Score {
    cost: f32,
    previous: usize,
}

/// Reuses the shaping and the line breaker's own Unicode boundaries. No characters (including
/// whitespace) are added, removed or scaled, so hit testing still indexes the authored text.
pub(super) fn apply(layout: &mut Layout<Ink>, text: &str, width: f32, scale: f32, font_size: f32) {
    if layout.len() <= 1 || !width.is_finite() || width <= 0.0 {
        return;
    }
    // With zero available width, Parley's normal overflow-wrap yields one unbreakable fragment
    // at a time. Its hanging measurement gives both ends of each possibility for the score.
    let mut fragments = None;
    let mut ends = Vec::with_capacity(layout.len());
    let mut changed = false;
    let mut start = 0;
    for (i, last) in layout.lines().enumerate() {
        if i + 1 != layout.len() && last.break_reason() != BreakReason::Explicit {
            continue;
        }
        let tail = start.max((i + 1).saturating_sub(WINDOW));
        ends.extend(layout.lines().skip(start).take(tail - start).map(|l| l.text_range().end));
        let width_at_end = last.metrics().advance - last.metrics().hanging_advance;
        let choice = if tail < i && width_at_end < width / 3.0 {
            let first_byte = layout.get(tail).unwrap().text_range().start;
            let last_byte = last.text_range().end;
            let points = fragments.get_or_insert_with(|| possibilities(layout));
            let first = points.partition_point(|p| p.byte < first_byte);
            let limit = points.partition_point(|p| p.byte <= last_byte);
            let candidates = &points[first..limit];
            let last_start = last.text_range().start;
            // A short line that already has more than one break opportunity is not an orphan.
            if candidates.len() >= MIN_CANDIDATES_WITH_SENTINELS
                && candidates[0].byte == first_byte
                && candidates.last().unwrap().byte == last_byte
                && !candidates.iter().any(|p| (last_start + 1..last_byte).contains(&p.byte))
            {
                score(candidates, width / scale, scale, font_size, i + 1 - tail)
            } else {
                None
            }
        } else {
            None
        };
        if let Some(chosen) = choice {
            ends.extend(chosen);
            changed = true;
        } else {
            ends.extend(layout.lines().skip(tail).take(i + 1 - tail).map(|l| l.text_range().end));
        }
        start = i + 1;
    }
    if !changed {
        return;
    }
    let mut trial = layout.clone();
    {
        let mut state = trial.break_lines();
        state.state_mut().set_layout_max_advance(width);
        let mut start = 0;
        for &end in &ends {
            let Some(segment) = text.get(start..end) else { return };
            if segment.is_empty() || state.break_next_with_length(segment.chars().count() as u32).is_none() {
                return;
            }
            start = end;
        }
        state.finish();
    }
    // Parley can gather multiple characters in one glyph atom. If an opportunity cannot be
    // reapplied without splitting an atom, retain the normal breaker's complete layout.
    if trial.len() == ends.len() && trial.lines().zip(ends).all(|(line, end)| line.text_range().end == end) {
        *layout = trial;
    }
}

fn possibilities(layout: &Layout<Ink>) -> Vec<Point> {
    let mut scan = layout.clone();
    scan.break_all_lines(Some(0.0));
    let mut out = vec![Point { byte: 0, at: 0.0, with_trailing_space: 0.0 }];
    let mut total = 0.0;
    for line in scan.lines() {
        let byte = line.text_range().end;
        if out.last().is_some_and(|p| p.byte >= byte) {
            continue;
        }
        let m = line.metrics();
        total += m.advance;
        out.push(Point { byte, at: total - m.hanging_advance, with_trailing_space: total });
    }
    out
}

fn score(points: &[Point], width: f32, scale: f32, font_size: f32, lines: usize) -> Option<Vec<usize>> {
    let last = points.len() - 1;
    let orphan = last - 1;
    let line_cost = width * font_size * 4.0;
    let mut scores = vec![Score { cost: f32::INFINITY, previous: 0 }; points.len()];
    scores[0].cost = 0.0;
    for end in 1..=last {
        // Iterate backward: narrower lengths come first, and equal scores prefer the later break.
        let mut best = Score { cost: f32::INFINITY, previous: 0 };
        for begin in (0..end).rev() {
            let slack = width - (points[end].at - points[begin].with_trailing_space) / scale;
            if slack < -1.0 / 64.0 {
                break;
            }
            let cost = scores[begin].cost + if end == last {
                if begin == orphan { ORPHAN_PENALTY * END_PENALTY_MULTIPLIER } else { 0.0 }
            } else {
                slack.max(0.0).powi(2)
            };
            if cost < best.cost {
                best = Score { cost, previous: begin };
            }
        }
        scores[end] = Score {
            cost: best.cost + line_cost + if end == orphan { ORPHAN_PENALTY } else { 0.0 },
            previous: best.previous,
        };
    }
    if !scores[last].cost.is_finite() {
        return None;
    }
    let mut ends = Vec::with_capacity(lines);
    let mut i = last;
    while i != 0 {
        ends.push(points[i].byte);
        i = scores[i].previous;
    }
    if ends.len() != lines {
        return None; // Chromium keeps the greedy line count in this strategy.
    }
    ends.reverse();
    Some(ends)
}
