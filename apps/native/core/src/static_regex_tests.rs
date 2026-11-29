//! speed-3 row 2: the readers the thread view runs over every reply on every rebuild of the window search with regexes
//! built once for the process (`static_regex!`), never with `invariants::regex`'s clones: a clone starts with an empty
//! search cache, so each search through one built its lazy DFA from nothing, and after the window had slept between
//! frames that cost a rebuild 15 ms where it now costs 3 (row 2's measure). What they match is pinned by their own
//! tests (block_in_code, torn_tag, decision_electron, next_steps_cards, example_file, memory_tidy, peer_share_electron,
//! shell_words, shell_wrapper).
use super::*;

const REPLY: &str = "Done, the parser keeps its last token.\n\n```rust\nlet ask = \"<locust-ask>not this</locust-ask>\";\n```\n\
    Inline `code` too.\n\n<locust-ask>\nWhich way next?\n- Memo :: cheaper rebuilds\n- Stop :: as it is\n</locust-ask>\n\n\
    <locust-next>\nTidy the tests :: tidy the parser tests, done when they read plainly\n</locust-next>\n\n\
    <locust-file>\nnotes/parser.md :: the parser notes\n</locust-file>\n\n<locust-memory>\nremember :: the parser keeps its tail\n\
    </locust-memory>\n\n\n\nThanks<locu";

fn read_reply() {
    unwrap_protocol_tags(REPLY);
    strip_decision_blocks(REPLY);
    parse_next_steps(REPLY);
    strip_next_blocks(REPLY);
    strip_file_blocks(REPLY);
    crate::memory_tidy::strip_memory_blocks(REPLY);
    crate::peer_share::strip_share_blocks(REPLY);
    crate::shell_words::shell_command_text(r#"C:\Windows\System32\cmd.exe /d /s /c "npm run build""#);
    crate::shell_words::without_shell_wrapper("bash -lc 'npm test'");
}

#[test]
fn the_thread_views_reply_readers_take_no_regex_clone_per_call() {
    // The first reading builds the statics; every reading after it builds and clones nothing.
    read_reply();
    let before = crate::invariants::regexes_handed_out();
    for _ in 0..3 {
        read_reply();
    }
    assert_eq!(crate::invariants::regexes_handed_out() - before, 0, "a reader searched with a fresh clone");
}

#[test]
fn a_static_regex_is_one_regex_for_every_call_and_every_thread() {
    for block in [ask_block_re, option_line_re, next_block_re, file_block_re] {
        assert!(std::ptr::eq(block(), block()), "built again on a second call");
        let here = block() as *const Regex as usize;
        let there = std::thread::spawn(move || block() as *const Regex as usize).join().unwrap();
        assert_eq!(here, there, "another thread built its own");
    }
}

/// Lane check (28 Nov): the count the test above reads is kept. With it switched off, "no clone per call" held for any
/// reader, clones or not, and no test noticed.
#[test]
fn the_count_of_handed_out_regexes_goes_up_by_one_for_each_clone() {
    let before = crate::invariants::regexes_handed_out();
    let _first = crate::invariants::regex(r"lane-check-[a-z]+");
    let _second = crate::invariants::regex(r"lane-check-[a-z]+");
    assert_eq!(crate::invariants::regexes_handed_out() - before, 2, "each call hands out a clone, and each is counted");
}
