//! speed-3 row 2: a reply's markdown is prepared on every rebuild of the thread (`prepare_reply`), and its own line
//! readers search with regexes built once for the process (`locust_core::static_regex!`), never with
//! `invariants::regex`'s clones, which start each search with an empty cache. What they match is pinned by
//! markdown_reply_tests and status_chip_tests.
use super::*;

const BODY: &str = "1) First\n2) Second\n\n#### Deep heading\n##\n\n| Task | Status |\n|---|---|\n| [Parser](https://x.example) | Done |\n\n\
    The colour `#ff8800` and\n- #00aa55\n";

fn prepare_lines() {
    electron_line_shapes(BODY);
    mark_colours(BODY);
    plain_cell("[Parser](https://x.example)");
}

#[test]
fn a_replys_line_readers_take_no_regex_clone_per_rebuild() {
    prepare_lines();
    let before = locust_core::invariants::regexes_handed_out();
    for _ in 0..3 {
        prepare_lines();
    }
    assert_eq!(locust_core::invariants::regexes_handed_out() - before, 0, "a line reader searched with a fresh clone");
}
