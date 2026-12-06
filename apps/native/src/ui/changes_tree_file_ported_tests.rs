//! There is no Electron test for the tree's row giving the filename and counts without a badge.
//! ChangesPanel.tsx:357–373 and shell.css:7983–8014 specify these elements and their positions.
use super::*;
use rune::{Env, Runtime};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const PATCH: &str = "--- a/src/report.ts\n+++ b/src/report.ts\n@@ -1 +1,2 @@\n-before\n+after\n+added\n";

fn panel() -> Runtime<State> {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Changes);
    s.changes.files = true;
    s.changes.diff = Some(Ok(changes::Folder { files: changes::parse(PATCH), ..Default::default() }));
    s.changes.folded.insert(0);
    let mut rt = Runtime::new(s, |s, _| view(s, &Palette::new(true)), (760.0, 600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

#[test]
fn changes_tree_says_only_the_name_and_counts_with_the_files_own_indentation() {
    let rule = CSS.split_once("\n.lc-changes__treefile {").unwrap().1.split_once('}').unwrap().0;
    assert!(rule.contains("gap: 6px") && rule.contains("padding-right: 8px"));
    let rt = panel();
    let els = rt.elements();
    let i = els.iter().position(|e| e.key.as_deref() == Some("changes-tree-file-0")).unwrap();
    assert_eq!(els[i].label.as_deref(), Some("report.ts"));
    assert_eq!(els[i].help.as_deref(), Some("src/report.ts"));
    let kids: Vec<_> = els.iter().filter(|e| e.parent == Some(i)).collect();
    assert_eq!(kids.len(), 2, "the tree has the filename and counts, no file-type badge");
    assert_eq!(kids[0].text.as_deref(), Some("report.ts"));
    assert!(((kids[0].rect[0] - els[i].rect[0]) - 32.0).abs() <= 1.0);
    assert!(((els[i].rect[0] + els[i].rect[2]) - (kids[1].rect[0] + kids[1].rect[2]) - 8.0).abs() <= 1.0);
}

#[test]
fn changes_tree_press_reveals_its_file_and_stale_pressed_rows_do_not_open_a_substitution() {
    let mut rt = panel();
    let (x, y) = rt.find("changes-tree-file-0").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert!(!rt.state.changes.folded.contains(&0));
    assert!(rt.find("changes-file-0").is_some());
    let mut rt = panel();
    let (x, y) = rt.find("changes-tree-file-0").unwrap();
    let Some(Ok(diff)) = &mut rt.state.changes.diff else { unreachable!() };
    diff.files[0].path = "other.ts".into();
    // The old drawn row is still on screen when the press lands.
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    // Rune drains the queued press against the old hit targets before it builds.
    rt.frame(0.0);
    assert!(rt.state.changes.folded.contains(&0));
}
