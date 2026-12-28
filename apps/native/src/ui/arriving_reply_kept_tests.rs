//! A reply keeps its finished blocks as built (rune-kit's `own_words`) with everything the window passes in:
//! file names, links and their standing, code cards, pictures. What it draws must stay what it drew without.
use rune_kit::markdown::{keep_finished_blocks, take_finished_blocks_built};

use super::*;

const REPLY: &str = "## What changed\n\nThe list is **shorter**, and a `measured cost` is *lower*.\n\n- one item\n- two items\n  1. inside\n\n\
- one item\n- two items\n\nSee `src/ui/messages.rs` and [the page](https://example.com/notes).\n\n```rust\nfn main() {}\n```\n\n\
| Part | Time |\n|---|---|\n| view | 3 ms |\n\n> Quoted words\n\n- [x] done\n\nThe same.\n\nThe same.\n\nA last line that goes on until it wraps in a narrow column.";

/// What each step of the arriving reply drew, then with the light theme, and the finished blocks built in all.
fn arrive(keep: bool) -> (Vec<String>, usize) {
    keep_finished_blocks(keep);
    take_finished_blocks_built();
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = Box::new(rune::Runtime::with_text(State::default(), |s, _| {
        reply_in_thread(s, &s.draft.text, !s.draft.focused, false, &Palette::new(s.appearance != Some(false)))
    }, (420.0, 1400.0), rune::Env::new(true, 2.0), fonts));
    rt.frame(0.0);
    let mut told = Vec::new();
    let mut look = |rt: &mut rune::Runtime<State>| {
        rt.frame(1.0 / 60.0);
        let words: String = rt.elements().iter().map(|e| format!("{} {:?} {:?}\n", e.path, e.text, e.rect)).collect();
        told.push(format!("{words}{:?}", rt.instances));
    };
    let mut at = 0;
    while at < REPLY.len() {
        let to = (at + 11).min(REPLY.len());
        rt.update(|s, _| s.draft.text.push_str(&REPLY[at..to]));
        at = to;
        look(&mut rt);
    }
    // `focused` stands for the reply having ended.
    rt.update(|s, _| s.draft.focused = true);
    look(&mut rt);
    look(&mut rt);
    rt.update(|s, _| s.appearance = Some(false));
    look(&mut rt);
    keep_finished_blocks(true);
    (told, take_finished_blocks_built())
}

#[test]
fn an_arriving_reply_draws_the_same_whether_or_not_its_finished_blocks_are_kept() {
    let (plain, none) = arrive(false);
    let (kept, built) = arrive(true);
    assert_eq!(none, 0);
    // The title, the first paragraph, both lists, the quote and the last lines: once each, again when the reply ends, and
    // again for the light theme.
    assert!((7..=36).contains(&built), "{built} finished blocks built in {} steps", kept.len());
    assert_eq!(plain.len(), kept.len());
    for (step, (plain, kept)) in plain.iter().zip(&kept).enumerate() {
        let differs = plain.lines().zip(kept.lines()).find(|(a, b)| a != b);
        assert!(plain == kept, "step {step} differs:\n{differs:?}");
    }
}
