//! the-file-viewer-renders-and-never-runs.test.tsx (13 cases), through the window.
//!
//! The viewer beside the conversation (`viewer_on`, opened by `open_file`) renders Markdown as prose and anything else
//! verbatim in its own scroll box, interprets nothing, and offers no way to hand the file to the system: Show it in
//! the file manager and Save a copy, and the register saying why there is no open button. The thread's file rows
//! (`activity_drawers::activity_item`) offer to open a file a turn touched where a viewer can (a conversation with a
//! folder), and only reveal where nothing can; a Show the host refused says why under the rows (ActivityCard.tsx
//! `revealNotice`), and a Show that works says nothing. The versions of a file across turns are the Changes panel's strip
//! (`changes_panel::version_strip`): see `file_versions_strip_tests.rs` for those five cases.
//! Expected words are Electron's (FileViewer.tsx, ActivityCard.tsx and the test).
use super::*;

/// The viewer drawn on macOS with no editor installed (the setting Electron's markup test renders), on `path` holding
/// `text`, in a conversation whose folder is `/work`.
fn viewer(path: &str, text: &str) -> rune::Runtime<State> {
    let mut s = State::default();
    s.image_cache = Some(std::sync::Arc::new(rune::ImageCache::new(std::sync::Arc::new(|| {}))));
    s.teammates.push(Teammate { id: "tm".into(), name: "Wren".into(), role: String::new(), runtime: None, model: None, account: None, busy: false, runs_in: "ask".into(), folder: Some("/work".into()) });
    s.conversations.insert("tm".into(), Default::default());
    s.file_view = Some((FileTarget { path: path.into(), start: 0, end: 0 }, Ok(text.into())));
    let mut rt = rune::Runtime::new(s, |s, _| viewer_on(s, &Palette::new(false), "darwin", &[]).unwrap_or_else(col), (900.0, 1200.0), rune::Env::new(false, 1.0));
    rt.frame(0.0);
    rt
}

fn keys<T>(rt: &rune::Runtime<T>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.key).collect()
}

/// Every text, label and hover the viewer draws, as one string.
fn said<T>(rt: &rune::Runtime<T>) -> String {
    rt.elements().into_iter().filter(|e| !e.exiting).flat_map(|e| [e.text, e.label, e.help]).flatten().collect::<Vec<_>>().join("\n")
}

/// The texts drawn under the element keyed `key`.
fn texts_under<T>(rt: &rune::Runtime<T>, key: &str) -> Vec<String> {
    let els = rt.elements();
    let Some(root) = els.iter().find(|e| e.key.as_deref() == Some(key)) else { return Vec::new() };
    let prefix = format!("{}/", root.path);
    els.iter().filter(|e| e.path.starts_with(&prefix) || e.path == root.path).filter_map(|e| e.text.clone()).collect()
}

// the file viewer

#[test]
fn renders_markdown_as_prose_not_as_its_source() {
    let rt = viewer("/work/docs/report.md", "# The rollup\n\nTwo things went wrong.\n");
    assert!(keys(&rt).iter().any(|k| k == "file-reader/prose"), "{:?}", keys(&rt));
    let prose = texts_under(&rt, "file-reader/prose");
    assert!(prose.iter().any(|t| t == "The rollup"), "{prose:?}");
    assert!(rt.elements().iter().any(|e| e.role == "heading" && e.text.as_deref() == Some("The rollup")));
    // The hash is markup: if it survived, the file would be shown, not rendered.
    assert!(!said(&rt).contains("# The rollup"), "{}", said(&rt));
}

#[test]
fn renders_anything_else_in_its_own_scroll_box_verbatim() {
    let rt = viewer("/work/sum.ts", "const total = a + b\n");
    let k = keys(&rt);
    assert!(k.iter().any(|k| k == "file-reader/code"), "{k:?}");
    assert!(!k.iter().any(|k| k == "file-reader/prose"), "{k:?}");
    assert!(texts_under(&rt, "file-reader/code").iter().any(|t| t.contains("const total = a + b")));
}

#[test]
fn does_not_interpret_the_file_whichever_mode_it_is_in() {
    let hostile = r#"<img src=x onerror="alert(1)">"#;
    for path in ["/work/docs/report.md", "/work/sum.ts"] {
        let rt = viewer(path, hostile);
        // The words survive, as the file's own text; no element is made of them, so nothing can fire.
        assert!(said(&rt).contains(hostile), "{path}: {}", said(&rt));
        assert!(!rt.elements().iter().any(|e| matches!(e.role, "image" | "img")), "{path}");
    }
}

#[test]
fn offers_no_way_to_hand_the_file_to_the_operating_system() {
    let rt = viewer("/work/docs/report.md", "notes\n");
    let all = said(&rt);
    // FileViewer.tsx:153,186–206: the file menu is not drawn until a
    // secondary press, and the ordinary header never offers to run a file.
    assert!(!keys(&rt).iter().any(|k| k.starts_with("file-reader/menu/")));
    let panel = &all;
    assert!(all.contains("Show it in the file manager"), "{all}");
    assert!(all.contains("Save a copy"), "{all}");
    let open_out = regex::Regex::new(r"(?i)open\s+(externally|with|in\b)").unwrap();
    for line in panel.lines() {
        assert!(!open_out.is_match(line) || line.to_lowercase().contains("open in the panel"), "{line:?}");
    }
    // No link out of the panel either.
    assert!(!rt.elements().iter().any(|e| e.role == "link"), "{all}");
}

#[test]
fn says_why_there_is_no_open_button_rather_than_leaving_a_hole() {
    let rt = viewer("/work/docs/report.md", "notes");
    assert_eq!(
        texts_under(&rt, "file-reader/register"),
        ["Shown here only: Locust never runs a file a teammate made, or opens it in another app. Reveal shows where it is in the Finder."]
    );
    assert!(!said(&rt).contains("Locust does not open files"));
}

#[test]
fn names_the_file_by_its_own_name_and_keeps_the_whole_path_reachable() {
    let rt = viewer("C:/work/docs/report.md", "notes\n");
    let name = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("file-reader/name")).expect("the name");
    assert_eq!(name.text.as_deref(), Some("report.md"));
    assert_eq!(name.help.as_deref(), Some("C:/work/docs/report.md"));
}

// the activity fold, which is how a file is usually met

const PATCH: &str = "--- a/docs/report.md\n+++ b/docs/report.md\n@@ -1 +1,2 @@\n first line\n+second line";

thread_local! {
    static FOLD_ITEM: std::cell::RefCell<Option<ledger::Item>> = const { std::cell::RefCell::new(None) };
}

/// An edit of docs/report.md drawn as the thread draws it, in a conversation with `folder` (a viewer beside it) or none.
fn fold(folder: Option<&str>) -> rune::Runtime<State> {
    fold_of(folder, PATCH)
}

/// An edit, its change `patch`, drawn as the thread draws it, in a conversation with `folder` or none.
fn fold_of(folder: Option<&str>, patch: &str) -> rune::Runtime<State> {
    let item = ledger::Item::Tool {
        name: "edit".into(),
        summary: String::new(),
        detail: Box::new(ledger::ToolDetail {
            id: "c1".into(),
            patch: Some(locust_core::activity_entries::Patch { text: patch.into(), added: 1, removed: 0, truncated: false }),
            ..Default::default()
        }),
        status: ledger::Status::Done,
    };
    FOLD_ITEM.with(|drawn| *drawn.borrow_mut() = Some(item));
    let mut s = State::default();
    s.teammates.push(Teammate { id: "tm".into(), name: "Wren".into(), role: String::new(), runtime: None, model: None, account: None, busy: false, runs_in: "ask".into(), folder: folder.map(str::to_owned) });
    s.conversations.insert("tm".into(), Default::default());
    let mut rt = rune::Runtime::new(
        s,
        |s, _| FOLD_ITEM.with(|item| item.borrow().as_ref().map(|item| crate::activity_drawers::activity_item(item, &Palette::new(true), s, "conv")).unwrap_or_else(col)),
        (900.0, 600.0),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt
}

#[test]
fn offers_to_open_a_file_it_touched_not_only_to_go_find_it() {
    let mut rt = fold(Some("C:/work"));
    let view = rt.elements().into_iter().find(|e| e.key.as_deref().is_some_and(|k| k.ends_with("/view"))).expect("an open control");
    assert_eq!(view.label.as_deref(), Some("Open docs/report.md"));
    assert!(keys(&rt).iter().any(|k| k.ends_with("/reveal")), "{:?}", keys(&rt));
    // Pressed, it opens the viewer beside the conversation on that file.
    let key = view.key.expect("keyed");
    let (x, y) = rt.find(&key).expect("drawn");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    rt.update(|s,_| crate::reply_actions::wait_for_file_open_test(s));
    rt.frame(0.016);
    assert_eq!(rt.state.file_view.as_ref().map(|(t, _)| t.path.as_str()), Some("docs/report.md"));
}

#[test]
fn still_only_reveals_where_nothing_can_open_it() {
    let rt = fold(None);
    let k = keys(&rt);
    assert!(!k.iter().any(|k| k.ends_with("/view")), "{k:?}");
    let reveal = rt.elements().into_iter().find(|e| e.key.as_deref().is_some_and(|k| k.ends_with("/reveal"))).expect("a reveal control");
    assert_eq!(reveal.label.as_deref(), Some("Show docs/report.md in the file manager"));
}

#[test]
fn says_a_refusal_it_gave_for_its_own_file_and_not_another_scopes() {
    let said_with = |scope: &str| {
        let mut rt = viewer("/work/docs/report.md", "Two things went wrong.\n");
        rt.update(|s, _| s.handed_file_refusal = Some((scope.to_owned(), "Locust will not show a file outside the folder.".into())));
        rt.frame(0.016);
        said(&rt)
    };
    assert!(said_with("file-reader").contains("Locust will not show a file outside the folder."));
    assert!(!said_with("conv/t1/file/0").contains("Locust will not show a file outside the folder."), "a refusal on a thread's file row is not the viewer's");
}

// Lane check: Electron's fold says why the host refused a Show (ActivityCard.tsx `revealNotice`, drawn under the rows as
// `lc-filerow__notice`, in the words index.ts's WORKSPACE_REVEAL_CHANNEL answers with); a Show that works says nothing.

/// The element keyed `key`, pressed.
fn press<T: 'static>(rt: &mut rune::Runtime<T>, key: &str) {
    let (x, y) = rt.find(key).expect("drawn");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
}

#[test]
fn says_why_the_host_would_not_show_a_file_under_the_rows() {
    // A file outside the conversation's folder that no teammate wrote or handed over: the host refuses to show it.
    let outside = "--- /elsewhere/notes.md\n+++ /elsewhere/notes.md\n@@ -1 +1,2 @@\n first line\n+second line";
    let mut rt = fold_of(Some("/work"), outside);
    let reveal = keys(&rt).into_iter().find(|k| k.ends_with("/reveal")).expect("a Show control");
    assert!(!keys(&rt).iter().any(|k| k.ends_with("/notice")), "nothing is said before a Show is refused");
    press(&mut rt, &reveal);
    rt.update(|s,tx| crate::handed_files::wait_for_file_actions_test(s,tx));
    rt.frame(0.016);
    let electron = "That file is outside the folders your teammates work in, and no teammate wrote it or handed it over, so Locust will not open it.";
    assert!(said(&rt).contains(electron), "{}", said(&rt));
    // Under the rows, keyed by the row that asked.
    let row = reveal.trim_end_matches("/reveal");
    assert!(keys(&rt).iter().any(|k| *k == format!("{row}/notice")), "{:?}", keys(&rt));
}

#[test]
fn says_only_a_refusal_one_of_its_own_rows_asked_for() {
    let said_with = |scope: &str| {
        let mut rt = fold(Some("/work"));
        rt.update(|s, _| s.handed_file_refusal = Some((scope.to_owned(), "That file is not there. The teammate named it but did not write it.".into())));
        rt.frame(0.016);
        said(&rt)
    };
    // The row's own key is its fold scope and its entry key (`conv/c1/file/0`), as its Show control is keyed.
    let row = keys(&fold(Some("/work"))).into_iter().find(|k| k.ends_with("/reveal")).expect("a Show control").trim_end_matches("/reveal").to_owned();
    assert!(said_with(&row).contains("That file is not there. The teammate named it but did not write it."));
    assert!(!said_with("file-reader").contains("That file is not there."), "the viewer's refusal is not the fold's");
    assert!(!said_with("conv/c2/file/0").contains("That file is not there."), "another fold's row's refusal is not this one's");
}

// App.tsx:2296–2348 installs a document on the host's answer, not before.
// The real Open on an edited file keeps the old viewer and the typing
// surface, waits for one worker, and only the current origin gets its reply.
#[test]
fn job217_a_held_file_read_keeps_the_window_alive_and_only_the_original_view_gets_it() {
    use std::{sync::mpsc, path::PathBuf};
    struct Clean(PathBuf);
    impl Drop for Clean { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
    for (path, changed) in [("docs/report.md",false),("docs/report.docx",false),("docs/report.md",true)] {
        let root = std::env::temp_dir().join(format!("locust-held-reader-{}", locust_core::invariants::unique_nanos()));
        let _clean = Clean(root.clone());
        std::fs::create_dir_all(root.join("docs")).unwrap();
        if path.ends_with(".docx") {
            std::fs::write(root.join(path), include_bytes!("../../../desktop/test/documents/report-python-docx.docx")).unwrap();
        } else {
            std::fs::write(root.join(path),"# The freshly read report\n").unwrap();
        }
        let patch = format!("--- a/{path}\n+++ b/{path}\n@@ -1 +1,2 @@\n first line\n+second line");
        FOLD_ITEM.with(|drawn| *drawn.borrow_mut()=Some(ledger::Item::Tool {
            name:"edit".into(),summary:String::new(), detail:Box::new(ledger::ToolDetail {
                id:"c1".into(),patch:Some(locust_core::activity_entries::Patch {text:patch,added:1,removed:0,truncated:false}),
                ..Default::default()
            }),status:ledger::Status::Done
        }));
        let mut s = State::default();
        s.teammates.push(Teammate { id:"tm_first".into(), name:"Wren".into(), role:String::new(), runtime:None,
            model:None,account:None,busy:false,runs_in:"ask".into(),folder:Some(root.to_string_lossy().into_owned()) });
        s.teammates.push(Teammate { id:"tm_other".into(),name:"Other".into(),role:String::new(),runtime:None,
            model:None,account:None,busy:false,runs_in:"ask".into(),folder:Some(root.to_string_lossy().into_owned()) });
        s.conversations.insert("tm_first".into(),Conversation {conversation_id:Some("m_first".into()),turns:vec![]});
        s.conversations.insert("tm_other".into(),Conversation {conversation_id:Some("m_other".into()),turns:vec![]});
        s.demo = true;
        s.browser.initialized = true;
        s.settings_panel.agents=Some(vec![]);
        crate::pages::show_without_draft(&mut s,crate::pages::Page::Conversation);
        install_view(&mut s,FileTarget {path:"old.md".into(),start:0,end:0},Ok("Previously opened words".into()),Some(&root));
        let (wake,woke)=mpsc::channel();
        s.waiting.set_waker(Arc::new(move || {let _=wake.send(());}));
        let (began,entered)=mpsc::channel();
        let (release,held)=mpsc::channel();
        let main=std::thread::current().id();
        s.file_open_hold=Some(Box::new(move || {
            let worker=std::thread::current().id();
            began.send(worker).unwrap();
            if worker!=main {held.recv_timeout(Duration::from_secs(30)).expect("release the real document read");}
        }));
        let mut rt=Box::new(rune::Runtime::new(s,|s,_| row()
            .child(col().w(500.0).child(FOLD_ITEM.with(|item| item.borrow().as_ref().map(|item|
                crate::activity_drawers::activity_item(item,&Palette::new(true),s,"reader-fixture")).unwrap_or_else(col)))
                .child(rune::text_input(&s.draft,type_::BODY).w(300.).key("reader-typing").on_edit(|s:&mut State|&mut s.draft)))
            .children(viewer_on(s,&Palette::new(true),"darwin",&[])),
            (1100.,900.),rune::Env::new(true,1.)));
        for _ in 0..8 {rt.frame(0.05);}
        let open=rt.elements().into_iter().find(|e|e.key.as_deref().is_some_and(|k|k.ends_with("/view"))).unwrap().key.unwrap();
        press(&mut rt,&open);
        assert_ne!(entered.recv_timeout(Duration::from_secs(30)).expect("the file Open reached its worker"),main);
        assert_eq!(rt.state.file_view.as_ref().unwrap().0.path,"old.md");
        assert!(said(&rt).contains("Previously opened words"));
        rt.update(|s,_|s.file_open_hold=Some(Box::new(|| panic!("duplicate file read"))));
        press(&mut rt,&open);
        assert!(rt.state.file_open_hold.is_some(),"the same pending Open cannot create a second worker");
        rt.update(|s,_|s.file_open_hold=None);
        press(&mut rt,"reader-typing");
        rt.key(rune::Key::Text("the window still answers".into()).into());
        rt.frame(0.016);
        assert_eq!(rt.state.draft.text,"the window still answers");
        if changed {
            rt.update(|s,_|s.selected=1);
            rt.frame(0.016);
        }
        while woke.try_recv().is_ok() {}
        release.send(()).unwrap();
        let until=std::time::Instant::now()+Duration::from_secs(30);
        loop {
            rt.update_if(|s,tx|crate::poll_data(s,0.5,tx));
            rt.frame(0.016);
            if rt.state.file_open.pending.is_none() {break;}
            woke.recv_timeout(until.saturating_duration_since(std::time::Instant::now())).expect("the document answer wakes the window");
        }
        assert_eq!(rt.state.draft.text,"the window still answers");
        if changed {
            assert_eq!(rt.state.file_view.as_ref().unwrap().0.path,"old.md","the stale answer never becomes the new conversation's file");
        } else {
            assert_eq!(rt.state.file_view.as_ref().unwrap().0.path,path);
            let expected=if path.ends_with(".docx") {"Quarterly Report"} else {"The freshly read report"};
            assert!(said(&rt).contains(expected),"the accepted read supplies its actual parsed content");
        }
    }
}

/// Closing the viewer also gives up the file still being read: its answer never opens the viewer again.
#[test]
fn a_file_still_being_read_does_not_open_the_viewer_after_it_is_closed() {
    use std::sync::mpsc;
    let root = std::path::PathBuf::from("/work");
    let mut s = State::default();
    s.demo = true;
    s.browser.initialized = true;
    install_view(&mut s, FileTarget { path: "old.md".into(), start: 0, end: 0 }, Ok("Opened words".into()), Some(&root));
    let (began, entered) = mpsc::channel();
    let (release, held) = mpsc::channel::<()>();
    s.file_open_hold = Some(Box::new(move || {
        began.send(()).unwrap();
        held.recv_timeout(Duration::from_secs(30)).expect("release the read");
    }));
    let next = FileTarget { path: "next.md".into(), start: 0, end: 0 };
    let read = FileRead { target: next.clone(), folder: root.clone(), document: Err("Read too late.".into()) };
    request_file(&mut s, next, Some(root), None, None, move || Some(read));
    entered.recv_timeout(Duration::from_secs(30)).expect("the read began");
    let mut rt = Box::new(rune::Runtime::new(s, |s, _| row().children(viewer_on(s, &Palette::new(true), "darwin", &[])),
        (1100., 900.), rune::Env::new(true, 1.)));
    for _ in 0..8 { rt.frame(0.05); }
    press(&mut rt, "file-reader/close");
    assert!(rt.state.file_view.is_none());
    release.send(()).unwrap();
    let until = std::time::Instant::now() + Duration::from_secs(30);
    while rt.state.file_open.job.as_ref().unwrap().is_pending() {
        assert!(std::time::Instant::now() < until, "the read never ended");
        std::thread::yield_now();
    }
    rt.update_if(|s, _| poll_file_open(s));
    assert!(rt.state.file_view.is_none(), "the closed viewer stays closed");
}
