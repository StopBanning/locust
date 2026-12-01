//! SentNotes.tsx ported from Electron (main 3f8b2e0b2), the 5 rows of the redraw audit's SentNotes: the notes that went
//! with a sent message are ONE card at the right with a row per note and a hairline between rows; each row's head has
//! the place at the left and what became of it at the right; the place, the quoted code and the outcome at the mono
//! caption size; the note's own words at the description size. Drawn headless through `sent_notes` and read off the
//! frame. Every size and colour is read from `shell.css` (the `.lc-sentnote*` rules here are the same at 3f8b2e0b2)
//! and the tokens.
use super::*;
use crate::look::controls::Look;
use locust_core::changes;
use rune::{Color, ElementInfo, Env, Runtime};

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

fn rule(selector: &str) -> &'static str {
    let head = format!("\n{selector} {{");
    let at = SHELL.find(&head).unwrap_or_else(|| panic!("no {selector} rule in shell.css"));
    let open = at + head.len();
    &SHELL[open..open + SHELL[open..].find('}').unwrap()]
}

fn decl(selector: &str, prop: &str) -> String {
    rule(selector)
        .lines()
        .map(str::trim)
        .find_map(|line| line.strip_prefix(&format!("{prop}:")))
        .map(|v| v.trim().trim_end_matches(';').trim().to_owned())
        .unwrap_or_else(|| panic!("no {prop} in {selector}"))
}

fn token(v: &str) -> &str {
    v.trim().strip_prefix("var(--lc-").and_then(|v| v.strip_suffix(')')).unwrap_or_else(|| panic!("{v} is not a token"))
}

fn px(l: &Look, v: &str) -> f32 {
    let v = v.trim();
    match v.strip_suffix("px") {
        Some(n) if !v.starts_with("var(") => n.parse().unwrap(),
        _ => l.t.px(token(v)),
    }
}

fn ink(l: &Look, v: &str) -> Color {
    l.c(token(v))
}

/// One word of a shorthand such as `padding: a b` or `border: 1px solid c`.
fn part(selector: &str, prop: &str, index: usize) -> String {
    let all = decl(selector, prop);
    let parts: Vec<&str> = all.split_whitespace().collect();
    parts[index.min(parts.len() - 1)].to_owned()
}

/// Colours are kept linear, where two dark tones a few steps apart in sRGB differ by under 0.002, so the match is
/// near exact.
fn same(a: Color, b: Color) -> bool {
    (a.r - b.r).abs() < 1e-4 && (a.g - b.g).abs() < 1e-4 && (a.b - b.b).abs() < 1e-4 && (a.a - b.a).abs() < 1e-4
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.75
}

fn wide(drawn: f32, advance: f32) -> bool {
    drawn >= advance - 0.01 && drawn < advance + 1.0
}

const FOLDER: &str = "/work/shop";
const DIFF: &str = "--- a/src/app.js\n+++ b/src/app.js\n@@ -1 +1 @@\n-const port = 3000\n+const port = 3001\n";

fn notes(long: bool) -> Vec<SentDiffNote> {
    let first = if long {
        format!("{FOLDER}/src/{}/app.js", ["deeply", "nested", "folder", "that", "keeps", "going", "and", "going", "for", "ever"].repeat(3).join("/"))
    } else {
        format!("{FOLDER}/src/app.js")
    };
    vec![
        SentDiffNote { path: first, line: Some(1), removed: false, code: Some("const port = 3000".into()), text: "Read the port from PORT.".into() },
        SentDiffNote { path: format!("{FOLDER}/docs/setup.md"), line: None, removed: false, code: None, text: "Say how to set it.".into() },
    ]
}

fn edited() -> Vec<File> {
    let mut file = changes::parse(DIFF).remove(0);
    file.path = "src/app.js".into();
    vec![file]
}

/// The draft's text picks the case: "long" for a place too long for its line, "after" once the change is known.
fn view(s: &State, _: &mut Cx<State>) -> El {
    let p = Palette::new(true);
    let long = s.draft.text.contains("long");
    let files = edited();
    let after = s.draft.text.contains("after").then_some(files.as_slice());
    col().w_full().child(sent_notes(&notes(long), after, Some(FOLDER), &p))
}

fn window(case: &str, width: f32) -> Runtime<State> {
    let mut s = State::default();
    s.draft = TextEdit::new(case);
    let mut rt = Runtime::new(s, view, (width, 700.0), Env::new(true, 1.0));
    for _ in 0..4 {
        rt.frame(0.05);
    }
    rt
}

fn info(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key} on screen"))
}

#[test]
fn the_sent_notes_are_one_card_at_the_right_at_most_five_hundred_and_sixty_wide() {
    let l = Look::new(true);
    let rt = window("after", 1100.0);
    let card = info(&rt, "sent-notes");
    // `.lc-sentnotes` (shell.css:1062-1071): `align-self: flex-end`, `width: min(78%, 560px)`, `margin-top: space-2`,
    // the card's edge and corners on the raised ground.
    let widest: f32 = decl(".lc-sentnotes", "width").trim_start_matches("min(").trim_end_matches(')').split(',').nth(1).unwrap().trim().trim_end_matches("px").parse().unwrap();
    assert!(near(card.rect[2], widest), "{:?}", card.rect);
    assert!(near(card.rect[0] + card.rect[2], 1100.0), "at the right: {:?}", card.rect);
    assert!(near(card.rect[1], px(&l, &decl(".lc-sentnotes", "margin-top"))), "{:?}", card.rect);
    assert!(same(card.fill, ink(&l, &decl(".lc-sentnotes", "background"))));
    assert!(same(card.border, ink(&l, &part(".lc-sentnotes", "border", 2))));
    assert!(near(card.border_width, px(&l, &part(".lc-sentnotes", "border", 0))));
    assert!(near(card.radius, px(&l, &decl(".lc-sentnotes", "border-radius"))));
    // Narrower than that, it takes what it is given (the 78% is of the turn, the call site's to give).
    let narrow = info(&window("after", 420.0), "sent-notes").rect;
    assert!(near(narrow[2], 420.0), "{narrow:?}");
}

#[test]
fn each_note_is_a_row_of_the_card_with_a_hairline_above_every_one_but_the_first() {
    let l = Look::new(true);
    let rt = window("after", 1100.0);
    let card = info(&rt, "sent-notes").rect;
    let first = info(&rt, "sent-note-0");
    let second = info(&rt, "sent-note-1");
    // `.lc-sentnote` (shell.css:1073-1083): `border-top: 1px solid hairline`, none on the first child, no ground.
    assert_eq!(first.border_width, 0.0, "the first row has no rule");
    assert!(same(second.border, ink(&l, &part(".lc-sentnote", "border-top", 2))));
    assert!(near(second.border_width, px(&l, &part(".lc-sentnote", "border-top", 0))));
    assert_eq!(second.fill.a, 0.0);
    // Rows fill the card edge to edge, one under the other.
    assert!(near(first.rect[2], card[2] - 2.0) || near(first.rect[2], card[2]), "{:?} {card:?}", first.rect);
    assert!(near(second.rect[1], first.rect[1] + first.rect[3]), "{:?} {:?}", first.rect, second.rect);
}

#[test]
fn a_notes_row_keeps_eight_by_twelve_inside_and_four_between_its_parts() {
    let l = Look::new(true);
    let rt = window("after", 1100.0);
    let row = info(&rt, "sent-note-0").rect;
    let head = info(&rt, "sent-note-head-0").rect;
    let code = info(&rt, "sent-note-code-0").rect;
    let words = info(&rt, "sent-note-text-0").rect;
    // `.lc-sentnote { padding: space-4 space-5; gap: space-2 }` (shell.css:1073-1079).
    let (v, h) = (px(&l, &part(".lc-sentnote", "padding", 0)), px(&l, &part(".lc-sentnote", "padding", 1)));
    assert!(near(head[0] - row[0], h), "{head:?} {row:?}");
    assert!(near(head[1] - row[1], v), "{head:?} {row:?}");
    assert!(near(row[0] + row[2] - (head[0] + head[2]), h), "{head:?} {row:?}");
    assert!(near(row[1] + row[3] - (words[1] + words[3]), v), "{words:?} {row:?}");
    let gap = px(&l, &decl(".lc-sentnote", "gap"));
    assert!(near(code[1] - (head[1] + head[3]), gap), "{head:?} {code:?}");
    assert!(near(words[1] - (code[1] + code[3]), gap), "{code:?} {words:?}");
}

#[test]
fn the_place_is_at_the_left_of_its_head_and_what_became_of_it_at_the_right() {
    let l = Look::new(true);
    let rt = window("after", 1100.0);
    let head = info(&rt, "sent-note-head-0").rect;
    let place = info(&rt, "sent-note-place-0");
    let outcome = info(&rt, "sent-note-outcome-0");
    // `.lc-sentnote__head { justify-content: space-between }` (shell.css:1085-1090).
    assert!(near(place.rect[0], head[0]), "{:?} {head:?}", place.rect);
    assert!(near(outcome.rect[0] + outcome.rect[2], head[0] + head[2]), "{:?} {head:?}", outcome.rect);
    // `.lc-sentnote__place` (:1092-1099), in `.lc-mono`: the mono caption, muted.
    assert_eq!(place.text.as_deref(), Some("src/app.js:1"));
    let caption = px(&l, &decl(".lc-sentnote__place", "font-size"));
    assert!(wide(place.rect[2], rune::text::advance("src/app.js:1", rune::TextStyle { size: caption, ..l.ty.mono })), "{}", place.rect[2]);
    assert!(same(place.text_color.unwrap(), ink(&l, &decl(".lc-sentnote__place", "color"))));
    // `.lc-sentnote__outcome` (:1101-1109): plain words at the caption size in the face around them (no `.lc-mono`),
    // green when the very line changed, muted otherwise.
    let words = outcome.text.clone().unwrap();
    assert_eq!(words, "Line changed", "diffNotes.ts:152");
    let size = px(&l, &decl(".lc-sentnote__outcome", "font-size"));
    assert!(wide(outcome.rect[2], rune::text::advance(&words, rune::TextStyle { size, ..l.ty.body })), "{}", outcome.rect[2]);
    assert!(same(outcome.text_color.unwrap(), ink(&l, &decl(".lc-sentnote__outcome.is-line", "color"))));
    assert_eq!(outcome.fill.a, 0.0, "plain words, no tag");
    assert_eq!(outcome.border_width, 0.0);
    let other = info(&rt, "sent-note-outcome-1");
    assert!(same(other.text_color.unwrap(), ink(&l, &decl(".lc-sentnote__outcome", "color"))));
    // Before the change is known there is nothing to say about it.
    assert!(!window("", 1100.0).elements().iter().any(|e| e.key.as_deref() == Some("sent-note-outcome-0")));
}

#[test]
fn a_long_place_ends_in_an_ellipsis_and_leaves_the_outcome_its_room() {
    let l = Look::new(true);
    let rt = window("long after", 1100.0);
    let head = info(&rt, "sent-note-head-0").rect;
    let place = info(&rt, "sent-note-place-0").rect;
    let outcome = info(&rt, "sent-note-outcome-0").rect;
    // `.lc-sentnote__place { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap }` and the
    // outcome `flex: none`, `gap: space-4` between them (shell.css:1085-1105).
    let full = notes(true)[0].path.trim_start_matches(&format!("{FOLDER}/")).to_owned() + ":1";
    let caption = px(&l, &decl(".lc-sentnote__place", "font-size"));
    assert!(rune::text::advance(&full, rune::TextStyle { size: caption, ..l.ty.mono }) > place[2] + 1.0, "it was cut: {place:?}");
    assert!(near(outcome[0] - (place[0] + place[2]), px(&l, &decl(".lc-sentnote__head", "gap"))), "{place:?} {outcome:?}");
    assert!(near(outcome[0] + outcome[2], head[0] + head[2]));
    assert!(near(place[3], outcome[3]) || place[3] < 20.0, "one line: {place:?}");
}

#[test]
fn the_quoted_code_is_the_mono_caption_and_the_note_the_description_size() {
    let l = Look::new(true);
    let rt = window("after", 1100.0);
    let code = info(&rt, "sent-note-code-0");
    // `.lc-sentnote__code` (shell.css:1111-1118): mono caption in text-secondary.
    let size = px(&l, &decl(".lc-sentnote__code", "font-size"));
    assert!(wide(code.rect[2], rune::text::advance("const port = 3000", rune::TextStyle { size, ..l.ty.mono })), "{}", code.rect[2]);
    assert!(same(code.text_color.unwrap(), ink(&l, &decl(".lc-sentnote__code", "color"))));
    // `.lc-sentnote__text` (:1120-1124): the description size, text-primary.
    let words = info(&rt, "sent-note-text-0");
    let size = px(&l, &decl(".lc-sentnote__text", "font-size"));
    assert!(wide(words.rect[2], rune::text::advance("Read the port from PORT.", rune::TextStyle { size, ..l.ty.body })), "{}", words.rect[2]);
    assert!(same(words.text_color.unwrap(), ink(&l, &decl(".lc-sentnote__text", "color"))));
    // A long one stays on its line, cut at the row's edge.
    let row = info(&rt, "sent-note-0").rect;
    assert!(code.rect[0] + code.rect[2] <= row[0] + row[2] - px(&l, &part(".lc-sentnote", "padding", 1)) + 0.5);
    // A note with no code has no code line.
    assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("sent-note-code-1")));
}
