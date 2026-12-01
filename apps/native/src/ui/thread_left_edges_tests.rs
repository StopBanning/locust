//! The thread's left edges, as Electron lays a finished turn out (shell.css `.lc-thread__column .lc-agentline`,
//! `.lc-thread__column .lc-receipt__quiet`): a reply's words, its step rows ("Listed a folder, read a file", "Ran 2
//! commands") and the receipt's "Details" all start `--lc-space-6` (16) inside the column, the face hanging in the
//! gutter, and the turn's summary line on the column's own edge. Colin, 29 Nov: "Rows staggered". Electron has no test
//! of this; this measures the drawn `thread-steps` scene against the rules it reads.
use super::*;
use rune::{Env, Runtime};

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS_CSS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

fn rule(selector: &str) -> &'static str {
    let at = SHELL_CSS.rfind(&format!("\n{selector} {{")).unwrap_or_else(|| panic!("shell.css has no {selector}"));
    let rest = &SHELL_CSS[at..];
    &rest[..rest.find('}').expect("a closed rule")]
}

fn token_px(name: &str) -> f32 {
    let at = TOKENS_CSS.find(&format!("--lc-{name}:")).unwrap_or_else(|| panic!("tokens.css has no {name}"));
    let rest = &TOKENS_CSS[at + name.len() + 6..];
    rest[..rest.find("px").expect("px")].trim().parse().expect("a number")
}

fn drawn() -> Vec<rune::ElementInfo> {
    let mut s = State::default();
    crate::scenes::thread_steps_scene(&mut s);
    let mut rt = Runtime::new(s, crate::view, (1215.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.05);
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

fn left_of(els: &[rune::ElementInfo], starts: &str) -> f32 {
    els.iter()
        .find(|e| e.text.as_deref().is_some_and(|t| t.starts_with(starts)))
        .unwrap_or_else(|| panic!("no text starting {starts:?} on screen"))
        .rect[0]
}

#[test]
fn a_replys_words_its_step_rows_and_details_start_on_one_edge_16_inside_the_column() {
    // The words' edge: the face (24) and its gap (`--lc-space-4`) hang in the margin, so the words sit `--lc-space-6` in.
    let line = rule(".lc-thread__column .lc-agentline");
    assert!(line.contains("margin-left: calc(var(--lc-space-6) - 24px - var(--lc-space-4));"), "{line}");
    assert!(rule(".lc-thread__column .lc-receipt__quiet").contains("padding-left: var(--lc-space-6);"));
    let inset = token_px("space-6");
    let els = drawn();
    let words = left_of(&els, "I'll look at the project first.");
    for row in ["Listed a folder", "Planning the checks", "Now the tests and the lint.", "Ran 2 commands", "Both pass.", "Details"] {
        let x = left_of(&els, row);
        assert!((x - words).abs() < 0.6, "{row:?} starts at {x}, the reply's words at {words}");
    }
    // The turn's summary ("0s · ran 4 commands…") sits on the column's own edge, 16 left of the words.
    let summary = left_of(&els, "0s");
    assert!((words - summary - inset).abs() < 0.6, "the summary at {summary}, the words at {words}: {inset} apart");
}

#[test]
fn a_step_with_nothing_inside_is_the_same_line_without_its_chevron() {
    // `.lc-steps__line { padding: 2px 0; font-size: var(--lc-text-control) }`; `.is-static` changes only the cursor
    // and the hover ink. A lone thought that is only its headline ("Planning the checks") is such a line.
    let line = rule(".lc-steps__line");
    assert!(line.contains("padding: 2px 0;") && line.contains("font-size: var(--lc-text-control);"), "{line}");
    let els = drawn();
    let text_of = |starts: &str| els.iter().find(|e| e.text.as_deref().is_some_and(|t| t.starts_with(starts))).unwrap_or_else(|| panic!("no {starts}"));
    let lone = text_of("Planning the checks");
    let button = text_of("Ran 2 commands");
    assert_eq!(lone.rect[3], button.rect[3], "the same type and line as a step that opens");
    let control = crate::look::locust_type().control;
    assert_eq!(control.size, token_px("text-control"));
    // Its row is the words and 2 above and below, as the button form's.
    let row_of = |e: &rune::ElementInfo| &els[e.parent.expect("in a row")];
    assert!((row_of(lone).rect[3] - (lone.rect[3] + 2.0 * 2.0)).abs() < 0.6, "padding 2px 0: {:?}", row_of(lone).rect);
    assert_eq!(row_of(lone).rect[3], row_of(button).rect[3]);
}

#[test]
fn the_turns_closing_line_leads_with_its_time_in_the_mono_caption() {
    // `.lc-trace__seg:first-child { font-family: mono; font-size: --lc-text-mono-caption; color: --lc-text-secondary }`,
    // the rest at `.lc-turnfoot__trace`'s `--lc-text-description`, muted, `--lc-space-3` apart.
    let first = rule(".lc-trace__seg:first-child");
    assert!(first.contains("font-family: var(--lc-font-mono);") && first.contains("font-size: var(--lc-text-mono-caption);") && first.contains("color: var(--lc-text-secondary);"), "{first}");
    assert!(rule(".lc-trace").contains("gap: var(--lc-space-3);"));
    let els = drawn();
    let t = crate::look::tokens(true);
    let time = els.iter().find(|e| e.text.as_deref() == Some("0s")).expect("the time");
    assert_eq!(time.text_color, Some(t.color("text-secondary")));
    assert_eq!(RAIL_META.size, token_px("text-mono-caption"));
    let ran = els.iter().find(|e| e.text.as_deref().is_some_and(|w| w.starts_with("ran 4 commands"))).expect("what it ran");
    assert_eq!(ran.text_color, Some(t.color("text-muted")));
    let dot = els.iter().find(|e| e.text.as_deref() == Some("·") && (e.rect[1] - ran.rect[1]).abs() < 4.0).expect("the dot");
    let gap = token_px("space-3");
    assert!((dot.rect[0] - (time.rect[0] + time.rect[2]) - gap).abs() < 0.6, "the dot {gap} after the time");
    assert!((ran.rect[0] - (dot.rect[0] + dot.rect[2]) - gap).abs() < 0.6, "the words {gap} after the dot");
    assert_eq!(TRACE_GAP, gap);
}
