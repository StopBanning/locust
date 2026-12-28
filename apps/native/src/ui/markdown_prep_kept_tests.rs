//! A finished reply is prepared once for its words and theme, however often the thread is built.
use super::*;

const REPLY: &str = "# Done\n\n- `src/a.rs` changed\n- colour `#1f58b0`\n\nThe sum is $x^2$.\n\n```rust\nlet a = vec![1];\n```\n";

fn same(a: &Prepared, b: &Prepared) -> bool {
    a.markdown == b.markdown && a.undrawn == b.undrawn && a.inline_math == b.inline_math
        && a.math.len() == b.math.len() && a.math.iter().all(|(name, png)| b.math.get(name) == Some(png))
}

fn prepared() -> usize { PREPARED.with(std::cell::Cell::get) }

#[test]
fn the_same_words_are_prepared_once_and_come_back_the_same() {
    let before = prepared();
    let first = prepare_finished_reply(REPLY, true);
    let again = prepare_finished_reply(REPLY, true);
    assert_eq!(prepared() - before, 1);
    assert!(same(&first, &again) && same(&again, &prepare_reply(REPLY, true)));
}

#[test]
fn other_words_and_the_other_theme_are_prepared_for_themselves() {
    let before = prepared();
    let dark = prepare_finished_reply(REPLY, true);
    let light = prepare_finished_reply(REPLY, false);
    let longer = prepare_finished_reply(&format!("{REPLY}\nOne more line."), true);
    assert_eq!(prepared() - before, 3);
    assert!(same(&light, &prepare_reply(REPLY, false)));
    assert!(!same(&dark, &light), "an equation is drawn in the theme's ink");
    assert!(longer.markdown.contains("One more line."));
}

#[test]
fn what_is_kept_stays_inside_its_limit_and_the_newest_stay() {
    let words = |n: usize| format!("Reply {n}: {}", "words ".repeat(170_000));
    for n in 0..40 {
        prepare_finished_reply(&words(n), true);
        KEPT.with_borrow(|kept| {
            assert!(kept.bytes <= KEPT_BYTES);
            assert_eq!(kept.bytes, kept.replies.values().map(|reply| reply.size).sum::<usize>());
        });
    }
    let before = prepared();
    prepare_finished_reply(&words(39), true);
    assert_eq!(prepared(), before, "the newest is still there");
    prepare_finished_reply(&words(0), true);
    assert_eq!(prepared(), before + 1, "the oldest made room");
}

/// How long one build's worth of replies takes, by hand: `--ignored --nocapture`.
#[test]
#[ignore]
fn measure_four_hundred_finished_replies() {
    let replies: Vec<String> = (0..400).map(|n| format!("{n}\n\n{}", REPLY.repeat(15))).collect();
    let round = |f: &dyn Fn(&str) -> Prepared| {
        let at = std::time::Instant::now();
        for reply in &replies { std::hint::black_box(f(reply)); }
        at.elapsed().as_secs_f64() * 1000.0
    };
    round(&|r| prepare_reply(r, true));
    round(&|r| prepare_finished_reply(r, true));
    for _ in 0..5 {
        println!("each time {:.2} ms, kept {:.2} ms, {} bytes", round(&|r| prepare_reply(r, true)), round(&|r| prepare_finished_reply(r, true)), replies.iter().map(String::len).sum::<usize>());
    }
}
