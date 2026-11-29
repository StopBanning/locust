//! The thread's text, sized as Electron sizes it (rows 26 and 39 of Colin's 28 Nov look): a reply's paragraphs,
//! headings, code, lists and quotes (`.lc-agentline` and the rules under it, shell.css), the person's message
//! (`.lc-bubble`), and the column (`.lc-thread__column`, `--lc-thread-max-width`, `--lc-thread-turn-gap`). Every number
//! is measured off the drawn window's own elements and checked against Electron's stylesheet, read here, never against
//! the constants under test.

use super::*;

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS_CSS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

/// The declarations of the first rule in `css` whose selector line is exactly `selector`, after `after` if given.
fn rule(css: &'static str, selector: &str, after: usize) -> &'static str {
    let head = format!("\n{selector} {{");
    let at = css[after..].find(&head).map(|i| after + i).unwrap_or_else(|| panic!("no {selector} rule"));
    let body = &css[at + head.len()..];
    &body[..body.find('}').expect("a closed rule")]
}

/// The value of `property` in a rule's declarations.
fn value<'a>(decls: &'a str, property: &str) -> &'a str {
    decls
        .lines()
        .map(str::trim)
        .find_map(|l| l.strip_prefix(&format!("{property}:")))
        .map(|v| v.trim().trim_end_matches(';').trim())
        .unwrap_or_else(|| panic!("no {property} in {decls}"))
}

fn number(v: &str) -> f32 {
    v.trim_end_matches("px").trim_end_matches("em").trim_end_matches('%').trim().parse().unwrap_or_else(|_| panic!("not a number: {v}"))
}

/// A token from tokens.css: the root's, or the one a `data-replysize` block sets.
fn token(name: &str, size: Option<&str>) -> f32 {
    let css = match size {
        None => TOKENS_CSS,
        Some(size) => {
            let head = format!(":root[data-replysize='{size}'] {{");
            let at = TOKENS_CSS.find(&head).unwrap_or_else(|| panic!("no {size} block"));
            &TOKENS_CSS[at..at + TOKENS_CSS[at..].find('}').unwrap()]
        }
    };
    let line = format!("--lc-{name}:");
    let at = css.find(&line).unwrap_or_else(|| panic!("no --lc-{name}"));
    number(css[at + line.len()..].split(';').next().unwrap())
}

/// The last rule for `selector` in shell.css that sets `property`: the one a browser applies (shell.css restates
/// `.lc-code`, `.lc-list` and `.lc-heading` further down, and groups some of them in rules that set other things).
fn last_rule(selector: &str, property: &str) -> &'static str {
    let head = format!("\n{selector} {{");
    let mut found = None;
    let mut from = 0;
    while let Some(i) = SHELL_CSS[from..].find(&head) {
        let decls = rule(SHELL_CSS, selector, from + i);
        if decls.lines().any(|l| l.trim().starts_with(&format!("{property}:"))) {
            found = Some(decls);
        }
        from += i + head.len();
    }
    found.unwrap_or_else(|| panic!("no {selector} rule sets {property}"))
}

const ASK: &str = "What does total() do?";
const ANSWER: &str = "It adds up the cart.";
const NEXT: &str = "And tax?";

/// A conversation of two turns with `reply` as the first turn's answer, drawn in the whole window `w` wide at
/// `reply_size`.
fn window_with(reply: &str, w: f32, reply_size: &str) -> rune::Runtime<State> {
    let mut s = State::default();
    crate::scenes::ledger_scene(&mut s, false, false);
    if let Some(pane) = s.ledger.as_mut() {
        pane.items = vec![
            ledger::Item::User(ASK.into()),
            ledger::Item::Assistant { item_id: "first".into(), text: reply.into(), r#final: true },
            ledger::Item::User(NEXT.into()),
            ledger::Item::Assistant { item_id: "newest".into(), text: "Tax is added after the discount.".into(), r#final: true },
        ];
        pane.snapshot.items = pane.items.clone();
        pane.snapshot.running = false;
        pane.snapshot.live = None;
    }
    s.flight = None;
    s.settings_panel.settings.reply_size = reply_size.into();
    let mut rt = rune::Runtime::new(s, |s, cx| crate::view(s, cx), (w, 1400.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

fn window(reply: &str) -> rune::Runtime<State> {
    window_with(reply, 1280.0, "standard")
}

/// The drawn text whose words are exactly `words`: the innermost element carrying them (a bubble carries its words
/// too, with its padding round them).
fn words(rt: &rune::Runtime<State>, words: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.text.as_deref() == Some(words))
        .min_by(|a, b| (a.rect[2] * a.rect[3]).total_cmp(&(b.rect[2] * b.rect[3])))
        .unwrap_or_else(|| panic!("no {words:?} drawn"))
}

/// The thread's `index`-th item, by the key the column gives it.
fn item(rt: &rune::Runtime<State>, index: usize) -> rune::ElementInfo {
    let suffix = format!("/ledger-item-{index}");
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.ends_with(&suffix)))
        .unwrap_or_else(|| panic!("no thread item {index}"))
}

fn near(got: f32, want: f32, what: &str) {
    assert!((got - want).abs() <= 0.5, "{what}: drawn {got}, Electron {want}");
}

// case: .lc-agentline p is --lc-text-prose on a 1.7 line, 15 and 17 and 19 by reply size
#[test]
fn a_one_line_reply_stands_on_electrons_prose_line_at_every_reply_size() {
    let p = rule(SHELL_CSS, ".lc-agentline p", 0);
    assert_eq!(value(p, "font-size"), "var(--lc-text-prose)");
    let leading = number(value(p, "line-height"));
    for (size, block) in [("standard", None), ("large", Some("large")), ("largest", Some("largest"))] {
        let rt = window_with(ANSWER, 1280.0, size);
        let want = token("text-prose", block) * leading;
        near(words(&rt, ANSWER).rect[3], want, &format!("a one-line reply's line at {size}"));
    }
}

// case: .lc-bubble is --lc-text-said on the body's --lc-leading-prose, at most 78% of the column
#[test]
fn the_persons_message_is_set_in_the_said_size_on_the_bodys_leading_and_takes_at_most_78_percent() {
    let bubble = rule(SHELL_CSS, ".lc-bubble", 0);
    assert_eq!(value(bubble, "font-size"), "var(--lc-text-said)");
    assert!(!bubble.contains("line-height"), "the bubble inherits the body's line height");
    let leading = token("leading-prose", None);
    // The bubble is its words' own element, padded: `padding: var(--lc-space-5) var(--lc-space-6)`, 12 above and below.
    assert_eq!(value(bubble, "padding"), "var(--lc-space-5) var(--lc-space-6)");
    let above_and_below = 2.0 * token("space-5", None);
    for (size, block) in [("standard", None), ("large", Some("large")), ("largest", Some("largest"))] {
        let rt = window_with(ANSWER, 1280.0, size);
        let line = words(&rt, NEXT).rect[3] - above_and_below;
        near(line, token("text-said", block) * leading, &format!("the person's one line at {size}"));
    }
    // A long message wraps at the bubble's ceiling: 78% of the column.
    let long = "Please read every file in the folder, then tell me which of them still call the old total \
                function, which ones were moved to the new cart module, and what you would change first and why.";
    let share = number(value(bubble, "max-width")) / 100.0;
    let mut s = State::default();
    crate::scenes::ledger_scene(&mut s, false, false);
    if let Some(pane) = s.ledger.as_mut() {
        pane.items = vec![ledger::Item::User(long.into())];
        pane.snapshot.items = pane.items.clone();
        pane.snapshot.running = false;
        pane.snapshot.live = None;
    }
    s.flight = None;
    let mut rt = rune::Runtime::new(s, |s, cx| crate::view(s, cx), (1280.0, 1400.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    let column = item(&rt, 0).rect[2];
    let drawn = words(&rt, long).rect[2];
    let ceiling = column * share;
    assert!(drawn <= ceiling + 0.5, "the bubble {drawn} wide, past 78% of a {column} column ({ceiling})");
    assert!(drawn > column * 0.74, "the bubble stops at {drawn}, short of 78% of a {column} column ({ceiling})");
}

// case: .lc-thread__column gap 12 inside a turn, and a bubble opens the next turn --lc-thread-turn-gap (22) down
#[test]
fn items_in_a_turn_sit_12_apart_and_the_next_turn_opens_22_down() {
    let column = rule(SHELL_CSS, ".lc-thread__column", 0);
    assert_eq!(value(column, "gap"), "var(--lc-space-5)");
    let inside = token("space-5", None);
    let turn = token("thread-turn-gap", None);
    let rt = window(ANSWER);
    let (ask, reply, next) = (item(&rt, 0).rect, item(&rt, 1).rect, item(&rt, 2).rect);
    near(reply[1] - (ask[1] + ask[3]), inside, "the person's message to the reply under it");
    near(next[1] - (reply[1] + reply[3]), turn, "the reply to the next turn's message");
}

// case: --lc-thread-max-width ceiling, 840 at ordinary window widths
#[test]
fn the_column_is_840_wide_at_ordinary_window_widths() {
    let clamp = TOKENS_CSS.split("--lc-thread-max-width:").nth(1).unwrap().split(';').next().unwrap();
    let ceiling = number(clamp.trim().trim_start_matches("clamp(").trim_end_matches(')').split(',').nth(2).unwrap());
    for w in [1280.0, 1440.0, 1920.0] {
        let rt = window_with(ANSWER, w, "standard");
        near(item(&rt, 0).rect[2], ceiling, &format!("the column at a {w} window"));
    }
}

// case: .lc-heading--1/2/3 are 1.15em, 1.05em and 1em of the reply's 13.5 on a 1.3 line
#[test]
fn a_replys_headings_are_a_step_above_its_inherited_size() {
    let heading = last_rule(".lc-heading", "line-height");
    let leading = number(value(heading, "line-height"));
    let base = token("text-body", None);
    let rt = window("# Big\n\nWords.\n\n## Middle\n\nMore words.\n\n### Small\n\nLast words.");
    for (n, words_) in [(1, "Big"), (2, "Middle"), (3, "Small")] {
        let em = number(value(last_rule(&format!(".lc-heading--{n}"), "font-size"), "font-size"));
        near(words(&rt, words_).rect[3], base * em * leading, &format!("heading {n}'s line"));
    }
}

// case: .lc-code is --lc-text-mono-caption on a 1.6 line, padded 10 by 12
#[test]
fn a_replys_code_block_is_mono_caption_on_its_own_line() {
    let code = last_rule(".lc-code", "font-size");
    assert_eq!(value(code, "font-size"), "var(--lc-text-mono-caption)");
    let leading = number(value(code, "line-height"));
    let rt = window("Run this:\n\n```\nlet total = cart.sum();\n```");
    near(words(&rt, "let total = cart.sum();").rect[3], token("text-mono-caption", None) * leading, "a line of code");
}

// case: .lc-list is 20 in, its items 4 apart
#[test]
fn a_replys_list_is_20_in_and_its_items_4_apart() {
    let list = last_rule(".lc-list", "padding-left");
    let indent = number(value(list, "padding-left"));
    assert_eq!(value(list, "gap"), "var(--lc-space-2)");
    let rt = window("Two things:\n\n- the cart\n- the tax");
    let (lead, one, two) = (words(&rt, "Two things:").rect, words(&rt, "the cart").rect, words(&rt, "the tax").rect);
    near(one[0] - lead[0], indent, "an item's words from the reply's edge");
    near(two[1] - (one[1] + one[3]), token("space-2", None), "between two items");
}

// case: .lc-quote is 6 in from its 2-point rule
#[test]
fn a_replys_quote_stands_6_in_from_its_rule() {
    let quote = rule(SHELL_CSS, ".lc-quote", 0);
    assert_eq!(value(quote, "padding-left"), "var(--lc-space-3)");
    assert_eq!(value(quote, "border-left"), "2px solid var(--lc-border-hairline)");
    let rt = window("A caution:\n\n> Tax is never rounded early.");
    let (lead, quoted) = (words(&rt, "A caution:").rect, words(&rt, "Tax is never rounded early.").rect);
    near(quoted[0] - lead[0], 2.0 + token("space-3", None), "a quote's words from the reply's edge");
}
