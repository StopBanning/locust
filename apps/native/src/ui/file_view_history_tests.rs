use super::*;

const PATH: &str = "plan.md";
const NOW: &str = "# Plan\nShip on Tuesday\n";
const MADE: &str = "diff --git a/plan.md b/plan.md\nnew file mode 100644\n--- /dev/null\n+++ b/plan.md\n@@ -0,0 +1,2 @@\n+# Plan\n+Ship on Monday\n";
const EDITED: &str = "diff --git a/plan.md b/plan.md\n--- a/plan.md\n+++ b/plan.md\n@@ -1,2 +1,2 @@\n # Plan\n-Ship on Monday\n+Ship on Tuesday\n";

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

fn edit(id: &str, diff: &str, truncated: bool) -> ledger::Item {
    ledger::Item::Tool {
        name: "Edit".into(),
        status: ledger::Status::Done,
        summary: PATH.into(),
        detail: Box::new(ledger::ToolDetail {
            id: id.into(),
            patch: Some(locust_core::activity_entries::Patch { text: diff.into(), added: 2, removed: 0, truncated }),
            ..Default::default()
        }),
    }
}

fn setup(dark: bool, truncated: bool) -> (Scratch, State) {
    let root = Scratch(std::env::temp_dir().join(format!("locust-file-view-history-{}-{}",
        std::process::id(), locust_core::invariants::unique_nanos())));
    std::fs::create_dir(&root.0).unwrap();
    std::fs::write(root.0.join(PATH), NOW).unwrap();
    let mut s = State::default();
    if dark { crate::scenes::thread_rich_scene(&mut s); }
    else { crate::scenes::thread_rich_light_scene(&mut s); }
    let pane = s.ledger.as_mut().unwrap();
    pane.header.folder = Some(root.0.to_string_lossy().into_owned());
    pane.items = vec![
        ledger::Item::User("Write the plan".into()),
        edit("first", MADE, false),
        ledger::Item::User("Change the day".into()),
        edit("second", EDITED, truncated),
    ];
    open_file(&mut s, FileTarget { path: PATH.into(), start: 0, end: 0 });
    (root, s)
}

fn has(rt: &rune::Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn words(rt: &rune::Runtime<State>, want: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.contains(want)))
}

fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing mounted {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.25);
}

fn viewer(dark: bool, truncated: bool) -> (Scratch, rune::Runtime<State>) {
    let (root, s) = setup(dark, truncated);
    let mut rt = rune::Runtime::with_text(s, crate::view, (1219.0, 800.0), rune::Env::new(dark, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono")));
    rt.frame(0.0);
    (root, rt)
}

// case: FileViewer.tsx:227–310 and App.tsx:4439–4454,11202: choose a historical
// turn in the actual viewer, first read its restored file, then its word change and its diff.
#[test]
fn the_historical_file_viewer_switches_between_the_file_words_and_lines() {
    let (_root, mut rt) = viewer(true, false);
    assert!(words(&rt, "CHANGED IN 2 TURNS"));
    assert!(words(&rt, "Ship on Tuesday"));
    press(&mut rt, "file-history-turn-0");
    assert!(words(&rt, "The file as it was after turn 1."));
    assert!(words(&rt, "Ship on Monday"));
    assert!(!has(&rt, "changes-doc-0"), "opening a turn first reconstructs its file");
    press(&mut rt, "file-history-as-change");
    assert!(has(&rt, "changes-doc-0"), "the historical viewer actually mounts DocumentChange");
    assert!(has(&rt, "file-history-as-lines"));
    press(&mut rt, "file-history-as-lines");
    assert!(has(&rt, "diff-view") && !has(&rt, "changes-doc-0"));
    press(&mut rt, "file-history-as-words");
    assert!(has(&rt, "changes-doc-0") && !has(&rt, "diff-view"));
    press(&mut rt, "file-history-now");
    assert!(!has(&rt, "changes-doc-0") && words(&rt, "Ship on Tuesday"));
}

// case: FileViewer.tsx:276–297. A later shortened patch cannot fake an earlier file.
#[test]
fn a_truncated_later_change_offers_words_without_a_fake_historical_file() {
    let (_root, mut rt) = viewer(false, true);
    press(&mut rt, "file-history-turn-0");
    assert!(words(&rt, "It cannot be shown as it was, because a later change to it was recorded cut short."));
    assert!(has(&rt, "changes-doc-0"));
    assert!(!has(&rt, "file-history-as-was"));
}
