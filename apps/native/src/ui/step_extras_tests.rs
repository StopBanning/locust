//! A step line's outcomes ride the line (ActivityCard.tsx: `shownTrace.slice(1)` as `.lc-steps__extra` inside
//! `.lc-steps__line`, after `.lc-steps__text`, before the chevron), and a line that is itself the failure is amber
//! (`.lc-steps__text.is-amber`). Colin, 29 Nov 22:33: Rust hung "1 failed" under the row in a smaller, dimmer caption.
//! Electron has no test of this; this measures the drawn `thread-failed` scene against the rules it reads.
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
    crate::scenes::thread_failed_scene(&mut s);
    let mut rt = Runtime::new(s, crate::view, (1215.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.05);
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

fn said<'a>(els: &'a [rune::ElementInfo], words: &str) -> &'a rune::ElementInfo {
    els.iter().find(|e| e.text.as_deref() == Some(words)).unwrap_or_else(|| panic!("no {words:?} on screen"))
}

fn mid_y(e: &rune::ElementInfo) -> f32 {
    e.rect[1] + e.rect[3] / 2.0
}

#[test]
fn a_steps_failure_count_sits_on_its_line_after_the_words_in_the_lines_type_and_amber() {
    let line = rule(".lc-steps__line");
    assert!(line.contains("gap: var(--lc-space-3);"), "{line}");
    let extra = rule(".lc-steps__extra::before");
    assert!(extra.contains("content: '·';") && extra.contains("margin-right: var(--lc-space-3);"), "{extra}");
    assert!(SHELL_CSS.contains(".lc-steps__extra.is-amber {\n  color: var(--lc-amber-text);"), "the amber outcome's ink");
    let gap = token_px("space-3");
    let els = drawn();
    let words = said(&els, "Ran 2 commands");
    let failed = said(&els, "1 failed");
    // On the line, not under it: the same middle and the same type as the words.
    assert!((mid_y(failed) - mid_y(words)).abs() < 0.6, "1 failed at {:?}, the words at {:?}", failed.rect, words.rect);
    assert_eq!(failed.rect[3], words.rect[3], "the line's own type, not a smaller caption");
    // After the words: the dot `--lc-space-3` after them, the count `--lc-space-3` after the dot.
    let dot = els.iter().find(|e| e.text.as_deref() == Some("\u{b7}") && (mid_y(e) - mid_y(words)).abs() < 0.6).expect("the dot before it");
    // `::before` sets no font: the dot is the line's type too.
    assert_eq!(dot.rect[3], words.rect[3], "the dot in the line's type, not a smaller one");
    assert!((dot.rect[0] - (words.rect[0] + words.rect[2]) - gap).abs() < 0.6, "the dot at {:?}, the words at {:?}", dot.rect, words.rect);
    assert!((failed.rect[0] - (dot.rect[0] + dot.rect[2]) - gap).abs() < 0.6, "the count at {:?}, the dot at {:?}", failed.rect, dot.rect);
    let l = crate::look::controls::Look::new(true);
    assert_eq!(failed.text_color, Some(l.c("amber-text")), "amber, `.lc-steps__extra.is-amber`");
    assert_eq!(dot.text_color, Some(l.c("text-muted")), "the dot in its own muted ink (`::before`)");
    // Before the arrow, which still closes the line.
    let arrow = els.iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("fold-arrow/"))).find(|e| (mid_y(e) - mid_y(words)).abs() < 1.0).expect("the line's arrow");
    assert!(arrow.rect[0] > failed.rect[0] + failed.rect[2], "the arrow after the count");
}

#[test]
fn a_line_that_is_itself_the_failure_says_it_in_amber() {
    // `.lc-steps__text.is-amber`: a lone command that failed with a description reads "Failed to …" (stepsLine's tone).
    assert!(SHELL_CSS.contains(".lc-steps__text.is-amber,\n.lc-steps__extra.is-amber {"), "the words share the amber rule");
    let els = drawn();
    let l = crate::look::controls::Look::new(true);
    assert_eq!(said(&els, "Failed to build the release").text_color, Some(l.c("amber-text")));
    assert_eq!(said(&els, "Ran 2 commands").text_color, Some(l.c("text-muted")), "a line that only counts a failure stays muted");
}
