use super::*;
use rune::{ElementInfo, Env, Runtime};

fn css_px(rule: &str, property: &str) -> f32 {
    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    let block = css.split_once(rule).unwrap().1.split_once('}').unwrap().0;
    block.lines().find_map(|line| {
        line.trim_start().strip_prefix(property)?.trim().strip_suffix("px;")?.parse().ok()
    }).unwrap()
}

fn mount(diff: Option<Result<changes::Folder, String>>, dark: bool) -> Runtime<State> {
    let mut s = State::default();
    scene(&mut s);
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    s.changes.open = true;
    s.changes.diff = diff;
    s.changes.files = false;
    let mut rt = Runtime::with_text(
        s,
        |s, cx| {
            if s.changes.open {
                beside_view(s, &Palette::new(cx.system_dark()), 520.0, cx)
            } else {
                col()
            }
        },
        (520.0, 640.0),
        Env::new(dark, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES),
    );
    let (sans, mono) = crate::look::FAMILIES;
    rt.set_font_families(sans, mono);
    rt.frame(0.0);
    rt
}

fn element(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn says(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..12 { rt.frame(0.03); }
}

// case: apps/desktop/src/renderer/src/components/ChangesPanel.tsx:166–182 and shell.css:7964–7968,20883–20902.
#[test]
fn beside_changes_keeps_its_frame_and_close_in_loading_clean_and_no_repository_states() {
    for dark in [true, false] {
        let l = crate::look::controls::Look::new(dark);
        for (diff, words) in [
            (None, "Reading the folder’s changes…"),
            (Some(Ok(changes::Folder::default())), "Nothing has changed here since the branch left its base."),
            (Some(Err("native stderr is not shown here".into())), "This folder is not a git repository, so there are no changes to show."),
        ] {
            let mut rt = mount(diff, dark);
            let pane = element(&rt, "changes-panel");
            assert_eq!(pane.role, "complementary");
            assert_eq!(pane.rect[2], 520.0);
            assert_eq!(pane.fill, l.c("bg-chrome"));
            assert_eq!(pane.border, l.c("border-hairline"));
            assert!(says(&rt, words), "expected {words:?}");
            assert!(says(&rt, "Changes"));
            click(&mut rt, "changes-files");
            assert!(rt.find("changes-side").is_none());
            click(&mut rt, "changes-close");
            assert!(rt.find("changes-panel").is_none());
            assert!(crate::pages::is(&rt.state, crate::pages::Page::Conversation));
        }
    }
}

fn diff_fixture() -> changes::Folder {
    changes::Folder {
        base: "main".into(),
        branch: "review-fixture".into(),
        files: changes::parse(concat!(
            "diff --git a/docs/added.txt b/docs/added.txt\nnew file mode 100644\n--- /dev/null\n+++ b/docs/added.txt\n@@ -0,0 +1,2 @@\n+added first\n+added second\n",
            "diff --git a/src/modified.txt b/src/modified.txt\n--- a/src/modified.txt\n+++ b/src/modified.txt\n@@ -1,3 +1,3 @@\n first line\n-before\n+after\n last line\n",
            "diff --git a/src/removed.txt b/src/removed.txt\ndeleted file mode 100644\n--- a/src/removed.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-remove this line\n",
        )),
        ..changes::Folder::default()
    }
}

// case: apps/desktop/src/renderer/src/components/ChangesPanel.tsx:92–100,106–129,185–188,235–278,357–373.
#[test]
fn beside_changes_folds_each_file_and_tree_press_reopens_that_file() {
    let mut rt = mount(Some(Ok(diff_fixture())), true);
    assert!(says(&rt, "main → review-fixture"));
    assert!(rt.find("changes-side").is_none());
    let regions = || ["Changes to docs/added.txt", "Changes to src/modified.txt", "Changes to src/removed.txt"];
    let labels = |rt: &Runtime<State>| {
        rt.elements().into_iter().filter(|el| !el.exiting && el.role == "region")
            .filter_map(|el| el.label).collect::<Vec<_>>()
    };
    assert_eq!(labels(&rt), regions());
    click(&mut rt, "changes-file-1");
    assert_eq!(element(&rt, "changes-file-1").expanded, Some(false));
    assert_eq!(labels(&rt), [regions()[0], regions()[2]]);
    click(&mut rt, "changes-files");
    assert_eq!(element(&rt, "changes-side").rect[2], css_px(".lc-changes__side {", "width:"));
    assert_eq!(element(&rt, "changes-tree-folder-src/").expanded, Some(true));
    click(&mut rt, "changes-tree-folder-src/");
    assert_eq!(element(&rt, "changes-tree-folder-src/").expanded, Some(false));
    assert!(!rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("changes-tree-file-1")));
    click(&mut rt, "changes-tree-folder-src/");
    click(&mut rt, "changes-tree-file-1");
    assert_eq!(element(&rt, "changes-file-1").expanded, Some(true));
    assert_eq!(labels(&rt), regions());
}

// case: apps/desktop/src/renderer/src/components/ChangesPanel.tsx:137–168 and shell.css:7920–7958.
#[test]
fn beside_changes_more_overlays_the_diffs_and_controls_their_disclosure() {
    let mut rt = mount(Some(Ok(diff_fixture())), false);
    let diff = element(&rt, "changes-diffs").rect;
    click(&mut rt, "changes-more");
    assert_eq!(element(&rt, "changes-diffs").rect, diff, "the menu is out of flow");
    let menu = element(&rt, "changes-menu");
    let more = element(&rt, "changes-more");
    assert_eq!(menu.rect[0] + menu.rect[2], more.rect[0] + more.rect[2]);
    assert!(menu.rect[1] >= more.rect[1] + more.rect[3]);
    click(&mut rt, "changes-menu-Collapse all files");
    assert!(!rt.state.changes.menu, "the selected menu action closes the menu");
    assert!(!rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("changes-menu")));
    for i in 0..3 {
        assert_eq!(element(&rt, &format!("changes-file-{i}")).expanded, Some(false));
    }
    click(&mut rt, "changes-more");
    click(&mut rt, "changes-menu-Expand all files");
    for i in 0..3 {
        assert_eq!(element(&rt, &format!("changes-file-{i}")).expanded, Some(true));
    }
}

fn right_click(rt: &mut Runtime<State>, control: &str) {
    let (x, y) = rt.find(control).unwrap_or_else(|| panic!("missing {control}"));
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.0);
}

// case: apps/desktop/src/renderer/src/components/ChangesPanel.tsx:247,365 and App.tsx:2822–2845.
#[test]
fn beside_changes_header_and_tree_open_the_same_folder_file_menu() {
    let mut rt = mount(Some(Ok(diff_fixture())), true);
    let folder = std::env::temp_dir().join("locust-changes-fixture");
    rt.update(move |s, _| {
        s.home.folder_path = Some(folder.to_string_lossy().into_owned());
        s.changes.folder = folder;
    });
    rt.frame(0.016);
    assert!(in_slot(&rt.state), "the visible Changes pane owns the menu paths");
    right_click(&mut rt, "changes-file-0");
    let header = rt.state.row_menu.take().expect("the diff file offers its menu");
    assert_eq!(header.title, "added.txt");
    click(&mut rt, "changes-files");
    right_click(&mut rt, "changes-tree-file-0");
    let tree = rt.state.row_menu.take().expect("the file tree offers the menu too");
    assert_eq!(tree.target, header.target, "both offers refer to the same folder and file");
    assert_eq!(
        tree.items.last().map(|item| item.label.as_str()),
        Some("Copy file name"),
    );

    rt.state.home.folder_path = Some("/another-folder".into());
    // Use the still-drawn file row; the currently active workspace has changed.
    right_click(&mut rt, "changes-tree-file-0");
    assert!(rt.state.row_menu.is_none(), "the old row no longer owns an action");
}


// case: apps/desktop/src/renderer/src/components/ChangesPanel.tsx:185–213; shell.css:7977–7981,8015–8020.
#[test]
fn beside_changes_caps_the_commits_and_keeps_the_tree() {
    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    let cap: f32 = css.split_once(".lc-changes__commits {").unwrap().1
        .split_once("max-height: ").unwrap().1.split_once("%;").unwrap().0.parse().unwrap();
    let mut fixture = diff_fixture();
    fixture.commits = (0..42).map(|i| (format!("commit{i}"), format!("Commit number {i}"))).collect();
    let mut rt = mount(Some(Ok(fixture)), true);
    click(&mut rt, "changes-files");
    for _ in 0..3 { rt.frame(0.03); }
    let body = element(&rt, "changes-body").rect[3];
    let commits = element(&rt, "changes-commits").rect[3];
    assert!((commits - body * cap / 100.0).abs() <= 1.0, "commit list uses the 40% cap ({commits}/{body})");
    assert!(element(&rt, "changes-tree").rect[3] >= body - commits - 1.0);
}

// case: apps/desktop/src/renderer/src/components/ChangesPanel.tsx:170–176; changesKeys.ts:10–14.
#[test]
fn beside_changes_show_files_chord_belongs_to_the_panel_body() {
    let mut rt = mount(Some(Ok(diff_fixture())), true);
    let chord = rune::KeyEvent {
        key: rune::Key::Command('y'),
        mods: rune::Mods { shift: true, cmd: true, ctrl: !cfg!(target_os = "macos"),
            logo: cfg!(target_os = "macos"), ..Default::default() },
    };
    click(&mut rt, "changes-file-0");
    let mut mixed = chord.clone();
    mixed.mods.ctrl = true;
    mixed.mods.logo = true;
    rt.key(mixed);
    rt.frame(0.016);
    assert!(rt.find("changes-side").is_none(), "holding both Ctrl and Meta is not the author’s shortcut");
    rt.key(chord.clone());
    rt.frame(0.016);
    assert!(rt.find("changes-side").is_some(), "the focused diff row bubbles its Show files shortcut to the body");
    click(&mut rt, "changes-files");
    assert!(rt.find("changes-side").is_none());
    rt.key(chord);
    rt.frame(0.016);
    assert!(rt.find("changes-side").is_none(), "the panel header is outside the shortcut's body");
}

// case: apps/desktop/src/renderer/src/components/ChangesPanel.tsx:40,63–80,93–99,239.
#[test]
fn beside_changes_keeps_the_disclosure_with_its_path_when_git_reorders_files() {
    let mut rt = mount(Some(Ok(diff_fixture())), true);
    click(&mut rt, "changes-file-1");
    assert_eq!(element(&rt, "changes-file-1").expanded, Some(false));
    let mut next = diff_fixture();
    next.files.swap(0, 1);
    rt.update(move |s, _| s.changes.diff = Some(Ok(next)));
    rt.frame(0.016);
    let moved = element(&rt, "changes-file-0");
    assert!(moved.label.as_deref().unwrap().starts_with("src/modified.txt"));
    assert_eq!(moved.expanded, Some(false), "the same path stays folded at its new position");
    assert_eq!(element(&rt, "changes-file-1").expanded, Some(true), "the row at the old index is unrelated");
}


// case: apps/desktop/src/renderer/src/components/DiffView.tsx:53–64; shell.css:2500–2505,2623–2629.
#[test]
fn beside_changes_wraps_only_when_the_code_exceeds_its_column() {
    let measure = |fixture| {
        let mut rt = mount(Some(Ok(fixture)), true);
        click(&mut rt, "changes-files");
        let line = |key: &str| {
            rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)
                && e.path.contains("/changes-section-1/")).expect("the modified file's line").rect
        };
        let row = line("diff-row-0-0");
        let grid = element(&rt, "changes-diffs").rect;
        assert!((row[0] - grid[0]).abs() < 0.5 && (row[0] + row[2] - grid[0] - grid[2]).abs() < 0.5,
            "the code row spans the diff, not the full pane: row {row:?}, diff {grid:?}");
        (row, line("diff-row-0-3"))
    };
    let (short, neighbor) = measure(diff_fixture());
    assert!((short[3] - neighbor[3]).abs() < 0.5, "a short context line fits the same row as its neighbor");
    let mut fixture = diff_fixture();
    fixture.files[1].hunks[0].rows[0].text = "long context line ".repeat(30);
    let (long, _) = measure(fixture);
    assert!(long[2] <= short[2] + 0.5, "a long line does not widen the grid: {short:?} → {long:?}");
    assert!(long[3] > short[3] * 2.0, "the remaining column wraps a genuinely long line: {short:?} → {long:?}");
}

// ChangesPanel.tsx:92–100: the actual tree button unfolds the target and
// places its own header at the beginning of the diff viewport.
#[test]
fn job207_tree_file_press_places_its_header_at_the_top_not_the_nearest_edge() {
    let mut patch = String::new();
    for i in 0..8 {
        patch.push_str(&format!("diff --git a/file-{i}.txt b/file-{i}.txt\n--- a/file-{i}.txt\n+++ b/file-{i}.txt\n@@ -1,1 +1,25 @@\n-old\n"));
        for row in 0..25 { patch.push_str(&format!("+line {row} in file {i}\n")); }
    }
    let mut rt = mount(Some(Ok(changes::Folder { files: changes::parse(&patch), ..Default::default() })), true);
    click(&mut rt, "changes-files");
    let viewport = element(&rt, "changes-diffs").rect;
    let before = element(&rt, "changes-file-3").rect[1];
    assert!(before > viewport[1] + viewport[3], "the target starts beyond the first viewport");
    click(&mut rt, "changes-tree-file-3");
    rt.settle_all();
    rt.frame(0.016);
    let header = element(&rt, "changes-file-3");
    let viewport = element(&rt, "changes-diffs").rect;
    assert!((header.rect[1] - viewport[1]).abs() < 2.0,
        "the actual header lands at the viewport start, not its nearest edge: {:?} {:?}", header.rect, viewport);
    assert!(header.visible[3] > 0.0);
}

// ChangesPanel.tsx:51–58: when the asynchronous answer lands, the existing
// scroller reads from its start, even if the reader had scrolled down.
#[test]
fn job207_a_walkthrough_answer_returns_the_actual_diff_to_its_start() {
    let mut patch = String::from("diff --git a/long.txt b/long.txt\n--- a/long.txt\n+++ b/long.txt\n@@ -1,1 +1,120 @@\n-old\n");
    for i in 0..120 { patch.push_str(&format!("+line {i}\n")); }
    let mut rt = mount(Some(Ok(changes::Folder {files: changes::parse(&patch), ..Default::default()})), true);
    rt.update(|s, _| {
        // A real beside panel is bound to the shown conversation's
        // folder. The static drawing fixture has no folder bound yet.
        s.home.folder_path = Some(std::env::temp_dir().to_string_lossy().into_owned());
        let folder = root(s).expect("the shown conversation has its own folder");
        s.changes.folder = folder.clone();
        s.changes_repo_root = Some(folder);
        s.changes.walk = Some(Walk::Asking);
    });
    rt.settle_all();
    rt.frame(0.016);
    let [x,y,w,h] = element(&rt, "changes-diffs").rect;
    let at_top = element(&rt, "changes-walkthrough").rect[1] - y;
    rt.wheel(x + w/2.0, y + h/2.0, -350.0);
    rt.settle_all();
    rt.frame(0.016);
    let scrolled = element(&rt, "changes-walkthrough").rect[1] - element(&rt, "changes-diffs").rect[1];
    assert!(scrolled < at_top - 100.0, "the reader really scrolled down");
    let (wake, landed) = std::sync::mpsc::channel();
    rt.update(|s, _| {
        s.walk_job.set_waker(std::sync::Arc::new(move || { let _ = wake.send(()); }));
        let folder = s.changes.folder.clone();
        s.walk_job.request((), move |()| (folder, Ok(locust_core::walkthrough::Walkthrough {
            summary: "Read the total first.".into(), files: vec![],
        })));
    });
    landed.recv_timeout(std::time::Duration::from_secs(30)).expect("fixture walkthrough answered");
    rt.update(|s, tx| { assert!(poll(s, tx)); });
    rt.settle_all();
    rt.frame(0.016);
    assert!(says(&rt, "Read the total first."));
    let returned = element(&rt, "changes-walkthrough").rect[1] - element(&rt, "changes-diffs").rect[1];
    assert!((returned-at_top).abs() < 2.0, "the actual summary returns to the scroll start: {returned} vs {at_top}");
    // Someone choosing to scroll after the answer is not pulled back.
    rt.wheel(x + w/2.0, y + h/2.0, -200.0);
    rt.settle_all();
    rt.frame(0.016);
    let after = element(&rt, "changes-walkthrough").rect[1];
    assert!(after < element(&rt, "changes-diffs").rect[1] - 80.0);
    rt.update(|s, tx| { poll(s, tx); });
    rt.frame(0.016);
    assert!((element(&rt, "changes-walkthrough").rect[1]-after).abs() < 2.0);
}

struct C704WalkHost {
    calls: std::sync::Mutex<Vec<String>>,
    entered: std::sync::mpsc::Sender<()>,
    release: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
}
impl locust_core::engine_api::EngineApi for C704WalkHost {
    fn run_panel(&self, mission: &str, _: &std::path::Path, _: &str, kind: &str) -> Result<String, String> {
        assert_eq!(kind, "walkthrough");
        self.calls.lock().unwrap().push(mission.into());
        self.entered.send(()).unwrap();
        self.release.lock().unwrap().recv_timeout(std::time::Duration::from_secs(30)).expect("release walkthrough");
        Ok("SUMMARY: The first teammate's private walkthrough.\nFILE: note.txt\nWHY: Note changed.\nEND".into())
    }
    fn send(&self, _: locust_core::native::Send, _: locust_core::native::Origin) -> Result<locust_core::engine::Started, String> { unreachable!() }
    fn stop(&self, _: &str) -> Result<String, String> { unreachable!() }
    fn owns(&self, _: &str) -> bool { false }
    fn running(&self) -> Vec<String> { vec![] }
    fn waiting(&self) -> Vec<locust_core::approval::Request> { vec![] }
    fn decide(&self, _: &str, _: locust_core::approval::Decision, _: Option<String>) -> Result<(), String> { unreachable!() }
    fn answer(&self, _: &str, _: Vec<(String, Vec<String>)>) -> Result<(), String> { unreachable!() }
    fn save_rule_and_decide(&self, _: &locust_core::approval::Request, _: locust_core::approval_rules::RuleEffect) -> Result<(), String> { unreachable!() }
    fn carry(&self, _: &str, _: &str, _: Option<&str>) -> Result<(String, Option<String>, String), String> { unreachable!() }
    fn shut_down(&self) {}
    fn wait_for_shutdown(&self) {}
    fn room_notices(&self) -> Vec<locust_core::room_tasks::RoomNotice> { vec![] }
}

#[inline(never)]
fn c704_mount(folder: &std::path::Path) -> Box<Runtime<State>> {
    let mut rt = Box::new(mount(Some(Ok(diff_fixture())), true));
    rt.update(|s, _| {
        s.home.folder_path = Some(folder.to_string_lossy().into_owned());
        s.changes.folder = folder.to_owned();
        s.changes_repo_root = Some(folder.to_owned());
        s.ledger = None;
        s.teammates[0].name = "First teammate".into();
        s.teammates[1].name = "Second teammate".into();
        for i in 0..2 {
            s.teammates[i].folder = Some(folder.to_string_lossy().into_owned());
            s.teammates[i].busy = false;
            s.conversations.insert(s.teammates[i].id.clone(), Conversation {
                conversation_id: Some(format!("fixture_walk_{i}")), turns: vec![],
            });
        }
        s.selected = 0;
    });
    rt.frame(0.016);
    rt
}

#[test]
fn c704_a_held_walkthrough_never_appears_under_another_teammate_in_the_same_folder() {
    // The engine endpoint is a process-wide install. Keep it isolated from
    // every other window fixture, as the existing compare owner tests do.
    const CHILD: &str = "LOCUST_C704_HELD_WALK_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let name = format!("{}::c704_a_held_walkthrough_never_appears_under_another_teammate_in_the_same_folder", module_path!());
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name.split_once("::").unwrap().1, "--nocapture", "--test-threads=1"])
            .env(CHILD, "1").output().unwrap();
        assert!(output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
            "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        return;
    }
    let dir = crate::tests::TempDir::new();
    let folder = dir.0.canonicalize().unwrap();
    assert!(std::process::Command::new("git").current_dir(&folder).args(["init", "-q"]).status().unwrap().success());
    std::fs::write(folder.join("note.txt"), "changed\n").unwrap();
    let (seen, entered) = std::sync::mpsc::channel();
    let (release, held) = std::sync::mpsc::channel();
    let engine = std::sync::Arc::new(C704WalkHost { calls: Default::default(), entered: seen, release: std::sync::Mutex::new(held) });
    locust_core::engine_api::install(engine.clone()).unwrap();
    let mut rt = c704_mount(&folder);
    let (wake, landed) = std::sync::mpsc::channel();
    rt.state.walk_job.set_waker(std::sync::Arc::new(move || { let _ = wake.send(()); }));
    click(&mut rt, "changes-walk");
    entered.recv_timeout(std::time::Duration::from_secs(30)).expect("the actual Walk press reached the fake engine");
    assert_eq!(engine.calls.lock().unwrap().as_slice(), ["fixture_walk_0"]);
    assert!(rt.find("changes-walkthrough").is_some());
    rt.update(|s, _| { s.selected = 1; });
    rt.frame(0.016);
    let stale_asking = rt.find("changes-walkthrough").is_some();
    // Release the already accepted read before asserting so the failing
    // baseline does not leave the stand-in worker held.
    release.send(()).unwrap();
    landed.recv_timeout(std::time::Duration::from_secs(30)).expect("the first teammate's answer lands");
    rt.update(|s, tx| { assert!(poll(s, tx)); });
    rt.frame(0.016);
    assert!(!says(&rt, "The first teammate's private walkthrough."));
    assert!(rt.state.changes.walk.is_none(), "the first request is retired, not stored under the second teammate");
    assert!(!stale_asking, "the second teammate cannot show the first teammate's pending walk");
    assert!(rt.find("changes-walk").is_some(), "the second teammate may request their own walk");
}
