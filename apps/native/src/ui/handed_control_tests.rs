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
    wait_for_file_actions_test(&mut s, &mut Tx::default());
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
    rt.update(wait_for_file_actions_test);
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


// A person's Save a copy chooser can return the original ordinary file.
#[inline(never)]
fn job256_copy_window(work: &Path, viewer: bool, wake: std::sync::Arc<dyn Fn() + Send + Sync>) -> Box<rune::Runtime<State>> {
    let mut s = State::default();
    s.demo = true;
    s.browser.initialized = true;
    s.teammates.push(crate::Teammate { id: "tm".into(), name: "Codec".into(), role: "Custom".into(),
        model: None, runtime: Some("codex".into()), folder: Some(work.display().to_string()), runs_in: "ask".into(), account: None, busy: false });
    s.conversations.insert("tm".into(), Default::default());
    if viewer {
        crate::pages::show(&mut s, crate::pages::Page::Conversation);
        crate::reply_actions::install_view(&mut s, crate::reply_actions::FileTarget {
            path: "docs/report.md".into(), start: 0, end: 0
        }, Ok("made-up original".into()), Some(work));
    }
    s.waiting.set_waker(wake);
    Box::new(rune::Runtime::new(s, |s, _| {
        if s.file_view.is_some() { crate::reply_actions::viewer(s, &Palette::new(true)).unwrap() }
        else { col().w(560.0).child(view(s, &[report()], &[], "r1", &Palette::new(true)).unwrap()) }
    }, (1000.0, 900.0), rune::Env::new(true, 1.0)))
}

#[test]
fn job256_save_copy_refuses_the_original_and_preserves_its_bytes() {
    use std::sync::{Arc, mpsc};
    let dir = std::env::temp_dir().join(format!("locust-copy-same-{}", locust_core::invariants::unique_nanos()));
    let work = dir.join("work");
    std::fs::create_dir_all(work.join("docs")).unwrap();
    let source = work.join("docs/report.md");
    let bytes = b"made-up original\n";
    for viewer in [false, true] {
        std::fs::write(&source, bytes).unwrap();
        let (wake, landed) = mpsc::channel();
        let mut rt = job256_copy_window(&work, viewer, Arc::new(move || { let _ = wake.send(()); }));
        for _ in 0..5 { rt.frame(0.05); }
        let key = if viewer { "file-reader/save" } else { "handed-file-save-r1-0" };
        let (x,y) = rt.find(key).unwrap();
        rt.pointer_down(x,y); rt.pointer_up(x,y); rt.frame(0.05);
        let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while rt.file_dialog().is_none() {
            rt.update_if(poll_copies);
            rt.frame(0.0);
            if rt.file_dialog().is_some() { break; }
            let _ = landed.recv_timeout(until.saturating_duration_since(std::time::Instant::now()));
            assert!(std::time::Instant::now() < until, "the real copy chooser appears");
        }
        while landed.try_recv().is_ok() {}
        rt.resolve_file_dialog(Some(source.clone())).unwrap();
        rt.frame(0.05);
        let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            rt.update_if(poll_copies); rt.frame(0.0);
            if rt.state.handed_copy_jobs.is_empty() { break; }
            let _ = landed.recv_timeout(until.saturating_duration_since(std::time::Instant::now()));
            assert!(std::time::Instant::now() < until, "the actual copy worker answers");
        }
        assert_eq!(std::fs::read(&source).unwrap(), bytes);
        assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(SAVE_FAILED)), "same-file copy is refused");
    }
    std::fs::remove_dir_all(dir).unwrap();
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

thread_local! {
    static ACTION_PATH: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

fn action_window(store: &locust_core::store::Store, work: &Path, path: &Path,
                 viewer: bool, waker: Waker) -> Box<rune::Runtime<State>> {
    ACTION_PATH.with(|slot| *slot.borrow_mut() = path.to_string_lossy().into_owned());
    let mut s = State::default();
    s.data = Some(store.clone());
    s.demo = true;
    s.browser.initialized = true;
    for id in ["tm_first", "tm_second"] {
        s.teammates.push(crate::Teammate {
            id: id.into(), name: id.into(), role: "Custom".into(), model: None,
            runtime: Some("codex".into()), folder: Some(work.to_string_lossy().into_owned()),
            runs_in: "ask".into(), account: None, busy: false,
        });
        s.conversations.insert(id.into(), crate::Conversation { conversation_id: Some(format!("mission_{id}")), ..Default::default() });
    }
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    if viewer {
        crate::reply_actions::install_view(&mut s, crate::reply_actions::FileTarget {
            path: path.to_string_lossy().into(), start: 0, end: 0,
        }, Ok("fixture words".into()), Some(work));
    }
    s.waiting.set_waker(waker);
    let mut rt = Box::new(rune::Runtime::new(s, |s, _| {
        row().w_full().child(if s.file_view.is_some() {
            crate::reply_actions::viewer(s, &Palette::new(true)).unwrap().w(560.0)
        } else {
            let path = ACTION_PATH.with(|slot| slot.borrow().clone());
            col().w(560.0).child(view(s, &[HandedFile { path, note: None }], &[], "proof", &Palette::new(true)).unwrap())
        }).child(rune::text_input(&s.draft, type_::BODY).key("proof-editor").w(200.0)
            .on_edit(|s: &mut State| &mut s.draft))
    }, (900.0, 1100.0), rune::Env::new(true, 1.0)));
    for _ in 0..5 { rt.frame(0.05); }
    rt
}

// Thread.tsx:118–128, 176–187 / FileViewer.tsx:186–191:
// proof and read/reveal happen at the host, and only the row that asked can
// receive the answer. A file named by an actual recorded tool still works
// outside the ordinary workspace while the window accepts typing.
#[test]
fn job216_handed_file_proof_and_viewer_reveal_leave_the_window_alive() {
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::{Duration, Instant};
    const CHILD: &str = "LOCUST_HANDED_ACTION_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let name = format!("{}::job216_handed_file_proof_and_viewer_reveal_leave_the_window_alive", module_path!());
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name.split_once("::").unwrap().1, "--nocapture", "--test-threads=1"])
            .env(CHILD, "1").output().unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success() && stdout.contains("1 passed"), "{stdout}\n{}", String::from_utf8_lossy(&out.stderr));
        return;
    }
    let root = std::env::temp_dir().join(format!("locust-held-proof-{}", locust_core::invariants::unique_nanos()));
    struct Clean(PathBuf);
    impl Drop for Clean { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
    let _clean = Clean(root.clone());
    let work = root.join("work");
    let outside = root.join("recorded.md");
    let inside = work.join("shown.md");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(root.join("electron")).unwrap();
    std::fs::write(&outside, "outside words from its own record").unwrap();
    std::fs::write(&inside, "viewer").unwrap();
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let _engine = locust_core::native::hooks::install(store.clone(), None);
    let ledger = store.ledger_dir().unwrap();
    std::fs::create_dir_all(&ledger).unwrap();
    let wrote = serde_json::json!({
        "schemaVersion":27, "recordType":"mission.created",
        "metadata":{"missionId":"mission_proof", "runId":"run_proof", "prompt":"Write it",
            "runtime":"codex", "model":"model", "createdAt":"2026-12-24T12:00:00.000Z",
            "workspaceId":locust_core::workspace_settings::workspace_id_for(&work)}
    });
    let named = serde_json::json!({
        "schemaVersion":27, "recordType":"mission.event",
        "event":{"id":"event_proof", "runId":"run_proof", "missionId":"mission_proof",
            "sequence":1, "type":"message.delta", "occurredAt":"2026-12-24T12:00:01.000Z",
            "sourceAdapter":"codex","payload":{"itemId":"reply", "operation":"append", "final":true,
                "text":format!("<locust-file>\n{} :: report\n</locust-file>",outside.display())}}
    });
    std::fs::write(ledger.join("mission_proof.jsonl"), format!("{wrote}\n{named}\n")).unwrap();

    for key in ["handed-file-proof-0", "handed-file-copy-proof-0", "file-reader/reveal"] {
        for moved in [false, true] {
            let viewer = key == "file-reader/reveal";
            let copying = key == "handed-file-copy-proof-0";
            let path = if viewer { &inside } else { &outside };
            let here = std::thread::current().id();
            let (began, began_rx) = mpsc::channel();
            let (release, wait) = mpsc::channel::<()>();
            let wait = Mutex::new(wait);
            TEST_FILE_ACTION.with(|slot| *slot.borrow_mut() = Some(Arc::new(move || {
                let actual = std::thread::current().id();
                began.send(actual).unwrap();
                if actual != here { wait.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap(); }
            })));
            let (shown_file, reveal_rx) = mpsc::channel();
            TEST_REVEAL.with(|slot| *slot.borrow_mut() = Some(Arc::new(move |path| {
                shown_file.send(path.to_owned()).unwrap();
                Err("The file manager did not open.".into())
            })));
            struct Reset;
            impl Drop for Reset {
                fn drop(&mut self) {
                    TEST_FILE_ACTION.with(|slot| slot.borrow_mut().take());
                    TEST_REVEAL.with(|slot| slot.borrow_mut().take());
                }
            }
            let _reset = Reset;
            let (waker, wakes) = mpsc::channel();
            let mut rt = action_window(&store, &work, path, viewer, Arc::new(move || { let _ = waker.send(()); }));
            let clipboard = rune::clipboard::memory();
            rt.use_clipboard(&clipboard);
            let click = |rt: &mut rune::Runtime<State>, key: &str| {
                let (x,y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
                rt.pointer_down(x,y);
                rt.pointer_up(x,y);
                rt.frame(0.05);
            };
            click(&mut rt, key);
            assert_ne!(began_rx.recv_timeout(Duration::from_secs(30)).expect("the actual control asked for its file"), here);
            assert!(!rt.state.handed_file_actions.is_empty());
            assert!(rt.state.handed_file_refusal.is_none() && clipboard.text().is_none());
            click(&mut rt, "proof-editor");
            rt.key(rune::Key::Text("still typing".into()).into());
            rt.frame(0.05);
            assert_eq!(rt.state.draft.text, "still typing");
            assert!(rt.elements().iter().any(|el| el.text.as_deref() == Some("still typing")));
            if moved {
                rt.update(|s, _| {
                    s.selected = 1;
                    s.file_view = None;
                    s.file_view_folder = None;
                });
                rt.frame(0.05);
            }
            while wakes.try_recv().is_ok() {}
            release.send(()).unwrap();
            let until = Instant::now() + Duration::from_secs(30);
            loop {
                rt.update_if(|s, tx| crate::poll_data(s, 0.5, tx));
                rt.frame(0.05);
                if rt.state.handed_file_actions.is_empty() { break; }
                wakes.recv_timeout(until.saturating_duration_since(Instant::now())).expect("its receipt wakes the window");
            }
            if copying {
                assert!(reveal_rx.try_recv().is_err(), "Copy never reveals anything");
                if moved { assert!(clipboard.text().is_none(), "the other conversation is not copied through"); }
                else {
                    for _ in 0..6 { rt.frame(0.05); }
                    assert_eq!(clipboard.text().as_ref().map(|words| words.as_str()), Some("outside words from its own record"));
                }
            } else {
                assert_eq!(reveal_rx.recv_timeout(Duration::from_secs(30)).unwrap().canonicalize().unwrap(), path.canonicalize().unwrap(),
                    "the named proof reached only the original requested file");
                if moved {
                    assert!(rt.state.handed_file_refusal.is_none(), "the former refusal stays off the new conversation");
                } else {
                    assert_eq!(rt.state.handed_file_refusal.as_ref().map(|(_, why)| why.as_str()), Some("The file manager did not open."));
                    if !viewer {
                        assert!(said_in_action(&rt, "The file manager did not open."));
                    }
                }
            }
        }
    }
}

fn said_in_action(rt: &rune::Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

// Thread.tsx:176–187 takes the answer for the pill that asked. An
// earlier visit to the same conversation, or a changed selected folder
// with the same conversation id, must not accept its old Copy receipt.
#[derive(Clone, Copy)]
enum ChangedCopyScope { PageVisit, SelectedFolder }

fn a_copy_cannot_cross_its_scope_change(change: ChangedCopyScope) {
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::{Duration, Instant};
    let root = std::env::temp_dir().join(format!("locust-copy-scope-{}", locust_core::invariants::unique_nanos()));
    struct Clean(PathBuf);
    impl Drop for Clean { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
    let _clean = Clean(root.clone());
    let work = root.join("first");
    let other = root.join("second");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let work = work.canonicalize().unwrap();
    let other = other.canonicalize().unwrap();
    std::fs::write(work.join("report.md"), "the first folder's recorded report").unwrap();
    std::fs::write(other.join("report.md"), "the new folder's recorded report").unwrap();
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();

    let (began, began_rx) = mpsc::channel();
    let (release, held) = mpsc::channel::<()>();
    let held = Mutex::new(held);
    let caller = std::thread::current().id();
    TEST_FILE_ACTION.with(|slot| *slot.borrow_mut() = Some(Arc::new(move || {
        let worker = std::thread::current().id();
        began.send(worker).unwrap();
        if worker != caller { held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap(); }
    })));
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) { TEST_FILE_ACTION.with(|slot| slot.borrow_mut().take()); }
    }
    let _reset = Reset;
    let (wake, wakes) = mpsc::channel();
    let mut rt = action_window(&store, &work, Path::new("report.md"), false, Arc::new(move || { let _ = wake.send(()); }));
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let click_copy = |rt: &mut rune::Runtime<State>| {
        let (x, y) = rt.find("handed-file-copy-proof-0").expect("the mounted handed-file Copy control");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.05);
    };
    let drain_copy = |rt: &mut rune::Runtime<State>| {
        let until = Instant::now() + Duration::from_secs(30);
        loop {
            rt.update_if(|s, tx| crate::poll_data(s, 0.5, tx));
            rt.frame(0.05);
            if rt.state.handed_file_actions.is_empty() { break; }
            wakes.recv_timeout(until.saturating_duration_since(Instant::now())).expect("the actual Copy answer wakes its window");
        }
    };
    // A read from the installed clipboard is an ordered barrier behind
    // any Copy from the data poll, rather than six frames on a fast host.
    let read_clipboard = |rt: &mut rune::Runtime<State>| {
        let (send, read) = mpsc::channel();
        rt.update(|_, tx| tx.read_clipboard(move |_: &mut State, content, _| {
            send.send(content.text().to_owned()).unwrap();
        }));
        let until = Instant::now() + Duration::from_secs(30);
        loop {
            rt.frame(0.05);
            if let Ok(text) = read.try_recv() { break text; }
            assert!(Instant::now() < until, "the local clipboard read did not answer");
            std::thread::yield_now();
        }
    };
    let address_before = CopyOrigin::current(&rt.state, "proof");
    let visit_before = rt.state.page_visit;
    assert_eq!(selected_conversation(&rt.state).and_then(|(t, _)| t.folder.as_deref()), work.to_str());
    click_copy(&mut rt);
    assert_ne!(began_rx.recv_timeout(Duration::from_secs(30)).expect("the actual Copy control asked for its file"), caller);
    assert_eq!(rt.state.handed_file_actions.len(), 1);
    assert!(clipboard.text().is_none(), "no words copied while the first read waits");

    let expected = match change {
        ChangedCopyScope::PageVisit => {
            // The same conversation can be reopened during the outstanding
            // read. Only its visit changed; its owner/id and folder remain.
            rt.update(|s, _| crate::pages::show(s, crate::pages::Page::Home));
            rt.frame(0.05);
            assert!(crate::pages::is(&rt.state, crate::pages::Page::Home));
            rt.update(|s, _| crate::pages::show(s, crate::pages::Page::Conversation));
            rt.frame(0.05);
            assert!(crate::pages::is(&rt.state, crate::pages::Page::Conversation));
            assert_ne!(rt.state.page_visit, visit_before);
            assert_eq!(selected_conversation(&rt.state).and_then(|(t, _)| t.folder.as_deref()), work.to_str());
            "the first folder's recorded report"
        }
        ChangedCopyScope::SelectedFolder => {
            // Land the roster through the same helper that the Team/profile
            // editor uses after saving (people_panel.rs apply_team_loaded).
            // It can update the folder of the selected teammate without
            // changing this conversation or its page visit.
            rt.update(|s, _| {
                let mut roster = s.teammates.clone();
                roster[s.selected].folder = Some(other.to_string_lossy().into_owned());
                crate::apply_team_loaded(s, roster, serde_json::json!({"teammates": [], "settings": {}}));
            });
            rt.frame(0.05);
            assert_eq!(rt.state.page_visit, visit_before);
            assert_eq!(selected_conversation(&rt.state).and_then(|(t, _)| t.folder.as_deref()), other.to_str());
            "the new folder's recorded report"
        }
    };
    assert!(CopyOrigin::current(&rt.state, "proof") == address_before, "the independently checked conversation/viewer address did not change");
    // These checks isolate visit and folder; neither uses the guard under
    // test, and the behavioral verdict comes only after the real poll.
    while wakes.try_recv().is_ok() {}
    release.send(()).unwrap();
    drain_copy(&mut rt);
    assert_eq!(read_clipboard(&mut rt), "", "a completed old Copy must not touch the new view's clipboard");
    assert!(clipboard.text().is_none(), "the old words never entered the clipboard");
    assert!(rt.state.copy_feedback.is_none(), "the old Copy gives no feedback to the new view");

    // Real control again, after the change. This proves we actually have
    // readable files and good current authority; the old copy was dropped
    // specifically because of its changed scope, not a refusal on disk.
    TEST_FILE_ACTION.with(|slot| slot.borrow_mut().take());
    click_copy(&mut rt);
    drain_copy(&mut rt);
    assert_eq!(read_clipboard(&mut rt), expected, "a fresh Copy uses this view's own folder and receipt");
}

#[test]
fn job218_a_copy_answer_from_an_older_visit_cannot_copy_after_reopening_the_same_conversation() {
    a_copy_cannot_cross_its_scope_change(ChangedCopyScope::PageVisit);
}

#[test]
fn job218_a_copy_answer_from_an_older_folder_cannot_copy_into_the_same_conversation() {
    a_copy_cannot_cross_its_scope_change(ChangedCopyScope::SelectedFolder);
}

#[test]
fn job233_cloud_handed_file_is_named_but_never_a_local_action_without_receipt() {
    let mut s=State::default();
    crate::scenes::ledger_scene(&mut s,false,false);
    crate::pages::show(&mut s,crate::pages::Page::Conversation);
    let pane=s.ledger.as_mut().unwrap();
    pane.items=vec![ledger::Item::User("bring a file".into()),ledger::Item::Assistant{item_id:"cloud-file".into(),text:"<locust-file>\n/remote/work/report.md :: made up report\n</locust-file>".into(),r#final:true}];
    pane.snapshot.items=pane.items.clone();
    pane.snapshot.turn_metas=vec![ledger::Metadata{mission_id:"cloud-file-run".into(),cloud_computer:true,..Default::default()}];
    let mut rt=Box::new(rune::Runtime::new(s,crate::view,(1219.,800.),rune::Env::new(true,1.0)));
    rt.frame(0.016);rt.frame(0.016);
    let elements=rt.elements();
    assert!(elements.iter().any(|e|e.text.as_deref()==Some("/remote/work/report.md")),"full path, not a local basename");
    let file=elements.iter().find(|e|e.key.as_deref().is_some_and(|k|k.starts_with("handed-file-")&&!k.contains("-save-")&&!k.contains("-copy-"))).unwrap();
    assert_ne!(file.role,"button");
    assert!(file.help.as_deref().is_some_and(|w|w.contains("On your cloud computer, not in this folder yet")));
    assert!(!elements.iter().any(|e|e.key.as_deref().is_some_and(|k|k.starts_with("handed-file-copy-")||k.starts_with("handed-file-save-"))));
}

#[cfg(unix)]
#[test]
fn job250_handed_show_and_save_refuse_a_link_that_leads_out_before_the_os_action(){
    use std::sync::{Arc,Mutex,mpsc,atomic::{AtomicU64,Ordering}};
    use std::time::{Duration,Instant};
    static NEXT:AtomicU64=AtomicU64::new(0);
    let root=std::env::temp_dir().join(format!("handed-link-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
    struct Cleanup(PathBuf);
    impl Drop for Cleanup{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
    let _cleanup=Cleanup(root.clone());
    let work=root.join("work");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(root.join("elsewhere")).unwrap();
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let store=locust_core::store::Store::new(root.join("native"),root.join("electron")).unwrap();
    let target=root.join("elsewhere/report.md");
    std::fs::write(&target,"made-up words").unwrap();
    std::os::unix::fs::symlink(root.join("elsewhere"),work.join("alias")).unwrap();
    let asked=work.join("alias/report.md");
    let opened=Arc::new(Mutex::new(Vec::new()));let seen=opened.clone();
    let _fake=test_file_action(None,Arc::new(move|path|{seen.lock().unwrap().push(path.to_owned());Ok(())}));
    let (wake,ready)=mpsc::channel();
    let mut rt=action_window(&store,&work,&asked,false,Arc::new(move||{let _=wake.send(());}));
    let press=|rt:&mut rune::Runtime<State>,key:&str|{
        let(x,y)=rt.find(key).expect(key);rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.05);
    };
    press(&mut rt,"handed-file-proof-0");
    rt.update(wait_for_file_actions_test);rt.frame(0.05);
    assert!(rt.state.handed_file_refusal.as_ref().is_some_and(|(_,words)|words==LINKED_OUT));
    assert!(opened.lock().unwrap().is_empty());
    press(&mut rt,"handed-file-save-proof-0");
    let deadline=Instant::now()+Duration::from_secs(30);
    loop{
        rt.update_if(poll_copies);rt.frame(0.05);
        if rt.state.handed_copy_checks.is_empty(){break;}
        ready.recv_timeout(deadline.saturating_duration_since(Instant::now())).unwrap();
    }
    assert!(rt.file_dialog().is_none(),"an unapproved link never gets a Save chooser");
    assert!(rt.state.handed_file_refusal.as_ref().is_some_and(|(_,words)|words.contains("not copy it")));
    assert_eq!(std::fs::read_to_string(target).unwrap(),"made-up words");
}

// Thread.tsx:209–213, shell.css:1300–1304: the actual Save refusal is
// readable amber text, not the decorative amber of an icon.
#[inline(never)]
fn handed_refusal_state() -> State {
    let mut s = State::default();
    s.teammates.push(crate::Teammate { id: "tm".into(), name: "Wren".into(),
        role: String::new(), runtime: None, model: None, account: None,
        busy:false, runs_in:"ask".into(), folder:None });
    s.conversations.insert("tm".into(),Default::default());
    s.appearance=Some(false);
    s
}

fn draw_handed_refusal(s:&State,_:&mut rune::Cx<State>)->El {
    let p=Palette::new(false);
    col().w_full().h_full().fill(p.bg).padding(20.0)
        .child(view(s,&[report()],&[],"r1",&p).unwrap())
}

#[inline(never)]
fn handed_refusal_window()->Box<rune::Runtime<State>> {
    let mut rt=Box::new(rune::Runtime::with_text(handed_refusal_state(),
        draw_handed_refusal,(900.0,500.0),rune::Env::new(false,1.0),
        rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES)));
    rt.frame(0.0);rt.frame(0.016);
    rt
}

#[test]
fn a_refused_save_of_a_handed_file_draws_readable_light_words() {
    let mut rt=handed_refusal_window();
    let button=rt.elements().into_iter().find(|e|e.key.as_deref()==Some("handed-file-save-r1-0")
        &&e.label.as_deref()==Some("Save a copy of docs/report.md")).expect("real Save copy button");
    assert!(!rt.elements().iter().any(|e|e.text.as_deref()==Some(CANNOT_REACH)));
    let (x,y)=rt.find(button.key.as_deref().unwrap()).expect("visible Save");
    rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.016);
    for _ in 0..24 {rt.frame(0.016);}
    assert_eq!(rt.state.handed_file_refusal,Some(("r1".into(),CANNOT_REACH.into())));
    let notice=rt.elements().into_iter().find(|e|!e.exiting&&e.text.as_deref()==Some(CANNOT_REACH))
        .expect("the actual owned refusal is drawn");
    let (w,h)=(900u32,500u32);
    let gpu=rune::render::Gpu::try_new(rune::render::Gpu::instance(),None).unwrap();
    let format=if rt.srgb_blend(){rune::render::OFFSCREEN_FORMAT.remove_srgb_suffix()}else{rune::render::OFFSCREEN_FORMAT};
    let mut painter=rune::render::Renderer::new(&gpu.device,format);
    painter.set_srgb_blend(rt.srgb_blend());
    let target=rune::render::Offscreen::with_format(&gpu.device,w,h,format);
    painter.upload_images(&gpu.device,&gpu.queue,&mut rt.images);
    painter.prepare(&gpu.device,&gpu.queue,&mut rt.text.atlas,&rt.instances,(w,h));
    let mut encoder=gpu.device.create_command_encoder(&Default::default());
    painter.draw(&mut encoder,&target.view,rt.clear_color());
    target.copy(&mut encoder);painter.submit(&gpu.queue,encoder);
    let pixels=target.read(&gpu.device);
    let [x,y,bw,bh]=notice.rect;
    let (l,t,r,b)=(x.ceil().max(0.0) as usize,y.ceil().max(0.0) as usize,
        (x+bw).floor().min(w as f32) as usize,(y+bh).floor().min(h as f32) as usize);
    assert!(r>l&&b>t);
    let mut colors=std::collections::HashMap::<[u8;3],usize>::new();
    for yy in t..b {for xx in l..r {
        let at=(yy*w as usize+xx)*4;
        *colors.entry([pixels[at],pixels[at+1],pixels[at+2]]).or_default()+=1;
    }}
    let lum=|rgb:[u8;3]|{let d=rgb.map(|v|{let v=f64::from(v)/255.;if v<=0.04045{v/12.92}else{((v+0.055)/1.055).powf(2.4)}});
        0.2126*d[0]+0.7152*d[1]+0.0722*d[2]};
    let bg=*colors.iter().max_by_key(|(_,n)|**n).unwrap().0;
    let fg=*colors.keys().filter(|c|c[0]>c[1]&&c[1]>c[2]&&c[0].abs_diff(c[2])>60)
        .min_by(|a,b|lum(**a).total_cmp(&lum(**b))).expect("actual amber glyph pixels");
    let contrast=(lum(bg)+0.05)/(lum(fg)+0.05);
    assert!(contrast>=4.5&&fg.iter().zip([138,90,0]).all(|(&a,b)|a.abs_diff(b)<=12),
        "actual handed Save refusal {fg:?} against {bg:?}: {contrast:.3}:1, must be readable amber text");
}
