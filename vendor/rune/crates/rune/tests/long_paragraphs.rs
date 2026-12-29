//! One long paragraph with many spans costs in proportion to its length: the span and ring lookups
//! of text layout and paint take about four times the steps for four times the spans, not sixteen.
//! The steps are counted (`rune::text::span_lookup_steps`), never timed.
use rune::text::{Span, TextSystem, flatten_spans, span_lookup_steps};
use rune::{Color, TextStyle};

const INTER: &[u8] = include_bytes!("../assets/Inter-Regular.ttf");
const PLEX: &[u8] = include_bytes!("../../../themes/opencode/assets/fonts/IBMPlexMono-Regular.ttf");

fn steps(f: impl FnOnce()) -> u64 {
    let before = span_lookup_steps();
    f();
    span_lookup_steps() - before
}

/// Steps for `4n` against steps for `n`: about 4 when linear, about 16 when quadratic.
fn growth(n: usize, mut run: impl FnMut(usize)) -> f64 {
    run(n / 2); // warm caches out of the count
    let small = steps(|| run(n));
    let big = steps(|| run(4 * n));
    assert!(small > 0, "nothing counted for {n}");
    eprintln!("{n}: {small} steps, {}: {big} steps", 4 * n);
    big as f64 / small as f64
}

fn ink(i: usize) -> Color {
    Color { r: ((i * 37) % 255) as f32 / 255.0, g: ((i * 91) % 255) as f32 / 255.0, b: 0.5, a: 1.0 }
}

/// Spans `i..2n - i`, each inside the one before: every one of them covers the middle at once.
fn nested(n: usize) -> Vec<Span> {
    (0..n)
        .map(|i| {
            let s = Span::new(i, 2 * n - i);
            match i % 4 {
                0 => s.color(ink(i)),
                1 => s.weight(500.0 + (i % 3) as f32 * 100.0),
                2 => s.bg(ink(i), 2.0),
                _ => s.underline(ink(i)),
            }
        })
        .collect()
}

/// A link underline over a whole paragraph of inline code and bold words.
fn underlined_words(n: usize) -> Vec<Span> {
    let mut spans: Vec<Span> = (0..n).map(|i| if i % 2 == 0 { Span::new(4 * i, 4 * i + 3).mono() } else { Span::new(4 * i, 4 * i + 3).bold() }).collect();
    spans.push(Span::new(0, 4 * n).underline(ink(1)));
    spans
}

#[test]
fn flattening_many_overlapping_spans_grows_with_their_number_not_its_square() {
    for (name, make) in [("nested", nested as fn(usize) -> Vec<Span>), ("underlined words", underlined_words)] {
        let g = growth(200, |n| {
            let out = flatten_spans(&make(n));
            assert!(!out.is_empty());
        });
        assert!(g < 8.0, "{name}: four times the spans took {g:.1} times the steps");
    }
}

/// The sweep `flatten_spans` did before it kept its covering spans in heaps: each elementary
/// interval folds every span over it, later ones winning.
fn flatten_by_folding(spans: &[Span]) -> Vec<Span> {
    if spans.len() <= 1 || spans.windows(2).all(|w| w[0].start < w[0].end && w[0].end <= w[1].start) {
        return spans.iter().filter(|s| s.start < s.end).cloned().collect();
    }
    let mut bounds: Vec<u32> = spans.iter().filter(|s| s.start < s.end).flat_map(|s| [s.start, s.end]).collect();
    bounds.sort_unstable();
    bounds.dedup();
    let mut out: Vec<Span> = Vec::new();
    for w in bounds.windows(2) {
        let (a, b) = (w[0], w[1]);
        let mut merged: Option<Span> = None;
        for s in spans.iter().filter(|s| s.start < s.end && s.start <= a && s.end > a) {
            let m = merged.get_or_insert_with(|| Span::new(a as usize, b as usize));
            if s.weight.is_some() { m.weight = s.weight; }
            m.mono |= s.mono;
            if s.size.is_some() { m.size = s.size; }
            if s.color.is_some() { m.color = s.color; }
            if s.bg.is_some() {
                m.bg = s.bg;
                m.bg_pad = s.bg_pad;
                m.bg_font_box_pad = s.bg_font_box_pad;
                m.bg_inline_radius = s.bg_inline_radius;
            }
            if s.underline.is_some() { m.underline = s.underline; }
            m.italic |= s.italic;
        }
        if let Some(m) = merged.as_mut().filter(|m| m.mono) { m.italic = false; }
        if let Some(m) = merged {
            match out.last_mut() {
                Some(last) if last.end == m.start && Span { start: m.start, end: m.end, ..last.clone() } == m => last.end = m.end,
                _ => out.push(m),
            }
        }
    }
    out
}

/// Small numbers from a fixed seed.
struct Dice(u64);
impl Dice {
    fn next(&mut self, below: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) % below
    }
}

#[test]
fn flattened_spans_are_the_ones_folding_every_covering_span_gives() {
    let mut dice = Dice(7);
    for round in 0..600 {
        let count = 1 + dice.next(if round < 300 { 6 } else { 40 }) as usize;
        let len = 1 + dice.next(60);
        let spans: Vec<Span> = (0..count)
            .map(|_| {
                let a = dice.next(len) as usize;
                let b = (a + dice.next(len / 2 + 2) as usize).saturating_sub(dice.next(3) as usize);
                let mut s = Span::new(a, b);
                for _ in 0..1 + dice.next(3) {
                    s = match dice.next(9) {
                        0 => s.color(ink(dice.next(3) as usize)),
                        1 => s.weight(400.0 + dice.next(3) as f32 * 100.0),
                        2 => s.mono(),
                        3 => s.italic(),
                        4 => s.size(10.0 + dice.next(3) as f32),
                        5 => s.bg(ink(dice.next(2) as usize), dice.next(3) as f32),
                        6 => s.inline_bg(ink(dice.next(2) as usize), 1.0, dice.next(3) as f32),
                        7 => s.underline(ink(dice.next(2) as usize)),
                        _ => s.bg_font_box(dice.next(2) as f32),
                    };
                }
                s
            })
            .collect();
        assert_eq!(flatten_spans(&spans), flatten_by_folding(&spans), "round {round}: {spans:?}");
    }
}

/// One paragraph of `n` pieces: inline code with a tab, bold, tracked and slanted words (one with
/// an emoji asking for colour), and plain ones, each piece its own span.
fn paragraph(n: usize) -> (String, Vec<Span>) {
    let (mut text, mut spans) = (String::new(), Vec::new());
    for i in 0..n {
        let start = text.len();
        let span = match i % 5 {
            0 => { text.push_str("co\tde"); Some(Span::new(start, text.len()).mono().size(12.0)) }
            1 => { text.push_str("bold"); Some(Span::new(start, text.len()).bold()) }
            2 => { text.push_str("wide"); Some(Span::new(start, text.len()).tracking(0.5)) }
            3 => { text.push_str("ok \u{2714}\u{fe0f}"); Some(Span::new(start, text.len()).italic()) }
            _ => { text.push_str("plain"); None }
        };
        spans.extend(span);
        text.push_str(if i % 7 == 6 { "\n" } else { " " });
    }
    (text, spans)
}

#[test]
fn laying_out_a_paragraph_of_many_spans_grows_with_their_number_not_its_square() {
    let mut system = TextSystem::new(&[INTER, PLEX], ("Inter", "IBM Plex Mono"));
    let style = TextStyle::new(14.0, 400.0).lh(20.0);
    let mut seed = 0;
    let g = growth(200, |n| {
        // A text not laid out before, so it is shaped again.
        seed += 1;
        let (mut text, spans) = paragraph(n);
        text.push_str(&"x".repeat(seed));
        let layout = system.layout_rich(&text, &spans, style, 2.0, Some(600.0));
        assert!(layout.len() > n / 10, "{} lines", layout.len());
    });
    assert!(g < 8.0, "four times the spans took {g:.1} times the steps");
}
