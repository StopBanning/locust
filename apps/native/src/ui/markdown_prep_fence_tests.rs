//! Code in a quote or in a list item is code: none of the steps that ready a reply's words for Markdown reads it.
use super::*;

/// Each of these, outside a fence, is a line one of the steps rewrites.
const CODE: [&str; 5] = ["<p>piece</p>", "2) two", "#### deep", "- #00aa55", "costs $x$ and $y$"];

fn quoted(lines: &[&str]) -> String {
    lines.iter().map(|line| format!("> {line}\n")).collect()
}

fn prepared(body: &str) -> String {
    prepare_reply(body, true).markdown
}

#[test]
fn the_lines_say_something_outside_a_fence() {
    for line in CODE { assert_ne!(prepared(&format!("{line}\n")), format!("{line}\n"), "{line}"); }
}

#[test]
fn code_in_a_quote_is_left_as_it_was_written() {
    for mark in ["```", "~~~"] {
        let mut lines = vec![format!("{mark}html")];
        lines.extend(CODE.map(str::to_owned));
        lines.push(mark.into());
        let body = quoted(&lines.iter().map(String::as_str).collect::<Vec<_>>());
        assert_eq!(prepared(&body), body);
    }
}

#[test]
fn a_quoted_fence_ends_with_its_quote_and_words_after_it_are_words() {
    let open = quoted(&["```html", "<p>"]);
    assert_eq!(prepared(&format!("{open}\n<p>\n")), format!("{open}\n\\<p>\n"));
    let closed = quoted(&["```html", "<p>", "```"]);
    assert_eq!(prepared(&format!("{closed}> <p>\n")), format!("{closed}> \\<p>\n"));
}

#[test]
fn a_quoted_line_of_code_does_not_close_the_fence_it_is_in() {
    let body = "```md\n> ```\n<p>\n```\n";
    assert_eq!(prepared(body), body);
}

#[test]
fn a_fence_opened_beside_its_bullet_is_code_and_a_span_there_is_not_a_fence() {
    let body = "- ```html\n  <p>\n  ```\n";
    assert_eq!(prepared(body), body);
    assert_eq!(prepared("- ```a``` span\n<p>\n"), "- ```a``` span\n\n\\<p>\n");
}
