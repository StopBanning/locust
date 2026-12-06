//! Chromium 152, TeammateSetup.tsx:44 and shell.css:11248–11254. The exact renderer's
//! Range geometry gives the expected lines, independent of Rune's breaker.
use rune::TextStyle;
use rune::text::{RichLayoutOptions, TextSystem};

const NOTE: &str = "What Ada is given on every turn, in this order.";
const ONLY_WHEN: &str = "Read by the next /tune of this teammate, never by its everyday turns.";

fn fonts() -> TextSystem {
    TextSystem::new(
        &[include_bytes!("../assets/fonts/Figtree-Variable.ttf")],
        ("Figtree", "Figtree"),
    )
}

fn lines<'a>(fonts: &mut TextSystem, text: &'a str, width: f32, pretty: bool) -> Vec<&'a str> {
    let options = if pretty { RichLayoutOptions::new().pretty_lines() } else { RichLayoutOptions::new() };
    let layout = fonts.layout_rich_with(text, &[], TextStyle::new(13.0, 400.0).lh(19.5), 1.0, Some(width), options);
    layout.lines().map(|line| text[line.text_range()].trim()).collect()
}

#[test]
fn pretty_moves_a_word_to_the_short_last_line_without_inserting_a_hard_break() {
    let mut ts = fonts();
    assert_eq!(lines(&mut ts, NOTE, 244.0, false), ["What Ada is given on every turn, in this", "order."]);
    assert_eq!(lines(&mut ts, NOTE, 244.0, true), ["What Ada is given on every turn, in", "this order."]);
    assert_eq!(lines(&mut ts, NOTE, 244.0, false), ["What Ada is given on every turn, in this", "order."]);
}

#[test]
fn pretty_scores_the_paragraph_not_just_its_second_to_last_line() {
    let mut ts = fonts();
    assert_eq!(lines(&mut ts, ONLY_WHEN, 194.0, true), [
        "Read by the next /tune of",
        "this teammate, never by its",
        "everyday turns.",
    ]);
}

#[test]
fn pretty_does_not_balance_an_already_healthy_line_or_change_the_number_of_lines() {
    let mut ts = fonts();
    assert_eq!(lines(&mut ts, ONLY_WHEN, 343.0, true), lines(&mut ts, ONLY_WHEN, 343.0, false));
    assert_eq!(lines(&mut ts, ONLY_WHEN, 364.0, true), [
        "Read by the next /tune of this teammate, never by its",
        "everyday turns.",
    ]);
}

#[test]
fn a_one_line_paragraph_is_untouched() {
    let mut ts = fonts();
    assert_eq!(lines(&mut ts, NOTE, 582.0, true), [NOTE]);
}

#[test]
fn a_longer_paragraph_only_reconsiders_the_last_four_greedy_lines() {
    let note = "What Ada Ada Ada Ada Ada Ada Ada Ada Ada Ada is given on every turn, in this order.";
    let mut ts = fonts();
    assert_eq!(lines(&mut ts, note, 134.0, true), [
        "What Ada Ada Ada",
        "Ada Ada Ada Ada",
        "Ada Ada Ada is given",
        "on every turn, in",
        "this order.",
    ]);
}
