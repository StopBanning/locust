//! The suggested-task card as Electron lays it out (NextSteps.tsx and shell.css `.lc-nextsteps*`, 6961-7029): ONE box
//! at most 560 wide, its head row and every task inside it, the buttons at the right, Do it here a ghost button.
//! Electron has no test of the card's layout, so each test measures what the drawn card does against the rule it reads.
use super::*;
use rune::{Env, Runtime};

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS_CSS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

/// The declarations of one rule of shell.css, from its selector to the closing brace: the LAST rule of that selector,
/// the one the cascade keeps where a later one restates a property (`.lc-iconbutton` at 248 is 26 square, at 17792 28).
fn rule(selector: &str) -> &'static str {
    let at = SHELL_CSS.rfind(&format!("\n{selector} {{")).unwrap_or_else(|| panic!("shell.css has no {selector}"));
    let rest = &SHELL_CSS[at..];
    &rest[..rest.find('}').expect("a closed rule")]
}

/// The px numbers of `property` in `selector`'s rule, in order (`padding: 11px 14px 12px` is [11, 14, 12]).
fn px(selector: &str, property: &str) -> Vec<f32> {
    let body = rule(selector);
    let line = body
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with(&format!("{property}:")))
        .unwrap_or_else(|| panic!("{selector} sets no {property}: {body}"));
    line[property.len() + 1..]
        .trim_end_matches(';')
        .split_whitespace()
        .filter_map(|w| w.strip_suffix("px"))
        .map(|n| n.parse().expect("a number"))
        .collect()
}

/// tokens.css's px value for a `--lc-*` custom property.
fn token_px(name: &str) -> f32 {
    let needle = format!("{name}:");
    let at = TOKENS_CSS.find(&needle).unwrap_or_else(|| panic!("tokens.css has no {name}"));
    let rest = &TOKENS_CSS[at + needle.len()..];
    rest[..rest.find("px").expect("px")].trim().parse().expect("a number")
}

/// tokens.css's `--lc-text-body`, the size the card's words inherit from the reply around them.
fn text_body() -> f32 {
    token_px("--lc-text-body")
}

const REPLY: &str = "Done.\n\n<locust-next>\nFirst one :: A single line.\nSecond one :: Another single line.\n</locust-next>";

/// The thread of a finished reply that suggests two tasks, `width` wide, dark, nothing else running.
fn card(width: f32) -> Vec<rune::ElementInfo> {
    let mut s = State::default();
    crate::scenes::ledger_scene(&mut s, false, false);
    let pane = s.ledger.as_mut().expect("a conversation");
    pane.items = vec![
        ledger::Item::User("Clean up.".into()),
        ledger::Item::Assistant { item_id: "reply-next".into(), r#final: true, text: REPLY.into() },
    ];
    pane.snapshot.running = false;
    pane.after_tip = None;
    s.flight = None;
    let mut rt = Runtime::new(s, crate::view, (width, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.05);
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

fn keyed<'a>(els: &'a [rune::ElementInfo], prefix: &str, idx: Option<usize>) -> &'a rune::ElementInfo {
    els.iter()
        .find(|e| {
            e.key.as_deref().is_some_and(|k| k.starts_with(prefix) && idx.is_none_or(|i| k.ends_with(&format!("-{i}"))))
        })
        .unwrap_or_else(|| panic!("no element keyed {prefix}…{idx:?}"))
}

fn with_text<'a>(els: &'a [rune::ElementInfo], text: &str) -> &'a rune::ElementInfo {
    els.iter().find(|e| e.text.as_deref() == Some(text)).unwrap_or_else(|| panic!("no text {text:?} on screen"))
}

fn near(a: f32, b: f32, what: &str) {
    assert!((a - b).abs() < 0.6, "{what}: {a} where Electron's rule gives {b}");
}

#[test]
fn the_card_is_one_box_at_most_560_wide_with_the_tasks_drawn_inside_it_not_boxed_again() {
    // .lc-nextsteps { max-width: 560px; border: 1px solid var(--lc-border-card); background: var(--lc-bg-raised) }
    let max = px(".lc-nextsteps", "max-width")[0];
    assert!(!rule(".lc-nextstep").contains("border:") && !rule(".lc-nextstep").contains("background"), "a task has no box of its own");
    let els = card(1200.0);
    let t = crate::look::tokens(true);
    let boxed = keyed(&els, "next-steps-", None);
    near(boxed.rect[2], max, "the box's width in a wide thread");
    assert_eq!(boxed.fill, t.color("bg-raised"));
    assert_eq!(boxed.border, t.color("border-card"));
    for idx in 0..2 {
        let task = keyed(&els, "next-step-", Some(idx));
        assert!(task.key.as_deref().is_some_and(|k| !k.starts_with("next-step-here") && !k.starts_with("next-step-start") && !k.starts_with("next-step-away")));
        assert_eq!(task.fill.a, 0.0, "task {idx} is not filled: the box's fill shows through");
        // .lc-nextstep + .lc-nextstep { border-top: 1px solid var(--lc-border-card) }: the first task has no line.
        if idx == 0 {
            assert_eq!(task.border_width, 0.0, "the first task draws no ring");
        } else {
            assert_eq!(task.border, t.color("border-card"));
        }
        // Inside the box, edge to edge (the box's 1px border aside).
        near(task.rect[0], boxed.rect[0] + 1.0, "a task's left edge");
        near(task.rect[2], boxed.rect[2] - 2.0, "a task's width");
    }
}

#[test]
fn the_head_row_and_each_task_sit_on_electrons_padding() {
    // .lc-nextsteps__head { padding: 9px 14px }, .lc-nextstep { padding: 11px 14px 12px }, .lc-nextstep__words { gap: 3px }
    let head = px(".lc-nextsteps__head", "padding");
    let task = px(".lc-nextstep", "padding");
    let gap = px(".lc-nextstep__words", "gap")[0];
    let els = card(1200.0);
    let boxed = keyed(&els, "next-steps-", None);
    let count = with_text(&els, "2 suggested tasks");
    near(count.rect[0], boxed.rect[0] + 1.0 + head[1], "the count's left edge");
    near(count.rect[1], boxed.rect[1] + 1.0 + head[0], "the count's top");
    let first = keyed(&els, "next-step-", Some(0));
    // The head's 9px under the count, then its 1px card line, then the task.
    near(first.rect[1], count.rect[1] + count.rect[3] + head[0] + 1.0, "the first task's top");
    let title = with_text(&els, "First one");
    near(title.rect[0], first.rect[0] + task[1], "the title's left edge");
    near(title.rect[1], first.rect[1] + task[0], "the title's top");
    let brief = with_text(&els, "A single line.");
    near(brief.rect[1], title.rect[1] + title.rect[3] + gap, "the brief, 3 under the title");
    let start = keyed(&els, "next-step-start-", Some(0));
    near(first.rect[1] + first.rect[3], start.rect[1] + start.rect[3] + task[2], "the task's 12px under its buttons");
}

#[test]
fn the_buttons_sit_at_the_right_6_apart_and_the_cross_at_the_top_right() {
    // .lc-nextstep__actions { justify-content: flex-end; gap: 6px }; .lc-nextstep { padding: … 14px … }
    assert!(rule(".lc-nextstep__actions").contains("justify-content: flex-end;"));
    let gap = px(".lc-nextstep__actions", "gap")[0];
    let pad_x = px(".lc-nextstep", "padding")[1];
    let size = px(".lc-iconbutton", "width")[0];
    let els = card(1200.0);
    let boxed = keyed(&els, "next-steps-", None);
    let right = boxed.rect[0] + boxed.rect[2] - 1.0 - pad_x;
    for idx in 0..2 {
        let start = keyed(&els, "next-step-start-", Some(idx));
        let here = keyed(&els, "next-step-here-", Some(idx));
        near(start.rect[0] + start.rect[2], right, "Start's right edge");
        near(here.rect[0] + here.rect[2] + gap, start.rect[0], "Do it here, 6 before Start");
        let away = keyed(&els, "next-step-away-", Some(idx));
        near(away.rect[2], size, "the cross's width");
        near(away.rect[0] + away.rect[2], right, "the cross's right edge");
        let task = keyed(&els, "next-step-", Some(idx));
        // Under the task's 1px top line from the second task on (`.lc-nextstep + .lc-nextstep`), then its padding.
        let line = if idx > 0 { 1.0 } else { 0.0 };
        near(away.rect[1], task.rect[1] + line + px(".lc-nextstep", "padding")[0], "the cross at the task's top (align-self: start)");
        let title=els.iter().find(|e| e.text.as_ref().is_some_and(|_|e.rect[0]>=task.rect[0]&&e.rect[1]>=task.rect[1]&&e.rect[1]<away.rect[1]+away.rect[3]/2.0
            && e.rect[0]+e.rect[2]<=away.rect[0])).expect("the first title line beside the cross");
        near(title.rect[1]+title.rect[3]/2.0,away.rect[1]+away.rect[3]/2.0,"the title and cross share the first line centre");
    }
}

#[test]
fn do_it_here_is_a_ghost_button_and_start_a_bordered_one() {
    // .lc-nextstep__here { border-color: transparent; background: transparent } over .lc-button.
    let here_rule = rule(".lc-nextstep__here");
    assert!(here_rule.contains("border-color: transparent;") && here_rule.contains("background: transparent;"), "{here_rule}");
    let els = card(1200.0);
    let t = crate::look::tokens(true);
    let here = keyed(&els, "next-step-here-", Some(0));
    assert_eq!((here.fill.a, here.border.a), (0.0, 0.0), "Do it here: no fill, no border");
    let start = keyed(&els, "next-step-start-", Some(0));
    assert_eq!((start.fill, start.border), (t.color("bg-control"), t.color("border-control")), "Start: .lc-button");
}

#[test]
fn the_cards_words_are_the_replys_inherited_size_and_the_title_is_weight_500() {
    // No rule of .lc-nextsteps* sets a font-size: they inherit the reply's --lc-text-body on --lc-leading-prose.
    for sel in [".lc-nextsteps", ".lc-nextsteps__count", ".lc-nextstep__title", ".lc-nextstep__brief"] {
        assert!(!rule(sel).contains("font-size"), "{sel} sets no size of its own");
    }
    assert!(rule(".lc-nextstep__title").contains("font-weight: 500;"));
    let body = text_body();
    let els = card(1200.0);
    near(with_text(&els, "2 suggested tasks").rect[3], body * type_::LEADING, "the count's line");
    near(with_text(&els, "First one").rect[3], body * type_::LEADING, "the title's line");
    near(with_text(&els, "A single line.").rect[3], body * 1.45, "the brief's line");
    assert_eq!(TITLE.weight, 500.0);
    assert_eq!(WORDS.size, body);
}

#[test]
fn start_button_includes_its_two_pixel_border_and_draws_at_full_opacity_in_thread_next() {
    // shell.css:686-699 at 3f8b2e0b2: `.lc-button` is `height: 30px; padding: 0 var(--lc-space-5); border: 1px solid`,
    // so under `box-sizing: border-box` its outer width is text + 2*padding + 2*border, and in thread-next it renders
    // enabled at opacity 1.0 as Electron does.
    let btn_rule = rule(".lc-button");
    assert!(btn_rule.contains("padding: 0 var(--lc-space-5);"), "{btn_rule}");
    let pad_x = token_px("--lc-space-5");
    let border = px(".lc-button", "border")[0];
    let height = px(".lc-button", "height")[0];
    let els = card(1200.0);
    let start = keyed(&els, "next-step-start-", Some(0));
    let start_text = with_text(&els, "Start");
    near(start.rect[2], start_text.rect[2] + 2.0 * pad_x + 2.0 * border, "Start width with left and right borders");
    near(start.rect[3], height, "Start height");
    assert_eq!(start.opacity, 1.0, "Start renders enabled (full opacity) in thread-next");
    let here = keyed(&els, "next-step-here-", Some(0));
    let here_text = with_text(&els, "Do it here");
    near(here.rect[2], here_text.rect[2] + 2.0 * pad_x + 2.0 * border, "Do it here width with transparent border");
    near(here.rect[3], height, "Do it here height");
    assert_eq!(here.opacity, 1.0, "Do it here renders enabled (full opacity) in thread-next");
}

// case: NextSteps.tsx:58–61; shell.css:686–713 — Start's ring at rest, hover, press and disabled.
#[test]
fn start_draws_electrons_border_in_each_state() {
    let css = |selector, property: &str| {
        rule(selector).lines().find_map(|line| line.trim().strip_prefix(property))
            .unwrap().trim().trim_end_matches(';')
    };
    fn token(value: &str) -> &str { value.split("var(--lc-").nth(1).unwrap().split(')').next().unwrap() }
    let border = px(".lc-button", "border")[0];
    let rest = token(css(".lc-button", "border:"));
    let hover = token(css(".lc-button:hover:not(:disabled)", "border-color:"));
    let opacity: f32 = css(".lc-button:disabled", "opacity:").parse().unwrap();
    let scale: f32 = css(".lc-button:active:not(:disabled)", "transform:")
        .strip_prefix("scale(").unwrap().strip_suffix(')').unwrap().parse().unwrap();
    for dark in [true, false] {
        let mut s = State::default();
        crate::scenes::thread_next_scene(&mut s);
        s.appearance = Some(dark);
        let mut rt = Runtime::new(s, crate::view, (1200.0, 900.0), Env::new(dark, 1.0));
        let settle = |rt: &mut Runtime<State>| {
            for _ in 0..20 { rt.frame(0.025); }
        };
        let button = |rt: &Runtime<State>| keyed(&rt.elements(), "next-step-start-", Some(0)).clone();
        let color = |name| crate::look::tokens(dark).color(name);
        settle(&mut rt);
        let initial = button(&rt);
        assert!(initial.focusable);
        assert_eq!((initial.border_width, initial.border, initial.opacity), (border, color(rest), 1.0), "resting Start");
        let (x, y) = rt.find(initial.key.as_ref().unwrap()).unwrap();
        rt.pointer_move(x, y);
        settle(&mut rt);
        let over = button(&rt);
        assert_eq!(over.border_width, border, "hover width");
        assert!((over.border.a - color(hover).a).abs() < 0.001
            && (over.border.r - color(hover).r).abs() < 0.001
            && (over.border.g - color(hover).g).abs() < 0.001
            && (over.border.b - color(hover).b).abs() < 0.001, "hover border {:?}, expected {:?}", over.border, color(hover));
        rt.pointer_down(x, y);
        settle(&mut rt);
        let down = button(&rt);
        assert_eq!((down.border_width, down.border), (border, over.border), "pressed keeps the hover border");
        assert!((down.scale - scale).abs() < 0.002, "pressed scale {}", down.scale);

        // Go outside before releasing: dark/light paint checks never start a conversation.
        rt.pointer_move(2.0, 300.0);
        rt.pointer_up(2.0, 300.0);
        rt.update(|s, _| { s.demo = false; s.route_can_run = false; });
        settle(&mut rt);
        let disabled = button(&rt);
        assert!(!disabled.focusable);
        let (x, y) = rt.find(disabled.key.as_ref().unwrap()).unwrap();
        rt.pointer_move(x, y);
        settle(&mut rt);
        let disabled = button(&rt);
        assert_eq!((disabled.border_width, disabled.border, disabled.opacity), (border, color(rest), opacity), "disabled Start cannot acquire a hover border");
    }
}
