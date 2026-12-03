//! The live line's "step N of M" and its other asides, as ThreadItems.tsx draws them (Electron main 3f8b2e0b2):
//! with the turn's plan it is PlanPeek's control (`.lc-livestep__step.is-control`, a pill with a chevron, no separator,
//! ThreadItems.tsx:997-1009); any other aside is the line's note (`.lc-livestep__meta`, "· " before it), both in the
//! rail's mono caption (`.lc-rail__meta`). Rust drew " · step 2 of 3" in the label type for both. Every value is read
//! from shell.css/tokens.css and measured on the drawn `thread-plan` scene.
use super::*;
use rune::{Env, Runtime};

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS_CSS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

/// The last rule for exactly `selector`, up to its closing brace.
fn rule(selector: &str) -> &'static str {
    let at = SHELL_CSS.rfind(&format!("\n{selector} {{")).unwrap_or_else(|| panic!("shell.css has no {selector}"));
    let rest = &SHELL_CSS[at..];
    &rest[..rest.find('}').expect("a closed rule")]
}

/// A declaration's value; the last one, as CSS reads it (`.is-control` sets `padding: 0` and then its own).
fn decl<'a>(rule: &'a str, name: &str) -> &'a str {
    rule.lines().map(str::trim).filter_map(|l| l.strip_prefix(&format!("{name}:"))).last().unwrap_or_else(|| panic!("no {name} in {rule}")).trim().trim_end_matches(';')
}

fn px(v: &str) -> f32 {
    v.trim().trim_end_matches("px").parse().unwrap_or_else(|_| panic!("{v} is not px"))
}

fn token_px(name: &str) -> f32 {
    let at = TOKENS_CSS.find(&format!("--lc-{name}:")).unwrap_or_else(|| panic!("tokens.css has no {name}"));
    let rest = &TOKENS_CSS[at + name.len() + 6..];
    px(&rest[..rest.find(';').expect(";")])
}

fn drawn(build: fn(&mut State)) -> Vec<rune::ElementInfo> {
    let _clock = super::live_step_visibility_tests::Clock::fixed();
    let mut s = State::default();
    build(&mut s);
    let mut rt = Runtime::new(s, crate::view, (1215.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.05);
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

fn keyed<'a>(els: &'a [rune::ElementInfo], key: &str) -> &'a rune::ElementInfo {
    els.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key} on screen"))
}

// case: the control is a button with its label and aria-expanded
#[test]
fn a_planned_steps_place_is_electrons_pill_after_the_clock_with_no_separator() {
    let control = rule(".lc-livestep__step.is-control");
    let peek = rule(".lc-livestep__peek");
    assert_eq!(decl(peek, "margin-left"), "calc(-1 * var(--lc-space-4) + var(--lc-space-3))");
    assert_eq!(super::PEEK_ML, -token_px("space-4") + token_px("space-3"));
    assert_eq!(super::PEEK_GAP, px(decl(control, "gap")));
    let pad: Vec<f32> = decl(control, "padding").split_whitespace().map(px).collect();
    assert_eq!(pad, super::PEEK_PAD.to_vec(), "padding: top right bottom left");
    assert_eq!(decl(control, "border"), format!("{}px solid var(--lc-border-button)", super::PEEK_BORDER));
    assert_eq!(decl(control, "border-radius"), "999px");
    assert_eq!(super::PEEK_LEADING, decl(control, "line-height").parse::<f32>().unwrap());

    let els = drawn(with_the_full_card_out_of_view);
    let pill = keyed(&els, "live-step-peek");
    let words = keyed(&els, "live-step-peek-words");
    let chevron = keyed(&els, "live-step-peek-chevron");
    let clock = keyed(&els, "live-step-time");
    assert_eq!(words.text.as_deref(), Some("step 2 of 3"), "PlanPeek's label alone: no separator before it");
    assert_eq!(pill.role, "button");
    assert_eq!(pill.label.as_deref(), Some("Show the plan, step 2 of 3"));
    // After the clock by the row's gap less what `.lc-livestep__peek` takes back.
    let after = pill.rect[0] - (clock.rect[0] + clock.rect[2]);
    assert!((after - (token_px("space-4") + super::PEEK_ML)).abs() < 0.6, "the pill {after} after the clock");
    // The pill: its ring, its round ends, the words at its left padding and the chevron 3 after them.
    let l = crate::look::controls::Look::new(true);
    let ring = super::PEEK_BORDER;
    assert_eq!((pill.border_width, pill.border, pill.radius), (ring, l.c("border-button"), 999.0));
    // CSS's box: the ring, then the padding, then the words.
    let [top, right, _, left] = super::PEEK_PAD.map(|side| side + ring);
    assert!((words.rect[0] - pill.rect[0] - left).abs() < 0.6, "the words {:?} in the pill {:?}", words.rect, pill.rect);
    assert!((chevron.rect[0] - (words.rect[0] + words.rect[2]) - super::PEEK_GAP).abs() < 0.6, "the chevron after the words");
    assert!((pill.rect[0] + pill.rect[2] - (chevron.rect[0] + chevron.rect[2]) - right).abs() < 0.6, "the right padding");
    assert_eq!([chevron.rect[2], chevron.rect[3]], [10.0, 10.0], "PlanPeek's chevron-down at size 10");
    assert!(words.rect[1] - pill.rect[1] >= top - 0.01, "the top padding");
    // The rail's mono caption, muted, as the clock is (`font: inherit` from `.lc-rail__meta`), set at 1.4.
    assert_eq!(words.text_color, clock.text_color, "the clock's muted ink");
    let caption = token_px("text-mono-caption");
    assert!((words.rect[3] - caption * 1.4).abs() < 0.6, "the caption at line-height 1.4: {}", words.rect[3]);
}

// ThreadItems.tsx:933–949: keep measuring the original pill in the state that still draws it.
fn with_the_full_card_out_of_view(s: &mut State) {
    super::live_step_visibility_tests::seed(s);
    if let Some(pane) = s.ledger.as_mut() {
        pane.items.retain(|item| !matches!(item, ledger::Item::Plan { .. }));
    }
}

/// The same running step when the live line carries no plan list: its "step 2 of 3" is only an aside.
fn without_its_plan(s: &mut State) {
    super::live_step_visibility_tests::seed(s);
    if let Some(live) = s.ledger.as_mut().and_then(|pane| pane.snapshot.live.as_mut()) {
        live.plan = None;
    }
}

// case: no card without a plan: plain step words with no button or popover
#[test]
fn an_aside_with_no_plan_is_the_lines_note_one_gap_after_the_clock_in_its_caption() {
    let meta = rule(".lc-livestep__meta::before");
    assert!(meta.contains("content: '· ';"), "{meta}");
    let els = drawn(without_its_plan);
    let note = keyed(&els, "live-step-peek");
    let clock = keyed(&els, "live-step-time");
    assert_eq!(note.text.as_deref(), Some("· step 2 of 3"));
    assert_ne!(note.role, "button");
    let after = note.rect[0] - (clock.rect[0] + clock.rect[2]);
    assert!((after - token_px("space-4")).abs() < 0.6, "the note {after} after the clock");
    assert_eq!(note.rect[3], clock.rect[3], "the clock's own type, `.lc-rail__meta`");
    assert_eq!(note.text_color, clock.text_color);
}
