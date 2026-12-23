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
    window_with_pref(reply, w, reply_size, "auto")
}

fn window_with_pref(reply: &str, w: f32, reply_size: &str, layout_pref: &str) -> rune::Runtime<State> {
    let mut s = State::default();
    crate::scenes::ledger_scene(&mut s, false, false);
    s.layout_pref = layout_pref.into();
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

// The heading ratios and leading come from shell.css, applied to the chosen reply size.
#[test]
fn a_replys_headings_scale_with_its_paragraph_size() {
    let heading = last_rule(".lc-heading", "line-height");
    let leading = number(value(heading, "line-height"));
    for (size, block) in [("standard", None), ("large", Some("large")), ("largest", Some("largest"))] {
        let base = token("text-prose", block);
        let rt = window_with("# Big\n\nWords.\n\n## Middle\n\nMore words.\n\n### Small\n\nLast words.", 1280.0, size);
        for (n, words_) in [(1, "Big"), (2, "Middle"), (3, "Small")] {
            let em = number(value(last_rule(&format!(".lc-heading--{n}"), "font-size"), "font-size"));
            near(words(&rt, words_).rect[3], base * em * leading, &format!("heading {n}'s line at {size}"));
        }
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

// The other half of the case above: the padding, which that test never measured (my lane check of Type 1 changed the
// block's padding and only an unrelated test noticed). Electron's later `.lc-code` rule: `padding: 10px var(--lc-space-5)`
// inside a 1px border, so the code's words stand 11 down and 13 in from the card's outer edge.
#[test]
fn a_replys_code_block_is_padded_10_by_12_inside_its_border() {
    let code = last_rule(".lc-code", "padding");
    assert_eq!(value(code, "padding"), "10px var(--lc-space-5)");
    assert_eq!(value(code, "border"), "1px solid var(--lc-border-card)");
    let rt = window("Run this:\n\n```\nlet total = cart.sum();\n```");
    let line = words(&rt, "let total = cart.sum();").rect;
    // The card: the smallest painted element around the code's words.
    let card = rt.elements().into_iter()
        .filter(|e| e.fill.a > 0.0 && e.radius > 0.0 && e.rect[0] <= line[0] && e.rect[1] <= line[1]
            && e.rect[0] + e.rect[2] >= line[0] + line[2] && e.rect[1] + e.rect[3] >= line[1] + line[3])
        .min_by(|a, b| (a.rect[2] * a.rect[3]).total_cmp(&(b.rect[2] * b.rect[3])))
        .expect("a painted card around the code");
    near(line[0] - card.rect[0], 1.0 + token("space-5", None), "the code's words in from the card's edge");
    near(line[1] - card.rect[1], 1.0 + 10.0, "the code's first line down from the card's edge");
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

/// The space between two drawn things, the first above the second.
fn between(above: [f32; 4], below: [f32; 4]) -> f32 {
    below[1] - (above[1] + above[3])
}

/// The reply body's gap between blocks: `.lc-agentline__body` is a flex column (the last rule to set `gap`), so its
/// children's margins add to it and never collapse.
fn body_gap() -> f32 {
    let body = last_rule(".lc-agentline__body", "gap");
    assert_eq!(value(body, "display"), "flex", "the reply body is a flex column");
    assert_eq!(value(body, "gap"), "var(--lc-space-4)");
    token("space-4", None)
}

/// A token's value, from a `var(--lc-...)` or a plain px value.
fn px(v: &str) -> f32 {
    match v.strip_prefix("var(--lc-").and_then(|n| n.strip_suffix(')')) {
        Some(name) => token(name, None),
        None => number(v),
    }
}

/// A CSS `margin` shorthand's top and bottom.
fn margin_top_bottom(v: &str) -> (f32, f32) {
    let parts: Vec<&str> = v.split_whitespace().collect();
    match parts.as_slice() {
        [all] => (px(all), px(all)),
        [y, _] => (px(y), px(y)),
        [t, _, b] => (px(t), px(b)),
        [t, _, b, _] => (px(t), px(b)),
        _ => panic!("a margin of {v}"),
    }
}

/// The reply block holding `inner`: the smallest element the Markdown keys as a block (`b0`, `b1`, ...) round it. A
/// code block's is its whole frame, the app's controls row (Copy) included, which Electron draws inside `.lc-code`.
fn block_round(rt: &rune::Runtime<State>, inner: [f32; 4]) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.len() > 1 && k.starts_with('b') && k[1..].chars().all(|c| c.is_ascii_digit())))
        .map(|e| e.rect)
        .filter(|r| r[1] <= inner[1] && r[1] + r[3] >= inner[1] + inner[3] && r[0] <= inner[0] && r[0] + r[2] >= inner[0] + inner[2])
        .min_by(|a, b| (a[2] * a[3]).total_cmp(&(b[2] * b[3])))
        .expect("a block round the code")
}

// Electron agentText.ts:219–224,420–424 and ThreadItems.tsx:589–594
// keep adjacent prose in one text block. shell.css:17152–17157 preserves
// the written break; :1526–1532 applies the 8px gap only to block edges.
#[test]
fn a_written_prose_blank_is_one_reply_line_not_the_structural_gap() {
    let prose = rule(SHELL_CSS, ".lc-agentline p", 0);
    assert_eq!(value(prose, "margin"), "0");
    assert_eq!(value(last_rule(".lc-para", "white-space"), "white-space"), "pre-line");
    let leading = number(value(prose, "line-height"));
    for (size, block) in [("standard", None), ("large", Some("large")), ("largest", Some("largest"))] {
        let rt = Box::new(window_with("The cart adds up first.\n\nThen tax goes on top.", 1280.0, size));
        near(
            between(words(&rt, "The cart adds up first.").rect, words(&rt, "Then tax goes on top.").rect),
            token("text-prose", block) * leading,
            &format!("the blank line at {size}"),
        );
    }
}

// case: .lc-heading has margin var(--lc-space-2) 0 0, on top of the body's gap
#[test]
fn a_replys_heading_has_4_more_above_it_and_only_the_gap_below() {
    let gap = body_gap();
    let (top, bottom) = margin_top_bottom(value(last_rule(".lc-heading", "margin"), "margin"));
    let rt = window("Some words.\n\n## Middle\n\nMore words.");
    let (lead, heading, next) = (words(&rt, "Some words.").rect, words(&rt, "Middle").rect, words(&rt, "More words.").rect);
    near(between(lead, heading), gap + top, "above a heading");
    near(between(heading, next), gap + bottom, "under a heading");
}

// case: .lc-code has margin var(--lc-space-1) 0 (2 each side), on top of the body's gap
#[test]
fn a_replys_code_block_stands_10_from_the_words_either_side() {
    let gap = body_gap();
    let code = last_rule(".lc-code", "margin");
    let (top, bottom) = margin_top_bottom(value(code, "margin"));
    let rt = window("Run this:\n\n```\nlet total = cart.sum();\n```\n\nThen look.");
    let frame = block_round(&rt, words(&rt, "let total = cart.sum();").rect);
    near(between(words(&rt, "Run this:").rect, frame), gap + top, "above a code block");
    near(between(frame, words(&rt, "Then look.").rect), gap + bottom, "under a code block");
}

// case: .lc-quote has margin var(--lc-space-2) 0 (4 each side), on top of the body's gap
#[test]
fn a_replys_quote_stands_12_from_the_words_either_side() {
    let gap = body_gap();
    let (top, bottom) = margin_top_bottom(value(rule(SHELL_CSS, ".lc-quote", 0), "margin"));
    let rt = window("A caution:\n\n> Tax is never rounded early.\n\nSo round last.");
    let quoted = words(&rt, "Tax is never rounded early.").rect;
    near(between(words(&rt, "A caution:").rect, quoted), gap + top, "above a quote");
    near(between(quoted, words(&rt, "So round last.").rect), gap + bottom, "under a quote");
}

// case: .lc-list has margin 0, so a list stands only the body's gap from the words either side
#[test]
fn a_replys_list_stands_8_from_the_words_either_side() {
    let gap = body_gap();
    assert_eq!(value(last_rule(".lc-list", "margin"), "margin"), "0");
    let rt = window("Two things:\n\n- the cart\n- the tax\n\nThat is all.");
    near(between(words(&rt, "Two things:").rect, words(&rt, "the cart").rect), gap, "above a list");
    near(between(words(&rt, "the tax").rect, words(&rt, "That is all.").rect), gap, "under a list");
}

// Reply lists deliberately use the paragraph line, including nested and quoted lists.
#[test]
fn reply_lists_and_numbered_markers_use_the_paragraph_line_at_every_size() {
    let leading = number(value(rule(SHELL_CSS, ".lc-agentline p", 0), "line-height"));
    for (size, block) in [("standard", None), ("large", Some("large")), ("largest", Some("largest"))] {
        let rt = window_with("Words.\n\n- Outer item\n  - Nested item\n\n5. Numbered item\n\n> - Quoted item", 1280.0, size);
        let want = token("text-prose", block) * leading;
        for item in ["Outer item", "Nested item", "Numbered item", "Quoted item"] {
            near(words(&rt, item).rect[3], want, &format!("{item}'s line at {size}"));
        }
        let marker = words(&rt, "5.").rect;
        let numbered = words(&rt, "Numbered item").rect;
        near(marker[1], numbered[1], "the numbered marker starts on its item's line");
        near(marker[3], want, "the numbered marker uses the larger line");
    }
}

#[path = "reply_code_layout_tests.rs"]
mod reply_code_layout_tests;

#[path = "reply_table_layout_tests.rs"]
mod reply_table_layout_tests;

#[path = "reply_line_layout_tests.rs"]
mod reply_line_layout_tests;

#[path = "reply_stays_through_a_panel_tests.rs"]
mod reply_stays_through_a_panel_tests;

#[path = "reply_block_gap_tests.rs"]
mod reply_block_gap_tests;

#[path = "reply_heading_list_tests.rs"]
mod reply_heading_list_tests;

#[path = "reply_width_curve_tests.rs"]
mod reply_width_curve_tests;

// a-long-word-stays-inside-its-bubble.test.ts on Electron main (3dd0bca): `.lc-bubble { max-width: 78%;
// overflow-wrap: anywhere; }` (shell.css:949-965 at 3dd0bca, d0d8bd6). Colin, 22 Nov: a message carrying test names
// ran past the bubble's right edge and was cut off. Native draws the person's words through `linked_words`, which wraps
// anywhere, as the CSS does: a word wider than the bubble breaks inside it, and the bubble stays within 78% of the
// column. Measured in both font smoothings with the app's own fonts.
#[test]
fn breaks_a_word_longer_than_its_bubble_inside_the_bubble() {
    // case: breaks a word longer than its bubble inside the bubble
    // Electron's own example, run on so that it is wider than the bubble beside a link at the widest column too.
    const NAME: &str = "asks_a_side_question_in_a_freshly_briefed_acp_session_without_appending_to_the_parent_and_keeps_its_own_route_through_every_carry_on_the_conversation_takes";
    let _fonts = rune::text::with_families("Figtree", "Geist Mono");
    // Plain words, and words beside a link (drawn as pieces, each of which must wrap the same way).
    let plain = format!("Bug. {NAME}");
    let linked = format!("Bug in https://github.com/acme/shop/pull/12 again. {NAME}");
    // A link whose own label is the long word. Electron's case has no long link, but its CSS breaks one too:
    // `.lc-bubble` sets `overflow-wrap: anywhere` ("A word longer than the bubble -- a test name, a path, a link --
    // breaks inside it", shell.css:960-962 on main 3dd0bca), and `.lc-link` (:16375-16386) sets no overflow-wrap of
    // its own, so the link inherits it. Here the link piece's own wrap_anywhere is what breaks it (round 29's B5).
    let long_link = format!("Bug in [{NAME}](https://ci.example.com/runs/4412) again.");
    for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
        for (width, message) in [
            (1280.0, &plain),
            (760.0, &plain),
            (1280.0, &linked),
            (760.0, &linked),
            (1280.0, &long_link),
            (760.0, &long_link),
        ] {
            let mut s = State::default();
            crate::scenes::ledger_scene(&mut s, false, false);
            if let Some(pane) = s.ledger.as_mut() {
                pane.items = vec![ledger::Item::User(message.clone())];
                pane.snapshot.items = pane.items.clone();
                pane.snapshot.running = false;
                pane.snapshot.live = None;
            }
            s.flight = None;
            let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
            let mut rt = rune::Runtime::with_text(s, |s, cx| crate::view(s, cx), (width, 1400.0), rune::Env::new(true, 1.0), fonts);
            rt.set_font_smoothing(smoothing);
            rt.frame(0.0);
            rt.frame(0.016);
            let column = item(&rt, 0).rect;
            // The innermost drawn text holding the long word: the bubble itself for plain words, its piece beside a link.
            let drawn = rt
                .elements()
                .into_iter()
                .filter(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.contains(NAME)))
                .min_by(|a, b| (a.rect[2] * a.rect[3]).total_cmp(&(b.rect[2] * b.rect[3])))
                .unwrap_or_else(|| panic!("no {message:?} drawn"));
            if message == &long_link {
                // The long word is the link's own label, so the piece measured is the link the person can press.
                assert!(drawn.key.as_deref().is_some_and(|k| k.ends_with("user-link")), "{smoothing:?} at {width}: the long word is not drawn as the link ({:?})", drawn.key);
                assert_eq!(drawn.text.as_deref(), Some(NAME), "{smoothing:?} at {width}: the link's label is not the long word");
            }
            let bubble = drawn.rect;
            // The bubble's own words carry its padding (16 a side, 12 above and below); a piece beside a link has none.
            let (pad_x, pad_y) = if drawn.text.as_deref() == Some(message.as_str()) { (32.0, 24.0) } else { (0.0, 0.0) };
            let said = locust_core::workspace_settings::ask_sizes("standard").said;
            let style = type_::said(said);
            let word = rune::text::advance(NAME, style);
            let ceiling = column[2] * BUBBLE_MAX;
            let at = format!("{smoothing:?} at {width}, {message:?}");
            // The case is real: the word alone is wider than the whole bubble may be.
            assert!(word > ceiling, "{at}: the word ({word}) must be wider than the bubble's ceiling ({ceiling})");
            assert!(bubble[2] <= ceiling + 0.5, "{at}: the bubble is {} wide, past 78% of a {} column ({ceiling})", bubble[2], column[2]);
            assert!(bubble[0] + bubble[2] <= column[0] + column[2] + 0.5, "{at}: the bubble runs past the column's right edge");
            assert!(bubble[0] >= column[0] - 0.5, "{at}: the bubble runs past the column's left edge");
            // The word broke inside it: no line holds more than the words' width, so the words take at least as many
            // lines as their whole advance needs at that width. A word that ran off the edge would take fewer.
            let line = style.size * type_::LEADING;
            let all = rune::text::advance(drawn.text.as_deref().unwrap_or_default(), style);
            let lines = (all / (bubble[2] - pad_x)).ceil();
            assert!(lines >= 2.0, "{at}: the words must need two lines or more");
            assert!(bubble[3] - pad_y >= lines * line - 1.0,
                "{at}: the words are {} tall, under the {lines} lines the word needs, so it did not break inside", bubble[3] - pad_y);
        }
    }
}
