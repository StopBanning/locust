//! A reply's type as Electron draws it (Big Brother's lane report, 7 Dec 2026): inline code is a quiet hairline chip in
//! regular mono (row 43), a list bullet is Chromium's round disc (row 46), and a paragraph that holds inline maths sets
//! its words in the reply's own paragraph type. Every expected value is read from `shell.css` and `tokens.css`.
//! No inline code goes into a locked picture (Linux CI places mono glyphs a subpixel off), so row 43 is held by its span
//! and by the drawn chip's paint instead.
use super::*;
use rune::{Env, Runtime};
use std::sync::Arc;

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const GEIST_MONO: &[u8] = include_bytes!("../../assets/fonts/GeistMono-Variable.ttf");

/// What `prop` is in the last rule written exactly `selector { … }` that sets it (a later rule wins, as in the cascade).
fn css(selector: &str, prop: &str) -> Option<String> {
    let head = format!("\n{selector} {{");
    let mut before = SHELL_CSS.len();
    while let Some(at) = SHELL_CSS[..before].rfind(&head) {
        let rest = &SHELL_CSS[at + head.len()..];
        let mut body = rest[..rest.find('}').unwrap()].to_owned();
        while let Some(open) = body.find("/*") {
            let close = body[open..].find("*/").map_or(body.len(), |c| open + c + 2);
            body.replace_range(open..close, "");
        }
        if let Some(value) = body.split(';').map(str::trim).find_map(|d| d.strip_prefix(&format!("{prop}:"))) {
            return Some(value.trim().to_owned());
        }
        before = at;
    }
    None
}

/// `var(--lc-NAME)` as NAME.
fn var(value: &str) -> &str {
    value.trim().strip_prefix("var(--lc-").and_then(|v| v.strip_suffix(')')).unwrap_or_else(|| panic!("not a token: {value}"))
}

fn px(value: &str) -> f32 {
    value.trim().strip_suffix("px").and_then(|v| v.parse().ok()).unwrap_or_else(|| panic!("not px: {value}"))
}

fn draw(body: &str, dark: bool, reply_size: &str) -> Runtime<(State, String, bool)> {
    let mut s = State::default();
    s.image_cache = Some(Arc::new(rune::ImageCache::new(Arc::new(|| {}))));
    s.settings_panel.settings.reply_size = reply_size.to_owned();
    let mut rt = Runtime::new(
        (s, body.to_owned(), dark),
        |(s, text, dark), _| reply_markdown_for_tests(s, text, &Palette::new(*dark)),
        (720.0, 900.0),
        Env::new(dark, 1.0),
    );
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

fn with_text<'a>(els: &'a [rune::ElementInfo], words: &str) -> &'a rune::ElementInfo {
    els.iter().find(|e| e.text.as_deref() == Some(words)).unwrap_or_else(|| panic!("no text {words:?}"))
}

fn painted(c: rune::Color) -> [[f32; 4]; 2] {
    [c.premul(1.0), c.premul_srgb(1.0)]
}

fn same(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 2e-3)
}

// case: apps/desktop/src/renderer/src/shell.css:1858 `.lc-code--inline` (and its later rule at :16422), used at
// components/ThreadItems.tsx:283 — a code span is a small `--lc-diff-surface` chip with 4px corners inside a 1px
// `--lc-border-hairline` border, 5px of room each side, its words in regular-weight mono at 0.92em in
// `--lc-text-secondary`: never the reply's bright ink at a heavier weight (Big Brother row 43, 7 Dec 2026). Both of a
// reply's paths draw it: rune-kit's Markdown (`markdown_style`) and a paragraph with inline maths (`inline_markdown_spans`).
#[test]
fn a_replys_inline_code_is_a_quiet_hairline_chip_in_regular_mono() {
    let sel = ".lc-code--inline";
    assert!(css(sel, "font-family").is_some_and(|f| var(&f) == "font-mono"), "mono");
    assert_eq!(css(sel, "font-weight"), None, "Electron's chip sets no weight: the sentence's 400 stands");
    let scale: f32 = css(sel, "font-size").unwrap().strip_suffix("em").unwrap().parse().unwrap();
    let pad_x = px(css(sel, "padding").unwrap().split_whitespace().nth(1).unwrap());
    let radius = px(&css(sel, "border-radius").unwrap());
    let border = css(sel, "border").unwrap();
    let [width, solid, ring] = border.split_whitespace().collect::<Vec<_>>()[..] else { panic!("{border}") };
    assert_eq!(solid, "solid");
    let ring_w = px(width);
    for dark in [true, false] {
        let t = crate::look::tokens(dark);
        let (fill, ink, ring_c) = (t.color(var(&css(sel, "background").unwrap())), t.color(var(&css(sel, "color").unwrap())), t.color(var(ring)));
        let p = Palette::new(dark);
        for size in ["standard", "large", "largest"] {
            let font = type_::prose(size);
            let want = rune::Span { mono: true, weight: Some(400.0), size: Some(font.size * scale), color: Some(ink), ..rune::Span::new(5, 12) }
                .bg(fill, pad_x + ring_w);
            let style = reply_style(&p, size);
            assert_eq!(style.inline_code_span_drawn(5, 12, font.size), want, "Markdown's code span, dark={dark} {size}");
            assert_eq!(style.inline_code_ring_drawn(), Some((ring_c, ring_w)), "Markdown's chip border, dark={dark}");
            // The same code in a paragraph that holds inline maths.
            let parsed = rune_kit::markdown::parse("Open `main.rs` now");
            let Some(rune_kit::markdown::Block::Para(inl)) = parsed.first() else { panic!("{parsed:?}") };
            let (a, b) = inl.spans.iter().find(|s| matches!(s.2, rune_kit::markdown::Style::Code)).map(|s| (s.0, s.1)).unwrap();
            let spans = inline_markdown_spans(inl, &p, font);
            let code = spans.iter().find(|s| (s.start, s.end) == (a as u32, b as u32)).expect("code span");
            assert_eq!(code, &rune::Span { start: a as u32, end: b as u32, ..want.clone() }, "maths paragraph's code, dark={dark} {size}");
            assert_eq!(inline_code_rings(inl, &p), [(a, b, ring_c, ring_w)], "maths paragraph's chip border, dark={dark}");
        }
        // Drawn: the chip is painted with its fill, its corners and its hairline ring, and the words in the quiet ink.
        let rt = draw("Open `main.rs` now.", dark, "standard");
        let chip = rt
            .instances
            .iter()
            .find(|i| i.params[1] == rune::render::KIND_RECT && painted(fill).into_iter().any(|f| same(i.fill, f)))
            .unwrap_or_else(|| panic!("no chip painted in --lc-diff-surface, dark={dark}"));
        assert_eq!(chip.radii, [radius; 4], "chip corners, dark={dark}");
        assert_eq!(chip.params[0], ring_w, "chip border width, dark={dark}");
        assert!(painted(ring_c).into_iter().any(|c| same(chip.border, c)), "chip border colour {:?}, dark={dark}", chip.border);
        let inside = |i: &&rune::render::Instance| {
            i.params[1] == rune::render::KIND_GLYPH && i.rect[0] >= chip.rect[0] && i.rect[0] + i.rect[2] <= chip.rect[0] + chip.rect[2]
        };
        let glyphs: Vec<_> = rt.instances.iter().filter(inside).collect();
        assert!(glyphs.len() >= 7, "main.rs drawn inside its chip, dark={dark}");
        assert!(glyphs.iter().all(|g| painted(ink).into_iter().any(|c| same(g.fill, c))), "code words in --lc-text-secondary, dark={dark}");
        // Drawn the same in a paragraph that holds inline maths (its own path, prose_flex_items): the chip keeps its ring.
        let rt = draw("Open `main.rs` when $c_1 = y$ holds.", dark, "standard");
        let ringed = rt.instances.iter().any(|i| {
            i.params[1] == rune::render::KIND_RECT
                && painted(fill).into_iter().any(|f| same(i.fill, f))
                && i.params[0] == ring_w
                && painted(ring_c).into_iter().any(|c| same(i.border, c))
        });
        assert!(ringed, "the maths paragraph's code chip has its hairline ring, dark={dark}");
    }
}

// case: apps/desktop/src/renderer/src/shell.css:16448 `.lc-list li::marker` on `.lc-list`'s default `list-style: disc`
// (shell.css:16436) — Chromium paints a disc as a round dot, `(ascent * 2 / 3 + 1) / 2` px across with its top
// `3 * (ascent - ascent * 2 / 3) / 2` below the marker font's ascent line (ListMarker::RelativeSymbolMarkerRect), in the
// marker's `--lc-text-muted`: not the mono font's • glyph, a pinpoint (Big Brother row 46, 7 Dec 2026).
#[test]
fn a_reply_list_bullet_is_chromiums_round_disc_in_the_marker_colour() {
    let marker = ".lc-list li::marker";
    assert!(css(marker, "font-family").is_some_and(|f| var(&f) == "font-mono"));
    let caption = crate::look::tokens(true).px(var(&css(marker, "font-size").unwrap()));
    assert_eq!(type_::REPLY_LIST_MARKER.size, caption, "the marker font is the mono caption");
    // Geist Mono's ascent from its own tables: unitsPerEm (head, offset 18) and the ascender (hhea, offset 4).
    let table = |tag: &[u8]| {
        let n = u16::from_be_bytes([GEIST_MONO[4], GEIST_MONO[5]]) as usize;
        let rec = (0..n).map(|i| &GEIST_MONO[12 + 16 * i..28 + 16 * i]).find(|r| &r[..4] == tag).unwrap();
        u32::from_be_bytes([rec[8], rec[9], rec[10], rec[11]]) as usize
    };
    let (head, hhea) = (table(b"head"), table(b"hhea"));
    let upem = u16::from_be_bytes([GEIST_MONO[head + 18], GEIST_MONO[head + 19]]) as f32;
    let ascender = i16::from_be_bytes([GEIST_MONO[hhea + 4], GEIST_MONO[hhea + 5]]) as f32;
    let a = (caption * ascender / upem).round() as i32;
    let d = ((a * 2 / 3 + 1) / 2) as f32;
    let lift = (a - 3 * (a - a * 2 / 3) / 2) as f32 - d;
    assert_eq!(type_::REPLY_LIST_BULLET, [d, lift], "Chromium's disc for an ascent of {a}");

    for dark in [true, false] {
        let rt = draw("Two things:\n\n- one\n- two", dark, "standard");
        let els = rt.elements();
        assert!(els.iter().all(|e| e.text.as_deref() != Some("•")), "no • glyph, dark={dark}");
        let bullets: Vec<_> = els.iter().filter(|e| e.key.as_deref() == Some("bullet")).collect();
        assert_eq!(bullets.len(), 2, "one dot per item, dark={dark}");
        let muted = crate::look::tokens(dark).color(var(&css(marker, "color").unwrap()));
        let ink = rune::text::ink("H", type_::REPLY_LIST).unwrap();
        let space = rune::text::measure("x x", &[], type_::REPLY_LIST_MARKER, None).0
            - rune::text::measure("xx", &[], type_::REPLY_LIST_MARKER, None).0;
        for (dot, words) in bullets.iter().zip(["one", "two"]) {
            assert_eq!((dot.rect[2], dot.rect[3]), (d, d), "{words}: the dot's size, dark={dark}");
            assert_eq!(dot.radius, d / 2.0, "{words}: round, dark={dark}");
            assert_eq!(dot.fill, muted, "{words}: the marker colour, dark={dark}");
            let item = with_text(&els, words);
            let baseline = item.rect[1] + ink.bounds[1] + ink.bounds[3];
            assert!((dot.rect[1] + dot.rect[3] - (baseline - lift)).abs() < 0.51, "{words}: the dot sits {lift} above the baseline: {:?} vs {baseline}", dot.rect);
            assert!((dot.rect[0] + dot.rect[2] - (item.rect[0] - space)).abs() < 0.51, "{words}: a space before the words: {:?} vs {:?}", dot.rect, item.rect);
        }
    }
}

// case: apps/desktop/src/renderer/src/shell.css `.lc-agentline p` (the reply's paragraph type, `type_::prose`) — a
// paragraph that holds inline maths is the same `p` as the reply's others, so its words are the reply's paragraph size
// and weight at every reply size, not the window's 13px body (Big Brother, 7 Dec 2026: "The width check is …" in the
// locked scene reply-links drew smaller than the paragraphs around it).
#[test]
fn a_paragraph_with_inline_maths_sets_its_words_in_the_replys_paragraph_type() {
    for size in ["standard", "large", "largest"] {
        let font = type_::prose(size);
        let rt = draw("Nothing else moved.\n\nThe width check is $w \\le 1215$, as the window notes say.", true, size);
        let els = rt.elements();
        assert!(els.iter().any(|e| e.role == "image" && e.label.as_deref() == Some("w \\le 1215")), "{size}: drawn as inline maths");
        // A Markdown paragraph is as wide as the reply; a maths paragraph's phrases as wide as their words.
        let plain = with_text(&els, "Nothing else moved.");
        for words in ["The width check is", "as the window notes say."] {
            let e = with_text(&els, words);
            let (w, _) = rune::text::measure(words, &[], font, None);
            assert!((e.rect[2] - w).abs() < 0.51, "{size}: {words:?} is {} wide, {w} in the reply's paragraph type", e.rect[2]);
            assert_eq!(e.rect[3], plain.rect[3], "{size}: {words:?} on the reply's paragraph line");
            assert_eq!(e.text_color, plain.text_color, "{size}: {words:?} in the reply's ink");
        }
        // Layout keeps 1/32 of a point.
        assert!((plain.rect[3] - font.line_px()).abs() < 0.05, "{size}: the reply's paragraph line, {} vs {}", plain.rect[3], font.line_px());
    }
}
