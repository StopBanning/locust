//! A card shows all it allows (Electron `shared/a-card-shows-all-it-allows.test.ts`, 13 Dec 2026, the code review's
//! S1; Colin: show it all): the whole of an action fitted into one message, and Discord's and Slack's own blocks.
//! The exact action's own cases are in `chat_link_tests.rs`; Telegram's in `chat_telegram_fmt.rs`.

use super::*;
use crate::chat_discord_fmt::{DISCORD_MESSAGE_MAX, discord_whole};
use crate::chat_slack_fmt::{SLACK_CARD_MAX, slack_whole};

fn wrap(text: &str) -> String {
    format!("[{text}]")
}

fn note(more: usize) -> String {
    format!("(+{more})")
}

fn script(lines: usize) -> String {
    (0..lines).map(|index| format!("echo step {index}")).collect::<Vec<_>>().join("\n")
}

// case: goes whole when it fits
#[test]
fn goes_whole_when_it_fits() {
    assert_eq!(whole_within("a\nb", 100, wrap, note), "[a\nb]");
}

// case: is cut between lines, never inside one that fits, and says how much more there is
#[test]
fn is_cut_between_lines_never_inside_one_that_fits_and_says_how_much_more_there_is() {
    let cut = whole_within("one\ntwo\nthree\nfour", 16, wrap, note);
    assert_eq!(cut, "[one\ntwo]\n(+11)");
    assert!(cut.encode_utf16().count() <= 16);
}

// case: cuts inside a first line longer than the message, counting what is left
#[test]
fn cuts_inside_a_first_line_longer_than_the_message_counting_what_is_left() {
    assert_eq!(whole_within(&"x".repeat(50), 20, wrap, note), format!("[{}]\n(+38)", "x".repeat(12)));
}

// case: never splits a character Telegram or Discord would show as two
#[test]
fn never_splits_a_character_telegram_or_discord_would_show_as_two() {
    assert_eq!(whole_within(&"😀".repeat(30), 20, wrap, note), format!("[{}]\n(+24)", "😀".repeat(6)));
}

// case: says it plainly
#[test]
fn says_it_plainly() {
    assert_eq!(chat_more_in_locust(1), "…1 more character is in Locust on your computer.");
    assert_eq!(chat_more_in_locust(40), "…40 more characters are in Locust on your computer.");
}

// case: Discord: a block of code, which a ``` in the command cannot close early
#[test]
fn discord_shows_a_block_of_code_that_a_fence_in_the_command_cannot_close_early() {
    assert_eq!(discord_whole("git log\nprintf \"```\"", 1_000), "```\ngit log\nprintf \"`\u{200b}``\"\n```");
    let cut = discord_whole(&script(900), DISCORD_MESSAGE_MAX - 200);
    assert!(cut.encode_utf16().count() <= DISCORD_MESSAGE_MAX - 200, "{cut}");
    let said = regex::Regex::new(r"\n```\n\*\x{2026}\d+ more characters are in Locust on your computer\.\*$").unwrap();
    assert!(said.is_match(&cut), "{cut}");
    assert_eq!(discord_whole(&"x".repeat(100), 80), format!("```\n{}\n```\n*…82 more characters are in Locust on your computer.*", "x".repeat(18)));
}

// case: Slack: a block of code with Slack’s three marks escaped, within one section block
#[test]
fn slack_shows_a_block_of_code_with_its_three_marks_escaped_within_one_section_block() {
    assert_eq!(slack_whole("a < b && c > d", 1_000), "```\na &lt; b &amp;&amp; c &gt; d\n```");
    let cut = slack_whole(&script(900), SLACK_CARD_MAX - 200);
    assert!(cut.encode_utf16().count() <= SLACK_CARD_MAX - 200, "{cut}");
    let said = regex::Regex::new(r"\n```\n_\x{2026}\d+ more characters are in Locust on your computer\._$").unwrap();
    assert!(said.is_match(&cut), "{cut}");
    assert_eq!(slack_whole(&"x".repeat(100), 80), format!("```\n{}\n```\n_…82 more characters are in Locust on your computer._", "x".repeat(18)));
}
