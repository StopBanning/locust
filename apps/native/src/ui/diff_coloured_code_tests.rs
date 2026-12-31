//! The diff's live text and word marks. The values come from Electron's shell and appearance tokens.
use super::*;
use crate::diff_view::diff_view_ported_tests::draw;
use rune::ElementInfo;

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");
const EDIT: &str = "--- a/src/cart.ts
+++ b/src/cart.ts
@@ -1,4 +1,4 @@
 /* the cart,
    priced */
-export const total = (items: number[]) => sum(items) * 2
+export const total = (items: number[]) => sum(items)
 const label = \"done\"";

fn token(key: &str, dark: bool) -> Color {
    let (base, light) = TOKENS.split_once(":root[data-theme='light'] {").unwrap();
    let appearance = if dark { base } else { light };
    let value = appearance.split_once(&format!("--lc-{key}: ")).unwrap().1.split(';').next().unwrap();
    color(value)
}

fn ink(key: &str, dark: bool) -> Color {
    let key = SHELL.split_once(&format!("--shiki-token-{key}: var(--lc-")).unwrap().1.split(')').next().unwrap();
    token(key, dark)
}

/// KNOWN-DIFFERENCES, 23 Dec: the two colours that are not Electron's.
fn constant(dark: bool) -> Color {
    color(if dark { "#74d3cf" } else { "#075f5d" })
}

fn type_ink(dark: bool) -> Color {
    color(if dark { "#f0a875" } else { "#8f3f0c" })
}

fn code<'a>(els: &'a [ElementInfo], key: &str) -> impl Iterator<Item = &'a ElementInfo> {
    let row = els.iter().position(|el| el.key.as_deref() == Some(key)).unwrap();
    let cell = els.iter().position(|el| el.parent == Some(row) && el.key.as_deref() == Some("diff-code")).unwrap();
    els.iter().filter(move |el| el.parent == Some(cell) && el.text.is_some())
}

fn expect_paint(pieces: impl Iterator<Item = Color>, value: Color) {
    let pieces: Vec<_> = pieces.collect();
    assert!(!pieces.is_empty());
    assert!(pieces.iter().all(|&piece| piece == value), "{pieces:?} != {value:?}");
}

// case: keeps every character, the changed words marked over the colours
#[test]
fn diff_keeps_the_removed_words_over_the_syntax_ink_and_whole_comment() {
    for dark in [true, false] {
        let els = draw(EDIT, dark, 820.0, false).elements();
        let removed: Vec<_> = code(&els, "diff-row-0-2").collect();
        // KNOWN-DIFFERENCES, 23 Dec: a stronger ground than Electron's in the dark, Electron's own in the light.
        let marked = if dark { color("#5c2c2f") } else { token("diff-del-word", false) };
        let texts = |only_marked: bool| removed.iter().filter(|e| !only_marked || e.fill == marked)
            .map(|e| e.text.as_deref().unwrap()).collect::<String>();
        assert_eq!(texts(false), "export const total = (items: number[]) => sum(items) * 2");
        assert_eq!(texts(true), " * 2");
        assert!(removed.iter().any(|e| e.text.as_deref() == Some("export")
            && e.text_color == Some(ink("keyword", dark))));
        expect_paint(code(&els, "diff-row-0-1").filter_map(|el| el.text_color), ink("comment", dark));
    }
}

/// A changed word in several colours is one mark: rounded at its two outer ends and whole in between.
#[test]
fn a_changed_word_in_several_colours_has_no_notches_between_them() {
    let rt = draw(EDIT, true, 820.0, false);
    let els = rt.elements();
    let marked = color("#5c2c2f");
    let pieces: Vec<_> = code(&els, "diff-row-0-2").filter(|e| e.fill == marked).collect();
    assert!(pieces.len() > 1, "the mark is drawn in pieces: {pieces:?}");
    let radii = |piece: &ElementInfo| rt.instances.iter()
        .find(|i| (0..4).all(|k| (i.rect[k] - piece.rect[k]).abs() <= 1.0) && i.radii.iter().any(|r| *r > 0.0))
        .map(|i| i.radii);
    let corner = crate::look::shape::DIFF_VIEW_CODE_ROW_CORNER;
    let (first, last) = (radii(pieces[0]).expect("the start is rounded"), radii(pieces[pieces.len() - 1]).expect("the end is rounded"));
    assert_eq!(first, [corner, 0.0, 0.0, corner], "the start: its left two");
    assert_eq!(last, [0.0, corner, corner, 0.0], "the end: its right two");
    assert!(pieces[1..pieces.len() - 1].iter().all(|piece| radii(piece).is_none()), "nothing between is rounded");
}

// Electron pins the colored keyword and plain unknown grammar at a-change-is-coloured.test.tsx:55–63.
// This measures other inks from shell.css:1544–1559,2623–2634, without duplicating that case marker.
// case: is coloured as its two sides read, each a whole piece of code
#[test]
fn diff_paints_the_css_token_inks_and_keeps_the_two_plain_row_inks() {
    for dark in [true, false] {
        let els = draw(EDIT, dark, 820.0, false).elements();
        let removed = || code(&els, "diff-row-0-2");
        let unchanged = || code(&els, "diff-row-0-4");
        for (word, css) in [
            ("export", "keyword"), ("sum", "function"),
        ] {
            expect_paint(removed().filter(|el| el.text.as_deref() == Some(word)).filter_map(|el| el.text_color),
                ink(css, dark));
        }
        expect_paint(removed().filter(|el| el.text.as_deref() == Some("2")).filter_map(|el| el.text_color), constant(dark));
        expect_paint(unchanged().filter(|el| el.text.as_deref() == Some("\"done\"")).filter_map(|el| el.text_color),
            ink("string", dark));
        let plain = draw(&EDIT.replace(".ts", ".txt"), dark, 820.0, false).elements();
        expect_paint(code(&plain, "diff-row-0-2").filter_map(|el| el.text_color), token("diff-code", dark));
        expect_paint(code(&plain, "diff-row-0-4").filter_map(|el| el.text_color), token("text-secondary", dark));
    }
}

// No Electron diff test pins the limit. DiffView.tsx:93–107 waits for both sides.
// codeColors.ts:101,158–160 rejects a side above 60,000 JavaScript character units.
// case: is drawn plain when the colours do not spell the row
#[test]
fn diff_oversized_hunk_behind_the_fold_leaves_visible_edits_plain() {
    let folded = "🪴".repeat(30_000);
    let patch = format!(
        "--- a/a.ts\n+++ b/a.ts\n@@ -1,5 +1,5 @@\n-const before = 1\n+const after = 1\n 1\n 2\n 3\n //{folded}"
    );
    let els = draw(&patch, true, 820.0, false).elements();
    assert!(els.iter().any(|el| el.key.as_deref() == Some("diff-fold-0-5")));
    for key in ["diff-row-0-0", "diff-row-0-1"] {
        expect_paint(code(&els, key).filter_map(|el| el.text_color), token("diff-code", true));
    }
}

#[test]
fn diff_colors_at_the_electron_boundary_counting_surrogate_pairs_twice() {
    let short = "const short = 1";
    let long = format!("const x = 1   //{}", "🪴".repeat(29_992));
    assert_eq!(long.encode_utf16().count(), 60_000);
    assert!(!colour_hunk(Some("ts"), &long, short)[1].is_empty());
    let oversized = long + " ";
    for sides in [(&oversized[..], short), (short, &oversized[..])] {
        assert!(colour_hunk(Some("ts"), sides.0, sides.1).iter().all(|side| side.is_empty()));
    }
}

// KNOWN-DIFFERENCES, 23 Dec: every type is orange, a TypeScript built-in too (codeColors.ts:26–27 scopes those as
// constants).
#[test]
fn diff_typescript_builtin_types_take_the_type_ink_on_both_sides() {
    let types = ["any", "bigint", "boolean", "never", "number", "object", "string", "symbol", "unknown"];
    let names = types.join(" | ");
    let patch = format!("--- a/a.ts\n+++ b/a.ts\n@@ -1 +1 @@\n-type Before = {names}\n+type After = {names}\n");
    for dark in [true, false] {
        let els = draw(&patch, dark, 820.0, false).elements();
        for key in ["diff-row-0-0", "diff-row-0-1"] {
            for word in types {
                expect_paint(code(&els, key).filter(|el| el.text.as_deref() == Some(word))
                    .filter_map(|el| el.text_color), type_ink(dark));
            }
        }
    }
}

// case: codeColors.ts:59–63,118–125: .mts and .cts use the same grammar as .ts
#[test]
fn diff_typescript_module_extensions_colour_their_types() {
    for ext in ["mts", "cts"] {
        let patch = EDIT.replace(".ts", &format!(".{ext}"));
        for dark in [true, false] {
            let els = draw(&patch, dark, 820.0, false).elements();
            expect_paint(code(&els, "diff-row-0-2").filter(|el| el.text.as_deref() == Some("number"))
                .filter_map(|el| el.text_color), type_ink(dark));
        }
    }
}

/// The row's own cell with this key.
fn cell<'a>(els: &'a [ElementInfo], row: &str, key: &str) -> Option<&'a ElementInfo> {
    let row = els.iter().position(|el| el.key.as_deref() == Some(row)).unwrap();
    els.iter().find(|el| el.parent == Some(row) && el.key.as_deref() == Some(key))
}

// KNOWN-DIFFERENCES, 23 Dec: Claude Code's bar down a changed line, whole when added and hatched when removed.
#[test]
fn a_changed_line_wears_its_edge_from_top_to_foot_and_an_unchanged_one_none() {
    let long = "word ".repeat(60);
    let patch = format!("--- a/a.txt\n+++ b/a.txt\n@@ -1,3 +1,3 @@\n same\n-old {long}\n+new {long}\n");
    for dark in [true, false] {
        let els = draw(&patch, dark, 520.0, false).elements();
        assert!(cell(&els, "diff-row-0-0", "diff-edge").is_none());
        for (key, whole) in [("diff-row-0-1", false), ("diff-row-0-2", true)] {
            let line = els.iter().find(|el| el.key.as_deref() == Some(key)).unwrap();
            let edge = cell(&els, key, "diff-edge").unwrap();
            assert!(line.rect[3] > 40.0, "the line wraps: {:?}", line.rect);
            assert_eq!((edge.rect[0], edge.rect[1], edge.rect[2]), (line.rect[0], line.rect[1], 4.0));
            assert!((edge.rect[3] - line.rect[3]).abs() < 0.5, "{:?} vs {:?}", edge.rect, line.rect);
            // Told apart without colour: only the added line's bar is one unbroken fill.
            assert_eq!(edge.fill == token("diff-add-mark", dark), whole);
            assert_eq!(edge.fill == Color::TRANSPARENT, !whole);
        }
    }
}

// Too short a hatch would leave the foot of a wrapped line with no mark at all.
#[test]
fn a_removed_lines_hatch_is_drawn_for_every_row_it_wraps_onto() {
    let line = "word ".repeat(60);
    let patch = format!("--- a/a.txt\n+++ b/a.txt\n@@ -1,2 +1 @@\n-{line}\n same\n");
    for width in [820.0, 520.0, 380.0] {
        let rt = draw(&patch, true, width, false);
        let els = rt.elements();
        let tall = |key: &str| els.iter().find(|el| el.key.as_deref() == Some(key)).unwrap().rect[3];
        let rows = (tall("diff-row-0-0") / tall("diff-row-0-1")).round() as usize;
        assert!(rows > 1, "the line wraps at {width}");
        assert!(crate::diff_view::most_lines(&line) >= rows, "{rows} rows at {width}");
        let edge = cell(&els, "diff-row-0-0", "diff-edge").unwrap();
        let deepest = rt.instances.iter()
            .filter(|i| {
                i.params[1] == rune::render::KIND_TRIANGLE
                    && i.rect[0] >= edge.rect[0] - 0.5
                    && i.rect[0] + i.rect[2] <= edge.rect[0] + edge.rect[2] + 0.5
            })
            .map(|i| i.rect[1] + i.rect[3])
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(deepest >= edge.rect[1] + edge.rect[3] - 0.5,
            "hatch stops above row foot at {width}: {deepest} < {:?}", edge.rect);
    }
}

// The sheet a removed line's hatch is drawn on is cut at the row, so it never runs into the line below.
#[test]
fn a_removed_lines_hatch_stays_inside_its_own_row() {
    let patch = "--- a/a.txt\n+++ b/a.txt\n@@ -1,2 +1 @@\n-one short line, then nothing\n same\n";
    let rt = draw(patch, true, 820.0, false);
    let els = rt.elements();
    let (edge, line) = (cell(&els, "diff-row-0-0", "diff-edge").unwrap(), cell(&els, "diff-row-0-1", "diff-code").unwrap());
    assert!(edge.rect[1] + edge.rect[3] <= line.rect[1] + 0.5);
    let hatches: Vec<_> = rt.instances.iter().filter(|i| {
        i.params[1] == rune::render::KIND_TRIANGLE
            && i.rect[0] >= edge.rect[0] - 0.5
            && i.rect[0] + i.rect[2] <= edge.rect[0] + edge.rect[2] + 0.5
    }).collect();
    assert!(!hatches.is_empty(), "removed line draws its hatch");
    assert!(hatches.iter().all(|i| i.clip[3] <= line.rect[1] + 0.5),
        "hatch is not clipped to its own row before {:?}: {:?}",
        line.rect, hatches.iter().map(|i| i.clip).collect::<Vec<_>>());
}

#[test]
fn changed_lines_stand_off_the_panel_in_the_dark_and_keep_electrons_grounds_in_the_light() {
    let ground = |dark, key| draw(EDIT, dark, 820.0, false).elements().into_iter()
        .find(|el| el.key.as_deref() == Some(key)).unwrap().fill;
    assert_eq!(ground(true, "diff-row-0-2"), color("#402121"));
    assert_eq!(ground(true, "diff-row-0-3"), color("#1f3524"));
    assert_eq!(ground(true, "diff-row-0-4"), token("diff-surface", true));
    assert_eq!(ground(false, "diff-row-0-2"), token("diff-del-bg", false));
    assert_eq!(ground(false, "diff-row-0-3"), token("diff-add-bg", false));
}

// The quiet inks lift with the dark grounds, and only there.
#[test]
fn line_numbers_and_punctuation_stay_readable_on_the_stronger_grounds() {
    let number = |els: &[ElementInfo], row: &str, key: &str| {
        let at = els.iter().position(|el| el.key.as_deref() == Some(row)).unwrap();
        let gutter = els.iter().position(|el| el.parent == Some(at) && el.key.as_deref() == Some(key)).unwrap();
        els.iter().find(|el| el.parent == Some(gutter)).unwrap().text_color.unwrap()
    };
    let equals = |els: &[ElementInfo], row: &str| code(els, row).find(|el| el.text.as_deref() == Some("=")).unwrap()
        .text_color.unwrap();
    let dark = draw(EDIT, true, 820.0, false).elements();
    let light = draw(EDIT, false, 820.0, false).elements();
    let lifted = color("#a3a5a2");
    assert_eq!((number(&dark, "diff-row-0-2", "diff-old"), equals(&dark, "diff-row-0-2")), (lifted, lifted));
    assert_eq!((number(&dark, "diff-row-0-3", "diff-new"), equals(&dark, "diff-row-0-3")), (lifted, lifted));
    assert_eq!((number(&dark, "diff-row-0-4", "diff-old"), equals(&dark, "diff-row-0-4")),
        (token("diff-gutter", true), token("text-muted", true)));
    assert_eq!((number(&light, "diff-row-0-2", "diff-old"), equals(&light, "diff-row-0-2")),
        (token("diff-gutter", false), token("text-muted", false)));
}
