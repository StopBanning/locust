//! A reply's inline code that names a path stays in the reply's words, in place, with nothing added under the reply.
//! Electron ThreadItems.tsx:283 draws such a span as `<code className="lc-code--inline">` with only a file menu on its
//! own right-click (`looksLikeFilePath` in shared/file-menu.ts decides that menu, not a row). The Rust window used to
//! list each one again under the reply as a green row; Colin, 6 Dec 2026 (COLIN-ASKS row 38): "Why is the bottom of
//! the screen just littered with text?"
use super::*;

/// The texts the reply draws as elements of their own.
fn drawn(body: &str) -> Vec<String> {
    let mut rt = rune::Runtime::new(
        body.to_owned(),
        |body, _| reply(&State::default(), body, false, &Palette::new(true)),
        (900.0, 900.0),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

// case: ThreadItems.tsx:283 — a code span that looks like a path is drawn as inline code in its sentence; nothing is
// drawn for it outside the reply's words.
#[test]
fn a_code_span_that_names_a_path_stays_in_the_reply_and_adds_nothing_under_it() {
    let body = "Not done: `1.0`, `s.frame_clock`, `s.frame_clock = now`, `M src/picture_tests.rs` and \
                `working_shimmer.rs`; the clock is set at `src/main.rs:2300` and in `apps/native/src/ui/messages.rs`, \
                on `exec/sbs-2` with `4/4` caught.";
    let texts = drawn(body);
    for span in ["src/main.rs:2300", "apps/native/src/ui/messages.rs", "exec/sbs-2", "4/4", "1.0", "s.frame_clock"] {
        assert!(!texts.iter().any(|t| t.as_str() == span), "{span:?} is drawn as an element of its own: {texts:?}");
        assert!(texts.iter().any(|t| t.contains(span)), "{span:?} is in the reply's words: {texts:?}");
    }
}
