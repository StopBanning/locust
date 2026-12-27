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
        (720.0, 1200.0),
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
// components/ThreadItems.tsx:283 — a code span is a small chip with 4px corners, its words in regular-weight mono at
// 0.92em, never at a heavier weight (Big Brother row 43, 7 Dec 2026).
// Known difference (27 Dec 2026): its words are in the reply's own ink, as Claude's are, where Electron has `--lc-text-secondary`;
// a client with a colour of its own for them brings it (`Palette::for_client`, client_reply_look_tests.rs).
// Known difference (Colin, 24 Dec 2026): the chip is a light wash with no border, where Electron fills it with
// `--lc-diff-surface` inside a hairline. Both of a reply's paths draw it: rune-kit's Markdown (`markdown_style`) and a
// paragraph with inline maths (`inline_markdown_spans`).
#[test]
fn a_replys_inline_code_is_a_quiet_borderless_chip_in_regular_mono() {
    let sel = ".lc-code--inline";
    assert!(css(sel, "font-family").is_some_and(|f| var(&f) == "font-mono"), "mono");
    assert_eq!(css(sel, "font-weight"), None, "Electron's chip sets no weight: the sentence's 400 stands");
    let scale: f32 = css(sel, "font-size").unwrap().strip_suffix("em").unwrap().parse().unwrap();
    let [pad_x, pad_y] = crate::look::reading_size::CHIP_PAD;
    let radius = px(&css(sel, "border-radius").unwrap());
    for dark in [true, false] {
        let t = crate::look::tokens(dark);
        let (fill, ink) = (crate::look::reading_size::chip(dark), t.color("text-primary"));
        let p = Palette::new(dark);
        for size in ["standard", "large", "largest"] {
            let font = type_::prose(size);
            let want = rune::Span { mono: true, weight: Some(400.0), size: Some(font.size * scale), color: Some(ink), ..rune::Span::new(5, 12) }
                .bg(fill, pad_x)
                .bg_font_box(pad_y);
            let style = reply_style(&p, size);
            assert_eq!(style.inline_code_span_drawn(5, 12, font.size), want, "Markdown's code span, dark={dark} {size}");
            assert_eq!(style.inline_code_ring_drawn(), None, "no border on Markdown's chip, dark={dark}");
            // The same code in a paragraph that holds inline maths.
            let parsed = rune_kit::markdown::parse("Open `main.rs` now");
            let Some(rune_kit::markdown::Block::Para(inl)) = parsed.first() else { panic!("{parsed:?}") };
            let (a, b) = inl.spans.iter().find(|s| matches!(s.2, rune_kit::markdown::Style::Code)).map(|s| (s.0, s.1)).unwrap();
            let spans = inline_markdown_spans(inl, &p, font);
            let code = spans.iter().find(|s| (s.start, s.end) == (a as u32, b as u32)).expect("code span");
            assert_eq!(code, &rune::Span { start: a as u32, end: b as u32, ..want.clone() }, "maths paragraph's code, dark={dark} {size}");
            assert_eq!(inline_code_rings(inl, &p), [], "nor on the maths paragraph's, dark={dark}");
        }
        // Drawn: the chip is painted with its fill and its corners, and the words in the reply's ink.
        let rt = draw("Open `main.rs` now.", dark, "standard");
        let chip = rt
            .instances
            .iter()
            .find(|i| i.params[1] == rune::render::KIND_RECT && painted(fill).into_iter().any(|f| same(i.fill, f)))
            .unwrap_or_else(|| panic!("no chip painted, dark={dark}"));
        assert_eq!(chip.radii, [radius; 4], "chip corners, dark={dark}");
        assert_eq!(chip.params[0], 0.0, "no border, dark={dark}");
        let inside = |i: &&rune::render::Instance| {
            i.params[1] == rune::render::KIND_GLYPH && i.rect[0] >= chip.rect[0] && i.rect[0] + i.rect[2] <= chip.rect[0] + chip.rect[2]
        };
        let glyphs: Vec<_> = rt.instances.iter().filter(inside).collect();
        assert!(glyphs.len() >= 7, "main.rs drawn inside its chip, dark={dark}");
        assert!(glyphs.iter().all(|g| painted(ink).into_iter().any(|c| same(g.fill, c))), "code words in the reply's ink, dark={dark}");
        // Drawn the same in a paragraph that holds inline maths (its own path, prose_flex_items).
        let rt = draw("Open `main.rs` when $c_1 = y$ holds.", dark, "standard");
        let alike = rt.instances.iter().any(|i| {
            i.params[1] == rune::render::KIND_RECT
                && painted(fill).into_iter().any(|f| same(i.fill, f))
                && i.params[0] == 0.0
                && i.radii == [radius; 4]
        });
        assert!(alike, "the maths paragraph's code chip is the same one, dark={dark}");
    }
}

// case: apps/desktop/src/renderer/src/shell.css:16448 `.lc-list li::marker` on `.lc-list`'s default `list-style: disc`
// (shell.css:16436) — Chromium paints a disc as a round dot, `(ascent * 2 / 3 + 1) / 2` px across with its top
// `3 * (ascent - ascent * 2 / 3) / 2` below the marker font's ascent line (ListMarker::RelativeSymbolMarkerRect), in the
// marker's `--lc-text-muted`: not the mono font's • glyph, a pinpoint (Big Brother row 46, 7 Dec 2026).
// Known difference (27 Dec 2026): the reply's own lists take that disc for the item's own face and size, in the item's ink, half a
// letter before the words, as Claude's do; the smaller lists elsewhere keep Electron's.
#[test]
fn a_reply_list_bullet_is_chromiums_round_disc_in_the_items_ink() {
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

    for (dark, size) in [true, false].into_iter().flat_map(|dark| ["standard", "large", "largest"].map(|size| (dark, size))) {
        let rt = draw("Two things:\n\n- one\n- two", dark, size);
        let els = rt.elements();
        assert!(els.iter().all(|e| e.text.as_deref() != Some("•")), "no • glyph, dark={dark}");
        let bullets: Vec<_> = els.iter().filter(|e| e.key.as_deref() == Some("bullet")).collect();
        assert_eq!(bullets.len(), 2, "one dot per item, dark={dark}");
        let own = crate::look::tokens(dark).color("text-primary");
        let ink = rune::text::ink("H", type_::prose(size)).unwrap();
        let space = crate::look::reading_size::px(size) * 0.5;
        // Figtree's ascent is 950 of its 1000 units: 15, 17 and 19 at the three sizes.
        let [d, lift] = match size { "standard" => [5.0, 3.0], "large" => [6.0, 2.0], _ => [6.0, 3.0] };
        for (dot, words) in bullets.iter().zip(["one", "two"]) {
            assert_eq!((dot.rect[2], dot.rect[3]), (d, d), "{words}: the dot's size, dark={dark}");
            assert_eq!(dot.radius, d / 2.0, "{words}: round, dark={dark}");
            assert_eq!(dot.fill, own, "{words}: the item's ink, dark={dark}");
            let item = with_text(&els, words);
            let baseline = item.rect[1] + ink.bounds[1] + ink.bounds[3];
            assert!((dot.rect[1] + dot.rect[3] - (baseline - lift)).abs() < 0.51, "{words}: the dot sits {lift} above the baseline: {:?} vs {baseline}", dot.rect);
            assert!((dot.rect[0] + dot.rect[2] - (item.rect[0] - space)).abs() < 0.51, "{words}: half a letter before the words: {:?} vs {:?}", dot.rect, item.rect);
        }
    }
}

// case: apps/desktop/src/renderer/src/shell.css `.lc-agentline p` (the reply's paragraph type, `type_::prose`) — a
// paragraph that holds inline maths is the same `p` as the reply's others, so its words are the reply's paragraph size
// and weight at every reply size, not the window's 13px body (Big Brother, 7 Dec 2026: "The width check is …" in the
// locked scene reply-links drew smaller than the paragraphs around it).
#[test]
fn a_paragraph_with_inline_maths_sets_its_words_in_the_replys_paragraph_type() {
    // The independently measured phrases must use this window's fonts,
    // not those chosen by another mounted test in this process.
    let _families = rune::text::with_families("Inter", "IBM Plex Mono");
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

const GEMINI_REPLY: &str = include_str!("../../tests/fixtures/gemini-reply-fixture.md");

/// Electron keeps `<em>` upright at 500 because its reply face, Anthropic Sans, ships there without an italic
/// (shell.css:1476-1509, tokens.css:84-89, 489). Ours is Figtree, which has one, so ours slants.
#[test]
fn gemini_emphasis_slants_at_the_size_and_weight_of_its_sentence() {
    // case: ThreadItems.tsx:345–350; shell.css:1500–1503 ("give `<em>` `font-style: italic` back").
    assert!(SHELL_CSS.contains("If an italic face is ever licensed and bundled"), "Electron's reason for the upright rule");
    let p = Palette::new(true);
    let body = GEMINI_REPLY.lines().find(|line| line.starts_with("*(No existing")).unwrap();
    let clean = rune_kit::markdown::parse(body);
    let Some(rune_kit::markdown::Block::Para(inl)) = clean.first() else { panic!("not emphasis prose: {clean:?}") };
    let font = type_::prose("standard");
    let (a, b, _) = inl.spans.iter().find(|(_,_,mark)| *mark == rune_kit::markdown::Style::Em).unwrap();
    let span = inline_markdown_spans(inl, &p, font).into_iter().find(|mark| mark.start == *a as u32 && mark.end == *b as u32).unwrap();
    assert_eq!((span.italic,span.weight,span.size), (true,None,None), "emphasis inherits the prose's own size and weight");
    // The code inside it stays upright: no code face here has an italic, and a leaned one looks it.
    let drawn = rune::text::flatten_spans(&inline_markdown_spans(inl, &p, font));
    let inside: Vec<_> = drawn.iter().filter(|s| s.start >= *a as u32 && s.end <= *b as u32).collect();
    let code: Vec<_> = inside.iter().filter(|s| s.mono).collect();
    assert!(code.len() >= 2 && code.iter().all(|s| !s.italic), "{inside:?}");
    assert!(inside.iter().filter(|s| !s.mono).all(|s| s.italic), "the words around it still slant: {inside:?}");
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let draw = draw(body, true, "standard");
    let els = draw.elements();
    let line = with_text(&els, &inl.text);
    eprintln!("Gemini note: CSS prose {} pt, Native line height {} pt", font.size, line.rect[3]);
    let lines = (line.rect[3] / font.line_px()).round();
    assert!((1.0..=2.0).contains(&lines) && (line.rect[3] - lines * font.line_px()).abs() < 0.6, "{:?} vs {}", line.rect, font.line_px());
}

#[test]
fn gemini_h3_and_h4_are_one_step_over_the_words_in_the_replys_own_ink() {
    // case: agentText.ts:309–315; ThreadItems.tsx:469–478; shell.css:17172–17190.
    // Known difference (27 Dec 2026): 1.125 of the reply's size on a 1.3 line in its own ink; Electron's are the words' size in grey.
    let expected = crate::look::tokens(true).color("text-primary");
    let size = crate::look::reading_size::px("standard");
    let (lead, em) = (1.3, 1.125);
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let rt = draw(GEMINI_REPLY, true, "standard");
    let els = rt.elements();
    for words in ["1. Where Antigravity's ~2.3 s goes","Existing Systems That Would Now Fall Short"] {
        let h = with_text(&els, words);
        assert_eq!(h.role, "heading");
        eprintln!("Gemini {words}: font {} pt; line height {} pt, ink {:?}", size*em, h.rect[3], h.text_color);
        assert!((h.rect[3] - size*em*lead).abs() < 0.6, "{:?} vs {}", h.rect, size*em*lead);
        assert_eq!(h.text_color, Some(expected), "{words}");
    }
}

#[test]
fn gemini_fence_badges_and_rules_already_match_their_electron_tokens() {
    // case: ThreadItems.tsx:462–466,534; shell.css:16284–16307,19095–19099.
    let _fonts = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    for dark in [false,true] {
        let rt = draw(GEMINI_REPLY, dark,"standard");
        let els = rt.elements();
        let t = crate::look::tokens(dark);
        for name in ["MARKDOWN","BASH","JSON"] {
            let label = with_text(&els, name);
            let shell = els.iter().find(|e| e.role == "code" && label.path.starts_with(&format!("{}/", e.path))).unwrap();
            let badge = &els[label.parent.unwrap()];
            let top = t.px(var(&css(".lc-code__lang", "top").unwrap())) + shell.border_width;
            let right = t.px(var(&css(".lc-code__lang", "right").unwrap())) + shell.border_width;
            assert!((badge.rect[1]-shell.rect[1]-top).abs()<0.6, "{name}: {:?} {:?}", badge.rect, shell.rect);
            assert!((shell.rect[0]+shell.rect[2]-badge.rect[0]-badge.rect[2]-right).abs()<0.6, "{name}");
            assert_eq!(badge.fill,t.color(var(&css(".lc-code__lang", "background").unwrap())));
        }
        let rules: Vec<_> = els.iter().filter(|e| e.role == "separator").collect();
        let border = css(".lc-hr","border-top").unwrap();
        let spec: Vec<_> = border.split_whitespace().collect();
        assert_eq!(rules.len(),2);
        for hr in rules {
            assert_eq!(hr.rect[3], px(spec[0]));
            // Native's palette keeps the CSS rgba alpha, the token reader quantizes to one byte.
            assert!(same(hr.fill.premul(1.0),t.color(var(spec[2])).premul(1.0)), "rule uses the hairline token");
        }
    }
}

#[test]
fn the_mounted_reply_draws_emphasis_in_the_faces_own_italic() {
    // case: shell.css:1500–1503 and ThreadItems.tsx:348–349, through the actual reply style.
    let words = "(No existing system was modified.)";
    let fonts = crate::look::FAMILIES;
    let _scope = rune::text::with_families(fonts.0,fonts.1);
    let mut actual = Runtime::with_text(
        (State::default(), format!("*{words}*"), true),
        |(s, body, dark), _| reply_markdown_for_tests(s, body, &Palette::new(*dark)),
        (720.0,120.0), Env::new(true,1.0), rune::text::TextSystem::new(crate::look::FONTS, fonts),
    );
    let probe = |italic: bool| Runtime::with_text(
        (words.to_owned(), true, italic),
        |(words,dark,italic), _| {
            let mut span = rune::Span::new(0,words.len());
            span.italic = *italic;
            rune::rich(words.clone(), vec![span]).font(type_::prose("standard")).color(Palette::new(*dark).text).exact_lines().w_full()
        }, (720.0,120.0), Env::new(true,1.0), rune::text::TextSystem::new(crate::look::FONTS, fonts),
    );
    let (mut expected, mut upright) = (probe(true), probe(false));
    actual.frame(0.0);
    expected.frame(0.0);
    upright.frame(0.0);
    // Ignore parent offsets and keep each glyph's geometry, not just the element's fixed-width rect.
    let glyphs = |instances: &[rune::render::Instance]| {
        let mut rects: Vec<_> = instances.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH).map(|i| i.rect).collect();
        let [x,y,_,_] = *rects.first().expect("emphasis paints text");
        for r in &mut rects { r[0] -= x; r[1] -= y; }
        rects
    };
    let (a,b,c)=(glyphs(&actual.instances),glyphs(&expected.instances),glyphs(&upright.instances));
    // Subpixel rasterization later in the phrase can differ with the enclosing layout. The
    // opening "(No" already tells the italic from the upright.
    assert!(actual.elements().iter().any(|e| e.text.as_deref() == Some(words)), "the entire note is drawn");
    assert_eq!(a.get(..3).expect("the reply paints the opening"), b.get(..3).expect("the probe paints the opening"),
        "the reply's opening has the glyph shapes and spacing of the italic");
    assert_ne!(b.get(..3), c.get(..3), "the italic is a face of its own, not the upright");
}

#[test]
fn gemini_json_and_bash_use_electrons_measured_token_categories() {
    // case: ThreadItems.tsx:462–465; codeColors.ts:136–144; shell.css:1544–1561.
    use rune_kit::syntax::{Paint, Syntax};
    let code = |lang: &str| {
        let (_, after) = GEMINI_REPLY.split_once(&format!("```{lang}\n")).expect("fixture language");
        after.split_once("```").unwrap().0
    };
    let expect = |lang: &str, word: &str, paint: Option<Syntax>| {
        let src = code(lang);
        let at = src.find(word).unwrap();
        let tokens = highlight_reply_code(false, Some(lang), src);
        for i in at..at+word.len() {
            assert_eq!(tokens.iter().find(|(range,_)| range.contains(&i)).map(|(_,t)| *t), paint.map(Paint::Kind), "{lang} {word:?}, byte {i}");
        }
    };
    expect("json","\"tools\"",Some(Syntax::Keyword));
    expect("json",":",Some(Syntax::Punctuation));
    expect("json",",",Some(Syntax::Punctuation));
    expect("json","{",None);
    expect("json","[]",None);
    expect("json","true",Some(Syntax::Number));
    expect("json","\"chat-base\"",Some(Syntax::String));
    expect("bash","agy",Some(Syntax::Function));
    for part in ["acp","--agent","voice-drive","--disable-telemetry"] {
        expect("bash",part,Some(Syntax::String));
    }
    expect("bash","\\\n",None);
    assert!(highlight_reply_code(false, Some("markdown"), code("markdown")).is_empty(), "the referee left this Markdown sample plain");
    assert!(highlight_reply_code(true, Some("json"), code("json")).is_empty(), "live code is not highlighted");
}

#[test]
fn recorded_reply_fences_paint_the_measured_json_and_bash_colors() {
    // case: codeColors.ts:136–166; ColouredCode.tsx:31–48; shell.css:1544–1561.
    let _scope = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let rt = draw(GEMINI_REPLY, true, "standard");
    let t = crate::look::tokens(true);
    let els = rt.elements();
    for (needle, colors) in [
        ("skipNextSpeakerCheck", ["violet-text","green-text","number"]),
        ("--disable-telemetry", ["blue-text","green-text","text-secondary"]),
    ] {
        let node = els.iter().find(|e| e.text.as_deref().is_some_and(|s| s.contains(needle))).expect(needle);
        for key in colors {
            // KNOWN-DIFFERENCES, 23 Dec: teal, where Electron has amber.
            let ink = if key == "number" { color("#74d3cf") } else { t.color(key) };
            let actual = rt.instances.iter().any(|i| i.params[1] == rune::render::KIND_GLYPH
                && i.rect[1] >= node.rect[1] && i.rect[1] < node.rect[1]+node.rect[3]
                && painted(ink).into_iter().any(|c| same(i.fill,c)));
            assert!(actual,"{needle}: the actual code block should paint {key}");
        }
    }
}

// At referee 3f8b2e0b2, ThreadItems.tsx:366–407 mounts real nested <ul>/<ol>; shell.css:16327–16343
// sets the marker font and ink, and :19224–19227 indents nested lists without replacing their markers.
// The pinned Electron getComputedStyle(li, "::marker") reads disc, circle, then square; Blink's
// html.css supplies the depth rules and TextFragmentPainter paints the circle with a 1px stroke.
#[test]
fn a_reply_draws_the_browser_bullet_shape_at_each_list_depth() {
    for dark in [true, false] {
        let rt = draw("- Outer\n  - Middle\n    - Inner\n\n5. Still numbered", dark, "standard");
        let els = rt.elements();
        let bullets: Vec<_> = els.iter().filter(|e| e.key.as_deref() == Some("bullet")).collect();
        let [disc, circle, square] = bullets[..] else { panic!("one marker per bullet, not per number: {bullets:?}") };
        let ink = crate::look::tokens(dark).color("text-primary");
        let d = type_::reply_bullet("standard")[0];
        assert_eq!((disc.radius, disc.fill, disc.border_width), (d / 2., ink, 0.), "top level is a filled disc, dark={dark}");
        assert_eq!((circle.radius, circle.fill, circle.border, circle.border_width),
            (d / 2., rune::Color::TRANSPARENT, ink, 1.), "second level is a hollow circle, dark={dark}");
        assert_eq!((square.radius, square.fill, square.border_width), (0., ink, 0.), "third level is a filled square, dark={dark}");
        for (bullet, word) in bullets.into_iter().zip(["Outer", "Middle", "Inner"]) {
            assert_eq!([bullet.rect[2], bullet.rect[3]], [d, d], "same browser marker box at every depth");
            assert!(bullet.rect[0] + d < with_text(&els, word).rect[0], "the marker is outside its item");
        }
        assert!(with_text(&els, "5.").rect[0] < with_text(&els, "Still numbered").rect[0],
            "the ordered list still starts at the number the reply wrote");
    }
}

// shell.css:1861–1869/16313–16320. Inline code keeps its own font box plus 1px of
// padding above and below (Electron adds a 1px border), without stretching the text line around it.
#[test]
fn a_reply_code_chip_paints_the_mono_font_box_plus_its_vertical_insets() {
    let sel = ".lc-code--inline";
    let pad = crate::look::reading_size::CHIP_PAD[1];
    let scale: f32 = css(sel, "font-size").unwrap().strip_suffix("em").unwrap().parse().unwrap();
    // Chromium's inline font box uses Geist Mono's own ascent and descent, not its cap height.
    let table = |tag: &str| {
        let n = u16::from_be_bytes([GEIST_MONO[4], GEIST_MONO[5]]) as usize;
        let rec = (0..n).map(|i| &GEIST_MONO[12 + 16*i..28 + 16*i]).find(|r| &r[..4] == tag.as_bytes()).unwrap();
        u32::from_be_bytes(rec[8..12].try_into().unwrap()) as usize
    };
    let hhea = table("hhea");
    let head = table("head");
    let units = u16::from_be_bytes(GEIST_MONO[head+18..head+20].try_into().unwrap()) as f32;
    let metric = |at: usize| (i16::from_be_bytes(GEIST_MONO[at..at+2].try_into().unwrap()) as f32).abs() / units;
    let (a, d) = (metric(hhea + 4), metric(hhea + 6));
    for dark in [true, false] {
        let fill = crate::look::reading_size::chip(dark);
        for size in ["standard", "large", "largest"] {
            let font_size = type_::prose(size).size * scale;
            let height = (font_size * a + pad).round() + (font_size * d + pad).round();
            for body in ["Open `main.rs` correctly.", "Open `main.rs` when $c_1 = y$ holds."] {
                let mut s = State::default();
                s.image_cache = Some(Arc::new(rune::ImageCache::new(Arc::new(|| {}))));
                s.settings_panel.settings.reply_size = size.to_owned();
                let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
                let mut rt = Runtime::with_text(
                    (s, body, dark),
                    |(s, body, dark), _| reply_markdown_for_tests(s, body, &Palette::new(*dark)),
                    (720.0, 900.0), Env::new(dark, 1.0), fonts,
                );
                rt.frame(0.0);
                let chip = rt.instances.iter().find(|i| i.params[1] == rune::render::KIND_RECT
                    && i.params[0] == 0.0 && painted(fill).into_iter().any(|f| same(i.fill, f)))
                    .unwrap_or_else(|| panic!("no code chip in {body:?}, dark={dark} {size}"));
                assert_eq!(chip.rect[3], height, "the monospace block plus its vertical insets ({body:?}, dark={dark} {size})");
            }
        }
    }
}

// One reply stays one numbered set of code actions even when inline maths
// or a runtime gap makes the renderer draw its Markdown in several parts.
#[test]
fn job229_code_actions_keep_one_number_through_formula_and_runtime_gap() {
    let _families=rune::text::with_families(look::FAMILIES.0,look::FAMILIES.1);
    let mut s=State::default();
    s.image_cache=Some(Arc::new(rune::ImageCache::new(Arc::new(|| {}))));
    let body="\x60\x60\x60text\nFirst bytes\n\x60\x60\x60\n\nThe width is $w \\le 1215$.\n\n\x60\x60\x60text\nSecond bytes\n\x60\x60\x60\n\n<truncated 99 bytes>\n\n\x60\x60\x60text\nThird bytes\n\x60\x60\x60";
    s.draft.text=body.into();
    let mut rt=Box::new(Runtime::with_text(s,|s,_|reply_with(s,&s.draft.text,false,false,true,true,&Palette::new(true)),
        (720.0,1200.0),Env::new(true,1.0),rune::text::TextSystem::new(look::BASE_FONTS,look::FAMILIES)));
    let clipboard=rune::clipboard::memory();rt.use_clipboard(&clipboard);
    rt.frame(0.016);rt.settle_all();rt.frame(0.016);
    assert!(rt.elements().iter().any(|e|e.role=="image"&&e.label.as_deref()==Some("w \\le 1215")),"the real inline formula split the reply");
    assert!(rt.elements().iter().any(|e|e.text.as_deref()==Some("99 bytes the runtime did not keep")));
    for (i,body) in ["First bytes","Second bytes","Third bytes"].iter().enumerate() {
        let key=format!("reply-code-copy-{i}");
        let said=format!("Copy code block {}",i+1);
        let tree=rt.accessibility_tree();
        assert_eq!(tree.nodes.iter().filter(|(_,n)|n.author_id()==Some(key.as_str())&&n.label()==Some(said.as_str())).count(),1,
            "there is exactly one spoken action for {key}");
        let (x,y)=rt.find(&key).unwrap();rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.016);
        assert_eq!(clipboard.text().as_deref().map(|s| s.trim()),Some(*body),"each actual button copies only its own code");
    }
}

// ThreadItems.tsx:447–451 / shell.css:16263–16308 places the language
// badge on the card's own top-right edge. Native's extra copy/page actions
// live beside it and never cost a separate row or hide a code glyph.
#[inline(never)]
fn code_corner(width:f32,dark:bool) {
    let _families=rune::text::with_families(look::FAMILIES.0,look::FAMILIES.1);
    let mut s=State::default();
    let body=format!("\x60\x60\x60rust\nlet long = \"{} ending_here\";\n\x60\x60\x60\n\n\x60\x60\x60\nNo language\n\x60\x60\x60\n\n\x60\x60\x60html\n<!DOCTYPE html><html><body>Page</body></html>\n\x60\x60\x60",
        "x".repeat(180));
    s.draft.text=body;
    let mut rt=Box::new(Runtime::with_text(s,|s,cx|
        reply_markdown(s,&s.draft.text,s.off_the_queue,false,true,true,&Palette::new(cx.system_dark())),
        (width,800.0),Env::new(dark,1.0),rune::text::TextSystem::new(look::BASE_FONTS,look::FAMILIES)));
    rt.set_tab_visits_controls(true);rt.window_focus(true);
    let clipboard=rune::clipboard::memory();rt.use_clipboard(&clipboard);
    rt.frame(0.016);rt.settle_all();rt.frame(0.016);
    let at=|rt:&Runtime<State>,key:&str|rt.elements().into_iter()
        .find(|e|!e.exiting&&e.key.as_deref()==Some(key)).unwrap_or_else(||panic!("missing {key}"));
    let frame_for=|rt:&Runtime<State>,path:&str|rt.elements().into_iter()
        .find(|e|!e.exiting&&e.role=="code"&&path.starts_with(&(e.path.clone()+"/"))).expect("action is INSIDE its code card");
    let scroll_for=|rt:&Runtime<State>,path:&str|rt.elements().into_iter()
        .find(|e|!e.exiting&&e.key.as_deref()==Some("scroll")&&e.path.starts_with(&(path.to_owned()+"/"))).expect("the card's own horizontal scroll");
    for i in 0..3 {
        let actions=at(&rt,&format!("reply-code-actions-{i}"));
        let card=frame_for(&rt,&actions.path);
        let scroll=scroll_for(&rt,&card.path);
        let copy=at(&rt,&format!("reply-code-copy-{i}"));
        assert!((actions.rect[1]-card.rect[1]-7.0).abs()<0.3,"controls sit on the first row, not a strip above");
        assert!(actions.rect[0]>=card.rect[0]&&actions.rect[0]+actions.rect[2]<=card.rect[0]+card.rect[2]+0.5);
        assert!(actions.rect[1]+actions.rect[3]<=card.rect[1]+card.rect[3]+0.5);
        assert!(scroll.rect[2]>25.0,"narrow code still has a readable horizontal viewport");
        assert!(scroll.rect[0]+scroll.rect[2]<=actions.rect[0]+0.5,"code viewport never paints under controls: {:?} vs {:?}",scroll.rect,actions.rect);
        assert!(rt.layout_audit().iter().any(|a|a.path==copy.path&&a.centre_hits),"Copy can be pressed at its drawn centre");
        let badge=rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref()==Some("language")&&e.path.starts_with(&(card.path.clone()+"/")));
        if i==1 { assert!(badge.is_none());assert!((card.rect[0]+card.rect[2]-actions.rect[0]-actions.rect[2]-9.0).abs()<0.5); }
        else {
            let badge=badge.expect("code's language is still drawn");
            assert!(actions.rect[0]+actions.rect[2]<=badge.rect[0]+0.5,"the actions stand LEFT of the language");
            assert!((card.rect[0]+card.rect[2]-badge.rect[0]-badge.rect[2]-9.0).abs()<0.5,"the label keeps its seat");
            let middle=|r:[f32;4]|r[1]+r[3]/2.0;
            assert!((middle(copy.rect)-middle(badge.rect)).abs()<0.3,"Copy and the language share a middle: {:?} {:?}",copy.rect,badge.rect);
        }
    }
    let actions=at(&rt,"reply-code-actions-0");
    let card=frame_for(&rt,&actions.path);
    let scroll=scroll_for(&rt,&card.path);
    let long=rt.elements().into_iter().find(|e|e.text.as_deref().is_some_and(|t|t.starts_with("let long"))).unwrap();
    let before=long.rect;
    // Run a real horizontal gesture on the code's own viewport and make
    // sure the code moves under that viewport, not the pinned controls.
    rt.wheel_xy(scroll.rect[0]+scroll.rect[2]/2.0,scroll.rect[1]+scroll.rect[3]/2.0,-900.0,0.0);
    for _ in 0..16 {rt.frame(0.02);}
    let after=rt.elements().into_iter().find(|e|e.path==long.path).unwrap().rect;
    assert!(after[0]<before[0]-100.0,"the long line can actually scroll to later code");
    assert_eq!(at(&rt,"reply-code-actions-0").rect,actions.rect);
    // Native keeps the actions even for a complete page until its inline
    // page view is available. Tab order is the document order, with the
    // page before its own copy.
    let mut order=Vec::new();
    for _ in 0..40 {
        rt.key(rune::Key::Tab.into());rt.frame(0.016);
        if let Some(key)=rt.elements().into_iter().find(|e|e.focused).and_then(|e|e.key) {
            if key.starts_with("reply-code-copy-")||key.starts_with("reply-page-") {
                if key=="reply-page-2" {
                    // No profile exists in this test, so the real page
                    // action can only give its documented plain refusal.
                    rt.key(rune::Key::Enter.into());rt.frame(0.016);
                    assert_eq!(rt.state.status,"This page could not be opened. Its code is in the reply.");
                }
                order.push(key);
            }
        }
        if order.len()==4 {break;}
    }
    assert_eq!(order,["reply-code-copy-0","reply-code-copy-1","reply-page-2","reply-code-copy-2"]);
    rt.key(rune::Key::Enter.into());rt.frame(0.016);
    assert_eq!(clipboard.text().as_deref().map(|s| s.trim()),Some("<!DOCTYPE html><html><body>Page</body></html>"));
    // A new, still-arriving page remains code and never offers Open page.
    rt.update(|s,_|{s.draft.text="\x60\x60\x60html\n<!DOCTYPE html><html><body>Page</body></html>".into();s.off_the_queue=true;});
    rt.settle_all();rt.frame(0.016);rt.settle_all();rt.frame(0.016);
    assert!(rt.find("reply-page-0").is_none());
    let actions=at(&rt,"reply-code-actions-0");
    let card=frame_for(&rt,&actions.path);
    assert!(actions.rect[1]>=card.rect[1]&&actions.rect[1]+actions.rect[3]<=card.rect[1]+card.rect[3]+0.5);
}
#[test]
fn job229_code_actions_are_in_the_card_corner_and_leave_code_scrollable() {
    for width in [260.0,720.0] { for dark in [true,false] {code_corner(width,dark);} }
}

// ThreadItems.tsx:577–578, shell.css:10429–10436.
#[test]
fn job233_runtime_gap_is_a_mono_note_with_its_own_left_rule() {
    let mut s=State::default();
    s.draft.text="<truncated 99 bytes>".into();
    let mut rt=Box::new(Runtime::with_text(s,|s,_| reply_with(s,&s.draft.text,false,false,true,true,&Palette::new(true)),
        (720.0,400.0),Env::new(true,1.0),rune::text::TextSystem::new(look::BASE_FONTS,look::FAMILIES)));
    rt.frame(0.016);
    let all=rt.elements();
    let rail=all.iter().find(|e|e.key.as_deref()==Some("runtime-gap-0")).expect("gap is drawn");
    let note=all.iter().find(|e|e.text.as_deref()==Some("99 bytes the runtime did not keep")).unwrap();
    let style=note.text_style.unwrap();
    let l=crate::look::controls::Look::new(true);
    let px=l.t.px("text-mono-label");
    assert_eq!(style.family,l.ty.mono.family);
    assert!((style.size-px).abs() < 0.01);
    assert!((style.tracking-0.02*px).abs() < 0.01);
    assert_eq!(note.text_color,Some(l.c("text-muted")));
    assert!((note.rect[0]-rail.rect[0]-10.0).abs()<0.5,"left rule plus eight-point inset");
    assert!((note.rect[1]-rail.rect[1]-6.0).abs()<0.5,"six-point vertical inset");
    let edge=all.iter().find(|e|e.key.as_deref()==Some("runtime-gap-rule-0")).unwrap();
    assert_eq!(edge.rect[2],2.0);
    assert_eq!(edge.fill,l.c("border-control"));
}
