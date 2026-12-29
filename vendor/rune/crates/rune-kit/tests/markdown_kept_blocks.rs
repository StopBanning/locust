#![cfg(feature = "markdown")]
//! A reply's finished blocks are kept as built instead of being built again with every few words that arrive. That
//! must never show: at every step the picture is the one a reply that keeps nothing draws, and a block the app has a say
//! in (a link, a file name, a tick box, a code card) still asks it each time.
use std::rc::Rc;

use rune::{Color, Cx, El, Env, InlineStatusStyle, Runtime, col};
use rune_kit::markdown::{BlockFlow, MarkdownStyle, keep_finished_blocks, take_finished_blocks_built};
use rune_kit::{Kit, Markdown};

const REPLY: &str = "# What I changed\n\nThe first part has **bold words**, *slanted ones* and a `code span`.\n\n\
- one item\n- two items\n  - one inside, with `code`\n\n- one item\n- two items\n\n> A quote with two\n> lines in it.\n\n\
See [the pull request](https://example.com/pull/7) and `src/main.rs` for more.\n\n1. First\n2. Second\n\n\
- [ ] still to do\n- [x] done\n\n- after the boxes\n\n```rust\nfn main() {}\n```\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n\
### The end\n\nThe same words.\n\nThe same words.\n\nThe last paragraph goes on for a while, so that it wraps onto a second line.";

#[derive(Clone, Default)]
struct Reply {
    src: String,
    done: bool,
    merged: bool,
    light: bool,
    /// The spacing Locust's replies use, where the last block has no bottom margin.
    flow: bool,
}

fn view(s: &Reply, _: &mut Cx<Reply>) -> El {
    let word = if s.merged { " Merged" } else { " Open" };
    let mut style = MarkdownStyle::from_kit(&Kit::neutral(!s.light));
    if s.flow {
        style = style.block_flow(BlockFlow { gap: 8.0, trim: true, para: [2.0, 2.0], heading: [14.0, 0.0], code: [2.0, 6.0], list: [2.0, 6.0], quote: [4.0, 6.0], table: [4.0, 8.0], rule: [12.0, 12.0], media: [2.0, 6.0] });
    }
    let look = InlineStatusStyle { margin_before: 4.0, padding: 5.0, height: 18.0, rise: 0.0, bg: Color { r: 0.2, g: 0.2, b: 0.2, a: 1.0 }, fg: Color { r: 0.9, g: 0.9, b: 0.9, a: 1.0 }, dot: None };
    col().w_full().child(
        Markdown::new(s.src.clone())
            .prose_lines()
            .streaming(!s.done)
            .streaming_tail_rule(Some((7.0, 2.0, 1.5, Color { r: 0.6, g: 0.9, b: 0.2, a: 1.0 })))
            .selectable(true)
            .on_inline_code_secondary(|words| words.contains('/').then(|| words.to_owned()), |_: &mut Reply, _, _, _| {})
            .on_link(|_: &mut Reply, _| {})
            .on_task(|_: &mut Reply, _, _, _| {})
            .link_status(Rc::new(move |url, _| url.contains("/pull/").then(|| (word.to_owned(), word.trim().to_owned(), look))))
            .render(&style),
    )
}

/// What each step of the arriving reply drew, and how many finished blocks were built in all.
fn arrive(keep: bool, flow: bool) -> (Vec<String>, usize) {
    keep_finished_blocks(keep);
    take_finished_blocks_built();
    let mut rt = Runtime::new(Reply { flow, ..Reply::default() }, view, (420.0, 1600.0), Env::new(true, 2.0));
    rt.frame(0.0);
    let mut told = Vec::new();
    let mut look = |rt: &mut Runtime<Reply>| {
        rt.frame(1.0 / 60.0);
        let words: String = rt.elements().iter().map(|e| format!("{} {:?} {:?} {:?}\n", e.path, e.text, e.rect, e.opacity)).collect();
        told.push(format!("{words}{:?}", rt.instances));
    };
    let mut at = 0;
    while at < REPLY.len() {
        let to = (at + 9).min(REPLY.len());
        rt.update(|s, _| s.src.push_str(&REPLY[at..to]));
        at = to;
        look(&mut rt);
    }
    rt.update(|s, _| s.merged = true);
    look(&mut rt);
    rt.update(|s, _| s.done = true);
    look(&mut rt);
    look(&mut rt);
    rt.update(|s, _| s.merged = false);
    look(&mut rt);
    rt.update(|s, _| s.light = true);
    look(&mut rt);
    keep_finished_blocks(true);
    (told, take_finished_blocks_built())
}

#[test]
fn a_reply_that_keeps_its_finished_blocks_draws_the_same_at_every_step() {
    for flow in [false, true] {
        let (plain, none) = arrive(false, flow);
        let (kept, built) = arrive(true, flow);
        assert_eq!(none, 0, "nothing is kept when it is off");
        assert!(built > 0, "nothing was kept");
        assert_eq!(plain.len(), kept.len());
        for (step, (plain, kept)) in plain.iter().zip(&kept).enumerate() {
            let differs = plain.lines().zip(kept.lines()).find(|(a, b)| a != b);
            assert!(plain == kept, "step {step} differs:\n{differs:?}");
        }
    }
}

#[test]
fn a_finished_block_is_built_once_however_long_the_reply_goes_on() {
    keep_finished_blocks(true);
    let mut rt = Runtime::new(Reply { src: "One finished paragraph.\n\n- a list\n- of two\n\nThe last".into(), ..Reply::default() }, view, (420.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    take_finished_blocks_built();
    for _ in 0..40 {
        rt.update(|s, _| s.src.push_str(" word"));
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(take_finished_blocks_built(), 0, "forty more words built a finished block again");
}

#[test]
fn a_finished_reply_builds_nothing_again_while_the_window_changes_around_it() {
    keep_finished_blocks(true);
    let mut rt = Runtime::new(Reply { src: "One paragraph.\n\n- a list\n- of two\n\nThe last one.".into(), done: true, ..Reply::default() }, view, (420.0, 800.0), Env::new(true, 1.0));
    take_finished_blocks_built();
    rt.frame(0.0);
    assert_eq!(take_finished_blocks_built(), 3, "the last block of a finished reply is kept as well");
    for k in 0..10 {
        rt.update(move |s, _| s.merged = k % 2 == 0);
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(take_finished_blocks_built(), 0);
}

#[test]
fn a_link_in_a_finished_paragraph_still_says_what_the_app_says() {
    keep_finished_blocks(true);
    let mut rt = Runtime::new(Reply { src: "See [it](https://example.com/pull/7) here.\n\nThe last".into(), ..Reply::default() }, view, (420.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let said = |rt: &Runtime<Reply>| rt.elements().into_iter().filter_map(|e| e.text).collect::<String>();
    assert!(said(&rt).contains("Open"), "{}", said(&rt));
    rt.update(|s, _| s.merged = true);
    rt.frame(1.0 / 60.0);
    assert!(said(&rt).contains("Merged"), "{}", said(&rt));
}

#[test]
fn a_paragraph_the_app_has_a_say_in_is_never_kept() {
    keep_finished_blocks(true);
    let kept = |first: &str| {
        take_finished_blocks_built();
        let mut rt = Runtime::new(Reply { src: format!("{first}\n\nThe last"), ..Reply::default() }, view, (420.0, 800.0), Env::new(true, 1.0));
        rt.frame(0.0);
        take_finished_blocks_built() > 0
    };
    assert!(kept("Only `its own` words."));
    assert!(kept("- a list\n- of words"));
    for asks in ["Look in `src/main.rs`.", "- one\n- in `src/main.rs`", "> in `src/main.rs`", "See [it](https://example.com/a).", "- [ ] a tick box", "```rust\nfn main() {}\n```"] {
        assert!(!kept(asks), "{asks:?} was kept");
    }
}

#[test]
fn a_finished_table_of_plain_words_is_built_once() {
    // A finished table was built again with every few words a reply added below it, and with every reply above the one
    // arriving: 2,000 rows took 60 ms each time. One whose cells ask the app nothing is now kept like a paragraph.
    keep_finished_blocks(true);
    let table: String = "| File | Change |\n|---|:-:|\n".to_owned() + &(0..200).map(|i| format!("| f{i}.rs | **+{i}** `x` |\n")).collect::<String>();
    let mut rt = Runtime::new(Reply { src: format!("{table}\nThe last"), ..Reply::default() }, view, (420.0, 800.0), Env::new(true, 1.0));
    take_finished_blocks_built();
    rt.frame(0.0);
    assert_eq!(take_finished_blocks_built(), 1, "the table is kept");
    for _ in 0..40 {
        rt.update(|s, _| s.src.push_str(" word"));
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(take_finished_blocks_built(), 0, "forty more words built the table again");
    // A cell the app has a say in still asks it each time.
    for asks in ["| a |\n|---|\n| [it](https://example.com/a) |", "| a |\n|---|\n| `src/main.rs` |"] {
        let mut rt = Runtime::new(Reply { src: format!("{asks}\n\nThe last"), ..Reply::default() }, view, (420.0, 800.0), Env::new(true, 1.0));
        take_finished_blocks_built();
        rt.frame(0.0);
        assert_eq!(take_finished_blocks_built(), 0, "{asks:?} was kept");
    }
}
