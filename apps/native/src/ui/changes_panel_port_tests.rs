//! Window assertions for choices that ChangesPanel.tsx draws (no Electron unit test for the CSS layout).
use super::*;

fn panel() -> State {
    let mut s = State::default();
    scene(&mut s);
    let diff = s.changes.diff.as_mut().unwrap().as_mut().unwrap();
    diff.showing = "all".into();
    diff.commits = vec![("abc".into(), "A change".into())];
    diff.commit_details.insert("abc".into(), changes::CommitDetail {
        short: "abc".into(),
        author: "Codec".into(),
        at: "2026-11-24T12:00:00Z".into(),
    });
    s
}

fn draw(s: State) -> rune::Runtime<State> {
    let mut rt = rune::Runtime::new(s, |s, _| view(s, &Palette::new(true)), (800.0, 600.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn element(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|el| !el.exiting && el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} was not drawn"))
}

fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is not pressable"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

#[test]
fn tree_is_190_wide_beside_the_diff_and_hiding_files_hides_the_commits_too() {
    // shell.css:7959–7981 and ChangesPanel.tsx:158–193; no Electron test measures the layout.
    let mut rt = draw(panel());
    let side = element(&rt, "changes-side").rect;
    let diffs = element(&rt, "changes-diffs").rect;
    assert_eq!(side[2], 190.0);
    assert_eq!(side[0] + side[2], diffs[0]);
    assert_eq!(side[1], diffs[1]);
    assert!(rt.find("changes-commits").is_some());
    press(&mut rt, "changes-files");
    rt.frame(0.016);
    assert!(rt.find("changes-side").is_none());
    assert!(rt.find("changes-commits").is_none());
    let panel = element(&rt, "changes-panel");
    // shell.css:20899–20901: the panel has one left hairline, then the diff touches its inside edge.
    assert_eq!(panel.border_width, 1.0);
    assert_eq!(element(&rt, "changes-diffs").target[0], panel.target[0] + 1.0);
}

#[test]
fn commit_list_names_the_count_and_marks_the_current_commit() {
    // ChangesPanel.tsx:170–190; shell.css:8013–8057.
    let mut s = panel();
    s.changes.diff.as_mut().unwrap().as_mut().unwrap().showing = "abc".into();
    let rt = draw(s);
    let l = crate::look::controls::Look::new(true);
    assert_eq!(element(&rt, "changes-commit-abc").fill, l.c("bg-control"));
    assert_eq!(element(&rt, "changes-commit-all").fill, Color::TRANSPARENT);
    let words: Vec<_> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(words.iter().any(|w| w == "Commits"));
    assert!(words.iter().any(|w| w == "1"));
    assert!(words.iter().any(|w| w.starts_with("abc · Codec · ")), "{words:?}");
}

#[test]
fn file_header_places_the_name_and_the_folder_in_a_chrome_bar() {
    // ChangesPanel.tsx:245–261 and shell.css:8171–8204.
    let rt = draw(panel());
    let l = crate::look::controls::Look::new(true);
    let file = element(&rt, "changes-file-0");
    assert_eq!(file.fill, l.c("bg-chrome"));
    assert_eq!(file.rect[2], element(&rt, "changes-diffs").rect[2]);
    let words = rt.elements();
    assert!(words.iter().any(|e| e.text.as_deref() == Some("cart.ts") && e.rect[0] >= file.rect[0]));
    assert!(words.iter().any(|e| e.text.as_deref() == Some("src") && e.rect[0] >= file.rect[0]));
    assert!(!words.iter().any(|e| matches!(e.text.as_deref(), Some("src/cart.ts" | "modified"))));
}

#[test]
fn walkthrough_note_places_its_number_inside_an_18_point_disc() {
    // shell.css:8125–8145.
    let mut s = panel();
    s.changes.walk = Some(Walk::Shown(locust_core::walkthrough::Walkthrough {
        summary: "This is what changed.".into(),
        files: vec![locust_core::walkthrough::WalkthroughFile {
            path: "src/cart.ts".into(),
            why: "Start here.".into(),
            check: Some("See the tests.".into()),
        }],
    }));
    let rt = draw(s);
    let band = element(&rt, "changes-why-0");
    let disc = element(&rt, "changes-order-0");
    let l = crate::look::controls::Look::new(true);
    assert_eq!(band.fill, l.c("bg-raised"));
    assert_eq!(&disc.rect[2..], &[18.0, 18.0]);
    assert_eq!(disc.fill, l.c("bg-control"));
    assert_eq!(disc.radius, 9.0);
    assert_eq!(disc.rect[0] - band.rect[0], 12.0);
}

#[test]
fn the_old_undo_target_cannot_restore_files_after_the_confirmation_or_folder_changes() {
    // ChangesPanel does not own undo in Electron; retain and check the native confirmation safety.
    for change in ["close", "folder", "cancel"] {
        let mut s = State::default();
        undo_scene(&mut s);
        s.changes.folder = PathBuf::from("/no-such-locust-window-undo-fixture");
        let mut rt = draw(s);
        match change {
            "close" => if crate::pages::is(&rt.state, crate::pages::Page::Changes) { crate::pages::show(&mut rt.state, crate::pages::Page::Conversation) },
            "folder" => rt.state.changes.folder = PathBuf::from("/another-no-such-locust-window-undo-fixture"),
            _ => rt.state.changes.asking = None,
        }
        press(&mut rt, "changes-undo-mission_example");
        // Drain the press from the old tree before the next view rebuild.
        rt.frame(0.0);
        assert!(!rt.state.undo_job.is_pending() && rt.state.undo_job.take().is_none(), "press used a stale confirmation");
    }
}

// CSS measurement in addition to the existing matched shortcut case.
#[test]
fn show_files_explains_the_platform_chord_at_the_drawn_button() {
    // the-changes-panel-shows-its-files-with-cmd-on-a-mac.test.ts:38–41.
    let rt = draw(panel());
    let expected = if cfg!(target_os = "macos") {
        "Show the files (Cmd+Shift+Y)"
    } else {
        "Show the files (Ctrl+Shift+Y)"
    };
    let toggle = element(&rt, "changes-files");
    assert_eq!(toggle.help.as_deref(), Some(expected));
    assert_eq!(&toggle.rect[2..], &[19.0, 19.0], "13-point glyph plus 3-point padding on both edges");
}

#[test]
fn the_changes_route_mounts_the_file_rail_and_the_diff_in_the_application_window() {
    // App.tsx's Changes branch and ChangesPanel.tsx:164–193. No Electron test measures the drawn split pane.
    let mut s = panel();
    crate::scenes::team_scene(&mut s);
    s.appearance = Some(true);
    crate::pages::show(&mut s, crate::pages::Page::Changes);
    s.changes.files = true;
    s.browser.initialized = true;
    let mut rt = rune::Runtime::new(s, crate::view, (1215.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(rt.find("changes-files").is_some(), "the actual window mounted the Changes header");
    assert!(rt.find("changes-side").is_some(), "the real route drew the side column");
    assert!(rt.find("diff-view").is_some(), "the real route drew the diff");
}

#[test]
fn a_second_undo_while_one_is_running_starts_nothing() {
    // Native safety (Electron's ChangesPanel does not own undo): one undo at a time; a second press while the first
    // is still putting files back is dropped, never queued behind it.
    let mut s = State::default();
    let folder = PathBuf::from("/no-such-locust-undo-twice-fixture");
    // The first undo is held open on purpose, so it is surely still running when the second press lands (an undo of
    // a missing folder can finish before the next line on a fast machine).
    let (release, held) = std::sync::mpsc::channel::<()>();
    s.undo_job.request(folder.clone(), move |folder| {
        let _ = held.recv_timeout(std::time::Duration::from_secs(60));
        (folder, "mission_first".to_owned(), Err("held".to_owned()))
    });
    assert!(s.undo_job.is_pending());
    undo_turn_in(&mut s, folder, "mission_second".into());
    release.send(()).unwrap();
    let start = std::time::Instant::now();
    let (_, run, _) = loop {
        if let Some(done) = s.undo_job.take() {
            break done;
        }
        assert!(start.elapsed().as_secs() < 120, "the first undo never finished");
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    assert_eq!(run, "mission_first");
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(!s.undo_job.is_pending() && s.undo_job.take().is_none(), "a second undo ran");
}

#[test]
fn pressing_a_commit_reads_that_commit_rather_than_all_changes() {
    // case: ChangesPanel.tsx commit rows: a press shows that commit's changes (the call site of refresh's sha).
    let repo = std::env::temp_dir().join(format!("locust-commit-row-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&repo);
    std::fs::create_dir_all(&repo).unwrap();
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(["-c", "user.email=t@example.invalid", "-c", "user.name=t", "-c", "commit.gpgsign=false"])
            .args(args).current_dir(&repo).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };
    // A branch off main with two commits: the commit list holds both, and the press picks the first.
    git(&["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "a\n").unwrap();
    git(&["add", "a.txt"]);
    git(&["commit", "-q", "-m", "A"]);
    git(&["checkout", "-q", "-b", "work"]);
    for name in ["b.txt", "c.txt"] {
        std::fs::write(repo.join(name), "x\n").unwrap();
        git(&["add", name]);
        git(&["commit", "-q", "-m", name]);
    }
    let first = git(&["rev-parse", "HEAD~1"]);
    let mut s = panel();
    s.changes.folder = repo.clone();
    s.changes.diff.as_mut().unwrap().as_mut().unwrap().commits = vec![(first.clone(), "A".into())];
    let mut rt = draw(s);
    press(&mut rt, &format!("changes-commit-{first}"));
    rt.frame(0.0);
    let start = std::time::Instant::now();
    while rt.state.changes_job.is_pending() {
        assert!(start.elapsed().as_secs() < 20, "the commit's changes were never read");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    rt.update_if(|s, tx| poll(s, tx));
    let read = rt.state.changes.diff.as_ref().expect("a read").as_ref().expect("the read worked");
    assert_eq!(read.showing, first, "the press read something other than the pressed commit");
    let _ = std::fs::remove_dir_all(&repo);
}


// ChangesPanel.tsx:202 gives the uncut commit subject in the title.
#[test]
fn job207_commit_hover_keeps_the_full_subject() {
    let rt = draw(panel());
    assert_eq!(element(&rt, "changes-commit-abc").help.as_deref(), Some("A change"));
    assert_eq!(element(&rt, "changes-commit-all").help, None);
}
