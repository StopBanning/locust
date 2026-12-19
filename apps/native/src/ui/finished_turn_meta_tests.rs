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

fn electron_trace_fonts() -> (rune::TextStyle, rune::TextStyle) {
    let rate: f32 = rule(".lc-turnfoot__trace").split_once("line-height: ")
        .unwrap().1.split_once(';').unwrap().0.parse().unwrap();
    let ui = token_px("text-description");
    let mono = token_px("text-mono-caption");
    assert_eq!(type_::BODY.size, ui);
    assert_eq!(RAIL_META.size, mono);
    (type_::BODY.lh(ui * rate), RAIL_META.lh(mono * rate))
}

fn last_baseline(e: &ElementInfo, font: rune::TextStyle) -> f32 {
    bottom(e) - rune::text::line_descent(font)
}


#[test]
fn the_finished_trace_keeps_order_type_and_six_point_separator_margins() {
    let _fonts = rune::text::with_families("Figtree", "Geist Mono");
    // CSS-only measurement: Thread.tsx:682–688; shell.css:12359–12369,15072–15097.
    let trace = rule(".lc-turnfoot__trace");
    let sep = rule(".lc-turnfoot__trace .lc-trace__seg:has(+ .lc-trace__seg)::after");
    assert!(trace.contains("line-height: 1.6;"));
    assert!(sep.contains("margin-inline: var(--lc-space-3);"));
    let gap = token_px("space-3");
    let (ui, mono) = electron_trace_fonts();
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
        for (name, word, next, font) in [("duration", duration, command, mono), ("commands", command, calls, ui), ("calls", calls, declined, ui)] {
            let dot = piece(&els, &format!("/{name}/dot"));
            assert_eq!(dot.text.as_deref(), Some("·"));
            assert_eq!(dot.text_color, Some(palette.color("text-muted")));
            near(dot.rect[0] - right(word), gap);
            near(next.rect[0] - right(dot), gap);
            // CSS's inherited unitless 1.6 acts separately on mono and UI.
            near(word.rect[3], font.line_px());
            near(last_baseline(word, font), last_baseline(dot, ui));
            // With no Copy button the last inline-block clips and its bottom
            // is the baseline (shell.css:12370–12373,15077–15082).
            let next_base = if name == "calls" { bottom(next) } else { last_baseline(next, ui) };
            near(last_baseline(word, font), next_base);
        }
        assert!(!els.iter().any(|e| e.key.as_deref() == Some("preview/trace-dots/1/declined/dot")));
    }
}

// case: wraps a turn's closing line by whole parts instead of cutting it at the Copy button
#[test]
fn the_closing_line_wraps_whole_parts_and_a_long_part_wraps_inside_itself() {
    let _fonts = rune::text::with_families("Figtree", "Geist Mono");
    // Electron main/the-thread-beside-the-browser-keeps-its-parts-whole.test.ts:34–40.
    let rule = rule(".lc-turnfoot__trace .lc-trace__seg:not(:first-child)");
    assert!(rule.contains("display: inline-block;") && rule.contains("max-width: 100%;"));
    let (ui, mono) = electron_trace_fonts();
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
        near(last_baseline(duration_dot, ui), last_baseline(elapsed, mono));
        near(command.rect[0], line.rect[0]);
        near(command.rect[1], bottom(elapsed).max(bottom(duration_dot))); // no extra flex gap on a new line
        near(command.rect[3], ui.line_px()); // still one whole part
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


const STOP_WORDS: [&str; 3] = ["stopped at 20s", "nothing was changed", "ran sleep 20 && echo done · it did not report"];

fn stopped_window(copy: bool, dark: bool, smoothing: FontSmoothing) -> Vec<ElementInfo> {
    let mut state = State::default();
    crate::scenes::reply_code_scene(&mut state);
    state.appearance = Some(dark);
    state.browser.initialized = true;
    let pane = state.ledger.as_mut().unwrap();
    let user = pane.items.remove(0);
    pane.items = vec![user];
    if copy {
        pane.items.push(ledger::Item::Assistant { item_id: "stop-reply".into(),
            text: "The check is still running.".into(), r#final: true });
    }
    pane.items.push(ledger::Item::Trace(Trace {
        segments: ["duration", "unchanged", "commands"].into_iter().zip(STOP_WORDS)
            .enumerate().map(|(i, (key, words))| Segment {
                key: key.into(), text: words.into(), tone: (i == 2).then(|| "amber".into()),
            }).collect(),
        ..Default::default()
    }));
    pane.snapshot.items.clone_from(&pane.items);
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = Box::new(Runtime::with_text(state, crate::view, (1219.0, 800.0), Env::new(dark, 1.0), fonts));
    rt.set_font_smoothing(smoothing);
    for _ in 0..20 { rt.frame(1.0 / 60.0); }
    rt.elements()
}

fn stopped_piece<'a>(els: &'a [ElementInfo], words: &str) -> &'a ElementInfo {
    els.iter().find(|e| !e.exiting && e.key.as_deref().is_some_and(|key| key.contains("/trace-words/"))
        && e.text.as_deref() == Some(words)).unwrap_or_else(|| panic!("no stopped footer part {words:?}"))
}

// Thread.tsx:682–688 and shell.css:12370–12373,15072–15097.
// In the actual 3f8b2e0b2 window the last amber box without Copy is clipped:
// its bottom aligns with the preceding text baseline (6.796875px lift at 1219px).
#[test]
fn a_stopped_footer_without_copy_aligns_the_amber_box_bottom() {
    let _fonts = rune::text::with_families("Figtree", "Geist Mono");
    let (ui, mono) = electron_trace_fonts();
    assert!(rule(".lc-trace__seg:last-child").contains("overflow: hidden;"));
    for dark in [true, false] {
        for smoothing in SMOOTH {
            let els = stopped_window(false, dark, smoothing);
            let [duration, unchanged, amber] = STOP_WORDS.map(|w| stopped_piece(&els, w));
            assert!(!els.iter().any(|e| e.key.as_deref().is_some_and(|key| key.contains("/trace-copy/"))));
            near(duration.rect[3], mono.line_px());
            near(amber.rect[3], ui.line_px());
            near(last_baseline(duration, mono), last_baseline(unchanged, ui));
            near(bottom(amber), last_baseline(unchanged, ui));
            assert!(unchanged.rect[1] - amber.rect[1] > ui.line_px() / 4.0,
                "the raised amber part must visibly lift from the ordinary UI words");
            assert_eq!(amber.text_color, Some(crate::look::tokens(dark).color("amber-text")));
        }
    }
}

// Thread.tsx:682–688 mounts Copy after all parts, even when its hover ink is
// hidden. The amber inline-block is then not :last-child and shares the text
// baseline rather than the bottom of its own box.
#[test]
fn a_stopped_footer_with_copy_aligns_the_amber_text_baseline() {
    let _fonts = rune::text::with_families("Figtree", "Geist Mono");
    let (ui, mono) = electron_trace_fonts();
    for dark in [true, false] {
        for smoothing in SMOOTH {
            let els = stopped_window(true, dark, smoothing);
            let [duration, unchanged, amber] = STOP_WORDS.map(|w| stopped_piece(&els, w));
            let copy = els.iter().find(|e| e.role == "button"
                && e.key.as_deref().is_some_and(|key| key.contains("/trace-copy/"))).expect("the real reply's Copy child");
            assert!(copy.focusable);
            assert_eq!(copy.label.as_deref(), Some("Copy this reply"));
            near(duration.rect[3], mono.line_px());
            near(last_baseline(duration, mono), last_baseline(unchanged, ui));
            near(amber.rect[1], unchanged.rect[1]);
            near(last_baseline(amber, ui), last_baseline(unchanged, ui));
        }
    }
}
