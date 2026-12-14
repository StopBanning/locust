//! O161 (optimisation sweep, 14 Dec): a reply's shown text is worked out once per reply text, however often a build
//! asks for it.

use super::*;

const REPLY: &str = "Done.\n<locust-next>Run the tests</locust-next>\nThe fix is in `notes.md`.";

// case (O161): the same reply text, asked for again, is not worked out again
#[test]
fn the_same_reply_is_worked_out_once() {
    let before = shown_texts_made();
    let first = shown_text_shared(REPLY);
    let again = shown_text_shared(&REPLY.to_owned());
    let third = shown_text_shared(&String::from(REPLY));
    assert_eq!(shown_texts_made() - before, 1, "three asks for one reply text work it out once");
    assert_eq!(&*first, shown_text(REPLY), "the shared text is the shown text");
    assert!(std::rc::Rc::ptr_eq(&first, &again) && std::rc::Rc::ptr_eq(&again, &third));
}

// case (O161): a reply that grew, or another reply of the same length and ends, is worked out for itself
#[test]
fn a_changed_reply_is_worked_out_again() {
    let middle = |c: char| format!("{}{}{}", "a".repeat(300), c, "b".repeat(300));
    let before = shown_texts_made();
    let one = shown_text_shared(&middle('x'));
    let other = shown_text_shared(&middle('y'));
    assert_eq!(shown_texts_made() - before, 2, "same length and ends, other words: worked out again");
    assert_ne!(one, other);
    let grown = format!("{REPLY} And one more line.");
    assert_eq!(&*shown_text_shared(&grown), shown_text(&grown), "a streamed reply that grew shows its new words");
}

// case (O161): the memo stays bounded however many replies pass through it
#[test]
fn the_kept_replies_stay_bounded() {
    for n in 0..(SHOWN_KEPT * 2) {
        let _ = shown_text_shared(&format!("reply {n}"));
    }
    let kept = SHOWN.with(|cache| cache.borrow().1.len());
    assert!(kept <= SHOWN_KEPT, "kept {kept}");
    assert_eq!(&*shown_text_shared("reply 1"), "reply 1");
}
