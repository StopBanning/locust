//! Written spacing exercised through the actual conversation renderer, not an
//! isolated Markdown stand-in. Referee: Electron 3f8b2e0b2.
use super::*;

fn window(body: &str, dark: bool) -> Box<rune::Runtime<State>> {
    let mut s = State::default();
    crate::scenes::reply_code_scene(&mut s);
    let pane = s.ledger.as_mut().unwrap();
    let ledger::Item::Assistant { text, .. } = pane.items.last_mut().unwrap() else { unreachable!() };
    *text = body.into();
    pane.snapshot.items.clone_from(&pane.items);
    s.appearance = Some(dark);
    s.browser.initialized = true;
    s.image_cache = Some(std::sync::Arc::new(rune::ImageCache::new(std::sync::Arc::new(|| {}))));
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = Box::new(rune::Runtime::with_text(
        s, crate::view, (1215.0, 1100.0), rune::Env::new(dark, 1.0), fonts,
    ));
    for _ in 0..20 { rt.frame(1.0 / 60.0); }
    rt
}

fn word(rt: &rune::Runtime<State>, wanted: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.path.contains("/messages/") && e.text.as_deref() == Some(wanted))
        .unwrap_or_else(|| panic!("no reply text {wanted:?}"))
}

fn near(actual: f32, expected: f32, what: &str) {
    assert!((actual - expected).abs() <= 0.15, "{what}: {actual:.3}pt, expected {expected:.3}pt");
}

fn vertical_gap(a: &rune::ElementInfo, b: &rune::ElementInfo) -> f32 {
    b.rect[1] - a.rect[1] - a.rect[3]
}

// Electron agentText.ts:219–224,420–424; ThreadItems.tsx:589–594;
// shell.css:1471,17152–17157: there several written empty lines are several
// empty lines. Known difference (27 Dec 2026): two paragraphs stand 12 apart however many
// were written between them, as in every client whose replies these are.
#[test]
fn adjacent_reply_paragraphs_stand_12_apart_however_many_empty_lines_were_written() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    for dark in [true, false] {
        let rt = window("\n\nFirst paragraph.\n\nSecond paragraph.\n\t\n \n\nThird paragraph.\n\n\n\nFourth paragraph.\n\n", dark);
        let first = word(&rt, "First paragraph.");
        let second = word(&rt, "Second paragraph.");
        let third = word(&rt, "Third paragraph.");
        let fourth = word(&rt, "Fourth paragraph.");
        let line = crate::look::reading_size::line("standard");
        near(first.rect[3], line, "a single prose line");
        near(vertical_gap(&first, &second), 12.0, "one blank line");
        near(vertical_gap(&second, &third), 12.0, "three written blanks including whitespace-only lines");
        near(vertical_gap(&third, &fourth), 12.0, "a run of bare newlines");
    }
}

// Electron agentText.ts:219–224; shell.css:1526–1532. Blank lines next to
// lists, headings or fences do not pad these separate flex children.
#[test]
fn extra_blank_source_lines_do_not_pad_structural_reply_blocks() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let source = "Before list.\n\n- Parent point\n  - Nested point\n\nAfter list.\n\n## A heading\n\nBefore code.\n\n```text\nleaf_code\n```\n\nAfter code.";
    // decision.ts:252–254 normalizes consecutive bare LF before the
    // renderer. Include retained whitespace-only lines to reach the
    // structural edge with more than one actual blank.
    let tall = source.replace("\n\n", "\n \n\t\n\n");
    let words = ["Before list.", "Parent point", "Nested point", "After list.", "A heading", "Before code.", "leaf_code", "After code."];
    let measure = |body| {
        let rt = window(body, true);
        let first = word(&rt, words[0]);
        let parent = word(&rt, words[1]);
        let nested = word(&rt, words[2]);
        assert!(nested.rect[0] > parent.rect[0], "the nested item keeps its indent");
        let rows = words.map(|w| word(&rt, w).rect[1] - first.rect[1]);
        rows
    };
    let normal = measure(source);
    let tall = measure(tall.as_str());
    for (i, (a, b)) in normal.into_iter().zip(tall).enumerate() {
        near(b, a, words[i]);
    }
}

// Electron ThreadItems.tsx:589–594 and shell.css:17152–17157 put the
// inline formula in its sentence without losing surrounding prose gaps.
#[test]
fn inline_math_stays_in_its_sentence_between_written_prose_gaps() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let measure = |body| {
        let rt = window(body, true);
        let before = word(&rt, "Opening prose.");
        let after = word(&rt, "Closing prose.");
        let elements = rt.elements();
        let image = elements.iter().find(|e| e.role == "image" && e.label.as_deref() == Some("c_1 = y")).expect("actual inline formula image");
        let sentence = elements.iter().find(|e| e.text.as_deref().is_some_and(|s| s.starts_with("Formula"))).expect("inline formula's preceding word");
        assert!(image.rect[0] >= sentence.rect[0] + sentence.rect[2] - 1.0);
        assert!((image.rect[1] - sentence.rect[1]).abs() < crate::look::reading_size::line("standard"));
        (sentence.rect[1] - before.rect[1], after.rect[1] - sentence.rect[1])
    };
    let short = measure("Opening prose.\n\nFormula $c_1 = y$ follows.\n\nClosing prose.");
    let long = measure("Opening prose.\n \n\t\nFormula $c_1 = y$ follows.\n \n\t\n \nClosing prose.");
    let line = crate::look::reading_size::line("standard");
    for (got, what) in [(short.0, "before inline math"), (short.1, "after it"), (long.0, "after an extra blank"), (long.1, "before two extra blanks")] {
        near(got, line + 12.0, what);
    }
    // The blocks around it keep the room they have beside any other paragraph.
    let rt = window("Formula $c_1 = y$ first.\n\n## A heading\n\nThen $c_1 = y$ again.\n\n- An item", true);
    let formula = word(&rt, "Formula");
    let heading = word(&rt, "A heading");
    let then = word(&rt, "Then");
    let item = word(&rt, "An item");
    near(heading.rect[1] - formula.rect[1] - line, 24.0, "a heading under a formula's paragraph");
    near(vertical_gap(&heading, &then), 10.0, "a formula's paragraph under a heading");
    near(item.rect[1] - then.rect[1] - line, 12.0, "a list under a formula's paragraph");
}

// SelectionAsk.tsx:29–42,62–65 reads the selection after a pointer release.
// The same text nodes must still participate across the expanded visual gap.
#[test]
fn a_selection_crosses_the_written_prose_gap_without_losing_text() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut rt = window("First selected paragraph.\n \n\t\nSecond selected paragraph.", true);
    let board = rune::clipboard::memory();
    rt.use_clipboard(&board);
    let a = word(&rt, "First selected paragraph.");
    let b = word(&rt, "Second selected paragraph.");
    near(vertical_gap(&a, &b), 12.0, "blank lines in the selectable reply");
    let from = (a.rect[0] + 1.0, a.rect[1] + a.rect[3] / 2.0);
    let to = (b.rect[0] + b.rect[2] - 1.0, b.rect[1] + b.rect[3] / 2.0);
    rt.pointer_down(from.0, from.1);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(to.0, to.1);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(to.0, to.1);
    rt.frame(1.0 / 60.0);
    assert_eq!(word(&rt, "First selected paragraph.").selected.as_deref(), Some("First selected paragraph."));
    assert_eq!(word(&rt, "Second selected paragraph.").selected.as_deref(), Some("Second selected paragraph."));
    rt.key(rune::KeyEvent { key: rune::Key::Command('c'), mods: rune::Mods { cmd: true, logo: true, ..Default::default() } });
    rt.frame(1.0 / 60.0);
    let copied = board.text().expect("the two prose blocks were copied");
    assert_eq!(copied.lines().filter(|line| !line.is_empty()).collect::<Vec<_>>(),
        ["First selected paragraph.", "Second selected paragraph."]);
}
