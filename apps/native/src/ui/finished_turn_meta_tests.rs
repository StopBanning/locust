//! The real messages column, measured with the same recorded trace at two widths.
use super::*;
use locust_core::activity_trace::{Segment, Trace};
use rune::{ElementInfo, Env, FontSmoothing, Runtime};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");
const SMOOTH: [FontSmoothing; 2] = [FontSmoothing::On, FontSmoothing::Off];

fn rule(selector: &str) -> &'static str {
    CSS.rsplit_once(&format!("\n{selector} {{")).unwrap().1.split('}').next().unwrap()
}

fn token_px(name: &str) -> f32 {
    TOKENS.split_once(&format!("--lc-{name}:")).unwrap().1.split("px;").next().unwrap().trim().parse().unwrap()
}

fn draw(width: f32, smoothing: FontSmoothing, command: &str) -> Vec<ElementInfo> {
    let _fonts = rune::text::with_families("Figtree", "Geist Mono");
    let trace = Trace {
        segments: [
            ("duration", "42s", None),
            ("commands", command, None),
            ("calls", "4 other tool calls", None),
            ("declined", "1 declined", Some("amber")),
        ].into_iter().map(|(key, words, tone)| Segment {
            key: key.into(), text: words.into(), tone: tone.map(str::to_owned),
        }).collect(),
        ..Default::default()
    };
    let items = vec![ledger::Item::User("Check the build".into()), ledger::Item::Trace(trace)];
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = Runtime::with_text((State::default(), items),
        |(s, items), _| message_column(items, "Codec", &Palette::new(true), s),
        (width, 480.0), Env::new(true, 1.0), fonts);
    rt.set_font_smoothing(smoothing);
    rt.frame(0.0);
    let els = rt.elements();
    els
}

fn piece<'a>(els: &'a [ElementInfo], suffix: &str) -> &'a ElementInfo {
    let stem = if suffix.ends_with("/words") { "trace-words" } else if suffix.ends_with("/dot") { "trace-dots" } else { "trace" };
    let key = format!("preview/{stem}/1{suffix}");
    els.iter().find(|e| e.key.as_deref() == Some(key.as_str())).unwrap_or_else(|| panic!("Missing {key}"))
}

fn right(e: &ElementInfo) -> f32 { e.rect[0] + e.rect[2] }
fn bottom(e: &ElementInfo) -> f32 { e.rect[1] + e.rect[3] }
fn near(a: f32, b: f32) { assert!((a - b).abs() < 0.6, "{a} vs {b}"); }

#[test]
fn the_finished_trace_keeps_order_type_and_six_point_separator_margins() {
    // CSS-only measurement: Thread.tsx:682–688; shell.css:12359–12369,15072–15097.
    let trace = rule(".lc-turnfoot__trace");
    let sep = rule(".lc-turnfoot__trace .lc-trace__seg:has(+ .lc-trace__seg)::after");
    assert!(trace.contains("line-height: 1.6;"));
    assert!(sep.contains("margin-inline: var(--lc-space-3);"));
    let gap = token_px("space-3");
    let body_line = token_px("text-description") * 1.6;
    for smoothing in SMOOTH {
        let els = draw(880.0, smoothing, "ran cargo check");
        let duration = piece(&els, "/duration/words");
        let command = piece(&els, "/commands/words");
        let calls = piece(&els, "/calls/words");
        let declined = piece(&els, "/declined/words");
        let palette = crate::look::tokens(true);
        assert_eq!(duration.text.as_deref(), Some("42s"));
        assert_eq!(duration.text_color, Some(palette.color("text-secondary")));
        assert_eq!(command.text_color, Some(palette.color("text-muted")));
        assert_eq!(declined.text_color, Some(palette.color("amber-text")));
        assert_eq!(declined.text.as_deref(), Some("1 declined"));
        for (name, word, next) in [("duration", duration, command), ("commands", command, calls), ("calls", calls, declined)] {
            let dot = piece(&els, &format!("/{name}/dot"));
            assert_eq!(dot.text.as_deref(), Some("·"));
            assert_eq!(dot.text_color, Some(palette.color("text-muted")));
            near(dot.rect[0] - right(word), gap);
            near(next.rect[0] - right(dot), gap);
            near(word.rect[3], body_line);
            near(word.rect[1], next.rect[1]);
        }
        assert!(!els.iter().any(|e| e.key.as_deref() == Some("preview/trace-dots/1/declined/dot")));
    }
}

// case: wraps a turn's closing line by whole parts instead of cutting it at the Copy button
#[test]
fn the_closing_line_wraps_whole_parts_and_a_long_part_wraps_inside_itself() {
    // Electron main/the-thread-beside-the-browser-keeps-its-parts-whole.test.ts:34–40.
    let rule = rule(".lc-turnfoot__trace .lc-trace__seg:not(:first-child)");
    assert!(rule.contains("display: inline-block;") && rule.contains("max-width: 100%;"));
    for smoothing in SMOOTH {
        let wide = draw(880.0, smoothing, "ran cargo check");
        let first = piece(&wide, "/duration");
        let second = piece(&wide, "/commands");
        // Each segment fits alone, but the two segments cannot share one line.
        let narrowed = first.rect[2].max(second.rect[2]) + 2.0 * piece(&wide, "").rect[0] + 2.0;
        let els = draw(narrowed, smoothing, "ran cargo check");
        let line = piece(&els, "");
        let elapsed = piece(&els, "/duration/words");
        let duration_dot = piece(&els, "/duration/dot");
        let command = piece(&els, "/commands/words");
        near(duration_dot.rect[1], elapsed.rect[1]);
        near(command.rect[0], line.rect[0]);
        near(command.rect[1], bottom(elapsed)); // no extra flex gap on a new line
        near(command.rect[3], elapsed.rect[3]); // still one whole part
        assert!(right(command) <= right(line) + 0.6);

        let long = draw(175.0, smoothing, "ran cargo check against the engine and also against the window fixtures");
        let line = piece(&long, "");
        let command = piece(&long, "/commands/words");
        let dot = piece(&long, "/commands/dot");
        assert!(command.rect[3] > elapsed.rect[3] * 1.5, "oversize part needs more than one line");
        near(bottom(command), bottom(dot));
        assert!(right(dot) <= right(line) + 0.6, "long part plus dot must fit in the column");
    }
}
