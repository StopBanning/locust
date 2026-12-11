//! Perf pass, step 2 (11 Dec): a group of steps works out its changed files (`net_entries`, which parses every patch)
//! once per build, for its header counts, its picture strip and its rows together. It used to do so three times.

use super::*;

fn edit(path: &str, patch: &str) -> ledger::Item {
    ledger::Item::Tool {
        name: "edit".into(), summary: path.into(), status: ledger::Status::Done,
        detail: Box::new(ledger::ToolDetail {
            id: path.into(), finished: true,
            patch: Some(locust_core::activity_entries::Patch { text: patch.into(), ..Default::default() }),
            ..Default::default()
        }),
    }
}

// case: a group with changed files parses their patches once per build
#[test]
fn a_group_of_steps_works_out_its_changed_files_once_per_build() {
    let mut s = State::default();
    crate::scenes::composer_base_scene(&mut s, false);
    let items = vec![
        edit("notes.md", "--- a/notes.md\n+++ b/notes.md\n@@ -1 +1,2 @@\n one\n+two"),
        edit("shot.png", "--- /dev/null\n+++ b/shot.png\n@@ -0,0 +1 @@\n+binary"),
    ];
    let before = locust_core::activity_entries::net_entries_made();
    let group = activity_group(&items, &Palette::new(false), &s, "t");
    assert_eq!(locust_core::activity_entries::net_entries_made() - before, 1, "header, pictures and rows share one pass");
    drop(group);
    // The counts in the header are the same ones the old two-pass header gave.
    assert_eq!(
        locust_core::activity_entries::header_counts_of(&locust_core::activity_entries::net_entries(&items, None)),
        locust_core::activity_entries::header_counts(&items, None),
    );
}
