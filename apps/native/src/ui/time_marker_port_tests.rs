//! The time between turns against Electron at main 3f8b2e0b2: shell.css `.lc-timemark` (:2736-2753 at 3f8b2e0b2) and
//! the later rule that puts its words in the interface's face (:26075-26080); the rules are the same text in this
//! tree's shell.css, which the tests read. Electron has no test of its own for these; each test measures what its
//! stylesheet decides, through the marker as the conversation draws it.
use super::*;
use locust_core::time_marker::ThreadMarker;
use rune::Color;

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

/// A declaration as the cascade gives it: the last top-level rule, alone or in a list of selectors, that names
/// `selector` and sets `prop` (comments taken out, rules inside `@media` left aside).
fn css(selector: &str, prop: &str) -> String {
    let mut sheet = SHELL.to_owned();
    while let Some(open) = sheet.find("/*") {
        let close = sheet[open..].find("*/").map_or(sheet.len(), |c| open + c + 2);
        sheet.replace_range(open..close, "");
    }
    let mut found = None;
    let mut at = 0;
    while let Some(open) = sheet[at..].find('{').map(|o| at + o) {
        let head = sheet[at..open].trim();
        if head.starts_with('@') {
            // Skip the whole block, nested rules and all.
            let mut depth = 0;
            let mut end = open;
            for (k, c) in sheet[open..].char_indices() {
                match c {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            end = open + k;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            at = end + 1;
            continue;
        }
        let close = open + sheet[open..].find('}').unwrap();
        if head.split(',').any(|s| s.trim() == selector) {
            if let Some(value) = sheet[open + 1..close].split(';').map(str::trim).find_map(|d| d.strip_prefix(&format!("{prop}:"))) {
                found = Some(value.trim().to_owned());
            }
        }
        at = close + 1;
    }
    found.unwrap_or_else(|| panic!("no {prop} in {selector}"))
}

fn var(value: &str) -> Option<&str> {
    value.strip_prefix("var(--lc-")?.strip_suffix(')')
}

fn length(value: &str) -> f32 {
    if let Some(name) = var(value) {
        return length(&crate::look::tokens(true).raw(name));
    }
    if value == "0" { 0.0 } else { value.strip_suffix("px").unwrap_or_else(|| panic!("{value}")).parse().unwrap() }
}

fn colour(value: &str) -> Color {
    if let Some(name) = var(value) {
        return crate::look::tokens(true).color(name);
    }
    crate::look::parse_color(value).unwrap_or_else(|| panic!("{value} is not a colour"))
}

fn marker() -> ThreadMarker {
    ThreadMarker { before_item: 2, at: "2026-09-22T09:30:00.000Z".into(), minutes_in: 90, note: Some("waited 5 min".into()), elapsed: "1h 30m in".into(), day: None }
}

/// The marker between two turns, in a conversation 700 wide.
fn drawn() -> rune::Runtime<ThreadMarker> {
    let mut rt = rune::Runtime::with_text(
        marker(),
        |m, _| {
            col()
                .w_full()
                .child(el().key("above").w_full().h(10.0))
                .child(view(m, &Palette::new(true)).key("marker"))
                .child(el().key("below").w_full().h(10.0))
        },
        (700.0, 200.0),
        rune::Env::new(true, 1.0),
        { let _scope = rune::text::with_families("Figtree", "Geist Mono"); rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono")) },
    );
    rt.frame(0.0);
    rt
}

fn info(rt: &rune::Runtime<ThreadMarker>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

fn words(rt: &rune::Runtime<ThreadMarker>) -> rune::ElementInfo {
    let said = label_text(&marker());
    rt.elements().into_iter().find(|e| e.text.as_deref() == Some(said.as_str())).unwrap_or_else(|| panic!("no {said:?}"))
}

/// How wide `words` lay out at `px`, in the mono face or the UI face: the advance the layout gives them, which places
/// the glyphs. It comes from the fonts' own metrics alone, so it is the same on every platform; the glyphs' masks are
/// not (whole pixels, and on the Mac grown by font smoothing's dilation by an amount set by the ink), so a run of their
/// edges cannot stand for the words' width everywhere.
fn laid_width(words: &str, px: f32, mono: bool) -> f32 {
    let mut probe = rune::Runtime::with_text(
        (words.to_owned(), px, mono),
        |(words, px, mono): &(String, f32, bool), _| {
            let mut t = text(words.clone()).key("probe").font(rune::TextStyle { size: *px, ..type_::BODY }).no_wrap();
            if *mono {
                t = t.spans(vec![rune::Span::new(0, words.len()).mono()]);
            }
            row().child(t)
        },
        (900.0, 100.0),
        rune::Env::new(true, 1.0),
        { let _scope = rune::text::with_families("Figtree", "Geist Mono"); rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono")) },
    );
    probe.frame(0.0);
    probe.elements().into_iter().find(|e| e.key.as_deref() == Some("probe")).expect("the probe").rect[2]
}

// `.lc-timemark__text, .lc-connected { font-family: var(--lc-font-ui); font-size: 12px; letter-spacing: 0 }`
// (shell.css:26075-26080, over :2749-2753's mono caption): "sentences about the conversation, not machine output",
// muted, on the thread's line.
#[test]
fn the_time_between_turns_is_said_in_the_interfaces_twelve() {
    assert_eq!(css(".lc-timemark__text", "font-family"), "var(--lc-font-ui)");
    assert_eq!(css(".lc-timemark__text", "letter-spacing"), "0");
    let size = length(&css(".lc-timemark__text", "font-size"));
    let leading: f32 = crate::look::tokens(true).raw(var(&css("body", "line-height")).unwrap()).parse().unwrap();
    let rt = drawn();
    let said = words(&rt);
    assert_eq!(said.text_color, Some(colour(&css(".lc-timemark__text", "color"))), "muted");
    let r = said.rect;
    let over = |i: &&rune::render::Instance| i.rect[0] < r[0] + r[2] && i.rect[0] + i.rect[2] > r[0] && i.rect[1] < r[1] + r[3] && i.rect[1] + i.rect[3] > r[1];
    assert!(rt.instances.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH).any(|i| over(&i)), "the words draw");
    let text = label_text(&marker());
    let (ui, mono, half_off) = (laid_width(&text, size, false), laid_width(&text, size, true), laid_width(&text, size + 0.5, false));
    assert!((said.rect[2] - ui).abs() < 0.01, "at {size} in the interface's face: laid out {} against Electron's {ui}", said.rect[2]);
    assert!((ui - mono).abs() > 2.0, "the probe tells the faces apart: {ui} and {mono}");
    assert!((ui - half_off).abs() > 1.0, "the probe tells half a point apart: {ui} and {half_off}");
    assert!((said.rect[3] - size * leading).abs() < 0.6, "on the thread's {leading} line: {}", said.rect[3]);
}

// `.lc-timemark { gap: var(--lc-space-5); padding: var(--lc-space-3) 0 }` and `.lc-timemark__line { flex: 1; height:
// 1px; background: var(--lc-border-hairline) }` (shell.css:2736-2747): a hairline each side, 12 from the words, and 6
// above and below.
#[test]
fn the_marker_keeps_twelve_from_each_hairline_and_six_above_and_below() {
    let gap = length(&css(".lc-timemark", "gap"));
    let pad: Vec<f32> = css(".lc-timemark", "padding").split_whitespace().map(length).collect();
    assert_eq!(pad.len(), 2);
    let rt = drawn();
    let (above, marker, below) = (info(&rt, "above").rect, info(&rt, "marker").rect, info(&rt, "below").rect);
    let said = words(&rt).rect;
    assert!((said[1] - marker[1] - pad[0]).abs() < 0.01, "{} above the words: {marker:?} {said:?}", pad[0]);
    assert!((marker[1] + marker[3] - (said[1] + said[3]) - pad[0]).abs() < 0.01, "{} under the words", pad[0]);
    assert!((marker[1] - (above[1] + above[3])).abs() < 0.01 && (below[1] - (marker[1] + marker[3])).abs() < 0.01, "no margin of its own");
    let hairline = colour(&css(".lc-timemark__line", "background"));
    let lines: Vec<rune::ElementInfo> = rt.elements().into_iter().filter(|e| (e.rect[3] - 1.0).abs() < 0.01 && e.rect[2] > 20.0).collect();
    assert_eq!(lines.len(), 2, "a hairline each side");
    for line in &lines {
        assert_eq!(line.fill, hairline, "a hairline");
    }
    assert!((said[0] - (lines[0].rect[0] + lines[0].rect[2]) - gap).abs() < 0.01, "{gap} from the first line");
    assert!((lines[1].rect[0] - (said[0] + said[2]) - gap).abs() < 0.01, "{gap} to the second");
    assert!((lines[0].rect[2] - lines[1].rect[2]).abs() < 0.01, "the lines share what is left");
    assert!((lines[0].rect[0] - pad[1]).abs() < 0.01 && (lines[1].rect[0] + lines[1].rect[2] - (700.0 - pad[1])).abs() < 0.01, "edge to edge");
}
