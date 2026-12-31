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
    crate::reply_actions::wait_for_file_open_test(&mut s);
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

// case: App.tsx:4439–4454 and FileViewer.tsx:227,233–254 — only a touched
// file and the currently shown conversation can supply the numbered strip.
#[test]
fn history_does_not_follow_an_open_file_to_another_thread_or_file() {
    let (_root, mut rt) = viewer(true, false);
    press(&mut rt, "file-history-turn-0");
    press(&mut rt, "file-history-as-change");
    assert!(has(&rt, "changes-doc-0"));
    rt.update(|s, _| {
        s.ledger.as_mut().unwrap().conversation.conversation_id = Some("different-conversation".into());
    });
    rt.frame(0.25);
    assert!(!has(&rt, "file-history-strip") && !has(&rt, "changes-doc-0"));

    rt.update(|s, _| {
        let folder = s.ledger.as_ref().unwrap().header.folder.clone().unwrap();
        std::fs::write(Path::new(&folder).join("other.md"), "Unchanged file.").unwrap();
        open_file(s, FileTarget { path: "other.md".into(), start: 0, end: 0 });
        crate::reply_actions::wait_for_file_open_test(s);
    });
    rt.frame(0.25);
    assert!(words(&rt, "Unchanged file."));
    assert!(!has(&rt, "file-history-strip") && !has(&rt, "changes-doc-0"));
}

// case: FileViewer.tsx:228–257 and shell.css:21497–21541.
#[test]
fn historical_chips_live_in_one_hairlined_band_with_their_prompt_titles() {
    let (_root, rt) = viewer(false, false);
    let elements = rt.elements();
    let node = |key: &str| elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap();
    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    let rule = |name: &str| css.split_once(name).unwrap().1.split_once('}').unwrap().0;
    let strip = rule(".lc-viewer__versions {");
    assert!(strip.contains("padding: var(--lc-space-3) var(--lc-space-5)"));
    assert!(strip.contains("border-bottom: 1px solid var(--lc-border-hairline)"));
    let chip = rule(".lc-viewer__version {");
    let height: f32 = chip.split_once("\n  height: ").unwrap().1.split_once("px;").unwrap().0.parse().unwrap();
    let first = node("file-history-turn-0");
    let second = node("file-history-turn-1");
    let now = node("file-history-now");
    let band = node("file-history-strip");
    let tokens = crate::look::tokens(false);
    assert_eq!(band.border, tokens.color("border-hairline"));
    let edges = rt.instances.iter().find(|instance| instance.params[1] == rune::render::KIND_RECT
        && instance.params[0] > 0.0 && instance.rect.iter().zip(band.rect).all(|(a, b)| (*a - b).abs() <= 1.0)
        && instance.border[3] > 0.0).map(|instance| instance.uv).unwrap_or([0.0; 4]);
    assert_eq!(edges, [0.0, 0.0, 1.0, 0.0], "only the bottom hairline is painted on the strip: {edges:?}");
    assert!((first.rect[1] - band.rect[1] - tokens.px("space-3")).abs() < 0.5,
        "strip top padding: {:?} inside {:?}", first.rect, band.rect);
    assert!((band.rect[0] + band.rect[2] - (now.rect[0] + now.rect[2]) - tokens.px("space-5")).abs() < 0.5,
        "strip right padding: {:?} inside {:?}", now.rect, band.rect);
    assert_eq!(first.help.as_deref(), Some("Write the plan"));
    assert_eq!(second.help.as_deref(), Some("Change the day"));
    assert_eq!(now.help.as_deref(), Some("The file as it is on disk now"));
    assert_eq!([first.rect[3], second.rect[3], now.rect[3]], [height; 3]);
    assert_eq!(first.rect[1], second.rect[1]);
    let gap: f32 = strip.split_once("gap: ").unwrap().1.split_once("px;").unwrap().0.parse().unwrap();
    assert!((second.rect[0] - first.rect[0] - first.rect[2] - gap).abs() < 0.1);
}

// case: starts afresh for each file, and each version
#[test]
fn starts_afresh_for_each_file_and_each_version() {
    // Two files two turns changed, each with a long run of unchanged lines that folds.
    let same: String = (1..=30).map(|n| format!("let same_{n} = {n};\n")).collect();
    let patches = |path: &str| {
        let made = format!("diff --git a/{path} b/{path}\nnew file mode 100644\n--- /dev/null\n+++ b/{path}\n@@ -0,0 +1,31 @@\n+let day = \"Monday\";\n{}",
            same.lines().map(|line| format!("+{line}\n")).collect::<String>());
        let edited = format!("diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -1,31 +1,31 @@\n-let day = \"Monday\";\n+let day = \"Tuesday\";\n{}",
            same.lines().map(|line| format!(" {line}\n")).collect::<String>());
        (made, edited)
    };
    let changed = |id: &str, path: &str, diff: &str| {
        let ledger::Item::Tool { name, status, detail, .. } = edit(id, diff, false) else { unreachable!() };
        ledger::Item::Tool { name, status, summary: path.into(), detail }
    };
    let (_root, mut rt) = viewer(true, false);
    let open = |rt: &mut rune::Runtime<State>, path: &'static str| {
        rt.update(move |s, _| {
            open_file(s, FileTarget { path: path.into(), start: 0, end: 0 });
            crate::reply_actions::wait_for_file_open_test(s);
        });
        rt.frame(0.25);
    };
    rt.update(|s, _| {
        let pane = s.ledger.as_mut().unwrap();
        let folder = pane.header.folder.clone().unwrap();
        pane.items = vec![ledger::Item::User("Write them".into())];
        for path in ["one.rs", "two.rs"] {
            std::fs::write(Path::new(&folder).join(path), format!("let day = \"Tuesday\";\n{same}")).unwrap();
            pane.items.push(changed(&format!("made-{path}"), path, &patches(path).0));
        }
        pane.items.push(ledger::Item::User("Change the day".into()));
        for path in ["one.rs", "two.rs"] { pane.items.push(changed(&format!("edited-{path}"), path, &patches(path).1)); }
    });
    let fold = |rt: &rune::Runtime<State>| rt.elements().iter().filter(|e| !e.exiting)
        .filter_map(|e| e.key.clone()).find(|key| key.starts_with("diff-fold-"));
    let last_change = |rt: &mut rune::Runtime<State>| {
        press(rt, "file-history-turn-1");
        press(rt, "file-history-as-change");
        assert!(has(rt, "diff-view"));
    };
    open(&mut rt, "one.rs");
    last_change(&mut rt);
    let key = fold(&rt).expect("the unchanged lines are folded");
    press(&mut rt, &key);
    assert_eq!(fold(&rt), None, "the fold is open");
    // Another version, and back to this one: its folds are closed again.
    press(&mut rt, "file-history-turn-0");
    last_change(&mut rt);
    assert_eq!(fold(&rt), Some(key.clone()));
    press(&mut rt, &key);
    // Another file opens on itself, not on the last file's turn, though it has the same turns.
    open(&mut rt, "two.rs");
    assert!(has(&rt, "file-history-strip"), "this file has turns of its own");
    assert!(!has(&rt, "diff-view") && words(&rt, "Tuesday") && !words(&rt, "The file as it was after turn"));
    // And so does the first one, folds and all.
    open(&mut rt, "one.rs");
    assert!(!has(&rt, "diff-view") && !words(&rt, "The file as it was after turn"));
    last_change(&mut rt);
    assert_eq!(fold(&rt), Some(key));
}

#[test]
#[ignore = "opt-in Native | Electron historical FileViewer witness"]
fn render_job175_historical_file() {
    fn scene(dark: bool) -> State {
        let (_root, mut s) = setup(dark, false);
        // The authorized contents were already read. Set the documented view
        // state directly for capture; the mounted regression presses its buttons.
        super::history::capture_selected_change(&mut s);
        s
    }
    let out = PathBuf::from(std::env::var_os("JOB175_HISTORICAL_RENDER_DIR").unwrap());
    for dark in [true, false] {
        let init: fn() -> State = if dark { || scene(true) } else { || scene(false) };
        let spec = rune::tooling::AppSpec {
            fonts: crate::look::FONTS, families: crate::look::FAMILIES,
            ..rune::tooling::AppSpec::new("Historical FileViewer", (1219.0, 800.0), init, crate::view)
        };
        let png = out.join(if dark { "historical-file.png" } else { "historical-file-light.png" });
        rune::tooling::headless(rune::App::new(spec).srgb_blend(true).font_smoothing(type_::SMOOTHING),
            rune::tooling::Args::parse_from(vec![
                "--snap".into(), png.to_string_lossy().into_owned(), "--scale".into(), "1".into(), "--at".into(), "1".into(),
            ]));
    }
}

// case: Electron 3f8b2e0b2 App.tsx:7176,10535,10661,11180–11187;
// Thread.tsx:1358–1365,1856–1858; missionView.ts:4277–4298.
// The viewer is a sibling of the thread, not a change to its running state.
fn viewing_a_file_beside_a_turn(s: &mut State, running: bool) {
    let began = "2026-11-08T21:24:00Z";
    let pane = s.ledger.as_mut().unwrap();
    pane.snapshot.running = running;
    pane.snapshot.live = locust_core::thread_view::live_line(
        &[
            serde_json::json!({"type": "run.started", "occurredAt": began, "payload": {}}),
            serde_json::json!({"type": "tool.started", "occurredAt": began, "payload": {
                "itemId":"working", "name":"Bash", "title":"Check the plan", "command":"printf plan",
            }}),
        ], running, began, false,
    );
    s.scene_live_now_ms = Some(chrono::DateTime::parse_from_rfc3339(began).unwrap().timestamp_millis() + 3000);
    if !running {
        // The file setup inherits thread-rich; a restored completed turn does
        // not have any of that scene's in-flight state.
        s.flight = None;
        s.own_turn = None;
        s.ledger_restored = true;
        s.status = "Ready".into();
        s.status_tone = StatusTone::Muted;
    }
}

#[test]
fn the_beside_file_keeps_a_live_line_only_while_the_shown_turn_runs() {
    for running in [false, true] {
        let (_root, mut s) = setup(true, false);
        viewing_a_file_beside_a_turn(&mut s, running);
        let mut rt = rune::Runtime::with_text(s, crate::view, (1219.0, 800.0), rune::Env::new(true, 1.0),
            rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono")));
        rt.frame(0.0);
        assert!(words(&rt, "Ship on Tuesday"), "the real viewer must be open");
        assert_eq!(has(&rt, "live-step-label"), running);
        assert_eq!(has(&rt, "live-step-time"), running);
        if running {
            assert!(words(&rt, "Check the plan") && words(&rt, "3s"));
        }
    }
}

#[test]
#[ignore = "opt-in same-record live and completed FileViewer witnesses"]
fn render_job176_beside_file_live_and_settled() {
    fn scene(dark: bool, running: bool) -> State {
        let (_root, mut s) = setup(dark, false);
        viewing_a_file_beside_a_turn(&mut s, running);
        super::history::capture_selected_change(&mut s);
        s
    }
    let out = PathBuf::from(std::env::var_os("JOB176_VIEWER_RENDER_DIR").unwrap());
    for (dark, running, init) in [
        (true, false, (|| scene(true, false)) as fn() -> State),
        (false, false, || scene(false, false)),
        (true, true, || scene(true, true)),
        (false, true, || scene(false, true)),
    ] {
        let app = rune::App::new(rune::tooling::AppSpec {
            fonts: crate::look::FONTS, families: crate::look::FAMILIES,
            ..rune::tooling::AppSpec::new("FileViewer besides the shown turn", (1219.0, 800.0), init, crate::view)
        });
        let theme = if dark { "dark" } else { "light" };
        let phase = if running { "live" } else { "settled" };
        let png = out.join(format!("viewer-{phase}-{theme}.png"));
        rune::tooling::headless(app.srgb_blend(true).font_smoothing(type_::SMOOTHING),
            rune::tooling::Args::parse_from(vec![
                "--snap".into(), png.to_string_lossy().into_owned(), "--scale".into(), "1".into(), "--at".into(), "1".into(),
            ]));
    }
}
