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
        let marked = token("diff-del-word", dark);
        let texts = |only_marked: bool| removed.iter().filter(|e| !only_marked || e.fill == marked)
            .map(|e| e.text.as_deref().unwrap()).collect::<String>();
        assert_eq!(texts(false), "export const total = (items: number[]) => sum(items) * 2");
        assert_eq!(texts(true), " * 2");
        assert!(removed.iter().any(|e| e.text.as_deref() == Some("export")
            && e.text_color == Some(ink("keyword", dark))));
        expect_paint(code(&els, "diff-row-0-1").filter_map(|el| el.text_color), ink("comment", dark));
    }
}

// Electron pins the colored keyword and plain unknown grammar at a-change-is-coloured.test.tsx:55–63.
// This measures other inks from shell.css:1544–1559,2623–2634, without duplicating that case marker.
#[test]
fn diff_paints_the_css_token_inks_and_keeps_the_two_plain_row_inks() {
    for dark in [true, false] {
        let els = draw(EDIT, dark, 820.0, false).elements();
        let removed = || code(&els, "diff-row-0-2");
        let unchanged = || code(&els, "diff-row-0-4");
        for (word, css) in [
            ("export", "keyword"), ("sum", "function"), ("2", "constant"),
        ] {
            expect_paint(removed().filter(|el| el.text.as_deref() == Some(word)).filter_map(|el| el.text_color),
                ink(css, dark));
        }
        expect_paint(unchanged().filter(|el| el.text.as_deref() == Some("\"done\"")).filter_map(|el| el.text_color),
            ink("string", dark));
        let plain = draw(&EDIT.replace(".ts", ".txt"), dark, 820.0, false).elements();
        expect_paint(code(&plain, "diff-row-0-2").filter_map(|el| el.text_color), token("diff-code", dark));
        expect_paint(code(&plain, "diff-row-0-4").filter_map(|el| el.text_color), token("text-secondary", dark));
    }
}

// No Electron diff test pins the limit. DiffView.tsx:93–107 waits for both sides.
// codeColors.ts:101,158–160 rejects a side above 60,000 JavaScript character units.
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

// case: codeColors.ts:26–27,140–143 and shell.css:1552: Shiki's TypeScript built-ins use constant ink
#[test]
fn diff_typescript_builtin_types_take_the_constant_ink_on_both_sides() {
    let types = ["any", "bigint", "boolean", "never", "number", "object", "string", "symbol", "unknown"];
    let names = types.join(" | ");
    let patch = format!("--- a/a.ts\n+++ b/a.ts\n@@ -1 +1 @@\n-type Before = {names}\n+type After = {names}\n");
    for dark in [true, false] {
        let els = draw(&patch, dark, 820.0, false).elements();
        for key in ["diff-row-0-0", "diff-row-0-1"] {
            for word in types {
                expect_paint(code(&els, key).filter(|el| el.text.as_deref() == Some(word))
                    .filter_map(|el| el.text_color), ink("constant", dark));
            }
        }
    }
}

// case: codeColors.ts:59–63,118–125: .mts and .cts use the same grammar as .ts
#[test]
fn diff_typescript_module_extensions_keep_the_constant_ink() {
    for ext in ["mts", "cts"] {
        let patch = EDIT.replace(".ts", &format!(".{ext}"));
        for dark in [true, false] {
            let els = draw(&patch, dark, 820.0, false).elements();
            expect_paint(code(&els, "diff-row-0-2").filter(|el| el.text.as_deref() == Some("number"))
                .filter_map(|el| el.text_color), ink("constant", dark));
        }
    }
}
