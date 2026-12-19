//! Electron a-count-says-only-what-changed.test.tsx:15–28 and shell.css:2650–2655.
use super::*;
use rune::{ElementInfo, Env, Runtime};

fn shown(a: usize, d: usize, dark: bool) -> Vec<ElementInfo> {
    let mut patch = format!("--- a/src/x.ts\n+++ b/src/x.ts\n@@ -1,{d} +1,{a} @@\n");
    for i in 0..d {
        patch.push_str(&format!("-removed{i}\n"));
    }
    for i in 0..a {
        patch.push_str(&format!("+added{i}\n"));
    }
    // The panel's header is the real call site. Keep the file folded to read the header on its own.
    let mut state = State::default();
    crate::pages::show(&mut state, crate::pages::Page::Changes);
    state.changes.diff = Some(Ok(changes::Folder { files: changes::parse(&patch), ..Default::default() }));
    state.changes.folded.insert(0);
    let draw: fn(&State, &mut Cx<State>) -> El = if dark {
        |s, _| head(s, &independent_status_ink(true), false)
    } else {
        |s, _| head(s, &independent_status_ink(false), false)
    };
    let mut rt = Runtime::new(state, draw, (820.0, 100.0), Env::new(dark, 1.0));
    rt.frame(0.0);
    rt.elements()
}

// The shipped status and diff swatches currently share their RGB values. Make the
// unrelated status colours distinct here so this checks CSS's diff-token binding.
fn independent_status_ink(dark: bool) -> Palette {
    let mut palette = Palette::new(dark);
    palette.green = color("#119933");
    palette.red = color("#a13239");
    palette
}

fn counts(els: &[ElementInfo]) -> Vec<(&str, Color)> {
    els.iter().filter_map(|e| {
        let t = e.text.as_deref()?;
        if t.starts_with(['+', '−']) { Some((t, e.text_color?)) } else { None }
    }).collect()
}

// case: says only the added lines of a new file, with no red zero
#[test]
fn line_counts_draws_only_the_added_side_in_diff_green() {
    assert_eq!(counts(&shown(299, 0, true)), [("+299", color("#7fc97f"))]);
    assert_eq!(counts(&shown(299, 0, false)), [("+299", color("#2e8540"))]);
}

// case: says only the removed lines of a deletion
#[test]
fn line_counts_draws_only_the_removed_side_in_diff_red() {
    assert_eq!(counts(&shown(0, 12, true)), [("−12", color("#e4685d"))]);
    assert_eq!(counts(&shown(0, 12, false)), [("−12", color("#c9443a"))]);
}

// case: says both sides of an edit, a space between them
#[test]
fn line_counts_draws_both_sides_with_a_space_and_the_same_diff_inks() {
    let els = shown(5, 3, true);
    assert_eq!(counts(&els), [("+5", color("#7fc97f")), ("−3", color("#e4685d"))]);
    let plus = els.iter().find(|e| e.text.as_deref() == Some("+5")).unwrap();
    let space = els.iter().find(|e| e.parent == plus.parent && e.text.as_deref() == Some(" ")).unwrap();
    let minus = els.iter().find(|e| e.text.as_deref() == Some("−3")).unwrap();
    assert!(space.rect[2] > 0.0 && minus.rect[0] > plus.rect[0] + plus.rect[2]);
}

// case: draws nothing for a change of neither (a rename)
#[test]
fn line_counts_has_no_number_on_a_rename_with_no_changed_lines() {
    let mut state = State::default();
    state.changes.diff = Some(Ok(changes::Folder { files: vec![changes::File {
        path: "renamed.ts".into(), status: "RENAMED".into(), hunks: Vec::new(),
    }], ..Default::default() }));
    let mut rt = Runtime::new(state, |s, _| head(s, &Palette::new(true), false), (820.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(counts(&rt.elements()).is_empty());
}

// No Electron case pins these slot widths; shell.css:7911–7914, 8011–8014 and 8201–8205 do.
#[test]
fn line_counts_draws_the_branch_in_13_point_mono_and_the_two_file_counts_in_11() {
    const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
    let rule = |selector: &str| {
        CSS.split_once(&format!("\n{selector} {{")).unwrap().1.split_once('}').unwrap().0
    };
    assert!(rule(".lc-changes__count").contains("var(--lc-text-description)"));
    assert!(rule(".lc-changes__filecount").contains("font-size: 11px"));
    assert!(rule(".lc-changes__treecount").contains("font-size: 11px"));
    let mut state = State::default();
    crate::pages::show(&mut state, crate::pages::Page::Changes);
    state.changes.files = true;
    state.changes.diff = Some(Ok(changes::Folder {
        files: changes::parse("--- a/src/x.ts\n+++ b/src/x.ts\n@@ -1 +1 @@\n-before\n+after\n"),
        ..Default::default()
    }));
    state.changes.folded.insert(0);
    let mut rt = Runtime::new(state, |s, _| view(s, &Palette::new(true)), (820.0, 480.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let els = rt.elements();
    let mut heights: Vec<f32> = els.iter()
        .filter(|e| e.text.as_deref() == Some("+1"))
        .map(|e| e.rect[3]).collect();
    heights.sort_by(f32::total_cmp);
    assert_eq!(heights.len(), 3, "branch, tree and file counts are all visible");
    for (observed, size) in heights.iter().zip([11.0, 11.0, 13.0]) {
        // CSS body leading (tokens.css --lc-leading-prose); Rune rounds to whole drawn points.
        assert!((observed - size * 1.55).abs() <= 1.0, "{heights:?}");
    }
}
