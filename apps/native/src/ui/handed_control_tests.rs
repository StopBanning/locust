//! a-handed-file-is-a-control.test.tsx (10 cases): a file a teammate handed over is a pill that reveals it in the file
//! manager (never opens it), with Save a copy beside it, its note in the hover where the pill cuts it, and a whole path
//! drawn by its file's name. Drawn headless through `view`.
use super::*;

fn report() -> HandedFile {
    HandedFile { path: "docs/report.md".into(), note: Some("the rollup you asked for".into()) }
}

/// Every element's text and label, with the pill's hover open when `hovered`.
fn drawn(files: Vec<HandedFile>, hovered: bool) -> Vec<rune::ElementInfo> {
    let mut s = State::default();
    if hovered {
        s.hover.set("handed-tip-r1-0", true);
    }
    let mut rt = rune::Runtime::new((s, files), |(s, files), _| col().w(900.0).child(view(s, files, &[], "r1", &Palette::new(true)).unwrap()), (1000.0, 400.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016); // The inline note follows its container measurement, not the window width.
    rt.frame(0.032);
    rt.elements()
}

fn words(els: &[rune::ElementInfo]) -> Vec<String> {
    els.iter().flat_map(|e| [e.text.clone(), e.label.clone()]).flatten().collect()
}

fn pill(els: &[rune::ElementInfo]) -> &rune::ElementInfo {
    els.iter().find(|e| e.key.as_deref() == Some("handed-file-r1-0")).expect("the pill")
}

// case: names the file and says what it is
#[test]
fn names_the_file_and_says_what_it_is() {
    let w = words(&drawn(vec![report()], false));
    assert!(w.iter().any(|t| t == "docs/report.md") && w.iter().any(|t| t == "the rollup you asked for"), "{w:?}");
}

// case: is a control, not a sentence
#[test]
fn is_a_control_not_a_sentence() {
    let els = drawn(vec![report()], false);
    assert_eq!(pill(&els).role, "button");
}

// case: offers to show the file, and never to open it
// case: still never offers to open it
#[test]
fn offers_to_show_the_file_and_never_to_open_it() {
    let els = drawn(vec![report()], false);
    assert_eq!(pill(&els).label.as_deref(), Some("Show docs/report.md in the file manager"));
    assert!(!words(&els).iter().any(|t| t == "Open" || t.starts_with("Open ")), "{:?}", words(&els));
}

// case: draws a file with no note without an empty caption beside it
#[test]
fn a_file_with_no_note_has_no_empty_caption() {
    let els = drawn(vec![HandedFile { path: "notes.md".into(), note: None }], false);
    let texts: Vec<&str> = els.iter().filter_map(|e| e.text.as_deref()).collect();
    assert!(texts.contains(&"notes.md"), "{texts:?}");
    assert!(!texts.iter().any(|t| t.trim().is_empty()), "no empty caption: {texts:?}");
}

// case: offers it, beside the reveal rather than instead of it
#[test]
fn save_a_copy_is_offered_beside_the_reveal() {
    let els = drawn(vec![report()], false);
    let save = els.iter().find(|e| e.key.as_deref() == Some("handed-file-save-r1-0")).expect("Save a copy");
    assert_eq!(save.label.as_deref(), Some("Save a copy of docs/report.md"));
    // Thread.tsx:194: the desktop title is independent of the accessible file name.
    assert_eq!(save.help.as_deref(), Some("Save a copy…"));
    assert_eq!(save.role, "button");
    assert!(pill(&els).role == "button", "the reveal is still there");
}

// case: keeps the whole note reachable when the pill truncates it
#[test]
fn keeps_the_whole_note_reachable_when_the_pill_truncates_it() {
    let w = words(&drawn(vec![report()], true));
    assert!(w.iter().any(|t| t == "the rollup you asked for\n\nShow docs/report.md in the file manager"), "{w:?}");
}

// case: is drawn as a control, by its file's name, with all of its path on hover
#[test]
fn a_whole_path_is_drawn_by_its_files_name() {
    let path = "D:/work/scratch/toaster-review2/Codex.md";
    let els = drawn(vec![HandedFile { path: path.into(), note: Some("the review".into()) }], false);
    let texts: Vec<&str> = els.iter().filter_map(|e| e.text.as_deref()).collect();
    assert!(texts.contains(&"Codex.md") && !texts.contains(&path), "{texts:?}");
    assert_eq!(pill(&els).role, "button");
    assert_eq!(pill(&els).label.as_deref(), Some(format!("Show {path} in the file manager").as_str()));
    let save = els.iter().find(|e| e.key.as_deref() == Some("handed-file-save-r1-0")).unwrap();
    assert_eq!(save.label.as_deref(), Some(format!("Save a copy of {path}").as_str()));
}

// case: leaves a path in the folder exactly as it was drawn before
#[test]
fn a_path_in_the_folder_is_drawn_as_it_was() {
    let texts: Vec<String> = drawn(vec![report()], false).into_iter().filter_map(|e| e.text).collect();
    assert!(texts.iter().any(|t| t == "docs/report.md"), "{texts:?}");
}

/// A file outside every folder that no teammate's record names is refused in Electron's words (index.ts: the reveal,
/// Save a copy and the read behind Copy each say it their own way), and nothing is shown.
#[test]
fn a_file_no_teammate_named_is_refused_in_electrons_words() {
    let mut s = State::default();
    s.teammates.push(crate::Teammate { id: "tm".into(), name: "Codec".into(), role: "Custom".into(), model: None, runtime: Some("codex".into()), folder: Some("/work/now-coding".into()), runs_in: "ask".into(), account: None, busy: false });
    s.conversations.insert("tm".into(), Default::default());
    let never = "/home/someone/.locust-never-named/id_rsa";
    reveal_handed_file(&mut s, "r1", never);
    let open = "That file is outside the folders your teammates work in, and no teammate wrote it or handed it over, so Locust will not open it.";
    assert_eq!(s.handed_file_refusal, Some(("r1".into(), open.into())));
    s.handed_file_refusal = None;
    assert_eq!(resolved(&mut s, "r1", never, Asked::Copy), None);
    assert_eq!(s.handed_file_refusal, Some(("r1".into(), open.into())));
    assert_eq!(resolved(&mut s, "r1", never, Asked::Save), None);
    let copy = "That file is outside the folders your teammates work in, and no teammate wrote it or handed it over, so Locust will not copy it.";
    assert_eq!(s.handed_file_refusal, Some(("r1".into(), copy.into())));
    // A file in the conversation's folder is the conversation's, named or not.
    assert_eq!(resolved(&mut s, "r1", "docs/report.md", Asked::Save), Some(PathBuf::from("/work/now-coding/docs/report.md")));
}

/// The window asks its own ledger (`named_files::ledger_dirs`): a whole path a teammate handed over opens from outside
/// every folder, and a relative one is resolved against the folder its turn ran in, a teammate's folder.
#[test]
fn a_file_a_teammate_handed_over_outside_the_folder_is_reached_from_its_own_record() {
    let root = std::env::temp_dir().join(format!("locust-handed-named-{}", std::process::id()));
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let _guard = locust_core::native::hooks::install(store.clone(), None);
    let ledger = store.ledger_dir().unwrap();
    std::fs::create_dir_all(&ledger).unwrap();
    let head = serde_json::json!({"schemaVersion": 27, "recordType": "mission.created", "metadata": {"missionId": "mission_review", "runId": "run_review", "prompt": "Write the report", "runtime": "codex", "model": "gpt-6.1-sol", "createdAt": "2026-11-06T20:00:00.000Z", "workspaceId": locust_core::workspace_settings::workspace_id_for(Path::new("/work/now-coding"))}});
    let said = serde_json::json!({"schemaVersion": 27, "recordType": "mission.event", "event": {"id": "e1", "runId": "run_review", "missionId": "mission_review", "sequence": 1, "type": "message.delta", "occurredAt": "2026-11-06T20:00:01.000Z", "sourceAdapter": "codex", "payload": {"itemId": "m1", "operation": "append", "final": true, "text": "<locust-file>\n/work/scratch/toaster-review2/Codex.md :: the review\n../locust-wt/spotify-artist/REPORT.md :: the report\n</locust-file>"}}});
    std::fs::write(ledger.join("mission_review.jsonl"), format!("{head}\n{said}\n")).unwrap();
    let mut s = State::default();
    s.teammates.push(crate::Teammate { id: "tm".into(), name: "Codec".into(), role: "Custom".into(), model: None, runtime: Some("codex".into()), folder: Some("/work/now-coding".into()), runs_in: "ask".into(), account: None, busy: false });
    s.conversations.insert("tm".into(), Default::default());
    let whole = resolved(&mut s, "r1", "/work/scratch/toaster-review2/Codex.md", Asked::Save);
    let relative = resolved(&mut s, "r1", "../locust-wt/spotify-artist/REPORT.md", Asked::Save);
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(whole, Some(PathBuf::from("/work/scratch/toaster-review2/Codex.md")), "{:?}", s.handed_file_refusal);
    assert_eq!(relative, Some(PathBuf::from("/work/locust-wt/spotify-artist/REPORT.md")), "{:?}", s.handed_file_refusal);
}

#[test]
fn the_handed_file_copy_owns_its_read_refusal_and_title() {
    // case: Thread.tsx:177–186 and CopyButton.tsx:32–50 — a file that cannot be read says why on its own button.
    let mut rt = rune::Runtime::new(State::default(), |s, _| {
        let files = [report(), HandedFile { path: "notes.md".into(), note: None }];
        col().child(view(s, &files, &[], "r1", &Palette::new(true)).unwrap())
    }, (1000.0, 400.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let info = |rt: &rune::Runtime<State>, n| {
        rt.elements().into_iter().find(|e| e.key.as_deref() == Some(n) && !e.exiting).unwrap()
    };
    let key = "handed-file-copy-r1-0";
    assert_eq!(info(&rt, key).label.as_deref(), Some("Copy docs/report.md"));
    assert_eq!(info(&rt, key).help.as_deref(), Some("Copy"));
    let (x, y) = rt.find(key).unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert_eq!(info(&rt, key).label.as_deref(), Some("Copy docs/report.md"));
    assert_eq!(info(&rt, key).help.as_deref(), Some("Locust could not reach that file."));
    assert_eq!(info(&rt, "handed-file-copy-r1-1").help.as_deref(), Some("Copy"), "the adjacent file gets no receipt");
    assert_eq!(rt.elements().into_iter().filter(|e| !e.exiting && e.text.as_deref() == Some("Not copied")).count(), 1);
}

// Thread.tsx:190–204 / FileViewer.tsx:192–202: the save dialog owns
// this file; a completed copy must not wait on the window's own thread.
#[test]
fn job211_handed_and_viewer_save_copy_keeps_window_alive() {
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;
    let dir = std::env::temp_dir().join(format!("locust-copy-{}", locust_core::invariants::unique_nanos()));
    std::fs::create_dir_all(dir.join("docs")).unwrap();
    let source = dir.join("docs/report.md");
    std::fs::write(&source, "fixture").unwrap();
    let here = std::thread::current().id();
    for viewer in [false, true] {
        let (started, observed) = mpsc::channel();
        let (checking, check_entered) = mpsc::channel();
        let (allow_check, check_held) = mpsc::channel();
        let check_held = Mutex::new(check_held);
        TEST_CHECK.with(|slot| *slot.borrow_mut() = Some(Arc::new(move || {
            assert_ne!(std::thread::current().id(), here, "authority must run off-window");
            checking.send(()).unwrap();
            check_held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
        })));
        let (release, held) = mpsc::channel::<()>();
        let held = Mutex::new(held);
        TEST_COPY.with(|slot| *slot.borrow_mut() = Some(Arc::new(move |from, to| {
            let thread = std::thread::current().id();
            started.send((from.to_owned(), to.to_owned(), thread)).unwrap();
            if thread == here { return Err(SAVE_FAILED.into()); }
            held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
            Err(SAVE_FAILED.into())
        })));
        struct Reset;
        impl Drop for Reset { fn drop(&mut self) { TEST_COPY.with(|slot| slot.borrow_mut().take()); TEST_CHECK.with(|slot| slot.borrow_mut().take()); } }
        let _reset = Reset;
        let (wake, woke) = mpsc::channel();
        let mut s = State::default();
        s.demo = true;
        s.browser.initialized = true;
        s.teammates.push(crate::Teammate { id: "tm".into(), name: "Codec".into(), role: "Custom".into(), model: None, runtime: Some("codex".into()), folder: Some(dir.display().to_string()), runs_in: "ask".into(), account: None, busy: false });
        s.conversations.insert("tm".into(), Default::default());
        if viewer {
            crate::pages::show(&mut s, crate::pages::Page::Conversation);
            crate::reply_actions::install_view(&mut s, crate::reply_actions::FileTarget { path: "docs/report.md".into(), start: 0, end: 0 }, Ok("fixture".into()), Some(&dir));
        }
        crate::setup_presentation(&mut s, Arc::new(move || { let _ = wake.send(()); }), false);
        let mut rt = rune::Runtime::new(s, |s, _| {
            row().w_full().child(if s.file_view.is_some() {
                crate::reply_actions::viewer(s, &Palette::new(true)).unwrap()
            } else { col().w(560.0).child(view(s, &[report()], &[], "r1", &Palette::new(true)).unwrap()) })
                .child(rune::text_input(&s.draft, type_::BODY).key("copy-draft").w(320.0).on_edit(|s: &mut State| &mut s.draft))
        }, (1000.0, 900.0), rune::Env::new(true, 1.0));
        let press = |rt: &mut rune::Runtime<State>, key| {
            for _ in 0..5 { rt.frame(0.05); }
            let (x, y) = rt.find(key).unwrap();
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.05);
        };
        let key = if viewer { "file-reader/save" } else { "handed-file-save-r1-0" };
        press(&mut rt, key);
        check_entered.recv_timeout(Duration::from_secs(30)).expect("the real save starts authority on a worker");
        assert!(rt.file_dialog().is_none(), "authority has not answered yet");
        press(&mut rt, "copy-draft");
        rt.key(rune::Key::Text("before chooser".into()).into());
        rt.frame(0.02);
        assert_eq!(rt.state.draft.text, "before chooser");
        rt.update(|s, _| s.draft.clear());
        while woke.try_recv().is_ok() {}
        allow_check.send(()).unwrap();
        woke.recv_timeout(Duration::from_secs(30)).expect("checked source wakes the window");
        rt.update_if(|s, tx| crate::poll_data(s, 0.3, tx));
        rt.frame(0.05);
        assert_eq!(rt.file_dialog().unwrap().1.file_name.as_deref(), Some("report.md"));
        let target = dir.join("chosen.md");
        rt.resolve_file_dialog(Some(target.clone())).unwrap();
        rt.frame(0.05);
        let (from, to, worker) = observed.recv_timeout(Duration::from_secs(30)).unwrap();
        assert_eq!(from.canonicalize().unwrap(), source.canonicalize().unwrap());
        assert_eq!(to, target);
        assert_ne!(worker, here);
        // Electron has no disabled state for these buttons.
        assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && e.focusable));
        press(&mut rt, "copy-draft");
        rt.key(rune::Key::Text("still typing".into()).into());
        rt.frame(0.02);
        assert_eq!(rt.state.draft.text, "still typing");
        while woke.try_recv().is_ok() {}
        release.send(()).unwrap();
        woke.recv_timeout(Duration::from_secs(30)).expect("the copy answer wakes the window");
        rt.update_if(|s, tx| crate::poll_data(s, 0.3, tx));
        rt.frame(0.05);
        assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(SAVE_FAILED)), "the refusal is drawn beside that copy");
        assert!(!target.exists());
    }
    let _ = std::fs::remove_dir_all(dir);
}


// index.ts:6682–6716: the original file is the one offered to the chooser.
// Recheck that authority after the asynchronous chooser, before copying.
#[cfg(unix)]
#[test]
fn job211_save_copy_refuses_a_source_replaced_with_an_outside_link_during_chooser() {
    use std::sync::{Arc, mpsc};
    use std::time::Duration;
    let dir = std::env::temp_dir().join(format!("locust-copy-revoked-{}", locust_core::invariants::unique_nanos()));
    let work = dir.join("work");
    std::fs::create_dir_all(work.join("docs")).unwrap();
    let source = work.join("docs/report.md");
    let outside = dir.join("outside.md");
    std::fs::write(&outside, "outside words").unwrap();
    for viewer in [false, true] {
        std::fs::write(&source, "inside").unwrap();
        let target = dir.join("chosen.md");
        let (wake, landed) = mpsc::channel();
        let mut s = State::default();
        s.demo = true;
        s.browser.initialized = true;
        s.teammates.push(crate::Teammate { id: "tm".into(), name: "Codec".into(), role: "Custom".into(),
            model: None, runtime: Some("codex".into()), folder: Some(work.display().to_string()),
            runs_in: "ask".into(), account: None, busy: false });
        s.conversations.insert("tm".into(), Default::default());
        if viewer {
            crate::pages::show(&mut s, crate::pages::Page::Conversation);
            crate::reply_actions::install_view(&mut s, crate::reply_actions::FileTarget {
                path: "docs/report.md".into(), start: 0, end: 0
            }, Ok("inside".into()), Some(&work));
        }
        s.waiting.set_waker(Arc::new(move || { let _ = wake.send(()); }));
        let mut rt = rune::Runtime::new(s, |s, _| {
            if s.file_view.is_some() { crate::reply_actions::viewer(s, &Palette::new(true)).unwrap() }
            else { col().w(560.0).child(view(s, &[report()], &[], "r1", &Palette::new(true)).unwrap()) }
        }, (1000.0, 900.0), rune::Env::new(true, 1.0));
        for _ in 0..5 { rt.frame(0.05); }
        let key = if viewer { "file-reader/save" } else { "handed-file-save-r1-0" };
        let (x,y) = rt.find(key).unwrap();
        rt.pointer_down(x,y); rt.pointer_up(x,y); rt.frame(0.05);
        landed.recv_timeout(Duration::from_secs(30)).expect("initial authority");
        rt.update_if(poll_copies);
        rt.frame(0.05);
        assert!(rt.file_dialog().is_some(), "the original source was allowed");
        std::fs::remove_file(&source).unwrap();
        std::os::unix::fs::symlink(&outside, &source).unwrap();
        rt.resolve_file_dialog(Some(target.clone())).unwrap();
        rt.frame(0.05);
        landed.recv_timeout(Duration::from_secs(30)).expect("fresh copy authority");
        rt.update_if(poll_copies);
        rt.frame(0.05);
        assert!(!target.exists(), "the outside file may not be copied");
        assert!(rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|w| w == CANNOT_REACH || w.contains("so Locust will not copy it."))));
        std::fs::remove_file(&source).unwrap();
    }
    std::fs::remove_dir_all(dir).unwrap();
}
