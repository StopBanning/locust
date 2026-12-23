//! The reported list and local file labels, mounted through the reply renderer.

use super::*;
use rune::{Env, Runtime};

const GEMINI: &str = include_str!("../../tests/fixtures/gemini-reply-fixture.md");
const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const FILE: &str = "file:///Users/person/voice-drive/run/wire.log#L8";

fn draw(body: &str, dark: bool) -> Runtime<(State, String, bool)> {
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    let mut rt = Runtime::with_text(
        (State::default(), body.to_owned(), dark),
        |(s, body, dark), _| reply_markdown_for_tests(s, body, &Palette::new(*dark)),
        (700.0, 3200.0),
        Env::new(dark, 1.0),
        fonts,
    );
    rt.frame(0.0);
    rt
}

// case: apps/desktop/src/renderer/src/components/ThreadItems.tsx:356–407; shell.css:16327–16347.
#[test]
fn geminis_nested_numbered_file_label_starts_beside_its_marker() {
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    let rt = draw(GEMINI, true);
    let elements = rt.elements();
    let phrase = |s: &str| elements.iter().find(|e| e.text.as_deref().is_some_and(|t| t.starts_with(s)))
        .unwrap_or_else(|| panic!("missing {s:?}"));
    let parent = phrase("Honest scores in the hand-over:");
    let file = phrase("proof.md (");
    let nested = elements.iter()
        .filter(|e| e.role == "listitem" && file.path.starts_with(&format!("{}/", e.path)))
        .max_by_key(|e| e.path.len()).unwrap();
    assert!(file.rect[0] > parent.rect[0], "the file row stays nested: {:?} versus {:?}", file.rect, parent.rect);
    let parent_item = elements.iter()
        .filter(|e| e.role == "listitem" && parent.path.starts_with(&format!("{}/", e.path)))
        .max_by_key(|e| e.path.len()).unwrap();
    assert!(nested.path.starts_with(&format!("{}/", parent_item.path)),
        "the nested item belongs to the third item: {:?} {:?}", nested.path, parent_item.path);
    assert!(elements.iter().any(|e| e.text.as_deref() == Some("3.") && e.path.starts_with(&format!("{}/", parent_item.path))));
    let marker = elements.iter().find(|e| e.text.as_deref() == Some("1.") && e.path.starts_with(&format!("{}/", nested.path)))
        .expect("the file row's own ordered marker");
    assert!(marker.rect[0] < file.rect[0], "outside marker precedes the label");
    assert!((marker.rect[1] - file.rect[1]).abs() < 0.51, "marker and the label start on one line: {:?} vs {:?}", marker.rect, file.rect);
    let file_ink = rt.instances.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH
        && i.rect[0] >= file.rect[0] - 1.0 && i.rect[0] < file.rect[0] + 15.0
        && i.rect[1] >= file.rect[1] - 1.0 && i.rect[1] < file.rect[1] + type_::REPLY_LIST.line_px())
        .count();
    assert!(file_ink > 0, "the first line really paints the start of the file name, not just a line box");
}

fn local_rule(property: &str) -> &str {
    let rule = CSS.split("\n.lc-linklabel {").last().expect("Electron's .lc-linklabel rule");
    rule.split('}').next().unwrap().split(';').find_map(|d| {
        let (name, value) = d.trim().split_once(':')?;
        (name == property).then(|| value.trim())
    }).unwrap_or_else(|| panic!("missing .lc-linklabel {property}"))
}

fn glyphs(rt: &Runtime<(State, String, bool)>, rect: [f32; 4]) -> Vec<&rune::render::Instance> {
    rt.instances.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH
        && i.rect[0] >= rect[0] - 1.0 && i.rect[0] < rect[0] + rect[2]
        && i.rect[1] >= rect[1] - 1.0 && i.rect[1] < rect[1] + rect[3]).collect()
}

// case: apps/desktop/src/renderer/src/components/ThreadItems.tsx:306–312; shell.css:16356–16362.
#[test]
fn gemini_file_link_is_quiet_mono_without_underline_and_hovers_the_path() {
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    assert_eq!(local_rule("font-family"), "var(--lc-font-mono)");
    assert_eq!(local_rule("border-bottom"), "0");
    let token = local_rule("color").strip_prefix("var(--lc-").unwrap().strip_suffix(')').unwrap();
    for dark in [true, false] {
        let source = format!("[wire.log]({FILE})\n\n[docs](https://example.com/guide)");
        let mut rt = draw(&source, dark);
        let el = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("wire.log")).expect("the painted file label");
        let ink = crate::look::tokens(dark).color(token);
        let glyphs = glyphs(&rt, el.rect);
        assert_eq!(glyphs.len(), "wire.log".len(), "only the file label is drawn");
        assert!(glyphs.iter().all(|g| [ink.premul(1.0), ink.premul_srgb(1.0)].iter().any(|c|
            c.iter().zip(g.fill).all(|(c, f)| (c - f).abs() < 0.002))), "file label uses Electron's secondary ink");
        let fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
        let mut expected = Runtime::with_text(
            (State::default(), "wire.log".to_owned(), dark),
            |(_, words, dark), _| {
                let font = type_::prose("standard");
                let scale: f32 = local_rule("font-size").strip_suffix("em").unwrap().parse().unwrap();
                let key = local_rule("color").strip_prefix("var(--lc-").unwrap().strip_suffix(')').unwrap();
                rune::rich(words.clone(), vec![rune::Span::new(0, words.len()).mono().size(font.size * scale)])
                    .font(font).color(crate::look::tokens(*dark).color(key)).w_full().exact_lines()
            },
            (700.0, 90.0), Env::new(dark, 1.0), fonts,
        );
        expected.frame(0.0);
        let glyph_sizes = |list: &[&rune::render::Instance]| list.iter().map(|g| [g.rect[0], g.rect[2], g.rect[3]]).collect::<Vec<_>>();
        let expected_glyphs = expected.instances.iter().filter(|g| g.params[1] == rune::render::KIND_GLYPH).collect::<Vec<_>>();
        assert_eq!(glyph_sizes(&glyphs), glyph_sizes(&expected_glyphs), "mono at the CSS's relative size");
        let file_right = glyphs.iter().map(|g| g.rect[0] + g.rect[2]).fold(el.rect[0], f32::max);
        let measured = file_right - el.rect[0];
        assert!(!rt.instances.iter().any(|i| i.params[1] == rune::render::KIND_RECT
            && i.rect[0] >= el.rect[0] - 1.0 && i.rect[0] < file_right
            && i.rect[1] > el.rect[1] && i.rect[1] < el.rect[1] + el.rect[3]
            && i.rect[2] > measured * 0.7), "no rule or chip behind the label");
        let x = el.rect[0] + measured / 2.0;
        let y = el.rect[1] + el.rect[3] / 2.0;
        rt.pointer_move(x, y);
        for _ in 0..100 { rt.frame(1.0 / 60.0); }
        assert_eq!(rt.help_tooltip().map(|(text, _)| text), Some(FILE), "hover names the actual destination");
        assert!(!rt.elements().iter().any(|e| e.role == "link" && e.key.as_deref() == Some(FILE)), "file label is not a primary link");
        let web = rt.elements().into_iter().find(|e| e.role == "link" && e.key.as_deref() == Some("https://example.com/guide")).expect("a web link still presses");
        assert_eq!(web.help.as_deref(), Some("example.com"), "web sites retain the host tooltip");
    }
}

const INLINE_LIST: &str = include_str!("../../tests/fixtures/gemini-inline-code-list.md");

fn painted_lines(rt: &Runtime<(State, String, bool)>, rect: [f32; 4]) -> Vec<[f32; 2]> {
    let mut boxes: Vec<_> = glyphs(rt, rect).iter().map(|g| [g.rect[1], g.rect[1] + g.rect[3]]).collect();
    boxes.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut bands = Vec::<[f32; 2]>::new();
    for [top, bottom] in boxes {
        if let Some(last) = bands.last_mut().filter(|last| top <= last[1]) {
            last[1] = last[1].max(bottom);
        } else {
            bands.push([top, bottom]);
        }
    }
    bands
}

// case: apps/desktop/src/renderer/src/components/ThreadItems.tsx:356–407;
// shell.css:16327–16343,16422–16430. A code chip's horizontal padding is not a
// tall text run: chip-bearing and plain wrapped list items keep the same leading.
#[test]
fn inline_code_keeps_the_list_markers_and_wrapped_lines_on_normal_leading() {
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    let mut rt = Runtime::with_text(
        (State::default(), INLINE_LIST.to_owned(), true),
        |(s, body, dark), _| reply_markdown_for_tests(s, body, &Palette::new(*dark)),
        (350.0, 800.0),
        Env::new(true, 1.0),
        fonts,
    );
    rt.frame(0.0);
    let els = rt.elements();
    let find = |prefix: &str| els.iter().find(|e| e.text.as_deref().is_some_and(|t| t.starts_with(prefix)))
        .unwrap_or_else(|| panic!("no mounted line starting {prefix:?}"));
    let item = |e: &rune::ElementInfo| els.iter().filter(|i| i.role == "listitem" && e.path.starts_with(&format!("{}/", i.path)))
        .max_by_key(|i| i.path.len()).unwrap();
    let no_code = painted_lines(&rt, find("Trade-offs (Sure):").rect);
    assert!(no_code.len() >= 2, "the control actually wraps: {no_code:?}");
    // Known difference (Colin, 23 Dec): a reply's list is set at the paragraph's size, not the body's 13.5, so its line
    // is the paragraph's own (`.lc-agentline p`: --lc-text-prose on 1.7).
    // Mixed faces can move the subpixel ascent/descent: compare actual glyph bands and
    // require every item's average line height within half a point of the CSS strut.
    let t = crate::look::tokens(true);
    let rule = CSS.split_once("\n.lc-agentline p {").unwrap().1.split_once('}').unwrap().0;
    assert!(rule.contains("font-size: var(--lc-text-prose)"), "{rule}");
    let leading: f32 = rule.split_once("line-height: ").unwrap().1.split(';').next().unwrap().trim().parse().unwrap();
    let ideal = t.px("text-prose") * leading;
    assert!((find("Sure:").rect[0] - find("Free key").rect[0] - t.px("space-5")).abs() < 0.05,
        "the Sure and Trade-offs bullets are indented from their parent, as shell.css:19224–19227");
    assert!(find("Free key").rect[1] < find("Sure:").rect[1] && find("Sure:").rect[1] < find("Trade-offs (Sure):").rect[1]);
    for prefix in ["Free key", "Sure:", "Trade-offs (Sure):", "Gemini CLI"] {
        let words = find(prefix);
        let bands = painted_lines(&rt, words.rect);
        let pitch = words.rect[3] / bands.len() as f32;
        assert!((pitch - ideal).abs() < 0.5, "{prefix}: {} drawn lines should advance by {ideal} points, not {pitch}: {bands:?}", bands.len());
        assert!(bands.windows(2).all(|l| ((l[1][0] - l[0][0]) - (no_code[1][0] - no_code[0][0])).abs() < 5.0),
            "{prefix}: wrapped lines use the same pitch as the unchipped control: {bands:?} vs {no_code:?}");
        let at = item(words);
        let marker = els.iter().find(|m| m.path.starts_with(&format!("{}/", at.path))
            && (m.key.as_deref() == Some("bullet") || matches!(m.text.as_deref(), Some("1." | "2."))))
            .expect("the item has a visible outside marker");
        let mark_y = if marker.key.as_deref() == Some("bullet") {
            marker.rect[1]
        } else {
            painted_lines(&rt, marker.rect).first().expect("the number has ink")[0]
        };
        assert!(mark_y >= words.rect[1] && mark_y < words.rect[1] + ideal && (mark_y - bands[0][0]).abs() < 9.0,
            "{prefix}: its marker and the first painted words are on one line: {mark_y} vs {bands:?}");
    }
}

// case: apps/desktop/src/renderer/src/shell.css:16310–16317 and :16422–16430.
// Horizontal code padding still makes room in the sentence; it no longer comes from making the
// two synthetic spaces tall.
#[test]
fn an_inline_code_chip_keeps_its_horizontal_room_without_raising_the_line() {
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    let rt = draw("X`a`X", true);
    let el = rt.elements().into_iter().find(|e| e.text.as_deref().is_some_and(|t| t.starts_with("X") && t.ends_with("X"))).unwrap();
    let mut ink = glyphs(&rt, el.rect);
    ink.sort_by(|a, b| a.rect[0].total_cmp(&b.rect[0]));
    let [left, code, right] = ink.as_slice() else { panic!("expected only X, a and X in the paragraph") };
    let css = CSS.split("\n.lc-code--inline {").skip(1).filter_map(|part| part.split('}').next()).find_map(|part| {
        let padding = part.split(';').find_map(|line| line.trim().strip_prefix("padding:"))?.trim();
        padding.split_whitespace().nth(1)?.strip_suffix("px")?.parse::<f32>().ok()
    }).unwrap();
    let gap_l = code.rect[0] - left.rect[0] - left.rect[2];
    let gap_r = right.rect[0] - code.rect[0] - code.rect[2];
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    let mut raw = Runtime::with_text((), |_, _| {
        let font = type_::prose("standard");
        let spans = vec![rune::Span::new(1, 2).mono().size(font.size * type_::REPLY_INLINE_CODE_SCALE)];
        rune::rich("XaX", spans).font(font).w_full().exact_lines()
    }, (700.0, 90.0), Env::new(true, 1.0), fonts);
    raw.frame(0.0);
    let mut bare: Vec<_> = raw.instances.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH).collect();
    bare.sort_by(|a, b| a.rect[0].total_cmp(&b.rect[0]));
    let [a, b, c] = bare.as_slice() else { panic!("probe paints X, a and X") };
    let border = type_::INLINE_CODE_BORDER;
    let want_l = b.rect[0] - a.rect[0] - a.rect[2] + css + border;
    let want_r = c.rect[0] - b.rect[0] - b.rect[2] + css + border;
    assert!((gap_l - want_l).abs() <= 1.0 && (gap_r - want_r).abs() <= 1.0,
        "the CSS's padding keeps neighboring prose out of the chip: {gap_l}/{gap_r} vs {want_l}/{want_r}");
    assert!((el.rect[3] - type_::prose("standard").line_px()).abs() < 0.05, "chip does not raise the paragraph's ordinary line");
}

// case: apps/desktop/src/renderer/src/components/ThreadItems.tsx:306–312. A local
// label in a paragraph with inline maths goes through the word row's own link
// wiring (wire_inline_links), and must stay a quiet label there too while a web
// link beside it presses.
#[test]
fn a_file_label_beside_inline_maths_stays_a_label_and_hovers_the_path() {
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    let source = format!("When $x^2 > 4$ holds, read [wire.log]({FILE}) and [docs](https://example.com/guide).");
    let mut rt = draw(&source, true);
    let elements = rt.elements();
    assert!(elements.iter().any(|e| e.role == "link" && e.key.as_deref() == Some("https://example.com/guide")),
        "the web link beside the maths still presses");
    assert!(!elements.iter().any(|e| e.role == "link" && e.key.as_deref() == Some(FILE)),
        "the file label beside the maths is not a primary link");
    let words = elements.iter().find(|e| e.text.as_deref().is_some_and(|t| t.contains("wire.log")))
        .expect("the painted line holding the file label");
    let at = words.text.as_deref().unwrap().find("wire.log").unwrap();
    let start = glyphs(&rt, words.rect).into_iter().map(|g| g.rect).nth(at).expect("the label's first glyph");
    rt.pointer_move(start[0] + start[2] / 2.0, start[1] + start[3] / 2.0);
    for _ in 0..100 { rt.frame(1.0 / 60.0); }
    assert_eq!(rt.help_tooltip().map(|(text, _)| text), Some(FILE), "hover names the actual destination");
}
