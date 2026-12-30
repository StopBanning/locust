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

struct Page { pieces: usize }

const RTL: &str = "שלום `code` עולם, مرحبا **بالعالم** and back to English \u{2714}\u{fe0f} done";

/// Rich paragraphs of every kind the lookups serve: short and long, inline code, links with a
/// hover background and ring, rings, strikes, highlights, emoji, right-to-left text, and one that
/// grows piece by piece.
fn page(p: &Page, _: &mut rune::Cx<Page>) -> rune::El {
    use rune::{Link, LinkPaint, TextHighlight, col, rich};
    let style = TextStyle::new(14.0, 400.0).lh(20.0);
    let paint = LinkPaint::new().bg(ink(3)).ring(ink(4), 1.0).underline(ink(5));
    let at = |text: &str, part: &str| { let i = text.find(part).unwrap(); i..i + part.len() };
    let short = "Run `cargo test` and **see** the docs.";
    let short_spans = vec![
        Span::new(4, 16).mono().bg(ink(1), 2.0),
        Span::new(21, 28).bold(),
        Span::new(33, 37).color(ink(2)).underline(ink(2)),
    ];
    let (long, long_spans) = paragraph(120);
    let mut long_el = rich(long.clone(), long_spans).key("long").font(style).w(520.0)
        .on_link(|_: &mut Page, _, _| {});
    for k in 0..12 {
        let r = 40 * k..40 * k + 9;
        if long.is_char_boundary(r.start) && long.is_char_boundary(r.end) {
            long_el = long_el.link(Link::new(r.clone(), format!("long{k}")).hover(paint)).span_ring(r.start, r.end, ink(k), 1.0);
        }
        let s = 40 * k + 15..40 * k + 22;
        if long.is_char_boundary(s.start) && long.is_char_boundary(s.end) {
            long_el = long_el.strike(s.start, s.end, None).text_highlight(TextHighlight::new(s, ink(k + 1)));
        }
    }
    let rtl_spans = vec![Span::new(at(RTL, "`code`").start, at(RTL, "`code`").end).mono().bg(ink(6), 2.0), {
        let r = at(RTL, "**بالعالم**");
        Span::new(r.start, r.end).bold()
    }];
    let (grown, grown_spans) = paragraph(p.pieces);
    col().w_full().h_full().padding(8.0).gap(8.0)
        .child(rich(short, short_spans).key("short").font(style).w(300.0)
            .link(Link::new(at(short, "docs"), "docs").hover(paint))
            .span_ring(7, 12, ink(7), 1.0)
            .on_link(|_: &mut Page, _, _| {}))
        .child(long_el)
        .child(rich(RTL, rtl_spans).key("rtl").font(style).w(260.0)
            .link(Link::new(at(RTL, "English"), "english").hover(paint))
            .on_link(|_: &mut Page, _, _| {}))
        .child(chips_of(p.pieces + 30))
        // A tab right after the last sized, bold and slanted words takes the paragraph's own size.
        .child(rich("big\tafter\tthat", vec![Span::new(0, 3).size(24.0).bold().italic()]).key("tabs").font(style).w(400.0))
        .child(rich(grown, grown_spans).key("grown").font(style).w(400.0)
            .link(Link::new(0..4.min(p.pieces * 3), "grown").hover(paint))
            .on_link(|_: &mut Page, _, _| {}))
}

/// Everything drawn, and every element's box and label: glyphs, line breaks, backgrounds, rings,
/// strikes and link areas.
fn picture(rt: &rune::Runtime<Page>) -> (Vec<String>, Vec<String>) {
    let drawn = rt.instances.iter().map(|i| format!("{:?} {:?} {:?} {:?} {:?} {:?} {:?}", i.rect, i.radii, i.fill, i.border, i.params, i.uv, i.clip)).collect();
    let boxes = rt.elements().into_iter().map(|e| format!("{} {:?} {} {:?} {:?} {:?}", e.path, e.key, e.role, e.label, e.rect, e.target)).collect();
    (drawn, boxes)
}

fn framed(plain: bool, rt: &mut rune::Runtime<Page>, pieces: usize, hover: Option<(f32, f32)>) -> (Vec<String>, Vec<String>) {
    rune::text::set_plain_span_lookups(plain);
    rt.state.pieces = pieces;
    rt.invalidate();
    if let Some((x, y)) = hover {
        rt.pointer_move(x, y);
    }
    rt.frame(1.0 / 60.0);
    rt.frame(1.0);
    let out = picture(rt);
    rune::text::set_plain_span_lookups(false);
    out
}

#[test]
fn indexed_span_lookups_draw_every_glyph_line_and_link_where_scanning_every_span_did() {
    let new = |plain: bool| {
        rune::text::set_plain_span_lookups(plain);
        let mut rt = rune::Runtime::new(Page { pieces: 1 }, page, (640.0, 1800.0), rune::Env::new(true, 2.0));
        rt.frame(0.0);
        rune::text::set_plain_span_lookups(false);
        rt
    };
    let (mut scanned, mut indexed) = (new(true), new(false));
    let links = |rt: &rune::Runtime<Page>| rt.elements().into_iter().filter(|e| e.role == "link").count();
    assert!(links(&indexed) >= 10, "{} links", links(&indexed));
    for pieces in (1..=46).step_by(5) {
        let (a, b) = (framed(true, &mut scanned, pieces, None), framed(false, &mut indexed, pieces, None));
        assert!(!b.0.is_empty());
        assert_eq!(a.0.len(), b.0.len(), "{pieces} pieces: instance count");
        for (k, (x, y)) in a.0.iter().zip(&b.0).enumerate() {
            assert_eq!(x, y, "{pieces} pieces: instance {k}");
        }
        assert_eq!(a.1, b.1, "{pieces} pieces: element boxes");
        let grown = indexed.elements().into_iter().find(|e| e.key.as_deref() == Some("grown")).and_then(|e| e.text).unwrap();
        assert_eq!(grown, paragraph(pieces).0, "the paragraph grew to {pieces} pieces");
    }
    // Hovered links paint their background and ring over the spans' own.
    let long = indexed.elements().into_iter().filter_map(|e| e.key.filter(|k| k.starts_with("long") && k.len() > 4)).nth(2).unwrap();
    for key in ["docs", long.as_str(), "english", "grown"] {
        let e = indexed.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key}"));
        let aim = (e.rect[0] + 2.0, e.rect[1] + e.rect[3] / 2.0);
        let (a, b) = (framed(true, &mut scanned, 46, Some(aim)), framed(false, &mut indexed, 46, Some(aim)));
        assert_eq!(a, b, "hovering {key}");
    }
}

struct Chips { pieces: usize }

/// A paragraph of `n` pieces: inline code on a background with a ring round it, struck-out bold
/// words, and plain ones.
fn chips(c: &Chips, _: &mut rune::Cx<Chips>) -> rune::El {
    chips_of(c.pieces)
}

fn chips_of(pieces: usize) -> rune::El {
    let (mut text, mut spans, mut rings, mut strikes) = (String::new(), Vec::new(), Vec::new(), Vec::new());
    for i in 0..pieces {
        let start = text.len();
        match i % 3 {
            0 => { text.push_str("code"); spans.push(Span::new(start, text.len()).mono().bg(ink(i), 2.0)); rings.push((start, text.len(), ink(i + 1), 1.0)); }
            1 => { text.push_str("gone"); spans.push(Span::new(start, text.len()).bold().color(ink(i))); strikes.push((start, text.len(), None)); }
            _ => text.push_str("word"),
        }
        text.push(' ');
    }
    rune::rich(text, spans).key("chips").font(TextStyle::new(14.0, 400.0).lh(20.0)).w(600.0).span_rings(rings).strikes(strikes)
}

#[test]
fn painting_a_paragraph_of_ringed_code_and_struck_words_grows_with_their_number_not_its_square() {
    let g = growth(150, |n| {
        let mut rt = rune::Runtime::new(Chips { pieces: n }, chips, (640.0, 4000.0), rune::Env::new(true, 2.0));
        rt.frame(0.0);
        assert!(rt.instances.len() > n, "{} drawn", rt.instances.len());
    });
    assert!(g < 8.0, "four times the pieces took {g:.1} times the steps");
}

struct Coded { pieces: usize, pills: bool }

/// A paragraph of `n` pieces: inline code on a rounded background (which reserves its padding with
/// boxes in the line, as a chip does), struck-out words and highlighted ones; with `pills`, a
/// selectable paragraph of pills instead.
fn coded(c: &Coded, _: &mut rune::Cx<Coded>) -> rune::El {
    use rune::{PillStyle, TextHighlight};
    let (mut text, mut spans, mut strikes, mut highlights, mut pills) = (String::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for i in 0..c.pieces {
        let start = text.len();
        match i % 4 {
            0 => { text.push_str("code"); spans.push(Span::new(start, text.len()).mono().inline_bg(ink(i), 2.0, 4.0)); }
            1 => { text.push_str("gone"); strikes.push((start, text.len(), None)); }
            2 => { text.push_str("seen"); highlights.push(TextHighlight::new(start..text.len(), ink(i))); }
            _ => text.push_str("word"),
        }
        if c.pills && i % 4 == 3 {
            pills.push((start..text.len(), PillStyle::new().bg(ink(i))));
        }
        text.push(' ');
    }
    let style = TextStyle::new(14.0, 400.0).lh(20.0);
    let para = rune::rich(text, spans).key("coded").font(style).w(300.0);
    if c.pills {
        para.pills(pills).selectable(true)
    } else {
        para.strikes(strikes).text_highlights(highlights)
    }
}

fn press_key(rt: &mut rune::Runtime<Coded>, c: char) {
    rt.key(rune::KeyEvent { key: rune::Key::Command(c), mods: rune::Mods { cmd: true, ..rune::Mods::default() } });
    rt.frame(1.0 / 60.0);
}

/// Selects the whole of `coded`: a double-click on its first word, then Cmd+A.
fn select_all(rt: &mut rune::Runtime<Coded>) {
    let e = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("coded")).unwrap();
    let (x, y) = (e.rect[0] + 6.0, e.rect[1] + 10.0);
    for _ in 0..2 {
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }
    press_key(rt, 'a');
    assert!(rt.selected_text().is_some_and(|t| t.len() > 20), "{:?}", rt.selected_text());
}

#[test]
fn painting_strikes_highlights_and_a_selection_over_inline_code_and_pills_grows_with_their_number_not_its_square() {
    let g = growth(160, |n| {
        let mut rt = rune::Runtime::new(Coded { pieces: n, pills: false }, coded, (640.0, 8000.0), rune::Env::new(true, 2.0));
        rt.frame(0.0);
        assert!(rt.instances.len() > n, "{} drawn", rt.instances.len());
    });
    assert!(g < 8.0, "strikes and highlights: four times the pieces took {g:.1} times the steps");
    let g = growth(160, |n| {
        let mut rt = rune::Runtime::new(Coded { pieces: n, pills: true }, coded, (640.0, 8000.0), rune::Env::new(true, 2.0));
        rt.frame(0.0);
        select_all(&mut rt);
        rt.frame(1.0);
    });
    assert!(g < 8.0, "a selection over pills: four times the pieces took {g:.1} times the steps");
}

struct Marked { words: usize }

/// A paragraph of `n` words, each its own highlight with its own letter colour.
fn marked(m: &Marked, _: &mut rune::Cx<Marked>) -> rune::El {
    use rune::TextHighlight;
    let (mut text, mut highlights) = (String::new(), Vec::new());
    for i in 0..m.words {
        let start = text.len();
        text.push_str(["lit", "word", "glow"][i % 3]);
        highlights.push(TextHighlight::new(start..text.len(), ink(i).alpha(0.3)).color(ink(i + 1)));
        text.push(' ');
    }
    rune::rich(text, Vec::new()).key("marked").font(TextStyle::new(14.0, 400.0).lh(20.0)).w(600.0).text_highlights(highlights)
}

#[test]
fn colouring_the_letters_of_many_highlights_grows_with_their_number_not_its_square() {
    let g = growth(150, |n| {
        let mut rt = rune::Runtime::new(Marked { words: n }, marked, (640.0, 8000.0), rune::Env::new(true, 2.0));
        rt.frame(0.0);
        assert!(rt.instances.len() > 3 * n, "{} drawn", rt.instances.len());
    });
    assert!(g < 8.0, "four times the highlights took {g:.1} times the steps");
}

struct Mixed { pieces: usize }

/// Paragraphs every looked-up decoration serves at once: inline code, struck and pill words,
/// overlapping highlights (some colouring their letters, one ringed, one only a background over a
/// coloured one), a link across lines, right-to-left words, a selectable paragraph of pills, and
/// texts cut short by "…" (at the end, the start, the middle, and after two lines) whose
/// highlights reach past the cut, and pills whose labels wrap.
fn mixed(m: &Mixed, _: &mut rune::Cx<Mixed>) -> rune::El {
    use rune::{Link, LinkPaint, PillStyle, TextHighlight, col};
    let style = TextStyle::new(14.0, 400.0).lh(20.0);
    let (mut text, mut spans, mut strikes, mut highlights, mut pills) = (String::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for i in 0..m.pieces {
        let start = text.len();
        text.push_str(["code", "gone", "seen", "word", "שלום", "pill"][i % 6]);
        let r = start..text.len();
        match i % 6 {
            0 => spans.push(Span::new(r.start, r.end).mono().inline_bg(ink(i), 2.0, 4.0)),
            1 => strikes.push((r.start, r.end, if i % 4 == 1 { Some(ink(i)) } else { None })),
            5 => pills.push((r.clone(), PillStyle::new().bg(ink(i)))),
            _ => {}
        }
        let hl = TextHighlight::new(r.start..(r.end + 6).min(r.start + 40), ink(i).alpha(0.3));
        highlights.push(match i % 5 {
            0 | 2 => hl.color(ink(i + 2)),
            1 => hl,
            3 => hl.color(ink(i + 3)).ring(ink(i + 4), 1.0),
            _ => TextHighlight::new(r, ink(i).alpha(0.2)),
        });
        text.push(' ');
    }
    let len = text.len();
    highlights.retain(|h| h.range().end <= len);
    let paint = LinkPaint::new().bg(ink(3)).ring(ink(4), 1.0).underline(ink(5));
    let link_end = (len / 2).max(1);
    let link_end = (link_end..=len).find(|&k| text.is_char_boundary(k)).unwrap_or(len);
    let link_start = (len / 4..link_end).find(|&k| text.is_char_boundary(k)).unwrap_or(0);
    let para = |key: &str, w: f32| rune::rich(text.clone(), spans.clone()).key(key).font(style).w(w)
        .strikes(strikes.clone()).text_highlights(highlights.clone());
    col().w_full().h_full().padding(8.0).gap(8.0)
        .child(para("mixed", 260.0).link(Link::new(link_start..link_end, "half").hover(paint)).on_link(|_: &mut Mixed, _, _| {}))
        .child(para("pills", 300.0).pills(pills.clone()).selectable(true))
        .child(para("cut", 220.0).truncate())
        .child(para("head", 220.0).truncate_head())
        .child(para("middle", 220.0).truncate_middle())
        .child(para("clamped", 240.0).max_lines(2))
        .child(long_pills(m.pieces))
}

/// A narrow paragraph of pills whose labels are wider than a line, so each wraps onto the next.
fn long_pills(pieces: usize) -> rune::El {
    use rune::PillStyle;
    let (mut text, mut pills) = (String::new(), Vec::new());
    for i in 0..pieces.div_ceil(6) {
        text.push_str(["see ", "and ", "then "][i % 3]);
        let start = text.len();
        text.push_str("a label far too long for one line of this narrow paragraph");
        pills.push((start..text.len(), PillStyle::new().bg(ink(i))));
        text.push_str(" done. ");
    }
    rune::rich(text, Vec::new()).key("long pills").font(TextStyle::new(14.0, 400.0).lh(20.0)).w(150.0).pills(pills)
}

#[test]
fn indexed_line_and_highlight_lookups_draw_what_walking_every_line_and_highlight_did() {
    let new = |plain: bool, pieces: usize| {
        rune::text::set_plain_span_lookups(plain);
        let mut rt = rune::Runtime::new(Mixed { pieces }, mixed, (640.0, 2400.0), rune::Env::new(true, 2.0));
        rt.frame(0.0);
        rt.frame(1.0);
        rune::text::set_plain_span_lookups(false);
        rt
    };
    let picture = |rt: &rune::Runtime<Mixed>| -> Vec<String> {
        rt.instances.iter().map(|i| format!("{:?} {:?} {:?} {:?} {:?} {:?} {:?}", i.rect, i.radii, i.fill, i.border, i.params, i.uv, i.clip)).collect()
    };
    let same = |what: &str, a: &rune::Runtime<Mixed>, b: &rune::Runtime<Mixed>| {
        let (a, b) = (picture(a), picture(b));
        assert!(!b.is_empty(), "{what}: nothing drawn");
        assert_eq!(a.len(), b.len(), "{what}: instance count");
        for (k, (x, y)) in a.iter().zip(&b).enumerate() {
            assert_eq!(x, y, "{what}: instance {k}");
        }
    };
    let run = |rt: &mut rune::Runtime<Mixed>, plain: bool, f: &dyn Fn(&mut rune::Runtime<Mixed>)| {
        rune::text::set_plain_span_lookups(plain);
        f(rt);
        rune::text::set_plain_span_lookups(false);
    };
    for pieces in [1, 7, 30, 61, 120] {
        let (mut walked, mut indexed) = (new(true, pieces), new(false, pieces));
        same(&format!("{pieces} pieces"), &walked, &indexed);
        let marked = indexed.instances.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH).count();
        assert!(marked > 4 * pieces, "{pieces} pieces: {marked} glyphs");
        // The pills' paragraph selected whole, and then the link hovered on its second line.
        let pick = |rt: &mut rune::Runtime<Mixed>| {
            let e = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("pills")).unwrap();
            let (x, y) = (e.rect[0] + 6.0, e.rect[1] + 10.0);
            for _ in 0..2 {
                rt.pointer_move(x, y);
                rt.pointer_down(x, y);
                rt.pointer_up(x, y);
                rt.frame(1.0 / 60.0);
            }
            rt.key(rune::KeyEvent { key: rune::Key::Command('a'), mods: rune::Mods { cmd: true, ..rune::Mods::default() } });
            rt.frame(1.0 / 60.0);
            rt.frame(1.0);
        };
        run(&mut walked, true, &pick);
        run(&mut indexed, false, &pick);
        assert!(indexed.selected_text().is_some_and(|t| t.len() >= 4 * pieces), "{pieces} pieces: {:?}", indexed.selected_text());
        same(&format!("{pieces} pieces, pills selected"), &walked, &indexed);
        // Selections that begin or end at a pill's edges, which take its chips or leave them.
        let content = indexed.elements().into_iter().find(|e| e.key.as_deref() == Some("pills")).and_then(|e| e.text).unwrap();
        let at: Vec<usize> = content.match_indices("pill").map(|(k, _)| k).collect();
        let mut picks = Vec::new();
        for (k, &p) in at.iter().enumerate().take(3) {
            picks.push(p..p + 4);
            picks.push(p + 1..p + 4);
            picks.push(p..p + 3);
            if let Some(&q) = at.get(k + 1) {
                picks.push(p + 4..q);
                picks.push(p + 2..q + 2);
            }
        }
        for r in picks {
            let select = |rt: &mut rune::Runtime<Mixed>| {
                let r = r.clone();
                rt.update(move |_, tx| tx.select_text("pills", r));
                rt.frame(1.0 / 60.0);
                rt.frame(1.0);
            };
            run(&mut walked, true, &select);
            run(&mut indexed, false, &select);
            assert_eq!(indexed.selected_text().as_deref(), content.get(r.clone()), "{pieces} pieces: {r:?}");
            same(&format!("{pieces} pieces, {r:?} selected"), &walked, &indexed);
        }
        let link = indexed.elements().into_iter().find(|e| e.key.as_deref() == Some("half"));
        if let Some(l) = link {
            let aim = (l.rect[0] + 2.0, l.rect[1] + l.rect[3] - 4.0);
            let hover = move |rt: &mut rune::Runtime<Mixed>| {
                rt.pointer_move(aim.0, aim.1);
                rt.frame(1.0 / 60.0);
                rt.frame(1.0);
            };
            run(&mut walked, true, &hover);
            run(&mut indexed, false, &hover);
            same(&format!("{pieces} pieces, link hovered"), &walked, &indexed);
        }
    }
}

#[test]
fn painting_a_paragraph_of_many_pills_grows_with_their_number_not_its_square() {
    let g = growth(160, |n| {
        let mut rt = rune::Runtime::new(Coded { pieces: 4 * n, pills: true }, coded, (640.0, 16000.0), rune::Env::new(true, 2.0));
        rt.frame(0.0);
        assert!(rt.instances.len() > n, "{} drawn", rt.instances.len());
    });
    assert!(g < 8.0, "four times the pills took {g:.1} times the steps");
}
