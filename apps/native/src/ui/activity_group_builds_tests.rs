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

fn made() -> (usize, usize) {
    (locust_core::activity_entries::net_entries_made(), locust_core::steps_line::steps_lines_made())
}

fn since(before: (usize, usize)) -> (usize, usize) {
    let now = made();
    (now.0 - before.0, now.1 - before.1)
}

fn running_edit(path: &str, patch: &str) -> ledger::Item {
    let mut item = edit(path, patch);
    if let ledger::Item::Tool { status, detail, .. } = &mut item {
        *status = ledger::Status::Running;
        detail.finished = false;
    }
    item
}

const NOTES: &str = "--- a/notes.md\n+++ b/notes.md\n@@ -1 +1,2 @@\n one\n+two";
const MORE: &str = "--- a/more.md\n+++ b/more.md\n@@ -1 +1,2 @@\n one\n+two";

// case (O36): a group whose steps have not changed since the last build reuses its files and its line
#[test]
fn an_unchanged_group_works_out_its_files_and_line_once_across_builds() {
    let mut s = State::default();
    crate::scenes::composer_base_scene(&mut s, false);
    let items = vec![edit("o36-same.md", NOTES)];
    let before = made();
    drop(activity_group(&items, &Palette::new(false), &s, "o36-same"));
    drop(activity_group(&items, &Palette::new(false), &s, "o36-same"));
    drop(activity_group(&items, &Palette::new(false), &s, "o36-same"));
    assert_eq!(since(before), (1, 1), "three builds of an unchanged group parse its patches and word its line once");
}

// case (O36): a step that finishes, or a step added, is worked out again and shows on the line
#[test]
fn a_group_whose_steps_change_is_worked_out_again() {
    let mut s = State::default();
    crate::scenes::composer_base_scene(&mut s, false);
    let p = Palette::new(false);
    let running = vec![running_edit("o36-grow.md", NOTES)];
    let done = vec![edit("o36-grow.md", NOTES)];
    let grown = vec![edit("o36-grow.md", NOTES), edit("o36-more.md", MORE)];
    let fresh = |items: &[ledger::Item]| locust_core::steps_line::steps_line(items, items.iter().all(|i| matches!(i, ledger::Item::Tool { detail, .. } if detail.finished)), None, false);
    // A running edit and the finished one draw the same line ("Edited notes.md"); a second file changes it.
    let (line_done, line_grown) = (fresh(&done), fresh(&grown));
    assert_ne!(line_done, line_grown, "the test needs steps whose line changes as the group grows");
    let before = made();
    drop(activity_group(&running, &p, &s, "o36-grow"));
    drop(activity_group(&done, &p, &s, "o36-grow"));
    drop(activity_group(&grown, &p, &s, "o36-grow"));
    assert_eq!(since(before), (3, 3), "each change in the group's steps is worked out again");
    let mut rt = rune::Runtime::new((s, grown), |(s, items), _| activity_group(items, &Palette::new(false), s, "o36-grow"), (700.0, 900.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let shown = rt.elements().iter().filter_map(|e| e.text.clone()).collect::<Vec<_>>().join("\n");
    assert!(shown.contains(&line_grown.segments[0].text), "the grown group's line shows, not the one it had: {shown}");
    assert!(!shown.contains(&line_done.segments[0].text) || line_grown.segments[0].text.contains(&line_done.segments[0].text), "{shown}");
}

// case (O36): the group's own finished state reaches its line: a finished group's background step that never said it
// ended "did not report"; while the group runs, it is "working in the background"
#[test]
fn a_finished_group_words_its_line_as_finished() {
    let mut s = State::default();
    crate::scenes::composer_base_scene(&mut s, false);
    let server = ledger::Item::Tool {
        name: "shell".into(), summary: "npm run dev o36".into(), status: ledger::Status::Done,
        detail: Box::new(ledger::ToolDetail { id: "o36-server".into(), finished: true, background: true, ..Default::default() }),
    };
    let items = vec![server];
    let said = |finished: bool| {
        let line = locust_core::steps_line::steps_line(&items, finished, None, false);
        line.segments.iter().map(|g| g.text.clone()).collect::<Vec<_>>().join(" ")
    };
    let (as_finished, as_running) = (said(true), said(false));
    assert!(as_finished.contains("did not report") && as_running.contains("working in the background"),
        "the test needs a step whose line depends on the group being finished: {as_finished} / {as_running}");
    let mut rt = rune::Runtime::new((s, items.clone()), |(s, items), _| activity_group(items, &Palette::new(false), s, "o36-finished"), (700.0, 900.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let shown = rt.elements().iter().filter_map(|e| e.text.clone()).collect::<Vec<_>>().join("\n");
    assert!(shown.contains("did not report"), "a finished group says its background step did not report: {shown}");
    assert!(!shown.contains("working in the background"), "a finished group is not working: {shown}");
}

// case (O36): the same steps opened or closed, or in another folder, are their own line
#[test]
fn the_same_steps_open_or_in_another_folder_are_worked_out_for_that() {
    let mut s = State::default();
    crate::scenes::composer_base_scene(&mut s, false);
    let p = Palette::new(false);
    let items = vec![edit("o36-open.md", NOTES)];
    let key = format!("o36-open/group/{}", activity_id(&items[0]));
    let before = made();
    drop(activity_group(&items, &p, &s, "o36-open"));
    s.activity_open.insert(key, true);
    drop(activity_group(&items, &p, &s, "o36-open"));
    assert_eq!(since(before).1, 2, "opening the group words its line for the open state");
}

// case (O36): the same steps seen from another folder are worked out for that folder
#[test]
fn the_same_steps_in_another_folder_are_worked_out_again() {
    let mut s = State::default();
    s.ledger = None;
    s.teammates.push(crate::Teammate { id: "o36".into(), name: "Iris".into(), role: "Custom".into(), model: None, runtime: Some("opencode".into()), folder: Some("/work/one".into()), runs_in: "ask".into(), account: None, busy: false });
    s.selected = s.teammates.len() - 1;
    s.conversations.insert("o36".into(), Default::default());
    assert_eq!(selected_conversation(&s).and_then(|(t, _)| t.folder.clone()).as_deref(), Some("/work/one"), "the test needs a folder");
    let p = Palette::new(false);
    let items = vec![edit("o36-folder.md", NOTES)];
    let before = made();
    drop(activity_group(&items, &p, &s, "o36-folder"));
    drop(activity_group(&items, &p, &s, "o36-folder"));
    s.teammates[s.selected].folder = Some("/work/two".into());
    drop(activity_group(&items, &p, &s, "o36-folder"));
    assert_eq!(since(before), (2, 2), "a second folder works its files and line out once more");
}
